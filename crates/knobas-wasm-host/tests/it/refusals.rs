//! Refused writes cross the boundary (#2652, ADR-0065 *How a pure answer
//! crosses*): a component built against `knobas:adapter@1.8.0` answers
//! `refusals.refused-writes` with the writes its login cannot make, each with
//! its reason, and says what the answer stands at. It may send requests of
//! any method while it finds out. A component built against 1.7.0 or earlier
//! has no such export, loads, and refuses nothing, as before.

use std::sync::{Arc, Mutex};

use knobas_source::grants::{RefusedWrite, WriteAsk};
use knobas_source::instance::SourceInstance;
use knobas_source::view::Standing;
use knobas_wasm_host::{WasmAdapter, load_fixture};
use serde_json::json;

fn instance(base_url: &str, config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "wiki".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour wiki".to_owned(),
        base_url: base_url.to_owned(),
        auth: None,
        secret: None,
        account: None,
        config,
    }
}

fn edit(key: &str) -> WriteAsk {
    WriteAsk::new(format!("wiki:{key}"), "update_page")
}

/// The reason the fixture gives for the rules page, which its login may not
/// edit: written out here, not read from the fixture.
const RULES_REASON: &str =
    "Only the harbour master may edit Berthing rules; this login is a deckhand's.";

/// The rules page's edit is refused with its reason; the handbook's and a
/// create under the rules are not. The answer says it moves, and the
/// standing asked before the read says nothing of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_1_8_component_refuses_the_writes_its_login_cannot_make_and_says_it_moves() {
    let source = load_fixture()
        .build(instance("", json!({})))
        .expect("the fixture builds");
    let asks = [
        edit("page-rules"),
        edit("page-handbook"),
        WriteAsk::new("wiki:page-rules", "create_page"),
    ];
    let answer = source
        .refused_writes_with_standing(&asks)
        .await
        .expect("the read crosses");
    assert_eq!(
        answer.answer,
        [RefusedWrite::of(&edit("page-rules"), RULES_REASON)]
    );
    assert_eq!(answer.standing, Some(Standing::Moving));
    assert_eq!(
        source
            .refused_writes(&asks)
            .await
            .expect("the read crosses"),
        answer.answer,
        "the answer without its standing"
    );
    assert_eq!(
        source.refusal_standing(&edit("page-rules")),
        Standing::Live,
        "no guest call runs before the read: the standing comes with the answer"
    );
}

/// Each standing the component may say crosses as said, and an answer that
/// says none crosses as none, which the app reads as the trait's default.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_standing_crosses_as_the_component_says_it() {
    for (said, crossed) in [
        ("live", Some(Standing::Live)),
        ("fixed", Some(Standing::Fixed)),
        ("moving", Some(Standing::Moving)),
        ("unsaid", None),
    ] {
        let source = load_fixture()
            .build(instance("", json!({ "refusal_standing": said })))
            .expect("the fixture builds");
        let answer = source
            .refused_writes_with_standing(&[edit("page-rules")])
            .await
            .expect("the read crosses");
        assert_eq!(answer.standing, crossed, "{said}");
        assert_eq!(answer.answer.len(), 1, "{said}");
    }
}

/// One request a stand-in received: method, path, body length.
type Received = Arc<Mutex<Vec<(String, String, usize)>>>;

/// A stand-in for the fixture's instance that refuses an edit of the
/// handbook with `403` and these words, and any other with `400` (refused
/// for its empty body, so allowed): Gitea's empty-bodied probe.
const HANDBOOK_WORDS: &str = "This token may not write the handbook.";

async fn probed_stand_in() -> (String, Received) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let received: Received = Arc::default();
    let log = Arc::clone(&received);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let log = Arc::clone(&log);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                let end = loop {
                    if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break at + 4;
                    }
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                };
                let head = String::from_utf8_lossy(&buf[..end]).into_owned();
                let length: usize = head
                    .lines()
                    .find_map(|l| {
                        let (name, value) = l.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse().ok())?
                    })
                    .unwrap_or(0);
                let mut start = head.split_whitespace();
                let method = start.next().unwrap_or_default().to_owned();
                let path = start.next().unwrap_or_default().to_owned();
                let (status, body) = if path == "/pages/page-handbook" {
                    ("403 Forbidden", HANDBOOK_WORDS)
                } else {
                    ("400 Bad Request", "no body")
                };
                log.lock().unwrap().push((method, path, length));
                let reply = format!(
                    "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    (address, received)
}

/// The read has the adapter's HTTP allowance, whatever the method: the
/// fixture finds out with an empty-bodied `PUT`, which the stand-in refuses
/// for the right before it reads the body, and the refusal carries the
/// stand-in's words.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_read_may_send_requests_of_any_method() {
    let (address, received) = probed_stand_in().await;
    let source = load_fixture()
        .with_hosts(vec![
            knobas_wasm_host::allow::HostPattern::parse(&address).unwrap(),
        ])
        .build(instance(&format!("http://{address}"), json!({})))
        .expect("the fixture builds");
    let answer = source
        .refused_writes(&[edit("page-handbook"), edit("survey-1")])
        .await
        .expect("the read crosses");
    assert_eq!(
        answer,
        [RefusedWrite::of(&edit("page-handbook"), HANDBOOK_WORDS)]
    );
    assert_eq!(
        *received.lock().unwrap(),
        [("PUT".to_owned(), "/pages/page-handbook".to_owned(), 0)],
        "one empty-bodied probe, for the page asked about"
    );
}

/// A component built against any frozen world exports no `refusals`: it
/// loads, refuses nothing and says no standing, the trait's default.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_load_and_refuse_nothing() {
    for path in [
        knobas_wasm_host::fixture_component_v1_0(),
        knobas_wasm_host::fixture_component_v1_3(),
        knobas_wasm_host::fixture_component_v1_5(),
        knobas_wasm_host::fixture_component_v1_6(),
        knobas_wasm_host::fixture_component_v1_7(),
    ] {
        let old = WasmAdapter::load(&path).expect("an older 1.x loads");
        let source = old.build(instance("", json!({}))).expect("it builds");
        let answer = source
            .refused_writes_with_standing(&[edit("page-rules")])
            .await
            .expect("the default answers");
        assert!(answer.answer.is_empty(), "{}", path.display());
        assert_eq!(answer.standing, None, "{}", path.display());
    }
}
