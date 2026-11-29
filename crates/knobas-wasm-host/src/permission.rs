//! Permissions (ADR-0065 *The two permissions*, `CONTEXT.md#permission`,
//! spec #2638): a power beyond the sandbox's default that an external
//! adapter's manifest asks for and the reader grants.
//!
//! The manifest lists each in `permissions` ([`Ask`]): its id, whether it is
//! required, and one sentence, the author's, on what stops working without
//! it. Install shows them, the confirm hash covers them, and the reader's
//! choice is stored with the install. The adapter then holds some of them
//! ([`crate::WasmAdapter::with_permissions`]), and the component asks which
//! through the `permissions` import (`wit/credentials.wit`).
//!
//! The host knows the ids [`Permission::ALL`] names; a manifest naming any
//! other is refused. What each lets the component do arrives with the
//! function that needs it: that function asks
//! [`crate::WasmAdapter::holds`] (or the call's store does), and a denial is
//! the host's to enforce. The author's sentence is never judged.

/// A permission the host knows. The word is "permission", never "grant":
/// `knobas_source::grants` is what a credential may write.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "String", into = "String")]
pub enum Permission {
    /// Seeing the source's credential: a host import hands the component
    /// the secret and the account, for a sign-in it builds.
    Credential,
    /// Filling the passwords role (ADR-0056).
    Passwords,
}

impl Permission {
    /// Every permission the host knows, in the order the dialog draws them.
    pub const ALL: [Self; 2] = [Self::Credential, Self::Passwords];

    /// The id a manifest names it by, and the import answers.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Credential => "credential",
            Self::Passwords => "passwords",
        }
    }

    /// The permission of id `id`, or `None` for one the host does not know.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }
}

impl std::fmt::Display for Permission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id())
    }
}

impl TryFrom<String> for Permission {
    type Error = String;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::from_id(&id).ok_or_else(|| {
            let known: Vec<&str> = Self::ALL.iter().map(|p| p.id()).collect();
            format!(
                "permission {id:?} is not one this knobas knows ({})",
                known.join(", ")
            )
        })
    }
}

impl From<Permission> for String {
    fn from(permission: Permission) -> Self {
        permission.id().to_owned()
    }
}

/// One permission a manifest asks for, as written:
/// `{"id": "credential", "required": true, "without": "<one sentence>"}`.
/// Every field is required, and one it does not know is refused.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    pub id: Permission,
    /// Required: declining it means not installing. Optional: the adapter
    /// works without it and offers less.
    pub required: bool,
    /// The author's one sentence on what stops working without it. Shown
    /// as theirs; knobas enforces only the denial.
    pub without: String,
}

/// What an adapter holds once the reader confirmed `asks` and nothing was
/// held before: every one of them. Until the reader can switch an optional
/// permission (spec #2638), an optional one is granted with the rest.
#[must_use]
pub fn held_at_install(asks: &[Ask]) -> Vec<Permission> {
    asks.iter().map(|ask| ask.id).collect()
}

/// What an adapter holds after an update the reader confirmed: of what the
/// release asks for, a required one, one the installed adapter did not ask
/// for (the confirm showed it), and one it asked for and held. An optional
/// one the reader went without stays without.
#[must_use]
pub fn held_after_update(
    was_asked: &[Ask],
    was_held: &[Permission],
    asks: &[Ask],
) -> Vec<Permission> {
    asks.iter()
        .filter(|ask| {
            ask.required
                || !was_asked.iter().any(|old| old.id == ask.id)
                || was_held.contains(&ask.id)
        })
        .map(|ask| ask.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(id: Permission, required: bool) -> Ask {
        Ask {
            id,
            required,
            without: "Sign-in fails.".to_owned(),
        }
    }

    #[test]
    fn an_id_reads_back_as_itself_and_an_unknown_one_is_named() {
        for p in Permission::ALL {
            assert_eq!(Permission::from_id(p.id()), Some(p));
        }
        assert_eq!(
            Permission::from_id("credential"),
            Some(Permission::Credential)
        );
        assert_eq!(
            Permission::from_id("passwords"),
            Some(Permission::Passwords)
        );
        assert_eq!(
            Permission::try_from("disk".to_owned()).unwrap_err(),
            "permission \"disk\" is not one this knobas knows (credential, passwords)"
        );
    }

    #[test]
    fn an_install_holds_everything_confirmed() {
        let asks = [
            ask(Permission::Credential, true),
            ask(Permission::Passwords, false),
        ];
        assert_eq!(
            held_at_install(&asks),
            [Permission::Credential, Permission::Passwords]
        );
    }

    /// An update keeps the reader's earlier choice of an optional permission
    /// still asked for, holds one newly asked for (the confirm showed it), and
    /// holds a required one whatever was chosen before.
    #[test]
    fn an_update_keeps_an_optional_choice_and_holds_what_is_new_or_required() {
        let was = [ask(Permission::Passwords, false)];
        let optional_still = [ask(Permission::Passwords, false)];
        assert_eq!(held_after_update(&was, &[], &optional_still), []);
        assert_eq!(
            held_after_update(&was, &[Permission::Passwords], &optional_still),
            [Permission::Passwords]
        );
        let now_required = [ask(Permission::Passwords, true)];
        assert_eq!(
            held_after_update(&was, &[], &now_required),
            [Permission::Passwords]
        );
        let newly = [
            ask(Permission::Passwords, false),
            ask(Permission::Credential, false),
        ];
        assert_eq!(
            held_after_update(&was, &[], &newly),
            [Permission::Credential]
        );
        assert_eq!(held_after_update(&was, &[Permission::Passwords], &[]), []);
    }
}
