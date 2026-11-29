//! Follow-up calls (#2666, ADR-0065 *Follow-up calls*): a note a call
//! leaves is handed to the component's `follow-up` export after the call has
//! answered, in a fresh instance nobody waits on, and what it finds goes into
//! the source's kept memory. Witnessed with the fixture's `"behind"` view
//! against the kept memory's listener.

use std::time::{Duration, Instant};

use knobas_source::Source;
use knobas_wasm_host::WasmAdapter;
use knobas_wasm_host::allow::HostPattern;
use knobas_wasm_host::limits::Limits;

use crate::limits::logged;
use crate::memory::{Listener, adapter, build, instance_as};

const SECRET: &str = "tok-2666-quay-7c2d";

/// The source `id` of `adapter` on `listener`, its survey views leaving
/// `notes`.
fn behind(
    adapter: &WasmAdapter,
    id: &str,
    listener: &Listener,
    notes: &[&str],
    secret: &str,
) -> Box<dyn Source> {
    build(
        adapter,
        instance_as(
            id,
            &listener.url,
            serde_json::json!({ "behind": true, "notes": notes, "kept_script": true }),
            secret,
        ),
    )
}

/// The text block of a survey's view: its body.
async fn body(source: &dyn Source, id: &str, key: &str) -> String {
    let view = source
        .view(&format!("{id}:{key}"), None)
        .await
        .expect("the view answers")
        .expect("a survey has a view");
    let view = serde_json::to_value(view).unwrap();
    view["sections"][0]["blocks"][1]["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The host's log lines for the source `id`.
fn lines(id: &str) -> Vec<String> {
    logged()
        .lock()
        .unwrap()
        .iter()
        .filter(|(source, _)| source == id)
        .map(|(_, message)| message.clone())
        .collect()
}

/// A press on the next survey shows at once: the view of the first leaves a
/// note, the follow-up reads the second into the kept memory after the view
/// has answered, and the view of the second, through another build of the
/// source, is answered without a request.
#[tokio::test]
async fn a_view_s_follow_up_reads_the_next_survey_and_its_view_needs_no_request() {
    const ID: &str = "behind-read";
    let listener = Listener::start().await;
    let adapter = adapter();
    assert!(adapter.follows_up());
    let notes = ["get:surveys/survey-2"];
    let source = behind(&adapter, ID, &listener, &notes, SECRET);

    assert_eq!(
        body(&*source, ID, "survey-1").await,
        "read /surveys/survey-1"
    );
    adapter.follow_ups_settled(ID).await;
    assert_eq!(
        listener.asked(),
        ["/surveys/survey-1", "/surveys/survey-2"],
        "the follow-up read the second"
    );

    let again = behind(&adapter, ID, &listener, &notes, SECRET);
    assert_eq!(
        body(&*again, ID, "survey-2").await,
        "read /surveys/survey-2"
    );
    adapter.follow_ups_settled(ID).await;
    assert_eq!(listener.asked().len(), 2, "{:?}", listener.asked());
}

/// A follow-up is held to the adapter's deadline, as every call is: one
/// that runs past it is stopped, and the source's log says so. The fixture
/// spins rather than waits on a request, so the stop is the component's own
/// running time whichever waits the deadline counts (#2655).
#[tokio::test]
async fn a_follow_up_runs_under_the_adapter_s_deadline() {
    // The subscriber is set before anything is logged.
    logged();
    const ID: &str = "behind-deadline";
    let listener = Listener::start().await;
    let adapter = adapter().with_limits(Limits {
        deadline: Duration::from_secs(1),
        ..Limits::default()
    });
    let source = behind(&adapter, ID, &listener, &["spin"], SECRET);
    let started = Instant::now();
    body(&*source, ID, "survey-1").await;
    adapter.follow_ups_settled(ID).await;
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "stopped at its deadline, not later: {:?}",
        started.elapsed()
    );
    assert!(
        lines(ID)
            .iter()
            .any(|line| line.contains("follow-up failed")
                && line.contains("was stopped at its deadline of 1 s")),
        "{:?}",
        lines(ID)
    );
}

/// A follow-up is held to the adapter's memory cap, as every call is: one
/// that allocates past it is stopped, and the source's log names the cap.
#[tokio::test]
async fn a_follow_up_runs_under_the_adapter_s_memory_cap() {
    // The subscriber is set before anything is logged.
    logged();
    const ID: &str = "behind-hog";
    let listener = Listener::start().await;
    let adapter = adapter().with_limits(Limits {
        memory_mib: 16,
        ..Limits::default()
    });
    let source = behind(&adapter, ID, &listener, &["hog"], SECRET);
    body(&*source, ID, "survey-1").await;
    adapter.follow_ups_settled(ID).await;
    assert!(
        lines(ID)
            .iter()
            .any(|line| line.contains("follow-up failed")
                && line.contains("was stopped at its memory cap of 16 MiB")),
        "{:?}",
        lines(ID)
    );
}

/// A follow-up's own notes are made up to three deep; the fourth is dropped
/// and the log says why. One call leads to at most 16 follow-ups: a
/// follow-up that leaves 40 notes gets 15 of them made.
#[tokio::test]
async fn a_follow_up_s_notes_are_held_to_a_cap_on_depth_and_count() {
    // The subscriber is set before anything is logged.
    logged();
    const DEEP: &str = "behind-deep";
    let listener = Listener::start().await;
    let adapter = adapter();
    let source = behind(&adapter, DEEP, &listener, &["chain:0"], SECRET);
    body(&*source, DEEP, "survey-1").await;
    adapter.follow_ups_settled(DEEP).await;
    assert_eq!(
        listener.asked(),
        ["/surveys/survey-1", "/chain/0", "/chain/1", "/chain/2"]
    );
    assert!(
        lines(DEEP)
            .iter()
            .any(|line| line
                .contains("1 note(s) the host dropped: follow-ups go at most three deep")),
        "{:?}",
        lines(DEEP)
    );

    const WIDE: &str = "behind-wide";
    let listener = Listener::start().await;
    let source = behind(&adapter, WIDE, &listener, &["fan:40"], SECRET);
    body(&*source, WIDE, "survey-1").await;
    adapter.follow_ups_settled(WIDE).await;
    let fanned = listener
        .asked()
        .iter()
        .filter(|path| path.starts_with("/fan/"))
        .count();
    assert_eq!(fanned, 15, "{:?}", listener.asked());
    assert!(
        lines(WIDE).iter().any(|line| line
            .contains("25 note(s) the host dropped: one call leads to at most 16 follow-ups")),
        "{:?}",
        lines(WIDE)
    );
}

/// A follow-up that fails is logged for the source; the read that left it
/// answered, and the call's other note still runs.
#[tokio::test]
async fn a_failed_follow_up_is_logged_and_fails_no_read() {
    // The subscriber is set before anything is logged.
    logged();
    const ID: &str = "behind-fail";
    let listener = Listener::start().await;
    let adapter = adapter();
    let source = behind(
        &adapter,
        ID,
        &listener,
        &["fail", "get:surveys/survey-3"],
        SECRET,
    );
    assert_eq!(
        body(&*source, ID, "survey-1").await,
        "read /surveys/survey-1"
    );
    adapter.follow_ups_settled(ID).await;
    assert!(
        lines(ID).iter().any(|line| line.contains(
            "the external adapter's follow-up failed: protocol: the fixture was told to fail its \
             follow-up \"fail\""
        )),
        "{:?}",
        lines(ID)
    );
    assert!(listener.asked().contains(&"/surveys/survey-3".to_owned()));
}

/// The source rebuilt with another credential drops what its old build
/// still had pending: a chain of follow-ups stops where it stood.
#[tokio::test]
async fn pending_follow_ups_are_dropped_when_the_source_is_rebuilt() {
    const ID: &str = "behind-rebuilt";
    let listener = Listener::start().await;
    let adapter = adapter();
    let source = behind(&adapter, ID, &listener, &["chain:0"], SECRET);
    body(&*source, ID, "survey-1").await;
    let started = Instant::now();
    while listener.times("/chain/0") == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "no follow-up ran"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let _rebuilt = behind(&adapter, ID, &listener, &["chain:0"], "tok-other");
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!(
        listener.asked(),
        ["/surveys/survey-1", "/chain/0"],
        "the chain went no further"
    );
}

/// A follow-up already running when the source is rebuilt is aborted, not
/// left to finish: one held on a request then would find its store retired,
/// fail its `set`, and log that it failed.
#[tokio::test]
async fn a_running_follow_up_is_aborted_when_the_source_is_rebuilt() {
    // The subscriber is set before anything is logged.
    logged();
    const ID: &str = "behind-aborted";
    let listener = Listener::start().await;
    let adapter = adapter();
    let source = behind(&adapter, ID, &listener, &["get:hold/600"], SECRET);
    body(&*source, ID, "survey-1").await;
    let started = Instant::now();
    while listener.times("/hold/600") == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "no follow-up ran"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let _rebuilt = behind(&adapter, ID, &listener, &[], "tok-other");
    // Past the hold, when an unaborted follow-up would have answered.
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(
        !lines(ID)
            .iter()
            .any(|line| line.contains("follow-up failed")),
        "{:?}",
        lines(ID)
    );
}

/// A component built against 1.7.0 has no `follow-up` export and leaves no
/// note: its view answers as it always did and nothing runs after it.
#[tokio::test]
async fn a_component_built_on_1_7_0_leaves_no_notes() {
    const ID: &str = "behind-1-7";
    let listener = Listener::start().await;
    let adapter = WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_7())
        .expect("the 1.7.0 fixture loads")
        .with_hosts(vec![HostPattern::parse("{base_url}").unwrap()]);
    assert!(!adapter.follows_up());
    let source = behind(&adapter, ID, &listener, &["get:surveys/survey-2"], SECRET);
    let answered = body(&*source, ID, "survey-1").await;
    assert!(answered.starts_with("quaywright inspection"), "{answered}");
    adapter.follow_ups_settled(ID).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(listener.asked(), Vec::<String>::new());
}
