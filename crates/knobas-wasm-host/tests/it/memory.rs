//! The kept memory (#2665, ADR-0065 *The kept memory*): named values the
//! host keeps per built source between calls, which every call of the
//! source reads while each still runs in a fresh instance. Witnessed with
//! the fixture against a local listener that counts what it is asked.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use knobas_source::contract::VecSink;
use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, RefreshAnswer, Source, WriteOp};
use knobas_wasm_host::allow::HostPattern;
use knobas_wasm_host::limits::Limits;
use knobas_wasm_host::{WasmAdapter, load_fixture};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// A local HTTP/1.1 listener: `/whoami` answers `ada` (or what
/// [`Listener::serve_whoami`] set), `/surveys` the
/// survey listing served as the user [`Listener::serve_listing`] set (`ada`
/// and every survey by default, named in its `x-served-as` header),
/// `/hold/<ms>` answers `held` after `ms`, `/chain/<n>` answers after 300 ms,
/// and every other path `read <path>`. Each path asked is recorded as it
/// arrives.
pub(crate) struct Listener {
    pub(crate) url: String,
    asked: Arc<Mutex<Vec<String>>>,
    listing: Arc<Mutex<(String, String)>>,
    whoami: Arc<Mutex<String>>,
}

impl Listener {
    pub(crate) async fn start() -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        // Kept bound: the rate limit is process-wide and keyed by origin
        // (#1630), and a later listener handed this port would inherit it.
        std::mem::forget(listener.try_clone().unwrap());
        listener.set_nonblocking(true).unwrap();
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let listing = Arc::new(Mutex::new((
            "ada".to_owned(),
            "survey-1\nsurvey-2\nsurvey-3".to_owned(),
        )));
        let whoami = Arc::new(Mutex::new("ada".to_owned()));
        let log = Arc::clone(&asked);
        let served = Arc::clone(&listing);
        let who = Arc::clone(&whoami);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(answer(
                    socket,
                    Arc::clone(&log),
                    Arc::clone(&served),
                    Arc::clone(&who),
                ));
            }
        });
        Self {
            url,
            asked,
            listing,
            whoami,
        }
    }

    /// From now on `/whoami` answers `who`.
    pub(crate) fn serve_whoami(&self, who: &str) {
        *self.whoami.lock().unwrap() = who.to_owned();
    }

    /// From now on `/surveys` answers `keys` (one per line), served as `who`.
    pub(crate) fn serve_listing(&self, who: &str, keys: &[&str]) {
        *self.listing.lock().unwrap() = (who.to_owned(), keys.join("\n"));
    }

    /// Every path asked so far, in order.
    pub(crate) fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    /// How many times `path` was asked.
    pub(crate) fn times(&self, path: &str) -> usize {
        self.asked().iter().filter(|p| *p == path).count()
    }
}

async fn answer(
    mut socket: tokio::net::TcpStream,
    log: Arc<Mutex<Vec<String>>>,
    listing: Arc<Mutex<(String, String)>>,
    whoami: Arc<Mutex<String>>,
) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    let path = text
        .split("\r\n")
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .unwrap_or("/")
        .to_owned();
    log.lock().unwrap().push(path.clone());
    let mut served_as = String::new();
    let body = match path.as_str() {
        "/whoami" => whoami.lock().unwrap().clone(),
        "/surveys" => {
            let (who, keys) = listing.lock().unwrap().clone();
            served_as = format!("x-served-as: {who}\r\n");
            keys
        }
        held if held.starts_with("/hold/") => {
            let ms = held["/hold/".len()..].parse().unwrap_or(0);
            tokio::time::sleep(Duration::from_millis(ms)).await;
            "held".to_owned()
        }
        other => {
            if other.starts_with("/chain/") {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            format!("read {other}")
        }
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: {}\r\n\
         {served_as}connection: close\r\n\r\n",
        body.len()
    );
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(body.as_bytes()).await;
    let _ = socket.shutdown().await;
    while socket.read(&mut chunk).await.is_ok_and(|read| read > 0) {}
}

/// The fixture's source `berths` on `base_url`, with `config` and `secret`.
pub(crate) fn instance(base_url: &str, config: serde_json::Value, secret: &str) -> SourceInstance {
    instance_as("berths", base_url, config, secret)
}

/// [`instance`], with the id `id`.
pub(crate) fn instance_as(
    id: &str,
    base_url: &str,
    config: serde_json::Value,
    secret: &str,
) -> SourceInstance {
    SourceInstance {
        id: id.to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour berths".to_owned(),
        base_url: base_url.to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some(secret.to_owned()),
        account: None,
        config,
    }
}

/// The fixture as installed with `{base_url}` its one host: what an
/// installed adapter is. It holds no permission.
pub(crate) fn adapter() -> WasmAdapter {
    load_fixture().with_hosts(vec![HostPattern::parse("{base_url}").unwrap()])
}

pub(crate) fn build(adapter: &WasmAdapter, instance: SourceInstance) -> Box<dyn Source> {
    adapter
        .build(instance)
        .unwrap_or_else(|e| panic!("the fixture must build: {e:?}"))
}

/// The lines a `kept:` script answers (the fixture's `"kept_script"`).
async fn run(source: &dyn Source, script: &str) -> Vec<String> {
    source
        .reachable_transitions(&format!("kept:{script}"))
        .await
        .expect("a kept script answers")
}

const SECRET: &str = "tok-2665-quay-4f1a";

/// The XWiki adapter's case: it asks who the login is on every sync, write
/// and refresh. Each of those builds a source of its own, as the app's sync,
/// write queue and refresh do, and each call runs in a fresh instance; the
/// listener is still asked once, and the source needs no permission for it.
#[tokio::test]
async fn the_fixture_asks_who_it_is_once_across_a_sync_a_write_and_a_refresh() {
    let listener = Listener::start().await;
    let adapter = adapter();
    let config = serde_json::json!({ "who_am_i": true });
    let at = || instance(&listener.url, config.clone(), SECRET);

    let mut sink = VecSink(Vec::new());
    build(&adapter, at())
        .sync(None, &mut sink)
        .await
        .expect("the fixture syncs");
    assert!(!sink.0.is_empty());
    build(&adapter, at())
        .write(WriteOp::SourceAction {
            entity: "berths:survey-1".to_owned(),
            id: "book_repair".to_owned(),
            fields: BTreeMap::from([("day".to_owned(), "Tuesday".to_owned())]),
            address: None,
        })
        .await
        .expect("the declared action crosses");
    let refreshed = build(&adapter, at())
        .refresh("berths:survey-1")
        .await
        .expect("the fixture refreshes");
    assert!(matches!(refreshed, RefreshAnswer::Item(_)), "{refreshed:?}");

    assert_eq!(listener.times("/whoami"), 1, "{:?}", listener.asked());
}

/// A login kept between calls is never proof of who answered (#2703). The
/// listing a sync diffs for deletions is held to the user it was served as:
/// served as anyone but the kept login (a password changed in the product,
/// a guest's `200`), the run fails as unauthorized before it hands anything,
/// so nothing is retired, and the kept login is forgotten.
#[tokio::test]
async fn a_listing_served_as_another_user_fails_the_run_and_retires_nothing() {
    let listener = Listener::start().await;
    let adapter = adapter();
    let config = serde_json::json!({ "who_am_i": true });
    let at = || instance(&listener.url, config.clone(), SECRET);
    let mut sink = VecSink(Vec::new());
    build(&adapter, at())
        .sync(None, &mut sink)
        .await
        .expect("the fixture syncs");
    assert_eq!(listener.times("/whoami"), 1);

    listener.serve_listing("XWikiGuest", &["survey-1"]);
    let mut guest = VecSink(Vec::new());
    let failed = build(&adapter, at()).sync(None, &mut guest).await;
    assert!(
        matches!(failed, Err(knobas_source::SourceError::Unauthorized { .. })),
        "{failed:?}"
    );
    assert!(
        guest.0.iter().all(|item| !item.deleted),
        "a listing served as the guest retired {:?}",
        guest.0
    );
    assert!(guest.0.is_empty(), "handed {:?}", guest.0);

    listener.serve_listing("ada", &["survey-1", "survey-2", "survey-3"]);
    build(&adapter, at())
        .sync(None, &mut VecSink(Vec::new()))
        .await
        .expect("the login's listing syncs");
    assert_eq!(
        listener.times("/whoami"),
        2,
        "the refused call forgot the kept login: {:?}",
        listener.asked()
    );
}

/// The who-am-I answer is an answer too (#2703, `docs/adapters/memory.md`):
/// a guest's or an anonymous one is refused rather than kept, since a kept
/// guest name matches every later guest listing. The run fails as
/// unauthorized before it hands anything, and the next call asks again.
#[tokio::test]
async fn a_who_am_i_answered_as_the_guest_is_refused_and_not_kept() {
    let listener = Listener::start().await;
    let adapter = adapter();
    let config = serde_json::json!({ "who_am_i": true });
    let at = || instance(&listener.url, config.clone(), SECRET);
    for guest in ["XWikiGuest", "anonymous", "guest", ""] {
        listener.serve_whoami(guest);
        listener.serve_listing(guest, &["survey-1"]);
        let mut sink = VecSink(Vec::new());
        let failed = build(&adapter, at()).sync(None, &mut sink).await;
        assert!(
            matches!(failed, Err(knobas_source::SourceError::Unauthorized { .. })),
            "{guest:?}: {failed:?}"
        );
        assert!(sink.0.is_empty(), "{guest:?} handed {:?}", sink.0);
    }
    assert_eq!(
        listener.times("/whoami"),
        4,
        "a guest's name was kept: {:?}",
        listener.asked()
    );
    assert_eq!(listener.times("/surveys"), 0, "{:?}", listener.asked());

    listener.serve_whoami("ada");
    listener.serve_listing("ada", &["survey-1", "survey-2", "survey-3"]);
    build(&adapter, at())
        .sync(None, &mut VecSink(Vec::new()))
        .await
        .expect("the login's answer syncs");
}

/// Where the config names the login, the who-am-I answer is compared with
/// it: an answer naming anyone else is refused and not kept.
#[tokio::test]
async fn a_who_am_i_answer_is_held_to_the_configured_login() {
    let listener = Listener::start().await;
    let adapter = adapter();
    let config = serde_json::json!({ "who_am_i": true, "login": "ada" });
    let at = || instance(&listener.url, config.clone(), SECRET);
    listener.serve_whoami("bob");
    listener.serve_listing("bob", &["survey-1"]);
    let mut sink = VecSink(Vec::new());
    let failed = build(&adapter, at()).sync(None, &mut sink).await;
    assert!(
        matches!(failed, Err(knobas_source::SourceError::Unauthorized { .. })),
        "{failed:?}"
    );
    assert!(sink.0.is_empty(), "handed {:?}", sink.0);

    listener.serve_whoami("ada");
    listener.serve_listing("ada", &["survey-1", "survey-2", "survey-3"]);
    build(&adapter, at())
        .sync(None, &mut VecSink(Vec::new()))
        .await
        .expect("the configured login's answer syncs");
    assert_eq!(listener.times("/whoami"), 2, "{:?}", listener.asked());
}

/// The diff the check guards is real: a listing served as the login that
/// lacks a survey hands that survey over as deleted, and nothing else.
#[tokio::test]
async fn a_listing_served_as_the_login_hands_what_it_lacks_as_deleted() {
    let listener = Listener::start().await;
    listener.serve_listing("ada", &["survey-1", "survey-3"]);
    let config = serde_json::json!({ "who_am_i": true });
    let mut sink = VecSink(Vec::new());
    build(&adapter(), instance(&listener.url, config, SECRET))
        .sync(None, &mut sink)
        .await
        .expect("the fixture syncs");
    let deleted: Vec<_> = sink
        .0
        .iter()
        .filter(|item| item.deleted)
        .map(|item| item.entity.key.clone())
        .collect();
    assert_eq!(deleted, ["survey-2"]);
    assert_eq!(
        sink.0
            .iter()
            .filter(|item| item.entity.key == "survey-2")
            .count(),
        1,
        "the unlisted survey is handed once, as deleted"
    );
}

/// What one call keeps, the next call of the source reads, also through
/// another build of it; a build with another config or another credential is
/// a source built anew, whose store starts empty and whose old one is gone.
#[tokio::test]
async fn the_store_is_dropped_when_the_source_s_config_or_credential_changes() {
    let listener = Listener::start().await;
    let adapter = adapter();
    let config = serde_json::json!({ "kept_script": true });
    let source = build(&adapter, instance(&listener.url, config.clone(), SECRET));
    assert_eq!(run(&*source, "set who ada").await, ["ok"]);
    assert_eq!(run(&*source, "get who").await, ["ada"]);
    let again = build(&adapter, instance(&listener.url, config.clone(), SECRET));
    assert_eq!(run(&*again, "get who").await, ["ada"], "the same source");

    let rekeyed = build(
        &adapter,
        instance(&listener.url, config.clone(), "tok-other"),
    );
    assert_eq!(
        run(&*rekeyed, "get who").await,
        ["none"],
        "a new credential"
    );
    assert_eq!(
        run(&*source, "get who").await,
        ["none"],
        "the old store went with it"
    );

    assert_eq!(run(&*rekeyed, "set who grace").await, ["ok"]);
    let reconfigured = serde_json::json!({ "kept_script": true, "mirror": "elsewhere" });
    let moved = build(&adapter, instance(&listener.url, reconfigured, "tok-other"));
    assert_eq!(run(&*moved, "get who").await, ["none"], "a new config");

    // Another adapter value (an update, a restart) keeps nothing either.
    let reloaded = build(
        &self::adapter(),
        instance(&listener.url, config.clone(), SECRET),
    );
    assert_eq!(run(&*reloaded, "get who").await, ["none"]);
}

/// A permission switched (#2660's switch replaces the adapter with one
/// holding another set, and the app builds its sources again): the source
/// built from it starts with an empty store, and the old one is gone.
#[tokio::test]
async fn the_store_is_dropped_when_a_permission_is_switched() {
    use knobas_wasm_host::permission::Permission;
    let listener = Listener::start().await;
    let config = serde_json::json!({ "kept_script": true });
    let without = adapter().with_permissions(vec![]);
    let source = build(&without, instance(&listener.url, config.clone(), SECRET));
    assert_eq!(run(&*source, "set who ada").await, ["ok"]);
    let again = build(&without, instance(&listener.url, config.clone(), SECRET));
    assert_eq!(run(&*again, "get who").await, ["ada"], "nothing switched");

    let with = without
        .clone()
        .with_permissions(vec![Permission::Credential]);
    let switched = build(&with, instance(&listener.url, config.clone(), SECRET));
    assert_eq!(run(&*switched, "get who").await, ["none"]);
    assert_eq!(
        run(&*source, "get who").await,
        ["none"],
        "the old store went"
    );
}

/// Two calls of the source running at once: the second reads what the
/// first kept while the first is still waiting on the listener, and the
/// first, once answered, reads what the second kept.
#[tokio::test]
async fn two_calls_running_at_once_see_the_same_values() {
    let listener = Listener::start().await;
    let adapter = adapter();
    let config = serde_json::json!({ "kept_script": true });
    let first = build(&adapter, instance(&listener.url, config.clone(), SECRET));
    let second = build(&adapter, instance(&listener.url, config.clone(), SECRET));

    let (a, b) = tokio::join!(run(&*first, "set berth north;hold 800;get berth"), async {
        // Until the first has kept its value and is held.
        while listener.times("/hold/800") == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        run(&*second, "get berth;set berth south").await
    });
    assert_eq!(a, ["ok", "held", "south"]);
    assert_eq!(b, ["north", "ok"]);
}

/// The bound the manifest declares holds every name and value together; a
/// write past it is refused to the component, which keeps what it had.
#[tokio::test]
async fn a_write_past_the_bound_is_refused_to_the_component() {
    let listener = Listener::start().await;
    let adapter = adapter().with_limits(Limits {
        kept_kib: 1,
        ..Limits::default()
    });
    let config = serde_json::json!({ "kept_script": true });
    let source = build(&adapter, instance(&listener.url, config, SECRET));
    let answered = run(&*source, "fill a 1000;fill b 100;get a;remove a;fill b 100").await;
    assert_eq!(answered[0], "ok");
    assert!(
        answered[1].starts_with("refused: ") && answered[1].contains("past its bound of 1024"),
        "{answered:?}"
    );
    assert_eq!(answered[2], "x".repeat(1000));
    assert_eq!(answered[3..], ["ok", "ok"]);
}

/// A component built against 1.7.0 has no kept memory to ask: it imports
/// none, loads, and does what it did, asking nothing of the listener.
#[tokio::test]
async fn a_component_built_on_1_7_0_keeps_nothing_and_behaves_as_before() {
    let listener = Listener::start().await;
    let adapter = WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_7())
        .expect("the 1.7.0 fixture loads")
        .with_hosts(vec![HostPattern::parse("{base_url}").unwrap()]);
    let source = build(
        &adapter,
        instance(
            &listener.url,
            serde_json::json!({ "who_am_i": true }),
            SECRET,
        ),
    );
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.expect("it syncs");
    assert!(!sink.0.is_empty());
    assert_eq!(listener.asked(), Vec::<String>::new());
}
