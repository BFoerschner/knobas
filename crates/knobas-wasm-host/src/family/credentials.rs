//! Credentials, a family of `knobas:adapter@1.8.0` (spec #2638): what the component may learn of the source's credential and the permissions it holds.
//!
//! The host's half of `wit/credentials.wit`. A function of this family puts here:
//! the index of its optional export in [`Exports`], found by
//! [`Exports::lookup`] at load; the forwarding its `Source` method makes,
//! which `WasmSource`'s method calls in one line; the `Host` impl of an
//! import on `HostState`; and in [`trim`], the descriptor keys a component
//! built against 1.7.0 or earlier could not have declared.

use knobas_source::{AuthMethod, SourceDescriptor};
use wasmtime::component::Component;

use crate::bindings::knobas::adapter::credential;
use crate::permission::Permission;
use crate::{LoadError, Version};

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        let _ = component;
        Ok(Self {})
    }
}

/// The `permissions` import (#2659, ADR-0065): the ids of what the call's
/// adapter holds ([`crate::WasmAdapter::with_permissions`]). A function that
/// a permission gates asks `HostState::permissions` the same way.
impl crate::bindings::knobas::adapter::permissions::Host for crate::HostState {
    async fn held(&mut self) -> Vec<String> {
        self.permissions.iter().map(|p| p.id().to_owned()).collect()
    }
}

/// The `credential` import (#2663, #2664): what the reader set for the
/// call's source, and with the `credential` permission, the credential
/// itself. A call that runs for no source (the descriptor probes at load)
/// has nothing set.
impl credential::Host for crate::HostState {
    async fn facts(&mut self) -> credential::CredentialFacts {
        let held = self.hooks.policy().held();
        credential::CredentialFacts {
            method: held.method.map(method_name),
            secret: held.secret.is_some(),
            account: held.account.is_some(),
        }
    }

    async fn reveal(&mut self) -> Result<credential::CredentialHanded, String> {
        if !self.permissions.contains(&Permission::Credential) {
            return Err(format!(
                "this adapter does not hold the {:?} permission, so the host hands it no \
                 credential; it attaches the credential to requests for the source's own \
                 address instead",
                Permission::Credential.id()
            ));
        }
        let held = self.hooks.policy().held();
        Ok(credential::CredentialHanded {
            secret: held.secret.clone(),
            account: held.account.as_ref().map(|account| credential::Account {
                username: account.username.clone(),
                password: account.password.clone(),
            }),
        })
    }
}

/// `method` as the descriptor's `auth_methods` spells it.
fn method_name(method: AuthMethod) -> String {
    serde_json::to_value(method)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared, as `source::descriptor` drops `web_sign_in`: the
/// credential's spelling (#2662). An older component's credential goes as
/// `Authorization: Bearer`, as it always did.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    if version.major == 1 && version.minor < 8 {
        descriptor.credential_spelling = None;
    }
}
