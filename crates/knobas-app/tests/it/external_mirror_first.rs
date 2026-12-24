//! **An external source's pages draw from the mirror first** (#2677, spec
//! #2638, ADR-0042): the fixture installed as a code host, synced, and its
//! pages opened through `sources::crud::shown`, as a page asks. A pull
//! request never read draws from its record, said to be from the last sync,
//! and the source's read lands over it; the repository's branches and
//! commits draw from the records under it. The pull request's read leaves a
//! note per changed file, and the follow-up keeps each file's diff, so a
//! press on *Files* is answered without a request. A page the component
//! draws nothing for waits for the source, as before.

use std::sync::{Arc, Mutex};

use knobas_app::sources::Registry;
use knobas_app::sources::live::{LiveSources, ShownView};
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::view::{Block, SourceView};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::external_adapter_install::{add_source, manifest_for, release, scratch};

/// What the stand-in was asked: method, path, body.
type Received = (String, String, serde_json::Value);

/// The installed fixture's code host `id`, synced, its instance a stand-in
/// that records what it is asked; the pool, the registry and what the
/// stand-in was asked. The manifest asks for more kept memory than the
/// default, as a code host that keeps diffs between calls does.
async fn mirrored_code_host(
    id: &str,
) -> (
    PgPool,
    Arc<dyn AdapterRegistry>,
    knobas_wasm_host::WasmAdapter,
    tempfile::TempDir,
    Arc<Mutex<Vec<Received>>>,
) {
    let (pool, connector) = scratch("mirror-first").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let artifact = crate::external_adapter_install::fixture_bytes();
    let mut manifest = manifest_for(&artifact);
    manifest["limits"]["kept_kib"] = serde_json::json!(4096);
    let (_dir, path) = release(&artifact, &manifest.to_string());
    knobas_app::sources::install::install(&pool, &registry, store.path(), &path)
        .await
        .expect("the fixture installs");
    let source = add_source(
        &pool,
        &registry,
        id,
        serde_json::json!({ "code": true, "diffs_behind": true }),
    )
    .await;
    // The declared parents, as bring-up writes them, so the sync names each
    // branch's and commit's repository (`sync.item_parent`).
    knobas_search::Searcher::declaring(pool.clone(), registry.descriptors())
        .await
        .unwrap();
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    let (url, received) = crate::external_docs::instance_server("").await;
    sqlx::query("update knobas.source_config set base_url = $1, auth_kind = 'none' where id = $2")
        .bind(&url)
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let adapter = registry
        .loaded("wasm-fixture")
        .expect("the fixture is loaded");
    (pool, Arc::new(registry), adapter, store, received)
}

/// The page of `entity` at `section`, as the shell's `entityShown` asks it.
async fn shown(
    pool: &PgPool,
    registry: &Arc<dyn AdapterRegistry>,
    live: &LiveSources,
    entity: &str,
    section: Option<&str>,
) -> ShownView {
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    knobas_app::sources::crud::shown(pool, &secrets, registry, live, entity, section)
        .await
        .expect("the page reads")
        .expect("the page draws")
}

/// The paths of the diffs the stand-in was asked for.
fn diffs_asked(received: &Mutex<Vec<Received>>) -> Vec<String> {
    received
        .lock()
        .unwrap()
        .iter()
        .filter(|(method, path, _)| method == "GET" && path.starts_with("/pulls/1/diffs/"))
        .map(|(_, path, _)| path.clone())
        .collect()
}

async fn synced_at(pool: &PgPool, entity: &str) -> chrono::DateTime<chrono::Utc> {
    sqlx::query_scalar("select synced_at from sync.item where entity_id = $1")
        .bind(entity)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The newest sync among `repo`'s record and its source's records of
/// `kind`: the fixture has one repository, so every such record is under it.
async fn newest_sync(pool: &PgPool, repo: &str, kind: &str) -> chrono::DateTime<chrono::Utc> {
    sqlx::query_scalar(
        "select max(synced_at) from sync.item
          where source_id = (select source_id from sync.item where entity_id = $1)
            and (entity_id = $1 or kind = $2)",
    )
    .bind(repo)
    .bind(kind)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn section_ids(view: &SourceView) -> Vec<&str> {
    view.sections.iter().map(|s| s.id.as_str()).collect()
}

fn texts(view: &SourceView) -> Vec<&str> {
    view.sections
        .iter()
        .flat_map(|s| &s.blocks)
        .filter_map(|block| match block {
            Block::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn row_titles(view: &SourceView) -> Vec<&str> {
    view.sections
        .iter()
        .flat_map(|s| &s.blocks)
        .filter_map(|block| match block {
            Block::Entities { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .map(|row| row.title.as_str())
        .collect()
}

/// A pull request opened for the first time draws from its record, said to
/// be from the last sync, and the source's read lands over it. That read
/// leaves a note per changed file; once the follow-ups kept both diffs, a
/// press on *Files* is answered without a request.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pull_request_draws_from_its_record_first_and_its_files_need_no_request() {
    let (pool, registry, adapter, _store, received) = mirrored_code_host("quay-pr").await;
    knobas_app::sources::pace::set_page_pace(
        &pool,
        "quay-pr",
        Some(knobas_source::page::Pace::FifteenSeconds),
    )
    .await
    .unwrap();
    let pr = "quay-pr:harbour/quay-ops#1";
    let live = LiveSources::default();
    live.hold_in(pool.clone());

    let first = shown(&pool, &registry, &live, pr, None).await;
    assert_eq!(
        first.held_at,
        Some(synced_at(&pool, pr).await),
        "said to be from the last sync"
    );
    assert_eq!(section_ids(&first.view), ["overview", "diff"]);
    assert!(
        row_titles(&first.view)
            .iter()
            .any(|t| t.contains("the last sync holds none")),
        "the description is left to the source: {:?}",
        first.view
    );
    assert!(texts(&first.view).is_empty(), "{:?}", first.view);

    live.settled().await;
    let landed = shown(&pool, &registry, &live, pr, None).await;
    assert_eq!(
        texts(&landed.view),
        ["Crane 4 reports its telemetry every minute."],
        "the source's read landed over the drawn page"
    );

    // The follow-ups run behind the read; nobody waits for them but this
    // test.
    adapter.follow_ups_settled("quay-pr").await;
    let fetched = diffs_asked(&received);
    assert_eq!(
        {
            let mut sorted = fetched.clone();
            sorted.sort();
            sorted
        },
        [
            "/pulls/1/diffs/README.md",
            "/pulls/1/diffs/telemetry/crane.toml"
        ],
        "a follow-up fetched each changed file's diff"
    );
    let asked_before_the_press = received.lock().unwrap().len();
    let files = shown(&pool, &registry, &live, pr, Some("diff")).await;
    let Some(Block::Diff { files, .. }) = files.view.sections[0].blocks.first() else {
        panic!("Files is a diff: {:?}", files.view)
    };
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["README.md", "telemetry/crane.toml"]);
    assert_eq!(
        received.lock().unwrap().len(),
        asked_before_the_press,
        "the press was answered from the kept diffs, with no request: {:?}",
        received.lock().unwrap()
    );
}

/// Without the read that leaves the notes, *Files* reads each diff: the
/// stand-in sees the requests the kept diffs spare.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_pressed_before_any_read_ask_the_instance() {
    let (pool, registry, _adapter, _store, received) = mirrored_code_host("quay-cold").await;
    let live = LiveSources::default();
    live.hold_in(pool.clone());
    let files = shown(
        &pool,
        &registry,
        &live,
        "quay-cold:harbour/quay-ops#1",
        Some("diff"),
    )
    .await;
    assert_eq!(files.held_at, None, "read now, and waited for");
    assert_eq!(
        diffs_asked(&received),
        [
            "/pulls/1/diffs/README.md",
            "/pulls/1/diffs/telemetry/crane.toml"
        ]
    );
}

/// The repository's branches and commits draw from the records under it,
/// said to be from the last sync; a survey, which the component draws
/// nothing for from the mirror, waits for the source.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn branch_and_commit_listings_draw_from_the_mirror_and_a_survey_waits() {
    let (pool, registry, _adapter, _store, _received) = mirrored_code_host("quay-list").await;
    let repo = "quay-list:harbour/quay-ops";
    let live = LiveSources::default();
    live.hold_in(pool.clone());

    let branches = shown(&pool, &registry, &live, repo, Some("branches")).await;
    assert_eq!(
        branches.held_at,
        Some(newest_sync(&pool, repo, "branch").await),
        "from the last sync among the records drawn: {branches:?}"
    );
    assert_eq!(row_titles(&branches.view), ["main", "crane-telemetry"]);
    let commits = shown(&pool, &registry, &live, repo, Some("commits")).await;
    assert_eq!(
        commits.held_at,
        Some(newest_sync(&pool, repo, "commit").await),
        "from the last sync among the records drawn: {commits:?}"
    );
    assert_eq!(
        row_titles(&commits.view),
        ["Add the quay operations handbook"]
    );

    let survey = shown(&pool, &registry, &live, "quay-list:survey-1", None).await;
    assert_eq!(survey.held_at, None, "read now, and waited for");
}
