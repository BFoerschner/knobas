//! Stream C's certification: the adapter against the HTTP-level mock.
//!
//! The unit tests inside the crate pin the *algorithm*; these pin the *wire
//! contract* -- that every request this adapter sends is one `knobas-mockd`'s
//! TeamCity route table, locator grammar and `fields=` validator recognise,
//! and that the Tidewater fixture comes back as knobas entities.
//!
//! Three things about mockd shape the tests below and are worth stating once:
//!
//! * **mockd accepts any non-empty `Bearer`/`Basic` credential.** A "wrong
//!   token" is therefore not a 401 -- rejection is what
//!   [`MockFault::Unauthorized`] is for, and the unauthorized cases run
//!   against their own server with that fault set.
//! * **`fields=` is validated against a closed set of names** (mockd deviation
//!   6) and **the route table is the allowlist**. Both answer a mistake with a
//!   real error *and* a recorded [`Violation`](knobas_mockd::Violation), which
//!   is why every test here ends with `assert_no_violations()`.
//! * **Builds come back newest-first**, as they do on a real server, and
//!   nothing below asserts an order -- because the run does not depend on one.
//!   The opening probe's page is read for its **maximum** id, which is the
//!   same number however the rows are arranged. It used to be read for row 0,
//!   and a real TeamCity answering an unordered page wedged the source
//!   permanently (issue #91); `sync`'s own unit tests hold that, against a
//!   fake that can serve a page whose row 0 is not its maximum, which this one
//!   cannot.
//!
//! Expectations are **computed from `knobas_source_mock::fixture()`**, not
//! hard-coded: mockd transcribes `build.num` to `build.id` and `build.cfg` to
//! `buildType.id`, and if that ever changes these fail naming the ids they
//! actually saw rather than a bare assertion.

use knobas_mockd::{MockFault, TcStatus, spawn_mock_teamcity};
use knobas_source::contract::{Fault, VecSink, battery};
use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source, SourceError, SyncItem};

fn instance(base_url: &str, config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "teamcity".to_owned(),
        kind: knobas_source_teamcity::ADAPTER_KIND.to_owned(),
        display_name: "Tidewater CI".to_owned(),
        base_url: base_url.to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some(knobas_mockd::TEAMCITY_TOKEN.to_owned()),
        account: None,
        config,
    }
}

fn adapter(base_url: &str, config: serde_json::Value) -> Box<dyn Source> {
    match knobas_source_teamcity::build(instance(base_url, config)) {
        Ok(s) => s,
        // `Box<dyn Source>` is not `Debug`, so `expect` is unavailable.
        Err(e) => panic!("the adapter must build against mockd: {e:?}"),
    }
}

/// The adapter with its **views** excused, for [`passes_the_contract_battery`]
/// only. **Not a witness** of either view.
///
/// Battery clause 9 reads the source view of every entity the sync emitted.
/// A configuration's view reads `GET /app/rest/buildTypes/id:{id}`, and a
/// build's reads `GET /app/rest/builds/id:{id}` with view fields, its changes
/// and its artifacts -- none of which mockd serves, and will not: mockd is
/// frozen, *nothing new* (ADR-0013, `docs/agents/working-model.md`), the rule
/// #297 met the same way for Jira's connection probe. So `view` answers
/// `Ok(None)` for a `teamcity:buildType:…` or `teamcity:build:…` entity
/// without a request, and delegates every other call to the real adapter, so
/// clauses 1–8 still run against it everywhere mockd can answer. TeamCity
/// emits no third kind, so clause 9 meets no view here.
///
/// Both views are witnessed where a witness can be: against the real server
/// by `passes_the_contract_battery_against_the_seeded_server` in
/// `live_teamcity_seeded.rs` (clause 9 included), and for their mapping by
/// the wiremock tests in `tests/it/view.rs` (configuration) and
/// `tests/it/view_build.rs` (build). Rulings on #664 (the configuration,
/// 2026-10-12) and the same rule extended to the build by #665's dispatch.
struct ViewsExcused(Box<dyn Source>);

#[async_trait::async_trait]
impl Source for ViewsExcused {
    fn descriptor(&self) -> knobas_source::SourceDescriptor {
        self.0.descriptor()
    }

    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        self.0.test_connection().await
    }

    async fn sync(
        &self,
        cursor: Option<knobas_source::Cursor>,
        sink: &mut (dyn knobas_source::Sink + Send),
    ) -> Result<knobas_source::Cursor, SourceError> {
        self.0.sync(cursor, sink).await
    }

    async fn write(
        &self,
        op: knobas_source::WriteOp,
    ) -> Result<knobas_source::WriteReceipt, SourceError> {
        self.0.write(op).await
    }

    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        self.0.reachable_transitions(entity).await
    }

    /// Delegated: a build's refresh reads `GET /app/rest/builds/id:{id}`
    /// with the run's own record fields, which mockd serves (#2099).
    async fn refresh(&self, entity: &str) -> Result<knobas_source::RefreshAnswer, SourceError> {
        self.0.refresh(entity).await
    }

    /// Delegated: a configuration's walk reads `/app/rest/builds` by
    /// `buildType:`, which mockd serves (#2564).
    async fn refresh_under(
        &self,
        entity: &str,
        cursor: Option<&str>,
    ) -> Result<knobas_source::UnderAnswer, SourceError> {
        self.0.refresh_under(entity, cursor).await
    }

    async fn view(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        if entity.starts_with("teamcity:buildType:") || entity.starts_with("teamcity:build:") {
            return Ok(None);
        }
        self.0.view(entity, section).await
    }
}

/// A build configuration in the fixture that has **no** build in flight.
///
/// The contract battery requires an incremental sync after no changes to emit
/// nothing -- and a running build is, by definition, something to re-emit on
/// every poll. Scoping the certified instance to a quiet configuration is what
/// makes clause 2 meaningful here rather than vacuous or impossible.
fn quiet_build_type() -> String {
    let f = knobas_source_mock::fixture();
    let mut cfgs: Vec<&str> = f.builds.iter().map(|b| b.cfg.as_str()).collect();
    cfgs.sort_unstable();
    cfgs.dedup();
    cfgs.into_iter()
        .find(|cfg| {
            f.builds
                .iter()
                .filter(|b| &b.cfg == cfg)
                .all(|b| b.status != "running")
        })
        .expect("the fixture has a configuration with no running build")
        .to_owned()
}

/// The newest finished build id in that configuration -- the watermark a full
/// sync scoped to it must land on.
fn quiet_newest_build() -> i64 {
    let cfg = quiet_build_type();
    knobas_source_mock::fixture()
        .builds
        .iter()
        .filter(|b| b.cfg == cfg && b.status != "running")
        .map(|b| i64::from(b.num))
        .max()
        .expect("that configuration has a finished build")
}

/// The fixture's running build, and the configuration it belongs to.
fn running_build() -> (i64, String) {
    let b = knobas_source_mock::fixture()
        .builds
        .iter()
        .find(|b| b.status == "running")
        .expect("the fixture has a running build");
    (i64::from(b.num), b.cfg.clone())
}

async fn sync(source: &dyn Source, cursor: Option<String>) -> (Vec<SyncItem>, String) {
    let mut sink = VecSink(Vec::new());
    let next = source.sync(cursor, &mut sink).await.expect("sync succeeds");
    (sink.0, next)
}

fn keys(items: &[SyncItem]) -> Vec<String> {
    items.iter().map(|i| i.entity.key.clone()).collect()
}

/// The watermark inside an opaque cursor. Only the tests that assert an
/// *inequality* look inside it; the ones that assert a fixed position compare
/// the whole string, because byte-stability is itself the contract.
fn since_build_id(cursor: &str) -> i64 {
    serde_json::from_str::<serde_json::Value>(cursor)
        .ok()
        .and_then(|v| v["since_build_id"].as_i64())
        .unwrap_or_else(|| panic!("not a cursor this adapter wrote: {cursor}"))
}

/// The shared suite every adapter must pass.
///
/// The unauthorized case gets **its own server** with the fault set, rather
/// than a wrong token against the shared one: mockd accepts any non-empty
/// credential, and the battery keeps the healthy adapter alive and calls it
/// again after building the faulted ones, so a fault on the shared server
/// would make those later calls fail with the wrong error.
#[tokio::test]
async fn passes_the_contract_battery() {
    let healthy = spawn_mock_teamcity().await;
    let denied = spawn_mock_teamcity().await;
    denied.set_fault(MockFault::Unauthorized);
    let healthy_url = healthy.base_url();
    let denied_url = denied.base_url();
    let dead_url = knobas_mockd::refused_url();
    let config = serde_json::json!({ "build_type_ids": [quiet_build_type()] });

    battery(move |fault| {
        let url = match fault {
            Fault::None => healthy_url.clone(),
            Fault::Unauthorized => denied_url.clone(),
            Fault::Unreachable => dead_url.clone(),
        };
        // The views are excused here and witnessed elsewhere; see
        // `ViewsExcused`.
        Box::new(ViewsExcused(adapter(&url, config.clone()))) as Box<dyn Source>
    })
    .await;

    // An endpoint, verb, locator dimension or field name this adapter invented
    // would be recorded here rather than silently accepted.
    healthy.assert_no_violations();
    denied.assert_no_violations();
}

/// **The refresh's transport** (#2099): `GET /app/rest/builds/id:{id}`
/// with the record fields, a 404 read as *gone* and a running build read as
/// the run's in-flight poll emits it. A regression check of the client's
/// mapping, not a certificate: that is the seeded suite's
/// `a_queued_build_reads_back_at_once_as_the_sync_emits_it_and_a_deleted_one_as_gone`.
#[tokio::test]
async fn a_refresh_reads_a_build_by_id_and_a_404_as_gone() {
    use knobas_source::RefreshAnswer;
    let server = spawn_mock_teamcity().await;
    let source = adapter(&server.base_url(), serde_json::json!({}));
    let (id, cfg) = running_build();
    let (items, _) = sync(source.as_ref(), None).await;
    let synced = items
        .iter()
        .find(|i| i.entity.key == format!("build:{id}"))
        .expect("the run emits the running build");
    match source.refresh(&format!("teamcity:build:{id}")).await {
        Ok(RefreshAnswer::Item(item)) => {
            assert_eq!(item.payload, synced.payload);
            assert_eq!(item.payload["buildTypeId"], cfg.as_str());
        }
        other => panic!("the running build reads back, not {other:?}"),
    }
    let gone = source.refresh("teamcity:build:987654").await;
    assert!(matches!(gone, Ok(RefreshAnswer::Gone)), "{gone:?}");
    server.assert_no_violations();
}

/// **⌘R on a repository's Builds tab finds a configuration's new build**
/// (#2564), over the wire: after a run, a build queued at TeamCity comes back
/// from the walk of its configuration, as the run would emit it, and the
/// position stays where the run left it. The locator is one mockd's grammar
/// accepts (no violation), and asks that configuration alone.
#[tokio::test]
async fn a_walk_of_a_configuration_finds_a_build_queued_since_the_run() {
    use knobas_source::UnderAnswer;
    let server = spawn_mock_teamcity().await;
    let cfg = quiet_build_type();
    let source = adapter(&server.base_url(), serde_json::json!({}));
    let (_, cursor) = sync(source.as_ref(), None).await;
    let entity = format!("teamcity:buildType:{cfg}");
    match source.refresh_under(&entity, Some(&cursor)).await {
        Ok(UnderAnswer::Walked {
            items,
            cursor: None,
        }) => {
            assert!(items.is_empty(), "nothing new yet; got {:?}", keys(&items));
        }
        other => panic!("the walk of {entity}, not {other:?}"),
    }

    let queued = server.state().queue_build(&cfg, "main");
    let walked = match source.refresh_under(&entity, Some(&cursor)).await {
        Ok(UnderAnswer::Walked {
            items,
            cursor: None,
        }) => items,
        other => panic!("the walk of {entity}, not {other:?}"),
    };
    assert_eq!(keys(&walked), [format!("build:{queued}")]);
    let (synced, _) = sync(source.as_ref(), Some(cursor)).await;
    let by_run = synced
        .iter()
        .find(|i| i.entity.key == format!("build:{queued}"))
        .expect("the run emits the queued build");
    assert_eq!(walked[0].payload, by_run.payload);
    server.assert_no_violations();
}

/// Authorship, at the wire: `triggered(user(username))` is the only place
/// TeamCity names the person who started a build, so the selector has to ask
/// for it and the mock has to recognise the name.
///
/// The fixture names a person for one build and nobody for the others, and
/// both are asserted here. A run that reported the same author for every build
/// -- or `None` for every build, which is what the narrow selector produced --
/// would fail one of the two.
#[tokio::test]
async fn a_build_names_the_person_who_triggered_it() {
    let server = spawn_mock_teamcity().await;
    let (items, _) = sync(
        adapter(&server.base_url(), serde_json::json!({})).as_ref(),
        None,
    )
    .await;

    let f = knobas_source_mock::fixture();
    let mut named = 0;
    for b in &f.builds {
        let it = items
            .iter()
            .find(|i| i.entity.key == format!("build:{}", b.num))
            .unwrap_or_else(|| panic!("build {} missing; got {:?}", b.num, keys(&items)));
        match b.triggered_by.as_deref() {
            Some(id) => {
                named += 1;
                let p = f
                    .person(id)
                    .expect("the triggerer is a person in the fixture");
                assert_eq!(
                    it.author.as_deref(),
                    Some(p.username.as_str()),
                    "build {} was triggered by {id}",
                    b.num
                );
                assert!(
                    it.body_text.contains(&p.username),
                    "...and is searchable by that person: {:?}",
                    it.body_text
                );
            }
            None => assert_eq!(
                it.author, None,
                "the fixture names nobody for build {}, and an invented author would be indexed \
                 as if it had",
                b.num
            ),
        }
    }
    assert!(
        named > 0 && named < f.builds.len(),
        "the fixture must name a triggerer for some builds and not others, or neither branch \
         above can fail"
    );
    server.assert_no_violations();
}

/// Exit criterion: `sinceBuild` advances only when a finished build was
/// emitted, and an idle poll changes nothing.
#[tokio::test]
async fn the_watermark_advances_on_a_finished_build_and_then_stands_still() {
    let server = spawn_mock_teamcity().await;
    let source = adapter(
        &server.base_url(),
        serde_json::json!({ "build_type_ids": [quiet_build_type()] }),
    );
    let (items, cursor) = sync(source.as_ref(), None).await;
    assert!(
        items
            .iter()
            .any(|i| i.entity.key == format!("build:{}", quiet_newest_build()))
    );
    assert_eq!(
        cursor,
        format!(
            r#"{{"v":2,"since_build_id":{},"scope":"projects:|build_types:{}"}}"#,
            quiet_newest_build(),
            quiet_build_type()
        )
    );

    let (idle_items, idle) = sync(source.as_ref(), Some(cursor.clone())).await;
    assert!(idle_items.is_empty(), "nothing changed upstream");
    assert_eq!(idle, cursor, "byte-identical");
    server.assert_no_violations();
}

/// Exit criterion: a running build is re-polled every run -- there is no
/// watermark that could find it, because its id was handed out when it was
/// queued -- and re-polling it never moves the cursor.
#[tokio::test]
async fn a_running_build_is_re_polled_without_moving_the_cursor() {
    let server = spawn_mock_teamcity().await;
    let (running, _) = running_build();
    let source = adapter(&server.base_url(), serde_json::json!({}));
    let (_, cursor) = sync(source.as_ref(), None).await;
    // A *numeric* comparison, via the helper documented for exactly this. The
    // string form this used to compare is a lexicographic ordering of two JSON
    // documents standing in for an ordering of two build ids: it agrees only
    // while the ids have equal digit counts, and a watermark of 11880 against
    // a running build of 1188 would compare '0' against '}' and pass while
    // being numerically far above the build it claims to sit below.
    assert!(
        since_build_id(&cursor) < running,
        "the watermark must sit below the running build {running}: {cursor}"
    );

    let (items, next) = sync(source.as_ref(), Some(cursor.clone())).await;
    assert!(
        items
            .iter()
            .any(|i| i.entity.key == format!("build:{running}")),
        "the running build is re-fetched without a new id to find it by; got {:?}",
        keys(&items)
    );
    assert_eq!(
        next, cursor,
        "a running build alone does not move the watermark"
    );
    server.assert_no_violations();
}

/// **Issue #105, over the wire**: a build the mirror already holds as running,
/// then canceled on the server, is re-emitted saying so instead of saying
/// `running` for ever.
///
/// The in-crate fake holds the same property, and this is the half it cannot
/// certify: that the locator carrying `canceled:any` is one mockd's grammar
/// accepts, that the default filter really would have hidden the build without
/// it, and that TeamCity's `status: "UNKNOWN"` survives the round trip into
/// the string a user reads. mockd answers an unknown dimension with 400 and a
/// recorded violation, so a locator this adapter cannot legally send fails
/// here rather than passing against a lenient fake.
#[tokio::test]
async fn a_build_canceled_after_it_was_mirrored_running_is_re_emitted_as_canceled() {
    let server = spawn_mock_teamcity().await;
    let (running, cfg) = running_build();
    let source = adapter(
        &server.base_url(),
        serde_json::json!({ "build_type_ids": [cfg] }),
    );
    let (first, cursor) = sync(source.as_ref(), None).await;
    let key = format!("build:{running}");
    assert!(
        first
            .iter()
            .find(|i| i.entity.key == key)
            .is_some_and(|i| i.body_text.contains("running")),
        "the running build is mirrored before anyone knows how it ends; got {:?}",
        keys(&first)
    );

    server.state().cancel_build(running as u64);

    let (items, after) = sync(source.as_ref(), Some(cursor)).await;
    let healed = items
        .iter()
        .find(|i| i.entity.key == key)
        .unwrap_or_else(|| {
            panic!(
                "a canceled build must reach the mirror, or that row says \"running\" for ever \
                 -- there is no deletion channel to retire it; got {:?}",
                keys(&items)
            )
        });
    assert!(
        healed.body_text.contains("finished canceled"),
        "and it must read as a cancellation rather than as `finished UNKNOWN`: {:?}",
        healed.body_text
    );
    assert!(
        !healed.body_text.contains("UNKNOWN"),
        "`UNKNOWN` is TeamCity's word for it and never a user's: {:?}",
        healed.body_text
    );
    assert_eq!(
        healed.payload["status"], "UNKNOWN",
        "the record is kept verbatim; only the rendering changed (spec §3a)"
    );
    assert_eq!(
        after,
        format!(r#"{{"v":2,"since_build_id":{running},"scope":"projects:|build_types:{cfg}"}}"#),
        "and nothing holds the watermark back any more"
    );
    server.assert_no_violations();
}

/// A build queued after the last run is in flight, so it arrives through the
/// unconditional poll -- and holds the watermark below itself, because its id
/// was assigned now and its finish is still to come.
#[tokio::test]
async fn a_newly_queued_build_arrives_and_holds_the_watermark_below_itself() {
    let server = spawn_mock_teamcity().await;
    let cfg = quiet_build_type();
    let source = adapter(
        &server.base_url(),
        serde_json::json!({ "build_type_ids": [cfg.clone()] }),
    );
    let (_, cursor) = sync(source.as_ref(), None).await;
    assert_eq!(
        cursor,
        format!(
            r#"{{"v":2,"since_build_id":{},"scope":"projects:|build_types:{}"}}"#,
            quiet_newest_build(),
            quiet_build_type()
        )
    );

    let queued = server.state().queue_build(&cfg, "main");

    let (items, after) = sync(source.as_ref(), Some(cursor)).await;
    assert!(
        items
            .iter()
            .any(|i| i.entity.key == format!("build:{queued}")),
        "the queued build; got {:?}",
        keys(&items)
    );
    assert!(
        since_build_id(&after) < i64::try_from(queued).expect("a build id fits"),
        "the watermark must stay below a build still in flight -- `sinceBuild` is exclusive, so \
         a watermark at {queued} would put this build permanently out of reach once it finishes \
         (cursor {after})"
    );
    // ...which is not an abstract claim: the very next run still finds it.
    let (again, _) = sync(source.as_ref(), Some(after.clone())).await;
    assert!(
        again
            .iter()
            .any(|i| i.entity.key == format!("build:{queued}")),
        "still reachable while in flight; got {:?}",
        keys(&again)
    );

    // ...and once it finishes, the watermark reaches it.
    server.state().finish_build(queued, TcStatus::Success);
    let (items, done) = sync(source.as_ref(), Some(after)).await;
    assert!(
        items
            .iter()
            .any(|i| i.entity.key == format!("build:{queued}")),
        "the same build, now finished; got {:?}",
        keys(&items)
    );
    assert_eq!(
        done,
        format!(r#"{{"v":2,"since_build_id":{queued},"scope":"projects:|build_types:{cfg}"}}"#)
    );
    server.assert_no_violations();
}

#[tokio::test]
async fn a_401_is_unauthorized_from_both_entry_points() {
    let server = spawn_mock_teamcity().await;
    server.set_fault(MockFault::Unauthorized);
    let source = adapter(&server.base_url(), serde_json::json!({}));
    let connected = source.test_connection().await;
    assert!(
        matches!(connected, Err(SourceError::Unauthorized { .. })),
        "{connected:?}"
    );
    let synced = source.sync(None, &mut VecSink(Vec::new())).await;
    assert!(
        matches!(synced, Err(SourceError::Unauthorized { .. })),
        "{synced:?}"
    );
    // A faulted server still gets well-formed requests.
    server.assert_no_violations();
}

#[tokio::test]
async fn a_server_that_does_not_answer_is_unreachable() {
    let source = adapter(&knobas_mockd::refused_url(), serde_json::json!({}));
    let connected = source.test_connection().await;
    assert!(
        matches!(connected, Err(SourceError::Unreachable(_))),
        "{connected:?}"
    );
    let synced = source.sync(None, &mut VecSink(Vec::new())).await;
    assert!(
        matches!(synced, Err(SourceError::Unreachable(_))),
        "{synced:?}"
    );
}

/// The replaced-server refusal, over the wire.
///
/// The unit tests hold the *decision*; this holds the request it rests on.
/// `GET /app/rest/builds/id:{id}` is a route mockd's allowlist knows and
/// `fields=id` a name its validator accepts, so an adapter that invented
/// either would be a recorded violation here rather than a 404 — which is
/// exactly the failure mode this check must not have, because it reads a 404
/// as "the server was replaced" and would then say so about a healthy one.
///
/// A watermark far above anything in the fixture is the trigger: nothing the
/// run witnesses reaches it, so the run asks the server about that one build
/// and gets the only answer that refuses.
#[tokio::test]
async fn a_watermark_no_build_answers_to_is_refused_over_the_wire() {
    let server = spawn_mock_teamcity().await;
    let source = adapter(&server.base_url(), serde_json::json!({}));
    let mut sink = VecSink(Vec::new());
    let err = source
        .sync(
            Some(r#"{"v":2,"since_build_id":999999}"#.to_owned()),
            &mut sink,
        )
        .await
        .expect_err("a watermark no build on this server answers to must not be synced past");
    assert!(
        matches!(&err, SourceError::Protocol { message: m, .. }
            if m.contains("`/app/rest/builds/id:999999` answers 404")
                && m.contains("Backfill on this source's page")),
        "{err:?}"
    );
    assert!(sink.0.is_empty(), "nothing is emitted from a refused run");
    server.assert_no_violations();
}

/// Two TeamCitys must not overwrite each other's rows: the instance id is the
/// namespace of everything a source emits, and it is chosen at add time (P10).
#[tokio::test]
async fn a_second_instance_namespaces_its_items_to_itself() {
    let server = spawn_mock_teamcity().await;
    let mut i = instance(&server.base_url(), serde_json::json!({}));
    i.id = "teamcity-eu".to_owned();
    let source = match knobas_source_teamcity::build(i) {
        Ok(s) => s,
        Err(e) => panic!("the adapter must build: {e:?}"),
    };
    let (items, _) = sync(source.as_ref(), None).await;
    assert!(!items.is_empty());
    for it in &items {
        assert_eq!(it.entity.namespace, "teamcity-eu");
        assert!(it.entity.to_string().starts_with("teamcity-eu:"));
    }
    server.assert_no_violations();
}

// -- M2's write-back set (issue #43) ----------------------------------------
//
// Both ops are `POST /app/rest/buildQueue`. Their passing paths and their
// refusals (a configuration or a build the server does not have) are
// witnessed on the seeded TeamCity in `tests/live_teamcity_seeded.rs` since
// #1699, and the mockd tests that stood in for them are gone (ADR-0013: the
// real instance is the witness). What stays here asserts nothing about the
// server's answer: a server that is not there at all.

/// ADR-0004 on the write path: a server that is having a moment is
/// `Unreachable`, which the queue waits on, rather than a refusal it would
/// throw the request away for.
#[tokio::test]
async fn a_trigger_against_an_unreachable_server_waits_rather_than_being_refused() {
    let source = adapter(&knobas_mockd::refused_url(), serde_json::json!({}));
    let failed = source
        .write(knobas_source::WriteOp::TriggerBuild {
            entity: format!("teamcity:buildType:{}", quiet_build_type()),
        })
        .await;
    assert!(
        matches!(failed, Err(SourceError::Unreachable(_))),
        "{failed:?}"
    );
}
