//! A wiremock stand-in for Uptime Kuma's `/metrics`.
//!
//! This adapter's contract source is the **real** pinned container
//! (ADR-0013), and `tests/live_kuma.rs` is where the acceptance criteria are
//! measured. This fake exists for one reason: `just check` and CI must stay
//! docker-free (roadmap §3), and the contract battery has to run on every
//! commit.
//!
//! **It serves a recording, not a fiction.** `support/metrics.txt` is what the
//! real Kuma answered on 2026-09-06, trimmed only by whole families -- so the
//! shapes the battery exercises here are the server's own, and the live suite
//! re-asserts them against it. If the two ever disagree, the recording is what
//! is out of date.

// One test module uses this today (`contract.rs`), and it does not call every
// item here -- `Fake::start` and `Fake::serving` are both used, but a helper
// added for the next module would be dead until that module exists. The
// allow is what keeps `clippy --all-targets -- -D warnings` from deciding that
// for us, and it is the same one the Gitea suite's support module carries.
#![allow(dead_code)]

use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// The one API key the fake accepts. Anything else gets Kuma's 401.
pub const KEY: &str = "uk1_recorded-for-the-contract-battery";

/// The recorded document, served verbatim.
pub const METRICS: &str = include_str!("metrics.txt");

/// `Authorization` for an API key, as Kuma takes it: HTTP Basic with an empty
/// username. Spelled out here rather than built with a base64 crate, because
/// what this asserts is that the adapter sends *this exact header* -- a value
/// computed the same way the adapter computes it would agree with the adapter
/// about a scheme neither of them got right.
///
/// `base64(":uk1_recorded-for-the-contract-battery")`.
pub const AUTHORIZATION: &str = "Basic OnVrMV9yZWNvcmRlZC1mb3ItdGhlLWNvbnRyYWN0LWJhdHRlcnk=";

/// A Kuma serving the recording to the right key and a 401 to everything else.
pub struct Fake {
    server: MockServer,
}

impl Fake {
    pub async fn start() -> Self {
        Self::serving(METRICS).await
    }

    /// The same fake over a body of the caller's choosing -- how a test makes
    /// the remote system change between two sync runs.
    pub async fn serving(body: &str) -> Self {
        let fake = Self {
            server: MockServer::builder().start().await,
        };
        fake.serve(body).await;
        fake
    }

    /// Serve `body` from now on, at the same address.
    pub async fn serve(&self, body: &str) {
        let server = &self.server;
        server.reset().await;
        Mock::given(method("GET"))
            .and(path("/metrics"))
            .and(header("authorization", AUTHORIZATION))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(body)
                    // What Kuma answers with; the adapter reads the body as
                    // text and must not care, which is worth serving honestly.
                    .insert_header("content-type", "text/plain; charset=utf-8"),
            )
            .mount(server)
            .await;
        // The fall-through, and it is the shape a wrong key really arrives in:
        // measured on the pinned image, a refused key is a `401` with
        // `WWW-Authenticate: Basic` and an **empty body**.
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(401)
                    .insert_header("www-authenticate", "Basic")
                    .set_body_string(""),
            )
            .mount(server)
            .await;
    }

    pub fn base_url(&self) -> String {
        self.server.uri()
    }
}

/// A URL nothing answers on (#1815): port 1 on the loopback, refused at once.
///
/// A fixed port, because a port nobody else can be handed is the point. One
/// bound to `0` and dropped was free again at once, and a mock server another
/// test started could take it and answer `404` where the test expected nothing
/// at all. Port 1 is below every range a bind to `0` hands out (Linux and
/// macOS alike), and privileged on Linux. Holding a port bound and never
/// listened on instead is refused on Linux but silently dropped on macOS,
/// where every connect then waits out its timeout.
///
/// Checked once per process, so a machine where something does answer there
/// fails here, naming the port, rather than in whichever test asked.
pub fn dead_url() -> String {
    static REFUSED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    REFUSED.get_or_init(|| {
        let refused = std::net::TcpStream::connect(("127.0.0.1", 1))
            .is_err_and(|error| error.kind() == std::io::ErrorKind::ConnectionRefused);
        assert!(
            refused,
            "something answers on 127.0.0.1:1, the port dead_url names"
        );
    });
    "http://127.0.0.1:1".to_owned()
}

/// One configured source pointing at `base_url`.
pub fn instance(base_url: String, key: &str) -> SourceInstance {
    SourceInstance {
        id: "kuma".to_owned(),
        kind: "kuma".to_owned(),
        display_name: "Uptime Kuma".to_owned(),
        base_url,
        auth: Some(AuthMethod::ApiToken),
        secret: Some(key.to_owned()),
        account: None,
        config: serde_json::json!({}),
    }
}

/// The adapter under test, built against the fake.
pub fn adapter(base_url: String, key: &str) -> Box<dyn Source> {
    knobas_source_kuma::build(instance(base_url, key)).expect("the adapter builds")
}

/// The same source **with an account** beside its key (issue #452) -- the
/// configuration that declares the write ops.
///
/// The account is never used against this fake: `/metrics` is all the
/// recording serves, and the socket.io channel is witnessed against the real
/// container by `just kuma-live`. What it is here for is the *declaration*,
/// which is a property of the built instance and needs no server at all.
pub fn adapter_with_account(base_url: String, key: &str) -> Box<dyn Source> {
    let with_account = SourceInstance {
        account: Some(knobas_source::instance::Account {
            username: "knobas".to_owned(),
            password: "knobas-dev".to_owned(),
        }),
        ..instance(base_url, key)
    };
    knobas_source_kuma::build(with_account).expect("the adapter builds")
}
