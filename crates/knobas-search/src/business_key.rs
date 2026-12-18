//! A title's business keys, read as `sync.title_keys` reads them (migration
//! `0114`): the `name: value` pairs after a title's last ` · `, every piece
//! of that part a pair, or none of it keys (#3052, #3063).
//!
//! The picker reads a name with its values taken out, and each value as one
//! word found only from its start (Björn's ruling of 2026-12-18, a
//! deliberate exception to the picker's rules for business keys alone).
//! What the database reads of a title (`sync.item_vector`,
//! `sync.name_prefixes`) is the same split, written in SQL; the two are held
//! to the same titles by this module's tests and `tests/it/business_key.rs`.

/// A title's keys: the title with every value taken out and the names kept
/// (`bare`), and the distinct non-empty values, lower case, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TitleKeys {
    pub bare: String,
    pub values: Vec<String>,
}

/// `title`'s business keys, or `None` where its last part after ` · ` is
/// not pairs, every piece of it, or no pair has a value.
pub(crate) fn title_keys(title: &str) -> Option<TitleKeys> {
    let (head, tail) = title.rsplit_once(" · ")?;
    let mut names: Vec<&str> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    for piece in tail.split(',') {
        let (name, value) = pair(piece)?;
        names.push(name);
        if !value.is_empty() {
            values.push(value.to_lowercase());
        }
    }
    values.sort_unstable();
    values.dedup();
    if values.is_empty() {
        return None;
    }
    let mut bare = String::with_capacity(head.len() + 3 + tail.len());
    bare.push_str(head);
    bare.push_str(" · ");
    for (at, name) in names.iter().enumerate() {
        if at > 0 {
            bare.push_str(", ");
        }
        bare.push_str(name);
        bare.push(':');
    }
    Some(TitleKeys { bare, values })
}

/// One piece as `^\s*([^\s:]+):(?:\s+(.*?))?\s*$` reads it: its name and its
/// value, trimmed, empty where it has none.
fn pair(piece: &str) -> Option<(&str, &str)> {
    let piece = piece.trim_start();
    let end = piece
        .find(|c: char| c.is_whitespace() || c == ':')
        .unwrap_or(piece.len());
    let (name, rest) = piece.split_at(end);
    let after = rest.strip_prefix(':')?;
    if name.is_empty() {
        return None;
    }
    if after.trim().is_empty() {
        return Some((name, ""));
    }
    after
        .starts_with(char::is_whitespace)
        .then(|| (name, after.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(title: &str) -> Option<(String, Vec<&'static str>)> {
        title_keys(title).map(|keys| {
            (
                keys.bare,
                keys.values
                    .into_iter()
                    .map(|value| &*Box::leak(value.into_boxed_str()))
                    .collect(),
            )
        })
    }

    /// The titles `tests/it/business_key.rs` holds `sync.title_keys` to.
    #[test]
    fn a_titles_keys_are_read_as_the_database_reads_them() {
        assert_eq!(
            keys("Trace · trace_id: 4eb1a580-253e-5727-8b6a-c890815b70e6"),
            Some((
                "Trace · trace_id:".to_owned(),
                vec!["4eb1a580-253e-5727-8b6a-c890815b70e6"]
            ))
        );
        assert_eq!(
            keys("settle payout · extOrderId: ORD_2024_0001, customer: ACME Corp, retries: , ok: 0"),
            Some((
                "settle payout · extOrderId:, customer:, retries:, ok:".to_owned(),
                vec!["0", "acme corp", "ord_2024_0001"]
            ))
        );
        // The last ` · ` only, and a value may hold a colon.
        assert_eq!(
            keys("a · b · at: 12:30"),
            Some(("a · b · at:".to_owned(), vec!["12:30"]))
        );
        // One piece that is no pair: none of the part is keys.
        assert_eq!(keys("Payout · new scheduler, owner: annabel"), None);
        assert_eq!(keys("Payout · owner:annabel"), None);
        assert_eq!(keys("Payout · owner: annabel,"), None);
        assert_eq!(keys("Payout · : annabel"), None);
        // Pairs without a value are keys of no value.
        assert_eq!(keys("Payout · owner: , retries:"), None);
        assert_eq!(keys("Payout owner: annabel"), None);
        // Each value once, lower case.
        assert_eq!(
            keys("x · a: K-1, b: k-1"),
            Some(("x · a:, b:".to_owned(), vec!["k-1"]))
        );
    }
}
