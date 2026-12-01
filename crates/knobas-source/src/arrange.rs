//! Blocks that arrange others (spec #2719, #2731): what an adapter page lays
//! out without drawing. A [`Block::Columns`](crate::view::Block::Columns)
//! puts blocks side by side on typed tracks, a
//! [`Block::Stack`](crate::view::Block::Stack) puts blocks under each other,
//! and a [`Block::SidePanel`](crate::view::Block::SidePanel) keeps one block in
//! view beside a main one while the main one scrolls. Each holds whole blocks
//! of the one vocabulary, so a column, the panel and the main block each hold
//! one block, and a stack is how several stand in one place.
//!
//! The adapter gives only typed sizes ([`Size`]); the shell turns them into
//! lengths in its one sanctioned way, clamped to its bounds, and below the
//! width it chooses it stacks every arrangement in reading order: columns
//! left to right, the panel before the main block.
//!
//! **Frozen once landed**, as the rest of the vocabulary: every field is a
//! §10.8 entry, additive only.

use crate::table::Size;
use crate::view::Block;

/// One column of a [`Block::Columns`](crate::view::Block::Columns): its track
/// and the block it holds (a [`Block::Stack`](crate::view::Block::Stack) for
/// several).
///
/// `width` is the column's track: pixels, a fraction of the room the fixed
/// tracks leave, a least and a most, or a wrap width, which is a least the
/// column keeps and a share of the rest, as a table's column takes it. `None`
/// (left out on the wire) is one fraction.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Column {
    #[serde(default)]
    pub width: Option<Size>,
    #[ts(as = "Block")]
    pub block: Box<Block>,
}
