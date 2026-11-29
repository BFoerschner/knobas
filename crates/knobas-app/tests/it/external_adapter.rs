//! **An external adapter, through the registry and the sync engine, into the
//! mirror, and out through the launcher's search** (ADR-0028, #1198).
//!
//! The fixture component is built by `just wasm-fixture`, and goes in as an
//! installed adapter does: a [`WasmAdapter`] beside the compiled-in rows.
//! Install itself, from a manifest, is `external_adapter_install`. Every
//! assertion is on a stored row or a search
//! answer, never on a parsed item.

use knobas_app::sources::Registry;
use knobas_source::instance::SourceInstance;
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

async fn pool() -> PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    pool
}

#[tokio::test]
async fn the_fixture_component_s_items_reach_the_mirror_and_search_finds_them() {
    let pool = pool().await;
    let id = format!("wasm-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ($1, 'wasm-fixture', 'Harbour surveys', '', 'none')",
    )
    .bind(&id)
    .execute(&pool)
    .await
    .unwrap();

    let registry = Registry::with_external(vec![knobas_wasm_host::load_fixture()]);
    let source = match registry.build(SourceInstance {
        id: id.clone(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour surveys".to_owned(),
        base_url: String::new(),
        auth: None,
        secret: None,
        account: None,
        config: serde_json::json!({}),
    }) {
        Ok(source) => source,
        Err(e) => panic!("the registry must build the fixture: {e:?}"),
    };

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
        "the fixture serves three surveys, a pipeline, a run and two pages"
    );

    let (kind, title): (String, String) =
        sqlx::query_as("select kind, title from sync.item where entity_id = $1")
            .bind(format!("{id}:survey-2"))
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (kind.as_str(), title.as_str()),
        ("survey", "Berth 7 fender survey")
    );

    let found = knobas_app::commands::search::search_inner(
        &pool,
        &Registry::for_process(),
        knobas_search::SearchQuery {
            titles: false,
            raw: "quaywright".to_owned(),
            limit: 20,
            filters: knobas_search::SearchFilters {
                sources: vec![id.clone()],
                ..knobas_search::SearchFilters::default()
            },
        },
    )
    .await
    .unwrap();
    assert_eq!(found.total, 3, "{found:?}");
    let group = &found.groups[0];
    assert_eq!(group.kind, "survey");
    let mut titles: Vec<&str> = group.hits.iter().map(|h| h.row.title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(
        titles,
        [
            "Berth 7 fender survey",
            "Quay crane 4 inspection",
            "Reefer plug audit"
        ]
    );
}

/// The registry the reads are handed: the real one, with the fixture
/// installed, that says when a build has started and when one has finished.
/// The build itself is the real one's, so the fixture's `descriptor()` runs
/// as it does in the app.
struct Entered {
    inner: Registry,
    entered: std::sync::mpsc::Sender<()>,
    finished: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl AdapterRegistry for Entered {
    fn descriptors(&self) -> Vec<knobas_source::SourceDescriptor> {
        self.inner.templates()
    }

    fn build(
        &self,
        instance: SourceInstance,
    ) -> Result<Box<dyn knobas_source::Source>, knobas_source::SourceError> {
        let _ = self.entered.send(());
        let built = self.inner.build(instance);
        self.finished
            .store(true, std::sync::atomic::Ordering::SeqCst);
        built
    }
}

/// How long the fixture's `descriptor()` waits on every build below: the
/// time the health poll has to answer in. Five seconds, not one or two, so a
/// poll slowed by a loaded gate still answers inside it.
const DWELL_MS: u64 = 5_000;

/// A source of the fixture, `auth_kind` as stored, whose builds dwell.
async fn dwelling_source(pool: &PgPool, auth_kind: &str) -> String {
    let id = format!("dwell-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, config)
         values ($1, 'wasm-fixture', 'Harbour surveys', '', $2, $3)",
    )
    .bind(&id)
    .bind(auth_kind)
    .bind(serde_json::json!({ "descriptor_dwell_ms": DWELL_MS }))
    .execute(pool)
    .await
    .unwrap();
    id
}

/// `read` builds the fixture once, and while that build is in its
/// `descriptor()` another command answers at once (#1705).
///
/// One worker, so a build held on it would hold every other command: the
/// health poll below would wait out the dwell. The build is known to be in
/// flight when the poll is sent (the registry said so) and is still in flight
/// when it answers (the registry has not said it finished).
///
/// No wall-clock bound on the poll: a build held on the worker finishes
/// before the poll can start, so the poll's answer finds it finished, however
/// slow or fast either is. The dwell is only how long a green poll may take.
async fn a_dwelling_build_holds_no_worker<F, Fut, T>(pool: PgPool, read: F)
where
    F: FnOnce(std::sync::Arc<dyn AdapterRegistry>) -> Fut,
    Fut: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let (entered, built) = std::sync::mpsc::channel();
    let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let registry: std::sync::Arc<dyn AdapterRegistry> = std::sync::Arc::new(Entered {
        inner: Registry::with_external(vec![knobas_wasm_host::load_fixture()]),
        entered,
        finished: std::sync::Arc::clone(&finished),
    });
    let reading = tokio::spawn(read(registry));
    // The test's own thread, not the worker, waits here.
    built
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("the read builds the adapter");

    let health = tokio::spawn(async move { knobas_app::sources::crud::health(&pool).await })
        .await
        .unwrap();
    assert!(health.is_ok(), "{:?}", health.err());
    assert!(
        !finished.load(std::sync::atomic::Ordering::SeqCst),
        "the poll answered only once the build had finished its {DWELL_MS} ms descriptor"
    );
    reading.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn opening_a_detail_builds_off_the_runtime() {
    let pool = pool().await;
    let id = dwelling_source(&pool, "none").await;
    let read_pool = pool.clone();
    a_dwelling_build_holds_no_worker(pool, |registry| async move {
        let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
            std::sync::Arc::new(knobas_secrets::MemoryStore::new());
        let view = knobas_app::sources::crud::view(
            &read_pool,
            &secrets,
            &registry,
            &knobas_app::sources::live::LiveSources::default(),
            &format!("{id}:survey-2"),
            None,
        )
        .await;
        assert!(view.is_ok(), "{:?}", view.err());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn reading_a_source_s_write_ops_builds_off_the_runtime() {
    let pool = pool().await;
    let id = dwelling_source(&pool, "none").await;
    let cfg = knobas_sync::config::get(&pool, &id).await.unwrap().unwrap();
    a_dwelling_build_holds_no_worker(pool, |registry| async move {
        let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
            std::sync::Arc::new(knobas_secrets::MemoryStore::new());
        let ops = knobas_app::sources::crud::instance_write_ops(&secrets, &registry, &cfg).await;
        assert!(!ops.is_empty(), "the fixture declares its source action");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn testing_a_draft_builds_off_the_runtime() {
    let pool = pool().await;
    let read_pool = pool.clone();
    a_dwelling_build_holds_no_worker(pool, |registry| async move {
        let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
            std::sync::Arc::new(knobas_secrets::MemoryStore::new());
        let draft = knobas_app::sources::SourceDraft {
            source_id: None,
            adapter_kind: "wasm-fixture".to_owned(),
            base_url: String::new(),
            auth_kind: knobas_source::AuthMethod::Pat,
            config: serde_json::json!({ "descriptor_dwell_ms": DWELL_MS }),
            secret: Some(knobas_app::sources::SecretInput {
                value: Some("a token".to_owned()),
                ..Default::default()
            }),
        };
        let report = knobas_app::sources::crud::test(&read_pool, &secrets, &registry, draft).await;
        assert!(report.is_ok(), "{:?}", report.err());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn saving_a_credential_builds_off_the_runtime() {
    let pool = pool().await;
    let id = dwelling_source(&pool, "pat").await;
    let read_pool = pool.clone();
    a_dwelling_build_holds_no_worker(pool, |registry| async move {
        let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
            std::sync::Arc::new(knobas_secrets::MemoryStore::new());
        let health = knobas_app::sources::crud::set_secret(
            &read_pool,
            &secrets,
            &registry,
            &knobas_app::sources::live::LiveSources::default(),
            &id,
            knobas_app::sources::SecretInput {
                value: Some("a token".to_owned()),
                ..Default::default()
            },
        )
        .await;
        assert!(health.is_ok(), "{:?}", health.err());
    })
    .await;
}

/// **Settings offers an external source's rate as it does a built-in's**
/// (#2655): the adapters' listing, which a source's page and *Add a source*
/// draw their fields from, holds `rate_per_sec` and `rate_burst` for a
/// component that declares neither (the 1.7.0 fixture), under the titles
/// Jira's schema gives them, at the http crate's defaults.
#[test]
fn the_adapters_listing_offers_an_external_source_s_rate_as_jira_s() {
    let older = knobas_wasm_host::WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_7())
        .expect("the 1.7.0 fixture loads");
    let templates = Registry::with_external(vec![older]).templates();
    let schema_of = |kind: &str| {
        templates
            .iter()
            .find(|t| t.adapter_kind == kind)
            .unwrap_or_else(|| panic!("{kind} is listed"))
            .config_schema
            .clone()
    };
    let (external, jira) = (schema_of("wasm-fixture"), schema_of("jira"));
    for (key, default) in [("rate_per_sec", 5), ("rate_burst", 10)] {
        let field = &external["properties"][key];
        assert_eq!(field["title"], jira["properties"][key]["title"], "{key}");
        assert_eq!(field["type"], "integer", "{key}");
        assert_eq!(field["default"], default, "{key}");
    }
}

/// **A link set's pipeline member is a kind its source frames `pipeline`**
/// (#2707, spec #2638 story 76): the fixture calls its pipeline `pipeline`,
/// its run `run` and its survey `survey`, none of them a built-in kind name,
/// and only the pipeline fits. A fixed member of each is saved or refused,
/// and a `pipeline` pattern over the fixture's source matches the pipeline
/// alone, in the editor, the preview and the job's group.
#[tokio::test]
async fn only_the_fixture_s_pipeline_fits_a_link_set_s_pipeline_member() {
    use crate::external_adapter_install::{add_source, install_fixture, scratch};
    use knobas_app::link_sets::{self, LinkSetDraft, LinkSetMember, LinkSetPattern, LinkSetRule};
    let (pool, connector) = scratch("fixture-link-set-pipeline").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let source = add_source(&pool, &registry, "quay", serde_json::json!({})).await;
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    let draft =
        |name: &str, members: Vec<LinkSetMember>, patterns: Vec<LinkSetPattern>| LinkSetDraft {
            id: None,
            name: name.to_owned(),
            description: String::new(),
            members,
            patterns,
            rules: vec![LinkSetRule {
                kind: "manual".to_owned(),
                value: "quay:survey-1".to_owned(),
            }],
        };
    let pipeline = |id: &str| LinkSetMember {
        kind: "pipeline".to_owned(),
        entity_id: id.to_owned(),
    };

    for (n, refused) in ["quay:run-1", "quay:survey-1"].into_iter().enumerate() {
        let error = link_sets::save(
            &pool,
            &registry,
            draft(&format!("Refused {n}"), vec![pipeline(refused)], vec![]),
        )
        .await
        .expect_err(refused);
        assert_eq!(error.code, knobas_app::IpcErrorCode::Invalid, "{refused}");
        assert!(error.message.contains("not a pipeline"), "{error:?}");
    }
    let saved = link_sets::save(
        &pool,
        &registry,
        draft("Crane", vec![pipeline("quay:pipeline-1")], vec![]),
    )
    .await
    .unwrap();
    assert_eq!(saved.set.members.len(), 1);

    let only_the_pipeline = vec!["quay:pipeline-1".to_owned()];
    let query = LinkSetPattern {
        kind: "pipeline".to_owned(),
        query: "source:quay".to_owned(),
    };
    let preview = link_sets::preview_pattern(&pool, &registry, &query)
        .await
        .unwrap();
    assert_eq!(preview.refusal, None);
    let previewed: Vec<String> = preview
        .matches
        .iter()
        .map(|m| m.entity_id.clone())
        .collect();
    assert_eq!(previewed, only_the_pipeline);
    let saved = link_sets::save(&pool, &registry, draft("Quay", vec![], vec![query]))
        .await
        .unwrap();
    let edited: Vec<String> = saved.set.patterns[0]
        .matches
        .iter()
        .map(|m| m.entity_id.clone())
        .collect();
    assert_eq!(edited, only_the_pipeline);
    let on_job: Vec<String> = link_sets::on_job(&pool, &registry, "quay:survey-1")
        .await
        .unwrap()
        .sets
        .into_iter()
        .filter(|group| group.id == saved.set.id)
        .flat_map(|group| group.members.into_iter().map(|m| m.entity_id))
        .collect();
    assert_eq!(on_job, only_the_pipeline);
}

/// **`in:` takes the alias an external adapter declares** (#2654): the
/// fixture lists `fx`, so `in:fx` narrows a search to its sources, and an
/// item of another source with the same word is left out. A word no adapter
/// lists is an unknown token, as before.
#[tokio::test]
async fn in_takes_the_alias_the_fixture_declares() {
    let pool = pool().await;
    let uniq = uuid::Uuid::new_v4().simple().to_string()[..12].to_owned();
    let id = format!("wasm-{uniq}");
    let other = format!("gitea-{uniq}");
    for (source, kind) in [(&id, "wasm-fixture"), (&other, "gitea")] {
        sqlx::query(
            "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
             values ($1, $2, $1, '', 'none')",
        )
        .bind(source)
        .bind(kind)
        .execute(&pool)
        .await
        .unwrap();
    }
    let word = format!("bollard{uniq}");
    let entity = format!("{other}:1");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'repo', $2)")
        .bind(&entity)
        .bind(&word)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item
           (entity_id, source_id, kind, title, body_text, item_updated_at, synced_at, payload)
         values ($1, $2, 'repo', $3, $3, now(), now(), '{}'::jsonb)",
    )
    .bind(&entity)
    .bind(&other)
    .bind(&word)
    .execute(&pool)
    .await
    .unwrap();

    let registry = Registry::with_external(vec![knobas_wasm_host::load_fixture()]);
    let search = |raw: String| {
        let (pool, registry) = (pool.clone(), registry.clone());
        async move {
            knobas_app::commands::search::search_inner(
                &pool,
                &registry,
                knobas_search::SearchQuery {
                    titles: false,
                    raw,
                    limit: 20,
                    filters: knobas_search::SearchFilters::default(),
                },
            )
            .await
            .unwrap()
        }
    };
    assert_eq!(
        search(word.clone()).await.total,
        1,
        "the word is the other source's"
    );
    let narrowed = search(format!("{word} in:fx")).await;
    assert!(
        narrowed.interpreted.unknown_tokens.is_empty(),
        "{narrowed:?}"
    );
    assert!(
        narrowed.interpreted.filters.sources.contains(&id),
        "{narrowed:?}"
    );
    assert!(
        !narrowed.interpreted.filters.sources.contains(&other),
        "{narrowed:?}"
    );
    assert_eq!(narrowed.total, 0, "{narrowed:?}");
    let unknown = search(format!("{word} in:fy")).await;
    assert_eq!(unknown.interpreted.unknown_tokens.len(), 1, "{unknown:?}");
}

/// The fixture's failed run is on the Inbox with its declared status text
/// (#2706, spec #2638 story 65): the fixture calls its runs `run`, and the
/// failed-build rule finds a source's runs by their frame, as the CI role
/// does, not by TeamCity's kind name `build`. The run names no author, so it
/// reaches the reader through a confirmed link to a survey they wrote, the
/// rule's second arm; the status text is the one the run declares at
/// `verdict` (#2686), no key name of TeamCity's.
#[tokio::test]
async fn the_fixture_s_failed_run_is_on_the_inbox_with_its_declared_status_text() {
    use crate::external_adapter_install::{add_source, install_fixture, scratch};
    let (pool, connector) = scratch("fixture-failed-run").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let source = add_source(&pool, &registry, "quay", serde_json::json!({})).await;
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    // The reader is the surveys' author, and the run is linked to one.
    sqlx::query(
        "update knobas.source_config
            set config = config || '{\"username\": \"harbourmaster\"}'::jsonb
          where id = 'quay'",
    )
    .execute(&pool)
    .await
    .unwrap();
    knobas_core::link::create(
        &pool,
        &knobas_core::entity::EntityRef::parse("quay:run-1").unwrap(),
        &knobas_core::entity::EntityRef::parse("quay:survey-1").unwrap(),
        "related",
        knobas_core::link::Origin::Manual,
        None,
        "user",
    )
    .await
    .unwrap();

    let stream = knobas_app::commands::entity::inbox_items_inner(
        &pool,
        &registry,
        chrono::Utc::now(),
        knobas_core::inbox::Shelf::Stream,
    )
    .await
    .unwrap();
    let failed: Vec<(Option<String>, Option<String>)> = stream
        .iter()
        .filter(|e| e.item.category == knobas_core::inbox::Category::FailedBuild)
        .map(|e| (e.item.entity_id.clone(), e.item.detail.clone()))
        .collect();
    assert_eq!(
        failed,
        [(
            Some("quay:run-1".to_owned()),
            Some("brake_limit failed: 1 of 2 tests".to_owned())
        )]
    );
}
