//! What PostgreSQL can't hold of an item (#3231, ADR-0075).
//!
//! A run writes everything in one transaction, so an item the database refuses
//! used to fail the run, and every run after it. Two things are repaired before
//! the write, because the repair loses nothing a reader could see ([`repair`]): a
//! NUL in a text, and a date before the first one PostgreSQL knows. The rest is
//! stored whole or not at all: a text of too many words for the search index, and
//! a value too long for one of the mirror's indexes. Only the database can tell
//! those, so the sink asks it and leaves the one item out ([`too_large`]).
//!
//! An item left out goes with a word ([`NotStored`]): a run says it on the
//! source's row, and a read outside a run fails with it.

use std::collections::BTreeSet;

use chrono::Datelike as _;
use knobas_source::SyncItem;
use serde_json::Value;

/// The most items of one run that may go unstored. More than that is not about
/// an item.
pub(crate) const AT_MOST: usize = 100;

/// How many of them the source's row names.
const NAMED: usize = 3;

/// How many of them the activity line names.
const LOGGED: usize = 20;

/// The most characters of an id a line shows: the id may be what is too long.
const ID_SHOWN: usize = 80;

/// PostgreSQL's `program_limit_exceeded`: an index entry or a search vector over
/// its size.
const PROGRAM_LIMIT_EXCEEDED: &str = "54000";

/// Whether the database refused a statement because something in it is too large
/// for an index or a search vector, and not for any other reason.
pub(crate) fn too_large(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(error) if is_too_large(error.code().as_deref()))
}

fn is_too_large(code: Option<&str>) -> bool {
    code == Some(PROGRAM_LIMIT_EXCEEDED)
}

/// Whether `text` holds a NUL, which no PostgreSQL text can.
pub(crate) fn holds_nul(text: &str) -> bool {
    text.contains('\0')
}

/// Take out of `item` what PostgreSQL holds in no text and in no date: every NUL,
/// in the payload's keys too, and a date of 4713 BC or before. The id stays as it
/// is: without its NUL it would name another item.
pub(crate) fn repair(item: &mut SyncItem) {
    let texts = [Some(&mut item.title), Some(&mut item.body_text)];
    let optional = [item.author.as_mut(), item.web_url.as_mut()];
    for text in texts.into_iter().chain(optional).flatten() {
        without_nul(text);
    }
    if payload_holds_nul(&item.payload) {
        payload_without_nul(&mut item.payload);
    }
    // Year 0 is 1 BC, so -4712 is 4713 BC.
    if item.updated_at.is_some_and(|at| at.year() <= -4712) {
        item.updated_at = None;
    }
}

fn without_nul(text: &mut String) {
    if holds_nul(text) {
        text.retain(|c| c != '\0');
    }
}

fn payload_holds_nul(value: &Value) -> bool {
    match value {
        Value::String(text) => holds_nul(text),
        Value::Array(items) => items.iter().any(payload_holds_nul),
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| holds_nul(key) || payload_holds_nul(value)),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

fn payload_without_nul(value: &mut Value) {
    match value {
        Value::String(text) => without_nul(text),
        Value::Array(items) => items.iter_mut().for_each(payload_without_nul),
        Value::Object(fields) => {
            for (mut key, mut value) in std::mem::take(fields) {
                without_nul(&mut key);
                payload_without_nul(&mut value);
                fields.insert(key, value);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// The items of one run, or of one read outside a run, that the mirror could not
/// take. By id alone: a title may be one that stays in the mirror (ADR-0056).
#[derive(Debug, Default, Clone)]
pub(crate) struct NotStored {
    too_large: BTreeSet<String>,
    nul_in_id: BTreeSet<String>,
}

impl NotStored {
    /// `id` holds something too large for an index.
    pub(crate) fn too_large(&mut self, id: String) {
        self.too_large.insert(id);
    }

    /// `id` itself holds a NUL.
    pub(crate) fn nul_in_id(&mut self, id: String) {
        self.nul_in_id.insert(id);
    }

    /// The run dealt with `id` after all: it handed the item again in a form that
    /// fits, or as gone.
    pub(crate) fn settled(&mut self, id: &str) {
        self.too_large.remove(id);
    }

    pub(crate) fn count(&self) -> usize {
        self.too_large.len() + self.nul_in_id.len()
    }

    /// The line for the source's row, if there is one to say.
    pub(crate) fn line(&self) -> Option<String> {
        let large = self.too_large.len();
        let large = (large > 0).then(|| {
            let mut named: Vec<String> = self
                .too_large
                .iter()
                .take(NAMED)
                .map(|id| shown(id))
                .collect();
            if large > NAMED {
                let last = named.pop().unwrap_or_default();
                named.push(format!("{last} and {} more", large - NAMED));
            }
            let (items, were) = if large == 1 {
                ("item", "was")
            } else {
                ("items", "were")
            };
            format!(
                "{large} {items} too large to index {were} not stored: {}",
                named.join(", ")
            )
        });
        let nul = match self.nul_in_id.len() {
            0 => None,
            1 => Some("1 item whose id holds a NUL was not stored".to_owned()),
            n => Some(format!("{n} items whose ids hold a NUL were not stored")),
        };
        match (large, nul) {
            (Some(large), Some(nul)) => Some(format!("{large}; {nul}")),
            (large, nul) => large.or(nul),
        }
    }

    /// [`line`](Self::line), then what the adapter said it left out.
    pub(crate) fn before(&self, left_out: Option<String>) -> Option<String> {
        match (self.line(), left_out) {
            (Some(line), Some(left_out)) => Some(format!("{line}; {left_out}")),
            (line, left_out) => line.or(left_out),
        }
    }

    /// Why a read outside a run fails, if it handed an item of these. It has no
    /// row to say it on, and an answer without the item would hide it.
    pub(crate) fn refusal(&self) -> Option<String> {
        let first = match self.too_large.first() {
            Some(id) => format!("{} is too large to index and was not stored", shown(id)),
            None if self.nul_in_id.is_empty() => return None,
            None => "an item whose id holds a NUL was not stored".to_owned(),
        };
        let more = match self.count() - 1 {
            0 => String::new(),
            1 => ", nor was 1 more".to_owned(),
            more => format!(", nor were {more} more"),
        };
        Some(format!("{first}{more}. The mirror keeps what it had."))
    }

    /// What the run's activity line keeps of it.
    pub(crate) fn detail(&self) -> Option<Value> {
        (self.count() > 0).then(|| {
            let ids: Vec<String> = self
                .too_large
                .iter()
                .chain(&self.nul_in_id)
                .take(LOGGED)
                .map(|id| shown(id))
                .collect();
            serde_json::json!({ "count": self.count(), "ids": ids })
        })
    }
}

/// `id` as a line shows it: cut where it is long, and a NUL written out, because
/// without it the id would be another item's.
pub(crate) fn shown(id: &str) -> String {
    let cut = match id.char_indices().nth(ID_SHOWN) {
        Some((end, _)) => format!("{}…", &id[..end]),
        None => id.to_owned(),
    };
    cut.replace('\0', "\\0")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every other refusal fails the run: bad text and dates, which the repair
    /// should have met, a lock, a full disk, a cancelled statement, a lost
    /// connection.
    #[test]
    fn only_a_size_limit_is_about_the_item() {
        assert!(is_too_large(Some("54000")));
        for code in [
            "22021", "22P05", "22008", "23505", "40P01", "53100", "54001", "57014",
        ] {
            assert!(!is_too_large(Some(code)), "{code}");
        }
        assert!(!is_too_large(None));
        assert!(!too_large(&sqlx::Error::PoolClosed));
    }

    fn large(ids: &[&str]) -> NotStored {
        let mut not_stored = NotStored::default();
        for id in ids {
            not_stored.too_large((*id).to_owned());
        }
        not_stored
    }

    #[test]
    fn the_line_names_three_and_counts_the_rest() {
        assert_eq!(NotStored::default().line(), None);
        for (ids, says) in [
            (
                &["jira:PAY-1"][..],
                "1 item too large to index was not stored: jira:PAY-1",
            ),
            (
                &["a:3", "a:1", "a:2"],
                "3 items too large to index were not stored: a:1, a:2, a:3",
            ),
            (
                &["a:1", "a:2", "a:3", "a:4", "a:5"],
                "5 items too large to index were not stored: a:1, a:2, a:3 and 2 more",
            ),
        ] {
            assert_eq!(large(ids).line().as_deref(), Some(says));
        }
        let long = format!("a:{}", "ü".repeat(200));
        let says = large(&[&long]).line().unwrap();
        assert!(
            says.ends_with(&format!(": a:{}…", "ü".repeat(78))),
            "{says}"
        );
    }

    /// The adapter's own line comes after it, and neither hides the other.
    #[test]
    fn the_line_stands_before_the_adapter_s() {
        let mut both = large(&["a:1"]);
        both.nul_in_id("a:\0".to_owned());
        assert_eq!(
            both.before(Some("boards unavailable".to_owned())).unwrap(),
            "1 item too large to index was not stored: a:1; 1 item whose id holds a NUL was \
             not stored; boards unavailable"
        );
        let none = NotStored::default();
        assert_eq!(none.before(Some("boards".into())).unwrap(), "boards");
        assert_eq!(none.before(None), None);
    }

    #[test]
    fn an_item_the_run_dealt_with_later_is_not_named() {
        let mut two = large(&["a:1", "a:2"]);
        two.settled("a:1");
        assert_eq!(
            two.line().unwrap(),
            "1 item too large to index was not stored: a:2"
        );
    }
}
