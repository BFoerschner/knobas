//! The call tree block's parts (#2982, `knobas:adapter@1.17.0` and later):
//! items under the items that started them, one of them the item the page
//! shows, which a reader jumps up and down in.
//!
//! **Frozen once landed**, as the rest of the block vocabulary is
//! ([`view`](crate::view)): a new field is a §10.8 entry, additive only.
//!
//! A row says what it is as a [`Chip`] in two parts (a scenario and a
//! process model), which also names the address of the page it leads to;
//! a state with its tone; and up to [`QUIET_MOST`] quiet values, typed as a
//! table's cells are (a start as an instant, a length as a duration or, from
//! 1.21.0 (#3014), as a length to the millisecond), which
//! the shell says in its own words. A row the source cannot say an item for
//! is a **line** instead: *what started it is no longer on the server*.
//!
//! A row's children are sent in `rows`, or not sent: `unsent` says they
//! exist, with their number where it is known, and the shell reads them
//! when the reader opens the row ([`Source::page_branch`](crate::Source::page_branch)).
//! The same thing started many times is one row whose chip carries the
//! count (`create api ×130`) and whose children are the many.

use crate::Tone;
use crate::table::{Chip, ViewValue};

/// The most quiet values a row carries: a clock time and a length, say.
pub const QUIET_MOST: usize = 2;

/// The most rows one tree, or one branch read, holds, its rows' rows
/// counted: past it the source sends a branch's children unsent.
pub const ROWS_MOST: usize = 2_000;

/// One row of a [`Block::CallTree`](crate::view::Block::CallTree), or of a
/// branch read's answer.
///
/// Every string in it is source text, interpolated.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct CallRow {
    /// Names the row apart from every other of its tree, the rows a branch
    /// read brings included: what a branch read is asked by, and what the
    /// shell keeps a row folded or open by while the reader jumps. The
    /// source's own id, never parsed.
    pub key: String,
    /// What the row is: a chip in two parts, leading to its `path` and
    /// `state` on the same page and source. A chip with a `count` is the
    /// same thing started that many times, its children the many. `None`
    /// for a line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub chip: Option<Chip>,
    /// What isn't known, said on a row of its own in place of a chip:
    /// *what started it is no longer on the server*, *looking for what
    /// started it*. A line has no state, no quiet value, no `here` and no
    /// children. `None` for a row with a chip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub line: Option<String>,
    /// Its state: a word the shell draws by its tone. Left out for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub state: Option<CallState>,
    /// The loudest state of what stands under this row, sent or not, apart
    /// from its own `state` (#3039, 1.19.0): a word and a tone, drawn as a
    /// small mark after the row's own state. Left out where nothing under it
    /// needs saying.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub below: Option<CallState>,
    /// Up to [`QUIET_MOST`] values drawn quiet after it, in order: text, a
    /// monospaced id, a number, an instant, a length, a size. Left out when
    /// empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<ViewValue>>", optional)]
    pub quiet: Vec<ViewValue>,
    /// Its children that were sent, in the source's order. Left out when
    /// empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<CallRow>>", optional)]
    pub rows: Vec<CallRow>,
    /// Its children were not sent: the shell reads them when the row is
    /// opened. Never beside `rows`. Left out for a row whose children were
    /// all sent, or that has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unsent: Option<Unsent>,
    /// The item the page shows: drawn marked and leading nowhere, the way
    /// from the top down to it and its own children open. Exactly one row
    /// of a tree; none of a branch read's. Left out when `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub here: bool,
}

/// A row's state: `word` drawn by its `tone`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct CallState {
    pub word: String,
    pub tone: Tone,
}

/// A row's children that were not sent.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Unsent {
    /// How many, where the source knows. Never 0. Left out where unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub count: Option<u32>,
}

impl CallState {
    /// Whether `self` is a valid `below` state (worded, not blank; battery
    /// clauses 48 and 51).
    ///
    /// # Errors
    ///
    /// The wording rule it breaks, naming `at`.
    pub fn check_below(&self, at: &str) -> Result<(), String> {
        if self.word.trim().is_empty() {
            return Err(format!(
                "{at} has a `below` state with no word: leave `below` out where nothing under it \
                 needs saying"
            ));
        }
        Ok(())
    }
}

impl CallRow {
    /// A row of `chip`, with nothing else.
    #[must_use]
    pub fn of(key: impl Into<String>, chip: Chip) -> Self {
        Self {
            chip: Some(chip),
            line: None,
            ..Self::line(key, "")
        }
    }

    /// A row that says `line` in place of a chip.
    #[must_use]
    pub fn line(key: impl Into<String>, line: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            chip: None,
            line: Some(line.into()),
            state: None,
            below: None,
            quiet: Vec::new(),
            rows: Vec::new(),
            unsent: None,
            here: false,
        }
    }

    /// This row and every row under it that was sent, this row first.
    #[must_use]
    pub fn every_row(&self) -> Vec<&CallRow> {
        let mut all = vec![self];
        for row in &self.rows {
            all.extend(row.every_row());
        }
        all
    }
}

/// Whether the rows of a call tree keep their shape (battery clause 51):
/// at least one row where `here` is true (a branch read may answer none, its
/// children gone since the tree was sent); at most [`ROWS_MOST`], counted through every level;
/// each key not blank and apart from every other; each row a chip held by
/// [`Chip::check`] on `keys` or a line with words, never both and never
/// neither; a line with no state, no `below`, no quiet value, no children
/// and no `here`; a state and a `below` state each worded; at most
/// [`QUIET_MOST`] quiet values, each text, a
/// monospaced id, a number, an instant in RFC 3339, a length or a size,
/// text not blank; children sent or unsent, never both, an unsent count
/// never 0; and exactly one row `here` where `here` is true, none where it
/// is false (a branch read's answer). `on` names where it stands, for the
/// error.
///
/// # Errors
///
/// The first rule it breaks, in words.
pub fn check_rows(on: &str, rows: &[CallRow], keys: &[String], here: bool) -> Result<(), String> {
    if rows.is_empty() && here {
        return Err(format!(
            "{on} has no row: leave the block out where there is nothing to show"
        ));
    }
    let every: Vec<&CallRow> = rows.iter().flat_map(CallRow::every_row).collect();
    if every.len() > ROWS_MOST {
        return Err(format!(
            "{on} holds {} rows, past the {ROWS_MOST} it may: send a branch's children `unsent` and \
             knobas reads them when the reader opens it",
            every.len()
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for row in &every {
        check_row(on, row, keys)?;
        if !seen.insert(row.key.as_str()) {
            return Err(format!(
                "two rows of {on} are keyed {:?}: each row of a tree is keyed apart from every other",
                row.key
            ));
        }
    }
    let marked = every.iter().filter(|row| row.here).count();
    match (here, marked) {
        (true, 1) | (false, 0) => Ok(()),
        (true, 0) => Err(format!(
            "{on} marks no row `here`: mark the row of the item the page shows"
        )),
        (true, n) => Err(format!(
            "{on} marks {n} rows `here`: mark only the row of the item the page shows"
        )),
        (false, _) => Err(format!(
            "{on} marks a row `here`: a branch's children are read under a row, and the item the \
             page shows is marked in the tree the view sends"
        )),
    }
}

/// [`check_rows`] for one row, its children aside.
fn check_row(on: &str, row: &CallRow, keys: &[String]) -> Result<(), String> {
    let key = &row.key;
    if key.trim().is_empty() {
        return Err(format!(
            "a row of {on} has a blank key: give each row a key of its own"
        ));
    }
    let at = format!("row {key:?} of {on}");
    match (&row.chip, &row.line) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "{at} has a chip and a line: a row says what it is, or what isn't known, not both"
            ));
        }
        (None, None) => {
            return Err(format!(
                "{at} has neither a chip nor a line: say what it is, or what isn't known"
            ));
        }
        (Some(chip), None) => chip.check(&at, keys)?,
        (None, Some(line)) => {
            if line.trim().is_empty() {
                return Err(format!("{at} has a blank line"));
            }
            if row.state.is_some()
                || row.below.is_some()
                || !row.quiet.is_empty()
                || !row.rows.is_empty()
                || row.unsent.is_some()
                || row.here
            {
                return Err(format!(
                    "{at} is a line, yet has a state, a `below` state, a quiet value, children or \
                     `here`: a line says only what isn't known"
                ));
            }
        }
    }
    if row
        .state
        .as_ref()
        .is_some_and(|state| state.word.trim().is_empty())
    {
        return Err(format!(
            "{at} has a state with no word: leave the state out where there is none"
        ));
    }
    if let Some(below) = &row.below {
        below.check_below(&at)?;
    }
    if row.quiet.len() > QUIET_MOST {
        return Err(format!(
            "{at} has {} quiet values, past the {QUIET_MOST} it may",
            row.quiet.len()
        ));
    }
    for value in &row.quiet {
        check_quiet(&at, value)?;
    }
    if !row.rows.is_empty() && row.unsent.is_some() {
        return Err(format!(
            "{at} sends its children and says they were not sent: leave `unsent` out where `rows` \
             holds them"
        ));
    }
    if row
        .unsent
        .as_ref()
        .is_some_and(|unsent| unsent.count == Some(0))
    {
        return Err(format!(
            "{at} has 0 children unsent: leave `unsent` out of a row with no children"
        ));
    }
    Ok(())
}

/// Whether `value` can be drawn quiet on a row (battery clause 51).
fn check_quiet(at: &str, value: &ViewValue) -> Result<(), String> {
    match value {
        ViewValue::Text { text } | ViewValue::Mono { text } if text.trim().is_empty() => {
            Err(format!("{at} has a blank quiet value: leave it out"))
        }
        ViewValue::Text { .. }
        | ViewValue::Mono { .. }
        | ViewValue::Number { .. }
        | ViewValue::Size { .. } => Ok(()),
        ViewValue::Instant { at: instant } => chrono::DateTime::parse_from_rfc3339(instant)
            .map(|_| ())
            .map_err(|error| {
                format!("{at} has a quiet instant {instant:?}, not RFC 3339: {error}")
            }),
        // A length to the millisecond (#3014): most runs a server starts take
        // less than a second.
        ViewValue::Duration { since, .. } | ViewValue::Length { since, .. } => match since {
            Some(since) => chrono::DateTime::parse_from_rfc3339(since)
                .map(|_| ())
                .map_err(|error| {
                    format!(
                        "{at} has a quiet length counting since {since:?}, not RFC 3339: {error}"
                    )
                }),
            None => Ok(()),
        },
        ViewValue::State { .. }
        | ViewValue::Key { .. }
        | ViewValue::Steps { .. }
        | ViewValue::Chip(_)
        | ViewValue::Span { .. }
        | ViewValue::Pairs { .. }
        // Several chips (#2972) are a run's table's, not a tree row's.
        | ViewValue::Chips { .. } => Err(format!(
            "{at} has a quiet value knobas does not draw on a tree's row: hand text, a monospaced \
             id, a number, an instant, a length or a size"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chip(name: &str) -> Chip {
        Chip {
            context: "Orders".into(),
            name: name.into(),
            count: None,
            path: Some(format!("process/{name}")),
            state: crate::page::ViewState::new(),
            gone: false,
        }
    }

    /// A top, its child the item the page shows, and that one's group of
    /// 130 unsent.
    fn tree() -> Vec<CallRow> {
        let mut group = CallRow::of(
            "c/create-api",
            Chip {
                count: Some(130),
                path: None,
                ..chip("create api")
            },
        );
        group.unsent = Some(Unsent { count: Some(130) });
        let mut here = CallRow::of("b", chip("ship"));
        here.here = true;
        here.state = Some(CallState {
            word: "running".into(),
            tone: Tone::Info,
        });
        here.quiet = vec![
            ViewValue::Instant {
                at: "2026-12-15T09:00:00Z".into(),
            },
            ViewValue::Duration {
                seconds: 40,
                since: None,
            },
        ];
        here.rows = vec![group];
        let mut top = CallRow::of("a", chip("order"));
        top.below = Some(CallState {
            word: "1 failed under it".into(),
            tone: Tone::Err,
        });
        top.rows = vec![here, CallRow::line("a/gone", "no longer on the server")];
        vec![top]
    }

    #[test]
    fn a_tree_with_one_row_here_keeps_its_shape() {
        assert_eq!(check_rows("the tree", &tree(), &[], true), Ok(()));
    }

    /// A row may say a length to the millisecond (#3014, 1.21.0), one that
    /// still runs from its start.
    #[test]
    fn a_row_says_a_length_to_the_millisecond() {
        for since in [None, Some("2026-12-15T09:00:00Z".to_owned())] {
            let mut rows = tree();
            rows[0].rows[0].quiet[1] = ViewValue::Length { ms: 842, since };
            assert_eq!(check_rows("the tree", &rows, &[], true), Ok(()));
        }
    }

    #[test]
    fn a_row_round_trips_and_leaves_out_what_it_lacks() {
        let rows = tree();
        let wire = serde_json::to_value(&rows).unwrap();
        assert_eq!(wire[0].get("unsent"), None);
        assert_eq!(wire[0].get("here"), None);
        assert_eq!(wire[0]["below"]["word"], "1 failed under it");
        assert_eq!(wire[0]["below"]["tone"], "err");
        assert_eq!(wire[0]["rows"][0].get("below"), None);
        assert_eq!(wire[0]["rows"][0]["here"], true);
        assert_eq!(wire[0]["rows"][0]["rows"][0]["unsent"]["count"], 130);
        assert_eq!(wire[0]["rows"][1]["line"], "no longer on the server");
        assert_eq!(wire[0]["rows"][1].get("chip"), None);
        let back: Vec<CallRow> = serde_json::from_value(wire).unwrap();
        assert_eq!(back, rows);
    }

    #[test]
    fn a_branch_read_marks_no_row_here() {
        let mut rows = tree();
        rows[0].rows[0].here = false;
        assert_eq!(check_rows("the branch", &rows, &[], false), Ok(()));
        assert_eq!(
            check_rows("the branch", &[], &[], false),
            Ok(()),
            "a branch whose children went since the tree was sent answers none"
        );
        assert!(
            check_rows("the branch", &tree(), &[], false)
                .unwrap_err()
                .contains("marks a row `here`")
        );
    }

    /// What breaks a tree for one case.
    type Breaks = Box<dyn Fn(&mut Vec<CallRow>)>;

    #[test]
    fn a_tree_that_breaks_a_rule_is_refused_in_words() {
        let cases: Vec<(&str, Breaks)> = vec![
            ("has no row", Box::new(|rows| rows.clear())),
            (
                "marks no row",
                Box::new(|rows| rows[0].rows[0].here = false),
            ),
            ("marks 2 rows", Box::new(|rows| rows[0].here = true)),
            ("blank key", Box::new(|rows| rows[0].key = " ".into())),
            (
                "are keyed \"a\"",
                Box::new(|rows| rows[0].rows[1].key = "a".into()),
            ),
            (
                "a chip and a line",
                Box::new(|rows| rows[0].line = Some("x".into())),
            ),
            (
                "neither a chip nor a line",
                Box::new(|rows| rows[0].chip = None),
            ),
            (
                "has a blank line",
                Box::new(|rows| rows[0].rows[1].line = Some(" ".into())),
            ),
            (
                "is a line, yet",
                Box::new(|rows| rows[0].rows[1].unsent = Some(Unsent { count: None })),
            ),
            (
                "is a line, yet",
                Box::new(|rows| {
                    rows[0].rows[1].below = Some(CallState {
                        word: "1 failed under it".into(),
                        tone: Tone::Err,
                    });
                }),
            ),
            (
                "no word",
                Box::new(|rows| rows[0].rows[0].state.as_mut().unwrap().word = String::new()),
            ),
            (
                "`below` state with no word",
                Box::new(|rows| rows[0].below.as_mut().unwrap().word = " ".into()),
            ),
            (
                "3 quiet values",
                Box::new(|rows| {
                    rows[0].rows[0].quiet.push(ViewValue::Number { number: 1 });
                }),
            ),
            (
                "not RFC 3339",
                Box::new(|rows| {
                    rows[0].rows[0].quiet[0] = ViewValue::Instant { at: "noon".into() };
                }),
            ),
            (
                "counting since \"noon\", not RFC 3339",
                Box::new(|rows| {
                    rows[0].rows[0].quiet[1] = ViewValue::Length {
                        ms: 842,
                        since: Some("noon".into()),
                    };
                }),
            ),
            (
                "does not draw on a tree's row",
                Box::new(|rows| {
                    rows[0].rows[0].quiet[0] = ViewValue::State {
                        word: "x".into(),
                        tone: Tone::Ok,
                        below: None,
                    };
                }),
            ),
            (
                "blank quiet value",
                Box::new(|rows| {
                    rows[0].quiet = vec![ViewValue::Text { text: " ".into() }];
                }),
            ),
            (
                "leave `unsent` out where `rows`",
                Box::new(|rows| rows[0].unsent = Some(Unsent { count: Some(2) })),
            ),
            (
                "0 children unsent",
                Box::new(|rows| rows[0].rows[0].rows[0].unsent = Some(Unsent { count: Some(0) })),
            ),
            (
                "has no context",
                Box::new(|rows| rows[0].chip.as_mut().unwrap().context = String::new()),
            ),
            (
                "past the 2000",
                Box::new(|rows| {
                    rows[0].rows[0].rows[0].unsent = None;
                    rows[0].rows[0].rows[0].rows = (0..ROWS_MOST)
                        .map(|n| CallRow::of(format!("m{n}"), chip("create api")))
                        .collect();
                }),
            ),
        ];
        for (words, break_it) in cases {
            let mut rows = tree();
            break_it(&mut rows);
            let error = check_rows("the tree", &rows, &[], true).expect_err(words);
            assert!(error.contains(words), "{words:?} not in {error:?}");
        }
    }

    #[test]
    fn a_chip_sets_only_keys_its_page_names() {
        let mut rows = tree();
        rows[0].chip.as_mut().unwrap().state = [("pick".to_owned(), vec!["1".to_owned()])]
            .into_iter()
            .collect();
        assert!(check_rows("the tree", &rows, &[], true).is_err());
        assert_eq!(
            check_rows("the tree", &rows, &["pick".to_owned()], true),
            Ok(())
        );
    }
}
