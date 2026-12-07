//! What the host's HTTP does for a guest (#2650, spec #2638): whether it
//! drives two of a component's requests at once, what a component sees when
//! the server answers compressed, and whether a request the server holds for
//! 25 s is answered. Measured with the fixture through the host, at the SPI;
//! the findings are recorded in
//! `docs/decisions/2026-11-29-what-a-guest-call-costs-and-what-the-host-s-http-does.md`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source};
use knobas_wasm_host::allow::HostPattern;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// `Seven berths free at the north quay.\n`, gzipped (`mtime` 0).
const GZIPPED: [u8; 56] = [
    0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x0b, 0x4e, 0x2d, 0x4b, 0xcd, 0x53,
    0x48, 0x4a, 0x2d, 0x2a, 0xc9, 0x28, 0x56, 0x48, 0x2b, 0x4a, 0x4d, 0x55, 0x48, 0x2c, 0x51, 0x28,
    0xc9, 0x48, 0x55, 0xc8, 0xcb, 0x07, 0x0a, 0x29, 0x14, 0x96, 0x26, 0x56, 0xea, 0x71, 0x01, 0x00,
    0x3a, 0xe1, 0x10, 0xba, 0x25, 0x00, 0x00, 0x00,
];

/// One request the server saw.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// A local HTTP/1.1 server, one answer a connection:
///
/// - `/hold/<ms>` answers `200 held` after holding the request `ms` on
///   tokio's clock;
/// - `/gzip` answers [`GZIPPED`] with `content-encoding: gzip`, whatever
///   was asked;
/// - `/br` answers four bytes with `content-encoding: br`, whatever was
///   asked;
/// - `/hangup` reads the first request for it whole and closes the
///   connection without a word, and answers `200 again` to every later one.
/// - `/stall/<ms>` sends its head at once and its body `ms` later, on
///   tokio's clock.
struct Server {
    url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Server {
    async fn start() -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        // Kept bound: the rate limit is process-wide and keyed by origin
        // (#1630), and a later server handed this port would inherit it.
        std::mem::forget(listener.try_clone().unwrap());
        listener.set_nonblocking(true).unwrap();
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(exchange(socket, Arc::clone(&log)));
            }
        });
        Self { url, seen }
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

async fn exchange(mut socket: tokio::net::TcpStream, log: Arc<Mutex<Vec<Seen>>>) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let text = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = text.split("\r\n");
    let mut start = lines.next().unwrap_or_default().split(' ');
    let method = start.next().unwrap_or_default().to_owned();
    let path = start.next().unwrap_or("/").to_owned();
    let headers: Vec<(String, String)> = lines
        .take_while(|l| !l.is_empty())
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let length: usize = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    while buf.len() < head_end + length {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let first_hangup = {
        let mut log = log.lock().unwrap();
        let first = path == "/hangup" && log.iter().all(|seen| seen.path != "/hangup");
        log.push(Seen {
            method,
            path: path.clone(),
            headers,
        });
        first
    };
    if first_hangup {
        return;
    }
    let (coding, body): (Option<&str>, Vec<u8>) = match path.as_str() {
        "/hangup" => (None, b"again".to_vec()),
        "/gzip" => (Some("gzip"), GZIPPED.to_vec()),
        "/br" => (Some("br"), b"\x0b\x02\x80\x00".to_vec()),
        held => {
            let ms = held
                .strip_prefix("/hold/")
                .and_then(|ms| ms.parse().ok())
                .unwrap_or(0);
            tokio::time::sleep(Duration::from_millis(ms)).await;
            (None, b"held".to_vec())
        }
    };
    let stall = path
        .strip_prefix("/stall/")
        .and_then(|ms| ms.parse().ok())
        .map(Duration::from_millis);
    let coding = coding.map_or(String::new(), |c| format!("content-encoding: {c}\r\n"));
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\n{coding}content-length: {}\r\n\
         connection: close\r\n\r\n",
        body.len()
    );
    let _ = socket.write_all(head.as_bytes()).await;
    if let Some(stall) = stall {
        let _ = socket.flush().await;
        tokio::time::sleep(stall).await;
    }
    let _ = socket.write_all(&body).await;
    let _ = socket.shutdown().await;
    while socket.read(&mut chunk).await.is_ok_and(|read| read > 0) {}
}

/// The fixture as a source on `base_url`, which may reach `base_url` and
/// the config's `mirror`, with `config`.
fn build(base_url: &str, config: serde_json::Value) -> Box<dyn Source> {
    let instance = SourceInstance {
        id: "berths".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour berths".to_owned(),
        base_url: base_url.to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some("tok-2650-berth-9b1e".to_owned()),
        account: None,
        config,
    };
    let hosts = ["{base_url}", "{mirror}"]
        .iter()
        .map(|e| HostPattern::parse(e).unwrap())
        .collect();
    knobas_wasm_host::load_fixture()
        .with_hosts(hosts)
        .build(instance)
        .unwrap_or_else(|e| panic!("the fixture must build: {e:?}"))
}

/// Every hop the component was handed, from its `test_connection` answer,
/// or the error that ended its fetch.
async fn fetched(source: &dyn Source) -> Result<serde_json::Value, String> {
    match source.test_connection().await {
        Ok(info) => {
            Ok(serde_json::from_str(&info.detail.expect("a fetch answers its hops")).unwrap())
        }
        Err(error) => Err(format!("{error:?}")),
    }
}

// -- the deadline counts the component's own time (#2656) -----------------------

// -- the built-ins' connection handling (#2657) ---------------------------------

/// **A write the server hung up on is not** (#2657): it may have been acted
/// on, so it reaches the server once and the component sees the fault.
#[tokio::test]
async fn a_write_the_server_hung_up_on_is_not_sent_again() {
    let server = Server::start().await;
    let source = build(
        &server.url,
        serde_json::json!({ "fetch": format!("{}/hangup", server.url), "post_mib": 1 }),
    );
    let fault = fetched(&*source).await.expect_err("no answer came");
    assert!(fault.contains("hangup"), "{fault}");
    let seen = server.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].method, "POST");
}

/// **Every request carries knobas' `User-Agent`** (#2657), as a built-in's
/// does: `knobas/<version> (<adapter_kind>/<adapter_version>)`, so an admin
/// reading the access log can tell what is calling, an external adapter
/// included. To another declared host as well as to the instance.
#[tokio::test]
async fn a_component_s_request_carries_knobas_user_agent() {
    let instance = Server::start().await;
    let mirror = Server::start().await;
    let expected = format!("knobas/{} (wasm-fixture/0.1.0)", env!("CARGO_PKG_VERSION"));
    for (server, url) in [
        (&instance, format!("{}/hold/0", instance.url)),
        (&mirror, format!("{}/hold/0", mirror.url)),
    ] {
        let source = build(
            &instance.url,
            serde_json::json!({ "fetch": url, "mirror": mirror.url }),
        );
        fetched(&*source).await.expect("answered");
        let seen = server.seen();
        assert_eq!(
            seen.last().and_then(|s| s.header("user-agent")),
            Some(expected.as_str()),
            "{seen:?}"
        );
    }
}
