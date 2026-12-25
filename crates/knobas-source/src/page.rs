//! An address on a custom role's page (spec #2719, ADR-0066): what
//! [`Source::page_view`](crate::Source::page_view) is asked for; and the
//! rail of one source's page, what
//! [`Source::page_rail`](crate::Source::page_rail) answers (#2735).
//!
//! An address is the page, the source, a path the adapter owns and the view
//! state. The source is the instance asked, so it is not in [`PageAddress`];
//! the page is the custom role whose claim declares it
//! ([`RolePage`](crate::role::RolePage)).
//!
//! **Frozen once landed**, as [`view`](crate::view) is: a field is added, never
//! changed (§10.8). Plain serde data, so it crosses the WIT as JSON:
//! `{"page": "wasm-fixture:survey-desk", "path": "", "state": {}}`.

use std::collections::BTreeMap;

/// The view state of an address (spec #2719, *The page is a custom role's
/// surface*): what knobas keeps in the address and hands to every read of
/// it, by key, each key holding one or more values
/// (`{"state": ["failed", "waiting"], "q": ["4711"]}`). One screen has one
/// address: knobas hands a key's values in one order for the same set of
/// values, whatever order the reader set them in, so a copied address and
/// the answer held for it (#2730) are the screen's and not the presses'
/// that made it. An adapter reads a key's values as a set. The pills,
/// the search, the range, the open tab and what is picked are each a key the
/// adapter names. knobas owns it: the adapter keeps nothing of the reader's
/// between two reads, so Back, a reload and a copied address restore the
/// screen. Empty is the address with nothing set.
pub type ViewState = BTreeMap<String, Vec<String>>;

/// One address on a page, less its source (spec #2719, ADR-0066).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct PageAddress {
    /// The custom role whose page this is, as its claim names it
    /// (`wasm-fixture:survey-desk`).
    pub page: String,
    /// The path the adapter owns: its own words, which knobas never takes
    /// apart, keeps in the address as written, and hands back. Empty is the
    /// page's first address, which its nav entry opens.
    pub path: String,
    /// The view state, empty when nothing is set. Absent on the wire reads
    /// as empty.
    #[serde(default)]
    #[ts(type = "Record<string, string[]>")]
    pub state: ViewState,
}

impl PageAddress {
    /// The address at `path` on `page`, with nothing set.
    #[must_use]
    pub fn new(page: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            page: page.into(),
            path: path.into(),
            state: ViewState::new(),
        }
    }

    /// The write queue's target for a write pressed on this address of
    /// source `source` (#2749, ADR-0066 *Writes from a page*):
    /// `<source>:<page>/<path>`, an entity id the mirror holds no item
    /// under (the page is the adapter's own namespaced custom role). The
    /// queue orders writes per target, so writes pressed at one place keep
    /// their order whatever the reader had set: the view state is how the
    /// reader looks at the place, not what is written to, and goes to the
    /// adapter with the address (in [`WriteOp::SourceAction`]'s fields, under
    /// [`ADDRESS_FIELD`](crate::ADDRESS_FIELD)).
    ///
    /// [`WriteOp::SourceAction`]: crate::WriteOp::SourceAction
    #[must_use]
    pub fn target(&self, source: &str) -> String {
        format!("{source}:{}/{}", self.page, self.path)
    }

    /// The address as knobas hands it to the adapter (#2729): only the keys
    /// its page names ([`RolePage::state_keys`](crate::role::RolePage::state_keys)), each
    /// value text of at most [`STATE_VALUE_MAX`] characters and not empty, a
    /// key's values once each in one order (sorted), and a key left with none
    /// dropped. So an address pasted with a key the adapter never named, or a
    /// value past the bound, reads as the screen it names, and one screen has
    /// one held answer (#2730).
    #[must_use]
    pub fn kept(&self, keys: &[String]) -> Self {
        let state = self
            .state
            .iter()
            .filter(|(key, _)| keys.contains(key))
            .filter_map(|(key, values)| {
                let mut kept: Vec<String> = values
                    .iter()
                    .filter(|v| !v.is_empty() && v.chars().count() <= STATE_VALUE_MAX)
                    .cloned()
                    .collect();
                kept.sort();
                kept.dedup();
                (!kept.is_empty()).then(|| (key.clone(), kept))
            })
            .collect();
        Self {
            page: self.page.clone(),
            path: self.path.clone(),
            state,
        }
    }
}

/// The rail of one source's page (spec #2719, #2735): what
/// [`Source::page_rail`](crate::Source::page_rail) answers. knobas stacks the
/// rails of every source that fills the role into one tree, each source a
/// top row it names itself, so an adapter answers its own source's rows and
/// never knows of its siblings.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct PageRail {
    /// The rows under the source's own top row, in the order drawn.
    #[serde(default)]
    pub rows: Vec<RailRow>,
    /// The counts on the source's own top row (#2736), as a row's are:
    /// the whole source's, as the adapter counts them.
    #[serde(default)]
    pub counts: Vec<RailCount>,
    /// The unread items the rail's counts mean (#3020, ADR-0073), by kind,
    /// tone and parent, as the mirror holds them: what knobas draws in place
    /// of each count that names an [`unread`](RailCount::unread). knobas
    /// writes it beside the adapter's rail; one an adapter sends is dropped.
    /// Off the wire when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<UnreadCount>>", optional)]
    pub unread: Vec<UnreadCount>,
}

/// How many items of `kind` under one parent are unread in `tone` (#3020):
/// part of [`PageRail::unread`], never zero.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct UnreadCount {
    pub kind: String,
    pub tone: crate::Tone,
    /// The parent's entity id, as a row's [`entity`](RailRow::entity) names
    /// it; `None` for items that name no parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub parent: Option<String>,
    pub count: u64,
}

/// One row of a [`PageRail`]: a scope of the page, whose address shows its
/// items, and the rows under it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct RailRow {
    /// The row's identity among its siblings, the same on the next read:
    /// what the shell remembers a fold by.
    pub key: String,
    pub label: String,
    /// The row's mark, coloured by the tone of what is in it; `None` draws
    /// none.
    #[serde(default)]
    pub tone: Option<crate::Tone>,
    /// The address the row opens, on the same page and source: its path
    /// and its view state (the scope picked is a key of it). The shell marks
    /// the row whose address the page stands on as picked.
    pub path: String,
    #[serde(default)]
    #[ts(type = "Record<string, string[]>")]
    pub state: ViewState,
    /// The rows under it, which fold under it. Empty for a leaf.
    #[serde(default)]
    pub rows: Vec<RailRow>,
    /// Whether the row's fold starts shut, until the reader opens it. The
    /// reader's own choice is remembered over it.
    #[serde(default)]
    pub folded: bool,
    /// Up to three counts (#2736), drawn in fixed columns down the rail,
    /// one column each by its place in the list: keep a column's tone the
    /// same on every row, and give a zero rather than leave one out, so the
    /// columns line up. A group row's counts are the adapter's own: the
    /// shell sums nothing, but for a count that says what can be read
    /// ([`RailCount::unread`]). Past three are not drawn.
    #[serde(default)]
    pub counts: Vec<RailCount>,
    /// The item the row is a scope of, by entity id, where it is one: a
    /// parent of an expiring kind's items (#2753), whose menu then offers
    /// *Keep finished…*. Off the wire when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub entity: Option<String>,
}

/// One count of a [`RailRow`] (#2736): how many of the row's items are in
/// a state, drawn as a bubble in `tone`, and the way in: a press opens
/// `path` with `state`, the row's scope with that state's pill on.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct RailCount {
    pub tone: crate::Tone,
    /// A zero draws nothing and keeps its column; past 999 it draws
    /// *999+*.
    pub count: u64,
    /// What it counts, as its title says it: `3 failed transfers in
    /// Reefer lane`.
    pub title: String,
    pub path: String,
    #[serde(default)]
    #[ts(type = "Record<string, string[]>")]
    pub state: ViewState,
    /// That it counts items the reader can read, and which (#3020,
    /// ADR-0073): knobas then draws how many of them are unread under the
    /// row's `entity`, from the mirror, in place of `count`, and says both
    /// in the title, its own before this one. `None` for a count that is the
    /// adapter's own, which nothing the reader does clears. Off the wire
    /// when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unread: Option<UnreadOf>,
}

/// The items a [`RailCount`] counts that can be read (#3020): those of
/// `kind`, one of the page's `draws`, whose state chip draws `tone`, one of
/// the tones the kind declares can be read
/// ([`KindPaths::unread`](crate::KindPaths::unread)). On the wire
/// `{"kind": "transfer", "tone": "err"}`. Clause 58 holds a rail to it
/// ([`PageRail::check_unread`]); knobas leaves a count that names another
/// kind or tone the adapter's own.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct UnreadOf {
    pub kind: String,
    pub tone: crate::Tone,
}

impl UnreadOf {
    /// Whether knobas can count it: `kind` is one of `draws`, the page's
    /// kinds, and declares in `paths` that its items in `tone` can be read.
    #[must_use]
    pub fn declared(&self, draws: &[String], paths: &[crate::KindPaths]) -> bool {
        draws.contains(&self.kind)
            && paths
                .iter()
                .any(|paths| paths.kind == self.kind && paths.unread.contains(&self.tone))
    }
}

impl PageRail {
    /// Every count of the rail, with the label of the row it stands on
    /// (`None` for the source's top row), in the order drawn.
    pub fn every_count(&self) -> impl Iterator<Item = (Option<&str>, &RailCount)> {
        fn down<'r>(rows: &'r [RailRow], out: &mut Vec<(Option<&'r str>, &'r RailCount)>) {
            for row in rows {
                out.extend(row.counts.iter().map(|count| (Some(&*row.label), count)));
                down(&row.rows, out);
            }
        }
        let mut counts = self.counts.iter().map(|count| (None, count)).collect();
        down(&self.rows, &mut counts);
        counts.into_iter()
    }

    /// Every count of the rail, to change it.
    pub fn every_count_mut(&mut self) -> impl Iterator<Item = &mut RailCount> {
        fn down<'r>(rows: &'r mut [RailRow], out: &mut Vec<&'r mut RailCount>) {
            for row in rows {
                out.extend(row.counts.iter_mut());
                down(&mut row.rows, out);
            }
        }
        let mut counts = self.counts.iter_mut().collect();
        down(&mut self.rows, &mut counts);
        counts.into_iter()
    }

    /// Clause 58's half on a rail (#3020): each count that names what can be
    /// read names a kind of the page's `draws` and a tone that kind declares
    /// in `paths`. Anything else counts nothing the reader could mark.
    ///
    /// # Errors
    ///
    /// A sentence naming the row, the kind and the tone.
    pub fn check_unread(&self, draws: &[String], paths: &[crate::KindPaths]) -> Result<(), String> {
        for (row, count) in self.every_count() {
            let Some(unread) = count.unread.as_ref() else {
                continue;
            };
            if unread.declared(draws, paths) {
                continue;
            }
            let on = row.map_or_else(
                || "the source's own row".to_owned(),
                |label| format!("the rail's row {label:?}"),
            );
            let tone = crate::contract::tone_word(unread.tone);
            let kind = &unread.kind;
            return Err(if draws.contains(kind) {
                format!(
                    "{on} counts the unread items of kind {kind:?} in the tone {tone:?}, which \
                     the kind does not declare in its `unread`"
                )
            } else {
                format!(
                    "{on} counts the unread items of kind {kind:?}, which the page does not draw"
                )
            });
        }
        Ok(())
    }
}

/// One record of the mirror a page's draw is handed (#2738,
/// [`Source::page_draw`](crate::Source::page_draw)): an item of one of the
/// kinds its page draws from ([`RolePage::draws`](crate::role::RolePage::draws)),
/// as the sync wrote it. Plain serde data: on the WIT, one JSON per record,
/// `{"id": "yard:reefer-4711", "kind": "transfer", "payload": {...}}`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PageRecord {
    /// The item's entity id, as the adapter named it (`<source>:<key>`).
    pub id: String,
    /// Its kind, one of the page's `draws`.
    pub kind: String,
    /// Its payload, as the sync emitted it.
    pub payload: serde_json::Value,
}

/// The most records of one kind a draw is handed (#2738, #2823): the
/// newest of each kind the page draws, so a draw's cost has a ceiling
/// however many items the mirror keeps, and a kind of few items is handed
/// whole however many newer items another kind has.
pub const PAGE_DRAW_RECORDS: usize = 1000;

/// The most children of the item an address shows that its read and its
/// draw are handed (#2937, [`OpensAt::with`]): the newest, of the kinds the
/// shown item's kind names. A process is handed its kept trace, and a
/// scenario-scoped list is handed up to one full first page (50) of its
/// processes even when none is among the source's newest 1,000; a ceiling
/// keeps an item of many children from handing all of them on each read.
pub const SHOWN_CHILDREN: usize = 50;

/// One count of the mirror a rail drawn from it is handed beside its
/// records (#2826, [`Source::rail_draw_with_counts`](crate::Source::rail_draw_with_counts)):
/// how many live items of `kind` name `parent` and draw a state chip in
/// `tone`, over every such item the mirror holds, however many records the
/// draw is handed. Plain serde data: on the WIT, one JSON per count,
/// `{"kind": "transfer", "parent": "yard:lane-reefer", "tone": "err",
/// "count": 1203}`, `parent` and `tone` left out when `None`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecordCount {
    /// One of the page's `draws`.
    pub kind: String,
    /// The entity id of the parent the items name, `<source>:<key>` in
    /// their own source, the key read as the kind's `parent` declaration
    /// reads it ([`ParentPath::key`](crate::ParentPath::key),
    /// [`resolve_parent_key`](knobas_spi_types::payload::resolve_parent_key)).
    /// `None` for the items that name no parent key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The tone the items' state chip draws, as the kind's `state` map
    /// says it with the reader's tone for a word over it, as the nav counts
    /// it. `None` for the items whose chip draws no tone, or none at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<crate::Tone>,
    /// How many, never zero: a parent and tone no item stands in is left
    /// out.
    pub count: u64,
}

impl RecordCount {
    /// The counts of `records` of source `source`, by kind, parent and tone
    /// as `paths` (the kinds' payload paths, the reader's tones merged in)
    /// say them: what knobas hands a rail drawn from the mirror, counted
    /// there over every live item rather than these records. In the order
    /// knobas hands them: by kind as `kinds` lists them, then by parent
    /// (`None` first), then by tone (`ok`, `warn`, `err`, `info`, `muted`,
    /// none). A record of a kind not in `kinds` is not counted.
    #[must_use]
    pub fn of(
        source: &str,
        kinds: &[String],
        records: &[PageRecord],
        paths: &[crate::KindPaths],
    ) -> Vec<Self> {
        let mut counts: Vec<Self> = Vec::new();
        for record in records {
            if !kinds.contains(&record.kind) {
                continue;
            }
            let declared = paths.iter().find(|paths| paths.kind == record.kind);
            let parent = declared
                .and_then(|paths| {
                    knobas_spi_types::payload::resolve_parent_key(&record.payload, &paths.parent)
                })
                .map(|key| format!("{source}:{key}"));
            let tone = declared
                .and_then(|paths| {
                    knobas_spi_types::payload::resolve_state(&record.payload, &paths.state)
                })
                .and_then(|chip| chip.tone);
            Self::add(&mut counts, &record.kind, parent, tone, 1);
        }
        Self::sort(&mut counts, kinds);
        counts
    }

    /// `n` more items of `kind` under `parent` in `tone`, joined to the
    /// count of the same three in `counts`.
    pub fn add(
        counts: &mut Vec<Self>,
        kind: &str,
        parent: Option<String>,
        tone: Option<crate::Tone>,
        n: u64,
    ) {
        if n == 0 {
            return;
        }
        match counts
            .iter_mut()
            .find(|c| c.kind == kind && c.parent == parent && c.tone == tone)
        {
            Some(count) => count.count = count.count.saturating_add(n),
            None => counts.push(Self {
                kind: kind.to_owned(),
                parent,
                tone,
                count: n,
            }),
        }
    }

    /// `counts` in the order [`RecordCount::of`] names.
    pub fn sort(counts: &mut [Self], kinds: &[String]) {
        fn rank(tone: Option<crate::Tone>) -> u8 {
            match tone {
                Some(crate::Tone::Ok) => 0,
                Some(crate::Tone::Warn) => 1,
                Some(crate::Tone::Err) => 2,
                Some(crate::Tone::Info) => 3,
                Some(crate::Tone::Muted) => 4,
                None => 5,
            }
        }
        let at = |kind: &str| kinds.iter().position(|k| k == kind).unwrap_or(usize::MAX);
        counts.sort_by(|a, b| {
            at(&a.kind)
                .cmp(&at(&b.kind))
                .then_with(|| a.parent.cmp(&b.parent))
                .then_with(|| rank(a.tone).cmp(&rank(b.tone)))
        });
    }
}

/// The most characters one value of the view state has (#2729): a search's
/// words, a picked row's key. A longer value is dropped before the read.
pub const STATE_VALUE_MAX: usize = 256;

/// How often a shown page is read again by itself (spec #2719, #2742,
/// ADR-0067): the watch's pace. One of the five the reader picks from in the
/// *Live* control, so an adapter, a view and a reader all name a pace the
/// menu offers. On the wire as `"2s"`, `"5s"`, `"15s"`, `"1m"` and
/// `"press"`.
///
/// A source's default is its page's ([`RolePage::pace`](crate::role::RolePage::pace)),
/// [`Pace::FALLBACK`] where the descriptor names none; a page head may name
/// one of its own ([`Block::PageHead`](crate::view::Block::PageHead)'s
/// `pace`), which wins while that view is shown.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, ts_rs::TS,
)]
#[ts(export_to = "entity.ts")]
pub enum Pace {
    /// Every 2 seconds: a running thing followed closely.
    #[serde(rename = "2s")]
    TwoSeconds,
    /// Every 5 seconds.
    #[serde(rename = "5s")]
    FiveSeconds,
    /// Every 15 seconds.
    #[serde(rename = "15s")]
    FifteenSeconds,
    /// Every minute.
    #[serde(rename = "1m")]
    Minute,
    /// Never by itself: only when the reader presses `R`.
    #[serde(rename = "press")]
    OnPress,
}

impl Pace {
    /// A source's default where its page names none: every 15 seconds, the
    /// gentlest pace that still reads by itself, since knobas does not know
    /// what the server can bear (ADR-0067: the right default is the
    /// adapter's to settle).
    pub const FALLBACK: Self = Self::FifteenSeconds;

    /// The seconds between two reads; `None` for [`Pace::OnPress`].
    #[must_use]
    pub fn seconds(self) -> Option<u32> {
        match self {
            Self::TwoSeconds => Some(2),
            Self::FiveSeconds => Some(5),
            Self::FifteenSeconds => Some(15),
            Self::Minute => Some(60),
            Self::OnPress => None,
        }
    }
}

pub use knobas_spi_types::payload::{Beside, KeyPart, OpensAt};

/// Each kind that declares where its items open
/// ([`KindPaths::opens_at`](crate::KindPaths::opens_at), #2740) is a kind
/// the descriptor declares, and its address is well formed: a page a claim
/// of this descriptor declares, and a path of plain segments holding
/// `{key}` once, with no view state (knobas owns that) and nothing the
/// shell's address would not hand back as written. Static: install holds it
/// as its *opens at* rule, and the battery as clause 31.
///
/// # Errors
///
/// A sentence naming the kind and the fault.
pub fn check_opens_at(descriptor: &crate::SourceDescriptor) -> Result<(), String> {
    for paths in &descriptor.payload_paths {
        let Some(opens) = &paths.opens_at else {
            continue;
        };
        let kind = paths.kind.as_str();
        if !descriptor.entity_kinds.iter().any(|k| k.id == kind) {
            return Err(format!(
                "kind {kind:?} declares where its items open, and the descriptor declares no \
                 such kind"
            ));
        }
        let page = opens.page.as_str();
        let brought = descriptor
            .roles
            .iter()
            .any(|claim| claim.role == page && claim.page.is_some());
        if !brought {
            return Err(format!(
                "kind {kind:?} opens on {page:?}, which is no page this adapter brings: no \
                 role it claims declares one under that name"
            ));
        }
        let path = opens.path.as_str();
        if path
            .chars()
            .any(|ch| ch == '\\' || ch.is_whitespace() || ch.is_control())
        {
            return Err(format!(
                "kind {kind:?} opens at {path:?}, which holds a backslash, a space or a \
                 control character"
            ));
        }
        if path.contains(['?', '#']) {
            return Err(format!(
                "kind {kind:?} opens at {path:?}, which holds `?` or `#`; the view state is \
                 knobas', never the path's"
            ));
        }
        if path
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
        {
            return Err(format!(
                "kind {kind:?} opens at {path:?}, which has an empty, `.` or `..` segment"
            ));
        }
        let rest = path.replacen(OpensAt::KEY, "", 1);
        if rest.len() == path.len() || rest.contains(['{', '}']) {
            return Err(format!(
                "kind {kind:?} opens at {path:?}, which does not hold `{{key}}` exactly once"
            ));
        }
        check_with(descriptor, kind, &opens.with)?;
        check_beside(descriptor, kind, &opens.beside)?;
    }
    Ok(())
}

/// The items `kind` hands beside it at its address (#3066,
/// [`OpensAt::beside`]): each of a kind the descriptor declares, by a key
/// at least one part of which is read from the item's payload, each such
/// part reading somewhere. A key of text alone would hand one item beside
/// every item of the kind.
fn check_beside(
    descriptor: &crate::SourceDescriptor,
    kind: &str,
    beside: &[Beside],
) -> Result<(), String> {
    for item in beside {
        let other = item.kind.as_str();
        if !descriptor.entity_kinds.iter().any(|k| k.id == other) {
            return Err(format!(
                "kind {kind:?} hands an item of {other:?} beside its items, a kind the \
                 descriptor does not declare"
            ));
        }
        let mut read = false;
        for part in &item.key {
            if let KeyPart::At(candidates) = part {
                if candidates.is_empty() || candidates.iter().any(|path| path.segments().is_empty())
                {
                    return Err(format!(
                        "kind {kind:?} builds the key of the {other:?} beside its items from a \
                         part that reads nowhere: no path, or an empty one"
                    ));
                }
                read = true;
            }
        }
        if !read {
            return Err(format!(
                "kind {kind:?} builds the key of the {other:?} beside its items from nothing \
                 read from its payload"
            ));
        }
    }
    Ok(())
}

/// The kinds `kind` hands beside it at its address (#2937,
/// [`OpensAt::with`]): each named once, declared, and a child of `kind`
/// knobas can find. Its first `parent` declaration names `kind`, since
/// `sync.item_parent` keeps a child under the first that reads, with
/// `names` (what it finds the child by) and `key` (what tells two parents
/// of one name apart).
fn check_with(
    descriptor: &crate::SourceDescriptor,
    kind: &str,
    with: &[String],
) -> Result<(), String> {
    for (at, child) in with.iter().enumerate() {
        if with[..at].contains(child) {
            return Err(format!(
                "kind {kind:?} names {child:?} twice among the kinds handed with its items"
            ));
        }
        if !descriptor.entity_kinds.iter().any(|k| &k.id == child) {
            return Err(format!(
                "kind {kind:?} hands {child:?} with its items, a kind the descriptor does not \
                 declare"
            ));
        }
        let first = descriptor
            .payload_paths
            .iter()
            .find(|paths| &paths.kind == child)
            .and_then(|paths| paths.parent.first());
        let Some(parent) = first.filter(|parent| parent.kind == kind) else {
            return Err(format!(
                "kind {kind:?} hands {child:?} with its items, whose first parent declaration is \
                 not of kind {kind:?}: knobas finds a child under the parent it declares first"
            ));
        };
        if parent.names.is_empty() || parent.key.is_empty() {
            return Err(format!(
                "kind {kind:?} hands {child:?} with its items, whose parent of kind {kind:?} is \
                 not named and keyed: it declares no `names` or no `key`"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clause 58 on a rail (#3020): a count that names what can be read is
    /// held wherever it stands, a nested row's as the top row's, and the
    /// sentence names the row. One that names nothing is the adapter's own.
    #[test]
    fn a_count_names_a_drawn_kind_and_a_tone_it_declares_on_every_row() {
        use crate::{KindPaths, Tone};
        let failed = |unread: Option<(&str, Tone)>| RailCount {
            tone: Tone::Err,
            count: 3,
            title: "3 failed".into(),
            path: String::new(),
            state: ViewState::new(),
            unread: unread.map(|(kind, tone)| UnreadOf {
                kind: kind.into(),
                tone,
            }),
        };
        let row = |label: &str, rows: Vec<RailRow>, count: RailCount| RailRow {
            key: label.into(),
            label: label.into(),
            tone: None,
            path: String::new(),
            state: ViewState::new(),
            rows,
            folded: false,
            counts: vec![count],
            entity: None,
        };
        let rail = |lane: RailCount| PageRail {
            rows: vec![row(
                "Lanes",
                vec![row("Reefer lane", Vec::new(), lane)],
                failed(Some(("transfer", Tone::Err))),
            )],
            counts: vec![failed(None)],
            ..PageRail::default()
        };
        let draws = ["transfer".to_owned()];
        let paths = [KindPaths {
            kind: "transfer".into(),
            unread: vec![Tone::Err],
            ..KindPaths::default()
        }];
        let held = |lane| rail(lane).check_unread(&draws, &paths);
        assert_eq!(held(failed(Some(("transfer", Tone::Err)))), Ok(()));
        assert_eq!(held(failed(None)), Ok(()));
        assert_eq!(
            held(failed(Some(("transfer", Tone::Warn)))).unwrap_err(),
            "the rail's row \"Reefer lane\" counts the unread items of kind \"transfer\" in the \
             tone \"warn\", which the kind does not declare in its `unread`"
        );
        assert_eq!(
            held(failed(Some(("slip", Tone::Err)))).unwrap_err(),
            "the rail's row \"Reefer lane\" counts the unread items of kind \"slip\", which the \
             page does not draw"
        );
    }

    /// #2826: records are counted by kind, by the key of the parent they
    /// name (the direct one, the last of a chain), and by their chip's
    /// tone; a word no value names draws no tone, and a kind the page does
    /// not draw is not counted.
    #[test]
    fn records_are_counted_by_kind_parent_and_tone() {
        use crate::{KindPaths, ParentPath, PayloadPath, StatePath, StateValue, Tone};
        let record = |kind: &str, payload: serde_json::Value| PageRecord {
            id: format!("yard:{kind}"),
            kind: kind.to_owned(),
            payload,
        };
        let records = [
            record(
                "transfer",
                serde_json::json!({"lane": {"key": "lane-a"}, "state": "failed"}),
            ),
            record(
                "transfer",
                serde_json::json!({"lane": [{"key": "x"}, {"key": " lane-a "}], "state": "failed"}),
            ),
            record(
                "transfer",
                serde_json::json!({"lane": {"key": "lane-b"}, "state": "running"}),
            ),
            record("transfer", serde_json::json!({"state": "lost"})),
            record("lane", serde_json::json!({"key": "lane-a"})),
            record("other", serde_json::json!({"state": "failed"})),
        ];
        let paths = [KindPaths {
            kind: "transfer".into(),
            parent: vec![ParentPath {
                kind: "lane".into(),
                at: PayloadPath::of(["lane"]),
                names: Vec::new(),
                key: vec![PayloadPath::of(["key"])],
            }],
            state: vec![StatePath {
                at: PayloadPath::of(["state"]),
                open: false,
                text_at: None,
                values: vec![
                    StateValue::of("running", Tone::Info),
                    StateValue::of("failed", Tone::Err),
                ],
            }],
            ..KindPaths::default()
        }];
        let kinds = ["lane", "transfer"].map(String::from);
        let count = |kind: &str, parent: Option<&str>, tone, count| RecordCount {
            kind: kind.to_owned(),
            parent: parent.map(str::to_owned),
            tone,
            count,
        };
        assert_eq!(
            RecordCount::of("yard", &kinds, &records, &paths),
            [
                count("lane", None, None, 1),
                count("transfer", None, None, 1),
                count("transfer", Some("yard:lane-a"), Some(Tone::Err), 2),
                count("transfer", Some("yard:lane-b"), Some(Tone::Info), 1),
            ]
        );
    }

    /// #2749: a write pressed on an address targets the place, by one
    /// spelling the shell builds too (`addressTarget` in
    /// `app/src/lib/tf/adapter-page/address.ts`), whatever view state is set,
    /// and it parses as an entity id of the source.
    #[test]
    fn an_address_targets_its_place_under_its_source() {
        let mut address = PageAddress::new("wasm-fixture:survey-desk", "transfer/reefer-1");
        assert_eq!(
            address.target("yard"),
            "yard:wasm-fixture:survey-desk/transfer/reefer-1"
        );
        address.state.insert("state".into(), vec!["failed".into()]);
        assert_eq!(
            address.target("yard"),
            "yard:wasm-fixture:survey-desk/transfer/reefer-1",
            "the view state is the reader's lens, not the target"
        );
        let parsed = crate::EntityRef::parse(
            &PageAddress::new("wasm-fixture:survey-desk", "").target("yard"),
        )
        .unwrap();
        assert_eq!(
            (parsed.namespace.as_str(), parsed.key.as_str()),
            ("yard", "wasm-fixture:survey-desk/")
        );
    }

    /// The paces cross as the menu's own words, and nothing else decodes.
    #[test]
    fn a_pace_crosses_as_its_short_word() {
        let all = [
            (Pace::TwoSeconds, "2s", Some(2)),
            (Pace::FiveSeconds, "5s", Some(5)),
            (Pace::FifteenSeconds, "15s", Some(15)),
            (Pace::Minute, "1m", Some(60)),
            (Pace::OnPress, "press", None),
        ];
        for (pace, word, seconds) in all {
            assert_eq!(serde_json::to_value(pace).unwrap(), serde_json::json!(word));
            assert_eq!(
                serde_json::from_value::<Pace>(serde_json::json!(word)).unwrap(),
                pace
            );
            assert_eq!(pace.seconds(), seconds);
        }
        assert!(serde_json::from_value::<Pace>(serde_json::json!("3s")).is_err());
        assert_eq!(Pace::FALLBACK, Pace::FifteenSeconds);
    }

    /// The JSON the WIT carries, written out: a component reads these keys.
    #[test]
    fn an_address_crosses_as_its_page_path_and_state() {
        let mut address = PageAddress::new("wasm-fixture:survey-desk", "lane/reefer");
        address.state.insert("state".into(), vec!["failed".into()]);
        assert_eq!(
            serde_json::to_value(&address).unwrap(),
            serde_json::json!({
                "page": "wasm-fixture:survey-desk",
                "path": "lane/reefer",
                "state": {"state": ["failed"]},
            })
        );
        let bare: PageAddress =
            serde_json::from_str(r#"{"page": "x:y", "path": ""}"#).expect("no state decodes");
        assert_eq!(bare, PageAddress::new("x:y", ""));
    }

    /// A rail as an adapter writes it, its optional fields left out, reads
    /// as one with none of them (#2735).
    #[test]
    fn a_rail_reads_from_the_wire_with_its_optional_fields_left_out() {
        let rail: PageRail = serde_json::from_value(serde_json::json!({
            "rows": [{ "key": "lanes", "label": "Lanes", "path": "", "rows": [
                { "key": "reefer", "label": "Reefer lane", "path": "", "state": { "scope": ["reefer"] }, "tone": "err",
                  "entity": "yard:lane-reefer" },
            ] }],
        }))
        .unwrap();
        let group = &rail.rows[0];
        assert_eq!(
            (group.tone, group.folded, group.state.is_empty()),
            (None, false, true)
        );
        assert_eq!(group.rows[0].tone, Some(crate::Tone::Err));
        assert_eq!(group.rows[0].state["scope"], ["reefer"]);
        assert_eq!(
            (group.entity.as_deref(), group.rows[0].entity.as_deref()),
            (None, Some("yard:lane-reefer"))
        );
        let leaf = RailRow {
            rows: Vec::new(),
            ..group.clone()
        };
        assert!(
            !serde_json::to_string(&leaf).unwrap().contains("entity"),
            "a row that is no item writes none"
        );
        assert!(
            group.counts.is_empty() && rail.counts.is_empty(),
            "no counts"
        );
        assert_eq!(
            serde_json::from_str::<PageRail>("{}").unwrap(),
            PageRail::default()
        );
    }

    /// What knobas hands the adapter (#2729): only the keys its page names,
    /// each value text of at most [`STATE_VALUE_MAX`] characters, a key's
    /// values once each and in one order, and no key left with none.
    #[test]
    fn an_address_keeps_the_keys_its_page_names_and_bounded_values() {
        let keys = ["tab".to_owned(), "state".to_owned()];
        let mut asked = PageAddress::new("x:y", "lane");
        asked.state.insert(
            "state".into(),
            vec!["waiting".into(), "failed".into(), "waiting".into()],
        );
        asked.state.insert("unnamed".into(), vec!["1".into()]);
        asked.state.insert(
            "tab".into(),
            vec!["x".repeat(STATE_VALUE_MAX + 1), String::new()],
        );
        let kept = asked.kept(&keys);
        let mut want = PageAddress::new("x:y", "lane");
        want.state
            .insert("state".into(), vec!["failed".into(), "waiting".into()]);
        assert_eq!(kept, want);
        let mut longest = PageAddress::new("x:y", "");
        longest
            .state
            .insert("tab".into(), vec!["é".repeat(STATE_VALUE_MAX)]);
        assert_eq!(
            longest.kept(&keys),
            longest,
            "a bound in characters, not bytes"
        );
        assert_eq!(asked.kept(&[]).state, ViewState::new());
    }

    fn yard(opens_at: Option<OpensAt>) -> crate::SourceDescriptor {
        let mut d: crate::SourceDescriptor = serde_json::from_value(serde_json::json!({
            "id": "yard", "adapter_kind": "harbour", "name": "Harbour", "capabilities": [],
            "adapter_version": "1.0.0", "auth_methods": [], "write_ops": [],
            "entity_kinds": [
                { "id": "transfer", "label": "Transfer", "plural": "Transfers",
                  "monogram": "TF", "full_sync_exhaustive": false }
            ],
            "config_schema": {},
            "roles": [{ "role": "harbour:desk", "reads": [], "page": { "name": "Desk" } }],
        }))
        .unwrap();
        d.payload_paths = vec![crate::KindPaths {
            kind: "transfer".into(),
            opens_at,
            ..crate::KindPaths::default()
        }];
        d
    }

    fn at(page: &str, path: &str) -> Option<OpensAt> {
        Some(OpensAt {
            page: page.into(),
            path: path.into(),
            ..OpensAt::default()
        })
    }

    /// The yard with a second kind, `trace`, whose parent is `parent`, and
    /// the transfer opening at its address handing `with` beside it.
    fn handing(with: &[&str], parent: Option<crate::ParentPath>) -> crate::SourceDescriptor {
        let mut d = yard(Some(OpensAt {
            with: with.iter().map(|&kind| kind.to_owned()).collect(),
            ..at("harbour:desk", "transfer/{key}").unwrap()
        }));
        d.entity_kinds.push(
            serde_json::from_value(serde_json::json!({
                "id": "trace", "label": "Trace", "plural": "Traces",
                "monogram": "TR", "full_sync_exhaustive": false
            }))
            .unwrap(),
        );
        d.payload_paths.push(crate::KindPaths {
            kind: "trace".into(),
            parent: parent.into_iter().collect(),
            ..crate::KindPaths::default()
        });
        d
    }

    fn under_transfer(names: bool, key: bool) -> crate::ParentPath {
        crate::ParentPath {
            kind: "transfer".into(),
            at: crate::PayloadPath::of(["transfer"]),
            names: if names {
                vec![crate::PayloadPath::of(["name"])]
            } else {
                Vec::new()
            },
            key: if key {
                vec![crate::PayloadPath::of(["key"])]
            } else {
                Vec::new()
            },
        }
    }

    /// A kind hands the items of the kinds its `with` names beside it at its
    /// address (#2937): each a kind the descriptor declares, whose parent is
    /// this kind, named and keyed, so knobas can find an item's children.
    #[test]
    fn a_kind_hands_with_it_declared_children_it_can_find() {
        let parent = Some(under_transfer(true, true));
        assert_eq!(check_opens_at(&handing(&["trace"], parent.clone())), Ok(()));
        assert_eq!(check_opens_at(&handing(&[], None)), Ok(()));
        let refused = |d: crate::SourceDescriptor, says: &str| {
            let error = check_opens_at(&d).unwrap_err();
            assert!(error.contains("\"transfer\""), "{error}");
            assert!(error.contains(says), "{says}: {error}");
        };
        refused(handing(&["log"], parent.clone()), "does not declare");
        refused(handing(&["trace"], None), "first parent declaration");
        refused(
            handing(&["trace"], Some(under_transfer(false, true))),
            "named and keyed",
        );
        refused(
            handing(&["trace"], Some(under_transfer(true, false))),
            "named and keyed",
        );
        refused(handing(&["trace", "trace"], parent.clone()), "twice");
        // Under a lane first and the transfer second: `sync.item_parent`
        // keeps it under the lane, so the transfer could never find it.
        let mut second = handing(&["trace"], parent);
        second.payload_paths[1].parent.insert(
            0,
            crate::ParentPath {
                kind: "lane".into(),
                ..under_transfer(true, true)
            },
        );
        refused(second, "first parent declaration");
    }

    /// A kind hands beside its items the item of a kind it declares, by a
    /// key its payload builds (#3066): a key with no part read from the
    /// payload, or a part that reads nowhere, is refused.
    #[test]
    fn a_kind_hands_beside_it_a_declared_kind_by_a_key_its_payload_builds() {
        use crate::PayloadPath;
        let beside = |kind: &str, key: Vec<KeyPart>| {
            let mut d = handing(&[], None);
            d.payload_paths[0].opens_at.as_mut().unwrap().beside = vec![Beside {
                kind: kind.into(),
                key,
            }];
            d
        };
        let built = || {
            vec![
                KeyPart::Text("trace:".into()),
                KeyPart::At(vec![PayloadPath::of(["key"])]),
            ]
        };
        assert_eq!(check_opens_at(&beside("trace", built())), Ok(()));
        let refused = |d: crate::SourceDescriptor, says: &str| {
            let error = check_opens_at(&d).unwrap_err();
            assert!(error.contains("\"transfer\""), "{error}");
            assert!(error.contains(says), "{says}: {error}");
        };
        refused(beside("log", built()), "does not declare");
        refused(
            beside("trace", vec![KeyPart::Text("trace:a".into())]),
            "from its payload",
        );
        refused(beside("trace", Vec::new()), "from its payload");
        refused(
            beside("trace", vec![KeyPart::At(Vec::new())]),
            "reads nowhere",
        );
        refused(
            beside(
                "trace",
                vec![KeyPart::At(vec![PayloadPath::of(Vec::<String>::new())])],
            ),
            "reads nowhere",
        );
    }

    /// A kind opens on a page its adapter brings, at a path its key completes (#2740).
    #[test]
    fn a_kind_opens_at_a_path_on_a_page_its_adapter_brings() {
        assert_eq!(check_opens_at(&yard(None)), Ok(()));
        assert_eq!(
            check_opens_at(&yard(at("harbour:desk", "transfer/{key}"))),
            Ok(())
        );
        assert_eq!(check_opens_at(&yard(at("harbour:desk", "{key}"))), Ok(()));
        assert_eq!(
            check_opens_at(&yard(at("harbour:desk", "lane/a/{key}/log"))),
            Ok(())
        );
    }

    /// Each fault is refused, with a sentence naming the kind.
    #[test]
    fn an_address_that_is_not_well_formed_is_refused() {
        let refused = |opens: Option<OpensAt>, says: &str| {
            let error = check_opens_at(&yard(opens.clone())).expect_err(&format!("{opens:?}"));
            assert!(error.contains("\"transfer\""), "{error}");
            assert!(error.contains(says), "{opens:?}: {error}");
        };
        refused(at("harbour:quay", "transfer/{key}"), "no page");
        refused(at("other:desk", "transfer/{key}"), "no page");
        refused(at("", "transfer/{key}"), "no page");
        refused(at("harbour:desk", "transfer"), "{key}");
        refused(at("harbour:desk", "transfer/{key}/{key}"), "{key}");
        refused(at("harbour:desk", "transfer/{id}/{key}"), "{key}");
        refused(at("harbour:desk", "transfer/{key"), "{key}");
        refused(at("harbour:desk", "/transfer/{key}"), "segment");
        refused(at("harbour:desk", "transfer//{key}"), "segment");
        refused(at("harbour:desk", "transfer/{key}/"), "segment");
        refused(at("harbour:desk", "transfer/../{key}"), "segment");
        refused(at("harbour:desk", "./{key}"), "segment");
        refused(at("harbour:desk", "transfer/{key}?tab=log"), "view state");
        refused(at("harbour:desk", "transfer/{key}#log"), "view state");
        refused(at("harbour:desk", "transfer {key}"), "space");
        refused(at("harbour:desk", "transfer\\{key}"), "space");
        refused(at("harbour:desk", "transfer\n{key}"), "space");
        let mut unknown = yard(at("harbour:desk", "transfer/{key}"));
        unknown.payload_paths[0].kind = "berth".into();
        let error = check_opens_at(&unknown).unwrap_err();
        assert!(
            error.contains("\"berth\"") && error.contains("no such kind"),
            "{error}"
        );
    }

    /// The key takes the placeholder's place, as written; an empty key opens nowhere.
    #[test]
    fn an_item_s_path_is_the_template_with_its_key() {
        let opens = at("harbour:desk", "transfer/{key}/log").unwrap();
        assert_eq!(
            opens.path_of("reefer-1").as_deref(),
            Some("transfer/reefer-1/log")
        );
        assert_eq!(
            opens.path_of("a b/c").as_deref(),
            Some("transfer/a b/c/log")
        );
        assert_eq!(opens.path_of(""), None);
    }

    /// #2808: the key back out of a path the template made; a path it did
    /// not make, or one with nothing where the key goes, names no item.
    #[test]
    fn a_path_names_the_key_its_template_took() {
        let opens = at("harbour:desk", "transfer/{key}/log").unwrap();
        for key in ["reefer-1", "a b/c"] {
            let path = opens.path_of(key).unwrap();
            assert_eq!(opens.key_of(&path), Some(key));
        }
        assert_eq!(opens.key_of("transfer//log"), None);
        assert_eq!(opens.key_of("transfer/reefer-1"), None);
        assert_eq!(opens.key_of("lane/reefer-1/log"), None);
        assert_eq!(opens.key_of(""), None);
    }
}
