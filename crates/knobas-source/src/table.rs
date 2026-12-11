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
    /// a reader who cannot see it, and its title.
    State { word: String, tone: Tone },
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
    /// The header. Empty draws none, as a state column's.
    pub label: String,
    pub kind: ColumnKind,
    /// The column's width; `None` is one fraction of the room the fixed
    /// widths leave.
    #[serde(default)]
    pub width: Option<Size>,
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
}
