//! One rule, two implementations, against a real PostgreSQL (#277).
//!
//! A declared payload path is resolved twice in this codebase: in Rust, by
//! `knobas_core::payload`'s resolvers, which is what the contract battery
//! certifies an adapter's declarations with; and in SQL, by
//! `declared_string!`, `declared_flag!` and `declared_list!`, which is what
//! every reader actually runs -- the project census is a pass over the whole
//! live corpus and the mini board narrows inside its own statement, so pulling
//! payloads into Rust to resolve them is not on offer.
//!
//! Two implementations of one rule drift. This is the pin: every case below
//! goes through **both**, and the assertion is that they agree *and* that they
//! agree on the stated answer. A case whose expected value were read out of
//! one of the two would be a tautology; each is written out.
//!
//! The cases are the failure directions ADR-0007 requires pinned, at the level
//! the resolution itself decides them: a candidate that lands on an object, a
//! blank string, a key an object does not have, a source that declares
//! nothing, a kind that declares nothing, a field that declares nothing.

use knobas_core::payload::{
    Declarations, KindPaths, ListPath, ParentPath, PayloadPath, ProjectPath, resolve_flag,
    resolve_list, resolve_names_as_parent, resolve_parent_key, resolve_parents,
    resolve_project_path, resolve_string,
};
use sqlx::{PgPool, Row};

/// A migrated, empty database of this test's own.
async fn scratch() -> PgPool {
    knobas_db::test_util::scratch_database("payload_paths")
        .await
        .pool(4)
        .await
        .expect("a pool onto this test's own database")
}

/// One live mirror item, carrying the payload it is given.
async fn item(pool: &PgPool, source: &str, kind: &str, key: &str, payload: &serde_json::Value) {
    let id = format!("{source}:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
        .bind(&id)
        .bind(kind)
        .bind(key)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1,$2,$3,$4,'',$5)",
    )
    .bind(&id)
    .bind(source)
    .bind(kind)
    .bind(key)
    .bind(payload)
    .execute(pool)
    .await
    .unwrap();
}

/// The statement a reader takes: one row per mirrored item, its declared
/// status, priority and merged flag resolved the way the mini board and the
/// merge pass resolve them.
const RESOLVED: &str = concat!(
    "select i.entity_id, ",
    knobas_core::declared_string!("$1", "status_name"),
    " as status, ",
    knobas_core::declared_string!("$1", "priority"),
    " as priority, ",
    knobas_core::declared_flag!("$1", "merged"),
    " as merged, (select array_agg(value order by value) from ",
    knobas_core::declared_list!("$1", "reviewers"),
    " lst) as reviewers
       from sync.live_item i
      where i.entity_id = $2"
);

/// What one item's declared fields resolve to, through the database.
struct Resolved {
    status: Option<String>,
    priority: Option<String>,
    merged: Option<bool>,
    reviewers: Vec<String>,
}

async fn in_sql(pool: &PgPool, declarations: &Declarations, entity_id: &str) -> Resolved {
    let row = sqlx::query(RESOLVED)
        .bind(declarations.as_param())
        .bind(entity_id)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|e| panic!("{entity_id} must resolve: {e}"));
    Resolved {
        status: row.get("status"),
        priority: row.get("priority"),
        merged: row.get("merged"),
        reviewers: row
            .get::<Option<Vec<String>>, _>("reviewers")
            .unwrap_or_default(),
    }
}

/// The same four questions asked of the payload in Rust.
fn in_rust(
    declarations: &Declarations,
    source: &str,
    kind: &str,
    payload: &serde_json::Value,
) -> Resolved {
    let empty = KindPaths::default();
    let paths = declarations.get(source, kind).unwrap_or(&empty);
    let mut reviewers = resolve_list(payload, &paths.reviewers);
    reviewers.sort();
    Resolved {
        status: resolve_string(payload, &paths.status_name),
        priority: resolve_string(payload, &paths.priority),
        merged: resolve_flag(payload, &paths.merged),
        reviewers,
    }
}

/// Run one case through both implementations and assert they agree with each
/// other **and** with the stated answer.
async fn both(
    pool: &PgPool,
    declarations: &Declarations,
    source: &str,
    kind: &str,
    key: &str,
    payload: serde_json::Value,
    expected: (Option<&str>, Option<&str>, Option<bool>, &[&str]),
) {
    item(pool, source, kind, key, &payload).await;
    let sql = in_sql(pool, declarations, &format!("{source}:{key}")).await;
    let rust = in_rust(declarations, source, kind, &payload);
    let (status, priority, merged, reviewers) = expected;
    let reviewers: Vec<String> = reviewers.iter().map(|r| (*r).to_owned()).collect();

    assert_eq!(sql.status.as_deref(), status, "SQL status for {key}");
    assert_eq!(rust.status.as_deref(), status, "Rust status for {key}");
    assert_eq!(sql.priority.as_deref(), priority, "SQL priority for {key}");
    assert_eq!(
        rust.priority.as_deref(),
        priority,
        "Rust priority for {key}"
    );
    assert_eq!(sql.merged, merged, "SQL merged for {key}");
    assert_eq!(rust.merged, merged, "Rust merged for {key}");
    assert_eq!(sql.reviewers, reviewers, "SQL reviewers for {key}");
    assert_eq!(rust.reviewers, reviewers, "Rust reviewers for {key}");
}

/// Jira Data Center's spellings, and a source that spells a status flat.
fn declarations() -> Declarations {
    Declarations::empty()
        .with(
            "jira",
            vec![KindPaths {
                kind: "ticket".to_owned(),
                status_name: vec![
                    PayloadPath::of(["fields", "status", "name"]),
                    PayloadPath::of(["status"]),
                ],
                priority: vec![PayloadPath::of(["fields", "priority", "name"])],
                ..KindPaths::default()
            }],
        )
        .with(
            "gitea",
            vec![KindPaths {
                kind: "pr".to_owned(),
                merged: vec![PayloadPath::of(["merged"])],
                reviewers: vec![ListPath {
                    at: PayloadPath::of(["requested_reviewers"]),
                    entry: PayloadPath::of(["login"]),
                }],
                ..KindPaths::default()
            }],
        )
}

#[tokio::test]
async fn a_declared_path_resolves_the_same_in_sql_and_in_rust() {
    let pool = scratch().await;
    let declarations = declarations();

    both(
        &pool,
        &declarations,
        "jira",
        "ticket",
        "PAY-1",
        serde_json::json!({ "fields": {
            "status": { "name": "In Progress" },
            "priority": { "name": "High" }
        }}),
        (Some("In Progress"), Some("High"), None, &[]),
    )
    .await;

    // The second candidate, which is what a `coalesce` arm used to be: the
    // first lands on nothing, the flat spelling answers.
    both(
        &pool,
        &declarations,
        "jira",
        "ticket",
        "PAY-2",
        serde_json::json!({ "status": "To Do" }),
        (Some("To Do"), None, None, &[]),
    )
    .await;

    both(
        &pool,
        &declarations,
        "gitea",
        "pr",
        "tidewater/payout#7",
        serde_json::json!({
            "merged": true,
            "requested_reviewers": [{ "login": "tom.reyes" }, { "login": "mara.lindqvist" }]
        }),
        (None, None, Some(true), &["mara.lindqvist", "tom.reyes"]),
    )
    .await;
}

/// The miss directions, both implementations, one case each. A path that lands
/// on an object, on a blank string or on nothing at all contributes **no**
/// value -- `->>` would have stringified the object into `{"id":3}`, which is
/// a guess dressed as an observation.
#[tokio::test]
async fn a_path_that_lands_on_no_usable_value_misses_in_both() {
    let pool = scratch().await;
    let declarations = declarations();

    both(
        &pool,
        &declarations,
        "jira",
        "ticket",
        "PAY-10",
        serde_json::json!({ "fields": { "status": { "name": { "id": 3 } } } }),
        (None, None, None, &[]),
    )
    .await;
    both(
        &pool,
        &declarations,
        "jira",
        "ticket",
        "PAY-11",
        serde_json::json!({ "fields": { "status": { "name": "   " } } }),
        (None, None, None, &[]),
    )
    .await;
    both(
        &pool,
        &declarations,
        "jira",
        "ticket",
        "PAY-12",
        serde_json::json!({ "fields": { "status": serde_json::Value::Null } }),
        (None, None, None, &[]),
    )
    .await;
    // A flag is a boolean or it is nothing, and a list that is not an array
    // yields nothing rather than raising -- `jsonb_array_elements` raises on a
    // scalar, which would fail the read for every source at once.
    both(
        &pool,
        &declarations,
        "gitea",
        "pr",
        "tidewater/payout#8",
        serde_json::json!({ "merged": "true", "requested_reviewers": { "login": "mara" } }),
        (None, None, None, &[]),
    )
    .await;
    both(
        &pool,
        &declarations,
        "gitea",
        "pr",
        "tidewater/payout#9",
        serde_json::json!({ "requested_reviewers": serde_json::Value::Null }),
        (None, None, None, &[]),
    )
    .await;
}

/// Three ways a declaration can be absent, and all three miss rather than
/// falling back on a shape knobas happens to recognise. This is the clause
/// that makes "a kind that declares no path is a miss, never a guess" a fact
/// about the code rather than a promise on a doc comment: the payload below is
/// Jira-shaped in every case, and no reader may read it.
#[tokio::test]
async fn an_undeclared_source_kind_or_field_misses_in_both() {
    let pool = scratch().await;
    let declarations = declarations();
    let jira_shaped = serde_json::json!({ "fields": {
        "status": { "name": "In Progress" }, "priority": { "name": "High" }
    }});

    // A source nothing declares for.
    both(
        &pool,
        &declarations,
        "jira-eu",
        "ticket",
        "PAY-20",
        jira_shaped.clone(),
        (None, None, None, &[]),
    )
    .await;
    // A kind this source does not declare: Jira declares `ticket` only.
    both(
        &pool,
        &declarations,
        "jira",
        "page",
        "PAY-21",
        jira_shaped.clone(),
        (None, None, None, &[]),
    )
    .await;
    // A field this kind does not declare: Jira's `ticket` declares no merged
    // flag and no reviewers, and this pull-request-shaped payload carries
    // both.
    both(
        &pool,
        &declarations,
        "jira",
        "ticket",
        "PAY-22",
        serde_json::json!({
            "merged": true,
            "requested_reviewers": [{ "login": "mara" }],
            "fields": { "status": { "name": "In Progress" } }
        }),
        (Some("In Progress"), None, None, &[]),
    )
    .await;
    // Nobody declares anything at all.
    both(
        &pool,
        &Declarations::empty(),
        "jira",
        "ticket",
        "PAY-23",
        jira_shaped,
        (None, None, None, &[]),
    )
    .await;
}

// -- the parent declaration (ADR-0018, #595) ---------------------------------
//
// The deputy's ruling of 2026-10-11 on #594 freezes one `at` with two shapes
// on one condition: the branch on shape lives in exactly one SQL macro
// (`declared_parents!`, read through `declared_parent_names!`) and one Rust
// resolver (`resolve_parents`), held together here. Every `under:` read goes
// through them. So every case below runs through both, and states its answer.

/// A parent as the comparison sees it: its kind and the names it answers to,
/// in chain order, outermost first.
type Chain = Vec<(String, Vec<String>)>;

/// The chain the SQL macro yields for one item, ordered by its position and,
/// inside a parent, by the order its names were declared in.
async fn chain_in_sql(pool: &PgPool, declarations: &Declarations, entity_id: &str) -> Chain {
    const PARENTS: &str = concat!(
        "select p.pos, p.kind from sync.live_item i cross join lateral ",
        knobas_core::declared_parents!("$1"),
        " p where i.entity_id = $2 order by p.pos"
    );
    const NAMES: &str = concat!(
        "select n.pos, n.name from sync.live_item i cross join lateral ",
        knobas_core::declared_parent_names!("$1"),
        " n where i.entity_id = $2 order by n.pos, n.name_ord"
    );
    let parents: Vec<(i64, String)> = sqlx::query_as(PARENTS)
        .bind(declarations.as_param())
        .bind(entity_id)
        .fetch_all(pool)
        .await
        .unwrap_or_else(|e| panic!("{entity_id}'s parents must resolve: {e}"));
    let names: Vec<(i64, String)> = sqlx::query_as(NAMES)
        .bind(declarations.as_param())
        .bind(entity_id)
        .fetch_all(pool)
        .await
        .unwrap_or_else(|e| panic!("{entity_id}'s parent names must resolve: {e}"));
    parents
        .into_iter()
        .map(|(pos, kind)| {
            let of_this: Vec<String> = names
                .iter()
                .filter(|(at, _)| *at == pos)
                .map(|(_, name)| name.clone())
                .collect();
            (kind, of_this)
        })
        .collect()
}

/// The names one item answers to **as a parent**, through the database,
/// sorted: the SQL side is a set.
async fn self_names_in_sql(
    pool: &PgPool,
    declarations: &Declarations,
    entity_id: &str,
) -> Vec<String> {
    const SELF: &str = concat!(
        "select s.name from sync.live_item i cross join lateral ",
        knobas_core::declared_names_as_parent!("$1"),
        " s where i.entity_id = $2 order by s.name"
    );
    sqlx::query_scalar(SELF)
        .bind(declarations.as_param())
        .bind(entity_id)
        .fetch_all(pool)
        .await
        .unwrap_or_else(|e| panic!("{entity_id}'s own names must resolve: {e}"))
}

/// Run one item through both implementations of the parent read and assert
/// they agree with each other **and** with the stated chain and own names.
#[allow(clippy::too_many_arguments)]
async fn both_parents(
    pool: &PgPool,
    declarations: &Declarations,
    source: &str,
    kind: &str,
    key: &str,
    payload: serde_json::Value,
    chain: &[(&str, &[&str])],
    own_names: &[&str],
) {
    item(pool, source, kind, key, &payload).await;
    let id = format!("{source}:{key}");
    let expected: Chain = chain
        .iter()
        .map(|(kind, names)| {
            (
                (*kind).to_owned(),
                names.iter().map(|n| (*n).to_owned()).collect(),
            )
        })
        .collect();

    let empty = KindPaths::default();
    let declared = declarations.get(source, kind).unwrap_or(&empty);
    let rust: Chain = resolve_parents(&payload, &declared.parent)
        .into_iter()
        .map(|parent| (parent.kind, parent.names))
        .collect();
    assert_eq!(rust, expected, "Rust parent chain for {key}");
    assert_eq!(
        chain_in_sql(pool, declarations, &id).await,
        expected,
        "SQL parent chain for {key}"
    );

    let mut own: Vec<String> = own_names.iter().map(|n| (*n).to_owned()).collect();
    own.sort();
    let mut rust_own = resolve_names_as_parent(&payload, kind, declarations.of_source(source));
    rust_own.sort();
    assert_eq!(rust_own, own, "Rust names {key} answers to as a parent");
    assert_eq!(
        self_names_in_sql(pool, declarations, &id).await,
        own,
        "SQL names {key} answers to as a parent"
    );
}

/// Gitea's repo as one object, Confluence's chain as an array, and a Jira
/// ticket with two places its parent may be -- the shapes #595 to #599
/// declare.
fn parent_declarations() -> Declarations {
    let repo = |at: &[&str]| ParentPath {
        kind: "repo".to_owned(),
        at: PayloadPath::of(at.iter().copied()),
        names: vec![PayloadPath::of(["full_name"]), PayloadPath::of(["name"])],
        key: Vec::new(),
    };
    Declarations::empty()
        .with(
            "gitea",
            vec![
                KindPaths {
                    kind: "commit".to_owned(),
                    parent: vec![repo(&["repository"])],
                    ..KindPaths::default()
                },
                KindPaths {
                    kind: "pr".to_owned(),
                    parent: vec![repo(&["base", "repo"])],
                    ..KindPaths::default()
                },
            ],
        )
        .with(
            "confluence",
            vec![KindPaths {
                kind: "page".to_owned(),
                parent: vec![ParentPath {
                    kind: "page".to_owned(),
                    at: PayloadPath::of(["ancestors"]),
                    names: vec![PayloadPath::of(["title"])],
                    key: Vec::new(),
                }],
                ..KindPaths::default()
            }],
        )
        .with(
            "jira",
            vec![KindPaths {
                kind: "ticket".to_owned(),
                parent: vec![
                    ParentPath {
                        kind: "ticket".to_owned(),
                        at: PayloadPath::of(["fields", "epic"]),
                        names: vec![PayloadPath::of(["key"])],
                        key: Vec::new(),
                    },
                    ParentPath {
                        kind: "ticket".to_owned(),
                        at: PayloadPath::of(["fields", "parent"]),
                        names: vec![PayloadPath::of(["key"])],
                        key: Vec::new(),
                    },
                ],
                ..KindPaths::default()
            }],
        )
}

/// Both shapes `at` may take: one object is the direct parent, an array is the
/// whole chain, outermost first. A blank or non-string name is dropped from
/// its parent and the parent stays; a non-object element is dropped from the
/// chain.
#[tokio::test]
async fn a_parent_resolves_the_same_in_sql_and_in_rust_in_both_shapes() {
    let pool = scratch().await;
    let declarations = parent_declarations();

    both_parents(
        &pool,
        &declarations,
        "gitea",
        "commit",
        "tidewater/payout-service@c90d11",
        serde_json::json!({
            "sha": "c90d11",
            "repository": { "full_name": "tidewater/payout-service", "name": "payout-service" }
        }),
        &[("repo", &["tidewater/payout-service", "payout-service"])],
        &[],
    )
    .await;

    both_parents(
        &pool,
        &declarations,
        "confluence",
        "page",
        "4711",
        serde_json::json!({
            "title": "SEPA retries",
            "ancestors": [
                { "title": "Runbooks" },
                "not an object",
                { "title": "  " },
                { "title": "Payments" }
            ]
        }),
        &[
            ("page", &["Runbooks"]),
            ("page", &[]),
            ("page", &["Payments"]),
        ],
        // A page is itself a parent kind Confluence declares, so it answers
        // to its own title.
        &["SEPA retries"],
    )
    .await;
}

/// Candidates in declaration order, the first whose `at` resolves winning --
/// the rule every declared path here follows. A ticket carrying both an epic
/// and a parent is under its epic; one carrying only a parent is under that.
#[tokio::test]
async fn the_first_parent_candidate_that_resolves_wins_in_both() {
    let pool = scratch().await;
    let declarations = parent_declarations();

    both_parents(
        &pool,
        &declarations,
        "jira",
        "ticket",
        "PAY-231",
        serde_json::json!({
            "key": "PAY-231",
            "fields": { "epic": { "key": "PAY-100" }, "parent": { "key": "PAY-7" } }
        }),
        &[("ticket", &["PAY-100"])],
        &["PAY-231"],
    )
    .await;
    both_parents(
        &pool,
        &declarations,
        "jira",
        "ticket",
        "PAY-232",
        serde_json::json!({
            "key": "PAY-232",
            "fields": { "epic": "PAY-100", "parent": { "key": "PAY-7" } }
        }),
        &[("ticket", &["PAY-7"])],
        &["PAY-232"],
    )
    .await;
}

// -- the chain of projects (#1019) -------------------------------------------

/// A project chain as both sides are compared: `(key, name)`, outermost first.
type ProjectChain = Vec<(String, Option<String>)>;

/// One item's chain through `declared_project_path!` and through
/// `resolve_project_path`, under `declarations` for source `pc`, kind `cfg`.
async fn project_chains(
    pool: &PgPool,
    declarations: &Declarations,
    key: &str,
    payload: serde_json::Value,
) -> (ProjectChain, ProjectChain) {
    const CHAIN: &str = concat!(
        "select ",
        knobas_core::declared_project_path!("$1"),
        " from sync.live_item i where i.entity_id = $2"
    );
    item(pool, "pc", "cfg", key, &payload).await;
    let sql: serde_json::Value = sqlx::query_scalar(CHAIN)
        .bind(declarations.as_param())
        .bind(format!("pc:{key}"))
        .fetch_one(pool)
        .await
        .unwrap_or_else(|e| panic!("{key}'s project chain must resolve: {e}"));
    let sql = sql
        .as_array()
        .expect("the chain is a jsonb array")
        .iter()
        .map(|p| {
            (
                p["key"].as_str().unwrap().to_owned(),
                p["name"].as_str().map(str::to_owned),
            )
        })
        .collect();
    let rust = declarations
        .get("pc", "cfg")
        .map(|d| resolve_project_path(&payload, &d.project_path))
        .unwrap_or_default()
        .into_iter()
        .map(|p| (p.key, p.name))
        .collect();
    (sql, rust)
}

/// Two candidates: the first leads to a string on these records, so the
/// second wins; each project's key is `id`, else `key`.
fn project_declarations() -> Declarations {
    Declarations::empty().with(
        "pc",
        vec![KindPaths {
            kind: "cfg".to_owned(),
            project_path: vec![
                ProjectPath {
                    at: PayloadPath::of(["chain"]),
                    key: vec![PayloadPath::of(["id"])],
                    name: vec![],
                },
                ProjectPath {
                    at: PayloadPath::of(["projectPath"]),
                    key: vec![PayloadPath::of(["id"]), PayloadPath::of(["key"])],
                    name: vec![PayloadPath::of(["name"])],
                },
            ],
            ..KindPaths::default()
        }],
    )
}

#[tokio::test]
async fn a_project_chain_resolves_the_same_in_sql_and_in_rust() {
    let pool = scratch().await;
    let (sql, rust) = project_chains(
        &pool,
        &project_declarations(),
        "C1",
        serde_json::json!({
            "chain": "not an array",
            "projectPath": [
                { "id": "Pay", "name": "Payments" },
                "not an object",
                { "id": "  ", "name": "blank key is left out" },
                { "key": "Pay_Out", "name": "  " },
                { "id": "Pay_Out_Deploy", "name": " Deploy " }
            ]
        }),
    )
    .await;
    let expected: ProjectChain = vec![
        ("Pay".to_owned(), Some("Payments".to_owned())),
        ("Pay_Out".to_owned(), None),
        ("Pay_Out_Deploy".to_owned(), Some("Deploy".to_owned())),
    ];
    assert_eq!(sql, expected);
    assert_eq!(rust, expected);
}

// -- the parent's key (#2684) ---------------------------------------------------
//
// What context membership and the reach walk join on: `declared_parent_key!`
// in SQL, `resolve_parent_key` in Rust.

/// One item's parent key, through each implementation.
async fn parent_keys(
    pool: &PgPool,
    declarations: &Declarations,
    key: &str,
    payload: serde_json::Value,
) -> (Option<String>, Option<String>) {
    const KEY: &str = concat!(
        "select ",
        knobas_core::declared_parent_key!("$1"),
        " as key from sync.live_item i where i.entity_id = $2"
    );
    item(pool, "berths", "ticket", key, &payload).await;
    let sql: Option<String> = sqlx::query_scalar(KEY)
        .bind(declarations.as_param())
        .bind(format!("berths:{key}"))
        .fetch_one(pool)
        .await
        .unwrap_or_else(|e| panic!("{key}'s parent key must resolve: {e}"));
    let empty = KindPaths::default();
    let declared = declarations.get("berths", "ticket").unwrap_or(&empty);
    (sql, resolve_parent_key(&payload, &declared.parent))
}

fn keyed_parents() -> Declarations {
    let parent = |at: &[&str], key: &str| ParentPath {
        kind: "ticket".to_owned(),
        at: PayloadPath::of(at.iter().copied()),
        names: vec![PayloadPath::of(["title"])],
        key: vec![PayloadPath::of(["nope"]), PayloadPath::of([key])],
    };
    Declarations::empty().with(
        "berths",
        vec![KindPaths {
            kind: "ticket".to_owned(),
            parent: vec![parent(&["moored_under"], "ref"), parent(&["chain"], "id")],
            ..KindPaths::default()
        }],
    )
}

#[tokio::test]
async fn a_parents_key_resolves_the_same_in_sql_and_in_rust() {
    let pool = scratch().await;
    let declarations = keyed_parents();
    for (key, payload, expected) in [
        (
            "K1",
            serde_json::json!({ "moored_under": { "ref": " BERTH-3 " } }),
            Some("BERTH-3"),
        ),
        (
            "K2",
            serde_json::json!({ "moored_under": { "title": "no key" }, "chain": [{ "id": "A" }, { "id": "B" }] }),
            Some("B"),
        ),
        (
            "K3",
            serde_json::json!({ "moored_under": { "ref": "  " } }),
            None,
        ),
        ("K4", serde_json::json!({ "moored_under": "BERTH-3" }), None),
        ("K5", serde_json::json!({ "chain": [] }), None),
        (
            "K8",
            serde_json::json!({ "chain": [{ "id": "A" }, 4] }),
            None,
        ),
        (
            "K9",
            serde_json::json!({ "moored_under": { "ref": 7 } }),
            None,
        ),
        (
            "K6",
            serde_json::json!({ "fields": { "parent": { "key": "PAY-1" } } }),
            None,
        ),
    ] {
        let (sql, rust) = parent_keys(&pool, &declarations, key, payload).await;
        assert_eq!(sql.as_deref(), expected, "{key} in SQL");
        assert_eq!(rust.as_deref(), expected, "{key} in Rust");
    }
    let (sql, rust) = parent_keys(
        &pool,
        &Declarations::empty(),
        "K7",
        serde_json::json!({ "moored_under": { "ref": "BERTH-3" } }),
    )
    .await;
    assert_eq!((sql, rust), (None, None), "no declarations, no key");
}

// -- a record's thread and who it mentions (#2682, #2683) ----------------------
//
// The conversation reads a thread and its mentions in Rust (`resolve_comments`,
// `resolve_list` over the kind's own `mentions`); the Inbox reads them in SQL
// (`declared_comments!`, `declared_mentions!`). If the two drift, the Inbox and
// the conversation disagree on whether a comment mentions the reader (the
// final whole-branch review of #2638, finding 10).

fn threaded() -> Declarations {
    use knobas_core::payload::CommentPath;
    let remarks = |at: &str| CommentPath {
        at: PayloadPath::of([at]),
        body: vec![PayloadPath::of(["text"]), PayloadPath::of(["said"])],
        mentions: vec![
            ListPath {
                at: PayloadPath::of(["pinged"]),
                entry: PayloadPath::of(["handle"]),
            },
            ListPath {
                at: PayloadPath::of(["cc"]),
                entry: PayloadPath::of(["who"]),
            },
        ],
        ..CommentPath::default()
    };
    Declarations::empty().with(
        "berths",
        vec![KindPaths {
            kind: "ticket".to_owned(),
            comments: vec![remarks("log"), remarks("remarks"), remarks("later")],
            mentions: vec![ListPath {
                at: PayloadPath::of(["watchers"]),
                entry: PayloadPath::of(["name"]),
            }],
            ..KindPaths::default()
        }],
    )
}

/// One item's comment bodies and mentions, through each implementation.
async fn thread_of(
    pool: &PgPool,
    declarations: &Declarations,
    key: &str,
    payload: serde_json::Value,
) -> ((Vec<String>, Vec<String>), (Vec<String>, Vec<String>)) {
    const BODIES: &str = concat!(
        "select ct.body from sync.live_item i cross join lateral ",
        knobas_core::declared_comments!("$1"),
        " ct where i.entity_id = $2 and ct.body is not null order by ct.n"
    );
    const MENTIONS: &str = concat!(
        "select m.mention from sync.live_item i cross join lateral ",
        knobas_core::declared_mentions!("$1"),
        " m where i.entity_id = $2"
    );
    item(pool, "berths", "ticket", key, &payload).await;
    let id = format!("berths:{key}");
    let bodies: Vec<String> = sqlx::query_scalar(BODIES)
        .bind(declarations.as_param())
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap_or_else(|e| panic!("{key}'s thread must resolve: {e}"));
    let mut mentions: Vec<String> = sqlx::query_scalar(MENTIONS)
        .bind(declarations.as_param())
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap_or_else(|e| panic!("{key}'s mentions must resolve: {e}"));
    mentions.sort();
    let empty = KindPaths::default();
    let declared = declarations.get("berths", "ticket").unwrap_or(&empty);
    let comments = knobas_core::payload::resolve_comments(&payload, &declared.comments);
    let rust_bodies = comments.iter().map(|c| c.body.clone()).collect();
    let mut rust_mentions: Vec<String> = comments
        .into_iter()
        .flat_map(|c| c.mentions)
        .chain(resolve_list(&payload, &declared.mentions))
        .collect();
    rust_mentions.sort();
    ((bodies, mentions), (rust_bodies, rust_mentions))
}

#[tokio::test]
async fn a_thread_and_its_mentions_resolve_the_same_in_sql_and_in_rust() {
    let pool = scratch().await;
    let declarations = threaded();
    let strings = |all: &[&str]| all.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    for (key, payload, bodies, mentions) in [
        (
            // The first candidate misses (no `log`), the second leads to an
            // array: its entries in order, the second body read at `said`;
            // a blank body, a non-object and an entry without a body are
            // left out with their mentions; the record's own watchers join.
            "T1",
            serde_json::json!({
                "remarks": [
                    { "text": "Crane 4 is down", "pinged": [{ "handle": " ada " }, { "handle": "" }],
                      "cc": [{ "who": "bob" }] },
                    { "said": "Moved to berth 9", "pinged": [{ "handle": "cy" }, { "handle": 7 }] },
                    { "text": "  ", "pinged": [{ "handle": "dropped" }] },
                    "not an entry",
                    { "pinged": [{ "handle": "no-body" }] }
                ],
                "later": [{ "text": "never read" }],
                "watchers": [{ "name": "dee" }, { "name": "  " }]
            }),
            strings(&["Crane 4 is down", "Moved to berth 9"]),
            strings(&["ada", "bob", "cy", "dee"]),
        ),
        (
            // A `log` that is no array passes to the next candidate.
            "T2",
            serde_json::json!({
                "log": { "text": "an object" },
                "remarks": [{ "text": "Lamp fixed", "cc": [{ "who": "eve" }] }]
            }),
            strings(&["Lamp fixed"]),
            strings(&["eve"]),
        ),
        (
            // An empty array wins and holds nothing; the record's watchers
            // are still its mentions.
            "T3",
            serde_json::json!({
                "log": [],
                "remarks": [{ "text": "not read" }],
                "watchers": [{ "name": "fay" }]
            }),
            Vec::new(),
            strings(&["fay"]),
        ),
        (
            "T4",
            serde_json::json!({ "other": [] }),
            Vec::new(),
            Vec::new(),
        ),
    ] {
        let (sql, rust) = thread_of(&pool, &declarations, key, payload).await;
        assert_eq!(sql, (bodies.clone(), mentions.clone()), "{key} in SQL");
        assert_eq!(rust, (bodies, mentions), "{key} in Rust");
    }
}
