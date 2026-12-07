//! The docs projection crosses the boundary (#2442, ADR-0040): a component
//! built against `knobas:adapter@1.5.0` draws its pages in the docs
//! vocabulary, with no way out and under the adapter's limits, and the host
//! writes each page's search text from that drawing, never from what the
//! component sent. Install refuses a wiki claim from a component that does
//! not export the projection.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use knobas_source::SyncItem;
use knobas_source::contract::VecSink;
use knobas_source::docs::{DocBlock, EmbedContent, Inline};
use knobas_source::instance::SourceInstance;
use knobas_wasm_host::{WasmAdapter, load_fixture};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// What the fixture sends as a page's `body-text` (`docs::SENT_BODY_TEXT`
/// in the fixture).
const SENT: &str = "unindexed words the fixture sent for this page";

pub(crate) fn instance() -> SourceInstance {
    SourceInstance {
        id: "harbour".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour wiki".to_owned(),
        base_url: "https://harbour.example".to_owned(),
        auth: None,
        secret: None,
        account: None,
        config: json!({}),
    }
}

async fn synced(adapter: &WasmAdapter) -> Vec<SyncItem> {
    let source = adapter.build(instance()).expect("the fixture builds");
    let mut sink = VecSink(Vec::new());
    source
        .sync(None, &mut sink)
        .await
        .expect("the fixture syncs");
    sink.0
}

/// A page payload whose body is `body`, as the fixture emits one.
fn payload(body: &str) -> Value {
    json!({ "key": "page-x", "space": { "key": "HARB" }, "body": body })
}

fn inlines(blocks: &[DocBlock]) -> Vec<Inline> {
    let mut blocks = blocks.to_vec();
    knobas_source::docs::inlines_mut(&mut blocks)
        .into_iter()
        .map(|inline| inline.clone())
        .collect()
}

/// What knobas fills when a page is read is the host's to fill: a
/// component that fills it is cleared. A URL embed of a scheme the shell
/// does not frame is a placeholder; an `http(s)` one is kept.
#[test]
fn what_knobas_fills_is_cleared_and_only_an_http_url_is_framed() {
    let content = load_fixture()
        .project(
            "page",
            &payload(
                r#"<p><hb:page title="Rules" entity="harbour:page-rules"></hb:page>
                <hb:issue key="HARB-7" entity="jira:HARB-7" status="Done"></hb:issue>
                <hb:mention user="pilot" me="true"></hb:mention></p>
                <hb:include title="Rules" entity="harbour:page-rules"></hb:include>
                <hb:frame src="javascript:alert(1)"></hb:frame>
                <hb:frame src=" https://harbour.example/cam "></hb:frame>"#,
            ),
        )
        .expect("drawn");
    for inline in inlines(&content.blocks) {
        match inline {
            Inline::PageLink { entity_id, .. } => assert_eq!(entity_id, None),
            Inline::Issue {
                entity_id,
                title,
                status,
                ..
            } => assert_eq!((entity_id, title, status), (None, None, None)),
            Inline::Mention { me, .. } => assert!(!me),
            _ => {}
        }
    }
    assert_eq!(
        content.blocks[1],
        DocBlock::include("Rules", None, false),
        "nothing filled"
    );
    assert_eq!(
        content.blocks[2],
        DocBlock::Placeholder {
            name: "frame".into()
        }
    );
    assert_eq!(
        content.blocks[3],
        DocBlock::Embed {
            name: "frame".into(),
            content: EmbedContent::Url {
                url: "https://harbour.example/cam".into()
            }
        }
    );
}

/// The host writes a page's `body_text` with the shared function from the
/// component's drawing, whatever the component sent: the words of its
/// blocks, cells, expands and HTML text, not script, not an include's
/// target, and not one word of the sent text. Every other item keeps its
/// own.
#[tokio::test]
async fn a_pages_search_text_is_built_by_the_host_from_the_projection() {
    let adapter = load_fixture();
    let items = synced(&adapter).await;
    let handbook = items
        .iter()
        .find(|item| item.title == "Harbour handbook")
        .unwrap();
    let body = &handbook.body_text;
    for found in [
        "Pilots board at buoy 3",
        "deep water",
        "Keep clear of the breakwater.",
        "Tide tables",
        "Spring tides run at four knots.",
        "Live crane board",
        "Fenders checked",
        "Drawn by the quay projection.",
    ] {
        assert!(body.contains(found), "{found:?} in {body:?}");
    }
    for missing in ["window.cranes", "Five knots", "Overtaking", "unindexed"] {
        assert!(!body.contains(missing), "{missing:?} in {body:?}");
    }
    let content = adapter.project("page", &handbook.payload).unwrap();
    assert_eq!(
        *body,
        knobas_source::docs::search_text("Harbour handbook", "HARB", &content)
    );
    let rules = items
        .iter()
        .find(|item| item.title == "Berthing rules")
        .unwrap();
    assert!(
        rules
            .body_text
            .contains("Five knots inside the breakwater.")
    );
    assert!(items.iter().all(|item| !item.body_text.contains(SENT)));
    let survey = items.iter().find(|item| item.kind == "survey").unwrap();
    assert!(survey.body_text.contains("quaywright"), "kept as sent");
}

/// A local server that answers every request `200` and counts the
/// connections it accepted.
pub(crate) async fn counting_server() -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let accepted = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&accepted);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
                    )
                    .await;
                let _ = socket.shutdown().await;
            });
        }
    });
    (address.to_string(), accepted)
}

/// The projection has no HTTP capability: a projection that sends a request
/// to a host the adapter's manifest declares, and which the adapter's own
/// calls reach, is refused before it leaves, so it traps and draws nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_projection_reaches_no_host_even_one_its_manifest_declares() {
    let (address, accepted) = counting_server().await;
    let adapter = load_fixture().with_hosts(vec![
        knobas_wasm_host::allow::HostPattern::parse(&address).unwrap(),
    ]);
    let url = format!("http://{address}/page");
    // The adapter's own call reaches the host: the direction a refusal
    // could otherwise hide.
    let mut fetching = instance();
    fetching.config = json!({ "fetch": url });
    let reached = adapter
        .build(fetching)
        .unwrap()
        .test_connection()
        .await
        .expect("the declared host answers the adapter's own call");
    assert!(reached.detail.unwrap().contains("200"));
    assert_eq!(accepted.load(Ordering::SeqCst), 1);

    let mut asks = payload("<p>words</p>");
    asks["fetch"] = url.into();
    let projecting = adapter.clone();
    let drawn = tokio::task::spawn_blocking(move || projecting.project("page", &asks))
        .await
        .unwrap();
    assert_eq!(drawn, None, "the refused request trapped the projection");
    assert_eq!(
        accepted.load(Ordering::SeqCst),
        1,
        "nothing reached the host"
    );
}

/// A page's editor path and the search aliases are 1.8.0's (#2654): the
/// fixture declares both in every build, the template and a built source
/// carry them from a 1.8.0 build, and the host drops both from an older one,
/// which then behaves as before.
#[test]
fn the_editor_path_and_the_aliases_are_read_from_1_8_and_dropped_before() {
    use knobas_source::PayloadPath;
    let page_editor = |d: &knobas_source::SourceDescriptor| {
        d.payload_paths
            .iter()
            .find(|p| p.kind == knobas_source::docs::PAGE_KIND)
            .map(|p| p.editor_name.clone())
    };
    let current = load_fixture();
    for d in [
        current.template(),
        current.build(instance()).unwrap().descriptor(),
    ] {
        assert_eq!(page_editor(&d), Some(vec![PayloadPath::of(["editor"])]));
        assert_eq!(d.search_aliases, ["fx", "harbour"]);
    }
    for (path, version) in [
        (knobas_wasm_host::fixture_component_v1_5(), "1.5.0"),
        (knobas_wasm_host::fixture_component_v1_7(), "1.7.0"),
    ] {
        let older = knobas_wasm_host::load_fixture_at(&path);
        for d in [
            older.template(),
            older.build(instance()).unwrap().descriptor(),
        ] {
            assert_eq!(page_editor(&d), Some(Vec::new()), "{version}");
            assert!(d.search_aliases.is_empty(), "{version}");
        }
    }
}
