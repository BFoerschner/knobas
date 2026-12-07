//! The link a reader pasted, at the seam the command is a shim over
//! (issue #496, spec #491 stories 9-11 and 15-17).
//!
//! Two halves, the split `assets_ipc.rs` and `time_ipc.rs` make: the
//! *behaviour*, driven through `resolve_url_inner`, which is what the
//! `#[tauri::command]` calls once it has a pool; and the *wiring* -- the
//! command registered under the name the mirror invokes, its one argument
//! decoding -- through the `tauri::test` mock runtime.
//!
//! Every behavioural test gets a **database of its own**
//! (`knobas_db::test_util::scratch_database`) rather than the file's shared
//! one. Resolution is a question about a *whole* mirror: "no row anywhere
//! carries this URL" is the miss, and two tests sharing a database would make
//! one of them the other's fixture -- a URL another test seeded is
//! indistinguishable from one this test's own source reported.
//!
//! # What is asserted here and what is asserted next door
//!
//! The *normalisation rule* -- which spellings of a URL are one link -- is
//! `crates/knobas-core/tests/it/web_url.rs`, against the SQL that is its only
//! implementation. What is here is what the **command** answers over a mirror:
//! the four sources' shapes, the miss, the tombstone, two instances of one
//! adapter, and the two properties of the index the rule rests on.

use knobas_app::commands::entity::{UrlMatch, resolve_url_inner};
use knobas_app::{IpcError, IpcErrorCode};
use sqlx::PgPool;

/// A migrated database of this test's own.
async fn pool(label: &str) -> PgPool {
    knobas_db::test_util::scratch_database(label)
        .await
        .pool(2)
        .await
        .expect("a pool on the scratch database")
}

/// Put one mirrored item in the corpus, the way a sync run would leave it:
/// an entity row and the item that fills it in.
///
/// `web_url` is the address the *adapter* reported, so it is stored exactly as
/// the adapter composed it -- no normalisation on the way in. That is the
/// whole point of normalising on read: the mirror holds what the source said.
async fn mirror(pool: &PgPool, entity_id: &str, kind: &str, source_id: &str, web_url: &str) {
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, $2, $3)")
        .bind(entity_id)
        .bind(kind)
        .bind("Retry failed SEPA payouts")
        .execute(pool)
        .await
        .expect("the entity row");
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, payload, web_url)
         values ($1, $2, $3, $4, '{}'::jsonb, $5)",
    )
    .bind(entity_id)
    .bind(source_id)
    .bind(kind)
    .bind("Retry failed SEPA payouts")
    .bind(web_url)
    .execute(pool)
    .await
    .expect("the mirror row");
}

/// The corpus every behavioural test below reads: one item per source, each
/// carrying the address its own adapter composes.
///
/// The four URLs are the real shapes, not four spellings of one: Jira's
/// `/browse/<key>`, Confluence's `viewpage.action?pageId=` -- whose identity
/// *is* its query -- Gitea's `<owner>/<repo>/issues/<n>` and Uptime Kuma's
/// `/dashboard/<id>`. A fixture of four look-alike URLs could not witness the
/// query rule at all.
async fn corpus(label: &str) -> PgPool {
    let pool = pool(label).await;
    mirror(
        &pool,
        "jira:PAY-231",
        "ticket",
        "jira",
        "https://jira.example/browse/PAY-231",
    )
    .await;
    mirror(
        &pool,
        "confluence:98307",
        "page",
        "confluence",
        "https://confluence.example/pages/viewpage.action?pageId=98307",
    )
    .await;
    mirror(
        &pool,
        "gitea:acme/payments-svc#142",
        "pr",
        "gitea",
        "https://gitea.example/acme/payments-svc/pulls/142",
    )
    .await;
    mirror(
        &pool,
        "kuma:8",
        "monitor",
        "kuma",
        "https://kuma.example/dashboard/8",
    )
    .await;
    pool
}

async fn resolved(pool: &PgPool, url: &str) -> Option<UrlMatch> {
    resolve_url_inner(pool, &knobas_app::sources::Registry::for_process(), url)
        .await
        .expect("a resolvable URL is not a refusal")
}

/// The pair a hit answers with, as `(entity_id, kind)`, so an assertion reads
/// as the address the frontend is about to build.
fn pair(answer: Option<UrlMatch>) -> Option<(String, String)> {
    answer.map(|found| (found.entity_id, found.kind))
}

fn code(error: &IpcError) -> IpcErrorCode {
    error.code
}

/// Story 9: a link from chat, from each of the four systems, names its entity.
#[tokio::test]
async fn a_url_from_each_of_the_four_sources_resolves_to_its_entity() {
    let pool = corpus("url_four_sources").await;

    for (url, entity_id, kind) in [
        (
            "https://jira.example/browse/PAY-231",
            "jira:PAY-231",
            "ticket",
        ),
        (
            "https://confluence.example/pages/viewpage.action?pageId=98307",
            "confluence:98307",
            "page",
        ),
        (
            "https://gitea.example/acme/payments-svc/pulls/142",
            "gitea:acme/payments-svc#142",
            "pr",
        ),
        ("https://kuma.example/dashboard/8", "kuma:8", "monitor"),
    ] {
        assert_eq!(
            pair(resolved(&pool, url).await),
            Some((entity_id.to_owned(), kind.to_owned())),
            "{url} names {entity_id}"
        );
    }
}

/// Story 10's other side. Two ways a paste misses, and they are different
/// mistakes: the same page-viewer with a different `pageId` -- which a
/// resolver that dropped the query would answer wrongly rather than miss --
/// and a host no configured source ever wrote.
#[tokio::test]
async fn a_different_query_and_an_unknown_host_both_miss() {
    let pool = corpus("url_misses").await;

    assert_eq!(
        resolved(
            &pool,
            "https://confluence.example/pages/viewpage.action?pageId=98308"
        )
        .await
        .map(|found| found.entity_id),
        None,
        "the query is the page's identity, so another pageId is another page"
    );
    assert_eq!(
        resolved(&pool, "https://jira.other-company.example/browse/PAY-231")
            .await
            .map(|found| found.entity_id),
        None,
        "a host nothing in this mirror came from is a miss"
    );
    // And a path that exists nowhere on a host that does.
    assert_eq!(
        resolved(&pool, "https://jira.example/browse/PAY-999")
            .await
            .map(|found| found.entity_id),
        None,
    );
}

/// Story 17: two instances of one adapter, on two hosts, each answering only
/// for its own items -- because the stored URL carries the source's own base
/// and nothing here compares keys.
///
/// Both instances hold a ticket with **the same key**, which is what makes
/// this fixture able to witness the rule: a resolver that matched on anything
/// but the whole URL would answer one of them for both.
#[tokio::test]
async fn two_jira_instances_resolve_their_own_items_only() {
    let pool = pool("url_two_instances").await;
    mirror(
        &pool,
        "jira:PAY-231",
        "ticket",
        "jira",
        "https://jira.example/browse/PAY-231",
    )
    .await;
    mirror(
        &pool,
        "jira-eu:PAY-231",
        "ticket",
        "jira-eu",
        "https://jira-eu.example/browse/PAY-231",
    )
    .await;

    assert_eq!(
        pair(resolved(&pool, "https://jira.example/browse/PAY-231").await),
        Some(("jira:PAY-231".to_owned(), "ticket".to_owned())),
    );
    assert_eq!(
        pair(resolved(&pool, "https://jira-eu.example/browse/PAY-231").await),
        Some(("jira-eu:PAY-231".to_owned(), "ticket".to_owned())),
    );
}

/// Story 9 for the source the corpus above does not carry, and the reason it
/// is worth its own test (issue #516).
///
/// TeamCity fills its own `webUrl` in from the server's *Server URL* setting,
/// so the address the server puts in a record names whatever host the server
/// thinks it is -- `http://localhost:8111/...` on the seeded container, however it
/// is reached. Issue #495 made a **build**'s mirrored `web_url` a composition
/// from the configured base URL for that reason, and #516 did the same for a
/// build **configuration**, which #495 left behind. This is what the change
/// buys a reader: the link they copy out of the TeamCity UI of the source they
/// configured names the entity.
///
/// **The query is half the address.** A configuration's page is
/// `/buildConfiguration/<id>?mode=builds`, and `0023` normalises a pasted URL
/// with its query kept verbatim -- so the composition and the paste agree only
/// because the composition spells the query too.
///
/// The miss beside it is spec #491's rule, unchanged and deliberately not
/// softened: the *same path* under the server's own spelling of the host is a
/// host nothing in this mirror came from, so it misses. A per-adapter URL
/// parser that recognised `/buildConfiguration/` whatever host it sat on is
/// what the spec puts out of scope, and this assertion is what would go red if
/// one were added.
#[tokio::test]
async fn a_teamcity_configuration_link_resolves_under_the_configured_host_only() {
    let pool = pool("url_teamcity_config").await;
    mirror(
        &pool,
        "teamcity:buildType:Payout_Build",
        "build_config",
        "teamcity",
        "https://ci.tidewater.example/buildConfiguration/Payout_Build?mode=builds",
    )
    .await;

    assert_eq!(
        pair(
            resolved(
                &pool,
                "https://ci.tidewater.example/buildConfiguration/Payout_Build?mode=builds",
            )
            .await
        ),
        Some((
            "teamcity:buildType:Payout_Build".to_owned(),
            "build_config".to_owned()
        )),
        "the address the UI of the configured source puts in the address bar"
    );

    // The same path under the host the server names itself by -- which is
    // exactly the string the mirror would have held before #516, and exactly
    // the miss that made the ticket.
    assert_eq!(
        resolved(
            &pool,
            "http://localhost:8111/buildConfiguration/Payout_Build?mode=builds"
        )
        .await
        .map(|found| found.entity_id),
        None,
        "a host nothing in this mirror came from is a miss, path or no path"
    );

    // And the query really is carried: the same configuration's page reached
    // without it is not the address the mirror holds.
    assert_eq!(
        resolved(
            &pool,
            "https://ci.tidewater.example/buildConfiguration/Payout_Build"
        )
        .await
        .map(|found| found.entity_id),
        None,
        "`0023` keeps a query verbatim, so a URL without one is another URL"
    );
}

/// Not a miss and not an answer: a value that is not an absolute `http`/`https`
/// URL is refused by name. Offering *Open in browser* on it would offer the
/// reader something `shell/open-external.ts` refuses.
#[tokio::test]
async fn something_that_is_not_a_web_url_is_refused_rather_than_missed() {
    let pool = corpus("url_refusal").await;
    for not_a_url in [
        "file:///Users/tester/notes.md",
        "vscode://file/tmp",
        "PAY-231",
        "jira.example/browse/PAY-231",
        "",
    ] {
        let error = resolve_url_inner(
            &pool,
            &knobas_app::sources::Registry::for_process(),
            not_a_url,
        )
        .await
        .expect_err("not a web URL");
        assert_eq!(
            code(&error),
            IpcErrorCode::Invalid,
            "{not_a_url:?} is refused, not missed"
        );
    }
}

// -- the other forms a source serves a page under (#1475) ---------------------

/// A configured source, as Add source leaves it: the base URL its forms are
/// read under.
async fn configure(pool: &PgPool, id: &str, adapter_kind: &str, base_url: &str) {
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ($1, $2, $1, $3, 'pat')",
    )
    .bind(id)
    .bind(adapter_kind)
    .bind(base_url)
    .execute(pool)
    .await
    .expect("the source row");
}

/// A Confluence page as Data Center 9 reports it: stored under its
/// `/spaces/…/pages/<id>/<title>` address, with the record its forms read.
async fn mirror_page(pool: &PgPool, source_id: &str, base_url: &str, id: &str, tiny: &str) {
    let entity_id = format!("{source_id}:{id}");
    mirror(
        pool,
        &entity_id,
        "page",
        source_id,
        &format!("{base_url}/spaces/ENG/pages/{id}/SEPA+payout+retry+design"),
    )
    .await;
    sqlx::query("update sync.item set payload = $2 where entity_id = $1")
        .bind(&entity_id)
        .bind(serde_json::json!({
            "id": id,
            "title": "SEPA payout retry design",
            "space": { "key": "ENG" },
            "_links": { "tinyui": tiny },
        }))
        .execute(pool)
        .await
        .expect("the page's record");
}

/// The audit's three pastes (#1475): the stored form, the `pageId=` form, the
/// `/display/` form and the tiny link all open the one page; a Gitea
/// repository, which declares no forms, still opens by its stored address.
#[tokio::test]
async fn a_confluence_page_opens_from_each_form_confluence_serves_it_under() {
    let pool = pool("url_forms_confluence").await;
    let base = "http://127.0.0.1:8090";
    configure(&pool, "confluence", "confluence", base).await;
    mirror_page(&pool, "confluence", base, "360458", "/x/CoAF").await;
    configure(&pool, "gitea", "gitea", "https://gitea.example").await;
    mirror(
        &pool,
        "gitea:acme/payments-svc",
        "repo",
        "gitea",
        "https://gitea.example/acme/payments-svc",
    )
    .await;

    let page = Some(("confluence:360458".to_owned(), "page".to_owned()));
    for url in [
        "http://127.0.0.1:8090/spaces/ENG/pages/360458/SEPA+payout+retry+design",
        "http://127.0.0.1:8090/pages/viewpage.action?pageId=360458",
        "http://127.0.0.1:8090/display/ENG/SEPA+payout+retry+design",
        "http://127.0.0.1:8090/x/CoAF",
        // The base is compared under the stored-address rule: a shouted host
        // and a fragment are the same page.
        "HTTP://127.0.0.1:8090/pages/viewpage.action?pageId=360458#comment-4",
    ] {
        assert_eq!(pair(resolved(&pool, url).await), page, "{url}");
    }
    assert_eq!(
        pair(resolved(&pool, "https://gitea.example/acme/payments-svc").await),
        Some(("gitea:acme/payments-svc".to_owned(), "repo".to_owned()))
    );
}

/// The stored address wins over a form, so an address that is one item's own
/// and reads as another's form answers the item it is stored with.
#[tokio::test]
async fn the_stored_address_wins_over_a_form() {
    let pool = pool("url_forms_order").await;
    let base = "http://127.0.0.1:8090";
    configure(&pool, "confluence", "confluence", base).await;
    // `confluence:9` is stored under what reads as page 2's id form. It sorts
    // after `confluence:2`, so an order by id alone would answer the other.
    mirror(
        &pool,
        "confluence:9",
        "page",
        "confluence",
        "http://127.0.0.1:8090/pages/viewpage.action?pageId=2",
    )
    .await;
    mirror_page(&pool, "confluence", base, "2", "/x/Ag").await;

    assert_eq!(
        pair(
            resolved(
                &pool,
                "http://127.0.0.1:8090/pages/viewpage.action?pageId=2"
            )
            .await
        ),
        Some(("confluence:9".to_owned(), "page".to_owned()))
    );
}
