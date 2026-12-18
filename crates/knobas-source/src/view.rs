//! The source-view vocabulary: what an adapter draws for one of its own kinds
//! when a detail opens (ADR-0020, `CONTEXT.md` **Source view**).
//!
//! A view is a list of [`ViewSection`]s, each a list of typed [`Block`]s from
//! one fixed vocabulary -- facts, text, an entity list, a diff, a log,
//! settings, actions, a directory and a file; for an adapter page, a page
//! head, a table, filters, a note, and blocks that arrange others (columns, a
//! stack, a side panel). The shell draws the vocabulary and never learns which adapter
//! drew a block, which is what keeps spec §3a's promise: a GitLab adapter that
//! answers with a diff block gets the diff viewer on day one.
//!
//! **Frozen once landed** (issue #661). Adding a block, a field or a tone is a
//! §10.8 entry, as adding a [`WriteOp`](crate::WriteOp) variant is.
//!
//! Every type here is plain serde data (spec §3a), so an out-of-process
//! adapter can draw views too. Every string is **source text**: the shell
//! interpolates it and never renders it as markup (ADR-0020 rule 5).

pub use crate::Tone;
pub use crate::arrange::Column;
pub use crate::diff::{
    DiffChange, DiffFile, DiffLine, DiffLineKind, FileThread, Hunk, LineComment, LineThread,
};
pub use crate::filters::{
    FilterPill, FilterRange, FilterSearch, RangeOption, SearchAsk, SearchField, SearchFieldOption,
};
pub use crate::table::{
    Chip, ColumnKind, Pair, Size, SpanPiece, TableColumn, TableOlder, TableRow, ViewValue,
};

/// How long ago, as the shell's `ago()` (`app/src/lib/shell/time.ts`) says
/// it, so an age an adapter writes into a row's `meta` reads the same as a
/// room's row and the same in every adapter: minutes, then hours, then the UTC
/// date. A time in the future is *just now*.
#[must_use]
pub fn ago(then: chrono::DateTime<chrono::Utc>, now: chrono::DateTime<chrono::Utc>) -> String {
    let seconds = (now - then).num_seconds();
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let minutes = (seconds as f64 / 60.0).round() as i64;
    if minutes < 1 {
        return "just now".to_owned();
    }
    if minutes < 60 {
        return format!("{minutes} min ago");
    }
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let hours = (minutes as f64 / 60.0).round() as i64;
    if hours < 24 {
        return format!("{hours} h ago");
    }
    then.format("%Y-%m-%d").to_string()
}

/// What a view's answer stands at, as
/// [`Source::view_standing`](crate::Source::view_standing) says before the
/// read (ADR-0032, #2239), or as an external adapter says with the answer
/// ([`WithStanding`], ADR-0065). Never on the IPC wire: it is the app's to
/// act on, and the shell draws a kept answer as it draws a fresh one. It
/// crosses the WASM boundary as JSON, `"live"`, `"fixed"` or `"moving"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    /// Read live every time, and kept nowhere: the default.
    Live,
    /// Fixed by the entity and section alone -- something at a full commit
    /// sha -- so the app keeps it in memory for the session and answers the
    /// same pair again from there.
    Fixed,
    /// Keyed by a reference that moves -- a branch name, a branch list, a
    /// tree by branch -- so the app answers the pair from memory where it
    /// holds it and reads it again behind the answer; the next ask gets the
    /// fresh one (#2242). A re-read that fails leaves the kept answer.
    Moving,
}

/// An answer, and what it stands at where the source says so with it
/// (ADR-0065 *How a pure answer crosses*): how an external adapter, which
/// cannot be asked anything before a read, says whether knobas may keep the
/// answer. The app's kept-read layer keeps the standing beside the answer, so
/// the next ask is answered from memory where it says so, and no call runs
/// before a read.
///
/// `standing` is `None` where the source says nothing with the answer: then
/// the standing method asked before the read decides, which is how every
/// built-in adapter says it ([`Source::refusal_standing`](crate::Source::refusal_standing)).
/// On the WASM boundary it is JSON, `{"answer": ..., "standing": "moving"}`,
/// with `standing` left out for none.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WithStanding<T> {
    pub answer: T,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<Standing>,
}

impl<T> WithStanding<T> {
    /// `answer`, saying nothing of its standing.
    #[must_use]
    pub fn unsaid(answer: T) -> Self {
        Self {
            answer,
            standing: None,
        }
    }

    /// `answer`, standing at `standing`.
    #[must_use]
    pub fn at(answer: T, standing: Standing) -> Self {
        Self {
            answer,
            standing: Some(standing),
        }
    }
}

/// What [`Source::view`](crate::Source::view) answers for one entity: its
/// sections, in the order the shell draws them as tabs. The first is the one a
/// detail opens on.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct SourceView {
    pub sections: Vec<ViewSection>,
    /// What a reader can do to the entity, drawn as a toolbar between the
    /// detail's header and the tabs, on every tab (issue #702, spec #701).
    /// Empty draws no toolbar. Absent on the wire reads as empty, so a view
    /// drawn before the toolbar decodes.
    ///
    /// A [`Block::Actions`] is for an action that belongs to one section; an
    /// action is in one place or the other, never both.
    #[serde(default)]
    pub actions: Vec<ViewAction>,
    /// The zone this view's instants are said in (#3002,
    /// `knobas:adapter@1.21.0` and later): `UTC` or a place of the IANA
    /// database, `Europe/Berlin`, such as the zone the source's server
    /// writes into its logs. The shell then says every clock time and day
    /// it words from an instant of the view in it, and the reader's own
    /// clock in the time's title. No offset and no abbreviation: neither
    /// knows summer time (battery clause 57, [`SourceView::check_zone`]). A
    /// name the web view can't resolve reads as none. `None`, the default,
    /// says the reader's clock. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub zone: Option<String>,
}

impl SourceView {
    /// A view of `sections` with no toolbar: what a section read answers, and
    /// any view whose entity offers no action.
    #[must_use]
    pub fn new(sections: Vec<ViewSection>) -> Self {
        Self {
            sections,
            actions: Vec::new(),
            zone: None,
        }
    }

    /// Whether the view's `zone` is one the shell can say its times in
    /// (#3002, battery clause 57): `UTC`, or a place of the IANA database by
    /// its name (`Europe/Berlin`, `Singapore`). The database also lists
    /// abbreviations (`CET`, `EST`), all in capitals, and fixed offsets
    /// (`Etc/GMT+2`): both are refused, since neither names a place whose
    /// summer time a reader could expect to be kept.
    ///
    /// # Errors
    ///
    /// The rule it breaks, in words.
    pub fn check_zone(&self) -> Result<(), String> {
        let Some(zone) = &self.zone else {
            return Ok(());
        };
        if zone.trim().is_empty() {
            return Err(
                "the view's `zone` is blank: leave it out to say the reader's clock".to_owned(),
            );
        }
        let place = zone.chars().any(|c| c.is_ascii_lowercase()) && !zone.starts_with("Etc/GMT");
        if zone == "UTC" || (place && zone.parse::<chrono_tz::Tz>().is_ok()) {
            return Ok(());
        }
        Err(format!(
            "the view's `zone` is {zone:?}, no zone knobas knows: name `UTC` or a place of the IANA \
             database, such as \"Europe/Berlin\", never an offset or an abbreviation, which know no \
             summer time"
        ))
    }

    /// Draw every write `refused` answers a reason for as one the reader
    /// cannot take, wherever the view offers it (issue #2030): an action is
    /// disabled with the reason, a settings block's values stop being
    /// editable, and a diff's line comments are no longer offered.
    ///
    /// For an adapter that learns what its **credential** may write -- a
    /// token without the write scope -- after drawing what the entity
    /// offers. A token can be replaced, so the reader can still reach the
    /// state where the write is enabled, and ADR-0020 rule 4 draws such a
    /// write disabled with its reason rather than leaving it out. The reason
    /// replaces any the adapter drew: whatever else the reader fixes, the
    /// credential still cannot make the write.
    ///
    /// `refused` is asked once for each write the view offers, in the order
    /// they are drawn, so an adapter can also collect what to ask about.
    pub fn refuse_writes(&mut self, mut refused: impl FnMut(&str) -> Option<String>) {
        fn disable(actions: &mut [ViewAction], refused: &mut impl FnMut(&str) -> Option<String>) {
            for action in actions {
                if let Some(reason) = refused(&action.write_op) {
                    action.disabled = Some(reason);
                }
            }
        }
        disable(&mut self.actions, &mut refused);
        // Every block, those an arrangement holds too (#2731).
        self.each_block_mut(|block| {
            // No wildcard arm: a block that comes to carry a write is a
            // decision here, not one this walk misses.
            match block {
                Block::Actions { actions }
                | Block::PageHead { actions, .. }
                | Block::Note { actions, .. }
                | Block::Problem { actions, .. } => {
                    disable(actions, &mut refused);
                }
                Block::Settings {
                    write_op, values, ..
                } => {
                    if refused(write_op).is_some() {
                        for value in values {
                            value.editable = false;
                        }
                    }
                }
                Block::Diff { commentable, .. } => {
                    // `Commenting` carries no reason to draw, so the line
                    // comments go; the review actions beside them say why.
                    if commentable
                        .as_ref()
                        .is_some_and(|c| refused(&c.write_op).is_some())
                    {
                        *commentable = None;
                    }
                    // A reply and a resolve go the same way: dropped where
                    // the credential cannot make them.
                    if let Some(c) = commentable.as_mut() {
                        for op in [&mut c.reply, &mut c.resolve] {
                            if op.as_deref().is_some_and(|op| refused(op).is_some()) {
                                *op = None;
                            }
                        }
                    }
                }
                // A row's actions (#2748), each disabled as a toolbar's is.
                Block::Table { rows, .. } => {
                    for row in rows {
                        disable(&mut row.actions, &mut refused);
                    }
                }
                Block::Facts { .. }
                | Block::Text { .. }
                | Block::Entities { .. }
                | Block::Log { .. }
                | Block::Tree { .. }
                | Block::File { .. }
                | Block::Filters { .. }
                // A chip opens an address; it writes nothing.
                | Block::Timeline { .. }
                // A step sets a view state; it writes nothing.
                | Block::Steps { .. }
                // What it arranges is walked on its own.
                | Block::Columns { .. }
                | Block::Stack { .. }
                | Block::SidePanel { .. }
                // A loose file is read on a press; it writes nothing.
                | Block::FileList { .. }
                // A value says what was written, and a chip opens an address.
                | Block::ValuesByStep { .. }
                // A mark opens a view state; it writes nothing.
                | Block::Picture { .. }
                // A row opens an address; it writes nothing.
                | Block::CallTree { .. }
                // A panel's block is walked on its own; a lead says, and a
                // link opens an address (#2972): none writes.
                | Block::Panel { .. }
                | Block::Lead { .. }
                | Block::Links { .. } => {}
                // *Save* and *Test* are source actions (#2872): each is
                // disabled with the reason, as a toolbar's action is.
                Block::Form { save, test, .. } => {
                    for action in std::iter::once(save).chain(test.as_mut()) {
                        if let Some(reason) = refused(crate::SOURCE_ACTION) {
                            action.disabled = Some(reason);
                        }
                    }
                }
            }
        });
    }

    /// Every block of every section, those an arrangement holds too (#2731):
    /// each before the blocks it arranges, in reading order.
    #[must_use]
    pub fn every_block(&self) -> Vec<&Block> {
        self.sections
            .iter()
            .flat_map(|s| &s.blocks)
            .flat_map(Block::every_block)
            .collect()
    }

    /// Whether the view holds at most one [`Block::CallTree`], those an
    /// arrangement holds too, and each keeps its shape on a page that names
    /// `keys`, as [`check_rows`](crate::call_tree::check_rows) says, with
    /// one row `here` (#2982). Battery clause 51.
    ///
    /// # Errors
    ///
    /// The first rule a tree breaks, in words.
    pub fn check_call_trees(&self, keys: &[String]) -> Result<(), String> {
        let trees: Vec<&[crate::call_tree::CallRow]> = self
            .every_block()
            .into_iter()
            .filter_map(|block| match block {
                Block::CallTree { rows } => Some(rows.as_slice()),
                _ => None,
            })
            .collect();
        if trees.len() > 1 {
            return Err(format!(
                "the view holds {} call trees: a view holds one, and a branch read names its row alone",
                trees.len()
            ));
        }
        for rows in trees {
            crate::call_tree::check_rows("the call tree", rows, keys, true)?;
        }
        Ok(())
    }

    /// Whether the view's tables, those an arrangement holds too, name
    /// themselves apart (#2773): a read by key or past the mirror names the
    /// table it is of by its `id`, so at most one table names none and no
    /// two share a name. A view that breaks it is not drawn: the external
    /// host fails the read naming the adapter, and battery clause 33 fails.
    ///
    /// # Errors
    ///
    /// The first name two tables share, in words.
    pub fn check_tables(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for block in self.every_block() {
            let Block::Table { id, .. } = block else {
                continue;
            };
            if !seen.insert(id.as_str()) {
                return Err(if id.is_empty() {
                    "two tables name no `id`: every table of a view but one names itself".to_owned()
                } else {
                    format!("two tables are named {id:?}: each table of a view names itself apart")
                });
            }
        }
        Ok(())
    }

    /// Whether every [`Block::Timeline`] of the view, those an arrangement
    /// holds too, keeps its shape (#2794): at most [`TIMELINE_ENTRIES`]
    /// entries, a `total` past what it sent and a `focus` on one it sent
    /// (#2810), a `start` (#2861) only beside entries and a `total` they end
    /// within, an `earlier` link only where entries stand before the first
    /// and a `later` one only where `total` says some stand after the last,
    /// each worded and on the page's keys, an `earlier` one with a view state
    /// (a `later` one may lead to the plain address, where that shows the
    /// newest end), each instant RFC 3339 and never before the one before it,
    /// and each chip worded and naming only keys of `keys`, the view state
    /// its page names (a key the page does not name is dropped from the
    /// address, so such a chip leads nowhere new), and each change of an
    /// entry (#2860) named, its `local` line not blank, with a value before or
    /// after that keeps its shape ([`HeldValue::check`]).
    /// Battery clause 38.
    ///
    /// # Errors
    ///
    /// The first entry or count that breaks it, in words.
    pub fn check_timelines(&self, keys: &[String]) -> Result<(), String> {
        for block in self.every_block() {
            let Block::Timeline {
                entries,
                total,
                focus,
                start,
                earlier,
                later,
            } = block
            else {
                continue;
            };
            if entries.len() > TIMELINE_ENTRIES {
                return Err(format!(
                    "a timeline sends {} entries, past the {TIMELINE_ENTRIES} it holds: send at most \
                     {TIMELINE_ENTRIES}, the count in `total` and where they begin in `start`",
                    entries.len()
                ));
            }
            if let Some(total) = total
                && *total <= entries.len() as u64
            {
                return Err(format!(
                    "a timeline's `total` is {total} beside {} entries: it is set only where the source \
                     holds more than it sent",
                    entries.len()
                ));
            }
            if let Some(focus) = focus
                && *focus >= entries.len() as u64
            {
                return Err(format!(
                    "a timeline's `focus` is {focus} beside {} entries: it is the place of an entry it \
                     sent, from 0",
                    entries.len()
                ));
            }
            if let Some(start) = start {
                let Some(total) = total else {
                    return Err(format!(
                        "a timeline's `start` is {start} without a `total`: say how many entries the whole has"
                    ));
                };
                if entries.is_empty() {
                    return Err(format!(
                        "a timeline's `start` is {start} beside no entries: it is the place of the first one sent"
                    ));
                }
                let end = start.saturating_add(entries.len() as u64);
                if end > *total {
                    return Err(format!(
                        "a timeline of {} entries from `start` {start} ends past its `total` of {total}",
                        entries.len()
                    ));
                }
            }
            let first = start.unwrap_or(0);
            let more_after =
                total.is_some_and(|total| first.saturating_add(entries.len() as u64) < total);
            check_part_links(
                "a timeline",
                first,
                more_after,
                earlier.as_ref(),
                later.as_ref(),
                keys,
            )?;
            let mut before: Option<chrono::DateTime<chrono::FixedOffset>> = None;
            for (n, entry) in entries.iter().enumerate() {
                let at = chrono::DateTime::parse_from_rfc3339(&entry.at).map_err(|error| {
                    format!(
                        "timeline entry {n} ({:?}) is at {:?}, not RFC 3339: {error}",
                        entry.text, entry.at
                    )
                })?;
                if before.is_some_and(|before| at < before) {
                    return Err(format!(
                        "timeline entry {n} ({:?}) at {} is before the entry before it: entries are oldest first",
                        entry.text, entry.at
                    ));
                }
                before = Some(at);
                for chip in &entry.chips {
                    if chip.label.trim().is_empty() {
                        return Err(format!(
                            "a chip of timeline entry {n} ({:?}) has no words",
                            entry.text
                        ));
                    }
                    if let Some(key) = chip.state.keys().find(|key| !keys.contains(key)) {
                        return Err(format!(
                            "chip {:?} of timeline entry {n} sets key {key:?}, which its page does not name \
                             in `state_keys` ({keys:?})",
                            chip.label
                        ));
                    }
                }
                for change in &entry.changes {
                    let of = || format!("timeline entry {n} ({:?})", entry.text);
                    if change.name.trim().is_empty() {
                        return Err(format!("a change of {} has a blank name", of()));
                    }
                    if change
                        .local
                        .as_ref()
                        .is_some_and(|line| line.trim().is_empty())
                    {
                        return Err(format!(
                            "change {:?} of {} has a blank `local`: say what it is local to, or leave it out",
                            change.name,
                            of()
                        ));
                    }
                    if change.before.is_none() && change.after.is_none() {
                        return Err(format!(
                            "{} changes {:?} from no value to none: leave such a change out",
                            of(),
                            change.name
                        ));
                    }
                    for value in change.before.iter().chain(&change.after) {
                        value
                            .check(&change.name, keys)
                            .map_err(|error| format!("{}: {error}", of()))?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether every step of the view's [`Block::Steps`], those an
    /// arrangement holds too, names only keys of `keys`, the view state its
    /// page names (#2792): a press goes to the view state a step names, and a
    /// key the page does not name is dropped from the address, so such a step
    /// leads nowhere new. A loop's passes (#2865) are labelled, or (#2962)
    /// left unnamed with their `number`, never both, never neither, never a
    /// blank one; no tip of one is blank, and each names only those keys. A
    /// `window` (#2861) is a part of a whole ([`ViewWindow::check`]). Battery
    /// clause 36. A step's `loop` (#2976) is left out or says something.
    ///
    /// # Errors
    ///
    /// The first fault, in words: a window that is no part of a whole, a
    /// step with a blank `loop`, a step or a pass that names a key `keys`
    /// lacks, or a pass with a blank label, number or tip, with neither a
    /// label nor a number, or with both.
    pub fn check_steps(&self, keys: &[String]) -> Result<(), String> {
        for block in self.every_block() {
            let Block::Steps { steps, window } = block else {
                continue;
            };
            if let Some(window) = window {
                window.check("a steps block")?;
            }
            for step in steps {
                let named = step.state.iter().flat_map(|state| state.keys());
                if let Some(key) = named.into_iter().find(|key| !keys.contains(key)) {
                    return Err(format!(
                        "step {:?} sets key {key:?}, which its page does not name in `state_keys` ({keys:?})",
                        step.name
                    ));
                }
                if step
                    .looped
                    .as_ref()
                    .is_some_and(|line| line.trim().is_empty())
                {
                    return Err(format!(
                        "step {:?} has a blank `loop`: say what it loops over, or leave it out for a step \
                         that is no loop",
                        step.name
                    ));
                }
                for (n, pass) in step.passes.iter().enumerate() {
                    let label = told(pass.label.as_deref(), pass.number.as_deref());
                    let at = format!("pass {n} of step {:?}", step.name);
                    let by = format!("pass {label:?} of step {:?}", step.name);
                    let blank = "it is told by it";
                    if let Some(fault) = pass_fault(
                        pass.label.as_deref(),
                        pass.number.as_deref(),
                        &at,
                        &by,
                        blank,
                    ) {
                        return Err(fault);
                    }
                    if pass.tip.as_ref().is_some_and(|tip| tip.trim().is_empty()) {
                        return Err(format!(
                            "pass {label:?} of step {:?} has a blank tip: leave it out where the label says it all",
                            step.name
                        ));
                    }
                    let named = pass.state.iter().flat_map(|state| state.keys());
                    if let Some(key) = named.into_iter().find(|key| !keys.contains(key)) {
                        return Err(format!(
                            "pass {label:?} of step {:?} sets key {key:?}, which its page does not name in \
                             `state_keys` ({keys:?})",
                            step.name
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether every [`Block::Problem`] of the view, those an arrangement
    /// holds too, names what stopped (#2793): its heading is the loud line
    /// a reader reads first, so a blank one says nothing. Battery clause 37.
    ///
    /// # Errors
    ///
    /// The first problem block whose heading is blank, in words.
    pub fn check_problems(&self) -> Result<(), String> {
        for block in self.every_block() {
            if let Block::Problem {
                heading, detail, ..
            } = block
                && heading.trim().is_empty()
            {
                return Err(format!(
                    "a problem block's heading is blank (its detail: {detail:?}): it names what stopped"
                ));
            }
        }
        Ok(())
    }

    /// Whether every loose file of the view that names an item names it by
    /// one of `kinds`, the source's `entity_kinds` (#2843): knobas looks the
    /// item up in the mirror by its kind and key to hand its payload to the
    /// byte read, and a kind the source never emits is an item never found.
    /// Battery clause 43.
    ///
    /// # Errors
    ///
    /// The first loose file whose item is of no such kind, in words.
    pub fn check_loose_items(&self, kinds: &[&str]) -> Result<(), String> {
        for block in self.every_block() {
            let files: Vec<&LooseFile> = match block {
                Block::FileList { files, .. } => files.iter().map(|entry| &entry.file).collect(),
                // A value that is a loose file (#2862).
                Block::ValuesByStep { writes, before, .. } => held_values(writes, before.as_ref())
                    .filter_map(|(_, value)| value.file())
                    .collect(),
                // What an entry's change held, where that is one (#2860).
                Block::Timeline { entries, .. } => entries
                    .iter()
                    .flat_map(|entry| &entry.changes)
                    .flat_map(|change| change.before.iter().chain(&change.after))
                    .filter_map(HeldValue::file)
                    .collect(),
                Block::Picture { file, .. } => vec![file],
                // A form's loose-file field (#2883).
                Block::Form { fields, .. } => fields
                    .iter()
                    .filter_map(|field| match &field.kind {
                        FormKind::LooseFile { file } => Some(file),
                        _ => None,
                    })
                    .collect(),
                _ => continue,
            };
            for file in files {
                if let Some(item) = &file.item
                    && !kinds.contains(&item.kind.as_str())
                {
                    return Err(format!(
                        "loose file {:?} names an item of kind {:?}, which is not one of the source's \
                         entity_kinds ({kinds:?}): name a kind your descriptor declares, or leave out \
                         `item`; knobas looks the item up in the mirror by its kind",
                        file.key, item.kind
                    ));
                }
            }
        }
        Ok(())
    }

    /// Whether every link of every [`Block::Problem`] of the view, those an
    /// arrangement holds too, and of every row of its tables (#2869), is
    /// worded and names only keys of `keys`, the view state its page names
    /// (spec #2838, #2847): a key the page does not name is dropped from the
    /// address, so the link would lead elsewhere. A detail names none, so a
    /// link there that sets a key is refused, as a timeline's chip is. A
    /// table row's own view state (#2972, 1.17.0) stands beside a `path` and
    /// sets only `keys` as well. Battery clause 37.
    ///
    /// # Errors
    ///
    /// The first link that breaks it, in words.
    pub fn check_problem_links(&self, keys: &[String]) -> Result<(), String> {
        let each = |on: String, links: &[PageLink]| {
            links
                .iter()
                .try_for_each(|link| check_page_link(&on, link, keys))
        };
        for block in self.every_block() {
            match block {
                Block::Problem { heading, links, .. } => {
                    each(format!("problem block {heading:?}"), links)?;
                }
                Block::Table { rows, .. } => {
                    for row in rows {
                        each(format!("row {:?}", row.key), &row.links)?;
                        check_row_state(row, keys)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether the view's panels, leads, links blocks and page heads' keys,
    /// those an arrangement holds too, keep their shape (#2972, interface
    /// 1.17.0): a panel headed in at most [`PANEL_HEADING_MOST`] characters,
    /// its `sub` and `foot` not blank, its link worded and setting only
    /// `keys`, the view state its page names, holding no page head and no
    /// panel at any depth; a lead worded in at most [`LEAD_MOST`]
    /// characters; a links block of one to [`LINKS_MOST`] links, each worded
    /// and setting only `keys`; a head's keys at most
    /// [`PAIRS_MOST`](crate::table::PAIRS_MOST), each named and apart.
    /// Battery clause 52.
    ///
    /// # Errors
    ///
    /// The first block that breaks it, in words.
    pub fn check_page_parts(&self, keys: &[String]) -> Result<(), String> {
        let link = |on: &str, link: &PageLink| check_page_link(on, link, keys);
        for block in self.every_block() {
            match block {
                Block::Panel {
                    heading,
                    sub,
                    link: to,
                    foot,
                    block,
                } => {
                    if heading.trim().is_empty() {
                        return Err("a panel has a blank heading".to_owned());
                    }
                    let length = heading.chars().count();
                    if length > PANEL_HEADING_MOST {
                        return Err(format!(
                            "panel {heading:?} is headed in {length} characters, past the \
                             {PANEL_HEADING_MOST} a heading holds"
                        ));
                    }
                    let on = format!("panel {heading:?}");
                    if sub.as_deref().is_some_and(|sub| sub.trim().is_empty()) {
                        return Err(format!("{on} has a blank `sub`: leave it out instead"));
                    }
                    if foot.as_deref().is_some_and(|foot| foot.trim().is_empty()) {
                        return Err(format!("{on} has a blank `foot`: leave it out instead"));
                    }
                    if let Some(to) = to {
                        link(&on, to)?;
                    }
                    if let Some(inner) = block
                        .every_block()
                        .into_iter()
                        .find(|inner| matches!(inner, Block::Panel { .. } | Block::PageHead { .. }))
                    {
                        let what = if matches!(inner, Block::Panel { .. }) {
                            "a panel"
                        } else {
                            "a page head"
                        };
                        return Err(format!(
                            "{on} holds {what}: a panel holds no panel and no page head"
                        ));
                    }
                }
                Block::Lead { text } => {
                    if text.trim().is_empty() {
                        return Err("a lead has no words".to_owned());
                    }
                    let length = text.chars().count();
                    if length > LEAD_MOST {
                        return Err(format!(
                            "a lead is {length} characters, past the {LEAD_MOST} a lead holds: \
                             one or two sentences"
                        ));
                    }
                }
                Block::Links { links } => {
                    if links.is_empty() {
                        return Err("a links block has no link: leave it out instead".to_owned());
                    }
                    if links.len() > LINKS_MOST {
                        return Err(format!(
                            "a links block has {} links, past the {LINKS_MOST} it holds",
                            links.len()
                        ));
                    }
                    for one in links {
                        link("a links block", one)?;
                    }
                }
                Block::PageHead {
                    keys: pairs, title, ..
                } => {
                    crate::table::check_pairs(&format!("the keys of page head {title:?}"), pairs)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether every chip and span cell of the view's tables, those an
    /// arrangement holds too, keeps its shape (spec #2939, #2941, interface
    /// 1.16.0): a chip worded and setting only `keys`, the view state its
    /// page names, a gone one leading nowhere ([`Chip::check`]); a span whose
    /// `to` is not before its `from`, its pieces inside it and in order
    /// ([`crate::table::check_span`]). A column's `grain` (#2976) is
    /// `second`, on an `instant` column. A pairs cell (#2974) holds at most 16
    /// pairs, their names not blank and apart ([`crate::table::check_pairs`]);
    /// a table's `total` is not below its rows; a `searched` column is of a
    /// kind that holds words, in the table that names no `id`, in a view with
    /// a search. From 1.17.0 (#2972): a chips cell of one to
    /// [`CHIPS_MOST`](crate::table::CHIPS_MOST) chips, each as a chip; a
    /// running length's `since` and a column's `since` in RFC 3339, the
    /// column's on an `instant` column with no `grain`. From 1.21.0 (#3014)
    /// a column's `align` is `end`, on a `text` or a `mono` column. Battery
    /// clause 48.
    ///
    /// [`Chip::check`]: crate::table::Chip::check
    ///
    /// # Errors
    ///
    /// The first cell that breaks it, in words.
    pub fn check_table_cells(&self, keys: &[String]) -> Result<(), String> {
        let searchable = self.every_block().iter().any(|block| {
            matches!(
                block,
                Block::Filters {
                    search: Some(_),
                    ..
                }
            )
        });
        for block in self.every_block() {
            let Block::Table {
                id,
                rows,
                columns,
                total,
                ..
            } = block
            else {
                continue;
            };
            for column in columns {
                crate::table::check_grain(column)?;
                check_searched(column, id, searchable)?;
                crate::table::check_since(column)?;
                crate::table::check_align(column)?;
            }
            if let Some(total) = total.filter(|total| *total < rows.len() as u64) {
                return Err(format!(
                    "a table's `total` is {total}, below the {} rows it sent: it counts every row the \
                     source holds for the view state",
                    rows.len()
                ));
            }
            for row in rows {
                for (n, cell) in row.cells.iter().enumerate() {
                    let on = || format!("row {:?} (cell {n})", row.key);
                    match cell {
                        Some(ViewValue::State {
                            word,
                            below: Some(below),
                            ..
                        }) => {
                            if word.trim().is_empty() {
                                return Err(format!(
                                    "{} has a `below` state beside a state with no word: give the \
                                     row's own state a word",
                                    on()
                                ));
                            }
                            below.check_below(&on())?;
                        }
                        Some(ViewValue::Chip(chip)) => chip.check(&on(), keys)?,
                        Some(ViewValue::Span { from, to, pieces }) => {
                            crate::table::check_span(&on(), from, to.as_deref(), pieces)?;
                        }
                        Some(ViewValue::Pairs { pairs }) => {
                            crate::table::check_pairs(&on(), pairs)?;
                        }
                        Some(ViewValue::Chips { chips }) => {
                            crate::table::check_chips(&on(), chips, keys)?;
                        }
                        Some(ViewValue::Length {
                            since: Some(since), ..
                        }) => {
                            crate::table::check_instant(
                                &format!("the length of {} runs from", on()),
                                since,
                            )?;
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether the view's list is narrowed by the reader's words (#2974):
    /// its table that names no `id` has a column marked `searched`.
    #[must_use]
    pub fn narrowed_locally(&self) -> bool {
        self.every_block().iter().any(|block| {
            matches!(block, Block::Table { id, columns, .. }
                if id.is_empty() && columns.iter().any(|column| column.searched))
        })
    }

    /// Whether every [`Block::FileList`] of the view, those an arrangement
    /// holds too, keeps its shape (spec #2838, #2842): each loose file's key
    /// and path not empty, no two keys alike in the view (the byte read is
    /// asked by the key), a `follows` naming a loose file of the view (#2848:
    /// *Compare with before* reads it from there), its `pick` a key of
    /// `keys`, the view state its page names (a key the page does not name
    /// is dropped from the address, so no pick would stand), a `total`
    /// only past the files it sent (#2869), and a `window` (#2861) that is a
    /// part of a whole ([`ViewWindow::check`]). Battery clause 43.
    ///
    /// # Errors
    ///
    /// The first loose file or pick that breaks it, in words.
    pub fn check_file_lists(&self, keys: &[String]) -> Result<(), String> {
        let mut seen: Vec<&str> = Vec::new();
        for block in self.every_block() {
            let Block::FileList {
                files,
                pick,
                opens,
                total,
                window,
            } = block
            else {
                continue;
            };
            if let Some(window) = window {
                window.check("a file list")?;
            }
            if !keys.contains(pick) {
                return Err(format!(
                    "a file list picks by key {pick:?}, which its page does not name in `state_keys` ({keys:?})"
                ));
            }
            // A short list's rows open this view state (#2847): a key the page
            // does not name is dropped from the address, so the row would open
            // another tab than the adapter meant.
            if let Some(key) = opens
                .iter()
                .flat_map(|state| state.keys())
                .find(|key| !keys.contains(key))
            {
                return Err(format!(
                    "a short file list's rows open key {key:?}, which its page does not name in `state_keys` ({keys:?})"
                ));
            }
            // A list cut at a limit says how many there are (#2869): a count
            // at or below what it sent says nothing was cut.
            if let Some(total) = total
                && *total <= files.len() as u64
            {
                return Err(format!(
                    "a file list's `total` is {total} beside {} files: it is set only where the source holds \
                     more than it sent",
                    files.len()
                ));
            }
            for entry in files {
                let file = &entry.file;
                if file.key.trim().is_empty() {
                    return Err(format!(
                        "a loose file at {:?} has a blank key: give it a key of your own that names \
                         this file, such as the id your server gives it; knobas hands it back to your byte read",
                        file.path
                    ));
                }
                if file.path.trim().is_empty() {
                    return Err(format!(
                        "loose file {:?} has a blank path: give it one that is the same on every read, \
                         such as \"Shipping/statusIn\"; the viewer shows it and the renderer defaults match it",
                        file.key
                    ));
                }
                if seen.contains(&file.key.as_str()) {
                    return Err(format!(
                        "two loose files of the view share the key {:?}: the byte read could not tell them apart",
                        file.key
                    ));
                }
                seen.push(&file.key);
            }
        }
        // Once every key is seen: a loose file may follow one listed after it.
        for block in self.every_block() {
            let Block::FileList { files, .. } = block else {
                continue;
            };
            for file in files.iter().map(|entry| &entry.file) {
                if let Some(follows) = &file.follows
                    && !seen.contains(&follows.as_str())
                {
                    return Err(format!(
                        "loose file {:?} follows {follows:?}, which no file list of the view names: list the \
                         file it follows in the same view, or leave out `follows`; *Compare with before* \
                         reads that file from the view",
                        file.key
                    ));
                }
            }
        }
        Ok(())
    }

    /// Whether every [`Block::ValuesByStep`] of the view, those an arrangement
    /// holds too, keeps its shape (spec #2857, #2862): its columns in order,
    /// apart and inside its window; every label, every name, and the line of
    /// a local one, not blank; no name and line twice among the values
    /// before the first column; its writes in order, by their entries and
    /// their instants, each instant RFC 3339, each entry in a column's range
    /// or, where the block names a `before`, before the first one, and each
    /// with a value before or after; its
    /// `focus` in a column, and absent only where it has none; its `stands`,
    /// where it has one, in a column or among the entries its window leaves
    /// out; each value's text at most
    /// [`VALUE_TEXT`] bytes and each loose file keyed, with a path and a
    /// worded chip; every key a column or a chip opens one of `keys`,
    /// the view state its page names; and (spec #2939, #2942) its `view`
    /// one of [`VALUES_VIEWS`], its `pick` one of `keys`, each write with a
    /// `side` holding an `after`, and each `expression` at most
    /// [`EXPRESSION`] bytes; and (#2946) a loop's `loop` line not blank, and
    /// its `passes` inside it, apart and in order, labelled or (#2962) left
    /// unnamed with their `number`, never both, never neither, never a blank
    /// one, while every step is labelled, on `keys` and
    /// with no passes, `loop` or `keeps` of their own; (#2947) a column's
    /// `keeps` only on one with passes, each name once, none blank; (#2944)
    /// its `keys` and
    /// `unset` each naming a name once, none blank; and (#2945) on every step
    /// and pass each of its `lines` `err` or `warn` with words, and every chip
    /// it `called` or a line names held by [`Chip::check`]; (#2964) a
    /// column's or a pass's `runs` in order and apart, from its `first` to its
    /// `last`, the runs of all columns apart and the columns in the order of
    /// their `first`, the runs of a loop's passes apart and inside the loop's
    /// runs, and each write, `focus` and `stands` held by a column's runs;
    /// and (#2959) its `earlier` and `later` held as a timeline's are
    /// ([`check_window_links`]).
    /// Battery clause 44.
    ///
    /// # Errors
    ///
    /// The first column, write or value that breaks it, in words.
    pub fn check_values_by_step(&self, keys: &[String]) -> Result<(), String> {
        for block in self.every_block() {
            let Block::ValuesByStep {
                view,
                pick,
                open,
                columns,
                writes,
                before,
                focus,
                stands,
                window,
                earlier,
                later,
                keys: named_keys,
                unset,
                values,
            } = block
            else {
                continue;
            };
            check_panel_names(named_keys, unset)?;
            if let Some(word) = values {
                check_values_word(word)?;
            }
            if let Some(view) = view
                .as_ref()
                .filter(|view| !VALUES_VIEWS.contains(&view.as_str()))
            {
                return Err(format!(
                    "a values by step block's `view` is {view:?}: it is `{STEP_BY_STEP}`, \
                     `{VALUES_CHANGES}` or `{VALUES_LIVES}`, or left out for the reader to pick"
                ));
            }
            if let Some(pick) = pick.as_ref().filter(|pick| !keys.contains(pick)) {
                return Err(format!(
                    "a values by step block picks by key {pick:?}, which its page does not name in \
                     `state_keys` ({keys:?})"
                ));
            }
            if let Some(open) = open.as_ref() {
                if !keys.contains(open) {
                    return Err(format!(
                        "a values by step block opens a value by key {open:?}, which its page does \
                         not name in `state_keys` ({keys:?})"
                    ));
                }
                if pick.as_deref() == Some(open.as_str()) {
                    return Err(format!(
                        "a values by step block uses {open:?} for both `pick` and `open`: name \
                         two keys of `state_keys` apart"
                    ));
                }
            }
            if let Some(window) = window {
                window.check("a values by step block")?;
            }
            check_window_links(window.as_ref(), earlier.as_ref(), later.as_ref(), keys)?;
            check_columns(columns, window.as_ref(), keys)?;
            let named = |name: &str, local: Option<&str>, what: &str| {
                if name.trim().is_empty() || local.is_some_and(|line| line.trim().is_empty()) {
                    return Err(format!(
                        "{what} has a blank name or line (name {name:?}, local {local:?})"
                    ));
                }
                Ok(())
            };
            if before.as_ref().is_some_and(|b| b.label.trim().is_empty()) {
                return Err("the values before the first column have a blank label".to_owned());
            }
            let mut stood = std::collections::BTreeSet::new();
            for one in before.iter().flat_map(|before| &before.values) {
                let (name, local) = (&one.name, one.local.as_deref());
                named(name, local, "a value before the first column")?;
                if !stood.insert((name, local)) {
                    return Err(format!(
                        "what stood before the first column holds {name:?} ({}) twice: a name with its line \
                         held one value there",
                        local.unwrap_or("the item's own")
                    ));
                }
            }
            let held_in = |entry: u64| columns.iter().any(|c| c.holds(entry));
            let mut last = 0;
            let mut came: Option<(chrono::DateTime<chrono::FixedOffset>, &str)> = None;
            for (n, write) in writes.iter().enumerate() {
                let (name, entry) = (&write.name, write.entry);
                named(name, write.local.as_deref(), &format!("write {n}"))?;
                if let Some(side) = write.side.filter(|_| write.after.is_none()) {
                    return Err(format!(
                        "write {n} (of {name:?}) is a parameter {} with no `after`: a parameter holds \
                         inside its step and is never gone",
                        side.words()
                    ));
                }
                if let Some(said) = write.expression.as_ref().filter(|e| e.len() > EXPRESSION) {
                    return Err(format!(
                        "write {n} (of {name:?}) has an expression of {} bytes, past the {EXPRESSION} \
                         drawn under its value",
                        said.len()
                    ));
                }
                if write.before.is_none() && write.after.is_none() {
                    return Err(format!(
                        "write {n} (of {name:?}) has a value neither before nor after: it changed nothing"
                    ));
                }
                let at = chrono::DateTime::parse_from_rfc3339(&write.at).map_err(|error| {
                    format!(
                        "write {n} (of {name:?}) is at {:?}, not RFC 3339: {error}",
                        write.at
                    )
                })?;
                if let Some((_, said)) = came.filter(|(before, _)| at < *before) {
                    return Err(format!(
                        "write {n} (of {name:?}) at {:?} comes after one at {said:?}: writes are in the order \
                         they happened",
                        write.at
                    ));
                }
                came = Some((at, &write.at));
                if entry < last {
                    return Err(format!(
                        "write {n} (of {name:?}) at entry {entry} comes after one at entry {last}: writes \
                         are in the order they happened"
                    ));
                }
                last = entry;
                let early = columns.first().is_some_and(|first| entry < first.first)
                    && window.is_none_or(|window| entry >= window.first);
                if !early && !held_in(entry) {
                    return Err(format!(
                        "write {n} (of {name:?}) is at entry {entry}, which is in no column's range and not \
                         before the first one"
                    ));
                }
                if early && before.is_none() {
                    return Err(format!(
                        "write {n} (of {name:?}) is at entry {entry}, before the first column, and the block \
                         names no `before` to draw it in: name one, or give the entry a column"
                    ));
                }
            }
            // A block over another part of the whole leaves out the entry the
            // item stands at, and says so all the same: no column is drawn so.
            let left_out = |entry: u64| {
                window.as_ref().is_some_and(|window| {
                    !(window.first..=window.last).contains(&entry) && entry < window.total
                })
            };
            if let Some(stands) = stands.filter(|entry| !held_in(*entry) && !left_out(*entry)) {
                return Err(format!(
                    "a values by step block's `stands` is entry {stands}, which is in no column's range and \
                     not one its window leaves out"
                ));
            }
            match focus {
                Some(focus) if !held_in(*focus) => {
                    return Err(format!(
                        "a values by step block's `focus` is entry {focus}, which is in no column's range"
                    ));
                }
                None if !columns.is_empty() => {
                    return Err(
                        "a values by step block has columns and no `focus`: name the entry it opens on, \
                         such as the one the item stands at"
                            .to_owned(),
                    );
                }
                _ => {}
            }
            for (name, value) in held_values(writes, before.as_ref()) {
                value.check(name, keys)?;
            }
        }
        Ok(())
    }

    /// Whether every [`Block::Picture`] of the view, those an arrangement
    /// holds too, can be drawn with its marks on it (spec #2857, #2866):
    /// its loose file's key and path not empty, one that never changes (the
    /// shell reads it once a session), of one of [`PICTURE_TYPES`]; a width
    /// and a height of at least a pixel, both given or neither; and each mark
    /// labelled, its tip, where given, not blank, its count, where given,
    /// not 0, its box not empty and within the width and the height that are
    /// given, its radius, where given, on a [`MarkShape::Box`] only and from
    /// 0 to half the box's smaller side (#2902), opening only keys of
    /// `keys`, the view state its page names. A source that can't place its
    /// marks hands none and says why in a [`Block::Note`]. And (spec #2939,
    /// #2949) a `dialog`, where given, not blank, and each mark's `detail`
    /// with facts or chips, each fact labelled and each chip held by
    /// [`Chip::check`]. Battery clause 45.
    ///
    /// # Errors
    ///
    /// The first picture or mark that breaks it, in words.
    pub fn check_pictures(&self, keys: &[String]) -> Result<(), String> {
        for block in self.every_block() {
            let Block::Picture {
                file,
                width,
                height,
                marks,
                dialog,
                heading,
            } = block
            else {
                continue;
            };
            let LooseFile { key, path, .. } = file;
            if heading
                .as_ref()
                .is_some_and(|words| words.trim().is_empty())
            {
                return Err(format!(
                    "picture {:?} has a blank `heading`: leave it out to head the dialog with its \
                     button's words",
                    file.key
                ));
            }
            if heading.is_some() && dialog.is_none() {
                return Err(format!(
                    "picture {:?} has a `heading` and no `dialog`: only a picture drawn as a dialog is \
                     headed",
                    file.key
                ));
            }
            if dialog.as_ref().is_some_and(|words| words.trim().is_empty()) {
                return Err(format!(
                    "picture {:?} has a blank `dialog`: give the words of its button, such as \"Model\", or \
                     leave it out to draw the picture inline",
                    file.key
                ));
            }
            if key.trim().is_empty() {
                return Err(format!(
                    "the picture at {path:?} has a blank key: give it one that names this picture and no \
                     other in the whole source; knobas hands it back to your byte read and keeps the bytes by it"
                ));
            }
            if path.trim().is_empty() {
                return Err(format!(
                    "picture {key:?} has a blank path: it is what the picture is called where it can't be drawn"
                ));
            }
            if !file.unchanging {
                return Err(format!(
                    "picture {key:?} is not marked as never changing: set `unchanging`, and give a changed \
                     picture a key of its own; knobas reads a picture once a session"
                ));
            }
            match &file.content_type {
                None => {
                    return Err(format!(
                        "picture {key:?} names no content type: name one of {PICTURE_TYPES:?}"
                    ));
                }
                Some(kind) if !PICTURE_TYPES.contains(&kind.as_str()) => {
                    return Err(format!(
                        "picture {key:?} is {kind:?}, which knobas does not draw: hand one of {PICTURE_TYPES:?}"
                    ));
                }
                Some(_) => {}
            }
            for (side, size) in [("width", width), ("height", height)] {
                if *size == Some(0) {
                    return Err(format!(
                        "picture {key:?} has a {side} of 0: leave it out where it is not known"
                    ));
                }
            }
            if let Some((has, lacks)) = match (width, height) {
                (Some(_), None) => Some(("width", "height")),
                (None, Some(_)) => Some(("height", "width")),
                _ => None,
            } {
                return Err(format!(
                    "picture {key:?} has a {has} and no {lacks}: give both, so knobas keeps the picture's \
                     room before its bytes are there, or neither where they are not known"
                ));
            }
            for (at, mark) in marks.iter().enumerate() {
                let PictureMark { label, .. } = mark;
                if label.trim().is_empty() {
                    return Err(format!(
                        "mark {at} of picture {key:?} has a blank label: it is what its badge says, such as \
                         the number of the step it marks"
                    ));
                }
                if mark.tip.as_ref().is_some_and(|tip| tip.trim().is_empty()) {
                    return Err(format!(
                        "mark {label:?} of picture {key:?} has a blank tip: it names the mark on hover and to a \
                         screen reader; leave it out where you have none"
                    ));
                }
                if mark.count == Some(0) {
                    return Err(format!(
                        "mark {label:?} of picture {key:?} has a count of 0: say how often what it marks \
                         happened, or leave it out"
                    ));
                }
                if mark.width == 0 || mark.height == 0 {
                    return Err(format!(
                        "mark {label:?} of picture {key:?} has an empty box ({} by {}): give it the box of \
                         what it marks, in the picture's pixels",
                        mark.width, mark.height
                    ));
                }
                for (side, way, from, span, size) in [
                    ("width", "across", mark.x, mark.width, width),
                    ("height", "down", mark.y, mark.height, height),
                ] {
                    let to = u64::from(from) + u64::from(span);
                    if let Some(size) = size
                        && to > u64::from(*size)
                    {
                        return Err(format!(
                            "mark {label:?} of picture {key:?} spans {from} to {to} {way}, past the picture's \
                             {side} of {size}: where the boxes don't fit the picture, hand no marks and say \
                             why in a note"
                        ));
                    }
                }
                if let Some(radius) = mark.radius {
                    if mark.shape != Some(MarkShape::Box) {
                        return Err(format!(
                            "mark {label:?} of picture {key:?} has a radius and is no box: a radius rounds \
                             the corners of a mark whose `shape` is `box`; leave it out of any other"
                        ));
                    }
                    if radius < 0 {
                        return Err(format!(
                            "mark {label:?} of picture {key:?} has a radius of {radius}: give its box's \
                             corner radius in the picture's pixels, or leave it out for square corners"
                        ));
                    }
                    let side = mark.width.min(mark.height);
                    if 2 * i64::from(radius) > i64::from(side) {
                        return Err(format!(
                            "mark {label:?} of picture {key:?} has a radius of {radius}, over half its \
                             box's smaller side of {side}: no corner is rounder than that"
                        ));
                    }
                }
                let named = mark.state.iter().flat_map(|state| state.keys());
                if let Some(state) = named.into_iter().find(|state| !keys.contains(state)) {
                    return Err(format!(
                        "mark {label:?} of picture {key:?} sets key {state:?}, which its page does not name \
                         in `state_keys` ({keys:?})"
                    ));
                }
                if let Some(detail) = &mark.detail {
                    detail.check(&format!("mark {label:?} of picture {key:?}"), keys)?;
                }
            }
        }
        Ok(())
    }

    /// Whether every form of the view keeps its shape (spec #2870, #2872,
    /// `knobas:adapter@1.15.0`): each field labelled and named by an id that
    /// is not blank and apart from the form's others, since *Save* hands the
    /// values on by it; a choice holding a value among its options; a number
    /// holding a number, or nothing; and *Save* and *Test* each a source
    /// action of `declared`, the descriptor's
    /// [`source_actions`](crate::SourceDescriptor::source_actions), since the
    /// shell queues no other. A field's id is not `id`, nor one that starts
    /// with `knobas:`: the shell hands a source action's own id and a page's
    /// address under those. *Test* is also one that `direct`, the
    /// descriptor's [`direct_actions`](crate::SourceDescriptor::direct_actions),
    /// declares as a check (#2874): the shell sends it directly and reads
    /// nothing after it. A form that holds a secret field saves by an action
    /// `direct` declares and no check (#2875): a *Save* that changes the
    /// secret is a direct write. Battery clause 46.
    ///
    /// # Errors
    ///
    /// The first form or field that breaks it, in words.
    pub fn check_forms(
        &self,
        declared: &[String],
        direct: &[crate::direct::DirectDecl],
    ) -> Result<(), String> {
        let mut n = 0;
        for block in self.every_block() {
            let Block::Form {
                title,
                fields,
                save,
                test,
                ..
            } = block
            else {
                continue;
            };
            n += 1;
            let form = form_name(title.as_deref(), n);
            let mut seen: Vec<&str> = Vec::new();
            for (at, field) in fields.iter().enumerate() {
                let id = field.id.as_str();
                if id.trim().is_empty() {
                    return Err(format!(
                        "field {} ({:?}) of form {form} has a blank id: give it the name your save action \
                         reads its value under",
                        at + 1,
                        field.label
                    ));
                }
                if seen.contains(&id) {
                    return Err(format!(
                        "two fields of form {form} share the id {id:?}: a save hands each value on by its \
                         field's id"
                    ));
                }
                if id == crate::SOURCE_ACTION_ID || id.starts_with("knobas:") {
                    return Err(format!(
                        "field {id:?} of form {form} has an id knobas keeps for itself: a source action \
                         carries its own id as `id`, and `knobas:` names what knobas adds; name it otherwise"
                    ));
                }
                seen.push(id);
                if field.label.trim().is_empty() {
                    return Err(format!("field {id:?} of form {form} has a blank label"));
                }
                match &field.kind {
                    FormKind::Choice { value, options, .. } => {
                        if !options.iter().any(|option| option.value == *value) {
                            return Err(format!(
                                "choice {id:?} of form {form} holds {value:?}, which is none of its options' \
                                 values"
                            ));
                        }
                    }
                    FormKind::Number { value, .. } => {
                        let number = value.trim();
                        if !number.is_empty() && !number.parse::<f64>().is_ok_and(f64::is_finite) {
                            return Err(format!(
                                "number {id:?} of form {form} holds {value:?}, which is no number: hand an \
                                 empty value for none"
                            ));
                        }
                    }
                    FormKind::Text { .. }
                    | FormKind::LongText { .. }
                    | FormKind::OnOff { .. }
                    | FormKind::Secret { .. }
                    | FormKind::LooseFile { .. } => {}
                }
            }
            for (what, action) in [("save", Some(save)), ("test", test.as_ref())] {
                if let Some(action) = action
                    && !declared.contains(&action.id)
                {
                    return Err(format!(
                        "the {what} of form {form} is source action {:?}, which the descriptor does not \
                         declare in `source_actions` ({declared:?})",
                        action.id
                    ));
                }
            }
            if let Some(secret) = fields
                .iter()
                .find(|field| matches!(field.kind, FormKind::Secret { .. }))
                && !direct.iter().any(|decl| decl.id == save.id && !decl.check)
            {
                return Err(format!(
                    "form {form} holds the secret {:?} and is saved by source action {:?}, which the \
                     descriptor does not declare as a direct write: a save that changes a secret is sent \
                     directly, so add {{\"id\": {:?}}} to `direct_actions`, with no `check`",
                    secret.id, save.id, save.id
                ));
            }
            if let Some(test) = test
                && !direct.iter().any(|decl| decl.id == test.id && decl.check)
            {
                return Err(format!(
                    "the test of form {form} is source action {:?}, which the descriptor does not declare \
                     as a direct check: add {{\"id\": {:?}, \"check\": true}} to `direct_actions`",
                    test.id, test.id
                ));
            }
        }
        Ok(())
    }

    /// Whether every loose-file field of the view's forms (spec #2879,
    /// #2883, `knobas:adapter@1.16.0`) names a loose file by a key and a
    /// path that are not blank, which the shell hands back to the byte read
    /// and shows; and whether a form that holds one is saved by an action
    /// `direct`, the descriptor's
    /// [`direct_actions`](crate::SourceDescriptor::direct_actions), declares
    /// and no check, since a changed loose file always goes as a direct
    /// write and never enters the queue. Battery clause 50.
    ///
    /// # Errors
    ///
    /// The first field or form that breaks it, in words.
    pub fn check_loose_fields(&self, direct: &[crate::direct::DirectDecl]) -> Result<(), String> {
        let mut n = 0;
        for block in self.every_block() {
            let Block::Form {
                title,
                fields,
                save,
                ..
            } = block
            else {
                continue;
            };
            n += 1;
            let form = form_name(title.as_deref(), n);
            let mut held = None;
            for field in fields {
                let FormKind::LooseFile { file } = &field.kind else {
                    continue;
                };
                let id = &field.id;
                if file.key.trim().is_empty() {
                    return Err(format!(
                        "loose-file field {id:?} of form {form} names a loose file with a blank key: give it \
                         the key your byte read answers it by"
                    ));
                }
                if file.path.trim().is_empty() {
                    return Err(format!(
                        "loose-file field {id:?} of form {form} names loose file {:?} with a blank path: it \
                         is what the field shows the file as",
                        file.key
                    ));
                }
                held.get_or_insert(id);
            }
            if let Some(id) = held
                && !direct.iter().any(|decl| decl.id == save.id && !decl.check)
            {
                return Err(format!(
                    "form {form} holds the loose-file field {id:?} and is saved by source action {:?}, which \
                     the descriptor does not declare as a direct write: a changed loose file is sent \
                     directly, never queued, so add {{\"id\": {:?}}} to `direct_actions`, with no `check`",
                    save.id, save.id
                ));
            }
        }
        Ok(())
    }

    /// Whether every form proposal in the view (#3019, `knobas:adapter@1.18.0`)
    /// keeps its shape: any field carrying `proposed` is editable (not
    /// `read_only`), belongs to a form that carries a `proposal`, and its
    /// proposed value keeps the same rule as its value as read (a number
    /// parses as finite or is empty; a choice is among its options); the
    /// proposal's `from` is not blank; its `dismiss` view state sets only
    /// `keys`, the keys its page names; and each id in `unchanged_secrets`
    /// names a `secret` field of the form, once. Battery clause 53.
    ///
    /// # Errors
    ///
    /// The first form or field that breaks it, in words.
    pub fn check_form_proposals(&self, keys: &[String]) -> Result<(), String> {
        let mut n = 0;
        for block in self.every_block() {
            let Block::Form {
                title,
                fields,
                proposal,
                ..
            } = block
            else {
                continue;
            };
            n += 1;
            let form = form_name(title.as_deref(), n);
            for field in fields {
                let id = &field.id;
                if field.kind.has_proposed() {
                    if field.read_only {
                        return Err(format!(
                            "read-only field {id:?} of form {form} carries a proposed value: a read-only \
                             field is never edited"
                        ));
                    }
                    if proposal.is_none() {
                        return Err(format!(
                            "field {id:?} of form {form} carries a proposed value, and form {form} has no \
                             `proposal`: say where the proposed values come from"
                        ));
                    }
                }
                match &field.kind {
                    FormKind::Choice {
                        options,
                        proposed: Some(proposed),
                        ..
                    } if !options.iter().any(|option| option.value == *proposed) => {
                        return Err(format!(
                            "choice {id:?} of form {form} proposes {proposed:?}, which is none of its \
                             options' values"
                        ));
                    }
                    FormKind::Number {
                        proposed: Some(proposed),
                        ..
                    } => {
                        let number = proposed.trim();
                        if !number.is_empty() && !number.parse::<f64>().is_ok_and(f64::is_finite) {
                            return Err(format!(
                                "number {id:?} of form {form} proposes {proposed:?}, which is no number: \
                                 hand an empty value for none"
                            ));
                        }
                    }
                    _ => {}
                }
            }
            let Some(proposal) = proposal else {
                continue;
            };
            if proposal.from.trim().is_empty() {
                return Err(format!(
                    "proposal of form {form} has a blank `from`: say where the proposed values come from"
                ));
            }
            if let Some(key) = proposal
                .dismiss
                .iter()
                .flat_map(|state| state.keys())
                .find(|key| !keys.contains(key))
            {
                return Err(format!(
                    "proposal of form {form} has a `dismiss` state that sets key {key:?}, which its page \
                     does not name in `state_keys` ({keys:?})"
                ));
            }
            let mut seen_secrets: Vec<&str> = Vec::new();
            for secret_id in &proposal.unchanged_secrets {
                if secret_id.trim().is_empty() {
                    return Err(format!(
                        "proposal of form {form} lists a blank field id in `unchanged_secrets`"
                    ));
                }
                if seen_secrets.contains(&secret_id.as_str()) {
                    return Err(format!(
                        "proposal of form {form} lists secret {secret_id:?} twice in `unchanged_secrets`"
                    ));
                }
                seen_secrets.push(secret_id.as_str());
                match fields.iter().find(|field| field.id == *secret_id) {
                    Some(field) if matches!(field.kind, FormKind::Secret { .. }) => {}
                    Some(_) => {
                        return Err(format!(
                            "proposal of form {form} lists {secret_id:?} in `unchanged_secrets`, which is \
                             not a `secret` field"
                        ));
                    }
                    None => {
                        return Err(format!(
                            "proposal of form {form} lists {secret_id:?} in `unchanged_secrets`, which is \
                             no field of the form"
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether the view holds to direct only, the ask and the address after
    /// (spec #2879, #2882, `knobas:adapter@1.16.0`): a form's *Save* that
    /// asks has words to ask with, and its address after sets only `keys`,
    /// the keys its page names; and no button the shell queues (on the
    /// toolbar, an actions block, a page head, a note, a problem block or a
    /// table row) offers a source action `direct` declares direct only,
    /// since such an action is never queued: only a form's *Save* sends it.
    /// Battery clause 49.
    ///
    /// # Errors
    ///
    /// The first form or button that breaks it, in words.
    pub fn check_direct_only(
        &self,
        direct: &[crate::direct::DirectDecl],
        keys: &[String],
    ) -> Result<(), String> {
        fn only<'a>(
            direct: &[crate::direct::DirectDecl],
            action: &'a ViewAction,
        ) -> Option<&'a String> {
            (action.write_op == crate::SOURCE_ACTION)
                .then(|| action.values.get(crate::SOURCE_ACTION_ID))
                .flatten()
                .filter(|id| direct.iter().any(|decl| decl.only && decl.id == **id))
        }
        let queued = |place: &str, actions: &[ViewAction]| {
            actions.iter().find_map(|action| only(direct, action)).map_or(Ok(()), |id| {
                Err(format!(
                    "{place} offers source action {id:?}, which the descriptor declares direct only: such an \
                     action is never queued, so only a form's save sends it"
                ))
            })
        };
        queued("the toolbar", &self.actions)?;
        let mut n = 0;
        for block in self.every_block() {
            match block {
                Block::Actions { actions } => queued("an actions block", actions)?,
                Block::PageHead { actions, .. } => queued("the page head", actions)?,
                Block::Note { actions, .. } => queued("a note", actions)?,
                Block::Problem { actions, .. } => queued("a problem block", actions)?,
                Block::Table { rows, .. } => {
                    for row in rows {
                        queued(&format!("row {:?}", row.key), &row.actions)?;
                    }
                }
                Block::Form {
                    title, save, after, ..
                } => {
                    n += 1;
                    let form = form_name(title.as_deref(), n);
                    if save.ask.as_ref().is_some_and(|ask| ask.trim().is_empty()) {
                        return Err(format!(
                            "the save of form {form} has an ask with no words: leave it out to ask nothing"
                        ));
                    }
                    if let Some(key) = after
                        .iter()
                        .flat_map(|state| state.keys())
                        .find(|key| !keys.contains(key))
                    {
                        return Err(format!(
                            "form {form} names an address after that sets key {key:?}, which its page does \
                             not name in `state_keys` ({keys:?})"
                        ));
                    }
                }
                // No wildcard arm, as in `check_bulk`: a block that comes to
                // carry an action is a decision here.
                Block::Settings { .. }
                | Block::Diff { .. }
                | Block::Facts { .. }
                | Block::Text { .. }
                | Block::Entities { .. }
                | Block::Log { .. }
                | Block::Tree { .. }
                | Block::File { .. }
                | Block::Filters { .. }
                | Block::Columns { .. }
                | Block::Stack { .. }
                | Block::SidePanel { .. }
                | Block::Steps { .. }
                | Block::Timeline { .. }
                | Block::FileList { .. }
                | Block::ValuesByStep { .. }
                | Block::Picture { .. }
                | Block::CallTree { .. }
                | Block::Panel { .. }
                | Block::Lead { .. }
                | Block::Links { .. } => {}
            }
        }
        Ok(())
    }

    /// Whether only the view's table rows carry a bulk-able action (spec
    /// #2784, #2799): [`ViewAction::bulk`] picks rows to act on together, so
    /// on the toolbar, an actions block, a page head, a note or a problem
    /// block (#2793) it means nothing. Battery clause 35.
    ///
    /// # Errors
    ///
    /// The first action marked bulk-able outside a table row, in words.
    pub fn check_bulk(&self) -> Result<(), String> {
        let outside = |place: &str, actions: &[ViewAction]| {
            actions.iter().find(|action| action.bulk).map(|action| {
                format!(
                    "{place}'s action {:?} is marked bulk-able: only a table row's action is",
                    action.label
                )
            })
        };
        if let Some(error) = outside("the toolbar", &self.actions) {
            return Err(error);
        }
        for block in self.every_block() {
            // No wildcard arm, as in `refuse_writes`: a block that comes to
            // carry an action is a decision here.
            let found = match block {
                Block::Actions { actions } => outside("an actions block", actions),
                Block::PageHead { actions, .. } => outside("the page head", actions),
                Block::Note { actions, .. } => outside("a note", actions),
                Block::Problem { actions, .. } => outside("a problem block", actions),
                Block::Table { .. }
                | Block::Settings { .. }
                | Block::Diff { .. }
                | Block::Facts { .. }
                | Block::Text { .. }
                | Block::Entities { .. }
                | Block::Log { .. }
                | Block::Tree { .. }
                | Block::File { .. }
                | Block::Filters { .. }
                | Block::Columns { .. }
                | Block::Stack { .. }
                | Block::SidePanel { .. }
                | Block::Steps { .. }
                | Block::Timeline { .. }
                | Block::FileList { .. }
                | Block::ValuesByStep { .. }
                | Block::Picture { .. }
                // Its save and test are no `ViewAction`s: none is bulk-able.
                | Block::Form { .. }
                | Block::CallTree { .. }
                | Block::Panel { .. }
                | Block::Lead { .. }
                | Block::Links { .. } => None
            };
            if let Some(error) = found {
                return Err(error);
            }
        }
        Ok(())
    }

    /// Whether every action that names its items ([`ViewAction::items`],
    /// spec #2784, #2801) is one: it stands off a table row, since a row's
    /// action acts on its row; it is not bulk-able, since it acts on the
    /// items it names, not on picked rows; it names no `entity`, which would
    /// be a second target; and it names each item once, none blank, since
    /// the shell writes once for each. Battery clause 39.
    ///
    /// # Errors
    ///
    /// The first action that breaks one of these, in words.
    pub fn check_named_items(&self) -> Result<(), String> {
        let named = |place: &str, actions: &[ViewAction]| -> Result<(), String> {
            for action in actions.iter().filter(|action| !action.items.is_empty()) {
                let said = format!("{place}'s action {:?} names its items", action.label);
                if action.bulk {
                    return Err(format!(
                        "{said} and is marked bulk-able: it acts on the items it names, not on picked rows"
                    ));
                }
                if let Some(entity) = &action.entity {
                    return Err(format!(
                        "{said} and the entity {entity:?}: the items are what it targets"
                    ));
                }
                let mut seen = std::collections::HashSet::new();
                if let Some(item) = action
                    .items
                    .iter()
                    .find(|item| item.trim().is_empty() || !seen.insert(item.as_str()))
                {
                    return Err(format!(
                        "{said}, one of them {item:?} blank or named twice: it writes once to each"
                    ));
                }
            }
            Ok(())
        };
        named("the toolbar", &self.actions)?;
        for block in self.every_block() {
            // No wildcard arm, as in `refuse_writes`: a block that comes to
            // carry an action is a decision here.
            match block {
                Block::Table { rows, .. } => {
                    let row = rows.iter().find_map(|row| {
                        let action = row.actions.iter().find(|action| !action.items.is_empty())?;
                        Some((row, action))
                    });
                    if let Some((row, action)) = row {
                        return Err(format!(
                            "row {:?}'s action {:?} names its items: a row's action acts on its row",
                            row.key, action.label
                        ));
                    }
                }
                Block::Actions { actions } => named("an actions block", actions)?,
                Block::PageHead { actions, .. } => named("the page head", actions)?,
                Block::Note { actions, .. } => named("a note", actions)?,
                Block::Problem { actions, .. } => named("a problem block", actions)?,
                Block::Settings { .. }
                | Block::Diff { .. }
                | Block::Facts { .. }
                | Block::Text { .. }
                | Block::Entities { .. }
                | Block::Log { .. }
                | Block::Tree { .. }
                | Block::File { .. }
                | Block::Filters { .. }
                | Block::Columns { .. }
                | Block::Stack { .. }
                | Block::SidePanel { .. }
                | Block::Steps { .. }
                | Block::Timeline { .. }
                | Block::FileList { .. }
                | Block::ValuesByStep { .. }
                | Block::Picture { .. }
                // Its save targets the form's own target, and names no items.
                | Block::Form { .. }
                | Block::CallTree { .. }
                | Block::Panel { .. }
                | Block::Lead { .. }
                | Block::Links { .. } => {}
            }
        }
        Ok(())
    }

    /// Whether every search of the view's [`Block::Filters`], those an
    /// arrangement holds too, that offers a choice of field
    /// ([`SearchField`], #2824) offers one that works: on a key of `keys`,
    /// the view state its page names (a key the page does not name is
    /// dropped from the address, so the choice changes nothing), and not
    /// the search's own key, which holds the words typed; with at least one
    /// option, each worded, and no two setting the same value (`null`, the
    /// key unset, included), since the shell shows the option whose value
    /// the address holds. A blank value is refused too: it reads as the key
    /// unset. Beside a list narrowed as the reader types (#2974): one search,
    /// whose own key the page does not name (the words are knobas', read by
    /// no one), and its way on, `ask`, worded and on a key the page names
    /// apart from the search's and its field's, which a field stands beside;
    /// and an `ask` nowhere else. Battery clause 41.
    ///
    /// # Errors
    ///
    /// The first choice that breaks one of these, in words.
    pub fn check_search_fields(&self, keys: &[String]) -> Result<(), String> {
        let narrowed = self.narrowed_locally();
        let searches = self
            .every_block()
            .into_iter()
            .filter_map(|block| match block {
                Block::Filters {
                    search: Some(search),
                    ..
                } => Some(search),
                _ => None,
            })
            .collect::<Vec<_>>();
        if narrowed && searches.len() > 1 {
            return Err(format!(
                "the view has {} searches beside a list narrowed as the reader types: give it one",
                searches.len()
            ));
        }
        for search in searches {
            check_ask(search, keys, narrowed)?;
            let Some(field) = &search.field else {
                continue;
            };
            let said = format!("the search {:?}", search.label);
            if field.key == search.key {
                return Err(format!(
                    "{said} chooses its field on its own key {:?}: that key holds the words typed",
                    field.key
                ));
            }
            if !keys.contains(&field.key) {
                return Err(format!(
                    "{said} chooses its field on key {:?}, which its page does not name in \
                     `state_keys` ({keys:?})",
                    field.key
                ));
            }
            if field.options.is_empty() {
                return Err(format!("{said}'s choice of field has no option"));
            }
            let mut seen = Vec::new();
            for (at, option) in field.options.iter().enumerate() {
                if option.label.trim().is_empty() {
                    return Err(format!("{said}'s field option {at} has no words"));
                }
                let value = option.value.as_deref();
                if value.is_some_and(|value| value.trim().is_empty()) {
                    return Err(format!(
                        "{said}'s field option {:?} sets a blank value: `null` is the key unset",
                        option.label
                    ));
                }
                if seen.contains(&value) {
                    let shown =
                        value.map_or_else(|| "null".to_owned(), |value| format!("{value:?}"));
                    return Err(format!(
                        "{said}'s field option {:?} sets the value {shown}, as an option before it does",
                        option.label
                    ));
                }
                seen.push(value);
            }
        }
        Ok(())
    }

    /// Calls `f` on every block of every section, as
    /// [`SourceView::every_block`] lists them.
    pub fn each_block_mut(&mut self, mut f: impl FnMut(&mut Block)) {
        for block in self.sections.iter_mut().flat_map(|s| &mut s.blocks) {
            block.each_block_mut(&mut f);
        }
    }
}

/// How a check names a form: by its title, quoted, else by its place among the
/// view's forms, counted from 1.
fn form_name(title: Option<&str>, n: usize) -> String {
    title.map_or_else(|| n.to_string(), |t| format!("{t:?}"))
}

/// One tab of a view.
///
/// A **deferred** section is expensive to read -- a pull request's files, a
/// build's log. The whole-view read carries its `id`, `title` and `count` with
/// `blocks` empty; the shell reads its blocks when the reader first opens the
/// tab, by calling `view` again with the section's `id` (ADR-0020 rule 3).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ViewSection {
    /// Stable within one kind's view (`"overview"`, `"diff"`): what a deferred
    /// read names. Unique within one view.
    pub id: String,
    /// The tab's label, in the reader's language (`"Diff"`).
    pub title: String,
    /// What the tab counts, drawn beside its title -- files changed, failed
    /// tests. `None` draws no count.
    pub count: Option<u64>,
    /// Whether `blocks` is read on first open rather than with the view.
    pub deferred: bool,
    pub blocks: Vec<Block>,
}

/// How a source names the sections of a tree by their path (#2298): what a
/// link to a file several directories deep reads before any listing has
/// named its sections (#2244). The id of a directory below the top is `dir`
/// followed by its path from the top (`src/lib`), a file's `file` followed
/// by its path (`src/lib.rs`); the top is the tab's own section.
///
/// Declared by the adapter for each kind whose view draws a tree, and carried
/// to the shell on the entity's detail, so the shell builds an id only from
/// the source's own words and never takes one apart (ADR-0020 rule 3). Only a
/// prefetch: the section a listing names is the one the shell keeps, and an
/// id the source refuses goes unheard.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct TreeSections {
    /// What a directory's path follows in its section id (Gitea: `files:`).
    pub dir: String,
    /// What a file's path follows in its section id (Gitea: `file:`).
    pub file: String,
}

/// [`TreeSections`] as a descriptor declares them, with the kinds whose view
/// draws the tree: the descriptor's `tree_sections` (#2676, spec #2638),
/// how an external adapter, which has no row in the app's adapter table,
/// says how a deep link finds a file's section by its path. JSON:
/// `{"kinds": ["repo", "branch"], "dir": "files:", "file": "file:"}`.
/// [`check_tree_sections`] holds it to its rules (contract battery clause
/// 22).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeclaredTreeSections {
    pub kinds: Vec<String>,
    #[serde(flatten)]
    pub sections: TreeSections,
}

impl DeclaredTreeSections {
    /// The sections of `kind`'s tree, where its view draws one.
    #[must_use]
    pub fn of(&self, kind: &str) -> Option<TreeSections> {
        self.kinds
            .iter()
            .any(|k| k == kind)
            .then(|| self.sections.clone())
    }
}

/// Hold declared tree sections to their rules: at least one kind, each one
/// of `kinds` (the descriptor's `entity_kinds`) and named once; `dir` and
/// `file` not blank and not the same, so a folder's id is never a file's.
///
/// # Errors
///
/// The first rule broken, in words.
pub fn check_tree_sections(declared: &DeclaredTreeSections, kinds: &[&str]) -> Result<(), String> {
    if declared.kinds.is_empty() {
        return Err("kinds names no kind".to_owned());
    }
    for (at, kind) in declared.kinds.iter().enumerate() {
        if !kinds.contains(&kind.as_str()) {
            return Err(format!(
                "kind {kind:?} is not one of the descriptor's entity_kinds"
            ));
        }
        if declared.kinds[..at].contains(kind) {
            return Err(format!("kind {kind:?} is named twice"));
        }
    }
    let TreeSections { dir, file } = &declared.sections;
    if dir.trim().is_empty() || file.trim().is_empty() {
        return Err("dir and file must not be blank".to_owned());
    }
    if dir == file {
        return Err(format!(
            "dir and file are both {dir:?}, so a folder's id would be a file's"
        ));
    }
    Ok(())
}

/// One typed piece of a section. The vocabulary the shell draws, and nothing
/// else.
///
/// Internally tagged (`{"type": "diff", ...}`) so the TypeScript mirror is a
/// discriminated union on `type`.
///
/// - `facts`: Label and value pairs: a commit's sha and author, a build's
///   outcome.
/// - `text`: Prose: a commit message, a pull request's description. `markdown`
///   says the source writes Markdown there, and the shell draws it with its
///   one Markdown component, sanitized (ADR-0020 rule 5, #2261); without it
///   the text is drawn as text.
/// - `entities`: A list of things, each of which may be an address (ADR-0020
///   rule 7): a commit's parents, a pull request's commits, a build's changes.
/// - `diff`: A diff, parsed by [`crate::diff`] and capped there. `truncated`
///   says the per-view cap cut it: some file after the cut carries its counts
///   and no lines.
///
///   `commentable` says the reader may write line comments on it (issue #709):
///   a pull request's diff, while a review can still be given. The shell keeps
///   what the reader writes as pending comments of the entity the view is of,
///   and they go with the toolbar actions that take them
///   ([`ViewAction::line_comments`]). `None` -- a commit's diff, a closed pull
///   request's -- draws no way to comment. Absent on the wire reads as `None`.
/// - `log`: Plain text with meaningful lines, drawn monospace: a build log's
///   tail. `truncated` says this is the end of something longer.
/// - `settings`: Named values a reader may be allowed to change (ADR-0020 rule
///   4): a build configuration's parameters. `entity` is what an edit targets
///   and `write_op` is the [`WriteOp`](crate::WriteOp) identifier that changes
///   a value; a view never writes.
/// - `actions`: Writes a reader can start from this section, one button each
///   (issue #667, ADR-0020 rule 4). An action of the whole entity belongs in
///   [`SourceView::actions`], the toolbar (issue #702); this block is for one
///   that belongs to one section, and never repeats a toolbar action.
///
///   Whether an action can be taken is the source's answer, read in the adapter
///   ([`ViewAction::disabled`]); the shell never decides it by reading a fact's
///   label or the payload (ADR-0007). The shell additionally draws an action
///   only where the source's descriptor declares its `write_op`, and queues it
///   through the write queue against the entity the view is of. A view never
///   writes.
/// - `tree`: One directory of a tree of files (issue #711): a repository's at a
///   branch. `trail` leads from the tree's top to this directory; each entry
///   that can be opened names the section that opens it.
///
///   **A section a block names opens in the tab it is drawn in**: the shell
///   reads it with `view(entity, section)` as it reads a deferred tab, and
///   draws the answer in place of this block's section, under the same tab. So
///   walking a tree is one tab whose content changes, and the ids are the
///   source's own (`files:src/lib`); the shell never parses them.
///
///   `truncated` says the source's cap cut the listing (Gitea's adapter keeps
///   1,000 entries), and `url` is the directory's page at the source, where the
///   rest is.
/// - `file`: One file of a tree (issue #711), drawn monospace with line
///   numbers. `trail` leads from the tree's top to the file, the file last.
///
///   `text` is empty for a `binary` file. `truncated` says a cap cut the text
///   (the source's own: Gitea's adapter keeps 1 MB and 10,000 lines), and `url`
///   is the file's page at the source, where the rest is. `language` is a hint
///   from the file's name (`"rust"`, `"markdown"`), `None` where the source has
///   none. The shell picks how to draw a file from its name, not from this
///   hint: it highlights every file's text (#2254), and may draw a Markdown
///   file rendered, with the raw text a toggle away.
///
/// - `page_head`: The head of an address on an adapter page (spec #2719,
///   ADR-0066): its crumbs, a title with a state chip, a sub line, facts and
///   a toolbar of actions, drawn as a page's header is. The shell draws the
///   page's name and the source's before `crumbs`, so an adapter names
///   neither: each crumb is a place below the source, a [`PageCrumb`], the
///   last the address itself. `chip` is the state word drawn beside the
///   title, coloured by `tone`, as a row's is. An action queues as a
///   toolbar action does, against the item or address the view is of.
///   `tabs` are addresses ([`PageTab`], #2729): each sets one key of the
///   view state. Every string is source text, interpolated.
/// - `table`: A table of an adapter page (spec #2719, #2732): typed
///   [`TableColumn`]s, each with a [`ColumnKind`] and a typed [`Size`] for
///   its width, and [`TableRow`]s of typed [`ViewValue`]s the shell says in
///   its own words. Rows are drawn in the order given, one height each, and
///   only those in view are drawn. With no row the table draws `no_match`
///   where the adapter gave one (a filter is set), else `empty`. A view
///   that holds several names each apart by its `id` (#2773), which the
///   reads of one table's rows name.
/// - `columns`, `stack`, `side_panel`: Blocks that arrange others (spec
///   #2719, #2731; [`crate::arrange`]). `columns` puts blocks side by side,
///   each [`Column`] holding one block on a typed track ([`Size`]); `stack`
///   puts blocks under each other, which is how several stand in one column;
///   `side_panel` keeps `panel` in view, on a typed `width`, while `main`
///   scrolls beside it. None draws anything of its own, and below the width
///   the shell chooses each stacks its blocks in reading order.
/// - `note`: A line with a tone and actions (spec #2719, #2731): what asks for
///   a look, such as a gate that is closed, with the writes that answer it.
///   `tone` `None` is the neutral line; each action queues as an actions
///   block's does.
/// - `filters`: The filters of an adapter page (spec #2719, #2734): pills
///   with counts ([`FilterPill`]), a search field ([`FilterSearch`]), a
///   choice of range ([`FilterRange`]) and a note, each bound to a key of
///   the view state. A press changes the address with that key changed and
///   reads it again: the adapter answers the narrowed view. Drawn as a filter
///   bar; `/` outside a field goes to its search field. On a detail, which
///   has no view state, it draws nothing.
/// - `timeline`: What a source records of one item as it happens, entry by
///   entry (spec #2784, #2794; CONTEXT.md *timeline*): an ordered list of
///   [`TimelineEntry`]s, each an instant to the millisecond, a tone, whether
///   it heads the entries after it, a label, a text and chips that open an
///   address. The shell says the instant and draws the tone in its own way,
///   and filters the entries itself, calling nobody: *Everything*, *Steps*
///   (the headings) and *Problems* (the entries in the `err` and `warn`
///   tones, each under the heading it falls under). Read again by the
///   watch, the entries drawn keep their place and new ones join at the end.
///   At most [`TIMELINE_ENTRIES`]; past that the source sends a window of
///   them, says how many it holds in `total` and, from 1.14.0 on, where the
///   window begins in `start`, with the way to the entries before it
///   ([`EarlierLink`], #2861). An entry may name what it changed
///   ([`EntryChange`], #2860, `knobas:adapter@1.14.0` and later), a line each
///   under it. `focus` names the entry the address
///   leads to (#2810), which the shell marks and brings into view when the
///   timeline lands or `focus` changes, and shows again where its filter
///   hid it. `knobas:adapter@1.11.0` and later.
/// - `steps`: The steps bar Builds draws a run with (spec #2784, #2792): an
///   ordered list of [`Step`]s, each a name, a tone and a tip, drawn as one
///   segment each, the names fitted to the bar's width. A step that names a
///   view state is pressed to go there, the same page, source and path with
///   that view state, so the adapter decides where a step leads (an entry of
///   a trace, a tab); one that names none is not pressable. A step with
///   passes is a loop ([`StepPass`], #2865, 1.14.0): one segment with a tick
///   for each, pressed as a step is. Drawn right after
///   a page head, it is part of that head, above its tabs, as the run page's
///   bar is. One drawn from a part of a longer whole says which in `window`
///   ([`ViewWindow`], #2861, 1.14.0). `knobas:adapter@1.11.0` and later.
/// - `problem`: Builds' problem block (spec #2784, #2793): what stopped and
///   why, the one loud thing on a page. `heading` names it, drawn in the
///   error colour; `detail` is the source's own words, drawn preformatted;
///   `context` a quiet line (how many others stopped there); `actions`
///   the writes that answer it, each queued as an actions block's is.
///   `None` and empty draw none. `knobas:adapter@1.11.0` and later.
/// - `file_list`: Loose files in the order the adapter gives (spec #2838,
///   #2842, ADR-0069; CONTEXT.md *file list*), each a [`FileListEntry`]: a
///   [`LooseFile`] and a line drawn under its name. The shell draws the
///   viewer beside the picked one, reading its bytes on the press
///   ([`Source::loose_bytes`](crate::Source::loose_bytes)); the view carries
///   none of them. `pick` is the key of the view state that names the picked
///   file's key: with none set the first is picked, and that pick is not
///   written to the address; a key the list does not hold draws a line in
///   the viewer saying so. A list cut at a limit sends the first and says
///   how many there are in `total` (#2869); one whose files come from a part
///   of a longer whole says which in `window` (#2861, 1.14.0). Battery
///   clause 43.
///   `knobas:adapter@1.13.0` and later.
/// - `values_by_step`: What an item held as it went (spec #2857, #2862;
///   CONTEXT.md *values by step*): `writes` in the order they happened, each
///   a [`ValueWrite`] of one name, and the `columns` they fall in, each a
///   [`ValueColumn`] over a range of entries (a step, or one pass of a
///   loop). The shell builds three views from them, the grid (a row a name
///   and a column a column), *At a step* and *Changes*, and each name's
///   history, and asks nobody. `before` holds the values that stood before
///   the first column, under a label of their own; `focus` is the entry the
///   block opens on, and `stands` the one the item stands at. Entries are
///   counted from 0 in the item's whole record,
///   also where `window` says that the block covers part of it. The block
///   carries no entries itself. Battery clause 44. `knobas:adapter@1.14.0`
///   and later.
/// - `picture`: An image with marks on it (spec #2857, #2866; CONTEXT.md
///   *picture*), for an integration server the picture of a process model
///   with the steps a process took. `file` names the image as a
///   [`LooseFile`] that never changes, of one of [`PICTURE_TYPES`], so its
///   bytes are never in the view: the shell reads them
///   ([`Source::loose_bytes`](crate::Source::loose_bytes)) when the reader
///   opens the place that draws the block, and keeps them for the session.
///   It is drawn at the block's width, never above its own size, on a light
///   plate in either theme, each [`PictureMark`] on its box at every width.
///   An image that can't be read is a line in its place saying why. A source
///   that can't place its marks hands none, and says so in a `note` of its
///   own. For an adapter's page: an item's detail reads no bytes and says so
///   in its place. Battery clause 45. `knobas:adapter@1.14.0` and later.
/// - `form`: An entry's fields to change and one *Save* (spec #2870, #2872;
///   CONTEXT.md *form*): an optional `title`, [`FormField`]s in order, each
///   with its [`FormKind`] and the value the source holds, and the
///   [`FormAction`] *Save* queues. The shell marks each field the reader
///   changed with what it was and what it is, offers *Reset*, and disables
///   *Save* while nothing changed or a number doesn't parse. *Save* queues
///   its source action on `item`, or on the page address where the form names
///   none, with the changed fields' new values by field id, and echoes on the
///   form as a page head's write does; the queue holds it where the item
///   changed since it was read. After it lands the view is read again. Over a
///   draw from the mirror the fields are read-only and *Save* is disabled.
///   `test` is a source action sent at once for *Test* (#2874). Battery clause
///   46. `knobas:adapter@1.15.0` and later.
/// - `call_tree`: Items under the items that started them, one of them the
///   item the page shows (#2982; CONTEXT.md *call tree*), which a reader jumps
///   up and down in: each a [`CallRow`](crate::call_tree::CallRow) with a
///   chip in two parts that leads to an address of the page, a state and up
///   to two quiet values, or a line saying what isn't known. The row `here`
///   is marked and leads nowhere; the shell opens the block on it, the way
///   from the top down to it open and its own children open, and keeps what
///   the reader unfolded while they jump. A row whose children were not sent
///   says so, with their number where known, and the shell reads them when
///   it is opened ([`Source::page_branch`](crate::Source::page_branch)). At
///   most one a view. Battery clause 51. `knobas:adapter@1.17.0` and later.
/// - `panel`: One block in a box (#2972; CONTEXT.md *panel*), its heading
///   in the box on the table head's tint: `heading`, a quiet `sub` beside
///   it, a `link` at its right end that opens an address on the page, the
///   block, and a quiet `foot` under it on the same tint. It arranges its one
///   block, as a column does. Battery clause 52. `knobas:adapter@1.17.0` and
///   later.
/// - `lead`: The one sentence an item's first tab opens with (#2972), plain
///   words larger than body text and in no box. Battery clause 52.
///   `knobas:adapter@1.17.0` and later.
/// - `links`: The ways in (#2972; CONTEXT.md *links block*): a row of
///   buttons, each a [`PageLink`] to an address on the page, the first the
///   primary one. A link is no write. Battery clause 52.
///   `knobas:adapter@1.17.0` and later.
///
/// Named `ViewBlock` in the generated TypeScript (#1326), because the shell's
/// barrel already exports a time-tracking `Block`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "entity.ts", rename = "ViewBlock")]
pub enum Block {
    Facts {
        facts: Vec<Fact>,
    },
    Text {
        text: String,
        markdown: bool,
    },
    Entities {
        title: Option<String>,
        rows: Vec<ViewRow>,
    },
    Diff {
        files: Vec<DiffFile>,
        truncated: bool,
        #[serde(default)]
        commentable: Option<Commenting>,
        /// The threads on files this diff no longer holds (issue #709): each
        /// outdated, drawn in a list at the end of the diff. Absent on the
        /// wire reads as empty.
        #[serde(default)]
        gone: Vec<FileThread>,
        /// The two commits the diff is between, where the source names them
        /// (#2273, #2310): what a reader reads a file whole at, and a pull
        /// request's commits to pick from. Absent on the wire when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        range: Option<DiffRange>,
    },
    Log {
        text: String,
        truncated: bool,
    },
    Settings {
        title: Option<String>,
        entity: String,
        write_op: String,
        values: Vec<Setting>,
    },
    Actions {
        actions: Vec<ViewAction>,
    },
    Tree {
        trail: Vec<Crumb>,
        entries: Vec<TreeEntry>,
        /// The source's cap cut the listing; the rest is at `url`.
        truncated: bool,
        /// The directory's page at its source.
        url: Option<String>,
        /// The section that lists every file of the tree at the commit this
        /// listing was read at (#2311): what *Go to file* filters, named by
        /// the source so the shell builds no id. Its answer is one `Tree`
        /// whose entries are the files below the top, each `name` the whole
        /// path from the top (`src/lib.rs`), in the source's order, and
        /// `truncated` where the source or its cap stopped short. `None`
        /// where the source has no such read, and on that answer itself.
        /// Absent on the wire when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        paths: Option<String>,
        /// The whole git sha of the commit the listing was read at, where the
        /// source has one (the smoothness pass, PR #2479): what the shell
        /// holds its checkout's copy of the same tree to, read first, so a
        /// branch that moved since the mirror's sync is noticed. Compared,
        /// never parsed or sent back. `None` where the source cannot say.
        /// Absent on the wire when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        commit: Option<String>,
        /// The listing was read on its own, because the whole tree the source
        /// reads at once (the one `paths` names) was cut before this
        /// directory (the big-folder pass of PR #2479, 2026-11-13): every entry
        /// is here, and the shell says that folders past the cut are read one
        /// at a time. `None` for a listing drawn from the whole tree, and where
        /// the source reads no whole tree. Absent on the wire when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        read_alone: Option<bool>,
    },
    File {
        trail: Vec<Crumb>,
        path: String,
        /// Empty for a binary file.
        text: String,
        /// A hint from the file's name (`"rust"`, `"markdown"`); nothing is
        /// highlighted.
        language: Option<String>,
        /// The file's size in bytes, as the source reports it.
        size: u64,
        /// A cap cut the text; the rest is at `url`.
        truncated: bool,
        binary: bool,
        /// The file's page at its source.
        url: Option<String>,
        /// The file's blob sha at the ref drawn (#883): the version an edit
        /// of it is made against, `WriteOp::CommitFile`'s `base_sha`. `None`
        /// where the source has none; absent on the wire reads as `None`.
        #[serde(default)]
        sha: Option<String>,
        /// The commit the file was read at (#2256): what
        /// [`Source::file_bytes`](crate::Source::file_bytes) takes back to
        /// read this file's bytes, or a file beside it (a README's relative
        /// image), at the same commit. The source's own id, never parsed by
        /// the shell; `None` where the source has none, and the byte read
        /// then reads at the entity's moving reference. Absent on the wire
        /// reads as `None`.
        #[serde(default)]
        commit: Option<String>,
    },
    PageHead {
        /// The places from the source down to this address, top first; the
        /// shell draws the page's and the source's name before them. Empty
        /// draws those two alone.
        crumbs: Vec<PageCrumb>,
        title: String,
        /// The item's keys (#2972, `knobas:adapter@1.17.0` and later), such as
        /// a process's business keys: drawn as one row of chips that wraps,
        /// under the title and before `sub`, each its name quiet and its value
        /// strong, an empty value said *empty*. At most
        /// [`PAIRS_MOST`](crate::table::PAIRS_MOST), each name not blank and
        /// apart (battery clause 52). A key text that cannot be cut into pairs
        /// is one pair, the source's word for it as its name. A component
        /// built against an earlier minor has it dropped by the host. Left out
        /// when empty.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<Pair>>", optional)]
        keys: Vec<Pair>,
        /// The state word drawn as a chip beside the title. `None` draws none.
        chip: Option<String>,
        /// The chip's colour; `None` draws the neutral chip.
        tone: Option<Tone>,
        /// The quiet line under the title. `None` draws none.
        sub: Option<String>,
        /// Label and value pairs, drawn as a facts block draws them.
        #[serde(default)]
        facts: Vec<Fact>,
        /// The toolbar, as [`SourceView::actions`] is a detail's.
        #[serde(default)]
        actions: Vec<ViewAction>,
        /// The page's tabs (#2729), each an address: the same page, source
        /// and path with one key of the view state set to one value. The
        /// shell draws the tab whose value the address holds as the open one,
        /// and a press changes the address and reads. Left out when empty.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<PageTab>>", optional)]
        tabs: Vec<PageTab>,
        /// A pace of the view's own (#2743, ADR-0067): while this view is
        /// shown the watch reads it at this pace, over the reader's choice
        /// and the source's default, and the *Live* control says so. A
        /// running thing followed closely names `2s`; a form names `1m` or
        /// `press`. Left out when unset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pace: Option<crate::page::Pace>,
    },
    Table {
        /// Which table of the view this is (#2773): what a read by key
        /// ([`Source::page_rows`](crate::Source::page_rows)) and a read past
        /// the mirror ([`Source::page_older`](crate::Source::page_older))
        /// name, so the adapter answers for this table and the shell lands
        /// the rows in it. Empty, the default, for a view's one table; with
        /// several, every table but one names itself, each apart from the
        /// others ([`SourceView::check_tables`]). Left out when empty.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        #[ts(as = "Option<String>", optional)]
        id: String,
        columns: Vec<TableColumn>,
        /// In the order the adapter lists them; the shell keeps it.
        rows: Vec<TableRow>,
        /// The line drawn when there is no row and no filter is set: what
        /// the scope holds is nothing.
        empty: String,
        /// The line drawn when there is no row because the filter the reader
        /// set matched nothing. `None` while no filter is set, and `empty`
        /// is drawn. Absent on the wire reads as `None`.
        #[serde(default)]
        no_match: Option<String>,
        /// The rows past what the mirror keeps are read from the source as
        /// the reader reaches the table's end (#2747), on an adapter page.
        /// `None`, the default, is a table whose rows are all its answer's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        older: Option<TableOlder>,
        /// How many rows the source holds for the view state handed, where it
        /// holds more than it sent (#2974, `knobas:adapter@1.17.0` and
        /// later): a narrowed table's foot says *The server holds about
        /// 3,000.* Not below the rows sent (battery clause 48). Left out when
        /// `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        total: Option<u64>,
    },
    Filters {
        /// In the order drawn; pills of one key draw as one group.
        #[serde(default)]
        pills: Vec<FilterPill>,
        #[serde(default)]
        search: Option<FilterSearch>,
        #[serde(default)]
        range: Option<FilterRange>,
        /// A quiet line after the filters: what the search matches, what
        /// the counts are of. `None` draws none.
        #[serde(default)]
        note: Option<String>,
    },
    Columns {
        columns: Vec<Column>,
    },
    Stack {
        blocks: Vec<Block>,
    },
    SidePanel {
        /// The panel's track; `None` is the shell's own width for a panel.
        #[serde(default)]
        width: Option<Size>,
        #[ts(as = "Block")]
        panel: Box<Block>,
        #[ts(as = "Block")]
        main: Box<Block>,
    },
    Note {
        text: String,
        #[serde(default)]
        tone: Option<Tone>,
        #[serde(default)]
        actions: Vec<ViewAction>,
    },
    Timeline {
        /// Oldest first, at most [`TIMELINE_ENTRIES`] (battery clause 38).
        entries: Vec<TimelineEntry>,
        /// How many entries the source holds, where it holds more than it
        /// sent: without a `start` the shell says the first are shown and how
        /// many there are.
        /// `None`, the default, is a timeline whose entries are all of it.
        /// Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        total: Option<u64>,
        /// The place in `entries` (from 0) of the entry the address leads
        /// to, which the shell brings into view and marks (#2810): a step
        /// of a [`Block::Steps`] names it in its view state, and the source
        /// answers it here. Below `entries.len()` (battery clause 38). The
        /// shell scrolls to it when the timeline lands or `focus` changes,
        /// never on a read that leaves it the same. `None`, the default, is
        /// a timeline that leads to no entry. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        focus: Option<u64>,
        /// The place in the whole (from 0) of the first entry sent, where the
        /// timeline shows a window of a longer one (spec #2857, #2861,
        /// `knobas:adapter@1.14.0` and later): with `total` the shell says
        /// *entries 27 to 526 of 527*. `focus` stays a place in `entries`.
        /// Only beside a `total` (battery clause 38). `None`, the default,
        /// leaves `total` its meaning: the first are shown. Left out when
        /// `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        start: Option<u64>,
        /// The way to the entries before the first one sent (spec #2857,
        /// #2861, `knobas:adapter@1.14.0` and later), drawn in the
        /// timeline's note. Only where `start` is past 0, and its `state`
        /// names a key (battery clause 38). Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        earlier: Option<EarlierLink>,
        /// The way back to the entries after the last one sent (spec #2857,
        /// `knobas:adapter@1.14.0` and later), such as *Read the newest*,
        /// drawn in the timeline's note after `earlier`. Only where `total`
        /// says entries stand after it (battery clause 38). Its `state` is
        /// empty where the plain address shows the newest end: the timeline
        /// is on the page's first tab, or the page has no tabs. Left out
        /// when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        later: Option<EarlierLink>,
    },
    Steps {
        /// In the order drawn, the first at the bar's start.
        steps: Vec<Step>,
        /// Which entries of the whole its steps are drawn from, where that is
        /// a part (spec #2857, #2861, `knobas:adapter@1.14.0` and later): the
        /// shell says so at the bar's start. `None`, the default, is a bar of
        /// every step taken. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        window: Option<ViewWindow>,
    },
    Problem {
        /// Not blank (battery clause 37).
        heading: String,
        /// Absent on the wire reads as `None`.
        #[serde(default)]
        detail: Option<String>,
        /// Absent on the wire reads as `None`.
        #[serde(default)]
        context: Option<String>,
        #[serde(default)]
        actions: Vec<ViewAction>,
        /// Links drawn beside its actions (spec #2838, #2847, interface
        /// 1.13.0): each opens an address on the same page and source, such
        /// as the message the failed step read. A link is no write: it reads
        /// nothing until pressed and stays enabled over a draw from the
        /// mirror. Absent on the wire reads as empty, and left out when
        /// empty, so a problem block without links is as it was. Worded, and
        /// naming only keys its page names (battery clause 37).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<PageLink>>", optional)]
        links: Vec<PageLink>,
    },
    FileList {
        /// In the adapter's order, the first picked where `pick` names none.
        files: Vec<FileListEntry>,
        /// The view-state key that holds the picked file's key: one its page
        /// names ([`RolePage::state_keys`](crate::role::RolePage::state_keys),
        /// battery clause 43).
        pick: String,
        /// Where set, the list is drawn short, without the viewer (spec
        /// #2838, #2847: a transfer's *Overview*), and a row opens the
        /// address on the same page and path with this view state and `pick`
        /// set to its file's key: the tab that draws the list whole. Every key
        /// it names is one the page names (battery clause 43). `None`, the
        /// default, is the list with its viewer. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "Record<string, string[]>")]
        opens: Option<crate::page::ViewState>,
        /// How many loose files the source holds, where it holds more than
        /// it sent (spec #2838, story 16, #2869): the list is cut at a limit,
        /// and the shell says the first are shown and how many there are, as
        /// a [`Block::Timeline`]'s `total` does. Past `files.len()` (battery
        /// clause 43). `None`, the default, is a list that is all of them.
        /// Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        total: Option<u64>,
        /// Which entries of a longer whole, such as a trace, the files come
        /// from, where that is a part (spec #2857, #2861,
        /// `knobas:adapter@1.14.0` and later): the shell says which under the
        /// rows, where `total` would say the first are shown. `None`, the
        /// default, is a list drawn from the whole. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        window: Option<ViewWindow>,
    },
    ValuesByStep {
        /// The view the block is drawn in, which the reader can't switch
        /// (spec #2939, #2942, `knobas:adapter@1.16.0` and later): one of
        /// [`VALUES_VIEWS`], [`STEP_BY_STEP`], [`VALUES_CHANGES`] or, from
        /// 1.17.0, [`VALUES_LIVES`] (#2972) (battery clause 44). A component
        /// built against an earlier minor that names `lives` has it dropped
        /// by the host. `None`, the default, offers the reader the grid, *At
        /// a step* and *Changes*, as before. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        view: Option<String>,
        /// The view-state key that holds the open step in *Step by step*
        /// (spec #2939, #2942, 1.16.0): its first entry in the whole record,
        /// such as `9`. An open pass (#2946) is its loop's first entry, `/`
        /// and the pass's first entry, such as `9/27`; a loop of one pass is
        /// its loop's entry alone. knobas writes it on a press and reads
        /// nothing for it: the adapter reads the part before any `/` as it
        /// reads an `entry`, to answer the window that holds that entry. One
        /// of the keys the page names (battery clause 44). `None`, the
        /// default, opens no step. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pick: Option<String>,
        /// The view-state key that names a value to open in the value dialog
        /// from a link outside the block (#2973, `knobas:adapter@1.17.0` and
        /// later), such as *The error it carried* on *Overview* (#2972): the
        /// value's name, opened at the step `pick` names where it holds a
        /// write of it, else its latest write. One of the keys the page names,
        /// apart from `pick` (battery clause 44). Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        open: Option<String>,
        /// In the order of their `first`, and apart: no entry in the runs of
        /// two (battery clause 44). A column's runs (#2964) may lie between
        /// another's, where two paths of the item ran at once.
        columns: Vec<ValueColumn>,
        /// In the order they happened, each in a column's range, one of its
        /// runs (#2964), or before the first one (battery clause 44).
        writes: Vec<ValueWrite>,
        /// The values that stood before the first column, such as those the
        /// item started with. `None`, the default, draws no such column. Left
        /// out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        before: Option<ValuesBefore>,
        /// The entry the block opens on: the one the address names, where
        /// the adapter reads one from it, else the one the item stands or
        /// stopped at, or the newest the block covers where its `window`
        /// leaves that one out. Counted from 0 in the item's whole record, unlike a
        /// [`Block::Timeline`]'s `focus`, which is a place among that block's
        /// own entries. It falls in a column, and is absent only where the
        /// block has none (battery clause 44). Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        focus: Option<u64>,
        /// The entry the item stands at: where a stopped one stopped, the
        /// newest one of a running item, whatever the block opens on. Its
        /// column is drawn in its tone in the grid and marked in *At a step*.
        /// Counted from 0 in the item's whole record, unlike a
        /// [`Block::Timeline`]'s `focus`. It falls in a column, or among the
        /// entries of the whole that `window` leaves out, and then no column
        /// is drawn so (battery clause 44): an entry the item stands at has a
        /// column, though it wrote nothing. `None`, the default, is an item
        /// that stands at `focus`, or a block without columns. Left out when
        /// `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        stands: Option<u64>,
        /// Which of the item's entries the block covers, where it is not all
        /// of them: the shell says so. Every column and write lies in it
        /// (battery clause 44). `None`, the default, is a block that covers
        /// them all. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        window: Option<ViewWindow>,
        /// The way to the entries before the window (#2959,
        /// `knobas:adapter@1.17.0` and later), as a [`Block::Timeline`]'s
        /// `earlier`: drawn after the words that say the window. Only beside
        /// a `window` whose `first` is past 0, and its `state` names a key
        /// (battery clause 44). A component built against an earlier minor
        /// has it dropped by the host. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        earlier: Option<EarlierLink>,
        /// The way back to the newest entries (#2959, 1.17.0), as a
        /// [`Block::Timeline`]'s `later`, drawn after `earlier`. Only beside
        /// a `window` that ends before the last entry (battery clause 44).
        /// Its `state` is empty where the plain address shows the newest
        /// end. A component built against an earlier minor has it dropped
        /// by the host. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        later: Option<EarlierLink>,
        /// Names of the item's keys (spec #2939, #2944, 1.16.0): *Step by
        /// step*'s panel tags each *key*. Each named once and not blank
        /// (battery clause 44). Left out when empty.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<String>>", optional)]
        keys: Vec<String>,
        /// Names the item declares and nothing has written yet (1.16.0): the
        /// panel lists each as *not set yet* until a write sets it. A
        /// parameter is never one. Each named once and not blank (clause 44).
        /// Left out when empty.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<String>>", optional)]
        unset: Vec<String>,
        /// The source's own word for the item's values, as a heading reads,
        /// such as `Process variables` (#2976, 1.17.0): *Step by step*'s
        /// panel, its switch and *Changes*' choice of writes say it in place
        /// of *Values of the transfer*. The groups of a step keep the kind's
        /// word (*Set in the transfer*). Not blank, at most
        /// [`VALUES_WORD_MOST`] characters (battery clause 44). Left out when
        /// `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        values: Option<String>,
    },
    Picture {
        /// The image, of one of [`PICTURE_TYPES`] and never changing. Its
        /// key names this one image wherever the source names it: knobas
        /// keeps the bytes by the key for the session, whatever address
        /// asked for them (battery clause 45).
        file: LooseFile,
        /// The image's own width in pixels where known, with `height`,
        /// which the marks' boxes lie within; by the two the shell keeps the
        /// picture's room before the bytes are there. One without the other
        /// is refused (battery clause 45). Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        width: Option<u32>,
        /// Its height, with `width`. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        height: Option<u32>,
        /// Drawn in order, a later one over an earlier. Absent on the wire
        /// reads as empty; left out when empty: the picture alone.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<PictureMark>>", optional)]
        marks: Vec<PictureMark>,
        /// The words of the button that opens it as a dialog, such as
        /// *Model* (spec #2939, #2949, `knobas:adapter@1.16.0` and later).
        /// Such a picture is drawn only as the dialog, never inline: knobas
        /// draws the button in the page head and binds `M` while the view
        /// holds one. Not blank (battery clause 45). A component built
        /// against an earlier minor has it dropped by the host, and its
        /// picture is drawn inline. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        dialog: Option<String>,
        /// The dialog's heading, where it says more than its button, such as
        /// *The model, version 12* (#2976, 1.17.0): the shell composes none.
        /// Only beside `dialog`, and not blank (battery clause 45). `None`
        /// heads the dialog with `dialog`'s words. Dropped with `dialog` from
        /// a component built against an earlier minor. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        heading: Option<String>,
    },
    Form {
        /// The item *Save* targets, as an entity id. `None`, the default, is
        /// the page address the form is drawn on, as a source action pressed
        /// there targets it. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        item: Option<String>,
        /// Drawn over the fields. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        title: Option<String>,
        /// In the order drawn, each id apart (battery clause 46).
        fields: Vec<FormField>,
        /// The source action *Save* queues, one the descriptor declares
        /// (battery clause 46).
        save: FormAction,
        /// The source action *Test* sends (#2874). `None`, the default, draws
        /// no *Test*. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        test: Option<FormAction>,
        /// The **address after** (spec #2879, #2882, `knobas:adapter@1.16.0`
        /// and later): a view state on the page and path the form is drawn
        /// on, which the shell opens once a *Save* sent as a direct write is
        /// done, such as `{}` for a page's first tab. Sets only keys the page
        /// names (battery clause 49). `None`, the default, keeps the form,
        /// read again. A component built against an earlier minor has it
        /// dropped by the host. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        after: Option<crate::page::ViewState>,
        /// Where the form's proposed values come from (#3019,
        /// `knobas:adapter@1.18.0` and later): drawn over the form with
        /// *Nothing is saved yet.* and *Dismiss*. Required whenever any field
        /// carries `proposed` (battery clause 53). A component built against an
        /// earlier minor has `proposal` and every field's `proposed` dropped by
        /// the host. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        proposal: Option<FormProposal>,
    },
    CallTree {
        /// The tops, in the source's order, each with the rows it started
        /// (battery clause 51).
        rows: Vec<crate::call_tree::CallRow>,
    },
    Panel {
        /// Not blank, at most [`PANEL_HEADING_MOST`] characters (battery
        /// clause 52).
        heading: String,
        /// A quiet line beside the heading, such as *a row opens the step in
        /// the trace*. Not blank. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        sub: Option<String>,
        /// Words at the heading's right end that open an address on the same
        /// page and source, such as *every write*: worded, naming only keys
        /// its page names (battery clause 52). `None`, where the block is the
        /// inline copy of the view's dialog picture (one file `key`), draws
        /// the shell's *Larger*, which opens the dialog. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        link: Option<PageLink>,
        /// A quiet line under the block, such as *The first 8 of 21, in the
        /// order they were written.* Not blank. Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        foot: Option<String>,
        /// Any block but a page head or a panel, a stack for several; no
        /// panel stands inside it at any depth (battery clause 52).
        #[ts(as = "Block")]
        block: Box<Block>,
    },
    Lead {
        /// Not blank, at most [`LEAD_MOST`] characters (battery clause 52).
        /// Plain words with no mark before them: the head's state chip and
        /// steps bar say how it stands (ruled 2026-12-15).
        text: String,
    },
    Links {
        /// One to [`LINKS_MOST`], each worded and naming only keys its page
        /// names (battery clause 52); the first is drawn as the primary.
        links: Vec<PageLink>,
    },
}

/// The most characters of a [`Block::Panel`]'s heading (#2972): a heading,
/// never a sentence.
pub const PANEL_HEADING_MOST: usize = 80;

/// The most characters of a [`Block::Lead`] (#2972): one or two sentences.
pub const LEAD_MOST: usize = 300;

/// The most links of a [`Block::Links`] (#2972): the ways into an item, a
/// failed one's problem links among them.
pub const LINKS_MOST: usize = 8;

impl Block {
    /// The blocks this one arranges, in reading order: a column's each, a
    /// stack's, a side panel's panel then its main block, and a panel
    /// block's one (#2972). Empty for every
    /// block that arranges none.
    #[must_use]
    pub fn arranged(&self) -> Vec<&Block> {
        match self {
            Block::Columns { columns } => columns.iter().map(|c| &*c.block).collect(),
            Block::Stack { blocks } => blocks.iter().collect(),
            Block::SidePanel { panel, main, .. } => vec![&**panel, &**main],
            Block::Panel { block, .. } => vec![&**block],
            // No wildcard arm (#2773): a block that comes to arrange others
            // is a decision here, not one every walk silently skips.
            Block::Facts { .. }
            | Block::Text { .. }
            | Block::Entities { .. }
            | Block::Diff { .. }
            | Block::Log { .. }
            | Block::Settings { .. }
            | Block::Actions { .. }
            | Block::Tree { .. }
            | Block::File { .. }
            | Block::PageHead { .. }
            | Block::Table { .. }
            | Block::Filters { .. }
            | Block::Note { .. }
            | Block::Timeline { .. }
            | Block::Steps { .. }
            | Block::Problem { .. }
            | Block::FileList { .. }
            | Block::ValuesByStep { .. }
            | Block::Picture { .. }
            | Block::Form { .. }
            | Block::CallTree { .. }
            | Block::Lead { .. }
            | Block::Links { .. } => Vec::new(),
        }
    }

    /// [`Block::arranged`], to change.
    pub fn arranged_mut(&mut self) -> Vec<&mut Block> {
        match self {
            Block::Columns { columns } => columns.iter_mut().map(|c| &mut *c.block).collect(),
            Block::Stack { blocks } => blocks.iter_mut().collect(),
            Block::SidePanel { panel, main, .. } => vec![&mut **panel, &mut **main],
            Block::Panel { block, .. } => vec![&mut **block],
            // No wildcard arm (#2773): a block that comes to arrange others
            // is a decision here, not one every walk silently skips.
            Block::Facts { .. }
            | Block::Text { .. }
            | Block::Entities { .. }
            | Block::Diff { .. }
            | Block::Log { .. }
            | Block::Settings { .. }
            | Block::Actions { .. }
            | Block::Tree { .. }
            | Block::File { .. }
            | Block::PageHead { .. }
            | Block::Table { .. }
            | Block::Filters { .. }
            | Block::Note { .. }
            | Block::Timeline { .. }
            | Block::Steps { .. }
            | Block::Problem { .. }
            | Block::FileList { .. }
            | Block::ValuesByStep { .. }
            | Block::Picture { .. }
            | Block::Form { .. }
            | Block::CallTree { .. }
            | Block::Lead { .. }
            | Block::Links { .. } => Vec::new(),
        }
    }

    /// This block and every block it arranges, at any depth: each before the
    /// blocks it arranges, in reading order.
    #[must_use]
    pub fn every_block(&self) -> Vec<&Block> {
        let mut all = vec![self];
        for inner in self.arranged() {
            all.extend(inner.every_block());
        }
        all
    }

    /// Calls `f` on this block and on every block it arranges, in the order
    /// [`Block::every_block`] lists them.
    pub fn each_block_mut(&mut self, f: &mut impl FnMut(&mut Block)) {
        f(self);
        for inner in self.arranged_mut() {
            inner.each_block_mut(f);
        }
    }
}

/// One tab of a [`Block::PageHead`] (#2729): the address with view-state key
/// `key` set to `value`, or with `key` unset where `value` is `None` (the
/// tab the address opens on when it sets nothing). The key is one the page
/// names ([`RolePage::state_keys`](crate::role::RolePage::state_keys)).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct PageTab {
    pub name: String,
    pub key: String,
    #[serde(default)]
    pub value: Option<String>,
}

/// The most entries one [`Block::Timeline`] holds (spec #2784, #2794): a
/// timeline is read whole up to it, and past it the source sends a window of
/// at most this many and says in `total` how many it holds, and in `start`
/// where the window begins (#2861).
pub const TIMELINE_ENTRIES: usize = 500;

/// The way to another part of a [`Block::Timeline`] than the one it shows, the
/// one before it (`earlier`) or one after it (`later`) (spec #2857, #2861,
/// `knobas:adapter@1.14.0` and later), and from 1.17.0 of a
/// [`Block::ValuesByStep`]'s window (#2959): words, such as *Read the 500
/// before* or *Read the newest*, and the view state a press opens, on the
/// same page, source and path in place of the address's own. Every key it
/// names is one the page names
/// ([`RolePage::state_keys`](crate::role::RolePage::state_keys)), and an
/// `earlier` link names at least one; a `later` link's empty state is the
/// plain address (battery clauses 38 and 44).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct EarlierLink {
    pub label: String,
    /// Absent on the wire reads as empty; left out when empty.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[ts(type = "Record<string, string[]>", optional)]
    pub state: crate::page::ViewState,
}

/// One entry of a [`Block::Timeline`] (spec #2784, #2794). Every string is
/// source text, interpolated.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct TimelineEntry {
    /// When it happened, in RFC 3339 to the millisecond
    /// (`2026-12-01T11:59:40.250Z`); the shell says it as a clock time with
    /// its milliseconds. Never before the entry before it (battery clause
    /// 38).
    pub at: String,
    /// The entry's mark: `err` and `warn` are what the *Problems* filter
    /// keeps.
    pub tone: Tone,
    /// Whether it heads the entries after it, up to the next heading (a
    /// step's start): drawn as a heading, and what the *Steps* filter keeps.
    /// Left out when `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub heading: bool,
    /// What the entry is of, in a column of its own: the step it falls in,
    /// the part that wrote it.
    pub label: String,
    pub text: String,
    /// Addresses the entry names, each drawn as a chip after its text. Left
    /// out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<TimelineChip>>", optional)]
    pub chips: Vec<TimelineChip>,
    /// What the entry changed, in order, each drawn as a line under it (spec
    /// #2857, #2860, `knobas:adapter@1.14.0` and later): a filter that keeps
    /// the entry keeps them. One name may stand twice, where the entry wrote
    /// it twice. Left out when empty, so an entry without changes is as it
    /// was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<EntryChange>>", optional)]
    pub changes: Vec<EntryChange>,
}

/// One thing a [`TimelineEntry`] changed (spec #2857, #2860): a name and what
/// it held before and after, such as a process's variable. Drawn as *name
/// before → after*. At least one of the two values is there (battery clause
/// 38).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct EntryChange {
    /// Source text, interpolated. Not blank (battery clause 38).
    pub name: String,
    /// `None` where it had no value. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub before: Option<HeldValue>,
    /// `None` where it is gone, as a step's own value is once the step is
    /// over. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub after: Option<HeldValue>,
    /// The line of a name that is local to one path through the item, such as
    /// `local to Map order`, as a [`ValueWrite`]'s; `None` for the item's
    /// own. The change is drawn dashed and says the line on hover. Not blank
    /// (battery clause 38). Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub local: Option<String>,
}

/// A chip of a [`TimelineEntry`] (spec #2784, #2794): words that open an
/// address on the same page and source, its path and its view state, as a
/// rail's row does. Every key the state names is one the page names
/// ([`RolePage::state_keys`](crate::role::RolePage::state_keys), battery
/// clause 38).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct TimelineChip {
    pub label: String,
    pub path: String,
    /// Absent on the wire reads as empty; left out when empty.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[ts(type = "Record<string, string[]>", optional)]
    pub state: crate::page::ViewState,
}

/// Words that open an address on the same page and source, its path and its
/// view state, as a timeline's chip does: a link of a [`Block::Problem`]
/// (spec #2838, #2847), and what the chip of a [`HeldValue::File`] opens
/// (#2862). Every key the state names is one the page names
/// ([`RolePage::state_keys`](crate::role::RolePage::state_keys), battery
/// clause 37 for a problem's and a table row's, 38 for what a held file of an
/// entry's change opens, 44 for one of a values by step block).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct PageLink {
    pub label: String,
    pub path: String,
    /// Absent on the wire reads as empty; left out when empty.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[ts(type = "Record<string, string[]>", optional)]
    pub state: crate::page::ViewState,
}

/// One step of a [`Block::Steps`] (spec #2784, #2792): its name drawn in
/// its segment, the segment's tone, and the tip said on hover and to a
/// screen reader. `state` is the view state a press goes to, on the same
/// page, source and path, in place of the address's own: every key it names
/// is one the page names
/// ([`RolePage::state_keys`](crate::role::RolePage::state_keys), battery
/// clause 36). `None` draws a step no press reaches. Left out when `None`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Step {
    pub name: String,
    pub tone: Tone,
    pub tip: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "Record<string, string[]>")]
    pub state: Option<crate::page::ViewState>,
    /// The passes it ran, in order, where the step is a loop (spec #2857,
    /// #2865, `knobas:adapter@1.14.0` and later): one segment however many,
    /// with a tick for each, in the tone of its last pass in place of `tone`,
    /// and how many ran after its name. The adapter finds them: the shell
    /// folds no steps. Left out when empty, so a step without passes is as it
    /// was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<StepPass>>", optional)]
    pub passes: Vec<StepPass>,
    /// What the step loops over, as a line, where it is a loop (#2976,
    /// `knobas:adapter@1.17.0` and later): the line a values by step
    /// column's `loop` holds, such as `once for each box`. It makes the step
    /// a loop whatever its `passes`, so one that ran none says `×0` on the
    /// bar. Said after its tip on hover and to a screen reader, so leave it
    /// out of the tip. Not blank (battery clause 36). Left out when `None`.
    #[serde(rename = "loop", default, skip_serializing_if = "Option::is_none")]
    #[ts(rename = "loop", optional)]
    pub looped: Option<String>,
}

/// One time round a loop, a [`Step`] with `passes` (spec #2857, #2865): drawn
/// as a tick on the loop's one segment, in its tone. On hover and to a screen
/// reader the tick says its label, then its tip where it has one.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct StepPass {
    /// What the pass is told by, such as the batch it worked on (`B03`): a
    /// name, never the word *pass* nor *pass N of M*. Not blank (battery
    /// clause 36). Left out for a pass with no name of its own, which hands
    /// its `number` instead (#2962, 1.16.0). Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
    /// The pass's own number as a short text, such as `87`, where it has no
    /// `label` (#2962, 1.16.0): the tick says *pass 87*. knobas counts
    /// nothing, so a window can't break it. Never beside a `label`, and not
    /// blank (battery clause 36). Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub number: Option<String>,
    /// The pass the item stands or stopped in has the item's.
    pub tone: Tone,
    /// Said after the label. Not blank (battery clause 36); `None` where the
    /// label says it all. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tip: Option<String>,
    /// The view state a press on the tick goes to, as a step's: every key it
    /// names is one the page names (battery clause 36). `None` draws a tick
    /// no press reaches. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "Record<string, string[]>")]
    pub state: Option<crate::page::ViewState>,
}

/// The most bytes the text of one [`HeldValue::Text`] has (spec #2857,
/// #2862): 64 KiB. An adapter cuts a longer one and says so in its `cut`.
pub const VALUE_TEXT: usize = 64 * 1024;

/// Which part of a longer whole a block covers (spec #2857), both ends from 0
/// and inclusive: `{ first: 27, last: 526, total: 527 }` is the newest 500
/// entries of 527.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ViewWindow {
    pub first: u64,
    pub last: u64,
    pub total: u64,
}

impl ViewWindow {
    /// Whether it is a part of a whole: in order, inside it, and not all of
    /// it.
    fn check(&self, of: &str) -> Result<(), String> {
        let Self { first, last, total } = *self;
        if first > last || last >= total {
            return Err(format!(
                "{of}'s window is {first} to {last} of {total}: `first` and `last` are places in the whole, \
                 from 0 and in order"
            ));
        }
        if first == 0 && last + 1 == total {
            return Err(format!(
                "{of}'s window is {first} to {last} of {total}, which is the whole: it is set only where \
                 the block covers a part"
            ));
        }
        Ok(())
    }
}

/// What a name held at one moment (spec #2857): text, or a loose file.
#[allow(clippy::large_enum_variant)] // The wire's shape; a view holds few of them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum HeldValue {
    Text {
        /// Source text, at most [`VALUE_TEXT`] bytes.
        text: String,
        /// The adapter cut it. Left out when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[ts(as = "Option<bool>", optional)]
        cut: bool,
    },
    File {
        /// The same file may stand in several values of a view.
        file: LooseFile,
        /// Gives the chip's words and the address a press opens.
        opens: PageLink,
        /// A short quiet tag drawn beside the chip's words, and in place of
        /// them in a list's entry (`[0000] 418`), to tell two files of one
        /// name apart (#2973, `knobas:adapter@1.17.0` and later): e.g. the
        /// end of a message's id. Not blank, at most [`FILE_TAG_MOST`]
        /// characters (battery clauses 38 and 44). Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        tag: Option<String>,
    },
}

impl HeldValue {
    /// The loose file it is, where it is one.
    fn file(&self) -> Option<&LooseFile> {
        match self {
            Self::File { file, .. } => Some(file),
            Self::Text { .. } => None,
        }
    }

    /// Whether it keeps its shape, as a value of the name `of`: a text of at
    /// most [`VALUE_TEXT`] bytes, or a loose file whose key and path are not
    /// blank, whose chip is worded and names only keys of `keys`, and whose
    /// `tag`, where given, is not blank and at most [`FILE_TAG_MOST`]
    /// characters.
    fn check(&self, of: &str, keys: &[String]) -> Result<(), String> {
        match self {
            Self::Text { text, .. } if text.len() > VALUE_TEXT => Err(format!(
                "a value of {of:?} is a text of {} bytes, past the {VALUE_TEXT} it holds: cut it and set `cut`",
                text.len()
            )),
            Self::Text { .. } => Ok(()),
            Self::File { file, opens, tag } => {
                if file.key.trim().is_empty() || file.path.trim().is_empty() {
                    return Err(format!(
                        "a value of {of:?} is a loose file with a blank key or path (key {:?}, path {:?})",
                        file.key, file.path
                    ));
                }
                if opens.label.trim().is_empty() {
                    return Err(format!(
                        "a value of {of:?}, loose file {:?}, has no words: its chip draws `opens.label`",
                        file.key
                    ));
                }
                if let Some(key) = opens.state.keys().find(|key| !keys.contains(key)) {
                    return Err(format!(
                        "a value of {of:?}, loose file {:?}, opens key {key:?}, which its page does not name \
                         in `state_keys` ({keys:?})",
                        file.key
                    ));
                }
                if let Some(tag) = tag {
                    if tag.trim().is_empty() {
                        return Err(format!(
                            "a value of {of:?}, loose file {:?}, has a blank `tag`: leave it out where there is none",
                            file.key
                        ));
                    }
                    let length = tag.chars().count();
                    if length > FILE_TAG_MOST {
                        return Err(format!(
                            "a value of {of:?}, loose file {:?}, has a `tag` of {length} characters, past the \
                             {FILE_TAG_MOST} a chip holds: {tag:?}",
                            file.key
                        ));
                    }
                }
                Ok(())
            }
        }
    }
}

/// One column of a [`Block::ValuesByStep`] (spec #2857, #2862): a step, or
/// one pass of a loop.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ValueColumn {
    /// What it is told by. Not blank (battery clause 44). A loop's pass may
    /// leave it out where it has no name of its own, and hands its `number`
    /// instead (#2962, 1.16.0): a step always has one. A name, never the
    /// word *pass* nor *pass N of M*, which knobas says before it. Left out
    /// when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
    /// How it ended, or stands: drawn on its header, and on the whole column
    /// where the item stands in it (the block's `stands`).
    pub tone: Tone,
    /// The first and the last entry it covers, both inclusive, from 0 in the
    /// item's whole record.
    pub first: u64,
    pub last: u64,
    /// The view state a press on its header goes to, on the same page, source
    /// and path, in place of the address's own, as a [`Step`]'s. Every key it
    /// names is one the page names (battery clause 44). `None` draws a header
    /// no press reaches. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "Record<string, string[]>")]
    pub state: Option<crate::page::ViewState>,
    /// A short text, the order the run reached the step in, such as `9`
    /// (spec #2939, #2942, 1.16.0): *Step by step* draws it before the
    /// name. The picture's mark for the step carries the same text as its
    /// `label`. On a loop's pass with no `label`, the pass's own number
    /// (#2962), said *pass 87*; never beside a pass's `label`, and not blank
    /// (battery clause 44). knobas counts nothing, so a window can't break
    /// it. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub number: Option<String>,
    /// The step's kind as a word, such as `Service call` (1.16.0): drawn
    /// beside its name. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<String>,
    /// When it began, in RFC 3339 (1.16.0): *Step by step*'s *Began*, and
    /// where its bar starts on the run's length. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub began: Option<String>,
    /// When it ended, in RFC 3339 (1.16.0). A running step has none, and its
    /// *Took* counts on. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ended: Option<String>,
    /// What the step loops over, as a line, such as `once for each
    /// $created_msg/entry` (spec #2939, #2946, 1.16.0): it makes the column
    /// a loop, drawn with how often it ran (`×10`), even one whose `passes`
    /// are empty because it found nothing. Not blank (battery clause 44).
    /// Left out when `None`.
    #[serde(rename = "loop", default, skip_serializing_if = "Option::is_none")]
    #[ts(rename = "loop", optional)]
    pub looped: Option<String>,
    /// The loop's passes, in order (spec #2939, #2946, 1.16.0), each a
    /// column of the same shape with its `label`, as a [`Step`]'s passes are
    /// since 1.14.0. They lie inside the loop's entries, apart and in order,
    /// and a pass has no passes or `loop` of its own (clause 44). The loop's
    /// entries outside every pass are its own. Left out when empty, so a
    /// column without passes is as it was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<ValueColumn>>", optional)]
    pub passes: Vec<ValueColumn>,
    /// The names the engine keeps for a loop (spec #2939, #2947, 1.16.0):
    /// its list, the entry it stands at, its counter. A list is named by its
    /// base, `items` for the writes `items[0]`, `items[1]`. Their writes in
    /// the loop are its own, drawn in its box, and never stand among the
    /// item's values. Only on a column with passes, each name once
    /// (battery clause 44). Left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub keeps: Vec<String>,
    /// What the step called, as chips (spec #2939, #2945, 1.16.0): *Step by
    /// step*'s *It called*. A loop hands each once, with its `count`. Each
    /// worded and on the page's keys, a gone one leading nowhere (battery
    /// clause 44). Left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<Chip>>", optional)]
    pub called: Vec<Chip>,
    /// Its errors and warnings, in order (1.16.0): the folded row shows the
    /// first, the open row all of them. Left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<ValueLine>>", optional)]
    pub lines: Vec<ValueLine>,
    /// Its entries where they are not one run (#2964, 1.17.0), as an engine
    /// that runs two paths of an item at once hands them: one path's step
    /// holds entries 4, 8, 12 and 13, the other's 6, 7, 9 and 10. In order
    /// and apart, the first beginning at `first` and the last ending at
    /// `last`; the runs of all a block's columns stand apart, and so do those
    /// of a loop's passes, each inside its loop's runs (battery clause 44).
    /// A write belongs to the column one of whose runs holds its entry. A
    /// window cuts a column to the runs it holds. A component built against
    /// an earlier minor has them dropped by the host. Left out when empty: a
    /// column without runs is one run, `first` to `last`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<ValueRun>>", optional)]
    pub runs: Vec<ValueRun>,
}

/// One run of a [`ValueColumn`]'s entries (#2964, 1.17.0): from `first` to
/// `last`, both inclusive, from 0 in the item's whole record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ValueRun {
    pub first: u64,
    pub last: u64,
}

impl ValueColumn {
    /// What it is told by where a fault names it: its label, or *pass 87*
    /// for a pass left unnamed (#2962), as knobas says it.
    fn told(&self) -> String {
        told(self.label.as_deref(), self.number.as_deref())
    }

    /// Its runs of entries (#2964): its `runs`, or one from `first` to
    /// `last` where it hands none.
    pub fn each_run(&self) -> Vec<ValueRun> {
        if self.runs.is_empty() {
            vec![ValueRun {
                first: self.first,
                last: self.last,
            }]
        } else {
            self.runs.clone()
        }
    }

    /// Whether one of its runs holds `entry` (#2964).
    pub fn holds(&self, entry: u64) -> bool {
        if self.runs.is_empty() {
            return (self.first..=self.last).contains(&entry);
        }
        self.runs
            .iter()
            .any(|run| (run.first..=run.last).contains(&entry))
    }

    /// Whether its `runs`, where it hands them, stand in order and apart,
    /// the first beginning at its `first` and the last ending at its `last`
    /// (#2964). `what` names it in a fault: `column "Lift"`.
    fn check_runs(&self, what: &str) -> Result<(), String> {
        let (Some(head), Some(tail)) = (self.runs.first(), self.runs.last()) else {
            return Ok(());
        };
        let mut ended: Option<u64> = None;
        for (n, &ValueRun { first, last }) in self.runs.iter().enumerate() {
            if first > last {
                return Err(format!(
                    "run {n} of {what} covers entries {first} to {last}: its first is not after its last"
                ));
            }
            if let Some(ended) = ended.filter(|ended| first <= *ended) {
                return Err(format!(
                    "run {n} of {what} begins at entry {first}, and the run before it ends at {ended}: its \
                     runs stand in order and apart"
                ));
            }
            ended = Some(last);
        }
        if head.first != self.first {
            return Err(format!(
                "{what} has `first` {} and its first run begins at {}: `first` and `last` are its first and \
                 last entry",
                self.first, head.first
            ));
        }
        if tail.last != self.last {
            return Err(format!(
                "{what} has `last` {} and its last run ends at {}: `first` and `last` are its first and last \
                 entry",
                self.last, tail.last
            ));
        }
        Ok(())
    }
}

/// Whether the runs of `columns` stand apart (#2964): sorted by where they
/// begin, each begins after every one before it ends. `what` names a column
/// in a fault (`column "Lift"`), and `apart` says what stands apart.
fn runs_apart(
    columns: &[ValueColumn],
    what: impl Fn(&ValueColumn) -> String,
    apart: &str,
) -> Result<(), String> {
    let mut all: Vec<(ValueRun, &ValueColumn)> = columns
        .iter()
        .flat_map(|column| column.each_run().into_iter().map(move |run| (run, column)))
        .collect();
    all.sort_by_key(|(run, _)| (run.first, run.last));
    let mut reach: Option<(ValueRun, &ValueColumn)> = None;
    for (run, column) in all {
        if let Some((held, by)) = reach.filter(|(held, _)| run.first <= held.last) {
            return Err(format!(
                "{} covers entries {} to {}, and {} covers entries {} to {}: {apart}",
                what(column),
                run.first,
                run.last,
                what(by),
                held.first,
                held.last
            ));
        }
        if reach.is_none_or(|(held, _)| run.last > held.last) {
            reach = Some((run, column));
        }
    }
    Ok(())
}

/// What a pass, or a column, is told by: its label, or *pass 87* for a pass
/// left unnamed, which hands its own number (#2962).
fn told(label: Option<&str>, number: Option<&str>) -> String {
    match (label, number) {
        (Some(label), _) => label.to_owned(),
        (None, Some(number)) => format!("pass {number}"),
        (None, None) => String::new(),
    }
}

/// What is wrong with how a pass with `label` and `number` is told (#2962),
/// in words, the same for a tick of the steps bar (battery clause 36) and a
/// pass of a values by step block (clause 44): it has one of the two, and
/// neither is blank. `None` for a pass told as the contract says. A fault
/// names the pass by its place, `at` (`pass 0 of step "Weigh"`), where it
/// has no words of its own to be told by, and by its label, `by`, where it
/// has a label and a number. A blank label's fault ends in `blank`, each
/// clause's words for what a label is for.
fn pass_fault(
    label: Option<&str>,
    number: Option<&str>,
    at: &str,
    by: &str,
    blank: &str,
) -> Option<String> {
    match (label, number) {
        (Some(label), _) if label.trim().is_empty() => {
            Some(format!("{at} has a blank label: {blank}"))
        }
        (None, None) => Some(format!(
            "{at} has neither a label nor a number: name it, or hand its own number where it has no name"
        )),
        (None, Some(number)) if number.trim().is_empty() => Some(format!(
            "{at} has a blank number: hand the pass's own number, such as `87`"
        )),
        (Some(_), Some(_)) => Some(format!(
            "{by} has a label and a number: a named pass is told by its label alone, after the *pass N of \
             M* knobas says"
        )),
        _ => None,
    }
}

/// An error or a warning of a [`ValueColumn`] (spec #2939, #2945, 1.16.0):
/// its `tone`, [`Tone::Err`] or [`Tone::Warn`], its words, and the chips it
/// names, such as the process it failed in (battery clause 44).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ValueLine {
    pub tone: Tone,
    /// Not blank.
    pub text: String,
    /// Left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<Chip>>", optional)]
    pub chips: Vec<Chip>,
}

/// The [`Block::ValuesByStep`] `view` that draws it *Step by step* (spec
/// #2939, #2942): a row for each step, folded, one open at a time.
pub const STEP_BY_STEP: &str = "step_by_step";

/// The [`Block::ValuesByStep`] `view` that draws its *Changes* (spec #2939,
/// #2942).
pub const VALUES_CHANGES: &str = "changes";

/// The most characters of a [`Block::ValuesByStep`]'s `values`, the source's
/// word for the item's values (#2976): a heading, never a sentence (battery
/// clause 44).
pub const VALUES_WORD_MOST: usize = 40;

/// The most characters of a [`HeldValue::File`]'s `tag` (#2973): a short quiet
/// tag such as the end of a message's id, drawn beside the chip's words and in
/// place of them in a list's entry (`[0000] 418`). Battery clauses 38 and 44.
pub const FILE_TAG_MOST: usize = 8;

/// Whether a values by step block's `values` is a word a heading can say
/// (#2976): not blank, at most [`VALUES_WORD_MOST`] characters.
fn check_values_word(word: &str) -> Result<(), String> {
    if word.trim().is_empty() {
        return Err(
            "a values by step block has a blank `values`: name the item's values, such as \
             \"Process variables\", or leave it out for knobas' own words"
                .to_owned(),
        );
    }
    let length = word.chars().count();
    if length > VALUES_WORD_MOST {
        return Err(format!(
            "a values by step block's `values` is {length} characters, past the {VALUES_WORD_MOST} a \
             heading holds: {word:?}"
        ));
    }
    Ok(())
}

/// Whether `search`'s way to the source, `ask`, keeps its shape (#2974,
/// battery clause 41), beside a list `narrowed` as the reader types or not.
fn check_ask(search: &FilterSearch, keys: &[String], narrowed: bool) -> Result<(), String> {
    let said = format!("the search {:?}", search.label);
    if narrowed && keys.contains(&search.key) {
        return Err(format!(
            "{said} narrows the list held, and its key {:?} is one the page names: leave it out of \
             `state_keys`, so the words typed are knobas' and no read is made for them",
            search.key
        ));
    }
    let Some(ask) = &search.ask else {
        if narrowed && search.field.is_some() {
            return Err(format!(
                "{said} offers a choice of field beside a list narrowed as the reader types, and no \
                 `ask`: the field is drawn with the way to the source, so give it one"
            ));
        }
        return Ok(());
    };
    if !narrowed {
        return Err(format!(
            "{said} has an `ask`, and no table column is marked `searched`: the way to the source \
             stands beside a list narrowed as the reader types"
        ));
    }
    if ask.label.trim().is_empty() {
        return Err(format!("{said}'s `ask` has no words"));
    }
    if ask.key == search.key
        || search
            .field
            .as_ref()
            .is_some_and(|field| field.key == ask.key)
    {
        return Err(format!(
            "{said}'s `ask` sets key {:?}, which the search or its field already holds",
            ask.key
        ));
    }
    if !keys.contains(&ask.key) {
        return Err(format!(
            "{said}'s `ask` sets key {:?}, which its page does not name in `state_keys` ({keys:?})",
            ask.key
        ));
    }
    Ok(())
}

/// Whether `column` of the table `id` may be marked `searched` (#2974,
/// battery clause 48): a kind that holds words, in the table that names no
/// `id`, in a view whose filters block has a search the reader types in.
fn check_searched(column: &TableColumn, id: &str, searchable: bool) -> Result<(), String> {
    if !column.searched {
        return Ok(());
    }
    let label = &column.label;
    if !crate::table::SEARCHED_KINDS.contains(&column.kind) {
        return Err(format!(
            "column {label:?} is marked `searched` and holds no words: only a text, mono, key, \
             chip or pairs column is matched against what the reader types"
        ));
    }
    if !id.is_empty() {
        return Err(format!(
            "column {label:?} of table {id:?} is marked `searched`: only the table that names no \
             `id`, the list the filters narrow, is narrowed as the reader types"
        ));
    }
    if !searchable {
        return Err(format!(
            "column {label:?} is marked `searched` in a view whose filters have no search: the \
             reader has nowhere to type"
        ));
    }
    Ok(())
}
/// The [`Block::ValuesByStep`] `view` that draws each name's life (#2972,
/// `knobas:adapter@1.17.0` and later): a row a name of the item's own, its
/// values in the order written, the step that wrote each under it.
pub const VALUES_LIVES: &str = "lives";

/// Every [`Block::ValuesByStep`] `view` there is (battery clause 44).
pub const VALUES_VIEWS: [&str; 3] = [STEP_BY_STEP, VALUES_CHANGES, VALUES_LIVES];

/// The most bytes of a [`ValueWrite`]'s `expression` (spec #2939, #2942):
/// 1 KiB, drawn on one line under its value (battery clause 44).
pub const EXPRESSION: usize = 1024;

/// Which way a parameter of one step went (spec #2939, #2942, 1.16.0): a
/// [`ValueWrite`] with a side is the step's own, not the item's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum WriteSide {
    /// Passed into the step.
    In,
    /// Handed back by it.
    Out,
}

impl WriteSide {
    /// The side in words, as clause 44 says it.
    fn words(self) -> &'static str {
        match self {
            Self::In => "passed in",
            Self::Out => "that came back",
        }
    }
}

/// One write of a [`Block::ValuesByStep`] (spec #2857, #2862): a name was set,
/// changed or let go at one entry. It has a `before`, an `after` or both
/// (battery clause 44).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ValueWrite {
    /// Not blank (battery clause 44).
    pub name: String,
    /// The line of a name that is local to one path of the item, such as
    /// `local to Map order`; `None` for the item's own. Two paths may each
    /// hold a local one of the same name, so a name together with its line is
    /// what a row of the grid is. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub local: Option<String>,
    /// The entry it happened at, from 0 in the item's whole record.
    pub entry: u64,
    /// The entry's instant, in RFC 3339, and none before the last write's
    /// (battery clause 44).
    pub at: String,
    /// What it held before; `None` where it had no value. Left out when
    /// `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub before: Option<HeldValue>,
    /// What it holds from here on; `None` where it is gone, as a local one is
    /// with its path. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub after: Option<HeldValue>,
    /// A parameter of its column's step, passed in or handed back (spec
    /// #2939, #2942, 1.16.0): it holds only inside that column, in every
    /// view, and is never drawn as gone, so it has an `after` (battery
    /// clause 44). `None`, the default, sets the item's own value. Left out
    /// when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub side: Option<WriteSide>,
    /// What produced the value, such as `count(//entry)` (1.16.0): drawn on
    /// one line under it, whole on hover. At most [`EXPRESSION`] bytes
    /// (battery clause 44). Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub expression: Option<String>,
}

/// The values that stood before a [`Block::ValuesByStep`]'s first column (spec
/// #2857, #2862), under a label of their own: `Start` where the adapter knows
/// what the item started with, `Before entry 27` at a window's edge.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ValuesBefore {
    /// Not blank (battery clause 44).
    pub label: String,
    /// Each name with its line once (battery clause 44).
    pub values: Vec<NamedValue>,
}

/// One name and what it held, in a [`ValuesBefore`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct NamedValue {
    /// Not blank (battery clause 44).
    pub name: String,
    /// As a [`ValueWrite`]'s. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub local: Option<String>,
    pub value: HeldValue,
}

/// Whether `columns`, a [`Block::ValuesByStep`]'s, stand in the order of their
/// `first`, their runs apart (#2964), inside `window`, each labelled and
/// opening only keys of `keys`.
fn check_columns(
    columns: &[ValueColumn],
    window: Option<&ViewWindow>,
    keys: &[String],
) -> Result<(), String> {
    let mut began: Option<u64> = None;
    for (n, column) in columns.iter().enumerate() {
        let ValueColumn { first, last, .. } = column;
        let Some(label) = &column.label else {
            return Err(format!(
                "column {n} (entries {first} to {last}) has no label: only a loop's pass may be left \
                 unnamed (#2962), and a step is told by its label"
            ));
        };
        if label.trim().is_empty() {
            return Err(format!(
                "column {n} (entries {first} to {last}) has a blank label: its header has no words"
            ));
        }
        if first > last {
            return Err(format!(
                "column {label:?} covers entries {first} to {last}: its first is not after its last"
            ));
        }
        column.check_runs(&format!("column {label:?}"))?;
        if let Some(began) = began.filter(|began| first <= began) {
            return Err(format!(
                "column {label:?} begins at entry {first}, and the one before it at {began}: columns stand in \
                 the order of their `first`"
            ));
        }
        began = Some(*first);
        if let Some(window) = window.filter(|w| *first < w.first || *last > w.last) {
            return Err(format!(
                "column {label:?} covers entries {first} to {last}, outside its block's window ({} to {}): \
                 entries are counted in the whole, not in the window",
                window.first, window.last
            ));
        }
        let named = column.state.iter().flat_map(|state| state.keys());
        if let Some(key) = named.into_iter().find(|key| !keys.contains(key)) {
            return Err(format!(
                "column {label:?} sets key {key:?}, which its page does not name in `state_keys` ({keys:?})"
            ));
        }
        if column
            .looped
            .as_ref()
            .is_some_and(|line| line.trim().is_empty())
        {
            return Err(format!(
                "column {label:?} says it loops over a blank line: say what it runs over, or leave out `loop`"
            ));
        }
        check_keeps(column)?;
        check_passes(column, keys)?;
        check_calls(column, keys)?;
    }
    runs_apart(
        columns,
        |column| format!("column {:?}", column.told()),
        "the runs of all columns stand apart",
    )
}

/// Whether what `column`, a column of a [`Block::ValuesByStep`], keeps
/// stands only on a loop with passes, each name once and none blank (spec
/// #2939, #2947). Battery clause 44.
fn check_keeps(column: &ValueColumn) -> Result<(), String> {
    let (label, keeps) = (column.told(), &column.keeps);
    if keeps.is_empty() {
        return Ok(());
    }
    if column.passes.is_empty() {
        return Err(format!(
            "column {label:?} keeps {keeps:?} and has no passes: only a loop that ran keeps names"
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for name in keeps {
        if name.trim().is_empty() {
            return Err(format!(
                "column {label:?} keeps a blank name: name each by its words"
            ));
        }
        if !seen.insert(name) {
            return Err(format!(
                "column {label:?} keeps {name:?} twice: each name once"
            ));
        }
    }
    Ok(())
}

/// Whether the passes of `loop_`, a column of a [`Block::ValuesByStep`], lie
/// inside its runs (#2964), apart and in order, each labelled, on the page's keys
/// and without passes, a `loop` or `keeps` of its own (spec #2939, #2946,
/// #2947). Battery clause 44.
fn check_passes(loop_: &ValueColumn, keys: &[String]) -> Result<(), String> {
    let of = loop_.told();
    let mut began: Option<u64> = None;
    let runs = loop_.each_run();
    for (n, pass) in loop_.passes.iter().enumerate() {
        let ValueColumn { first, last, .. } = pass;
        let label = pass.told();
        let at = format!("pass {n} of column {of:?} (entries {first} to {last})");
        let by = format!("pass {label:?} of column {of:?}");
        let blank = "say what it worked on, as a step's passes do";
        if let Some(fault) = pass_fault(
            pass.label.as_deref(),
            pass.number.as_deref(),
            &at,
            &by,
            blank,
        ) {
            return Err(fault);
        }
        if first > last {
            return Err(format!(
                "pass {label:?} of column {of:?} covers entries {first} to {last}: its first is not after its \
                 last"
            ));
        }
        pass.check_runs(&by)?;
        let inside = |run: &ValueRun| {
            runs.iter()
                .any(|held| held.first <= run.first && run.last <= held.last)
        };
        if !pass.each_run().iter().all(inside) {
            return Err(if loop_.runs.is_empty() {
                format!(
                    "pass {label:?} of column {of:?} covers entries {first} to {last}, outside its loop ({} to \
                     {}): a loop's column covers every entry of its passes",
                    loop_.first, loop_.last
                )
            } else {
                format!(
                    "pass {label:?} of column {of:?} covers entries {first} to {last}, outside its loop's runs \
                     ({}): a loop's column covers every entry of its passes",
                    runs.iter()
                        .map(|run| format!("{} to {}", run.first, run.last))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            });
        }
        if let Some(began) = began.filter(|began| first <= began) {
            return Err(format!(
                "pass {label:?} of column {of:?} begins at entry {first}, and the pass before it at {began}: \
                 passes stand in the order of their `first`"
            ));
        }
        began = Some(*first);
        if !pass.keeps.is_empty() {
            return Err(format!(
                "pass {label:?} of column {of:?} keeps {:?}: a loop's names stand on the loop",
                pass.keeps
            ));
        }
        if !pass.passes.is_empty() || pass.looped.is_some() {
            return Err(format!(
                "pass {label:?} of column {of:?} has passes of its own or says it loops: a loop inside a \
                 loop is not drawn"
            ));
        }
        let named = pass.state.iter().flat_map(|state| state.keys());
        if let Some(key) = named.into_iter().find(|key| !keys.contains(key)) {
            return Err(format!(
                "pass {label:?} of column {of:?} sets key {key:?}, which its page does not name in \
                 `state_keys` ({keys:?})"
            ));
        }
        check_calls(pass, keys)?;
    }
    runs_apart(
        &loop_.passes,
        |pass| format!("pass {:?} of column {of:?}", pass.told()),
        "the runs of a loop's passes stand apart",
    )
}

/// Whether what `column`, a step or a pass of a [`Block::ValuesByStep`],
/// called and its lines keep their shape (spec #2939, #2945): each line
/// `err` or `warn` with words, and every chip worded and on `keys`, a gone
/// one leading nowhere ([`Chip::check`]). Battery clause 44.
fn check_calls(column: &ValueColumn, keys: &[String]) -> Result<(), String> {
    let of = column.told();
    for chip in &column.called {
        chip.check(&format!("what column {of:?} called"), keys)?;
    }
    for (n, line) in column.lines.iter().enumerate() {
        if !matches!(line.tone, Tone::Err | Tone::Warn) {
            return Err(format!(
                "line {n} of column {of:?} is in tone {}: a line is `err` or `warn`",
                format!("{:?}", line.tone).to_lowercase()
            ));
        }
        if line.text.trim().is_empty() {
            return Err(format!("line {n} of column {of:?} has no words"));
        }
        for chip in &line.chips {
            chip.check(&format!("line {n} of column {of:?}"), keys)?;
        }
    }
    Ok(())
}

/// Whether a [`Block::ValuesByStep`]'s `earlier` and `later` (#2959) are held
/// as clause 38 holds a timeline's ([`check_part_links`]), each beside a
/// `window`. Battery clause 44.
fn check_window_links(
    window: Option<&ViewWindow>,
    earlier: Option<&EarlierLink>,
    later: Option<&EarlierLink>,
    keys: &[String],
) -> Result<(), String> {
    let Some(window) = window else {
        let named = [("earlier", earlier), ("later", later)];
        if let Some((field, link)) = named.into_iter().find_map(|(f, l)| l.map(|l| (f, l))) {
            return Err(format!(
                "a values by step block's `{field}` link {:?} stands on a block with no `window`: \
                 a block that covers every entry has none before it or after it",
                link.label
            ));
        }
        return Ok(());
    };
    let more_after = window.last.saturating_add(1) < window.total;
    check_part_links(
        "a values by step block",
        window.first,
        more_after,
        earlier,
        later,
        keys,
    )
}

/// Whether the ways from a part of a longer whole to the entries before it
/// (`earlier`) and back to the newest (`later`) can be pressed, for `what`,
/// such as *a timeline*: an `earlier` only where the part begins past the
/// first entry (`first`) and with a view state, a `later` only where entries
/// stand after it (`more_after`), and each worded and setting only keys of
/// `keys`, the view state its page names. A `later` may name none: where
/// the part is on the page's first tab, or it has no tabs, the plain address
/// is the newest end. Battery clauses 38 (#2861) and 44 (#2959).
fn check_part_links(
    what: &str,
    first: u64,
    more_after: bool,
    earlier: Option<&EarlierLink>,
    later: Option<&EarlierLink>,
    keys: &[String],
) -> Result<(), String> {
    if let Some(earlier) = earlier {
        if first == 0 {
            return Err(format!(
                "{what}'s `earlier` link {:?} stands on one that begins at the first entry: \
                 nothing is before it",
                earlier.label
            ));
        }
        if earlier.state.is_empty() {
            return Err(format!(
                "{what}'s `earlier` link {:?} names no view state: a press would open the plain \
                 address and not those entries",
                earlier.label
            ));
        }
    }
    if let Some(later) = later
        && !more_after
    {
        return Err(format!(
            "{what}'s `later` link {:?} stands on one that ends at the last entry: \
             nothing is after it",
            later.label
        ));
    }
    for (field, link) in [("earlier", earlier), ("later", later)] {
        let Some(link) = link else { continue };
        if link.label.trim().is_empty() {
            return Err(format!("{what}'s `{field}` link has no words"));
        }
        if let Some(key) = link.state.keys().find(|key| !keys.contains(key)) {
            return Err(format!(
                "{what}'s `{field}` link {:?} sets key {key:?}, which its page does not name in \
                 `state_keys` ({keys:?})",
                link.label
            ));
        }
    }
    Ok(())
}

/// Whether a [`Block::ValuesByStep`]'s `keys` and `unset` each name a name
/// once, and none blank (spec #2939, #2944). Battery clause 44.
/// Whether `link` of `on` is worded and sets only `keys`, the view state its
/// page names (battery clauses 37 and 51): a key the page does not name is
/// dropped from the address, so the link would lead elsewhere.
fn check_page_link(on: &str, link: &PageLink, keys: &[String]) -> Result<(), String> {
    if link.label.trim().is_empty() {
        return Err(format!("a link of {on} (to {:?}) has no words", link.path));
    }
    if let Some(key) = link.state.keys().find(|key| !keys.contains(key)) {
        return Err(format!(
            "link {:?} of {on} sets key {key:?}, which its page does not name in `state_keys` \
             ({keys:?})",
            link.label
        ));
    }
    Ok(())
}

/// Whether `row`'s view state (#2972, battery clause 37) stands beside a
/// `path` and sets only `keys`, the view state its page names.
fn check_row_state(row: &TableRow, keys: &[String]) -> Result<(), String> {
    if row.state.is_empty() {
        return Ok(());
    }
    if row.path.is_none() {
        return Err(format!(
            "row {:?} has a view state and no `path`: a row opens its state on its path",
            row.key
        ));
    }
    if let Some(key) = row.state.keys().find(|key| !keys.contains(key)) {
        return Err(format!(
            "row {:?} sets key {key:?}, which its page does not name in `state_keys` ({keys:?})",
            row.key
        ));
    }
    Ok(())
}

fn check_panel_names(keys: &[String], unset: &[String]) -> Result<(), String> {
    for (field, names) in [("keys", keys), ("unset", unset)] {
        let mut seen = std::collections::BTreeSet::new();
        for name in names {
            if name.trim().is_empty() {
                return Err(format!(
                    "a values by step block names a blank name in `{field}`: name each by its words"
                ));
            }
            if !seen.insert(name) {
                return Err(format!(
                    "a values by step block names {name:?} twice in `{field}`: each is named once"
                ));
            }
        }
    }
    Ok(())
}

/// Every value a [`Block::ValuesByStep`] holds, each with its name.
fn held_values<'a>(
    writes: &'a [ValueWrite],
    before: Option<&'a ValuesBefore>,
) -> impl Iterator<Item = (&'a str, &'a HeldValue)> {
    let started = before.into_iter().flat_map(|before| &before.values);
    started.map(|one| (one.name.as_str(), &one.value)).chain(
        writes
            .iter()
            .flat_map(|write| [&write.before, &write.after].map(|value| (write, value)))
            .filter_map(|(write, value)| Some((write.name.as_str(), value.as_ref()?))),
    )
}

/// One crumb of a [`Block::PageHead`] (spec #2719): a place on the page,
/// below the source, by its name and the path of its address on the same
/// page and source. `None` links nowhere: the address itself, or a place
/// with no address of its own.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct PageCrumb {
    pub name: String,
    pub path: Option<String>,
}

/// The most bytes one [`Source::file_bytes`](crate::Source::file_bytes)
/// answers (#2256, spec #2234 step 5): 50 MiB. A file over it is refused with
/// its size ([`FileBytes::TooLarge`]), never cut.
pub const BYTES_CAP: u64 = 50 * 1024 * 1024;

/// The most of one attachment [`Source::attachment_bytes`](crate::Source::attachment_bytes)
/// is asked for (spec #2396, #2405): 5 MiB. The ticket page previews an image
/// at most this big; a larger file gets no preview, so it never stalls the
/// page, and is still downloaded whole.
pub const ATTACHMENT_CAP: u64 = 5 * 1024 * 1024;

/// What [`Source::file_bytes`](crate::Source::file_bytes) answers for one
/// file (#2256). Never on the wire as data: the app hands the bytes to the
/// shell raw and a refusal as an error naming the size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileBytes {
    /// The whole file, at most the cap asked for.
    Read(Vec<u8>),
    /// The file is longer than the cap asked for, and none of it was kept.
    /// This is its size in bytes, or, from a read that stops past the cap
    /// ([`Source::artifact_bytes`](crate::Source::artifact_bytes), an
    /// external adapter's byte read that the host's cap stopped, #2672), how
    /// much it read: only a lower bound.
    TooLarge { size: u64 },
}

/// A loose file (spec #2838, ADR-0069; CONTEXT.md *loose file*): a file in no
/// repository that a view names and the source hands over only on a press,
/// through [`Source::loose_bytes`](crate::Source::loose_bytes). A view never
/// carries a byte of its content, so a held read (`sync.held_read`) keeps
/// its name, path and size and nothing else.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct LooseFile {
    /// The adapter's own name for it, which the byte read is handed back:
    /// for an integration server's message, its id. Not empty, and apart
    /// from every other loose file the view lists (battery clause 43); a
    /// [`HeldValue`] may name one again.
    pub key: String,
    /// The path the adapter composes, which the viewer shows and the
    /// renderer defaults match as a file's: for a message, its scenario and
    /// its variable (`Shipping/desadvIn`). The same on every read and for
    /// every item that has the file, since a step from item to item keeps the
    /// file at the path shown: so it has an ending only where that is known
    /// before the bytes are read. Not empty (battery clause 43).
    pub path: String,
    /// Its media type where known (`application/xml`): the renderer it opens
    /// with where no default's pattern matches its path. Left out when
    /// `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub content_type: Option<String>,
    /// Its size in bytes where known. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<u64>,
    /// Whether its bytes never change: a message once written is never
    /// written again, and a new version is a new loose file. Left out when
    /// `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub unchanging: bool,
    /// The key of the loose file this one follows, where there is one: a
    /// message written again follows the one written before it, and the
    /// viewer offers *Compare with before* on it (#2848). Among the files a
    /// file list names, one that a list of the same view names too (battery
    /// clause 43); a [`HeldValue`]'s is not read. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub follows: Option<String>,
    /// The item it is, where the source keeps it as one (#2843): for a
    /// message a server no longer has, the item of a message kind whose
    /// payload holds its bytes. Where the mirror holds that item live,
    /// knobas hands its payload to the byte read, and never reads it itself
    /// (ADR-0007). Its kind is one of the descriptor's `entity_kinds`
    /// (battery clause 43). Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub item: Option<LooseItem>,
}

/// The item a [`LooseFile`] is (#2843): its kind, one of the source's, and
/// its key, as the sync emits it (`EntityRef::key`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct LooseItem {
    pub kind: String,
    pub key: String,
}

/// One row of a [`Block::FileList`] (spec #2838, #2842): the loose file and
/// the line drawn under its name (for a message, the step that wrote it).
/// Every string is source text, interpolated.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct FileListEntry {
    pub file: LooseFile,
    /// Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub line: Option<String>,
}

/// The media types a [`Block::Picture`] may name (#2866): what the shell
/// draws as an image, an SVG among them, which it never draws inline, so it
/// runs no script.
pub const PICTURE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/svg+xml"];

/// The shape of what a [`PictureMark`] marks (#2902), within the mark's box.
/// The shell draws its outline in the mark's tone, the line 2 px wide at
/// every scale, fills it with a light tint of the tone, and puts the badge
/// where the shape begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum MarkShape {
    /// The mark's box, its corners rounded by [`PictureMark::radius`]; the
    /// badge is on its top-left corner.
    Box,
    /// The ellipse that fills the box, a circle where the box is a square;
    /// the badge is on its outline, at the upper left.
    Ellipse,
    /// The diamond through the middles of the box's four sides; the badge is
    /// on the middle of its upper-left side.
    Diamond,
}

/// One mark on a [`Block::Picture`] (spec #2857, #2866): a box in the
/// image's own pixels, drawn as the shape it names in its tone, or as the
/// box's outline where it names none, with its label on a badge where the
/// shape begins. Within the picture's width and height where those are given
/// (battery clause 45).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct PictureMark {
    /// The box's left edge, from the image's.
    pub x: u32,
    /// The box's top edge, from the image's.
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// The shape of what it marks (#2902). `None` draws the box's outline,
    /// with no tint. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub shape: Option<MarkShape>,
    /// How round the corners of a [`MarkShape::Box`] are, in the image's
    /// pixels; `None` is square. From 0 to half the box's smaller side, and
    /// with no other shape (battery clause 45). Signed, so that a view with
    /// a negative one is read and the battery says what is wrong with it.
    /// Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub radius: Option<i32>,
    /// What the badge says: for a step, its number. Not blank (battery
    /// clause 45).
    pub label: String,
    pub tone: Tone,
    /// How often what it marks happened, drawn beside the label (*×6*): for
    /// a step of a loop, how many passes ran it. Not 0 (battery clause 45).
    /// Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub count: Option<u64>,
    /// Said on hover and to a screen reader as the mark's name, as a
    /// [`Step`]'s `tip` is: for a step, its name and its state. Not blank
    /// where given (battery clause 45). `None` says nothing on hover, and
    /// the label and count name the mark. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tip: Option<String>,
    /// The view state a press goes to, on the same page, source and path, in
    /// place of the address's own, as a [`Step`]'s: every key it names is one
    /// the page names (battery clause 45). `None` draws a mark no press
    /// reaches. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "Record<string, string[]>")]
    pub state: Option<crate::page::ViewState>,
    /// What the dialog's pane says of the mark once it is picked (spec
    /// #2939, #2949, `knobas:adapter@1.16.0` and later), under its `tip`.
    /// `None` draws no pane. A component built against an earlier minor has
    /// it dropped by the host. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub detail: Option<MarkDetail>,
}

/// What a [`PictureMark`] says in the dialog's pane (spec #2939, #2949):
/// facts, as a facts block's, and the chips of what it called. Not empty,
/// each fact labelled, each chip worded and on the page's keys (battery
/// clause 45). The adapter hands it, so the dialog says what a step did on
/// a tab with no values by step block.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct MarkDetail {
    /// Absent on the wire reads as empty; left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<Fact>>", optional)]
    pub facts: Vec<Fact>,
    /// Absent on the wire reads as empty; left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<crate::table::Chip>>", optional)]
    pub called: Vec<crate::table::Chip>,
}

impl MarkDetail {
    /// Whether it keeps its shape on a page that names `keys` (battery clause
    /// 45): something in it, each fact labelled, each chip as
    /// [`crate::table::Chip::check`] holds it. `on` names the mark, for the
    /// error.
    ///
    /// # Errors
    ///
    /// The first rule it breaks, in words.
    pub fn check(&self, on: &str, keys: &[String]) -> Result<(), String> {
        if self.facts.is_empty() && self.called.is_empty() {
            return Err(format!(
                "{on} has a detail with nothing in it: hand facts or what it called, or leave it out"
            ));
        }
        if let Some(at) = self
            .facts
            .iter()
            .position(|fact| fact.label.trim().is_empty())
        {
            return Err(format!("fact {at} of {on} has a blank label"));
        }
        self.called.iter().try_for_each(|chip| chip.check(on, keys))
    }
}

/// What a view that names a loose file answered for (spec #2838, #2842): an
/// address on the adapter's page (`{"page": PageAddress}`), or an item's
/// detail (`{"item": "<source>:<key>"}`). [`Source::loose_bytes`](crate::Source::loose_bytes)
/// is handed it back with the loose file's key.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum LooseAt {
    Page(crate::page::PageAddress),
    Item(String),
}

/// What [`Source::loose_bytes`](crate::Source::loose_bytes) answers for one
/// loose file (spec #2838, #2842, #2843): one of four outcomes. Never on the
/// wire as data: the app hands the bytes to the shell raw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LooseBytes {
    /// The whole file, read from the server now, at most the cap asked for.
    Read(Vec<u8>),
    /// The whole file, answered from the payload knobas handed (#2843) once
    /// the server no longer has it, and `at`, when that payload was written
    /// (RFC 3339).
    Kept { bytes: Vec<u8>, at: String },
    /// The file is longer than the cap, or than the adapter's own limit or
    /// its server's, and none of it was read: its size where known (from a
    /// read the host's cap stopped, how much was offered, a lower bound).
    TooLarge { size: Option<u64> },
    /// The server no longer has it, and no payload knobas handed holds it
    /// (#2843).
    Gone,
}

/// One step of a [`Block::Tree`]'s or [`Block::File`]'s trail: a
/// directory's (or the file's own) name and the section that opens it.
///
/// Issue #711. A section a block names opens **in the tab it is drawn in**,
/// read with `entity_view(entity, section)`; the id is the source's and never
/// parsed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Crumb {
    pub name: String,
    pub section: String,
}

/// One entry of a [`Block::Tree`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct TreeEntry {
    pub name: String,
    pub kind: EntryKind,
    /// A file's size in bytes; `None` for a directory or a submodule.
    pub size: Option<u64>,
    /// The section that opens it in the same tab; `None` for one that cannot
    /// be opened here (a submodule is another repository).
    pub section: Option<String>,
}

/// What a [`TreeEntry`] is, as git records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum EntryKind {
    Dir,
    File,
    Symlink,
    Submodule,
}

/// One write a view offers: a toolbar button ([`SourceView::actions`]) or one
/// in a [`Block::Actions`].
///
/// **The source declares the dialog** (issue #702): its `fields`, its
/// sentence, its tone. The shell draws any action's dialog without knowing
/// which op it is, hands the values the reader gave, by field `name`, to its
/// table of payloads (`app/src/lib/detail/view/actions.ts`, one entry per op),
/// and draws no action whose op has no entry there or that the source's
/// descriptor does not declare.
///
/// An action with no fields, no sentence, no `with_settings` and not
/// `danger` queues on the button, with no dialog; its fixed `values` go with
/// it.
///
/// Issues #667 and #702.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ViewAction {
    /// The [`WriteOp`](crate::WriteOp) identifier the action queues.
    pub write_op: String,
    /// The button's words, in the reader's language (`"Merge…"`). The
    /// dialog's own button is the label without its ellipsis.
    pub label: String,
    /// What the dialog asks for, in order. Empty when the op takes nothing.
    #[serde(default)]
    pub fields: Vec<ActionField>,
    /// The dialog's sentence, asking the reader to confirm.
    pub confirm: Option<String>,
    /// The entity's main write here (*Merge…* on a pull request): drawn filled.
    #[serde(default)]
    pub primary: bool,
    /// A write that destroys something (*Delete branch…*): drawn in the error
    /// tone, and always through its dialog, never on the button.
    #[serde(default)]
    pub danger: bool,
    /// Why the action cannot be taken right now, in the reader's language
    /// (*Not mergeable: …*). `Some` draws the button disabled with this as
    /// its tooltip and accessible description, so the reader learns why
    /// rather than wondering where the button went. **The source's answer**,
    /// read in the adapter; the shell never decides it (ADR-0007).
    #[serde(default)]
    pub disabled: Option<String>,
    /// The dialog also offers the entity's own settings -- the view's
    /// [`Block::Settings`] of this entity -- to change for this one write,
    /// and sends only those the reader changed (a run's parameter overrides,
    /// #669).
    #[serde(default)]
    pub with_settings: bool,
    /// Answers the source fixes, by the name the op's payload reads them
    /// under: never drawn, handed to the shell's payload table with the
    /// dialog's values (issue #705). What lets one op be two actions --
    /// *Approve…* and *Request changes…* are both `submit_review`, told apart
    /// by `verdict` -- without the shell reading the label. A name here is
    /// never also a field's.
    #[serde(default)]
    #[ts(type = "Record<string, string>")]
    pub values: std::collections::BTreeMap<String, String>,
    /// The entity the write targets where it is not the view's own, as an
    /// entity id (issue #707): a branch's *New branch…* and *Open pull
    /// request…* are created in the branch's **repository**, the container
    /// those ops target. `None` targets the entity the view is of, as every
    /// action did before. The shell never derives it from the view's id; it
    /// takes this one as given, as it takes a [`Block::Settings`]' `entity`.
    /// Absent on the wire reads as `None`.
    #[serde(default)]
    pub entity: Option<String>,
    /// Whether the action sends the reader's pending line comments on the
    /// entity's diff (issue #709; [`Block::Diff`]'s `commentable`). Absent on
    /// the wire reads as [`LineComments::None`].
    #[serde(default)]
    pub line_comments: LineComments,
    /// The action may be taken on several rows at once (spec #2784, #2799):
    /// a [`TableRow`](crate::table::TableRow)'s action marked so makes its
    /// table draw a box on every row, and the rows the reader picks take it
    /// together, one write for each (CONTEXT.md *bulk action*). Only a table
    /// row's action is bulk-able. Off by default; left out of the wire when
    /// off, so a view that marks none reads as before. Interface 1.11.0 and
    /// newer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub bulk: bool,
    /// The items the action acts on, as entity ids (spec #2784, #2801).
    /// Pressed, it behaves as a bulk of them: one ask with their count, one
    /// write for each, and each item's echo on its row where one is drawn
    /// (CONTEXT.md *bulk action*). The shell takes the ids the view drew at
    /// the press, so an item that stops afterwards is not written to.
    /// *Recover all N…* on a banner or a problem block is one. Such an
    /// action is no row action and needs no picking: it stands off a table
    /// row, is not bulk-able, and names no [`entity`](Self::entity)
    /// (battery clause 39, [`SourceView::check_named_items`]). Empty by
    /// default; left out of the wire when empty, so a view that names none
    /// reads as before. Interface 1.11.0 and newer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub items: Vec<String>,
}

/// What a [`ViewAction`] does with the reader's pending line comments (issue
/// #709). The comments are the shell's -- written on a commentable
/// [`Block::Diff`] and kept until sent or discarded -- and the action only
/// says whether they go with it.
///
/// - `none`: The action never sends them (*Comment…*, *Merge…*).
/// - `sends`: The action sends them when there are some, and is drawn either
///   way (*Approve…*, *Request changes…*): its dialog lists what goes with it.
/// - `requires`: The action sends them and is drawn only while there are some
///   (*Submit review…*, a review that is the comments and nothing else).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum LineComments {
    #[default]
    None,
    Sends,
    Requires,
}

/// How a reader comments on a [`Block::Diff`]'s lines (issue #709).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Commenting {
    /// The [`WriteOp`](crate::WriteOp) identifier the comments are sent
    /// through (`submit_review`). The shell offers to comment only where the
    /// source's descriptor declares it and the shell can queue it, as for an
    /// action.
    pub write_op: String,
    /// The identifier a reply to one of the diff's threads goes through
    /// (`reply_to_thread`, #2277), on the threads that say they take one
    /// ([`LineThread::replies`](crate::diff::LineThread::replies)); `None`
    /// offers no reply. Absent on the wire reads as `None`.
    #[serde(default)]
    pub reply: Option<String>,
    /// The identifier resolving or reopening a thread goes through
    /// (`resolve_thread`, #2277), on every thread with an id; `None` where
    /// the source cannot resolve threads (Forgejo 17 has no endpoint for it).
    /// Absent on the wire reads as `None`.
    #[serde(default)]
    pub resolve: Option<String>,
    /// The head commit the diff's line comments are written against, in the
    /// source's spelling (#2276): the shell keeps the reader's unsent
    /// comments by pull request and this commit. `None` where the source did
    /// not say. Absent on the wire reads as `None`.
    #[serde(default)]
    pub head: Option<String>,
}

/// The two commits a [`Block::Diff`] is between (#2273, #2310, spec #2234
/// step 6): the diff is `base`'s tree to `head`'s.
///
/// `repository` is the entity both commits belong to, the one whose sections
/// read the diff between any two of its commits (`compare:<base>...<head>`)
/// and a file at one of them (`file@<sha>:<path>`), and whose byte read takes
/// a commit; at a whole sha each read stands at a fixed commit, so the app
/// keeps it (ADR-0032). A pull request's diff also lists its `commits`, newest
/// first, and the head the viewer last reviewed at (`reviewed`), which is
/// how a reader picks one commit, a range or *since my last review*.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct DiffRange {
    /// The repository's entity id.
    pub repository: String,
    /// The old side's commit, its whole sha: the merge base of a pull
    /// request, the commit before a range.
    pub base: String,
    /// The new side's commit, its whole sha.
    pub head: String,
    /// The commits from `base` (not included) to `head`, newest first, where
    /// the source lists them (a pull request's); empty otherwise.
    #[serde(default)]
    pub commits: Vec<RangeCommit>,
    /// The head's whole sha at the viewer's latest submitted review of a
    /// pull request; `None` for one the viewer never reviewed, and for any
    /// other diff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reviewed: Option<String>,
}

/// One commit of a [`DiffRange`]: its whole sha, its subject and a quiet
/// second reading (author, age) as a commit row has.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct RangeCommit {
    pub sha: String,
    pub title: String,
    pub meta: Option<String>,
}

impl ViewAction {
    /// An action that queues `write_op` on the button: no fields, no
    /// sentence, no tone. Struct-update syntax adds the rest.
    #[must_use]
    pub fn new(write_op: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            write_op: write_op.into(),
            label: label.into(),
            fields: Vec::new(),
            confirm: None,
            primary: false,
            danger: false,
            disabled: None,
            with_settings: false,
            values: std::collections::BTreeMap::new(),
            entity: None,
            line_comments: LineComments::None,
            bulk: false,
            items: Vec::new(),
        }
    }
}

/// One input of a [`ViewAction`]'s dialog. The reader's answer reaches the
/// shell's payload table as text under `name`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ActionField {
    /// The key the value is handed on under, in the op's own words
    /// (`"style"`, `"delete_branch"`). Unique within one action.
    pub name: String,
    /// The field's label, in the reader's language.
    pub label: String,
    /// How it asks: one line, several, one of a few, or a checkbox.
    pub kind: FieldKind,
    /// What the field starts with: a text's prefill, a choice's preselected
    /// option (`None` picks the first), a flag's `"true"` (`None` or anything
    /// else starts unchecked). A flag answers `"true"` or `"false"`.
    #[serde(default)]
    pub value: Option<String>,
    /// The dialog will not send without it: a text with something other than
    /// blanks in it, a choice with an option picked, a flag checked.
    #[serde(default)]
    pub required: bool,
    /// What an empty text field says (`"default branch"`).
    #[serde(default)]
    pub placeholder: Option<String>,
}

impl ActionField {
    /// A field with no prefill, not required, with no placeholder.
    #[must_use]
    pub fn new(name: impl Into<String>, label: impl Into<String>, kind: FieldKind) -> Self {
        Self {
            name: name.into(),
            label: label.into(),
            kind,
            value: None,
            required: false,
            placeholder: None,
        }
    }
}

/// How an [`ActionField`] asks. Internally tagged (`{"type": "choice", ...}`),
/// a union on `type` in the TypeScript mirror as [`Block`] is.
///
/// - `text`: One line. `suggestions` are offered as the reader types and none
///   is picked: a run's branch suggests the branches recent builds ran on.
/// - `long_text`: Several lines of Markdown: a description, a comment. Drawn as
///   a plain text area; the shell never renders it (ADR-0020 rule 5).
/// - `choice`: One of `options`, picked.
/// - `flag`: A checkbox.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum FieldKind {
    Text {
        #[serde(default)]
        suggestions: Vec<String>,
    },
    LongText,
    Choice {
        options: Vec<ChoiceOption>,
    },
    Flag,
}

/// One option of a [`FieldKind::Choice`]: the `value` the op takes, and the
/// `label` the reader sees.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ChoiceOption {
    /// What the op takes when this option is picked (`"squash"`).
    pub value: String,
    /// What the reader sees (`"Squash"`).
    pub label: String,
}

impl ChoiceOption {
    /// The option whose answer is `value`, shown as `label`.
    #[must_use]
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

/// One field of a [`Block::Form`] (spec #2870, #2872): an id, a label, what it
/// says under and beside itself, whether the reader may change it, and its
/// kind with its value as the source holds it. A queued *Save* carries the
/// changed fields' new values by `id`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct FormField {
    /// The name *Save* hands the field's value on under, in the source's own
    /// words. Not blank, apart from the form's other fields', and neither `id`
    /// nor one that starts with `knobas:` (battery clause 46).
    pub id: String,
    /// What the reader sees, in their language. Not blank (clause 46).
    pub label: String,
    /// A line under the field, what it is for. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    /// A short word beside the field, such as its unit (`km/h`). Left out
    /// when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hint: Option<String>,
    /// The reader can't change it: drawn as its value, never edited. Left out
    /// when `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub read_only: bool,
    /// How it asks, and the value the source holds.
    pub kind: FormKind,
}

/// A [`FormField`]'s kind and its value as the source holds it, internally
/// tagged (`{"type": "number", "value": "40"}`), a union on `type` in the
/// TypeScript mirror as [`FieldKind`] is. *Save* hands every value on as
/// text: on/off as `"true"` or `"false"`.
///
/// - `text`: one line.
/// - `long_text`: several lines, drawn as a plain text area.
/// - `number`: text the shell checks as a number before *Save* sends it; the
///   value as read is a number, or empty for none (battery clause 46).
/// - `choice`: one of `options`, by its value, which is among them (clause
///   46).
/// - `on_off`: a switch.
/// - `secret` (#2875): no value, only whether one is set. A form that holds
///   one saves by a source action the descriptor declares direct and no
///   check (clause 46), since a *Save* that changes it is sent directly.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum FormKind {
    Text {
        value: String,
        /// A value the adapter proposes to stand as an edit (#3019,
        /// `knobas:adapter@1.18.0` and later). Left out when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        proposed: Option<String>,
    },
    LongText {
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        proposed: Option<String>,
    },
    Number {
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        proposed: Option<String>,
    },
    Choice {
        value: String,
        options: Vec<ChoiceOption>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        proposed: Option<String>,
    },
    OnOff {
        value: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        proposed: Option<bool>,
    },
    /// A secret (#2875): no value, only whether one is `set`. The shell
    /// shows it empty, says *set* or *not set*, and a *Save* that changes it
    /// is a direct write. A secret can never be proposed: no view holds one.
    Secret { set: bool },
    /// A loose file (spec #2879, #2883, `knobas:adapter@1.16.0`): a
    /// message, edited as text and handed back as bytes. The view names it
    /// and carries none of its bytes; the shell reads them through
    /// [`Source::loose_bytes`](crate::Source::loose_bytes) when the form is
    /// drawn on a press, and keeps them for the session where it never
    /// changes. Its key and path are not blank (battery clause 50), and a
    /// *Save* that changes it is a direct write, so a form that holds one is
    /// saved by an action the descriptor declares direct and no check
    /// (clause 50). A component built against an earlier minor has the
    /// field dropped by the host.
    LooseFile { file: LooseFile },
}

impl FormKind {
    /// Whether this field carries a proposed value (#3019).
    #[must_use]
    pub const fn has_proposed(&self) -> bool {
        matches!(
            self,
            Self::Text {
                proposed: Some(_),
                ..
            } | Self::LongText {
                proposed: Some(_),
                ..
            } | Self::Number {
                proposed: Some(_),
                ..
            } | Self::Choice {
                proposed: Some(_),
                ..
            } | Self::OnOff {
                proposed: Some(_),
                ..
            }
        )
    }

    /// Drops any proposed value this field carries (#3019): what the host does
    /// for a component built before 1.18.0.
    pub fn clear_proposed(&mut self) {
        match self {
            Self::Text { proposed, .. }
            | Self::LongText { proposed, .. }
            | Self::Number { proposed, .. }
            | Self::Choice { proposed, .. } => *proposed = None,
            Self::OnOff { proposed, .. } => *proposed = None,
            Self::Secret { .. } | Self::LooseFile { .. } => {}
        }
    }
}

/// Where a [`Block::Form`]'s proposed values come from (#3019,
/// `knobas:adapter@1.18.0` and later): drawn over the form with *Nothing is
/// saved yet.* and *Dismiss*, the view state *Dismiss* and *Reset* return to,
/// and any secret fields the proposed version had differently that stay as they
/// are.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct FormProposal {
    /// Where the proposed values come from, in the adapter's words, such as
    /// `"The values of 24.06.2025, 08:28."` or `"The values of version 1."`.
    /// Not blank (battery clause 53).
    pub from: String,
    /// View state on the form's page and path that drops the proposal, opened
    /// by *Dismiss*, *Reset*, and once a *Save* lands. Sets only keys the page
    /// names (battery clause 53). Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub dismiss: Option<crate::page::ViewState>,
    /// Field ids of `secret` fields on this form that differed in the proposed
    /// version and stay as they are, since no view holds a secret. Each names
    /// a `secret` field of the form, once (battery clause 53). Left out when
    /// empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub unchanged_secrets: Vec<String>,
}

/// A source action a [`Block::Form`] sends (spec #2870): *Save*, which is
/// queued on the form's target, and *Test* (#2874).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct FormAction {
    /// The source action's id, one the descriptor declares in
    /// [`SourceDescriptor::source_actions`](crate::SourceDescriptor::source_actions)
    /// (battery clause 46).
    pub id: String,
    /// The button's words. `None` is the shell's *Save* or *Test*. Left out
    /// when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
    /// Why it can't be pressed now, as a [`ViewAction`]'s `disabled` says:
    /// the source's answer, drawn as the button's tooltip. Left out when
    /// `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub disabled: Option<String>,
    /// *Save*'s **ask** (spec #2879, #2882, `knobas:adapter@1.16.0` and
    /// later): the head of the sentence the shell asks once on the press,
    /// in the adapter's words, such as *Recover transfer T-4711*. The shell
    /// completes it with the changed fields by their labels: *Recover
    /// transfer T-4711 with changes to status?* Not blank (battery clause
    /// 49). `None`, the default, asks nothing. A component built against an
    /// earlier minor has it dropped by the host. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ask: Option<String>,
}

/// One label and its value.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Fact {
    pub label: String,
    pub value: String,
    /// Colour, only where something is wrong or moving (the Signal design).
    pub tone: Option<Tone>,
    /// The account of the person the fact names, where its label or value
    /// names them by the source's display name: what the app compares with
    /// the source's configured username, and what a write about them sends.
    /// A Gitea review's *approved by Mara Lindqvist* is `mara`. Absent on
    /// the wire when `None`, so a fact without one keeps its old shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub account: Option<String>,
}

/// One row of an [`Block::Entities`] list.
///
/// `entity_id` is an address only where the mirror holds that entity: the
/// adapter names what it would be, and the app clears it for an entity the
/// mirror does not hold, so the shell draws that row as plain text (ADR-0020
/// rule 7). `url` is the source's own page for the row, when it has one.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ViewRow {
    pub entity_id: Option<String>,
    pub title: String,
    /// A quiet second reading: a short sha, a time, a branch.
    pub meta: Option<String>,
    pub tone: Option<Tone>,
    /// A short state word drawn as a chip (`merged`, `failed`), coloured by
    /// `tone`.
    pub chip: Option<String>,
    pub url: Option<String>,
    /// Who the row is by, as the source names the account (#2311): a
    /// commit's author, for the avatar and name a last-commit strip draws.
    /// `meta` still reads in full without it. Absent on the wire when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub author: Option<String>,
    /// A commit another source may hold, named by where it lives rather than
    /// by an id (issue #665): a TeamCity change knows its sha and its VCS
    /// root's URL, and cannot see a Gitea mirror. **The app's to resolve, not
    /// the shell's to draw**: `entity_view` looks the commit's page up with
    /// the paste resolver and, where the mirror holds it, sets `entity_id`;
    /// either way it clears this field, so it never crosses to the shell.
    /// Absent on the wire when `None`, so a row without one is the shape it
    /// was before.
    ///
    /// Not in the generated TypeScript (`#[ts(skip)]`, #1326): it never reaches
    /// the shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub commit: Option<CommitHint>,
}

/// Where a commit lives, for [`ViewRow::commit`]: a git repository's URL as
/// the source knows it (a clone URL, `.git` and all, with no credential) and
/// the commit's full sha.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CommitHint {
    pub repo_url: String,
    pub sha: String,
}

/// One named value of a [`Block::Settings`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Setting {
    pub name: String,
    /// The value as the source holds it. Empty for a `secret` one: the
    /// adapter never sends a password's value to the shell.
    pub value: String,
    /// Set by something above this entity (a TeamCity project's parameter
    /// seen on a configuration).
    pub inherited: bool,
    pub secret: bool,
    /// Whether the block's `write_op` may change it.
    pub editable: bool,
    pub description: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_tree_sections_name_declared_kinds_and_two_spellings() {
        let declared = |kinds: &[&str], dir: &str, file: &str| DeclaredTreeSections {
            kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
            sections: TreeSections {
                dir: dir.to_owned(),
                file: file.to_owned(),
            },
        };
        let kinds = ["repo", "branch", "pr"];
        let good = declared(&["repo", "branch"], "files:", "file:");
        assert_eq!(check_tree_sections(&good, &kinds), Ok(()));
        assert_eq!(good.of("branch").map(|s| s.file), Some("file:".to_owned()));
        assert_eq!(good.of("pr"), None);
        let json: DeclaredTreeSections = serde_json::from_value(serde_json::json!({
            "kinds": ["repo"], "dir": "files:", "file": "file:"
        }))
        .unwrap();
        assert_eq!(json.sections.dir, "files:");
        for (bad, says) in [
            (declared(&[], "files:", "file:"), "no kind"),
            (declared(&["commit"], "files:", "file:"), "\"commit\""),
            (declared(&["repo", "repo"], "files:", "file:"), "twice"),
            (declared(&["repo"], " ", "file:"), "blank"),
            (declared(&["repo"], "x:", "x:"), "both"),
        ] {
            let error = check_tree_sections(&bad, &kinds).unwrap_err();
            assert!(error.contains(says), "{error}");
        }
    }

    /// One probe per field kind, and an action with every flag set. The match
    /// on [`FieldKind`] has no wildcard arm, so a new kind stops this module
    /// compiling until it has a probe here.
    fn every_action() -> Vec<ViewAction> {
        let fields = vec![
            ActionField {
                placeholder: Some("default branch".into()),
                ..ActionField::new(
                    "branch",
                    "Branch",
                    FieldKind::Text {
                        suggestions: vec!["feature/x".into()],
                    },
                )
            },
            ActionField {
                value: Some("Opened from knobas".into()),
                required: true,
                ..ActionField::new("body", "Description", FieldKind::LongText)
            },
            ActionField {
                value: Some("squash".into()),
                ..ActionField::new(
                    "style",
                    "Style",
                    FieldKind::Choice {
                        options: vec![
                            ChoiceOption::new("merge", "Merge commit"),
                            ChoiceOption::new("squash", "Squash"),
                        ],
                    },
                )
            },
            ActionField {
                value: Some("true".into()),
                ..ActionField::new("delete_branch", "Delete the branch", FieldKind::Flag)
            },
        ];
        for field in &fields {
            match field.kind {
                FieldKind::Text { .. }
                | FieldKind::LongText
                | FieldKind::Choice { .. }
                | FieldKind::Flag => {}
            }
        }
        vec![
            ViewAction {
                fields,
                confirm: Some("Merge feature/x into main?".into()),
                primary: true,
                with_settings: true,
                ..ViewAction::new("merge_pull_request", "Merge…")
            },
            ViewAction {
                values: [("verdict".to_owned(), "approve".to_owned())].into(),
                line_comments: LineComments::Sends,
                ..ViewAction::new("submit_review", "Approve…")
            },
            ViewAction {
                values: [("verdict".to_owned(), "comment".to_owned())].into(),
                line_comments: LineComments::Requires,
                ..ViewAction::new("submit_review", "Submit review…")
            },
            ViewAction {
                confirm: Some("Delete feature/x?".into()),
                danger: true,
                disabled: Some("Protected branch".into()),
                ..ViewAction::new("delete_branch", "Delete branch…")
            },
        ]
    }

    /// One probe per block variant. The match has **no wildcard arm**, so a
    /// new block stops this module compiling until it has a probe here --
    /// `every_write_op`'s device, for the same reason: a block dropped on the
    /// hop is a tab that arrives empty.
    fn every_block() -> Vec<Block> {
        let probes = vec![
            Block::Facts {
                facts: vec![
                    Fact {
                        label: "Commit".into(),
                        value: "c90d11a".into(),
                        tone: None,
                        account: None,
                    },
                    Fact {
                        label: "Outcome".into(),
                        value: "failed".into(),
                        tone: Some(Tone::Err),
                        account: None,
                    },
                ],
            },
            Block::Text {
                text: "PAY-231: jitter\n\n<b>not markup</b>".into(),
                markdown: true,
            },
            Block::Entities {
                title: Some("Parents".into()),
                rows: vec![
                    ViewRow {
                        entity_id: Some("gitea:tidewater/payout-service@c90d11".into()),
                        title: "PAY-231: jitter".into(),
                        meta: Some("c90d11a".into()),
                        tone: Some(Tone::Ok),
                        chip: Some("merged".into()),
                        url: Some("https://gitea.example/c/c90d11".into()),
                        commit: None,
                        author: None,
                    },
                    ViewRow {
                        entity_id: None,
                        title: "not mirrored".into(),
                        meta: None,
                        tone: None,
                        chip: None,
                        url: None,
                        commit: Some(CommitHint {
                            repo_url: "http://gitea:3000/tidewater/payout-service.git".into(),
                            sha: "179eb1fb0144c3b61ed482890f1a5f4e162736eb".into(),
                        }),
                        author: None,
                    },
                ],
            },
            Block::Diff {
                files: {
                    let mut files =
                        crate::diff::parse(include_str!("../fixtures/diff/whole-commit.diff"));
                    files[0].threads = vec![LineThread {
                        side: crate::ReviewSide::Old,
                        line: 3,
                        outdated: true,
                        comments: vec![LineComment {
                            author: "priya.nair".into(),
                            body: "Bound the `jitter`.".into(),
                            at: Some("2026-08-22T09:00:00Z".into()),
                            author_name: None,
                        }],
                        id: None,
                        resolved_by: None,
                        replies: false,
                        commit: None,
                        hunk: None,
                        resolved_by_name: None,
                    }];
                    files
                },
                truncated: true,
                commentable: Some(Commenting {
                    write_op: "submit_review".into(),
                    reply: None,
                    resolve: None,
                    head: None,
                }),
                gone: vec![FileThread {
                    path: "src/dropped.rs".into(),
                    thread: LineThread {
                        side: crate::ReviewSide::New,
                        line: 7,
                        outdated: true,
                        comments: vec![LineComment {
                            author: "jonas.becker".into(),
                            body: "Why a second retry loop?".into(),
                            at: None,
                            author_name: None,
                        }],
                        id: None,
                        resolved_by: None,
                        replies: false,
                        commit: None,
                        hunk: None,
                        resolved_by_name: None,
                    },
                }],
                range: Some(DiffRange {
                    repository: "gitea-main:tidewater/payout-service".into(),
                    base: "907900b245f2941018dfd3ee155b876ef701c10a".into(),
                    head: "1262a5b61048aaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
                    commits: vec![RangeCommit {
                        sha: "1262a5b61048aaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
                        title: "Jitter".into(),
                        meta: Some("mara · 5 h ago".into()),
                    }],
                    reviewed: Some("97cb5a8667f8aac8e6cdaeff83ffec9574f56a4b".into()),
                }),
            },
            Block::Log {
                text: "[12:00:01] Step 1/3\n[12:00:09] FAILED".into(),
                truncated: true,
            },
            Block::Settings {
                title: Some("Parameters".into()),
                entity: "teamcity:buildType:Payout_Build".into(),
                write_op: "set_parameter".into(),
                values: vec![Setting {
                    name: "env.RETRIES".into(),
                    value: "5".into(),
                    inherited: true,
                    secret: false,
                    editable: true,
                    description: Some("how often".into()),
                }],
            },
            Block::Actions {
                actions: every_action(),
            },
            Block::Tree {
                trail: vec![
                    Crumb {
                        name: "main".into(),
                        section: "files".into(),
                    },
                    Crumb {
                        name: "src".into(),
                        section: "files:src".into(),
                    },
                ],
                entries: vec![
                    TreeEntry {
                        name: "lib".into(),
                        kind: EntryKind::Dir,
                        size: None,
                        section: Some("files:src/lib".into()),
                    },
                    TreeEntry {
                        name: "main.rs".into(),
                        kind: EntryKind::File,
                        size: Some(120),
                        section: Some("file:src/main.rs".into()),
                    },
                    TreeEntry {
                        name: "current".into(),
                        kind: EntryKind::Symlink,
                        size: Some(7),
                        section: Some("file:src/current".into()),
                    },
                    TreeEntry {
                        name: "vendor".into(),
                        kind: EntryKind::Submodule,
                        size: None,
                        section: None,
                    },
                ],
                truncated: true,
                url: Some("https://gitea.example/o/r/src/branch/main/src".into()),
                paths: Some("paths".into()),
                commit: None,
                read_alone: Some(true),
            },
            Block::File {
                trail: vec![Crumb {
                    name: "README.md".into(),
                    section: "file:README.md".into(),
                }],
                path: "README.md".into(),
                text: "# hi\n".into(),
                language: Some("markdown".into()),
                size: 5,
                truncated: true,
                binary: false,
                url: Some("https://gitea.example/o/r/src/branch/main/README.md".into()),
                sha: Some("8c2ac7f1e6c4a3b2d1e0f9a8b7c6d5e4f3a2b1c0".into()),
                commit: Some("1f0e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c".into()),
            },
            Block::PageHead {
                crumbs: vec![
                    PageCrumb {
                        name: "Reefer lane".into(),
                        path: Some("lane/reefer".into()),
                    },
                    PageCrumb {
                        name: "reefer-89806319".into(),
                        path: None,
                    },
                ],
                title: "Discharge QWRU 1234567".into(),
                chip: Some("running".into()),
                tone: Some(Tone::Info),
                sub: Some("Step 3 of 4: Lift".into()),
                facts: vec![Fact {
                    label: "Lane".into(),
                    value: "Reefer lane".into(),
                    tone: Some(Tone::Warn),
                    account: None,
                }],
                actions: every_action(),
                tabs: vec![
                    PageTab {
                        name: "Transfers".into(),
                        key: "tab".into(),
                        value: None,
                    },
                    PageTab {
                        name: "Lanes".into(),
                        key: "tab".into(),
                        value: Some("lanes".into()),
                    },
                ],
                pace: Some(crate::page::Pace::TwoSeconds),
                keys: vec![],
            },
            Block::Table {
                id: String::new(),
                columns: vec![
                    TableColumn {
                        label: String::new(),
                        kind: ColumnKind::State,
                        width: Some(Size::Pixels { px: 26 }),
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                    TableColumn {
                        label: "Transfer".into(),
                        kind: ColumnKind::Key,
                        width: Some(Size::Between {
                            least: 160,
                            most: Some(220),
                        }),
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                    TableColumn {
                        label: "Lane".into(),
                        kind: ColumnKind::Text,
                        width: Some(Size::Fraction { fr: 2 }),
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                    TableColumn {
                        label: "Container".into(),
                        kind: ColumnKind::Mono,
                        width: Some(Size::Wrap { px: 120 }),
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                    TableColumn {
                        label: "Step".into(),
                        kind: ColumnKind::Steps,
                        width: Some(Size::Between {
                            least: 90,
                            most: None,
                        }),
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                    TableColumn {
                        label: "Moves".into(),
                        kind: ColumnKind::Number,
                        width: None,
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                    TableColumn {
                        label: "Started".into(),
                        kind: ColumnKind::Instant,
                        width: None,
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                    TableColumn {
                        label: "Took".into(),
                        kind: ColumnKind::Duration,
                        width: None,
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                    TableColumn {
                        label: "Manifest".into(),
                        kind: ColumnKind::Size,
                        width: None,
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                    TableColumn {
                        label: "Called".into(),
                        kind: ColumnKind::Chip,
                        width: None,
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                    TableColumn {
                        label: "Ran".into(),
                        kind: ColumnKind::Span,
                        width: None,
                        grain: None,
                        searched: false,
                        since: None,
                        align: None,
                    },
                ],
                rows: vec![TableRow {
                    key: "reefer-89806319".into(),
                    cells: vec![
                        Some(ViewValue::State {
                            word: "running".into(),
                            tone: Tone::Info,
                            below: Some(crate::call_tree::CallState {
                                word: "1 failed under it".into(),
                                tone: Tone::Err,
                            }),
                        }),
                        Some(ViewValue::Key {
                            key: "reefer-89806319".into(),
                            second: Some("Discharge".into()),
                        }),
                        Some(ViewValue::Text {
                            text: "Reefer lane".into(),
                        }),
                        Some(ViewValue::Mono {
                            text: "QWRU 1234567".into(),
                        }),
                        Some(ViewValue::Steps {
                            step: 3,
                            of: 4,
                            tone: Tone::Info,
                        }),
                        Some(ViewValue::Number { number: -2 }),
                        Some(ViewValue::Instant {
                            at: "2026-12-01T11:59:40Z".into(),
                        }),
                        Some(ViewValue::Duration {
                            seconds: 20,
                            since: Some("2026-12-01T11:59:40Z".into()),
                        }),
                        Some(ViewValue::Size { bytes: 2048 }),
                        None,
                        Some(ViewValue::Chip(Chip {
                            context: "Inbound".into(),
                            name: "Weigh".into(),
                            count: Some(10),
                            path: Some("transfer/reefer-89806319".into()),
                            state: [("tab".to_owned(), vec!["trace".to_owned()])].into(),
                            gone: false,
                        })),
                        Some(ViewValue::Chip(Chip {
                            context: String::new(),
                            name: "Retired".into(),
                            count: None,
                            path: None,
                            state: crate::page::ViewState::new(),
                            gone: true,
                        })),
                        Some(ViewValue::Span {
                            from: "2026-12-01T11:59:40Z".into(),
                            to: None,
                            pieces: vec![SpanPiece {
                                from: "2026-12-01T11:59:40Z".into(),
                                to: "2026-12-01T11:59:50Z".into(),
                            }],
                        }),
                    ],
                    path: Some("transfer/reefer-89806319".into()),
                    entity: Some("yard:reefer-89806319".into()),
                    actions: vec![ViewAction {
                        write_op: crate::SOURCE_ACTION.into(),
                        label: "Pause".into(),
                        fields: Vec::new(),
                        confirm: None,
                        primary: false,
                        danger: false,
                        disabled: None,
                        with_settings: false,
                        values: std::collections::BTreeMap::from([(
                            "id".to_owned(),
                            "pause_transfer".to_owned(),
                        )]),
                        entity: None,
                        line_comments: LineComments::None,
                        bulk: false,
                        items: Vec::new(),
                    }],
                    links: vec![PageLink {
                        label: "Messages".into(),
                        path: "transfer/reefer-89806319".into(),
                        state: [("tab".to_owned(), vec!["messages".to_owned()])].into(),
                    }],
                    state: Default::default(),
                    tone: None,
                }],
                empty: "No transfer started in the last 30 minutes.".into(),
                no_match: Some("No transfer is in that state.".into()),
                older: Some(TableOlder {
                    more: "Older transfers".into(),
                    start: "The start of the yard's history.".into(),
                }),
                total: None,
            },
            Block::Filters {
                pills: vec![FilterPill {
                    label: "Failed".into(),
                    key: "state".into(),
                    value: "failed".into(),
                    count: Some(1_204),
                    tone: Some(Tone::Err),
                }],
                search: Some(FilterSearch {
                    key: "q".into(),
                    label: "Find a transfer by its key".into(),
                    field: Some(SearchField {
                        key: "in".into(),
                        label: "Search in".into(),
                        options: vec![
                            SearchFieldOption {
                                label: "Key".into(),
                                value: None,
                            },
                            SearchFieldOption {
                                label: "Lane".into(),
                                value: Some("lane".into()),
                            },
                        ],
                    }),
                    ask: None,
                }),
                range: Some(FilterRange {
                    key: "range".into(),
                    label: "Started".into(),
                    options: vec![
                        RangeOption {
                            label: "Last 30 minutes".into(),
                            value: None,
                        },
                        RangeOption {
                            label: "Last 10 minutes".into(),
                            value: Some("10m".into()),
                        },
                    ],
                }),
                note: Some("The search matches a part of a transfer's key.".into()),
            },
            Block::Note {
                text: "The gate is closed.".into(),
                tone: Some(Tone::Warn),
                actions: vec![ViewAction::new("source_action", "Open the gate")],
            },
            Block::Stack {
                blocks: vec![Block::Text {
                    text: "Reefer lane".into(),
                    markdown: false,
                }],
            },
            Block::Columns {
                columns: vec![
                    Column {
                        width: Some(Size::Fraction { fr: 2 }),
                        block: Box::new(Block::Facts { facts: vec![] }),
                    },
                    Column {
                        width: None,
                        block: Box::new(Block::Stack { blocks: vec![] }),
                    },
                ],
            },
            Block::SidePanel {
                width: Some(Size::Between {
                    least: 200,
                    most: Some(280),
                }),
                panel: Box::new(Block::Facts { facts: vec![] }),
                main: Box::new(Block::Note {
                    text: "Nothing waits.".into(),
                    tone: None,
                    actions: vec![],
                }),
            },
            Block::Timeline {
                entries: vec![
                    TimelineEntry {
                        at: "2026-12-01T11:59:40.250Z".into(),
                        tone: Tone::Info,
                        heading: true,
                        label: "Lift".into(),
                        text: "Step 1 of 3".into(),
                        chips: vec![],
                        changes: vec![
                            EntryChange {
                                name: "status".into(),
                                before: Some(HeldValue::Text {
                                    text: "unlashing".into(),
                                    cut: false,
                                }),
                                after: Some(HeldValue::Text {
                                    text: "lifting".into(),
                                    cut: true,
                                }),
                                local: None,
                            },
                            EntryChange {
                                name: "statusIn".into(),
                                before: None,
                                after: Some(HeldValue::File {
                                    file: LooseFile {
                                        key: "m-1".into(),
                                        path: "Restow/statusIn".into(),
                                        content_type: Some("application/gzip".into()),
                                        size: Some(213),
                                        unchanging: true,
                                        follows: None,
                                        item: None,
                                    },
                                    opens: PageLink {
                                        label: "gzip · 213 B".into(),
                                        path: "transfer/rail-1".into(),
                                        state: [("tab".to_owned(), vec!["messages".to_owned()])]
                                            .into(),
                                    },
                                    tag: None,
                                }),
                                local: Some("local to Lift".into()),
                            },
                        ],
                    },
                    TimelineEntry {
                        at: "2026-12-01T11:59:41.007Z".into(),
                        tone: Tone::Err,
                        heading: false,
                        label: "Lift".into(),
                        text: "Lift failed. The crane did not answer.".into(),
                        chips: vec![TimelineChip {
                            label: "crane-4".into(),
                            path: "crane/crane-4".into(),
                            state: [("tab".to_owned(), vec!["trace".to_owned()])].into(),
                        }],
                        changes: vec![],
                    },
                ],
                total: Some(1204),
                focus: Some(1),
                start: Some(702),
                earlier: Some(EarlierLink {
                    label: "Read the 500 before".into(),
                    state: [("from".to_owned(), vec!["202".to_owned()])].into(),
                }),
                later: Some(EarlierLink {
                    label: "Read the newest".into(),
                    state: [("tab".to_owned(), vec!["trace".to_owned()])].into(),
                }),
            },
            Block::Steps {
                steps: vec![
                    Step {
                        name: "Load".into(),
                        tone: Tone::Ok,
                        tip: "Load, step 1 of 2".into(),
                        state: Some(
                            [
                                ("tab".to_owned(), vec!["trace".to_owned()]),
                                ("entry".to_owned(), vec!["0".to_owned()]),
                            ]
                            .into(),
                        ),
                        passes: vec![],
                        looped: None,
                    },
                    Step {
                        name: "Weigh".into(),
                        tone: Tone::Err,
                        tip: "Weigh, step 2 of 2".into(),
                        state: None,
                        passes: vec![
                            StepPass {
                                label: Some("B01".into()),
                                number: None,
                                tone: Tone::Ok,
                                tip: None,
                                state: Some([("entry".to_owned(), vec!["2".to_owned()])].into()),
                            },
                            StepPass {
                                label: Some("B02".into()),
                                number: None,
                                tone: Tone::Err,
                                tip: Some("Weigh failed".into()),
                                state: None,
                            },
                        ],
                        looped: None,
                    },
                ],
                window: Some(ViewWindow {
                    first: 27,
                    last: 526,
                    total: 527,
                }),
            },
            Block::Problem {
                heading: "Lift".into(),
                detail: Some("The crane did not answer within 30 s.".into()),
                context: Some("2 other transfers of the Rail lane wait at Lift.".into()),
                actions: vec![ViewAction {
                    confirm: Some("Retry rail-1 from Lift?".into()),
                    ..ViewAction::new(crate::SOURCE_ACTION, "Retry…")
                }],
                links: vec![PageLink {
                    label: "Message read: statusIn".into(),
                    path: "transfer/rail-1".into(),
                    state: [
                        ("message".to_owned(), vec!["rail-1-m1".to_owned()]),
                        ("tab".to_owned(), vec!["messages".to_owned()]),
                    ]
                    .into(),
                }],
            },
            Block::FileList {
                files: vec![
                    FileListEntry {
                        file: LooseFile {
                            key: "m-1".into(),
                            path: "Shipping/desadvIn".into(),
                            content_type: Some("application/xml".into()),
                            size: Some(812),
                            unchanging: true,
                            item: Some(LooseItem {
                                kind: "message".into(),
                                key: "m-1".into(),
                            }),
                            follows: None,
                        },
                        line: Some("Map to DESADV".into()),
                    },
                    FileListEntry {
                        file: LooseFile {
                            key: "m-2".into(),
                            path: "Shipping/statusIn".into(),
                            content_type: None,
                            size: None,
                            unchanging: false,
                            item: None,
                            follows: Some("m-1".into()),
                        },
                        line: None,
                    },
                ],
                pick: "message".into(),
                opens: Some([("tab".to_owned(), vec!["messages".to_owned()])].into()),
                total: Some(7),
                window: Some(ViewWindow {
                    first: 27,
                    last: 526,
                    total: 527,
                }),
            },
            Block::ValuesByStep {
                view: None,
                pick: None,
                open: None,
                columns: vec![ValueColumn {
                    label: Some("B03".into()),
                    tone: Tone::Err,
                    first: 27,
                    last: 29,
                    state: Some([("tab".to_owned(), vec!["trace".to_owned()])].into()),
                    number: None,
                    kind: None,
                    began: None,
                    ended: None,
                    looped: Some("once for each box".into()),
                    passes: vec![ValueColumn {
                        label: Some("box 1".into()),
                        tone: Tone::Ok,
                        first: 27,
                        last: 28,
                        state: None,
                        number: None,
                        kind: None,
                        began: None,
                        ended: None,
                        looped: None,
                        passes: Vec::new(),
                        keeps: Vec::new(),
                        called: Vec::new(),
                        lines: vec![ValueLine {
                            tone: Tone::Warn,
                            text: "Weighed twice".into(),
                            chips: Vec::new(),
                        }],
                        runs: Vec::new(),
                    }],
                    runs: vec![
                        ValueRun {
                            first: 27,
                            last: 27,
                        },
                        ValueRun {
                            first: 29,
                            last: 29,
                        },
                    ],
                    keeps: vec!["boxes".into(), "box".into()],
                    called: vec![Chip {
                        context: "Lane rail".into(),
                        name: "Restow".into(),
                        count: Some(2),
                        path: None,
                        state: [("tab".to_owned(), vec!["trace".to_owned()])].into(),
                        gone: false,
                    }],
                    lines: Vec::new(),
                }],
                writes: vec![ValueWrite {
                    name: "statusIn".into(),
                    local: Some("local to Scan".into()),
                    entry: 28,
                    at: "2026-12-01T11:59:40.250Z".into(),
                    before: Some(HeldValue::Text {
                        text: "a list".into(),
                        cut: true,
                    }),
                    after: Some(HeldValue::File {
                        file: LooseFile {
                            key: "m-1".into(),
                            path: "Shipping/statusIn".into(),
                            content_type: None,
                            size: Some(213),
                            unchanging: true,
                            item: None,
                            follows: None,
                        },
                        opens: PageLink {
                            label: "statusIn".into(),
                            path: "order/7".into(),
                            state: [("message".to_owned(), vec!["m-1".to_owned()])].into(),
                        },
                        tag: None,
                    }),
                    side: None,
                    expression: None,
                }],
                before: Some(ValuesBefore {
                    label: "Before entry 27".into(),
                    values: vec![NamedValue {
                        name: "status".into(),
                        local: None,
                        value: HeldValue::Text {
                            text: "valid".into(),
                            cut: false,
                        },
                    }],
                }),
                focus: Some(27),
                stands: Some(29),
                window: Some(ViewWindow {
                    first: 27,
                    last: 526,
                    total: 527,
                }),
                earlier: Some(EarlierLink {
                    label: "Read the 500 before".into(),
                    state: [("from".to_owned(), vec!["0".to_owned()])].into(),
                }),
                later: Some(EarlierLink {
                    label: "Read the newest".into(),
                    state: crate::page::ViewState::new(),
                }),
                keys: vec!["container".into()],
                unset: vec!["sealedBy".into()],
                values: None,
            },
            Block::Picture {
                file: LooseFile {
                    key: "model-load".into(),
                    path: "Load/model".into(),
                    content_type: Some("image/png".into()),
                    size: Some(4012),
                    unchanging: true,
                    follows: None,
                    item: None,
                },
                width: Some(720),
                height: Some(120),
                marks: vec![PictureMark {
                    x: 40,
                    y: 30,
                    width: 96,
                    height: 48,
                    shape: Some(MarkShape::Box),
                    radius: Some(5),
                    label: "1".into(),
                    tone: Tone::Err,
                    count: Some(6),
                    tip: Some("Load, step 1 of 2".into()),
                    state: Some([("tab".to_owned(), vec!["trace".to_owned()])].into()),
                    detail: Some(MarkDetail {
                        facts: vec![Fact {
                            label: "Took".into(),
                            value: "4 s".into(),
                            tone: None,
                            account: None,
                        }],
                        called: Vec::new(),
                    }),
                }],
                dialog: Some("Model".into()),
                heading: None,
            },
            Block::Form {
                item: Some("yard:lane-reefer".into()),
                title: Some("Reefer lane".into()),
                fields: vec![FormField {
                    id: "speed".into(),
                    label: "Speed limit".into(),
                    description: Some("The fastest a transfer moves".into()),
                    hint: Some("km/h".into()),
                    read_only: true,
                    kind: FormKind::Number {
                        value: "25".into(),
                        proposed: None,
                    },
                }],
                save: FormAction {
                    id: "save_lane".into(),
                    label: Some("Store".into()),
                    disabled: Some("Not now".into()),
                    ask: Some("Store the reefer lane".into()),
                },
                test: Some(FormAction {
                    id: "test_lane".into(),
                    label: None,
                    disabled: None,
                    ask: None,
                }),
                after: Some([("tab".to_owned(), vec!["trace".to_owned()])].into()),
                proposal: None,
            },
            Block::CallTree {
                rows: vec![crate::call_tree::CallRow {
                    state: Some(crate::call_tree::CallState {
                        word: "done".into(),
                        tone: Tone::Ok,
                    }),
                    below: Some(crate::call_tree::CallState {
                        word: "1 failed under it".into(),
                        tone: Tone::Err,
                    }),
                    quiet: vec![ViewValue::Instant {
                        at: "2026-12-15T09:00:00Z".into(),
                    }],
                    rows: vec![
                        crate::call_tree::CallRow {
                            here: true,
                            unsent: Some(crate::call_tree::Unsent { count: Some(130) }),
                            ..crate::call_tree::CallRow::of(
                                "b",
                                Chip {
                                    context: "Orders".into(),
                                    name: "create api".into(),
                                    count: Some(130),
                                    path: Some("process/b".into()),
                                    state: [("tab".to_owned(), vec!["trace".to_owned()])].into(),
                                    gone: false,
                                },
                            )
                        },
                        crate::call_tree::CallRow::line("c", "No longer on the server"),
                    ],
                    ..crate::call_tree::CallRow::of(
                        "a",
                        Chip {
                            context: "Orders".into(),
                            name: "order".into(),
                            count: None,
                            path: None,
                            state: crate::page::ViewState::new(),
                            gone: false,
                        },
                    )
                }],
            },
        ];
        for block in &probes {
            match block {
                Block::Timeline { .. }
                | Block::Problem { .. }
                | Block::Steps { .. }
                | Block::Note { .. }
                | Block::Stack { .. }
                | Block::Columns { .. }
                | Block::SidePanel { .. }
                | Block::Filters { .. }
                | Block::Table { .. }
                | Block::PageHead { .. }
                | Block::Facts { .. }
                | Block::Text { .. }
                | Block::Entities { .. }
                | Block::Diff { .. }
                | Block::Log { .. }
                | Block::Settings { .. }
                | Block::Actions { .. }
                | Block::Tree { .. }
                | Block::File { .. }
                | Block::FileList { .. }
                | Block::ValuesByStep { .. }
                | Block::Picture { .. }
                | Block::Form { .. }
                | Block::CallTree { .. }
                | Block::Panel { .. }
                | Block::Lead { .. }
                | Block::Links { .. } => {}
            }
        }
        probes
    }

    /// One section of `blocks`.
    fn section(blocks: Vec<Block>) -> ViewSection {
        ViewSection {
            id: "page".into(),
            title: "Page".into(),
            count: None,
            deferred: false,
            blocks,
        }
    }

    /// A form of the five kinds, as the fixture's lane draws it (#2872).
    fn a_form() -> Block {
        serde_json::from_value(serde_json::json!({
            "type": "form", "item": "yard:lane-reefer", "title": "Reefer lane",
            "fields": [
                { "id": "name", "label": "Name", "kind": { "type": "text", "value": "Reefer lane" } },
                { "id": "note", "label": "Note", "kind": { "type": "long_text", "value": "" } },
                { "id": "speed", "label": "Speed limit", "hint": "km/h", "kind": { "type": "number", "value": "25" } },
                { "id": "mode", "label": "Mode", "kind": { "type": "choice", "value": "day",
                  "options": [{ "value": "day", "label": "Day" }, { "value": "night", "label": "Night" }] } },
                { "id": "night", "label": "Night shifts", "read_only": true, "kind": { "type": "on_off", "value": false } },
            ],
            "save": { "id": "save_lane" },
        }))
        .expect("a form")
    }

    /// #2872: a form's fields are named apart and labelled, a choice holds a
    /// value among its options, a number one that is a number, and *Save*
    /// and *Test* name source actions the descriptor declares (clause 46).
    #[test]
    fn a_form_keeps_its_shape() {
        let declared = [
            "save_lane".to_owned(),
            "test_lane".to_owned(),
            "store_lane".to_owned(),
        ];
        let direct = [
            crate::direct::DirectDecl::new("test_lane").checking(),
            crate::direct::DirectDecl::new("store_lane"),
        ];
        let view = |form: Block| SourceView::new(vec![section(vec![form])]);
        let with = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut json = serde_json::to_value(a_form()).unwrap();
            change(&mut json);
            view(serde_json::from_value(json).unwrap())
        };
        assert_eq!(view(a_form()).check_forms(&declared, &direct), Ok(()));
        // Inside an arrangement too.
        let side = Block::SidePanel {
            width: None,
            panel: Box::new(Block::Text {
                text: "v1".into(),
                markdown: false,
            }),
            main: Box::new(a_form()),
        };
        assert_eq!(view(side).check_forms(&declared, &direct), Ok(()));
        // What breaks the form, and the words of the clause it breaks.
        type Break = fn(&mut serde_json::Value);
        let cases: [(Break, &str); 12] = [
            (
                |f| f["test"] = serde_json::json!({ "id": "save_lane" }),
                "the test of form \"Reefer lane\" is source action \"save_lane\", which the descriptor does not \
                 declare as a direct check",
            ),
            (
                |f| f["test"] = serde_json::json!({ "id": "store_lane" }),
                "the test of form \"Reefer lane\" is source action \"store_lane\", which the descriptor does not \
                 declare as a direct check",
            ),
            (
                |f| f["fields"][1]["id"] = " ".into(),
                "field 2 (\"Note\") of form \"Reefer lane\" has a blank id",
            ),
            (
                |f| f["fields"][1]["id"] = "name".into(),
                "two fields of form \"Reefer lane\" share the id \"name\"",
            ),
            (
                |f| f["fields"][0]["label"] = "".into(),
                "field \"name\" of form \"Reefer lane\" has a blank label",
            ),
            (
                |f| f["fields"][3]["kind"]["value"] = "dusk".into(),
                "choice \"mode\" of form \"Reefer lane\" holds \"dusk\", which is none of its options' values",
            ),
            (
                |f| f["fields"][2]["kind"]["value"] = "fast".into(),
                "number \"speed\" of form \"Reefer lane\" holds \"fast\", which is no number",
            ),
            (
                |f| f["save"]["id"] = "store".into(),
                "the save of form \"Reefer lane\" is source action \"store\", which the descriptor does not declare",
            ),
            (
                |f| f["test"] = serde_json::json!({ "id": "check" }),
                "the test of form \"Reefer lane\" is source action \"check\", which the descriptor does not declare",
            ),
            (
                |f| {
                    f["title"] = serde_json::Value::Null;
                    f["fields"][1]["id"] = "name".into();
                },
                "two fields of form 1 share the id \"name\"",
            ),
            (
                |f| f["fields"][1]["id"] = "id".into(),
                "field \"id\" of form \"Reefer lane\" has an id knobas keeps for itself",
            ),
            (
                |f| f["fields"][1]["id"] = "knobas:address".into(),
                "field \"knobas:address\" of form \"Reefer lane\" has an id knobas keeps for itself",
            ),
        ];
        for (change, words) in cases {
            let broken = with(&change);
            let error = broken.check_forms(&declared, &direct).expect_err(words);
            assert!(error.starts_with(words), "{error}");
        }
        // A number left empty holds none, and that is no error.
        assert_eq!(
            with(&|f| f["fields"][2]["kind"]["value"] = "".into()).check_forms(&declared, &direct),
            Ok(())
        );
        assert_eq!(
            with(&|f| f["test"] = serde_json::json!({ "id": "test_lane", "label": "Try" }))
                .check_forms(&declared, &direct),
            Ok(())
        );
        // #2875: a secret carries only whether one is set, and a form that
        // holds one saves by an action declared direct and no check, since a
        // save that changes it is a direct write.
        let secret = |f: &mut serde_json::Value| {
            f["fields"].as_array_mut().unwrap().push(serde_json::json!({
                "id": "gate", "label": "Gate code", "kind": { "type": "secret", "set": true },
            }));
        };
        let with_secret = |save: &'static str| {
            with(&move |f| {
                secret(f);
                f["save"]["id"] = save.into();
            })
        };
        assert_eq!(
            with_secret("store_lane").check_forms(&declared, &direct),
            Ok(())
        );
        for save in ["save_lane", "test_lane"] {
            let error = with_secret(save)
                .check_forms(&declared, &direct)
                .expect_err(save);
            assert!(
                error.starts_with(&format!(
                    "form \"Reefer lane\" holds the secret \"gate\" and is saved by source action \
                     {save:?}, which the descriptor does not declare as a direct write"
                )),
                "{error}"
            );
        }
        let wire = serde_json::to_value(match with_secret("store_lane").every_block().first() {
            Some(Block::Form { fields, .. }) => fields[5].kind.clone(),
            other => panic!("{other:?}"),
        })
        .unwrap();
        assert_eq!(wire, serde_json::json!({ "type": "secret", "set": true }));
    }

    /// #2872: a form's optional parts are left out on the wire when unset,
    /// and read back as unset when absent.
    #[test]
    fn a_form_leaves_out_what_is_unset() {
        let json = serde_json::to_value(a_form()).unwrap();
        assert_eq!(
            json["fields"][0],
            serde_json::json!({ "id": "name", "label": "Name", "kind": { "type": "text", "value": "Reefer lane" } })
        );
        assert_eq!(json["save"], serde_json::json!({ "id": "save_lane" }));
        assert!(json.get("test").is_none(), "{json}");
        let bare: Block = serde_json::from_value(serde_json::json!({
            "type": "form", "fields": [], "save": { "id": "save_lane" },
        }))
        .unwrap();
        assert_eq!(
            bare,
            Block::Form {
                item: None,
                title: None,
                fields: vec![],
                save: FormAction {
                    id: "save_lane".into(),
                    label: None,
                    disabled: None,
                    ask: None,
                },
                test: None,
                after: None,
                proposal: None,
            }
        );
    }

    /// #2882 (1.16.0, clause 49): a form's *Save* may carry an ask and the
    /// form an address after, each left out when unset; the ask has words,
    /// the address after sets only keys its page names, and no button the
    /// shell would queue offers a direct-only action.
    #[test]
    fn a_direct_only_action_is_offered_only_by_a_form() {
        let direct = [crate::direct::DirectDecl::new("recover").only()];
        let keys = ["tab".to_owned()];
        let recovery = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut form = serde_json::json!({
                "type": "form", "item": "yard:T-4711",
                "fields": [{ "id": "status", "label": "status", "kind": { "type": "text", "value": "held" } }],
                "save": { "id": "recover", "label": "Recover", "ask": "Recover transfer T-4711" },
                "after": {},
            });
            change(&mut form);
            SourceView::new(vec![section(vec![serde_json::from_value(form).unwrap()])])
        };
        let view = recovery(&|_| {});
        assert_eq!(view.check_direct_only(&direct, &keys), Ok(()));
        let Block::Form { save, after, .. } = &view.sections[0].blocks[0] else {
            panic!("a form")
        };
        assert_eq!(save.ask.as_deref(), Some("Recover transfer T-4711"));
        assert_eq!(after.as_ref(), Some(&crate::page::ViewState::new()));
        let wire = serde_json::to_value(&view.sections[0].blocks[0]).unwrap();
        assert_eq!(wire["after"], serde_json::json!({}));
        assert_eq!(wire["save"]["ask"], "Recover transfer T-4711");
        // Left out when unset, and read back as unset when absent.
        let plain = serde_json::to_value(a_form()).unwrap();
        assert!(
            plain.get("after").is_none() && plain["save"].get("ask").is_none(),
            "{plain}"
        );
        let refused = |change: &dyn Fn(&mut serde_json::Value), why: &str| {
            let error = recovery(change)
                .check_direct_only(&direct, &keys)
                .unwrap_err();
            assert!(error.contains(why), "{error}");
        };
        refused(
            &|f| f["save"]["ask"] = " ".into(),
            "has an ask with no words",
        );
        refused(
            &|f| f["after"] = serde_json::json!({ "step": ["2"] }),
            "names an address after that sets key \"step\", which its page does not name",
        );
        // A direct-only action on a button the shell would queue.
        let mut queued = recovery(&|_| {});
        queued.actions.push(ViewAction {
            values: [("id".to_owned(), "recover".to_owned())].into(),
            ..ViewAction::new(crate::SOURCE_ACTION, "Recover with changes")
        });
        let error = queued.check_direct_only(&direct, &keys).unwrap_err();
        assert!(
            error.contains("the toolbar offers source action \"recover\", which the descriptor declares direct only"),
            "{error}"
        );
    }

    /// #2883 (1.16.0, clause 50): a loose-file field carries a loose file,
    /// `{"type": "loose_file", "file": …}`, which names a key and a path,
    /// and a form that holds one is saved by a direct write; its item is of
    /// a kind the source declares (clause 43), as any loose file's is.
    #[test]
    fn a_loose_file_field_names_a_loose_file_and_is_saved_direct() {
        let direct = [crate::direct::DirectDecl::new("recover").only()];
        let recovery = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut form = serde_json::json!({
                "type": "form", "item": "yard:T-4711",
                "fields": [
                    { "id": "status", "label": "status", "kind": { "type": "text", "value": "held" } },
                    { "id": "ordersOut", "label": "ordersOut", "kind": { "type": "loose_file",
                      "file": { "key": "T-4711-m2", "path": "Load/ordersOut", "content_type": "application/edifact",
                                "size": 185, "unchanging": true } } },
                ],
                "save": { "id": "recover", "label": "Recover" },
            });
            change(&mut form);
            SourceView::new(vec![section(vec![serde_json::from_value(form).unwrap()])])
        };
        let view = recovery(&|_| {});
        assert_eq!(view.check_loose_fields(&direct), Ok(()));
        let Block::Form { fields, .. } = &view.sections[0].blocks[0] else {
            panic!("a form")
        };
        let FormKind::LooseFile { file } = &fields[1].kind else {
            panic!("a loose-file field: {:?}", fields[1].kind)
        };
        assert_eq!((file.key.as_str(), file.size), ("T-4711-m2", Some(185)));
        assert_eq!(
            serde_json::to_value(&fields[1].kind).unwrap(),
            serde_json::json!({ "type": "loose_file", "file": { "key": "T-4711-m2", "path": "Load/ordersOut",
                "content_type": "application/edifact", "size": 185, "unchanging": true } })
        );
        let refused = |change: &dyn Fn(&mut serde_json::Value),
                       direct: &[crate::direct::DirectDecl],
                       why: &str| {
            let error = recovery(change).check_loose_fields(direct).unwrap_err();
            assert!(error.contains(why), "{error}");
        };
        refused(
            &|f| f["fields"][1]["kind"]["file"]["key"] = " ".into(),
            &direct,
            "loose-file field \"ordersOut\" of form 1 names a loose file with a blank key",
        );
        refused(
            &|f| f["fields"][1]["kind"]["file"]["path"] = "".into(),
            &direct,
            "loose-file field \"ordersOut\" of form 1 names loose file \"T-4711-m2\" with a blank path",
        );
        for queued in [
            vec![],
            vec![crate::direct::DirectDecl::new("recover").checking()],
        ] {
            refused(
                &|_| {},
                &queued,
                "form 1 holds the loose-file field \"ordersOut\" and is saved by source action \"recover\", \
                 which the descriptor does not declare as a direct write",
            );
        }
        // Its item, where it names one, is of a kind the source declares.
        let held = recovery(&|f| {
            f["fields"][1]["kind"]["file"]["item"] =
                serde_json::json!({ "kind": "parcel", "key": "p-1" });
        });
        let error = held.check_loose_items(&["transfer"]).unwrap_err();
        assert!(
            error.contains("loose file \"T-4711-m2\" names an item of kind \"parcel\""),
            "{error}"
        );
    }

    /// #2872: a form whose *Save* the credential can't make is drawn with it
    /// disabled, the reason given, as a toolbar's action is.
    #[test]
    fn a_refused_save_is_drawn_disabled_with_its_reason() {
        let mut view = SourceView::new(vec![section(vec![a_form()])]);
        view.refuse_writes(|op| (op == crate::SOURCE_ACTION).then(|| "No write scope".to_owned()));
        let Block::Form { save, .. } = &view.sections[0].blocks[0] else {
            panic!("a form")
        };
        assert_eq!(save.disabled.as_deref(), Some("No write scope"));
    }

    /// A picture (spec #2857, #2866, clause 45): an image that never changes,
    /// its marks' boxes within its width and height where those are given,
    /// each labelled and opening only keys its page names.
    #[test]
    fn a_picture_names_an_image_and_its_marks_lie_within_it() {
        let view = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut block = serde_json::json!({ "type": "picture",
                "file": { "key": "model-load", "path": "Load/model", "content_type": "image/png",
                          "unchanging": true },
                "width": 720, "height": 120,
                "marks": [
                    { "x": 0, "y": 0, "width": 96, "height": 48, "label": "1", "tone": "ok" },
                    { "x": 624, "y": 72, "width": 96, "height": 48, "label": "2", "tone": "err",
                      "count": 6, "tip": "Weigh, step 2 of 2", "state": { "tab": ["trace"] } },
                ] });
            change(&mut block);
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Stack {
                    blocks: vec![serde_json::from_value(block).unwrap()],
                }],
            }])
        };
        let keys = ["tab".to_owned()];
        let stands = |change: &dyn Fn(&mut serde_json::Value)| {
            assert_eq!(view(change).check_pictures(&keys), Ok(()));
        };
        let refused = |change: &dyn Fn(&mut serde_json::Value), why: &str| {
            let error = view(change).check_pictures(&keys).unwrap_err();
            assert!(error.contains(why), "{error}");
        };
        // A box may end at the picture's edge.
        stands(&|_| {});
        // Where no width or height is given, no box is held to one.
        stands(&|block| {
            block["marks"][1]["x"] = 9000.into();
            block.as_object_mut().unwrap().remove("width");
            block.as_object_mut().unwrap().remove("height");
        });
        // The shell keeps the picture's room by both, so one alone is none.
        refused(
            &|block| drop(block.as_object_mut().unwrap().remove("height")),
            r#"picture "model-load" has a width and no height"#,
        );
        refused(
            &|block| drop(block.as_object_mut().unwrap().remove("width")),
            r#"picture "model-load" has a height and no width"#,
        );
        refused(
            &|block| block["marks"][1]["count"] = 0.into(),
            r#"mark "2" of picture "model-load" has a count of 0"#,
        );
        for kind in ["image/jpeg", "image/gif", "image/svg+xml"] {
            stands(&|block| block["file"]["content_type"] = kind.into());
        }
        refused(
            &|block| block["marks"][1]["x"] = 625.into(),
            r#"mark "2" of picture "model-load" spans 625 to 721 across, past the picture's width of 720"#,
        );
        refused(
            &|block| block["marks"][1]["height"] = 49.into(),
            r#"mark "2" of picture "model-load" spans 72 to 121 down, past the picture's height of 120"#,
        );
        refused(
            &|block| block["marks"][0]["width"] = 0.into(),
            r#"mark "1" of picture "model-load" has an empty box"#,
        );
        refused(
            &|block| block["marks"][0]["label"] = " ".into(),
            r#"mark 0 of picture "model-load" has a blank label"#,
        );
        refused(
            &|block| block["marks"][1]["tip"] = " ".into(),
            r#"mark "2" of picture "model-load" has a blank tip"#,
        );
        // A shape (#2902), a box's corner radius up to half its smaller side.
        for shape in ["box", "ellipse", "diamond"] {
            stands(&|block| block["marks"][1]["shape"] = shape.into());
        }
        for radius in [0, 24] {
            stands(&|block| {
                block["marks"][1]["shape"] = "box".into();
                block["marks"][1]["radius"] = radius.into();
            });
        }
        refused(
            &|block| {
                block["marks"][1]["shape"] = "box".into();
                block["marks"][1]["radius"] = 25.into();
            },
            r#"mark "2" of picture "model-load" has a radius of 25, over half its box's smaller side of 48"#,
        );
        refused(
            &|block| {
                block["marks"][1]["shape"] = "box".into();
                block["marks"][1]["radius"] = (-1).into();
            },
            r#"mark "2" of picture "model-load" has a radius of -1"#,
        );
        refused(
            &|block| {
                block["marks"][1]["shape"] = "ellipse".into();
                block["marks"][1]["radius"] = 5.into();
            },
            r#"mark "2" of picture "model-load" has a radius and is no box"#,
        );
        refused(
            &|block| block["marks"][1]["radius"] = 0.into(),
            r#"mark "2" of picture "model-load" has a radius and is no box"#,
        );
        refused(
            &|block| block["marks"][1]["state"] = serde_json::json!({ "view": ["x"] }),
            r#"mark "2" of picture "model-load" sets key "view""#,
        );
        refused(
            &|block| block["file"]["key"] = "".into(),
            r#"the picture at "Load/model" has a blank key"#,
        );
        refused(
            &|block| block["file"]["path"] = "".into(),
            r#"picture "model-load" has a blank path"#,
        );
        refused(
            &|block| block["file"]["unchanging"] = false.into(),
            r#"picture "model-load" is not marked as never changing"#,
        );
        refused(
            &|block| block["file"]["content_type"] = "image/webp".into(),
            r#"picture "model-load" is "image/webp""#,
        );
        refused(
            &|block| {
                block["file"]
                    .as_object_mut()
                    .unwrap()
                    .remove("content_type");
            },
            r#"picture "model-load" names no content type"#,
        );
    }

    /// The picture as a dialog (spec #2939, #2949, clause 45): its button's
    /// words not blank, and a mark's `detail` worded, every fact labelled and
    /// every chip it called keeping a chip's shape on the page's keys.
    #[test]
    fn a_dialog_picture_has_words_and_its_marks_details_are_worded() {
        let view = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut block = serde_json::json!({ "type": "picture", "dialog": "Model",
                "file": { "key": "model-load", "path": "Load/model", "content_type": "image/png",
                          "unchanging": true },
                "marks": [
                    { "x": 0, "y": 0, "width": 96, "height": 48, "label": "1", "tone": "ok" },
                    { "x": 624, "y": 72, "width": 96, "height": 48, "label": "2", "tone": "err",
                      "tip": "Weigh, failed", "state": { "step": ["9"] },
                      "detail": {
                          "facts": [{ "label": "Took", "value": "4 s", "tone": null }],
                          "called": [{ "context": "Yard", "name": "Weigh boxes", "count": 6,
                                       "path": "flow/weigh", "state": { "tab": ["trace"] } }],
                      } },
                ] });
            change(&mut block);
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block).unwrap()],
            }])
        };
        let keys = ["tab".to_owned(), "step".to_owned()];
        let stands = |change: &dyn Fn(&mut serde_json::Value)| {
            assert_eq!(view(change).check_pictures(&keys), Ok(()));
        };
        let refused = |change: &dyn Fn(&mut serde_json::Value), why: &str| {
            let error = view(change).check_pictures(&keys).unwrap_err();
            assert!(error.contains(why), "{error}");
        };
        stands(&|_| {});
        // Facts alone, or chips alone.
        stands(&|block| {
            drop(
                block["marks"][1]["detail"]
                    .as_object_mut()
                    .unwrap()
                    .remove("called"),
            )
        });
        stands(&|block| {
            drop(
                block["marks"][1]["detail"]
                    .as_object_mut()
                    .unwrap()
                    .remove("facts"),
            )
        });
        refused(
            &|block| block["dialog"] = " ".into(),
            r#"picture "model-load" has a blank `dialog`"#,
        );
        // #2976: a heading of its own, only beside `dialog`, and not blank.
        stands(&|block| block["heading"] = "The model, version 12".into());
        refused(
            &|block| block["heading"] = " ".into(),
            r#"picture "model-load" has a blank `heading`"#,
        );
        refused(
            &|block| {
                block["heading"] = "The model, version 12".into();
                drop(block.as_object_mut().unwrap().remove("dialog"));
            },
            r#"picture "model-load" has a `heading` and no `dialog`"#,
        );
        refused(
            &|block| block["marks"][1]["detail"] = serde_json::json!({}),
            r#"mark "2" of picture "model-load" has a detail with nothing in it"#,
        );
        refused(
            &|block| block["marks"][1]["detail"]["facts"][0]["label"] = " ".into(),
            r#"fact 0 of mark "2" of picture "model-load" has a blank label"#,
        );
        refused(
            &|block| block["marks"][1]["detail"]["called"][0]["name"] = "".into(),
            r#"a chip of mark "2" of picture "model-load" has no name"#,
        );
        refused(
            &|block| {
                block["marks"][1]["detail"]["called"][0]["state"] =
                    serde_json::json!({ "view": ["x"] })
            },
            r#"chip "Weigh boxes" of mark "2" of picture "model-load" sets key "view""#,
        );
        // A dialog's words and a detail cross as they came, and are left out
        // where there are none.
        let block = serde_json::to_value(view(&|_| {}).every_block()[0]).unwrap();
        assert_eq!(block["dialog"], "Model");
        assert_eq!(block["marks"][1]["detail"]["called"][0]["count"], 6);
        assert!(block["marks"][0].get("detail").is_none(), "{block}");
    }

    /// A picture with no size and no marks reads as one, and writes neither
    /// back; a mark's shape, radius, count, tip and view state are left out
    /// where it has none.
    #[test]
    fn a_picture_s_optional_fields_are_left_out_where_there_are_none() {
        let wire = serde_json::json!({ "type": "picture",
            "file": { "key": "model-load", "path": "Load/model" } });
        let bare: Block = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(&bare).unwrap(), wire);
        let mark = serde_json::json!({ "x": 1, "y": 2, "width": 3, "height": 4, "label": "1", "tone": "ok" });
        let read: PictureMark = serde_json::from_value(mark.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), mark);
    }

    /// A `follows` names a loose file of the same view (#2848, clause 43):
    /// one listed after it and one in another file list of the view stand,
    /// a key no file list of the view names is refused.
    #[test]
    fn a_loose_file_follows_any_loose_file_of_its_view() {
        let list = |files: &[(&str, Option<&str>)]| Block::FileList {
            files: files
                .iter()
                .map(|&(key, follows)| FileListEntry {
                    file: LooseFile {
                        key: key.into(),
                        path: format!("Shipping/{key}.json"),
                        content_type: None,
                        size: None,
                        unchanging: true,
                        follows: follows.map(Into::into),
                        item: None,
                    },
                    line: None,
                })
                .collect(),
            pick: "message".into(),
            opens: None,
            total: None,
            window: None,
        };
        let view = |blocks: Vec<Block>| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks,
            }])
        };
        let keys = ["message".to_owned()];
        let later = view(vec![list(&[("m-1", Some("m-2")), ("m-2", None)])]);
        assert_eq!(later.check_file_lists(&keys), Ok(()));
        let across = view(vec![
            list(&[("m-1", None)]),
            Block::Stack {
                blocks: vec![list(&[("m-2", Some("m-1"))])],
            },
        ]);
        assert_eq!(across.check_file_lists(&keys), Ok(()));
        let lacking = view(vec![list(&[("m-1", None), ("m-2", Some("m-3"))])]);
        let error = lacking.check_file_lists(&keys).unwrap_err();
        assert!(
            error.starts_with(r#"loose file "m-2" follows "m-3", which no file list"#),
            "{error}"
        );
    }

    /// A table row's links (spec #2838, story 57, #2869, clause 37) are held
    /// as a problem block's: worded, and setting only keys its page names.
    #[test]
    fn a_row_s_links_are_worded_and_set_only_keys_its_page_names() {
        let table = |label: &str, key: &str| {
            let block: Block = serde_json::from_value(serde_json::json!({
                "type": "table", "columns": [], "empty": "None.", "no_match": null,
                "rows": [{ "key": "rail-1", "cells": [], "path": "transfer/rail-1",
                           "links": [{ "label": label, "path": "transfer/rail-1",
                                       "state": { key: ["messages"] } }] }],
            }))
            .unwrap();
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Stack {
                    blocks: vec![block],
                }],
            }])
        };
        let keys = ["tab".to_owned()];
        assert_eq!(table("Messages", "tab").check_problem_links(&keys), Ok(()));
        let error = table(" ", "tab").check_problem_links(&keys).unwrap_err();
        assert!(
            error.starts_with(r#"a link of row "rail-1" (to "transfer/rail-1") has no words"#),
            "{error}"
        );
        let error = table("Messages", "view")
            .check_problem_links(&keys)
            .unwrap_err();
        assert!(
            error.starts_with(r#"link "Messages" of row "rail-1" sets key "view""#),
            "{error}"
        );
        let error = table("Messages", "tab")
            .check_problem_links(&[])
            .unwrap_err();
        assert!(error.contains(r#"sets key "tab""#), "{error}");
    }

    /// A view names the zone its times are said in (#3002, clause 57): `UTC`
    /// or a place of the IANA database, left out on the wire when none.
    #[test]
    fn a_view_names_the_zone_its_times_are_said_in() {
        let zoned = |zone: &str| SourceView {
            zone: Some(zone.to_owned()),
            ..SourceView::new(Vec::new())
        };
        for zone in [
            "UTC",
            "Europe/Berlin",
            "Pacific/Auckland",
            "Asia/Kolkata",
            "America/Argentina/Ushuaia",
            "Singapore",
            "Etc/UTC",
        ] {
            assert_eq!(zoned(zone).check_zone(), Ok(()), "{zone}");
        }
        let error = zoned(" ").check_zone().unwrap_err();
        assert!(error.contains("`zone` is blank"), "{error}");
        for zone in [
            "Europe/Berln",
            "+02:00",
            "UTC+2",
            "CET",
            "EST",
            "Etc/GMT+2",
            "utc",
            "europe/berlin",
            "Berlin",
        ] {
            let error = zoned(zone).check_zone().expect_err(zone);
            assert!(
                error.contains(&format!("the view's `zone` is {zone:?}, no zone")),
                "{error}"
            );
        }
        let plain = SourceView::new(Vec::new());
        assert_eq!(plain.check_zone(), Ok(()));
        let wire = serde_json::to_value(&plain).unwrap();
        assert_eq!(wire, serde_json::json!({ "sections": [], "actions": [] }));
        assert_eq!(serde_json::from_value::<SourceView>(wire).unwrap(), plain);
        let wire = serde_json::to_value(zoned("UTC")).unwrap();
        assert_eq!(wire["zone"], "UTC");
        assert_eq!(
            serde_json::from_value::<SourceView>(wire).unwrap(),
            zoned("UTC")
        );
    }

    /// A text column may stand at the right (#3014, clause 48): `end` on a
    /// `text` or a `mono` column, left out on the wire when none.
    #[test]
    fn a_text_column_may_stand_at_the_right() {
        let aligned = |kind: &str, align: &str| {
            let block: Block = serde_json::from_value(serde_json::json!({
                "type": "table", "empty": "None.", "no_match": null, "rows": [],
                "columns": [{ "label": "Step", "kind": kind, "width": null, "align": align }],
            }))
            .unwrap();
            assert_eq!(
                serde_json::to_value(&block).unwrap()["columns"][0]["align"],
                align
            );
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks: vec![block],
            }])
            .check_table_cells(&[])
        };
        assert_eq!(aligned("text", "end"), Ok(()));
        assert_eq!(aligned("mono", "end"), Ok(()));
        let error = aligned("number", "end").unwrap_err();
        assert!(
            error.contains(r#"column "Step" has an `align` and is no `text` or `mono` column"#),
            "{error}"
        );
        let error = aligned("text", "start").unwrap_err();
        assert!(
            error.contains(r#"column "Step" has align "start": the one align there is is "end""#),
            "{error}"
        );
        let plain: TableColumn = serde_json::from_value(
            serde_json::json!({ "label": "Step", "kind": "text", "width": null }),
        )
        .unwrap();
        assert!(serde_json::to_value(&plain).unwrap().get("align").is_none());
    }

    /// A table's chip and span cells keep their shape (spec #2939, #2941,
    /// interface 1.16.0, clause 48): a chip worded and on the page's keys, a
    /// gone one leading nowhere; a span whose `to` is not before its `from`,
    /// its pieces inside it and in order. Each shape is read off the wire.
    #[test]
    fn a_table_s_chip_and_span_cells_keep_their_shape() {
        let table = |cell: serde_json::Value| {
            let block: Block = serde_json::from_value(serde_json::json!({
                "type": "table", "columns": [], "empty": "None.", "no_match": null,
                "rows": [{ "key": "rail-1", "cells": [null, cell] }],
            }))
            .unwrap();
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Stack {
                    blocks: vec![block],
                }],
            }])
        };
        let keys = ["tab".to_owned()];
        let fault = |cell: serde_json::Value| table(cell).check_table_cells(&keys).unwrap_err();
        let chip = |fields: serde_json::Value| {
            let mut chip = serde_json::json!({ "type": "chip", "context": "Inbound",
                "name": "Weigh", "count": 10, "path": "transfer/rail-1", "state": { "tab": ["trace"] } });
            chip.as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            chip
        };
        assert_eq!(
            table(chip(serde_json::json!({}))).check_table_cells(&keys),
            Ok(())
        );
        let gone = serde_json::json!({ "type": "chip", "name": "Weigh", "gone": true });
        assert_eq!(table(gone).check_table_cells(&keys), Ok(()));
        // #2976: a column says its instants to the second, and only an
        // instant column does, by the one word there is.
        let grained = |kind: &str, grain: &str| {
            let block: Block = serde_json::from_value(serde_json::json!({
                "type": "table", "empty": "None.", "no_match": null, "rows": [],
                "columns": [{ "label": "At", "kind": kind, "width": null, "grain": grain }],
            }))
            .unwrap();
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks: vec![block],
            }])
            .check_table_cells(&keys)
        };
        assert_eq!(grained("instant", "second"), Ok(()));
        let error = grained("instant", "millisecond").unwrap_err();
        assert!(
            error.contains(r#"column "At" has grain "millisecond""#),
            "{error}"
        );
        let error = grained("duration", "second").unwrap_err();
        assert!(
            error.contains(r#"column "At" has a grain and is no `instant` column"#),
            "{error}"
        );
        let error = fault(chip(serde_json::json!({ "name": " " })));
        assert!(
            error.starts_with(r#"a chip of row "rail-1" (cell 1) has no name"#),
            "{error}"
        );
        let error = fault(chip(serde_json::json!({ "context": "" })));
        assert!(
            error.starts_with(r#"chip "Weigh" of row "rail-1" (cell 1) has no context"#),
            "{error}"
        );
        let error = fault(chip(serde_json::json!({ "state": { "view": ["x"] } })));
        assert!(
            error.starts_with(r#"chip "Weigh" of row "rail-1" (cell 1) sets key "view""#),
            "{error}"
        );
        let error = fault(chip(serde_json::json!({ "gone": true })));
        assert!(
            error.starts_with(
                r#"chip "Weigh" of row "rail-1" (cell 1) is gone, yet opens "transfer/rail-1""#
            ),
            "{error}"
        );
        let error = fault(
            serde_json::json!({ "type": "chip", "name": "Weigh", "gone": true,
            "state": { "tab": ["trace"] } }),
        );
        assert!(error.contains("is gone, yet opens"), "{error}");

        let span = |from: &str, to: Option<&str>, pieces: &[(&str, &str)]| {
            let pieces: Vec<_> = pieces
                .iter()
                .map(|(from, to)| serde_json::json!({ "from": from, "to": to }))
                .collect();
            serde_json::json!({ "type": "span", "from": from, "to": to, "pieces": pieces })
        };
        let (t0, t1, t2, t3) = (
            "2026-12-01T12:00:00Z",
            "2026-12-01T12:00:10Z",
            "2026-12-01T12:00:20Z",
            "2026-12-01T12:00:30Z",
        );
        assert_eq!(
            table(span(t0, Some(t3), &[(t0, t1), (t2, t3)])).check_table_cells(&keys),
            Ok(())
        );
        assert_eq!(
            table(span(t0, None, &[(t0, t1), (t1, t2)])).check_table_cells(&keys),
            Ok(())
        );
        assert_eq!(
            table(span(t0, Some(t0), &[])).check_table_cells(&keys),
            Ok(())
        );
        let error = fault(span("noon", Some(t1), &[]));
        assert!(
            error.starts_with(r#"span of row "rail-1" (cell 1) starts at "noon", not RFC 3339"#),
            "{error}"
        );
        let error = fault(span(t1, Some(t0), &[]));
        assert!(
            error.starts_with(
                r#"span of row "rail-1" (cell 1) ends at "2026-12-01T12:00:00Z", before it starts"#
            ),
            "{error}"
        );
        let error = fault(span(t1, Some(t3), &[(t0, t2)]));
        assert!(
            error.starts_with(r#"piece 0 of the span of row "rail-1" (cell 1) is not inside it"#),
            "{error}"
        );
        let error = fault(span(t0, Some(t2), &[(t1, t3)]));
        assert!(
            error.contains("piece 0 of the span") && error.contains("not inside it"),
            "{error}"
        );
        let error = fault(span(t0, None, &[(t2, t1)]));
        assert!(
            error.contains("piece 0 of the span") && error.contains("ends before it starts"),
            "{error}"
        );
        let error = fault(span(t0, Some(t3), &[(t1, t2), (t0, t1)]));
        assert!(
            error.starts_with(
                r#"piece 1 of the span of row "rail-1" (cell 1) starts before piece 0 ends"#
            ),
            "{error}"
        );
        // State cell `below` (#3041, 1.19.0): worded passes, blank fails.
        assert_eq!(
            table(serde_json::json!({
                "type": "state",
                "word": "done",
                "tone": "ok",
                "below": { "word": "1 failed under it", "tone": "err" }
            }))
            .check_table_cells(&keys),
            Ok(())
        );
        let error = fault(serde_json::json!({
            "type": "state",
            "word": "done",
            "tone": "ok",
            "below": { "word": "  ", "tone": "err" }
        }));
        assert!(
            error.contains(r#"row "rail-1" (cell 1) has a `below` state with no word"#),
            "{error}"
        );
        let error = fault(serde_json::json!({
            "type": "state",
            "word": " ",
            "tone": "ok",
            "below": { "word": "1 failed under it", "tone": "err" }
        }));
        assert!(
            error.contains(
                r#"row "rail-1" (cell 1) has a `below` state beside a state with no word"#
            ),
            "{error}"
        );
    }

    /// A list cut at a limit says how many the source holds (spec #2838,
    /// story 16, #2869, clause 43): a `total` past the files sent stands, one
    /// at or below them is refused, and one left out reads and writes as a
    /// list without it.
    #[test]
    fn a_file_list_s_total_is_set_only_past_the_files_it_sent() {
        let list = |total: Option<u64>| {
            let mut block = serde_json::json!({ "type": "file_list", "pick": "message", "files": [
                { "file": { "key": "m-1", "path": "Shipping/statusIn.json" } },
                { "file": { "key": "m-2", "path": "Shipping/ordersOut" } },
            ] });
            if let Some(total) = total {
                block["total"] = total.into();
            }
            let block: Block = serde_json::from_value(block.clone()).unwrap();
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks: vec![block],
            }])
        };
        let keys = ["message".to_owned()];
        assert_eq!(list(None).check_file_lists(&keys), Ok(()));
        assert_eq!(list(Some(3)).check_file_lists(&keys), Ok(()));
        let error = list(Some(2)).check_file_lists(&keys).unwrap_err();
        assert!(
            error.starts_with("a file list's `total` is 2 beside 2 files"),
            "{error}"
        );
        let error = list(Some(1)).check_file_lists(&keys).unwrap_err();
        assert!(
            error.starts_with("a file list's `total` is 1 beside 2 files"),
            "{error}"
        );
        let wire = serde_json::to_value(&list(None).sections[0].blocks[0]).unwrap();
        assert!(wire.get("total").is_none(), "{wire}");
        let wire = serde_json::to_value(&list(Some(3)).sections[0].blocks[0]).unwrap();
        assert_eq!(wire["total"], 3, "{wire}");
    }

    /// #2974, battery clauses 48 and 41: a pairs cell keeps its shape, a
    /// table's total its rows, a searched column its kind, table and search,
    /// and the search beside a list narrowed locally its key and its ask.
    #[test]
    fn a_list_narrowed_as_the_reader_types_keeps_its_shape() {
        use serde_json::{Value, json};
        let sound = || {
            json!({
                "table": { "type": "table", "empty": "None.", "no_match": null, "total": 3000,
                    "columns": [
                        { "label": "Model", "kind": "text", "width": null, "searched": true },
                        { "label": "Keys", "kind": "pairs", "width": null, "searched": true },
                    ],
                    "rows": [{ "key": "p-1", "cells": [{ "type": "text", "text": "Order to cash" },
                        { "type": "pairs", "pairs": [{ "name": "orderNo", "value": "RW-1" },
                                                     { "name": "customer", "value": "" }] }] }] },
                "filters": { "type": "filters",
                    "search": { "key": "q", "label": "Find by model or key",
                        "field": { "key": "in", "label": "Business key",
                                   "options": [{ "label": "Order number", "value": null }] },
                        "ask": { "key": "ask", "label": "Ask the server for a business key" } } },
            })
        };
        let view = |parts: &Value| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Scenario".into(),
                count: None,
                deferred: false,
                blocks: vec![
                    serde_json::from_value(parts["filters"].clone()).unwrap(),
                    serde_json::from_value(parts["table"].clone()).unwrap(),
                ],
            }])
        };
        let keys = ["in".to_owned(), "ask".to_owned()];
        let both = |parts: &Value| {
            let view = view(parts);
            view.check_table_cells(&keys)
                .and_then(|()| view.check_search_fields(&keys))
        };
        let refused = |change: &dyn Fn(&mut Value), why: &str| {
            let mut parts = sound();
            change(&mut parts);
            let error = both(&parts).unwrap_err();
            assert!(error.contains(why), "{error}");
        };
        assert_eq!(both(&sound()), Ok(()));
        assert!(view(&sound()).narrowed_locally());
        // A list nobody narrows locally, with neither `searched` nor `ask`.
        let mut plain = sound();
        plain["table"]["columns"][0]["searched"] = json!(false);
        plain["table"]["columns"][1]["searched"] = json!(false);
        plain["filters"]["search"]
            .as_object_mut()
            .unwrap()
            .remove("ask");
        assert_eq!(
            view(&plain).check_search_fields(&["q".to_owned(), "in".to_owned()]),
            Ok(())
        );
        refused(
            &|parts| parts["table"]["rows"][0]["cells"][1]["pairs"][1]["name"] = json!("orderNo"),
            r#"is named "orderNo", as a pair before it is"#,
        );
        refused(
            &|parts| parts["table"]["rows"][0]["cells"][1]["pairs"][0]["name"] = json!(" "),
            "pair 0 of row \"p-1\" (cell 1) has a blank name",
        );
        refused(
            &|parts| {
                parts["table"]["rows"][0]["cells"][1]["pairs"] = json!(
                    (0..17)
                        .map(|n| json!({ "name": format!("k{n}"), "value": "" }))
                        .collect::<Vec<_>>()
                );
            },
            "are 17, past the 16 a cell holds",
        );
        refused(
            &|parts| parts["table"]["total"] = json!(0),
            "a table's `total` is 0, below the 1 rows",
        );
        refused(
            &|parts| parts["table"]["columns"][0]["kind"] = json!("number"),
            r#"column "Model" is marked `searched` and holds no words"#,
        );
        refused(
            &|parts| parts["table"]["id"] = json!("steps"),
            r#"of table "steps" is marked `searched`"#,
        );
        refused(
            &|parts| parts["filters"]["search"] = Value::Null,
            "in a view whose filters have no search",
        );
        refused(
            &|parts| parts["filters"]["search"]["ask"]["label"] = json!(""),
            "`ask` has no words",
        );
        refused(
            &|parts| parts["filters"]["search"]["ask"]["key"] = json!("in"),
            r#"`ask` sets key "in", which the search or its field already holds"#,
        );
        refused(
            &|parts| parts["filters"]["search"]["ask"]["key"] = json!("asked"),
            r#"`ask` sets key "asked", which its page does not name"#,
        );
        refused(
            &|parts| {
                drop(
                    parts["filters"]["search"]
                        .as_object_mut()
                        .unwrap()
                        .remove("ask"),
                )
            },
            "offers a choice of field beside a list narrowed as the reader types, and no `ask`",
        );
        let mut named = sound();
        named["filters"]["search"]["key"] = json!("in2");
        let error = view(&named)
            .check_search_fields(&["in".to_owned(), "ask".to_owned(), "in2".to_owned()])
            .unwrap_err();
        assert!(
            error.contains(r#"its key "in2" is one the page names"#),
            "{error}"
        );
        let mut stray = plain.clone();
        stray["filters"]["search"]["ask"] = json!({ "key": "ask", "label": "Ask" });
        let error = view(&stray).check_search_fields(&keys).unwrap_err();
        assert!(
            error.contains("no table column is marked `searched`"),
            "{error}"
        );
        // One search a view beside a list narrowed as the reader types.
        let mut two = view(&sound());
        two.sections[0].blocks.push(
            serde_json::from_value(json!({ "type": "filters",
                "search": { "key": "q2", "label": "Find again" } }))
            .unwrap(),
        );
        let error = two.check_search_fields(&keys).unwrap_err();
        assert!(
            error.contains("the view has 2 searches beside a list narrowed as the reader types"),
            "{error}"
        );
    }

    /// #2862, battery clause 44: a values by step block's columns stand in
    /// order and inside its window, its writes in a column or before the
    /// first, its focus in one, and its names and values keep their limits.
    /// Each case is the one block with one thing put wrong.
    #[test]
    fn a_values_by_step_block_keeps_its_shape() {
        use serde_json::{Value, json};
        let text = |text: &str| json!({ "type": "text", "text": text });
        let sound = json!({
            "type": "values_by_step",
            "view": "step_by_step",
            "pick": "step",
            "columns": [
                {
                    "label": "6", "tone": "ok", "first": 28, "last": 30, "state": { "tab": ["trace"] },
                    "number": "6", "kind": "Service call",
                    "began": "2026-12-01T11:59:40.500Z", "ended": "2026-12-01T11:59:41Z",
                },
                {
                    "label": "7", "tone": "err", "first": 31, "last": 33,
                    "loop": "once for each box on the wagon",
                    "keeps": ["boxes", "box", "index"],
                    "passes": [
                        { "label": "box 1", "tone": "ok", "first": 31, "last": 32, "passes": [] },
                        { "label": "box 2", "tone": "err", "first": 33, "last": 33, "state": { "tab": ["trace"] } },
                    ],
                },
            ],
            "writes": [
                { "name": "status", "entry": 27, "at": "2026-12-01T11:59:40.250Z", "after": text("open") },
                { "name": "gross", "local": "local to Weigh", "entry": 31, "at": "2026-12-01T11:59:41Z", "after": text("512 kg") },
                { "name": "statusIn", "entry": 33, "at": "2026-12-01T11:59:42Z", "after": {
                    "type": "file", "file": { "key": "m-1", "path": "Tally/statusIn" },
                    "opens": { "label": "statusIn", "path": "transfer/1", "state": { "tab": ["messages"] } },
                } },
                {
                    "name": "unit", "side": "in", "entry": 33, "at": "2026-12-01T11:59:42Z",
                    "after": text("C-1"), "expression": "$container",
                },
                { "name": "outcome", "side": "out", "entry": 33, "at": "2026-12-01T11:59:42Z", "after": text("") },
            ],
            "before": { "label": "Before entry 27", "values": [
                { "name": "box", "value": text("5") },
                { "name": "gross", "local": "local to Lift", "value": text("480 kg") },
                { "name": "gross", "local": "local to Weigh", "value": text("500 kg") },
            ] },
            "focus": 29,
            "stands": 33,
            "window": { "first": 27, "last": 33, "total": 34 },
        });
        let check = |block: &Value| {
            let block = serde_json::from_value(block.clone()).unwrap();
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Transfer".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Stack {
                    blocks: vec![block],
                }],
            }])
            .check_values_by_step(&["tab".to_owned(), "step".to_owned()])
        };
        assert_eq!(check(&sound), Ok(()));
        // Either view, or none: the reader's pick.
        let mut changes = sound.clone();
        changes["view"] = json!("changes");
        assert_eq!(check(&changes), Ok(()));
        // #2972: the third view, each name's life.
        changes["view"] = json!("lives");
        assert_eq!(check(&changes), Ok(()));
        changes["view"] = json!("life");
        let error = check(&changes).expect_err("no such view");
        assert!(error.contains(r#"`view` is "life""#), "{error}");
        changes["view"] = json!("changes");
        changes.as_object_mut().unwrap().remove("view");
        changes.as_object_mut().unwrap().remove("pick");
        assert_eq!(check(&changes), Ok(()));
        // #2976: the source's word for the item's values, not blank and short.
        let mut worded = sound.clone();
        worded["values"] = json!("Process variables");
        assert_eq!(check(&worded), Ok(()));
        worded["values"] = json!("x".repeat(VALUES_WORD_MOST));
        assert_eq!(check(&worded), Ok(()));
        worded["values"] = json!("x".repeat(VALUES_WORD_MOST + 1));
        let error = check(&worded).expect_err("too long");
        assert!(error.contains("`values` is 41 characters"), "{error}");
        worded["values"] = json!(" ");
        let error = check(&worded).expect_err("blank");
        assert!(error.contains("blank `values`"), "{error}");
        // 1 KiB of expression stands.
        let mut said = sound.clone();
        said["writes"][3]["expression"] = json!("x".repeat(EXPRESSION));
        assert_eq!(check(&said), Ok(()));
        assert_eq!(
            check(&json!({ "type": "values_by_step", "columns": [], "writes": [] })),
            Ok(()),
            "an item nothing happened to yet"
        );
        // A block over an earlier part: the item stands past its window.
        let mut earlier = sound.clone();
        earlier["window"]["total"] = json!(40);
        earlier["stands"] = json!(39);
        assert_eq!(check(&earlier), Ok(()));
        earlier["stands"] = json!(40);
        let error = check(&earlier).expect_err("past the whole");
        assert!(error.contains("`stands` is entry 40"), "{error}");
        earlier["stands"] = json!(3);
        assert_eq!(check(&earlier), Ok(()), "before the window");
        // Without a window the block covers the whole, so a column holds it.
        let mut whole = sound.clone();
        whole.as_object_mut().unwrap().remove("window");
        assert_eq!(check(&whole), Ok(()));
        whole["stands"] = json!(34);
        let error = check(&whole).expect_err("past every column");
        assert!(error.contains("`stands` is entry 34"), "{error}");
        let error =
            check(&json!({ "type": "values_by_step", "columns": [], "writes": [], "stands": 0 }))
                .expect_err("no column to stand in");
        assert!(error.contains("`stands` is entry 0"), "{error}");
        // 64 KiB stands.
        let mut full = sound.clone();
        full["writes"][0]["after"]["text"] = json!("x".repeat(VALUE_TEXT));
        assert_eq!(check(&full), Ok(()));

        let cases = [
            (
                "/view",
                json!("grid"),
                "a values by step block's `view` is \"grid\": it is `step_by_step`, `changes` or `lives`",
            ),
            (
                "/pick",
                json!("entry"),
                "a values by step block picks by key \"entry\", which its page does not name",
            ),
            (
                "/writes/3/after",
                Value::Null,
                "write 3 (of \"unit\") is a parameter passed in with no `after`",
            ),
            (
                "/writes/4/after",
                Value::Null,
                "write 4 (of \"outcome\") is a parameter that came back with no `after`",
            ),
            (
                "/writes/3/expression",
                json!("x".repeat(EXPRESSION + 1)),
                "write 3 (of \"unit\") has an expression of 1025 bytes, past the 1024",
            ),
            (
                "/columns/1/first",
                json!(30),
                "column \"7\" covers entries 30 to 33, and column \"6\" covers entries 28 to 30: the runs of all columns stand apart",
            ),
            (
                "/columns/0/last",
                json!(27),
                "column \"6\" covers entries 28 to 27",
            ),
            (
                "/columns/1/last",
                json!(34),
                "column \"7\" covers entries 31 to 34, outside its block's window (27 to 33)",
            ),
            (
                "/columns/0/state",
                json!({ "entry": ["28"] }),
                "column \"6\" sets key \"entry\"",
            ),
            ("/window/first", json!(34), "window is 34 to 33 of 34"),
            (
                "/window",
                json!({ "first": 0, "last": 33, "total": 34 }),
                "which is the whole",
            ),
            (
                "/writes/0/entry",
                json!(26),
                "write 0 (of \"status\") is at entry 26, which is in no column's range",
            ),
            (
                "/writes/2/entry",
                json!(34),
                "write 2 (of \"statusIn\") is at entry 34, which is in no column's range",
            ),
            (
                "/writes/1/entry",
                json!(26),
                "write 1 (of \"gross\") at entry 26 comes after one at entry 27",
            ),
            (
                "/writes/0/at",
                json!("11:59:40"),
                "write 0 (of \"status\") is at \"11:59:40\", not RFC 3339",
            ),
            ("/writes/0/name", json!(" "), "write 0 has a blank name"),
            (
                "/writes/1/local",
                json!(""),
                "write 1 has a blank name or line",
            ),
            (
                "/before/values/0/name",
                json!(""),
                "a value before the first column has a blank name",
            ),
            (
                "/focus",
                json!(27),
                "`focus` is entry 27, which is in no column's range",
            ),
            ("/focus", Value::Null, "has columns and no `focus`"),
            (
                "/stands",
                json!(27),
                "`stands` is entry 27, which is in no column's range",
            ),
            (
                "/columns/1/label",
                json!(" "),
                "column 1 (entries 31 to 33) has a blank label",
            ),
            // A loop's passes (#2946): inside it, apart and in order, each
            // labelled, none a loop of its own.
            (
                "/columns/1/passes/1/last",
                json!(34),
                "pass \"box 2\" of column \"7\" covers entries 33 to 34, outside its loop (31 to 33)",
            ),
            (
                "/columns/1/passes/1/first",
                json!(32),
                "pass \"box 2\" of column \"7\" covers entries 32 to 33, and pass \"box 1\" of column \"7\" covers entries 31 to 32: the runs of a loop's passes stand apart",
            ),
            (
                "/columns/1/passes/0/first",
                json!(30),
                "pass \"box 1\" of column \"7\" covers entries 30 to 32, outside its loop (31 to 33)",
            ),
            (
                "/columns/1/passes/0/passes",
                json!([{ "label": "inner", "tone": "ok", "first": 31, "last": 31 }]),
                "pass \"box 1\" of column \"7\" has passes of its own or says it loops: a loop inside a \
                 loop is not drawn",
            ),
            // A pass that says it loops is a loop inside a loop too, one
            // that found nothing.
            (
                "/columns/1/passes/0",
                json!({ "label": "box 1", "tone": "ok", "first": 31, "last": 32, "loop": "once for each lid" }),
                "pass \"box 1\" of column \"7\" has passes of its own or says it loops",
            ),
            (
                "/columns/1/passes/1/label",
                json!(""),
                "pass 1 of column \"7\" (entries 33 to 33) has a blank label",
            ),
            (
                "/columns/1/passes/1/state",
                json!({ "entry": ["33"] }),
                "pass \"box 2\" of column \"7\" sets key \"entry\"",
            ),
            (
                "/columns/1/loop",
                json!(" "),
                "column \"7\" says it loops over a blank line",
            ),
            // What a loop keeps (#2947): only on a column with passes,
            // each name once and none blank.
            (
                "/columns/0",
                json!({ "label": "6", "tone": "ok", "first": 28, "last": 30, "keeps": ["box"] }),
                "column \"6\" keeps [\"box\"] and has no passes: only a loop that ran keeps names",
            ),
            (
                "/columns/1/passes/0",
                json!({ "label": "box 1", "tone": "ok", "first": 31, "last": 32, "keeps": ["box"] }),
                "pass \"box 1\" of column \"7\" keeps [\"box\"]: a loop's names stand on the loop",
            ),
            (
                "/columns/1/keeps/2",
                json!("box"),
                "column \"7\" keeps \"box\" twice: each name once",
            ),
            (
                "/columns/1/keeps/0",
                json!(" "),
                "column \"7\" keeps a blank name",
            ),
            (
                "/before",
                Value::Null,
                "write 0 (of \"status\") is at entry 27, before the first column, and the block names no `before`",
            ),
            (
                "/before/label",
                json!(""),
                "the values before the first column have a blank label",
            ),
            (
                "/before/values/1/local",
                json!("local to Weigh"),
                "holds \"gross\" (local to Weigh) twice",
            ),
            (
                "/writes/1/after",
                Value::Null,
                "write 1 (of \"gross\") has a value neither before nor after",
            ),
            (
                "/writes/2/at",
                json!("2026-12-01T12:59:40.999+01:00"),
                "write 2 (of \"statusIn\") at \"2026-12-01T12:59:40.999+01:00\" comes after one at \"2026-12-01T11:59:41Z\"",
            ),
            (
                "/writes/0/after/text",
                json!("x".repeat(VALUE_TEXT + 1)),
                "a value of \"status\" is a text of 65537 bytes, past the 65536",
            ),
            (
                "/before/values/0/value/text",
                json!("x".repeat(VALUE_TEXT + 1)),
                "a value of \"box\" is a text of 65537 bytes",
            ),
            (
                "/writes/2/after/file/key",
                json!(" "),
                "a value of \"statusIn\" is a loose file with a blank key",
            ),
            (
                "/writes/2/after/opens/label",
                json!(" "),
                "loose file \"m-1\", has no words",
            ),
            (
                "/writes/2/after/opens/state",
                json!({ "message": ["m-1"] }),
                "opens key \"message\", which its page does not name",
            ),
        ];
        for (at, wrong, says) in cases {
            let mut block = sound.clone();
            *block.pointer_mut(at).expect(at) = wrong;
            let error = check(&block).expect_err(at);
            assert!(error.contains(says), "{at}: {error}");
        }
    }

    /// #2962, battery clause 44: a loop's pass may be left unnamed, and then
    /// hands its own `number`, which knobas says as *pass 87*. A pass hands
    /// a label or a number, never both and never a blank one, and only a
    /// pass may be left unnamed: a step is told by its label.
    #[test]
    fn a_pass_may_be_left_unnamed_and_hands_its_number() {
        use serde_json::json;
        let sound = json!({
            "type": "values_by_step",
            "columns": [
                { "label": "Pick", "tone": "ok", "first": 0, "last": 0 },
                {
                    "label": "Lift", "tone": "ok", "first": 1, "last": 3,
                    "loop": "once for each lift",
                    "passes": [
                        { "tone": "ok", "first": 1, "last": 1, "number": "87" },
                        { "label": "B03", "tone": "ok", "first": 2, "last": 3 },
                    ],
                },
            ],
            "writes": [],
            "focus": 3,
        });
        let check = |block: &serde_json::Value| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Transfer".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block.clone()).expect("a block")],
            }])
            .check_values_by_step(&[])
        };
        assert_eq!(check(&sound), Ok(()));
        let block: Block = serde_json::from_value(sound.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&block).unwrap(),
            sound,
            "an unnamed pass crosses with no label"
        );
        let cases = [
            (
                "/columns/1/passes/0/number",
                json!(null),
                "pass 0 of column \"Lift\" (entries 1 to 1) has neither a label nor a number",
            ),
            (
                "/columns/1/passes/0/number",
                json!(" "),
                "pass 0 of column \"Lift\" (entries 1 to 1) has a blank number",
            ),
            (
                "/columns/1/passes/1",
                json!({ "label": "B03", "number": "88", "tone": "ok", "first": 2, "last": 3 }),
                "pass \"B03\" of column \"Lift\" has a label and a number",
            ),
            (
                "/columns/0/label",
                json!(null),
                "column 0 (entries 0 to 0) has no label: only a loop's pass may be left unnamed",
            ),
            // An unnamed pass is told by its number where a fault names it.
            (
                "/columns/1/passes/0/first",
                json!(0),
                "pass \"pass 87\" of column \"Lift\" covers entries 0 to 1, outside its loop (1 to 3)",
            ),
        ];
        for (at, wrong, says) in cases {
            let mut block = sound.clone();
            *block.pointer_mut(at).expect(at) = wrong;
            let error = check(&block).expect_err(at);
            assert!(error.contains(says), "{at}: {error}");
        }
    }

    /// #2964, battery clause 44: a column whose entries are not one run, as an
    /// engine that runs two paths of an item at once hands them. `Lift`'s
    /// entries are 1, 2 and 5, `Scan`'s 3, 4 and 6: each is one column with
    /// its `runs`, the runs of all columns apart and the columns in the
    /// order of their `first`. A write, `focus` and `stands` fall in the
    /// column one of whose runs holds their entry, and a loop's passes in its
    /// runs.
    #[test]
    fn a_column_s_entries_may_be_several_runs() {
        use serde_json::json;
        let write = |entry: u64, text: &str| {
            json!({
                "name": "status", "entry": entry, "at": format!("2026-12-01T11:59:{:02}Z", 40 + entry),
                "after": { "type": "text", "text": text },
            })
        };
        let sound = json!({
            "type": "values_by_step",
            "columns": [
                { "label": "Berth", "tone": "ok", "first": 0, "last": 0 },
                {
                    "label": "Lift", "tone": "ok", "first": 1, "last": 5,
                    "runs": [{ "first": 1, "last": 2 }, { "first": 5, "last": 5 }],
                },
                {
                    "label": "Scan", "tone": "ok", "first": 3, "last": 9,
                    "runs": [{ "first": 3, "last": 4 }, { "first": 6, "last": 6 }, { "first": 8, "last": 9 }],
                    "loop": "once for each reader",
                    "passes": [
                        {
                            "label": "RDR-1", "tone": "ok", "first": 3, "last": 6,
                            "runs": [{ "first": 3, "last": 3 }, { "first": 6, "last": 6 }],
                        },
                        { "label": "RDR-2", "tone": "ok", "first": 4, "last": 4 },
                        { "label": "RDR-3", "tone": "ok", "first": 8, "last": 9 },
                    ],
                },
                { "label": "Stack", "tone": "ok", "first": 10, "last": 10 },
            ],
            "writes": [write(0, "berthing"), write(2, "lifting"), write(3, "scanning"), write(5, "lifted"), write(9, "scanned")],
            "focus": 5,
            "stands": 8,
        });
        let check = |block: &serde_json::Value| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Transfer".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block.clone()).expect("a block")],
            }])
            .check_values_by_step(&[])
        };
        assert_eq!(check(&sound), Ok(()));
        let block: Block = serde_json::from_value(sound.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&block).unwrap(),
            sound,
            "the runs cross, and a column of one run hands none"
        );
        let Block::ValuesByStep { columns, .. } = &block else {
            unreachable!("a values by step block");
        };
        let held =
            |column: &ValueColumn| (0..12).filter(|&at| column.holds(at)).collect::<Vec<_>>();
        assert_eq!(held(&columns[1]), [1, 2, 5], "Lift holds its runs alone");
        assert_eq!(
            held(&columns[3]),
            [10],
            "a column of one run is first to last"
        );
        let cases = [
            (
                "/columns/1/runs/1",
                json!({ "first": 3, "last": 5 }),
                "column \"Lift\" covers entries 3 to 5, and column \"Scan\" covers entries 3 to 4: the runs of all columns stand apart",
            ),
            (
                "/columns/1/runs/0/first",
                json!(2),
                "column \"Lift\" has `first` 1 and its first run begins at 2",
            ),
            (
                "/columns/1/runs/1/last",
                json!(6),
                "column \"Lift\" has `last` 5 and its last run ends at 6",
            ),
            (
                "/columns/1/runs",
                json!([{ "first": 5, "last": 5 }, { "first": 1, "last": 2 }]),
                "run 1 of column \"Lift\" begins at entry 1, and the run before it ends at 5: its runs stand in order and apart",
            ),
            (
                "/columns/1/runs",
                json!([{ "first": 2, "last": 1 }, { "first": 5, "last": 5 }]),
                "run 0 of column \"Lift\" covers entries 2 to 1: its first is not after its last",
            ),
            (
                "/columns",
                {
                    let mut swapped = sound["columns"].clone();
                    swapped.as_array_mut().unwrap().swap(1, 2);
                    swapped
                },
                "column \"Lift\" begins at entry 1, and the one before it at 3: columns stand in the order of their `first`",
            ),
            // Entry 7 is in no run, and so in no column, nor in any pass.
            (
                "/writes/4/entry",
                json!(7),
                "write 4 (of \"status\") is at entry 7, which is in no column's range",
            ),
            (
                "/focus",
                json!(7),
                "`focus` is entry 7, which is in no column's range",
            ),
            (
                "/columns/2/passes/2/first",
                json!(5),
                "pass \"RDR-3\" of column \"Scan\" covers entries 5 to 9, outside its loop's runs",
            ),
            (
                "/columns/2/passes/1",
                json!({
                    "label": "RDR-2", "tone": "ok", "first": 4, "last": 6,
                    "runs": [{ "first": 4, "last": 4 }, { "first": 6, "last": 6 }],
                }),
                "pass \"RDR-2\" of column \"Scan\" covers entries 6 to 6, and pass \"RDR-1\" of column \"Scan\" covers entries 6 to 6: the runs of a loop's passes stand apart",
            ),
            (
                "/columns/2/passes/0/runs/1",
                json!({ "first": 8, "last": 8 }),
                "pass \"RDR-1\" of column \"Scan\" has `last` 6 and its last run ends at 8",
            ),
        ];
        for (at, wrong, says) in cases {
            let mut block = sound.clone();
            *block.pointer_mut(at).expect(at) = wrong;
            let error = check(&block).expect_err(at);
            assert!(error.contains(says), "{at}: {error}");
        }
        let mut block = sound.clone();
        block["stands"] = json!(7);
        let error = check(&block).expect_err("stands in no run");
        assert!(
            error.contains("`stands` is entry 7, which is in no column's range"),
            "{error}"
        );
    }

    /// *Step by step*'s panel (spec #2939, #2944): the block's `keys` and
    /// `unset` each name a name once, and not a blank one (clause 44).
    #[test]
    fn a_values_by_step_block_names_its_keys_and_unset_names_once() {
        use serde_json::json;
        let sound = json!({
            "type": "values_by_step",
            "columns": [{ "label": "Pick", "tone": "ok", "first": 0, "last": 1 }],
            "writes": [{ "name": "status", "entry": 0, "at": "2026-12-01T11:59:40Z", "after": { "type": "text", "text": "open" } }],
            "focus": 1,
            "keys": ["container", "carrier"],
            "unset": ["sealedBy"],
        });
        let check = |block: &serde_json::Value| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Transfer".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block.clone()).unwrap()],
            }])
            .check_values_by_step(&["tab".to_owned()])
        };
        assert_eq!(check(&sound), Ok(()));
        let block: Block = serde_json::from_value(sound.clone()).unwrap();
        assert_eq!(serde_json::to_value(&block).unwrap(), sound, "round trip");
        let mut bare = sound.clone();
        bare.as_object_mut().unwrap().remove("keys");
        bare.as_object_mut().unwrap().remove("unset");
        let block: Block = serde_json::from_value(bare.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&block).unwrap(),
            bare,
            "left out when empty"
        );
        for (field, names, says) in [
            (
                "keys",
                json!(["container", "container"]),
                "names \"container\" twice in `keys`",
            ),
            (
                "unset",
                json!(["sealedBy", "sealedBy"]),
                "names \"sealedBy\" twice in `unset`",
            ),
            ("keys", json!([" "]), "names a blank name in `keys`"),
            ("unset", json!([""]), "names a blank name in `unset`"),
        ] {
            let mut block = sound.clone();
            block[field] = names;
            let error = check(&block).expect_err(field);
            assert!(error.contains(says), "{field}: {error}");
        }
    }

    /// A window's way to the entries before it and back to the newest
    /// (#2959): clause 44 holds a values by step block's `earlier` and
    /// `later` as clause 38 holds a timeline's, each worded and on the
    /// page's keys, no `earlier` at the first entry or with no view state, no
    /// `later` at the last, and neither without a window.
    #[test]
    fn a_values_by_step_window_leads_to_the_entries_before_and_the_newest() {
        use serde_json::json;
        let sound = json!({
            "type": "values_by_step",
            "columns": [{ "label": "Pick", "tone": "ok", "first": 26, "last": 525 }],
            "writes": [{ "name": "status", "entry": 26, "at": "2026-12-01T11:59:40Z", "after": { "type": "text", "text": "open" } }],
            "focus": 525,
            "window": { "first": 26, "last": 525, "total": 600 },
            "earlier": { "label": "Read the 500 before", "state": { "tab": ["variables"], "from": ["0"] } },
            "later": { "label": "Read the newest", "state": { "tab": ["variables"] } },
        });
        let keys = ["tab".to_owned(), "from".to_owned()];
        let check = |block: &serde_json::Value| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Transfer".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block.clone()).unwrap()],
            }])
            .check_values_by_step(&keys)
        };
        assert_eq!(check(&sound), Ok(()));
        let block: Block = serde_json::from_value(sound.clone()).unwrap();
        assert_eq!(serde_json::to_value(&block).unwrap(), sound, "round trip");
        let mut bare = sound.clone();
        bare.as_object_mut().unwrap().remove("earlier");
        bare.as_object_mut().unwrap().remove("later");
        let block: Block = serde_json::from_value(bare.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&block).unwrap(),
            bare,
            "left out when `None`"
        );
        assert_eq!(check(&bare), Ok(()), "a window with neither link");
        // A `later` to the plain address, where that shows the newest end.
        let mut plain = sound.clone();
        plain["later"]["state"] = json!({});
        assert_eq!(check(&plain), Ok(()));

        let at_the_start = |mut block: serde_json::Value| {
            block["window"] = json!({ "first": 0, "last": 499, "total": 600 });
            block["columns"][0]["first"] = json!(0);
            block["columns"][0]["last"] = json!(499);
            block["writes"][0]["entry"] = json!(0);
            block["focus"] = json!(499);
            block
        };
        let at_the_end = |mut block: serde_json::Value| {
            block["window"]["last"] = json!(599);
            block["columns"][0]["last"] = json!(599);
            block
        };
        // A window past its whole is refused as one, never read for its end.
        let mut past = sound.clone();
        past["window"]["last"] = json!(u64::MAX);
        assert!(
            check(&past)
                .expect_err("a window past its whole")
                .contains("window is 26 to 18446744073709551615 of 600"),
        );
        let mut no_window = sound.clone();
        no_window.as_object_mut().unwrap().remove("window");
        no_window["columns"][0]["first"] = json!(0);
        no_window["writes"][0]["entry"] = json!(0);
        let cases = [
            (
                at_the_start(sound.clone()),
                "`earlier` link \"Read the 500 before\" stands on one that begins at the first entry",
            ),
            (
                {
                    let mut block = sound.clone();
                    block["earlier"]["state"] = json!({});
                    block
                },
                "`earlier` link \"Read the 500 before\" names no view state",
            ),
            (
                at_the_end(sound.clone()),
                "`later` link \"Read the newest\" stands on one that ends at the last entry",
            ),
            (
                {
                    let mut block = sound.clone();
                    block["later"]["label"] = json!(" ");
                    block
                },
                "a values by step block's `later` link has no words",
            ),
            (
                {
                    let mut block = sound.clone();
                    block["earlier"]["state"]["entry"] = json!(["3"]);
                    block
                },
                "`earlier` link \"Read the 500 before\" sets key \"entry\", which its page does not name",
            ),
            (
                no_window.clone(),
                "`earlier` link \"Read the 500 before\" stands on a block with no `window`",
            ),
            (
                {
                    let mut block = no_window;
                    block.as_object_mut().unwrap().remove("earlier");
                    block
                },
                "`later` link \"Read the newest\" stands on a block with no `window`",
            ),
        ];
        for (block, says) in cases {
            let error = check(&block).expect_err(says);
            assert!(error.contains(says), "{says}: {error}");
        }
    }

    /// What a step called and its error and warning lines (spec #2939,
    /// #2945): each line `err` or `warn` with words, every chip worded and on
    /// the page's keys, a gone one leading nowhere, on a step and on a pass
    /// alike (clause 44).
    #[test]
    fn a_values_by_step_column_says_what_it_called_and_its_lines() {
        use serde_json::json;
        let chip = json!({ "context": "Lane rail", "name": "Restow", "count": 3, "path": "", "state": { "tab": ["trace"] } });
        let gone = json!({ "context": "", "name": "P:2230/0088", "gone": true });
        let sound = json!({
            "type": "values_by_step",
            "columns": [
                {
                    "label": "Pick", "tone": "err", "first": 0, "last": 1,
                    "called": [chip, gone],
                    "lines": [{ "tone": "err", "text": "Service bus: no channel resource is available:", "chips": [chip] },
                              { "tone": "warn", "text": "Retried twice" }],
                },
                {
                    "label": "Weigh", "tone": "ok", "first": 2, "last": 3, "loop": "once for each box",
                    "passes": [{ "label": "box 1", "tone": "ok", "first": 2, "last": 3, "called": [chip],
                                 "lines": [{ "tone": "warn", "text": "Heavy" }] }],
                },
            ],
            "writes": [],
            "focus": 1,
        });
        let check = |block: &serde_json::Value| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Transfer".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block.clone()).unwrap()],
            }])
            .check_values_by_step(&["tab".to_owned()])
        };
        assert_eq!(check(&sound), Ok(()));
        let block: Block = serde_json::from_value(sound.clone()).unwrap();
        let back = serde_json::to_value(&block).unwrap();
        assert_eq!(
            serde_json::from_value::<Block>(back.clone()).unwrap(),
            block,
            "round trip"
        );
        assert_eq!(back["columns"][0]["called"][1]["gone"], json!(true));
        assert_eq!(
            back["columns"][0]["lines"][1],
            json!({ "tone": "warn", "text": "Retried twice" }),
            "chips left out when empty"
        );
        assert!(
            back["columns"][1].get("called").is_none(),
            "left out when empty"
        );
        for (at, wrong, says) in [
            (
                "/columns/0/lines/0/tone",
                json!("ok"),
                "line 0 of column \"Pick\" is in tone ok: a line is `err` or `warn`",
            ),
            (
                "/columns/0/lines/1/text",
                json!(" "),
                "line 1 of column \"Pick\" has no words",
            ),
            (
                "/columns/0/called/0/name",
                json!(""),
                "a chip of what column \"Pick\" called has no name",
            ),
            (
                "/columns/0/called/0/state",
                json!({ "entry": ["1"] }),
                "sets key \"entry\", which its page does not name",
            ),
            (
                "/columns/0/called/1",
                json!({ "name": "P:2230/0088", "gone": true, "path": "transfer/1" }),
                "chip \"P:2230/0088\" of what column \"Pick\" called is gone, yet opens",
            ),
            (
                "/columns/0/lines/0/chips/0/context",
                json!(""),
                "chip \"Restow\" of line 0 of column \"Pick\" has no context",
            ),
            (
                "/columns/1/passes/0/lines/0/tone",
                json!("info"),
                "line 0 of column \"box 1\" is in tone info",
            ),
            (
                "/columns/1/passes/0/called/0/state",
                json!({ "step": ["2"] }),
                "of what column \"box 1\" called sets key \"step\"",
            ),
        ] {
            let mut block = sound.clone();
            *block.pointer_mut(at).expect(at) = wrong;
            let error = check(&block).expect_err(at);
            assert!(error.contains(says), "{at}: {error}");
        }
    }

    /// An item a value names is one of the source's kinds (clause 43), as a
    /// file list's is (#2862).
    #[test]
    fn a_held_loose_file_names_an_item_of_a_declared_kind() {
        let value = serde_json::json!({
            "type": "file", "file": { "key": "m-1", "path": "Load/orderIn", "item": { "kind": "message", "key": "1" } },
            "opens": { "label": "orderIn", "path": "" },
        });
        for block in [
            serde_json::json!({
                "type": "values_by_step", "columns": [], "writes": [],
                "before": { "label": "Start", "values": [{ "name": "orderIn", "value": value }] },
            }),
            // A timeline entry's change (#2860).
            serde_json::json!({ "type": "timeline", "entries": [{
                "at": "2026-12-01T11:59:40.250Z", "tone": "ok", "label": "Pick", "text": "Done",
                "changes": [{ "name": "orderIn", "after": value }],
            }] }),
        ] {
            let view = SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Transfer".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block).unwrap()],
            }]);
            assert_eq!(view.check_loose_items(&["message"]), Ok(()));
            let error = view.check_loose_items(&["transfer"]).unwrap_err();
            assert!(
                error.contains("names an item of kind \"message\""),
                "{error}"
            );
        }
    }

    /// A page head written before tabs (#2726) reads with none and writes
    /// back without the key, so an older adapter's answer is unchanged
    /// (#2729).
    #[test]
    fn a_page_head_without_tabs_reads_and_writes_as_before() {
        let older = serde_json::json!({
            "type": "page_head", "crumbs": [], "title": "Yard", "chip": null,
            "tone": null, "sub": null, "facts": [], "actions": [],
        });
        let block: Block = serde_json::from_value(older.clone()).unwrap();
        assert!(matches!(&block, Block::PageHead { tabs, .. } if tabs.is_empty()));
        assert!(matches!(&block, Block::PageHead { pace: None, .. }));
        assert_eq!(serde_json::to_value(&block).unwrap(), older);
    }

    /// Clause 41 (#2824): the rules the battery's adapters do not each
    /// break, on a search inside a stack. Each view breaks one.
    #[test]
    fn a_search_s_field_choice_has_options_each_worded_and_none_blank() {
        let keys = ["q".to_owned(), "in".to_owned()];
        let with = |options: serde_json::Value| {
            let filters: Block = serde_json::from_value(serde_json::json!({
                "type": "filters",
                "search": { "key": "q", "label": "Find an order",
                    "field": { "key": "in", "label": "Search in", "options": options } },
            }))
            .unwrap();
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Orders".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Stack {
                    blocks: vec![filters],
                }],
            }])
            .check_search_fields(&keys)
        };
        assert_eq!(
            with(
                serde_json::json!([{ "label": "Order number" }, { "label": "Customer", "value": "customer" }])
            ),
            Ok(())
        );
        assert_eq!(
            with(serde_json::json!([])),
            Err("the search \"Find an order\"'s choice of field has no option".into())
        );
        assert_eq!(
            with(
                serde_json::json!([{ "label": "Order number" }, { "label": " ", "value": "customer" }])
            ),
            Err("the search \"Find an order\"'s field option 1 has no words".into())
        );
        assert_eq!(
            with(serde_json::json!([{ "label": "Order number" }, { "label": "Customer", "value": " " }])),
            Err("the search \"Find an order\"'s field option \"Customer\" sets a blank value: `null` is the key unset".into())
        );
        assert_eq!(
            with(serde_json::json!([{ "label": "Customer", "value": "customer" }, { "label": "Client", "value": "customer" }])),
            Err("the search \"Find an order\"'s field option \"Client\" sets the value \"customer\", as an option before it does".into())
        );
    }

    /// A page head may name a pace of its own (#2743): `"pace": "2s"` on the
    /// wire, left out when unset.
    #[test]
    fn a_page_head_names_its_pace_as_its_short_word() {
        let named = serde_json::json!({
            "type": "page_head", "crumbs": [], "title": "Transfer", "chip": null,
            "tone": null, "sub": null, "facts": [], "actions": [], "pace": "2s",
        });
        let block: Block = serde_json::from_value(named.clone()).unwrap();
        assert!(matches!(
            &block,
            Block::PageHead {
                pace: Some(crate::page::Pace::TwoSeconds),
                ..
            }
        ));
        assert_eq!(serde_json::to_value(&block).unwrap(), named);
    }

    /// Every block, with every field, survives the hop in both directions --
    /// the view crosses a process boundary as plain data (spec §3a).
    #[test]
    fn every_block_round_trips() {
        let view = SourceView {
            zone: None,
            actions: every_action(),
            sections: vec![
                ViewSection {
                    id: "overview".into(),
                    title: "Overview".into(),
                    count: None,
                    deferred: false,
                    blocks: every_block(),
                },
                ViewSection {
                    id: "log".into(),
                    title: "Log".into(),
                    count: Some(3),
                    deferred: true,
                    blocks: vec![],
                },
            ],
        };
        let json = serde_json::to_string(&view).unwrap();
        let back: SourceView = serde_json::from_str(&json).unwrap();
        assert_eq!(back, view);
        assert_eq!(view.sections[0].blocks.len(), 24, "a block lost its probe");
    }

    /// #2794: a timeline entry's `heading` and `chips`, a chip's `state` and
    /// the block's `total` are left out on the wire when unset, and read
    /// back as unset when absent.
    #[test]
    fn a_timeline_leaves_out_what_is_unset() {
        let wire = serde_json::json!({
            "type": "timeline",
            "entries": [{ "at": "2026-12-01T11:59:40.250Z", "tone": "ok", "label": "Load", "text": "Done" }],
        });
        let block: Block = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(
            block,
            Block::Timeline {
                entries: vec![TimelineEntry {
                    at: "2026-12-01T11:59:40.250Z".into(),
                    tone: Tone::Ok,
                    heading: false,
                    label: "Load".into(),
                    text: "Done".into(),
                    chips: vec![],
                    changes: vec![],
                }],
                total: None,
                focus: None,
                start: None,
                earlier: None,
                later: None,
            }
        );
        assert_eq!(serde_json::to_value(&block).unwrap(), wire);
        let chip: TimelineChip = serde_json::from_value(
            serde_json::json!({ "label": "crane-4", "path": "crane/crane-4" }),
        )
        .unwrap();
        assert!(chip.state.is_empty());
        assert_eq!(
            serde_json::to_value(&chip).unwrap(),
            serde_json::json!({ "label": "crane-4", "path": "crane/crane-4" })
        );
    }

    /// #2794, battery clause 38: a timeline holds at most
    /// [`TIMELINE_ENTRIES`], says a `total` only past what it sent, keeps its
    /// instants RFC 3339 and oldest first, and its chips worded and on the
    /// page's keys; the check finds a timeline inside an arrangement.
    #[test]
    fn a_timeline_keeps_its_shape() {
        let entry = |at: &str, chips: Vec<TimelineChip>| TimelineEntry {
            at: at.into(),
            tone: Tone::Info,
            heading: false,
            label: "Lift".into(),
            text: format!("at {at}"),
            chips,
            changes: vec![],
        };
        let focused = |entries: Vec<TimelineEntry>, total: Option<u64>, focus: Option<u64>| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Transfer".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Stack {
                    blocks: vec![Block::Timeline {
                        entries,
                        total,
                        focus,
                        start: None,
                        earlier: None,
                        later: None,
                    }],
                }],
            }])
        };
        let view = |entries: Vec<TimelineEntry>, total: Option<u64>| focused(entries, total, None);
        let chip = |label: &str, key: &str| TimelineChip {
            label: label.into(),
            path: "crane/crane-4".into(),
            state: [(key.to_owned(), vec!["trace".to_owned()])].into(),
        };
        let keys = ["tab".to_owned()];
        let same_ms = "2026-12-01T11:59:40.250Z";
        let fine = view(
            vec![
                entry(same_ms, vec![chip("crane-4", "tab")]),
                entry(same_ms, vec![]),
                entry("2026-12-01T12:59:40.251+01:00", vec![]),
            ],
            None,
        );
        assert_eq!(fine.check_timelines(&keys), Ok(()));
        let failure = |v: SourceView| v.check_timelines(&keys).unwrap_err();
        let back = failure(view(
            vec![
                entry(same_ms, vec![]),
                entry("2026-12-01T11:59:40.249Z", vec![]),
            ],
            None,
        ));
        assert!(
            back.contains("entry 1") && back.contains("before"),
            "{back}"
        );
        let unparsed = failure(view(vec![entry("11:59:40", vec![])], None));
        assert!(unparsed.contains("RFC 3339"), "{unparsed}");
        let full: Vec<TimelineEntry> = (0..TIMELINE_ENTRIES)
            .map(|_| entry(same_ms, vec![]))
            .collect();
        assert_eq!(
            view(full.clone(), Some(1204)).check_timelines(&keys),
            Ok(())
        );
        let over = failure(view(
            [full.clone(), vec![entry(same_ms, vec![])]].concat(),
            None,
        ));
        assert!(over.contains("501 entries"), "{over}");
        let total = failure(view(vec![entry(same_ms, vec![])], Some(1)));
        assert!(total.contains("`total` is 1"), "{total}");
        let stray = failure(view(
            vec![entry(same_ms, vec![chip("crane-4", "at")])],
            None,
        ));
        assert!(
            stray.contains("\"crane-4\"") && stray.contains("\"at\""),
            "{stray}"
        );
        let blank = failure(view(vec![entry(same_ms, vec![chip(" ", "tab")])], None));
        assert!(blank.contains("no words"), "{blank}");
        // #2810: the entry to bring into view is one the timeline sent.
        let two = || vec![entry(same_ms, vec![]), entry(same_ms, vec![])];
        assert_eq!(focused(two(), None, Some(1)).check_timelines(&keys), Ok(()));
        let past = failure(focused(two(), None, Some(2)));
        assert!(
            past.contains("`focus` is 2") && past.contains("2 entries"),
            "{past}"
        );
    }

    /// #2861, battery clauses 36, 38 and 43: a window's ends are places in
    /// the whole, in order, and it is a part of it; a timeline's `start`
    /// stands beside a `total` its entries end within, its `earlier` link
    /// only where entries stand before its first and its `later` one only
    /// where some stand after its last, each worded and on the page's
    /// keys, and only the `later` one may name none. Each is left out on the
    /// wire when unset.
    #[test]
    fn a_window_is_a_part_of_a_whole() {
        let keys = ["tab".to_owned(), "from".to_owned(), "message".to_owned()];
        let view = |block: serde_json::Value| -> SourceView {
            serde_json::from_value(serde_json::json!({
                "sections": [{ "id": "page", "title": "Transfer", "count": null, "deferred": false,
                    "blocks": [block] }],
                "actions": [],
            }))
            .unwrap()
        };
        let window = |first: u64, last: u64, total: u64| serde_json::json!({ "first": first, "last": last, "total": total });
        let steps = |window| {
            view(serde_json::json!({ "type": "steps", "steps": [], "window": window }))
                .check_steps(&keys)
        };
        let files = |window| {
            view(serde_json::json!({ "type": "file_list", "files": [], "pick": "message", "window": window }))
                .check_file_lists(&keys)
        };
        for fine in [window(27, 526, 527), window(0, 499, 527), window(5, 5, 7)] {
            assert_eq!(steps(fine.clone()), Ok(()));
            assert_eq!(files(fine), Ok(()));
        }
        for (wrong, said) in [
            (window(27, 527, 527), "window is 27 to 527 of 527:"),
            (window(3, 2, 9), "window is 3 to 2 of 9:"),
            (
                window(0, 526, 527),
                "window is 0 to 526 of 527, which is the whole:",
            ),
        ] {
            let on = steps(wrong.clone()).unwrap_err();
            assert!(on.starts_with(&format!("a steps block's {said}")), "{on}");
            let on = files(wrong).unwrap_err();
            assert!(on.starts_with(&format!("a file list's {said}")), "{on}");
        }

        let entry = serde_json::json!({ "at": "2026-12-01T11:59:40.250Z", "tone": "ok", "label": "Lift", "text": "Done" });
        let timeline = |more: serde_json::Value| {
            let mut block = serde_json::json!({ "type": "timeline", "entries": [entry, entry] });
            for (key, value) in more.as_object().unwrap() {
                block[key] = value.clone();
            }
            view(block).check_timelines(&keys)
        };
        let link =
            |label: &str, key: &str| serde_json::json!({ "label": label, "state": { key: ["0"] } });
        let earlier = link;
        let later = link;
        for fine in [
            serde_json::json!({ "total": 29, "start": 27, "focus": 1, "earlier": earlier("Read the 500 before", "from") }),
            serde_json::json!({ "total": 3, "start": 0 }),
            serde_json::json!({ "total": 3 }),
            serde_json::json!({ "total": 30, "start": 27, "earlier": earlier("Before", "from"), "later": later("Read the newest", "tab") }),
            serde_json::json!({ "total": 3, "start": 0, "later": later("Read the newest", "tab") }),
            serde_json::json!({ "total": 3, "later": later("Read the newest", "tab") }),
            // The plain address, where the trace is the page's first tab.
            serde_json::json!({ "total": 30, "start": 27, "later": { "label": "Read the newest", "state": {} } }),
            serde_json::json!({ "total": 30, "start": 27, "later": { "label": "Read the newest" } }),
        ] {
            assert_eq!(timeline(fine), Ok(()));
        }
        for (wrong, said) in [
            (
                serde_json::json!({ "start": 27 }),
                "a timeline's `start` is 27 without a `total`:",
            ),
            (
                serde_json::json!({ "total": 28, "start": 27 }),
                "a timeline of 2 entries from `start` 27 ends past its `total` of 28",
            ),
            (
                serde_json::json!({ "total": 29, "earlier": earlier("Before", "from") }),
                "a timeline's `earlier` link \"Before\" stands on one that begins at the first entry:",
            ),
            (
                serde_json::json!({ "total": 29, "start": 0, "earlier": earlier("Before", "from") }),
                "a timeline's `earlier` link \"Before\" stands on one that begins at the first entry:",
            ),
            (
                serde_json::json!({ "total": 29, "start": 27, "earlier": earlier(" ", "from") }),
                "a timeline's `earlier` link has no words",
            ),
            (
                serde_json::json!({ "total": 29, "start": 27, "earlier": earlier("Before", "at") }),
                "a timeline's `earlier` link \"Before\" sets key \"at\", which its page does not name",
            ),
            (
                serde_json::json!({ "total": 29, "start": 27, "later": later("Newest", "tab") }),
                "a timeline's `later` link \"Newest\" stands on one that ends at the last entry:",
            ),
            (
                serde_json::json!({ "later": later("Newest", "tab") }),
                "a timeline's `later` link \"Newest\" stands on one that ends at the last entry:",
            ),
            (
                serde_json::json!({ "entries": [], "total": 29, "start": 29 }),
                "a timeline's `start` is 29 beside no entries:",
            ),
            (
                serde_json::json!({ "total": 29, "start": 27, "earlier": { "label": "Before", "state": {} } }),
                "a timeline's `earlier` link \"Before\" names no view state:",
            ),
            (
                serde_json::json!({ "total": 29, "start": 27, "earlier": { "label": "Before" } }),
                "a timeline's `earlier` link \"Before\" names no view state:",
            ),
            (
                serde_json::json!({ "total": 30, "start": 27, "later": later(" ", "tab") }),
                "a timeline's `later` link has no words",
            ),
            (
                serde_json::json!({ "total": 30, "start": 27, "later": later("Newest", "at") }),
                "a timeline's `later` link \"Newest\" sets key \"at\", which its page does not name",
            ),
            (
                serde_json::json!({ "total": 29, "start": 27, "focus": 27 }),
                "a timeline's `focus` is 27 beside 2 entries",
            ),
        ] {
            let error = timeline(wrong).unwrap_err();
            assert!(error.starts_with(said), "{error}");
        }
        for wire in [
            serde_json::json!({ "type": "steps", "steps": [] }),
            serde_json::json!({ "type": "file_list", "files": [], "pick": "message" }),
        ] {
            let block: Block = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(serde_json::to_value(&block).unwrap(), wire);
        }
    }

    /// #2860, battery clause 38: an entry's changes are named, a local one's
    /// line not blank, each with a value before or after; a value's text is within [`VALUE_TEXT`],
    /// and its file is keyed, has a path and opens by a worded link on the
    /// page's keys. One file may stand in several values: what one write
    /// left is what the next one found.
    #[test]
    fn a_timeline_entry_s_changes_keep_their_shape() {
        let keys = ["tab".to_owned()];
        let checked = |changes: serde_json::Value| {
            let view: SourceView = serde_json::from_value(serde_json::json!({
                "sections": [{ "id": "page", "title": "Transfer", "count": null, "deferred": false,
                    "blocks": [{ "type": "timeline", "entries": [{
                        "at": "2026-12-01T11:59:40.250Z", "tone": "info", "label": "Lift",
                        "text": "Step 2 of 3", "changes": changes,
                    }] }] }],
                "actions": [],
            }))
            .unwrap();
            view.check_timelines(&keys)
        };
        let text = |text: &str| serde_json::json!({ "type": "text", "text": text });
        let file = |key: &str, path: &str, label: &str, state: &str| {
            serde_json::json!({
                "type": "file", "file": { "key": key, "path": path },
                "opens": { "label": label, "path": "transfer/rail-1", "state": { state: ["messages"] } },
            })
        };
        let first = file("m-1", "Restow/statusIn", "gzip", "tab");
        let held = "x".repeat(VALUE_TEXT);
        assert_eq!(
            checked(serde_json::json!([
                { "name": "status", "before": text(""), "after": text("lifting") },
                { "name": "gang", "before": text(&held), "local": "local to Unlash" },
                { "name": "statusIn", "after": first },
                { "name": "statusIn", "before": first, "after": file("m-5", "Restow/statusIn", "gzip", "tab") },
            ])),
            Ok(())
        );
        let on = "timeline entry 0 (\"Step 2 of 3\")";
        for (change, said) in [
            (
                serde_json::json!({ "name": " ", "after": text("a") }),
                format!("a change of {on} has a blank name"),
            ),
            (
                serde_json::json!({ "name": "gang", "after": text("a"), "local": " " }),
                format!("change \"gang\" of {on} has a blank `local`:"),
            ),
            (
                serde_json::json!({ "name": "gang" }),
                format!("{on} changes \"gang\" from no value to none: leave such a change out"),
            ),
            (
                serde_json::json!({ "name": "list", "after": text(&format!("{held}x")) }),
                format!("{on}: a value of \"list\" is a text of 65537 bytes"),
            ),
            (
                serde_json::json!({ "name": "in", "before": file(" ", "Restow/in", "gzip", "tab") }),
                format!("{on}: a value of \"in\" is a loose file with a blank key or path"),
            ),
            (
                serde_json::json!({ "name": "in", "after": file("m-1", "Restow/in", " ", "tab") }),
                format!("{on}: a value of \"in\", loose file \"m-1\", has no words"),
            ),
            (
                serde_json::json!({ "name": "in", "after": file("m-1", "Restow/in", "gzip", "at") }),
                format!("{on}: a value of \"in\", loose file \"m-1\", opens key \"at\""),
            ),
        ] {
            let error = checked(serde_json::json!([change])).unwrap_err();
            assert!(error.starts_with(&said), "{error}");
        }
    }

    /// #2860: an entry's changes, a change's values and its `local` line, and
    /// a value's `cut` are left out on the wire when unset.
    #[test]
    fn an_entry_s_changes_leave_out_what_is_unset() {
        let wire = serde_json::json!([
            { "name": "status", "before": { "type": "text", "text": "valid" }, "after": { "type": "text", "text": "mapped" } },
            { "name": "gang", "before": { "type": "text", "text": "Gang 3", "cut": true }, "local": "local to Unlash" },
        ]);
        let changes: Vec<EntryChange> = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(changes[1].after, None);
        assert_eq!(changes[1].local.as_deref(), Some("local to Unlash"));
        assert_eq!(changes[0].local, None);
        assert_eq!(serde_json::to_value(&changes).unwrap(), wire);
    }

    /// Spec #2784, #2799: a bulk-able action stands on a table's row; on
    /// the toolbar, an actions block, a page head or a note it is a fault.
    #[test]
    fn only_a_table_row_s_action_is_bulk_able() {
        let bulk = serde_json::json!({
            "write_op": "source_action", "label": "Pause", "confirm": null, "bulk": true,
        });
        let block = |wire: serde_json::Value| serde_json::from_value::<Block>(wire).unwrap();
        let view = |blocks: Vec<Block>| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks,
            }])
        };
        let row = block(serde_json::json!({
            "type": "table", "columns": [], "empty": "",
            "rows": [{ "key": "k", "cells": [], "actions": [bulk] }],
        }));
        assert_eq!(view(vec![row]).check_bulk(), Ok(()));
        let said = "action \"Pause\" is marked bulk-able: only a table row's action is";
        let mut toolbar = view(vec![]);
        toolbar.actions = vec![serde_json::from_value(bulk.clone()).unwrap()];
        assert_eq!(toolbar.check_bulk(), Err(format!("the toolbar's {said}")));
        assert_eq!(
            view(vec![block(
                serde_json::json!({ "type": "actions", "actions": [bulk] })
            )])
            .check_bulk(),
            Err(format!("an actions block's {said}"))
        );
        assert_eq!(
            view(vec![block(
                serde_json::json!({ "type": "note", "text": "", "actions": [bulk] })
            )])
            .check_bulk(),
            Err(format!("a note's {said}"))
        );
        assert_eq!(
            view(vec![block(serde_json::json!({
                "type": "page_head", "crumbs": [], "title": "Yard", "chip": null,
                "tone": null, "sub": null, "actions": [bulk],
            }))])
            .check_bulk(),
            Err(format!("the page head's {said}"))
        );
        let mut plain = bulk.clone();
        plain["bulk"] = false.into();
        assert_eq!(
            view(vec![block(
                serde_json::json!({ "type": "actions", "actions": [plain] })
            )])
            .check_bulk(),
            Ok(())
        );
    }

    /// Spec #2784, #2801: an action that names its items stands off a table
    /// row, is not bulk-able, names no `entity`, and names each item once.
    #[test]
    fn an_action_that_names_its_items_is_no_row_action() {
        let retry = serde_json::json!({
            "write_op": "source_action", "label": "Retry all 2…", "confirm": null,
            "items": ["yard:t-1", "yard:t-2"],
        });
        let block = |wire: serde_json::Value| serde_json::from_value::<Block>(wire).unwrap();
        let view = |blocks: Vec<Block>| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks,
            }])
        };
        let head = |action: &serde_json::Value| {
            block(serde_json::json!({
                "type": "page_head", "crumbs": [], "title": "Yard", "chip": null,
                "tone": null, "sub": null, "actions": [action],
            }))
        };
        assert_eq!(view(vec![head(&retry)]).check_named_items(), Ok(()));
        let read: ViewAction = serde_json::from_value(retry.clone()).unwrap();
        assert_eq!(read.items, ["yard:t-1", "yard:t-2"]);
        assert_eq!(
            serde_json::to_value(&read).unwrap()["items"],
            retry["items"]
        );
        let none = serde_json::to_value(ViewAction::new("source_action", "Pause")).unwrap();
        assert!(none.get("items").is_none(), "{none}");
        let row = view(vec![block(serde_json::json!({
            "type": "table", "columns": [], "empty": "",
            "rows": [{ "key": "t-1", "cells": [], "actions": [retry] }],
        }))]);
        assert_eq!(
            row.check_named_items(),
            Err(
                "row \"t-1\"'s action \"Retry all 2…\" names its items: a row's action acts on its row"
                    .into()
            )
        );
        let fault = |edit: &dyn Fn(&mut serde_json::Value)| {
            let mut action = retry.clone();
            edit(&mut action);
            view(vec![head(&action)]).check_named_items().unwrap_err()
        };
        let bulk = fault(&|a| a["bulk"] = true.into());
        assert!(bulk.contains("marked bulk-able"), "{bulk}");
        let entity = fault(&|a| a["entity"] = "yard:t-3".into());
        assert!(entity.contains("\"yard:t-3\""), "{entity}");
        let twice = fault(&|a| a["items"] = serde_json::json!(["yard:t-1", "yard:t-1"]));
        assert!(twice.contains("named twice"), "{twice}");
        let blank = fault(&|a| a["items"] = serde_json::json!(["yard:t-1", " "]));
        assert!(blank.contains("blank"), "{blank}");
        let mut toolbar = view(vec![]);
        toolbar.actions = vec![serde_json::from_value(retry).unwrap()];
        toolbar.actions[0].bulk = true;
        assert!(
            toolbar
                .check_named_items()
                .unwrap_err()
                .starts_with("the toolbar's")
        );
    }

    /// #2773: a read by key or past the mirror names the table it is of, so
    /// the tables of one view, those an arrangement holds too, name
    /// themselves apart. One table may name none; a second that names none,
    /// or two of one name, is a fault that says which.
    #[test]
    fn the_tables_of_a_view_name_themselves_apart() {
        let table = |id: Option<&str>| {
            let mut wire = serde_json::json!({
                "type": "table", "columns": [], "rows": [], "empty": "",
            });
            if let Some(id) = id {
                wire["id"] = id.into();
            }
            serde_json::from_value::<Block>(wire).unwrap()
        };
        let view = |blocks: Vec<Block>| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks,
            }])
        };
        let panel = |panel: Block, main: Block| Block::SidePanel {
            width: None,
            panel: Box::new(panel),
            main: Box::new(main),
        };
        assert_eq!(view(vec![table(None)]).check_tables(), Ok(()));
        assert_eq!(
            view(vec![panel(table(Some("steps")), table(None))]).check_tables(),
            Ok(()),
            "one table names none, the other names itself"
        );
        assert_eq!(
            view(vec![panel(table(None), table(None))]).check_tables(),
            Err("two tables name no `id`: every table of a view but one names itself".to_owned())
        );
        assert_eq!(
            view(vec![
                table(Some("steps")),
                panel(table(None), table(Some("steps")))
            ])
            .check_tables(),
            Err(
                "two tables are named \"steps\": each table of a view names itself apart"
                    .to_owned()
            )
        );
        let Block::Table { id, .. } = table(None) else {
            unreachable!()
        };
        assert_eq!(id, "", "absent reads as the table that names none");
        assert_eq!(
            serde_json::to_value(table(None)).unwrap().get("id"),
            None,
            "and is left out again"
        );
    }

    /// Spec #2719, #2732: a table as an adapter writes it, with the optional
    /// fields left out, reads as a table with none of them, and every typed
    /// value and size is spelled by its `type`.
    #[test]
    fn a_table_reads_from_the_wire_with_its_optional_fields_left_out() {
        let wire = serde_json::json!({
            "type": "table",
            "columns": [
                { "label": "", "kind": "state" },
                { "label": "Took", "kind": "duration", "width": { "type": "pixels", "px": 90 } },
            ],
            "rows": [{ "key": "a", "cells": [
                { "type": "state", "word": "done", "tone": "ok" },
                { "type": "duration", "seconds": 48 },
            ] }],
            "empty": "Nothing yet.",
        });
        let Block::Table {
            id: _,
            columns,
            rows,
            empty,
            no_match,
            older,
            total: _,
        } = serde_json::from_value(wire).unwrap()
        else {
            panic!("not a table");
        };
        assert_eq!(columns[0].width, None);
        assert_eq!(columns[1].width, Some(Size::Pixels { px: 90 }));
        assert_eq!(
            rows[0].cells[1],
            Some(ViewValue::Duration {
                seconds: 48,
                since: None
            })
        );
        assert_eq!(rows[0].path, None, "a row with no address is plain");
        assert_eq!((empty.as_str(), no_match), ("Nothing yet.", None));
        assert_eq!(older, None, "absent reads as no older rows");
    }

    /// Issue #2030: a write the credential cannot make is drawn disabled with
    /// the reason wherever the view offers it -- the toolbar, an actions
    /// block, a settings block's values, a diff's line comments -- and every
    /// other write is left as the adapter drew it.
    #[test]
    fn a_refused_write_is_disabled_wherever_the_view_offers_it() {
        let mut view = SourceView {
            zone: None,
            actions: every_action(),
            sections: vec![ViewSection {
                id: "overview".into(),
                title: "Overview".into(),
                count: None,
                deferred: false,
                blocks: every_block(),
            }],
        };
        let before = view.clone();
        view.refuse_writes(|op| {
            matches!(op, "submit_review" | "set_parameter" | "delete_branch")
                .then(|| "No write scope".to_owned())
        });

        let actions_block = |view: &SourceView| {
            view.sections[0]
                .blocks
                .iter()
                .find_map(|b| match b {
                    Block::Actions { actions } => Some(actions.clone()),
                    _ => None,
                })
                .unwrap()
        };
        for (drawn, was) in [
            (view.actions.clone(), before.actions.clone()),
            (actions_block(&view), actions_block(&before)),
        ] {
            let disabled: Vec<(&str, Option<&str>)> = drawn
                .iter()
                .map(|a| (a.label.as_str(), a.disabled.as_deref()))
                .collect();
            assert_eq!(
                disabled,
                [
                    ("Merge…", None),
                    ("Approve…", Some("No write scope")),
                    ("Submit review…", Some("No write scope")),
                    // A reason the adapter gave gives way: the credential's
                    // holds whatever else changes.
                    ("Delete branch…", Some("No write scope")),
                ]
            );
            assert_eq!(drawn[0], was[0], "an allowed write is untouched");
        }
        for block in &view.sections[0].blocks {
            match block {
                Block::Diff { commentable, .. } => {
                    assert_eq!(*commentable, None, "no line comments to send");
                }
                Block::Settings { values, .. } => {
                    assert!(values.iter().all(|v| !v.editable), "{values:?}");
                }
                _ => {}
            }
        }
    }

    /// #2748: a table row's actions are writes the view offers too, so a
    /// write the credential cannot make is disabled on every row with the
    /// reason, and a row whose actions it can make is left as drawn.
    #[test]
    fn a_refused_write_is_disabled_on_a_table_s_rows() {
        let table = |view: &SourceView| {
            view.sections[0]
                .blocks
                .iter()
                .find_map(|b| match b {
                    Block::Table { rows, .. } => Some(rows.clone()),
                    _ => None,
                })
                .unwrap()
        };
        let mut view = SourceView::new(vec![ViewSection {
            id: "page".into(),
            title: "Yard".into(),
            count: None,
            deferred: false,
            blocks: every_block(),
        }]);
        let before = table(&view);
        assert_eq!(before[0].actions[0].disabled, None, "{before:?}");
        view.refuse_writes(|_| None);
        assert_eq!(table(&view), before, "a write it can make is untouched");
        view.refuse_writes(|op| (op == crate::SOURCE_ACTION).then(|| "Read only".to_owned()));
        assert_eq!(
            table(&view)[0].actions[0].disabled.as_deref(),
            Some("Read only")
        );
    }

    /// A tree and a file on the wire, as the TypeScript mirror reads them:
    /// entry kinds are snake_case words, a directory has no size, and an
    /// entry that cannot be opened has no section.
    #[test]
    fn a_tree_and_a_file_have_the_wire_shape_the_shell_reads() {
        let tree = Block::Tree {
            trail: vec![Crumb {
                name: "main".into(),
                section: "files".into(),
            }],
            entries: vec![
                TreeEntry {
                    name: "src".into(),
                    kind: EntryKind::Dir,
                    size: None,
                    section: Some("files:src".into()),
                },
                TreeEntry {
                    name: "vendor".into(),
                    kind: EntryKind::Submodule,
                    size: None,
                    section: None,
                },
            ],
            truncated: false,
            url: None,
            paths: None,
            commit: None,
            read_alone: None,
        };
        assert_eq!(
            serde_json::to_value(&tree).unwrap(),
            serde_json::json!({
                "type": "tree",
                "trail": [{ "name": "main", "section": "files" }],
                "entries": [
                    { "name": "src", "kind": "dir", "size": null, "section": "files:src" },
                    { "name": "vendor", "kind": "submodule", "size": null, "section": null }
                ],
                "truncated": false,
                "url": null
            })
        );
        let file = Block::File {
            trail: vec![],
            path: "logo.png".into(),
            text: String::new(),
            language: None,
            size: 2048,
            truncated: false,
            binary: true,
            url: None,
            sha: None,
            commit: None,
        };
        assert_eq!(
            serde_json::to_value(&file).unwrap(),
            serde_json::json!({
                "type": "file", "trail": [], "path": "logo.png", "text": "",
                "language": null, "size": 2048, "truncated": false, "binary": true,
                "url": null, "sha": null, "commit": null
            })
        );
        // A file block from before the blob was drawn reads as one without
        // it (#883).
        let old: Block = serde_json::from_value(serde_json::json!({
            "type": "file", "trail": [], "path": "a.txt", "text": "a\n",
            "language": null, "size": 2, "truncated": false, "binary": false,
            "url": null
        }))
        .expect("a file block without a sha reads");
        assert!(
            matches!(
                old,
                Block::File {
                    sha: None,
                    commit: None,
                    ..
                }
            ),
            "{old:?}"
        );
    }

    /// The wire shape the TypeScript mirror is written against: blocks are a
    /// union on `type`, tones and diff kinds are snake_case words.
    #[test]
    fn the_wire_shape_is_a_union_on_type() {
        let facts = serde_json::to_value(Block::Facts {
            facts: vec![Fact {
                label: "Outcome".into(),
                value: "failed".into(),
                tone: Some(Tone::Err),
                account: None,
            }],
        })
        .unwrap();
        assert_eq!(
            facts,
            serde_json::json!({
                "type": "facts",
                "facts": [{ "label": "Outcome", "value": "failed", "tone": "err" }]
            })
        );
        let mut files = crate::diff::parse(include_str!("../fixtures/diff/add.diff"));
        files[0].threads = vec![LineThread {
            side: crate::ReviewSide::New,
            line: 2,
            outdated: false,
            comments: vec![LineComment {
                author: "olu".into(),
                body: "nit".into(),
                at: None,
                author_name: None,
            }],
            id: None,
            resolved_by: None,
            replies: false,
            commit: None,
            hunk: None,
            resolved_by_name: None,
        }];
        let diff = serde_json::to_value(Block::Diff {
            files,
            truncated: false,
            commentable: Some(Commenting {
                write_op: "submit_review".into(),
                reply: None,
                resolve: None,
                head: None,
            }),
            gone: vec![FileThread {
                path: "gone.txt".into(),
                thread: LineThread {
                    side: crate::ReviewSide::Old,
                    line: 4,
                    outdated: true,
                    comments: vec![LineComment {
                        author: "olu".into(),
                        body: "was".into(),
                        at: None,
                        author_name: None,
                    }],
                    id: None,
                    resolved_by: None,
                    replies: false,
                    commit: None,
                    hunk: None,
                    resolved_by_name: None,
                },
            }],
            range: None,
        })
        .unwrap();
        assert_eq!(
            diff,
            serde_json::json!({
                "type": "diff",
                "truncated": false,
                "commentable": { "write_op": "submit_review", "reply": null, "resolve": null, "head": null },
                "gone": [{
                    "path": "gone.txt",
                    "thread": {
                        "side": "old", "line": 4, "outdated": true,
                        "comments": [{ "author": "olu", "body": "was", "at": null }],
                        "id": null, "resolved_by": null, "replies": false
                    }
                }],
                "files": [{
                    "path": "added.txt",
                    "old_path": null,
                    "change": "added",
                    "additions": 2,
                    "deletions": 0,
                    "truncated": false,
                    "blob": "5786b13",
                    "hunks": [{
                        "header": "@@ -0,0 +1,2 @@",
                        "lines": [
                            { "kind": "add", "old": null, "new": 1, "text": "brand" },
                            { "kind": "add", "old": null, "new": 2, "text": "new" }
                        ]
                    }],
                    "threads": [{
                        "side": "new", "line": 2, "outdated": false,
                        "comments": [{ "author": "olu", "body": "nit", "at": null }],
                        "id": null, "resolved_by": null, "replies": false
                    }]
                }]
            })
        );
        // A diff drawn before #709 -- no threads, no `commentable` -- decodes
        // as one nobody commented on and nobody may.
        let before: Block = serde_json::from_value(serde_json::json!({
            "type": "diff", "truncated": false,
            "files": [{ "path": "a", "old_path": null, "change": "added", "additions": 0,
                        "deletions": 0, "truncated": false, "hunks": [] }]
        }))
        .unwrap();
        let Block::Diff {
            files,
            commentable,
            gone,
            ..
        } = before
        else {
            panic!("a diff decodes as a diff");
        };
        assert!(files[0].threads.is_empty() && commentable.is_none() && gone.is_empty());
        // A diff's range (#2273, #2310) is absent on the wire when `None`
        // (above), and so is its `reviewed`.
        let range = serde_json::to_value(DiffRange {
            repository: "g:o/r".into(),
            base: "b".into(),
            head: "h".into(),
            commits: Vec::new(),
            reviewed: None,
        })
        .unwrap();
        assert_eq!(
            range,
            serde_json::json!({ "repository": "g:o/r", "base": "b", "head": "h", "commits": [] })
        );
        // A row's commit hint is absent on the wire when it is `None`, so the
        // shell's row keeps the shape #661 froze; one sent without it decodes.
        let row = ViewRow {
            entity_id: None,
            title: "t".into(),
            meta: None,
            tone: None,
            chip: None,
            url: None,
            commit: None,
            author: None,
        };
        let wire = serde_json::to_value(&row).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({ "entity_id": null, "title": "t", "meta": null, "tone": null,
                                "chip": null, "url": null })
        );
        assert_eq!(serde_json::from_value::<ViewRow>(wire).unwrap(), row);
        assert_eq!(
            serde_json::to_value(Block::Settings {
                title: None,
                entity: "teamcity:buildType:X".into(),
                write_op: "set_parameter".into(),
                values: vec![],
            })
            .unwrap()["type"],
            "settings"
        );
        let merge = serde_json::json!({
            "write_op": "merge_pull_request",
            "label": "Merge…",
            "fields": [
                { "name": "style", "label": "Style",
                  "kind": { "type": "choice", "options": [
                      { "value": "merge", "label": "Merge commit" },
                      { "value": "squash", "label": "Squash" } ] },
                  "value": null, "required": true, "placeholder": null },
                { "name": "delete_branch", "label": "Delete the branch",
                  "kind": { "type": "flag" },
                  "value": "true", "required": false, "placeholder": null },
                { "name": "title", "label": "Title",
                  "kind": { "type": "text", "suggestions": [] },
                  "value": null, "required": false, "placeholder": "a line" },
                { "name": "body", "label": "Description",
                  "kind": { "type": "long_text" },
                  "value": null, "required": false, "placeholder": null }
            ],
            "confirm": "Merge?",
            "primary": true,
            "danger": false,
            "disabled": "Not mergeable",
            "with_settings": false,
            "values": {},
            "entity": null,
            "line_comments": "none"
        });
        let action = ViewAction {
            fields: vec![
                ActionField {
                    required: true,
                    ..ActionField::new(
                        "style",
                        "Style",
                        FieldKind::Choice {
                            options: vec![
                                ChoiceOption::new("merge", "Merge commit"),
                                ChoiceOption::new("squash", "Squash"),
                            ],
                        },
                    )
                },
                ActionField {
                    value: Some("true".into()),
                    ..ActionField::new("delete_branch", "Delete the branch", FieldKind::Flag)
                },
                ActionField {
                    placeholder: Some("a line".into()),
                    ..ActionField::new(
                        "title",
                        "Title",
                        FieldKind::Text {
                            suggestions: vec![],
                        },
                    )
                },
                ActionField::new("body", "Description", FieldKind::LongText),
            ],
            confirm: Some("Merge?".into()),
            primary: true,
            disabled: Some("Not mergeable".into()),
            ..ViewAction::new("merge_pull_request", "Merge…")
        };
        assert_eq!(
            serde_json::to_value(Block::Actions {
                actions: vec![action.clone()],
            })
            .unwrap(),
            serde_json::json!({ "type": "actions", "actions": [merge] })
        );
        // The toolbar is the view's own list, and the flags and the field's
        // optional parts may be left out: an action drawn with only its op,
        // label and sentence, and a view with no actions at all, decode.
        assert_eq!(
            serde_json::from_value::<ViewAction>(serde_json::json!({
                "write_op": "run_build", "label": "Run", "confirm": null
            }))
            .unwrap(),
            ViewAction::new("run_build", "Run")
        );
        // Fixed answers the source sets (#705): an object of names to text,
        // never drawn, so one op can be two actions (*Approve…*, *Request
        // changes…*).
        let approve = ViewAction {
            values: [("verdict".to_owned(), "approve".to_owned())].into(),
            ..ViewAction::new("submit_review", "Approve…")
        };
        assert_eq!(
            serde_json::to_value(&approve).unwrap()["values"],
            serde_json::json!({ "verdict": "approve" })
        );
        // What an action does with the pending line comments (#709): a
        // snake_case word, `none` when absent.
        for (use_, word) in [
            (LineComments::None, "none"),
            (LineComments::Sends, "sends"),
            (LineComments::Requires, "requires"),
        ] {
            let action = ViewAction {
                line_comments: use_,
                ..ViewAction::new("submit_review", "Submit review…")
            };
            assert_eq!(
                serde_json::to_value(&action).unwrap()["line_comments"],
                word
            );
        }
        assert_eq!(
            serde_json::from_value::<ActionField>(serde_json::json!({
                "name": "body", "label": "Body", "kind": { "type": "long_text" }
            }))
            .unwrap(),
            ActionField::new("body", "Body", FieldKind::LongText)
        );
        assert_eq!(
            serde_json::from_value::<FieldKind>(serde_json::json!({ "type": "text" })).unwrap(),
            FieldKind::Text {
                suggestions: vec![]
            }
        );
        // A write whose target is not the view's entity names it (#707): a
        // branch's *New branch…* is created in the branch's repository.
        assert_eq!(
            serde_json::to_value(ViewAction {
                entity: Some("gitea:o/r".into()),
                ..ViewAction::new("create_branch", "New branch…")
            })
            .unwrap()["entity"],
            "gitea:o/r"
        );
        let view: SourceView =
            serde_json::from_value(serde_json::json!({ "sections": [] })).unwrap();
        assert!(view.actions.is_empty());
        assert_eq!(
            serde_json::to_value(SourceView {
                zone: None,
                sections: vec![],
                actions: vec![action],
            })
            .unwrap(),
            serde_json::json!({ "sections": [], "actions": [merge] })
        );
    }

    /// Spec #2784, #2799: off by default, absent on the wire when off, so a
    /// view of a component before 1.11.0 reads as it did.
    #[test]
    fn a_bulk_able_action_says_so_and_one_that_is_not_says_nothing() {
        let plain = ViewAction::new("source_action", "Pause");
        assert!(!plain.bulk);
        let wire = serde_json::to_value(&plain).unwrap();
        assert!(wire.get("bulk").is_none(), "{wire}");
        assert_eq!(serde_json::from_value::<ViewAction>(wire).unwrap(), plain);
        let bulk = ViewAction {
            bulk: true,
            ..ViewAction::new("source_action", "Pause")
        };
        let wire = serde_json::to_value(&bulk).unwrap();
        assert_eq!(wire["bulk"], serde_json::json!(true));
        assert_eq!(serde_json::from_value::<ViewAction>(wire).unwrap(), bulk);
    }

    /// A refused-writes answer as an external adapter writes it (#2652,
    /// the author guide's `refusals` example): the standing spelled in
    /// lower case, and one left out is none.
    #[test]
    fn an_answer_s_standing_crosses_as_its_lower_case_word_or_not_at_all() {
        let said: WithStanding<Vec<crate::grants::RefusedWrite>> = serde_json::from_str(
            r#"{"answer": [{"entity": "wiki:page-rules", "op": "update_page", "reason": "Only the harbour master may edit Berthing rules."}], "standing": "moving"}"#,
        )
        .unwrap();
        assert_eq!(said.standing, Some(Standing::Moving));
        assert_eq!(
            said.answer[0].reason,
            "Only the harbour master may edit Berthing rules."
        );
        let unsaid: WithStanding<Vec<crate::grants::RefusedWrite>> =
            serde_json::from_str(r#"{"answer": []}"#).unwrap();
        assert_eq!(unsaid.standing, None);
        assert_eq!(
            serde_json::to_value(WithStanding::at(0, Standing::Fixed)).unwrap(),
            serde_json::json!({ "answer": 0, "standing": "fixed" })
        );
        assert_eq!(
            serde_json::to_value(WithStanding::unsaid(0)).unwrap(),
            serde_json::json!({ "answer": 0 })
        );
        assert_eq!(
            serde_json::to_value(Standing::Live).unwrap(),
            serde_json::json!("live")
        );
    }

    /// Spec #2719, #2731: blocks that arrange others, as an adapter writes
    /// them: a side panel beside a main block, a stack under it, columns of
    /// typed tracks, and a note with a tone and an action. A track or a tone
    /// left out reads as none.
    #[test]
    fn an_arrangement_reads_from_the_wire_as_an_adapter_writes_it() {
        let wire = serde_json::json!({
            "type": "side_panel",
            "width": { "type": "pixels", "px": 240 },
            "panel": { "type": "facts", "facts": [] },
            "main": { "type": "stack", "blocks": [
                { "type": "note", "text": "The gate is open." },
                { "type": "columns", "columns": [
                    { "width": { "type": "fraction", "fr": 2 }, "block": { "type": "text", "text": "Reefer", "markdown": false } },
                    { "block": { "type": "note", "text": "Rail is slow.", "tone": "warn",
                                 "actions": [{ "write_op": "source_action", "label": "Close the gate…" }] } },
                ] },
            ] },
        });
        let block: Block = serde_json::from_value(wire).unwrap();
        let Block::SidePanel { width, panel, main } = &block else {
            panic!("not a side panel: {block:?}");
        };
        assert_eq!(*width, Some(Size::Pixels { px: 240 }));
        assert!(matches!(**panel, Block::Facts { .. }));
        let Block::Stack { blocks } = &**main else {
            panic!("the main block is not a stack");
        };
        assert!(
            matches!(&blocks[0], Block::Note { tone: None, actions, .. } if actions.is_empty()),
            "a note with no tone and no action: {:?}",
            blocks[0]
        );
        let Block::Columns { columns } = &blocks[1] else {
            panic!("no columns");
        };
        assert_eq!(columns[0].width, Some(Size::Fraction { fr: 2 }));
        assert_eq!(columns[1].width, None, "a track left out is none");
        assert!(matches!(
            &*columns[1].block,
            Block::Note { tone: Some(Tone::Warn), actions, .. } if actions[0].label == "Close the gate…"
        ));
        // Depth first, in reading order: the panel, then the main column's.
        let kinds: Vec<&str> = block
            .every_block()
            .iter()
            .map(|b| match b {
                Block::SidePanel { .. } => "side_panel",
                Block::Facts { .. } => "facts",
                Block::Stack { .. } => "stack",
                Block::Note { .. } => "note",
                Block::Columns { .. } => "columns",
                Block::Text { .. } => "text",
                _ => "other",
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "side_panel",
                "facts",
                "stack",
                "note",
                "columns",
                "text",
                "note"
            ]
        );
    }

    /// #2731: a write the credential cannot make is disabled wherever the
    /// view offers it, inside an arrangement as at the top, and on a note.
    #[test]
    fn a_refused_write_is_disabled_inside_an_arrangement_and_on_a_note() {
        let refusable = |label: &str| ViewAction::new("submit_review", label);
        let mut view = SourceView::new(vec![ViewSection {
            id: "page".into(),
            title: "Yard".into(),
            count: None,
            deferred: false,
            blocks: vec![Block::SidePanel {
                width: None,
                panel: Box::new(Block::Note {
                    text: "Reviews wait.".into(),
                    tone: Some(Tone::Info),
                    actions: vec![refusable("Review…")],
                }),
                main: Box::new(Block::Columns {
                    columns: vec![Column {
                        width: Some(Size::Wrap { px: 200 }),
                        block: Box::new(Block::Stack {
                            blocks: vec![Block::Actions {
                                actions: vec![
                                    refusable("Approve…"),
                                    ViewAction::new("merge", "Merge…"),
                                ],
                            }],
                        }),
                    }],
                }),
            }],
        }]);
        view.refuse_writes(|op| (op == "submit_review").then(|| "No write scope".to_owned()));
        let offered: Vec<(String, Option<String>)> = view
            .every_block()
            .into_iter()
            .flat_map(|b| match b {
                Block::Note { actions, .. } | Block::Actions { actions } => actions.clone(),
                _ => Vec::new(),
            })
            .map(|a| (a.label, a.disabled))
            .collect();
        assert_eq!(
            offered,
            [
                ("Review…".to_owned(), Some("No write scope".to_owned())),
                ("Approve…".to_owned(), Some("No write scope".to_owned())),
                ("Merge…".to_owned(), None),
            ]
        );
    }

    /// #2792: a step's view state names only keys its page names, a step
    /// that names none passes, and the check finds a steps block inside an
    /// arrangement. On the wire a step's `state` is left out when `None`.
    #[test]
    fn a_step_names_only_keys_its_page_names() {
        let step = |name: &str, state: Option<&[(&str, &str)]>| Step {
            name: name.into(),
            tone: Tone::Ok,
            tip: format!("{name}, step"),
            state: state.map(|pairs| {
                pairs
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), vec![(*v).to_owned()]))
                    .collect()
            }),
            passes: vec![],
            looped: None,
        };
        let view = |steps: Vec<Step>| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Yard".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Stack {
                    blocks: vec![Block::Steps {
                        steps,
                        window: None,
                    }],
                }],
            }])
        };
        let keys = ["tab".to_owned(), "entry".to_owned()];
        let fine = view(vec![
            step("Load", Some(&[("tab", "trace"), ("entry", "0")])),
            step("Weigh", None),
        ]);
        assert_eq!(fine.check_steps(&keys), Ok(()));
        // #2976: a loop says what it loops over, or says nothing.
        let said = |line: &str| {
            view(vec![Step {
                looped: Some(line.into()),
                ..step("Weigh", None)
            }])
            .check_steps(&keys)
        };
        assert_eq!(said("once for each box"), Ok(()));
        let error = said(" ").unwrap_err();
        assert!(
            error.contains(r#"step "Weigh" has a blank `loop`"#),
            "{error}"
        );
        let stray = view(vec![
            step("Load", Some(&[("tab", "trace")])),
            step("Weigh", Some(&[("tab", "trace"), ("at", "3")])),
        ]);
        let error = stray.check_steps(&keys).unwrap_err();
        assert!(
            error.contains("\"Weigh\"") && error.contains("\"at\""),
            "names the step and the key: {error}"
        );
        // #2865: a loop's passes are told by their labels, and each names
        // only the page's keys too. A tip is left out or says something.
        let looped = |label: &str, tip: &str, key: &str| {
            let passes = serde_json::json!([
                { "label": "B01", "tone": "ok" },
                { "label": label, "tone": "err", "tip": tip, "state": { key: ["3"] } },
            ]);
            view(vec![Step {
                passes: serde_json::from_value(passes).unwrap(),
                ..step("Weigh", None)
            }])
            .check_steps(&keys)
        };
        assert_eq!(looped("B02", "stopped", "entry"), Ok(()));
        assert_eq!(
            looped(" ", "stopped", "entry"),
            Err("pass 1 of step \"Weigh\" has a blank label: it is told by it".to_owned())
        );
        let error = looped("B02", " ", "entry").unwrap_err();
        assert!(
            error.starts_with("pass \"B02\" of step \"Weigh\" has a blank tip"),
            "{error}"
        );
        let error = looped("B02", "stopped", "at").unwrap_err();
        assert!(
            error.starts_with(
                "pass \"B02\" of step \"Weigh\" sets key \"at\", which its page does not name"
            ),
            "{error}"
        );
        let wire = serde_json::to_value(step("Weigh", None)).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({ "name": "Weigh", "tone": "ok", "tip": "Weigh, step" })
        );
    }

    /// #2962, battery clause 36: a tick may be left unnamed and hand its
    /// pass's `number` in place of a label, as a pass of a values by step
    /// block may; never both, never neither, never a blank number.
    #[test]
    fn a_tick_may_be_left_unnamed_and_hands_its_number() {
        let view = |passes: serde_json::Value| {
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Transfer".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Steps {
                    steps: vec![Step {
                        name: "Weigh".into(),
                        tone: Tone::Ok,
                        tip: "Weigh, step".into(),
                        state: None,
                        passes: serde_json::from_value(passes).expect("passes"),
                        looped: None,
                    }],
                    window: None,
                }],
            }])
        };
        let unnamed = serde_json::json!([
            { "number": "87", "tone": "ok" },
            { "label": "B03", "tone": "err", "tip": "stopped" },
        ]);
        assert_eq!(view(unnamed.clone()).check_steps(&[]), Ok(()));
        let passes: Vec<StepPass> = serde_json::from_value(unnamed.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&passes).unwrap(),
            unnamed,
            "an unnamed tick crosses with no label"
        );
        for (passes, says) in [
            (
                serde_json::json!([{ "tone": "ok" }]),
                "pass 0 of step \"Weigh\" has neither a label nor a number",
            ),
            (
                serde_json::json!([{ "number": "", "tone": "ok" }]),
                "pass 0 of step \"Weigh\" has a blank number",
            ),
            (
                serde_json::json!([{ "label": "B03", "number": "3", "tone": "ok" }]),
                "pass \"B03\" of step \"Weigh\" has a label and a number",
            ),
            (
                serde_json::json!([{ "number": "87", "tone": "ok", "tip": " " }]),
                "pass \"pass 87\" of step \"Weigh\" has a blank tip",
            ),
        ] {
            let error = view(passes).check_steps(&[]).unwrap_err();
            assert!(error.starts_with(says), "{error}");
        }
    }

    /// A problem block's links (spec #2838, #2847) are additive: one without
    /// reads and writes as before, with no `links` on the wire, and one with
    /// them crosses its label, path and view state.
    #[test]
    fn a_problem_block_without_links_reads_and_writes_as_before() {
        let wire = serde_json::json!({
            "type": "problem", "heading": "Lift", "detail": null, "context": null, "actions": [],
        });
        let bare: Block = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(&bare).unwrap(), wire);
        let linked: Block = serde_json::from_value(serde_json::json!({
            "type": "problem", "heading": "Lift",
            "links": [{ "label": "Answer", "path": "transfer/rail-1", "state": { "tab": ["messages"] } }],
        }))
        .unwrap();
        let Block::Problem { links, .. } = &linked else {
            panic!("a problem block: {linked:?}");
        };
        assert_eq!(
            links,
            &[PageLink {
                label: "Answer".into(),
                path: "transfer/rail-1".into(),
                state: [("tab".to_owned(), vec!["messages".to_owned()])].into(),
            }]
        );
    }

    /// A file list drawn whole names no `opens` on the wire (#2847).
    #[test]
    fn a_file_list_with_its_viewer_names_no_opens() {
        let wire = serde_json::json!({ "type": "file_list", "files": [], "pick": "message" });
        let block: Block = serde_json::from_value(wire.clone()).unwrap();
        assert!(matches!(&block, Block::FileList { opens: None, .. }));
        assert_eq!(serde_json::to_value(&block).unwrap(), wire);
    }

    /// #2793: a problem block reads with its detail, context and actions
    /// left out, a refused write is disabled on it as on a toolbar, and a
    /// blank heading is refused.
    #[test]
    fn a_problem_block_names_what_stopped_and_its_writes_are_refusable() {
        let bare: Block = serde_json::from_value(serde_json::json!({
            "type": "problem", "heading": "Lift",
        }))
        .unwrap();
        assert_eq!(
            bare,
            Block::Problem {
                heading: "Lift".into(),
                detail: None,
                context: None,
                actions: Vec::new(),
                links: Vec::new(),
            }
        );
        let problem = |heading: &str| Block::Problem {
            heading: heading.into(),
            detail: Some("The crane did not answer.".into()),
            context: None,
            actions: vec![ViewAction::new(crate::SOURCE_ACTION, "Retry…")],
            links: Vec::new(),
        };
        let mut view = SourceView::new(vec![ViewSection {
            id: "page".into(),
            title: "Yard".into(),
            count: None,
            deferred: false,
            blocks: vec![Block::Stack {
                blocks: vec![problem("Lift")],
            }],
        }]);
        assert_eq!(view.check_problems(), Ok(()));
        view.refuse_writes(|op| (op == crate::SOURCE_ACTION).then(|| "No write scope".to_owned()));
        let refused: Vec<Option<String>> = view
            .every_block()
            .into_iter()
            .flat_map(|b| match b {
                Block::Problem { actions, .. } => actions.clone(),
                _ => Vec::new(),
            })
            .map(|a| a.disabled)
            .collect();
        assert_eq!(refused, [Some("No write scope".to_owned())]);
        let blank = SourceView::new(vec![ViewSection {
            id: "page".into(),
            title: "Yard".into(),
            count: None,
            deferred: false,
            blocks: vec![problem(" ")],
        }]);
        let error = blank.check_problems().unwrap_err();
        assert!(error.contains("heading is blank"), "{error}");
        // Only a table row's action is bulk-able (#2799): a problem's is not.
        let mut bulk = blank;
        bulk.each_block_mut(|block| {
            if let Block::Problem { actions, .. } = block {
                actions[0].bulk = true;
            }
        });
        let error = bulk.check_bulk().unwrap_err();
        assert!(error.starts_with("a problem block's action"), "{error}");
    }

    /// One view of `blocks` in a stack, to hold against the checks.
    fn stacked(blocks: Vec<serde_json::Value>) -> SourceView {
        SourceView::new(vec![ViewSection {
            id: "page".into(),
            title: "Transfer".into(),
            count: None,
            deferred: false,
            blocks: vec![Block::Stack {
                blocks: blocks
                    .into_iter()
                    .map(|block| serde_json::from_value(block).unwrap())
                    .collect(),
            }],
        }])
    }

    /// #2972, battery clause 52: a panel headed and worded, its link on the
    /// page's keys, holding no panel or page head at any depth; a lead worded
    /// and short; a links block of one to eight worded links on the page's
    /// keys; a head's keys named and apart. Each case is one thing put wrong.
    #[test]
    fn a_panel_a_lead_links_and_a_head_s_keys_keep_their_shape() {
        use serde_json::json;
        let keys = ["tab".to_owned(), "entry".to_owned()];
        let check = |block: serde_json::Value| stacked(vec![block]).check_page_parts(&keys);
        let link = json!({ "label": "every write", "path": "transfer/rail-1", "state": { "tab": ["changes"] } });
        let note = json!({ "type": "note", "text": "Nothing yet." });
        let panel = json!({ "type": "panel", "heading": "The run, step by step",
            "sub": "a row opens the step in the trace", "link": link,
            "foot": "The first 8 of 21.", "block": note });
        assert_eq!(check(panel.clone()), Ok(()));
        assert_eq!(
            check(json!({ "type": "panel", "heading": "Facts", "block": note })),
            Ok(()),
            "a panel with a heading alone"
        );
        let fault = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut block = panel.clone();
            change(&mut block);
            check(block).unwrap_err()
        };
        let error = fault(&|b| b["heading"] = json!(" "));
        assert_eq!(error, "a panel has a blank heading");
        let error = fault(&|b| b["heading"] = json!("x".repeat(PANEL_HEADING_MOST + 1)));
        assert!(error.contains("headed in 81 characters"), "{error}");
        assert_eq!(
            check({
                let mut b = panel.clone();
                b["heading"] = json!("x".repeat(PANEL_HEADING_MOST));
                b
            }),
            Ok(())
        );
        let error = fault(&|b| b["sub"] = json!(""));
        assert!(error.contains("blank `sub`"), "{error}");
        let error = fault(&|b| b["foot"] = json!(" "));
        assert!(error.contains("blank `foot`"), "{error}");
        let error = fault(&|b| b["link"]["label"] = json!(""));
        assert!(error.starts_with("a link of panel"), "{error}");
        let error = fault(&|b| b["link"]["state"] = json!({ "view": ["x"] }));
        assert!(
            error.starts_with(
                r#"link "every write" of panel "The run, step by step" sets key "view""#
            ),
            "{error}"
        );
        let inner = panel.clone();
        let error = fault(
            &|b| b["block"] = json!({ "type": "stack", "blocks": [note, { "type": "columns", "columns": [{ "block": inner }] }] }),
        );
        assert!(
            error.ends_with("holds a panel: a panel holds no panel and no page head"),
            "{error}"
        );
        let head = json!({ "type": "page_head", "crumbs": [], "title": "T", "chip": null, "tone": null, "sub": null });
        let error = fault(&|b| b["block"] = head.clone());
        assert!(error.contains("holds a page head"), "{error}");

        // A lead.
        assert_eq!(check(json!({ "type": "lead", "text": "6 steps." })), Ok(()));
        assert_eq!(
            check(json!({ "type": "lead", "text": "x".repeat(LEAD_MOST) })),
            Ok(())
        );
        let error =
            check(json!({ "type": "lead", "text": "x".repeat(LEAD_MOST + 1) })).unwrap_err();
        assert!(error.starts_with("a lead is 301 characters"), "{error}");
        assert_eq!(
            check(json!({ "type": "lead", "text": "  " })).unwrap_err(),
            "a lead has no words"
        );

        // The ways in.
        let way = |label: &str| json!({ "label": label, "path": "transfer/rail-1", "state": { "tab": ["trace"] } });
        assert_eq!(
            check(json!({ "type": "links", "links": [way("Step through it")] })),
            Ok(())
        );
        let eight: Vec<_> = (0..LINKS_MOST).map(|n| way(&format!("way {n}"))).collect();
        assert_eq!(check(json!({ "type": "links", "links": eight })), Ok(()));
        let nine: Vec<_> = (0..=LINKS_MOST).map(|n| way(&format!("way {n}"))).collect();
        let error = check(json!({ "type": "links", "links": nine })).unwrap_err();
        assert!(error.starts_with("a links block has 9 links"), "{error}");
        let error = check(json!({ "type": "links", "links": [] })).unwrap_err();
        assert!(error.starts_with("a links block has no link"), "{error}");
        let error = check(json!({ "type": "links", "links": [way(" ")] })).unwrap_err();
        assert!(error.starts_with("a link of a links block"), "{error}");
        let error = check(json!({ "type": "links", "links": [{ "label": "x", "path": "p", "state": { "view": ["x"] } }] }))
            .unwrap_err();
        assert!(error.contains(r#"sets key "view""#), "{error}");

        // A head's keys.
        let keyed = |pairs: serde_json::Value| {
            let mut head = head.clone();
            head["keys"] = pairs;
            check(head)
        };
        assert_eq!(
            keyed(
                json!([{ "name": "orderNo", "value": "4711" }, { "name": "customer", "value": "" }])
            ),
            Ok(())
        );
        let error = keyed(
            json!([{ "name": "orderNo", "value": "1" }, { "name": "orderNo", "value": "2" }]),
        )
        .unwrap_err();
        assert!(
            error.contains(r#"pair 1 of the keys of page head "T" is named "orderNo""#),
            "{error}"
        );
        let error = keyed(json!([{ "name": " ", "value": "1" }])).unwrap_err();
        assert!(
            error.contains("pair 0 of the keys of page head \"T\" has a blank name"),
            "{error}"
        );
        let many: Vec<_> = (0..=crate::table::PAIRS_MOST)
            .map(|n| json!({ "name": format!("k{n}"), "value": "" }))
            .collect();
        let error = keyed(json!(many)).unwrap_err();
        assert!(error.contains("are 17, past the 16"), "{error}");
        // Left out on the wire when empty; a head without keys is as it was.
        let wire =
            serde_json::to_value(serde_json::from_value::<Block>(head.clone()).unwrap()).unwrap();
        assert!(wire.get("keys").is_none(), "{wire}");
    }

    /// #2972, battery clause 37: a row's view state stands beside a path and
    /// sets only the page's keys; left out on the wire when empty.
    #[test]
    fn a_row_s_view_state_stands_beside_its_path_on_the_page_s_keys() {
        use serde_json::json;
        let keys = ["tab".to_owned(), "entry".to_owned()];
        let table = |row: serde_json::Value| {
            stacked(vec![json!({ "type": "table", "columns": [], "empty": "None.", "no_match": null, "rows": [row] })])
                .check_problem_links(&keys)
        };
        let row = json!({ "key": "step-4", "cells": [], "path": "transfer/rail-1",
            "state": { "tab": ["trace"], "entry": ["9"] }, "tone": "err" });
        assert_eq!(table(row.clone()), Ok(()));
        let mut pathless = row.clone();
        pathless.as_object_mut().unwrap().remove("path");
        let error = table(pathless).unwrap_err();
        assert!(
            error.starts_with(r#"row "step-4" has a view state and no `path`"#),
            "{error}"
        );
        let mut off = row.clone();
        off["state"] = json!({ "view": ["x"] });
        let error = table(off).unwrap_err();
        assert!(
            error.starts_with(r#"row "step-4" sets key "view""#),
            "{error}"
        );
        let plain: TableRow =
            serde_json::from_value(json!({ "key": "a", "cells": [], "path": "p" })).unwrap();
        let wire = serde_json::to_value(&plain).unwrap();
        assert!(
            wire.get("state").is_none() && wire.get("tone").is_none(),
            "{wire}"
        );
    }

    /// #2972, battery clause 48: a length, running from an instant in RFC
    /// 3339; a chips cell of one to eight chips, each as a chip; an instant
    /// column said from a start in RFC 3339, with no grain.
    #[test]
    fn a_length_chips_and_a_column_said_from_a_start_keep_their_shape() {
        use serde_json::json;
        let keys = ["tab".to_owned()];
        let table = |columns: serde_json::Value, cell: serde_json::Value| {
            stacked(vec![
                json!({ "type": "table", "columns": columns, "empty": "None.", "no_match": null,
                "rows": [{ "key": "step-1", "cells": [cell] }] }),
            ])
            .check_table_cells(&keys)
        };
        let cell = |cell: serde_json::Value| table(json!([]), cell);
        assert_eq!(cell(json!({ "type": "length", "ms": 18 })), Ok(()));
        assert_eq!(
            cell(json!({ "type": "length", "ms": 18, "since": "2026-12-01T11:59:40.120Z" })),
            Ok(())
        );
        let error = cell(json!({ "type": "length", "ms": 18, "since": "yesterday" })).unwrap_err();
        assert!(
            error.starts_with(
                r#"the length of row "step-1" (cell 0) runs from at "yesterday", not RFC 3339"#
            ),
            "{error}"
        );
        let chip = |name: &str| json!({ "context": "Rail lane", "name": name, "path": "", "state": { "tab": ["trace"] } });
        assert_eq!(
            cell(json!({ "type": "chips", "chips": [chip("Count"), chip("Weigh")] })),
            Ok(())
        );
        let error = cell(json!({ "type": "chips", "chips": [] })).unwrap_err();
        assert!(
            error.starts_with("the chips of row \"step-1\" (cell 0) are none"),
            "{error}"
        );
        let nine: Vec<_> = (0..=crate::table::CHIPS_MOST)
            .map(|n| chip(&format!("c{n}")))
            .collect();
        let error = cell(json!({ "type": "chips", "chips": nine })).unwrap_err();
        assert!(error.contains("are 9, past the 8"), "{error}");
        let error =
            cell(json!({ "type": "chips", "chips": [chip("Count"), chip(" ")] })).unwrap_err();
        assert!(
            error.starts_with("a chip of row \"step-1\" (cell 0) has no name"),
            "{error}"
        );
        let mut wrong = chip("Weigh");
        wrong["state"] = json!({ "view": ["x"] });
        let error = cell(json!({ "type": "chips", "chips": [wrong] })).unwrap_err();
        assert!(error.contains(r#"sets key "view""#), "{error}");

        let column = |kind: &str, extra: serde_json::Value| {
            let mut column = json!({ "label": "Began", "kind": kind, "width": null });
            column
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            table(json!([column]), json!(null))
        };
        assert_eq!(
            column("instant", json!({ "since": "2026-11-18T14:19:58.330Z" })),
            Ok(())
        );
        let error = column("duration", json!({ "since": "2026-11-18T14:19:58.330Z" })).unwrap_err();
        assert!(
            error.contains("has a `since` and is no `instant` column"),
            "{error}"
        );
        let error = column(
            "instant",
            json!({ "since": "2026-11-18T14:19:58.330Z", "grain": "second" }),
        )
        .unwrap_err();
        assert!(
            error.contains("has both a `since` and a `grain`"),
            "{error}"
        );
        let error = column("instant", json!({ "since": "14:19" })).unwrap_err();
        assert!(
            error.contains(r#"column "Began" is said from a start at "14:19", not RFC 3339"#),
            "{error}"
        );
        // Left out on the wire when unset.
        let plain: TableColumn =
            serde_json::from_value(json!({ "label": "At", "kind": "instant", "width": null }))
                .unwrap();
        assert!(serde_json::to_value(&plain).unwrap().get("since").is_none());
        let still: ViewValue =
            serde_json::from_value(json!({ "type": "length", "ms": 3 })).unwrap();
        assert_eq!(
            serde_json::to_value(&still).unwrap(),
            json!({ "type": "length", "ms": 3 })
        );
    }

    /// #2973: a held file's `tag` is optional, not blank, at most
    /// [`FILE_TAG_MOST`] characters (counted in characters, not bytes), and
    /// checked in both `values_by_step` (clause 44) and `timeline` (clause 38).
    /// A `values_by_step` block's `open` key names a state key apart from
    /// `pick` (clause 44).
    #[test]
    fn a_held_file_tag_and_open_key_keep_their_bounds() {
        let keys: Vec<String> = ["tab", "step", "value", "message"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let file = |tag: Option<&str>| {
            let mut value = serde_json::json!({
                "type": "file",
                "file": { "key": "m-412", "path": "Order/orderMessage", "unchanging": true },
                "opens": { "label": "orderMessage", "path": "transfer/1", "state": { "tab": ["messages"], "message": ["m-412"] } },
            });
            if let Some(tag) = tag {
                value["tag"] = serde_json::json!(tag);
            }
            value
        };
        let vbs_of = |open: Option<&str>, tag: Option<&str>| {
            let mut block = serde_json::json!({
                "type": "values_by_step",
                "pick": "step",
                "columns": [{ "label": "Send", "tone": "ok", "first": 0, "last": 0 }],
                "writes": [{
                    "name": "orderMessage", "entry": 0, "at": "2026-12-01T11:59:40.250Z",
                    "after": file(tag),
                }],
                "focus": 0,
            });
            if let Some(open) = open {
                block["open"] = serde_json::json!(open);
            }
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Values".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block).expect("vbs")],
            }])
        };
        // No tag, 3-char tag, and 8-char multibyte UTF-8 tag all pass.
        assert_eq!(
            vbs_of(Some("value"), None).check_values_by_step(&keys),
            Ok(())
        );
        assert_eq!(
            vbs_of(Some("value"), Some("412")).check_values_by_step(&keys),
            Ok(())
        );
        assert_eq!(
            vbs_of(Some("value"), Some("äöü12345")).check_values_by_step(&keys),
            Ok(())
        );
        // Omitted on wire when absent.
        let bare = serde_json::to_value(vbs_of(None, None)).unwrap();
        assert_eq!(bare["sections"][0]["blocks"][0].get("open"), None);
        assert_eq!(
            bare["sections"][0]["blocks"][0]["writes"][0]["after"].get("tag"),
            None
        );
        // Blank or > 8 characters fails in clause 44.
        let err = vbs_of(Some("value"), Some("   "))
            .check_values_by_step(&keys)
            .unwrap_err();
        assert!(err.contains("blank `tag`"), "{err}");
        let err = vbs_of(Some("value"), Some("123456789"))
            .check_values_by_step(&keys)
            .unwrap_err();
        assert!(err.contains("9 characters, past the 8"), "{err}");
        // `open` outside state_keys or equal to `pick` fails in clause 44.
        let err = vbs_of(Some("unknown"), Some("412"))
            .check_values_by_step(&keys)
            .unwrap_err();
        assert!(err.contains("opens a value by key \"unknown\""), "{err}");
        let err = vbs_of(Some("step"), Some("412"))
            .check_values_by_step(&keys)
            .unwrap_err();
        assert!(err.contains("both `pick` and `open`"), "{err}");
        // Timeline changes (clause 38) enforce the same `tag` rule.
        let tl_of = |tag: &str| {
            let block = serde_json::json!({
                "type": "timeline",
                "entries": [{
                    "at": "2026-12-01T11:59:40.250Z", "tone": "ok", "label": "Send", "text": "Sent",
                    "changes": [{ "name": "orderMessage", "after": file(Some(tag)) }],
                }],
            });
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Trace".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block).expect("timeline")],
            }])
        };
        assert_eq!(tl_of("412").check_timelines(&keys), Ok(()));
        let err = tl_of("123456789").check_timelines(&keys).unwrap_err();
        assert!(err.contains("9 characters, past the 8"), "{err}");
    }

    /// #3019 (1.18.0, clause 53): a form's proposed values keep their shape,
    /// its proposal names where they come from and any secrets that differed,
    /// and its dismiss state sets only keys the page names.
    #[test]
    fn a_form_proposal_and_proposed_values_keep_their_shape() {
        let keys = ["scope".to_owned(), "tab".to_owned(), "version".to_owned()];
        let form_view = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut form = serde_json::json!({
                "type": "form",
                "title": "Lane settings",
                "proposal": {
                    "from": "The values of version 1.",
                    "dismiss": { "scope": ["reefer"], "tab": ["settings"] },
                    "unchanged_secrets": ["gate"],
                },
                "fields": [
                    { "id": "key", "label": "Key", "read_only": true, "kind": { "type": "text", "value": "lane-reefer" } },
                    { "id": "name", "label": "Name", "kind": { "type": "text", "value": "Reefer", "proposed": "Reefer old" } },
                    { "id": "note", "label": "Note", "kind": { "type": "long_text", "value": "", "proposed": "Early note" } },
                    { "id": "speed", "label": "Speed limit", "kind": { "type": "number", "value": "30", "proposed": "25" } },
                    {
                        "id": "mode", "label": "Mode",
                        "kind": {
                            "type": "choice", "value": "rush", "proposed": "steady",
                            "options": [{ "value": "steady", "label": "Steady" }, { "value": "rush", "label": "Rush" }],
                        },
                    },
                    { "id": "night", "label": "Night shifts", "kind": { "type": "on_off", "value": true, "proposed": false } },
                    { "id": "gate", "label": "Gate code", "kind": { "type": "secret", "set": true } },
                ],
                "save": { "id": "save_lane" },
            });
            change(&mut form);
            let block: Block = serde_json::from_value(form).expect("form");
            SourceView::new(vec![ViewSection {
                id: "page".into(),
                title: "Settings".into(),
                count: None,
                deferred: false,
                blocks: vec![block],
            }])
        };

        let valid = form_view(&|_| {});
        assert_eq!(valid.check_form_proposals(&keys), Ok(()));
        // Round-trip keeps proposal and every proposed value; absent fields are omitted on the wire.
        let wire = serde_json::to_value(&valid).unwrap();
        let back: SourceView = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(back, valid);
        assert_eq!(
            wire["sections"][0]["blocks"][0]["fields"][0]["kind"].get("proposed"),
            None
        );
        assert_eq!(
            wire["sections"][0]["blocks"][0]["fields"][3]["kind"]["proposed"],
            "25"
        );
        assert_eq!(
            wire["sections"][0]["blocks"][0]["fields"][5]["kind"]["proposed"],
            false
        );

        // An empty number proposal is valid (no number).
        assert_eq!(
            form_view(&|f| f["fields"][3]["kind"]["proposed"] = "".into())
                .check_form_proposals(&keys),
            Ok(())
        );
        // A proposal with no proposed values (e.g. only a secret differed) is valid.
        assert_eq!(
            form_view(&|f| {
                for field in f["fields"].as_array_mut().unwrap() {
                    field["kind"].as_object_mut().unwrap().remove("proposed");
                }
            })
            .check_form_proposals(&keys),
            Ok(())
        );
        // Omitted proposal and empty unchanged_secrets leave those keys off the wire.
        let bare = form_view(&|f| {
            f["proposal"] = serde_json::json!({ "from": "The values of version 1." });
        });
        let bare_wire = serde_json::to_value(&bare).unwrap();
        assert_eq!(
            bare_wire["sections"][0]["blocks"][0]["proposal"].get("dismiss"),
            None
        );
        assert_eq!(
            bare_wire["sections"][0]["blocks"][0]["proposal"].get("unchanged_secrets"),
            None
        );

        // Every fault clause 53 catches:
        let err = form_view(&|f| {
            f.as_object_mut().unwrap().remove("proposal");
        })
        .check_form_proposals(&keys)
        .unwrap_err();
        assert!(err.contains("has no `proposal`"), "{err}");

        let err = form_view(&|f| {
            f["fields"][0]["kind"]["proposed"] = "other".into();
        })
        .check_form_proposals(&keys)
        .unwrap_err();
        assert!(err.contains("read-only field \"key\""), "{err}");

        let err = form_view(&|f| {
            f["fields"][3]["kind"]["proposed"] = "fast".into();
        })
        .check_form_proposals(&keys)
        .unwrap_err();
        assert!(
            err.contains("proposes \"fast\", which is no number"),
            "{err}"
        );

        let err = form_view(&|f| {
            f["fields"][4]["kind"]["proposed"] = "turbo".into();
        })
        .check_form_proposals(&keys)
        .unwrap_err();
        assert!(
            err.contains("proposes \"turbo\", which is none of its options"),
            "{err}"
        );

        let err = form_view(&|f| {
            f["proposal"]["from"] = "   ".into();
        })
        .check_form_proposals(&keys)
        .unwrap_err();
        assert!(err.contains("blank `from`"), "{err}");

        let err = form_view(&|f| {
            f["proposal"]["dismiss"] = serde_json::json!({ "unknown": ["1"] });
        })
        .check_form_proposals(&keys)
        .unwrap_err();
        assert!(err.contains("sets key \"unknown\""), "{err}");

        let err = form_view(&|f| {
            f["proposal"]["unchanged_secrets"] = serde_json::json!(["speed"]);
        })
        .check_form_proposals(&keys)
        .unwrap_err();
        assert!(err.contains("not a `secret` field"), "{err}");

        let err = form_view(&|f| {
            f["proposal"]["unchanged_secrets"] = serde_json::json!(["missing"]);
        })
        .check_form_proposals(&keys)
        .unwrap_err();
        assert!(err.contains("no field of the form"), "{err}");

        let err = form_view(&|f| {
            f["proposal"]["unchanged_secrets"] = serde_json::json!(["gate", "gate"]);
        })
        .check_form_proposals(&keys)
        .unwrap_err();
        assert!(err.contains("twice in `unchanged_secrets`"), "{err}");

        let err = form_view(&|f| {
            f["proposal"]["unchanged_secrets"] = serde_json::json!([" "]);
        })
        .check_form_proposals(&keys)
        .unwrap_err();
        assert!(err.contains("blank field id"), "{err}");
    }
}
