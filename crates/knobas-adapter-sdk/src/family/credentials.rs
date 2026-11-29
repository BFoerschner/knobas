//! Credentials, a family of `knobas:adapter@1.8.0` (spec #2638): what the component may learn of the source's credential and the permissions it holds.
//!
//! The SDK's glue for `wit/credentials.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.

/// The id of the permission to see the source's credential (ADR-0065).
pub const CREDENTIAL: &str = "credential";

/// The id of the permission to fill the passwords role (ADR-0065).
pub const PASSWORDS: &str = "passwords";

/// The ids of the permissions the reader granted this adapter: of those its
/// manifest's `permissions` asks for, the ones it holds. Ask before offering
/// what a permission gates, so a denied one offers less; the host enforces a
/// denial either way.
#[must_use]
pub fn held() -> Vec<String> {
    crate::bindings::knobas::adapter::permissions::held()
}

/// Whether this adapter holds the permission of id `id` ([`CREDENTIAL`],
/// [`PASSWORDS`]).
#[must_use]
pub fn holds(id: &str) -> bool {
    held().iter().any(|held| held == id)
}

/// How the reader set the source's credential (#2663): nothing of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The source's auth method; `None` when it has none, or one this SDK
    /// does not know.
    pub method: Option<knobas_source::AuthMethod>,
    /// Whether a secret (the token, or the password) is set.
    pub secret: bool,
    /// Whether an account (a username and a password beside the secret) is
    /// set: what a descriptor that `accepts_account` offers the reader.
    pub account: bool,
}

/// The source's credential, for a sign-in the adapter builds (#2664).
#[derive(Clone, PartialEq, Eq)]
pub struct Handed {
    /// The secret, when one is set.
    pub secret: Option<String>,
    /// The account, when one is set.
    pub account: Option<knobas_source::instance::Account>,
}

/// Hand-written, as `Account`'s is: a derived `Debug` would put the secret
/// into every log line that formats a `Handed`. Whether one is set shows;
/// the account shows its username and not its password.
impl std::fmt::Debug for Handed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handed")
            .field("secret", &self.secret.as_ref().map(|_| "<redacted>"))
            .field("account", &self.account)
            .finish()
    }
}

/// Whether a secret and an account are set, and by which method (#2663).
/// Needs no permission. The descriptor can ask it too: declare a write only
/// when the account it needs is set, and give a reason for it in
/// `undeclared_reasons` when it is not.
#[must_use]
pub fn facts() -> Facts {
    let facts = crate::bindings::knobas::adapter::credential::facts();
    Facts {
        method: facts
            .method
            .and_then(|method| serde_json::from_value(serde_json::Value::String(method)).ok()),
        secret: facts.secret,
        account: facts.account,
    }
}

/// The secret and the account, when this adapter holds the
/// [`CREDENTIAL`] permission (#2664); otherwise the host's refusal, a
/// sentence. With the permission, the host leaves an `Authorization` this
/// adapter sets in place and attaches nothing of its own to that request;
/// the manifest's hosts still decide where any request may go.
///
/// # Errors
///
/// The host's sentence when the permission is not held.
pub fn reveal() -> Result<Handed, String> {
    let handed = crate::bindings::knobas::adapter::credential::reveal()?;
    Ok(Handed {
        secret: handed.secret,
        account: handed
            .account
            .map(|account| knobas_source::instance::Account {
                username: account.username,
                password: account.password,
            }),
    })
}

#[cfg(test)]
mod tests {
    use super::Handed;

    /// A `{:?}` of the handed credential in an author's log line names the
    /// account but neither the secret nor the password, as `Account`'s own
    /// `Debug` does: no line depends on the host's redactor catching it.
    #[test]
    fn the_handed_credential_debugs_without_the_secret() {
        let handed = Handed {
            secret: Some("s3cret-token".into()),
            account: Some(knobas_source::instance::Account {
                username: "harbourmaster".into(),
                password: "pa55word".into(),
            }),
        };
        let shown = format!("{handed:?}");
        assert!(!shown.contains("s3cret-token"), "{shown}");
        assert!(!shown.contains("pa55word"), "{shown}");
        assert!(shown.contains("harbourmaster"), "{shown}");
        let none = format!(
            "{:?}",
            Handed {
                secret: None,
                account: None
            }
        );
        assert!(none.contains("secret: None"), "{none}");
    }
}
