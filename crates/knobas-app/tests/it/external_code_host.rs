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

// -- the stored tree (#2675) ---------------------------------------------------

const TOPIC_SHA: &str = "9b3e7d1f5a2c8e4b6d0f3a7c1e5b9d2f4a8c6e0b";

/// The installed fixture's code host, synced, its instance a stand-in that
/// records what it is asked: the pool, the source as the tree pass after a
/// run builds it, the registry the app's reads build theirs from.
struct Synced {
    id: String,
    pool: sqlx::PgPool,
    source: Box<dyn knobas_source::Source>,
    registry: std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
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

    /// `section` of `entity` as a page asks it.
    async fn shown(
        &self,
        live: &knobas_app::sources::live::LiveSources,
        entity: &str,
        section: &str,
    ) -> knobas_app::sources::live::ShownView {
        let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
            std::sync::Arc::new(knobas_secrets::MemoryStore::new());
        knobas_app::sources::crud::shown(
            &self.pool,
            &secrets,
            &self.registry,
            live,
            entity,
            Some(section),
        )
        .await
        .unwrap()
        .expect("drawn")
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
        registry: std::sync::Arc::new(registry),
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

/// A tree past the stored cap is recorded as too large, with no root, as
/// for a built-in: the row says how many entries it has.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tree_past_the_stored_cap_is_recorded_as_too_large() {
    let cap = knobas_sync::stored_trees::TREE_CAP;
    let host = synced_code_host(
        "quay-wide",
        serde_json::json!({
            "code": true,
            "tree": { "wide_files": cap },
        }),
    )
    .await;
    let (pool, source) = (host.pool.clone(), &host.source);
    let filled = knobas_sync::stored_trees::refresh(&pool, "quay-wide", source.as_ref())
        .await
        .unwrap();
    assert_eq!(filled.too_large, 2, "{filled:?}");
    let rows = stored(&pool, "quay-wide").await;
    assert!(
        rows.iter()
            .all(|(_, _, root, entries)| !root && *entries > cap as i64),
        "{rows:?}"
    );
}

/// The tree pass's time budget holds an external read as it holds a
/// built-in's: a read that never returns is dropped at the budget, its
/// instance with it, and the branches are left for the next run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_past_the_time_budget_is_dropped_and_its_branches_left() {
    let host = synced_code_host(
        "quay-spin",
        serde_json::json!({
            "code": true,
            "tree": { "spin": true },
        }),
    )
    .await;
    let (pool, source) = (host.pool.clone(), &host.source);
    let started = std::time::Instant::now();
    let filled = knobas_sync::stored_trees::refresh_within(
        &pool,
        "quay-spin",
        source.as_ref(),
        knobas_sync::stored_trees::REQUESTS_PER_RUN,
        std::time::Duration::from_millis(500),
    )
    .await
    .unwrap();
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(filled.left, 2, "{filled:?}");
    assert!(stored(&pool, "quay-spin").await.is_empty());
}

/// The request cap holds a run, not one read: a component that asks past it
/// on every branch has its first read refused at the cap, and the pass stops
/// there for this run, as on a forge's 429, rather than giving the next
/// branch a fresh 300.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_past_the_request_cap_ends_the_pass_s_run() {
    let cap = knobas_sync::stored_trees::REQUESTS_PER_RUN;
    let host = synced_code_host(
        "quay-capped",
        serde_json::json!({
            "code": true,
            "tree": { "extra_gets": cap + 5 },
            "rate_per_sec": 1000,
            "rate_burst": 1000,
        }),
    )
    .await;
    host.received.lock().unwrap().clear();
    let filled = host.refresh().await;
    assert_eq!(host.asked("/trees/extra").len(), cap as usize, "{filled:?}");
    assert_eq!(filled.left, 2, "{filled:?}");
    assert!(stored(&host.pool, "quay-capped").await.is_empty());
}

// -- drawn from the store (#2676) ----------------------------------------------

/// The fixture repository's tree page draws from the tree the pass stored,
/// as the component's own read at the same commit draws it, without waiting
/// on any request: nothing reached the instance before the page had its
/// view. Each is checked behind as a built-in's top is (ADR-0042), since the
/// fixture's section ids name no commit.
#[tokio::test]
async fn the_repository_s_tree_page_draws_from_the_store_with_no_request() {
    let host = synced_code_host(
        "quay-drawn",
        serde_json::json!({ "code": true, "view_standing": "moving" }),
    )
    .await;
    host.refresh().await;
    let repo = "quay-drawn:harbour/quay-ops";
    let live = knobas_app::sources::live::LiveSources::default();
    live.hold_in(host.pool.clone());
    let synced: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("select synced_at from sync.item where entity_id = $1")
            .bind(format!("{repo}@refs/heads/main"))
            .fetch_one(&host.pool)
            .await
            .unwrap();
    // Not even the read at the mirror's tip (`/tips/`), which draws the
    // same view as of the same sync when the store's draw fails.
    host.received.lock().unwrap().clear();
    for section in ["files", "files:docs", "paths"] {
        let shown = host.shown(&live, repo, section).await;
        assert_eq!(shown.held_at, Some(synced), "{section}: as of the sync");
        assert!(
            host.asked("/").is_empty(),
            "{section}: drawn before any request: {:?}",
            host.asked("/")
        );
        live.settled().await;
        assert_eq!(
            Some(shown.view),
            host.source.view(repo, Some(section)).await.unwrap(),
            "{section}: the store draws the source's own read"
        );
        host.received.lock().unwrap().clear();
    }
}

/// A deep link to a file finds its section by path: the repository's detail
/// carries the spellings the descriptor declares, and the section built
/// from them opens the file.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deep_link_to_a_file_opens_with_its_section_found() {
    let host = synced_code_host("quay-link", serde_json::json!({ "code": true })).await;
    let repo = "quay-link:harbour/quay-ops";
    let detail =
        knobas_app::commands::entity::get_entity_inner(&host.pool, host.registry.as_ref(), repo)
            .await
            .unwrap();
    let sections = detail
        .tree
        .expect("the repository's tree names its sections");
    assert_eq!(
        sections,
        knobas_source::view::TreeSections {
            dir: "files:".to_owned(),
            file: "file:".to_owned()
        }
    );
    let live = knobas_app::sources::live::LiveSources::default();
    let path = "docs/crane-4.png";
    let shown = host
        .shown(&live, repo, &format!("{}{path}", sections.file))
        .await;
    assert!(
        shown
            .view
            .sections
            .iter()
            .flat_map(|s| &s.blocks)
            .any(|b| matches!(
                b,
                knobas_source::view::Block::File { path: p, .. } if p == path
            )),
        "{:?}",
        shown.view
    );
    let pr = knobas_app::commands::entity::get_entity_inner(
        &host.pool,
        host.registry.as_ref(),
        "quay-link:harbour/quay-ops#1",
    )
    .await
    .unwrap();
    assert_eq!(pr.tree, None, "a kind whose view draws no tree");
}

// -- at the tip the mirror holds (#2678) ---------------------------------------

/// The names in a shown view's one tree block.
fn listed(shown: &knobas_app::sources::live::ShownView) -> Vec<String> {
    match &shown.view.sections[0].blocks[0] {
        knobas_source::view::Block::Tree { entries, .. } => {
            entries.iter().map(|e| e.name.clone()).collect()
        }
        other => panic!("a tree, got {other:?}"),
    }
}

/// A branch's folder the store does not draw is answered at the tip the
/// mirror holds, as of the sync that saw it, and checked behind; after the
/// branch moves and a run sees it, the next ask is answered at the new tip:
/// a file only that commit holds. (A section held before the move:
/// `a_read_held_before_the_branch_moved_gives_way_to_the_new_tip`.)
#[tokio::test]
async fn a_branch_s_view_is_answered_at_the_tip_the_mirror_holds() {
    const MOVED_SHA: &str = "c7d2e4f6a8b0c1d3e5f7a9b2c4d6e8f0a1b3c5d7";
    let host = synced_code_host("quay-tip", serde_json::json!({ "code": true })).await;
    let topic = "quay-tip:harbour/quay-ops@refs/heads/crane-telemetry";
    let synced = || async {
        sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
            "select synced_at from sync.item where entity_id = $1",
        )
        .bind(topic)
        .fetch_one(&host.pool)
        .await
        .unwrap()
    };
    let live = knobas_app::sources::live::LiveSources::default();
    live.hold_in(host.pool.clone());
    let shown = host.shown(&live, topic, "files:telemetry").await;
    assert_eq!(listed(&shown), ["crane.toml"]);
    assert_eq!(shown.held_at, Some(synced().await), "as of the sync");
    assert_eq!(host.asked("/tips/"), [format!("/tips/{TOPIC_SHA}")]);
    live.settled().await;

    // A run saw the branch move.
    sqlx::query(
        "update sync.item set payload = jsonb_set(payload, '{head_sha}', to_jsonb($2::text)),
                synced_at = now()
          where entity_id = $1",
    )
    .bind(topic)
    .bind(MOVED_SHA)
    .execute(&host.pool)
    .await
    .unwrap();
    let next = knobas_app::sources::live::LiveSources::default();
    next.hold_in(host.pool.clone());
    let moved = host.shown(&next, topic, "file:telemetry/hoist.toml").await;
    assert!(
        matches!(
            &moved.view.sections[0].blocks[0],
            knobas_source::view::Block::File { path, text, .. }
                if path == "telemetry/hoist.toml" && text.contains("hoist-2")
        ),
        "{:?}",
        moved.view
    );
    assert_eq!(moved.held_at, Some(synced().await));
    assert_eq!(
        host.asked("/tips/"),
        [format!("/tips/{TOPIC_SHA}"), format!("/tips/{MOVED_SHA}")]
    );
    next.settled().await;
}

/// A folder of the branch knobas held a read of before a push is answered at
/// the new tip once a run saw the push, not from that older read (#2695,
/// ADR-0042 as amended 2026-11-29); a read held after that run is drawn
/// before the tip again.
#[tokio::test]
async fn a_read_held_before_the_branch_moved_gives_way_to_the_new_tip() {
    const MOVED_SHA: &str = "c7d2e4f6a8b0c1d3e5f7a9b2c4d6e8f0a1b3c5d7";
    let host = synced_code_host("quay-held-tip", serde_json::json!({ "code": true })).await;
    let topic = "quay-held-tip:harbour/quay-ops@refs/heads/crane-telemetry";
    let held_at = || async {
        sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
            "select read_at from sync.held_read where entity_id = $1",
        )
        .bind(topic)
        .fetch_one(&host.pool)
        .await
        .unwrap()
    };
    // Read, and held by the read behind it.
    let first = knobas_app::sources::live::LiveSources::default();
    first.hold_in(host.pool.clone());
    let shown = host.shown(&first, topic, "files:telemetry").await;
    assert_eq!(listed(&shown), ["crane.toml"]);
    first.settled().await;
    let before_push = held_at().await;

    // A run saw the branch move, after that read was held.
    let synced: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "update sync.item set payload = jsonb_set(payload, '{head_sha}', to_jsonb($2::text)),
                synced_at = now()
          where entity_id = $1
          returning synced_at",
    )
    .bind(topic)
    .bind(MOVED_SHA)
    .fetch_one(&host.pool)
    .await
    .unwrap();
    assert!(before_push < synced);
    let next = knobas_app::sources::live::LiveSources::default();
    next.hold_in(host.pool.clone());
    let moved = host.shown(&next, topic, "files:telemetry").await;
    assert_eq!(
        listed(&moved),
        ["crane.toml", "hoist.toml"],
        "at the new tip"
    );
    assert_eq!(moved.held_at, Some(synced), "as of the sync that saw it");
    assert_eq!(
        host.asked("/tips/"),
        [format!("/tips/{TOPIC_SHA}"), format!("/tips/{MOVED_SHA}")]
    );
    next.settled().await;

    // The read behind it is held after that sync, so it is drawn first.
    let after_push = held_at().await;
    assert!(synced < after_push);
    let third = knobas_app::sources::live::LiveSources::default();
    third.hold_in(host.pool.clone());
    let again = host.shown(&third, topic, "files:telemetry").await;
    assert_eq!(again.held_at, Some(after_push), "the newer held read");
    assert_eq!(host.asked("/tips/").len(), 2, "no read at the tip");
    third.settled().await;
}

// -- the sections held between sessions (#2679) --------------------------------

/// After a run, the held-sections pass fills each open pull request's
/// *Files* the fixture's descriptor names, through the component's read,
/// counting its requests; a page opened after a restart draws from the held
/// read, as of when it was read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_run_each_open_pull_request_s_files_are_held_for_the_next_session() {
    let host = synced_code_host(
        "quay-held",
        serde_json::json!({ "code": true, "pulls": 3, "diff_gets": 1 }),
    )
    .await;
    let held = knobas_sync::held_sections::refresh(&host.pool, &host.id, host.source.as_ref())
        .await
        .unwrap();
    assert_eq!(
        (held.read, held.left, held.stopped_by),
        (3, 0, None),
        "{held:?}"
    );
    assert_eq!(held.requests, 3, "the component's requests, counted");
    assert_eq!(host.asked("/pulls/").len(), 3);

    let pull = "quay-held:harbour/quay-ops#2";
    let read_at: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("select read_at from sync.held_read where entity_id = $1")
            .bind(pull)
            .fetch_one(&host.pool)
            .await
            .unwrap();
    // A restart: nothing kept in memory.
    let live = knobas_app::sources::live::LiveSources::default();
    live.hold_in(host.pool.clone());
    let shown = host.shown(&live, pull, "diff").await;
    assert_eq!(shown.held_at, Some(read_at), "drawn from the held read");
    assert!(
        matches!(&shown.view.sections[0].blocks[0], knobas_source::view::Block::Diff { files, .. } if files.len() == 2),
        "{:?}",
        shown.view
    );
    live.settled().await;
}

/// The pass stops at its request cap for a component as for a built-in:
/// each read here sends two requests, so a cap of three lets two reads go
/// and leaves the third for the next run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_held_sections_pass_stops_at_its_request_cap_for_a_component() {
    let host = synced_code_host(
        "quay-held-cap",
        serde_json::json!({ "code": true, "pulls": 3, "diff_gets": 2 }),
    )
    .await;
    let held = knobas_sync::held_sections::refresh_within(
        &host.pool,
        &host.id,
        host.source.as_ref(),
        3,
        knobas_sync::held_sections::BUDGET,
        knobas_sync::held_sections::SHARE,
    )
    .await
    .unwrap();
    assert_eq!(
        (held.read, held.left, held.stopped_by),
        (2, 1, Some("requests")),
        "{held:?}"
    );
    assert_eq!(held.requests, 4);
    assert_eq!(host.asked("/pulls/").len(), 4, "what the instance saw");
}

// -- files for the store and for Everything (#2680) ---------------------------

/// The fixture's README on `main`, as its repository holds it.
const README: &str = "# Quay operations\n\nHow the harbour runs its quay cranes.\n\n![Quay crane 4](docs/crane-4.png)\n\nThe berth manual is [docs/berth-manual.pdf](docs/berth-manual.pdf).\n";

/// The README the store keeps for a repository page comes from the blob
/// read: one request for `main`'s, the default branch's, after its tree.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_readme_knobas_stores_comes_from_the_blob_read() {
    let host = synced_code_host("quay-readme", serde_json::json!({ "code": true })).await;
    let filled = host.refresh().await;
    assert_eq!(filled.blobs, 1, "{filled:?}");
    assert_eq!(
        host.asked("/raw/"),
        [format!("/raw/{MAIN_SHA}/README.md")],
        "the default branch's README, at the commit its tree was stored at"
    );
    let stored: Vec<Vec<u8>> =
        sqlx::query_scalar("select bytes from sync.git_blob where source_id = 'quay-readme'")
            .fetch_all(&host.pool)
            .await
            .unwrap();
    assert_eq!(stored, [README.as_bytes().to_vec()]);
}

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

/// A source with no archive is read a file at a time through the blob
/// read, and found all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fixture_without_the_archive_is_indexed_file_by_file() {
    let host = synced_code_host(
        "quay-no-archive",
        serde_json::json!({ "code": true, "archive": "none", "tree": { "wide_files": 5 } }),
    )
    .await;
    let (passed, files, _dir) = files_read(&host).await;
    assert_eq!((passed.repositories, passed.archives), (1, 0), "{passed:?}");
    assert_eq!(
        (passed.files, passed.reads),
        (8, 8),
        "each of the tree's files, the README, the PDF, the PNG and five wide \
         ones, read on its own: {passed:?}"
    );
    assert!(host.asked("/archive/").is_empty());
    found_by_its_readme(&host, &files).await;
}
