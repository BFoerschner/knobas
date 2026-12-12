//! `knobas-app live-sources apply --demo --mirror-sample <id> <dir>` (#2930): a
//! mirror sample's JSONL files, one item a line in knobas' item form, written
//! into a source's mirror as a run of that source would write them. Kinds,
//! state chips and parents come from the descriptor the registry holds for
//! the source's adapter, so the tests use the mock's, whose `pr` names its
//! repository as parent and draws its `state` as a chip; nothing in the
//! loader knows either.

use std::path::Path;
use std::sync::Arc;

use knobas_app::commands::entity::get_entity_inner;
use knobas_app::live_sources;
use knobas_app::sources::live::LiveSources;
use knobas_app::sources::{NewSource, Registry, SecretInput};
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::AuthMethod;
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

struct Fixture {
    pool: PgPool,
    registry: Arc<dyn AdapterRegistry>,
    id: String,
    dir: tempfile::TempDir,
}

/// A mock source under a fresh id, and an empty folder for its sample.
async fn fixture() -> Fixture {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    let registry: Arc<dyn AdapterRegistry> = Arc::new(Registry::default());
    let id = format!(
        "sample-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..12]
    );
    let source = NewSource {
        id: id.clone(),
        adapter_kind: "mock".to_owned(),
        display_name: "A sample".to_owned(),
        base_url: "https://sample.invalid".to_owned(),
        auth_kind: AuthMethod::Pat,
        config: serde_json::json!({ "tombstone": false }),
        secret: SecretInput::of("none"),
        sync_interval_secs: 3600,
        enabled: true,
        sync_by_hand: Some(true),
    };
    live_sources::apply(&pool, &secrets, &registry, &LiveSources::default(), source)
        .await
        .unwrap();
    Fixture {
        pool,
        registry,
        id,
        dir: tempfile::tempdir().unwrap(),
    }
}

fn write(dir: &Path, file: &str, lines: &[serde_json::Value]) {
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(dir.join(file), text).unwrap();
}

/// A line in the sample's form: the adapter's key, with no source id before it.
fn item(entity: &str, kind: &str, title: &str, payload: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "entity": entity,
        "kind": kind,
        "title": title,
        "body_text": format!("{title}\nwords to find"),
        "author": null,
        "updated_at": "2026-12-11T12:37:57.000+01:00",
        "payload": payload,
        "web_url": null,
    })
}

#[tokio::test]
async fn a_sample_fills_the_mirror_drawn_as_the_adapter_declares() {
    let f = fixture().await;
    write(
        f.dir.path(),
        "repo.jsonl",
        &[item(
            "payout-service",
            "repo",
            "payout-service",
            serde_json::json!({ "name": "payout-service" }),
        )],
    );
    write(
        f.dir.path(),
        "pr.jsonl",
        &[item(
            "payout-service#42",
            "pr",
            "SEPA retry",
            serde_json::json!({ "state": "merged", "repository": { "name": "payout-service" } }),
        )],
    );

    let report =
        live_sources::load_mirror_sample(&f.pool, f.registry.as_ref(), &f.id, f.dir.path())
            .await
            .unwrap();
    assert_eq!(report.upserted, 2, "every line of every file is an item");

    let pr = get_entity_inner(
        &f.pool,
        f.registry.as_ref(),
        &format!("{}:payout-service#42", f.id),
    )
    .await
    .unwrap();
    assert_eq!(pr.row.title, "SEPA retry");
    assert_eq!(pr.row.source_id, f.id);
    assert_eq!(
        pr.row.updated_at.map(|at| at.to_rfc3339()).as_deref(),
        Some("2026-12-11T11:37:57+00:00"),
        "the line's instant, whatever offset it was written in"
    );
    assert_eq!(
        pr.row.path.as_deref(),
        Some("payout-service"),
        "the parent the descriptor declares"
    );
    let chip = pr
        .row
        .state
        .expect("the chip the descriptor's state map draws");
    assert_eq!(chip.text, "merged");
    assert_eq!(chip.tone, Some(knobas_source::Tone::Ok));
}

#[tokio::test]
async fn a_line_that_does_not_read_is_named_by_its_file_and_line() {
    let f = fixture().await;
    let good = item(
        "payout-service",
        "repo",
        "payout-service",
        serde_json::json!({ "name": "payout-service" }),
    );
    std::fs::write(
        f.dir.path().join("repo.jsonl"),
        format!("{good}\n{{\"entity\": 3}}\n"),
    )
    .unwrap();

    let error = live_sources::load_mirror_sample(&f.pool, f.registry.as_ref(), &f.id, f.dir.path())
        .await
        .unwrap_err();
    assert!(error.contains("repo.jsonl:2"), "{error}");
    let held = get_entity_inner(
        &f.pool,
        f.registry.as_ref(),
        &format!("{}:payout-service", f.id),
    )
    .await;
    assert!(held.is_err(), "a sample that does not read writes nothing");
}

#[tokio::test]
async fn a_folder_with_no_sample_is_refused() {
    let f = fixture().await;
    let error = live_sources::load_mirror_sample(&f.pool, f.registry.as_ref(), &f.id, f.dir.path())
        .await
        .unwrap_err();
    assert!(error.contains("no .jsonl file"), "{error}");
}

#[tokio::test]
async fn a_source_that_is_not_there_is_refused() {
    let f = fixture().await;
    write(
        f.dir.path(),
        "repo.jsonl",
        &[item(
            "payout-service",
            "repo",
            "payout-service",
            serde_json::json!({ "name": "payout-service" }),
        )],
    );
    let error =
        live_sources::load_mirror_sample(&f.pool, f.registry.as_ref(), "nowhere", f.dir.path())
            .await
            .unwrap_err();
    assert!(error.contains("no source \"nowhere\""), "{error}");
}
