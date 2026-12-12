//! *State colours* (#2465, spec #2463): a reader's tone override for one
//! state word of one kind reaches every surface that draws the state, with
//! no resync, and never the stored parent declaration.
//!
//! Each test has a database of its own: an override is per kind across the
//! whole installation, so two tests sharing one would colour each other's
//! rows.

use knobas_app::commands::entity::list_entities_inner;
use knobas_app::link_sets::{self, LinkSetDraft, LinkSetMember, LinkSetRule};
use knobas_app::sources::Registry;
use knobas_app::sources::state_colours::{self, SeenCounter, ToneOrigin};
use knobas_core::entity_list::{EntityFilter, EntityOrder};
use knobas_core::inbox::{Category, Shelf};
use knobas_core::payload::StateChip;
use knobas_core::state_colours::ToneChoice;
use knobas_core::tone::Tone;
use knobas_search::{SearchFilters, SearchQuery};
use sqlx::PgPool;

const ME: &str = "mara.lindqvist";

/// A database of this test's own, with a TeamCity, a Gitea, a mock and a
/// Jira configured and the declarations stored as bring-up stores them.
async fn pool(label: &str) -> PgPool {
    let pool = knobas_db::test_util::scratch_database(label)
        .await
        .pool(4)
        .await
        .expect("a pool onto this test's own database");
    for (id, kind) in [
        ("tc", "teamcity"),
        ("git", "gitea"),
        ("mock", "mock"),
        ("jira", "jira"),
    ] {
        sqlx::query(
            "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, config)
             values ($1, $2, $1, 'http://x.example', 'Pat', '{}')",
        )
        .bind(id)
        .bind(kind)
        .execute(&pool)
        .await
        .unwrap();
    }
    knobas_app::commands::search::searcher(&pool, &Registry::for_process())
        .await
        .unwrap();
    pool
}

/// One live mirror item, authored by [`ME`], and its entity row.
async fn mirrored(
    pool: &PgPool,
    source: &str,
    kind: &str,
    key: &str,
    title: &str,
    payload: serde_json::Value,
) -> String {
    let id = format!("{source}:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
        .bind(&id)
        .bind(kind)
        .bind(title)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item
           (entity_id, source_id, kind, title, body_text, author, payload, item_updated_at)
         values ($1,$2,$3,$4,'',$5,$6, now())",
    )
    .bind(&id)
    .bind(source)
    .bind(kind)
    .bind(title)
    .bind(ME)
    .bind(payload)
    .execute(pool)
    .await
    .unwrap();
    id
}

/// A TeamCity build of `config` in `state` with `status`.
async fn build(pool: &PgPool, config: &str, n: u32, state: &str, status: &str) -> String {
    let key = format!("{config}-{n}");
    mirrored(
        pool,
        "tc",
        "build",
        &key,
        &format!("{config} {n}"),
        serde_json::json!({
            "id": key, "buildTypeId": config, "number": n.to_string(),
            "state": state, "status": status,
            "buildType": { "id": config, "name": config },
        }),
    )
    .await
}

fn filter(sources: &[&str], kinds: &[&str]) -> EntityFilter {
    EntityFilter {
        sources: sources.iter().map(|s| (*s).to_owned()).collect(),
        kinds: kinds.iter().map(|s| (*s).to_owned()).collect(),
        updated_within_days: None,
        context: None,
        project: None,
        order: EntityOrder::UpdatedDesc,
        include_deleted: false,
        reach: None,
        role: None,
        parent: None,
    }
}

/// The chip a room row of `id` draws, through the command's own route.
async fn room_chip(pool: &PgPool, source: &str, kind: &str, id: &str) -> Option<StateChip> {
    let registry = Registry::for_process();
    let declarations = knobas_app::sources::paths::declared_paths(pool, &registry)
        .await
        .unwrap();
    let page = list_entities_inner(
        pool,
        &registry,
        &filter(&[source], &[kind]),
        100,
        0,
        &declarations,
    )
    .await
    .unwrap();
    page.rows
        .into_iter()
        .find(|row| row.entity_id == id)
        .unwrap_or_else(|| panic!("{id} is not in the room"))
        .state
}

fn tone_of(chip: Option<StateChip>) -> Option<Tone> {
    chip.and_then(|chip| chip.tone)
}

/// The tone a launcher search for `raw` draws `id` in.
async fn search_tone(pool: &PgPool, raw: &str, id: &str) -> Option<Tone> {
    let response = knobas_app::commands::search::search_inner(
        pool,
        &Registry::for_process(),
        SearchQuery {
            titles: false,
            raw: raw.to_owned(),
            limit: 20,
            filters: SearchFilters::default(),
        },
    )
    .await
    .unwrap();
    let hit = response
        .groups
        .iter()
        .flat_map(|group| &group.hits)
        .find(|hit| hit.row.entity_id == id)
        .unwrap_or_else(|| panic!("the search for {raw} did not find {id}"));
    tone_of(hit.row.state.clone())
}

/// The ids of the failed builds in [`ME`]'s inbox.
async fn failed_builds(pool: &PgPool) -> Vec<String> {
    knobas_app::inbox::stream(
        pool,
        &Registry::for_process(),
        &[ME.to_owned()],
        "2026-12-01T00:00:00Z".parse().unwrap(),
        Shelf::Stream,
    )
    .await
    .unwrap()
    .into_iter()
    .filter(|entry| entry.item.category == Category::FailedBuild)
    .filter_map(|entry| entry.item.entity_id)
    .collect()
}

/// The dot a link set's pipeline member draws: its newest run's state.
async fn set_dot(pool: &PgPool, pipeline: &str, on: &str) -> Option<Tone> {
    let saved = link_sets::save(
        pool,
        &Registry::for_process(),
        LinkSetDraft {
            id: None,
            name: format!("Set {}", uuid::Uuid::new_v4().simple()),
            description: String::new(),
            members: vec![LinkSetMember {
                kind: "pipeline".to_owned(),
                entity_id: pipeline.to_owned(),
            }],
            patterns: Vec::new(),
            rules: vec![LinkSetRule {
                kind: "manual".to_owned(),
                value: on.to_owned(),
            }],
        },
    )
    .await
    .unwrap();
    tone_of(saved.set.members[0].state.clone())
}

/// A counter of seen words of the test's own, as the lifecycle holds one.
fn counter() -> SeenCounter {
    SeenCounter::new(std::sync::Arc::new(Registry::for_process()))
}

async fn set(pool: &PgPool, kind: &str, word: &str, choice: ToneChoice) {
    state_colours::set(pool, kind, word, choice).await.unwrap();
}

/// A TeamCity `FAILURE` moved to `warn` is `warn` on a search hit (the
/// pipeline's, which draws its newest run's state: runs are not in the
/// launcher), a room row and a set dot, and the build leaves the inbox's failed builds: the
/// tone is the fact, not only its colour.
#[tokio::test]
async fn a_failure_set_to_warn_is_warn_everywhere_and_no_longer_failed() {
    let pool = pool("state_colours_failure_warn").await;
    let config = "Payouts_Build";
    let pipeline = mirrored(
        &pool,
        "tc",
        "build_config",
        config,
        "zipipe Payouts Build",
        serde_json::json!({
            "id": config, "name": config, "projectId": "Payouts", "projectName": "Payouts",
            "projectPath": [{ "name": "Root" }, { "name": "Payouts" }],
        }),
    )
    .await;
    let red = build(&pool, config, 1, "finished", "FAILURE").await;
    let ticket = mirrored(
        &pool,
        "jira",
        "ticket",
        "PAY-1",
        "PAY-1",
        serde_json::json!({ "key": "PAY-1", "fields": { "project": { "key": "PAY" } } }),
    )
    .await;

    let before = (
        search_tone(&pool, "zipipe", &pipeline).await,
        tone_of(room_chip(&pool, "tc", "build", &red).await),
        set_dot(&pool, &pipeline, &ticket).await,
        failed_builds(&pool).await,
    );
    assert_eq!(
        before,
        (
            Some(Tone::Err),
            Some(Tone::Err),
            Some(Tone::Err),
            vec![red.clone()]
        ),
        "the adapter's tone, before any override"
    );

    set(&pool, "build", "FAILURE", ToneChoice::Warn).await;

    let after = (
        search_tone(&pool, "zipipe", &pipeline).await,
        tone_of(room_chip(&pool, "tc", "build", &red).await),
        set_dot(&pool, &pipeline, &ticket).await,
        failed_builds(&pool).await,
    );
    assert_eq!(
        after,
        (
            Some(Tone::Warn),
            Some(Tone::Warn),
            Some(Tone::Warn),
            Vec::<String>::new()
        ),
        "the override, on every surface, and the build is no longer failed"
    );
}

/// A word's category tone is the most common outcome among its items, no
/// tone counted as one (#2468): with two Jiras, a status most of whose
/// tickets are to do draws no colour, though the other Jira files one under in
/// progress; one most of whose tickets are in progress takes `info`.
#[tokio::test]
async fn a_seen_statuss_category_tone_counts_its_items_that_draw_none() {
    let pool = pool("state_colours_category_mode").await;
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, config)
         values ('jira2', 'jira', 'jira2', 'http://y.example', 'Pat', '{}')",
    )
    .execute(&pool)
    .await
    .unwrap();
    for (source, key, status, category) in [
        ("jira", "A-1", "Review", "new"),
        ("jira", "A-2", "Review", "new"),
        ("jira2", "B-1", "Review", "indeterminate"),
        ("jira", "A-3", "Testing", "indeterminate"),
        ("jira", "A-4", "Testing", "indeterminate"),
        ("jira2", "B-2", "Testing", "new"),
    ] {
        mirrored(
            &pool,
            source,
            "ticket",
            key,
            key,
            serde_json::json!({ "key": key, "fields": { "status": {
                "name": status, "statusCategory": { "key": category, "name": "x" },
            } } }),
        )
        .await;
    }
    let kinds = state_colours::read(&pool, &Registry::for_process(), &counter())
        .await
        .unwrap();
    let ticket = &kinds.iter().find(|k| k.kind == "ticket").unwrap().words;
    let drawn = |word: &str| {
        let w = ticket.iter().find(|w| w.word == word).unwrap();
        (w.category_tone, w.origin)
    };
    assert_eq!(drawn("Review"), (None, ToneOrigin::Category));
    assert_eq!(drawn("Testing"), (Some(Tone::Info), ToneOrigin::Category));
}

/// A set never touches `sync.parent_declaration`: the stored copy stays the
/// adapters' own, byte for byte, through the searcher's next write of it.
#[tokio::test]
async fn a_set_leaves_the_stored_parent_declaration_byte_identical() {
    let pool = pool("state_colours_parent_declaration").await;
    let stored = async |pool: &PgPool| -> Vec<(String, String)> {
        sqlx::query_as(
            "select adapter_kind, payload_paths::text from sync.parent_declaration order by 1",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    };
    let before = stored(&pool).await;
    assert!(!before.is_empty());

    set(&pool, "build", "FAILURE", ToneChoice::Warn).await;
    set(&pool, "ticket", "Blocked", ToneChoice::Err).await;
    knobas_app::commands::search::searcher(&pool, &Registry::for_process())
        .await
        .unwrap();
    search_tone_any(&pool).await;

    assert_eq!(stored(&pool).await, before);
}

/// A search, which builds the searcher's own declarations and stores the
/// adapters' copy.
async fn search_tone_any(pool: &PgPool) {
    knobas_app::commands::search::search_inner(
        pool,
        &Registry::for_process(),
        SearchQuery {
            titles: false,
            raw: "anything".to_owned(),
            limit: 5,
            filters: SearchFilters::default(),
        },
    )
    .await
    .unwrap();
}

/// A Jira ticket with a status and, unless `None`, its category.
async fn ticket(pool: &PgPool, source: &str, key: &str, status: &str, category: Option<&str>) {
    let mut fields = serde_json::json!({ "status": { "name": status } });
    if let Some(category) = category {
        fields["status"]["statusCategory"] = serde_json::json!({ "key": category, "name": "x" });
    }
    mirrored(
        pool,
        source,
        "ticket",
        key,
        key,
        serde_json::json!({ "key": key, "fields": fields }),
    )
    .await;
}

/// Every configured Jira's counted words, read as the command reads them.
fn jiras() -> Vec<knobas_core::state_colours::SourceWords> {
    use knobas_sync::scheduler::AdapterRegistry as _;
    let jira = Registry::for_process()
        .descriptors()
        .into_iter()
        .find(|d| d.adapter_kind == "jira")
        .expect("the Jira adapter")
        .payload_paths;
    ["jira", "jira2"]
        .iter()
        .filter_map(|id| knobas_core::state_colours::SourceWords::of(id, &jira))
        .collect()
}

/// The stored count answers what the walk over the mirror answered
/// (`knobas_core::state_colours::seen_words`, the oracle, as the board's
/// `OBSERVED_STATUSES` is held to its joined read): every word, padded or
/// not, each with the most common fallback among its items across two
/// Jiras, a tie going to no tone and then to the tone's word, a withdrawn
/// ticket's status nowhere, a non-string status no word.
#[tokio::test]
async fn the_stored_words_are_what_the_walk_over_the_mirror_finds() {
    use knobas_sync::scheduler::AdapterRegistry as _;
    let pool = pool("state_colours_stored_oracle").await;
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, config)
         values ('jira2', 'jira', 'jira2', 'http://y.example', 'Pat', '{}')",
    )
    .execute(&pool)
    .await
    .unwrap();
    for (source, key, status, category) in [
        ("jira", "A-1", "Review", Some("new")),
        ("jira", "A-2", "Review", Some("new")),
        ("jira2", "B-1", "Review", Some("indeterminate")),
        ("jira", "A-3", "Testing", Some("indeterminate")),
        ("jira2", "B-2", "Testing", Some("done")),
        ("jira", "A-4", " Padded ", Some("done")),
        ("jira2", "B-3", "Padded", None),
        ("jira", "A-5", "Tied", Some("done")),
        ("jira", "A-6", "Tied", Some("indeterminate")),
        ("jira", "A-7", "Done", Some("done")),
        ("jira", "A-8", "Gone", Some("done")),
        ("jira2", "B-4", "Unknown", Some("weird")),
    ] {
        ticket(&pool, source, key, status, category).await;
    }
    mirrored(
        &pool,
        "jira",
        "ticket",
        "A-9",
        "A-9",
        serde_json::json!({ "key": "A-9", "fields": { "status": { "name": 7 } } }),
    )
    .await;
    sqlx::query("update knobas.entity set deleted_at = now() where id = 'jira:A-8'")
        .execute(&pool)
        .await
        .unwrap();

    let sources = jiras();
    let open: Vec<knobas_core::state_colours::OpenPath> = sources
        .iter()
        .flat_map(|s| {
            s.kinds
                .iter()
                .map(|k| knobas_core::state_colours::OpenPath {
                    source_id: s.source_id.clone(),
                    kind: k.kind.clone(),
                    at: k.at.clone(),
                })
        })
        .collect();
    let jira = Registry::for_process()
        .descriptors()
        .into_iter()
        .find(|d| d.adapter_kind == "jira")
        .unwrap()
        .payload_paths;
    let fallback = ["jira", "jira2"]
        .iter()
        .fold(knobas_core::payload::Declarations::empty(), |d, id| {
            d.with(*id, knobas_core::state_colours::fallback(&jira))
        });
    let walked = knobas_core::state_colours::seen_words(&pool, &open, &fallback)
        .await
        .unwrap();
    for source in &sources {
        knobas_core::state_colours::count_seen_words(&pool, source)
            .await
            .unwrap();
    }
    let stored = knobas_core::state_colours::stored_seen_words(&pool, &sources)
        .await
        .unwrap();
    assert_eq!(stored, walked);
    assert_eq!(
        walked
            .iter()
            .map(|w| (w.word.as_str(), w.fallback))
            .collect::<Vec<_>>(),
        [
            ("Done", Some(Tone::Ok)),
            ("Padded", None),
            ("Review", None),
            ("Testing", Some(Tone::Info)),
            ("Tied", Some(Tone::Info)),
            ("Unknown", None),
        ],
        "the oracle itself: the cases above are the ones it decides"
    );
}
