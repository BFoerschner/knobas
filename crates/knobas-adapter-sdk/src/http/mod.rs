//! The SDK's HTTP client (#2688, #2689): what a component sends its requests
//! with, so it reads a source as the built-in adapters' client
//! (`knobas_http`) does without copying one.
//!
//! ```no_run
//! use knobas_adapter_sdk::http::Client;
//! use knobas_adapter_sdk::SourceError;
//!
//! # fn memos(base_url: &str) -> Result<(), SourceError> {
//! let client = Client::new(base_url);
//! let memos: Vec<serde_json::Value> = client.get_json("/memos.json")?;
//! let receipt = client.send(client.post("/memos").json(&serde_json::json!({"title": "Tide"})))?;
//! let [one, two] = client.send_all([client.get("/memos/1"), client.get("/memos/2")])
//!     .try_into().unwrap();
//! # Ok(()) }
//! ```
//!
//! * **Reads follow redirects**, up to [`MAX_REDIRECTS`]; a write never does:
//!   a write answered with a redirect is refused, as a built-in's is. The
//!   credential and the component's own `Authorization` are not carried to
//!   another origin.
//! * **A body is capped**, [`MAX_BODY`] unless [`Client::with_max_body`]
//!   says otherwise. Past it the read fails, naming the cap.
//! * **A failure reads as a built-in's does**: 401 and 403 are
//!   [`SourceError::Unauthorized`] with the status, a request that never
//!   connected is [`SourceError::Unreachable`], another status is
//!   [`SourceError::Protocol`] with the status and an excerpt of the body,
//!   and knobas' own rate limit is a status-less `Protocol` the write queue
//!   sends again. A write is sent once: one that left and got no answer, or
//!   that a gateway answered `502` or `504`, is [`SourceError::Unconfirmed`],
//!   which the write queue holds for a person to check. The status rides on
//!   the error ([`SourceError::status`]), so a `404` is told apart there.
//! * **Several requests at once**: [`Client::send_all`] hands every request
//!   to the host before it waits on any. The host drives them together
//!   under the source's quota; in a sync up to eight at a time to the
//!   instance, two while a person reads that server, as a built-in's are.
//! * **Page walks**: [`walk`], the built-ins' walk over page numbers, offsets
//!   and continuation links.
//!
//! What it leaves to the host ([`docs/adapters/http.md`]): the credential,
//! the pacing, a read the server hung up on (sent once more), the
//! `User-Agent`, compression, and the per-request timeouts (30 s to the
//! head, 30 s between pieces of the body). It retries nothing itself.
//!
//! Off `wasm32-wasip2` (an adapter's `cargo test`) there is no network:
//! every request fails as [`SourceError::Unreachable`], and only an
//! adapter's pure code tests there.
//!
//! [`docs/adapters/http.md`]: https://github.com/BFoerschner/knobas/blob/main/docs/adapters/http.md

mod read;
pub mod walk;
mod wire;

use std::time::Duration;

use knobas_source::SourceError;

pub use read::BODY_EXCERPT;
use wire::{Answer, Outgoing, Wire};

/// The most bytes of one answer's body a client reads by default: the
/// built-ins' `knobas_http::MAX_BODY`.
pub const MAX_BODY: u64 = 32 * 1024 * 1024;

/// The most redirects a read follows, as the built-ins' client does.
pub const MAX_REDIRECTS: usize = 10;

/// How a caller turns a failing answer's body into the message the error
/// carries; `None` keeps the excerpt of the raw body. What it returns is
/// excerpted too. The built-ins' `knobas_http::BodyMessage`.
pub type BodyMessage = fn(body: &str) -> Option<String>;

/// How a caller reads a **403** body for a refusal of the request rather
/// than of the credential: `Some(message)` makes it a
/// [`SourceError::Protocol`] carrying that message, which the write queue
/// records as a refusal; `None` keeps [`SourceError::Unauthorized`]. The
/// built-ins' `knobas_http::ForbiddenReading`.
pub type ForbiddenReading = fn(body: &str) -> Option<String>;

/// A request's method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    /// Whether it is a read (`GET`, `HEAD`): followed through a redirect,
    /// and read as failed rather than unconfirmed when its answer is lost.
    #[must_use]
    pub fn is_read(self) -> bool {
        matches!(self, Self::Get | Self::Head)
    }
}

/// The client of one source: its address, and how it reads a body.
#[derive(Debug, Clone)]
pub struct Client {
    base_url: String,
    max_body: u64,
    body_message: Option<BodyMessage>,
    forbidden: Option<ForbiddenReading>,
}

impl Client {
    /// The client for the source at `base_url` (the instance's `base_url`).
    #[must_use]
    pub fn new(base_url: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            max_body: MAX_BODY,
            body_message: None,
            forbidden: None,
        }
    }

    /// Read at most `cap` bytes of one answer's body.
    #[must_use]
    pub fn with_max_body(self, cap: u64) -> Self {
        Self {
            max_body: cap,
            ..self
        }
    }

    /// Read a failing answer's body with `read` for the error's message.
    #[must_use]
    pub fn with_body_message(self, read: BodyMessage) -> Self {
        Self {
            body_message: Some(read),
            ..self
        }
    }

    /// Read a 403's body with `read` for a refusal of the request.
    #[must_use]
    pub fn with_forbidden_reading(self, read: ForbiddenReading) -> Self {
        Self {
            forbidden: Some(read),
            ..self
        }
    }

    /// The absolute URL for `path`: the base URL and `path` joined by one
    /// slash, a prefix in the base URL kept. An absolute URL is kept as it
    /// is.
    #[must_use]
    pub fn url_for(&self, path: &str) -> String {
        if is_absolute(path) {
            path.to_owned()
        } else {
            format!("{}/{}", self.base_url, path.trim_start_matches('/'))
        }
    }

    /// A request for `path` (see [`Client::url_for`]).
    #[must_use]
    pub fn request(&self, method: Method, path: &str) -> Request {
        Request {
            method,
            url: self.url_for(path),
            headers: Vec::new(),
            body: Vec::new(),
            first_byte: None,
            between_bytes: None,
            once: !method.is_read(),
            refused: None,
        }
    }

    /// `GET path`.
    #[must_use]
    pub fn get(&self, path: &str) -> Request {
        self.request(Method::Get, path)
    }

    /// `POST path`.
    #[must_use]
    pub fn post(&self, path: &str) -> Request {
        self.request(Method::Post, path)
    }

    /// `PUT path`.
    #[must_use]
    pub fn put(&self, path: &str) -> Request {
        self.request(Method::Put, path)
    }

    /// Send `request` and read its answer, which must be a success.
    ///
    /// # Errors
    ///
    /// The fault the failure means, as the module docs say: a status that
    /// is not a success, a write's redirect, a body past the cap or broken
    /// off, a request that got no answer.
    pub fn send(&self, request: Request) -> Result<Response, SourceError> {
        send_on(&wire::host(), self, request)
    }

    /// Send `request` and read its answer, whatever its status: for a
    /// caller that reads a status itself. A read still follows redirects; a
    /// write's redirect comes back as it is.
    ///
    /// # Errors
    ///
    /// A request that got no answer, or a body past the cap or broken off.
    pub fn exchange(&self, request: Request) -> Result<Response, SourceError> {
        exchange_on(&wire::host(), self, request)
    }

    /// Send every request before waiting on any, and read each answer as
    /// [`Client::send`] does, in the order given. One request's failure is
    /// its own: the others' answers are kept.
    pub fn send_all(
        &self,
        requests: impl IntoIterator<Item = Request>,
    ) -> Vec<Result<Response, SourceError>> {
        send_all_on(&wire::host(), self, requests)
    }

    /// `GET path`, its JSON body decoded as `T`.
    ///
    /// # Errors
    ///
    /// As [`Client::send`], or [`SourceError::Protocol`] when the body is
    /// not the JSON `T` asks for.
    pub fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, SourceError> {
        self.send(self.get(path))?.json()
    }
}

/// One request, built from a [`Client`] and sent by it.
#[derive(Debug, Clone)]
pub struct Request {
    method: Method,
    url: String,
    /// Names lower case.
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    first_byte: Option<Duration>,
    between_bytes: Option<Duration>,
    /// Read as a request sent once (every write is).
    once: bool,
    /// Why the request cannot be sent, found while it was built (a body
    /// that does not encode).
    refused: Option<String>,
}

impl Request {
    /// The method.
    #[must_use]
    pub fn method(&self) -> Method {
        self.method
    }

    /// The absolute URL.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Set the header `name` to `value`, in place of one set before. The
    /// host replaces a `User-Agent`, and drops an `Authorization` to the
    /// source unless the adapter holds the `credential` permission.
    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        let name = name.to_ascii_lowercase();
        self.headers.retain(|(n, _)| *n != name);
        self.headers.push((name, value.to_owned()));
        self
    }

    /// Add `pairs` to the URL's query, form-encoded.
    #[must_use]
    pub fn query(mut self, pairs: &[(&str, &str)]) -> Self {
        for (name, value) in pairs {
            let join = if self.url.contains('?') { '&' } else { '?' };
            self.url = format!("{}{join}{}={}", self.url, form(name), form(value));
        }
        self
    }

    /// A JSON body, with its content type.
    #[must_use]
    pub fn json<T: serde::Serialize + ?Sized>(self, body: &T) -> Self {
        match serde_json::to_vec(body) {
            Ok(bytes) => self.body("application/json", bytes),
            Err(error) => Self {
                refused: Some(format!("the body does not encode as JSON: {error}")),
                ..self
            },
        }
    }

    /// A form body (`application/x-www-form-urlencoded`).
    #[must_use]
    pub fn form(self, pairs: &[(&str, &str)]) -> Self {
        let body = pairs
            .iter()
            .map(|(name, value)| format!("{}={}", form(name), form(value)))
            .collect::<Vec<_>>()
            .join("&");
        self.body("application/x-www-form-urlencoded", body.into_bytes())
    }

    /// A body of `content_type`.
    #[must_use]
    pub fn body(self, content_type: &str, bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            body: bytes.into(),
            ..self.header("content-type", content_type)
        }
    }

    /// Give up on the answer's head after `wait`, where that is shorter
    /// than the host's 30 s.
    #[must_use]
    pub fn first_byte_timeout(self, wait: Duration) -> Self {
        Self {
            first_byte: Some(wait),
            ..self
        }
    }

    /// Give up on the body when two pieces of it are further apart than
    /// `wait`, where that is shorter than the host's 30 s.
    #[must_use]
    pub fn between_bytes_timeout(self, wait: Duration) -> Self {
        Self {
            between_bytes: Some(wait),
            ..self
        }
    }

    /// Read this read as one sent once and never again, as every write is,
    /// and as a built-in's request sent with `no_retry` is: an answer lost
    /// after it left, or a gateway's `502` or `504`, is
    /// [`SourceError::Unconfirmed`] rather than a failed read. For a read
    /// the host sends once, a secret read: a page shows such a fault as the
    /// source not answering, where it shows a protocol error as one of its
    /// own.
    #[must_use]
    pub fn sent_once(self) -> Self {
        Self { once: true, ..self }
    }

    /// The headers as they go out: `accept: application/json` unless one
    /// is set, and a length for a body or a write.
    fn wire_headers(&self) -> Vec<(String, String)> {
        let mut headers = self.headers.clone();
        if !headers.iter().any(|(n, _)| n == "accept") {
            headers.insert(0, ("accept".into(), "application/json".into()));
        }
        if !self.body.is_empty() || !self.method.is_read() {
            // A length, so the server reads the body without a chunked frame.
            headers.retain(|(n, _)| n != "content-length");
            headers.push(("content-length".into(), self.body.len().to_string()));
        }
        headers
    }
}

/// One answer, read whole.
#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    /// Header names lower case, in the order they came.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Where the answer came from: the last redirect's target after a read
    /// that followed one.
    pub url: String,
}

impl Response {
    /// The first header named `name`, in any case.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The body as text, lossily.
    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The body decoded as JSON of type `T`.
    ///
    /// # Errors
    ///
    /// [`SourceError::Protocol`] naming the URL, when it is not.
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, SourceError> {
        serde_json::from_slice(&self.body)
            .map_err(|error| SourceError::protocol(format!("decoding {}: {error}", self.url)))
    }
}

/// An answer before the client reads it: the response, and whether its body
/// was cut at the cap or broke off.
struct Read {
    response: Response,
    over_cap: bool,
    broke: Option<read::Fault>,
    method: Method,
    once: bool,
}

fn send_on<W: Wire>(wire: &W, client: &Client, request: Request) -> Result<Response, SourceError> {
    let pending = start(wire, &request)?;
    check(client, finish(wire, client, request, pending)?)
}

fn exchange_on<W: Wire>(
    wire: &W,
    client: &Client,
    request: Request,
) -> Result<Response, SourceError> {
    let pending = start(wire, &request)?;
    whole(client, finish(wire, client, request, pending)?)
}

fn send_all_on<W: Wire>(
    wire: &W,
    client: &Client,
    requests: impl IntoIterator<Item = Request>,
) -> Vec<Result<Response, SourceError>> {
    // Every request handed over, its body finished, before any answer is
    // waited on: the host drives them together from there.
    let started: Vec<_> = requests
        .into_iter()
        .map(|request| {
            let pending = start(wire, &request);
            (request, pending)
        })
        .collect();
    started
        .into_iter()
        .map(|(request, pending)| check(client, finish(wire, client, request, pending?)?))
        .collect()
}

/// Hand `request` over.
fn start<W: Wire>(wire: &W, request: &Request) -> Result<W::Pending, SourceError> {
    if let Some(why) = &request.refused {
        return Err(SourceError::protocol(format!("{}: {why}", request.url)));
    }
    let headers = request.wire_headers();
    wire.start(&Outgoing {
        method: request.method,
        url: &request.url,
        headers: &headers,
        body: &request.body,
        first_byte: request.first_byte,
        between_bytes: request.between_bytes,
    })
    .map_err(|fault| read::transport(&fault, request.once, &request.url))
}

/// Wait for `pending`'s answer, following a read's redirects.
fn finish<W: Wire>(
    wire: &W,
    client: &Client,
    mut request: Request,
    mut pending: W::Pending,
) -> Result<Read, SourceError> {
    let mut followed = 0;
    loop {
        let answer: Answer = wire
            .finish(pending, client.max_body)
            .map_err(|fault| read::transport(&fault, request.once, &request.url))?;
        let location = answer
            .headers
            .iter()
            .find(|(n, _)| n == "location")
            .map(|(_, v)| v.clone());
        if let Some(location) = location
            && request.method.is_read()
            && matches!(answer.status, 301 | 302 | 303 | 307 | 308)
        {
            if followed == MAX_REDIRECTS {
                return Err(SourceError::protocol(format!(
                    "{}: more than {MAX_REDIRECTS} redirects",
                    request.url
                )));
            }
            followed += 1;
            let next = resolve(&request.url, &location);
            if origin(&next) != origin(&request.url) {
                // Never a credential to another origin, as a browser's and
                // reqwest's redirects do not carry one (reqwest's list).
                request.headers.retain(|(n, _)| {
                    !matches!(
                        n.as_str(),
                        "authorization"
                            | "proxy-authorization"
                            | "cookie"
                            | "cookie2"
                            | "www-authenticate"
                    )
                });
            }
            request.url = next;
            pending = start(wire, &request)?;
            continue;
        }
        return Ok(Read {
            response: Response {
                status: answer.status,
                headers: answer.headers,
                body: answer.body,
                url: request.url,
            },
            over_cap: answer.over_cap,
            broke: answer.broke,
            method: request.method,
            once: request.once,
        });
    }
}

/// The answer whatever its status, once its body was read whole.
fn whole(client: &Client, read: Read) -> Result<Response, SourceError> {
    let url = &read.response.url;
    if read.over_cap {
        return Err(SourceError::protocol(format!(
            "{url}: {}",
            read::over_cap(client.max_body)
        )));
    }
    if let Some(fault) = &read.broke {
        return Err(SourceError::protocol(format!(
            "{url}: the answer's body broke off: {}",
            fault.code
        )));
    }
    Ok(read.response)
}

/// The answer, which must be a success.
fn check(client: &Client, read: Read) -> Result<Response, SourceError> {
    let status = read.response.status;
    if (200..300).contains(&status) {
        return whole(client, read);
    }
    if !read.method.is_read() && (300..400).contains(&status) {
        return Err(read::redirected(status, read.response.header("location")));
    }
    // A body past the cap says so in place of an excerpt, and one that broke
    // off says nothing: the status keeps its class either way.
    let body = if read.over_cap {
        read::over_cap(client.max_body)
    } else if read.broke.is_some() {
        String::new()
    } else {
        read.response.text()
    };
    Err(read::status(
        read.once,
        status,
        &body,
        client.body_message,
        client.forbidden,
    ))
}

/// `location` resolved against `base`: absolute, scheme-relative, rooted at
/// the host, or relative to `base`'s directory.
fn resolve(base: &str, location: &str) -> String {
    if is_absolute(location) {
        return location.to_owned();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("http", base));
    if let Some(elsewhere) = location.strip_prefix("//") {
        return format!("{scheme}://{elsewhere}");
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    if location.starts_with('/') {
        return format!("{scheme}://{authority}{location}");
    }
    let path = &rest[authority.len()..];
    let path = path.split(['?', '#']).next().unwrap_or("");
    let directory = path.rsplit_once('/').map_or("", |(dir, _)| dir);
    format!("{scheme}://{authority}{directory}/{location}")
}

/// Whether `url` starts with a scheme and `://`, as `https://host/x` does
/// and `/login?next=https://host/x` does not.
fn is_absolute(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// A URL's scheme and authority, lower case.
fn origin(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    format!("{scheme}://{authority}").to_ascii_lowercase()
}

/// `text` form-encoded: unreserved characters as they are, a space as `+`,
/// every other byte `%XX`.
fn form(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'*' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests;
