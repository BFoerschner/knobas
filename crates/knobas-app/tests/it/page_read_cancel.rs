//! **A read the reader left is called off** (spec #3047, #3057): through
//! Tauri's own IPC pipeline, a `page_view` sent under a name and then
//! `cancel_read` of that name. The fixture's page read asks a stand-in
//! server twice in a row (`"page_fetch"`); the stand-in holds the first
//! request. Called off, the read answers at once, its guest call ended,
//! and the guest sends no second request. Not called off, the same read
//! sends both and answers the page.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use knobas_app::sources::SourcesState;
use serde_json::json;
use tauri::Manager;
use tauri::ipc::CallbackFn;
use tauri::test::MockRuntime;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::page_writes::PAGE;

#[cfg(any(windows, target_os = "android"))]
const LOCAL_ORIGIN: &str = "http://tauri.localhost";
#[cfg(not(any(windows, target_os = "android")))]
const LOCAL_ORIGIN: &str = "tauri://localhost";

/// A stand-in server: it counts the requests it was sent, holds the first
/// until `release` is notified, and answers every later one at once.
struct StandIn {
    address: String,
    asked: Arc<AtomicUsize>,
    release: Arc<tokio::sync::Notify>,
}

impl StandIn {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let asked = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(tokio::sync::Notify::new());
        let (count, hold) = (Arc::clone(&asked), Arc::clone(&release));
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (count, hold) = (Arc::clone(&count), Arc::clone(&hold));
                tokio::spawn(async move {
                    // One request a connection is all a test needs: read its head, then answer.
                    let mut head = Vec::new();
                    let mut buf = [0u8; 1024];
                    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                        match socket.read(&mut buf).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => head.extend_from_slice(&buf[..n]),
                        }
                    }
                    if count.fetch_add(1, Ordering::SeqCst) == 0 {
                        hold.notified().await;
                    }
                    let _ = socket
                        .write_all(
                            b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
                        )
                        .await;
                });
            }
        });
        Self {
            address,
            asked,
            release,
        }
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    async fn until_asked(&self, n: usize) {
        for _ in 0..500 {
            if self.asked() >= n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the stand-in was asked {} times, not {n}", self.asked());
    }
}

/// The fixture as source `yard`, its page read asking `stand_in` first.
async fn state(label: &str, stand_in: &StandIn) -> SourcesState {
    let registry = knobas_app::sources::Registry::default();
    registry
        .add(
            knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component()).with_hosts(
                vec![knobas_wasm_host::allow::HostPattern::parse(&stand_in.address).unwrap()],
            ),
        )
        .expect("the fixture's kind is free");
    let (state, _heard) = crate::refresh::scheduled(
        label,
        registry,
        "wasm-fixture",
        &[(
            "yard",
            json!({
                "lanes": true,
                "now": "2026-12-01T12:00:00Z",
                "page_fetch": format!("http://{}", stand_in.address),
            }),
        )],
    )
    .await;
    state
}

fn app(state: SourcesState) -> tauri::WebviewWindow<MockRuntime> {
    let app = tauri::test::mock_builder()
        .invoke_handler(tauri::generate_handler![
            knobas_app::commands::sources::page_view,
            knobas_app::commands::sources::page_rail,
            knobas_app::commands::entity::cancel_read
        ])
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    app.manage(state);
    tauri::WebviewWindowBuilder::<MockRuntime, _>::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("mock webview")
}

/// `cmd` with `body` through the IPC pipeline: the answer, or the error.
fn invoke(
    webview: &tauri::WebviewWindow<MockRuntime>,
    cmd: &str,
    body: serde_json::Value,
) -> Result<serde_json::Value, serde_json::Value> {
    tauri::test::get_ipc_response(
        webview,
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
    .map(|answer| answer.deserialize::<serde_json::Value>().expect("json"))
}

/// `page_view` of the yard under the name `read`, in a thread of its own.
fn read_yard(
    webview: &tauri::WebviewWindow<MockRuntime>,
    read: &str,
) -> std::thread::JoinHandle<Result<serde_json::Value, serde_json::Value>> {
    let (webview, read) = (webview.clone(), read.to_owned());
    std::thread::spawn(move || {
        invoke(
            &webview,
            "page_view",
            json!({ "sourceId": "yard", "address": { "page": PAGE, "path": "", "state": {} }, "read": read }),
        )
    })
}

/// **A read called off ends its guest call, and the guest sends no
/// further request**: the read answers as called off while the stand-in
/// still holds its first request, and no second one reaches it.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_read_ends_its_guest_call_and_sends_no_further_request() {
    let stand_in = StandIn::start().await;
    let webview = app(state("page_read_cancel", &stand_in).await);
    let read = read_yard(&webview, "page:left");
    stand_in.until_asked(1).await;

    let called_off = invoke(&webview, "cancel_read", json!({ "read": "page:left" }));
    assert_eq!(called_off, Ok(json!(true)), "the read was running");
    let answer = tokio::task::spawn_blocking(move || read.join().expect("the read's thread"))
        .await
        .unwrap();
    let error = answer.expect_err("a read called off answers no page");
    assert_eq!(error["code"], "conflict", "{error}");

    // Released now, the guest that was asking would send its second request at once.
    stand_in.release.notify_one();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        stand_in.asked(),
        1,
        "no request after the read was called off"
    );
}

/// The same read left to run sends both requests and answers the page:
/// what the test above would see without the cancel.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_left_to_run_asks_twice_and_answers_the_page() {
    let stand_in = StandIn::start().await;
    let webview = app(state("page_read_runs", &stand_in).await);
    let read = read_yard(&webview, "page:kept");
    stand_in.until_asked(1).await;
    stand_in.release.notify_one();

    let answer = tokio::task::spawn_blocking(move || read.join().expect("the read's thread"))
        .await
        .unwrap();
    let view = answer.expect("the read answers");
    assert!(view["sections"].is_array(), "{view}");
    assert_eq!(stand_in.asked(), 2);
    assert_eq!(
        invoke(&webview, "cancel_read", json!({ "read": "page:kept" })),
        Ok(json!(false)),
        "nothing left to call off"
    );
}

/// **A rail read called off ends its guest call too** (#3066 bundle, the
/// Fable ruling for Björn on #3057): `page_rail` sent under a name, as the
/// watch's tick sends it, is called off by `cancel_read` of that name while
/// the stand-in holds its first request, answers as called off, and the
/// guest sends no second request.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_rail_read_ends_its_guest_call_and_sends_no_further_request() {
    let stand_in = StandIn::start().await;
    let webview = app(state("page_rail_cancel", &stand_in).await);
    let read = {
        let webview = webview.clone();
        std::thread::spawn(move || {
            invoke(
                &webview,
                "page_rail",
                json!({ "sourceId": "yard", "page": PAGE, "behind": true, "read": "rail:tick" }),
            )
        })
    };
    stand_in.until_asked(1).await;

    let called_off = invoke(&webview, "cancel_read", json!({ "read": "rail:tick" }));
    assert_eq!(called_off, Ok(json!(true)), "the rail read was running");
    let answer = tokio::task::spawn_blocking(move || read.join().expect("the read's thread"))
        .await
        .unwrap();
    let error = answer.expect_err("a rail read called off answers no rail");
    assert_eq!(error["code"], "conflict", "{error}");

    stand_in.release.notify_one();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        stand_in.asked(),
        1,
        "no request after the rail read was called off"
    );
}
