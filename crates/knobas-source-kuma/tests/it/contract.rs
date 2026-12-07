//! The shared battery every adapter must pass (`knobas_source::contract`), plus
//! the sync behaviours only a *changing* server can show.
//!
//! Run here against the docker-free recording so `just check` exercises it on
//! every commit; `tests/live_kuma.rs` runs against the real seeded container,
//! which is what the acceptance criteria are measured against.

use crate::support::{Fake, KEY, METRICS, adapter, adapter_with_account, dead_url};
use knobas_source::contract::{Fault, VecSink, battery};

#[tokio::test]
async fn passes_the_contract_battery() {
    let fake = Fake::start().await;
    let base_url = fake.base_url();
    battery(move |fault| match fault {
        Fault::None => adapter(base_url.clone(), KEY),
        // A live instance answering a key it does not know, which is the shape
        // a rotated API key actually arrives in.
        Fault::Unauthorized => adapter(base_url.clone(), "uk1_rotated-away"),
        Fault::Unreachable => adapter(dead_url(), KEY),
    })
    .await;
}

/// The six monitors `testenv/monitors.json` names, as the mirror holds them.
///
/// The battery checks that a full sync yields *something* well-formed; this
/// checks that it yields the estate -- one item per monitor, keyed on Kuma's
/// own id, with the fields spec #427 asks a monitor to carry.
#[tokio::test]
async fn a_full_sync_mirrors_every_monitor_with_its_state() {
    let fake = Fake::start().await;
    let source = adapter(fake.base_url(), KEY);
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.unwrap();

    let names: Vec<&str> = sink.0.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(
        names.len(),
        6,
        "the recording holds the six seeded monitors: {names:?}"
    );
    for expected in [
        "notebook",
        "teamcity",
        "jira",
        "confluence",
        "gitea",
        "canary",
    ] {
        assert!(
            names.contains(&expected),
            "{expected:?} is missing: {names:?}"
        );
    }

    let canary = sink
        .0
        .iter()
        .find(|i| i.title == "canary")
        .expect("the canary is in the recording");
    assert_eq!(canary.entity.to_string(), "kuma:8");
    assert_eq!(canary.kind, "monitor");
    assert_eq!(canary.payload["state"], "up");
    assert_eq!(canary.payload["type"], "http");
    assert_eq!(canary.payload["url"], "http://host.docker.internal:8299/");
    assert!(canary.payload["response_time_ms"].is_number());
    assert!(canary.payload["uptime"]["1d"].is_number());
    assert!(canary.web_url.as_deref().unwrap().ends_with("/dashboard/8"));

    // A ping monitor: addressed by hostname, with no URL at all. The two are
    // one kind and the payload has both keys either way.
    let ping = sink
        .0
        .iter()
        .find(|i| i.title == "notebook")
        .expect("the notebook is pinged");
    assert_eq!(ping.payload["type"], "ping");
    assert_eq!(ping.payload["url"], serde_json::Value::Null);
    assert_eq!(ping.payload["hostname"], "0.250.250.254");

    // A monitor whose last check did not answer: `-1` is a sentinel and the
    // mirror carries it as no response time, never as minus one millisecond.
    let down = sink
        .0
        .iter()
        .find(|i| i.title == "jira")
        .expect("Jira was stopped when this was recorded");
    assert_eq!(down.payload["state"], "down");
    assert_eq!(down.payload["response_time_ms"], serde_json::Value::Null);
}

/// **The deleted monitor, at the seam a scheduled poll actually uses.**
///
/// Spec #427's story 54 -- *a monitor deleted in Kuma disappears from the
/// mirror on the next run, so the roster never shows ghosts* -- cannot rest on
/// the engine's sweep, which only fires on a cursor-less run. So the adapter
/// reports the deletion itself, and this is where that is pinned: a second run
/// over a corpus one monitor shorter emits a tombstone carrying the name the
/// first run recorded.
///
/// `just kuma-live` witnesses the same thing against the real Kuma, with a
/// monitor really deleted through the seed's helper.
#[tokio::test]
async fn a_monitor_that_stops_being_published_is_tombstoned() {
    let fake = Fake::start().await;
    let source = adapter(fake.base_url(), KEY);

    let mut first = VecSink(Vec::new());
    let cursor = source.sync(None, &mut first).await.unwrap();
    assert!(first.0.iter().any(|i| i.title == "canary"));

    // The same document with every one of the canary's series gone -- which is
    // exactly what Kuma answers once a monitor is deleted, and (measured) also
    // what it answers while one is paused.
    let without: String = METRICS
        .lines()
        .filter(|line| !line.contains("monitor_id=\"8\""))
        .collect::<Vec<_>>()
        .join("\n");
    let shorter = Fake::serving(&without).await;
    let source = adapter(shorter.base_url(), KEY);

    let mut second = VecSink(Vec::new());
    source.sync(Some(cursor), &mut second).await.unwrap();

    let tombstones: Vec<_> = second.0.iter().filter(|i| i.deleted).collect();
    assert_eq!(tombstones.len(), 1, "{:?}", second.0.len());
    assert_eq!(tombstones[0].entity.to_string(), "kuma:8");
    assert_eq!(
        tombstones[0].title, "canary",
        "a tombstone renders with the name the last run recorded"
    );
    // And the five that are left are re-emitted: every run that emits at all
    // emits the whole roster.
    assert_eq!(second.0.iter().filter(|i| !i.deleted).count(), 5);
}

/// A change of any kind re-emits the whole roster, and the cursor moves with
/// it. The battery pins the *idle* direction; this pins the other one, which is
/// the direction a stuck cursor would break -- a mirror that goes on showing
/// `up` for a monitor that went down.
#[tokio::test]
async fn a_state_change_re_emits_the_roster_and_moves_the_cursor() {
    let fake = Fake::start().await;
    let source = adapter(fake.base_url(), KEY);
    let mut first = VecSink(Vec::new());
    let cursor = source.sync(None, &mut first).await.unwrap();

    let flipped = METRICS.replace(
        "monitor_status{monitor_id=\"8\",monitor_name=\"canary\",monitor_type=\"http\",\
         monitor_url=\"http://host.docker.internal:8299/\",monitor_hostname=\"null\",\
         monitor_port=\"null\"} 1",
        "monitor_status{monitor_id=\"8\",monitor_name=\"canary\",monitor_type=\"http\",\
         monitor_url=\"http://host.docker.internal:8299/\",monitor_hostname=\"null\",\
         monitor_port=\"null\"} 0",
    );
    assert_ne!(flipped, METRICS, "the recording's canary line moved");

    let changed = Fake::serving(&flipped).await;
    let source = adapter(changed.base_url(), KEY);
    let mut second = VecSink(Vec::new());
    let moved = source
        .sync(Some(cursor.clone()), &mut second)
        .await
        .unwrap();

    assert_ne!(moved, cursor, "a change must move the cursor");
    assert_eq!(second.0.len(), 6, "every run that emits at all is full");
    let canary = second.0.iter().find(|i| i.title == "canary").unwrap();
    assert_eq!(canary.payload["state"], "down");
}

/// The credential-health path, end to end at this seam: a key Kuma refuses is
/// `Unauthorized` **carrying the 401**, from both `test_connection` and
/// mid-sync -- which is where a rotated key actually surfaces, since the
/// connection was tested once when the source was added.
#[tokio::test]
async fn a_refused_key_is_unauthorized_and_says_which_status() {
    let fake = Fake::start().await;
    let source = adapter(fake.base_url(), "uk1_rotated-away");

    let tested = source.test_connection().await;
    assert!(
        matches!(
            tested,
            Err(knobas_source::SourceError::Unauthorized { status: Some(401) })
        ),
        "{tested:?}"
    );
    let synced = source.sync(None, &mut VecSink(Vec::new())).await;
    assert!(
        matches!(
            synced,
            Err(knobas_source::SourceError::Unauthorized { status: Some(401) })
        ),
        "{synced:?}"
    );
}

/// The role data check (#1199) on the recording: monitoring, the role the
/// adapter claims, is filled by the monitors a full sync emits.
/// `tests/live_kuma.rs` holds it to the real server.
#[tokio::test]
async fn fills_every_role_it_claims() {
    let fake = Fake::start().await;
    knobas_source::contract::fills_its_roles(&*adapter(fake.base_url(), KEY)).await;
}

/// Issue #452's first criterion at the adapter's own seam: **the same key, the
/// same server, two instances.** Only the one with an account advertises the
/// write ops, and the source that does not is not merely quiet about them --
/// it refuses them (above).
///
/// The battery runs against *both*, because clause 5 is what holds the two
/// signals together: a descriptor listing ops without `Capability::Write`, or
/// declaring an identifier the SPI does not know, fails it. A declared op is
/// skipped rather than performed, so no socket.io session is opened here.
#[tokio::test]
async fn an_account_is_what_turns_the_write_ops_on() {
    let fake = Fake::start().await;

    let read_only = adapter(fake.base_url(), KEY).descriptor();
    assert!(read_only.write_ops.is_empty(), "{:?}", read_only.write_ops);
    assert!(
        !read_only
            .capabilities
            .contains(&knobas_source::Capability::Write),
        "{:?}",
        read_only.capabilities
    );

    let writable = adapter_with_account(fake.base_url(), KEY).descriptor();
    assert_eq!(
        writable.write_ops,
        ["pause_monitor", "resume_monitor", "create_monitor"]
    );
    assert!(
        writable
            .capabilities
            .contains(&knobas_source::Capability::Write)
    );

    // The battery again, this time over the instance that declares writes:
    // clause 5 is what holds the two signals together, and `passes_the_contract_battery`
    // above only ever exercised the read-only shape.
    let base_url = fake.base_url();
    battery(move |fault| match fault {
        Fault::None => adapter_with_account(base_url.clone(), KEY),
        Fault::Unauthorized => adapter_with_account(base_url.clone(), "uk1_rotated-away"),
        Fault::Unreachable => adapter_with_account(dead_url(), KEY),
    })
    .await;
}
