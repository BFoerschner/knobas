//! The suggestion engine, against a real PostgreSQL.
//!
//! What is asserted here is **which suggestions are proposed and what happens
//! when the user acts** -- never how a detector scanned text. Each rule gets a
//! positive and a negative case in one test, because a rule that fires for
//! everything is as broken as one that never fires and only the negative case
//! catches the first.
//!
//! # Why every test gets a database of its own
//!
//! Detection is a pass over the **whole** mirror, and that is the point of it:
//! a rule reads every branch, not the branches one caller nominated. The
//! file's shared database therefore cannot isolate these tests the way
//! unique ids isolate the link battery -- test A's `detect` run scans test B's
//! corpus and proposes into it, so B's `detect` then finds its own suggestion
//! already there and *correctly* writes nothing. Every negative assertion in
//! this file would be decided by scheduling.
//!
//! `scratch_database` costs one database per test on the same postmaster --
//! no second server, and most often not even a `create database`, but one a
//! finished test held, reset (#1897) -- and buys assertions that mean what
//! they say. It is also what lets the fixtures read as `PAY-231` rather than as a
//! uuid.

use knobas_core::entity::EntityRef;
use knobas_core::link::Origin;
use knobas_core::suggest::{self, RuleClass};
use knobas_core::{CoreError, link};
use sqlx::PgPool;
use uuid::Uuid;

/// The source every fixture below is mirrored under.
const SOURCE: &str = "jira";

/// A migrated, empty database of this test's own.
async fn scratch() -> PgPool {
    knobas_db::test_util::scratch_database("suggest")
        .await
        .pool(4)
        .await
        .expect("a pool onto this test's own database")
}

/// Put one live mirror item in the corpus, and return its address.
///
/// Both halves, because every rule reads `sync.live_item`, which is the join of
/// the two: an entity row alone is linkable but invisible to detection, which
/// is exactly the state a note or a context is in.
async fn item(pool: &PgPool, kind: &str, key: &str, title: &str, body: &str) -> String {
    from(pool, SOURCE, kind, key, title, body, serde_json::json!({})).await
}

/// As [`item`], with a payload -- what the source-recorded rule reads.
async fn with_payload(
    pool: &PgPool,
    kind: &str,
    key: &str,
    title: &str,
    payload: serde_json::Value,
) -> String {
    from(pool, SOURCE, kind, key, title, "", payload).await
}

/// The source `source`, configured with the adapter `adapter`, whose stored
/// declaration (`sync.parent_declaration`, as bring-up writes it) declares
/// `kinds`, a `KindPaths` list as JSON.
async fn declare(pool: &PgPool, source: &str, adapter: &str, kinds: serde_json::Value) {
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ($1, $2, $1, 'http://127.0.0.1:1', 'pat')
         on conflict (id) do nothing",
    )
    .bind(source)
    .bind(adapter)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.parent_declaration (adapter_kind, payload_paths) values ($1, $2)
         on conflict (adapter_kind) do update set payload_paths = excluded.payload_paths",
    )
    .bind(adapter)
    .bind(kinds)
    .execute(pool)
    .await
    .unwrap();
}

/// [`declare`] with `kind` framed a run (#2706): what the build-parameters
/// rule reads a source's runs by, as TeamCity's descriptor frames `build`.
async fn declare_run(pool: &PgPool, source: &str, adapter: &str, kind: &str) {
    declare(
        pool,
        source,
        adapter,
        serde_json::json!([{ "kind": kind, "frame": "run" }]),
    )
    .await;
}

/// The source `source`, configured with the adapter `adapter`, whose stored
/// declaration says its tickets record links at `links`, a [`LinkPath`] list
/// (#2685).
///
/// [`LinkPath`]: knobas_spi_types::payload::LinkPath
async fn declare_links(pool: &PgPool, source: &str, adapter: &str, links: serde_json::Value) {
    declare(
        pool,
        source,
        adapter,
        serde_json::json!([{ "kind": "ticket", "links": links }]),
    )
    .await;
}

/// Where Jira's tickets record their links, as `knobas_source_jira`'s
/// descriptor declares it: `fields.issuelinks`, the other end's key in
/// `outwardIssue` or `inwardIssue`, the relation its type's outward phrase,
/// else its name.
fn jira_links() -> serde_json::Value {
    serde_json::json!([{
        "at": ["fields", "issuelinks"],
        "outward": [["outwardIssue", "key"]],
        "inward": [["inwardIssue", "key"]],
        "relation": [["type", "outward"], ["type", "name"]],
        "label": [["type", "name"]]
    }])
}

/// The Jira source [`SOURCE`], declaring [`jira_links`], and its builds
/// framed runs, as the fixtures below write builds under it (#2706): one
/// declaration, so neither half overwrites the other.
async fn declare_jira(pool: &PgPool) {
    declare(
        pool,
        SOURCE,
        "jira",
        serde_json::json!([
            { "kind": "ticket", "links": jira_links() },
            { "kind": "build", "frame": "run" },
        ]),
    )
    .await;
}

/// [`declare_jira`], named for the build-parameters tests that need its
/// builds framed runs.
async fn declare_builds(pool: &PgPool) {
    declare_jira(pool).await;
}

/// An entity that exists but has never been mirrored -- knobas' own kinds, and
/// anything a link may point at that detection cannot see.
async fn entity_only(pool: &PgPool, namespace: &str, kind: &str, key: &str) -> String {
    let id = EntityRef::new(namespace, key).to_string();
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
        .bind(&id)
        .bind(kind)
        .bind(key)
        .execute(pool)
        .await
        .unwrap();
    id
}

/// One mirrored item, in the source named.
async fn from(
    pool: &PgPool,
    source: &str,
    kind: &str,
    key: &str,
    title: &str,
    body: &str,
    payload: serde_json::Value,
) -> String {
    let id = entity_only(pool, source, kind, key).await;
    sqlx::query("update knobas.entity set title = $2 where id = $1")
        .bind(&id)
        .bind(title)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1,$2,$3,$4,$5,$6)",
    )
    .bind(&id)
    .bind(source)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(payload)
    .execute(pool)
    .await
    .unwrap();
    id
}

/// The source the monitors below are mirrored under.
///
/// Not [`SOURCE`]: a monitor is an Uptime Kuma item, and mirroring one under
/// `jira` would let a rule that reads the wrong column still pass.
const KUMA: &str = "kuma";

/// One mirrored monitor, with the address it watches.
///
/// The keys spelled as `knobas_source_kuma::map::payload` spells them -- not
/// all it writes, but including the ones that matter here: the `address` the
/// rule reads through Kuma's declaration (#2686), which `map` writes as the
/// URL where there is one, and the `url` and `hostname` beside it. A monitor
/// with no URL carries `url: null` rather than omitting the key, because the
/// adapter builds the object from `Option`s.
async fn monitor(pool: &PgPool, key: &str, name: &str, url: Option<&str>) -> String {
    monitor_payload(
        pool,
        key,
        name,
        serde_json::json!({
            "id": key,
            "name": name,
            "url": url,
            "hostname": serde_json::Value::Null,
            "address": url,
            "state": "up",
        }),
    )
    .await
}

/// A monitor whose payload is written out in full -- what the shapes the rule
/// must *miss* are seeded with -- under the [`KUMA`] source, configured with
/// the Kuma adapter and its stored declaration: the monitor's `address`
/// (#2686), as `knobas_source_kuma`'s descriptor declares it.
async fn monitor_payload(
    pool: &PgPool,
    key: &str,
    name: &str,
    payload: serde_json::Value,
) -> String {
    declare_address(pool, KUMA, "kuma", serde_json::json!([["address"]])).await;
    from(pool, KUMA, "monitor", key, name, "", payload).await
}

/// The source `source`, configured with the adapter `adapter`, whose stored
/// declaration says its monitors watch the address at `address`, a list of
/// candidate paths (#2686).
async fn declare_address(pool: &PgPool, source: &str, adapter: &str, address: serde_json::Value) {
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ($1, $2, $1, 'http://127.0.0.1:1', 'pat')
         on conflict (id) do nothing",
    )
    .bind(source)
    .bind(adapter)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.parent_declaration (adapter_kind, payload_paths) values ($1, $2)
         on conflict (adapter_kind) do update set payload_paths = excluded.payload_paths",
    )
    .bind(adapter)
    .bind(serde_json::json!([{ "kind": "monitor", "address": address }]))
    .execute(pool)
    .await
    .unwrap();
}

/// One property as the estate stores one: **tagged**, and the tag is stored.
///
/// `knobas_app::assets`' `PropertyValue` is `#[serde(tag = "kind")]` and the
/// import and both editors write it into `knobas.asset.properties` that way,
/// so a hostname in the estate is `{"kind":"text","value":"gitea"}` and never
/// a bare `"gitea"`. Written down here because getting it wrong is invisible:
/// a fixture holding the bare string is a corpus no `knobas.asset` row in a
/// real database looks like, and a rule tested only against it can read a key
/// that is never there. That is what #478 shipped and what #479's estate
/// witness caught (`knobas-app`'s
/// `the_monitor_host_rule_proposes_nothing_over_the_real_estate`).
fn text_property(value: &str) -> serde_json::Value {
    serde_json::json!({ "kind": "text", "value": value })
}

/// One asset in the estate's tree, typed `vm` because that is one of the two
/// types whose schema declares a `hostname` and an `ip`
/// (`knobas_core::asset::TYPES`).
///
/// The entity row and the asset row, written here rather than through the
/// store because the store is `knobas_app::assets` and this crate cannot
/// depend on it.
async fn asset(pool: &PgPool, name: &str, hostname: Option<&str>) -> String {
    let properties = match hostname {
        Some(host) => serde_json::json!({ "hostname": text_property(host) }),
        None => serde_json::json!({}),
    };
    asset_properties(pool, name, properties).await
}

/// An asset whose property bag is written out in full -- `properties` is
/// `jsonb` that knobas writes and the database does not type, so a property
/// whose `value` is not a string is a shape the rule has to miss rather than
/// one it cannot meet.
async fn asset_properties(pool: &PgPool, name: &str, properties: serde_json::Value) -> String {
    let id = EntityRef::new("asset", name).to_string();
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,'asset',$2)")
        .bind(&id)
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("insert into knobas.asset (id, type_id, name, properties) values ($1,'vm',$2,$3)")
        .bind(&id)
        .bind(name)
        .bind(properties)
        .execute(pool)
        .await
        .unwrap();
    id
}

/// A route an asset exposes, optionally landing on another one.
async fn route(
    pool: &PgPool,
    asset_id: &str,
    target_id: Option<&str>,
    name: &str,
    url: &str,
) -> String {
    let id = EntityRef::new("route", name).to_string();
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,'route',$2)")
        .bind(&id)
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into knobas.route (id, asset_id, target_id, name, url) values ($1,$2,$3,$4,$5)",
    )
    .bind(&id)
    .bind(asset_id)
    .bind(target_id)
    .bind(name)
    .bind(url)
    .execute(pool)
    .await
    .unwrap();
    id
}

/// Run one named rule. Panics on a name no rule carries, which is a typo in a
/// test rather than a failure worth a message.
async fn run_rule(pool: &PgPool, name: &str) -> u64 {
    let rule = suggest::rule(name).expect("a rule by that name");
    suggest::detect_rule(pool, rule).await.unwrap()
}

/// Every proposal in the corpus, newest first.
async fn tray(pool: &PgPool) -> Vec<suggest::SuggestionEntry> {
    suggest::proposals(pool, &[], None, 200).await.unwrap()
}

/// The `(from, to)` pairs the tray holds, as a set.
fn pairs(entries: &[suggest::SuggestionEntry]) -> std::collections::BTreeSet<(String, String)> {
    entries
        .iter()
        .map(|e| (e.link.from_id.clone(), e.link.to_id.clone()))
        .collect()
}

/// The one proposal connecting `a` and `b`, in either direction.
fn between<'e>(
    entries: &'e [suggest::SuggestionEntry],
    a: &str,
    b: &str,
) -> Option<&'e suggest::SuggestionEntry> {
    entries.iter().find(|e| {
        (e.link.from_id == a && e.link.to_id == b) || (e.link.from_id == b && e.link.to_id == a)
    })
}

// -- one test per rule, each with its negative control ----------------------

#[tokio::test]
async fn a_branch_name_proposes_the_ticket_it_names_and_nothing_else() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let named = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;
    // Four negative controls. The first is the cheap one -- a branch with no
    // key at all is caught by any rule that reads the right column. The other
    // three are what the pattern's word boundaries buy, and each fails
    // differently:
    //
    // * `PAY-2311` is a *different ticket*, and the greedy digits already
    //   swallow it whole, so this one is about the join and not the anchors.
    // * `PAY-231x` needs `\M`: the digits stop at a letter on their own, so
    //   without it the match ends mid-token and reads as PAY-231.
    // * `xPAY-231` needs `\m`: the match simply starts at the first capital.
    let unnamed = item(&pool, "branch", "b2", "feature/retry-storm", "").await;
    let longer = item(&pool, "branch", "b3", "feature/PAY-2311-other", "").await;
    let suffixed = item(&pool, "branch", "b4", "feature/PAY-231x-retry", "").await;
    let prefixed = item(&pool, "branch", "b5", "feature/xPAY-231-retry", "").await;

    run_rule(&pool, "branch_name_key").await;

    let entries = tray(&pool).await;
    assert_eq!(
        pairs(&entries),
        [(named.clone(), ticket.clone())].into_iter().collect(),
        "only the branch that names PAY-231 proposes it"
    );
    assert!(between(&entries, &unnamed, &ticket).is_none());
    for (branch, why) in [
        (&longer, "PAY-2311 is not PAY-231"),
        (&suffixed, "PAY-231x is not PAY-231"),
        (&prefixed, "xPAY-231 is not PAY-231"),
    ] {
        assert!(between(&entries, branch, &ticket).is_none(), "{why}");
    }

    let proposal = &entries[0];
    assert_eq!(
        proposal.link.reason.as_deref(),
        Some("the branch name contains PAY-231"),
        "the reason names the key, not the rule"
    );
    assert_eq!(proposal.link.rule.as_deref(), Some("branch_name_key"));
    assert_eq!(proposal.link.rule_class, Some(RuleClass::ExactKey));
    assert_eq!(proposal.link.origin, Origin::Suggested);
    assert_eq!(proposal.link.confirmed_at, None);
    assert_eq!(proposal.from.entity_id, named);
    assert_eq!(proposal.to.title, "Payout retry storm");
}

#[tokio::test]
async fn a_commit_message_proposes_the_ticket_it_mentions_and_nothing_else() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    // The key is in the trailer, not the subject: a rule reading only the title
    // would pass a test written the other way round.
    let names = item(
        &pool,
        "commit",
        "c1",
        "Retry the payout once",
        "Refs PAY-231, and nothing else.",
    )
    .await;
    let silent = item(
        &pool,
        "commit",
        "c2",
        "Retry the payout once",
        "No ticket was harmed.",
    )
    .await;

    run_rule(&pool, "commit_message_key").await;

    let entries = tray(&pool).await;
    assert_eq!(
        pairs(&entries),
        [(names.clone(), ticket.clone())].into_iter().collect()
    );
    assert!(between(&entries, &silent, &ticket).is_none());
    assert_eq!(
        entries[0].link.reason.as_deref(),
        Some("the commit message mentions PAY-231")
    );
    assert_eq!(entries[0].link.rule_class, Some(RuleClass::ExactKey));
}

#[tokio::test]
async fn a_builds_parameters_propose_the_ticket_they_name_and_nothing_else() {
    let pool = scratch().await;
    declare_builds(&pool).await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    // What an adapter puts in a build's `body_text`: the branch it ran on and
    // its status text.
    let onto = item(
        &pool,
        "build",
        "b1",
        "Payments :: Verify #4821",
        "SUCCESS\nrefs/heads/feature/PAY-231-retry",
    )
    .await;
    let elsewhere = item(
        &pool,
        "build",
        "b2",
        "Payments :: Verify #4822",
        "SUCCESS\nrefs/heads/main",
    )
    .await;

    run_rule(&pool, "build_parameter_key").await;

    let entries = tray(&pool).await;
    assert_eq!(
        pairs(&entries),
        [(onto.clone(), ticket.clone())].into_iter().collect()
    );
    assert!(between(&entries, &elsewhere, &ticket).is_none());
    assert_eq!(
        entries[0].link.reason.as_deref(),
        Some("this build's parameters name PAY-231")
    );
}

/// The build-parameters rule reads a source's runs by their frame, as the CI
/// role finds them (#2706), not by the kind name `build`: a CI that calls its
/// runs `run` (the fixture adapter's name) proposes from them, and a kind
/// called `build` that frames no run proposes nothing.
#[tokio::test]
async fn a_runs_parameters_propose_whatever_its_kind_is_called() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    declare_run(&pool, "quay", "quay", "run").await;
    declare(
        &pool,
        "loose",
        "loose",
        serde_json::json!([{ "kind": "build" }]),
    )
    .await;
    let run = from(
        &pool,
        "quay",
        "run",
        "run-42",
        "Crane telemetry #42",
        "failed\nrefs/heads/feature/PAY-231-brake",
        serde_json::json!({}),
    )
    .await;
    let unframed = from(
        &pool,
        "loose",
        "build",
        "build-7",
        "Verify #7",
        "failed\nrefs/heads/feature/PAY-231-brake",
        serde_json::json!({}),
    )
    .await;

    run_rule(&pool, "build_parameter_key").await;

    let entries = tray(&pool).await;
    assert_eq!(
        pairs(&entries),
        [(run, ticket.clone())].into_iter().collect()
    );
    assert!(between(&entries, &unframed, &ticket).is_none());
}

#[tokio::test]
async fn a_page_proposes_the_ticket_its_text_mentions_and_nothing_else() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let documents = item(
        &pool,
        "page",
        "ENG:Retries",
        "Retry policy",
        "The storm behaviour is tracked in PAY-231.",
    )
    .await;
    let unrelated = item(
        &pool,
        "page",
        "ENG:Onboarding",
        "Onboarding",
        "Where the coffee is.",
    )
    .await;

    run_rule(&pool, "page_text_key").await;

    let entries = tray(&pool).await;
    assert_eq!(
        pairs(&entries),
        [(documents.clone(), ticket.clone())].into_iter().collect()
    );
    assert!(between(&entries, &unrelated, &ticket).is_none());
    assert_eq!(
        entries[0].link.reason.as_deref(),
        Some("this page mentions PAY-231")
    );
}

/// A key found by the wrong rule is not found at all.
///
/// The four exact-key rules are one mechanism pointed at four kinds, and the
/// cheapest way for that to go wrong is a `where kind = ...` that drifts.
///
/// **A corpus per rule, deliberately.** Running the four in turn against one
/// corpus proves nothing about the last of them: by the time it runs, the
/// suppression has already claimed every pair its neighbours found, so a page
/// rule that had quietly grown `or kind = 'commit'` writes nothing extra and
/// the test stays green. Found by mutating exactly that. Each rule therefore
/// gets an untouched corpus holding one item of every kind, all naming
/// PAY-231, and must claim exactly its own.
#[tokio::test]
async fn each_exact_key_rule_reads_only_its_own_kind() {
    for (rule, kind) in [
        ("branch_name_key", "branch"),
        ("commit_message_key", "commit"),
        ("build_parameter_key", "build"),
        ("page_text_key", "page"),
    ] {
        let pool = scratch().await;
        declare_builds(&pool).await;
        let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
        let mut by_kind = std::collections::BTreeMap::new();
        by_kind.insert(
            "branch",
            item(&pool, "branch", "b1", "feature/PAY-231", "").await,
        );
        by_kind.insert(
            "commit",
            item(&pool, "commit", "c1", "Fix PAY-231", "").await,
        );
        by_kind.insert(
            "build",
            item(&pool, "build", "d1", "Verify #1", "PAY-231").await,
        );
        by_kind.insert("page", item(&pool, "page", "p1", "Notes", "PAY-231").await);

        run_rule(&pool, rule).await;

        assert_eq!(
            pairs(&tray(&pool).await),
            [(by_kind[kind].clone(), ticket.clone())]
                .into_iter()
                .collect(),
            "{rule} must propose its own kind and nothing else"
        );
    }
}

/// No exact-key or recorded-relation rule proposes from an item withdrawn or
/// in a source the user turned off, or to a ticket withdrawn.
///
/// Until #770 every one of these rules read `sync.live_item` and joined the
/// tickets through a CTE that skipped withdrawn ones; since, each reads
/// `sync.item` with the liveness checks spelled out (`live!`) and finds the
/// ticket by a primary-key lookup with its own `deleted_at` check. Each rule
/// carries its copy, so each rule gets its three negatives here, beside a
/// positive control that shows the rule fires at all.
#[tokio::test]
async fn no_key_rule_proposes_from_a_dead_item_or_to_a_withdrawn_ticket() {
    let pool = scratch().await;
    let withdraw = |id: String| {
        let pool = pool.clone();
        async move {
            sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
                .bind(&id)
                .execute(&pool)
                .await
                .unwrap();
            id
        }
    };
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, enabled)
         values ('off', 'gitea', 'off', 'http://x', 'Pat', false)",
    )
    .execute(&pool)
    .await
    .unwrap();
    // Builds framed runs, on the turned-off source's adapter too, so that
    // only its being off keeps its build out.
    declare_builds(&pool).await;
    declare_run(&pool, "off", "gitea", "build").await;

    let ticket = item(&pool, "ticket", "PAY-1", "Payout retry storm", "").await;
    let gone = withdraw(item(&pool, "ticket", "PAY-2", "Ledger drift", "").await).await;

    let mut expected = std::collections::BTreeSet::new();
    for (rule, kind) in [
        ("branch_name_key", "branch"),
        ("commit_message_key", "commit"),
        ("build_parameter_key", "build"),
        ("page_text_key", "page"),
    ] {
        let live = item(&pool, kind, &format!("{kind}-live"), "PAY-1 retry", "").await;
        item(&pool, kind, &format!("{kind}-to-gone"), "PAY-2 drift", "").await;
        withdraw(item(&pool, kind, &format!("{kind}-gone"), "PAY-1 retry", "").await).await;
        from(
            &pool,
            "off",
            kind,
            &format!("{kind}-off"),
            "PAY-1 retry",
            "",
            serde_json::json!({}),
        )
        .await;
        run_rule(&pool, rule).await;
        expected.insert((live, ticket.clone()));
    }

    // Jira's declaration, and the same on the turned-off source's adapter,
    // so that only its being off keeps PAY-6 out.
    declare_jira(&pool).await;
    sqlx::query(
        "insert into sync.parent_declaration (adapter_kind, payload_paths)
         select 'gitea', payload_paths from sync.parent_declaration where adapter_kind = 'jira'
         on conflict (adapter_kind) do update set payload_paths = excluded.payload_paths",
    )
    .execute(&pool)
    .await
    .unwrap();
    let links_to = |key: &str| {
        serde_json::json!({"fields": {"issuelinks": [
            {"type": {"name": "Blocks", "outward": "blocks"}, "outwardIssue": {"key": key}}
        ]}})
    };
    let blocker = with_payload(&pool, "ticket", "PAY-3", "Blocker", links_to("PAY-1")).await;
    with_payload(
        &pool,
        "ticket",
        "PAY-4",
        "Blocks the gone",
        links_to("PAY-2"),
    )
    .await;
    withdraw(with_payload(&pool, "ticket", "PAY-5", "Gone blocker", links_to("PAY-1")).await).await;
    entity_only(&pool, "off", "ticket", "PAY-7").await;
    from(
        &pool,
        "off",
        "ticket",
        "PAY-6",
        "Off blocker",
        "",
        links_to("PAY-7"),
    )
    .await;
    run_rule(&pool, "source_recorded_relation").await;
    expected.insert((blocker, ticket.clone()));

    // The stored proposals, not the tray: this asserts what detection wrote,
    // and the tray draws at most three rows per item (#774) -- PAY-1 holds five.
    let stored: Vec<(String, String)> =
        sqlx::query_as("select from_id, to_id from knobas.proposed_link")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        stored
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>(),
        expected,
        "only live items in enabled sources propose, and only live tickets"
    );
    assert!(
        stored.iter().all(|(from, to)| *from != gone && *to != gone),
        "nothing reaches the withdrawn ticket"
    );
}

#[tokio::test]
async fn a_relation_the_source_records_becomes_a_proposal_with_the_sources_own_wording() {
    let pool = scratch().await;
    declare_jira(&pool).await;
    let blocker = with_payload(
        &pool,
        "ticket",
        "PAY-231",
        "Payout retry storm",
        serde_json::json!({"fields": {"issuelinks": [
            {"type": {"name": "Blocks", "inward": "is blocked by", "outward": "blocks"},
             "outwardIssue": {"key": "PAY-232"}}
        ]}}),
    )
    .await;
    let blocked = item(&pool, "ticket", "PAY-232", "Ledger drift", "").await;
    // Negative control: an issue whose payload records no relation at all.
    let alone = item(&pool, "ticket", "PAY-233", "Unrelated", "").await;

    run_rule(&pool, "source_recorded_relation").await;

    let entries = tray(&pool).await;
    assert_eq!(
        pairs(&entries),
        [(blocker.clone(), blocked.clone())].into_iter().collect(),
        "the direction follows the outward issue"
    );
    assert!(between(&entries, &alone, &blocker).is_none());

    let proposal = &entries[0];
    assert_eq!(proposal.link.relation, "blocks");
    assert_eq!(
        proposal.link.reason.as_deref(),
        Some("jira already records this link (Blocks)")
    );
    assert_eq!(proposal.link.rule_class, Some(RuleClass::SourceRelation));
    assert_eq!(
        proposal.link.origin,
        Origin::Source,
        "a relation the source states came from the source, however it is confirmed"
    );
    assert_eq!(
        proposal.link.confirmed_at, None,
        "evidence is still not consent: nothing enters the graph unconfirmed"
    );
}

/// The inward side of a Jira link is the same relation read backwards, and it
/// must produce the same edge rather than a second one spelled the other way.
#[tokio::test]
async fn an_inward_source_relation_is_stored_as_the_outward_phrase() {
    let pool = scratch().await;
    declare_jira(&pool).await;
    let blocked = with_payload(
        &pool,
        "ticket",
        "PAY-241",
        "Ledger drift",
        serde_json::json!({"fields": {"issuelinks": [
            {"type": {"name": "Blocks", "inward": "is blocked by", "outward": "blocks"},
             "inwardIssue": {"key": "PAY-240"}}
        ]}}),
    )
    .await;
    let blocker = item(&pool, "ticket", "PAY-240", "Retry storm", "").await;

    run_rule(&pool, "source_recorded_relation").await;

    let entries = tray(&pool).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].link.from_id, blocker,
        "the blocker is the from end"
    );
    assert_eq!(entries[0].link.to_id, blocked);
    assert_eq!(
        entries[0].link.relation, "blocks",
        "one relationship, one spelling -- never the inward phrase as a second relation"
    );
}

/// The other end of a source-recorded relation is addressed in the **same**
/// source, so two Jiras cannot cross-link by bare key.
#[tokio::test]
async fn a_source_relation_never_reaches_into_another_source() {
    let pool = scratch().await;
    declare_jira(&pool).await;
    declare_links(&pool, "jira-eu", "jira", jira_links()).await;
    let issuer = with_payload(
        &pool,
        "ticket",
        "PAY-251",
        "Ours",
        serde_json::json!({"fields": {"issuelinks": [
            {"type": {"name": "Blocks", "outward": "blocks"},
             "outwardIssue": {"key": "PAY-252"}}
        ]}}),
    )
    .await;
    // The same bare key in a different namespace: a different ticket in a
    // different system that happens to be numbered alike.
    let impostor = from(
        &pool,
        "jira-eu",
        "ticket",
        "PAY-252",
        "Theirs",
        "",
        serde_json::json!({}),
    )
    .await;

    run_rule(&pool, "source_recorded_relation").await;

    assert!(
        between(&tray(&pool).await, &issuer, &impostor).is_none(),
        "PAY-252 in another Jira is not the PAY-252 this issue links to"
    );
}

/// Where a source records its links is its adapter's to declare (#2685): a
/// payload that shares no key name with Jira's proposes the same links
/// through its own declaration, both ways, and Jira's declaration reads
/// nothing of it.
#[tokio::test]
async fn links_a_source_records_at_its_own_declared_paths_become_proposals() {
    let pool = scratch().await;
    declare_links(
        &pool,
        "harbour",
        "harbour",
        serde_json::json!([{
            "at": ["ties"],
            "outward": [["to", "ref"]],
            "inward": [["from", "ref"]],
            "relation": [["sort", "says"]],
            "label": [["sort", "named"]]
        }]),
    )
    .await;
    let moors = from(
        &pool,
        "harbour",
        "ticket",
        "BERTH-1",
        "Moor the barge",
        "",
        serde_json::json!({"ref": "BERTH-1", "ties": [
            {"sort": {"named": "Moorings", "says": "Moors"}, "to": {"ref": "BERTH-2"}},
            {"sort": {"named": "Tows", "says": "tows"}, "from": {"ref": "BERTH-3"}},
            {"sort": {"named": "Nameless"}, "to": {"ref": "BERTH-3"}},
            {"sort": {"named": "Nowhere", "says": "drifts to"}}
        ]}),
    )
    .await;
    let moored = from(
        &pool,
        "harbour",
        "ticket",
        "BERTH-2",
        "Barge",
        "",
        serde_json::json!({}),
    )
    .await;
    let tug = from(
        &pool,
        "harbour",
        "ticket",
        "BERTH-3",
        "Tug",
        "",
        serde_json::json!({}),
    )
    .await;
    // Jira's shape under the harbour source: its declaration names no
    // `fields.issuelinks`, so this proposes nothing.
    let jira_shaped = from(
        &pool,
        "harbour",
        "ticket",
        "BERTH-4",
        "Jira-shaped",
        "",
        serde_json::json!({"fields": {"issuelinks": [
            {"type": {"name": "Blocks", "outward": "blocks"}, "outwardIssue": {"key": "BERTH-2"}}
        ]}}),
    )
    .await;

    run_rule(&pool, "source_recorded_relation").await;

    let stored: std::collections::BTreeSet<(String, String, String, String)> =
        sqlx::query_as("select from_id, to_id, relation, reason from knobas.proposed_link")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .collect();
    assert_eq!(
        stored,
        [
            (
                moors.clone(),
                moored.clone(),
                "moors".to_owned(),
                "harbour already records this link (Moorings)".to_owned()
            ),
            (
                tug.clone(),
                moors.clone(),
                "tows".to_owned(),
                "harbour already records this link (Tows)".to_owned()
            ),
        ]
        .into_iter()
        .collect(),
        "the outward end points from BERTH-1, the inward one to it; an entry with no \
         relation or no other end is left out, and {jira_shaped} reads as no links"
    );
}

/// A kind that declares no links proposes none, whatever its payload holds:
/// the fixed `fields.issuelinks` is read nowhere outside an adapter (#2685).
#[tokio::test]
async fn a_source_that_declares_no_links_proposes_none() {
    let pool = scratch().await;
    declare_links(&pool, SOURCE, "jira", serde_json::json!([])).await;
    with_payload(
        &pool,
        "ticket",
        "PAY-261",
        "Blocker",
        serde_json::json!({"fields": {"issuelinks": [
            {"type": {"name": "Blocks", "outward": "blocks"}, "outwardIssue": {"key": "PAY-262"}}
        ]}}),
    )
    .await;
    item(&pool, "ticket", "PAY-262", "Blocked", "").await;

    run_rule(&pool, "source_recorded_relation").await;

    assert!(tray(&pool).await.is_empty());
}

#[tokio::test]
async fn text_that_reads_alike_is_proposed_and_labelled_as_a_guess() {
    let pool = scratch().await;
    let incident = item(
        &pool,
        "ticket",
        "PAY-261",
        "Payout retry storm floods the ledger",
        "The payout retry storm floods the ledger with duplicate transfers.",
    )
    .await;
    let echo = item(
        &pool,
        "page",
        "ENG:Storm",
        "Retry storm runbook",
        "When the payout retry storm floods the ledger, duplicate transfers appear.",
    )
    .await;
    // Negative control: prose with nothing in common. Same source, same
    // corpus, same pass -- only the words differ.
    let unrelated = item(
        &pool,
        "page",
        "ENG:Coffee",
        "Kitchen rota",
        "Whoever finishes the milk buys the milk.",
    )
    .await;

    run_rule(&pool, "similar_text").await;

    let entries = tray(&pool).await;
    let found = between(&entries, &incident, &echo).expect("the two documents read alike");
    assert_eq!(found.link.rule_class, Some(RuleClass::Similarity));
    assert_eq!(found.link.rule.as_deref(), Some("similar_text"));
    let reason = found.link.reason.clone().unwrap();
    assert!(
        reason.starts_with("both mention "),
        "a similarity reason names the overlap: {reason}"
    );
    assert!(
        reason.contains("payout") || reason.contains("ledger") || reason.contains("storm"),
        "the reason must be specific rather than 'these look related': {reason}"
    );

    assert!(
        between(&entries, &incident, &unrelated).is_none(),
        "a rule that fires for everything is as broken as one that never fires"
    );
    assert!(between(&entries, &echo, &unrelated).is_none());
}

/// Two documents that merely share a couple of words are not similar.
///
/// The floor is the whole of this rule's judgement, and a floor of one would
/// pass every assertion in the test above.
#[tokio::test]
async fn a_couple_of_shared_words_is_below_the_similarity_floor() {
    let pool = scratch().await;
    let one = item(&pool, "ticket", "PAY-271", "Payout ledger", "").await;
    let two = item(&pool, "page", "ENG:Two", "Payout ledger", "").await;

    run_rule(&pool, "similar_text").await;

    assert!(
        between(&tray(&pool).await, &one, &two).is_none(),
        "two shared stems is under the floor of {}",
        suggest::SIMILARITY_FLOOR
    );
}

/// A monitor watching a host proposes the asset that *is* that host, and no
/// other asset in the estate.
///
/// Nine negative controls, and each fails a different wrong implementation:
///
/// * an asset with no hostname at all, so the rule cannot be "every asset,
///   every monitor";
/// * a monitor whose host no asset carries, the same test from the other end;
/// * a monitor with neither a URL nor a hostname, whose host is therefore
///   `null` and must join to nothing rather than to every asset that also has
///   none;
/// * `gitea.example.com` against a monitor on `gitea` -- host **equality**,
///   not a prefix, a suffix or a `like`;
/// * an asset whose hostname is `3000`, which a split on the wrong colon piece
///   would match;
/// * an asset whose hostname is `http`, which a URL read that forgot to strip
///   the scheme would match;
/// * a **repository** carrying the very same URL in its payload, so the rule
///   is about monitors and not about every mirrored item with an address;
/// * a monitor carrying **both** a URL and a hostname, whose URL names a host
///   nothing states and whose hostname names an asset -- "the URL where there
///   is one, **else** the hostname" (#479) is a `coalesce` and not a union, and
///   a rule that read both would propose that asset;
/// * and the asset that hostname names, which must therefore stay out of the
///   tray;
/// * a monitor whose hostname is **blank**, which names no host for the same
///   reason a blank hostname property does;
/// * a monitor whose URL is a real string that **names no host** (`/status`,
///   a path somebody typed into the URL field), beside a hostname that names an
///   asset. The `coalesce` picks the *address* and then takes its host, the way
///   `reading_of` picks the target and then renders it -- so a monitor that has
///   a URL is matched on that URL even when it turns out to name nothing, and
///   never quietly on the other key.
#[tokio::test]
async fn a_monitor_proposes_the_asset_whose_hostname_it_watches_and_nothing_else() {
    let pool = scratch().await;
    let watching = monitor(&pool, "1", "knobas-gitea", Some("http://gitea:3000")).await;
    let off_estate = monitor(&pool, "2", "status page", Some("https://status.invalid/")).await;
    let addressless = monitor(&pool, "3", "a ping check", None).await;
    let both_addresses = monitor_payload(
        &pool,
        "4",
        "knobas-teamcity",
        serde_json::json!({
            "id": "4",
            "name": "knobas-teamcity",
            "url": "https://status.invalid/",
            "hostname": "teamcity",
            "address": "https://status.invalid/",
            "state": "up",
        }),
    )
    .await;
    let hostless_url = monitor_payload(
        &pool,
        "6",
        "a url naming no host",
        serde_json::json!({
            "id": "6",
            "name": "a url naming no host",
            "url": "/status",
            "hostname": "teamcity",
            "address": "/status",
            "state": "up",
        }),
    )
    .await;
    let blank_hostname = monitor_payload(
        &pool,
        "5",
        "a blank ping check",
        serde_json::json!({
            "id": "5",
            "name": "a blank ping check",
            "url": serde_json::Value::Null,
            "hostname": "   ",
            "address": "   ",
            "state": "up",
        }),
    )
    .await;
    let not_a_monitor = from(
        &pool,
        "gitea",
        "repo",
        "knobas",
        "knobas",
        "",
        serde_json::json!({ "url": "http://gitea:3000" }),
    )
    .await;

    let gitea = asset(&pool, "knobas-gitea", Some("gitea")).await;
    let namesake = asset(&pool, "gitea-mirror", Some("gitea.example.com")).await;
    let porty = asset(&pool, "three-thousand", Some("3000")).await;
    let schemey = asset(&pool, "scheme", Some("http")).await;
    let hostless = asset(&pool, "no-hostname", None).await;
    let shadowed = asset(&pool, "knobas-teamcity", Some("teamcity")).await;

    let written = run_rule(&pool, "monitor_url_host").await;
    assert_eq!(written, 1, "one host match, one proposal");

    let entries = tray(&pool).await;
    assert_eq!(
        pairs(&entries),
        [(gitea.clone(), watching.clone())].into_iter().collect(),
        "only the asset whose hostname the monitor watches is proposed"
    );

    let proposal = between(&entries, &gitea, &watching).expect("the monitor watches this asset");
    assert_eq!(
        proposal.link.relation, "monitored-by",
        "the asset is monitored by the monitor, not the other way round"
    );
    assert_eq!(proposal.link.from_id, gitea, "the asset is the subject");
    assert_eq!(proposal.link.to_id, watching);
    assert_eq!(proposal.link.rule.as_deref(), Some("monitor_url_host"));
    assert_eq!(proposal.link.rule_class, Some(RuleClass::ExactKey));
    assert_eq!(proposal.link.origin, Origin::Suggested);
    assert!(proposal.link.confirmed_at.is_none());
    assert_eq!(
        proposal.link.reason.as_deref(),
        Some("this monitor watches gitea, which is the asset's hostname"),
        "the reason names the host it matched and the property the asset states it in"
    );

    for (other, why) in [
        (&namesake, "gitea.example.com is not gitea"),
        (&porty, "3000 is the port, not the host"),
        (&schemey, "http is the scheme, not the host"),
        (&hostless, "an asset with no hostname matches nothing"),
    ] {
        assert!(between(&entries, other, &watching).is_none(), "{why}");
    }
    for (id, why) in [
        (
            &off_estate,
            "a monitor whose host no asset carries proposes nothing",
        ),
        (
            &addressless,
            "a monitor with neither a URL nor a hostname proposes nothing",
        ),
        (
            &both_addresses,
            "a monitor with a URL is matched on that host, not on the hostname beside it",
        ),
        (
            &shadowed,
            "and the asset that hostname names is not proposed",
        ),
        (&blank_hostname, "a blank hostname names no host"),
        (
            &hostless_url,
            "a monitor that has a URL is matched on it even when it names no host",
        ),
        (
            &not_a_monitor,
            "a repository is not a monitor, whatever its payload says",
        ),
    ] {
        assert!(
            entries
                .iter()
                .all(|e| e.link.from_id != *id && e.link.to_id != *id),
            "{why}"
        );
    }
}

/// **A ping check reaches the estate's servers** -- the widening of #479, and
/// the pair the rule could not see before it: Kuma fills `hostname` and no
/// `url` for a `ping`, and the estate states a machine's address in an `ip`
/// property rather than a `hostname` one (the three Hetzner servers did until
/// #634; the notebook does since).
///
/// The negative control is one octet off, because the join is equality on the
/// whole address and a rule that matched on a prefix would answer `10.0.0.8`
/// too. The reason has to name the address **and** the property that states
/// it: a reader looking at a proposal about `10.0.0.7` needs to know which of
/// an asset's two address fields the machine read.
#[tokio::test]
async fn a_ping_monitor_proposes_the_asset_whose_ip_it_watches() {
    let pool = scratch().await;
    let pinging = monitor_payload(
        &pool,
        "1",
        "knobas-teamcity",
        serde_json::json!({
            "id": "1",
            "name": "knobas-teamcity",
            "type": "ping",
            "url": serde_json::Value::Null,
            "hostname": "10.0.0.7",
            "address": "10.0.0.7",
            "state": "up",
        }),
    )
    .await;
    let server = asset_properties(
        &pool,
        "vm-teamcity",
        serde_json::json!({ "ip": text_property("10.0.0.7") }),
    )
    .await;
    let neighbour = asset_properties(
        &pool,
        "vm-jira",
        serde_json::json!({ "ip": text_property("10.0.0.8") }),
    )
    .await;

    let written = run_rule(&pool, "monitor_url_host").await;
    assert_eq!(written, 1, "one address match, one proposal");

    let entries = tray(&pool).await;
    assert_eq!(
        pairs(&entries),
        [(server.clone(), pinging.clone())].into_iter().collect(),
        "only the asset whose ip the ping watches is proposed"
    );
    let proposal = between(&entries, &server, &pinging).expect("the ping watches this server");
    assert_eq!(proposal.link.from_id, server, "the asset is the subject");
    assert_eq!(proposal.link.to_id, pinging);
    assert_eq!(proposal.link.relation, "monitored-by");
    assert_eq!(
        proposal.link.reason.as_deref(),
        Some("this monitor watches 10.0.0.7, which is the asset's ip"),
        "the reason names the address and the property that states it"
    );
    assert!(
        between(&entries, &neighbour, &pinging).is_none(),
        "10.0.0.8 is not 10.0.0.7"
    );
}

/// What a monitor watches is its adapter's to declare (#2686): a monitor
/// whose payload shares no key name with Kuma's proposes the asset its
/// declared address names, and one carrying Kuma's keys under that source
/// proposes nothing, since nothing reads `url` or `hostname` any more.
#[tokio::test]
async fn a_monitor_proposes_the_asset_at_its_own_declared_address() {
    let pool = scratch().await;
    declare_address(
        &pool,
        "lighthouse",
        "lighthouse",
        serde_json::json!([["beam", "on"]]),
    )
    .await;
    let beaming = from(
        &pool,
        "lighthouse",
        "monitor",
        "lamp-1",
        "harbour lamp",
        "",
        serde_json::json!({ "beam": { "on": "https://quay.example:8443/health" } }),
    )
    .await;
    let kuma_shaped = from(
        &pool,
        "lighthouse",
        "monitor",
        "lamp-2",
        "kuma-shaped lamp",
        "",
        serde_json::json!({ "url": "http://pier:3000/", "hostname": "pier", "address": "pier" }),
    )
    .await;
    let quay = asset(&pool, "quay", Some("quay.example")).await;
    let pier = asset(&pool, "pier", Some("pier")).await;

    let written = run_rule(&pool, "monitor_url_host").await;

    assert_eq!(written, 1);
    assert_eq!(
        pairs(&tray(&pool).await),
        [(quay, beaming)].into_iter().collect(),
        "only the declared address is read: {kuma_shaped} watches nothing {pier} states"
    );
}

/// Kuma's `map` writes a port check's address as `hostname:port` (#2686),
/// where the rule once read the bare `hostname`: the port stops the host,
/// so the check still finds the asset that states the hostname alone.
#[tokio::test]
async fn a_port_check_s_host_and_port_address_finds_the_asset_by_its_host() {
    let pool = scratch().await;
    let checking = monitor_payload(
        &pool,
        "3",
        "postgres",
        serde_json::json!({
            "id": "3", "name": "postgres", "type": "port",
            "url": serde_json::Value::Null, "hostname": "db.internal", "port": "5432",
            "address": "db.internal:5432", "state": "up",
        }),
    )
    .await;
    let db = asset(&pool, "db", Some("db.internal")).await;

    assert_eq!(run_rule(&pool, "monitor_url_host").await, 1);
    assert_eq!(
        pairs(&tray(&pool).await),
        [(db, checking)].into_iter().collect()
    );
}

/// An asset that states one address in **both** properties is proposed once,
/// and the reason names the `hostname`.
///
/// The shape is a real one and it is why the asset side reads `ip` at all: a
/// Kuma ping carries a bare address, and an estate whose servers state theirs
/// only in a field labelled *Hostname* is exactly the estate the `ip` arm was
/// added for -- so the two arms will meet on the same pair the day somebody
/// fills in both. The tie is broken by the driver's `order by`, whose last key
/// is `c.reason`, and `hostname` sorts before `ip`. Written down because a
/// reason is *stored*: which of the two a reader sees is decided here and
/// nowhere else.
#[tokio::test]
async fn an_asset_stating_one_address_in_both_properties_is_proposed_once() {
    let pool = scratch().await;
    let pinging = monitor_payload(
        &pool,
        "1",
        "knobas-teamcity",
        serde_json::json!({
            "id": "1",
            "name": "knobas-teamcity",
            "type": "ping",
            "url": serde_json::Value::Null,
            "hostname": "10.0.0.7",
            "address": "10.0.0.7",
            "state": "up",
        }),
    )
    .await;
    let server = asset_properties(
        &pool,
        "vm-teamcity",
        serde_json::json!({
            "hostname": text_property("10.0.0.7"),
            "ip": text_property("10.0.0.7"),
        }),
    )
    .await;

    assert_eq!(
        run_rule(&pool, "monitor_url_host").await,
        1,
        "two candidate rows, one proposal"
    );
    let entries = tray(&pool).await;
    assert_eq!(
        pairs(&entries),
        [(server.clone(), pinging.clone())].into_iter().collect(),
    );
    assert_eq!(
        between(&entries, &server, &pinging)
            .expect("the ping watches this server")
            .link
            .reason
            .as_deref(),
        Some("this monitor watches 10.0.0.7, which is the asset's hostname"),
        "the reason a reader is left with is the hostname one"
    );
}

/// The other half of the rule: the host may be stated by a route rather than
/// by a hostname property, and the suggestion goes to the asset the route
/// **lands on**.
///
/// The fixture is `testenv/estate.json`'s own shape, because it is the shape
/// that decides the rule: `route:compose-gitea` is exposed by
/// `asset:wsl-docker`, targets `asset:knobas-gitea` and carries
/// `http://gitea:3000/`, while the seeded monitor `gitea` watches
/// `http://gitea:3000/api/healthz`. The thing answering at that host is Gitea,
/// so the exposing end is the negative here and not the positive. (Until #634
/// the exposer was a Hetzner server and the route a reverse tunnel; the shape
/// is the same.)
#[tokio::test]
async fn a_monitor_proposes_the_asset_a_route_lands_on_not_the_one_exposing_it() {
    let pool = scratch().await;
    let watching = monitor(&pool, "1", "gitea", Some("http://gitea:3000/api/healthz")).await;

    let engine = asset(&pool, "wsl-docker", None).await;
    let gitea = asset(&pool, "knobas-gitea", None).await;
    route(
        &pool,
        &engine,
        Some(&gitea),
        "gitea (compose network)",
        "http://gitea:3000/",
    )
    .await;
    let bystander = asset(&pool, "postgres", None).await;
    route(&pool, &bystander, None, "pgadmin", "https://pgadmin.test/").await;

    let written = run_rule(&pool, "monitor_url_host").await;
    assert_eq!(written, 1, "one route host match, one proposal");

    let entries = tray(&pool).await;
    assert_eq!(
        pairs(&entries),
        [(gitea.clone(), watching.clone())].into_iter().collect(),
        "the asset the route lands on is the one proposed"
    );
    let reason = between(&entries, &gitea, &watching)
        .unwrap()
        .link
        .reason
        .clone()
        .unwrap();
    assert!(
        reason.contains("gitea") && reason.contains("route gitea (compose network)"),
        "the reason names the host and the route that states it: {reason}"
    );
    assert!(
        between(&entries, &engine, &watching).is_none(),
        "the asset that merely opens the door is not what the monitor watches"
    );
    assert!(between(&entries, &bystander, &watching).is_none());
}

/// A route that lands on nothing knobas knows still says something: the asset
/// that exposes it answers at that host, and is the best answer there is.
///
/// `0018` on `target_id`: "a route whose target is deleted is still a route --
/// an endpoint that lands on nothing knobas knows is a legal row".
#[tokio::test]
async fn a_route_with_no_target_credits_the_asset_that_exposes_it() {
    let pool = scratch().await;
    let watching = monitor(&pool, "1", "kuma", Some("https://kuma.knobas.test/status")).await;
    let proxy = asset(&pool, "caddy", None).await;
    route(&pool, &proxy, None, "kuma", "https://kuma.knobas.test/").await;

    assert_eq!(run_rule(&pool, "monitor_url_host").await, 1);
    assert_eq!(
        pairs(&tray(&pool).await),
        [(proxy, watching)].into_iter().collect(),
    );
}

/// An asset both arms find is proposed **once**, and so is an asset exposing
/// several routes on one host.
///
/// The driver guarantees it twice over, and without a fixture that reaches the
/// same pair three times neither half is exercised at all. Which half carries
/// it was measured rather than assumed: deleting the head's `distinct on`
/// leaves this test green, because the tail's `on conflict do nothing` then
/// swallows the duplicate rows. So what is asserted here is the promise --
/// **one proposal** -- and not the clause that happens to keep it.
#[tokio::test]
async fn an_asset_a_monitor_reaches_twice_is_proposed_once() {
    let pool = scratch().await;
    let watching = monitor(&pool, "1", "gitea", Some("http://gitea:3000/api/healthz")).await;
    let gitea = asset(&pool, "knobas-gitea", Some("gitea")).await;
    route(&pool, &gitea, None, "web", "http://gitea:3000/").await;
    route(&pool, &gitea, None, "ssh", "http://gitea:2222/").await;

    let written = run_rule(&pool, "monitor_url_host").await;
    assert_eq!(written, 1, "three candidate rows, one proposal");
    assert_eq!(
        pairs(&tray(&pool).await),
        [(gitea, watching)].into_iter().collect(),
    );
}

/// The four `jsonb_typeof` guards, from the direction that can fail: neither
/// `payload` nor `properties` is a typed column, so a monitor's `url` or
/// `hostname`, or an asset's `hostname` or `ip`, that is not a string is a
/// shape the rule meets and must **miss**.
///
/// ADR-0007's discipline for a payload read outside an adapter is that the
/// failure direction is *absence* and that a test pins it. Without this the
/// four guards could all be deleted and every other assertion would still
/// pass -- `->>` renders a number as its text, so `3000` and `"3000"` are one
/// value to the join, and the pair of well-formed ends carrying the *string*
/// `3000` is here to be what each malformed address would have reached.
#[tokio::test]
async fn an_address_that_is_not_a_string_proposes_nothing() {
    let pool = scratch().await;
    let numeric_url = monitor_payload(
        &pool,
        "1",
        "odd",
        serde_json::json!({ "id": "1", "name": "odd", "url": 3000, "address": 3000, "state": "up" }),
    )
    .await;
    let numeric_ping = monitor_payload(
        &pool,
        "2",
        "odd ping",
        serde_json::json!({
            "id": "2",
            "name": "odd ping",
            "url": serde_json::Value::Null,
            "hostname": 3000,
            "address": [3000],
            "state": "up",
        }),
    )
    .await;
    let numeric_hostname = asset_properties(
        &pool,
        "numeric",
        serde_json::json!({ "hostname": { "kind": "number", "value": 3000 } }),
    )
    .await;
    let numeric_ip = asset_properties(
        &pool,
        "numeric-ip",
        serde_json::json!({ "ip": { "kind": "number", "value": 3000 } }),
    )
    .await;
    // The ends each malformed address would have reached if its guard were gone.
    let three_thousand = asset(&pool, "three-thousand", Some("3000")).await;
    let addressed = monitor(&pool, "3", "numeric", Some("http://3000/")).await;

    let written = run_rule(&pool, "monitor_url_host").await;

    assert_eq!(written, 1, "only the well-formed pair is proposed");
    assert_eq!(
        pairs(&tray(&pool).await),
        [(three_thousand, addressed)].into_iter().collect(),
    );
    for id in [&numeric_url, &numeric_ping, &numeric_hostname, &numeric_ip] {
        assert!(
            tray(&pool)
                .await
                .iter()
                .all(|e| e.link.from_id != *id && e.link.to_id != *id),
            "an address that is not a string contributes no candidate"
        );
    }
}

/// Confirming a monitor suggestion draws the link; dismissing one is
/// remembered, and a later pass does not propose it back.
///
/// Both halves in one corpus so that the pass which must resurrect nothing is
/// the same pass that must leave the confirmed link alone.
#[tokio::test]
async fn a_monitor_suggestion_is_confirmed_or_dismissed_like_any_other() {
    let pool = scratch().await;
    let kept = monitor(&pool, "1", "knobas-gitea", Some("http://gitea:3000")).await;
    let refused = monitor(&pool, "2", "knobas-redis", Some("http://redis:6379")).await;
    let gitea = asset(&pool, "knobas-gitea", Some("gitea")).await;
    let redis = asset(&pool, "knobas-redis", Some("redis")).await;

    assert_eq!(run_rule(&pool, "monitor_url_host").await, 2);
    let entries = tray(&pool).await;
    let accept_me = between(&entries, &gitea, &kept).unwrap().link.clone();
    let dismiss_me = between(&entries, &redis, &refused).unwrap().link.clone();

    suggest::accept(&pool, accept_me.id)
        .await
        .unwrap()
        .expect("there was a proposal to accept");
    suggest::dismiss(&pool, dismiss_me.id)
        .await
        .unwrap()
        .expect("there was a proposal to dismiss");

    // The confirmed one is an ordinary link, on the asset's panel and on the
    // monitor's.
    let on_asset = link::entries_of(&pool, &EntityRef::parse(&gitea).unwrap())
        .await
        .unwrap();
    assert_eq!(
        on_asset
            .iter()
            .map(|e| (e.link.id, e.link.relation.clone()))
            .collect::<Vec<_>>(),
        vec![(accept_me.id, "monitored-by".to_owned())],
        "confirm draws the monitored-by link"
    );
    assert_eq!(
        link::entries_of(&pool, &EntityRef::parse(&kept).unwrap())
            .await
            .unwrap()
            .len(),
        1,
        "and the monitor is linked from its end too"
    );
    assert!(
        link::entries_of(&pool, &EntityRef::parse(&redis).unwrap())
            .await
            .unwrap()
            .is_empty(),
        "dismissing draws nothing"
    );

    // A second pass over the same mirror re-proposes neither.
    assert_eq!(
        run_rule(&pool, "monitor_url_host").await,
        0,
        "an answered pair is not proposed again"
    );
    assert!(
        tray(&pool).await.is_empty(),
        "the tray is empty: one pair is a link, the other is dismissed"
    );
}

// -- idempotence: the property most likely to be quietly broken -------------

/// Running detection twice proposes each suggestion once.
#[tokio::test]
async fn a_second_pass_over_an_unchanged_mirror_proposes_nothing() {
    let pool = scratch().await;
    item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;
    item(&pool, "commit", "c1", "Fix PAY-231", "").await;

    let first = suggest::detect(&pool).await.unwrap();
    assert!(first > 0, "the first pass has something to propose");
    let after_first = pairs(&tray(&pool).await);

    let second = suggest::detect(&pool).await.unwrap();

    assert_eq!(
        second, 0,
        "a second pass over the same mirror proposes nothing"
    );
    assert_eq!(
        pairs(&tray(&pool).await),
        after_first,
        "and the tray is unchanged"
    );
}

/// Re-running detection after a sync does not resurrect a dismissed proposal.
///
/// The sync is real in the way that matters: the branch row is written again,
/// exactly as an incremental run would rewrite it, so the pass that follows has
/// every reason to propose the same thing.
#[tokio::test]
async fn a_dismissed_suggestion_is_not_resurrected_by_a_later_pass() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;

    suggest::detect(&pool).await.unwrap();
    let proposal = between(&tray(&pool).await, &branch, &ticket)
        .expect("the branch proposes its ticket")
        .link
        .id;

    let dismissed = suggest::dismiss(&pool, proposal)
        .await
        .unwrap()
        .expect("the proposal was there to dismiss");
    assert_eq!(dismissed.id, proposal);

    // The mirror moves under it, the way a sync moves it.
    sqlx::query("update sync.item set synced_at = now(), title = title where entity_id = $1")
        .bind(&branch)
        .execute(&pool)
        .await
        .unwrap();

    let written = suggest::detect(&pool).await.unwrap();

    assert_eq!(written, 0, "a dismissal is remembered across a re-sync");
    assert!(
        between(&tray(&pool).await, &branch, &ticket).is_none(),
        "the same suggestion must never be proposed twice"
    );
}

/// A link the user removed is never proposed back (#41 story 9).
///
/// The tombstone `unlink` leaves and the tombstone `dismiss` leaves are the
/// same row in the same state: one mechanism, so removing a link means
/// something to the detector too.
#[tokio::test]
async fn a_link_the_user_unlinked_is_never_proposed_back() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;

    let drawn = link::create(
        &pool,
        &EntityRef::parse(&branch).unwrap(),
        &EntityRef::parse(&ticket).unwrap(),
        "related",
        Origin::Manual,
        None,
        "user",
    )
    .await
    .unwrap();
    link::unlink(&pool, drawn.id).await.unwrap();

    let written = suggest::detect(&pool).await.unwrap();

    assert_eq!(written, 0, "detection may not undo an unlink");
    assert!(between(&tray(&pool).await, &branch, &ticket).is_none());
}

/// The suppression is undirected: removing `A -> B` also suppresses `B -> A`.
///
/// The unique index was directed until migration `0011` made it agree (#70),
/// but the *fact* "these two are connected" never was, and a detector that
/// re-proposed the mirror image of a link the user
/// removed would be exactly the silent resurrection the withdrawal memory
/// exists to prevent.
#[tokio::test]
async fn the_suppression_does_not_care_which_way_round_the_removed_link_was() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;

    // Drawn ticket -> branch; detection proposes branch -> ticket.
    let drawn = link::create(
        &pool,
        &EntityRef::parse(&ticket).unwrap(),
        &EntityRef::parse(&branch).unwrap(),
        "related",
        Origin::Manual,
        None,
        "user",
    )
    .await
    .unwrap();
    link::unlink(&pool, drawn.id).await.unwrap();

    suggest::detect(&pool).await.unwrap();

    assert!(
        between(&tray(&pool).await, &branch, &ticket).is_none(),
        "the same pair the other way round is the same pair"
    );
}

/// A pair that is already linked produces no suggestion (#41 story 17).
#[tokio::test]
async fn a_pair_that_is_already_linked_produces_no_suggestion() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;
    link::create(
        &pool,
        &EntityRef::parse(&branch).unwrap(),
        &EntityRef::parse(&ticket).unwrap(),
        "related",
        Origin::Manual,
        None,
        "user",
    )
    .await
    .unwrap();

    let written = suggest::detect(&pool).await.unwrap();

    assert_eq!(written, 0, "the tray is not filled with things I have done");
    assert!(tray(&pool).await.is_empty());
}

/// Two rules that see the same connection propose it once, in one pass.
///
/// The suppression reads the snapshot its statement started from, so a pass
/// where a branch *and* a commit both name PAY-231 in the same source could
/// write two rows for one pair if the driver did not also de-duplicate within
/// the statement and between rules.
#[tokio::test]
async fn one_connection_seen_by_two_rules_is_proposed_once() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    // A page that both names the key and reads like the ticket: the exact-key
    // rule and the similarity rule are both entitled to propose this pair.
    let page = item(
        &pool,
        "page",
        "ENG:Storm",
        "Payout retry storm floods the ledger",
        "PAY-231: the payout retry storm floods the ledger with duplicate transfers.",
    )
    .await;
    sqlx::query("update sync.item set body_text = $2 where entity_id = $1")
        .bind(&ticket)
        .bind("The payout retry storm floods the ledger with duplicate transfers.")
        .execute(&pool)
        .await
        .unwrap();

    suggest::detect(&pool).await.unwrap();

    let entries = tray(&pool).await;
    let touching: Vec<&suggest::SuggestionEntry> = entries
        .iter()
        .filter(|e| {
            [&e.link.from_id, &e.link.to_id].contains(&&page)
                && [&e.link.from_id, &e.link.to_id].contains(&&ticket)
        })
        .collect();
    assert_eq!(touching.len(), 1, "one connection, one proposal");
    assert_eq!(
        touching[0].link.rule.as_deref(),
        Some("page_text_key"),
        "the specific evidence wins the pair, so the reason is the better one"
    );
}

/// Detection never writes a confirmed link, whatever it proposes.
#[tokio::test]
async fn detection_never_writes_a_confirmed_link() {
    let pool = scratch().await;
    item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;
    item(&pool, "commit", "c1", "Fix PAY-231", "").await;
    item(&pool, "page", "ENG:Storm", "Runbook", "See PAY-231.").await;

    let written = suggest::detect(&pool).await.unwrap();
    assert!(written > 0);

    let (confirmed,): (i64,) =
        sqlx::query_as("select count(*) from knobas.link where confirmed_at is not null")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        confirmed, 0,
        "nothing enters the graph without the user's say-so"
    );
    let (proposals,): (i64,) = sqlx::query_as("select count(*) from knobas.proposed_link")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(proposals, written as i64);
}

// -- what happens when the user answers -------------------------------------

/// An accepted suggestion is an ordinary link, and appears in the links panel.
#[tokio::test]
async fn an_accepted_suggestion_is_indistinguishable_from_a_hand_drawn_link() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;
    // A hand-drawn link on the same branch, to compare against.
    let other = item(&pool, "ticket", "PAY-999", "Something else", "").await;
    let hand = link::create(
        &pool,
        &EntityRef::parse(&branch).unwrap(),
        &EntityRef::parse(&other).unwrap(),
        "related",
        Origin::Manual,
        None,
        "user",
    )
    .await
    .unwrap();

    suggest::detect(&pool).await.unwrap();
    let proposal = between(&tray(&pool).await, &branch, &ticket)
        .expect("the branch proposes its ticket")
        .link
        .clone();

    let accepted = suggest::accept(&pool, proposal.id)
        .await
        .unwrap()
        .expect("there was a proposal to accept");

    assert_eq!(accepted.id, proposal.id, "the row does not move");
    assert!(accepted.confirmed_at.is_some());

    // The panel, from both ends -- the same read every other link arrives
    // through.
    let from_branch = link::entries_of(&pool, &EntityRef::parse(&branch).unwrap())
        .await
        .unwrap();
    let ids: Vec<uuid::Uuid> = from_branch.iter().map(|e| e.link.id).collect();
    assert!(
        ids.contains(&proposal.id),
        "an accepted suggestion is a link"
    );
    assert!(ids.contains(&hand.id), "beside the hand-drawn one");
    let on_ticket = link::entries_of(&pool, &EntityRef::parse(&ticket).unwrap())
        .await
        .unwrap();
    assert_eq!(on_ticket.len(), 1, "and it is on the other end too");

    // Ordinary in the way that matters: it is unlinked by the panel's own
    // action, not by a suggestion-shaped one.
    link::unlink(&pool, proposal.id)
        .await
        .unwrap()
        .expect("an accepted suggestion unlinks like any link");
    assert!(
        link::entries_of(&pool, &EntityRef::parse(&ticket).unwrap())
            .await
            .unwrap()
            .is_empty()
    );

    // ...and the reason survives, because a link that can still say why knobas
    // thought so is more useful than one that cannot.
    assert_eq!(
        accepted.reason.as_deref(),
        Some("the branch name contains PAY-231")
    );
}

/// The links panel cannot show a proposal, and the tray cannot show a link --
/// asserted in both directions on one corpus.
#[tokio::test]
async fn the_panel_shows_no_proposal_and_the_tray_shows_no_link() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;
    let page = item(&pool, "page", "ENG:Storm", "Runbook", "").await;
    let drawn = link::create(
        &pool,
        &EntityRef::parse(&page).unwrap(),
        &EntityRef::parse(&ticket).unwrap(),
        "documents",
        Origin::Manual,
        None,
        "user",
    )
    .await
    .unwrap();

    suggest::detect(&pool).await.unwrap();

    let panel = link::entries_of(&pool, &EntityRef::parse(&ticket).unwrap())
        .await
        .unwrap();
    assert_eq!(
        panel.iter().map(|e| e.link.id).collect::<Vec<_>>(),
        vec![drawn.id],
        "the panel holds the drawn link and nothing knobas merely proposed"
    );
    assert!(
        panel.iter().all(|e| e.link.confirmed_at.is_some()),
        "a links panel showing an unconfirmed guess is a correctness bug"
    );

    let entries = tray(&pool).await;
    assert!(
        entries.iter().all(|e| e.link.confirmed_at.is_none()),
        "the tray holds proposals only"
    );
    assert!(
        !entries.iter().any(|e| e.link.id == drawn.id),
        "a link the user drew is not a suggestion"
    );
    assert!(
        between(&entries, &branch, &ticket).is_some(),
        "and the proposal is there"
    );
}

/// Accepting and dismissing are idempotent, and each says whether it did
/// anything -- which is what lets a caller write one activity line per
/// mutation.
#[tokio::test]
async fn accept_and_dismiss_report_whether_they_changed_anything() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;
    item(&pool, "commit", "c1", "Fix PAY-231", "").await;
    suggest::detect(&pool).await.unwrap();

    let entries = tray(&pool).await;
    let accepted_id = entries[0].link.id;
    let dismissed_id = entries[1].link.id;

    assert!(suggest::accept(&pool, accepted_id).await.unwrap().is_some());
    assert!(
        suggest::accept(&pool, accepted_id).await.unwrap().is_none(),
        "accepting twice accepts once"
    );
    assert!(
        suggest::dismiss(&pool, accepted_id)
            .await
            .unwrap()
            .is_none(),
        "a confirmed link is never tombstoned through the tray's door"
    );
    assert!(
        link::entries_of(&pool, &EntityRef::parse(&ticket).unwrap())
            .await
            .unwrap()
            .iter()
            .any(|e| e.link.id == accepted_id),
        "and it is still in the panel"
    );

    assert!(
        suggest::dismiss(&pool, dismissed_id)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        suggest::dismiss(&pool, dismissed_id)
            .await
            .unwrap()
            .is_none(),
        "dismissing twice dismisses once"
    );
    assert!(
        suggest::accept(&pool, dismissed_id)
            .await
            .unwrap()
            .is_none(),
        "a dismissal is not undone by pressing the other button"
    );

    // An id nothing carries is a different answer from "nothing to do".
    let unknown = Uuid::new_v4();
    assert!(matches!(
        suggest::accept(&pool, unknown).await,
        Err(CoreError::LinkNotFound(_))
    ));
    assert!(matches!(
        suggest::dismiss(&pool, unknown).await,
        Err(CoreError::LinkNotFound(_))
    ));
}

/// Drawing by hand the link knobas had already proposed accepts it, rather
/// than being refused as a duplicate.
///
/// The unique index spans proposals and links alike, so without
/// [`suggest::resolve_edge`] the user is told "already linked" about a pair
/// whose links panel is empty.
#[tokio::test]
async fn drawing_a_proposed_link_by_hand_accepts_the_proposal() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;
    suggest::detect(&pool).await.unwrap();
    let proposal = between(&tray(&pool).await, &branch, &ticket)
        .expect("a proposal")
        .link
        .id;

    let from = EntityRef::parse(&branch).unwrap();
    let to = EntityRef::parse(&ticket).unwrap();
    let refused = link::create(&pool, &from, &to, "related", Origin::Manual, None, "user").await;
    assert!(matches!(refused, Err(CoreError::Duplicate)));

    let mut conn = pool.acquire().await.unwrap();
    let promoted = match suggest::resolve_edge(&mut conn, &from, &to, "related")
        .await
        .unwrap()
    {
        suggest::Edge::Promoted(row) => row,
        other => panic!("the blocker was a proposal, so it is accepted instead: {other:?}"),
    };
    assert_eq!(promoted.id, proposal);
    assert!(promoted.confirmed_at.is_some());
    assert!(
        matches!(
            suggest::resolve_edge(&mut conn, &from, &to, "related")
                .await
                .unwrap(),
            suggest::Edge::Open
        ),
        "a genuine duplicate is still a duplicate"
    );
}

/// Drawing the **reverse** of a live proposal withdraws it and lets the user's
/// link through -- the second symptom recorded on #70.
///
/// Before `0011` this pair was the hole where the directed index and the
/// direction-exact promotion cancelled out: the reversed hand-drawn link
/// bypassed both, so it simply *succeeded*, and left a stale proposal sitting
/// in the tray beside a confirmed link for the same pair.
///
/// **Withdrawn, not confirmed**, and the direction is why. Confirming would
/// store the opposite of what the user drew; story 7's inverse labels would then
/// render it faithfully back at them as the opposite claim. The tombstone is the
/// same one [`suggest::dismiss`] writes, so detection's undirected suppression
/// will not propose it straight back either.
#[tokio::test]
async fn drawing_the_reverse_of_a_proposal_withdraws_it_and_keeps_the_users_direction() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;
    suggest::detect(&pool).await.unwrap();
    let proposal = between(&tray(&pool).await, &branch, &ticket)
        .expect("a proposal")
        .link
        .id;

    // The proposal runs branch -> ticket; the user draws ticket -> branch.
    let from = EntityRef::parse(&ticket).unwrap();
    let to = EntityRef::parse(&branch).unwrap();

    let mut conn = pool.acquire().await.unwrap();
    let withdrawn = match suggest::resolve_edge(&mut conn, &from, &to, "related")
        .await
        .unwrap()
    {
        suggest::Edge::Superseded(row) => row,
        other => panic!("the reversed proposal must be superseded, not {other:?}"),
    };
    assert_eq!(withdrawn.id, proposal);
    assert!(
        withdrawn.confirmed_at.is_none(),
        "it must not be confirmed on the way out -- that would store the opposite \
         of what the user drew"
    );
    // A tombstone, not a delete: `LinkRow` does not carry `deleted_at`, so the
    // column is read where it lives.
    let tombstoned: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("select deleted_at from knobas.link where id = $1")
            .bind(proposal)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        tombstoned.is_some(),
        "withdrawn is a tombstone, never a delete"
    );

    // Out of the tray, and the pair is free for the link the user is drawing.
    assert!(between(&tray(&pool).await, &branch, &ticket).is_none());
    let drawn = link::create(&pool, &from, &to, "related", Origin::Manual, None, "user")
        .await
        .expect("the withdrawal makes room for the user's own link");
    assert_eq!(
        drawn.from_id, ticket,
        "the user's direction is what is stored"
    );
    assert_eq!(drawn.to_id, branch);

    // And the tombstone is the withdrawal memory: detection does not bring it
    // back, in either direction.
    suggest::detect(&pool).await.unwrap();
    assert!(between(&tray(&pool).await, &branch, &ticket).is_none());
    assert!(between(&tray(&pool).await, &ticket, &branch).is_none());
}

/// A **confirmed** link in the way is nobody's to supersede: `Open`, and the
/// caller's insert is what reports the conflict.
///
/// `resolve_edge` may only ever touch a proposal. Widening it to a confirmed row
/// would make hand-drawing a link a way to silently delete one.
#[tokio::test]
async fn a_confirmed_link_is_never_superseded_from_either_direction() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-999", "Unrelated", "").await;
    let branch = item(&pool, "branch", "b9", "feature/none", "").await;
    let from = EntityRef::parse(&ticket).unwrap();
    let to = EntityRef::parse(&branch).unwrap();
    link::create(&pool, &from, &to, "related", Origin::Manual, None, "user")
        .await
        .unwrap();

    let mut conn = pool.acquire().await.unwrap();
    for (a, b) in [(&from, &to), (&to, &from)] {
        assert!(
            matches!(
                suggest::resolve_edge(&mut conn, a, b, "related")
                    .await
                    .unwrap(),
                suggest::Edge::Open
            ),
            "{a} -> {b} must leave the confirmed link alone"
        );
    }
    assert_eq!(
        link::entries_of(&pool, &from).await.unwrap().len(),
        1,
        "the link is untouched"
    );
}

// -- the tray is a query -----------------------------------------------------

/// The tray is scoped to the room it is drawn in, and a proposal belongs to a
/// room if **either** end does.
#[tokio::test]
async fn the_tray_shows_the_proposals_of_the_room_it_is_in() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = from(
        &pool,
        "gitea",
        "branch",
        "tidewater/payout#b1",
        "feature/PAY-231-retry",
        "",
        serde_json::json!({}),
    )
    .await;
    // A connection that touches neither room.
    let other_ticket = from(
        &pool,
        "jira-eu",
        "ticket",
        "EU-1",
        "Something else",
        "",
        serde_json::json!({}),
    )
    .await;
    let other_page = from(
        &pool,
        "jira-eu",
        "page",
        "EU:Notes",
        "Notes",
        "See EU-1.",
        serde_json::json!({}),
    )
    .await;

    suggest::detect(&pool).await.unwrap();

    for room in ["jira", "gitea"] {
        let entries = suggest::proposals(&pool, &[room.to_owned()], None, 50)
            .await
            .unwrap();
        assert_eq!(
            pairs(&entries),
            [(branch.clone(), ticket.clone())].into_iter().collect(),
            "{room} sees the proposal that touches it"
        );
        assert_eq!(
            suggest::proposal_count(&pool, &[room.to_owned()], None)
                .await
                .unwrap(),
            1,
            "and the count says so before the rows are drawn"
        );
    }

    let eu = suggest::proposals(&pool, &["jira-eu".to_owned()], None, 50)
        .await
        .unwrap();
    assert_eq!(
        pairs(&eu),
        [(other_page.clone(), other_ticket.clone())]
            .into_iter()
            .collect()
    );

    // An empty scope is every source, not no source.
    assert_eq!(tray(&pool).await.len(), 2);
    assert_eq!(suggest::proposal_count(&pool, &[], None).await.unwrap(), 2);
}

/// The membership scope #47 adds: a stored context's room passes its member
/// ids, and only proposals touching one of them come back. `Some(&[])` -- a
/// context with no members -- is an honestly empty tray, **not** an unscoped
/// one, because the difference between "no filter" and "a filter nothing
/// passes" is exactly the bug `= any('{}')` conventions exist to keep visible.
#[tokio::test]
async fn the_tray_scopes_by_membership_when_a_context_room_asks() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = from(
        &pool,
        "gitea",
        "branch",
        "tidewater/payout#b1",
        "feature/PAY-231-retry",
        "",
        serde_json::json!({}),
    )
    .await;
    let other_ticket = from(
        &pool,
        "jira-eu",
        "ticket",
        "EU-1",
        "Something else",
        "",
        serde_json::json!({}),
    )
    .await;
    from(
        &pool,
        "jira-eu",
        "page",
        "EU:Notes",
        "Notes",
        "See EU-1.",
        serde_json::json!({}),
    )
    .await;
    suggest::detect(&pool).await.unwrap();

    // Scoped to the ticket: the branch proposal touches it, EU's does not.
    let scoped = suggest::proposals(&pool, &[], Some(std::slice::from_ref(&ticket)), 50)
        .await
        .unwrap();
    assert_eq!(
        pairs(&scoped),
        [(branch.clone(), ticket.clone())].into_iter().collect()
    );
    assert_eq!(
        suggest::proposal_count(&pool, &[], Some(std::slice::from_ref(&ticket)))
            .await
            .unwrap(),
        1
    );

    // Scoped to an unrelated member: nothing, though proposals exist.
    let elsewhere = suggest::proposals(&pool, &[], Some(std::slice::from_ref(&branch)), 50)
        .await
        .unwrap();
    assert_eq!(
        pairs(&elsewhere),
        pairs(&scoped),
        "the branch end scopes too"
    );
    let none = suggest::proposals(&pool, &[], Some(&["note:unrelated".to_owned()]), 50)
        .await
        .unwrap();
    assert!(none.is_empty());

    // And the empty membership is empty, not everything.
    assert!(
        suggest::proposals(&pool, &[], Some(&[]), 50)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        suggest::proposal_count(&pool, &[], Some(&[]))
            .await
            .unwrap(),
        0,
        "{other_ticket} and friends must not leak into a memberless context"
    );
}

/// A proposal whose end the source withdrew is marked, not dropped.
///
/// The tray hydrates through `knobas.entity` for the reason the links panel
/// does: §5a keeps the entity so a link never dangles.
#[tokio::test]
async fn a_withdrawn_end_still_resolves_in_the_tray() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;
    suggest::detect(&pool).await.unwrap();

    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&ticket)
        .execute(&pool)
        .await
        .unwrap();

    let entries = tray(&pool).await;
    let found = between(&entries, &branch, &ticket).expect("the proposal survives the tombstone");
    assert_eq!(found.to.title, "Payout retry storm");
    assert!(
        found.to.deleted_at.is_some(),
        "the withdrawal is a fact the reader is shown, not a filter"
    );
    assert!(found.from.deleted_at.is_none());
}

/// A proposal reaching an entity the mirror never had still resolves.
///
/// knobas' own kinds -- notes, contexts -- have a `knobas.entity` row and no
/// `sync.item`, so the tray's source join has to be a left join or they vanish.
#[tokio::test]
async fn a_proposal_touching_a_knobas_owned_entity_is_still_readable() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let note = entity_only(&pool, "note", "note", "7f2c").await;
    // No rule reaches a note -- they are not in the mirror -- so the proposal
    // is written here exactly the way the driver writes one.
    sqlx::query(
        "insert into knobas.link
                (from_id, to_id, relation, origin, created_by,
                 confirmed_at, rule, rule_class, reason)
         values ($1, $2, 'related', 'suggested', 'knobas',
                 null, 'branch_name_key', 'exact_key', 'the note names PAY-231')",
    )
    .bind(&note)
    .bind(&ticket)
    .execute(&pool)
    .await
    .unwrap();

    let entries = tray(&pool).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].from.entity_id, note);
    assert_eq!(entries[0].from.kind, "note");
    assert_eq!(
        suggest::proposal_count(&pool, &["jira".to_owned()], None)
            .await
            .unwrap(),
        1,
        "the ticket's room holds it, through the end that has a source"
    );
}

/// A proposal without a reason is not storable, because it is not shippable.
#[tokio::test]
async fn the_database_refuses_a_proposal_that_cannot_say_why() {
    let pool = scratch().await;
    let ticket = item(&pool, "ticket", "PAY-231", "Payout retry storm", "").await;
    let branch = item(&pool, "branch", "b1", "feature/PAY-231-retry", "").await;

    let refused = sqlx::query(
        "insert into knobas.link (from_id, to_id, relation, origin, created_by, confirmed_at)
         values ($1, $2, 'related', 'suggested', 'knobas', null)",
    )
    .bind(&branch)
    .bind(&ticket)
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(
        refused
            .as_database_error()
            .and_then(|e| e.code())
            .as_deref(),
        Some("23514"),
        "an unconfirmed row must carry a rule, a class and a reason"
    );
}

/// One written proposal, `age` seconds old, the way the driver writes one.
async fn propose_aged(pool: &PgPool, from: &str, to: &str, age: i32) {
    sqlx::query(
        "insert into knobas.link
                (from_id, to_id, relation, origin, created_by,
                 confirmed_at, rule, rule_class, reason, created_at)
         values ($1, $2, 'related', 'suggested', 'knobas',
                 null, 'branch_name_key', 'exact_key', 'test',
                 now() - make_interval(secs => $3))",
    )
    .bind(from)
    .bind(to)
    .bind(f64::from(age))
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_hub_holds_three_rows_in_the_tray_and_the_rest_are_counted() {
    // #774: under "either item's top ten" one item can carry thousands of
    // proposals. The tray bounds each item to three rows, in SQL, and reports
    // what it left out.
    let pool = scratch().await;
    let hub = entity_only(&pool, "note", "note", "hub").await;
    let mut spokes = Vec::new();
    for i in 0..6 {
        let spoke = entity_only(&pool, "note", "note", &format!("spoke-{i}")).await;
        // spoke-0 is the oldest, spoke-5 the newest.
        propose_aged(&pool, &hub, &spoke, 100 - i * 10).await;
        spokes.push(spoke);
    }
    // Two items that have nothing to do with the hub, and one proposal each
    // side of a pair of its own: other items are unaffected.
    let a = entity_only(&pool, "note", "note", "a").await;
    let b = entity_only(&pool, "note", "note", "b").await;
    propose_aged(&pool, &a, &b, 1000).await;

    let rows = suggest::proposals(&pool, &[], None, 200).await.unwrap();
    let touching_hub: Vec<&str> = rows
        .iter()
        .filter(|e| e.from.entity_id == hub || e.to.entity_id == hub)
        .map(|e| {
            if e.from.entity_id == hub {
                e.to.entity_id.as_str()
            } else {
                e.from.entity_id.as_str()
            }
        })
        .collect();
    assert_eq!(
        touching_hub,
        [spokes[5].as_str(), spokes[4].as_str(), spokes[3].as_str()],
        "the hub's three newest proposals, newest first"
    );
    assert!(
        rows.iter()
            .any(|e| e.from.entity_id == a && e.to.entity_id == b),
        "an item the hub does not touch keeps its row, however old"
    );
    assert_eq!(rows.len(), 4);

    let more = suggest::proposal_overflow(&pool, &[], None, &rows)
        .await
        .unwrap();
    assert_eq!(more.len(), 1, "only the hub overflows");
    assert_eq!(more[0].item.entity_id, hub);
    assert_eq!(more[0].more, 3, "six proposals, three drawn");

    assert_eq!(
        suggest::proposal_count(&pool, &[], None).await.unwrap(),
        7,
        "the heading's count is every proposal, drawn or not"
    );
    let first_two = suggest::proposals(&pool, &[], None, 2).await.unwrap();
    assert_eq!(first_two.len(), 2, "the tray's own limit still holds");
    let more = suggest::proposal_overflow(&pool, &[], None, &first_two)
        .await
        .unwrap();
    assert_eq!(
        (more[0].item.entity_id.as_str(), more[0].more),
        (hub.as_str(), 4),
        "the count is of what the tray did not draw, wherever the limit cut it"
    );

    // A stored context holding both ends of a pair draws that pair once.
    let both = suggest::proposals(&pool, &[], Some(&[a.clone(), b.clone()]), 50)
        .await
        .unwrap();
    assert_eq!(both.len(), 1);
}

#[tokio::test]
async fn rows_a_full_hub_leaves_out_do_not_count_against_the_other_item() {
    // The bound is on drawn rows (#774): an item whose newest proposals point
    // at hubs already holding three rows still draws its own, older ones.
    // Ranking every proposal instead would hide it behind rows nobody sees.
    let pool = scratch().await;
    let x = entity_only(&pool, "note", "note", "x").await;
    let y = entity_only(&pool, "note", "note", "y").await;
    propose_aged(&pool, &x, &y, 1000).await;
    for h in 0..3 {
        let hub = entity_only(&pool, "note", "note", &format!("hub-{h}")).await;
        propose_aged(&pool, &hub, &x, 500).await;
        for i in 0..3 {
            let spoke = entity_only(&pool, "note", "note", &format!("spoke-{h}-{i}")).await;
            propose_aged(&pool, &hub, &spoke, 100 - i).await;
        }
    }

    let rows = suggest::proposals(&pool, &[], None, 50).await.unwrap();
    assert_eq!(rows.len(), 10, "three per hub and the x-y pair");
    assert!(
        rows.iter()
            .any(|e| e.from.entity_id == x && e.to.entity_id == y),
        "x's own pair is drawn though its three newest rows were left out"
    );
    assert!(
        !rows.iter().any(|e| e.to.entity_id == x),
        "the hubs hold their three newest"
    );
}

#[tokio::test]
async fn a_hub_newer_than_everything_else_does_not_empty_the_tray() {
    // The read ranks only the newest slice of the room (a hundred rows at this
    // limit). A hub whose proposals fill that slice must make the read look
    // further, not answer a tray that is short of what the room holds.
    let pool = scratch().await;
    let hub = entity_only(&pool, "note", "note", "hub").await;
    for i in 0..150 {
        let spoke = entity_only(&pool, "note", "note", &format!("spoke-{i}")).await;
        propose_aged(&pool, &hub, &spoke, 100 + (150 - i)).await;
    }
    let mut older = Vec::new();
    for i in 0..3 {
        let a = entity_only(&pool, "note", "note", &format!("old-a-{i}")).await;
        let b = entity_only(&pool, "note", "note", &format!("old-b-{i}")).await;
        propose_aged(&pool, &a, &b, 10_000 + i).await;
        older.push(a);
    }

    let rows = suggest::proposals(&pool, &[], None, 5).await.unwrap();
    let from: Vec<&str> = rows.iter().map(|e| e.from.entity_id.as_str()).collect();
    assert_eq!(
        from,
        [&hub, &hub, &hub, &older[0], &older[1]],
        "the hub's three, then the older pairs the hub's rows had buried"
    );
}
