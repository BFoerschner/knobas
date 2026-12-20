//! What a sync tells the engine beside its items crosses the boundary
//! (#2653, spec #2638's sink notes): a run handed a cursor that walked a
//! kind whole anyway says so (`sink.walked-whole`, `Sink::walked_whole`),
//! and a source that would not serve something says so in one line
//! (`sink.left-out`, `Sink::left_out`). A component built against 1.7.0 or
//! earlier imports neither and syncs as before. From 1.22.0 one that cannot go
//! on from its cursor says so too (#3145, `sink.position-refused`,
//! `Sink::position_refused`).

use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Sink, Source, SourceError, SyncItem};
use serde_json::json;

/// The source's secret, which a line the component hands must not carry
/// onto the source's row.
const SECRET: &str = "s3cret-2653";

fn instance(config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "surveys".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour surveys".to_owned(),
        base_url: "https://surveys.example".to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some(SECRET.to_owned()),
        account: None,
        config,
    }
}

/// What the adapter handed the engine's sink, in order: an item as its
/// entity, a kind walked whole as `whole <kind>`, a line left out as
/// `left out: <why>`, a cursor refused as `refused: <why>`. Walk readings are
/// not recorded.
#[derive(Default)]
struct Told(Vec<String>);

#[async_trait::async_trait]
impl Sink for Told {
    async fn item(&mut self, item: SyncItem) -> Result<(), SourceError> {
        self.0.push(item.entity.to_string());
        Ok(())
    }

    async fn walked_whole(&mut self, kind: &str) {
        self.0.push(format!("whole {kind}"));
    }

    async fn left_out(&mut self, why: &str) {
        self.0.push(format!("left out: {why}"));
    }

    async fn position_refused(&mut self, why: &str) {
        self.0.push(format!("refused: {why}"));
    }
}

async fn told(source: &dyn Source, cursor: Option<&str>) -> Vec<String> {
    let mut sink = Told::default();
    source
        .sync(cursor.map(str::to_owned), &mut sink)
        .await
        .expect("the fixture syncs");
    sink.0
}

fn current(config: serde_json::Value) -> Box<dyn Source> {
    knobas_wasm_host::load_fixture()
        .build(instance(config))
        .expect("the fixture builds")
}

/// From the cursor past the surveys, the fixture asked to walk them whole
/// hands every survey again before what lies past the cursor, and says so
/// once its walk has ended.
#[tokio::test]
async fn a_run_under_a_cursor_that_walked_a_kind_whole_says_so_after_its_walk() {
    let source = current(json!({ "walk_whole": "survey" }));
    let told = told(source.as_ref(), Some("5")).await;
    assert_eq!(
        told,
        [
            "surveys:survey-1",
            "surveys:survey-2",
            "surveys:survey-3",
            "surveys:page-handbook",
            "surveys:page-rules",
            "whole survey",
        ]
    );
}

/// Each line reaches the engine's sink in the order the component said it,
/// so the engine's last-wins rule sees the run's last line; a spelling of
/// the source's secret in one is taken out first.
#[tokio::test]
async fn what_the_source_left_out_reaches_the_sink_in_order_without_the_secret() {
    let source = current(json!({ "left_out": [
        "boards unavailable: the licence does not cover them (403)",
        format!("crane logs unavailable for token {SECRET}"),
    ] }));
    let told = told(source.as_ref(), Some("7")).await;
    assert_eq!(
        told,
        [
            "left out: boards unavailable: the licence does not cover them (403)",
            "left out: crane logs unavailable for token [redacted]",
        ]
    );
}

/// A component built against 1.7.0 or earlier has no such import: asked
/// for both, it syncs from the cursor as it always did and tells the sink
/// neither.
#[tokio::test]
async fn older_components_import_neither_and_sync_as_before() {
    let config = json!({ "walk_whole": "survey", "left_out": ["boards unavailable"] });
    for (path, past_the_cursor) in [
        (knobas_wasm_host::fixture_component_v1_0(), &[][..]),
        (knobas_wasm_host::fixture_component_v1_3(), &[][..]),
        (
            knobas_wasm_host::fixture_component_v1_7(),
            &["surveys:page-handbook", "surveys:page-rules"][..],
        ),
    ] {
        let source = knobas_wasm_host::load_fixture_at(&path)
            .build(instance(config.clone()))
            .expect("it builds");
        assert_eq!(
            told(source.as_ref(), Some("5")).await,
            past_the_cursor,
            "{}",
            path.display()
        );
    }
}

/// What a sync from cursor `5` told the sink, and the error it ended with.
async fn refused(source: &dyn Source) -> (Vec<String>, SourceError) {
    let mut sink = Told::default();
    let error = source
        .sync(Some("5".to_owned()), &mut sink)
        .await
        .expect_err("the fixture refuses its cursor");
    (sink.0, error)
}

/// A cursor the component cannot go on from reaches the engine's sink with
/// its reason, a spelling of the source's secret taken out, and the sync
/// still fails with the component's own error. A backfill walks without it.
#[tokio::test]
async fn a_cursor_refused_reaches_the_sink_without_the_secret() {
    let why = format!("journal 5 is gone for token {SECRET}");
    let source = current(json!({ "refuses_position": why }));
    let (told, error) = refused(source.as_ref()).await;
    assert_eq!(told, ["refused: journal 5 is gone for token [redacted]"]);
    assert!(
        matches!(&error, SourceError::Protocol { message, .. }
            if message == "journal 5 is gone for token [redacted]"),
        "{error:?}"
    );
    let mut anew = Told::default();
    source
        .sync_anew("5".to_owned(), &mut anew)
        .await
        .expect("a backfill is the way out");
    assert_eq!(anew.0.len(), 7, "{:?}", anew.0);
}

/// A component built against 1.21.0 has nothing to say it with: its sync
/// fails as before, and the sink hears nothing.
#[tokio::test]
async fn a_component_before_1_22_refuses_its_cursor_unsaid() {
    let source = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_21())
        .build(instance(json!({ "refuses_position": "journal 5 is gone" })))
        .expect("it builds");
    let (told, error) = refused(source.as_ref()).await;
    assert_eq!(told, [""; 0]);
    assert!(
        matches!(&error, SourceError::Protocol { message, .. } if message == "journal 5 is gone"),
        "{error:?}"
    );
}
