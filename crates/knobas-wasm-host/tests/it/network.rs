//! The sandbox's way out (#1203), tested at the SPI: a `dyn Source` over the
//! fixture component, whose `test_connection` fetches what its config names
//! and answers everything it was handed. Local HTTP servers stand in for the
//! instance and the other hosts, and record what reached them.

use std::sync::{Arc, Mutex};

use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source, SourceError};
use knobas_wasm_host::allow::HostPattern;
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
                    let seen = Seen { path, headers };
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
