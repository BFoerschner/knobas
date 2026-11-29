//! The sandbox's way out (#1203), tested at the SPI: a `dyn Source` over the
//! fixture component, whose `test_connection` fetches what its config names
//! and answers everything it was handed. Local HTTP servers stand in for the
//! instance and the other hosts, and record what reached them.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source, SourceError};
use knobas_wasm_host::allow::HostPattern;
use knobas_wasm_host::limits::Limits;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(crate) const TOKEN: &str = "tok-1203-quayside-7f3a";
pub(crate) const PASSWORD: &str = "pw-1203-harbour-c41d";
/// The pass the stand-in's `/token` hands a sign-in (#2664).
pub(crate) const PASS: &str = "pass-2664-gangway-91be";

/// One request a server saw: its path, its headers (lower-cased names) and
/// when it arrived.
#[derive(Debug, Clone)]
pub(crate) struct Seen {
    pub(crate) path: String,
    pub(crate) headers: Vec<(String, String)>,
    at: std::time::Instant,
}

impl Seen {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// A local HTTP/1.1 server. `/redirect` answers 302 to `redirect_to`;
/// `/token` answers a password grant with `{"access_token": "`[`PASS`]`"}`
/// (#2664); every other path echoes the request's path and headers back, in
/// the body and in one `x-echo-authorization` header, as a careless server
/// would.
pub(crate) struct Server {
    pub(crate) url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Server {
    pub(crate) async fn start(redirect_to: Option<String>) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        // The port stays bound for the rest of the test process: the rate
        // limit is process-wide and keyed by origin (#1630), and a later
        // server handed this port would inherit what this one's quota spent.
        std::mem::forget(listener.try_clone().unwrap());
        listener.set_nonblocking(true).unwrap();
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let log = Arc::clone(&log);
                let redirect_to = redirect_to.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        match socket.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let text = String::from_utf8_lossy(&buf).into_owned();
                    let mut lines = text.split("\r\n");
                    let path = lines
                        .next()
                        .and_then(|l| l.split(' ').nth(1))
                        .unwrap_or("/")
                        .to_owned();
                    let headers: Vec<(String, String)> = lines
                        .take_while(|l| !l.is_empty())
                        .filter_map(|l| l.split_once(':'))
                        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
                        .collect();
                    let seen = Seen {
                        path,
                        headers,
                        at: std::time::Instant::now(),
                    };
                    log.lock().unwrap().push(seen.clone());
                    let response = match (&*seen.path, &redirect_to) {
                        ("/redirect", Some(to)) => format!(
                            "HTTP/1.1 302 Found\r\nlocation: {to}\r\ncontent-length: 0\r\n\
                             connection: close\r\n\r\n"
                        ),
                        ("/token", _) => {
                            let body = format!("{{\"access_token\": \"{PASS}\"}}");
                            format!(
                                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                                 content-length: {}\r\nconnection: close\r\n\r\n{body}",
                                body.len()
                            )
                        }
                        _ => {
                            let body: String = std::iter::once(format!("request: {}\n", seen.path))
                                .chain(seen.headers.iter().map(|(n, v)| format!("{n}: {v}\n")))
                                .collect();
                            let auth = seen.header("authorization").unwrap_or("none");
                            format!(
                                "HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\n\
                                 x-echo-authorization: {auth}\r\ncontent-length: {}\r\n\
                                 connection: close\r\n\r\n{body}",
                                body.len()
                            )
                        }
                    };
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.shutdown().await;
                    // The client hangs up once it has read the answer (it
                    // was told `connection: close`): only then is nothing of
                    // the exchange left on the wire.
                    while socket.read(&mut chunk).await.is_ok_and(|read| read > 0) {}
                });
            }
        });
        Self { url, seen }
    }

    pub(crate) fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// When each request for `path` arrived, in order.
    fn arrivals(&self, path: &str) -> Vec<std::time::Instant> {
        self.seen()
            .iter()
            .filter(|seen| seen.path == path)
            .map(|seen| seen.at)
            .collect()
    }
}

pub(crate) fn hosts(entries: &[&str]) -> Vec<HostPattern> {
    entries
        .iter()
        .map(|e| HostPattern::parse(e).unwrap())
        .collect()
}

pub(crate) fn instance(
    base_url: &str,
    auth: AuthMethod,
    config: serde_json::Value,
) -> SourceInstance {
    SourceInstance {
        id: "surveys".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour surveys".to_owned(),
        base_url: base_url.to_owned(),
        auth: Some(auth),
        secret: Some(
            if auth == AuthMethod::UserPassword {
                PASSWORD
            } else {
                TOKEN
            }
            .to_owned(),
        ),
        account: None,
        config,
    }
}

fn build(patterns: &[&str], instance: SourceInstance) -> Box<dyn Source> {
    match knobas_wasm_host::load_fixture()
        .with_hosts(hosts(patterns))
        .build(instance)
    {
        Ok(source) => source,
        Err(e) => panic!("the fixture must build: {e:?}"),
    }
}

/// Everything the component answered, `Ok` or `Err`, as one text.
async fn answer(source: &dyn Source) -> (bool, String) {
    match source.test_connection().await {
        Ok(info) => (true, format!("{info:?}")),
        Err(error) => (false, format!("{error:?}")),
    }
}

#[tokio::test]
async fn a_request_to_an_undeclared_host_is_refused_before_it_leaves() {
    let instance_server = Server::start(None).await;
    let other = Server::start(None).await;
    let source = build(
        &["{base_url}"],
        instance(
            &instance_server.url,
            AuthMethod::Pat,
            serde_json::json!({ "fetch": format!("{}/data", other.url) }),
        ),
    );
    let error = source.test_connection().await.unwrap_err();
    assert!(
        matches!(&error, SourceError::Unreachable(text) if text.contains("ConnectionRefused")),
        "{error:?}"
    );
    assert!(other.seen().is_empty(), "{:?}", other.seen());
}

#[tokio::test]
async fn a_redirect_to_an_undeclared_host_is_refused() {
    let elsewhere = Server::start(None).await;
    let instance_server = Server::start(Some(format!("{}/landing", elsewhere.url))).await;
    let source = build(
        &["{base_url}"],
        instance(
            &instance_server.url,
            AuthMethod::Pat,
            serde_json::json!({ "fetch": format!("{}/redirect", instance_server.url) }),
        ),
    );
    let (ok, text) = answer(&*source).await;
    assert!(!ok && text.contains("ConnectionRefused"), "{text}");
    assert_eq!(instance_server.seen().len(), 1);
    assert!(elsewhere.seen().is_empty(), "{:?}", elsewhere.seen());
}

#[tokio::test]
async fn a_declared_host_that_is_not_the_instance_gets_no_credential() {
    let mirror = Server::start(None).await;
    let instance_server = Server::start(Some(format!("{}/landing", mirror.url))).await;
    let source = build(
        &["{base_url}", "{mirror}"],
        instance(
            &instance_server.url,
            AuthMethod::Pat,
            serde_json::json!({
                "fetch": format!("{}/redirect", instance_server.url),
                "mirror": mirror.url,
            }),
        ),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    let at_instance = instance_server.seen();
    assert_eq!(
        at_instance[0].header("authorization"),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    let at_mirror = mirror.seen();
    assert_eq!(at_mirror.len(), 1, "{at_mirror:?}");
    assert_eq!(at_mirror[0].path, "/landing");
    assert_eq!(at_mirror[0].header("authorization"), None);
}

#[tokio::test]
async fn a_header_token_reaches_the_instance_and_never_the_component() {
    let server = Server::start(None).await;
    let source = build(
        &["{base_url}"],
        instance(
            &server.url,
            AuthMethod::Pat,
            serde_json::json!({ "fetch": format!("{}/whoami", server.url) }),
        ),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    assert_eq!(
        server.seen()[0].header("authorization"),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    // The server echoed it in its body and a header; the component saw neither.
    assert!(text.contains("[redacted]"), "{text}");
    assert!(!text.contains(TOKEN), "{text}");
    assert!(!text.contains("x-echo-authorization"), "{text}");
}

#[tokio::test]
async fn basic_auth_reaches_the_instance_and_never_the_component() {
    let server = Server::start(None).await;
    let source = build(
        &["{base_url}"],
        instance(
            &server.url,
            AuthMethod::UserPassword,
            serde_json::json!({
                "fetch": format!("{}/whoami", server.url),
                "username": "harbourmaster",
            }),
        ),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    // base64("harbourmaster:pw-1203-harbour-c41d"), from `base64(1)`.
    let basic = "aGFyYm91cm1hc3Rlcjpwdy0xMjAzLWhhcmJvdXItYzQxZA==";
    assert_eq!(
        server.seen()[0].header("authorization"),
        Some(format!("Basic {basic}").as_str())
    );
    assert!(!text.contains(PASSWORD) && !text.contains(basic), "{text}");
}

/// The battery-level witness: whatever the component is handed (its
/// instance record and config, a response from the instance that echoes the
/// request, a refusal), the secret is in none of it, though the instance
/// did receive it.
#[tokio::test]
async fn the_secret_is_in_nothing_the_component_receives() {
    let elsewhere = Server::start(None).await;
    let server = Server::start(None).await;
    for fetch in [
        format!("{}/whoami", server.url),
        format!("{}/data", elsewhere.url),
    ] {
        let source = build(
            &["{base_url}"],
            instance(
                &server.url,
                AuthMethod::Pat,
                serde_json::json!({ "fetch": fetch }),
            ),
        );
        let (_, text) = answer(&*source).await;
        assert!(
            text.contains("instance"),
            "the fixture answers its instance: {text}"
        );
        assert!(!text.contains(TOKEN), "{text}");
        let descriptor = serde_json::to_string(&source.descriptor()).unwrap();
        assert!(!descriptor.contains(TOKEN), "{descriptor}");
    }
    assert!(
        server
            .seen()
            .iter()
            .any(|s| s.header("authorization").is_some_and(|a| a.contains(TOKEN)))
    );
}

/// The port a local server listens on.
fn port(server: &Server) -> u16 {
    server.url.rsplit(':').next().unwrap().parse().unwrap()
}

/// A source whose only reach is `entries`, fetching `fetch`, its address
/// somewhere no test listens.
fn fetching(entries: &[&str], fetch: &str, config: serde_json::Value) -> Box<dyn Source> {
    let mut config = config;
    config["fetch"] = serde_json::json!(fetch);
    build(
        entries,
        instance("https://instance.invalid", AuthMethod::Pat, config),
    )
}

const LOOPBACK: std::net::IpAddr = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
/// A public address (Cloudflare's resolver). No test connects to it: a
/// request to a name that answers it is carried by a test's proxy, or
/// refused for a second answer. (A documentation address is not public to
/// the guard, #1641.)
const PUBLIC: std::net::IpAddr = std::net::IpAddr::V4(std::net::Ipv4Addr::new(1, 1, 1, 1));

/// DNS rebinding (#1244): a name the manifest fixed, which its owner points
/// at the reader's own machine, is refused before a socket opens.
#[tokio::test]
async fn a_fixed_host_that_resolves_to_loopback_is_refused_and_nothing_reaches_it() {
    let local = Server::start(None).await;
    knobas_wasm_host::fake_dns("rebound-1244.test", &[LOOPBACK]);
    let source = fetching(
        &[&format!("rebound-1244.test:{}", port(&local))],
        &format!("http://rebound-1244.test:{}/data", port(&local)),
        serde_json::json!({}),
    );
    let (ok, text) = answer(&*source).await;
    assert!(!ok && text.contains("ConnectionRefused"), "{text}");
    assert!(local.seen().is_empty(), "{:?}", local.seen());
}

/// Every answer counts, not the first: a name that resolves to a public
/// address and to loopback is refused whole.
#[tokio::test]
async fn a_fixed_host_with_one_public_and_one_loopback_answer_is_refused() {
    let local = Server::start(None).await;
    knobas_wasm_host::fake_dns("split-1244.test", &[PUBLIC, LOOPBACK]);
    let source = fetching(
        &[&format!("split-1244.test:{}", port(&local))],
        &format!("http://split-1244.test:{}/data", port(&local)),
        serde_json::json!({}),
    );
    let (ok, text) = answer(&*source).await;
    assert!(!ok && text.contains("ConnectionRefused"), "{text}");
    assert!(local.seen().is_empty(), "{:?}", local.seen());
}

/// The same through the system's own lookup, not `fake_dns`: `localhost.`
/// is a name other than `localhost`, and resolves to loopback.
#[tokio::test]
async fn a_fixed_name_the_system_resolves_to_loopback_is_refused() {
    let local = Server::start(None).await;
    let entry = format!("localhost.:{}", port(&local));
    let source = fetching(
        &[&entry],
        &format!("http://{entry}/data"),
        serde_json::json!({}),
    );
    let (ok, text) = answer(&*source).await;
    assert!(!ok && text.contains("ConnectionRefused"), "{text}");
    assert!(local.seen().is_empty(), "{:?}", local.seen());
}

/// The control for the refusals above: the same name, resolving the same way,
/// reaches the server when the reader typed it (a template's value).
#[tokio::test]
async fn a_templated_host_that_resolves_to_loopback_still_works() {
    let local = Server::start(None).await;
    knobas_wasm_host::fake_dns("typed-1244.test", &[LOOPBACK]);
    let url = format!("http://typed-1244.test:{}", port(&local));
    let source = fetching(
        &["{mirror}"],
        &format!("{url}/data"),
        serde_json::json!({ "mirror": url }),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    assert_eq!(local.seen().len(), 1, "{:?}", local.seen());
}

/// The source's own address is one the reader typed, local or not.
#[tokio::test]
async fn a_base_url_on_loopback_still_works() {
    let local = Server::start(None).await;
    let source = build(
        &["{base_url}"],
        instance(
            &local.url,
            AuthMethod::Pat,
            serde_json::json!({ "fetch": format!("{}/data", local.url) }),
        ),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    assert_eq!(local.seen().len(), 1, "{:?}", local.seen());
}

/// The manifest's author wrote the local address itself: the install list
/// showed it to the reader.
#[tokio::test]
async fn a_fixed_loopback_address_or_localhost_still_works() {
    let local = Server::start(None).await;
    for host in ["127.0.0.1", "localhost"] {
        let entry = format!("{host}:{}", port(&local));
        let source = fetching(
            &[&entry],
            &format!("http://{entry}/data"),
            serde_json::json!({}),
        );
        let (ok, text) = answer(&*source).await;
        assert!(ok, "{host}: {text}");
    }
    assert_eq!(local.seen().len(), 2, "{:?}", local.seen());
}

/// A system proxy on the reader's machine (#1283): it records the request
/// line of each request it carries, and forwards every one to `to`, as a
/// proxy that resolves the request's name to that address would. It reads
/// only up to the end of the request line; the rest is copied through.
struct Proxy {
    url: String,
    carried: Arc<Mutex<Vec<String>>>,
}

impl Proxy {
    async fn start(to: &Server) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let to = to.url.trim_start_matches("http://").to_owned();
        let carried = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&carried);
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let log = Arc::clone(&log);
                let to = to.clone();
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut chunk = [0u8; 4096];
                    while !head.windows(2).any(|w| w == b"\r\n") {
                        match socket.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => head.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let text = String::from_utf8_lossy(&head);
                    log.lock()
                        .unwrap()
                        .push(text.split("\r\n").next().unwrap_or_default().to_owned());
                    let mut upstream = tokio::net::TcpStream::connect(&to).await.unwrap();
                    upstream.write_all(&head).await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut socket, &mut upstream).await;
                });
            }
        });
        Self { url, carried }
    }

    fn carried(&self) -> Vec<String> {
        self.carried.lock().unwrap().clone()
    }
}

/// Through a system proxy the proxy resolves the name, so the transport's
/// guard never sees it: the name is checked before the request is handed
/// over, and the reader's own machine is not reached by way of the proxy.
#[tokio::test]
async fn a_fixed_host_that_resolves_to_loopback_is_refused_through_a_proxy() {
    let local = Server::start(None).await;
    let proxy = Proxy::start(&local).await;
    knobas_wasm_host::fake_dns("proxied-1283.test", &[LOOPBACK]);
    knobas_wasm_host::fake_proxy("proxied-1283.test", &proxy.url);
    let source = fetching(
        &[&format!("proxied-1283.test:{}", port(&local))],
        &format!("http://proxied-1283.test:{}/data", port(&local)),
        serde_json::json!({}),
    );
    let (ok, text) = answer(&*source).await;
    assert!(!ok && text.contains("ConnectionRefused"), "{text}");
    assert!(proxy.carried().is_empty(), "{:?}", proxy.carried());
    assert!(local.seen().is_empty(), "{:?}", local.seen());
}

/// A fixed host that resolves to a public address still goes through the
/// proxy, not around it: a reader whose only way out is the proxy keeps it.
#[tokio::test]
async fn a_fixed_public_host_still_goes_through_the_proxy() {
    let local = Server::start(None).await;
    let proxy = Proxy::start(&local).await;
    knobas_wasm_host::fake_dns("public-1283.test", &[PUBLIC]);
    knobas_wasm_host::fake_proxy("public-1283.test", &proxy.url);
    let source = fetching(
        &["public-1283.test"],
        "http://public-1283.test/data",
        serde_json::json!({}),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    assert_eq!(
        proxy.carried(),
        ["GET http://public-1283.test/data HTTP/1.1"]
    );
}

/// The NAT64 well-known prefix (`64:ff9b::/96`, RFC 6052) carries an IPv4
/// address in its last 32 bits, and a dual-stack network's NAT64 gateway
/// connects to that address: `64:ff9b::a00:1` is `10.0.0.1`. A fixed name
/// whose owner answers it is refused like the private address itself
/// (#1641). Through a proxy, so a request the guard let through is seen
/// arriving.
#[tokio::test]
async fn a_fixed_host_that_resolves_to_the_nat64_form_of_a_private_address_is_refused() {
    let local = Server::start(None).await;
    let proxy = Proxy::start(&local).await;
    let nat64: std::net::IpAddr = "64:ff9b::a00:1".parse().unwrap();
    knobas_wasm_host::fake_dns("nat64-1641.test", &[nat64]);
    knobas_wasm_host::fake_proxy("nat64-1641.test", &proxy.url);
    let source = fetching(
        &["nat64-1641.test"],
        "http://nat64-1641.test/data",
        serde_json::json!({}),
    );
    let (ok, text) = answer(&*source).await;
    assert!(!ok && text.contains("ConnectionRefused"), "{text}");
    assert!(proxy.carried().is_empty(), "{:?}", proxy.carried());
    assert!(local.seen().is_empty(), "{:?}", local.seen());
}

/// The control: the NAT64 form of a public address (`1.1.1.1`) is public,
/// and goes through the proxy.
#[tokio::test]
async fn a_fixed_host_that_resolves_to_the_nat64_form_of_a_public_address_goes_through() {
    let local = Server::start(None).await;
    let proxy = Proxy::start(&local).await;
    let nat64: std::net::IpAddr = "64:ff9b::101:101".parse().unwrap();
    knobas_wasm_host::fake_dns("nat64-public-1641.test", &[nat64]);
    knobas_wasm_host::fake_proxy("nat64-public-1641.test", &proxy.url);
    let source = fetching(
        &["nat64-public-1641.test"],
        "http://nat64-public-1641.test/data",
        serde_json::json!({}),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    assert_eq!(
        proxy.carried(),
        ["GET http://nat64-public-1641.test/data HTTP/1.1"]
    );
}

/// A network whose only way out is the proxy may answer no name to the
/// reader's machine: a fixed host knobas cannot resolve is handed to the
/// proxy, which can. (`.invalid` never resolves, RFC 6761.)
#[tokio::test]
async fn a_fixed_host_knobas_cannot_resolve_still_goes_through_the_proxy() {
    let local = Server::start(None).await;
    let proxy = Proxy::start(&local).await;
    knobas_wasm_host::fake_proxy("unresolved-1283.invalid", &proxy.url);
    let source = fetching(
        &["unresolved-1283.invalid"],
        "http://unresolved-1283.invalid/data",
        serde_json::json!({}),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    assert_eq!(
        proxy.carried(),
        ["GET http://unresolved-1283.invalid/data HTTP/1.1"]
    );
}

/// A template's value is the reader's to point home: it goes through the
/// proxy as before, unchecked.
#[tokio::test]
async fn a_templated_host_that_resolves_to_loopback_goes_through_the_proxy() {
    let local = Server::start(None).await;
    let proxy = Proxy::start(&local).await;
    knobas_wasm_host::fake_dns("typed-1283.test", &[LOOPBACK]);
    knobas_wasm_host::fake_proxy("typed-1283.test", &proxy.url);
    let url = format!("http://typed-1283.test:{}", port(&local));
    let source = fetching(
        &["{mirror}"],
        &format!("{url}/data"),
        serde_json::json!({ "mirror": url }),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    assert_eq!(proxy.carried(), [format!("GET {url}/data HTTP/1.1")]);
    assert_eq!(local.seen().len(), 1, "{:?}", local.seen());
}

/// A network whose DNS drops outside queries never answers the lookup: the
/// wait before the proxy is bounded, not the system's lookup timeout (#1290).
#[tokio::test]
async fn a_fixed_host_whose_lookup_never_answers_reaches_the_proxy_within_the_bound() {
    let local = Server::start(None).await;
    let proxy = Proxy::start(&local).await;
    knobas_wasm_host::fake_dns_hangs("silent-1290.test");
    knobas_wasm_host::fake_proxy("silent-1290.test", &proxy.url);
    let source = fetching(
        &["silent-1290.test"],
        "http://silent-1290.test/data",
        serde_json::json!({}),
    );
    let (ok, text) = tokio::time::timeout(Duration::from_secs(10), answer(&*source))
        .await
        .expect("the request waited on the lookup past the bound");
    assert!(ok, "{text}");
    assert_eq!(
        proxy.carried(),
        ["GET http://silent-1290.test/data HTTP/1.1"]
    );
}

/// The component's own timeouts do not shorten the lookup before hand-off: a
/// short first-byte timeout would otherwise time the lookup out and send a
/// name that points home on to the proxy (#1290).
#[tokio::test]
async fn a_short_component_timeout_does_not_cut_the_lookup_before_the_proxy() {
    let local = Server::start(None).await;
    let proxy = Proxy::start(&local).await;
    knobas_wasm_host::fake_dns("slow-1290.test", &[LOOPBACK]);
    knobas_wasm_host::fake_dns_slow("slow-1290.test", Duration::from_millis(300));
    knobas_wasm_host::fake_proxy("slow-1290.test", &proxy.url);
    let source = fetching(
        &["slow-1290.test"],
        "http://slow-1290.test/data",
        serde_json::json!({ "first_byte_ms": 20 }),
    );
    let (ok, text) = answer(&*source).await;
    assert!(!ok && text.contains("ConnectionRefused"), "{text}");
    assert!(proxy.carried().is_empty(), "{:?}", proxy.carried());
    assert!(local.seen().is_empty(), "{:?}", local.seen());
}

/// One refill of the http crate's default quota: five a second.
const REFILL: Duration = Duration::from_millis(200);

/// A source of the fixture at `server`, running its fetch of `path`
/// `times` times in a row.
fn hammering(server: &Server, path: &str, times: u32, limits: Limits) -> Box<dyn Source> {
    let instance = instance(
        &server.url,
        AuthMethod::Pat,
        serde_json::json!({
            "fetch": format!("{}{path}", server.url),
            "fetch_times": times,
        }),
    );
    match knobas_wasm_host::load_fixture()
        .with_hosts(hosts(&["{base_url}"]))
        .with_limits(limits)
        .build(instance)
    {
        Ok(source) => source,
        Err(e) => panic!("the fixture must build: {e:?}"),
    }
}

/// A built-in client for `server` at `per_second` and `burst`.
fn built_in(server: &Server, per_second: u32, burst: u32) -> Arc<knobas_http::HttpClient> {
    Arc::new(
        knobas_http::HttpClient::new(knobas_http::HttpConfig {
            base_url: server.url.clone(),
            requests_per_second: per_second,
            burst,
            ..knobas_http::HttpConfig::default()
        })
        .expect("client"),
    )
}

/// A source of `adapter` at `server`, running its fetch of `path` `times`
/// times in a row, with `extra` laid over its config: the reader's setting
/// for the source's rate, say.
fn paced(
    adapter: knobas_wasm_host::WasmAdapter,
    server: &Server,
    path: &str,
    times: u32,
    extra: serde_json::Value,
) -> Box<dyn Source> {
    let mut config = serde_json::json!({
        "fetch": format!("{}{path}", server.url),
        "fetch_times": times,
    });
    for (key, value) in extra.as_object().expect("an object") {
        config[key] = value.clone();
    }
    match adapter.with_hosts(hosts(&["{base_url}"])).build(instance(
        &server.url,
        AuthMethod::Pat,
        config,
    )) {
        Ok(source) => source,
        Err(e) => panic!("the fixture must build: {e:?}"),
    }
}

/// The fixture built against 1.7.0, which declares no rate of its own.
fn fixture_v1_7() -> knobas_wasm_host::WasmAdapter {
    knobas_wasm_host::WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_7())
        .expect("the 1.7.0 fixture loads")
}

/// When each request for `path` reached `server`, from `started`.
fn since(server: &Server, path: &str, started: std::time::Instant) -> Vec<Duration> {
    server
        .arrivals(path)
        .iter()
        .map(|at| *at - started)
        .collect()
}

/// **A naive adapter that declares no rate is paced at the http crate's
/// defaults** (SPI-5, #1631, #2655).
///
/// Thirty requests as fast as the component can send them, from the 1.7.0
/// fixture, whose descriptor declares no rate: at five a second with a
/// burst of ten, ten reach the instance at once and the other twenty one
/// every 200 ms. Unpaced, all thirty arrive within milliseconds.
///
/// Measured from before the call, never from the first arrival (#1925): no
/// request can be let through before the call starts, so the eleventh
/// arrives at least one refill after it and the thirtieth at least twenty,
/// however late a loaded machine runs any of them. Counted from the first
/// arrival instead, a burst that reached the server late left the eleventh
/// inside a window shorter than a refill, and a correct limiter went red.
#[tokio::test(flavor = "multi_thread")]
async fn an_adapter_that_declares_no_rate_reaches_its_instance_at_five_a_second() {
    let server = Server::start(None).await;
    let source = paced(fixture_v1_7(), &server, "/page", 30, serde_json::json!({}));

    let started = std::time::Instant::now();
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");

    let arrivals = since(&server, "/page", started);
    assert_eq!(arrivals.len(), 30, "every request went, in time");
    assert!(
        arrivals[10] >= REFILL,
        "the eleventh request reached the instance {:?} in: more than the burst of 10 went \
         at once",
        arrivals[10]
    );
    assert!(
        arrivals[29] >= REFILL * 20,
        "twenty past the burst at five a second take four seconds, not {:?}",
        arrivals[29]
    );
}

/// The fixture's own default rate: what its descriptor declares as the
/// `default` of `rate_per_sec` and `rate_burst` (#2655).
const FIXTURE_RATE: (u32, u32) = (8, 4);

/// **With no setting, a source is paced at its descriptor's default**
/// (#2655): the current fixture declares eight a second with a burst of
/// four, so of twelve requests four arrive at once and the fifth one
/// refill (125 ms) after the call began, the twelfth eight refills after.
/// At the http crate's defaults all twelve would have gone at once but two.
#[tokio::test(flavor = "multi_thread")]
async fn a_source_with_no_setting_is_paced_at_its_descriptor_s_default() {
    let (per_second, burst) = FIXTURE_RATE;
    let refill = Duration::from_secs(1) / per_second;
    let server = Server::start(None).await;
    let source = paced(
        knobas_wasm_host::load_fixture(),
        &server,
        "/page",
        12,
        serde_json::json!({}),
    );

    let started = std::time::Instant::now();
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");

    let arrivals = since(&server, "/page", started);
    assert_eq!(arrivals.len(), 12);
    let burst = burst as usize;
    assert!(
        arrivals[burst] >= refill,
        "more than the burst of {burst} went at once: {arrivals:?}"
    );
    assert!(
        arrivals[11] >= refill * (12 - burst as u32),
        "the rest went faster than {per_second} a second: {arrivals:?}"
    );
}

/// **A source set to a higher rate sends at that rate** (#2655): the
/// reader's setting overrides the descriptor's default, as a built-in's
/// does. Set to twenty a second with a burst of five, the 1.7.0 fixture's
/// first five requests go inside one refill interval (50 ms) of the call
/// starting and the sixth no sooner, and the rest arrive at about one a
/// refill: on average under 150 ms apart, where the default of five a
/// second puts them 200 ms apart. The component never sees the two keys:
/// it declares neither, and refuses a config key it does not know.
#[tokio::test(flavor = "multi_thread")]
async fn a_source_set_to_a_higher_rate_sends_at_that_rate() {
    let refill = Duration::from_millis(50);
    let server = Server::start(None).await;
    let source = paced(
        fixture_v1_7(),
        &server,
        "/page",
        16,
        serde_json::json!({ "rate_per_sec": 20, "rate_burst": 5 }),
    );

    let started = std::time::Instant::now();
    let (ok, text) = answer(&*source).await;
    assert!(ok, "the component was handed only its own keys: {text}");

    let arrivals = since(&server, "/page", started);
    assert_eq!(arrivals.len(), 16);
    let in_one_refill = arrivals.iter().filter(|at| **at < refill).count();
    assert!(in_one_refill <= 5, "the burst is five: {arrivals:?}");
    assert!(
        arrivals[5] >= refill,
        "the sixth waited a refill: {arrivals:?}"
    );
    assert!(
        arrivals[15] >= refill * 11,
        "eleven past the burst take eleven refills: {arrivals:?}"
    );
    let rest = (arrivals[15] - arrivals[5]) / 10;
    assert!(
        rest < Duration::from_millis(150),
        "the rest went at {rest:?} apart, not at twenty a second: {arrivals:?}"
    );
}

/// **Two sources on one origin share the limiter, and the stricter quota
/// governs** (#1630, #2655): one set to one a second with a burst of one,
/// alive beside another with no setting, holds the other's requests one a
/// second apart.
#[tokio::test(flavor = "multi_thread")]
async fn two_sources_on_one_origin_share_the_stricter_quota() {
    let server = Server::start(None).await;
    let _strict = paced(
        knobas_wasm_host::load_fixture(),
        &server,
        "/strict",
        1,
        serde_json::json!({ "rate_per_sec": 1, "rate_burst": 1 }),
    );
    let loose = paced(
        knobas_wasm_host::load_fixture(),
        &server,
        "/loose",
        3,
        serde_json::json!({}),
    );

    let (ok, text) = answer(&*loose).await;
    assert!(ok, "{text}");

    let arrivals = server.arrivals("/loose");
    assert_eq!(arrivals.len(), 3);
    let gaps: Vec<Duration> = arrivals.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(
        gaps.iter().all(|gap| *gap >= Duration::from_millis(900)),
        "the stricter source's one a second governs: {gaps:?}"
    );
}

/// **Settings offers the rate for an external source as it does for a
/// built-in** (#2655): the descriptor's `config_schema` carries
/// `rate_per_sec` and `rate_burst`, the fields Jira's and Confluence's
/// carry, so the source's page draws them from it. A component that
/// declares neither has them at the http crate's defaults; one that
/// declares them keeps its own.
#[test]
fn the_descriptor_offers_the_rate_as_a_built_in_s_does() {
    let offered = |adapter: knobas_wasm_host::WasmAdapter| {
        let schema = adapter.template().config_schema;
        let field = |key: &str| {
            let property = &schema["properties"][key];
            (
                property["type"].as_str().map(str::to_owned),
                property["default"].as_u64(),
                property["title"].as_str().map(str::to_owned),
            )
        };
        (field("rate_per_sec"), field("rate_burst"))
    };
    let field = |default: u64, title: &str| {
        (
            Some("integer".to_owned()),
            Some(default),
            Some(title.to_owned()),
        )
    };
    assert_eq!(
        offered(fixture_v1_7()),
        (field(5, "Requests per second"), field(10, "Request burst"))
    );
    let (per_second, burst) = FIXTURE_RATE;
    assert_eq!(
        offered(knobas_wasm_host::load_fixture()),
        (
            field(per_second.into(), "Requests per second"),
            field(burst.into(), "Request burst")
        )
    );
}

/// **The adapter's quota is the instance's, shared with the built-in
/// clients for it** (#1631).
///
/// A built-in client at one a second spends the instance's burst of ten; the
/// adapter's requests that follow wait on the same limiter, one refill
/// apart, rather than on a burst of their own. Gaps between the adapter's
/// own arrivals, not a window from the start, so the time the component
/// takes to start cannot hide an unpaced send or stand in for a paced one.
#[tokio::test(flavor = "multi_thread")]
async fn an_adapter_waits_on_the_burst_a_built_in_client_spent() {
    let server = Server::start(None).await;
    let client = built_in(&server, 1, 10);
    let source = hammering(&server, "/adapter", 3, Limits::default());
    let mut sends = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let client = Arc::clone(&client);
        sends.spawn(async move {
            client
                .send(client.request(knobas_http::Method::GET, "/built-in"))
                .await
                .map(|_| ())
        });
    }
    for sent in sends.join_all().await {
        sent.expect("the built-in client's burst");
    }

    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");

    let adapter = server.arrivals("/adapter");
    assert_eq!(adapter.len(), 3);
    let gaps: Vec<Duration> = adapter.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(
        gaps.iter().all(|gap| *gap >= Duration::from_millis(500)),
        "the adapter's requests went faster than the shared one a second: {gaps:?}"
    );
}

/// **An adapter's sync yields to a person's request for its instance** (the
/// priority lane, 2026-11-13).
///
/// The instance held to two requests a second, its burst spent: the adapter,
/// called in the background lane as a sync run is, waits for the next
/// refill, and a person's request through a built-in client arrives while
/// it waits. The person's goes at the refill and the adapter's at the one
/// after. Two a second, not one: at one, the refill fell on the instant the
/// adapter had waited `BACKGROUND_FLOOR`, which lets it go next, so the
/// order was a race of two timers a few milliseconds apart (2026-11-16).
/// Without the lane the adapter, waiting first, takes the refill.
#[tokio::test(flavor = "multi_thread")]
async fn an_adapters_sync_yields_to_a_persons_request_for_its_instance() {
    let server = Server::start(None).await;
    let client = built_in(&server, 2, 1);
    // Built before the burst is spent: building the component took 1.4 to
    // 1.8 s on a loaded Mac (2026-11-16), so a burst spent before it had
    // refilled by the time the adapter asked, and the adapter's request went
    // at once, with nothing to yield to.
    let source = hammering(&server, "/sync", 1, Limits::default());
    client
        .send(client.request(knobas_http::Method::GET, "/spent"))
        .await
        .expect("the burst");

    let sync =
        async { knobas_http::on_lane(knobas_http::Lane::Background, answer(&*source)).await };
    let person = async {
        // Sent once the adapter is surely waiting on the limiter, before the
        // refill 500 ms after the burst.
        tokio::time::sleep(Duration::from_millis(300)).await;
        client
            .send(client.request(knobas_http::Method::GET, "/person"))
            .await
            .map(|_| ())
    };
    let ((ok, text), sent) = tokio::join!(sync, person);
    assert!(ok, "{text}");
    sent.expect("the person's request");

    let (person, sync) = (server.arrivals("/person"), server.arrivals("/sync"));
    assert_eq!((person.len(), sync.len()), (1, 1));
    assert!(
        person[0] < sync[0],
        "the sync's request went first, {:?} ahead",
        person[0] - sync[0]
    );
}

/// **A send waiting on the limiter does not count against the call's
/// deadline** (#2656, ADR-0065 *The deadline and the other limits*).
///
/// A built-in client for the instance at one a second, alive beside the
/// adapter, holds the shared quota to it: three requests take two seconds,
/// against a deadline of one. The component runs for milliseconds of that,
/// so the call finishes, and every request went one refill apart. Until
/// #2656 the deadline counted the wait and stopped the call at one second.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_waiting_on_the_limiter_past_its_deadline_finishes() {
    const DEADLINE: Duration = Duration::from_secs(1);

    let server = Server::start(None).await;
    let _strict = built_in(&server, 1, 1);
    let source = hammering(
        &server,
        "/slow",
        3,
        Limits {
            deadline: DEADLINE,
            ..Limits::default()
        },
    );

    let started = std::time::Instant::now();
    let (ok, text) = answer(&*source).await;
    let took = started.elapsed();

    assert!(ok, "{text}");
    assert!(took > DEADLINE, "the waits passed the deadline: {took:?}");
    let arrivals = server.arrivals("/slow");
    assert_eq!(arrivals.len(), 3);
    let gaps: Vec<Duration> = arrivals.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(
        gaps.iter().all(|gap| *gap >= Duration::from_millis(900)),
        "paced at one a second: {gaps:?}"
    );
}
