//! Follow-up calls (#2666, ADR-0065 *Follow-up calls*): a note a call
//! leaves is handed to the component's `follow-up` export after the call has
//! answered, in a fresh instance nobody waits on, and what it finds goes into
//! the source's kept memory. Witnessed with the fixture's `"behind"` view
//! against the kept memory's listener.

use knobas_source::Source;
use knobas_wasm_host::WasmAdapter;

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
