//! **An external code host on the Code surface** (#2671, spec #2638): the
//! fixture installed from its manifest (install's role check), a source of it
//! added with `"code": true` and synced (the first sync's data check), and
//! Code's list read for the role, as `TfCode` asks it, answering the
//! fixture's repository, its two branches and its pull request.
//!
//! **File bytes cross through a host-owned sink** (#2672): the README's
//! image and its PDF through the app's byte read, kept for the session at a
//! full sha and read again at a branch, too large past the cap, and read
//! from the local clone first where it holds the commit, as for a built-in.

use knobas_app::commands::entity::list_entities_inner;
use knobas_app::sources::Registry;
use knobas_core::entity_list::{EntityFilter, EntityOrder};
use knobas_source::role::CODE_HOST;
use knobas_sync::role_check::Judged;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

/// Code's read: the rows of `kind` among the code host's fillers.
fn code(kind: &str) -> EntityFilter {
    EntityFilter {
        sources: Vec::new(),
        kinds: vec![kind.to_owned()],
        updated_within_days: None,
        context: None,
        project: None,
        order: EntityOrder::TitleAsc,
        include_deleted: false,
        reach: None,
        role: Some(CODE_HOST.to_owned()),
        parent: None,
    }
}

#[tokio::test]
async fn code_lists_the_installed_fixture_s_repository_branches_and_pull_request() {
    let (pool, connector) = scratch("code-host").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;

    let source = add_source(
        &pool,
        &registry,
        "quay",
        serde_json::json!({ "code": true }),
    )
    .await;
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    let judged = knobas_sync::role_check::load(&mut conn, "quay")
        .await
        .unwrap();
    assert_eq!(
        judged.get(CODE_HOST),
        Some(&Judged::Filled),
        "the first sync's data check filled the role: {judged:?}"
    );

    let declarations = knobas_app::sources::paths::declared_paths(&pool, &registry)
        .await
        .unwrap();
    let mut listed = Vec::new();
    for kind in ["repo", "branch", "pr"] {
        let page = list_entities_inner(&pool, &registry, &code(kind), 50, 0, &declarations)
            .await
            .unwrap();
        listed.extend(page.rows.into_iter().map(|r| (r.kind, r.entity_id)));
    }
    assert_eq!(
        listed,
        [
            ("repo".to_owned(), "quay:harbour/quay-ops".to_owned()),
            (
                "branch".to_owned(),
                "quay:harbour/quay-ops@refs/heads/crane-telemetry".to_owned()
            ),
            (
                "branch".to_owned(),
                "quay:harbour/quay-ops@refs/heads/main".to_owned()
            ),
            ("pr".to_owned(), "quay:harbour/quay-ops#1".to_owned()),
        ]
    );
}

// -- file bytes (#2672) --------------------------------------------------------

const REPO: &str = "quay:harbour/quay-ops";
const MAIN_SHA: &str = "4f1c2a9e0b7d3c5a8e6f1b2d4c7a9e0f3b5d8c1a";

/// The fixture's PNG and PDF as they are on disk, not as the fixture says.
const CRANE_PNG: &[u8] = include_bytes!("../../../knobas-wasm-fixture/assets/crane-4.png");
const BERTH_PDF: &[u8] = include_bytes!("../../../knobas-wasm-fixture/assets/berth-manual.pdf");

/// The installed fixture's code host `quay`, configured with `config` and
/// synced, its instance a stand-in that counts the raw reads it is asked
/// for; the pool, the registry, and the paths the stand-in was asked for.
async fn code_host_over_its_instance(
    config: serde_json::Value,
) -> (
    sqlx::PgPool,
    std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
    tempfile::TempDir,
    impl Fn() -> Vec<String>,
) {
    let (pool, connector) = scratch("code-bytes").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let source = add_source(&pool, &registry, "quay", config).await;
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    let (url, received) = crate::external_docs::instance_server("").await;
    sqlx::query(
        "update knobas.source_config set base_url = $1, auth_kind = 'none' where id = 'quay'",
    )
    .bind(&url)
    .execute(&pool)
    .await
    .unwrap();
    let raw = move || {
        received
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, path, _)| method == "GET" && path.starts_with("/raw/"))
            .map(|(_, path, _)| path.clone())
            .collect()
    };
    (pool, std::sync::Arc::new(registry), store, raw)
}

/// The bytes of `path` as the shell's `entityFileBytes` asks them.
async fn bytes(
    pool: &sqlx::PgPool,
    registry: &std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
    live: &knobas_app::sources::live::LiveSources,
    path: &str,
    commit: Option<&str>,
) -> Result<Vec<u8>, knobas_app::IpcError> {
    let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
        std::sync::Arc::new(knobas_secrets::MemoryStore::new());
    knobas_app::commands::entity::entity_file_bytes_inner(
        pool, &secrets, registry, live, REPO, path, commit,
    )
    .await
}

/// The README's image and the PDF it links show: the app's byte read answers
/// each file's bytes whole, at the commit the file block names and at the
/// repository's own branch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_readme_s_image_and_its_pdf_show_through_the_app_s_read() {
    let (pool, registry, _store, _raw) =
        code_host_over_its_instance(serde_json::json!({ "code": true })).await;
    let live = knobas_app::sources::live::LiveSources::default();
    let png = bytes(&pool, &registry, &live, "docs/crane-4.png", Some(MAIN_SHA))
        .await
        .expect("the image reads");
    assert_eq!(png, CRANE_PNG);
    let pdf = bytes(&pool, &registry, &live, "docs/berth-manual.pdf", None)
        .await
        .expect("the manual reads");
    assert_eq!(pdf, BERTH_PDF);
}

/// A read at a full sha is kept for the session, the component's standing
/// said with its answer; one at a branch is read again every time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_at_a_full_sha_is_kept_and_one_at_a_branch_is_read_again() {
    let (pool, registry, _store, raw) =
        code_host_over_its_instance(serde_json::json!({ "code": true })).await;
    let live = knobas_app::sources::live::LiveSources::default();
    for _ in 0..2 {
        bytes(&pool, &registry, &live, "docs/crane-4.png", Some(MAIN_SHA))
            .await
            .unwrap();
    }
    assert_eq!(raw(), [format!("/raw/{MAIN_SHA}/docs/crane-4.png")]);
    for _ in 0..2 {
        bytes(&pool, &registry, &live, "docs/crane-4.png", None)
            .await
            .unwrap();
    }
    assert_eq!(
        raw()
            .iter()
            .filter(|p| *p == "/raw/main/docs/crane-4.png")
            .count(),
        2,
        "at the branch, every look reads"
    );
}

/// A file past the cap is answered as too large, naming the cap, and the
/// component streaming it is not stopped for its memory.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_past_the_cap_is_answered_as_too_large() {
    let (pool, registry, _store, _raw) =
        code_host_over_its_instance(serde_json::json!({ "code": true, "large_file_mib": 64 }))
            .await;
    let live = knobas_app::sources::live::LiveSources::default();
    let refused = bytes(
        &pool,
        &registry,
        &live,
        "docs/hull-scan.bin",
        Some(MAIN_SHA),
    )
    .await
    .expect_err("past the cap");
    assert_eq!(
        refused.code,
        knobas_app::IpcErrorCode::Invalid,
        "{}",
        refused.message
    );
    assert!(
        refused.message.starts_with(
            "docs/hull-scan.bin is 50.1 MiB; knobas reads a file's bytes up to 50 MiB"
        ),
        "{}",
        refused.message
    );
}

/// `git -C dir <args>` with no user configuration, answering stdout.
fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// Where the repository's local clone holds the commit, the app reads the
/// file there and asks the component nothing (ADR-0041), as for a built-in.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_app_asks_its_local_clone_first() {
    let (pool, registry, _store, raw) =
        code_host_over_its_instance(serde_json::json!({ "code": true })).await;
    let clone = tempfile::tempdir().unwrap();
    git(clone.path(), &["init", "-q"]);
    std::fs::create_dir_all(clone.path().join("docs")).unwrap();
    std::fs::write(clone.path().join("docs/crane-4.png"), b"the clone's crane").unwrap();
    git(clone.path(), &["add", "."]);
    git(clone.path(), &["commit", "-q", "-m", "crane"]);
    let sha = git(clone.path(), &["rev-parse", "HEAD"]);
    knobas_app::checkout::set_override(&pool, REPO, clone.path().to_str())
        .await
        .unwrap();
    let live = knobas_app::sources::live::LiveSources::default();
    let read = bytes(&pool, &registry, &live, "docs/crane-4.png", Some(&sha))
        .await
        .expect("the clone answers");
    assert_eq!(read, b"the clone's crane");
    assert!(
        raw().is_empty(),
        "the component was asked nothing: {:?}",
        raw()
    );
}
