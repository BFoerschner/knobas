//! `knobas-adapter-check`, the binary CI runs over a real external adapter
//! (#2651): a manifest and the artifact beside it, held to install's static
//! checks under this host. It passes what install would take and fails,
//! naming the adapter and the reason, what install would refuse.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use knobas_wasm_host::{fixture_component_v1_5, manifest};

/// A folder holding the 1.5.0 fixture as `fixture.wasm` and a manifest for
/// it, as a release's two assets lie side by side. `sha256` replaces the
/// artifact's own hash when given.
fn release(name: &str, sha256: Option<&str>) -> PathBuf {
    release_of(name, sha256, &fixture_component_v1_5(), "1.5.0")
}

/// [`release`] of the component at `component`, built against `interface`.
fn release_of(name: &str, sha256: Option<&str>, component: &Path, interface: &str) -> PathBuf {
    let bytes = std::fs::read(component)
        .expect("the 1.5.0 fixture is there; `just wasm-fixture` builds it");
    let dir = std::env::temp_dir().join(format!(
        "knobas-adapter-check-{name}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fixture.wasm"), &bytes).unwrap();
    let manifest = serde_json::json!({
        "adapter_kind": "wasm-fixture",
        "adapter_version": "0.1.0",
        "interface_version": interface,
        "artifact": {
            "file": "fixture.wasm",
            "sha256": sha256.map_or_else(|| manifest::sha256(&bytes), str::to_owned),
        },
        "hosts": ["{base_url}"],
    });
    std::fs::write(dir.join("knobas-adapter.json"), manifest.to_string()).unwrap();
    dir
}

fn run(manifest: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_knobas-adapter-check"))
        .arg(manifest)
        .output()
        .expect("the binary runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn an_adapter_install_would_refuse_fails_naming_it_and_the_reason() {
    let dir = release("refused", Some(&"0".repeat(64)));
    let out = run(&dir.join("knobas-adapter.json"));
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("wasm-fixture 0.1.0 is refused: the artifact's SHA-256 is "),
        "{stderr}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// What can be told of a write's follow before a sync (#2805): a kind that
/// rests in declared states, or a run, which knobas reads one by one, is
/// named with the end it is followed to; a kind with neither is not named.
#[test]
fn a_passing_adapter_names_each_kind_a_write_is_followed_on_and_its_end() {
    let dir = release_of(
        "follows",
        None,
        &knobas_wasm_host::fixture_component(),
        &knobas_wasm_host::INTERFACE_VERSION.to_string(),
    );
    let out = run(&dir.join("knobas-adapter.json"));
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        stdout.contains(
            "kind transfer is followed after a write until it rests in done, failed, removed or aborted"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains("kind run is followed after a write until it finishes"),
        "{stdout}"
    );
    assert!(!stdout.contains("kind channel"), "{stdout}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// What the local check says of a direct action (#2877): each the
/// descriptor declares, a check or a write, as the host loads it. A
/// component built before 1.15.0 has its `direct_actions` dropped, so the
/// same declaration names none: the line is how an author sees that theirs
/// survived the load.
#[test]
fn a_passing_adapter_names_each_action_it_sends_directly() {
    let dir = release_of(
        "direct",
        None,
        &knobas_wasm_host::fixture_component(),
        &knobas_wasm_host::INTERFACE_VERSION.to_string(),
    );
    let out = run(&dir.join("knobas-adapter.json"));
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    for line in [
        "source action test_lane_settings may be sent directly, as a check that changes nothing",
        "source action save_lane_settings may be sent directly, as a write",
    ] {
        assert!(stdout.lines().any(|said| said == line), "{line}: {stdout}");
    }
    std::fs::remove_dir_all(dir).unwrap();

    let older = release_of(
        "direct-1-14",
        None,
        &knobas_wasm_host::fixture_component_v1_14(),
        "1.14.0",
    );
    let out = run(&older.join("knobas-adapter.json"));
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(!stdout.contains("directly"), "{stdout}");
    std::fs::remove_dir_all(older).unwrap();
}

/// The newest fixture as a release, and an instance of it, written as
/// `instance.json` beside the manifest: the yard's lanes on at noon, with
/// `config`'s keys added.
fn yard_release(name: &str, config: serde_json::Value) -> PathBuf {
    let dir = release_of(
        name,
        None,
        &knobas_wasm_host::fixture_component(),
        &knobas_wasm_host::INTERFACE_VERSION.to_string(),
    );
    let mut all = serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    for (key, value) in config.as_object().expect("an object") {
        all[key] = value.clone();
    }
    let instance = serde_json::json!({ "base_url": "https://yard.example", "config": all });
    std::fs::write(dir.join("instance.json"), instance.to_string()).unwrap();
    dir
}

/// `knobas-adapter-check <manifest> --views <instance>`.
fn run_views(dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_knobas-adapter-check"))
        .arg(dir.join("knobas-adapter.json"))
        .arg("--views")
        .arg(dir.join("instance.json"))
        .output()
        .expect("the binary runs")
}

/// **The local check reads the views** (spec #2870, Björn's ruling of
/// 2026-12-12 on the final review's M1): handed an instance, it walks the
/// component's pages as the battery's view clauses do, the rail's rows and
/// every tab a page head names, and holds each view it reads to them. The
/// fixture keeps them all: a lane's *Settings* tab, which stands only on the
/// address its rail row opens, is among the addresses it names.
#[test]
fn the_view_mode_passes_the_fixture_and_names_each_address_it_read() {
    let dir = yard_release("views", serde_json::json!({}));
    let out = run_views(&dir);
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(
        stdout.contains("on knobas:adapter@"),
        "the static checks still run first: {stdout}"
    );
    assert!(
        stdout.lines().any(|line| line.starts_with("view of ")
            && line.contains(r#""scope": ["reefer"]"#)
            && line.contains(r#""tab": ["settings"]"#)
            && line.ends_with("keeps the view clauses")),
        "{stdout}"
    );
    assert!(
        stdout
            .lines()
            .any(|line| line.starts_with("wasm-fixture 0.1.0's views keep the view clauses on ")),
        "{stdout}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// A view that breaks a view clause fails the check, which names the clause,
/// the address and the fault: a form whose two fields share an id and one
/// whose secret is saved by an action not declared direct (clause 46), and a
/// problem block with no heading (clause 37, one of the clauses #2805 and
/// #2852 left to the battery).
#[test]
fn the_view_mode_fails_a_view_that_breaks_a_clause_naming_the_clause_and_the_address() {
    for (breaks, said) in [
        ("form_ids", "clause 46: two fields of form "),
        (
            "secret_save_queued",
            "which the descriptor does not declare as a direct write",
        ),
        (
            "problem_heading",
            "clause 37: a problem block's heading is blank",
        ),
    ] {
        let dir = yard_release(
            &format!("views-{breaks}"),
            serde_json::json!({ "breaks_view": breaks }),
        );
        let out = run_views(&dir);
        let stderr = text(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{breaks}: {stderr}");
        assert!(
            stderr.lines().any(|line| line.contains(said)
                && line.contains(r#""tab": ["settings"]"#)
                && line.contains("page_view of ")),
            "{breaks}: {stderr}"
        );
        if breaks == "secret_save_queued" {
            assert!(stderr.contains("clause 46: "), "{stderr}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// The local check fails a view that breaks a clause 1.16.0 added (#2885),
/// naming the clause, the address and the fault, and nothing else: clause
/// 49's ask with no words, an address after on a key the page doesn't name,
/// and a queued button offering an action declared direct only; clause 50's
/// loose-file field with a blank path, and one on a form whose *Save* is
/// queued.
#[test]
fn the_view_mode_fails_a_view_that_breaks_direct_only_or_a_loose_file_field() {
    for (breaks, said) in [
        (
            "ask_blank",
            "clause 49: the save of form \"Lane settings\" has an ask with no words",
        ),
        (
            "after_key",
            "clause 49: form \"Lane settings\" names an address after that sets key \"nowhere\"",
        ),
        (
            "only_queued",
            "clause 49: an actions block offers source action \"recover_with_changes\", which the \
             descriptor declares direct only",
        ),
        (
            "loose_path_blank",
            "clause 50: loose-file field \"gateLog\" of form \"Lane settings\" names loose file \
             \"gate-log\" with a blank path",
        ),
        (
            "loose_save_queued",
            "clause 50: form \"Lane settings\" holds the loose-file field \"gateLog\" and is saved by \
             source action \"revert_lane_settings\", which the descriptor does not declare as a \
             direct write",
        ),
    ] {
        let dir = yard_release(
            &format!("views-{breaks}"),
            serde_json::json!({ "breaks_view": breaks }),
        );
        let out = run_views(&dir);
        let stderr = text(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{breaks}: {stderr}");
        // One fault for each lane's *Settings* tab, and no other.
        let faults: Vec<&str> = stderr
            .lines()
            .filter(|line| line.starts_with("  "))
            .collect();
        assert!(
            !faults.is_empty()
                && faults.iter().all(|fault| fault.contains(said)
                    && fault.contains(r#""tab": ["settings"]"#)
                    && fault.contains("page_view of ")),
            "{breaks}: {stderr}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// An action declared direct only is named as one that is never queued
/// (#2885): the fixture's *Recover*, which only its recovery form's *Save*
/// sends.
#[test]
fn a_passing_adapter_names_an_action_it_sends_only_directly() {
    let dir = release_of(
        "direct-only",
        None,
        &knobas_wasm_host::fixture_component(),
        &knobas_wasm_host::INTERFACE_VERSION.to_string(),
    );
    let out = run(&dir.join("knobas-adapter.json"));
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let line =
        "source action recover_with_changes is sent only directly, as a write, and never queued";
    assert!(stdout.lines().any(|said| said == line), "{line}: {stdout}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// An instance the check can't read fails it, naming the address it
/// couldn't read: a check that read no view passed none.
#[test]
fn the_view_mode_fails_an_instance_it_cannot_read() {
    let dir = yard_release(
        "views-unreachable",
        serde_json::json!({ "fault": "unreachable" }),
    );
    let out = run_views(&dir);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr
            .lines()
            .any(|line| line.contains("page_view of ") && line.contains(" fails: ")),
        "{stderr}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// A walk that read no view held none, so it doesn't pass: the 1.5.0
/// fixture, built before pages, declares none (the merger's review of the
/// final review's fixes, spec #2870).
#[test]
fn the_view_mode_fails_an_adapter_that_answers_no_view() {
    let dir = release("views-none", None);
    std::fs::write(
        dir.join("instance.json"),
        serde_json::json!({ "base_url": "https://yard.example" }).to_string(),
    )
    .unwrap();
    let out = run_views(&dir);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("answered no view to hold"), "{stderr}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// `--views` names a file: without one, or beside an unknown flag, the call
/// is wrong.
#[test]
fn the_view_mode_without_an_instance_is_a_wrong_call() {
    let dir = yard_release("views-usage", serde_json::json!({}));
    for args in [vec!["--views"], vec!["--view", "instance.json"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_knobas-adapter-check"))
            .arg(dir.join("knobas-adapter.json"))
            .args(&args)
            .output()
            .expect("the binary runs");
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
