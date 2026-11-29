//! **An external adapter's pages in Docs** (#2442, ADR-0040): the fixture
//! component synced into the mirror and opened through the Docs reader, its
//! blocks drawn by the component at read time, its search text built by the
//! host, and its failures drawn as the source's.
//!
//! Every assertion is on a Docs read or a stored row.

use knobas_app::commands::entity::{
    docs_create_page_payload, docs_edit_section_payload, docs_page_inner, docs_search_inner,
};
use knobas_app::sources::Registry;
use knobas_source::docs::{DocBlock, Inline};
use knobas_source::instance::SourceInstance;
use knobas_sync::scheduler::AdapterRegistry;
use knobas_wasm_host::WasmAdapter;
use sqlx::PgPool;

/// What the fixture sends as a page's `body-text`.
const SENT: &str = "unindexed words the fixture sent for this page";

/// A fresh database with one fixture source synced into it through
/// `registry`; its id.
async fn synced(registry: &Registry) -> (PgPool, String) {
    synced_at(registry, "").await
}

/// [`synced`], the source's instance at `base_url`.
pub(crate) async fn synced_at(registry: &Registry, base_url: &str) -> (PgPool, String) {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let id = format!("wiki-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ($1, 'wasm-fixture', 'Harbour wiki', $2, 'none')",
    )
    .bind(&id)
    .bind(base_url)
    .execute(&pool)
    .await
    .unwrap();
    let source = registry
        .build(SourceInstance {
            id: id.clone(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour wiki".to_owned(),
            base_url: base_url.to_owned(),
            auth: None,
            secret: None,
            account: None,
            config: serde_json::json!({}),
        })
        .expect("the registry builds the fixture");
    let mut conn = knobas_db::test_util::test_connector()
        .await
        .connect()
        .await
        .unwrap();
    let run = knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    assert_eq!(
        run.upserted, 7,
        "the surveys, the pipeline, the run, two pages"
    );
    (pool, id)
}

fn last_words(blocks: &[DocBlock]) -> String {
    match blocks.last() {
        Some(DocBlock::Paragraph { text }) => match &text[..] {
            [Inline::Text { text, .. }] => text.clone(),
            other => panic!("one run of words, got {other:?}"),
        },
        other => panic!("the page ends with a paragraph, got {other:?}"),
    }
}

/// The handbook opens in Docs drawn by the component, its includes filled
/// from the mirror through the same projection: the rules' excerpt, and the
/// rules whole. Its stored search text is the host's, not what it sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_page_from_the_component_opens_in_docs_with_its_includes_filled() {
    let registry = Registry::with_external(vec![knobas_wasm_host::load_fixture()]);
    let (pool, id) = synced(&registry).await;
    let handbook = format!("{id}:page-handbook");
    let page = docs_page_inner(&pool, &registry, &handbook)
        .await
        .expect("the handbook opens");
    assert!(page.readable);
    assert_eq!(page.title, "Harbour handbook");
    assert_eq!(page.space.as_ref().map(|s| s.key.as_str()), Some("HARB"));
    assert_eq!(page.version, Some(3));
    assert_eq!(page.comments.len(), 1);
    let includes: Vec<&DocBlock> = page
        .blocks
        .iter()
        .filter(|b| matches!(b, DocBlock::Include { .. }))
        .collect();
    let rules = format!("{id}:page-rules");
    let five_knots = DocBlock::Paragraph {
        text: vec![Inline::text("Five knots inside the breakwater.")],
    };
    match &includes[..] {
        [
            DocBlock::Include {
                excerpt: true,
                entity_id: Some(excerpt_of),
                blocks: excerpt,
                unfilled: None,
                ..
            },
            DocBlock::Include {
                excerpt: false,
                entity_id: Some(whole_of),
                blocks: whole,
                unfilled: None,
                ..
            },
        ] => {
            assert_eq!((excerpt_of, whole_of), (&rules, &rules));
            assert_eq!(excerpt, std::slice::from_ref(&five_knots));
            assert!(whole.contains(&five_knots), "{whole:?}");
            assert_eq!(last_words(whole), "Drawn by the quay projection.");
        }
        other => panic!("two filled includes of the rules, got {other:?}"),
    }
    assert_eq!(last_words(&page.blocks), "Drawn by the quay projection.");

    let (body,): (String,) = sqlx::query_as("select body_text from sync.item where entity_id = $1")
        .bind(&handbook)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(body.contains("Spring tides run at four knots."), "{body}");
    assert!(!body.contains(SENT), "{body}");
    assert!(
        !body.contains("Five knots"),
        "an include's words are its page's"
    );
}

/// A new component whose projection draws differently draws the mirrored
/// page differently the next time it is opened, with no re-sync.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replaced_component_redraws_a_mirrored_page_with_no_re_sync() {
    let registry = Registry::with_external(vec![knobas_wasm_host::load_fixture()]);
    let (pool, id) = synced(&registry).await;
    let rules = format!("{id}:page-rules");
    let before = docs_page_inner(&pool, &registry, &rules).await.unwrap();
    assert_eq!(last_words(&before.blocks), "Drawn by the quay projection.");

    let pier = knobas_wasm_host::patched_fixture("the quay projection", "the pier projection");
    registry
        .replace(WasmAdapter::from_bytes(&pier).unwrap())
        .unwrap();
    let after = docs_page_inner(&pool, &registry, &rules).await.unwrap();
    assert_eq!(last_words(&after.blocks), "Drawn by the pier projection.");
}

/// A projection that traps, or runs past its deadline, reads as no
/// content: the page opens unreadable, the source's failure, and the next
/// page opens as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_projection_that_traps_or_spins_draws_the_page_as_the_source_s_failure() {
    let adapter = knobas_wasm_host::load_fixture().with_limits(knobas_wasm_host::limits::Limits {
        deadline: std::time::Duration::from_secs(1),
        ..knobas_wasm_host::limits::Limits::default()
    });
    let registry = Registry::with_external(vec![adapter]);
    let (pool, id) = synced(&registry).await;
    let rules = format!("{id}:page-rules");
    for fault in ["trap", "spin"] {
        sqlx::query(
            "update sync.item set payload = payload || jsonb_build_object($2::text, true)
              where entity_id = $1",
        )
        .bind(&rules)
        .bind(fault)
        .execute(&pool)
        .await
        .unwrap();
        let page = docs_page_inner(&pool, &registry, &rules)
            .await
            .expect("the page still opens");
        assert!(!page.readable, "{fault}");
        assert!(page.blocks.is_empty(), "{fault}");
    }
    let handbook = docs_page_inner(&pool, &registry, &format!("{id}:page-handbook"))
        .await
        .unwrap();
    assert!(handbook.readable, "the app goes on drawing");
}

// -- The docs writes (#2443) -------------------------------------------------

/// One request the fixture's instance received: method, path, JSON body.
type Received = (String, String, serde_json::Value);

/// A local HTTP server standing in for the fixture's instance: it records
/// every request and answers `200` with `answer` as the body, the id a
/// created page gets.
pub(crate) async fn instance_server(
    answer: &'static str,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Received>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = std::sync::Arc::clone(&received);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let log = std::sync::Arc::clone(&log);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let head_end = loop {
                    if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break at + 4;
                    }
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
                let length: usize = head
                    .lines()
                    .find_map(|l| {
                        let (name, value) = l.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse().ok())?
                    })
                    .unwrap_or(0);
                while buf.len() < head_end + length {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let mut start = head.split_whitespace();
                let method = start.next().unwrap_or_default().to_owned();
                let path = start.next().unwrap_or_default().to_owned();
                let body = serde_json::from_slice(&buf[head_end..head_end + length])
                    .unwrap_or(serde_json::Value::Null);
                log.lock().unwrap().push((method, path, body));
                let reply = format!(
                    "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    (url, received)
}

struct Runs(knobas_db::embedded::Connector);

#[async_trait::async_trait]
impl knobas_sync::scheduler::RunConnections for Runs {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

struct Quiet;

impl knobas_sync::scheduler::SyncEvents for Quiet {
    fn sync_state(&self, _status: knobas_sync::SourceSyncStatus) {}
    fn source_health(&self, _health: knobas_sync::CredentialHealth) {}
    fn activity_new(&self, _row: knobas_core::activity::ActivityRow) {}
}

/// The write queue's dependencies over `pool` and `registry`.
async fn deps(pool: &PgPool, registry: Registry) -> knobas_sync::scheduler::SchedulerDeps {
    knobas_sync::scheduler::SchedulerDeps {
        pool: pool.clone(),
        connections: std::sync::Arc::new(Runs(knobas_db::test_util::test_connector().await)),
        registry: std::sync::Arc::new(registry),
        secrets: std::sync::Arc::new(knobas_secrets::MemoryStore::new()),
        events: std::sync::Arc::new(Quiet),
        timing: knobas_sync::scheduler::SchedulerTiming::default(),
        quit: knobas_sync::scheduler::Quit::default(),
    }
}

/// The fixture, allowed to reach its instance.
pub(crate) fn reaching_its_instance() -> Registry {
    Registry::with_external(vec![knobas_wasm_host::load_fixture().with_hosts(vec![
        knobas_wasm_host::allow::HostPattern::parse("{base_url}").unwrap(),
    ])])
}

/// The rules page's mirrored body, replaced: an edited section, then one
/// for each reason a section is refused.
const SECTIONS: &str = "<h2>Speed</h2><p>Five knots.</p>\
<h2>Berths</h2><table><tr><td>7</td></tr></table>\
<h2>Radio</h2><pre>VHF 12</pre>\
<h2>Rules</h2><p>See <hb:page title=\"Harbour handbook\"></hb:page>.</p>\
<h2>Tides</h2><p>Spring tides run <strong>fast</strong>.</p>";

async fn with_body(pool: &PgPool, entity: &str, body: &str) {
    sqlx::query(
        "update sync.item set payload = jsonb_set(payload, '{body}', to_jsonb($2::text))
          where entity_id = $1",
    )
    .bind(entity)
    .bind(body)
    .execute(pool)
    .await
    .unwrap();
}

/// The queued write's row once the queue has tried it.
async fn submitted(
    deps: &knobas_sync::scheduler::SchedulerDeps,
    source: &str,
    payload: serde_json::Value,
) -> knobas_core::write_queue::QueuedWrite {
    let op: knobas_source::WriteOp = serde_json::from_value(payload).unwrap();
    let queued = knobas_sync::write_queue::submit(deps, source, op)
        .await
        .expect("the write is queued");
    knobas_core::write_queue::get(&deps.pool, queued.id)
        .await
        .unwrap()
        .expect("the row is there")
}

/// A section edit on a page from the component goes through the write
/// queue and lands at the fixture's instance with the whole body the
/// component made: the edited section in its markup, every other section
/// as it was, against the version read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_section_edit_on_a_component_page_lands_at_its_source_with_the_whole_body() {
    let (url, received) = instance_server("").await;
    let (pool, id) = synced_at(&reaching_its_instance(), &url).await;
    let rules = format!("{id}:page-rules");
    with_body(&pool, &rules, SECTIONS).await;
    let registry = reaching_its_instance();
    let page = docs_page_inner(&pool, &registry, &rules).await.unwrap();
    // Its comment too, which it gives a reason for without an account (#2663).
    assert_eq!(page.writes, ["comment", "update_page", "create_page"]);
    assert_eq!(page.sections[0].text.as_deref(), Some("Five knots."));

    let payload =
        docs_edit_section_payload(&pool, &registry, &rules, 1, Some(3), "Six knots.\n- in fog")
            .await
            .expect("the component makes the edit");
    let row = submitted(&deps(&pool, registry).await, &id, payload).await;
    assert_eq!(
        row.state,
        knobas_core::write_queue::WriteState::Sent,
        "{row:?}"
    );

    let whole = SECTIONS.replacen(
        "<p>Five knots.</p>",
        "<p>Six knots.</p><ul><li>in fog</li></ul>",
        1,
    );
    let received = received.lock().unwrap().clone();
    assert_eq!(
        received,
        [(
            "PUT".to_owned(),
            "/pages/page-rules".to_owned(),
            serde_json::json!({ "version": 4, "body": whole }),
        )]
    );
}

/// A section the component refuses is refused in the shell as a
/// Confluence one is: each reason with the same words, and nothing queued.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_section_from_the_component_is_refused_as_a_confluence_one_is() {
    use knobas_source::docs::SectionRefusal;
    let registry = reaching_its_instance();
    let (pool, id) = synced(&registry).await;
    let rules = format!("{id}:page-rules");
    with_body(&pool, &rules, SECTIONS).await;
    let page = docs_page_inner(&pool, &registry, &rules).await.unwrap();
    let refusals: Vec<_> = page.sections.iter().map(|s| s.refusal).collect();
    assert_eq!(
        refusals,
        [
            None,
            Some(SectionRefusal::Table),
            Some(SectionRefusal::Code),
            Some(SectionRefusal::Macro),
            Some(SectionRefusal::Formatting),
        ]
    );
    for (number, words) in [
        (2, "This section has a table; edit it in the source."),
        (3, "This section has code; edit it in the source."),
        (4, "This section has a macro; edit it in the source."),
        (
            5,
            "This section has formatting or links that a text edit would lose; edit it in the source.",
        ),
        (
            6,
            "The page has no such section any more. Reopen it and try again.",
        ),
    ] {
        let refused = docs_edit_section_payload(&pool, &registry, &rules, number, Some(3), "x")
            .await
            .unwrap_err();
        assert_eq!(refused.message, words, "section {number}");
    }
}

/// *New page* on the fixture's space creates a page from the text: the
/// component's markup of it, in the parent's space, at the instance, and
/// the id the instance answers is the page the write made.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_page_on_the_component_s_space_is_created_from_the_text() {
    let (url, received) = instance_server("page-tides").await;
    let (pool, id) = synced_at(&reaching_its_instance(), &url).await;
    let registry = reaching_its_instance();
    let new = knobas_app::docs::NewPage {
        parent: format!("{id}:page-handbook"),
        title: "Tide tables".to_owned(),
        text: "Springs run fast.\n\n## Neaps\n- slack at noon".to_owned(),
    };
    let (payload, source) = docs_create_page_payload(&pool, &registry, &new)
        .await
        .expect("the component makes the body");
    assert_eq!(source, id);
    let row = submitted(&deps(&pool, registry).await, &id, payload).await;
    assert_eq!(
        row.state,
        knobas_core::write_queue::WriteState::Sent,
        "{row:?}"
    );
    let (made,): (Option<String>,) =
        sqlx::query_as("select remote_id from knobas.write_queue where id = $1")
            .bind(row.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(made.as_deref(), Some("page-tides"));
    let received = received.lock().unwrap().clone();
    assert_eq!(
        received,
        [(
            "POST".to_owned(),
            "/pages".to_owned(),
            serde_json::json!({
                "parent": "page-handbook",
                "space": "HARB",
                "title": "Tide tables",
                "body": "<p>Springs run fast.</p><h2>Neaps</h2><ul><li>slack at noon</li></ul>",
            }),
        )]
    );
}

/// The editors the Docs search names for `query`, by hit title, over
/// `adapter`'s pages (the test database may hold another test's), and how
/// many pages the component drew to name them all, of how many hits.
async fn searched_editors(
    adapter: &WasmAdapter,
    query: &str,
) -> (Vec<(String, String)>, u64, usize) {
    let registry = Registry::with_external(vec![adapter.clone()]);
    let (pool, id) = synced(&registry).await;
    let before = adapter.projections();
    let found = docs_search_inner(&pool, &registry, query, None)
        .await
        .unwrap()
        .expect("words are a query");
    let mut named: Vec<(String, String)> = found
        .hits
        .iter()
        .filter(|hit| hit.entity_id.starts_with(&format!("{id}:")))
        .map(|hit| {
            (
                hit.title.clone(),
                hit.editor_name.clone().unwrap_or_default(),
            )
        })
        .collect();
    named.sort();
    (named, adapter.projections() - before, found.hits.len())
}

/// **The Docs search names each hit's editor from the declared path**
/// (#2654): the fixture's `page` kind declares `editor_name`, so a search
/// over its pages names Hal Master on each and the component draws no page.
/// An older build of the same fixture declares nothing, and its search
/// draws each hit to name the same editor, as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_docs_search_names_each_editor_from_the_declared_path_and_draws_no_page() {
    let both = vec![
        ("Berthing rules".to_owned(), "Hal Master".to_owned()),
        ("Harbour handbook".to_owned(), "Hal Master".to_owned()),
    ];
    // Its own load, not `load_fixture`'s shared one: the count is every
    // clone's, and a test beside this one drawing the shared fixture's pages
    // would be counted here.
    let declaring = WasmAdapter::load(&knobas_wasm_host::fixture_component()).unwrap();
    let (named, drawn, _) = searched_editors(&declaring, "harbour").await;
    assert_eq!(named, both);
    assert_eq!(drawn, 0, "no page is drawn to name an editor");

    let older = WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_7()).unwrap();
    let (named, drawn, hits) = searched_editors(&older, "harbour").await;
    assert_eq!(named, both);
    assert!(hits >= 2, "{hits}");
    assert_eq!(
        drawn,
        u64::try_from(hits).unwrap(),
        "a component that declares no path draws each hit"
    );
}

/// A component built before 1.5.0 exports no `docs`: the registry gives its
/// kind neither a projection nor the writes, so its pages draw as a source's
/// with no docs and Docs offers no edit.
#[test]
fn a_component_built_before_docs_gets_neither_a_projection_nor_writes() {
    let old = WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_3()).unwrap();
    let kind = old.kind().to_owned();
    assert!(!old.projects());
    let registry = Registry::with_external(vec![old]);
    assert!(AdapterRegistry::doc_projection(&registry, &kind).is_none());
    assert!(AdapterRegistry::doc_writes(&registry, &kind).is_none());
    // The current fixture, the same kind, has both.
    let registry = reaching_its_instance();
    assert!(AdapterRegistry::doc_projection(&registry, &kind).is_some());
    assert!(AdapterRegistry::doc_writes(&registry, &kind).is_some());
    // A kind nothing loaded has neither.
    assert!(AdapterRegistry::doc_projection(&registry, "harbour-elsewhere").is_none());
    assert!(AdapterRegistry::doc_writes(&registry, "harbour-elsewhere").is_none());
}

/// **A component's write that knobas' own quota stopped waits to be sent
/// again** (#2657), as a built-in's does (#1729): nothing left the machine,
/// so nothing was refused.
///
/// A built-in client for the fixture's instance at one a second with a
/// burst of one, its burst spent, holds the shared quota; the component's
/// `PUT` cannot pass it within the send budget (shortened to 50 ms for this
/// origin), the host answers it `connection-limit-reached`, and the fixture
/// reports a status-less `Protocol`, which is also what a refusal looks
/// like. The host marks the write queue's watch, so the queue holds the
/// write on the ladder rather than refusing it, and the instance saw no
/// `PUT`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_component_write_the_quota_stopped_waits_to_be_sent_again() {
    let (url, received) = instance_server("").await;
    let (pool, id) = synced_at(&reaching_its_instance(), &url).await;
    let rules = format!("{id}:page-rules");
    with_body(&pool, &rules, SECTIONS).await;
    let registry = reaching_its_instance();
    let payload = docs_edit_section_payload(&pool, &registry, &rules, 1, Some(3), "Six knots.")
        .await
        .expect("the component makes the edit");

    knobas_wasm_host::fake_send_budget(&url, std::time::Duration::from_millis(50));
    let strict = knobas_http::HttpClient::new(knobas_http::HttpConfig {
        base_url: url.clone(),
        requests_per_second: 1,
        burst: 1,
        ..knobas_http::HttpConfig::default()
    })
    .unwrap();
    strict
        .send(strict.request(knobas_http::Method::GET, "/spent"))
        .await
        .expect("the strict client spends the burst");

    let row = submitted(&deps(&pool, registry).await, &id, payload).await;
    assert_eq!(
        row.state,
        knobas_core::write_queue::WriteState::Pending,
        "{row:?}"
    );
    assert_eq!(
        row.wait_reason,
        Some(knobas_core::write_queue::WaitReason::Unreachable),
        "{row:?}"
    );
    assert!(
        received
            .lock()
            .unwrap()
            .iter()
            .all(|(method, ..)| method != "PUT"),
        "nothing left the machine: {:?}",
        received.lock().unwrap()
    );
    drop(strict);
}

/// What the Docs view asks of a page's writes (`TfDocs`: each of the page's
/// `writes` on the page), through the command's own function.
async fn refused_on(
    pool: &PgPool,
    registry: &std::sync::Arc<dyn AdapterRegistry>,
    live: &knobas_app::sources::live::LiveSources,
    entity: &str,
) -> Vec<knobas_source::grants::RefusedWrite> {
    let page = docs_page_inner(pool, registry.as_ref(), entity)
        .await
        .expect("the page opens");
    let asks: Vec<knobas_source::grants::WriteAsk> = page
        .writes
        .iter()
        .map(|op| knobas_source::grants::WriteAsk::new(entity, op.clone()))
        .collect();
    let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
        std::sync::Arc::new(knobas_secrets::MemoryStore::new());
    knobas_app::sources::crud::refused_writes(pool, &secrets, registry, live, &asks).await
}

/// A page the fixture's login may not edit draws its edit refused, with the
/// component's reason, through what the Docs view asks (#2652); the page it
/// may edit draws its edit as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_page_the_component_s_login_may_not_edit_has_its_edit_refused_with_the_reason() {
    let registry = Registry::with_external(vec![knobas_wasm_host::load_fixture()]);
    let (pool, id) = synced(&registry).await;
    let registry: std::sync::Arc<dyn AdapterRegistry> = std::sync::Arc::new(registry);
    let live = knobas_app::sources::live::LiveSources::default();
    let rules = format!("{id}:page-rules");
    let refused = refused_on(&pool, &registry, &live, &rules).await;
    assert_eq!(
        edits(&refused),
        [knobas_source::grants::RefusedWrite::of(
            &knobas_source::grants::WriteAsk::new(&rules, "update_page"),
            "Only the harbour master may edit Berthing rules; this login is a deckhand's.",
        )]
    );
    let handbook = format!("{id}:page-handbook");
    assert_eq!(
        edits(&refused_on(&pool, &registry, &live, &handbook).await),
        []
    );
}

/// The refusals of a page's edit alone: its comment has its own (#2663).
fn edits(
    refused: &[knobas_source::grants::RefusedWrite],
) -> Vec<knobas_source::grants::RefusedWrite> {
    refused
        .iter()
        .filter(|refusal| refusal.op == "update_page")
        .cloned()
        .collect()
}

/// #2663: the fixture comments only with an account. A page of a source
/// without one draws *Comment* (the template gives a reason for it), and the
/// read the Docs view asks refuses it with the fixture's words, asking the
/// component nothing for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_comment_the_component_offers_only_with_an_account_is_drawn_refused_with_its_reason() {
    let registry = Registry::with_external(vec![knobas_wasm_host::load_fixture()]);
    let (pool, id) = synced(&registry).await;
    let registry: std::sync::Arc<dyn AdapterRegistry> = std::sync::Arc::new(registry);
    let live = knobas_app::sources::live::LiveSources::default();
    let handbook = format!("{id}:page-handbook");
    let page = docs_page_inner(&pool, registry.as_ref(), &handbook)
        .await
        .expect("the page opens");
    assert!(
        page.writes.contains(&"comment".to_owned()),
        "{:?}",
        page.writes
    );
    assert_eq!(
        refused_on(&pool, &registry, &live, &handbook).await,
        [knobas_source::grants::RefusedWrite::of(
            &knobas_source::grants::WriteAsk::new(&handbook, "comment"),
            "Comments go in under an account: add one to this source's credential in Settings.",
        )]
    );
}

/// #2663: Settings offers an account's fields from the adapter's template,
/// for an external adapter as for Uptime Kuma: the fixture's says it
/// accepts one.
#[test]
fn an_external_adapter_whose_descriptor_accepts_an_account_is_offered_one() {
    let registry = Registry::with_external(vec![knobas_wasm_host::load_fixture()]);
    let template = registry
        .descriptors()
        .into_iter()
        .find(|template| template.adapter_kind == "wasm-fixture")
        .expect("the fixture's template is listed");
    assert!(template.accepts_account);
}

/// The fixture over its instance, its answers standing at `standing`, and
/// how many probes of the handbook's edit the instance has received.
async fn probing(
    standing: &str,
) -> (
    PgPool,
    std::sync::Arc<dyn AdapterRegistry>,
    String,
    impl Fn() -> usize,
) {
    let (url, received) = instance_server("").await;
    let registry = reaching_its_instance();
    let (pool, id) = synced_at(&registry, &url).await;
    sqlx::query("update knobas.source_config set config = $2 where id = $1")
        .bind(&id)
        .bind(serde_json::json!({ "refusal_standing": standing }))
        .execute(&pool)
        .await
        .unwrap();
    let probes = move || {
        received
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, path, _)| method == "PUT" && path == "/pages/page-handbook")
            .count()
    };
    (pool, std::sync::Arc::new(registry), id, probes)
}

/// A `moving` answer is shown from memory on the next ask and asked again
/// behind it once it is a minute old, as a built-in's moving grants are
/// (#2652): the standing came with the answer, so nothing ran before it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_moving_answer_is_shown_from_memory_and_asked_again_behind() {
    let (pool, registry, id, probes) = probing("moving").await;
    let live = knobas_app::sources::live::LiveSources::default();
    let handbook = format!("{id}:page-handbook");
    assert_eq!(
        edits(&refused_on(&pool, &registry, &live, &handbook).await),
        []
    );
    assert_eq!(probes(), 1);
    assert_eq!(
        edits(&refused_on(&pool, &registry, &live, &handbook).await),
        []
    );
    live.settled().await;
    assert_eq!(probes(), 1, "from memory, not asked behind within a minute");
    live.age_reads(knobas_app::sources::live::GRANTS_FRESH);
    assert_eq!(
        edits(&refused_on(&pool, &registry, &live, &handbook).await),
        []
    );
    live.settled().await;
    assert_eq!(probes(), 2, "from memory, and asked again behind");
}

/// A `live` answer, and one that says no standing, is asked every time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_answer_is_asked_every_time() {
    for standing in ["live", "unsaid"] {
        let (pool, registry, id, probes) = probing(standing).await;
        let live = knobas_app::sources::live::LiveSources::default();
        let handbook = format!("{id}:page-handbook");
        for _ in 0..3 {
            refused_on(&pool, &registry, &live, &handbook).await;
        }
        live.settled().await;
        assert_eq!(probes(), 3, "{standing}");
    }
}

/// A `fixed` answer is kept and never asked again, however old.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fixed_answer_is_never_asked_again() {
    let (pool, registry, id, probes) = probing("fixed").await;
    let live = knobas_app::sources::live::LiveSources::default();
    let handbook = format!("{id}:page-handbook");
    refused_on(&pool, &registry, &live, &handbook).await;
    live.age_reads(knobas_app::sources::live::GRANTS_FRESH);
    refused_on(&pool, &registry, &live, &handbook).await;
    live.settled().await;
    assert_eq!(probes(), 1);
}

/// A page the component walks under its parent rather than reads by id
/// (#2681, ADR-0047): after its edit lands, the read back is answered *not
/// offered* by the refresh and walked instead, under the source's lock, and
/// the page shows the edit with no run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_landed_edit_of_a_page_the_component_walks_shows_with_no_run() {
    let (url, received) = instance_server("").await;
    let (pool, id) = synced_at(&reaching_its_instance(), &url).await;
    sqlx::query(r#"update knobas.source_config set config = '{"walks": true}' where id = $1"#)
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    let handbook = format!("{id}:page-handbook");
    let registry = reaching_its_instance();
    let deps = deps(&pool, reaching_its_instance()).await;
    let row = submitted(
        &deps,
        &id,
        serde_json::json!({ "UpdatePage": {
            "entity": handbook,
            "base_version": 3,
            "body": "<h2>Speed</h2><p>Six knots.</p>",
        }}),
    )
    .await;
    assert_eq!(
        row.state,
        knobas_core::write_queue::WriteState::Sent,
        "{row:?}"
    );
    assert_eq!(received.lock().unwrap().len(), 1, "the edit went out");
    let before = docs_page_inner(&pool, &registry, &handbook).await.unwrap();
    assert_ne!(before.sections[0].text.as_deref(), Some("Six knots."));
    let runs = || async {
        sqlx::query_scalar::<_, i64>("select count(*) from knobas.sync_run where source_id = $1")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let runs_before = runs().await;

    let refreshed =
        knobas_sync::refresh::of_entity(&deps, &handbook, knobas_sync::refresh::Lock::Wait)
            .await
            .expect("the read back answers");
    assert_eq!(refreshed, knobas_sync::refresh::RefreshOutcome::Refreshed);
    let version: Option<i64> = sqlx::query_scalar(
        "select (payload->>'version')::bigint from sync.live_item where entity_id = $1",
    )
    .bind(&handbook)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(version, Some(4), "the walk wrote the edited page");
    let after = docs_page_inner(&pool, &registry, &handbook).await.unwrap();
    assert_eq!(after.sections[0].text.as_deref(), Some("Six knots."));
    assert_eq!(runs().await, runs_before, "no run read it");
}
