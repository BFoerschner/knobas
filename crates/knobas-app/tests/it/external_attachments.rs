//! **Artifact and attachment bytes cross** (#2673, spec #2638): the fixture
//! installed from its manifest, a source of it synced, and the app's own
//! reads asked as the pages ask them. A run's image artifact previews in
//! the file viewer, where a source that read none said *No preview*; a
//! ticket's attachment previews, is kept once read, and *Save* streams it
//! to a file.

use base64::Engine as _;
use knobas_app::sources::Registry;
use knobas_app::sources::live::LiveSources;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

/// The fixture's PNG and PDF as they are on disk, not as the fixture says.
const CRANE_PNG: &[u8] = include_bytes!("../../../knobas-wasm-fixture/assets/crane-4.png");
const BERTH_PDF: &[u8] = include_bytes!("../../../knobas-wasm-fixture/assets/berth-manual.pdf");

/// What a page's read is handed.
struct Synced {
    pool: sqlx::PgPool,
    registry: std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
    secrets: std::sync::Arc<dyn knobas_secrets::SecretStore>,
    _store: tempfile::TempDir,
    received: std::sync::Arc<std::sync::Mutex<Vec<(String, String, serde_json::Value)>>>,
}

impl Synced {
    /// The paths of the `GET`s the instance was asked that start with
    /// `prefix`.
    fn asked(&self, prefix: &str) -> Vec<String> {
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, path, _)| method == "GET" && path.starts_with(prefix))
            .map(|(_, path, _)| path.clone())
            .collect()
    }
}

/// The installed fixture's source `quay` with `config` on a stand-in
/// instance that records what it is asked, synced there: a ticket's
/// attachment addresses are on its own instance, as a source emits them.
async fn synced(label: &str, config: serde_json::Value) -> Synced {
    use knobas_sync::scheduler::AdapterRegistry as _;
    let (pool, connector) = scratch(label).await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    add_source(&pool, &registry, "quay", config.clone()).await;
    let (url, received) = crate::external_docs::instance_server("").await;
    sqlx::query(
        "update knobas.source_config set base_url = $1, auth_kind = 'none' where id = 'quay'",
    )
    .bind(&url)
    .execute(&pool)
    .await
    .unwrap();
    let source = registry
        .build(knobas_source::instance::SourceInstance {
            id: "quay".to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour surveys".to_owned(),
            base_url: url,
            auth: None,
            secret: None,
            account: None,
            config,
        })
        .unwrap();
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    Synced {
        pool,
        registry: std::sync::Arc::new(registry),
        secrets: std::sync::Arc::new(knobas_secrets::MemoryStore::new()),
        _store: store,
        received,
    }
}

fn base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The run's image artifact previews: the file viewer's read answers the
/// PNG whole, under the media type its name gives, read live from the
/// instance each time it is asked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_s_image_artifact_previews() {
    let s = synced("artifact-bytes", serde_json::json!({})).await;
    let live = LiveSources::default();
    let read = || {
        knobas_app::commands::entity::artifact_bytes_inner(
            &s.pool,
            &s.secrets,
            &s.registry,
            &live,
            "quay:run-1",
            "crane-4.png",
        )
    };
    let shown = read()
        .await
        .expect("the read answers")
        .expect("a source that reads an artifact's bytes previews it");
    assert_eq!(shown.mime, "image/png");
    assert_eq!(shown.data, base64(CRANE_PNG));
    read().await.unwrap();
    assert_eq!(
        s.asked("/artifacts/"),
        [
            "/artifacts/run-1/crane-4.png",
            "/artifacts/run-1/crane-4.png"
        ],
        "read live, never kept"
    );
}

/// The ticket's attachment previews, and a second look sends nothing (an
/// attachment's address names one file, ADR-0042); *Save* streams the
/// manual into a new file named as the list names it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_ticket_s_attachment_previews_and_saves_to_a_file() {
    let s = synced("attachment-bytes", serde_json::json!({ "tickets": true })).await;
    let live = LiveSources::default();
    for _ in 0..2 {
        let shown = knobas_app::commands::entity::attachment_bytes_inner(
            &s.pool,
            &s.secrets,
            &s.registry,
            &live,
            "quay:BERTH-1",
            "BERTH-1-crane-4.png",
        )
        .await
        .expect("the attachment previews");
        assert_eq!(shown.mime, "image/png");
        assert_eq!(shown.data, base64(CRANE_PNG));
    }
    assert_eq!(
        s.asked("/attachments/"),
        ["/attachments/BERTH-1/crane-4.png"],
        "kept once read"
    );

    let dir = tempfile::tempdir().unwrap();
    let saved = knobas_app::commands::entity::download_attachment_inner(
        &s.pool,
        &s.secrets,
        &s.registry,
        &live,
        "quay:BERTH-1",
        "BERTH-1-berth-manual.pdf",
        dir.path(),
    )
    .await
    .expect("the attachment saves");
    let saved = std::path::Path::new(&saved);
    assert_eq!(saved.file_name().unwrap(), "berth-manual.pdf");
    assert_eq!(std::fs::read(saved).unwrap(), BERTH_PDF);
}
