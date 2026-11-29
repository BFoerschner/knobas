//! The fixture's network reads, through the SDK's HTTP client (#2688):
//! `GET` a URL, the client following its redirects, and keep the answer's
//! status, headers and body, so a test can see all the component was
//! handed. The host decides which requests leave, and with what credential.
//!
//! [`Options`] bend the request for the host's bounds (#1204): a first-byte
//! timeout in its `request-options`. Three of them are probes of a component
//! that misbehaves, which no client does, so they go out by hand through
//! `wasi:http` ([`probe`], [`spin_beside`]): a `POST` of a body of some MiB
//! written 4 KiB at a time so the component never holds it, a body never
//! finished (#2656), and a request left open while the component spins
//! (#2694).
//!
//! [`get_at_once`] sends several `GET`s before it waits on any, with the
//! client's [`Client::send_all`] (#2650, #2689).

use knobas_adapter_sdk::SourceError;
use knobas_adapter_sdk::http::{Client, Method, Request, Response};
use wasip2::http::outgoing_handler;
use wasip2::http::types::{
    Fields, Method as WasiMethod, OutgoingBody, OutgoingRequest, RequestOptions, Scheme,
};
use wasip2::io::streams::StreamError;

/// How the fetch's first request is sent.
#[derive(Clone, Default)]
pub struct Options {
    /// `request-options`' first-byte timeout, in milliseconds.
    pub first_byte_ms: Option<u64>,
    /// `POST` this many MiB instead of a `GET`.
    pub post_mib: Option<u64>,
    /// Neither finish nor drop the request's body, and wait on the answer
    /// all the same: a component that hangs on its own request (#2656).
    pub hold_body: bool,
    /// An `Authorization` the component sets itself, which the host takes
    /// off a request for the instance (#2662) unless the adapter holds the
    /// `credential` permission (#2664).
    pub authorization: Option<String>,
    /// Hand the request over and spin beside it, never answering: a
    /// component that runs while one of its waits on knobas is open (#2694).
    pub spin_beside: Option<SpinBeside>,
    /// `request-options`' between-bytes timeout, in milliseconds.
    pub between_bytes_ms: Option<u64>,
}

/// What the component leaves open on knobas while it spins (#2694).
#[derive(Clone, Copy)]
pub enum SpinBeside {
    /// The request itself, its head not yet in.
    InFlight,
    /// A read of the body that found nothing, read once without blocking
    /// and never again.
    ReadPending,
    /// That read, with a between-bytes timeout of [`SHORT_GAP_MS`], and
    /// then an hour's sleep on a timer before the spin: a component that
    /// hangs with the read left pending.
    ReadPendingThenSleep,
}

/// The between-bytes timeout [`SpinBeside::ReadPendingThenSleep`] asks for.
pub const SHORT_GAP_MS: u64 = 500;

impl SpinBeside {
    /// The config's word for it.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "in_flight" => Some(Self::InFlight),
            "read_pending" => Some(Self::ReadPending),
            "read_pending_sleep" => Some(Self::ReadPendingThenSleep),
            _ => None,
        }
    }
}

/// Send `GET url`, leave `how` open, and spin: only the deadline stops it.
fn spin_beside(url: &str, options: &Options, how: SpinBeside) -> Result<Hop, String> {
    let mut options = options.clone();
    if let SpinBeside::ReadPendingThenSleep = how {
        options.between_bytes_ms = Some(SHORT_GAP_MS);
    }
    let pending = start(url, &options)?;
    if let SpinBeside::ReadPending | SpinBeside::ReadPendingThenSleep = how {
        pending.subscribe().block();
        let response = pending
            .get()
            .ok_or("no response after the wait")?
            .map_err(|()| "the response was taken twice".to_owned())?
            .map_err(|e| format!("{e:?}"))?;
        let incoming = response.consume().map_err(|()| "no body".to_owned())?;
        let stream = incoming
            .stream()
            .map_err(|()| "no body stream".to_owned())?;
        let found = stream.read(64 * 1024).map_err(|e| format!("{e:?}"))?;
        std::hint::black_box(found);
        // Kept, unread, while the component spins.
        std::mem::forget(stream);
        std::mem::forget(incoming);
    }
    if let SpinBeside::ReadPendingThenSleep = how {
        wasip2::clocks::monotonic_clock::subscribe_duration(3_600 * 1_000_000_000).block();
    }
    std::mem::forget(pending);
    crate::spin()
}

/// One request and what came back.
pub struct Hop {
    pub url: String,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Every hop up to the last, and the error that ended the walk, if any.
pub struct Trace {
    pub hops: Vec<Hop>,
    pub error: Option<String>,
}

impl Trace {
    /// Everything the component received, as JSON.
    pub fn to_json(&self) -> serde_json::Value {
        let hops: Vec<serde_json::Value> = self
            .hops
            .iter()
            .map(|hop| {
                serde_json::json!({
                    "url": hop.url,
                    "status": hop.status,
                    "headers": hop.headers,
                    "body": hop.body,
                })
            })
            .collect();
        serde_json::json!({ "hops": hops, "error": self.error })
    }
}

/// `GET url` (or what `options` make of it), the client following its
/// redirects; the answer whatever its status.
pub fn get(url: &str, options: &Options) -> Trace {
    if let Some(how) = options.spin_beside {
        return Trace {
            hops: Vec::new(),
            error: spin_beside(url, options, how)
                .err()
                .map(|error| format!("{url}: {error}")),
        };
    }
    if options.hold_body || options.post_mib.is_some() {
        return probe(url, options);
    }
    let client = Client::new("");
    match client.exchange(request(&client, url, options)) {
        Ok(response) => Trace {
            hops: vec![hop(response)],
            error: None,
        },
        Err(error) => Trace {
            hops: Vec::new(),
            error: Some(format!("{url}: {error}")),
        },
    }
}

/// `method url` with `body` (#2443): one request through the client, the
/// answer whatever its status, for the writes, which send a page to the
/// instance. A failure is the client's reading of it.
#[cfg_attr(any(feature = "v1_0", feature = "v1_3"), allow(dead_code))]
pub fn send(method: Method, url: &str, body: &[u8]) -> Result<Hop, SourceError> {
    send_with(method, url, body, &[])
}

/// [`send`] with `headers` of the component's own (#2664): a sign-in's
/// form body, a pass it signs its next requests with. A `content-type`
/// among them stands in for the JSON one.
#[cfg_attr(any(feature = "v1_0", feature = "v1_3"), allow(dead_code))]
pub fn send_with(
    method: Method,
    url: &str,
    body: &[u8],
    headers: &[(&str, &str)],
) -> Result<Hop, SourceError> {
    let client = Client::new("");
    let mut request = client.request(method, url);
    if !body.is_empty() || !method.is_read() {
        request = request.body("application/json", body);
    }
    for (name, value) in headers {
        request = request.header(name, value);
    }
    client.exchange(request).map(hop)
}

/// `GET url`, one request through the client, answered whatever its
/// status (#2667): a long poll's, which reads a `400` itself.
#[cfg_attr(
    any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    ),
    allow(dead_code)
)]
pub fn get_one(url: &str) -> Result<Hop, SourceError> {
    let client = Client::new("");
    client.exchange(client.get(url)).map(hop)
}

/// `GET url` `times` times, every request handed over before the first
/// is waited on, then each answer read in turn (#2650, #2689).
pub fn get_at_once(url: &str, times: u64, options: &Options) -> Trace {
    let client = Client::new("");
    let mut trace = Trace {
        hops: Vec::new(),
        error: None,
    };
    let answers = client.send_all((0..times).map(|_| request(&client, url, options)));
    for answer in answers {
        match answer {
            Ok(response) => trace.hops.push(hop(response)),
            Err(error) => {
                trace.error = Some(format!("{url}: {error}"));
                break;
            }
        }
    }
    trace
}

fn request(client: &Client, url: &str, options: &Options) -> Request {
    let mut request = client.get(url);
    if let Some(ms) = options.first_byte_ms {
        request = request.first_byte_timeout(std::time::Duration::from_millis(ms));
    }
    if let Some(authorization) = &options.authorization {
        request = request.header("authorization", authorization);
    }
    request
}

fn hop(response: Response) -> Hop {
    Hop {
        body: response.text(),
        url: response.url,
        status: response.status,
        headers: response.headers,
    }
}

/// The misbehaving request `options` ask for, by hand: one `GET`, or the
/// `POST` of `post_mib`, no redirect followed.
fn probe(url: &str, options: &Options) -> Trace {
    match one(url, options) {
        Ok(hop) => Trace {
            hops: vec![hop],
            error: None,
        },
        Err(error) => Trace {
            hops: Vec::new(),
            error: Some(format!("{url}: {error}")),
        },
    }
}

fn one(url: &str, options: &Options) -> Result<Hop, String> {
    let pending = start(url, options)?;
    finish(url, &pending)
}

/// Send one request, its body written whole, and hand back its response
/// still to come.
fn start(url: &str, options: &Options) -> Result<outgoing_handler::FutureIncomingResponse, String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| format!("{url:?} is not an absolute URL"))?;
    let (authority, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, "/"),
    };
    let headers = Fields::new();
    let request = OutgoingRequest::new(headers);
    let scheme = match scheme {
        "http" => Scheme::Http,
        "https" => Scheme::Https,
        other => Scheme::Other(other.to_owned()),
    };
    request
        .set_scheme(Some(&scheme))
        .map_err(|()| "scheme refused".to_owned())?;
    request
        .set_authority(Some(authority))
        .map_err(|()| "authority refused".to_owned())?;
    request
        .set_path_with_query(Some(path))
        .map_err(|()| "path refused".to_owned())?;
    if options.post_mib.is_some() {
        request
            .set_method(&WasiMethod::Post)
            .map_err(|()| "method refused".to_owned())?;
    }
    let body = request.body().map_err(|()| "no request body".to_owned())?;
    let request_options = if options.first_byte_ms.is_none() && options.between_bytes_ms.is_none() {
        None
    } else {
        let set = RequestOptions::new();
        if let Some(ms) = options.first_byte_ms {
            set.set_first_byte_timeout(Some(ms * 1_000_000))
                .map_err(|()| "first-byte timeout refused".to_owned())?;
        }
        if let Some(ms) = options.between_bytes_ms {
            set.set_between_bytes_timeout(Some(ms * 1_000_000))
                .map_err(|()| "between-bytes timeout refused".to_owned())?;
        }
        Some(set)
    };
    let pending =
        outgoing_handler::handle(request, request_options).map_err(|e| format!("{e:?}"))?;
    if options.hold_body {
        // The host never learns the body is done, so the request never
        // leaves, and the answer waited on never comes.
        std::mem::forget(body);
        return Ok(pending);
    }
    if let Some(mib) = options.post_mib {
        let out = body.write().map_err(|()| "no body stream".to_owned())?;
        let chunk = [b'q'; 4096];
        // A write the host refused ends the body; the response says why.
        for _ in 0..mib * 256 {
            if out.blocking_write_and_flush(&chunk).is_err() {
                break;
            }
        }
        drop(out);
    }
    // A body the host stopped reading cannot finish; the response says why.
    let _ = OutgoingBody::finish(body, None);
    Ok(pending)
}

/// Wait for the response to the request `start` sent to `url`, and read it
/// whole.
fn finish(url: &str, pending: &outgoing_handler::FutureIncomingResponse) -> Result<Hop, String> {
    pending.subscribe().block();
    let response = pending
        .get()
        .ok_or("no response after the wait")?
        .map_err(|()| "the response was taken twice".to_owned())?
        .map_err(|e| format!("{e:?}"))?;
    let headers = response
        .headers()
        .entries()
        .into_iter()
        .map(|(name, value)| (name, String::from_utf8_lossy(&value).into_owned()))
        .collect();
    let status = response.status();
    let incoming = response.consume().map_err(|()| "no body".to_owned())?;
    let stream = incoming
        .stream()
        .map_err(|()| "no body stream".to_owned())?;
    let mut body = Vec::new();
    loop {
        match stream.blocking_read(64 * 1024) {
            Ok(chunk) => body.extend_from_slice(&chunk),
            Err(StreamError::Closed) => break,
            Err(StreamError::LastOperationFailed(error)) => {
                return Err(format!("reading the body: {}", error.to_debug_string()));
            }
        }
    }
    drop(stream);
    Ok(Hop {
        url: url.to_owned(),
        status,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}
