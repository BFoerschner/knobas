//! Passwords, a family of `knobas:adapter@1.8.0` (spec #2638): the passwords role: the secret read and the passwords write.
//!
//! The host's half of `wit/passwords.wit`. A function of this family puts here:
//! the index of its optional export in [`Exports`], found by
//! [`Exports::lookup`] at load; the forwarding its `Source` method makes,
//! which `WasmSource`'s method calls in one line; the `Host` impl of an
//! import on `HostState`; and in [`trim`], the descriptor keys a component
//! built against 1.7.0 or earlier could not have declared.
//!
//! **The host enforces the permission** (ADR-0065 *The two permissions*):
//! a source of an adapter that does not hold `passwords` fills nothing of
//! the role, whatever its component declares or answers ([`withhold`],
//! [`fills_role`]).

use knobas_source::passwords::{OtpKey, SecretAnswer, SecretAsk, Write, Written};
use knobas_source::{SourceDescriptor, SourceError, SyncItem};
use wasmtime::component::{Component, ComponentExportIndex};
use zeroize::Zeroize as _;

use crate::permission::Permission;
use crate::redact::Needles;
use crate::source::WasmSource;
use crate::{LoadError, Version, WasmAdapter, convert, wit};

/// The interface the family's exports are in.
const PASSWORDS_EXPORT: &str = "knobas:adapter/passwords";

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `passwords.read-secret` (1.8.0, #2668).
    read_secret: Option<ComponentExportIndex>,
    /// `passwords.passwords-write` (1.8.0, #2669).
    passwords_write: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            read_secret: crate::optional_export(component, PASSWORDS_EXPORT, "read-secret")?,
            passwords_write: crate::optional_export(
                component,
                PASSWORDS_EXPORT,
                "passwords-write",
            )?,
        })
    }
}

/// Whether a source of `adapter` described by `descriptor` fills the
/// passwords role: it claims it, and the adapter holds the permission.
pub(crate) fn fills_role(adapter: &WasmAdapter, descriptor: &SourceDescriptor) -> bool {
    adapter.holds(Permission::Passwords)
        && descriptor
            .roles
            .iter()
            .any(|claim| claim.role == knobas_source::role::PASSWORDS)
}

/// Take the passwords role out of the descriptor of a source whose adapter
/// does not hold the permission: its claim and what it offers. The reader
/// went without it, so the page draws none of its entries' controls.
pub(crate) fn withhold(adapter: &WasmAdapter, descriptor: &mut SourceDescriptor) {
    if adapter.holds(Permission::Passwords) {
        return;
    }
    descriptor
        .roles
        .retain(|claim| claim.role != knobas_source::role::PASSWORDS);
    descriptor.passwords = None;
}

/// Whether the sync hands `item` on: a password entry or folder only from
/// an adapter that holds the permission. One that does not has it dropped,
/// so a denied adapter puts nothing of the role into the mirror.
pub(crate) fn passes(adapter: &WasmAdapter, item: &SyncItem) -> bool {
    adapter.holds(Permission::Passwords) || !knobas_source::passwords::is_password_kind(&item.kind)
}

/// `passwords.read-secret` (#2668, ADR-0056): one protected value, read
/// live, on a fresh instance within the adapter's deadline and memory cap,
/// with every log line of the call dropped and none of its requests sent
/// twice ([`WasmSource::secret_read`]). The trait's default, *not offered*,
/// without a call, for a source that does not fill the role
/// ([`fills_role`]) and for a component that exports no read (built against
/// 1.7.0 or earlier).
///
/// The answer's text is cleared once decoded. An answer that does not
/// decode fails the read naming the adapter, and the decoder's words have
/// every string the answer held redacted: what the read returned joins the
/// redactor for that call, so a malformed answer cannot carry the value
/// into an error or a log line.
pub(crate) async fn read_secret(
    source: &WasmSource,
    ask: &SecretAsk,
) -> Result<SecretAnswer, SourceError> {
    let Some(index) = source.adapter().inner.families.passwords.read_secret else {
        return Ok(SecretAnswer::NotOffered);
    };
    if !fills_role(source.adapter(), source.descriptor_ref()) {
        return Ok(SecretAnswer::NotOffered);
    }
    secret_call(
        source,
        index,
        convert::to_json(ask),
        Needles::default(),
        "its secret read answered no secret answer",
    )
    .await
}

/// `passwords.passwords-write` (#2669, ADR-0056): one direct write, sent
/// once, never queued, on a fresh instance as the secret read is (log lines
/// dropped, no request sent twice). Refused by name with nothing sent
/// ([`knobas_source::passwords::undeclared`], battery clause 17 rule 8) for
/// a source that does not fill the role, a write its descriptor's
/// `passwords.writes` does not list, and a component that exports no write.
/// The answer's text is cleared once decoded; one that does not decode is
/// redacted as the read's is.
pub(crate) async fn passwords_write(
    source: &WasmSource,
    write: Write,
) -> Result<Written, SourceError> {
    let descriptor = source.descriptor_ref();
    let refused = || knobas_source::passwords::undeclared(&descriptor.id, write.kind());
    let Some(index) = source.adapter().inner.families.passwords.passwords_write else {
        return Err(refused());
    };
    let declared = descriptor
        .passwords
        .as_ref()
        .is_some_and(|offers| offers.writes(write.kind()));
    if !fills_role(source.adapter(), descriptor) || !declared {
        return Err(refused());
    }
    let protected = protected_in(&write);
    secret_call(
        source,
        index,
        convert::to_json(&write),
        protected,
        "its password write answered no written entry",
    )
    .await
}

/// The protected values a write carries, the new password and code key, as
/// the needles of its call's redactor: a component's error may quote the
/// server, and a server's refusal may quote the password it refused.
fn protected_in(write: &Write) -> Needles {
    let (password, key) = match write {
        Write::CreateEntry {
            password, otp_key, ..
        } => (Some(password), otp_key.as_ref()),
        Write::EditEntry { otp_key, .. } => (None, otp_key.as_ref()),
        Write::SetPassword { password, .. } => (Some(password), None),
        Write::RequestAccess { .. } => (None, None),
    };
    Needles::new(
        password
            .into_iter()
            .chain(key)
            .map(|value| value.expose().to_owned()),
    )
}

/// The secret call at `index` with the JSON argument `argument`, its answer
/// decoded ([`decode`], `what` naming the answer it should have been). The
/// host keeps the argument, which carries the reader's new password and code
/// key for a write, and clears it after the call, as it clears the answer's
/// text once decoded (ADR-0056). `protected`, the values the argument
/// carries, is redacted from the component's error and the decoder's words.
async fn secret_call<T: serde::de::DeserializeOwned>(
    source: &WasmSource,
    index: ComponentExportIndex,
    mut argument: String,
    protected: Needles,
    what: &str,
) -> Result<T, SourceError> {
    type Answer = (Result<String, wit::SourceError>,);
    let answer = source
        .secret_read::<(wit::Instance, &str), Answer>(index, |instance| {
            (instance, argument.as_str())
        })
        .await;
    argument.zeroize();
    let mut text = answer?
        .map_err(|error| convert::error_from(source.needles())(redacted(error, &protected)))?;
    let decoded = decode(source.adapter().kind(), &text, what)
        .map_err(|error| redacted_error(error, &protected));
    text.zeroize();
    decoded
}

/// The component's error with every spelling of `protected` taken out of
/// its words.
fn redacted(error: wit::SourceError, protected: &Needles) -> wit::SourceError {
    let words = |text: String| protected.redact_text(&text);
    match error {
        wit::SourceError::Unreachable(detail) => wit::SourceError::Unreachable(words(detail)),
        wit::SourceError::Unconfirmed(wit::Fault { status, message }) => {
            wit::SourceError::Unconfirmed(wit::Fault {
                status,
                message: words(message),
            })
        }
        wit::SourceError::Protocol(wit::Fault { status, message }) => {
            wit::SourceError::Protocol(wit::Fault {
                status,
                message: words(message),
            })
        }
        wit::SourceError::Sink(detail) => wit::SourceError::Sink(words(detail)),
        other @ (wit::SourceError::Unauthorized(_) | wit::SourceError::Moved(_)) => other,
    }
}

/// [`decode`]'s error with every spelling of `protected` taken out too.
fn redacted_error(error: SourceError, protected: &Needles) -> SourceError {
    match error {
        SourceError::Protocol { status, message } => SourceError::Protocol {
            status,
            message: protected.redact_text(&message),
        },
        other => other,
    }
}

/// The code key `key` (JSON) a sync handed for `entity` (#2669), decoded,
/// its text cleared; `None` for one that does not decode, which the host
/// drops saying only that it did.
pub(crate) fn otp_key(source_id: &str, mut key: String) -> Option<OtpKey> {
    let decoded = serde_json::from_str::<OtpKey>(&key).ok();
    key.zeroize();
    if decoded.is_none() {
        tracing::warn!(
            source = source_id,
            "the external adapter handed a one-time-code key that does not decode; it was dropped"
        );
    }
    decoded
}

/// The answer `text` of adapter `kind`'s secret read or write, decoded; one
/// that does not decode is an error naming the adapter and `what` went
/// wrong, the decoder's words with every string of `text` redacted.
fn decode<T: serde::de::DeserializeOwned>(
    kind: &str,
    text: &str,
    what: &str,
) -> Result<T, SourceError> {
    serde_json::from_str::<T>(text).map_err(|error| {
        let mut said = error.to_string();
        let words = returned(text).redact_text(&said);
        said.zeroize();
        SourceError::protocol(format!("{kind} adapter: {what}: {words}"))
    })
}

/// Every string in the answer `text`, as the needles of the call's
/// redactor; the whole text where it is no JSON.
fn returned(text: &str) -> Needles {
    fn strings(value: &mut serde_json::Value, into: &mut Vec<String>) {
        match value {
            serde_json::Value::String(s) => into.push(std::mem::take(s)),
            serde_json::Value::Array(items) => {
                items.iter_mut().for_each(|item| strings(item, into));
            }
            serde_json::Value::Object(map) => {
                for (key, item) in map.iter_mut() {
                    into.push(key.clone());
                    strings(item, into);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(mut value) => strings(&mut value, &mut found),
        Err(_) => found.push(text.to_owned()),
    }
    let needles = Needles::new(found.iter().cloned());
    found.iter_mut().for_each(|s| s.zeroize());
    needles
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared, as `source::descriptor` drops `web_sign_in`.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    let _ = (version, descriptor);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A malformed answer's strings are taken out of the decoder's words,
    /// keys included: serde names an unknown variant by its key. A good
    /// answer decodes as it was sent.
    #[test]
    fn every_string_of_a_malformed_answer_is_redacted() {
        let text = r#"{"hunter2-very-secret": {"why": "s3cret"}}"#;
        let error = serde_json::from_str::<SecretAnswer>(text)
            .unwrap_err()
            .to_string();
        assert!(error.contains("hunter2-very-secret"), "serde quotes it");
        let words =
            decode::<SecretAnswer>("vault", text, "its secret read answered no secret answer")
                .unwrap_err()
                .to_string();
        assert!(!words.contains("hunter2"), "{words}");
        assert!(
            words.contains("vault adapter: its secret read answered no secret answer: ")
                && words.contains("[redacted]"),
            "{words}"
        );
        assert!(matches!(
            decode::<SecretAnswer>("vault", r#"{"Value": "Tide-Gauge-7"}"#, "no answer"),
            Ok(SecretAnswer::Value(v)) if v.expose() == "Tide-Gauge-7"
        ));
        assert_eq!(
            returned("no json hunter2").redact_text("at no json hunter2!"),
            "at [redacted]!"
        );
    }
}
