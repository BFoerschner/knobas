//! The Jira adapter against the HTTP-level mock (roadmap §3: `knobas-mockd`
//! in-process, no Docker, deterministic).
//!
//! Every test ends with `assert_no_violations()`. That is the point of the mock
//! being validated against the vendored WADL: an adapter that invents an
//! endpoint, a verb or a query parameter fails *its own* suite instead of
//! passing against something lenient and then failing against a real Jira.
//!
//! Two things about mockd shape the tests below and are worth stating once:
//!
//! * **mockd accepts any non-empty `Bearer`/`Basic` credential.** A "wrong
//!   token" is therefore not a 401 -- rejection is what
//!   [`MockFault::Unauthorized`] is for. A blank one is worse than useless: it
//!   is recorded as a `MissingHeader` violation, so it certifies nothing. The
//!   unauthorized cases here run against their own server with that fault set.
//! * **The server is on `+02:00`, not UTC**, and reads JQL date literals in
//!   that zone. Every incremental test below is therefore also a test that the
//!   watermark is rendered in the server's zone.

use knobas_mockd::{MockFault, MockServer, ViolationKind, spawn_mock_jira};
use knobas_source::contract::{Fault, VecSink, Walking, battery};
use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source, SourceError, WriteOp};

fn instance(base_url: &str, secret: &str, config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "jira".to_owned(),
        kind: "jira".to_owned(),
        display_name: "Tidewater Jira".to_owned(),
        base_url: base_url.to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some(secret.to_owned()),
        account: None,
        config,
    }
}

fn source(base_url: &str, config: serde_json::Value) -> Box<dyn Source> {
    source_named("jira", base_url, config)
}

fn source_named(id: &str, base_url: &str, config: serde_json::Value) -> Box<dyn Source> {
    let mut i = instance(base_url, knobas_mockd::JIRA_TOKEN, config);
    i.id = id.to_owned();
    match knobas_source_jira::build(i) {
        Ok(s) => s,
        // `Box<dyn Source>` is not `Debug`, so `expect` is unavailable.
        Err(e) => panic!("the adapter must build against mockd: {e:?}"),
    }
}

/// `assert_no_violations`, minus the one violation mockd cannot help
/// recording: the Epic Link discovery probe (#297).
///
/// `test_connection` reads `GET /rest/api/2/field` to find this instance's
/// Epic Link custom field id. The WADL declares that path, so mockd's
/// allowlist lets it through and its own fallback then records
/// [`ViolationKind::Unimplemented`] -- *"the contract defines this endpoint;
/// mockd has no handler for it"*. That is a statement about mockd, which is
/// deprecated and frozen (ADR-0013) and gains no new routes; the adapter
/// treats the 501 exactly as it treats the 404 a Jira Core answers, so the
/// discovery reports nothing and the connection is still reported as good.
///
/// Asserting *that* violation and no other, rather than dropping the check:
/// what the check is for is an invented path, verb or query parameter, and
/// every one of those would still fail here.
fn assert_only_the_field_probe(jira: &MockServer) {
    let unexpected: Vec<String> = jira
        .violations()
        .into_iter()
        .filter(|v| {
            !(v.kind == ViolationKind::Unimplemented
                && v.method == "GET"
                && v.path == "/rest/api/2/field")
        })
        .map(|v| {
            format!(
                "{:?} {} {}{}: {}",
                v.kind, v.method, v.path, v.query, v.detail
            )
        })
        .collect();
    assert!(
        unexpected.is_empty(),
        "jira: contract violation(s) beyond the field-table probe:\n  {}",
        unexpected.join("\n  ")
    );
}

async fn sync_all(source: &dyn Source, cursor: Option<String>) -> (Vec<String>, String) {
    let mut sink = VecSink(Vec::new());
    let next = source.sync(cursor, &mut sink).await.expect("sync succeeds");
    (sink.0.iter().map(|i| i.entity.key.clone()).collect(), next)
}

/// The shared suite every adapter must pass.
///
/// The unauthorized case gets **its own server** with the fault set, rather
/// than a wrong token against the shared one: mockd accepts any non-empty
/// credential, and the battery keeps the healthy adapter alive and calls it
/// again after building the faulted ones (clauses 5 and 6), so a fault on the
/// shared server would make those later calls fail with the wrong error.
#[tokio::test]
async fn passes_the_contract_battery() {
    let jira = spawn_mock_jira().await;
    let denied = spawn_mock_jira().await;
    denied.set_fault(MockFault::Unauthorized);
    let base = jira.base_url();
    let denied_base = denied.base_url();
    let dead = knobas_mockd::refused_url();
    battery(move |fault| match fault {
        Fault::None => source(&base, serde_json::json!({})),
        Fault::Unauthorized => source(&denied_base, serde_json::json!({})),
        Fault::Unreachable => source(&dead, serde_json::json!({})),
    })
    .await;
    // The battery calls `test_connection`, which probes the field table; see
    // `assert_only_the_field_probe`.
    assert_only_the_field_probe(&jira);
    assert_only_the_field_probe(&denied);
}

#[tokio::test]
async fn a_full_sync_lands_the_fixture_issues() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.unwrap();

    // The Tidewater fixture's tickets: PAY-200/231/228/240/219/236 and OPS-77.
    assert_eq!(
        sink.0.len(),
        7,
        "expected the fixture's seven issues, got {}",
        sink.0.len()
    );
    let pay231 = sink
        .0
        .iter()
        .find(|i| i.entity.key == "PAY-231")
        .expect("PAY-231 is in the fixture");
    assert_eq!(pay231.entity.to_string(), "jira:PAY-231");
    assert_eq!(pay231.title, "Retry failed SEPA payouts");
    assert_eq!(pay231.kind, "ticket");
    assert!(
        pay231
            .web_url
            .as_deref()
            .expect("P5: the adapter can say where a human reads this")
            .ends_with("/browse/PAY-231")
    );
    assert!(pay231.updated_at.is_some());
    // §3a: the raw record is kept, so a later mapping can re-project it.
    assert_eq!(pay231.payload["key"], "PAY-231");
    // `fields=comment,worklog` is honoured, so the discussion arrives with the
    // page rather than costing a request per issue -- and it reaches `body_text`,
    // which is what FTS indexes.
    assert_eq!(
        pay231.payload["fields"]["comment"]["comments"]
            .as_array()
            .expect("the comment container came back")
            .len(),
        2
    );
    assert_eq!(
        pay231.payload["fields"]["worklog"]["worklogs"]
            .as_array()
            .expect("the worklog container came back")
            .len(),
        1
    );
    for item in &sink.0 {
        assert_eq!(item.entity.namespace, "jira");
        assert!(!item.deleted, "jira search cannot report deletions");
    }
    jira.assert_no_violations();
}

/// Exit criterion: pagination across >= 2 pages, i.e. `maxResults` < `total`.
///
/// The `ticket` kind claims `full_sync_exhaustive: true`, and the engine
/// tombstones every row of such a kind that a full sync did not return -- so a
/// run that stopped
/// after page one would delete live issues from the mirror, not merely sync
/// fewer of them.
#[tokio::test]
async fn pages_across_more_than_one_response() {
    let jira = spawn_mock_jira().await;
    let paged = source(&jira.base_url(), serde_json::json!({ "page_size": 2 }));
    let single = source(&jira.base_url(), serde_json::json!({}));
    let (mut a, _) = sync_all(paged.as_ref(), None).await;
    let (mut b, _) = sync_all(single.as_ref(), None).await;
    a.sort();
    b.sort();
    assert!(a.len() > 2, "the fixture must not fit in one 2-issue page");
    assert_eq!(a, b, "paging must not change which issues arrive");
    jira.assert_no_violations();
}

/// The run reports its walk over the search's own total: before each issue and
/// once after the last, across several pages, and to the end when an
/// incremental run pushes nothing (#1378, #1381).
#[tokio::test]
async fn a_run_reports_its_walk_over_the_search_total_even_when_it_pushes_nothing() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({ "page_size": 2 }));

    let mut first = Walking::default();
    let cursor = source.sync(None, &mut first).await.expect("full sync");
    // The fixture's seven issues over 2-issue pages: 0 to 7 of 7.
    assert_eq!(first.items.len(), 7);
    assert_eq!(
        first.readings,
        (0..=7)
            .map(|done| (done, Some(7), "issues".to_owned()))
            .collect::<Vec<_>>()
    );

    let mut idle = Walking::default();
    source
        .sync(Some(cursor), &mut idle)
        .await
        .expect("idle sync");
    assert!(
        idle.items.is_empty(),
        "idle run emitted {}",
        idle.items.len()
    );
    let (done, of, unit) = idle.readings.last().cloned().expect("the idle run reports");
    assert_eq!(of, Some(done), "the idle walk ends at its own total");
    assert_eq!(unit, "issues");
    jira.assert_no_violations();
}

/// Exit criterion: `touch_issue` ⇒ the next incremental returns exactly that
/// issue and the watermark advances.
#[tokio::test]
async fn an_incremental_run_returns_exactly_what_changed() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let (_, cursor) = sync_all(source.as_ref(), None).await;

    jira.touch_issue("PAY-231");
    let (keys, advanced) = sync_all(source.as_ref(), Some(cursor.clone())).await;
    assert_eq!(keys, vec!["PAY-231".to_owned()]);
    assert_ne!(
        advanced, cursor,
        "the watermark must move when an item was delivered"
    );
    jira.assert_no_violations();
}

/// Exit criterion, and battery clause 2 against the real wire: an idle
/// incremental returns the same cursor and zero items.
///
/// Necessary, and on its own **not** sufficient -- see
/// [`one_new_issue_then_an_idle_poll_settles`](fn@one_new_issue_then_an_idle_poll_settles).
#[tokio::test]
async fn an_idle_incremental_returns_nothing_and_the_same_cursor() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let (_, cursor) = sync_all(source.as_ref(), None).await;
    let (keys, again) = sync_all(source.as_ref(), Some(cursor.clone())).await;
    assert!(keys.is_empty(), "{keys:?}");
    assert_eq!(again, cursor);
    jira.assert_no_violations();
}

/// Cursor discipline as the scheduler actually exercises it: **one new issue,
/// then an idle poll**, twice over.
///
/// Full-sync-then-idle is stable even when the run tells the cursor only what
/// it *emitted*, because a full sync skips nothing. This sequence is not: the
/// third run skips PAY-240 as already delivered, and if that pair drops out of
/// `seen`, the fourth run -- whose two-minute window still reaches over it --
/// emits it again, and every poll after that emits something forever. The
/// watermark holds perfectly throughout, so nothing watching the cursor's
/// timestamp can see it happening.
///
/// mockd's clock advances exactly one minute per `touch_issue`, which is what
/// keeps both touched issues inside the same overlap window.
#[tokio::test]
async fn one_new_issue_then_an_idle_poll_settles() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));

    let (full, c1) = sync_all(source.as_ref(), None).await;
    assert_eq!(full.len(), 7);

    jira.touch_issue("PAY-240");
    let (second, c2) = sync_all(source.as_ref(), Some(c1)).await;
    assert_eq!(second, vec!["PAY-240".to_owned()]);

    jira.touch_issue("PAY-228");
    let (third, c3) = sync_all(source.as_ref(), Some(c2)).await;
    assert_eq!(third, vec!["PAY-228".to_owned()]);

    let (idle, c4) = sync_all(source.as_ref(), Some(c3.clone())).await;
    assert!(
        idle.is_empty(),
        "an issue skipped as already-delivered must stay in the cursor's `seen` set; \
         re-emitted: {idle:?}"
    );
    assert_eq!(
        c4, c3,
        "an idle poll must hand back the cursor it was given"
    );
    jira.assert_no_violations();
}

/// Exit criterion: 401 ⇒ `SourceError::Unauthorized`, from both entry points --
/// and the case stream F's credential-health path is built for, a credential
/// that worked when the source was added and stopped working later.
#[tokio::test]
async fn a_rejected_credential_is_unauthorized_from_both_entry_points() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    source
        .test_connection()
        .await
        .expect("connects before the fault");

    jira.set_fault(MockFault::Unauthorized);
    assert!(matches!(
        source.test_connection().await,
        Err(SourceError::Unauthorized { .. })
    ));
    let synced = source.sync(None, &mut VecSink(Vec::new())).await;
    assert!(
        matches!(synced, Err(SourceError::Unauthorized { .. })),
        "{synced:?}"
    );
    assert_only_the_field_probe(&jira);
}

/// How long mockd holds a hung request: an hour, so it never answers inside
/// a test. A hang that ended two seconds in raced the one-second request
/// timeout on the wall clock (#1935); held for good, only the client's own
/// timer can end the wait. mockd's hang is a sleep on the test's runtime,
/// dropped with it, so the hour costs nothing.
const HANG_FOR_GOOD_MS: u64 = 3_600_000;

/// A hang guard and nothing more: a request timeout the source honours ends
/// these calls in under four seconds (the connection test's three
/// one-second tries and their backoff, the comment's one try), and the
/// 30-second production default would run past it.
async fn within_the_guard<T>(call: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(20), call)
        .await
        .expect("the configured request timeout ends the call")
}

/// Exit criterion: timeout ⇒ `Unreachable`. A one-second request timeout, so
/// the suite does not wait out the 30-second production default.
#[tokio::test]
async fn a_timeout_is_unreachable() {
    let jira = spawn_mock_jira().await;
    jira.set_fault(MockFault::Timeout {
        hang_ms: HANG_FOR_GOOD_MS,
    });
    let source = source(
        &jira.base_url(),
        serde_json::json!({ "request_timeout_secs": 1 }),
    );
    let connected = within_the_guard(source.test_connection()).await;
    assert!(
        matches!(connected, Err(SourceError::Unreachable(_))),
        "{connected:?}"
    );
    jira.assert_no_violations();
}

// -- M2's write-back set (issue #43) ----------------------------------------
//
// Every one of these asserts what the *far end received* -- the fixture after
// the write -- rather than what the adapter built. `assert_no_violations()` is
// what proves the request was one the WADL declares: a path, verb or query
// parameter the contract does not have is recorded rather than answered.

/// Story 3: replying to a ticket puts the reply on the ticket.
///
/// The assertion is the comment's **text and author** in mockd's own state, not
/// a 201: a request that reached the right path with an empty body would also
/// be a 201 from a server less strict than this one.
#[tokio::test]
async fn a_comment_reaches_the_ticket() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let before = jira.state().issue("PAY-231").expect("in the fixture");

    source
        .write(WriteOp::Comment {
            entity: "jira:PAY-231".to_owned(),
            body: "picking this up now".to_owned(),
        })
        .await
        .expect("a declared op is performed");

    let after = jira.state().issue("PAY-231").expect("in the fixture");
    assert_eq!(after.comments.len(), before.comments.len() + 1);
    let posted = after.comments.last().expect("the comment just added");
    assert_eq!(posted.body, "picking this up now");
    assert_eq!(
        posted.author, "mara.lindqvist",
        "story 17: the source attributes the write to the credential's own account"
    );
    jira.assert_no_violations();
}

/// Story 1: a ticket moves, and the mirror's source of truth says so.
///
/// PAY-231 is `In Progress`, whose workflow offers `In Review`.
#[tokio::test]
async fn a_transition_moves_the_ticket() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    assert_eq!(
        jira.state()
            .issue("PAY-231")
            .expect("in the fixture")
            .status,
        "In Progress"
    );

    source
        .write(WriteOp::Transition {
            entity: "jira:PAY-231".to_owned(),
            status: "In Review".to_owned(),
        })
        .await
        .expect("a status the workflow offers");

    assert_eq!(
        jira.state()
            .issue("PAY-231")
            .expect("in the fixture")
            .status,
        "In Review"
    );
    jira.assert_no_violations();
}

/// Story 2, from the other side: the workflow is **read**, and a status it does
/// not offer is refused by name with what it does.
///
/// PAY-231 is `In Progress`, from which this workflow reaches `In Review` and
/// `To Do` but not `Done`. An adapter that guessed a transition id, or that
/// posted the status name as if it were one, would move the ticket somewhere
/// or fail with the server's words instead of its own -- so the assertion is
/// on the message *and* on the ticket not having moved.
#[tokio::test]
async fn a_status_the_workflow_does_not_offer_is_refused_by_name() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));

    let refused = source
        .write(WriteOp::Transition {
            entity: "jira:PAY-231".to_owned(),
            status: "Done".to_owned(),
        })
        .await;

    let Err(SourceError::Protocol { message, .. }) = &refused else {
        panic!("an unreachable status must be refused, got {refused:?}");
    };
    assert!(message.contains("Done"), "{message}");
    assert!(
        message.contains("In Review"),
        "the refusal must say what the workflow does offer: {message}"
    );
    assert_eq!(
        jira.state()
            .issue("PAY-231")
            .expect("in the fixture")
            .status,
        "In Progress",
        "a refused transition must not have moved anything"
    );
    jira.assert_no_violations();
}

/// The reachable-transition read's **DTO shape**, and only that (#498, spec
/// #491: "a mockd case in the Jira crate pins the DTO shape only").
///
/// What is asserted here is that the adapter reads `to.name` -- the status a
/// transition *lands on* -- and not `name`, which is the transition's own label
/// and is a different string in mockd's fixture by construction (*Send to
/// Review* lands on *In Review*, *Stop Progress* on *To Do*). That is a shape
/// question and a mock can answer it.
///
/// What it deliberately does **not** assert is that the answer is *right*: this
/// workflow is `MockState::jira_transitions`, a fixture, and a fixture agreeing
/// with itself certifies nothing (ADR-0013). The real Jira's four seeded states
/// are the witness, in `knobas-app/tests/atlassian_live.rs`. Nor does it assert
/// the entity vetting, which reaches no server and is a unit test beside its
/// write-side twin (`a_workflow_read_for_another_source_is_refused_rather_than_asked_here`):
/// spec #491 licenses **one** mockd case here and scopes it to the DTO shape,
/// and ADR-0013 is why that scope is worth keeping to.
#[tokio::test]
async fn the_reachable_transitions_read_answers_the_statuses_moves_land_on() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));

    let reachable = source
        .reachable_transitions("jira:PAY-231")
        .await
        .expect("the read answers for a ticket this instance has");

    // PAY-231 is `In Progress`; this workflow's two moves from there land on
    // `In Review` and `To Do`.
    assert_eq!(reachable, vec!["In Review".to_owned(), "To Do".to_owned()]);
    for label in ["Send to Review", "Stop Progress"] {
        assert!(
            !reachable.iter().any(|status| status == label),
            "{label:?} is the transition's name, not the status it lands on: {reachable:?}"
        );
    }

    jira.assert_no_violations();
}

/// The status the user picked comes back through a payload a person may have
/// typed, so the match is trimmed and case-insensitive rather than byte-equal.
#[tokio::test]
async fn a_status_matches_however_the_user_spelled_it() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    source
        .write(WriteOp::Transition {
            entity: "jira:PAY-231".to_owned(),
            status: "  in review ".to_owned(),
        })
        .await
        .expect("the same status, spelled by a human");
    assert_eq!(
        jira.state()
            .issue("PAY-231")
            .expect("in the fixture")
            .status,
        "In Review"
    );
    jira.assert_no_violations();
}

/// Story 4: capturing work is one action, and the ticket exists afterwards.
///
/// The target is the **project** (`jira:PAY`), a container knobas does not
/// mirror -- see `knobas_core::write_queue::project`.
#[tokio::test]
async fn a_create_files_a_new_ticket_in_the_project() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let before = jira.state().issues().len();

    let receipt = source
        .write(WriteOp::CreateTicket {
            entity: "jira:PAY".to_owned(),
            title: "SEPA retries need a dead-letter queue".to_owned(),
            body: "the batch job times out and the payouts are lost".to_owned(),
            ticket_type: "Task".to_owned(),
        })
        .await
        .expect("a create in a project the fixture has");

    let issues = jira.state().issues();
    assert_eq!(issues.len(), before + 1);
    let created = issues.last().expect("the ticket just created");
    // #1754: the receipt names the key Jira gave the ticket, which is the
    // ticket's entity id's local part, so the app links the ticket it made
    // rather than the newest one of its title.
    assert_eq!(
        receipt.remote_id.as_deref(),
        Some(created.key.as_str()),
        "the key Jira answered with, in the receipt"
    );
    assert_eq!(created.project, "PAY");
    assert_eq!(created.summary, "SEPA retries need a dead-letter queue");
    assert_eq!(
        created.description.as_deref(),
        Some("the batch job times out and the payouts are lost"),
        "a create that dropped the description would be reported as a success"
    );
    assert_eq!(created.issue_type, "Task");
    assert_eq!(
        created.reporter, "mara.lindqvist",
        "story 17: attributed to me"
    );
    jira.assert_no_violations();
}

/// The three fields Jira requires all reach it: dropping any one is a 400,
/// which the queue reads as a **refusal** and does not retry. Asserted one at a
/// time against the server's own validation, because a test that only checked
/// the path would pass for a body that carried none of them.
#[tokio::test]
async fn a_create_missing_what_jira_requires_is_refused_by_the_server() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let before = jira.state().issues().len();

    for (entity, ticket_type, why) in [
        ("jira:NOPE", "Task", "a project the fixture does not have"),
        ("jira:PAY", "", "no issue type"),
    ] {
        let refused = source
            .write(WriteOp::CreateTicket {
                entity: entity.to_owned(),
                title: "a title".to_owned(),
                body: String::new(),
                ticket_type: ticket_type.to_owned(),
            })
            .await;
        assert!(
            matches!(
                refused,
                Err(SourceError::Protocol {
                    status: Some(400),
                    ..
                })
            ),
            "{why}: {refused:?}"
        );
    }
    assert_eq!(
        jira.state().issues().len(),
        before,
        "nothing was created by a refused create"
    );
    jira.assert_no_violations();
}

/// A create with no description omits the field rather than sending `""`: a
/// Jira whose create screen does not carry description rejects the whole
/// request for naming it.
#[tokio::test]
async fn a_create_with_no_body_files_a_ticket_with_no_description() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    source
        .write(WriteOp::CreateTicket {
            entity: "jira:OPS".to_owned(),
            title: "rotate the staging PAT".to_owned(),
            body: "   ".to_owned(),
            ticket_type: "Task".to_owned(),
        })
        .await
        .expect("a create with nothing in the body");
    let created = jira
        .state()
        .issues()
        .into_iter()
        .next_back()
        .expect("the ticket just created");
    assert_eq!(created.project, "OPS");
    assert!(created.description.is_none(), "{:?}", created.description);
    jira.assert_no_violations();
}

/// An op this adapter does not declare must be refused **without reaching the
/// server**, which is battery clause 5's promise seen from the far end: the
/// fixture is unchanged and mockd recorded nothing.
#[tokio::test]
async fn an_undeclared_op_never_reaches_the_server() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let before = jira.state().issues();

    let refused = source
        .write(WriteOp::Approve {
            entity: "jira:PAY-231".to_owned(),
            body: String::new(),
        })
        .await;
    assert!(
        matches!(refused, Err(SourceError::Protocol { .. })),
        "{refused:?}"
    );
    let after = jira.state().issues();
    assert_eq!(before.len(), after.len());
    assert!(
        before
            .iter()
            .zip(&after)
            .all(|(b, a)| b.status == a.status && b.comments.len() == a.comments.len()),
        "an undeclared op must not have touched anything"
    );
    jira.assert_no_violations();
}

/// ADR-0004, on the write path: a source that hangs is not a refusal, which
/// the queue would drop. Since #1125 a comment that timed out after it went
/// out is `Unconfirmed`, since it may have landed: the queue holds it for a
/// person rather than refusing it or sending it again.
#[tokio::test]
async fn a_write_to_a_jira_that_hangs_is_unconfirmed_rather_than_refused() {
    let jira = spawn_mock_jira().await;
    jira.set_fault(MockFault::Timeout {
        hang_ms: HANG_FOR_GOOD_MS,
    });
    let source = source(
        &jira.base_url(),
        serde_json::json!({ "request_timeout_secs": 1 }),
    );
    let failed = within_the_guard(source.write(WriteOp::Comment {
        entity: "jira:PAY-231".to_owned(),
        body: "into the void".to_owned(),
    }))
    .await;
    assert!(
        matches!(failed, Err(SourceError::Unconfirmed { status: None, .. })),
        "{failed:?}"
    );
}

/// The same for a credential the server rejects: `Unauthorized`, so the queue
/// waits for a human to re-enter one rather than discarding what they typed.
#[tokio::test]
async fn a_write_with_a_rejected_credential_waits_for_a_human() {
    let jira = spawn_mock_jira().await;
    jira.set_fault(MockFault::Unauthorized);
    let source = source(&jira.base_url(), serde_json::json!({}));
    let failed = source
        .write(WriteOp::Comment {
            entity: "jira:PAY-231".to_owned(),
            body: "not with this token".to_owned(),
        })
        .await;
    assert!(
        matches!(failed, Err(SourceError::Unauthorized { .. })),
        "{failed:?}"
    );
}

/// P4: the Add-source flow shows who it connected as and which server answered.
#[tokio::test]
async fn test_connection_reports_the_account_and_the_server() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let info = source.test_connection().await.unwrap();
    assert_eq!(info.account.as_deref(), Some("mara.lindqvist"), "{info:?}");
    assert_eq!(info.server_version.as_deref(), Some("9.17.0"), "{info:?}");
    // mockd serves no field table (its deviation 13), so nothing is discovered
    // -- and the connection note says the consequence rather than staying
    // silent about it: against a classic project, a source with no Epic Link
    // id mirrors no epic membership at all (#297). The note is that clause
    // and nothing the report already carries (#326). The real product's
    // answer is certified in `tests/live_jira_seeded.rs`.
    assert_eq!(
        info.detail.as_deref(),
        Some("no Epic Link field: a classic project's epic membership is not mirrored"),
        "{info:?}"
    );
    assert!(
        info.discovered.is_empty(),
        "nothing to discover here: {info:?}"
    );
    // PAT expiry is only in /rest/pat/latest/tokens, outside the endpoint set,
    // and that listing cannot say which token is in use (#1513).
    assert!(info.secret_expires_at.is_none());
    assert_only_the_field_probe(&jira);
}

/// A source that already names the field says so, and the probe never
/// replaces it: the id the reader saved is the one the sync uses, whatever the
/// field table would have answered.
#[tokio::test]
async fn a_configured_epic_link_field_is_what_the_connection_reports() {
    let jira = spawn_mock_jira().await;
    let source = source(
        &jira.base_url(),
        serde_json::json!({ "epic_link_field": knobas_mockd::jira::EPIC_LINK_FIELD }),
    );
    let info = source.test_connection().await.unwrap();
    let expected = "Epic Link ".to_owned() + knobas_mockd::jira::EPIC_LINK_FIELD;
    assert_eq!(info.detail.as_deref(), Some(expected.as_str()), "{info:?}");
    assert_only_the_field_probe(&jira);
}

/// P10: the `EntityRef` namespace is the **instance** id, not the adapter kind.
///
/// Every other test here uses an instance called `jira`, which is also
/// `ADAPTER_KIND` -- so the two are indistinguishable and a `sync` wired to the
/// constant would pass all of them. Two Jiras are `jira` and `jira-eu`, and
/// their items must not collide in the mirror.
#[tokio::test]
async fn a_second_instance_of_the_same_jira_carries_its_own_namespace() {
    let jira = spawn_mock_jira().await;
    let eu = source_named("jira-eu", &jira.base_url(), serde_json::json!({}));
    assert_eq!(eu.descriptor().id, "jira-eu");
    let mut sink = VecSink(Vec::new());
    eu.sync(None, &mut sink).await.expect("sync succeeds");
    assert!(!sink.0.is_empty());
    for item in &sink.0 {
        assert_eq!(
            item.entity.namespace, "jira-eu",
            "{} is namespaced to the adapter kind, not to the instance",
            item.entity
        );
    }
    assert!(
        sink.0
            .iter()
            .any(|i| i.entity.to_string() == "jira-eu:PAY-231")
    );
    jira.assert_no_violations();
}

/// Scoping by project must reach the server as JQL, not as a client-side
/// filter: a 50,000-issue instance cannot be filtered locally.
///
/// The unscoped run is the control -- without it, an adapter that syncs nothing
/// at all would pass the "every key starts with PAY-" half.
#[tokio::test]
async fn a_project_scope_is_pushed_into_the_jql() {
    let jira = spawn_mock_jira().await;
    let scoped = source(&jira.base_url(), serde_json::json!({ "projects": ["PAY"] }));
    let all = source(&jira.base_url(), serde_json::json!({}));
    let (keys, _) = sync_all(scoped.as_ref(), None).await;
    let (every, _) = sync_all(all.as_ref(), None).await;
    assert!(!keys.is_empty());
    assert!(keys.iter().all(|k| k.starts_with("PAY-")), "{keys:?}");
    assert!(
        every.iter().any(|k| k.starts_with("OPS-")),
        "the unscoped run must see the project the scoped one filtered out: {every:?}"
    );
    assert_eq!(keys.len(), every.len() - 1, "{keys:?} vs {every:?}");
    jira.assert_no_violations();
}

// -- the widened payload (issue #32) ----------------------------------------

/// `payload` is the product, not a by-product.
///
/// Spec §3a keeps the raw record so a later mapping can re-project it without
/// re-syncing, and the §3a generic detail view renders straight out of it. So
/// a name missing from `BASE_FIELDS` is not merely a field the *mapping* does
/// not read today -- it is data the mirror will never hold, and the only way
/// to get it is a re-sync of every issue. Which is why this is asserted
/// against the wire rather than against the constant: `assert_no_violations`
/// is what certifies the widened query is one a real Jira would accept, and
/// the constant on its own certifies nothing.
///
/// Both branches of every field, from the fixture, so an adapter that hard-
/// coded any of them fails here.
#[tokio::test]
async fn a_synced_issue_carries_epic_membership_links_and_resolution() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.unwrap();
    let payload = |key: &str| {
        sink.0
            .iter()
            .find(|i| i.entity.key == key)
            .unwrap_or_else(|| panic!("{key} is in the fixture"))
            .payload
            .clone()
    };

    // Epic membership -- what the Contexts work reads, and the whole reason
    // this widening is ordered before it.
    assert_eq!(payload("PAY-231")["fields"]["parent"]["key"], "PAY-200");
    assert_eq!(
        payload("PAY-231")["fields"]["parent"]["fields"]["issuetype"]["name"],
        "Epic"
    );
    assert!(
        payload("OPS-77")["fields"].get("parent").is_none(),
        "an issue with no epic must not acquire one"
    );

    // Links, at both ends.
    let blocked = payload("PAY-228");
    assert_eq!(blocked["fields"]["issuelinks"][0]["type"]["name"], "Blocks");
    assert_eq!(
        blocked["fields"]["issuelinks"][0]["inwardIssue"]["key"],
        "OPS-77"
    );
    assert_eq!(
        payload("OPS-77")["fields"]["issuelinks"][0]["outwardIssue"]["key"],
        "PAY-228"
    );
    assert_eq!(
        payload("PAY-240")["fields"]["issuelinks"]
            .as_array()
            .expect("the container is served even when empty")
            .len(),
        0
    );

    // Resolution, labels, and the two time fields.
    assert_eq!(payload("PAY-219")["fields"]["resolution"]["name"], "Done");
    assert!(payload("PAY-231")["fields"]["resolution"].is_null());
    assert!(payload("PAY-231")["fields"]["labels"].is_array());
    assert_eq!(payload("PAY-231")["fields"]["timeoriginalestimate"], 57_600);
    assert_eq!(payload("PAY-231")["fields"]["timespent"], 16_200);
    assert!(payload("PAY-240")["fields"]["timespent"].is_null());

    jira.assert_no_violations();
}

/// **The three typed facts and the worklog** (#2403) read off a synced issue
/// through the paths the adapter declares, the exact query the sync sends:
/// PAY-231's reporter by username, its created date as an instant, its time
/// spent in seconds, and its worklog summed by author. An issue nobody logged
/// on reads no time spent and an empty worklog, never zero for a miss.
#[tokio::test]
async fn a_synced_issue_reads_its_reporter_created_spent_and_worklog_through_the_descriptor() {
    use knobas_core::payload::{parse_instant, resolve_string, resolve_worklog};

    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.unwrap();
    let descriptor = source.descriptor();
    let paths = descriptor
        .payload_paths
        .iter()
        .find(|p| p.kind == "ticket")
        .expect("the adapter declares its tickets");
    let payload = |key: &str| {
        sink.0
            .iter()
            .find(|i| i.entity.key == key)
            .unwrap_or_else(|| panic!("{key} is in the fixture"))
            .payload
            .clone()
    };

    let logged = payload("PAY-231");
    assert_eq!(
        resolve_string(&logged, &paths.reporter).as_deref(),
        Some("mara.lindqvist")
    );
    let created = resolve_string(&logged, &paths.created).expect("PAY-231 has a created date");
    assert_eq!(
        parse_instant(&created).map(|at| at.to_rfc3339()),
        Some("2026-08-08T11:48:00+00:00".to_owned()),
        "{created}"
    );
    assert_eq!(
        knobas_core::payload::resolve_number(&logged, &paths.time_spent),
        Some(16_200.0)
    );
    assert_eq!(
        resolve_worklog(&logged, &paths.worklog),
        Some([("mara.lindqvist".to_owned(), 16_200)].into())
    );

    let bare = payload("PAY-240");
    assert_eq!(
        knobas_core::payload::resolve_number(&bare, &paths.time_spent),
        None
    );
    assert_eq!(
        resolve_worklog(&bare, &paths.worklog),
        Some(std::collections::BTreeMap::new())
    );

    jira.assert_no_violations();
}

/// **The attachment list** (#2404): `attachment` rides in `fields=` with no
/// violation, and PAY-231's four files read off the payload through the
/// descriptor's own `attachments` declaration, with their names, sizes,
/// authors, dates and URLs. A ticket with none carries an empty list.
#[tokio::test]
async fn a_synced_issue_carries_its_attachment_list() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.unwrap();
    let payload = |key: &str| {
        sink.0
            .iter()
            .find(|i| i.entity.key == key)
            .unwrap_or_else(|| panic!("{key} is in the fixture"))
            .payload
            .clone()
    };
    let declared = source
        .descriptor()
        .payload_paths
        .into_iter()
        .find(|p| p.kind == "ticket")
        .expect("a ticket declares its paths")
        .attachments;

    let files = knobas_core::payload::resolve_attachments(&payload("PAY-231"), &declared);
    let base = jira.base_url();
    let base = base.trim_end_matches('/');
    let read: Vec<_> = files
        .iter()
        .map(|a| {
            (
                a.name.as_str(),
                a.size,
                a.author.as_deref(),
                a.created.map(|t| t.to_rfc3339()),
                a.content_url.strip_prefix(base),
                a.thumbnail_url
                    .as_deref()
                    .and_then(|t| t.strip_prefix(base)),
                a.mime.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        read,
        vec![
            (
                "psp-409-trace.png",
                Some(186_368),
                Some("Lena Hoffmann"),
                Some("2026-08-12T09:14:00+00:00".to_owned()),
                Some("/secure/attachment/50000/psp-409-trace.png"),
                Some("/secure/thumbnail/50000/psp-409-trace.png"),
                Some("image/png"),
            ),
            (
                "retry-timeline.png",
                Some(98_304),
                Some("Mara Lindqvist"),
                Some("2026-08-19T15:02:00+00:00".to_owned()),
                Some("/secure/attachment/50001/retry-timeline.png"),
                Some("/secure/thumbnail/50001/retry-timeline.png"),
                Some("image/png"),
            ),
            (
                "sepa-error-codes.pdf",
                Some(1_258_291),
                Some("Priya Nair"),
                Some("2026-08-12T11:30:00+00:00".to_owned()),
                Some("/secure/attachment/50002/sepa-error-codes.pdf"),
                None,
                Some("application/pdf"),
            ),
            (
                "batch-13-failures.csv",
                Some(49_152),
                Some("Lena Hoffmann"),
                Some("2026-08-14T08:45:00+00:00".to_owned()),
                Some("/secure/attachment/50003/batch-13-failures.csv"),
                None,
                Some("text/csv"),
            ),
        ]
    );
    assert_eq!(
        files.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["50000", "50001", "50002", "50003"]
    );
    assert_eq!(
        payload("OPS-77")["fields"]["attachment"],
        serde_json::json!([])
    );

    jira.assert_no_violations();
}

/// **The full re-sync the field change orders** (#2404): a cursor this
/// adapter wrote before `attachment` joined the field list (version 4) is
/// read as none, so the first run after the upgrade walks every issue and
/// each one arrives with its `fields.attachment`. So is one from before
/// #2455's comment lines (version 5), which rewrites every `body_text`, and
/// one from before #2683's mentions lists (version 6).
#[tokio::test]
async fn a_cursor_from_before_the_attachment_list_orders_a_full_re_sync() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let (every, cursor) = sync_all(source.as_ref(), None).await;
    let (idle, _) = sync_all(source.as_ref(), Some(cursor.clone())).await;
    assert!(
        idle.is_empty(),
        "this build's own cursor is incremental: {idle:?}"
    );

    let mut before: serde_json::Value = serde_json::from_str(&cursor).unwrap();
    assert_eq!(before["v"], 7);
    // From before #2683's `mentions` lists (version 6): every issue again,
    // each carrying the lists.
    before["v"] = serde_json::json!(6);
    let mut mentions = VecSink(Vec::new());
    source
        .sync(Some(before.to_string()), &mut mentions)
        .await
        .unwrap();
    assert_eq!(
        mentions.0.len(),
        every.len(),
        "a version-6 cursor walks the whole source"
    );
    assert!(
        mentions.0.iter().all(|i| i.payload["mentions"].is_array()),
        "and every issue carries its mentions list"
    );
    before["v"] = serde_json::json!(5);
    let mut comment_lines = VecSink(Vec::new());
    source
        .sync(Some(before.to_string()), &mut comment_lines)
        .await
        .unwrap();
    assert_eq!(
        comment_lines.0.len(),
        every.len(),
        "a version-5 cursor walks the whole source too"
    );
    assert!(
        comment_lines
            .0
            .iter()
            .any(|i| i.body_text.contains(knobas_source::docs::indexed::COMMENT)),
        "and the walk writes the comment lines"
    );

    before["v"] = serde_json::json!(4);
    let mut sink = VecSink(Vec::new());
    source
        .sync(Some(before.to_string()), &mut sink)
        .await
        .unwrap();

    let mut keys: Vec<_> = sink.0.iter().map(|i| i.entity.key.clone()).collect();
    let mut every = every;
    keys.sort();
    every.sort();
    assert_eq!(
        keys, every,
        "the run after the upgrade walks the whole source"
    );
    assert!(
        sink.0
            .iter()
            .all(|i| i.payload["fields"]["attachment"].is_array()),
        "every issue carries its attachment list"
    );
    jira.assert_no_violations();
}

/// The same payload, through the *incremental* path.
///
/// `/search` is one query and every run sends the same `fields=`, so this
/// cannot realistically diverge -- but it is what the backfill's premise
/// rests on, and stating it here is what makes the premise checked rather
/// than assumed: an incremental run delivers the widened payload for the
/// issues it returns, and returns **only** those. Everything else keeps
/// whatever the mirror last stored, which is what the cursor-less backfill
/// exists to repair.
#[tokio::test]
async fn an_incremental_run_delivers_the_widened_payload_for_what_it_returns() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let (_, cursor) = sync_all(source.as_ref(), None).await;

    jira.touch_issue("PAY-228");
    let mut sink = VecSink(Vec::new());
    source.sync(Some(cursor), &mut sink).await.unwrap();

    assert_eq!(sink.0.len(), 1, "only the touched issue comes back");
    assert_eq!(sink.0[0].entity.key, "PAY-228");
    assert_eq!(
        sink.0[0].payload["fields"]["issuelinks"][0]["inwardIssue"]["key"], "OPS-77",
        "an incremental run sends the same fields= as a full one"
    );
    assert_eq!(sink.0[0].payload["fields"]["parent"]["key"], "PAY-200");
    jira.assert_no_violations();
}

// -- the attachment bytes (#2405) --------------------------------------------

/// What an attachment's bytes are recorded into for a download: the name the
/// adapter suggested and every byte, in order.
/// Shared with `attachment_denied.rs`.
#[derive(Default)]
pub(crate) struct Kept {
    pub(crate) name: Option<String>,
    pub(crate) bytes: Vec<u8>,
}

#[async_trait::async_trait]
impl knobas_source::run::DownloadSink for Kept {
    async fn start(&mut self, file_name: &str) -> Result<(), SourceError> {
        self.name = Some(file_name.to_owned());
        Ok(())
    }
    async fn write(&mut self, bytes: &[u8]) -> Result<(), SourceError> {
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
}

/// PAY-231's second screenshot's content address on `jira`, as the sync
/// emitted it into the payload.
fn timeline_url(jira: &MockServer) -> String {
    format!(
        "{}/secure/attachment/50001/retry-timeline.png",
        jira.base_url().trim_end_matches('/')
    )
}

/// **An attachment's bytes through the credential** (#2405): the preview's
/// read answers the whole file, a PNG of the size the list declares, and
/// stops at a cap smaller than the file with the file's size rather than a
/// cut file. The app asks with 5 MiB (`ATTACHMENT_CAP`); a smaller cap here
/// holds the refusal without a fixture file over 5 MiB.
#[tokio::test]
async fn an_attachments_bytes_come_through_the_credential_and_stop_at_the_cap() {
    use knobas_source::view::{ATTACHMENT_CAP, FileBytes};
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let url = timeline_url(&jira);

    let read = source
        .attachment_bytes("jira:PAY-231", &url, ATTACHMENT_CAP)
        .await
        .unwrap()
        .expect("Jira reads attachments");
    let FileBytes::Read(bytes) = read else {
        panic!("a 96 KB file is under 5 MiB: {read:?}")
    };
    assert_eq!(bytes.len(), 98_304);
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "{:?}", &bytes[..8]);

    let capped = source
        .attachment_bytes("jira:PAY-231", &url, 64 * 1024)
        .await
        .unwrap();
    assert_eq!(capped, Some(FileBytes::TooLarge { size: 98_304 }));
    // The size is the one Jira announces, believed before a byte is read: a
    // read cut at 1 KiB of a 182 KB file could not know it.
    let trace = timeline_url(&jira).replace("50001/retry-timeline", "50000/psp-409-trace");
    let announced = source
        .attachment_bytes("jira:PAY-231", &trace, 1024)
        .await
        .unwrap();
    assert_eq!(announced, Some(FileBytes::TooLarge { size: 186_368 }));

    jira.assert_no_violations();
}

/// **The download** (#2405): the same file streamed into a sink under the
/// name the mirror lists, every byte of it. The app's sink numbers the file
/// in the Downloads folder (`crates/knobas-app/tests/it/attachments_ipc.rs`).
#[tokio::test]
async fn an_attachment_downloads_whole_under_its_listed_name() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let mut kept = Kept::default();
    let streamed = source
        .download_attachment(
            "jira:PAY-231",
            &timeline_url(&jira),
            "retry-timeline.png",
            &mut kept,
        )
        .await
        .unwrap();
    assert!(streamed, "Jira downloads attachments");
    assert_eq!(kept.name.as_deref(), Some("retry-timeline.png"));
    assert_eq!(kept.bytes.len(), 98_304);
    assert!(kept.bytes.starts_with(b"\x89PNG"));
    jira.assert_no_violations();
}

/// **The credential never leaves the instance** (#2405): an address on
/// another host, or one on this host outside its attachments, is refused
/// before anything is sent.
#[tokio::test]
async fn an_attachment_address_off_the_instance_is_refused_unsent() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let base = jira.base_url();
    let base = base.trim_end_matches('/');
    for url in [
        "https://elsewhere.example/secure/attachment/50001/retry-timeline.png".to_owned(),
        format!("{base}.evil.example/secure/attachment/50001/x.png"),
        format!("{base}/rest/api/2/myself"),
        format!("{base}/secure/attachment/../../rest/api/2/myself"),
    ] {
        let read = source.attachment_bytes("jira:PAY-231", &url, 1024).await;
        assert!(
            matches!(read, Err(SourceError::Protocol { status: None, .. })),
            "{url}: {read:?}"
        );
    }
    jira.assert_no_violations();
}

/// **Unreachable and refused** (#2405): a Jira that does not answer is
/// `Unreachable` (the page's stale strip), and one that refuses the
/// credential is `Unauthorized` with its status.
#[tokio::test]
async fn an_attachment_read_on_a_failing_jira_is_unreachable_or_unauthorized() {
    let jira = spawn_mock_jira().await;
    let source = source(
        &jira.base_url(),
        serde_json::json!({ "request_timeout_secs": 1 }),
    );
    let url = timeline_url(&jira);
    jira.set_fault(MockFault::Timeout {
        hang_ms: HANG_FOR_GOOD_MS,
    });
    let hung = within_the_guard(source.attachment_bytes("jira:PAY-231", &url, 1024)).await;
    assert!(matches!(hung, Err(SourceError::Unreachable(_))), "{hung:?}");

    jira.set_fault(MockFault::Unauthorized);
    let refused = source.attachment_bytes("jira:PAY-231", &url, 1024).await;
    assert!(
        matches!(
            refused,
            Err(SourceError::Unauthorized { status: Some(401) })
        ),
        "{refused:?}"
    );
    jira.assert_no_violations();
}

/// A mock-backed run colours its tickets through the adapter's own state
/// declaration (#2468): to do draws nothing, in progress is `info`, done is
/// `ok`. The mock serves `statusCategory` inside `status`, as Data Center
/// does, so the category reaches the payload with no extra field asked for.
#[tokio::test]
async fn a_mock_backed_run_colours_to_do_in_progress_and_done() {
    use knobas_core::tone::Tone;
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.unwrap();
    let template = knobas_source_jira::descriptor_template();
    let ticket = template
        .payload_paths
        .iter()
        .find(|paths| paths.kind == "ticket")
        .expect("the ticket kind declares its paths");
    let mut drawn = std::collections::BTreeMap::new();
    for item in &sink.0 {
        let status = &item.payload["fields"]["status"];
        assert!(
            status["statusCategory"]["key"].is_string(),
            "{} carries its status category: {status}",
            item.entity
        );
        let chip = knobas_core::payload::resolve_state(&item.payload, &ticket.state);
        drawn.insert(
            status["name"].as_str().unwrap().to_owned(),
            chip.and_then(|chip| chip.tone),
        );
    }
    for (status, tone) in [
        ("To Do", None),
        ("In Progress", Some(Tone::Info)),
        ("Done", Some(Tone::Ok)),
    ] {
        assert_eq!(drawn.get(status), Some(&tone), "{status} in {drawn:?}");
    }
}

// -- a ticket's fields (ADR-0054) ---------------------------------------------

/// The fields' read, the assignable search and both edits, each a request
/// the WADL declares (mockd records anything else): PAY-231 retitled, given
/// a priority and a label, and assigned, each read back from mockd and from
/// the adapter's own fields read; then put back. A user with *Assign
/// Issues* alone would be refused an assignee carried in the issue's `PUT`,
/// so it never rides there (mockd refuses a field it does not edit).
#[tokio::test]
async fn a_ticket_is_edited_field_by_field_and_reads_back() {
    let jira = spawn_mock_jira().await;
    let source = source(&jira.base_url(), serde_json::json!({}));
    let before = jira.state().issue("PAY-231").expect("in the fixture");

    let fields = source
        .ticket_fields("jira:PAY-231")
        .await
        .expect("the fields read")
        .expect("a Jira issue edits");
    assert_eq!(knobas_source::ticket::fault(&fields), None);
    assert_eq!(
        fields.get("title").unwrap().value,
        serde_json::json!(before.summary)
    );
    assert!(fields.fields.iter().all(|f| f.readonly.is_none()));

    let people = source
        .field_options("jira:PAY-231", "assignee", "")
        .await
        .expect("the assignable search")
        .expect("the assignee has a list");
    assert!(people.complete);
    // Typed words find a person by their username or by their name, either
    // alone (the final suite's mutants in mockd's assignable search: either
    // `||` turned into `&&` went unseen).
    for typed in ["mara.lind", "mara lind"] {
        let found = source
            .field_options("jira:PAY-231", "assignee", typed)
            .await
            .expect("the assignable search")
            .expect("the assignee has a list");
        assert!(
            found.options.iter().any(|o| o.value == "mara.lindqvist"),
            "{typed:?} finds Mara: {:?}",
            found.options.iter().map(|o| &o.value).collect::<Vec<_>>()
        );
    }
    // A field whose options ride in the fields' answer has no list to ask
    // for (the final suite's mutants: the custom-field test turned around
    // sent the assignable search for every field).
    assert_eq!(
        source
            .field_options("jira:PAY-231", "priority", "")
            .await
            .expect("no request to fail"),
        None
    );
    let someone = people
        .options
        .iter()
        .find(|o| Some(&o.value) != before.assignee.as_ref())
        .expect("somebody else to assign")
        .value
        .clone();

    let edit = |title: Option<&str>,
                assignee: Option<knobas_source::Assignee>,
                priority: Option<&str>,
                labels: Option<knobas_source::LabelChange>| WriteOp::EditTicket {
        entity: "jira:PAY-231".to_owned(),
        title: title.map(str::to_owned),
        assignee,
        priority: priority.map(str::to_owned),
        labels,
        fields: std::collections::BTreeMap::new(),
    };
    source
        .write(edit(
            Some("Retry SEPA payouts three times"),
            Some(knobas_source::Assignee::Account(someone.clone())),
            Some("Highest"),
            Some(knobas_source::LabelChange {
                add: vec!["sepa".into()],
                remove: vec![],
            }),
        ))
        .await
        .expect("mockd takes the edit");
    let after = jira.state().issue("PAY-231").unwrap();
    assert_eq!(after.summary, "Retry SEPA payouts three times");
    assert_eq!(after.priority.as_deref(), Some("Highest"));
    assert_eq!(after.labels, ["sepa"]);
    assert_eq!(after.assignee.as_deref(), Some(someone.as_str()));
    assert!(
        after.updated > before.updated,
        "a sync after it sees the change"
    );
    let read = source.ticket_fields("jira:PAY-231").await.unwrap().unwrap();
    assert_eq!(
        read.get("labels").unwrap().value,
        serde_json::json!(["sepa"])
    );
    assert_eq!(
        read.get("assignee").unwrap().value,
        serde_json::json!(someone)
    );

    source
        .write(edit(
            Some(&before.summary),
            Some(before.assignee.clone().map_or(
                knobas_source::Assignee::Nobody,
                knobas_source::Assignee::Account,
            )),
            None,
            Some(knobas_source::LabelChange {
                add: vec![],
                remove: vec!["sepa".into()],
            }),
        ))
        .await
        .expect("mockd takes the edit back");
    let back = jira.state().issue("PAY-231").unwrap();
    assert_eq!(back.summary, before.summary);
    assert_eq!(back.assignee, before.assignee);
    assert!(back.labels.is_empty());

    let refused = source.write(edit(None, None, Some("Urgent"), None)).await;
    assert!(
        matches!(&refused, Err(SourceError::Protocol { message, .. }) if message.contains("Urgent")),
        "Jira's own sentence names the priority: {refused:?}"
    );
    jira.assert_no_violations();
}
