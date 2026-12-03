//! A ticket's reads asked ahead of a press go in the background lane (ADR-0054): `reachable_transitions` and
//! `ticket_fields` with `behind: true` are the board's reads while the pointer rests on a card, and stand aside for a
//! person's own reads of the same server; without it they are a person's. Through Tauri's own IPC pipeline, over a
//! source that records the lane each read was sent on (`knobas_http::current_lane`), and that answers fields and a
//! field's choices (`field_options`, a person's read as they type), so the
//! command's answer is the adapter's (the final suite's mutants: the `behind` branches and the fields' answer each
//! survived the lib's tests).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use knobas_app::sources::{Registry, SourcesState};
use knobas_secrets::MemoryStore;
use knobas_source::instance::SourceInstance;
use knobas_source::{Source, SourceDescriptor, SourceError};
use knobas_sync::scheduler::{
    AdapterRegistry, RunConnections, Scheduler, SchedulerDeps, SyncEvents,
};
use serde_json::json;
use tauri::Manager;
use tauri::ipc::CallbackFn;
use tauri::test::MockRuntime;

#[cfg(any(windows, target_os = "android"))]
const LOCAL_ORIGIN: &str = "http://tauri.localhost";
#[cfg(not(any(windows, target_os = "android")))]
const LOCAL_ORIGIN: &str = "tauri://localhost";

const SRC: &str = "lanes";

/// The lane of every read, in order, by what was read.
type Lanes = Arc<Mutex<Vec<(&'static str, knobas_http::Lane)>>>;

struct Recording(Lanes);

impl AdapterRegistry for Recording {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        Registry::for_process().descriptors()
    }
    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        Ok(Box::new(Fake {
            instance,
            lanes: self.0.clone(),
        }))
    }
}

struct Fake {
    instance: SourceInstance,
    lanes: Lanes,
}

#[async_trait]
impl Source for Fake {
    fn descriptor(&self) -> SourceDescriptor {
        let mut d = Registry::for_process()
            .descriptors()
            .into_iter()
            .find(|d| d.adapter_kind == "mock")
            .expect("the mock is compiled in");
        d.id = self.instance.id.clone();
        // Every kind read one item at a time, so a watch's catch-up asks for
        // an item the mirror has never held (#2746).
        if !d.capabilities.contains(&knobas_source::Capability::Refresh) {
            d.capabilities.push(knobas_source::Capability::Refresh);
        }
        for kind in &mut d.entity_kinds {
            kind.refreshes = true;
        }
        d
    }
    async fn refresh(&self, _entity: &str) -> Result<knobas_source::RefreshAnswer, SourceError> {
        self.lanes
            .lock()
            .unwrap()
            .push(("refresh", knobas_http::current_lane()));
        Ok(knobas_source::RefreshAnswer::Gone)
    }
    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        Ok(knobas_source::ConnectionInfo::default())
    }
    async fn sync(
        &self,
        cursor: Option<knobas_source::Cursor>,
        _sink: &mut (dyn knobas_source::Sink + Send),
    ) -> Result<knobas_source::Cursor, SourceError> {
        Ok(cursor.unwrap_or_default())
    }
    async fn write(
        &self,
        _op: knobas_source::WriteOp,
    ) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Ok(None)
    }
    async fn page_view(
        &self,
        address: &knobas_source::page::PageAddress,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        self.lanes
            .lock()
            .unwrap()
            .push(("page", knobas_http::current_lane()));
        Ok(Some(knobas_source::view::SourceView::new(vec![
            knobas_source::view::ViewSection {
                id: "page".to_owned(),
                title: address.path.clone(),
                count: None,
                deferred: false,
                blocks: Vec::new(),
            },
        ])))
    }
    async fn page_rail(
        &self,
        _page: &str,
    ) -> Result<Option<knobas_source::page::PageRail>, SourceError> {
        self.lanes
            .lock()
            .unwrap()
            .push(("rail", knobas_http::current_lane()));
        Ok(Some(knobas_source::page::PageRail::default()))
    }
    async fn page_rows(
        &self,
        address: &knobas_source::page::PageAddress,
        table: &str,
        keys: &[String],
    ) -> Result<Option<Vec<knobas_source::table::TableRow>>, SourceError> {
        self.lanes
            .lock()
            .unwrap()
            .push(("rows", knobas_http::current_lane()));
        // The keys it knows, each a row that says the path and the table it was asked on; `gone` it no longer knows.
        Ok(Some(
            keys.iter()
                .filter(|key| *key != "gone")
                .map(|key| knobas_source::table::TableRow {
                    key: key.clone(),
                    cells: vec![Some(knobas_source::view::ViewValue::Text {
                        text: format!("{} {table}", address.path),
                    })],
                    path: None,
                    entity: None,
                    actions: Vec::new(),
                })
                .collect(),
        ))
    }
    async fn reachable_transitions(&self, _entity: &str) -> Result<Vec<String>, SourceError> {
        self.lanes
            .lock()
            .unwrap()
            .push(("transitions", knobas_http::current_lane()));
        Ok(vec!["In Progress".to_owned()])
    }
    async fn ticket_fields(
        &self,
        _entity: &str,
    ) -> Result<Option<knobas_source::ticket::TicketFields>, SourceError> {
        self.lanes
            .lock()
            .unwrap()
            .push(("fields", knobas_http::current_lane()));
        Ok(Some(
            serde_json::from_value(json!({ "fields": [
                { "id": "title", "label": "Title", "kind": { "type": "text" }, "value": "Fender panels cracked" }
            ] }))
            .expect("one text field"),
        ))
    }
    async fn field_options(
        &self,
        _entity: &str,
        field: &str,
        typed: &str,
    ) -> Result<Option<knobas_source::ticket::FieldOptions>, SourceError> {
        self.lanes
            .lock()
            .unwrap()
            .push(("options", knobas_http::current_lane()));
        Ok(Some(
            serde_json::from_value(json!({
                "options": [{ "value": format!("{field}:{typed}"), "label": "Ines Harbourmaster" }],
                "complete": true
            }))
            .expect("one option"),
        ))
    }
}

// What a person typing into a field's picker is offered: the adapter's own list.
struct Connections(knobas_db::embedded::Connector);

#[async_trait]
impl RunConnections for Connections {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

struct Quiet;

impl SyncEvents for Quiet {
    fn sync_state(&self, _status: knobas_sync::SourceSyncStatus) {}
    fn source_health(&self, _health: knobas_sync::CredentialHealth) {}
    fn activity_new(&self, _row: knobas_core::activity::ActivityRow) {}
}

async fn state(lanes: &Lanes) -> SourcesState {
    let connector = knobas_db::test_util::scratch_database("behind_reads_ipc").await;
    let pool = connector
        .pool(4)
        .await
        .expect("a pool onto the scratch database");
    knobas_sync::config::insert(
        &pool,
        &knobas_sync::config::InsertConfig {
            id: SRC.to_owned(),
            adapter_kind: "mock".to_owned(),
            display_name: "Lanes".to_owned(),
            base_url: String::new(),
            auth_kind: knobas_sync::config::AuthKind::None,
            config: json!({}),
            sync_interval_secs: 86_400,
            enabled: true,
            sync_by_hand: false,
        },
    )
    .await
    .expect("the source row is written");
    let registry: Arc<dyn AdapterRegistry> = Arc::new(Recording(lanes.clone()));
    let secrets: Arc<dyn knobas_secrets::SecretStore> = Arc::new(MemoryStore::new());
    let scheduler = Scheduler::start(SchedulerDeps {
        pool: pool.clone(),
        connections: Arc::new(Connections(connector)),
        registry: registry.clone(),
        secrets: secrets.clone(),
        events: Arc::new(Quiet),
        timing: knobas_sync::scheduler::SchedulerTiming::default(),
        quit: knobas_sync::scheduler::Quit::default(),
    })
    .await
    .expect("a scheduler over the scratch database");
    SourcesState {
        live: Default::default(),
        pool,
        scheduler,
        secrets,
        registry,
    }
}

/// Each `(command, body)` invoked in order on a mock app managing `state`; their answers.
fn invoke(
    state: SourcesState,
    calls: Vec<(&'static str, serde_json::Value)>,
) -> Vec<serde_json::Value> {
    let app = tauri::test::mock_builder()
        .invoke_handler(tauri::generate_handler![
            knobas_app::commands::entity::reachable_transitions,
            knobas_app::commands::entity::ticket_fields,
            knobas_app::commands::entity::field_options,
            knobas_app::commands::sources::page_view,
            knobas_app::commands::sources::page_rail,
            knobas_app::commands::sources::page_rows,
            knobas_app::commands::sources::page_catch_up
        ])
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    app.manage(state);
    let webview = tauri::WebviewWindowBuilder::<MockRuntime, _>::new(
        &app,
        "main",
        tauri::WebviewUrl::default(),
    )
    .build()
    .expect("mock webview");
    calls
        .into_iter()
        .map(|(cmd, body)| {
            tauri::test::get_ipc_response(
                &webview,
                tauri::webview::InvokeRequest {
                    cmd: cmd.to_owned(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: LOCAL_ORIGIN.parse().expect("url"),
                    body: body.into(),
                    headers: HashMap::new().into_iter().collect(),
                    invoke_key: tauri::test::INVOKE_KEY.to_string(),
                },
            )
            .unwrap_or_else(|error| panic!("{cmd}: {error:?}"))
            .deserialize::<serde_json::Value>()
            .expect("json")
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_ahead_of_a_press_goes_behind_and_a_persons_goes_first() {
    let lanes: Lanes = Arc::default();
    let state = state(&lanes).await;
    let entity = format!("{SRC}:BERTH-1");
    let answers = tokio::task::spawn_blocking(move || {
        invoke(
            state,
            vec![
                (
                    "reachable_transitions",
                    json!({ "entityId": entity, "behind": true }),
                ),
                ("reachable_transitions", json!({ "entityId": entity })),
                (
                    "ticket_fields",
                    json!({ "entityId": entity, "behind": true }),
                ),
                (
                    "ticket_fields",
                    json!({ "entityId": entity, "behind": false }),
                ),
                (
                    "field_options",
                    json!({ "entityId": entity, "field": "assignee", "typed": "ines" }),
                ),
            ],
        )
    })
    .await
    .unwrap();
    assert_eq!(answers[0], json!(["In Progress"]));
    assert_eq!(answers[1], json!(["In Progress"]));
    assert_eq!(answers[2]["fields"][0]["id"], "title", "{}", answers[2]);
    assert_eq!(answers[3]["fields"][0]["value"], "Fender panels cracked");
    assert_eq!(
        answers[4],
        json!({ "options": [{ "value": "assignee:ines", "label": "Ines Harbourmaster" }], "complete": true }),
        "the picker's choices are the adapter's, for the field and the words typed"
    );
    use knobas_http::Lane::{Background, Interactive};
    assert_eq!(
        *lanes.lock().unwrap(),
        [
            ("transitions", Background),
            ("transitions", Interactive),
            ("fields", Background),
            ("fields", Interactive),
            ("options", Interactive),
        ]
    );
}

/// The watch's tick of an adapter page goes in the background lane (#2744,
/// ADR-0067): `page_view` with `behind: true` stands aside for a person's
/// reads of the same server; the first read of an address and a pressed
/// read, without it or with `false`, are a person's. Red before: the
/// command took no `behind` and every read was a person's.
#[tokio::test(flavor = "multi_thread")]
async fn a_watch_s_tick_of_a_page_goes_behind_and_a_persons_read_goes_first() {
    let lanes: Lanes = Arc::default();
    let state = state(&lanes).await;
    let address = json!({ "page": "mock:desk", "path": "yard" });
    let answers = tokio::task::spawn_blocking(move || {
        invoke(
            state,
            vec![
                ("page_view", json!({ "sourceId": SRC, "address": address })),
                (
                    "page_view",
                    json!({ "sourceId": SRC, "address": address, "behind": true }),
                ),
                (
                    "page_view",
                    json!({ "sourceId": SRC, "address": address, "behind": false }),
                ),
            ],
        )
    })
    .await
    .unwrap();
    for answer in &answers {
        assert_eq!(answer["sections"][0]["title"], "yard", "{answer}");
    }
    use knobas_http::Lane::{Background, Interactive};
    assert_eq!(
        *lanes.lock().unwrap(),
        [
            ("page", Interactive),
            ("page", Background),
            ("page", Interactive)
        ]
    );
}

/// The rail's open sources join the watch's tick (#2742, #2744): `page_rail`
/// with `behind: true` goes in the background lane, as the page's tick does;
/// without it, the rail's own read and a press, it is a person's. Red before:
/// the command took no `behind` and every rail read was a person's.
#[tokio::test(flavor = "multi_thread")]
async fn a_watch_s_tick_of_a_rail_goes_behind_and_a_persons_read_goes_first() {
    let lanes: Lanes = Arc::default();
    let state = state(&lanes).await;
    tokio::task::spawn_blocking(move || {
        invoke(
            state,
            vec![
                ("page_rail", json!({ "sourceId": SRC, "page": "mock:desk" })),
                (
                    "page_rail",
                    json!({ "sourceId": SRC, "page": "mock:desk", "behind": true }),
                ),
            ],
        )
    })
    .await
    .unwrap();
    use knobas_http::Lane::{Background, Interactive};
    assert_eq!(
        *lanes.lock().unwrap(),
        [("rail", Interactive), ("rail", Background)]
    );
}

/// The rows a watch's read left out, read by their keys (#2766, ADR-0067),
/// go in the background lane whoever's read they follow, and answer the
/// adapter's rows: the keys it knows, each as the table it names (#2773)
/// draws it. Red before: no command.
#[tokio::test(flavor = "multi_thread")]
async fn the_rows_a_read_left_out_are_read_behind_by_their_keys() {
    let lanes: Lanes = Arc::default();
    let state = state(&lanes).await;
    let answers = tokio::task::spawn_blocking(move || {
        invoke(
            state,
            vec![(
                "page_rows",
                json!({ "sourceId": SRC,
                        "address": { "page": "mock:desk", "path": "yard", "state": { "state": ["running"] } },
                        "table": "berths", "keys": ["BERTH-1", "gone", "BERTH-2"] }),
            )],
        )
    })
    .await
    .unwrap();
    assert_eq!(
        answers[0],
        json!([
            { "key": "BERTH-1", "cells": [{ "type": "text", "text": "yard berths" }], "path": null },
            { "key": "BERTH-2", "cells": [{ "type": "text", "text": "yard berths" }], "path": null },
        ])
    );
    use knobas_http::Lane::Background;
    assert_eq!(*lanes.lock().unwrap(), [("rows", Background)]);
}

/// A read by key hands the source at most `PAGE_ROWS_KEYS_MAX` keys, the
/// first asked (#2766), as a read past the mirror is held to its most: a
/// caller that sends more does not send the source thousands. Red before: all
/// 250 reached the source.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_by_key_hands_the_source_at_most_its_most_keys() {
    let lanes: Lanes = Arc::default();
    let state = state(&lanes).await;
    let most = knobas_app::sources::crud::PAGE_ROWS_KEYS_MAX;
    let keys: Vec<String> = (0..most + 50).map(|n| format!("K-{n}")).collect();
    let sent = keys.clone();
    let answers = tokio::task::spawn_blocking(move || {
        invoke(
            state,
            vec![(
                "page_rows",
                json!({ "sourceId": SRC, "address": { "page": "mock:desk", "path": "", "state": {} }, "table": "", "keys": sent }),
            )],
        )
    })
    .await
    .unwrap();
    let answered: Vec<&str> = answers[0]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| row["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        answered,
        keys[..most].iter().map(String::as_str).collect::<Vec<_>>()
    );
}

/// A watch's catch-up (#2746, ADR-0067) refreshes in the background lane,
/// whoever's read it follows: it is never a person's. Red before: no
/// command; with the lane left out, the refresh went as a person's.
#[tokio::test(flavor = "multi_thread")]
async fn a_watch_s_catch_up_refreshes_behind() {
    let lanes: Lanes = Arc::default();
    let state = state(&lanes).await;
    let answers = tokio::task::spawn_blocking(move || {
        invoke(
            state,
            vec![(
                "page_catch_up",
                json!({ "sourceId": SRC, "page": "mock:desk",
                        "rows": [{ "entity": format!("{SRC}:BERTH-9"), "state": "running" }] }),
            )],
        )
    })
    .await
    .unwrap();
    assert_eq!(
        answers[0],
        json!({ "asked": [format!("{SRC}:BERTH-9")], "run_in_flight": false })
    );
    assert_eq!(
        *lanes.lock().unwrap(),
        [("refresh", knobas_http::Lane::Background)]
    );
}
