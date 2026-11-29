//! Credentials, a family of `knobas:adapter@1.8.0` (spec #2638): what the component may learn of the source's credential and the permissions it holds.
//!
//! What the fixture does for this family. Its `Adapter` methods in
//! `lib.rs` call into here in one line, under a `cfg` for the current
//! world. The descriptor keys it declares go in [`describe`], in every
//! build, so the host's tests see an older build's dropped.

#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) use current::{comments, gate, signed_in, undeclared_reason};
use knobas_adapter_sdk::SourceDescriptor;

/// This family's keys in the fixture's descriptor.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    let _ = descriptor;
}

/// What `test_connection` answers in `detail` when it fetches nothing
/// (#2659): `{"permissions": [<id>, ...]}`, what the host's `permissions`
/// import says this adapter holds, so a test reads it back. `None` from a
/// build against 1.7.0 or earlier, which has no such import.
pub(crate) fn detail() -> Option<String> {
    #[cfg(not(any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    )))]
    {
        let held = knobas_adapter_sdk::permissions::held();
        Some(serde_json::json!({ "permissions": held }).to_string())
    }
    #[cfg(any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    ))]
    None
}

/// What only a build against the current world can ask: the `credential`
/// import (#2663, #2664).
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
mod current {
    use knobas_adapter_sdk::log::{Level, log};
    use knobas_adapter_sdk::permissions::{CREDENTIAL, holds};
    use knobas_adapter_sdk::spi::Capability;
    use knobas_adapter_sdk::{
        ConnectionInfo, SourceDescriptor, SourceError, WriteOp, credential, memory,
    };
    use wasip2::http::types::Method;

    use crate::{Fixture, fetch};

    /// Why it does not comment without an account (#2663).
    pub(crate) const NO_ACCOUNT: &str =
        "Comments go in under an account: add one to this source's credential in Settings.";

    /// Why it writes nothing when it signs in its own way without the
    /// permission to (#2664).
    pub(crate) const NO_PERMISSION: &str = "This adapter signs in with your account itself, \
        and it was not given the permission to see it: allow it in Settings to write.";

    /// Every write this build can declare.
    const WRITES: [&str; 6] = [
        "source_action",
        "update_page",
        "create_page",
        "transition",
        "edit_ticket",
        "comment",
    ];

    /// Where it keeps the pass its sign-in got (the kept memory, #2665).
    const PASS: &str = "pass";

    /// Whether it comments: an account is set (#2663).
    pub(crate) fn comments(_fixture: &Fixture) -> bool {
        credential::facts().account
    }

    /// Whether it signs in its own way and was denied the permission to.
    fn denied(fixture: &Fixture) -> bool {
        fixture.sign_in.is_some() && !holds(CREDENTIAL)
    }

    /// Its descriptor's writes as its credential and its permission allow
    /// (#2663, #2664): it accepts an account, declares `comment` only with
    /// one and gives the reason without; signing in its own way without the
    /// permission, it declares no write and gives the reason for each.
    pub(crate) fn gate(fixture: &Fixture, descriptor: &mut SourceDescriptor) {
        descriptor.accepts_account = true;
        if comments(fixture) {
            descriptor.write_ops.push("comment".into());
        } else {
            descriptor
                .undeclared_reasons
                .insert("comment".into(), NO_ACCOUNT.into());
        }
        if denied(fixture) {
            for op in descriptor.write_ops.drain(..).chain(["comment".into()]) {
                descriptor
                    .undeclared_reasons
                    .insert(op, NO_PERMISSION.into());
            }
            descriptor
                .capabilities
                .retain(|capability| *capability != Capability::Write);
            descriptor.source_actions.clear();
        }
    }

    /// The reason for `op`, said the way [`gate`] says it in the
    /// descriptor (#2663).
    pub(crate) fn undeclared_reason(fixture: &Fixture, op: &WriteOp) -> Option<String> {
        let id = op.identifier();
        if denied(fixture) && WRITES.contains(&id) {
            return Some(NO_PERMISSION.into());
        }
        (id == "comment" && !comments(fixture)).then(|| NO_ACCOUNT.into())
    }

    /// `text` as one field of a form body.
    fn form(text: &str) -> String {
        text.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    }

    /// Sign in at `url` by a password grant with the account the host hands
    /// it (#2664), keep the pass in the source's kept memory, and fetch the
    /// config's `"fetch"` (else `<base>/whoami`) with it as
    /// `Authorization: Bearer <pass>`. A later call reuses the kept pass.
    /// `detail` is the fetch's trace with `"signed_in"`: whether this call
    /// signed in.
    ///
    /// # Errors
    ///
    /// The host's refusal, as [`SourceError::Protocol`], without the
    /// permission; [`SourceError::Unauthorized`] for a refused sign-in.
    pub(crate) fn signed_in(fixture: &Fixture, url: &str) -> Result<ConnectionInfo, SourceError> {
        let (pass, now) = if let Some(pass) = memory::get_text(PASS) {
            (pass, false)
        } else {
            let handed = credential::reveal().map_err(SourceError::protocol)?;
            let account = handed.account.ok_or_else(|| {
                SourceError::protocol("the source has no account to sign in with")
            })?;
            if fixture.log_revealed {
                log(
                    Level::Info,
                    &format!(
                        "signing in as {} with {}",
                        account.username, account.password
                    ),
                );
            }
            let body = format!(
                "grant_type=password&username={}&password={}",
                form(&account.username),
                form(&account.password)
            );
            let hop = fetch::send_with(
                &Method::Post,
                url,
                body.as_bytes(),
                &[("content-type", "application/x-www-form-urlencoded")],
            )
            .map_err(SourceError::Unreachable)?;
            if hop.status != 200 {
                return Err(SourceError::Unauthorized {
                    status: Some(hop.status),
                });
            }
            let pass = serde_json::from_str::<serde_json::Value>(&hop.body)
                .ok()
                .and_then(|answer| answer["access_token"].as_str().map(str::to_owned))
                .ok_or_else(|| SourceError::protocol("the sign-in answered no access_token"))?;
            memory::set_text(PASS, &pass).map_err(SourceError::protocol)?;
            (pass, true)
        };
        let target = fixture
            .fetch
            .clone()
            .unwrap_or_else(|| format!("{}/whoami", fixture.base_url));
        let options = fetch::Options {
            authorization: Some(format!("Bearer {pass}")),
            ..fetch::Options::default()
        };
        let trace = fetch::get(&target, &options);
        let mut answer = trace.to_json();
        answer["signed_in"] = now.into();
        if trace.error.is_some() {
            return Err(SourceError::Unreachable(answer.to_string()));
        }
        Ok(ConnectionInfo {
            account: None,
            server_version: None,
            secret_expires_at: None,
            detail: Some(answer.to_string()),
            discovered: Default::default(),
        })
    }
}
