//! A sign-in session over HTTP long polling (#2667): socket.io's polling
//! transport, as Uptime Kuma's client speaks it, over the `wasi:http` a
//! component already has. No socket and no websocket.
//!
//! With `"long_poll": "<url>"` (the server's `/socket.io/`), the source
//! action [`crate::BOOK_REPAIR`] goes through a session there:
//!
//! 1. `GET <url>?EIO=4&transport=polling` opens one; the answer is `0` and
//!    the session's JSON, whose `sid` every later request carries.
//! 2. `POST 40` joins the default namespace.
//! 3. Polls (`GET`, which the server holds until it has something to say)
//!    until the server asks for a login (`42["loginRequired"]`), answering
//!    each ping (`2`) with a pong (`3`).
//! 4. `POST 42<n>["login",{...}]` with the account the host reveals (the
//!    `credential` permission), and polls until its ack `43<n>[...]`.
//! 5. `POST 42<n>["bookRepair","<survey>"]`, and polls until its ack.
//!
//! The session (its `sid` and the next ack id) is kept under [`SESSION`] in
//! the source's kept memory (#2665), so a later write skips 1 to 4. A kept
//! session the server no longer knows (`400`, socket.io's *Session ID
//! unknown*) when the write is posted is dropped and signed in once more.
//! One it drops after it took the write is the write's error: the write
//! may have been acted on, so it is never sent twice.

use knobas_adapter_sdk::http::Method;
use knobas_adapter_sdk::{SourceError, WriteReceipt, credential, memory};

use crate::fetch::{self, Hop};

/// Where the session is kept.
const SESSION: &str = "session";

/// The most polls one wait reads before it gives up: a server that keeps
/// answering with other things.
const MAX_POLLS: usize = 32;

/// socket.io's packet separator in a polling payload.
const SEPARATOR: char = '\u{1e}';

/// One session: its id, and the ack id the next event asks for.
struct Session {
    sid: String,
    next: u64,
}

impl Session {
    fn kept() -> Option<Self> {
        let kept: serde_json::Value = serde_json::from_str(&memory::get_text(SESSION)?).ok()?;
        Some(Self {
            sid: kept["sid"].as_str()?.to_owned(),
            next: kept["next"].as_u64()?,
        })
    }

    fn keep(&self) -> Result<(), SourceError> {
        let kept = serde_json::json!({ "sid": self.sid, "next": self.next });
        memory::set_text(SESSION, &kept.to_string()).map_err(SourceError::protocol)
    }
}

/// Why a wait on the session ended without what it waited for.
enum Fault {
    /// The server does not know the session (any more).
    Gone,
    /// Anything else, as the write's error.
    Failed(SourceError),
}

impl From<SourceError> for Fault {
    fn from(error: SourceError) -> Self {
        Self::Failed(error)
    }
}

/// Book a repair of survey `key` through a session at `url`, signing in
/// only when no kept session is good ([module](self) docs). The receipt's
/// `remote_id` is the server's ack message.
///
/// # Errors
///
/// [`SourceError::Unauthorized`] for a refused login; the host's refusal as
/// [`SourceError::Protocol`] without the `credential` permission; a refused
/// write's message as [`SourceError::Protocol`].
///
/// Not named `book_repair`: an install test patches that action id in the
/// component's bytes, where it must occur once, symbol names included.
pub(crate) fn book_a_repair(url: &str, key: &str) -> Result<WriteReceipt, SourceError> {
    let event = serde_json::json!(["bookRepair", key]);
    if let Some(mut session) = Session::kept() {
        match emit(url, &mut session, &event) {
            Ok(receipt) => {
                session.keep()?;
                return Ok(receipt);
            }
            Err(Fault::Gone) => memory::remove(SESSION),
            Err(Fault::Failed(error)) => return Err(error),
        }
    }
    let mut session = sign_in(url).map_err(failed)?;
    let receipt = emit(url, &mut session, &event).map_err(failed)?;
    session.keep()?;
    Ok(receipt)
}

fn failed(fault: Fault) -> SourceError {
    match fault {
        Fault::Gone => SourceError::protocol("the server dropped the session it just opened"),
        Fault::Failed(error) => error,
    }
}

fn polling(url: &str, sid: Option<&str>) -> String {
    match sid {
        None => format!("{url}?EIO=4&transport=polling"),
        Some(sid) => format!("{url}?EIO=4&transport=polling&sid={sid}"),
    }
}

/// A hop's answer, or [`Fault::Gone`] for a session the server refuses.
fn answered(hop: Result<Hop, SourceError>) -> Result<String, Fault> {
    let hop = hop.map_err(Fault::Failed)?;
    match hop.status {
        200 => Ok(hop.body),
        400 => Err(Fault::Gone),
        status => Err(Fault::Failed(SourceError::Protocol {
            status: Some(status),
            message: format!("the session answered HTTP {status}: {}", hop.body),
        })),
    }
}

fn post(url: &str, sid: &str, packets: &str) -> Result<(), Fault> {
    answered(fetch::send_with(
        Method::Post,
        &polling(url, Some(sid)),
        packets.as_bytes(),
        &[("content-type", "text/plain;charset=UTF-8")],
    ))
    .map(drop)
}

/// Poll until a packet `wanted` picks comes, answering pings on the way.
fn wait_for(
    url: &str,
    sid: &str,
    wanted: impl Fn(&str) -> Option<String>,
) -> Result<String, Fault> {
    for _ in 0..MAX_POLLS {
        let payload = answered(fetch::get_one(&polling(url, Some(sid))))?;
        for packet in payload.split(SEPARATOR) {
            match packet {
                "2" => post(url, sid, "3")?,
                "1" => return Err(Fault::Gone),
                _ => {
                    if let Some(found) = wanted(packet) {
                        return Ok(found);
                    }
                }
            }
        }
    }
    Err(Fault::Failed(SourceError::protocol(format!(
        "the session said nothing awaited in {MAX_POLLS} polls"
    ))))
}

/// Send `event` asking for an ack, and wait for the ack: its one argument.
fn call(
    url: &str,
    session: &mut Session,
    event: &serde_json::Value,
) -> Result<serde_json::Value, Fault> {
    let id = session.next;
    session.next += 1;
    post(url, &session.sid, &format!("42{id}{event}"))?;
    let prefix = format!("43{id}");
    // The server took the event: one it then forgets is no session to
    // sign in again for, since the event may have been acted on.
    let ack = wait_for(url, &session.sid, |packet| {
        packet.strip_prefix(&prefix).map(str::to_owned)
    })
    .map_err(|fault| match fault {
        Fault::Gone => Fault::Failed(SourceError::protocol(
            "the server dropped the session after it took the event, which may have been \
             acted on",
        )),
        failed @ Fault::Failed(_) => failed,
    })?;
    let ack: serde_json::Value = serde_json::from_str(&ack)
        .map_err(|e| SourceError::protocol(format!("the ack {ack:?} is not JSON: {e}")))?;
    Ok(ack[0].clone())
}

fn emit(
    url: &str,
    session: &mut Session,
    event: &serde_json::Value,
) -> Result<WriteReceipt, Fault> {
    let ack = call(url, session, event)?;
    let message = ack["msg"].as_str().unwrap_or_default().to_owned();
    if ack["ok"] != true {
        return Err(Fault::Failed(SourceError::protocol(format!(
            "the server refused the write: {message}"
        ))));
    }
    Ok(WriteReceipt {
        remote_id: Some(message),
    })
}

/// Open a session, join, wait to be asked, and log in with the account the
/// host reveals.
fn sign_in(url: &str) -> Result<Session, Fault> {
    let account = credential::reveal()
        .map_err(SourceError::protocol)?
        .account
        .ok_or_else(|| SourceError::protocol("the source has no account to sign in with"))?;
    let open = answered(fetch::get_one(&polling(url, None)))?;
    let sid = open
        .strip_prefix('0')
        .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
        .and_then(|json| json["sid"].as_str().map(str::to_owned))
        .ok_or_else(|| SourceError::protocol(format!("the session opened as {open:?}")))?;
    post(url, &sid, "40")?;
    wait_for(url, &sid, |packet| {
        (packet == r#"42["loginRequired"]"#).then(String::new)
    })?;
    let mut session = Session { sid, next: 0 };
    let login = serde_json::json!([
        "login",
        { "username": account.username, "password": account.password, "token": "" }
    ]);
    let ack = call(url, &mut session, &login)?;
    if ack["ok"] != true {
        return Err(Fault::Failed(SourceError::Unauthorized { status: None }));
    }
    Ok(session)
}
