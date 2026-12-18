//! The table block's parts (spec #2719, #2732): its columns and rows, the
//! typed value a cell holds and the typed size a column takes.
//!
//! **Frozen once landed**, as the rest of the block vocabulary is
//! ([`view`](crate::view)): a new value, size, column kind or field is a
//! §10.8 entry, additive only.
//!
//! Values are typed and never formatted by the adapter (spec #2719,
//! *Blocks*): an instant is an instant, a duration a count of seconds, a size
//! a count of bytes, and the shell says each in its own words, the same as on
//! its own pages. Sizes are typed numbers, which the shell clamps and applies
//! in its own way, so no string of an adapter's reaches a style.

use crate::Tone;

/// A value the shell says in its own words: one cell of a
/// [`Block::Table`](crate::view::Block::Table), and what a fact may come to
/// carry beside its string (spec #2719: a typed fact value is an added
/// optional field).
///
/// Every string in it is source text, interpolated.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum ViewValue {
    /// A state, drawn by its tone as a mark; `word` is what the mark says to
    /// a reader who cannot see it, and its title. From 1.19.0 (#3041),
    /// `below` says the loudest state under the item, apart from its own
    /// (held by battery clause 48: worded, a `Tone`, dropped before 1.19.0).
    State {
        word: String,
        tone: Tone,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        below: Option<crate::call_tree::CallState>,
    },
    /// Words.
    Text { text: String },
    /// Words in the monospaced face: an id, a path, a container number.
    Mono { text: String },
    /// A key in the monospaced face, with a quieter second line under it
    /// (`None` draws the key alone, at the same row height).
    Key { key: String, second: Option<String> },
    /// A whole number: a count. Its column aligns right.
    Number { number: i64 },
    /// An instant, in RFC 3339 (`2026-12-01T11:59:40Z`), said as the shell
    /// says a time on Builds.
    Instant { at: String },
    /// A length of time in whole seconds, said as a run's length is on
    /// Builds. `since` is the instant it still counts from, while what it
    /// measures runs: the shell then says the time from `since` to now and
    /// counts it on between reads, and `seconds` is what it was at the read.
    /// `None` for a length that is over.
    Duration {
        seconds: u64,
        #[serde(default)]
        since: Option<String>,
    },
    /// A size in bytes, said as an artifact's size is on Builds.
    Size { bytes: u64 },
    /// Where something stands in a run of steps: the steps before `step`
    /// (from 1) have passed, `step` is the one it is at, drawn in `tone`, and
    /// the rest are to come. Up to ten steps draw a mark each; past ten, a
    /// bar that fills, with *step n of m* beside it. A finished run is `step`
    /// equal to `of` with the `ok` tone.
    Steps { step: u32, of: u32, tone: Tone },
    /// A chip in two parts that opens an address on the same page and
    /// source (spec #2939, #2941, `knobas:adapter@1.16.0` and later): what a
    /// step called, say. A component built against an earlier minor has it
    /// dropped by the host.
    Chip(Chip),
    /// A stretch of time from `from` to `to`, both RFC 3339 instants (spec
    /// #2939, #2941, `knobas:adapter@1.16.0` and later): a step's run, say.
    /// `to` is `None` while it runs. `pieces`, where given, are the parts it
    /// ran in, a loop's passes, each inside it and in order. A table's span
    /// column draws every row on one scale, from the earliest `from` to the
    /// latest `to` among its rows, a running span reaching to now: the
    /// adapter hands no scale. A component built against an earlier minor
    /// has it dropped by the host.
    Span {
        from: String,
        #[serde(default)]
        to: Option<String>,
        /// Left out when empty.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<SpanPiece>>", optional)]
        pieces: Vec<SpanPiece>,
    },
    /// Name and value pairs, such as a process's business keys (#2974,
    /// `knobas:adapter@1.17.0` and later): each its name quiet and its value
    /// strong, side by side, an empty value said *empty*. A table with such
    /// a column is two lines high. At most [`PAIRS_MOST`], each name not
    /// blank and apart from the cell's others (battery clause 48).
    Pairs { pairs: Vec<Pair> },
    /// A length of time to the millisecond (#2972, `knobas:adapter@1.17.0`
    /// and later): a step's, said as *Step by step* says one, `8 ms` under a
    /// second, `1.26 s` under a minute, then `1 min 12 s`. `since` is the
    /// instant, RFC 3339, it still counts from while what it measures runs:
    /// the shell then says the time from `since` to now and counts it on in
    /// whole seconds, as a [`ViewValue::Duration`]'s, and `ms` is what it was
    /// at the read (battery clause 48). A component built against an earlier
    /// minor has it dropped by the host.
    Length {
        ms: u64,
        /// Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        since: Option<String>,
    },
    /// Several chips in one cell (#2972, `knobas:adapter@1.17.0` and later):
    /// what a step called, a channel and a process. One to [`CHIPS_MOST`],
    /// each holding its shape as a [`ViewValue::Chip`] does (battery clause
    /// 48). The shell draws the first three and says how many more, every
    /// chip named in the cell's title. A component built against an earlier
    /// minor has it dropped by the host.
    Chips { chips: Vec<Chip> },
}

/// One pair of a [`ViewValue::Pairs`] cell (#2974), and of a page head's
/// `keys` (#2972): a name, such as a business key's (`orderNo`), and the
/// value it holds, `""` for none.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Pair {
    pub name: String,
    pub value: String,
}

/// The most pairs one [`ViewValue::Pairs`] cell holds (#2974): a row is two
/// lines high, and a cell past what it can show says nothing more.
pub const PAIRS_MOST: usize = 16;

/// The column kinds the reader's words may be matched against (#2974): those
/// whose cells hold words. A state is narrowed by the pills. The shell reads
/// each kind's parts in `cellParts` (`app/src/lib/tf/blocks/narrow.ts`): a
/// kind added here answers its parts there too, or it matches nothing.
pub const SEARCHED_KINDS: [ColumnKind; 5] = [
    ColumnKind::Text,
    ColumnKind::Mono,
    ColumnKind::Key,
    ColumnKind::Chip,
    ColumnKind::Pairs,
];

/// Whether `pairs`, a [`ViewValue::Pairs`] cell at `on`, keeps its shape
/// (#2974, battery clause 48): at most [`PAIRS_MOST`] pairs, each name not
/// blank and apart from the others.
///
/// # Errors
///
/// The first rule it breaks, in words.
pub fn check_pairs(on: &str, pairs: &[Pair]) -> Result<(), String> {
    if pairs.len() > PAIRS_MOST {
        return Err(format!(
            "the pairs of {on} are {}, past the {PAIRS_MOST} a cell holds",
            pairs.len()
        ));
    }
    for (at, pair) in pairs.iter().enumerate() {
        if pair.name.trim().is_empty() {
            return Err(format!("pair {at} of {on} has a blank name"));
        }
        if pairs[..at].iter().any(|before| before.name == pair.name) {
            return Err(format!(
                "pair {at} of {on} is named {:?}, as a pair before it is",
                pair.name
            ));
        }
    }
    Ok(())
}

/// The most chips one [`ViewValue::Chips`] cell holds (#2972).
pub const CHIPS_MOST: usize = 8;

/// Whether `chips`, a [`ViewValue::Chips`] cell at `on`, keeps its shape
/// (#2972, battery clause 48): one to [`CHIPS_MOST`], each as
/// [`Chip::check`] holds it.
///
/// # Errors
///
/// The first rule it breaks, in words.
pub fn check_chips(on: &str, chips: &[Chip], keys: &[String]) -> Result<(), String> {
    if chips.is_empty() {
        return Err(format!(
            "the chips of {on} are none: leave the cell empty instead"
        ));
    }
    if chips.len() > CHIPS_MOST {
        return Err(format!(
            "the chips of {on} are {}, past the {CHIPS_MOST} a cell holds",
            chips.len()
        ));
    }
    for chip in chips {
        chip.check(on, keys)?;
    }
    Ok(())
}

/// Whether `at` is an instant in RFC 3339 (#2972): a length's `since`, a
/// column's `since`.
///
/// # Errors
///
/// `what`, in words, where it is not.
pub fn check_instant(what: &str, at: &str) -> Result<(), String> {
    chrono::DateTime::parse_from_rfc3339(at)
        .map(|_| ())
        .map_err(|error| format!("{what} at {at:?}, not RFC 3339: {error}"))
}

/// A chip in two parts (spec #2939, #2941, `knobas:adapter@1.16.0` and
/// later): `context`, drawn first and quiet (a scenario), and `name`, drawn
/// second (a process), with `count`, where given, said `×10`. A press opens
/// `path` with `state` on the same page and source, as a problem block's
/// link does; `None` is a chip that opens nothing. Every key the state names
/// is one the page names (battery clause 48 for a table's).
///
/// **`gone`**: the source no longer has what it names. The chip keeps
/// `name`, says *no longer on the server* in place of `context`, and leads
/// nowhere: it names no path and no state.
///
/// A table's [`ViewValue::Chip`], and the shape other blocks name a call by.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Chip {
    /// Absent on the wire reads as empty, as a gone chip may leave it.
    #[serde(default)]
    pub context: String,
    pub name: String,
    #[serde(default)]
    pub count: Option<u32>,
    #[serde(default)]
    pub path: Option<String>,
    /// Absent on the wire reads as empty; left out when empty.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[ts(type = "Record<string, string[]>", optional)]
    pub state: crate::page::ViewState,
    /// Absent on the wire reads as `false`; left out when `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub gone: bool,
}

impl Chip {
    /// Whether it keeps its shape on a page that names `keys` (battery clause
    /// 48): a name, a context unless it is gone, only `keys` set, and a gone
    /// one leading nowhere. `on` names where it stands, for the error.
    ///
    /// # Errors
    ///
    /// The first rule it breaks, in words.
    pub fn check(&self, on: &str, keys: &[String]) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err(format!("a chip of {on} has no name"));
        }
        let name = &self.name;
        if self.gone {
            if self.path.is_some() || !self.state.is_empty() {
                return Err(format!(
                    "chip {name:?} of {on} is gone, yet opens {:?}: a gone chip leads nowhere",
                    self.path.as_deref().unwrap_or("")
                ));
            }
            return Ok(());
        }
        if self.context.trim().is_empty() {
            return Err(format!(
                "chip {name:?} of {on} has no context: only a gone chip leaves it out"
            ));
        }
        if let Some(key) = self.state.keys().find(|key| !keys.contains(key)) {
            return Err(format!(
                "chip {name:?} of {on} sets key {key:?}, which its page does not name in \
                 `state_keys` ({keys:?})"
            ));
        }
        Ok(())
    }
}

/// One part of a [`ViewValue::Span`] (spec #2939, #2941): a loop's pass,
/// from `from` to `to`, both RFC 3339 instants.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct SpanPiece {
    pub from: String,
    pub to: String,
}

/// Whether span `from`..`to` with `pieces` keeps its shape (battery clause
/// 48): instants in RFC 3339, `to` not before `from`, and each piece inside
/// the span (a running one reaches on from `from`), ending not before it
/// starts, and starting not before the piece before it ends. `on` names
/// where it stands, for the error.
///
/// # Errors
///
/// The first rule it breaks, in words.
pub fn check_span(
    on: &str,
    from: &str,
    to: Option<&str>,
    pieces: &[SpanPiece],
) -> Result<(), String> {
    type At = chrono::DateTime<chrono::FixedOffset>;
    let at = |what: &str, at: &str| -> Result<At, String> {
        chrono::DateTime::parse_from_rfc3339(at)
            .map_err(|error| format!("{what} at {at:?}, not RFC 3339: {error}"))
    };
    let start = at(&format!("span of {on} starts"), from)?;
    let end = to
        .map(|to| at(&format!("span of {on} ends"), to))
        .transpose()?;
    if let (Some(end), Some(to)) = (end, to)
        && end < start
    {
        return Err(format!(
            "span of {on} ends at {to:?}, before it starts at {from:?}"
        ));
    }
    let mut before: Option<At> = None;
    for (n, piece) in pieces.iter().enumerate() {
        let what = format!("piece {n} of the span of {on}");
        let (piece_from, piece_to) = (
            at(&format!("{what} starts"), &piece.from)?,
            at(&format!("{what} ends"), &piece.to)?,
        );
        if piece_to < piece_from {
            return Err(format!(
                "{what} ends before it starts ({:?} to {:?})",
                piece.from, piece.to
            ));
        }
        if piece_from < start || end.is_some_and(|end| piece_to > end) {
            return Err(format!(
                "{what} is not inside it ({:?} to {:?}, the span {from:?} to {:?})",
                piece.from,
                piece.to,
                to.unwrap_or("now")
            ));
        }
        if before.is_some_and(|before| piece_from < before) {
            return Err(format!("{what} starts before piece {} ends", n - 1));
        }
        before = Some(piece_to);
    }
    Ok(())
}

/// The kind of a [`TableColumn`]: what its cells hold, which sets how the
/// column aligns (numbers, instants, durations and sizes right) and how its
/// header reads. A cell holding another kind of value is drawn as its own
/// value says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum ColumnKind {
    State,
    Text,
    Mono,
    Key,
    Number,
    Instant,
    Duration,
    Size,
    Steps,
    /// [`ViewValue::Chip`]s (1.16.0, #2941).
    Chip,
    /// [`ViewValue::Span`]s, drawn on one scale (1.16.0, #2941).
    Span,
    /// [`ViewValue::Pairs`] (1.17.0, #2974).
    Pairs,
    /// [`ViewValue::Length`]s (1.17.0, #2972).
    Length,
}

/// A length the adapter gives as numbers, never as a style (spec #2719,
/// *Blocks*): a table column's width, and the track of a block that
/// arranges others. The shell clamps each number to its bounds and applies
/// it in its one way of setting a length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum Size {
    /// A fixed length in CSS pixels (at 100 % zoom).
    Pixels { px: u32 },
    /// A share of the room the fixed lengths leave, weighed against the
    /// other fractions: two columns of `1` and `3` take a quarter and three
    /// quarters of it.
    Fraction { fr: u32 },
    /// At least `least` pixels, and at most `most` pixels where given, or
    /// one fraction of the room left where not.
    Between { least: u32, most: Option<u32> },
    /// A wrap width: at least `px` pixels and one fraction of the room left.
    /// A table column takes it as its least. What it means for a block that
    /// arranges others is that block's to say (#2731).
    Wrap { px: u32 },
}

/// One column of a [`Block::Table`](crate::view::Block::Table).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct TableColumn {
    /// The header. Empty draws none, as a state column's; a table none of
    /// whose columns has a label, and which picks no rows, draws no header
    /// row (#2972).
    pub label: String,
    pub kind: ColumnKind,
    /// The column's width; `None` is one fraction of the room the fixed
    /// widths leave.
    #[serde(default)]
    pub width: Option<Size>,
    /// How finely an `instant` column says its times (#2976,
    /// `knobas:adapter@1.17.0` and later): [`GRAIN_SECOND`] says each to the
    /// second, `11:30:12`, as a server's log needs where five events share
    /// a minute. Only on an `instant` column, and only that word (battery
    /// clause 48). `None`, the default, says the minute, as Builds does. A
    /// table says a clock time to the millisecond only in a column said from
    /// a start (`since`, #2972). Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub grain: Option<String>,
    /// The reader's words are matched against this column's cells (#2974,
    /// `knobas:adapter@1.17.0` and later): as they type in the filters'
    /// search, knobas narrows the rows it holds, with no read, best match
    /// first. Only on a column of [`SEARCHED_KINDS`], in the table that names
    /// no `id`, in a view whose filters block has a search (battery clause
    /// 48). Left out when `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub searched: bool,
    /// The start an `instant` column says its times from (#2972,
    /// `knobas:adapter@1.17.0` and later), RFC 3339, such as a run's first
    /// entry: its cells are said as *Step by step* says a step's *Began*,
    /// `+40 ms`, each with its clock time to the millisecond in its title.
    /// Only on an `instant` column and never beside `grain` (battery clause
    /// 48). `None`, the default, says each on the clock. Left out when
    /// `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub since: Option<String>,
    /// Where the column's header and cells stand (#3014,
    /// `knobas:adapter@1.21.0` and later): [`ALIGN_END`] sets them at its
    /// right edge, as a log says each entry's step at the row's end. A text
    /// too long is still cut at its end. Only on a `text` or a `mono`
    /// column, and only that word (battery clause 48); a column of figures
    /// stands at the right by itself. `None`, the default, sets them at the
    /// left. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub align: Option<String>,
}

/// The one [`TableColumn::align`] there is (#3014): a `text` or a `mono`
/// column whose header and cells stand at its right edge.
pub const ALIGN_END: &str = "end";

/// Whether `column`'s `align` is one there is, on a column that holds text
/// (#3014, battery clause 48).
///
/// # Errors
///
/// An align other than [`ALIGN_END`], or one on a column of another kind,
/// in words.
pub fn check_align(column: &TableColumn) -> Result<(), String> {
    let Some(align) = &column.align else {
        return Ok(());
    };
    if !matches!(column.kind, ColumnKind::Text | ColumnKind::Mono) {
        return Err(format!(
            "column {:?} has an `align` and is no `text` or `mono` column: only text is set at the \
             right, and a column of figures stands there by itself",
            column.label
        ));
    }
    if align != ALIGN_END {
        return Err(format!(
            "column {:?} has align {align:?}: the one align there is is \"{ALIGN_END}\", or leave it \
             out to stand at the left",
            column.label
        ));
    }
    Ok(())
}

/// The one [`TableColumn::grain`] there is (#2976): an `instant` column
/// that says its times to the second.
pub const GRAIN_SECOND: &str = "second";

/// Whether `column`'s `grain` is one there is, on a column that says
/// instants (#2976, battery clause 48).
///
/// # Errors
///
/// A grain other than [`GRAIN_SECOND`], or one on a column of another kind,
/// in words.
pub fn check_grain(column: &TableColumn) -> Result<(), String> {
    let Some(grain) = &column.grain else {
        return Ok(());
    };
    if column.kind != ColumnKind::Instant {
        return Err(format!(
            "column {:?} has a grain and is no `instant` column: only an instant is said to the second",
            column.label
        ));
    }
    if grain != GRAIN_SECOND {
        return Err(format!(
            "column {:?} has grain {grain:?}: the one grain there is is \"{GRAIN_SECOND}\", or leave it \
             out to say the minute",
            column.label
        ));
    }
    Ok(())
}

/// Whether `column`'s `since` (#2972, battery clause 48) is an instant in
/// RFC 3339 on an `instant` column with no `grain`.
///
/// # Errors
///
/// The first rule it breaks, in words.
pub fn check_since(column: &TableColumn) -> Result<(), String> {
    let Some(since) = &column.since else {
        return Ok(());
    };
    if column.kind != ColumnKind::Instant {
        return Err(format!(
            "column {:?} has a `since` and is no `instant` column: only an instant is said from a start",
            column.label
        ));
    }
    if column.grain.is_some() {
        return Err(format!(
            "column {:?} has both a `since` and a `grain`: an instant said from a start is said to the \
             millisecond",
            column.label
        ));
    }
    check_instant(
        &format!("column {:?} is said from a start", column.label),
        since,
    )
}

/// That a [`Block::Table`](crate::view::Block::Table) reads its rows past
/// what the mirror keeps from the source (spec #2719, #2747): as the reader
/// scrolls to its end, or its end is in view, knobas asks
/// [`Source::page_older`](crate::Source::page_older) for the items before
/// its last row and draws them under it, until the source says there are
/// no more. The adapter's words for the two things the shell says of it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct TableOlder {
    /// The press that reads the next rows where the end is not reached by
    /// scrolling (`"Older transfers"`).
    pub more: String,
    /// The line said once the source has no older row (`"The start of the
    /// yard's history."`).
    pub start: String,
}

/// One row of a [`Block::Table`](crate::view::Block::Table). Every row is
/// one height, whatever its cells hold.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct TableRow {
    /// The row's identity, unique in the table and the same on the next
    /// read while it is the same row (an item's key): what the shell keeps a
    /// drawn row by.
    pub key: String,
    /// One value a column, in the columns' order; `None` draws an empty
    /// cell, and so does a column past the row's last value.
    pub cells: Vec<Option<ViewValue>>,
    /// The path of the address the row opens, on the same page and source
    /// (#2733): a press or `Enter` opens it, and from there `J` and `K` step
    /// through the rows of the table that have one, in its order. `None` is
    /// a plain row. Absent on the wire reads as `None`.
    #[serde(default)]
    pub path: Option<String>,
    /// The item the row is (#2748), as an entity id: what the row's actions
    /// target unless one names another (a [`ViewAction::entity`]), and what
    /// the shell finds the row's echo by. `None` is a row that is no item;
    /// its actions target the item they name, or else the page address the
    /// row stands on (#2749). Left out when unset.
    ///
    /// [`ViewAction::entity`]: crate::view::ViewAction::entity
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub entity: Option<String>,
    /// The row's actions (#2748): source actions drawn at the row's end, in
    /// the room of one row, each queued through the write queue as a
    /// toolbar's is. One the row cannot take now is drawn disabled with its
    /// `disabled` reason; one that can never apply to it is left out. Left
    /// out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<crate::view::ViewAction>>", optional)]
    pub actions: Vec<crate::view::ViewAction>,
    /// The row's links (spec #2838, story 57, #2869, interface 1.13.0):
    /// words that open an address on the same page and source, as a
    /// problem block's links do, drawn at the row's end before its actions.
    /// A press is the link's, never the row's: one whose `path` is the
    /// row's opens it as the row does, with its view state, so `J` and `K`
    /// step on from there (a transfer's *Messages* tab, one press from the
    /// yard). A link is no write. Worded, and naming only keys its page
    /// names (battery clause 37). On an item's detail, which has no view
    /// state, none is drawn. Left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<crate::view::PageLink>>", optional)]
    pub links: Vec<crate::view::PageLink>,
    /// The view state the row opens with (#2972, `knobas:adapter@1.17.0` and
    /// later), in place of the address's own, as a link's: a step's row opens
    /// its item's *Trace* at that step. Only beside a `path`, and naming only
    /// keys its page names (battery clause 37). A row whose address is the
    /// one its table stands on opens as a tab does, and starts no walk. A
    /// component built against an earlier minor has it dropped by the host.
    /// Left out when empty.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[ts(type = "Record<string, string[]>", optional)]
    pub state: crate::page::ViewState,
    /// The row's tone (#2972, `knobas:adapter@1.17.0` and later), drawn as
    /// *Step by step* draws a step's: `err` and `warn` mark its start, its
    /// first words and its span, `info` its span, `muted` quiets its words,
    /// and `ok` draws nothing. Where it marks the row, knobas says *Error:*
    /// or *Warning:* to a screen reader before its first words, so a table
    /// needs no `state` cell for it; hand one where you have a word of your
    /// own. A component built against an earlier minor has it dropped by the
    /// host. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tone: Option<Tone>,
}
