//! How a failure reads: the built-ins' fault readings (`knobas_http`'s
//! `classify`), for a request that went through `wasi:http`.
//!
//! One mapping, the same as every built-in adapter's (interfaces §4.1): 401
//! **and** 403 are [`SourceError::Unauthorized`] with the status; a request
//! that never connected is [`SourceError::Unreachable`]; every other answer
//! is [`SourceError::Protocol`] with the status and an excerpt of the body.
//! A write is sent once and never again (the host never repeats one), so it
//! reads as a built-in's write sent with `no_retry` does (#1125, #1821): one
//! that reached the source and got no answer, or a gateway's `502`/`504`, is
//! [`SourceError::Unconfirmed`], which the write queue holds for a person
//! rather than sending twice. So does a read the caller marks as sent once
//! ([`Request::sent_once`](super::Request::sent_once)): a secret read, which
//! the host never repeats either.
//!
//! The SDK's tests hold every reading here to `knobas_http`'s own, status by
//! status.

use knobas_source::SourceError;

use super::{BodyMessage, ForbiddenReading};

/// How much of an error body reaches a message: `knobas_http`'s
/// `classify::BODY_EXCERPT`.
pub const BODY_EXCERPT: usize = 400;

/// Where a request that failed without an answer had got to, as the host's
/// `wasi:http` error code says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// knobas' own rate limit had no room for it within its wait
    /// (`connection-limit-reached`): nothing left the machine.
    NotSent,
    /// The host refused the request itself before it left: a body past the
    /// memory cap, a URI it cannot send.
    Refused,
    /// No connection opened: refused (an allowlist refusal reads the same),
    /// DNS, a connect timeout, TLS.
    NeverConnected,
    /// It left, and no answer came that could be read: the server hung up,
    /// the head was late, the answer broke the protocol.
    Lost {
        /// Whether the code is a timeout, which a built-in reads as
        /// unreachable on a read.
        timeout: bool,
    },
}

/// A request that failed without an answer: the stage, and the error
/// code's name (`ConnectionRefused`) for the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fault {
    pub(crate) stage: Stage,
    pub(crate) code: String,
}

/// The fault a request that got no answer means. `once`: the request is
/// sent once and never again (a write, or a read marked so), so one that
/// left may have been acted on.
pub(crate) fn transport(fault: &Fault, once: bool, url: &str) -> SourceError {
    let code = &fault.code;
    match fault.stage {
        // knobas' own quota, or the call's request cap: `Protocol` with no
        // status, as a built-in's send reports the same stop. On the quota
        // the host marked the call, so the write queue sends such a write
        // again rather than reading it as refused.
        Stage::NotSent => SourceError::protocol(format!(
            "{url}: knobas had no room for this request (its rate limit, or the requests one \
             call may send), so it was not sent ({code})"
        )),
        Stage::Refused => SourceError::protocol(format!(
            "{url}: knobas refused the request before it left ({code})"
        )),
        Stage::NeverConnected => SourceError::Unreachable(format!("{url}: {code}")),
        // It may have landed: never sent again, held for a person to check.
        Stage::Lost { .. } if once => SourceError::Unconfirmed {
            status: None,
            message: format!("{url}: no answer to a request sent once: {code}"),
        },
        Stage::Lost { timeout: true } => SourceError::Unreachable(format!("{url}: {code}")),
        Stage::Lost { timeout: false } => SourceError::protocol(format!("{url}: {code}")),
    }
}

/// The fault a non-success status means: `knobas_http::response_error`,
/// then, for a request sent `once`, `once_sent`.
pub(crate) fn status(
    once: bool,
    status: u16,
    body: &str,
    body_message: Option<BodyMessage>,
    forbidden: Option<ForbiddenReading>,
) -> SourceError {
    let error = response_error(status, body, body_message, forbidden);
    if once { once_sent(error) } else { error }
}

/// `knobas_http::response_error`: the caller's [`ForbiddenReading`] on a
/// 403 first, then [`status_error`].
fn response_error(
    status: u16,
    body: &str,
    body_message: Option<BodyMessage>,
    forbidden: Option<ForbiddenReading>,
) -> SourceError {
    if status == 403
        && let Some(message) = forbidden.and_then(|read| read(body))
    {
        return SourceError::Protocol {
            status: Some(status),
            message: format!("HTTP {}: {}", Status(status), excerpt(&message)),
        };
    }
    status_error(status, body, body_message)
}

/// `knobas_http::status_error`.
fn status_error(status: u16, body: &str, body_message: Option<BodyMessage>) -> SourceError {
    match status {
        401 | 403 => SourceError::Unauthorized {
            status: Some(status),
        },
        code => {
            let message = match body_message.and_then(|read| read(body)) {
                Some(lifted) => excerpt(&lifted),
                None => excerpt(body),
            };
            SourceError::Protocol {
                status: Some(code),
                message: format!("HTTP {}: {message}", Status(code)),
            }
        }
    }
}

/// `knobas_http::classify::once_sent` for an answered write: a gateway's
/// `502` or `504` cannot say whether the source acted.
fn once_sent(error: SourceError) -> SourceError {
    match error {
        SourceError::Protocol {
            status: Some(status @ (502 | 504)),
            message,
        } => SourceError::Unconfirmed {
            status: Some(status),
            message,
        },
        other => other,
    }
}

/// A write answered with a redirect: refused, never followed, in
/// `knobas_http`'s words (#1640). Following it turns a `POST` into a `GET`
/// whose `200` reads as a write that happened.
pub(crate) fn redirected(status: u16, location: Option<&str>) -> SourceError {
    let location = location.unwrap_or("nowhere it named");
    SourceError::Protocol {
        status: Some(status),
        message: format!(
            "HTTP {}: the write was redirected to {location}, and knobas does not follow a \
             redirect on a write; the source's address may need to be the one it redirects to",
            Status(status)
        ),
    }
}

/// The sentence for a body past the cap, `knobas_http`'s.
pub(crate) fn over_cap(cap: u64) -> String {
    format!(
        "the answer is larger than {}, the most knobas reads of one answer",
        Size(cap)
    )
}

fn excerpt(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.len() <= BODY_EXCERPT {
        return trimmed.to_owned();
    }
    // Char boundary, not byte: an error body is arbitrary UTF-8.
    let end = trimmed
        .char_indices()
        .map(|(index, _)| index)
        .take_while(|index| *index <= BODY_EXCERPT)
        .last()
        .unwrap_or(0);
    format!("{}…", &trimmed[..end])
}

/// A status as `http`'s `StatusCode` prints it: `404 Not Found`.
struct Status(u16);

impl std::fmt::Display for Status {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{} {}",
            self.0,
            reason(self.0).unwrap_or("<unknown status code>")
        )
    }
}

/// The canonical reason phrase `http` gives a status.
fn reason(status: u16) -> Option<&'static str> {
    Some(match status {
        100 => "Continue",
        101 => "Switching Protocols",
        102 => "Processing",
        103 => "Early Hints",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        207 => "Multi-Status",
        208 => "Already Reported",
        226 => "IM Used",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        305 => "Use Proxy",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        417 => "Expectation Failed",
        418 => "I'm a teapot",
        421 => "Misdirected Request",
        422 => "Unprocessable Entity",
        423 => "Locked",
        424 => "Failed Dependency",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        506 => "Variant Also Negotiates",
        507 => "Insufficient Storage",
        508 => "Loop Detected",
        510 => "Not Extended",
        511 => "Network Authentication Required",
        _ => return None,
    })
}

/// A byte count as `knobas_http` says it: `32 MiB`, `64 KiB`, `100 bytes`.
struct Size(u64);

impl std::fmt::Display for Size {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const KIB: u64 = 1024;
        const MIB: u64 = 1024 * KIB;
        match self.0 {
            0 => formatter.write_str("0 bytes"),
            n if n % MIB == 0 => write!(formatter, "{} MiB", n / MIB),
            n if n % KIB == 0 => write!(formatter, "{} KiB", n / KIB),
            n => write!(formatter, "{n} bytes"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knobas_http::StatusCode;

    fn rule(body: &str) -> Option<String> {
        body.strip_prefix("rule:")
            .map(|rest| format!("lifted {rest}"))
    }

    /// **Every status reads as the built-ins' client reads it**: the same
    /// class, status and message, with and without the caller's readings of
    /// the body, against `knobas_http` itself.
    #[test]
    fn every_status_reads_as_the_built_ins_client_reads_it() {
        let long = "é".repeat(500);
        let bodies = ["", "  plain words  ", "rule:mirror", long.as_str()];
        for code in 100..=599u16 {
            let status = StatusCode::from_u16(code).unwrap();
            for body in bodies {
                for body_message in [None, Some(rule as BodyMessage)] {
                    for forbidden in [None, Some(rule as ForbiddenReading)] {
                        let ours = status_of(false, code, body, body_message, forbidden);
                        let theirs =
                            knobas_http::response_error(status, body, body_message, forbidden);
                        assert_eq!(
                            format!("{ours:?}"),
                            format!("{theirs:?}"),
                            "{code} {body:?}"
                        );
                    }
                }
            }
        }
    }

    /// **A write's answer reads as a built-in's write sent once**: a 502 or
    /// 504 is unconfirmed, every other status as a read's.
    #[test]
    fn a_write_s_answer_reads_as_a_built_in_s_write_sent_once() {
        for code in 100..=599u16 {
            let status = StatusCode::from_u16(code).unwrap();
            let ours = status_of(true, code, "gateway", None, None);
            let theirs = knobas_http::classify::once_sent(
                knobas_http::status_error(status, "gateway", None),
                true,
            );
            assert_eq!(format!("{ours:?}"), format!("{theirs:?}"), "{code}");
        }
        assert!(matches!(
            status_of(true, 504, "", None, None),
            SourceError::Unconfirmed {
                status: Some(504),
                ..
            }
        ));
    }

    fn status_of(
        once: bool,
        code: u16,
        body: &str,
        body_message: Option<BodyMessage>,
        forbidden: Option<ForbiddenReading>,
    ) -> SourceError {
        status(once, code, body, body_message, forbidden)
    }

    fn fault(stage: Stage) -> Fault {
        Fault {
            stage,
            code: "Code".into(),
        }
    }

    /// **A request that got no answer reads by where it got to**: never
    /// connected is unreachable, read or write; knobas' own quota is a
    /// status-less protocol error; a write that left and got no answer is
    /// unconfirmed; a read that left is unreachable on a timeout and a
    /// protocol error otherwise, as `knobas_http::reqwest_error` reads one.
    #[test]
    fn a_request_that_got_no_answer_reads_by_where_it_got_to() {
        let url = "http://berths.test/a";
        for once in [false, true] {
            assert!(matches!(
                transport(&fault(Stage::NeverConnected), once, url),
                SourceError::Unreachable(text) if text == "http://berths.test/a: Code"
            ));
            assert!(matches!(
                transport(&fault(Stage::NotSent), once, url),
                SourceError::Protocol { status: None, message } if message.contains("not sent")
            ));
            assert!(matches!(
                transport(&fault(Stage::Refused), once, url),
                SourceError::Protocol { status: None, .. }
            ));
        }
        for timeout in [true, false] {
            assert!(matches!(
                transport(&fault(Stage::Lost { timeout }), true, url),
                SourceError::Unconfirmed { status: None, message } if message.contains("Code")
            ));
        }
        assert!(matches!(
            transport(&fault(Stage::Lost { timeout: true }), false, url),
            SourceError::Unreachable(_)
        ));
        assert!(matches!(
            transport(&fault(Stage::Lost { timeout: false }), false, url),
            SourceError::Protocol { status: None, .. }
        ));
    }

    #[test]
    fn the_cap_is_named_as_the_built_ins_name_it() {
        assert_eq!(
            over_cap(32 * 1024 * 1024),
            "the answer is larger than 32 MiB, the most knobas reads of one answer"
        );
        assert_eq!(
            over_cap(64 * 1024),
            "the answer is larger than 64 KiB, the most knobas reads of one answer"
        );
        assert_eq!(
            over_cap(100),
            "the answer is larger than 100 bytes, the most knobas reads of one answer"
        );
    }
}
