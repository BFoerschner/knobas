//! A sign-in session over HTTP long polling works from a component (#2667,
//! spec #2638, ADR-0065 *No disk, no other channel*). The fixture speaks
//! socket.io's polling transport, as Uptime Kuma's client does, to a local
//! listener that answers as Kuma's server does: it opens a session, holds
//! each poll until it has something to say or its ping interval passes,
//! asks for a login once the client joins, and acks events. Everything goes
//! over the `wasi:http` the host has always linked; no socket is granted.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use knobas_source::instance::{Account, SourceInstance};
use knobas_source::{AuthMethod, Source, WriteOp};
use knobas_wasm_host::WasmAdapter;
use knobas_wasm_host::permission::Permission;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;

use crate::network::{PASSWORD, hosts, instance};

/// socket.io's `pingInterval`, which Uptime Kuma's server keeps: how long
/// a poll with nothing to say is held before it is answered with a ping.
const PING_INTERVAL: Duration = Duration::from_secs(25);

/// The account the source holds, and the one the listener lets in.
const USERNAME: &str = "harbourmaster";

/// The fixture's words for a sign-in without the permission (#2664).
const NO_PERMISSION: &str = "This adapter signs in with your account itself, and it was not \
                             given the permission to see it: allow it in Settings to write.";

/// One session the listener holds.
#[derive(Default)]
struct Session {
    /// Packets for the next poll.
    outbox: VecDeque<String>,
    logged_in: bool,
    /// Whether it asked for a login yet.
    asked: bool,
}

#[derive(Default)]
struct State {
    sessions: HashMap<String, Session>,
    opened: usize,
    /// Every packet a client posted, with its session.
    posted: Vec<(String, String)>,
}

/// The stand-in for Kuma's socket.io server, one answer a connection.
#[derive(Clone)]
struct Listener {
    url: String,
    state: Arc<Mutex<State>>,
    wake: Arc<Notify>,
    /// Ask for the login only after the client answered a ping, so the
    /// first poll after joining is held the whole ping interval.
    ask_after_ping: bool,
    /// Drop the session as soon as it takes a write, before the ack: a
    /// server that restarts with the write taken.
    forget_on_write: Arc<std::sync::atomic::AtomicBool>,
}

impl Listener {
    async fn start(ask_after_ping: bool) -> Self {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", socket.local_addr().unwrap());
        // Kept bound: the rate limit is keyed by origin (#1630).
        std::mem::forget(socket.try_clone().unwrap());
        socket.set_nonblocking(true).unwrap();
        let socket = tokio::net::TcpListener::from_std(socket).unwrap();
        let listener = Self {
            url,
            state: Arc::default(),
            wake: Arc::new(Notify::new()),
            ask_after_ping,
            forget_on_write: Arc::default(),
        };
        let serving = listener.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = socket.accept().await {
                tokio::spawn(serving.clone().exchange(stream));
            }
        });
        listener
    }

    fn endpoint(&self) -> String {
        format!("{}/socket.io/", self.url)
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Sessions opened.
    fn opened(&self) -> usize {
        self.state().opened
    }

    /// Every posted packet that starts with `prefix`, with its session.
    fn posted(&self, prefix: &str) -> Vec<(String, String)> {
        self.state()
            .posted
            .iter()
            .filter(|(_, packet)| packet.starts_with(prefix))
            .cloned()
            .collect()
    }

    async fn exchange(self, mut stream: tokio::net::TcpStream) {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        let head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
        let mut start = head.lines().next().unwrap_or_default().split(' ');
        let method = start.next().unwrap_or_default().to_owned();
        let target = start.next().unwrap_or("/").to_owned();
        let length: usize = head
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(n, _)| n.trim().eq_ignore_ascii_case("content-length"))
            .and_then(|(_, v)| v.trim().parse().ok())
            .unwrap_or(0);
        while buf.len() < head_end + length {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        let body = String::from_utf8_lossy(&buf[head_end..head_end + length]).into_owned();
        let sid = target
            .split_once('?')
            .map(|(_, query)| query)
            .unwrap_or_default()
            .split('&')
            .find_map(|pair| pair.strip_prefix("sid="))
            .map(str::to_owned);
        let (status, answer) = match (method.as_str(), sid) {
            ("GET", None) => (200, self.open()),
            ("GET", Some(sid)) => self.poll(&sid).await,
            ("POST", Some(sid)) => self.receive(&sid, &body),
            _ => (400, r#"{"code":3,"message":"Bad request"}"#.to_owned()),
        };
        let reason = if status == 200 { "OK" } else { "Bad Request" };
        let head = format!(
            "HTTP/1.1 {status} {reason}\r\ncontent-type: text/plain; charset=UTF-8\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n",
            answer.len()
        );
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.shutdown().await;
    }

    fn open(&self) -> String {
        let mut state = self.state();
        state.opened += 1;
        let sid = format!("kuma-{}", state.opened);
        state.sessions.insert(sid.clone(), Session::default());
        format!(
            r#"0{{"sid":"{sid}","upgrades":["websocket"],"pingInterval":{},"pingTimeout":20000,"maxPayload":1000000}}"#,
            PING_INTERVAL.as_millis()
        )
    }

    fn unknown() -> (u16, String) {
        (
            400,
            r#"{"code":1,"message":"Session ID unknown"}"#.to_owned(),
        )
    }

    /// Answer what the session has, or hold until it has something or the
    /// ping interval passed, and ping then.
    async fn poll(&self, sid: &str) -> (u16, String) {
        let until = tokio::time::Instant::now() + PING_INTERVAL;
        loop {
            {
                let mut state = self.state();
                let Some(session) = state.sessions.get_mut(sid) else {
                    return Self::unknown();
                };
                if !session.outbox.is_empty() {
                    let packets: Vec<String> = session.outbox.drain(..).collect();
                    return (200, packets.join("\u{1e}"));
                }
            }
            if tokio::time::timeout_at(until, self.wake.notified())
                .await
                .is_err()
            {
                return (200, "2".to_owned());
            }
        }
    }

    fn receive(&self, sid: &str, body: &str) -> (u16, String) {
        let mut state = self.state();
        if !state.sessions.contains_key(sid) {
            return Self::unknown();
        }
        let mut forget = false;
        for packet in body.split('\u{1e}') {
            state.posted.push((sid.to_owned(), packet.to_owned()));
            let session = state.sessions.get_mut(sid).expect("checked");
            let ask = |session: &mut Session| {
                if !session.asked {
                    session.asked = true;
                    session
                        .outbox
                        .push_back(r#"42["loginRequired"]"#.to_owned());
                }
            };
            if packet == "40" {
                session
                    .outbox
                    .push_back(format!(r#"40{{"sid":"socket-of-{sid}"}}"#));
                if !self.ask_after_ping {
                    ask(session);
                }
            } else if packet == "3" {
                ask(session);
            } else if let Some(event) = packet.strip_prefix("42") {
                let digits = event.chars().take_while(char::is_ascii_digit).count();
                let (id, args) = event.split_at(digits);
                let args: serde_json::Value = serde_json::from_str(args).unwrap_or_default();
                let ack = match args[0].as_str() {
                    Some("login") => {
                        let ok = args[1]["username"] == USERNAME && args[1]["password"] == PASSWORD;
                        session.logged_in = ok;
                        if ok {
                            serde_json::json!({ "ok": true, "token": "jwt-2667-mooring" })
                        } else {
                            serde_json::json!({ "ok": false, "msg": "Incorrect username or password." })
                        }
                    }
                    Some("bookRepair")
                        if session.logged_in
                            && self
                                .forget_on_write
                                .load(std::sync::atomic::Ordering::SeqCst) =>
                    {
                        forget = true;
                        continue;
                    }
                    Some("bookRepair") if session.logged_in => {
                        // Kuma's server pushes lists between acks; a client
                        // skips them.
                        session
                            .outbox
                            .push_back(r#"42["heartbeatList",{}]"#.to_owned());
                        serde_json::json!({
                            "ok": true,
                            "msg": format!("Repair booked for {}.", args[1].as_str().unwrap_or_default()),
                        })
                    }
                    _ => serde_json::json!({ "ok": false, "msg": "You are not logged in." }),
                };
                session.outbox.push_back(format!("43{id}[{ack}]"));
            }
        }
        if forget {
            state.sessions.remove(sid);
        }
        drop(state);
        self.wake.notify_one();
        (200, "ok".to_owned())
    }
}

fn with_account(mut instance: SourceInstance) -> SourceInstance {
    instance.account = Some(Account {
        username: USERNAME.into(),
        password: PASSWORD.into(),
    });
    instance
}

/// A source of `listener` that books repairs through a session there.
fn source(
    adapter: &WasmAdapter,
    listener: &Listener,
    config: serde_json::Value,
) -> Box<dyn Source> {
    let mut merged = serde_json::json!({ "long_poll": listener.endpoint() });
    for (key, value) in config.as_object().unwrap() {
        merged[key] = value.clone();
    }
    let instance = with_account(instance(&listener.url, AuthMethod::Pat, merged));
    adapter
        .clone()
        .with_hosts(hosts(&["{base_url}"]))
        .build(instance)
        .unwrap_or_else(|e| panic!("the fixture must build: {e:?}"))
}

fn permitted() -> WasmAdapter {
    knobas_wasm_host::load_fixture().with_permissions(vec![Permission::Credential])
}

fn book_repair(survey: &str) -> WriteOp {
    WriteOp::SourceAction {
        entity: format!("surveys:{survey}"),
        id: "book_repair".into(),
        fields: std::collections::BTreeMap::new(),
    }
}

/// **The whole exchange, and a write through it** (#2667): the component
/// opens a session, joins, waits on a poll until the listener asks for a
/// login, logs in with the account the host revealed, and books a repair,
/// one of its source actions, skipping the list the listener pushes before
/// the ack.
#[tokio::test]
async fn a_component_signs_in_over_a_long_poll_session_and_writes_through_it() {
    let listener = Listener::start(false).await;
    let source = source(&permitted(), &listener, serde_json::json!({}));
    let receipt = source
        .write(book_repair("survey-1"))
        .await
        .expect("the repair is booked");
    assert_eq!(
        receipt.remote_id.as_deref(),
        Some("Repair booked for survey-1.")
    );
    assert_eq!(listener.opened(), 1);
    let logins = listener.posted("420");
    assert_eq!(logins.len(), 1, "{logins:?}");
    let login: serde_json::Value = serde_json::from_str(&logins[0].1[3..]).unwrap();
    assert_eq!(login[0], "login");
    assert_eq!(login[1]["username"], USERNAME);
    assert_eq!(login[1]["password"], PASSWORD);
    assert_eq!(
        listener.posted("42")[1].1,
        r#"421["bookRepair","survey-1"]"#
    );
}

/// A kept session the listener drops after it took the write is the
/// write's error, not a fresh sign-in: the write may have been acted on, so
/// it is never sent a second time (merger's ruling on #2667).
#[tokio::test]
async fn a_session_dropped_after_it_took_the_write_does_not_send_the_write_again() {
    let listener = Listener::start(false).await;
    let source = source(&permitted(), &listener, serde_json::json!({}));
    source.write(book_repair("survey-1")).await.expect("booked");
    listener
        .forget_on_write
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let refused = source
        .write(book_repair("survey-2"))
        .await
        .expect_err("the write's session is gone");
    assert!(
        refused.to_string().contains("may have been acted on"),
        "{refused}"
    );
    assert_eq!(listener.opened(), 1, "no second session");
    let writes = listener
        .posted("42")
        .into_iter()
        .filter(|(_, packet)| packet.contains("survey-2"))
        .count();
    assert_eq!(writes, 1, "the write was sent once");
}

/// Without the `credential` permission the write is not offered, and the
/// reason says why (#2664); asked all the same, the host refuses the
/// undeclared write and no session is opened.
#[tokio::test]
async fn without_the_permission_no_session_is_opened() {
    let listener = Listener::start(false).await;
    let source = source(
        &knobas_wasm_host::load_fixture(),
        &listener,
        serde_json::json!({}),
    );
    let descriptor = source.descriptor();
    assert!(descriptor.source_actions.is_empty(), "{descriptor:?}");
    assert_eq!(
        descriptor
            .undeclared_reasons
            .get("source_action")
            .map(String::as_str),
        Some(NO_PERMISSION)
    );
    let refused = source
        .write(book_repair("survey-1"))
        .await
        .expect_err("an undeclared write is refused");
    assert!(
        refused
            .to_string()
            .contains("does not declare the write \"source_action\""),
        "{refused}"
    );
    assert_eq!(listener.opened(), 0);
}
