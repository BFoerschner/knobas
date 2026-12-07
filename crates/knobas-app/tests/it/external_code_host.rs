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

// -- the stored tree (#2675) ---------------------------------------------------

const TOPIC_SHA: &str = "9b3e7d1f5a2c8e4b6d0f3a7c1e5b9d2f4a8c6e0b";

/// The installed fixture's code host, synced, its instance a stand-in that
/// records what it is asked: the pool, the source as the tree pass after a
/// run builds it.
struct Synced {
    id: String,
    pool: sqlx::PgPool,
    source: Box<dyn knobas_source::Source>,
    _store: tempfile::TempDir,
    received: std::sync::Arc<std::sync::Mutex<Vec<(String, String, serde_json::Value)>>>,
}

impl Synced {
    /// The paths of the `GET`s the stand-in was asked that start with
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

    /// The tree levels the stand-in was asked for.
    fn levels(&self) -> Vec<String> {
        self.asked("/trees/")
    }

    async fn refresh(&self) -> knobas_sync::stored_trees::Filled {
        knobas_sync::stored_trees::refresh(&self.pool, &self.id, self.source.as_ref())
            .await
            .unwrap()
    }
}

/// The installed fixture's code host `id` with `config`, synced, then moved
/// onto a stand-in instance, as the tree pass after a run and a page's read
/// build it. Each test names its own source: the tree pass runs one pass a
/// source id at a time across the process.
async fn synced_code_host(id: &str, config: serde_json::Value) -> Synced {
    use knobas_sync::scheduler::AdapterRegistry as _;
    let (pool, connector) = scratch("code-trees").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let synced = add_source(&pool, &registry, id, config.clone()).await;
    // The declared parents, as bring-up writes them, so the sync names each
    // branch's repository (`sync.item_parent`), which the tree pass plans by.
    knobas_search::Searcher::declaring(pool.clone(), registry.descriptors())
        .await
        .unwrap();
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, synced.as_ref())
        .await
        .unwrap();
    let (url, received) = crate::external_docs::instance_server("").await;
    sqlx::query("update knobas.source_config set base_url = $1, auth_kind = 'none' where id = $2")
        .bind(&url)
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let source = registry
        .build(knobas_source::instance::SourceInstance {
            id: id.to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour surveys".to_owned(),
            base_url: url,
            auth: None,
            secret: None,
            account: None,
            config,
        })
        .unwrap();
    Synced {
        id: id.to_owned(),
        pool,
        source,
        _store: store,
        received,
    }
}

/// `(branch, commit, root stored?, entries)` of every stored row of `id`.
async fn stored(pool: &sqlx::PgPool, id: &str) -> Vec<(String, String, bool, i64)> {
    sqlx::query_as(
        "select branch, commit_sha, root is not null, entries from sync.branch_tree
          where source_id = $1 order by branch",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// After the run that brought both branches in, the tree pass holds each
/// branch's tree at the commit the mirror holds, `docs/` stored once for
/// both; a pass with nothing moved reads nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_run_knobas_holds_each_moved_branch_s_tree() {
    let host = synced_code_host("quay-trees", serde_json::json!({ "code": true })).await;
    let (pool, source) = (host.pool.clone(), &host.source);
    let levels = || host.levels();
    let filled = knobas_sync::stored_trees::refresh(&pool, "quay-trees", source.as_ref())
        .await
        .unwrap();
    assert_eq!(filled.branches, 2, "{filled:?}");
    assert_eq!(
        stored(&pool, "quay-trees").await,
        [
            ("crane-telemetry".to_owned(), TOPIC_SHA.to_owned(), true, 6),
            ("main".to_owned(), MAIN_SHA.to_owned(), true, 4),
        ]
    );
    // main's top and docs/, then the topic's top and telemetry/: docs/ is
    // held by then, and not read again.
    assert_eq!(levels().len(), 4, "{:?}", levels());
    assert_eq!(
        filled.requests, 5,
        "the host's count reaches the pass: the four levels and main's README (#2680)"
    );
    let distinct: i64 =
        sqlx::query_scalar("select count(*) from sync.git_tree where source_id = 'quay-trees'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(distinct, 4);

    let again = knobas_sync::stored_trees::refresh(&pool, "quay-trees", source.as_ref())
        .await
        .unwrap();
    assert_eq!(again.branches, 0, "{again:?}");
    assert_eq!(levels().len(), 4, "a tree knobas holds is not read again");
}

// -- files for the store and for Everything (#2680) ---------------------------

/// The installed fixture's files read for *Everything* after its trees are
/// stored, as the scheduler's passes after a run read them: the pass's
/// count and the index the search reads.
async fn files_read(
    host: &Synced,
) -> (
    knobas_sync::code_files::Passed,
    knobas_sync::code_files::Files,
    tempfile::TempDir,
) {
    host.refresh().await;
    let dir = tempfile::tempdir().unwrap();
    let files = knobas_sync::code_files::Files {
        index: knobas_files::FileIndex::open(&dir.path().join("files-1")).unwrap(),
        clones: None,
    };
    let passed = knobas_sync::code_files::refresh_within(
        &host.pool,
        &host.id,
        host.source.as_ref(),
        &files,
        knobas_sync::code_files::Bounds::default(),
        u64::MAX,
        &|_| {},
    )
    .await
    .unwrap();
    (passed, files, dir)
}

/// *Everything* finds the repository by a line of its README, its file
/// shown.
async fn found_by_its_readme(host: &Synced, files: &knobas_sync::code_files::Files) {
    let answer = knobas_search::Searcher::new(host.pool.clone())
        .with_files(files.index.clone())
        .search(knobas_search::SearchQuery {
            titles: false,
            raw: "cranes".to_owned(),
            limit: 40,
            filters: knobas_search::SearchFilters::default(),
        })
        .await
        .unwrap();
    let hit = answer
        .groups
        .iter()
        .filter(|group| group.kind == "repo")
        .flat_map(|group| group.hits.iter())
        .find(|hit| hit.row.title == "harbour/quay-ops")
        .unwrap_or_else(|| panic!("the repository is found: {answer:?}"));
    let found = hit.files.as_ref().expect("found by its files");
    assert!(found.by_text >= 1, "{found:?}");
    assert_eq!(found.branch, "main");
    let shown = hit.excerpts[0].file.as_ref().expect("shown by a file");
    assert_eq!(shown.path, "README.md");
}

/// The repository's files are read from one archive, which the host
/// unpacked: no file read on its own, and a code search finds a line of
/// the README.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_fixture_s_files_are_indexed_from_its_archive() {
    let host = synced_code_host(
        "quay-archive",
        serde_json::json!({ "code": true, "tree": { "wide_files": 5 } }),
    )
    .await;
    let (passed, files, _dir) = files_read(&host).await;
    assert_eq!(
        (passed.repositories, passed.archives, passed.reads),
        (1, 1, 0),
        "{passed:?}"
    );
    assert_eq!(host.asked("/archive/"), [format!("/archive/{MAIN_SHA}")]);
    found_by_its_readme(&host, &files).await;
}
