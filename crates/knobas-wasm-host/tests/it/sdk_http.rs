//! The SDK's HTTP client through the host (#2688, #2689): the fixture sends
//! its requests with `knobas_adapter_sdk::http` (`"client_send"`,
//! `"client_walk"`, `"client_at_once"`, `"sync_at_once"`), and a local
//! listener stands in for the instance. What the component read is held to
//! what the built-ins' client (`knobas_http::HttpClient`) reads from the
//! same listener.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source, SourceError};
use knobas_wasm_host::allow::HostPattern;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// One request the listener saw.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
}

/// A local HTTP/1.1 listener, one answer a connection:
///
/// - `/pages?page=<n>`: a JSON array, `[1,2]`, `[3]`, `[4,5]`, then `[]`;
/// - `/moved`: `302` to `/landing`, which answers `200 landed`;
/// - `/big`: 2048 bytes;
/// - `/status/<n>`: status `n`, body `said <n>`;
/// - `/hangup`: closes the connection without a word;
/// - `/hold/<ms>`: `200 held` after `ms`;
/// - `/gather/<n>`: `200 held` once `n` requests have been unanswered at once.
struct Listener {
    url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    /// The requests unanswered now, and the most there were at once.
    held: Arc<tokio::sync::watch::Sender<(usize, usize)>>,
}

impl Listener {
    async fn start() -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        // Kept bound: the rate limit is process-wide and keyed by origin.
        std::mem::forget(listener.try_clone().unwrap());
        listener.set_nonblocking(true).unwrap();
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let held = Arc::new(tokio::sync::watch::Sender::new((0, 0)));
        let holding = Arc::clone(&held);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let (log, holding) = (Arc::clone(&log), Arc::clone(&holding));
                tokio::spawn(async move {
                    holding.send_modify(|(now, most)| {
                        *now += 1;
                        *most = (*most).max(*now);
                    });
                    answer(socket, log, &holding).await;
                    holding.send_modify(|(now, _)| *now -= 1);
                });
            }
        });
        Self { url, seen, held }
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

async fn answer(
    mut socket: tokio::net::TcpStream,
    log: Arc<Mutex<Vec<Seen>>>,
    held: &tokio::sync::watch::Sender<(usize, usize)>,
) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut start = head.split("\r\n").next().unwrap_or_default().split(' ');
    let method = start.next().unwrap_or_default().to_owned();
    let path = start.next().unwrap_or("/").to_owned();
    let length: usize = head
        .split("\r\n")
        .filter_map(|l| l.split_once(':'))
        .find(|(n, _)| n.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    while buf.len() < head_end + length {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    log.lock().unwrap().push(Seen {
        method,
        path: path.clone(),
    });
    let (status, extra, body): (u16, &str, String) = match path.as_str() {
        "/hangup" => return,
        "/moved" => (302, "location: /landing\r\n", String::new()),
        "/landing" => (200, "", "landed".into()),
        "/big" => (200, "", "b".repeat(2048)),
        "/pages?page=1" => (200, "", "[1,2]".into()),
        "/pages?page=2" => (200, "", "[3]".into()),
        "/pages?page=3" => (200, "", "[4,5]".into()),
        p if p.starts_with("/pages") => (200, "", "[]".into()),
        p if p.starts_with("/status/") => {
            let status = p["/status/".len()..].parse().unwrap_or(500);
            (status, "", format!("said {status}"))
        }
        p if p.starts_with("/gather/") => {
            let wanted = p["/gather/".len()..].parse().expect("a count");
            let _ = held.subscribe().wait_for(|held| held.1 >= wanted).await;
            (200, "", "held".into())
        }
        p => {
            let ms = p
                .strip_prefix("/hold/")
                .and_then(|ms| ms.parse().ok())
                .unwrap_or(0);
            tokio::time::sleep(Duration::from_millis(ms)).await;
            (200, "", "held".into())
        }
    };
    let head = format!(
        "HTTP/1.1 {status} Whatever\r\ncontent-type: text/plain\r\n{extra}content-length: {}\r\n\
         connection: close\r\n\r\n",
        body.len()
    );
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(body.as_bytes()).await;
    let _ = socket.shutdown().await;
    while socket.read(&mut chunk).await.is_ok_and(|read| read > 0) {}
}

/// The fixture as a source on `base_url`, which may reach it alone.
fn build(base_url: &str, config: serde_json::Value) -> Box<dyn Source> {
    let instance = SourceInstance {
        id: "quays".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour quays".to_owned(),
        base_url: base_url.to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some("tok-2688-quay-5d0c".to_owned()),
        account: None,
        config,
    };
    knobas_wasm_host::load_fixture()
        .with_hosts(vec![HostPattern::parse("{base_url}").unwrap()])
        .build(instance)
        .unwrap_or_else(|e| panic!("the fixture must build: {e:?}"))
}

/// What the component's `test_connection` answered: its `detail` as JSON,
/// or its error.
async fn asked(source: &dyn Source) -> Result<serde_json::Value, SourceError> {
    source
        .test_connection()
        .await
        .map(|info| serde_json::from_str(&info.detail.expect("a detail")).unwrap())
}

/// One request through the fixture's client: `method url`.
async fn sent(
    listener: &Listener,
    method: &str,
    path: &str,
) -> Result<serde_json::Value, SourceError> {
    sent_as(listener, method, path, false).await
}

/// [`sent`], `once` marking a read sent once.
async fn sent_as(
    listener: &Listener,
    method: &str,
    path: &str,
    once: bool,
) -> Result<serde_json::Value, SourceError> {
    let source = build(
        &listener.url,
        serde_json::json!({
            "client_send": {
                "method": method,
                "url": format!("{}{path}", listener.url),
                "cap": 1024,
                "once": once,
            }
        }),
    );
    asked(&*source).await
}

/// The same request through a built-in's client, a write sent once as a
/// built-in's writes are.
async fn built_in(listener: &Listener, method: &str, path: &str) -> Result<(), SourceError> {
    built_in_as(listener, method, path, false).await
}

/// [`built_in`], `once` sending a read with `no_retry`.
async fn built_in_as(
    listener: &Listener,
    method: &str,
    path: &str,
    once: bool,
) -> Result<(), SourceError> {
    let client = knobas_http::HttpClient::new(knobas_http::HttpConfig {
        base_url: listener.url.clone(),
        max_body: 1024,
        ..knobas_http::HttpConfig::default()
    })
    .unwrap();
    let method = knobas_http::Method::from_bytes(method.as_bytes()).unwrap();
    let read = method == knobas_http::Method::GET;
    let request = client.request(method, path);
    let request = match (read, once) {
        (true, false) => request,
        (true, true) => request.no_retry(),
        (false, _) => request.json(&serde_json::json!({ "berth": 7 })).no_retry(),
    };
    let response = client.send(request).await?;
    response
        .bytes()
        .await
        .map(drop)
        .map_err(|e| SourceError::protocol(e.to_string()))
}

/// **A page walk reads every page**: past a short page, to the empty one.
#[tokio::test]
async fn a_page_walk_reads_every_page() {
    let listener = Listener::start().await;
    let source = build(
        &listener.url,
        serde_json::json!({ "client_walk": format!("{}/pages", listener.url) }),
    );
    let answer = asked(&*source).await.unwrap();
    assert_eq!(
        answer["rows"],
        serde_json::json!([1, 2, 3, 4, 5]),
        "{answer}"
    );
    assert_eq!(answer["pages"], 3);
    let paths: Vec<String> = listener.seen().into_iter().map(|s| s.path).collect();
    assert_eq!(
        paths,
        [
            "/pages?page=1",
            "/pages?page=2",
            "/pages?page=3",
            "/pages?page=4"
        ]
    );
}

/// **A redirect is followed for a read and not for a write.**
#[tokio::test]
async fn a_redirect_is_followed_for_a_read_and_not_for_a_write() {
    let listener = Listener::start().await;
    let read = sent(&listener, "GET", "/moved").await.unwrap();
    assert_eq!(read["body"], "landed", "{read}");
    assert_eq!(read["url"], format!("{}/landing", listener.url));
    for method in ["POST", "PUT"] {
        let before = listener.seen().len();
        let write = sent(&listener, method, "/moved").await.unwrap_err();
        assert!(
            matches!(&write, SourceError::Protocol { status: Some(302), message } if message.contains("redirected to /landing")),
            "{write:?}"
        );
        let after = listener.seen();
        assert_eq!(after.len(), before + 1, "{after:?}");
        assert_eq!(after.last().unwrap().method, method);
    }
}

/// **A body past the cap is refused**, naming the cap.
#[tokio::test]
async fn a_body_past_the_cap_is_refused() {
    let listener = Listener::start().await;
    let error = sent(&listener, "GET", "/big").await.unwrap_err();
    assert!(
        matches!(&error, SourceError::Protocol { status: None, message } if message.contains("larger than 1 KiB")),
        "{error:?}"
    );
    let fits = sent(&listener, "GET", "/status/200").await.unwrap();
    assert_eq!(fits["body"], "said 200");
}

/// **Each fault reads as the built-ins' client reads it**, from the same
/// listener: the class, and the status where there is one. A write whose
/// answer was lost (the server hung up) is unconfirmed; a write that never
/// connected is unreachable, and may go again.
#[tokio::test]
async fn each_fault_reads_as_the_built_ins_client_reads_it() {
    let listener = Listener::start().await;
    let cases = [
        ("GET", "/status/401"),
        ("GET", "/status/403"),
        ("GET", "/status/404"),
        ("GET", "/status/500"),
        ("GET", "/status/502"),
        ("POST", "/status/403"),
        ("POST", "/status/409"),
        ("POST", "/status/502"),
        ("PUT", "/status/504"),
        ("GET", "/hangup"),
        ("POST", "/hangup"),
        ("PUT", "/moved"),
        ("GET", "/big"),
    ];
    for (method, path) in cases {
        let ours = sent(&listener, method, path).await.map(drop);
        let theirs = built_in(&listener, method, path).await;
        let (Err(ours), Err(theirs)) = (&ours, &theirs) else {
            panic!("{method} {path}: {ours:?} / {theirs:?}");
        };
        assert_eq!(
            (std::mem::discriminant(ours), ours.status()),
            (std::mem::discriminant(theirs), theirs.status()),
            "{method} {path}: {ours:?} / {theirs:?}"
        );
        if ours.status().is_some() {
            assert_eq!(
                format!("{ours:?}"),
                format!("{theirs:?}"),
                "{method} {path}"
            );
        }
    }
    let lost = sent(&listener, "POST", "/hangup").await.unwrap_err();
    assert!(
        matches!(&lost, SourceError::Unconfirmed { status: None, .. }),
        "{lost:?}"
    );
    // A read sent once (a secret read) reads as a built-in's sent with
    // `no_retry`: a lost answer, or a gateway's, is unconfirmed.
    for path in ["/hangup", "/status/502"] {
        let ours = sent_as(&listener, "GET", path, true).await.unwrap_err();
        let theirs = built_in_as(&listener, "GET", path, true).await.unwrap_err();
        assert!(
            matches!(&ours, SourceError::Unconfirmed { .. }),
            "{path}: {ours:?}"
        );
        assert_eq!(
            (std::mem::discriminant(&ours), ours.status()),
            (std::mem::discriminant(&theirs), theirs.status()),
            "{path}: {ours:?} / {theirs:?}"
        );
    }

    // Nothing listens: the connection never opens.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let nowhere = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    for method in ["GET", "POST"] {
        let source = build(
            &nowhere,
            serde_json::json!({
                "client_send": { "method": method, "url": format!("{nowhere}/x") }
            }),
        );
        let ours = asked(&*source).await.unwrap_err();
        assert!(
            matches!(&ours, SourceError::Unreachable(text) if text.contains("ConnectionRefused")),
            "{method}: {ours:?}"
        );
    }
}

/// **A fault in one request of a set does not lose the others' answers.**
#[tokio::test]
async fn a_fault_in_one_request_of_a_set_keeps_the_others_answers() {
    let listener = Listener::start().await;
    let at = |path: &str| format!("{}{path}", listener.url);
    let source = build(
        &listener.url,
        serde_json::json!({
            "client_at_once": [at("/hold/0"), at("/hangup"), at("/status/404"), at("/landing")]
        }),
    );
    let answer = asked(&*source).await.unwrap();
    assert_eq!(answer[0]["body"], "held", "{answer}");
    assert!(
        answer[1]["error"]
            .as_str()
            .unwrap()
            .contains("HttpProtocolError"),
        "{answer}"
    );
    assert!(
        answer[2]["error"].as_str().unwrap().contains("404"),
        "{answer}"
    );
    assert_eq!(answer[3]["body"], "landed", "{answer}");
}

/// **A component's requests have a built-in's places on a server nobody
/// reads** (#2926). `wasi:http` drives them on tasks of their own, so the host
/// takes the call's mark with it: five sent at once by a sync are all out
/// together, and the same five sent by a page's read behind what it drew go
/// two at a time. The sync's are answered only once all five are in, so a
/// slow machine makes it late and not red; a page's third never comes early.
#[tokio::test]
async fn a_set_sent_behind_a_page_has_two_places_and_a_sync_s_has_more() {
    async fn most_at_once(
        listener: &Listener,
        path: &str,
        lane: impl AsyncFnOnce(&dyn Source),
    ) -> usize {
        let held = format!("{}{path}", listener.url);
        let source = build(
            &listener.url,
            serde_json::json!({ "client_at_once": vec![held; 5] }),
        );
        lane(&*source).await;
        assert_eq!(listener.seen().len(), 5);
        listener.held.borrow().1
    }

    let synced = Listener::start().await;
    let most = most_at_once(&synced, "/gather/5", async |source| {
        knobas_http::on_lane(knobas_http::Lane::Background, asked(source))
            .await
            .unwrap();
    })
    .await;
    assert_eq!(most, 5, "a sync's");

    let page = Listener::start().await;
    let most = most_at_once(&page, "/hold/200", async |source| {
        knobas_http::behind(asked(source)).await.unwrap();
    })
    .await;
    assert_eq!(most, 2, "a page's");
}
