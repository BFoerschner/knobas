//! Which kind a section's mirror listing holds, declared by an external
//! adapter (#2677, spec #2638): [`crate::Source::mirror_listing_kind`] as a
//! constant in the descriptor, which the WASM host answers that method with.
//!
//! A built-in answers `mirror_listing_kind` itself, from the entity's key
//! (Gitea: a repository's `branches` and `commits`, from its branch
//! records), and declares none. An external adapter lists here, for a kind
//! and a section of its view, the kind of the records under such an entity
//! that its `mirror-listing` export draws that section from. The app then
//! hands the export the entity's record and those records, and a page the
//! source never answered draws from them first (ADR-0042 as amended
//! 2026-11-12).
//!
//! **The host tells a listing by its section.** An entity id does not say
//! its kind, and `mirror_listing_kind` is handed only the id, so the host
//! answers a section with the kind the entries naming it hold. [`check`]
//! therefore refuses one section that holds two kinds: the answer would
//! depend on which entity asked, which the host cannot see. An entity of
//! another kind asked the same section gets the same answer, and the
//! component's `mirror-listing`, which is handed the entity, draws nothing
//! for it.

/// One section whose listing is drawn from the mirror.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MirrorListing {
    /// The kind of the entity whose page shows the section.
    pub kind: String,
    /// The section, as the view names it; `None` for the view's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// The kind of the records under the entity the listing is drawn from.
    pub holds: String,
}

/// The kind the listing of `section` holds, where one is declared: what
/// the WASM host answers `mirror_listing_kind` with.
#[must_use]
pub fn listing_kind<'a>(listings: &'a [MirrorListing], section: Option<&str>) -> Option<&'a str> {
    listings
        .iter()
        .find(|listing| listing.section.as_deref() == section)
        .map(|listing| listing.holds.as_str())
}

/// Hold `listings` to their rules against the descriptor's kind ids
/// `kinds`: each `kind` and `holds` one of them, no blank section, no kind
/// and section declared twice, and no section holding two kinds (the
/// module's *The host tells a listing by its section*). At load and in the
/// contract battery, clause 21.
///
/// # Errors
///
/// The first rule broken, in words.
pub fn check(listings: &[MirrorListing], kinds: &[&str]) -> Result<(), String> {
    for (n, listing) in listings.iter().enumerate() {
        let section = listing.section.as_deref();
        if !kinds.contains(&listing.kind.as_str()) {
            return Err(format!(
                "a listing of kind {:?}, which the descriptor does not declare",
                listing.kind
            ));
        }
        if !kinds.contains(&listing.holds.as_str()) {
            return Err(format!(
                "the {:?} listing of {:?} holds {:?}, which the descriptor does not declare",
                section, listing.kind, listing.holds
            ));
        }
        if section.is_some_and(|s| s.trim().is_empty()) {
            return Err(format!(
                "a listing of kind {:?} names a blank section",
                listing.kind
            ));
        }
        for earlier in &listings[..n] {
            if earlier.section.as_deref() != section {
                continue;
            }
            if earlier.kind == listing.kind {
                return Err(format!(
                    "section {section:?} of kind {:?} is declared twice",
                    listing.kind
                ));
            }
            if earlier.holds != listing.holds {
                return Err(format!(
                    "section {section:?} holds two kinds, {:?} under {:?} and {:?} under {:?}: \
                     knobas tells a listing by its section, since an entity id does not say \
                     its kind",
                    earlier.holds, earlier.kind, listing.holds, listing.kind
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(kind: &str, section: Option<&str>, holds: &str) -> MirrorListing {
        MirrorListing {
            kind: kind.to_owned(),
            section: section.map(str::to_owned),
            holds: holds.to_owned(),
        }
    }

    const KINDS: [&str; 4] = ["repo", "branch", "pr", "commit"];

    #[test]
    fn a_section_s_listing_holds_the_kind_declared_for_it() {
        let listings = [
            listing("repo", Some("branches"), "branch"),
            listing("repo", Some("commits"), "commit"),
        ];
        assert_eq!(listing_kind(&listings, Some("branches")), Some("branch"));
        assert_eq!(listing_kind(&listings, Some("commits")), Some("commit"));
        assert_eq!(listing_kind(&listings, Some("files")), None);
        assert_eq!(listing_kind(&listings, None), None);
        assert_eq!(
            listing_kind(&[listing("repo", None, "branch")], None),
            Some("branch")
        );
    }

    #[test]
    fn a_declaration_in_the_rules_passes() {
        let listings = [
            listing("repo", Some("branches"), "branch"),
            listing("repo", Some("commits"), "commit"),
            listing("branch", Some("commits"), "commit"),
            listing("pr", None, "commit"),
        ];
        assert_eq!(check(&listings, &KINDS), Ok(()));
        assert_eq!(check(&[], &KINDS), Ok(()));
    }

    #[test]
    fn each_rule_broken_is_refused_by_name() {
        let refused = |listings: &[MirrorListing]| check(listings, &KINDS).unwrap_err();
        assert!(
            refused(&[listing("org", Some("repos"), "repo")]).contains("kind \"org\""),
            "an undeclared kind"
        );
        assert!(
            refused(&[listing("repo", Some("branches"), "tag")]).contains("holds \"tag\""),
            "an undeclared held kind"
        );
        assert!(
            refused(&[listing("repo", Some(" "), "branch")]).contains("blank section"),
            "a blank section"
        );
        assert!(
            refused(&[
                listing("repo", Some("branches"), "branch"),
                listing("repo", Some("branches"), "branch"),
            ])
            .contains("twice"),
            "a kind and section declared twice"
        );
        assert!(
            refused(&[
                listing("repo", Some("commits"), "commit"),
                listing("branch", Some("commits"), "branch"),
            ])
            .contains("two kinds"),
            "one section holding two kinds"
        );
    }
}
