//! **A loose file on an adapter page** (spec #2838, #2842, #2843, ADR-0069):
//! the fixture installed from its manifest, a source of it added with its
//! yard on and its clock pinned, a transfer's *Messages* tab read through
//! `sources::crud::page_view` as the page asks it, and a message's bytes read
//! through the commands' bodies (`loose_bytes_inner`, `loose_piped_inner`),
//! with the real pipeline behind them. The fixture counts the byte reads it
//! is asked in its kept memory (`"kept_script": true`), read back with
//! `kept:get loose-asks`.

use std::sync::Arc;

use knobas_app::commands::sources::LooseRead;
use knobas_app::file_pipeline::saved::CommandStep;
use knobas_app::file_pipeline::{PipeOutput, PipeRun, PipeStep};
use knobas_app::sources::Registry;
use knobas_app::sources::crud::LooseRef;
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, LooseAt, LooseFile};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

pub(crate) const PAGE: &str = "wasm-fixture:survey-desk";

pub(crate) struct Yard {
    pub(crate) pool: PgPool,
    pub(crate) registry: Arc<dyn AdapterRegistry>,
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) live: knobas_app::sources::live::LiveSources,
    /// The source as `add_source` built it, which a sync runs through.
    built: Box<dyn knobas_source::Source>,
    /// The profile's store, where the installed adapter rests.
    store: tempfile::TempDir,
}

/// The yard's config: its clock pinned at noon, its byte reads counted.
fn at_noon() -> serde_json::Value {
    serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z", "kept_script": true })
}

/// The fixture installed and its yard added as source `yard`, keyless, in a
/// session that holds its page reads in the scratch database.
pub(crate) async fn yard(label: &str) -> Yard {
    // The jq step runs in a child: the app's own binary (#2314), the one
    // Cargo built beside this test.
    knobas_app::file_pipeline::use_helper(env!("CARGO_BIN_EXE_knobas-app"));
    let (pool, _connector) = scratch(label).await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let built = add_source(&pool, &registry, "yard", at_noon()).await;
    sqlx::query("update knobas.source_config set auth_kind = 'none' where id = 'yard'")
        .execute(&pool)
        .await
        .unwrap();
    let live = knobas_app::sources::live::LiveSources::default();
    live.hold_in(pool.clone());
    Yard {
        pool,
        registry: Arc::new(registry),
        secrets: Arc::new(MemoryStore::new()),
        live,
        built,
        store,
    }
}

impl Yard {
    pub(crate) async fn view(&self, address: &PageAddress) -> knobas_source::view::SourceView {
        let view = knobas_app::sources::crud::page_view(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            "yard",
            address,
        )
        .await
        .expect("the read runs")
        .expect("the fixture brings the page");
        // Its held copy is written behind the answer (#3056).
        self.live.settled().await;
        view
    }

    /// The key of the yard's first transfer at noon.
    pub(crate) async fn transfer(&self) -> String {
        self.view(&PageAddress::new(PAGE, ""))
            .await
            .every_block()
            .into_iter()
            .find_map(|block| match block {
                Block::Table { rows, .. } => rows.first().map(|row| row.key.clone()),
                _ => None,
            })
            .expect("the yard holds a transfer at noon")
    }

    /// The loose files transfer `transfer`'s *Messages* tab names.
    async fn files(&self, transfer: &str) -> Vec<LooseFile> {
        self.view(&messages_tab(transfer))
            .await
            .every_block()
            .into_iter()
            .find_map(|block| match block {
                Block::FileList { files, .. } => {
                    Some(files.iter().map(|entry| entry.file.clone()).collect())
                }
                _ => None,
            })
            .expect("a file list")
    }

    /// Transfer `transfer`'s loose file keyed `<transfer>-<suffix>`.
    pub(crate) async fn file(&self, transfer: &str, suffix: &str) -> LooseFile {
        let key = format!("{transfer}-{suffix}");
        self.files(transfer)
            .await
            .into_iter()
            .find(|file| file.key == key)
            .unwrap_or_else(|| panic!("{transfer}'s messages name {key}"))
    }

    async fn read(&self, at: &LooseAt, file: &LooseFile) -> (LooseRead, Vec<u8>) {
        knobas_app::commands::sources::loose_bytes_inner(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            loose("yard", at, file),
        )
        .await
        .expect("the byte read runs")
    }

    async fn bytes(&self, at: &LooseAt, file: &LooseFile) -> Vec<u8> {
        match self.read(at, file).await {
            (LooseRead::Read, bytes) => bytes,
            other => panic!("{}'s bytes: {other:?}", file.key),
        }
    }

    async fn piped(&self, at: &LooseAt, file: &LooseFile, steps: &[PipeStep]) -> PipeRun {
        self.piped_with(at, file, steps, &[]).await
    }

    /// [`Self::piped`] with `commands`, the saved command steps.
    async fn piped_with(
        &self,
        at: &LooseAt,
        file: &LooseFile,
        steps: &[PipeStep],
        commands: &[CommandStep],
    ) -> PipeRun {
        knobas_app::commands::sources::loose_piped_inner(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            loose("yard", at, file),
            steps,
            commands,
        )
        .await
        .expect("the pipeline runs")
    }

    /// *Download* of `file`, what `steps` gave, into `dir`.
    async fn save(
        &self,
        at: &LooseAt,
        file: &LooseFile,
        steps: &[PipeStep],
        name: Option<&str>,
        version: Option<u32>,
        dir: &std::path::Path,
    ) -> Result<std::path::PathBuf, knobas_app::IpcError> {
        knobas_app::commands::sources::loose_piped_save_inner(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            loose("yard", at, file),
            steps,
            &[],
            name,
            version,
            dir,
        )
        .await
    }

    /// How many byte reads the fixture was asked so far, as its kept memory
    /// counts them.
    async fn asked(&self) -> u64 {
        self.counted("loose-asks").await
    }

    /// How many asks the fixture counted under `name` so far in its kept
    /// memory: `loose-asks` for its byte reads, `page-asks` for its page's
    /// views (#2942).
    pub(crate) async fn counted(&self, name: &str) -> u64 {
        let kept = knobas_app::sources::crud::reachable_transitions(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            &format!("yard:kept:get {name}"),
        )
        .await
        .expect("the script runs");
        match kept.as_slice() {
            [n] if n == "none" => 0,
            [n] => n.parse().expect("a count"),
            other => panic!("one answer: {other:?}"),
        }
    }

    /// One sync of the yard into the mirror.
    async fn sync(&self) {
        let mut conn = self.pool.acquire().await.unwrap();
        knobas_sync::run_from_stored_cursor(&mut conn, &self.pool, self.built.as_ref())
            .await
            .expect("the yard syncs");
    }

    /// A transfer the yard holds failed at noon, as its page lists it.
    async fn failed(&self) -> String {
        self.view(&PageAddress::new(PAGE, ""))
            .await
            .every_block()
            .into_iter()
            .find_map(|block| match block {
                Block::Table { rows, .. } => rows
                    .iter()
                    .find(|row| {
                        serde_json::to_string(&row.cells.first())
                            .is_ok_and(|cell| cell.contains("\"failed\""))
                    })
                    .map(|row| row.key.clone()),
                _ => None,
            })
            .expect("the yard holds a failed transfer at noon")
    }
}

/// A loose file as the commands ask for it.
fn loose<'a>(source_id: &'a str, at: &'a LooseAt, file: &'a LooseFile) -> LooseRef<'a> {
    LooseRef {
        source_id,
        at,
        file,
    }
}

pub(crate) fn messages_tab(key: &str) -> PageAddress {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec!["messages".into()]);
    address
}

/// The transfer's *Messages* tab names its five messages and not a byte of
/// any, and the answer the page holds for it, in `sync.held_read`, holds
/// their names and sizes and none of their content.
#[tokio::test]
async fn the_messages_tab_names_five_loose_files_and_holds_no_content() {
    let y = yard("loose-files-view").await;
    let key = y.transfer().await;
    let view = y.view(&messages_tab(&key)).await;
    let files: Vec<(String, Option<u64>)> = view
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::FileList { files, .. } => Some(
                files
                    .iter()
                    .map(|entry| (entry.file.path.clone(), entry.file.size))
                    .collect(),
            ),
            _ => None,
        })
        .expect("a file list");
    let names: Vec<&str> = files
        .iter()
        .map(|(path, _)| path.rsplit('/').next().unwrap_or_default())
        .collect();
    assert_eq!(
        names,
        [
            "statusIn",
            "ordersOut",
            "invoiceOut",
            "desadvOut",
            "statusIn"
        ]
    );

    let held: Vec<String> = sqlx::query_scalar(
        "select answer::text from sync.held_read where source_id = 'yard' and answer::text like '%file_list%'",
    )
    .fetch_all(&y.pool)
    .await
    .unwrap();
    let [held] = held.as_slice() else {
        panic!("the tab's answer is held once: {held:?}");
    };
    assert!(held.contains("/statusIn") && held.contains("213"), "{held}");
    for content in ["delivered", "Müller", "JVBERi0", "EDI_DC40", "INV-0042"] {
        assert!(
            !held.contains(content),
            "the held read keeps {content:?}: {held}"
        );
    }
}

/// The byte read answers a message's bytes through the app, and the real
/// pipeline, gunzip then jq, gives the gzip message's JSON field.
#[tokio::test]
async fn a_message_s_bytes_are_read_and_a_real_chain_decodes_them() {
    let y = yard("loose-files-bytes").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let file = y.file(&key, "m1").await;
    let gzip = y.bytes(&at, &file).await;
    assert_eq!((gzip.len(), &gzip[..2]), (213, &[0x1f, 0x8b][..]));

    let run = y
        .piped(
            &at,
            &file,
            &[
                PipeStep::Gunzip,
                PipeStep::Jq {
                    filter: ".shipment.status".to_owned(),
                },
            ],
        )
        .await;
    match run {
        PipeRun::Done {
            output: PipeOutput::Text { text },
            ..
        } => assert_eq!(text.trim(), "\"delivered\""),
        other => panic!("the chain ran: {other:?}"),
    }
}

/// *Compare with before* (#2848): the message written again names the one it
/// follows, and gunzip, run through the app on both as on any loose file,
/// gives the two JSON texts the viewer's diff is made from: the same
/// shipment, its `status` changed.
#[tokio::test]
async fn gunzip_on_a_message_and_the_one_it_follows_gives_the_two_texts_compared() {
    let y = yard("loose-files-compare").await;
    let key = y.transfer().await;
    let address = messages_tab(&key);
    let files: Vec<knobas_source::view::LooseFile> = y
        .view(&address)
        .await
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::FileList { files, .. } => {
                Some(files.iter().map(|entry| entry.file.clone()).collect())
            }
            _ => None,
        })
        .expect("a file list");
    let after = files
        .iter()
        .find(|file| file.follows.is_some())
        .expect("a message written again");
    let before = files
        .iter()
        .find(|file| Some(&file.key) == after.follows.as_ref())
        .expect("the one it follows, in the same list");
    assert_eq!(before.path, after.path, "one variable written twice");

    let at = LooseAt::Page(address);
    let mut texts = Vec::new();
    for file in [before, after] {
        match y.piped(&at, file, &[PipeStep::Gunzip]).await {
            PipeRun::Done {
                output: PipeOutput::Text { text },
                ..
            } => texts.push(serde_json::from_str::<serde_json::Value>(&text).expect("JSON")),
            other => panic!("gunzip on {}: {other:?}", file.key),
        }
    }
    let [before, after] = texts.as_slice() else {
        unreachable!()
    };
    assert_eq!(before["shipment"]["status"], "delivered");
    assert_eq!(after["shipment"]["status"], "returned");
    let mut same = after.clone();
    same["shipment"]["status"] = before["shipment"]["status"].clone();
    assert_eq!(&same, before, "the status is the one change");
}

/// A key the view did not name is the adapter's refusal, said as an error.
#[tokio::test]
async fn a_key_no_view_named_is_refused() {
    let y = yard("loose-files-refused").await;
    let key = y.transfer().await;
    let mut file = y.file(&key, "m1").await;
    file.key = "elsewhere-m1".into();
    let at = LooseAt::Page(messages_tab(&key));
    let error = knobas_app::commands::sources::loose_bytes_inner(
        &y.pool,
        &y.secrets,
        &y.registry,
        &y.live,
        loose("yard", &at, &file),
    )
    .await
    .expect_err("no such message");
    assert!(error.message.contains("wrote no message"), "{error:?}");
}

/// A failed transfer's three more messages (#2843), each read through the
/// app's command: one past the fixture's own limit is too large with its
/// size and no cap of knobas', since the source refused it; one never kept
/// is no longer there; and the one the fixture kept as an item is no longer
/// there before a sync brings that item into the mirror, and after it is
/// answered from the item's payload, with when it was kept.
#[tokio::test]
async fn a_message_too_large_gone_or_kept_says_so() {
    let y = yard("loose-files-outcomes").await;
    let transfer = y.failed().await;
    let at = LooseAt::Page(messages_tab(&transfer));

    let big = y.file(&transfer, "big").await;
    assert_eq!(
        y.read(&at, &big).await,
        (
            LooseRead::TooLarge {
                size: Some(3 * 1024 * 1024),
                cap: None
            },
            Vec::new()
        )
    );
    let gone = y.file(&transfer, "gone").await;
    assert_eq!(y.read(&at, &gone).await, (LooseRead::Gone, Vec::new()));

    let kept = y.file(&transfer, "kept").await;
    assert!(
        kept.item.is_some(),
        "it names the item it is kept as: {kept:?}"
    );
    assert_eq!(
        y.read(&at, &kept).await,
        (LooseRead::Gone, Vec::new()),
        "the mirror holds no item yet, so nothing is handed"
    );
    y.sync().await;
    let (read, bytes) = y.read(&at, &kept).await;
    let LooseRead::Kept { at: kept_at } = read else {
        panic!("answered from the payload: {read:?}");
    };
    assert!(
        chrono::DateTime::parse_from_rfc3339(&kept_at).is_ok(),
        "{kept_at}"
    );
    assert_eq!(Some(bytes.len() as u64), kept.size);
    assert!(
        String::from_utf8_lossy(&bytes).contains(&format!("transfer=\"{transfer}\"")),
        "the kept message's own bytes"
    );
}

/// Over knobas' cap of 50 MiB by the size its view gave, a loose file is too
/// large, said with that cap, and the fixture is never asked.
#[tokio::test]
async fn a_loose_file_over_the_cap_is_too_large_without_asking() {
    let y = yard("loose-files-cap").await;
    let key = y.transfer().await;
    let mut file = y.file(&key, "m1").await;
    let size = 60 * 1024 * 1024;
    file.size = Some(size);
    let before = y.asked().await;
    assert_eq!(
        y.read(&LooseAt::Page(messages_tab(&key)), &file).await,
        (
            LooseRead::TooLarge {
                size: Some(size),
                cap: Some(knobas_source::view::BYTES_CAP)
            },
            Vec::new()
        )
    );
    assert_eq!(y.asked().await, before, "the fixture was not asked");
}

/// A command step that logs each run to `log`, a line each, and passes its
/// input on: how many times a chain ran, as a person's own command would
/// show it.
fn counting(log: &std::path::Path) -> CommandStep {
    CommandStep {
        id: "count".into(),
        name: "Count".into(),
        command: format!("sh -c \"echo ran >> {}; cat\"", log.display()),
        timeout_secs: 10,
    }
}

fn runs(log: &std::path::Path) -> usize {
    std::fs::read_to_string(log).map_or(0, |text| text.lines().count())
}

/// **Read once a session where it never changes** (#2844, ADR-0032): the
/// gzip message, which the fixture marks as never changing, opened twice
/// asks the fixture once, and the same chain over it run twice runs once,
/// both answered alike.
#[tokio::test]
async fn a_never_changing_message_is_read_once_and_its_chain_run_once() {
    let y = yard("loose-files-kept-once").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let file = y.file(&key, "m1").await;
    assert!(file.unchanging, "{file:?}");
    let first = y.bytes(&at, &file).await;
    assert_eq!(y.bytes(&at, &file).await, first);
    assert_eq!(
        y.asked().await,
        1,
        "a second press asks the fixture nothing"
    );

    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("ran");
    let steps = [PipeStep::Gunzip, PipeStep::Command { id: "count".into() }];
    let commands = [counting(&log)];
    let once = y.piped_with(&at, &file, &steps, &commands).await;
    assert!(matches!(once, PipeRun::Done { .. }), "{once:?}");
    assert_eq!(y.piped_with(&at, &file, &steps, &commands).await, once);
    assert_eq!(runs(&log), 1, "the chain's result was kept");
    assert_eq!(y.asked().await, 1, "the chain ran over the kept bytes");
}

/// **A picture is read once a session** (spec #2857, #2866): a running
/// transfer's *Diagram* tab names its flow's picture and carries no byte of
/// it, its view read again and again, as the watch reads it, asks the
/// fixture for none, nor does its *Variables* tab, and its bytes, read when the tab is opened, are the
/// read cache's from then on, opened again and opened on another transfer of
/// the flow, which names the same picture.
#[tokio::test]
async fn a_picture_is_read_once_a_session_and_by_no_watch_read() {
    let y = yard("loose-files-picture").await;
    let rows: Vec<(String, String)> = y
        .view(&PageAddress::new(PAGE, ""))
        .await
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(
                rows.iter()
                    .map(|row| (row.key.clone(), serde_json::to_string(&row.cells).unwrap()))
                    .collect(),
            ),
            _ => None,
        })
        .expect("the yard's table");
    let diagram = |key: &str| {
        let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
        address.state.insert("tab".into(), vec!["diagram".into()]);
        address
    };
    let picture = |view: &knobas_source::view::SourceView| match view.every_block().last() {
        Some(Block::Picture { file, .. }) => file.clone(),
        other => panic!("a picture: {other:?}"),
    };
    let flow = |(_, cells): &(String, String)| {
        ["Discharge", "Load", "Restow", "Count", "Tally"]
            .into_iter()
            .find(|flow| cells.contains(flow))
            .expect("a row names its flow")
    };
    let running = rows
        .iter()
        .find(|(_, cells)| cells.contains("\"running\""))
        .expect("something runs at noon");
    // *Variables* holds messages by their names and addresses alone.
    let mut variables = PageAddress::new(PAGE, format!("transfer/{}", running.0));
    let on = vec!["variables".to_owned()];
    variables.state.insert("tab".into(), on);
    for _ in 0..3 {
        let view = y.view(&variables).await;
        assert!(
            matches!(view.every_block().last(), Some(Block::ValuesByStep { .. })),
            "{view:?}"
        );
    }
    assert_eq!(y.asked().await, 0, "a read of Variables reads no byte");

    let address = diagram(&running.0);
    let file = picture(&y.view(&address).await);
    assert!(file.unchanging, "{file:?}");
    for _ in 0..3 {
        y.view(&address).await;
    }
    assert_eq!(y.asked().await, 0, "a read of the view reads no byte");

    let at = LooseAt::Page(address.clone());
    let bytes = y.bytes(&at, &file).await;
    assert!(bytes.starts_with(b"\x89PNG"), "the picture's bytes");
    assert_eq!(y.asked().await, 1);
    y.view(&address).await;
    assert_eq!(y.bytes(&at, &file).await, bytes);
    let other = rows
        .iter()
        .find(|row| row.0 != running.0 && flow(row) == flow(running))
        .expect("another transfer of the flow");
    let address = diagram(&other.0);
    let same = picture(&y.view(&address).await);
    assert_eq!(y.bytes(&LooseAt::Page(address), &same).await, bytes);
    assert_eq!(
        y.asked().await,
        1,
        "opened again, the fixture is asked nothing"
    );
}

/// **The model dialog reads its picture once** (spec #2939, #2949): every
/// tab of a transfer names its picture as a dialog, the same picture under
/// the same key. Opened on *Trace*, its bytes are read; opened on
/// *Messages*, then on *Variables*, the fixture is asked for none.
#[tokio::test]
async fn the_model_dialog_opened_on_a_second_tab_asks_the_fixture_for_no_bytes() {
    let y = yard("loose-files-model").await;
    let transfer = y.transfer().await;
    let on = |tab: &str| {
        let mut address = PageAddress::new(PAGE, format!("transfer/{transfer}"));
        address.state.insert("tab".into(), vec![tab.to_owned()]);
        address
    };
    let dialog = |view: &knobas_source::view::SourceView| {
        view.every_block()
            .into_iter()
            .find_map(|block| match block {
                Block::Picture {
                    file,
                    dialog: Some(words),
                    ..
                } => Some((file.clone(), words.clone())),
                _ => None,
            })
            .expect("a picture drawn as a dialog")
    };
    let (file, words) = dialog(&y.view(&on("trace")).await);
    assert_eq!(words, "Model");
    let bytes = y.bytes(&LooseAt::Page(on("trace")), &file).await;
    assert!(bytes.starts_with(b"\x89PNG"), "the picture's bytes");
    assert_eq!(y.asked().await, 1);
    for tab in ["messages", "variables"] {
        let (same, _) = dialog(&y.view(&on(tab)).await);
        assert_eq!(same.key, file.key, "{tab}");
        assert_eq!(
            y.bytes(&LooseAt::Page(on(tab)), &same).await,
            bytes,
            "{tab}"
        );
    }
    assert_eq!(
        y.asked().await,
        1,
        "opened on another tab, the fixture is asked nothing"
    );
}

/// A message the fixture marks as may-change (the IDoc) is asked for on
/// each press, and its chain runs on each, whatever an earlier press on
/// the same key was marked.
#[tokio::test]
async fn a_message_that_may_change_is_read_on_each_press() {
    let y = yard("loose-files-may-change").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let file = y.file(&key, "m4").await;
    assert!(!file.unchanging, "{file:?}");
    y.bytes(&at, &file).await;
    y.bytes(&at, &file).await;
    assert_eq!(y.asked().await, 2);

    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("ran");
    let steps = [PipeStep::Command { id: "count".into() }];
    let commands = [counting(&log)];
    y.piped_with(&at, &file, &steps, &commands).await;
    y.piped_with(&at, &file, &steps, &commands).await;
    assert_eq!(runs(&log), 2);
    assert_eq!(y.asked().await, 4);

    // The mark is the view's at each press: the may-change reads kept
    // nothing a press on it marked unchanging could be answered with, and
    // what that press kept answers no later press marked may-change.
    let marked = LooseFile {
        unchanging: true,
        ..file.clone()
    };
    y.bytes(&at, &marked).await;
    assert_eq!(y.asked().await, 5, "nothing was kept to answer it");
    y.bytes(&at, &file).await;
    assert_eq!(y.asked().await, 6, "a may-change press is asked again");
}

/// The kept bytes go with the built source (ADR-0032): a changed config
/// builds it anew, and the next press asks the fixture again.
#[tokio::test]
async fn a_changed_config_drops_what_was_kept() {
    let y = yard("loose-files-config").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let file = y.file(&key, "m1").await;
    y.bytes(&at, &file).await;
    y.bytes(&at, &file).await;
    assert_eq!(y.asked().await, 1);
    sqlx::query(
        "update knobas.source_config set config = config || '{\"walks\": false}' where id = 'yard'",
    )
    .execute(&y.pool)
    .await
    .unwrap();
    let before = y.asked().await;
    y.bytes(&at, &file).await;
    assert_eq!(y.asked().await, before + 1, "the rebuilt source is asked");
}

/// A folder for a test's *Download*, outside the temp folder: a saved message
/// is decoded data on disk, which
/// [`after_a_decode_nothing_of_the_message_is_on_disk`] looks for there while
/// the other tests run.
fn downloads() -> tempfile::TempDir {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap()
}

/// Every file under `dir`, to `depth` folders down, with when it was last
/// written, as the file system says.
fn files_in(
    dir: &std::path::Path,
    depth: u8,
) -> std::collections::HashMap<std::path::PathBuf, Option<std::time::SystemTime>> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return std::collections::HashMap::new();
    };
    let mut found = std::collections::HashMap::new();
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() && depth > 0 {
            found.extend(files_in(&entry.path(), depth - 1));
        } else if meta.is_file() {
            found.insert(entry.path(), meta.modified().ok());
        }
    }
    found
}

/// Every file under `dir`, to `depth` folders down, that `before` did not
/// hold as it is now: new since, or written again. Two listings compared, so
/// no clock is read (#2924).
fn written_since(
    before: &std::collections::HashMap<std::path::PathBuf, Option<std::time::SystemTime>>,
    dir: &std::path::Path,
    depth: u8,
) -> Vec<std::path::PathBuf> {
    files_in(dir, depth)
        .into_iter()
        .filter(|(path, written)| before.get(path) != Some(written))
        .map(|(path, _)| path)
        .collect()
}

/// **Nothing decoded rests** (ADR-0069, #2844): after the gzip message is
/// read and decoded (gunzip, then jq), no file written under the profile's
/// store or the temp folder since holds its bytes or what they decode to,
/// nor does the page's held read. The scan reads files written since the
/// test started (new, or changed from the listing it took first), four
/// folders deep, but for components (`.wasm`, `.cwasm`,
/// or anything that starts as one): the fixture's own build carries its
/// messages' bytes, and every test that installs it writes one.
#[tokio::test]
async fn after_a_decode_nothing_of_the_message_is_on_disk() {
    let before = files_in(&std::env::temp_dir(), 4);
    let y = yard("loose-files-nothing-rests").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let file = y.file(&key, "m1").await;
    let gzip = y.bytes(&at, &file).await;
    let run = y
        .piped(
            &at,
            &file,
            &[
                PipeStep::Gunzip,
                PipeStep::Jq {
                    filter: ".shipment.id".to_owned(),
                },
            ],
        )
        .await;
    assert!(matches!(run, PipeRun::Done { .. }), "{run:?}");

    let marks: [&[u8]; 3] = [&gzip[..64], b"SHP-20261201-0042", b"Nordhafen Feeder"];
    for dir in [y.store.path(), std::env::temp_dir().as_path()] {
        for path in written_since(&before, dir, 4) {
            let component = path
                .extension()
                .is_some_and(|ending| ending == "wasm" || ending == "cwasm");
            // A headless Chrome beside the tests (`just shot`, the perf
            // probes) caches the fake front's script, which carries the same
            // messages.
            let browser = path.components().any(|part| {
                let name = part.as_os_str().to_string_lossy();
                name.starts_with("knobas-shot-") || name.starts_with("knobas-perf-")
            });
            // A vitest run beside them (another worktree's gate) writes each
            // module it transforms, the fake front's too, under a random
            // folder's `client`, named by a SHA-1.
            let vitest = path.parent().is_some_and(|dir| dir.ends_with("client"))
                && path.file_name().is_some_and(|name| {
                    name.len() == 40
                        && name
                            .to_string_lossy()
                            .bytes()
                            .all(|b| b.is_ascii_hexdigit())
                });
            if component || browser || vitest {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            // A component on its way in, such as another test's install
            // spooling the fixture under a name with no ending, or compiled
            // (wasmtime's `.cwasm` is an ELF file).
            if bytes.starts_with(b"\0asm") || bytes.starts_with(b"\x7fELF") {
                continue;
            }
            for mark in marks {
                assert!(
                    !bytes.windows(mark.len()).any(|w| w == mark),
                    "{} holds the message",
                    path.display()
                );
            }
        }
    }
    let held: Vec<String> = sqlx::query_scalar("select answer::text from sync.held_read")
        .fetch_all(&y.pool)
        .await
        .unwrap();
    assert!(
        held.iter().all(|answer| !answer.contains("SHP-20261201")),
        "{held:?}"
    );
}

/// *Download* (#2849): what gunzip gave the gzip message is saved under the
/// message's name, which has no ending and gets none, since gunzip says
/// nothing of what it unwraps (#2891), and a second press takes a free name
/// beside it. The decoded JSON is what lands. A name given, as the value
/// viewer gives its own (#2845), is the one used.
#[tokio::test]
async fn download_saves_what_the_chain_gave_under_the_message_s_name() {
    let y = yard("loose-files-download").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let downloads = downloads();
    let m1 = y.file(&key, "m1").await;
    let save = async |name: Option<&str>| {
        y.save(&at, &m1, &[PipeStep::Gunzip], name, None, downloads.path())
            .await
            .expect("the run is saved")
    };
    let first = save(None).await;
    assert_eq!(first, downloads.path().join("statusIn"));
    assert_eq!(save(None).await, downloads.path().join("statusIn (1)"));
    assert_eq!(
        save(Some("shipment-statusIn.json")).await,
        downloads.path().join("shipment-statusIn.json")
    );
    let saved = std::fs::read_to_string(&first).unwrap();
    let json: serde_json::Value = serde_json::from_str(&saved).expect("JSON was saved");
    assert_eq!(json["shipment"]["status"], "delivered");
}

/// Two files at one path save apart whether or not one follows the other
/// (spec #2838, its comments of 2026-12-10, #2891): the first, `version` 1,
/// keeps the plain name and the second takes `-2`, with no free-name fallback
/// to tell them apart. With no chain the content type's ending comes after
/// the count where the view named one, and none where it did not; a chain
/// that gives an ending gives its own.
#[tokio::test]
async fn download_counts_a_file_by_its_path_and_ends_it_by_its_type() {
    let y = yard("loose-files-download-again").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let (m1, m5) = (y.file(&key, "m1").await, y.file(&key, "m5").await);
    assert_eq!(m1.path, m5.path, "both versions share one path");
    let jq = [
        PipeStep::Gunzip,
        PipeStep::Jq {
            filter: ".shipment".to_owned(),
        },
    ];
    for (content_type, steps, want) in [
        (None, &[][..], ["orderXml", "orderXml-2"]),
        (
            Some("application/xml"),
            &[],
            ["orderXml.xml", "orderXml-2.xml"],
        ),
        (
            Some("application/gzip"),
            &[PipeStep::Gunzip],
            ["orderXml", "orderXml-2"],
        ),
        (
            Some("application/gzip"),
            &jq,
            ["orderXml.json", "orderXml-2.json"],
        ),
    ] {
        let downloads = downloads();
        let mut saved = Vec::new();
        for (file, version) in [(&m1, 1), (&m5, 2)] {
            let file = LooseFile {
                path: "Shipping/orderXml".into(),
                content_type: content_type.map(str::to_owned),
                follows: None,
                ..file.clone()
            };
            let path = y
                .save(&at, &file, steps, None, Some(version), downloads.path())
                .await
                .unwrap_or_else(|error| panic!("{} is saved: {error:?}", file.key));
            saved.push(path.file_name().unwrap().to_string_lossy().into_owned());
        }
        assert_eq!(saved, want, "{content_type:?} through {steps:?}");
    }
}

/// *Download* of a message whose type the source learned from its bytes
/// (#2891): `invoiceOut` as the view names it after the read is
/// `invoiceOut.xml`.
#[tokio::test]
async fn download_ends_a_message_in_the_type_its_read_told() {
    let y = yard("loose-files-download-typed").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let downloads = downloads();
    let before = y.file(&key, "m3").await;
    assert_eq!(before.content_type, None);
    let xml = y.bytes(&at, &before).await;
    let after = y.file(&key, "m3").await;
    let saved = y
        .save(&at, &after, &[], None, Some(1), downloads.path())
        .await
        .expect("the message is saved");
    assert_eq!(saved, downloads.path().join("invoiceOut.xml"));
    assert_eq!(std::fs::read(&saved).unwrap(), xml);
}

/// A chain that fails saves nothing and says which step failed and why.
#[tokio::test]
async fn download_of_a_failed_chain_saves_nothing_and_says_why() {
    let y = yard("loose-files-download-failed").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let downloads = downloads();
    // The EDIFACT message is no gzip.
    let m2 = y.file(&key, "m2").await;
    let error = y
        .save(&at, &m2, &[PipeStep::Gunzip], None, None, downloads.path())
        .await
        .expect_err("a failed run is refused");
    assert!(
        error.message.starts_with("step 1, gunzip, failed:"),
        "{error:?}"
    );
    assert_eq!(std::fs::read_dir(downloads.path()).unwrap().count(), 0);
}

/// The value viewer inside a message (#2845, ADR-0059): `Take` cuts the XML
/// message's attachment out of the bytes the backend reads itself, and
/// base64 decode gives a PDF's bytes. The web view names the byte range,
/// never the value.
#[tokio::test]
async fn take_and_base64_on_the_xml_message_s_value_give_a_pdf() {
    let y = yard("loose-files-value").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let message = y.file(&key, "m3").await;
    let xml = y.bytes(&at, &message).await;
    let open = b"type=\"application/pdf\">";
    let from = xml
        .windows(open.len())
        .position(|w| w == open)
        .expect("the attachment's start tag")
        + open.len();
    let to = from
        + xml[from..]
            .iter()
            .position(|b| *b == b'<')
            .expect("the attachment's end tag");

    let run = y
        .piped(
            &at,
            &message,
            &[
                PipeStep::Take {
                    from: from as u64,
                    to: to as u64,
                    read: knobas_app::file_pipeline::TakeAs::XmlText,
                },
                PipeStep::Base64Decode,
            ],
        )
        .await;
    // The fixture's PDF is written in ASCII alone, so the run answers it as
    // text; a PDF with binary bytes would come as bytes. Either is the PDF.
    let pdf = match run {
        PipeRun::Done {
            output: PipeOutput::Text { text },
            ..
        } => text.into_bytes(),
        PipeRun::Done {
            output: PipeOutput::Bytes { base64, .. },
            ..
        } => {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(base64)
                .expect("the output's base64")
        }
        other => panic!("the chain ran: {other:?}"),
    };
    assert!(
        pdf.starts_with(b"%PDF-1.4"),
        "{:?}",
        String::from_utf8_lossy(&pdf[..16.min(pdf.len())])
    );
    assert!(
        pdf.ends_with(b"%%EOF\n"),
        "{}",
        String::from_utf8_lossy(&pdf)
    );
}

/// An XPath step on a message (#2901): the chain a saved default holds,
/// `//attachment/text()` then base64 decode, takes the invoice's attachment
/// out of the bytes the backend reads itself and gives the PDF, under the
/// message's name with no XML ending; the attachment's element comes out as
/// XML, named so.
#[tokio::test]
async fn an_xpath_step_on_the_xml_message_takes_its_attachment_out() {
    let y = yard("loose-files-xpath").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let message = y.file(&key, "m3").await;
    let xpath = |expression: &str| PipeStep::Xpath {
        expression: expression.to_owned(),
    };

    let run = y
        .piped(
            &at,
            &message,
            &[xpath("//attachment/text()"), PipeStep::Base64Decode],
        )
        .await;
    let PipeRun::Done {
        name,
        output: PipeOutput::Text { text },
    } = run
    else {
        panic!("the chain ran, and the fixture's PDF is ASCII: {run:?}");
    };
    assert!(
        text.starts_with("%PDF-1.4") && text.ends_with("%%EOF\n"),
        "{text}"
    );
    assert_eq!(name, message.path);

    let run = y
        .piped(&at, &message, &[xpath("/invoice/attachment")])
        .await;
    let PipeRun::Done {
        name,
        output: PipeOutput::Text { text },
    } = run
    else {
        panic!("the element: {run:?}");
    };
    assert!(
        text.starts_with("<attachment name=\"invoice-0042.pdf\" type=\"application/pdf\">JVBERi0"),
        "{text}"
    );
    assert_eq!(name, format!("{}.xml", message.path));
}
