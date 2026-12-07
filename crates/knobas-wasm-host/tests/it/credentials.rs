//! The credentials family (spec #2638): the credential spelled where the
//! server wants it (#2662), what a component learns of the credential and
//! why it offers a write less (#2663), and the component that signs in its
//! own way with the `credential` permission (#2664). Tested at the SPI over
//! the fixture, with the stand-in servers of `network.rs`.

use knobas_source::instance::{Account, SourceInstance};
use knobas_source::{AuthMethod, Source, SourceError};
use knobas_wasm_host::WasmAdapter;
use knobas_wasm_host::permission::Permission;

use crate::limits::logged;
use crate::network::{PASSWORD, Server, TOKEN, hosts, instance};

fn built(adapter: &WasmAdapter, patterns: &[&str], instance: SourceInstance) -> Box<dyn Source> {
    match adapter.clone().with_hosts(hosts(patterns)).build(instance) {
        Ok(source) => source,
        Err(e) => panic!("the fixture must build: {e:?}"),
    }
}

fn fixture() -> WasmAdapter {
    knobas_wasm_host::load_fixture()
}

/// A token source of `server` that fetches `path` there, its credential
/// spelled as `spelling` says.
fn spelled(
    adapter: &WasmAdapter,
    server: &Server,
    path: &str,
    spelling: serde_json::Value,
) -> Box<dyn Source> {
    built(
        adapter,
        &["{base_url}"],
        instance(
            &server.url,
            AuthMethod::Pat,
            serde_json::json!({
                "fetch": format!("{}{path}", server.url),
                "credential_spelling": spelling,
            }),
        ),
    )
}

/// Everything the component answered, `Ok` or `Err`, as one text.
async fn answer(source: &dyn Source) -> (bool, String) {
    match source.test_connection().await {
        Ok(info) => (true, format!("{info:?}")),
        Err(error) => (false, format!("{error:?}")),
    }
}

/// `base64(":tok-1203-quayside-7f3a")`, the empty username's pair.
const EMPTY_USER_PAIR: &str = "OnRvay0xMjAzLXF1YXlzaWRlLTdmM2E=";

// -- #2662: the credential where the server wants it -----------------------

#[tokio::test]
async fn the_credential_reaches_the_instance_as_each_spelling_declares() {
    let server = Server::start(None).await;
    let scheme = spelled(
        &fixture(),
        &server,
        "/scheme",
        serde_json::json!({"scheme": "Token"}),
    );
    let basic = spelled(
        &fixture(),
        &server,
        "/basic",
        serde_json::json!({"basic": ""}),
    );
    let header = spelled(
        &fixture(),
        &server,
        "/header",
        serde_json::json!({"header": "X-Api-Key"}),
    );
    let query = spelled(
        &fixture(),
        &server,
        "/query",
        serde_json::json!({"query": "api_key"}),
    );
    for source in [&scheme, &basic, &header, &query] {
        let (ok, text) = answer(&**source).await;
        assert!(ok, "{text}");
        assert!(
            !text.contains(TOKEN) && !text.contains(EMPTY_USER_PAIR),
            "{text}"
        );
    }
    let seen = server.seen();
    let at = |path: &str| {
        seen.iter()
            .find(|s| s.path.starts_with(path))
            .unwrap_or_else(|| panic!("nothing reached {path}: {seen:?}"))
    };
    assert_eq!(
        at("/scheme").header("authorization"),
        Some(format!("Token {TOKEN}").as_str())
    );
    assert_eq!(
        at("/basic").header("authorization"),
        Some(format!("Basic {EMPTY_USER_PAIR}").as_str())
    );
    assert_eq!(at("/header").header("x-api-key"), Some(TOKEN));
    assert_eq!(at("/header").header("authorization"), None);
    assert_eq!(at("/query").path, format!("/query?api_key={TOKEN}"));
    assert_eq!(at("/query").header("authorization"), None);
}

#[tokio::test]
async fn a_spelled_credential_goes_only_to_the_source_s_own_origin() {
    let elsewhere = Server::start(None).await;
    let server = Server::start(None).await;
    for spelling in [
        serde_json::json!({"header": "X-Api-Key"}),
        serde_json::json!({"query": "api_key"}),
    ] {
        let source = built(
            &fixture(),
            &["{base_url}", "{mirror}"],
            instance(
                &server.url,
                AuthMethod::Pat,
                serde_json::json!({
                    "fetch": format!("{}/data", elsewhere.url),
                    "mirror": elsewhere.url,
                    "credential_spelling": spelling,
                }),
            ),
        );
        let (ok, text) = answer(&*source).await;
        assert!(ok, "{text}");
    }
    assert_eq!(elsewhere.seen().len(), 2, "{:?}", elsewhere.seen());
    for seen in elsewhere.seen() {
        assert_eq!(seen.path, "/data");
        assert_eq!(seen.header("x-api-key"), None);
        assert_eq!(seen.header("authorization"), None);
    }
}

/// The server echoes the address it was asked for, secret and all: the
/// component reads it redacted, and no host log line holds it.
#[tokio::test]
async fn a_secret_in_the_address_is_in_nothing_the_component_or_the_log_holds() {
    let lines = logged();
    let server = Server::start(None).await;
    let source = spelled(
        &fixture(),
        &server,
        "/whoami",
        serde_json::json!({"query": "api_key"}),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    assert!(
        text.contains("request: /whoami?api_key=[redacted]"),
        "{text}"
    );
    assert!(!text.contains(TOKEN), "{text}");
    // A request that fails: reqwest's error names the address it was sent
    // to, which the host logs.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let gone = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let failing = built(
        &fixture(),
        &["{base_url}"],
        instance(
            &gone,
            AuthMethod::Pat,
            serde_json::json!({
                "fetch": format!("{gone}/whoami"),
                "credential_spelling": {"query": "api_key"},
            }),
        ),
    );
    let (ok, error) = answer(&*failing).await;
    assert!(!ok, "{error}");
    assert!(!error.contains(TOKEN), "{error}");
    let lines = lines.lock().unwrap();
    assert!(
        lines
            .iter()
            .any(|(source, line)| source == "surveys" && line.contains("request failed")),
        "the failed request is logged: {lines:?}"
    );
    for (_, line) in lines.iter() {
        assert!(!line.contains(TOKEN), "{line}");
    }
}

#[tokio::test]
async fn a_component_s_own_authorization_is_removed_whatever_the_spelling() {
    let server = Server::start(None).await;
    let source = built(
        &fixture(),
        &["{base_url}"],
        instance(
            &server.url,
            AuthMethod::Pat,
            serde_json::json!({
                "fetch": format!("{}/whoami", server.url),
                "credential_spelling": {"header": "X-Api-Key"},
                "own_authorization": "Bearer the-component-s-own",
            }),
        ),
    );
    let (ok, text) = answer(&*source).await;
    assert!(ok, "{text}");
    assert_eq!(server.seen()[0].header("authorization"), None);
    assert_eq!(server.seen()[0].header("x-api-key"), Some(TOKEN));
}

#[test]
fn a_malformed_spelling_fails_the_build_naming_it() {
    let built = fixture().build(instance(
        "https://surveys.example",
        AuthMethod::Pat,
        serde_json::json!({ "credential_spelling": {"header": "User-Agent"} }),
    ));
    let Err(error) = built else {
        panic!("a spelling in a header the host sets must not build");
    };
    assert!(
        error
            .to_string()
            .contains("credential_spelling: the header \"User-Agent\""),
        "{error}"
    );
}

// -- #2663: what is set, and why a write is not offered --------------------

fn with_account(mut instance: SourceInstance) -> SourceInstance {
    instance.account = Some(Account {
        username: "harbourmaster".into(),
        password: PASSWORD.into(),
    });
    instance
}

// -- #2664: a component that signs in its own way --------------------------

/// A source of `server` that signs in at `/token` and fetches `/whoami`
/// with the pass, with an account and a token of the host's.
fn signing_in(
    adapter: &WasmAdapter,
    server: &Server,
    token_at: &str,
    extra: serde_json::Value,
) -> Box<dyn Source> {
    let mut config = serde_json::json!({
        "sign_in": format!("{token_at}/token"),
        "fetch": format!("{}/whoami", server.url),
    });
    for (key, value) in extra.as_object().unwrap() {
        config[key] = value.clone();
    }
    built(
        adapter,
        &["{base_url}"],
        with_account(instance(&server.url, AuthMethod::Pat, config)),
    )
}

#[tokio::test]
async fn without_the_permission_the_credential_is_refused_in_words() {
    let server = Server::start(None).await;
    let source = signing_in(&fixture(), &server, &server.url, serde_json::json!({}));
    let refused = source.test_connection().await;
    let Err(SourceError::Protocol { message, .. }) = &refused else {
        panic!("a refusal the component reads: {refused:?}");
    };
    assert!(
        message.contains("does not hold the \"credential\" permission"),
        "{message}"
    );
    assert!(server.seen().is_empty(), "{:?}", server.seen());
}

#[tokio::test]
async fn with_the_permission_the_allowlist_still_decides_where_a_request_goes() {
    let server = Server::start(None).await;
    let undeclared = Server::start(None).await;
    let adapter = fixture().with_permissions(vec![Permission::Credential]);
    let source = signing_in(&adapter, &server, &undeclared.url, serde_json::json!({}));
    let refused = source.test_connection().await;
    assert!(
        matches!(&refused, Err(SourceError::Unreachable(text)) if text.contains("ConnectionRefused")),
        "{refused:?}"
    );
    assert!(undeclared.seen().is_empty());
}

#[tokio::test]
async fn with_the_permission_the_redactor_still_covers_what_the_host_sees() {
    let lines = logged();
    let server = Server::start(None).await;
    let adapter = fixture().with_permissions(vec![Permission::Credential]);
    let source = signing_in(
        &adapter,
        &server,
        &server.url,
        serde_json::json!({ "log_revealed": true }),
    );
    let info = source.test_connection().await.expect("signed in");
    let lines = lines.lock().unwrap();
    let signing = lines
        .iter()
        .find(|(_, line)| line.contains("signing in as harbourmaster"))
        .unwrap_or_else(|| panic!("the component's line: {lines:?}"));
    assert!(signing.1.contains("with [redacted]"), "{}", signing.1);
    for (_, line) in lines.iter() {
        assert!(!line.contains(PASSWORD) && !line.contains(TOKEN), "{line}");
    }
    let text = format!("{info:?}");
    assert!(!text.contains(TOKEN), "{text}");
}
