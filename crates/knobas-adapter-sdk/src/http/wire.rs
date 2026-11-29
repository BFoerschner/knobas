//! The one door onto the network: `wasi:http` 0.2's outgoing handler, behind
//! a seam ([`Wire`]) the client's own tests stand a scripted server in for.
//!
//! A request is sent in two steps, so several can be in flight at once
//! (#2689): [`Wire::start`] hands the request to the host and writes its body
//! whole, and [`Wire::finish`] waits for the answer and reads it. The host
//! drives every request it was handed together from the moment its body is
//! finished, under the instance's quota and the in-flight cap of the call's
//! lane (#2650).

use std::time::Duration;

use super::Method;
use super::read::{Fault, Stage};

/// One request as it goes on the wire: header names lower case.
#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
pub(crate) struct Outgoing<'a> {
    pub(crate) method: Method,
    pub(crate) url: &'a str,
    pub(crate) headers: &'a [(String, String)],
    pub(crate) body: &'a [u8],
    pub(crate) first_byte: Option<Duration>,
    pub(crate) between_bytes: Option<Duration>,
}

/// An answer, read up to the cap.
#[derive(Debug, Clone, Default)]
pub(crate) struct Answer {
    pub(crate) status: u16,
    /// Header names lower case, in the order they came.
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
    /// The body ran past the cap; `body` holds what was read before it.
    pub(crate) over_cap: bool,
    /// The body broke off after the head came.
    pub(crate) broke: Option<Fault>,
}

/// Where requests go: the host's outgoing handler, or a test's script.
pub(crate) trait Wire {
    /// A request handed over whose answer is still to come.
    type Pending;
    /// Hand `request` over and write its body whole.
    fn start(&self, request: &Outgoing<'_>) -> Result<Self::Pending, Fault>;
    /// Wait for `pending`'s answer and read at most `cap` bytes of its body.
    fn finish(&self, pending: Self::Pending, cap: u64) -> Result<Answer, Fault>;
}

/// The wire a client sends on: the host's, in a component.
#[cfg(target_family = "wasm")]
pub(crate) fn host() -> Wasi {
    Wasi
}

/// The wire a client sends on: none off `wasm32-wasip2`, where there is no
/// outgoing handler (what an adapter's `cargo test` builds).
#[cfg(not(target_family = "wasm"))]
pub(crate) fn host() -> Offline {
    Offline
}

/// No network: every request fails as one that never connected, so an
/// adapter's pure code still tests on the host target.
#[cfg(not(target_family = "wasm"))]
pub(crate) struct Offline;

#[cfg(not(target_family = "wasm"))]
impl Wire for Offline {
    type Pending = std::convert::Infallible;
    fn start(&self, _request: &Outgoing<'_>) -> Result<Self::Pending, Fault> {
        Err(Fault {
            stage: Stage::NeverConnected,
            code: "no network off wasm32-wasip2".into(),
        })
    }
    fn finish(&self, pending: Self::Pending, _cap: u64) -> Result<Answer, Fault> {
        match pending {}
    }
}

/// `wasi:http` 0.2 through the `wasip2` crate. Compiled on every target, so
/// the host's clippy sees it; called only in a component.
#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
pub(crate) struct Wasi;

/// The stage a `wasi:http` error code says a request reached, and its name.
#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
fn fault_of(code: &wasip2::http::types::ErrorCode) -> Fault {
    use wasip2::http::types::ErrorCode as E;
    let stage = match code {
        E::ConnectionLimitReached => Stage::NotSent,
        E::DnsTimeout
        | E::DnsError(_)
        | E::DestinationNotFound
        | E::DestinationUnavailable
        | E::DestinationIpProhibited
        | E::DestinationIpUnroutable
        | E::ConnectionRefused
        | E::ConnectionTimeout
        | E::TlsProtocolError
        | E::TlsCertificateError
        | E::TlsAlertReceived(_) => Stage::NeverConnected,
        E::HttpRequestDenied
        | E::HttpRequestLengthRequired
        | E::HttpRequestBodySize(_)
        | E::HttpRequestMethodInvalid
        | E::HttpRequestUriInvalid
        | E::HttpRequestUriTooLong
        | E::HttpRequestHeaderSectionSize(_)
        | E::HttpRequestHeaderSize(_)
        | E::HttpRequestTrailerSectionSize(_)
        | E::HttpRequestTrailerSize(_)
        | E::ConfigurationError => Stage::Refused,
        E::ConnectionReadTimeout | E::ConnectionWriteTimeout | E::HttpResponseTimeout => {
            Stage::Lost { timeout: true }
        }
        _ => Stage::Lost { timeout: false },
    };
    let debug = format!("{code:?}");
    Fault {
        stage,
        code: debug
            .strip_prefix("ErrorCode::")
            .unwrap_or(&debug)
            .to_owned(),
    }
}

#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
fn refused(what: impl Into<String>) -> Fault {
    Fault {
        stage: Stage::Refused,
        code: what.into(),
    }
}

#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
fn lost(what: impl Into<String>) -> Fault {
    Fault {
        stage: Stage::Lost { timeout: false },
        code: what.into(),
    }
}

impl Wire for Wasi {
    type Pending = wasip2::http::outgoing_handler::FutureIncomingResponse;

    fn start(&self, request: &Outgoing<'_>) -> Result<Self::Pending, Fault> {
        use wasip2::http::outgoing_handler;
        use wasip2::http::types::{
            Fields, Method as WasiMethod, OutgoingBody, OutgoingRequest, RequestOptions, Scheme,
        };

        let (scheme, rest) = request
            .url
            .split_once("://")
            .ok_or_else(|| refused(format!("{:?} is not an absolute URL", request.url)))?;
        let (authority, path) = match rest.find(['/', '?']) {
            Some(at) if rest.as_bytes()[at] == b'?' => (&rest[..at], format!("/{}", &rest[at..])),
            Some(at) => (&rest[..at], rest[at..].to_owned()),
            None => (rest, "/".to_owned()),
        };
        let headers = Fields::new();
        for (name, value) in request.headers {
            headers
                .append(name, value.as_bytes())
                .map_err(|e| refused(format!("the header {name} was refused: {e:?}")))?;
        }
        let outgoing = OutgoingRequest::new(headers);
        let scheme = match scheme {
            "http" => Scheme::Http,
            "https" => Scheme::Https,
            other => Scheme::Other(other.to_owned()),
        };
        outgoing
            .set_scheme(Some(&scheme))
            .map_err(|()| refused("the scheme was refused"))?;
        outgoing
            .set_authority(Some(authority))
            .map_err(|()| refused("the authority was refused"))?;
        outgoing
            .set_path_with_query(Some(&path))
            .map_err(|()| refused("the path was refused"))?;
        let method = match request.method {
            Method::Get => WasiMethod::Get,
            Method::Head => WasiMethod::Head,
            Method::Post => WasiMethod::Post,
            Method::Put => WasiMethod::Put,
            Method::Patch => WasiMethod::Patch,
            Method::Delete => WasiMethod::Delete,
        };
        outgoing
            .set_method(&method)
            .map_err(|()| refused("the method was refused"))?;
        let body = outgoing
            .body()
            .map_err(|()| refused("the request has no body"))?;
        let options = match (request.first_byte, request.between_bytes) {
            (None, None) => None,
            (first_byte, between_bytes) => {
                let set = RequestOptions::new();
                let nanos = |d: Duration| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
                if let Some(d) = first_byte {
                    set.set_first_byte_timeout(Some(nanos(d)))
                        .map_err(|()| refused("the first-byte timeout was refused"))?;
                }
                if let Some(d) = between_bytes {
                    set.set_between_bytes_timeout(Some(nanos(d)))
                        .map_err(|()| refused("the between-bytes timeout was refused"))?;
                }
                Some(set)
            }
        };
        let pending = outgoing_handler::handle(outgoing, options).map_err(|e| fault_of(&e))?;
        if !request.body.is_empty() {
            let stream = body
                .write()
                .map_err(|()| refused("the request has no body stream"))?;
            for chunk in request.body.chunks(4096) {
                // A body the host stopped reading (past its cap): the
                // answer says why.
                if stream.blocking_write_and_flush(chunk).is_err() {
                    break;
                }
            }
            drop(stream);
        }
        // Finished whole before any answer is waited on: the host counts a
        // request's wait from here (#2656), and only then sends it.
        let _ = OutgoingBody::finish(body, None);
        Ok(pending)
    }

    fn finish(&self, pending: Self::Pending, cap: u64) -> Result<Answer, Fault> {
        use wasip2::io::streams::StreamError;

        pending.subscribe().block();
        let response = pending
            .get()
            .ok_or_else(|| lost("no answer after the wait"))?
            .map_err(|()| lost("the answer was taken twice"))?
            .map_err(|e| fault_of(&e))?;
        let status = response.status();
        let headers = response
            .headers()
            .entries()
            .into_iter()
            .map(|(name, value)| {
                (
                    name.to_ascii_lowercase(),
                    String::from_utf8_lossy(&value).into_owned(),
                )
            })
            .collect();
        let mut answer = Answer {
            status,
            headers,
            ..Answer::default()
        };
        let incoming = response.consume().map_err(|()| lost("no answer body"))?;
        let stream = incoming
            .stream()
            .map_err(|()| lost("no answer body stream"))?;
        loop {
            match stream.blocking_read(64 * 1024) {
                Ok(chunk) => {
                    answer.body.extend_from_slice(&chunk);
                    if answer.body.len() as u64 > cap {
                        answer.over_cap = true;
                        break;
                    }
                }
                Err(StreamError::Closed) => break,
                Err(StreamError::LastOperationFailed(error)) => {
                    let code = wasip2::http::types::http_error_code(&error);
                    answer.broke = Some(match code {
                        Some(code) => fault_of(&code),
                        None => lost(error.to_debug_string()),
                    });
                    break;
                }
            }
        }
        drop(stream);
        Ok(answer)
    }
}
