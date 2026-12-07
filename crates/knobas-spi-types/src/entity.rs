//! Entity addressing.
//!
//! An entity id is the string `"<namespace>:<key>"`. The namespace is either a
//! source id (`jira`, `gitea`, `confluence`) or a local kind (`note`, `ctx`).
//! Only the *first* `:` separates the two halves, so a key is free to contain
//! further `:` and `#` characters -- `confluence:ENG:SEPA design` has the key
//! `ENG:SEPA design`. The entity's kind is not part of the id; it lives in
//! `knobas.entity.kind`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A reference to an entity, addressed as `"<namespace>:<key>"`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct EntityRef {
    pub namespace: String,
    pub key: String,
}

/// Why a string is not a valid entity id.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EntityRefError {
    /// No `:` at all, so there is nothing to split on.
    #[error("entity id {0:?} has no ':' separating namespace from key")]
    MissingSeparator(String),
    /// The half before the first `:` is empty or whitespace-only.
    #[error("entity id {0:?} has an empty namespace")]
    EmptyNamespace(String),
    /// The half after the first `:` is empty or whitespace-only.
    #[error("entity id {0:?} has an empty key")]
    EmptyKey(String),
}

impl EntityRef {
    /// Build a reference from its two halves without parsing.
    pub fn new(namespace: &str, key: &str) -> Self {
        Self {
            namespace: namespace.to_owned(),
            key: key.to_owned(),
        }
    }

    /// Parse `"<namespace>:<key>"`, splitting on the **first** `:`.
    ///
    /// Both halves must carry non-whitespace content. The halves are stored
    /// verbatim, so `parse(s).to_string() == s` for every accepted `s`.
    pub fn parse(s: &str) -> Result<Self, EntityRefError> {
        let (namespace, key) = s
            .split_once(':')
            .ok_or_else(|| EntityRefError::MissingSeparator(s.to_owned()))?;
        if namespace.trim().is_empty() {
            return Err(EntityRefError::EmptyNamespace(s.to_owned()));
        }
        if key.trim().is_empty() {
            return Err(EntityRefError::EmptyKey(s.to_owned()));
        }
        Ok(Self::new(namespace, key))
    }
}

/// Namespaces knobas keeps for its own entities.
///
/// The namespace half of an id is either a source id or a local kind, and
/// these are the local kinds: `note:…`, `ctx:…`, `asset:…`, `route:…` and
/// `monitor:…` are written by knobas itself, never by an adapter. A source
/// that called itself `monitor` would write its items where monitors live, and
/// the per-item namespace guard could not tell -- it can only compare an item
/// against the source id it was given.
///
/// Here rather than in the sync engine because two independent places have to
/// agree on it: the engine rejects a run whose descriptor claims one of these,
/// and the SPI's contract battery rejects the adapter *before* it ever gets
/// that far. A second copy is how an adapter ends up certified against a list
/// that no longer matches the one that will refuse it.
pub const RESERVED_NAMESPACES: [&str; 5] = ["note", "ctx", "asset", "route", "monitor"];

/// Whether `namespace` is one knobas keeps for itself.
///
/// Case-insensitive: `NOTE:7f2c` addresses the same namespace as `note:7f2c`
/// to every human reading it, and a guard that disagreed would be trivially
/// side-stepped.
#[must_use]
pub fn is_reserved_namespace(namespace: &str) -> bool {
    RESERVED_NAMESPACES
        .iter()
        .any(|reserved| namespace.eq_ignore_ascii_case(reserved))
}

/// Display metadata for a kind **knobas owns**, declared by knobas itself.
///
/// The shape [`knobas_source::KindInfo`] has, minus the one field that only
/// means something for a synced kind: an owned kind is emitted by no sync, so
/// `full_sync_exhaustive` has no answer to give and the catalog supplies
/// `false` when it builds a `KindInfo` from this.
///
/// `&'static str` throughout because there is nothing to configure: the list
/// below is the whole of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnedKind {
    /// The `knobas.entity.kind` value, which is **also** the id namespace --
    /// see [`OWNED_KINDS`].
    pub id: &'static str,
    /// What one of them is called.
    pub label: &'static str,
    /// What several are called.
    pub plural: &'static str,
    /// Two characters, for the fixed-width chip.
    pub monogram: &'static str,
}

/// The entity kinds knobas **owns**: written by knobas itself, mirrored from
/// nowhere, emitted by no sync.
///
/// This is the list the kind catalog carries *in addition to* what source
/// descriptors declare (issue #46, story 21: an owned kind enters the catalog
/// "without pretending to be a source"). It lives here, beside
/// [`RESERVED_NAMESPACES`], because of the invariant that ties the two:
///
/// **every owned kind's id is also a reserved namespace**, and that is
/// load-bearing rather than tidy. Migration `0006`'s `item_entity_reserved_chk`
/// is written on the *namespace* half of an entity id, and the argument that a
/// note can never be swept crosses from the kind ("notes are owned") to the
/// namespace ("no mirror row may name a `note:` id"). If a later owned kind
/// were given an id that is not a reserved namespace, that argument would
/// silently stop holding for it -- so a test walks this list against
/// [`is_reserved_namespace`], and a second one walks `RESERVED_NAMESPACES`
/// against the migration.
///
/// The monograms are knobas' own words and are deliberately the ones the shell
/// already uses (`app/src/lib/shell/kinds.ts`): a kind whose chip said `NO` in
/// the launcher and `NT` in a room tile would be two kinds to a reader.
///
/// `asset` joined in M4.0 (issue #428) and is **the kind, not the type**: an
/// asset's *type* -- VM, container, database -- is `knobas_core::asset::TYPES`,
/// sixteen of them with monograms of their own,
/// and the chip a column row draws is the type's. `AS` is what the launcher
/// and a room tile put on an asset, where the question is which kind of thing
/// this is among tickets, pages and notes.
///
/// `route` joined it with the routes themselves (issue #432) and is an
/// entity for the reason spec §12.1 gives: a route is "addressable in its own
/// right -- searchable, linkable, chip-able, with its own `#/route/<id>`
/// address". `RO` rather than `RT`: `RP` is already the *repository* chip on
/// this list, and the estate's own type table (`knobas_core::asset::TYPES`) spends
/// both `RP` and `RT` on a reverse proxy and a runtime -- a route's chip has
/// to be readable beside those without being one of them.
pub const OWNED_KINDS: &[OwnedKind] = &[
    OwnedKind {
        id: "asset",
        label: "Asset",
        plural: "Assets",
        monogram: "AS",
    },
    OwnedKind {
        id: "note",
        label: "Note",
        plural: "Notes",
        monogram: "NT",
    },
    OwnedKind {
        id: "route",
        label: "Route",
        plural: "Routes",
        monogram: "RO",
    },
];

/// Whether `kind` is one knobas owns rather than mirrors.
#[must_use]
pub fn is_owned_kind(kind: &str) -> bool {
    OWNED_KINDS
        .iter()
        .any(|owned| kind.eq_ignore_ascii_case(owned.id))
}

impl fmt::Display for EntityRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.namespace, self.key)
    }
}

impl FromStr for EntityRef {
    type Err = EntityRefError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl TryFrom<String> for EntityRef {
    type Error = EntityRefError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        Self::parse(&s)
    }
}

impl From<EntityRef> for String {
    fn from(e: EntityRef) -> Self {
        e.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_source_and_local_ids() {
        let e = EntityRef::parse("jira:PAY-231").unwrap();
        assert_eq!((e.namespace.as_str(), e.key.as_str()), ("jira", "PAY-231"));
        // key may itself contain ':' and '#'
        let e = EntityRef::parse("gitea:tidewater/payout-service#142").unwrap();
        assert_eq!(e.key, "tidewater/payout-service#142");
        let e = EntityRef::parse("confluence:ENG:SEPA design").unwrap();
        assert_eq!(e.key, "ENG:SEPA design");
        assert_eq!(EntityRef::new("note", "7f2c").to_string(), "note:7f2c");
    }

    #[test]
    fn rejects_malformed() {
        for bad in ["", "jira", ":PAY-1", "jira:", "  :  "] {
            assert!(EntityRef::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }
}
