//! ***Run…* on a loose file** (spec #2838, #2851; ADR-0060 amended
//! 2026-12-10), with real programs at the seam: a command saved to a real
//! `knobas.setting`, its target naming a message of the fixture's yard by its
//! source and key, the bytes read and the chain run by the backend
//! (`loose_input`), and the program run in an empty throwaway folder.

#![cfg(unix)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use knobas_app::file_pipeline::PipeStep;
use knobas_app::oneoff::run::{Ended, Started, Target};
use knobas_app::oneoff::runs::Runs;
use knobas_core::checkout::oneoff::{Draft, Stdin};
use knobas_source::view::{Block, LooseAt, LooseFile};

use crate::loose_files::{Yard, messages_tab, yard};
use crate::oneoff::{Collect, child_of, draft, gone, sleeper};

/// A command that reads the whole file on stdin.
fn on_stdin(id: &str, command: &str) -> Draft {
    Draft {
        stdin: Stdin::File,
        ..draft(id, command)
    }
}

impl Yard {
    /// The loose file keyed `key` as the transfer's *Messages* tab names it.
    async fn message(&self, transfer: &str, key: &str) -> LooseFile {
        self.view(&messages_tab(transfer))
            .await
            .every_block()
            .into_iter()
            .find_map(|block| match block {
                Block::FileList { files, .. } => files
                    .iter()
                    .find(|entry| entry.file.key == key)
                    .map(|entry| entry.file.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("the tab names {key}"))
    }

    /// Runs saved command `command` on `target`, a loose file's, the bytes
    /// read and the chain run as the app does.
    async fn run(
        &self,
        runs: &Arc<Runs>,
        command: &str,
        target: Target,
    ) -> Result<(Arc<Collect>, Started), knobas_app::IpcError> {
        let Target::Loose {
            source_id,
            at,
            file,
            steps,
        } = &target
        else {
            panic!("a loose file's target");
        };
        let read = knobas_app::commands::oneoff::loose_input(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            knobas_app::sources::crud::LooseRef {
                source_id,
                at,
                file,
            },
            steps,
            &[],
        );
        let sink = Arc::new(Collect::default());
        knobas_app::oneoff::start_loose_in(
            runs,
            &self.pool,
            command,
            target.clone(),
            read,
            sink.clone(),
        )
        .await
        .map(|started| (sink, started))
    }
}

fn loose(transfer: &str, file: LooseFile, steps: Vec<PipeStep>) -> Target {
    Target::Loose {
        source_id: "yard".to_owned(),
        at: LooseAt::Page(messages_tab(transfer)),
        file: Box::new(file),
        steps,
    }
}

/// Every file under `dir`, read.
fn every_file(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(listed) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in listed.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(every_file(&path));
        } else {
            out.push((
                path.display().to_string(),
                std::fs::read(&path).unwrap_or_default(),
            ));
        }
    }
    out
}

/// `cat` gets what the chain gave, `pwd` and a listing show an empty folder
/// that is gone once the run ended, and nothing of the message is on disk
/// after: not in the folder runs keep their files in, and not in the
/// profile's list of runs, which names no run on a loose file. The session's
/// list does, as its *Last runs*.
#[tokio::test]
async fn a_command_on_a_message_reads_the_chain_s_output_in_an_empty_folder_that_goes() {
    let y = yard("loose-runs-cat").await;
    let transfer = y.transfer().await;
    knobas_app::oneoff::save(
        &y.pool,
        &[
            on_stdin("cat", "cat"),
            on_stdin("where", "sh -c 'pwd; ls -A; echo listed'"),
            on_stdin(
                "names",
                "sh -c 'cat >/dev/null; echo x > found.edi; echo found.edi:1:1: error: bad segment'",
            ),
        ],
    )
    .await
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let runs = Arc::new(Runs::new());
    runs.place(profile.path().join("command-runs"));

    // The gzip message, through gunzip and jq: the program reads what the chain gave.
    let gzip = y.message(&transfer, &format!("{transfer}-m1")).await;
    let chain = vec![
        PipeStep::Gunzip,
        PipeStep::Jq {
            filter: ".shipment.status".to_owned(),
        },
    ];
    let (sink, _) = y
        .run(&runs, "cat", loose(&transfer, gzip.clone(), chain))
        .await
        .expect("cat starts");
    assert_eq!(
        sink.wait(Duration::from_secs(20)).await,
        Ended::Exit { code: 0 }
    );
    assert_eq!(sink.texts(), ["\"delivered\""]);

    // No chain: the raw bytes, the EDIFACT message in ISO 8859-1 as written.
    // Not UTF-8, so what `cat` printed is the run's result, kept as bytes.
    let edi = y.message(&transfer, &format!("{transfer}-m2")).await;
    let (sink, started) = y
        .run(&runs, "cat", loose(&transfer, edi.clone(), Vec::new()))
        .await
        .expect("cat starts");
    assert_eq!(
        sink.wait(Duration::from_secs(20)).await,
        Ended::Exit { code: 0 }
    );
    let printed = runs
        .get(&started.run)
        .expect("the run is kept")
        .result_bytes(None)
        .expect("what cat printed");
    assert_eq!(
        printed,
        include_bytes!("../../../knobas-wasm-fixture/src/messages/orders.edi"),
        "{:?}",
        String::from_utf8_lossy(&printed)
    );

    // Where it runs: an empty folder, made for the run and gone after it.
    let (sink, started) = y
        .run(&runs, "where", loose(&transfer, edi.clone(), Vec::new()))
        .await
        .expect("the listing starts");
    assert_eq!(
        sink.wait(Duration::from_secs(20)).await,
        Ended::Exit { code: 0 }
    );
    let texts = sink.texts();
    let [folder, listed] = texts.as_slice() else {
        panic!("pwd, nothing listed, then the word: {texts:?}");
    };
    assert_eq!(listed, "listed");
    assert_eq!(
        std::fs::canonicalize(&started.cwd).ok(),
        None,
        "the folder {} is gone after the run",
        started.cwd
    );
    assert!(
        Path::new(folder).ends_with(Path::new(&started.cwd).file_name().unwrap()),
        "pwd {folder} is the run's folder {}",
        started.cwd
    );
    assert!(
        !folder.starts_with(&profile.path().display().to_string()),
        "it runs in no folder of the profile: {folder}"
    );

    // A file the program wrote in its folder and named is no place: the folder goes.
    let (sink, _) = y
        .run(&runs, "names", loose(&transfer, edi.clone(), Vec::new()))
        .await
        .expect("the namer starts");
    assert_eq!(
        sink.wait(Duration::from_secs(20)).await,
        Ended::Exit { code: 0 }
    );
    assert_eq!(sink.texts(), ["found.edi:1:1: error: bad segment"]);
    assert_eq!(sink.places(), 0, "a place on a loose file is text");

    // Nothing of the message rests: no file under the runs' folder holds its
    // bytes, what the chain gave or its key, and the list names no such run.
    for (path, bytes) in every_file(profile.path()) {
        let text = String::from_utf8_lossy(&bytes);
        for held in [
            edi.key.as_str(),
            gzip.key.as_str(),
            "delivered",
            "UNH",
            "ller",
        ] {
            assert!(!text.contains(held), "{path} holds {held:?}: {text}");
        }
    }
    let session: Vec<_> = runs
        .rows(None)
        .into_iter()
        .filter(|row| matches!(row.target, Target::Loose { .. }))
        .collect();
    assert_eq!(session.len(), 4, "the session's Last runs hold each run");
}

/// A command that names a file, a folder or a line, or reads the selection,
/// is refused on a loose file, and the bytes are never read for it; a
/// command past its timeout is killed with the child it started.
#[tokio::test]
async fn a_placeholder_is_refused_on_a_message_and_a_timeout_kills_the_child() {
    let y = yard("loose-runs-refused").await;
    let transfer = y.transfer().await;
    let scripts = tempfile::tempdir().unwrap();
    knobas_app::oneoff::save(
        &y.pool,
        &[
            on_stdin("named", "cat {file}"),
            on_stdin("rooted", "ls {root}"),
            Draft {
                stdin: Stdin::Selection,
                ..draft("picked", "cat")
            },
            draft("closed", "true"),
            Draft {
                timeout_secs: Some(1),
                ..on_stdin("slow", &sleeper(scripts.path()))
            },
        ],
    )
    .await
    .unwrap();
    let runs = Arc::new(Runs::new());
    let edi = y.message(&transfer, &format!("{transfer}-m2")).await;

    for (command, said) in [
        ("named", "{file}"),
        ("rooted", "{root}"),
        ("picked", "selection"),
        ("closed", "stdin"),
    ] {
        let sink = Arc::new(Collect::default());
        let error = knobas_app::oneoff::start_loose_in(
            &runs,
            &y.pool,
            command,
            loose(&transfer, edi.clone(), Vec::new()),
            async { panic!("{command}: nothing is read for a command refused") },
            sink,
        )
        .await
        .expect_err(command);
        assert!(error.message.contains(said), "{command}: {}", error.message);
    }
    assert!(runs.rows(None).is_empty(), "a refusal starts no run");

    let (sink, _) = y
        .run(&runs, "slow", loose(&transfer, edi, Vec::new()))
        .await
        .expect("the sleeper starts");
    let child = child_of(&sink).await;
    assert_eq!(
        sink.wait(Duration::from_secs(20)).await,
        Ended::TimedOut { seconds: 1 }
    );
    gone(child, "the timed-out run's child").await;
}
