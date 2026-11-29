//! An external adapter's one way out: `wasi:http` outgoing requests, held
//! to its allowlist, with the credential attached by the host (ADR-0028,
//! issue #1203).
//!
//! **The allowlist.** A request leaves only for a host [`Allowlist`] allows,
//! read from its resolved scheme, host and port. Any other is refused with
//! `connection-refused` before a socket opens, and the refusal is logged on
//! the host's side with the host it named. The component follows redirects
//! itself (the transport follows none), so a redirect to an undeclared host
//! is refused the same way.
//!
//! **A fixed name may not lead home** (#1244). A request the allowlist
//! [guards](Allowlist::guards) leaves through a client of its own, whose
//! resolver refuses the name when any address it resolves to is not
//! [public](crate::allow::is_public). The check is on the addresses the
//! connection is then made to, so a name that answers public once and
//! local the next time (DNS rebinding) cannot slip between a check and the
//! connect. The refusal reaches the component as `connection-refused`.
//!
//! **Through a system proxy** (#1283) the proxy resolves the name, and the
//! resolver sees only the proxy's own name, which it lets through. So
//! `send` resolves a guarded name itself first and refuses it the same way
//! when any answer is local; only then does the request go out, through the
//! proxy as before. That is a second lookup, so a name whose owner answers
//! public to knobas and local to the proxy (rebinding) still reaches the
//! proxy's side, which is the reader's loopback when the proxy runs on the
//! reader's machine. No credential goes there. A name knobas cannot resolve
//! goes on to the proxy too: a network whose only way out is the proxy may
//! answer no outside name, or none at all, so the lookup waits a fixed two
//! seconds at most (#1290) and a silent one counts as unresolved. The
//! component's own timeouts do not shorten that wait: a component that
//! could cut the lookup short could send a name that points home on to the
//! proxy. The check also runs on a direct connection, where the resolver's
//! check is still the one that holds against rebinding.
//!
//! **The credential.** It is attached only to a request whose origin
//! (scheme, host and port) is the source's address: `Authorization: Bearer
//! <secret>` for a token method (`Pat`, `ApiToken`), `Authorization: Basic`
//! with the config's `username` and the secret for `UserPassword`. Any
//! `Authorization` the component set on such a request is replaced. Every
//! response from the instance is redacted ([`crate::redact`]) before the
//! component reads it, and the component's `Accept-Encoding` is dropped from
//! those requests, so the body reaches the redactor decoded. A request to
//! any other declared host carries nothing of the host's.
//!
//! **Pacing** (#1631). A request for the instance waits, before it
//! leaves, on the instance's own rate limit: `knobas-http`'s
//! [`InstanceLimiter`] for the instance's origin, asked for at the source's
//! rate (#2655, [`crate::rate`]): the reader's setting, or the descriptor's
//! default, or the http crate's (five a second, a burst of ten). The quota is the
//! instance's, not the adapter's: every built-in client for the same origin
//! waits on the same one, and where they ask for different quotas the
//! stricter of those still held governs. So a naive adapter that pages as
//! fast as it can sends no more than a built-in one would, and cannot lock
//! the reader's account. The request waits in the lane of the call that
//! sent it ([`knobas_http::Lane`]): a sync's yields to a person's live read
//! on the same origin, built-in or external. The wait is bounded by the
//! built-ins' [`knobas_http::SEND_BUDGET`], less the time it stood aside
//! for a person's requests, and ends `connection-limit-reached` (#2656).
//! A `Retry-After` is the component's to read (ruling A9 of
//! #1618). A request for another declared host is not paced: it carries
//! nothing of the reader's, and the instance's quota is not its to spend.
//!
//! **Bounds** (#1204, #2656). The call's deadline counts the component's
//! own running time, not a request's ([`crate::limits`]), so each request
//! has the built-ins' bounds: [`HttpConfig::request_timeout`] (30 s) for
//! its response's head once it leaves, its connection within that at
//! [`HttpConfig::connect_timeout`], and [`knobas_http::STALL_TIMEOUT`]
//! (30 s) for each next frame of its body, as a built-in's streamed read
//! has. The component's `request-options` shorten them: its connect and
//! first-byte timeouts together bound the wait for the head, and its
//! between-bytes timeout each wait for the next frame. Each such wait is
//! one on knobas, which the deadline does not count, from the moment the
//! component's body is written whole: writing it, after the request is
//! handed over, is the component's own time. An outgoing body is buffered whole before it
//! leaves, so it is refused (`HTTP-request-body-size`) past the adapter's
//! memory cap. A response body streams through to the component and is
//! never buffered here.
//!
//! **The built-ins' connection handling** (#2657). A request that knobas'
//! own quota stopped before it left marks the
//! [`watch_local_quota`](knobas_http::watch_local_quota) of the call that
//! sent it ([`knobas_http::QuotaMark`]), so the write queue holds such a
//! write for another try rather than reading it as refused. A `GET` or
//! `HEAD` the server closed its connection on before answering is sent once
//! more ([`knobas_http::retry::closed_before_answering`]); a write is not,
//! nor any request of a secret read ([`Hooks::send_once`], #2668).
//! A write's pooled connection goes after [`knobas_http::WRITE_POOL_IDLE`]
//! idle. Every request carries knobas' `User-Agent`
//! ([`knobas_http::user_agent`]) with the adapter's kind and version, in
//! place of any the component set.
//!
//! **The transport** is the workspace's reqwest, rustls with the platform
//! verifier and the system proxy, as the built-in adapters' is. It follows
//! no redirect and keeps no cookie. A transport error reaches the component
//! as a bare `wasi:http` error code, with no text that could quote a request.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use base64::Engine as _;
use bytes::Bytes;
use http_body_util::BodyExt;
use knobas_http::{HttpConfig, InstanceLimiter};
use knobas_source::credential::Spelling;
use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, SourceError};
use wasmtime_wasi_http::{Error as HttpError, RequestOptions, WasiBody, WasiHttpHooks};

use crate::allow::{Allowlist, HostPattern, Target, declared_keys, is_public};
use crate::limits::Limits;
use crate::redact::{self, Needles, RedactedBody};

/// What a source's calls may reach and attach.
pub struct Policy {
    /// The source id, for the host's log lines.
    source_id: String,
    allowlist: Allowlist,
    /// The source's address, when it is an `http(s)` URL.
    instance: Option<Target>,
    /// The instance origin's share of the rate limit, held for as long as
    /// the source is: what a request for the instance waits on.
    limiter: Option<InstanceLimiter>,
    /// What the host puts on a request for the instance, as the
    /// descriptor's spelling says (#2662).
    credential: Option<Attach>,
    /// The source's credential as the reader set it, for the `credential`
    /// import (#2663, #2664): what it tells, and with the permission, hands.
    held: Held,
    /// The adapter holds the `credential` permission (#2664): a request on
    /// which the component set its own `Authorization` keeps it, and the
    /// host attaches nothing to it.
    signs_itself: bool,
    needles: Needles,
    /// knobas' `User-Agent` with the adapter's kind and version, stamped on
    /// every request (#2657).
    agent: Option<http::HeaderValue>,
}

impl std::fmt::Debug for Policy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Policy")
            .field("source_id", &self.source_id)
            .field("allowlist", &self.allowlist)
            .field("instance", &self.instance)
            .field("limiter", &self.limiter)
            .field(
                "credential",
                &self.credential.as_ref().map(|_| "<redacted>"),
            )
            .field("signs_itself", &self.signs_itself)
            .finish_non_exhaustive()
    }
}

/// `address` with any account it names dropped (`https://user:pw@host/x`
/// is `https://host/x`): the account came from the component, and may be
/// the source's own secret (the final review of #2638, finding 4). Done on
/// the text, so a scheme-less `//user@host/x` and its backslash spellings
/// lose theirs too.
fn without_account(address: &str) -> String {
    let start = address.find("://").map(|at| at + 3).or_else(|| {
        let lead = address.len() - address.trim_start_matches(['/', '\\']).len();
        (lead >= 2).then_some(lead)
    });
    let Some(start) = start else {
        return address.to_owned();
    };
    let rest = &address[start..];
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    match rest[..end].rfind('@') {
        Some(at) => format!("{}{}", &address[..start], &rest[at + 1..]),
        None => address.to_owned(),
    }
}

impl Policy {
    /// The policy of a call that reaches nothing: the descriptor probes at
    /// load, before any source exists.
    #[must_use]
    pub fn none(source_id: &str) -> Self {
        Self {
            source_id: source_id.to_owned(),
            allowlist: Allowlist::default(),
            instance: None,
            limiter: None,
            credential: None,
            held: Held::default(),
            signs_itself: false,
            needles: Needles::default(),
            agent: None,
        }
    }

    /// One source's policy: `patterns` resolved over its address and
    /// config (only the keys the `template`'s `config_schema` declares), its
    /// credential spelled as `spelling` says (#2662; `None` is `Bearer`),
    /// and the `User-Agent` naming the template's kind and version.
    /// `signs_itself` when the adapter holds the `credential` permission
    /// (#2664).
    ///
    /// # Errors
    ///
    /// [`SourceError::Protocol`] for an auth method the host cannot attach
    /// (`OAuth`), `UserPassword` without a `username` in the config, a
    /// spelling that breaks its rules, or a secret that cannot be a header.
    pub fn for_source(
        instance: &SourceInstance,
        patterns: &[HostPattern],
        template: &knobas_source::SourceDescriptor,
        spelling: Option<&Spelling>,
        signs_itself: bool,
    ) -> Result<Self, SourceError> {
        let allowlist = Allowlist::resolve(
            patterns,
            &instance.base_url,
            &instance.config,
            &declared_keys(&template.config_schema),
        );
        let (credential, mut spellings) = credential(instance, spelling)?;
        if signs_itself && let Some(account) = &instance.account {
            // The component is handed the account too, and may send it:
            // as it is, or as the Basic pair a sign-in by Basic carries.
            spellings.extend(spelled(&account.password));
            spellings.push(
                base64::engine::general_purpose::STANDARD
                    .encode(format!("{}:{}", account.username, account.password)),
            );
        }
        // The reader's setting, the descriptor's default, or the http
        // crate's (#2655).
        let (per_second, burst) = crate::rate::of(&template.config_schema, &instance.config);
        Ok(Self {
            source_id: instance.id.clone(),
            allowlist,
            instance: Target::origin_of(&instance.base_url),
            // `None` exactly when `instance` is: an address that is not an
            // http(s) URL is no request's destination.
            limiter: InstanceLimiter::for_url(&instance.base_url, per_second, burst).ok(),
            credential,
            held: Held {
                method: instance.auth,
                secret: instance.secret.clone(),
                account: instance.account.clone(),
            },
            signs_itself,
            needles: Needles::new(spellings),
            agent: http::HeaderValue::from_str(&knobas_http::user_agent(
                &template.adapter_kind,
                &template.adapter_version,
            ))
            .ok(),
        })
    }
}

/// Where the credential goes on a request for the instance (#2662).
enum Attach {
    /// A header: `Authorization` with its scheme word, or the server's own.
    Header(http::HeaderName, http::HeaderValue),
    /// A query parameter: its name, and the secret form-encoded.
    Query { name: String, value: String },
}

/// The source's credential as the reader set it: what the `credential`
/// import tells (#2663) and, with the permission, hands (#2664).
#[derive(Default)]
pub(crate) struct Held {
    pub(crate) method: Option<AuthMethod>,
    pub(crate) secret: Option<String>,
    pub(crate) account: Option<knobas_source::instance::Account>,
}

impl Policy {
    /// The credential the reader set for the source.
    pub(crate) fn held(&self) -> &Held {
        &self.held
    }

    /// Every spelling of the source's secret the host takes out.
    pub(crate) fn needles(&self) -> &Needles {
        &self.needles
    }
}

/// The spellings of `secret` an echo is likeliest to use: as it is,
/// form-encoded (both cases of its escapes) and JSON-escaped.
fn spelled(secret: &str) -> Vec<String> {
    let encoded: String = url::form_urlencoded::byte_serialize(secret.as_bytes()).collect();
    let json = serde_json::to_string(secret).expect("a string serializes");
    vec![
        secret.to_owned(),
        encoded.to_ascii_lowercase(),
        encoded,
        json[1..json.len() - 1].to_owned(),
    ]
}

/// What the host attaches for `instance`, spelled as `spelling` says, and
/// every spelling of the secret it carries. `None` without a method or a
/// secret: such a source sends no credential, and the server's 401 says so.
fn credential(
    instance: &SourceInstance,
    spelling: Option<&Spelling>,
) -> Result<(Option<Attach>, Vec<String>), SourceError> {
    if let Some(spelling) = spelling {
        knobas_source::credential::check(spelling).map_err(|why| {
            SourceError::protocol(format!("the descriptor's credential_spelling: {why}"))
        })?;
    }
    let (Some(method), Some(secret)) = (instance.auth, instance.secret.as_deref()) else {
        return Ok((None, Vec::new()));
    };
    let basic = |username: &str| {
        base64::engine::general_purpose::STANDARD.encode(format!("{username}:{secret}"))
    };
    let mut spellings = spelled(secret);
    let attach = match method {
        AuthMethod::Pat | AuthMethod::ApiToken => match spelling {
            None => authorization(&format!("Bearer {secret}"))?,
            Some(Spelling::Scheme(word)) => authorization(&format!("{word} {secret}"))?,
            Some(Spelling::Basic(username)) => {
                let pair = basic(username);
                let attach = authorization(&format!("Basic {pair}"))?;
                spellings.push(pair);
                attach
            }
            Some(Spelling::Header(name)) => Attach::Header(
                http::HeaderName::from_bytes(name.as_bytes()).map_err(|_| {
                    SourceError::protocol(format!("{name:?} cannot be a header name"))
                })?,
                sensitive(secret)?,
            ),
            Some(Spelling::Query(name)) => Attach::Query {
                name: name.clone(),
                value: url::form_urlencoded::byte_serialize(secret.as_bytes()).collect(),
            },
        },
        AuthMethod::UserPassword => {
            let username = instance
                .config
                .get("username")
                .and_then(serde_json::Value::as_str)
                .filter(|u| !u.is_empty())
                .ok_or_else(|| {
                    SourceError::protocol(
                        "user + password authentication needs a username in the source \
                         configuration",
                    )
                })?;
            let pair = basic(username);
            let attach = authorization(&format!("Basic {pair}"))?;
            spellings.push(pair);
            attach
        }
        AuthMethod::OAuth => {
            return Err(SourceError::protocol(
                "OAuth is not supported for an external adapter; use a token or user + password",
            ));
        }
    };
    Ok((Some(attach), spellings))
}

/// `value` as a header value no log line prints.
fn sensitive(value: &str) -> Result<http::HeaderValue, SourceError> {
    let mut header = http::HeaderValue::from_str(value)
        .map_err(|_| SourceError::protocol("the secret cannot be sent in a header"))?;
    header.set_sensitive(true);
    Ok(header)
}

fn authorization(value: &str) -> Result<Attach, SourceError> {
    Ok(Attach::Header(
        http::header::AUTHORIZATION,
        sensitive(value)?,
    ))
}

/// The `wasi:http` hooks of one call's store.
pub struct Hooks {
    policy: Arc<Policy>,
    limits: Limits,
    /// The requests the call sends, where they are counted and capped: a
    /// tree read's (#2675).
    counted: Option<Arc<Counted>>,
    /// No request of the call is sent a second time, not even a read the
    /// server hung up on: the call reads a protected value, and on a
    /// password manager every read is a line in its audit log (#2668,
    /// ADR-0056).
    once: bool,
}

impl Hooks {
    pub fn new(policy: Arc<Policy>, limits: Limits) -> Self {
        Self {
            policy,
            limits,
            counted: None,
            once: false,
        }
    }

    /// Count the call's requests in `counted`, and refuse those past its
    /// cap.
    pub(crate) fn count(&mut self, counted: Arc<Counted>) {
        self.counted = Some(counted);
    }

    /// Send each of the call's requests at most once.
    pub fn send_once(&mut self) {
        self.once = true;
    }

    /// The policy of the call's source.
    pub(crate) fn policy(&self) -> &Policy {
        &self.policy
    }
}

/// The requests one call has sent, and the most it may (#2675): a request
/// past the cap is refused with `connection-limit-reached` before it
/// leaves, so an external adapter's tree read keeps to the tree pass's
/// request cap as a built-in's does, counted by the host rather than taken
/// from the component's word.
#[derive(Debug)]
pub(crate) struct Counted {
    asked: std::sync::atomic::AtomicU32,
    cap: u32,
}

impl Counted {
    pub(crate) fn new(cap: u32) -> Arc<Self> {
        Arc::new(Self {
            asked: std::sync::atomic::AtomicU32::new(0),
            cap,
        })
    }

    /// Admit one more request: `false` past the cap.
    fn admit(&self) -> bool {
        self.asked
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            .saturating_add(1)
            <= self.cap
    }

    /// The requests that left.
    pub(crate) fn sent(&self) -> u32 {
        self.asked
            .load(std::sync::atomic::Ordering::Relaxed)
            .min(self.cap)
    }

    /// Whether the call asked to send more than its cap.
    pub(crate) fn past_cap(&self) -> bool {
        self.asked.load(std::sync::atomic::Ordering::Relaxed) > self.cap
    }

    pub(crate) fn cap(&self) -> u32 {
        self.cap
    }
}

/// Whether an address with no scheme names a host of its own: it starts,
/// past the leading spaces and controls a URL parser skips and with the tabs
/// and line breaks it drops, with two slashes of either direction, which a
/// join to the instance's address reads as a new host.
fn names_a_host(address: &str) -> bool {
    let mut lead = address
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .skip_while(|c| *c <= ' ');
    lead.next().is_some_and(|c| matches!(c, '/' | '\\'))
        && lead.next().is_some_and(|c| matches!(c, '/' | '\\'))
}

/// Where a request may go, decided before it leaves.
enum Verdict {
    Refused(String),
    Allowed {
        /// The request is for the source's own address.
        for_instance: bool,
        /// The request may not reach a local address
        /// ([`Allowlist::guards`]).
        guarded: bool,
    },
}

impl Policy {
    /// Why the host will not hand the component `address`, an address a
    /// source emitted for an attachment's bytes (#2673), or `None` where it
    /// may: an `http(s)` address on a host the allowlist allows, or one with
    /// no scheme, an id the component resolves against its own instance (a
    /// password entry's attachment id). An address of any other scheme, or
    /// with an account in it, is refused too, and so is one with no scheme
    /// that names a host of its own (`//elsewhere.example/x`, or its
    /// backslash spellings), which joined to the instance's address would
    /// leave it. The component's requests stay under the allowlist whatever
    /// this says; this keeps a foreign address from reaching the component
    /// at all.
    pub(crate) fn refuses_address(&self, address: &str) -> Option<String> {
        if matches!(
            url::Url::parse(address),
            Err(url::ParseError::RelativeUrlWithoutBase)
        ) && !names_a_host(address)
        {
            return None;
        }
        match Target::origin_of(address) {
            Some(target) if self.allowlist.allows(&target) => None,
            _ => Some(format!(
                "the attachment address {} is not on a host the adapter's manifest \
                 declares, so knobas does not ask for it",
                without_account(address)
            )),
        }
    }

    fn judge(&self, uri: &http::Uri) -> Verdict {
        let scheme = uri.scheme_str().unwrap_or_default();
        let authority = uri.authority().map_or("", http::uri::Authority::as_str);
        match Target::parse(scheme, authority) {
            None => Verdict::Refused(format!("{scheme}://{authority} is not an http(s) host")),
            Some(target) if !self.allowlist.allows(&target) => Verdict::Refused(format!(
                "{scheme}://{authority} is not a host the adapter's manifest declares"
            )),
            Some(target) => Verdict::Allowed {
                for_instance: self.instance.as_ref() == Some(&target),
                guarded: self.allowlist.guards(&target),
            },
        }
    }

    /// Put the credential on a request for the instance, where its
    /// spelling says, in place of any the component set there and of any
    /// `Authorization` it set (#2662). An adapter that holds the
    /// `credential` permission and set its own `Authorization` signs the
    /// request itself (#2664): that header stays, and nothing of the
    /// host's is attached.
    fn attach(&self, parts: &mut http::request::Parts) {
        parts.headers.remove(http::header::ACCEPT_ENCODING);
        if self.signs_itself && parts.headers.contains_key(http::header::AUTHORIZATION) {
            return;
        }
        parts.headers.remove(http::header::AUTHORIZATION);
        match &self.credential {
            None => {}
            Some(Attach::Header(name, value)) => {
                parts.headers.insert(name.clone(), value.clone());
            }
            Some(Attach::Query { name, value }) => {
                parts.uri = with_query(&parts.uri, name, value);
            }
        }
    }
}

/// `uri` with `name=value` in its query, in place of any parameter of that
/// name; the other parameters stay as the component wrote them.
fn with_query(uri: &http::Uri, name: &str, value: &str) -> http::Uri {
    let mut kept: Vec<&str> = uri
        .query()
        .unwrap_or_default()
        .split('&')
        .filter(|pair| {
            !pair.is_empty()
                && url::form_urlencoded::parse(pair.as_bytes())
                    .next()
                    .is_none_or(|(key, _)| key != name)
        })
        .collect();
    let ours = format!("{name}={value}");
    kept.push(&ours);
    let path_and_query = format!("{}?{}", uri.path(), kept.join("&"));
    let mut parts = uri.clone().into_parts();
    parts.path_and_query = path_and_query.parse().ok();
    http::Uri::from_parts(parts).unwrap_or_else(|_| uri.clone())
}

type SendResult = Result<
    (
        http::Response<WasiBody>,
        Box<dyn Future<Output = Result<(), HttpError>> + Send>,
    ),
    HttpError,
>;

impl WasiHttpHooks for Hooks {
    // The transport sets `Host` from the URL it was given.
    fn set_host_header(&mut self) -> bool {
        false
    }

    fn send_request(
        &mut self,
        request: http::Request<WasiBody>,
        options: Option<RequestOptions>,
        _fut: Box<dyn Future<Output = Result<(), HttpError>> + Send>,
    ) -> Box<dyn Future<Output = SendResult> + Send> {
        if let Some(counted) = &self.counted
            && !counted.admit()
        {
            tracing::warn!(
                source = %self.policy.source_id,
                "an external adapter's request is refused: the call has sent the {} requests \
                 it may",
                counted.cap()
            );
            return Box::new(std::future::ready(Err(HttpError::ConnectionLimitReached)));
        }
        let policy = Arc::clone(&self.policy);
        let bounds = Bounds::new(options.as_ref(), self.limits);
        // The lane of the call that asked, taken here, where the call is
        // being polled: the future handed back may be driven on a task of
        // its own, outside the call's lane (the priority lane, 2026-11-13).
        let lane = knobas_http::current_lane();
        let once = self.once;
        // The call's running time, taken here for the same reason: the
        // request is a wait on knobas from when its body is written whole
        // until its head is in, and each wait for its body's next piece
        // after (#2656).
        let time = crate::limits::call_time();
        // And the write queue's watch for knobas' own quota (#2657): a
        // request the quota stops before it leaves marks it, as a
        // built-in's does, so the queue tells it from a refusal.
        let mark = knobas_http::QuotaMark::current();
        // And the count of the work the call is part of, where one is kept
        // (#2679): the held-sections pass holds a component's requests to
        // its cap as it holds a built-in's.
        let tally = knobas_http::counted::Tally::current();
        Box::new(knobas_http::on_lane(lane, async move {
            send(&policy, bounds, request, time, mark, tally, once).await
        }))
    }
}

/// What one request is held to. The call's deadline does not count the
/// time a request waits (#2656), so these are what end a request the
/// server never answers.
#[derive(Debug, Clone, Copy)]
struct Bounds {
    /// The longest wait for the response's head once the request leaves:
    /// the built-ins' per-request timeout ([`HttpConfig::request_timeout`],
    /// 30 s), or the component's connect and first-byte timeouts together
    /// where they are shorter.
    head: Duration,
    /// The longest wait for each next frame of the response body: the
    /// built-ins' [`knobas_http::STALL_TIMEOUT`] for a streamed body, or the
    /// component's between-bytes timeout where it is shorter.
    between: Duration,
    /// The most an outgoing body may hold.
    body_bytes: usize,
}

impl Bounds {
    fn new(options: Option<&RequestOptions>, limits: Limits) -> Self {
        let connect = options.and_then(|o| o.connect_timeout);
        let first_byte = options.and_then(|o| o.first_byte_timeout);
        let per_request = HttpConfig::default().request_timeout;
        let head = match (connect, first_byte) {
            (None, None) => per_request,
            (a, b) => (a.unwrap_or_default() + b.unwrap_or_default()).min(per_request),
        };
        let between = options
            .and_then(|o| o.between_bytes_timeout)
            .map_or(knobas_http::STALL_TIMEOUT, |gap| {
                gap.min(knobas_http::STALL_TIMEOUT)
            });
        Self {
            head,
            between,
            body_bytes: usize::try_from(limits.memory_bytes()).unwrap_or(usize::MAX),
        }
    }
}

/// `once`: no attempt after the first, not even a read the server hung up
/// on ([`Hooks::send_once`]). `tally` counts each attempt that goes on the
/// wire, as a built-in's client counts its own.
async fn send(
    policy: &Policy,
    bounds: Bounds,
    request: http::Request<WasiBody>,
    time: Option<Arc<crate::limits::OwnTime>>,
    mark: Option<knobas_http::QuotaMark>,
    tally: Option<knobas_http::counted::Tally>,
    once: bool,
) -> SendResult {
    let (for_instance, guarded) = match policy.judge(request.uri()) {
        Verdict::Refused(why) => {
            tracing::warn!(source = %policy.source_id, "an external adapter's request is refused: {why}");
            return Err(HttpError::ConnectionRefused);
        }
        Verdict::Allowed {
            for_instance,
            guarded,
        } => (for_instance, guarded),
    };
    if guarded && let Some(name) = request.uri().host() {
        register_guarded(name);
        // A system proxy resolves the name itself, and the resolver below
        // never sees it: judge it here first.
        // A lookup that never answers is a failed one: the request goes on to the proxy.
        if let Ok(Ok(addrs)) = tokio::time::timeout(LOOKUP_WAIT, lookup(name)).await
            && refuse_unless_public(name, &addrs)
        {
            return Err(HttpError::ConnectionRefused);
        }
    }
    let budget = send_budget(request.uri());
    let (mut parts, body) = request.into_parts();
    if for_instance {
        policy.attach(&mut parts);
    }
    // In place of any the component set, to every host it may reach.
    if let Some(agent) = &policy.agent {
        parts
            .headers
            .insert(http::header::USER_AGENT, agent.clone());
    }
    let body: Bytes = http_body_util::Limited::new(body, bounds.body_bytes)
        .collect()
        .await
        .map_err(|error| match error.downcast::<HttpError>() {
            Ok(error) => *error,
            Err(_) => HttpError::HttpRequestBodySize(None),
        })?
        .to_bytes();
    // A wait on knobas from here until the head is in, which the call's
    // deadline does not count while the component waits on it (#2656): it
    // is beside the component's code, which may run meanwhile and counts
    // (#2694). Not before: the component writes its body after it hands
    // the request over, and that is its own time. A body it never finishes
    // while it waits on the answer is a component that hangs, which the
    // deadline still stops.
    let _waiting = time.as_ref().map(|time| time.beside(None));
    let mut request = reqwest::Request::try_from(http::Request::from_parts(parts, body))
        .map_err(|_| HttpError::HttpRequestUriInvalid)?;
    // A read the server closed its connection on before answering is sent
    // once more, as a built-in's is (#1818, #2657): a pooled keep-alive
    // connection its idle timeout closed as the request went out. A write
    // never is: it may have been acted on.
    let reads = matches!(
        *request.method(),
        reqwest::Method::GET | reqwest::Method::HEAD
    );
    // Nor a read of a protected value (#2668): one read is one line in a
    // password manager's audit log, so the hang-up fails the read instead.
    let mut again = if reads && !once {
        request.try_clone()
    } else {
        None
    };
    let mut first = true;
    let response = loop {
        // Last before the wire, so the quota is spent on a request that
        // leaves, the second attempt's too. A person's request keeps its
        // place among the origin's until its head is in, so a sync stands
        // aside for the whole of it (the priority lane).
        let sending = match (&policy.limiter, for_instance) {
            (Some(limiter), true) => {
                Some(limiter.until_ready_sending(budget).await.map_err(|quota| {
                    tracing::warn!(source = %policy.source_id, "{quota}");
                    // Nothing of it left the machine (#2657); a second
                    // attempt is not marked, as a built-in's retry is not.
                    if first && let Some(mark) = &mark {
                        mark.stopped_on(&quota);
                    }
                    HttpError::ConnectionLimitReached
                })?)
            }
            _ => None,
        };
        let transport = client(guarded, !reads)?;
        if let Some(tally) = &tally {
            tally.sent();
        }
        let sent = tokio::time::timeout(bounds.head, transport.execute(request))
            .await
            .map_err(|_| HttpError::ConnectionReadTimeout)?;
        drop(sending);
        first = false;
        match sent {
            Ok(response) => break response,
            Err(error)
                if knobas_http::retry::closed_before_answering(&error) && again.is_some() =>
            {
                // Never the URL: a credential spelled as a query parameter
                // is in it (#2662).
                let error = error.without_url();
                tracing::debug!(source = %policy.source_id, %error, "an external adapter's read was hung up on; sent once more");
                request = again.take().expect("checked");
            }
            Err(error) => {
                let error = error.without_url();
                tracing::debug!(source = %policy.source_id, %error, "an external adapter's request failed");
                return Err(transport_error(&error));
            }
        }
    };
    let mut response: http::Response<reqwest::Body> = response.into();
    let body = std::mem::replace(response.body_mut(), reqwest::Body::from(Bytes::new()));
    let body = body.map_err(|_| HttpError::HttpResponseIncomplete);
    let body = BetweenBytes::new(body.boxed_unsync(), Some(bounds.between), time);
    let (mut parts, ()) = response.map(|_| ()).into_parts();
    let body: WasiBody = if for_instance {
        // A body reqwest did not decode could hide the secret from the redactor.
        if parts
            .headers
            .get(http::header::CONTENT_ENCODING)
            .is_some_and(|coding| coding != "identity")
        {
            return Err(HttpError::HttpResponseContentCoding(None));
        }
        redact::headers(&mut parts.headers, &policy.needles);
        // Redaction changes the length.
        parts.headers.remove(http::header::CONTENT_LENGTH);
        RedactedBody::new(body, policy.needles.clone()).boxed_unsync()
    } else {
        body.boxed_unsync()
    };
    let done: Box<dyn Future<Output = Result<(), HttpError>> + Send> = Box::new(async { Ok(()) });
    Ok((http::Response::from_parts(parts, body), done))
}

/// A response body that fails `connection-read-timeout` when the next frame
/// is longer coming than `gap`.
///
/// The wait is timed from the first poll that finds no frame, not from the
/// last frame: time the component spends elsewhere between reads (on the
/// sink, say) is its own, and a server held back by it has not stalled.
/// That wait is one on knobas, which the call's deadline does not count
/// while the component waits on it (`time`, #2656). It ends at the frame,
/// or at the gap: a read that never polls again (a non-blocking one, a
/// poll that returned on another pollable) leaves it open with no timer to
/// fire, and a component that went on to wait on something else would
/// otherwise have no deadline (#2694).
struct BetweenBytes {
    inner: WasiBody,
    gap: Option<(Duration, Pin<Box<tokio::time::Sleep>>)>,
    /// Whether the timer runs: set by a poll that found no frame, cleared by
    /// one that found one.
    waiting: bool,
    /// The running time of the call that sent the request.
    time: Option<Arc<crate::limits::OwnTime>>,
    /// Open while a poll found no frame and none has come since.
    open: Option<crate::limits::Waiting>,
}

impl BetweenBytes {
    fn new(
        inner: WasiBody,
        gap: Option<Duration>,
        time: Option<Arc<crate::limits::OwnTime>>,
    ) -> Self {
        Self {
            inner,
            gap: gap.map(|gap| (gap, Box::pin(tokio::time::sleep(gap)))),
            waiting: false,
            time,
            open: None,
        }
    }
}

impl http_body::Body for BetweenBytes {
    type Data = Bytes;
    type Error = HttpError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, HttpError>>> {
        let this = &mut *self;
        match Pin::new(&mut this.inner).poll_frame(cx) {
            Poll::Ready(frame) => {
                this.waiting = false;
                this.open = None;
                Poll::Ready(frame)
            }
            Poll::Pending => {
                if this.open.is_none() {
                    let until = this
                        .gap
                        .as_ref()
                        .map(|(gap, _)| tokio::time::Instant::now() + *gap);
                    this.open = this.time.as_ref().map(|time| time.beside(until));
                }
                let Some((gap, timer)) = this.gap.as_mut() else {
                    return Poll::Pending;
                };
                if !this.waiting {
                    this.waiting = true;
                    timer.as_mut().reset(tokio::time::Instant::now() + *gap);
                }
                let stalled = timer.as_mut().poll(cx).is_ready();
                if stalled {
                    this.open = None;
                    Poll::Ready(Some(Err(HttpError::ConnectionReadTimeout)))
                } else {
                    Poll::Pending
                }
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        self.inner.size_hint()
    }
}

fn transport_error(error: &reqwest::Error) -> HttpError {
    if error.is_timeout() {
        HttpError::ConnectionTimeout
    } else if error.is_connect() {
        HttpError::ConnectionRefused
    } else {
        HttpError::HttpProtocolError
    }
}

/// The process's four clients for external adapters: for guarded requests
/// and for the rest, so a connection pooled to a name the reader typed never
/// carries a guarded request; and of each, one for reads and one for
/// writes, whose pooled connections go after [`knobas_http::WRITE_POOL_IDLE`]
/// idle, as a built-in's write client's do (#1821, #2657): a server closes
/// an idle connection when its keep-alive timeout fires, and a write sent on
/// it then is read and never answered.
fn client(guarded: bool, writes: bool) -> Result<&'static reqwest::Client, HttpError> {
    static CLIENTS: [OnceLock<Option<reqwest::Client>>; 4] = [const { OnceLock::new() }; 4];
    let cell = &CLIENTS[usize::from(guarded) * 2 + usize::from(writes)];
    cell.get_or_init(|| {
        let builder = reqwest::Client::builder();
        let builder = if writes {
            builder.pool_idle_timeout(knobas_http::WRITE_POOL_IDLE)
        } else {
            builder
        };
        let builder = builder
            // Explicit, for `knobas-http`'s reason: the platform verifier.
            .use_rustls_tls()
            .redirect(reqwest::redirect::Policy::none())
            // The built-ins' (#2656): within the request's own timeout.
            .connect_timeout(HttpConfig::default().connect_timeout)
            .dns_resolver(Resolver { guarded });
        // In place of the system proxy, which a test must not depend on.
        #[cfg(feature = "test-util")]
        let builder = builder.proxy(reqwest::Proxy::custom(|url| {
            locked(fake_proxies())
                .get(&url.host_str()?.to_ascii_lowercase())
                .cloned()
        }));
        builder
            .build()
            .inspect_err(|error| tracing::error!(%error, "the external adapters' http client"))
            .ok()
    })
    .as_ref()
    .ok_or(HttpError::ConfigurationError)
}

/// The names a guarded request went to. The guarded client's resolver
/// refuses only these when they resolve home: the other names it is asked
/// for are the system proxy's, which may well be on the reader's network.
fn guarded_names() -> &'static Mutex<HashSet<String>> {
    static NAMES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    NAMES.get_or_init(Mutex::default)
}

/// Add `name` to the [guarded names](guarded_names).
fn register_guarded(name: &str) {
    locked(guarded_names()).insert(name.to_ascii_lowercase());
}

fn is_guarded(name: &str) -> bool {
    locked(guarded_names()).contains(&name.to_ascii_lowercase())
}

/// A lock a panic elsewhere left poisoned still holds whole values.
fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The clients' name lookup: the system's, and on the guarded client a
/// refusal of a [guarded](register_guarded) name any of whose addresses is not public. An
/// address in the URL never comes here; the connector reads it as it is.
struct Resolver {
    guarded: bool,
}

impl reqwest::dns::Resolve for Resolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let guarded = self.guarded;
        let name = name.as_str().to_owned();
        Box::pin(async move {
            let addrs = lookup(&name).await?;
            if guarded && is_guarded(&name) && refuse_unless_public(&name, &addrs) {
                return Err(format!("{name} resolves to an address that is not public").into());
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Whether a guarded `name` is refused for resolving to `addrs`: any of
/// them not [public](is_public). A refusal is logged with the address.
fn refuse_unless_public(name: &str, addrs: &[SocketAddr]) -> bool {
    let Some(refused) = addrs.iter().find(|addr| !is_public(addr.ip())) else {
        return false;
    };
    tracing::warn!(
        "an external adapter's request is refused: {name}, a host its manifest fixes, \
         resolves to {}, which is not a public address",
        refused.ip()
    );
    true
}

/// The longest the lookup before hand-off waits. Fixed, not the component's
/// head bound: a component that set a short timeout would otherwise time
/// the lookup out and send a name that points home on to the proxy.
const LOOKUP_WAIT: Duration = Duration::from_secs(2);

async fn lookup(name: &str) -> std::io::Result<Vec<SocketAddr>> {
    #[cfg(feature = "test-util")]
    {
        let delay = locked(slow_names())
            .get(&name.to_ascii_lowercase())
            .copied();
        match delay {
            Some(None) => return std::future::pending().await,
            Some(Some(delay)) => tokio::time::sleep(delay).await,
            None => {}
        }
    }
    #[cfg(feature = "test-util")]
    if let Some(ips) = locked(fake_answers()).get(&name.to_ascii_lowercase()) {
        return Ok(ips.iter().map(|ip| SocketAddr::new(*ip, 0)).collect());
    }
    // Port 0: the connector sets the request's.
    Ok(tokio::net::lookup_host((name, 0)).await?.collect())
}

#[cfg(feature = "test-util")]
type FakeAnswers = Mutex<std::collections::HashMap<String, Vec<std::net::IpAddr>>>;

#[cfg(feature = "test-util")]
fn fake_answers() -> &'static FakeAnswers {
    static ANSWERS: OnceLock<FakeAnswers> = OnceLock::new();
    ANSWERS.get_or_init(Mutex::default)
}

/// Answer every later lookup of `name` by the external adapters' clients
/// with `ips`, in order, in place of the system's. For tests: a name the
/// test points at its own server.
#[cfg(feature = "test-util")]
pub fn fake_dns(name: &str, ips: &[std::net::IpAddr]) {
    locked(fake_answers()).insert(name.to_ascii_lowercase(), ips.to_vec());
}

/// Names whose lookup waits before it answers; `None` never answers.
#[cfg(feature = "test-util")]
type SlowNames = Mutex<std::collections::HashMap<String, Option<Duration>>>;

#[cfg(feature = "test-util")]
fn slow_names() -> &'static SlowNames {
    static NAMES: OnceLock<SlowNames> = OnceLock::new();
    NAMES.get_or_init(Mutex::default)
}

/// Never answer a later lookup of `name` by the external adapters' clients,
/// as a network whose DNS drops outside queries. For tests.
#[cfg(feature = "test-util")]
pub fn fake_dns_hangs(name: &str) {
    locked(slow_names()).insert(name.to_ascii_lowercase(), None);
}

/// Answer a later lookup of `name` by the external adapters' clients only
/// after `delay`, as a slow resolver. For tests.
#[cfg(feature = "test-util")]
pub fn fake_dns_slow(name: &str, delay: Duration) {
    locked(slow_names()).insert(name.to_ascii_lowercase(), Some(delay));
}

/// The longest a request for `uri`'s instance waits on its limiter: the
/// built-ins' [`knobas_http::SEND_BUDGET`], less the time it stood aside
/// for a person's requests, as theirs is.
#[cfg(not(feature = "test-util"))]
fn send_budget(_uri: &http::Uri) -> Duration {
    knobas_http::SEND_BUDGET
}

#[cfg(feature = "test-util")]
fn send_budget(uri: &http::Uri) -> Duration {
    let origin = format!(
        "{}://{}",
        uri.scheme_str().unwrap_or_default(),
        uri.authority().map_or("", http::uri::Authority::as_str)
    );
    locked(fake_budgets())
        .get(&origin)
        .copied()
        .unwrap_or(knobas_http::SEND_BUDGET)
}

#[cfg(feature = "test-util")]
type FakeBudgets = Mutex<std::collections::HashMap<String, Duration>>;

#[cfg(feature = "test-util")]
fn fake_budgets() -> &'static FakeBudgets {
    static BUDGETS: OnceLock<FakeBudgets> = OnceLock::new();
    BUDGETS.get_or_init(Mutex::default)
}

/// Hold every later request of the external adapters for `origin`'s
/// instance to `budget` on its limiter, in place of
/// [`knobas_http::SEND_BUDGET`]. For tests: a quota stop in milliseconds
/// rather than 45 s, as `HttpClient::with_send_budget` gives a built-in's.
#[cfg(feature = "test-util")]
pub fn fake_send_budget(origin: &str, budget: Duration) {
    locked(fake_budgets()).insert(origin.trim_end_matches('/').to_owned(), budget);
}

#[cfg(feature = "test-util")]
type FakeProxies = Mutex<std::collections::HashMap<String, String>>;

#[cfg(feature = "test-util")]
fn fake_proxies() -> &'static FakeProxies {
    static PROXIES: OnceLock<FakeProxies> = OnceLock::new();
    PROXIES.get_or_init(Mutex::default)
}

/// Send every later request of the external adapters' clients for `name`
/// through the proxy at `proxy` (`http://127.0.0.1:<port>`), as a system
/// proxy would. For tests: in a build with `test-util`, the clients use
/// these in place of the system's proxy, and send any other name direct.
#[cfg(feature = "test-util")]
pub fn fake_proxy(name: &str, proxy: &str) {
    locked(fake_proxies()).insert(name.to_ascii_lowercase(), proxy.to_owned());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An address's account is dropped in every spelling a refusal can
    /// name, and an address with none is left as it is.
    #[test]
    fn an_address_loses_its_account_and_nothing_else() {
        for (address, shown) in [
            (
                "https://u:pw@elsewhere.example/x",
                "https://elsewhere.example/x",
            ),
            (
                "https://pw@elsewhere.example/x?a=b@c",
                "https://elsewhere.example/x?a=b@c",
            ),
            ("//u:pw@elsewhere.example/x", "//elsewhere.example/x"),
            ("\\\\pw@elsewhere.example\\x", "\\\\elsewhere.example\\x"),
            ("ftp://a@b@elsewhere.example", "ftp://elsewhere.example"),
            (
                "https://elsewhere.example/a@b",
                "https://elsewhere.example/a@b",
            ),
            ("attachments/a@b.png", "attachments/a@b.png"),
        ] {
            assert_eq!(without_account(address), shown, "{address}");
        }
    }

    /// An address with no scheme is an id, unless it names a host of its
    /// own, in any spelling a join to the instance's address reads as one
    /// (#2673).
    #[test]
    fn an_id_that_names_a_host_of_its_own_is_no_id() {
        for id in [
            "gate-manual",
            "attachments/BERTH-1/crane-4.png",
            "/files/1",
            "a//b",
        ] {
            assert!(!names_a_host(id), "{id}");
        }
        for address in [
            "//elsewhere.example/x",
            "\\\\elsewhere.example\\x",
            "/\\elsewhere.example/x",
            " //elsewhere.example/x",
            "/\t/elsewhere.example/x",
        ] {
            assert!(names_a_host(address), "{address:?}");
        }
    }

    /// A body whose frames arrive when the test sends them.
    struct Gated(tokio::sync::mpsc::Receiver<Bytes>);

    impl http_body::Body for Gated {
        type Data = Bytes;
        type Error = HttpError;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Bytes>, HttpError>>> {
            self.0
                .poll_recv(cx)
                .map(|bytes| bytes.map(|b| Ok(http_body::Frame::data(b))))
        }
    }

    /// With the `credential` permission the component holds the account and
    /// may sign in by Basic: the account's password and its Basic pair are
    /// both taken out of what the host prints. Without it, neither is a
    /// needle, since the component never sees the account.
    #[test]
    fn with_the_permission_the_account_s_basic_pair_is_a_needle() {
        let instance = SourceInstance {
            id: "surveys".to_owned(),
            kind: "external".to_owned(),
            display_name: "Surveys".to_owned(),
            base_url: "https://surveys.example".to_owned(),
            auth: Some(AuthMethod::Pat),
            secret: Some("tok-1".to_owned()),
            account: Some(knobas_source::instance::Account {
                username: "harbourmaster".to_owned(),
                password: "pw-quay".to_owned(),
            }),
            config: serde_json::json!({}),
        };
        let pair = base64::engine::general_purpose::STANDARD.encode("harbourmaster:pw-quay");
        let line = format!("sent Basic {pair} after pw-quay");
        let template = crate::placeholder_descriptor();
        let held = Policy::for_source(&instance, &[], &template, None, true).unwrap();
        assert_eq!(
            held.needles().redact_text(&line),
            "sent Basic [redacted] after [redacted]"
        );
        let not_held = Policy::for_source(&instance, &[], &template, None, false).unwrap();
        assert_eq!(not_held.needles().redact_text(&line), line);
    }

    const GAP: Duration = Duration::from_millis(100);

    fn gated() -> (tokio::sync::mpsc::Sender<Bytes>, BetweenBytes) {
        let (frames, rx) = tokio::sync::mpsc::channel(4);
        (
            frames,
            BetweenBytes::new(Gated(rx).boxed_unsync(), Some(GAP), None),
        )
    }

    #[tokio::test]
    async fn a_body_that_stalls_past_its_gap_fails_read_timeout() {
        let (_frames, mut body) = gated();
        let next = body.frame().await;
        assert!(
            matches!(next, Some(Err(HttpError::ConnectionReadTimeout))),
            "{next:?}"
        );
    }

    /// The component's own time between reads is not the server's stall: a
    /// frame that comes inside the gap of the read that waits for it passes,
    /// however long ago the last read was.
    ///
    /// On tokio's paused clock (#1935), where the gap and the frame's delay
    /// run alike and nothing is on a wire: the frame comes a millisecond
    /// inside the gap, which a gap counted from the last read had long run
    /// out.
    #[tokio::test(start_paused = true)]
    async fn a_reader_that_pauses_longer_than_the_gap_is_not_timed_out() {
        let (frames, mut body) = gated();
        frames.send(Bytes::from_static(b"one")).await.unwrap();
        assert!(matches!(body.frame().await, Some(Ok(_))));
        tokio::time::sleep(GAP * 3).await;
        let later = tokio::spawn(async move {
            tokio::time::sleep(GAP - Duration::from_millis(1)).await;
            frames.send(Bytes::from_static(b"two")).await.unwrap();
        });
        let next = body.frame().await;
        assert!(matches!(next, Some(Ok(_))), "{next:?}");
        later.await.unwrap();
    }
}
