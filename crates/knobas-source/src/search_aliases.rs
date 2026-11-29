//! The short names `in:` and `source:` take for an adapter's sources (#2654,
//! spec #2638 story 4, ADR-0065 *How a pure answer crosses*), declared by the
//! adapter in [`SourceDescriptor::search_aliases`](crate::SourceDescriptor::search_aliases).
//!
//! A built-in's aliases are knobas's own table (`in:ji`, `in:cf`, spec §4).
//! An external adapter lists its own here, and the search reads them as it
//! reads the table: an alias names the adapter **kind**, so `in:<alias>`
//! narrows to every enabled source of it.
//!
//! An alias is spelled as an instance id is
//! ([`validate_instance_id`](crate::instance::validate_instance_id)): a
//! lowercase ASCII letter, then lowercase letters, digits and `-`, at most
//! [`MAX_LEN`] characters, so the search's grammar reads it as one token
//! after `in:`. Each is listed once. [`check`] holds a declaration to these
//! rules (contract battery clause 20), and install refuses one that breaks
//! them.
//!
//! **What a collision does** (the ruling of #2654). An exact source id comes
//! first, as it does for a built-in alias. An alias that is also one of
//! knobas's own, or the kind of a configured adapter, is shadowed: the
//! built-in meaning wins, so installing an adapter never changes what a
//! query already meant. Two installed adapters that list the same alias
//! share it: `in:<alias>` narrows to the sources of both. Neither collision
//! is refused, so a later knobas release that adds a built-in alias never
//! refuses an adapter already installed.

use crate::SourceDescriptor;

/// The longest alias, in characters: an instance id's limit.
pub const MAX_LEN: usize = crate::instance::INSTANCE_ID_MAX;

/// Why a declaration is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AliasError {
    #[error("alias {0:?} is not a lowercase letter followed by lowercase letters, digits and `-`")]
    Shape(String),
    #[error("alias {0:?} is longer than {MAX_LEN} characters")]
    TooLong(String),
    #[error("alias {0:?} is listed twice")]
    Twice(String),
}

/// Hold `descriptor`'s search aliases to the rules in the module doc.
///
/// # Errors
///
/// The first alias that breaks one, and how.
pub fn check(descriptor: &SourceDescriptor) -> Result<(), AliasError> {
    let mut seen = std::collections::BTreeSet::new();
    for alias in &descriptor.search_aliases {
        let mut chars = alias.chars();
        let first_ok = chars.next().is_some_and(|c| c.is_ascii_lowercase());
        if !first_ok
            || !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(AliasError::Shape(alias.clone()));
        }
        if alias.chars().count() > MAX_LEN {
            return Err(AliasError::TooLong(alias.clone()));
        }
        if !seen.insert(alias.as_str()) {
            return Err(AliasError::Twice(alias.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(aliases: &[&str]) -> SourceDescriptor {
        let mut d = crate::tests::a_descriptor();
        d.search_aliases = aliases.iter().map(|a| (*a).to_owned()).collect();
        d
    }

    #[test]
    fn slugs_listed_once_pass_and_none_at_all_passes() {
        assert_eq!(check(&listing(&[])), Ok(()));
        assert_eq!(check(&listing(&["xw", "xwiki", "wiki-2"])), Ok(()));
    }

    #[test]
    fn an_alias_the_grammar_cannot_read_as_one_token_is_refused() {
        for bad in ["", "Xw", "x w", "in:xw", "2xw", "-xw", "xw_1", "xé"] {
            assert_eq!(
                check(&listing(&[bad])),
                Err(AliasError::Shape(bad.to_owned())),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_long_alias_and_a_repeated_one_are_refused() {
        let long = "x".repeat(MAX_LEN + 1);
        assert_eq!(
            check(&listing(&[&long])),
            Err(AliasError::TooLong(long.clone()))
        );
        assert_eq!(check(&listing(&[&long[..MAX_LEN]])), Ok(()));
        assert_eq!(
            check(&listing(&["xw", "wiki", "xw"])),
            Err(AliasError::Twice("xw".to_owned()))
        );
    }
}
