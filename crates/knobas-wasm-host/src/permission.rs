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

/// Why a choice of permissions is refused: an id the host does not know, one
/// the adapter does not ask for, or a required one the reader tried to go
/// without (spec #2638: declining a required permission is not offered).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    /// The sentence [`Permission`]'s `TryFrom` gives.
    #[error("{0}")]
    Unknown(String),
    #[error("the adapter does not ask for the permission \"{0}\"")]
    NotAsked(Permission),
    #[error(
        "the permission \"{0}\" is required: the way to go without it is not to install the \
         adapter"
    )]
    Required(Permission),
}

/// The permissions the reader names by id (a confirm's declines, a switch).
///
/// # Errors
///
/// [`Refused::Unknown`] for an id the host does not know.
pub fn parse_ids(ids: &[String]) -> Result<Vec<Permission>, Refused> {
    ids.iter().map(|id| parse_id(id)).collect()
}

/// The permission the reader names by `id`.
///
/// # Errors
///
/// [`Refused::Unknown`] for an id the host does not know.
pub fn parse_id(id: &str) -> Result<Permission, Refused> {
    Permission::try_from(id.to_owned()).map_err(Refused::Unknown)
}

/// What an adapter holds once the reader confirmed `asks` and nothing was
/// held before: every one of them but the optional ones in `declined`, the
/// reader's switches in the install dialog (#2660). A declined id the release
/// does not ask for is no choice and changes nothing.
///
/// # Errors
///
/// [`Refused::Required`] when `declined` names a required ask.
pub fn held_at_install(asks: &[Ask], declined: &[Permission]) -> Result<Vec<Permission>, Refused> {
    held_after_update(&[], &[], asks, declined)
}

/// What an adapter holds after an update the reader confirmed: of what the
/// release asks for, a required one, one the installed adapter did not ask
/// for (the confirm showed it) unless the reader declined it there, and one
/// it asked for and held. An optional one the reader went without stays
/// without. The update asks only about what is new, so `declined` moves only
/// a new ask.
///
/// # Errors
///
/// [`Refused::Required`] when `declined` names a required ask.
pub fn held_after_update(
    was_asked: &[Ask],
    was_held: &[Permission],
    asks: &[Ask],
    declined: &[Permission],
) -> Result<Vec<Permission>, Refused> {
    if let Some(ask) = asks.iter().find(|a| a.required && declined.contains(&a.id)) {
        return Err(Refused::Required(ask.id));
    }
    Ok(asks
        .iter()
        .filter(|ask| {
            let new = !was_asked.iter().any(|old| old.id == ask.id);
            ask.required
                || (new && !declined.contains(&ask.id))
                || (!new && was_held.contains(&ask.id))
        })
        .map(|ask| ask.id)
        .collect())
}

/// What an adapter holds once the reader switched `id` on or off in Settings
/// (#2661): `held` with `id` in or out, in the order of `asks`.
///
/// # Errors
///
/// [`Refused::NotAsked`] when `asks` has no `id`, [`Refused::Required`] when
/// it is required: only an optional permission has a switch.
pub fn switched(
    asks: &[Ask],
    held: &[Permission],
    id: Permission,
    on: bool,
) -> Result<Vec<Permission>, Refused> {
    match asks.iter().find(|ask| ask.id == id) {
        None => Err(Refused::NotAsked(id)),
        Some(ask) if ask.required => Err(Refused::Required(id)),
        Some(_) => Ok(asks
            .iter()
            .map(|ask| ask.id)
            .filter(|p| if *p == id { on } else { held.contains(p) })
            .collect()),
    }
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

    /// An install holds every ask but the optional ones the reader went
    /// without; a required one cannot be declined, and an id the release
    /// does not ask for is no choice at all.
    #[test]
    fn an_install_holds_what_is_asked_but_the_optional_ones_declined() {
        let asks = [
            ask(Permission::Credential, true),
            ask(Permission::Passwords, false),
        ];
        assert_eq!(
            held_at_install(&asks, &[]),
            Ok(vec![Permission::Credential, Permission::Passwords])
        );
        assert_eq!(
            held_at_install(&asks, &[Permission::Passwords]),
            Ok(vec![Permission::Credential])
        );
        assert_eq!(
            held_at_install(&asks, &[Permission::Credential]),
            Err(Refused::Required(Permission::Credential))
        );
        assert_eq!(
            held_at_install(&asks[..1], &[Permission::Passwords]),
            Ok(vec![Permission::Credential])
        );
        assert_eq!(
            Refused::Required(Permission::Credential).to_string(),
            "the permission \"credential\" is required: the way to go without it is not to \
             install the adapter"
        );
    }

    /// Switching after install: an optional ask goes on or off, the rest
    /// stays as held, in the manifest's order; a required one and one the
    /// adapter does not ask for are refused.
    #[test]
    fn a_switch_moves_only_an_optional_permission_the_adapter_asks_for() {
        let asks = [
            ask(Permission::Credential, true),
            ask(Permission::Passwords, false),
        ];
        let all = [Permission::Credential, Permission::Passwords];
        assert_eq!(
            switched(&asks, &all, Permission::Passwords, false),
            Ok(vec![Permission::Credential])
        );
        assert_eq!(
            switched(
                &asks,
                &[Permission::Credential],
                Permission::Passwords,
                true
            ),
            Ok(all.to_vec())
        );
        assert_eq!(
            switched(&asks, &all, Permission::Passwords, true),
            Ok(all.to_vec())
        );
        assert_eq!(
            switched(&asks, &all, Permission::Credential, false),
            Err(Refused::Required(Permission::Credential))
        );
        assert_eq!(
            switched(&asks[..1], &all[..1], Permission::Passwords, true),
            Err(Refused::NotAsked(Permission::Passwords))
        );
        assert_eq!(
            Refused::NotAsked(Permission::Passwords).to_string(),
            "the adapter does not ask for the permission \"passwords\""
        );
    }

    /// What the reader sends as ids: each known one, or the refusal naming
    /// an unknown one.
    #[test]
    fn ids_from_the_reader_read_as_permissions_or_name_the_unknown_one() {
        assert_eq!(
            parse_ids(&["passwords".to_owned()]),
            Ok(vec![Permission::Passwords])
        );
        assert_eq!(
            parse_ids(&["disk".to_owned()]).unwrap_err().to_string(),
            "permission \"disk\" is not one this knobas knows (credential, passwords)"
        );
    }

    /// An update keeps the reader's earlier choice of an optional permission
    /// still asked for, holds one newly asked for unless the reader declined
    /// it in the update's dialog, and holds a required one whatever was
    /// chosen before. A decline of what is not new changes nothing: the
    /// update asks only about what is new.
    #[test]
    fn an_update_keeps_an_optional_choice_and_asks_only_about_what_is_new() {
        let was = [ask(Permission::Passwords, false)];
        let optional_still = [ask(Permission::Passwords, false)];
        assert_eq!(
            held_after_update(&was, &[], &optional_still, &[]),
            Ok(vec![])
        );
        assert_eq!(
            held_after_update(&was, &[Permission::Passwords], &optional_still, &[]),
            Ok(vec![Permission::Passwords])
        );
        assert_eq!(
            held_after_update(
                &was,
                &[Permission::Passwords],
                &optional_still,
                &[Permission::Passwords]
            ),
            Ok(vec![Permission::Passwords]),
            "an earlier choice is not asked again"
        );
        let now_required = [ask(Permission::Passwords, true)];
        assert_eq!(
            held_after_update(&was, &[], &now_required, &[]),
            Ok(vec![Permission::Passwords])
        );
        assert_eq!(
            held_after_update(&was, &[], &now_required, &[Permission::Passwords]),
            Err(Refused::Required(Permission::Passwords))
        );
        let newly = [
            ask(Permission::Passwords, false),
            ask(Permission::Credential, false),
        ];
        assert_eq!(
            held_after_update(&was, &[], &newly, &[]),
            Ok(vec![Permission::Credential])
        );
        assert_eq!(
            held_after_update(
                &was,
                &[Permission::Passwords],
                &newly,
                &[Permission::Credential]
            ),
            Ok(vec![Permission::Passwords])
        );
        assert_eq!(
            held_after_update(&was, &[Permission::Passwords], &[], &[]),
            Ok(vec![])
        );
    }
}
