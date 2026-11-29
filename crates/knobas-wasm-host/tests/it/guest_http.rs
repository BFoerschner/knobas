//! What the host's HTTP does for a guest (#2650, spec #2638): whether it
//! drives two of a component's requests at once, what a component sees when
//! the server answers compressed, and whether a request the server holds for
//! 25 s is answered. Measured with the fixture through the host, at the SPI;
//! the findings are recorded in
//! `docs/decisions/2026-11-29-what-a-guest-call-costs-and-what-the-host-s-http-does.md`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
const PLAIN: &str = "Seven berths free at the north quay.\n";

/// One request the server saw.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    at: Instant,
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
            at: Instant::now(),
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

fn header<'a>(hop: &'a serde_json::Value, name: &str) -> Option<&'a str> {
    hop["headers"]
        .as_array()?
        .iter()
        .find(|pair| {
            pair[0]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
        .and_then(|pair| pair[1].as_str())
}

/// How long the server holds each request in the tests of requests at once.
/// A request sent only after an earlier one's answer arrives at least this
/// much after it, however loaded the machine, so arriving sooner than this
/// after the first means it went out before the first was answered.
const HOLD_MS: u64 = 600;

/// `count` requests to `url`, sent by the component at once
/// (`"fetch_at_once"`), within `lane`, and when each reached `server`, from
/// the first.
async fn at_once(server: &Server, url: &str, count: u64, lane: knobas_http::Lane) -> Vec<Duration> {
    let source = build(
        &server.url,
        serde_json::json!({
            "fetch": url,
            "fetch_times": count,
            "fetch_at_once": true,
            "mirror": url,
        }),
    );
    let hops = knobas_http::on_lane(lane, fetched(&*source))
        .await
        .expect("every request is answered");
    assert_eq!(
        hops["hops"].as_array().map(Vec::len),
        Some(count as usize),
        "{hops}"
    );
    let arrivals: Vec<Instant> = server.seen().iter().map(|seen| seen.at).collect();
    assert_eq!(arrivals.len(), count as usize, "{:?}", server.seen());
    arrivals.iter().map(|at| *at - arrivals[0]).collect()
}

/// **Finding 2: the host drives two of a component's requests at once.**
/// Two requests the component sent before waiting on either both reach the
/// instance before the first is answered. Sent one after the other, the
/// second would arrive [`HOLD_MS`] after the first at the soonest.
#[tokio::test]
async fn two_requests_a_component_sends_at_once_reach_the_instance_together() {
    let server = Server::start().await;
    let url = format!("{}/hold/{HOLD_MS}", server.url);
    let from_first = at_once(&server, &url, 2, knobas_http::Lane::Interactive).await;
    assert!(
        from_first[1] < Duration::from_millis(HOLD_MS),
        "the second request waited on the first's answer: {from_first:?}"
    );
}

/// The same for a declared host that is not the instance, which no limiter
/// paces: four at once all arrive together.
#[tokio::test]
async fn requests_at_once_to_another_declared_host_arrive_together() {
    let instance = Server::start().await;
    let mirror = Server::start().await;
    let url = format!("{}/hold/{HOLD_MS}", mirror.url);
    let source = build(
        &instance.url,
        serde_json::json!({
            "fetch": url,
            "fetch_times": 4,
            "fetch_at_once": true,
            "mirror": mirror.url,
        }),
    );
    let hops = knobas_http::on_lane(knobas_http::Lane::Background, fetched(&*source))
        .await
        .expect("every request is answered");
    assert_eq!(hops["hops"].as_array().map(Vec::len), Some(4), "{hops}");
    let arrivals: Vec<Instant> = mirror.seen().iter().map(|seen| seen.at).collect();
    let spread = *arrivals.iter().max().unwrap() - *arrivals.iter().min().unwrap();
    assert_eq!(arrivals.len(), 4);
    assert!(spread < Duration::from_millis(HOLD_MS), "{spread:?}");
    assert!(instance.seen().is_empty());
}

/// **In a sync's lane, two at a time.** A component's requests to its
/// instance hold a place among the origin's background requests as a
/// built-in's do (`knobas_http::BACKGROUND_IN_FLIGHT`, two): of three sent
/// at once, two arrive together and the third once one of them is answered.
#[tokio::test]
async fn in_the_background_lane_a_third_request_waits_for_a_place() {
    assert_eq!(knobas_http::BACKGROUND_IN_FLIGHT, 2);
    let server = Server::start().await;
    let url = format!("{}/hold/{HOLD_MS}", server.url);
    let mut from_first = at_once(&server, &url, 3, knobas_http::Lane::Background).await;
    from_first.sort();
    assert!(
        from_first[1] < Duration::from_millis(HOLD_MS),
        "two go out together: {from_first:?}"
    );
    assert!(
        from_first[2] >= Duration::from_millis(HOLD_MS),
        "the third waits for an answer: {from_first:?}"
    );
}

/// **Finding 3, the instance: a gzipped answer reaches the component
/// decoded.** The host drops the component's `Accept-Encoding` from a request
/// to the instance, its transport asks for `gzip` and decodes it, and the
/// component reads the plain body with no `content-encoding`, so the
/// redactor saw it decoded too.
#[tokio::test]
async fn a_gzipped_answer_from_the_instance_reaches_the_component_decoded() {
    let server = Server::start().await;
    let source = build(
        &server.url,
        serde_json::json!({ "fetch": format!("{}/gzip", server.url) }),
    );
    let answer = fetched(&*source).await.expect("the fetch is answered");
    let hop = &answer["hops"][0];
    assert_eq!(hop["body"], PLAIN, "{answer}");
    assert_eq!(header(hop, "content-encoding"), None, "{answer}");
    assert_eq!(server.seen()[0].header("accept-encoding"), Some("gzip"));
}

/// **Finding 3, the instance: an answer in a coding the transport does not
/// decode is refused** with `HTTP-response-content-coding`, since the
/// redactor could not read it. The transport asks only for `gzip`, so only a
/// server that ignores `Accept-Encoding` sends one.
#[tokio::test]
async fn an_unasked_brotli_answer_from_the_instance_is_refused() {
    let server = Server::start().await;
    let source = build(
        &server.url,
        serde_json::json!({ "fetch": format!("{}/br", server.url) }),
    );
    let error = fetched(&*source).await.unwrap_err();
    assert!(error.contains("HttpResponseContentCoding"), "{error}");
}

/// **Finding 3, another declared host:** a gzipped answer is decoded as
/// well, and one in a coding the transport does not decode reaches the
/// component as it came, its `content-encoding` with it.
#[tokio::test]
async fn another_declared_host_s_gzip_is_decoded_and_its_brotli_passed_through() {
    let instance = Server::start().await;
    let mirror = Server::start().await;
    for (path, body, coding) in [
        ("/gzip", PLAIN, None),
        ("/br", "\u{b}\u{2}\u{fffd}\0", Some("br")),
    ] {
        let source = build(
            &instance.url,
            serde_json::json!({ "fetch": format!("{}{path}", mirror.url), "mirror": mirror.url }),
        );
        let answer = fetched(&*source).await.expect("the fetch is answered");
        let hop = &answer["hops"][0];
        assert_eq!(hop["body"], body, "{path}: {answer}");
        assert_eq!(header(hop, "content-encoding"), coding, "{path}: {answer}");
    }
}

/// How long a long poll holds a request: socket.io's default
/// `pingInterval`, which Uptime Kuma's server keeps (spec #2638, *No new
/// channel*).
const LONG_POLL: Duration = Duration::from_secs(25);

/// **Finding 4: a request the server holds for 25 s is answered**, with no
/// timeout of the component's own and with a first-byte timeout as long as
/// the built-ins' per-request one (`knobas_http::HttpConfig::default()
/// .request_timeout`, 30 s, which times the whole request; for a four-byte
/// answer the two come to the same).
///
/// On tokio's paused clock, which the call's deadline and the server's hold
/// both read. The clock is kept from jumping while the request travels and
/// while the answer does: a runtime waiting on a socket is idle, and an idle
/// paused clock jumps to the next timer, which could be the call's deadline.
/// So the test spins until the server holds the request, lets the clock
/// jump only to the hold's end (and a millisecond on, its own timer), and
/// spins again until the call is answered.
#[tokio::test(start_paused = true)]
async fn a_request_the_server_holds_for_25_s_is_answered() {
    let per_request = knobas_http::HttpConfig::default().request_timeout;
    assert_eq!(per_request, Duration::from_secs(30));
    for first_byte_ms in [None, Some(per_request.as_millis() as u64)] {
        let server = Server::start().await;
        let url = format!("{}/hold/{}", server.url, LONG_POLL.as_millis());
        let source = build(
            &server.url,
            serde_json::json!({ "fetch": url, "first_byte_ms": first_byte_ms }),
        );
        let done = std::sync::atomic::AtomicBool::new(false);
        let started = tokio::time::Instant::now();
        let call = async {
            let answer = fetched(&*source).await;
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            (answer, started.elapsed())
        };
        let clock = async {
            let real = Instant::now();
            while server.seen().is_empty() {
                assert!(
                    real.elapsed() < Duration::from_secs(20),
                    "the request never came"
                );
                tokio::task::yield_now().await;
            }
            tokio::time::sleep_until(started + LONG_POLL + Duration::from_millis(1)).await;
            let real = Instant::now();
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                assert!(
                    real.elapsed() < Duration::from_secs(20),
                    "the answer never came"
                );
                tokio::task::yield_now().await;
            }
        };
        let ((answer, took), ()) = tokio::join!(call, clock);
        let answer = answer.unwrap_or_else(|e| panic!("{first_byte_ms:?}: {e}"));
        assert_eq!(answer["hops"][0]["body"], "held", "{answer}");
        assert!(
            took >= LONG_POLL,
            "{first_byte_ms:?}: answered after {took:?}"
        );
    }
}

// -- the deadline counts the component's own time (#2656) -----------------------

/// [`build`], held to `limits`.
fn build_limited(
    base_url: &str,
    config: serde_json::Value,
    limits: knobas_wasm_host::limits::Limits,
) -> Box<dyn Source> {
    let instance = SourceInstance {
        id: "berths".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour berths".to_owned(),
        base_url: base_url.to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some("tok-2656-berth-4c2d".to_owned()),
        account: None,
        config,
    };
    knobas_wasm_host::load_fixture()
        .with_hosts(vec![HostPattern::parse("{base_url}").unwrap()])
        .with_limits(limits)
        .build(instance)
        .unwrap_or_else(|e| panic!("the fixture must build: {e:?}"))
}

/// A sink that takes `per_item` over each item, as a mirror busy with a
/// write does.
struct SlowSink {
    per_item: Duration,
    items: Vec<knobas_source::SyncItem>,
}

#[async_trait::async_trait]
impl knobas_source::Sink for SlowSink {
    async fn item(
        &mut self,
        item: knobas_source::SyncItem,
    ) -> Result<(), knobas_source::SourceError> {
        tokio::time::sleep(self.per_item).await;
        self.items.push(item);
        Ok(())
    }
}

/// **A sync whose wall time passes its limit on waits finishes** (#2656,
/// ADR-0065 *The deadline and the other limits*). The fixture reads its
/// instance once before each of its seven items; the instance holds every
/// request 250 ms, a built-in client beside it holds the shared quota to
/// two a second, and the sink takes 100 ms an item. That is well past two
/// seconds of wall time against a limit of one, and the component itself
/// runs for milliseconds of it. A deadline that counted the waits stopped
/// the run at one second.
#[tokio::test(flavor = "multi_thread")]
async fn a_sync_whose_waits_pass_its_limit_finishes() {
    let limit = Duration::from_secs(1);
    let server = Server::start().await;
    let _strict = knobas_http::HttpClient::new(knobas_http::HttpConfig {
        base_url: server.url.clone(),
        requests_per_second: 2,
        burst: 1,
        ..knobas_http::HttpConfig::default()
    })
    .expect("client");
    let source = build_limited(
        &server.url,
        serde_json::json!({ "sync_fetch": format!("{}/hold/250", server.url) }),
        knobas_wasm_host::limits::Limits {
            deadline: limit,
            ..knobas_wasm_host::limits::Limits::default()
        },
    );
    let mut sink = SlowSink {
        per_item: Duration::from_millis(100),
        items: Vec::new(),
    };
    let started = Instant::now();
    let cursor = source.sync(None, &mut sink).await;
    let took = started.elapsed();
    let cursor = cursor.unwrap_or_else(|e| panic!("the sync is stopped after {took:?}: {e:?}"));
    assert_eq!(cursor, "7", "every item was handed");
    assert_eq!(sink.items.len(), 7);
    assert_eq!(server.seen().len(), 7, "one request an item");
    assert!(took > limit * 2, "the waits passed the limit: {took:?}");
}

/// **A component that hangs on a request whose body it never finishes is
/// stopped at its deadline** (#2656, merger's ruling): the request is a
/// wait on knobas only once its body is written whole, since a component
/// writes its body after it hands the request over. One that never
/// finishes it, and waits on the answer, never sends it; a wait counted
/// from the hand-over left that call with no deadline at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_holding_its_request_s_body_open_is_stopped_at_its_deadline() {
    let limit = Duration::from_secs(1);
    let server = Server::start().await;
    let source = build_limited(
        &server.url,
        serde_json::json!({ "fetch": format!("{}/plain", server.url), "hold_body": true }),
        knobas_wasm_host::limits::Limits {
            deadline: limit,
            ..knobas_wasm_host::limits::Limits::default()
        },
    );
    let started = Instant::now();
    let answer = tokio::time::timeout(limit * 10, fetched(&*source))
        .await
        .unwrap_or_else(|_| panic!("not stopped after {:?}", started.elapsed()));
    let fault = answer.expect_err("the answer never comes");
    assert!(fault.contains("deadline"), "{fault}");
    assert!(started.elapsed() < limit * 5, "{:?}", started.elapsed());
    assert!(server.seen().is_empty(), "the request never left");
}

/// **A component that runs while a request it sent is in flight is stopped
/// at its deadline** (#2694). It hands a request over, which the server
/// holds an hour, and spins without waiting on it. A deadline that left
/// out every stretch with a request in flight counted none of the spin
/// until the head timed out, 30 s on.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_running_beside_its_request_in_flight_is_stopped_at_its_deadline() {
    let limit = Duration::from_secs(1);
    let server = Server::start().await;
    let source = build_limited(
        &server.url,
        serde_json::json!({
            "fetch": format!("{}/hold/3600000", server.url),
            "spin_beside": "in_flight",
        }),
        knobas_wasm_host::limits::Limits {
            deadline: limit,
            ..knobas_wasm_host::limits::Limits::default()
        },
    );
    let started = Instant::now();
    let answer = tokio::time::timeout(limit * 10, fetched(&*source))
        .await
        .unwrap_or_else(|_| panic!("not stopped after {:?}", started.elapsed()));
    let fault = answer.expect_err("a spin never answers");
    assert!(fault.contains("deadline"), "{fault}");
    assert!(started.elapsed() < limit * 5, "{:?}", started.elapsed());
    assert_eq!(server.seen().len(), 1, "the request left");
}

/// **A component that runs after a read of a body found nothing is stopped
/// at its deadline** (#2694). The server sends the head and holds the body
/// an hour; the component reads the body once without blocking, which
/// finds nothing, and spins without reading it again. That read opened a
/// wait on knobas that only a later read closed, so a deadline that left
/// out open waits never counted the spin, and with no later read the
/// stall timer never fired either.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_running_after_a_body_read_found_nothing_is_stopped_at_its_deadline() {
    let limit = Duration::from_secs(1);
    let server = Server::start().await;
    let source = build_limited(
        &server.url,
        serde_json::json!({
            "fetch": format!("{}/stall/3600000", server.url),
            "spin_beside": "read_pending",
        }),
        knobas_wasm_host::limits::Limits {
            deadline: limit,
            ..knobas_wasm_host::limits::Limits::default()
        },
    );
    let started = Instant::now();
    let answer = tokio::time::timeout(limit * 10, fetched(&*source))
        .await
        .unwrap_or_else(|_| panic!("not stopped after {:?}", started.elapsed()));
    let fault = answer.expect_err("a spin never answers");
    assert!(fault.contains("deadline"), "{fault}");
    assert!(started.elapsed() < limit * 5, "{:?}", started.elapsed());
}

/// **A component that sleeps after a body read found nothing is stopped at
/// its deadline** (#2694). As above, but after the read it sleeps an hour
/// on a timer of its own, with a between-bytes timeout of half a second
/// asked for that body. The read's wait on knobas ends at that gap, though
/// nothing reads the body again to close it; a wait left open until the
/// next read left that sleep out, and nothing stopped the call for the
/// hour.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_sleeping_after_a_body_read_found_nothing_is_stopped_at_its_deadline() {
    let limit = Duration::from_secs(1);
    let server = Server::start().await;
    let source = build_limited(
        &server.url,
        serde_json::json!({
            "fetch": format!("{}/stall/3600000", server.url),
            "spin_beside": "read_pending_sleep",
        }),
        knobas_wasm_host::limits::Limits {
            deadline: limit,
            ..knobas_wasm_host::limits::Limits::default()
        },
    );
    let started = Instant::now();
    let answer = tokio::time::timeout(limit * 10, fetched(&*source))
        .await
        .unwrap_or_else(|_| panic!("not stopped after {:?}", started.elapsed()));
    let fault = answer.expect_err("a sleep of an hour never answers");
    assert!(fault.contains("deadline"), "{fault}");
    assert!(started.elapsed() < limit * 5, "{:?}", started.elapsed());
}

/// **A request the server never answers ends at the built-ins' per-request
/// timeout, and the component sees the fault** (#2656). The call's deadline
/// no longer counts the time a request is in flight, so this is what ends
/// one: 30 s (`knobas_http::HttpConfig::default().request_timeout`), with
/// no timeout of the component's own, against a server that holds it an
/// hour.
///
/// On tokio's paused clock, kept from jumping while the request travels, as
/// in [`a_request_the_server_holds_for_25_s_is_answered`]; then let jump
/// only to a millisecond past the timeout.
#[tokio::test(start_paused = true)]
async fn a_request_the_server_never_answers_ends_at_the_per_request_timeout() {
    let per_request = knobas_http::HttpConfig::default().request_timeout;
    let server = Server::start().await;
    let source = build(
        &server.url,
        serde_json::json!({ "fetch": format!("{}/hold/3600000", server.url) }),
    );
    let done = std::sync::atomic::AtomicBool::new(false);
    let started = tokio::time::Instant::now();
    let call = async {
        let answer = fetched(&*source).await;
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        (answer, started.elapsed())
    };
    let clock = async {
        let real = Instant::now();
        while server.seen().is_empty() {
            assert!(
                real.elapsed() < Duration::from_secs(20),
                "the request never came"
            );
            tokio::task::yield_now().await;
        }
        tokio::time::sleep_until(started + per_request + Duration::from_millis(1)).await;
        let real = Instant::now();
        while !done.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(
                real.elapsed() < Duration::from_secs(20),
                "the fault never came"
            );
            tokio::task::yield_now().await;
        }
    };
    let ((answer, took), ()) = tokio::join!(call, clock);
    let fault = answer.expect_err("an hour's hold is not waited out");
    assert!(fault.contains("ConnectionReadTimeout"), "{fault}");
    assert!(
        took >= per_request && took < per_request + Duration::from_secs(1),
        "ended after {took:?}"
    );
}

// -- the built-ins' connection handling (#2657) ---------------------------------

/// **A read the server hung up on is sent once more** (#2657), as a
/// built-in's is (#1818): the first `GET` reaches the server, which closes
/// the connection without answering, as a keep-alive connection its idle
/// timeout closed looks; the host sends it again, and the component reads
/// the second answer.
#[tokio::test]
async fn a_read_the_server_hung_up_on_is_sent_once_more() {
    let server = Server::start().await;
    let source = build(
        &server.url,
        serde_json::json!({ "fetch": format!("{}/hangup", server.url) }),
    );
    let answer = fetched(&*source).await.expect("the second answer");
    assert_eq!(answer["hops"][0]["body"], "again", "{answer}");
    let seen = server.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(seen.iter().all(|s| s.method == "GET"), "{seen:?}");
}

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
