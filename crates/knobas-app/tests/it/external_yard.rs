//! **The fixture's yard** (#2724, spec #2719): the fixture installed from
//! its manifest, a source of it added with `"lanes": true` and its clock
//! pinned by `"now"`, and synced. The launcher finds the transfers under
//! their kind's name, their chips in the five tones; a run from the stored
//! cursor ninety seconds later, no full sync, shows a transfer that was
//! running as having come to rest; and a refresh reads one by its id.
//! Run a day and more on, a done transfer has expired (#2751).

use knobas_app::sources::Registry;
use knobas_source::Tone;
use knobas_sync::scheduler::AdapterRegistry as _;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

const NOON: &str = "2026-12-01T12:00:00Z";
const LATER: &str = "2026-12-01T12:01:30Z";

fn at(instant: &str) -> chrono::DateTime<chrono::Utc> {
    instant.parse().unwrap()
}

fn yard_at(registry: &Registry, now: &str) -> Box<dyn knobas_source::Source> {
    registry
        .build(knobas_source::instance::SourceInstance {
            id: "yard".to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour surveys".to_owned(),
            base_url: "https://surveys.example".to_owned(),
            auth: Some(knobas_source::AuthMethod::Pat),
            secret: None,
            account: None,
            config: serde_json::json!({ "lanes": true, "now": now }),
        })
        .unwrap()
}

/// The launcher's answer for `raw` among the yard's transfers.
async fn launcher(
    pool: &sqlx::PgPool,
    registry: &Registry,
    raw: &str,
) -> knobas_search::SearchResponse {
    knobas_app::commands::search::search_inner(
        pool,
        registry,
        knobas_search::SearchQuery {
            titles: false,
            raw: raw.to_owned(),
            limit: 50,
            filters: knobas_search::SearchFilters {
                sources: vec!["yard".to_owned()],
                ..knobas_search::SearchFilters::default()
            },
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn the_yard_s_transfers_are_found_in_five_tones_and_come_to_rest_without_a_full_sync() {
    let (pool, connector) = scratch("yard").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let source = add_source(
        &pool,
        &registry,
        "yard",
        serde_json::json!({ "lanes": true, "now": NOON }),
    )
    .await;
    let mut conn = connector.connect().await.unwrap();
    // The engine judges expiry at the fixture's own pinned instant (#2751).
    let first = knobas_sync::expiry::at(
        at(NOON),
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref()),
    )
    .await
    .unwrap();
    // The first sync's data checks: no claimed role missed a path.
    let judged = knobas_sync::role_check::load(&mut conn, "yard")
        .await
        .unwrap();
    assert!(
        judged
            .values()
            .all(|j| matches!(j, knobas_sync::role_check::Judged::Filled)),
        "{judged:?}"
    );

    // Every transfer's body names its state, so the state's word finds the
    // transfers resting in it, under their kind's name, in its tone.
    let mut running = None;
    for (word, tone) in [
        ("running", Tone::Info),
        ("done", Tone::Ok),
        ("waiting", Tone::Warn),
        ("failed", Tone::Err),
        ("paused", Tone::Muted),
    ] {
        let found = launcher(&pool, &registry, word).await;
        let group = found
            .groups
            .iter()
            .find(|g| g.kind == "transfer")
            .unwrap_or_else(|| panic!("{word:?} finds transfers: {found:?}"));
        assert_eq!(group.label, "Transfer");
        assert!(!group.hits.is_empty(), "{word:?}");
        for hit in &group.hits {
            let chip = hit.row.state.as_ref().expect("a transfer draws a chip");
            assert_eq!(
                (chip.text.as_str(), chip.tone),
                (word, Some(tone)),
                "{}",
                hit.row.entity_id
            );
        }
        if word == "running" {
            running = Some(group.hits[0].row.clone());
        }
    }
    let running = running.unwrap();

    // Ninety seconds on, a run from the stored cursor: not a full sync.
    let later = yard_at(&registry, LATER);
    let second = knobas_sync::expiry::at(
        at(LATER),
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, later.as_ref()),
    )
    .await
    .unwrap();
    assert!(
        second.upserted > 0 && second.upserted < first.upserted,
        "the second run handed what moved, {} of the first's {}",
        second.upserted,
        first.upserted
    );
    let container = running.title.split_once(' ').unwrap().1;
    let found = launcher(&pool, &registry, container).await;
    let now = found
        .groups
        .iter()
        .flat_map(|g| &g.hits)
        .find(|h| h.row.entity_id == running.entity_id)
        .unwrap_or_else(|| panic!("{} is found again: {found:?}", running.entity_id));
    let chip = now.row.state.as_ref().unwrap();
    assert_ne!(
        chip.tone,
        Some(Tone::Info),
        "{} came to rest",
        running.entity_id
    );

    // One transfer is read by its id.
    let read = later.refresh(&running.entity_id).await.unwrap();
    let knobas_source::RefreshAnswer::Item(item) = read else {
        panic!("{} is read by its id: {read:?}", running.entity_id);
    };
    assert_eq!(item.payload["state"], chip.text.as_str());
}

/// Each transfer the mirror holds, by entity id: its state, whether it is
/// live and whether it expired.
async fn transfers(pool: &sqlx::PgPool) -> Vec<(String, String, bool, bool)> {
    sqlx::query_as(
        "select e.id, i.payload->>'state', e.deleted_at is null, e.expired
           from sync.item i join knobas.entity e on e.id = i.entity_id
          where i.source_id = 'yard' and i.kind = 'transfer'
          order by e.id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The yard's transfers expire (#2751): its descriptor keeps a done one a
/// day and a failed one a week. Run on from the stored cursor a day and an
/// hour later, every done transfer of the first sync has left the mirror,
/// marked as expired, and the launcher no longer finds it; the failed and
/// the waiting ones stay.
#[tokio::test]
async fn a_day_on_the_yard_s_done_transfers_have_expired() {
    const DAY_ON: &str = "2026-12-02T13:00:00Z";
    let (pool, connector) = scratch("yard-expiry").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let source = add_source(
        &pool,
        &registry,
        "yard",
        serde_json::json!({ "lanes": true, "now": NOON }),
    )
    .await;
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::expiry::at(
        at(NOON),
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref()),
    )
    .await
    .unwrap();
    let first = transfers(&pool).await;
    let of = |state: &str| -> Vec<String> {
        first
            .iter()
            .filter(|(_, s, live, _)| s == state && *live)
            .map(|(id, ..)| id.clone())
            .collect()
    };
    let (done, failed, waiting) = (of("done"), of("failed"), of("waiting"));
    assert!(
        !done.is_empty() && !failed.is_empty() && !waiting.is_empty(),
        "{first:?}"
    );
    let a_done = &done[0];
    let found = launcher(&pool, &registry, "done").await;
    assert!(
        found
            .groups
            .iter()
            .flat_map(|g| &g.hits)
            .any(|h| &h.row.entity_id == a_done),
        "{a_done} is found before"
    );

    let later = yard_at(&registry, DAY_ON);
    knobas_sync::expiry::at(
        at(DAY_ON),
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, later.as_ref()),
    )
    .await
    .unwrap();
    let now = transfers(&pool).await;
    let row = |id: &String| now.iter().find(|(i, ..)| i == id).unwrap().clone();
    for id in &done {
        let (_, _, live, expired) = row(id);
        assert!(!live && expired, "{id} expired");
    }
    for id in failed.iter().chain(&waiting) {
        let (_, _, live, expired) = row(id);
        assert!(live && !expired, "{id} stays");
    }
    let found = launcher(&pool, &registry, "done").await;
    assert!(
        !found
            .groups
            .iter()
            .flat_map(|g| &g.hits)
            .any(|h| &h.row.entity_id == a_done),
        "{a_done} is no longer found"
    );
}

/// Through the app, with the fixture installed (#2770, the Testing
/// Decisions of spec #2719): a done transfer the reader linked does not
/// expire, and the run that expires most of the yard's transfers is not
/// held back by the tombstone hold, which never counts expiry.
#[tokio::test]
async fn a_linked_transfer_stays_and_a_run_that_expires_most_of_the_yard_is_not_held() {
    const WEEK_ON: &str = "2026-12-09T13:00:00Z";
    let (pool, connector) = scratch("yard-expiry-linked").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    add_source(
        &pool,
        &registry,
        "yard",
        serde_json::json!({ "lanes": true, "now": NOON }),
    )
    .await;
    let mut conn = connector.connect().await.unwrap();
    // Half an hour of the yard, read every two minutes: most transfers come
    // to rest done. Fewer reads keep too few of them for that (#2802): the
    // reefer lane's that reach *Stack* while its channel is stopped wait
    // there and never rest.
    for minutes in (0..=30).step_by(2) {
        let now = format!("2026-12-01T12:{minutes:02}:00Z");
        let now = now.as_str();
        let yard = yard_at(&registry, now);
        knobas_sync::expiry::at(
            at(now),
            knobas_sync::run_from_stored_cursor(&mut conn, &pool, yard.as_ref()),
        )
        .await
        .unwrap();
    }
    let before: Vec<String> = transfers(&pool)
        .await
        .into_iter()
        .filter(|(.., live, _)| *live)
        .map(|(id, ..)| id)
        .collect();
    let done: Vec<String> = transfers(&pool)
        .await
        .into_iter()
        .filter(|(_, state, live, _)| state == "done" && *live)
        .map(|(id, ..)| id)
        .collect();
    assert!(done.len() >= 2, "{done:?}");
    knobas_app::commands::entity::create_link_inner(&pool, &done[0], &done[1], None, None)
        .await
        .expect("the reader links two done transfers");

    // A week and more on, every done and failed transfer is past its keep
    // time.
    let later = yard_at(&registry, WEEK_ON);
    knobas_sync::expiry::at(
        at(WEEK_ON),
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, later.as_ref()),
    )
    .await
    .expect("a run that expires most of the yard is not held");
    let now = transfers(&pool).await;
    let row = |id: &String| now.iter().find(|(i, ..)| i == id).unwrap().clone();
    for id in &done[..2] {
        let (_, _, live, expired) = row(id);
        assert!(live && !expired, "{id} is linked, and stays");
    }
    // More than half of the transfers live before the run, and at least
    // the hold's floor: a removal of that size by the sweep would be held.
    let expired = before.iter().filter(|id| row(id).3).count();
    assert!(
        expired * 2 > before.len() && expired >= 10,
        "most of the yard expired: {expired} of {}",
        before.len()
    );
}

/// The source's keep times (#2752): its page lists each resting state of
/// the yard's transfers with the adapter's suggestion; *do not keep* for
/// done means the next run writes no done transfer; a state that does not
/// rest is refused; and the times go with their source's items.
#[tokio::test]
async fn the_source_s_keep_times_are_listed_set_applied_and_dropped_with_it() {
    use knobas_app::sources::keeps::{set_source_keep, source_keeps};
    use knobas_source::expiry::Keep;
    let (pool, connector) = scratch("yard-keeps").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let source = add_source(
        &pool,
        &registry,
        "yard",
        serde_json::json!({ "lanes": true, "now": NOON }),
    )
    .await;

    let listed = source_keeps(&pool, &registry, "yard").await.unwrap();
    let states =
        |kinds: &[knobas_app::sources::keeps::KindKeeps]| -> Vec<(String, Keep, Option<Keep>)> {
            kinds
                .iter()
                .flat_map(|k| {
                    k.states
                        .iter()
                        .map(|s| (s.value.clone(), s.suggested, s.keep))
                })
                .collect()
        };
    assert_eq!(
        listed
            .iter()
            .map(|k| (k.kind.as_str(), k.plural.as_str()))
            .collect::<Vec<_>>(),
        [("transfer", "Transfers")]
    );
    assert_eq!(
        states(&listed),
        [
            ("done".into(), Keep::Day, None),
            ("failed".into(), Keep::Week, None),
            // A transfer the yard let go (#2778).
            ("removed".into(), Keep::Week, None),
            // A transfer the reader aborted (#2795).
            ("aborted".into(), Keep::Week, None)
        ]
    );
    assert_eq!(listed[0].states[1].tone, Some(Tone::Err));

    let set = set_source_keep(
        &pool,
        &registry,
        "yard",
        "transfer",
        "done",
        Some(Keep::DoNotKeep),
    )
    .await
    .unwrap();
    assert_eq!(
        states(&set),
        [
            ("done".into(), Keep::Day, Some(Keep::DoNotKeep)),
            ("failed".into(), Keep::Week, None),
            ("removed".into(), Keep::Week, None),
            ("aborted".into(), Keep::Week, None)
        ]
    );
    assert!(
        set_source_keep(
            &pool,
            &registry,
            "yard",
            "transfer",
            "running",
            Some(Keep::Day)
        )
        .await
        .is_err(),
        "running does not rest"
    );

    let mut conn = connector.connect().await.unwrap();
    knobas_sync::expiry::at(
        at(NOON),
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref()),
    )
    .await
    .unwrap();
    let held = transfers(&pool).await;
    assert!(held.iter().any(|(_, s, ..)| s == "failed"), "{held:?}");
    assert!(
        !held.iter().any(|(_, s, ..)| s == "done"),
        "no done transfer is written: {held:?}"
    );

    let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
        std::sync::Arc::new(knobas_secrets::MemoryStore::new());
    knobas_app::sources::crud::delete(
        &pool,
        &secrets,
        &knobas_app::sources::live::LiveSources::default(),
        "yard",
        true,
    )
    .await
    .unwrap();
    let row: Option<serde_json::Value> =
        sqlx::query_scalar("select value from knobas.setting where key = 'expiry.keep.yard'")
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert_eq!(row, None, "the keep times went with their source");
}

/// **A source's kept items keep the reader's keep times** (#3235). The reader keeps
/// the source's failed transfers for 90 days and the reefer lane's done ones for 30,
/// removes the source with its items kept and adds it again. Nine days on, its first
/// run goes by those times, and by the adapter's day for the other lanes' done ones.
/// By the adapter's times all of them would be gone, and deleted for good. The times
/// go once the source is removed with its items.
#[tokio::test]
async fn items_kept_past_their_source_keep_the_reader_s_keep_times() {
    use knobas_app::sources::keeps::{set_parent_keep, set_source_keep};
    use knobas_source::expiry::Keep;
    const NINE_DAYS_ON: &str = "2026-12-10T13:00:00Z";
    let (pool, connector) = scratch("yard-kept-items").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let config = || serde_json::json!({ "lanes": true, "now": NOON });
    let mut conn = connector.connect().await.unwrap();
    let source = add_source(&pool, &registry, "yard", config()).await;
    knobas_sync::expiry::at(
        at(NOON),
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref()),
    )
    .await
    .unwrap();
    set_parent_keep(
        &pool,
        &registry,
        "yard",
        "yard:lane-reefer",
        None,
        "transfer",
        "done",
        Some(Keep::Month),
    )
    .await
    .unwrap();
    let keep = Some(Keep::Quarter);
    set_source_keep(&pool, &registry, "yard", "transfer", "failed", keep)
        .await
        .unwrap();
    let times = async || knobas_sync::expiry::settings(&pool, "yard").await.unwrap();
    let chosen = times().await;
    assert_ne!(chosen, knobas_sync::expiry::KeepSettings::default());

    let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
        std::sync::Arc::new(knobas_secrets::MemoryStore::new());
    let live = knobas_app::sources::live::LiveSources::default();
    let remove = async |purge_items| {
        knobas_app::sources::crud::delete(&pool, &secrets, &live, "yard", purge_items)
            .await
            .unwrap();
    };
    remove(false).await;
    assert_eq!(times().await, chosen);
    let source = add_source(&pool, &registry, "yard", config()).await;
    assert_eq!(times().await, chosen);
    // Held, it would expire nothing and show nothing (#3232).
    knobas_sync::expiry::at(
        at(NINE_DAYS_ON),
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref()),
    )
    .await
    .expect("the walk finds every transfer, so it is not held");
    let held = transfers(&pool).await;
    let failed: Vec<_> = held.iter().filter(|(_, s, ..)| s == "failed").collect();
    assert!(!failed.is_empty() && failed.iter().all(|(_, _, live, _)| *live));
    let (reefer, others): (Vec<_>, Vec<_>) = held
        .into_iter()
        .filter(|(_, state, ..)| state == "done")
        .partition(|(id, ..)| id.starts_with("yard:reefer-"));
    assert!(!reefer.is_empty() && !others.is_empty());
    assert!(reefer.iter().all(|(_, _, live, _)| *live), "{reefer:?}");
    assert!(
        others.iter().all(|(_, _, live, expired)| !live && *expired),
        "{others:?}"
    );

    remove(true).await;
    assert_eq!(times().await, knobas_sync::expiry::KeepSettings::default());
}

/// A lane's keep times, set on the page (#2753): its dialog lists each
/// resting state for the lane and for each flow seen in it, with where each
/// value comes from; a value set at the lane is what its flows inherit; one
/// put back inherits again; and the next run applies a flow's own time.
#[tokio::test]
async fn a_lane_and_its_flows_keep_times_of_their_own() {
    use knobas_app::sources::keeps::{parent_keeps, set_parent_keep, set_source_keep};
    use knobas_source::expiry::Keep;
    use knobas_sync::expiry::KeepFrom;
    let (pool, connector) = scratch("yard-lane-keeps").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let source = add_source(
        &pool,
        &registry,
        "yard",
        serde_json::json!({ "lanes": true, "now": NOON }),
    )
    .await;
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::expiry::at(
        at(NOON),
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref()),
    )
    .await
    .unwrap();
    let reefer = "yard:lane-reefer";

    set_source_keep(
        &pool,
        &registry,
        "yard",
        "transfer",
        "done",
        Some(Keep::Week),
    )
    .await
    .unwrap();
    let listed = parent_keeps(&pool, &registry, "yard", reefer)
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);
    let transfers = &listed[0];
    assert_eq!(
        (transfers.kind.as_str(), transfers.group_label.as_deref()),
        ("transfer", Some("Flow"))
    );
    let scopes = |kinds: &[knobas_app::sources::keeps::ParentKindKeeps]| {
        kinds[0]
            .scopes
            .iter()
            .map(|s| {
                let done = &s.states[0];
                (s.group.clone(), done.keep, done.inherited, done.from)
            })
            .collect::<Vec<_>>()
    };
    let flows: Vec<Option<String>> = transfers.scopes.iter().map(|s| s.group.clone()).collect();
    assert_eq!(flows[0], None, "the lane itself first");
    assert!(flows.len() > 1, "flows seen in the lane: {flows:?}");
    assert!(
        scopes(&listed)
            .iter()
            .all(|(_, keep, inherited, from)| keep.is_none()
                && *inherited == Keep::Week
                && *from == KeepFrom::Source),
        "{:?}",
        scopes(&listed)
    );

    // The lane keeps done transfers a month; its flows inherit the lane's.
    let after = set_parent_keep(
        &pool,
        &registry,
        "yard",
        reefer,
        None,
        "transfer",
        "done",
        Some(Keep::Month),
    )
    .await
    .unwrap();
    let rows = scopes(&after);
    assert_eq!(
        rows[0],
        (None, Some(Keep::Month), Keep::Week, KeepFrom::Source)
    );
    assert!(
        rows[1..]
            .iter()
            .all(|r| r.2 == Keep::Month && r.3 == KeepFrom::Parent),
        "{rows:?}"
    );

    // One flow keeps them not at all; put back, it inherits again.
    let flow = flows[1].clone().unwrap();
    let after = set_parent_keep(
        &pool,
        &registry,
        "yard",
        reefer,
        Some(&flow),
        "transfer",
        "done",
        Some(Keep::DoNotKeep),
    )
    .await
    .unwrap();
    assert_eq!(
        scopes(&after)[1],
        (
            Some(flow.clone()),
            Some(Keep::DoNotKeep),
            Keep::Month,
            KeepFrom::Parent
        )
    );

    // The next run applies it: that flow's done transfers in the reefer lane
    // leave, the other lanes' stay.
    knobas_sync::expiry::at(
        at(NOON),
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref()),
    )
    .await
    .unwrap();
    let gone: Vec<(String, String, bool, bool)> = transfers_with_flow(&pool).await;
    assert!(
        gone.iter()
            .any(|(id, f, live, _)| id.starts_with("yard:reefer-") && *f == flow && !live),
        "{gone:?}"
    );
    assert!(
        gone.iter()
            .filter(|(id, f, ..)| !id.starts_with("yard:reefer-") && *f == flow)
            .all(|(_, _, live, _)| *live),
        "{gone:?}"
    );

    let back = set_parent_keep(
        &pool,
        &registry,
        "yard",
        reefer,
        Some(&flow),
        "transfer",
        "done",
        None,
    )
    .await
    .unwrap();
    assert_eq!(scopes(&back)[1].1, None);

    // A lane the source does not hold is refused.
    assert!(
        parent_keeps(&pool, &registry, "yard", "yard:lane-nowhere")
            .await
            .is_err()
    );
}

/// Each done transfer: its id, its flow, whether it is live and expired.
async fn transfers_with_flow(pool: &sqlx::PgPool) -> Vec<(String, String, bool, bool)> {
    sqlx::query_as(
        "select e.id, i.payload->>'flow', e.deleted_at is null, e.expired
           from sync.item i join knobas.entity e on e.id = i.entity_id
          where i.source_id = 'yard' and i.kind = 'transfer' and i.payload->>'state' = 'done'
          order by e.id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}
