//! The Docs frame's vocabulary: what a docs source declares so the shell can
//! draw its pages without knowing which source it is (ADR-0022, issue #859).
//!
//! ADR-0022 gives the shell the frame of the Docs view and has an adapter fill
//! it. The frame is drawn over spaces, a page tree, a page body as a block
//! list, comments, versions and labels. Three of those are already declared
//! paths on the `page` kind ([`KindPaths`](crate::KindPaths)): the space is the
//! project (`project_key`, `project_name`, ADR-0010), and the tree is the
//! declared parent (`parent`, ADR-0018). The rest -- the body, the comments,
//! the version and the labels -- live in the source's own markup, which only
//! the adapter can read (ADR-0007), so the adapter answers them as a
//! [`DocContent`] projected from the record it mirrored.
//!
//! **A projection, not a request.** [`DocProjection`] takes the mirrored
//! payload and nothing else: no network, no credential. The reader opens a page
//! from the mirror, offline, and a smarter projection re-reads every page the
//! mirror holds without a re-sync.
//!
//! **Frozen once landed.** Adding a block, an inline or a field is a §10.8
//! entry, as adding a [`view::Block`](crate::view::Block) is (ADR-0020).
//!
//! Every string is **source text**: the shell interpolates it and never renders
//! it as markup.

use serde::{Deserialize, Serialize};

pub mod html;
pub mod markdown;
mod search_text;

pub use search_text::search_text;

/// The entity kind the Docs frame draws: knobas' own word for a page since
/// migration `0001`. A docs source emits its pages as this kind.
pub const PAGE_KIND: &str = "page";

/// An adapter's projection of one mirrored record into what the reader draws:
/// `None` for a kind it does not draw as a page, or a payload of a shape it
/// does not know.
///
/// A plain function over the payload, so the app calls it without building a
/// source (no secret, no network).
pub type DocProjection = fn(kind: &str, payload: &serde_json::Value) -> Option<DocContent>;

/// Why a declared editor path is refused (#2654).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditorNameError {
    #[error(
        "kind {0:?} declares an `editor_name`, which only the `page` kind may: the Docs search \
         reads it off a page and off nothing else"
    )]
    NotAPage(String),
    #[error(
        "the `page` kind declares an `editor_name` at the empty path, which is the record itself"
    )]
    EmptyPath,
}

/// Hold the declared `editor_name` paths ([`KindPaths::editor_name`](crate::KindPaths::editor_name))
/// to their rules (#2654, contract battery clause 24): declared on
/// [`PAGE_KIND`] alone, and no candidate the empty path, which is the record
/// and never a name. Where each lands on the adapter's own pages is clause
/// 6's, with every other declared path.
///
/// # Errors
///
/// The first declaration that breaks one.
pub fn check_editor_name(descriptor: &crate::SourceDescriptor) -> Result<(), EditorNameError> {
    for paths in &descriptor.payload_paths {
        if paths.editor_name.is_empty() {
            continue;
        }
        if paths.kind != PAGE_KIND {
            return Err(EditorNameError::NotAPage(paths.kind.clone()));
        }
        if paths.editor_name.iter().any(|p| p.segments().is_empty()) {
            return Err(EditorNameError::EmptyPath);
        }
    }
    Ok(())
}

/// What a page's own record says beyond the normalized fields: its body, its
/// comments, its version and its labels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocContent {
    /// The version number the source gives this revision, or `None` where the
    /// record names none.
    pub version: Option<u64>,
    /// The display name of who made this revision, where the record carries
    /// one; the account name is the normalized `author`.
    pub editor_name: Option<String>,
    /// The page's labels, in the source's order.
    pub labels: Vec<String>,
    /// The page body.
    pub blocks: Vec<DocBlock>,
    /// The page's comments, oldest first.
    pub comments: Vec<DocComment>,
    /// What the source marks as the page's excerpt, the part another page's
    /// excerpt include draws (spec #2432, *Include resolution in knobas*), or
    /// `None` where the page marks none. Its blocks are also in
    /// [`DocContent::blocks`] where the source draws them on the page itself.
    #[serde(default)]
    pub excerpt: Option<Vec<DocBlock>>,
    /// The page's sections in the order of its top-level headings, numbered
    /// from 1 as the reader numbers them, each with whether knobas edits it
    /// (#862, R-10.13).
    #[serde(default)]
    pub sections: Vec<DocSection>,
    /// The versions the record names, newest first: at least the one it is
    /// (read for *Created by* in R-10.10's meta line). Comparing them is out
    /// of scope.
    #[serde(default)]
    pub history: Vec<DocVersion>,
}

/// One section of a page body: a top-level heading and what follows it up to
/// the next one (#862).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct DocSection {
    /// 1 for the first top-level heading.
    pub number: u32,
    /// The section's body as the plain text the editor opens with (`- ` for
    /// a list item, a blank line between paragraphs, and a panel as a quote
    /// whose first line is its kind in bold, `> **Info** <title>`, #975),
    /// `None` when it is refused.
    pub text: Option<String>,
    /// Why knobas does not edit it, `None` when it does.
    pub refusal: Option<SectionRefusal>,
}

/// Why a section is edited in the source and not in knobas (R-10.13): a text
/// box round-trips plain text, and what it cannot hold would be lost.
///
/// - `table`: A table.
/// - `code`: A code block.
/// - `macro`: A macro, a layout, a mention, a page or ticket link: markup of
///   the source's own that text cannot carry. An info, note, warning or tip
///   panel is edited (#975) unless it carries more than a title.
/// - `formatting`: Bold, italics, links, a nested or a numbered list, which the
///   text box would flatten.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum SectionRefusal {
    Table,
    Code,
    Macro,
    Formatting,
}

/// One version of a page, as the record names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct DocVersion {
    pub number: Option<u64>,
    /// The account that made it.
    pub by: Option<String>,
    pub by_name: Option<String>,
    /// When, RFC 3339, as the source wrote it.
    pub at: Option<String>,
    /// The version's message, where the editor left one.
    pub message: Option<String>,
}

/// A section edit, made: the whole new body in the source's markup and the
/// version it was made against (`WriteOp::UpdatePage`'s fields).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionEdit {
    pub body: String,
    pub base_version: i64,
}

/// Why a section edit was not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditRefused {
    /// The section is one knobas does not edit.
    Section(SectionRefusal),
    /// The record has no such section, no body or no version.
    Missing,
}

/// A docs source's writes in its own markup (#862, ADR-0022's `create_page`
/// and `update_page` by section): plain functions, as [`DocProjection`] is.
#[derive(Debug, Clone, Copy)]
pub struct DocWrites {
    /// Replace section `number`'s body of the mirrored record with `text`
    /// (the editor's plain text, in [`DocSection::text`]'s spelling, panels
    /// included), keeping everything else byte for byte.
    pub edit_section: fn(
        kind: &str,
        payload: &serde_json::Value,
        number: u32,
        text: &str,
    ) -> Result<SectionEdit, EditRefused>,
    /// A new page's body from plain text: `## ` starts a section, `- ` a list
    /// item, a blank line a paragraph.
    pub body_from_text: fn(text: &str) -> String,
}

/// One comment on a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct DocComment {
    /// The source's id for the comment, where it names one: Confluence's
    /// content id, the id its comment write answered (#2074). Docs drops a
    /// queued comment by it once the read holds it, whatever the words say by
    /// then. `None` from a source whose comments carry no id.
    #[serde(default)]
    pub id: Option<String>,
    /// The author's account name, the spelling `@me` matches. `None` where the
    /// record names nobody.
    pub author: Option<String>,
    /// The author's display name, where the record carries one.
    pub author_name: Option<String>,
    /// When it was written, RFC 3339, as the source wrote it.
    pub at: Option<String>,
    pub blocks: Vec<DocBlock>,
}

/// One block of a page body. The fixed set R-10.11 names, and nothing else.
///
/// Internally tagged (`{"type": "heading", ...}`) so the TypeScript mirror is
/// a discriminated union on `type`.
///
/// - `heading`: A section heading. `level` is 1 to 6 as the source wrote it;
///   the reader draws every level as a section head.
/// - `list`: A list. A nested list's items are drawn as a list inside their
///   item. An item may carry a checked state: a task list is a list whose
///   items say whether they are done ([`ListItem`]).
/// - `code`: A code block, verbatim, with the language the source named.
/// - `table`: A table, row by row; a header cell says so, and a cell holds
///   blocks and may span columns and rows.
/// - `panel`: An info, note, warning or tip panel, with the blocks inside it.
/// - `collapsible`: A titled part the reader draws closed, with the blocks
///   inside it, opened when the reader arrives on a search hit inside it
///   (spec #2432). Confluence's `expand` is one; its words are the page's.
/// - `include`: Another page of the source drawn in place (spec #2432): the
///   page by `title` and `space` as a page link names one, and whether only
///   its `excerpt` is wanted. The adapter leaves the rest empty; knobas fills
///   it when the reader is read, from the mirror as it is now: `entity_id`
///   the mirrored page, `blocks` what it includes, or `unfilled` why it
///   could not ([`Unfilled`]).
/// - `placeholder`: Something the source has that the reader does not draw: the
///   source's own name for it (a Confluence macro's `ac:name`). Never dropped,
///   so a page with a part knobas cannot draw says so (story 134).
/// - `embed`: Something the page runs rather than says (spec #2432, #2440):
///   `name` is the source's word for it (Confluence's `html` macro), and
///   `content` what runs. The shell draws it in an isolated frame, never in
///   its own document.
///
/// Source text, never markup, but for an embed's `html`, which is markup to
/// run and never to draw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum DocBlock {
    Heading {
        level: u8,
        text: Vec<Inline>,
    },
    Paragraph {
        text: Vec<Inline>,
    },
    List {
        ordered: bool,
        items: Vec<ListItem>,
    },
    Code {
        code: String,
        language: Option<String>,
    },
    Table {
        rows: Vec<Vec<TableCell>>,
    },
    Panel {
        kind: PanelKind,
        title: Option<String>,
        blocks: Vec<DocBlock>,
    },
    Collapsible {
        title: String,
        blocks: Vec<DocBlock>,
    },
    Include {
        title: String,
        space: Option<String>,
        excerpt: bool,
        #[serde(default)]
        entity_id: Option<String>,
        #[serde(default)]
        blocks: Vec<DocBlock>,
        #[serde(default)]
        unfilled: Option<Unfilled>,
    },
    Placeholder {
        name: String,
    },
    Embed {
        name: String,
        content: EmbedContent,
    },
}

/// What a [`DocBlock::Embed`] runs.
///
/// - `html`: A document as its author wrote it, byte for byte, scripts
///   included: the shell serves it from its own origin under a policy of its
///   own, in a sandboxed frame (#2440). Source markup, never drawn in the
///   app's document.
/// - `url`: A page the author framed (#2441): an absolute `http` or `https`
///   URL, the shell's frame `src`, in the same sandbox. Built only through
///   [`EmbedContent::url`], which refuses any other scheme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "entity.ts", rename = "DocEmbedContent")]
pub enum EmbedContent {
    Html { html: String },
    Url { url: String },
}

impl EmbedContent {
    /// A URL embed of `raw`, trimmed, when it is an absolute `http(s)` URL
    /// with a host; `None` for anything else (`javascript:`, `file:`, a
    /// custom scheme, a relative or scheme-relative URL), which the adapter
    /// draws as a placeholder (spec #2432: only `http` and `https` are framed).
    pub fn url(raw: &str) -> Option<Self> {
        let url = raw.trim();
        let (scheme, rest) = url.split_once("://")?;
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let framed = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
        let clean = !url.chars().any(|c| c.is_whitespace() || c.is_control());
        (framed && clean && !host.is_empty()).then(|| Self::Url {
            url: url.to_owned(),
        })
    }
}

/// Why knobas could not fill a [`DocBlock::Include`] when the reader was read.
///
/// - `not_mirrored`: The mirror holds no page of that title in that space of
///   the same source (another space, no access, deleted).
/// - `no_excerpt`: The page is mirrored, but marks no excerpt.
/// - `too_deep`: The include sits more than [`INCLUDE_DEPTH`] includes deep.
/// - `cycle`: The page is already on the way here: a page including itself,
///   or one including a page that includes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum Unfilled {
    NotMirrored,
    NoExcerpt,
    TooDeep,
    Cycle,
}

/// How many includes deep knobas fills: an include on the page read is one
/// deep, an include inside what it includes two, and so on.
pub const INCLUDE_DEPTH: usize = 3;

impl DocBlock {
    /// An include as the adapter emits it: the page named, nothing filled.
    #[must_use]
    pub fn include(title: impl Into<String>, space: Option<String>, excerpt: bool) -> Self {
        DocBlock::Include {
            title: title.into(),
            space,
            excerpt,
            entity_id: None,
            blocks: Vec::new(),
            unfilled: None,
        }
    }
}

/// One item of a [`DocBlock::List`]: its blocks, and for a task its checked
/// state (spec #2432, *The vocabulary is the seam*).
///
/// `checked` is `None` for an ordinary item, `Some(true)` for a task that is
/// done and `Some(false)` for one that is not. The shell draws the state and
/// never changes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts", rename = "DocListItem")]
pub struct ListItem {
    #[serde(default)]
    pub checked: Option<bool>,
    pub blocks: Vec<DocBlock>,
}

impl ListItem {
    /// An ordinary item: no checked state.
    #[must_use]
    pub fn new(blocks: Vec<DocBlock>) -> Self {
        Self {
            checked: None,
            blocks,
        }
    }

    /// A task item, done or not.
    #[must_use]
    pub fn task(checked: bool, blocks: Vec<DocBlock>) -> Self {
        Self {
            checked: Some(checked),
            blocks,
        }
    }
}

/// One cell of a [`DocBlock::Table`] (#2436): the blocks it holds, as a page
/// body's are (paragraphs, lists, code, panels, a nested table, a
/// placeholder), and the columns and rows it spans, each at least 1.
///
/// `header` is per cell: a first row of header cells is the table's header
/// row, and a header cell opening a body row heads that row (a header column).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct TableCell {
    pub header: bool,
    pub blocks: Vec<DocBlock>,
    #[serde(default = "one")]
    pub colspan: u32,
    #[serde(default = "one")]
    pub rowspan: u32,
}

impl TableCell {
    /// A cell spanning one column and one row.
    #[must_use]
    pub fn new(header: bool, blocks: Vec<DocBlock>) -> Self {
        TableCell {
            header,
            blocks,
            colspan: 1,
            rowspan: 1,
        }
    }
}

fn one() -> u32 {
    1
}

/// Which panel a [`DocBlock::Panel`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum PanelKind {
    Info,
    Note,
    Warning,
    Tip,
}

/// One run of text inside a block.
///
/// - `text`: Words, with the marks the source put on them.
/// - `link`: A link out of the docs source, to a web address.
/// - `page_link`: A link to another page of the docs source, by its title and
///   space. `entity_id` is the mirrored page it names, filled by knobas when
///   the reader is read; the adapter leaves it `None`.
/// - `issue`: A ticket reference (a Confluence Jira-issue macro), drawn as a
///   live chip. The adapter fills `key`; knobas fills the rest from the mirror
///   when the reader is read, and leaves them `None` for a ticket it does not
///   hold.
/// - `mention`: A mention of a person. `user` is the account name where the
///   source says it (the spelling `@me` matches), `name` the display name where
///   it is known. `me` is filled by knobas when the reader is read.
/// - `break`: A hard line break inside a block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "entity.ts", rename = "DocInline")]
pub enum Inline {
    Text {
        text: String,
        #[serde(default)]
        strong: bool,
        #[serde(default)]
        emphasis: bool,
        #[serde(default)]
        code: bool,
    },
    Link {
        text: String,
        href: String,
    },
    PageLink {
        text: String,
        title: String,
        space: Option<String>,
        #[serde(default)]
        entity_id: Option<String>,
    },
    Issue {
        key: String,
        #[serde(default)]
        entity_id: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        status: Option<String>,
    },
    Mention {
        user: Option<String>,
        name: Option<String>,
        #[serde(default)]
        me: bool,
    },
    Break,
}

impl Inline {
    /// Plain text with no marks.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Inline::Text {
            text: text.into(),
            strong: false,
            emphasis: false,
            code: false,
        }
    }
}

/// Every inline in `blocks`, depth first, for knobas' fill-in pass.
pub fn inlines_mut(blocks: &mut [DocBlock]) -> Vec<&mut Inline> {
    let mut out = Vec::new();
    for block in blocks {
        collect(block, &mut out);
    }
    out
}

fn collect<'a>(block: &'a mut DocBlock, out: &mut Vec<&'a mut Inline>) {
    match block {
        DocBlock::Heading { text, .. } | DocBlock::Paragraph { text } => {
            out.extend(text.iter_mut());
        }
        // What knobas filled an include with is drawn here, so its links,
        // chips and mentions are filled like the page's own.
        DocBlock::Include { blocks, .. } => {
            for inner in blocks {
                collect(inner, out);
            }
        }
        _ => {
            for inner in nested_mut(block) {
                collect(inner, out);
            }
        }
    }
}

/// The blocks the page itself nests in `block`: a list item's, a table
/// cell's, a panel's and a collapsible's. Not an include's, which knobas
/// fills. The match names every block, so a new one is a decision here.
fn nested_mut(block: &mut DocBlock) -> Vec<&mut DocBlock> {
    match block {
        DocBlock::List { items, .. } => items.iter_mut().flat_map(|i| &mut i.blocks).collect(),
        DocBlock::Table { rows } => rows
            .iter_mut()
            .flatten()
            .flat_map(|c| &mut c.blocks)
            .collect(),
        DocBlock::Panel { blocks, .. } | DocBlock::Collapsible { blocks, .. } => {
            blocks.iter_mut().collect()
        }
        DocBlock::Heading { .. }
        | DocBlock::Paragraph { .. }
        | DocBlock::Include { .. }
        | DocBlock::Code { .. }
        | DocBlock::Placeholder { .. }
        | DocBlock::Embed { .. } => Vec::new(),
    }
}

/// Every include in `blocks`, depth first, for knobas' include fill: those
/// in lists, table cells, panels and collapsibles, not those inside an
/// include.
pub fn includes_mut(blocks: &mut [DocBlock]) -> Vec<&mut DocBlock> {
    let mut out = Vec::new();
    for block in blocks {
        includes(block, &mut out);
    }
    out
}

fn includes<'a>(block: &'a mut DocBlock, out: &mut Vec<&'a mut DocBlock>) {
    if matches!(block, DocBlock::Include { .. }) {
        out.push(block);
        return;
    }
    for inner in nested_mut(block) {
        includes(inner, out);
    }
}

/// What a docs source writes into a page's `body_text` beside the words, at
/// sync (#860, #861; spec #808, *Docs*): the section each run of text sits
/// in, who wrote each comment, and the pages the body links to.
///
/// `body_text` is what full-text search indexes, and the Docs search needs
/// two things the words alone lose: the section a snippet comes from ("Backoff
/// policy: …", "Comment by Priya: …") and, for the backlinks under *Linked
/// from*, which pages a page links to. Re-projecting every hit's markup per
/// keystroke would put the adapter's parse on the search's hot path, so the
/// adapter writes both once, when it syncs, as **lines that open with a
/// control character**. The characters are not words: `to_tsvector` and
/// `ts_headline` read them as separators, so the index holds what it held
/// before, plus the titles of the linked pages.
///
/// The lines, in the order a source writes them:
///
/// * the page's own words first, its title and any text before the first
///   heading (no mark);
/// * [`SECTION`] and a heading: the text below it, up to the next mark, is
///   that section's;
/// * [`COMMENT`] and the author's display name (empty when the record names
///   nobody): the text below it is that comment's;
/// * [`LINK`], the linked page's space key, [`LINK`], its title, [`LINK`]:
///   one line per page the body links to, last, so a backlink is a substring
///   ([`link_line`]).
///
/// A docs page's lines are written by one function, [`search_text`](super::search_text),
/// from the page's projection (#2435), so no source writes them by hand.
pub mod indexed {
    /// Opens a section's heading line.
    pub const SECTION: char = '\u{1E}';
    /// Opens a comment's author line.
    pub const COMMENT: char = '\u{1F}';
    /// Delimits a page-link line's space and title.
    pub const LINK: char = '\u{1D}';

    /// Whether `ch` is one of the three marks.
    #[must_use]
    pub fn is_mark(ch: char) -> bool {
        matches!(ch, SECTION | COMMENT | LINK)
    }

    /// The line a source writes for a section heading.
    #[must_use]
    pub fn section_line(heading: &str) -> String {
        format!("{SECTION}{}", heading.trim())
    }

    /// The line a source writes before a comment's text.
    #[must_use]
    pub fn comment_line(author_name: Option<&str>) -> String {
        format!("{COMMENT}{}", author_name.unwrap_or_default().trim())
    }

    /// The line a source writes for a link to the page `title` in the space
    /// `space`. Closed by a mark, so `strpos(body_text, link_line(..))` finds
    /// exactly that page and never a longer title that starts the same way.
    #[must_use]
    pub fn link_line(space: &str, title: &str) -> String {
        format!("{LINK}{}{LINK}{}{LINK}", space.trim(), title.trim())
    }

    /// Which part of a page a run of indexed text belongs to.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Part {
        /// The title and whatever comes before the first heading.
        Lead,
        /// The section under this heading.
        Section(String),
        /// A comment by this display name; empty where the record named
        /// nobody.
        Comment(String),
    }

    /// One part and its text, its lines joined by `\n`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Run {
        pub part: Part,
        pub text: String,
    }

    /// A page's `body_text`, read back: its parts in order, and the pages it
    /// links to as `(space, title)`.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct Indexed {
        pub runs: Vec<Run>,
        pub links: Vec<(String, String)>,
    }

    /// Read a `body_text` written by these rules. Text with no mark at all
    /// (a page synced before the marks, or a source that writes none) is one
    /// [`Part::Lead`].
    #[must_use]
    pub fn read(body_text: &str) -> Indexed {
        let mut out = Indexed::default();
        let mut part = Part::Lead;
        let mut lines: Vec<&str> = Vec::new();
        let flush = |out: &mut Indexed, part: &Part, lines: &mut Vec<&str>| {
            let text = lines.join("\n").trim().to_owned();
            lines.clear();
            if !text.is_empty() || !matches!(part, Part::Lead) {
                out.runs.push(Run {
                    part: part.clone(),
                    text,
                });
            }
        };
        for line in body_text.lines() {
            if let Some(heading) = line.strip_prefix(SECTION) {
                flush(&mut out, &part, &mut lines);
                part = Part::Section(heading.trim().to_owned());
            } else if let Some(name) = line.strip_prefix(COMMENT) {
                flush(&mut out, &part, &mut lines);
                part = Part::Comment(name.trim().to_owned());
            } else if let Some(rest) = line.strip_prefix(LINK) {
                if let Some((space, title)) = rest.trim_end_matches(LINK).split_once(LINK) {
                    out.links.push((space.to_owned(), title.to_owned()));
                }
            } else {
                lines.push(line);
            }
        }
        flush(&mut out, &part, &mut lines);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declaring(kind: &str, paths: &[&[&str]]) -> crate::SourceDescriptor {
        let mut d = crate::tests::a_descriptor();
        d.payload_paths = vec![crate::KindPaths {
            kind: kind.into(),
            editor_name: paths
                .iter()
                .map(|p| crate::PayloadPath::of(p.iter().copied()))
                .collect(),
            ..crate::KindPaths::default()
        }];
        d
    }

    #[test]
    fn a_page_s_editor_path_passes_and_none_declared_passes() {
        assert_eq!(check_editor_name(&crate::tests::a_descriptor()), Ok(()));
        assert_eq!(
            check_editor_name(&declaring(PAGE_KIND, &[&["editor"]])),
            Ok(())
        );
        assert_eq!(check_editor_name(&declaring("ticket", &[])), Ok(()));
    }

    #[test]
    fn an_editor_path_on_another_kind_or_at_the_record_itself_is_refused() {
        assert_eq!(
            check_editor_name(&declaring("ticket", &[&["editor"]])),
            Err(EditorNameError::NotAPage("ticket".into()))
        );
        assert_eq!(
            check_editor_name(&declaring(PAGE_KIND, &[&["editor"], &[]])),
            Err(EditorNameError::EmptyPath)
        );
    }

    #[test]
    fn blocks_cross_as_a_union_on_type() {
        let block = DocBlock::Panel {
            kind: PanelKind::Warning,
            title: None,
            blocks: vec![DocBlock::Paragraph {
                text: vec![
                    Inline::text("See "),
                    Inline::Issue {
                        key: "OPS-77".into(),
                        entity_id: None,
                        title: None,
                        status: None,
                    },
                ],
            }],
        };
        let wire = serde_json::to_value(&block).unwrap();
        assert_eq!(wire["type"], "panel");
        assert_eq!(wire["kind"], "warning");
        assert_eq!(wire["blocks"][0]["type"], "paragraph");
        assert_eq!(wire["blocks"][0]["text"][1]["type"], "issue");
        let back: DocBlock = serde_json::from_value(wire).unwrap();
        assert_eq!(back, block);
    }

    /// Spec #2432: a list item crosses as `{checked, blocks}`; an ordinary
    /// item's `checked` is null.
    #[test]
    fn a_list_item_crosses_with_its_checked_state() {
        let block = DocBlock::List {
            ordered: false,
            items: vec![
                ListItem::task(true, vec![]),
                ListItem::task(false, vec![]),
                ListItem::new(vec![]),
            ],
        };
        let wire = serde_json::to_value(&block).unwrap();
        assert_eq!(
            wire["items"],
            serde_json::json!([
                {"checked": true, "blocks": []},
                {"checked": false, "blocks": []},
                {"checked": null, "blocks": []},
            ])
        );
        let back: DocBlock = serde_json::from_value(wire).unwrap();
        assert_eq!(back, block);
    }

    #[test]
    fn a_cell_crosses_with_its_blocks_and_spans_which_default_to_one() {
        let cell = TableCell {
            colspan: 3,
            ..TableCell::new(
                true,
                vec![DocBlock::Placeholder {
                    name: "expand".into(),
                }],
            )
        };
        let wire = serde_json::to_value(&cell).unwrap();
        assert_eq!(wire["blocks"][0]["type"], "placeholder");
        assert_eq!(
            (wire["colspan"].as_u64(), wire["rowspan"].as_u64()),
            (Some(3), Some(1))
        );
        let bare: TableCell =
            serde_json::from_value(serde_json::json!({"header": false, "blocks": []})).unwrap();
        assert_eq!(bare, TableCell::new(false, vec![]));
    }

    #[test]
    fn the_fill_in_pass_reaches_inlines_inside_lists_tables_and_panels() {
        let mention = || Inline::Mention {
            user: Some("mara".into()),
            name: None,
            me: false,
        };
        let mut blocks = vec![
            DocBlock::List {
                ordered: false,
                items: vec![ListItem::new(vec![DocBlock::Paragraph {
                    text: vec![mention()],
                }])],
            },
            DocBlock::Table {
                // A cell's inlines sit in its blocks, here a list in it (#2436).
                rows: vec![vec![TableCell::new(
                    false,
                    vec![DocBlock::List {
                        ordered: true,
                        items: vec![ListItem::new(vec![DocBlock::Paragraph {
                            text: vec![mention()],
                        }])],
                    }],
                )]],
            },
            DocBlock::Panel {
                kind: PanelKind::Info,
                title: None,
                blocks: vec![DocBlock::Heading {
                    level: 2,
                    text: vec![mention()],
                }],
            },
        ];
        assert_eq!(inlines_mut(&mut blocks).len(), 3);
    }

    /// A URL embed (#2441) crosses as `{kind: "url", url}`, and is made only
    /// of an absolute `http(s)` URL with a host.
    #[test]
    fn a_url_embed_crosses_naming_its_url_and_takes_only_http_and_https() {
        let block = DocBlock::Embed {
            name: "iframe".into(),
            content: EmbedContent::url(" https://grafana.example/d/1 ").unwrap(),
        };
        assert_eq!(
            serde_json::to_value(&block).unwrap(),
            serde_json::json!({
                "type": "embed", "name": "iframe",
                "content": { "kind": "url", "url": "https://grafana.example/d/1" },
            })
        );
        for good in ["http://a.example", "HTTPS://a.example:8443/x?y#z"] {
            assert!(EmbedContent::url(good).is_some(), "{good}");
        }
        for bad in [
            "javascript:alert(1)",
            "javascript://%0aalert(1)",
            "file:///etc/passwd",
            "ftp://a.example/",
            "knobas://x",
            "//a.example/",
            "/wiki",
            "https://",
            "https:///path",
            "https://a.example/\nx",
            "",
        ] {
            assert_eq!(EmbedContent::url(bad), None, "{bad:?}");
        }
    }

    /// Spec #2432: an include crosses naming its page, with nothing filled
    /// until knobas fills it; a reason crosses in snake case.
    #[test]
    fn an_include_crosses_naming_its_page_and_why_it_is_unfilled() {
        let wire = serde_json::to_value(DocBlock::include("Retry budget", None, true)).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({
                "type": "include", "title": "Retry budget", "space": null, "excerpt": true,
                "entity_id": null, "blocks": [], "unfilled": null,
            })
        );
        let missed: DocBlock = serde_json::from_value(serde_json::json!({
            "type": "include", "title": "Gone", "space": "OPS", "excerpt": false,
            "unfilled": "not_mirrored",
        }))
        .unwrap();
        let DocBlock::Include {
            unfilled, blocks, ..
        } = missed
        else {
            panic!("an include")
        };
        assert_eq!(unfilled, Some(Unfilled::NotMirrored));
        assert!(blocks.is_empty());
        assert_eq!(
            serde_json::to_value(Unfilled::TooDeep).unwrap(),
            serde_json::json!("too_deep")
        );
    }

    /// The include fill finds an include wherever the page draws one, and
    /// not inside what an include holds: that is the included page's.
    #[test]
    fn the_include_fill_reaches_includes_in_lists_cells_panels_and_collapsibles_but_not_inside_one()
    {
        let filled = DocBlock::Include {
            title: "A".into(),
            space: None,
            excerpt: false,
            entity_id: Some("c:1".into()),
            blocks: vec![DocBlock::include("Inner", None, false)],
            unfilled: None,
        };
        let mut blocks = vec![
            DocBlock::List {
                ordered: false,
                items: vec![ListItem::new(vec![DocBlock::include("B", None, true)])],
            },
            DocBlock::Panel {
                kind: PanelKind::Info,
                title: None,
                blocks: vec![DocBlock::include("C", Some("OPS".into()), false)],
            },
            DocBlock::Table {
                rows: vec![vec![TableCell::new(
                    false,
                    vec![DocBlock::include("D", None, false)],
                )]],
            },
            DocBlock::Collapsible {
                title: "More".into(),
                blocks: vec![DocBlock::include("E", None, false)],
            },
            filled,
        ];
        let titles: Vec<String> = includes_mut(&mut blocks)
            .into_iter()
            .map(|b| match b {
                DocBlock::Include { title, .. } => title.clone(),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(titles, ["B", "C", "D", "E", "A"]);
        // What an include was filled with is drawn, so it is filled in too.
        let mut drawn = vec![DocBlock::Include {
            title: "A".into(),
            space: None,
            excerpt: false,
            entity_id: None,
            blocks: vec![DocBlock::Paragraph {
                text: vec![Inline::text("x")],
            }],
            unfilled: None,
        }];
        assert_eq!(inlines_mut(&mut drawn).len(), 1);
    }

    #[test]
    fn indexed_text_reads_back_its_sections_comments_and_links() {
        use indexed::*;
        let body = [
            "SEPA payout retry design".to_owned(),
            "Why we retry.".to_owned(),
            section_line("Backoff policy"),
            "Base 30 s, factor 2.".to_owned(),
            "Cap at 5 attempts.".to_owned(),
            section_line("Empty"),
            comment_line(Some("Priya Nair")),
            "Should the cap be 6?".to_owned(),
            comment_line(None),
            "Anonymous.".to_owned(),
            link_line("ENG", "Retry budget"),
            link_line("OPS", "Payout worker restart"),
        ]
        .join("\n");
        let read = read(&body);
        let parts: Vec<(Part, &str)> = read
            .runs
            .iter()
            .map(|r| (r.part.clone(), r.text.as_str()))
            .collect();
        assert_eq!(
            parts,
            vec![
                (Part::Lead, "SEPA payout retry design\nWhy we retry."),
                (
                    Part::Section("Backoff policy".into()),
                    "Base 30 s, factor 2.\nCap at 5 attempts."
                ),
                (Part::Section("Empty".into()), ""),
                (Part::Comment("Priya Nair".into()), "Should the cap be 6?"),
                (Part::Comment(String::new()), "Anonymous."),
            ]
        );
        assert_eq!(
            read.links,
            vec![
                ("ENG".to_owned(), "Retry budget".to_owned()),
                ("OPS".to_owned(), "Payout worker restart".to_owned())
            ]
        );
    }

    #[test]
    fn text_with_no_marks_is_one_lead() {
        let read = indexed::read("Title\n\nJust words.");
        assert_eq!(read.runs.len(), 1);
        assert_eq!(read.runs[0].part, indexed::Part::Lead);
        assert!(read.links.is_empty());
    }

    #[test]
    fn the_marks_are_not_whitespace_so_a_tidy_pass_keeps_them() {
        for mark in [indexed::SECTION, indexed::COMMENT, indexed::LINK] {
            assert!(!mark.is_whitespace(), "{mark:?}");
        }
    }
}
