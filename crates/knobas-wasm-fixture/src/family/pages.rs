//! Pages, a family of `knobas:adapter@1.9.0` (spec #2719): the page *Survey desk* that the fixture's custom role brings.
//!
//! What the fixture does for this family. Its `Adapter` method in `lib.rs`
//! calls into here in one line, under a `cfg` for the current world; the
//! page itself is declared on the role's claim in every build
//! (`RoleClaim::with_page`), and the host drops it before 1.9.0.
//!
//! The page is about the yard (`lanes.rs`). Its first address, the empty
//! path, is the yard as a whole: a head with the count of transfers in
//! each state, a line on how it moves, and a table of every transfer it
//! holds, newest first, with a column of each kind a table draws. A
//! transfer's row opens its address, `transfer/<key>`: a head with its
//! state and step, and facts. Any other path is one the fixture does not
//! know, and it answers its own view saying so, with a fact for each key of
//! the view state it was handed.
//!
//! **The view state** (#2729): the page names its keys (`PAGE_STATE_KEYS`
//! in `lib.rs`). `tab`: the yard's head has two tabs, *Transfers* (`tab`
//! unset: the line, the filters and the table) and *Lanes* (`tab=lanes`),
//! which draws a line per lane. The filters (#2734): `state`, a pill per
//! state, several at once; `q`, words a transfer's key holds; `range`, how
//! far back (`10m`, `5m`; unset is all the yard holds). From the 1.12.0
//! build on, `in` chooses the field `q` searches (#2824): unset is the
//! transfer's key, `container` its container's number. The rail (#2735):
//! `scope`, the lane whose transfers the table lists, which a lane's row in
//! the rail opens ([`page_rail`]). The fixture keeps nothing of the view
//! state between two reads: every answer is the address's, read from the
//! clock.
//!
//! **Writes** (#2748): a transfer's row carries its item and its actions,
//! each a source action. *Pause* a running one and *Resume* a paused one
//! ask nothing; *Retry…* a failed one asks in a sentence. A waiting one's
//! *Pause* is drawn disabled with the fixture's reason, and a done one has
//! none. A write that lands is kept in the source's kept memory as what it
//! did and its instant (`lanes::land`, #2790), and the transfer walks on by
//! the clock from there: the next read of the page, a refresh of the
//! transfer and the sync all show where it stands, and a retried or resumed
//! one comes to rest `done`.
//!
//! **A transfer's toolbar** (#2795), on its own address, holds the writes
//! its state allows ([`toolbar`]): its row's, then *Skip the step…*,
//! *Abort…*, *Restart…* (#2813) and *Delete…*, each asking in a sentence
//! that says what will not happen afterwards. A landed *Delete…* makes
//! the yard forget the transfer (`lanes.rs`): its address then says the
//! yard holds none.
//!
//! **A transfer's trace** (#2790): its address answers the trace the
//! fixture derives from the clock (`lanes::trace`), from the 1.11.0 build
//! on. Its head has two tabs, *Overview* and *Trace* (`tab=trace`), and a
//! *Steps* block after it, a segment per step the trace reached (#2792), a
//! loop one with a tick per pass from the 1.14.0 build on (#2865); a
//! step opens *Trace* at its entry (`entry`, the entry's index). *Trace*
//! draws the trace as a *Timeline* block (#2794), at most
//! `TIMELINE_ENTRIES` of it and how many there are, from the 1.14.0 build on
//! the newest ones, the way to those before (`from`, [`Shown`], #2861) and
//! from there back to the newest,
//! its `focus` the entry `entry` names (#2810); an entry where the transfer failed or waits
//! carries a chip of its lane, which opens the yard's table scoped to it.
//!
//! **A transfer's variables** (#2862, 1.14.0): a tab *Variables*
//! (`tab=variables`) draws what the trace wrote as a *values by step* block
//! (`variables.rs`), a pass of a loop one column, and of a trace past 500
//! entries those the address shows.
//!
//! **The yard's channels** (#2796, 1.11.0): a third tab, *Channels*
//! (`tab=channels`), lists the channels (`channels.rs`) of the lane the rail
//! scoped, or of the whole yard with a column for the lane. Each row names
//! the channel's item and carries the writes its state allows.
//!
//! **An action that names its items** (#2801): scoped to a lane, the
//! yard's head carries *Retry all N…*, which names every failed transfer of
//! that lane as an entity id, from the 1.11.0 build on. The shell asks
//! once with the count and writes *Retry…* to each of them.
//!
//! **A stopped channel's banner** (#2802, 1.11.0): a transfer that reached
//! a step whose channel was stopped waits there on it (`lanes.rs`). Over the
//! yard's table, in the whole yard or the lane the rail scoped, stands a
//! `note` for each stopped channel that a transfer in scope waits on, with
//! *Start REF* on the channel's item and *Recover all N…*, which names the
//! transfers that wait on it. A waiting transfer's problem block names the
//! channel it waits on and offers *Start REF* while that is stopped, and
//! *Recover all N…* where others of its lane wait at its step. *Recover*
//! (on its toolbar too) runs a waiting transfer's step again and walks on,
//! whether its channel runs yet or not (#2802's ruling 1).
//!
//! **A write to the address** (#2749): the yard's head carries *Close the
//! gate…*, which asks in a sentence, or *Open the gate*, which asks nothing.
//! Neither names an item: the yard's gate is no item the fixture syncs, so
//! each targets the address it is pressed on, and the head's fact *gate*
//! shows what the last one that landed set.

use knobas_adapter_sdk::spi::Tone;
use knobas_adapter_sdk::spi::page::{PageAddress, PageRail, PageRecord, RecordCount, ViewState};
use knobas_adapter_sdk::spi::table::TableRow;
use knobas_adapter_sdk::spi::view::{SourceView, TIMELINE_ENTRIES};
use knobas_adapter_sdk::{SourceDescriptor, SourceError, SyncItem, WriteReceipt, memory};
use serde_json::{Value, json};

use crate::{Fixture, ROLE, decoded, lanes};

/// The yard's channels as its *Channels* tab lists them (#2796), in the
/// 1.11.0 build; nothing before.
#[cfg(since_1_11)]
type Channels = Vec<crate::channels::Shown>;
#[cfg(not(since_1_11))]
type Channels = ();

/// The two requests a read of a page, or of its rail (#3066 bundle), sends
/// first where the config's `"page_fetch"` names a server (#3057):
/// `GET <url>/1`, then `GET <url>/2` once the first answered. Nothing where
/// it names none.
pub(crate) fn fetched_first(fixture: &Fixture) -> Result<(), SourceError> {
    if fixture.page_fetch.is_empty() {
        return Ok(());
    }
    let client = knobas_adapter_sdk::http::Client::new("");
    for n in 1..=2 {
        let url = format!("{}/{n}", fixture.page_fetch);
        client.exchange(client.get(&url).sent_once())?;
    }
    Ok(())
}

/// The view of `address` (#2726): `None` for a page that is not the
/// fixture's, the yard for the empty path, and the fixture's own answer for
/// a path it does not know. A faulted fixture fails the read.
pub(crate) fn page_view(
    fixture: &Fixture,
    address: &PageAddress,
) -> Result<Option<SourceView>, SourceError> {
    if address.page != ROLE {
        return Ok(None);
    }
    fixture.healthy()?;
    let held = fixture.lanes.map(|now| (now, lanes::held(now)));
    let held = held.as_ref().map(|(now, held)| (*now, held.as_slice()));
    #[cfg(since_1_11)]
    let channels: Channels = fixture
        .lanes
        .map(crate::channels::shown)
        .unwrap_or_default();
    #[cfg(not(since_1_11))]
    let channels: Channels = ();
    let view = match (address.path.as_str(), address.path.strip_prefix(TRANSFER)) {
        ("", _) => yard(
            &fixture.id,
            held,
            &address.state,
            &channels,
            None,
            fixture.form_fields,
            fixture.breaks_view.as_deref(),
        ),
        (_, Some(key)) => {
            // One the yard no longer holds opens from its log (#2747), as a row read past the mirror does.
            let found = held.and_then(|(now, held)| {
                held.iter()
                    .find(|t| t.key == key)
                    .cloned()
                    .or_else(|| lanes::logged(key, now))
            });
            // Its trace (#2790), from the 1.11.0 build on.
            #[cfg(since_1_11)]
            let trace = fixture.lanes.and_then(|now| lanes::trace(key, now));
            #[cfg(not(since_1_11))]
            let trace: Option<Vec<lanes::Entry>> = None;
            let tab = address.state.get("tab").and_then(|tab| tab.first());
            let shown = Shown::of(
                address,
                found.as_ref(),
                trace.as_deref().unwrap_or_default(),
            );
            transfer(
                &fixture.id,
                found.as_ref(),
                key,
                trace.as_deref(),
                (
                    tab.map(String::as_str),
                    entry_of(address),
                    &shown,
                    fixture.form_message_lines,
                ),
                held,
                &channels,
            )
        }
        // Two tables that name no `id` (#2773): a view the host refuses.
        (TWO_UNNAMED, None) => {
            let twin = || table(Vec::new(), "Nothing here.");
            page(vec![
                json!({ "type": "side_panel", "panel": twin(), "main": twin() }),
            ])
        }
        (_, None) => unknown(address),
    };
    Ok(Some(decoded(view)))
}

/// The view of `address` handed `payload`, the record knobas keeps of the
/// transfer it shows (#2808, 1.11.0): a transfer the yard's log no longer
/// reaches is drawn from that record, its head saying the yard no longer
/// has it and its trace the one the record draws ([`lanes::as_kept`]). Any
/// other address, and a transfer the log still reaches, as [`page_view`]
/// answers it. A faulted fixture fails the read.
#[cfg(since_1_11)]
pub(crate) fn page_view_with_payload(
    fixture: &Fixture,
    address: &PageAddress,
    payload: &Value,
) -> Result<Option<SourceView>, SourceError> {
    if address.page == ROLE
        && let Some(key) = address.path.strip_prefix(TRANSFER)
        && let Some(now) = fixture.lanes
        && lanes::logged(key, now).is_none()
        && let Some((kept, trace)) = lanes::as_kept(payload)
        && kept.key == key
    {
        fixture.healthy()?;
        let tab = address.state.get("tab").and_then(|tab| tab.first());
        let shown = Shown {
            messages: None,
            ..Shown::of(address, Some(&kept), &trace)
        };
        return Ok(Some(decoded(dropped(
            &kept,
            &trace,
            (tab.map(String::as_str), entry_of(address), &shown),
        ))));
    }
    page_view(fixture, address)
}

/// The view of `address` handed `payload`, the record knobas keeps of the
/// transfer it shows, and `children`, its children the mirror holds (#2937,
/// 1.16.0): a transfer that has ended and whose kept trace is among them is
/// drawn from the record and that trace alone, as it stood when it ended,
/// with no read of the yard: a faulted fixture draws it all the same. Any
/// other address, as [`page_view_with_payload`] answers it.
#[cfg(since_1_16)]
pub(crate) fn page_view_with_items(
    fixture: &Fixture,
    address: &PageAddress,
    payload: &Value,
    children: &[PageRecord],
) -> Result<Option<SourceView>, SourceError> {
    if address.page == ROLE
        && let Some(key) = address.path.strip_prefix(TRANSFER)
        && let Some((t, _)) =
            lanes::as_kept(payload).filter(|(t, _)| t.key == key && t.finished.is_some())
        && let Some(trace) = crate::traces::of(children, key)
    {
        let tab = address.state.get("tab").and_then(|tab| tab.first());
        let shown = Shown::of(address, Some(&t), &trace);
        return Ok(Some(decoded(transfer(
            &fixture.id,
            Some(&t),
            key,
            Some(&trace),
            (
                tab.map(String::as_str),
                entry_of(address),
                &shown,
                fixture.form_message_lines,
            ),
            None,
            &Channels::default(),
        ))));
    }
    page_view_with_payload(fixture, address, payload)
}

/// The view of transfer `entity` handed `payload`, the record knobas keeps
/// of it (#2808, 1.11.0), where the yard no longer holds it: its facts as
/// the record has them, under a line saying the yard let it go. `None` for
/// an entity that is no such transfer, and for a section other than the
/// view's one: the caller answers as `view` does.
#[cfg(since_1_11)]
pub(crate) fn kept_view(
    fixture: &Fixture,
    entity: &str,
    section: Option<&str>,
    payload: &Value,
) -> Option<SourceView> {
    let key = fixture.key(entity)?;
    let now = fixture.lanes?;
    if !matches!(section, None | Some(KEPT)) || lanes::read(&fixture.id, key, now)?.is_some() {
        return None;
    }
    let (t, _) = lanes::as_kept(payload).filter(|(t, _)| t.key == key)?;
    let fact = |label: &str, value: String| json!({ "label": label, "value": value, "tone": null });
    let mut facts = vec![
        json!({ "label": "State", "value": t.state, "tone": tone(t.state) }),
        fact(
            "Step",
            format!("{} ({} of {})", t.step_name, t.step, t.steps),
        ),
        fact("Lane", t.lane.to_owned()),
        fact("Flow", t.flow.to_owned()),
        fact("Container", t.container.clone()),
        fact("Started", lanes::spelled(t.started)),
    ];
    facts.extend(t.finished.map(|at| fact("Finished", lanes::spelled(at))));
    Some(decoded(json!({
        "sections": [{
            "id": KEPT,
            "title": format!("{} {}", t.flow, t.container),
            "count": null,
            "deferred": false,
            "blocks": [
                { "type": "text", "text": GONE, "markdown": false },
                { "type": "facts", "facts": facts },
            ],
        }],
        "actions": [],
    })))
}

/// The one section of a kept transfer's view (#2808).
#[cfg(since_1_11)]
const KEPT: &str = "kept";

/// What a transfer drawn from knobas' record says first (#2808).
#[cfg_attr(not(since_1_11), allow(dead_code))]
const GONE: &str = "The yard no longer has this transfer. Drawn from what knobas kept.";

/// The transfer address of `t`, which the yard no longer has, drawn from the
/// record knobas kept (#2808): its head with no action and no pace, since
/// nothing of it moves, saying so, the steps bar of its live address
/// (#2794) and the tabs of it that still open something, and on `tab`
/// *Trace* the kept `trace` as its *Timeline*, leading to `entry` (#2810),
/// on *Diagram* its flow's picture marked from that trace (#2866), else its
/// facts. No *Messages* tab (story 2, #2869): the record holds no message,
/// and a tab opens on something.
#[cfg_attr(not(since_1_11), allow(dead_code))]
fn dropped(
    t: &lanes::Held,
    trace: &[lanes::Entry],
    (tab, entry, shown): (Option<&str>, Option<usize>, &Shown),
) -> Value {
    let fact = |label: &str, value: String| json!({ "label": label, "value": value, "tone": null });
    let mut facts = vec![
        fact("Lane", t.lane.to_owned()),
        fact("Flow", t.flow.to_owned()),
        fact("Container", t.container.clone()),
        fact("Bay", t.bay.to_string()),
    ];
    // Nothing of it counts on: how long it took only where it finished.
    facts.extend(times(t, None));
    let mut blocks = vec![
        json!({
            "type": "page_head", "crumbs": [{ "name": t.key, "path": null }],
            "title": format!("{} {}", t.flow, t.container), "chip": t.state, "tone": tone(t.state),
            "sub": format!("{GONE} At {}, step {} of {}.", t.step_name, t.step, t.steps),
            "facts": [], "actions": [], "tabs": kept_tabs(),
        }),
        steps(trace, t, shown),
    ];
    if tab == Some(TRACE_TAB) {
        blocks.push(timeline(trace, t, entry, shown));
    } else if let Some(diagram) = diagram_tab(tab, t, Some(trace)) {
        blocks.extend(diagram);
    } else {
        blocks.push(json!({ "type": "facts", "facts": facts }));
    }
    page(blocks)
}

/// The transfers of the yard's table after the row keyed `before`, read
/// from the yard's log (#2747): what the table lists past what the mirror
/// keeps, narrowed by the view state as the table is, newest first, at most
/// `count`, each as the sync would have emitted it. Back to the log's start,
/// two hours; fewer than `count` is its start. `None` for a page that is not
/// the fixture's, an address that lists no transfers, a table other than the
/// yard's, which names none (#2773), and a `before` that keys none. A faulted
/// fixture fails the read.
pub(crate) fn page_older(
    fixture: &Fixture,
    address: &PageAddress,
    table: &str,
    before: &str,
    count: u32,
) -> Result<Option<Vec<SyncItem>>, SourceError> {
    if address.page != ROLE || !address.path.is_empty() || !table.is_empty() {
        return Ok(None);
    }
    fixture.healthy()?;
    let Some(now) = fixture.lanes else {
        return Ok(None);
    };
    let narrow = Narrow::of(&address.state);
    let Some(logged) = lanes::logged_before(&fixture.id, now, before, now - narrow.range.2) else {
        return Ok(None);
    };
    Ok(Some(
        logged
            .into_iter()
            .filter(|(t, _)| narrow.keeps(t, now))
            .take(usize::try_from(count).unwrap_or(usize::MAX))
            .map(|(_, item)| item)
            .collect(),
    ))
}

/// The yard's rows keyed `keys` (#2766): each transfer the yard holds as
/// its table draws the row, whatever the view state narrows, in the order
/// asked; a key the yard holds no transfer of is left out. `None` for a
/// page that is not the fixture's, an address that lists no transfers and a
/// table other than the yard's, which names none (#2773). A faulted fixture
/// fails the read.
pub(crate) fn page_rows(
    fixture: &Fixture,
    address: &PageAddress,
    table: &str,
    keys: &[String],
) -> Result<Option<Vec<TableRow>>, SourceError> {
    if address.page != ROLE || !address.path.is_empty() || !table.is_empty() {
        return Ok(None);
    }
    fixture.healthy()?;
    let Some(now) = fixture.lanes else {
        return Ok(None);
    };
    let all = lanes::held(now);
    let rows = keys
        .iter()
        .filter_map(|key| all.iter().find(|t| t.key == *key))
        .map(|t| decoded(row(&fixture.id, t, now)))
        .collect();
    Ok(Some(rows))
}

/// The children of row `key` of a transfer's call tree (#2982): a
/// transfer's or a reefer's boxes ([`crate::calls::branch`]). `None` for a
/// page that is not the fixture's and a yard with no clock; an empty answer
/// for a key of no row. A faulted fixture fails the read.
#[cfg(since_1_17)]
pub(crate) fn page_branch(
    fixture: &Fixture,
    address: &PageAddress,
    key: &str,
) -> Result<Option<Vec<knobas_adapter_sdk::spi::call_tree::CallRow>>, SourceError> {
    if address.page != ROLE {
        return Ok(None);
    }
    fixture.healthy()?;
    let Some(now) = fixture.lanes else {
        return Ok(None);
    };
    let rows = crate::calls::branch(key, now).unwrap_or_default();
    serde_json::from_value(Value::Array(rows))
        .map(Some)
        .map_err(|error| SourceError::protocol(format!("the fixture's branch rows: {error}")))
}

/// The view of `address` as far as `records`, the mirror's transfers, draw
/// it (#2738): the yard from the transfers the sync kept, each as it stood
/// when the sync wrote it, drawn with the blocks [`page_view`] draws; a
/// transfer's address from its record. `None` for a page that is not the
/// fixture's, a transfer the mirror does not hold, and a path the fixture
/// does not know: the page waits for the source. A pure draw: a faulted
/// fixture draws what its mirror holds all the same.
pub(crate) fn page_draw(
    fixture: &Fixture,
    address: &PageAddress,
    records: &[PageRecord],
) -> Option<SourceView> {
    drawn(fixture, address, records, None)
}

/// The yard's list drawn from the mirror handed its `counts` (#3060), from
/// the 1.20.0 build on: [`page_draw`], its state pills counted from the
/// counts where they say what a pill counts ([`counted_pills`]). With
/// `"draw_handed": true`, the section `handed` lists the counts too.
#[cfg(since_1_20)]
pub(crate) fn page_draw_counted(
    fixture: &Fixture,
    address: &PageAddress,
    records: &[PageRecord],
    counts: &[RecordCount],
) -> Option<SourceView> {
    drawn(fixture, address, records, Some(counts))
}

/// [`page_draw`], handed the mirror's `counts` where knobas hands them.
fn drawn(
    fixture: &Fixture,
    address: &PageAddress,
    records: &[PageRecord],
    counts: Option<&[RecordCount]>,
) -> Option<SourceView> {
    if address.page != ROLE {
        return None;
    }
    let held = lanes::recorded(
        records
            .iter()
            .filter(|record| record.kind == lanes::TRANSFER)
            .map(|record| &record.payload),
    );
    let now = fixture.lanes;
    // The channels the mirror holds (#2796).
    #[cfg(since_1_11)]
    let channels: Channels = crate::channels::recorded(
        records
            .iter()
            .filter(|record| record.kind == crate::channels::CHANNEL)
            .map(|record| &record.payload),
    );
    #[cfg(not(since_1_11))]
    let channels: Channels = ();
    let view = match (address.path.as_str(), address.path.strip_prefix(TRANSFER)) {
        ("", _) => yard(
            &fixture.id,
            now.map(|now| (now, held.as_slice())),
            &address.state,
            &channels,
            Some(records),
            fixture.form_fields,
            fixture.breaks_view.as_deref(),
        ),
        (_, Some(key)) if held.iter().any(|t| t.key == key) => {
            let tab = address.state.get("tab").and_then(|tab| tab.first());
            let found = held.iter().find(|t| t.key == key);
            // The transfer's kept trace, where the mirror holds one (#2937),
            // which the draw is handed first.
            #[cfg(since_1_16)]
            let kept = crate::traces::of(records, key);
            #[cfg(not(since_1_16))]
            let kept: Option<Vec<lanes::Entry>> = None;
            // The record keeps no trace to draw, but the one it walks says
            // which entries a list of messages comes from (#2861), so the
            // source's answer lands over the same list.
            let trace = records
                .iter()
                .find(|record| record.payload["key"] == key && record.kind == lanes::TRANSFER)
                .and_then(|record| lanes::as_kept(&record.payload))
                .map(|(_, trace)| trace)
                .unwrap_or_default();
            let trace = kept.clone().unwrap_or(trace);
            let shown = Shown::of(address, found, &trace);
            transfer(
                &fixture.id,
                found,
                key,
                kept.as_deref(),
                (
                    tab.map(String::as_str),
                    entry_of(address),
                    &shown,
                    fixture.form_message_lines,
                ),
                now.map(|now| (now, held.as_slice())),
                &channels,
            )
        }
        _ => return None,
    };
    let mut view = view;
    if let Some(counts) = counts {
        counted_pills(&mut view, &fixture.id, address, counts);
    }
    if fixture.draw_handed {
        let ids: Vec<&str> = records.iter().map(|record| record.id.as_str()).collect();
        // The counts it was handed (#3060), one a line: none where it was
        // handed none.
        let counted = counts.map(|counts| {
            let lines: Vec<String> = counts
                .iter()
                .map(|count| json!(count).to_string())
                .collect();
            lines.join("\n")
        });
        if let Some(sections) = view["sections"].as_array_mut() {
            sections.push(handed(std::iter::once(ids.join("\n")).chain(counted)));
        }
    }
    Some(decoded(view))
}

/// The yard's state pills counted from the mirror's `counts` (#3060): on
/// its list (an address with no path), where the view state narrows to no
/// more than a lane, each pill whose state draws a tone no other state
/// draws counts the transfers of that tone, in the lane scoped (their
/// parent, `<source>:lane-<key>`) or the whole yard. Every transfer the
/// mirror holds, however many records the draw is handed. *Paused* shares
/// `muted` with a transfer let go or aborted, and a search or a range
/// narrows past what a count says: those pills keep the records' count.
fn counted_pills(view: &mut Value, source: &str, address: &PageAddress, counts: &[RecordCount]) {
    let narrow = Narrow::of(&address.state);
    if !address.path.is_empty() || narrow.search.is_some() || narrow.range.0.is_some() {
        return;
    }
    let parent = narrow.scope.map(|lane| format!("{source}:lane-{lane}"));
    let of = |tone: Tone| -> u64 {
        counts
            .iter()
            .filter(|count| count.kind == lanes::TRANSFER && count.tone == Some(tone))
            .filter(|count| parent.is_none() || count.parent == parent)
            .map(|count| count.count)
            .sum()
    };
    let sections = view["sections"].as_array_mut().into_iter().flatten();
    let blocks =
        sections.flat_map(|section| section["blocks"].as_array_mut().into_iter().flatten());
    for block in blocks.filter(|block| block["type"] == "filters") {
        for pill in block["pills"].as_array_mut().into_iter().flatten() {
            let tone = match pill["value"].as_str().map(tone_of) {
                None | Some(Tone::Muted) => continue,
                Some(tone) => tone,
            };
            pill["count"] = json!(of(tone));
        }
    }
}

/// The section a page drawn from the mirror says what it was handed in,
/// with `"draw_handed": true` (#3054).
pub(crate) const HANDED: &str = "handed";

/// The section [`HANDED`], a text block for each of `texts`: what a draw
/// and a read say they were handed.
fn handed(texts: impl IntoIterator<Item = String>) -> Value {
    let blocks: Vec<Value> = texts
        .into_iter()
        .map(|text| json!({ "type": "text", "text": text, "markdown": false }))
        .collect();
    json!({ "id": HANDED, "title": "Handed", "count": null, "deferred": false, "blocks": blocks })
}

/// `view`, a read's answer handed `items` beside the shown item's payload,
/// with the section [`HANDED`] listing their ids, one a line, where the
/// config says `"draw_handed": true` (#3066): what a test reads a read's
/// handed items from. A read handed its payload alone (`None`) has the
/// section with no block, so a test tells it from one handed no item.
#[cfg(since_1_20)]
pub(crate) fn read_handed(
    fixture: &Fixture,
    mut view: SourceView,
    items: Option<&[PageRecord]>,
) -> SourceView {
    if fixture.draw_handed {
        let ids = items.map(|items| {
            let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
            ids.join("\n")
        });
        view.sections.push(
            serde_json::from_value(handed(ids)).expect("the handed section is a view's section"),
        );
    }
    view
}

/// `view`, an answer of the page's or a draw of it, saying its times in the
/// config's `"zone"` (#3002) from the 1.21.0 build on: a read and a draw
/// name it alike, so no time changes as the source's answer lands.
#[cfg_attr(not(since_1_21), allow(unused_mut, unused_variables))]
pub(crate) fn zoned(fixture: &Fixture, mut view: SourceView) -> SourceView {
    #[cfg(since_1_21)]
    {
        view.zone.clone_from(&fixture.zone);
    }
    view
}

/// The rail of the fixture's page (#2735): `None` for a page that is not
/// the fixture's; a group *Lanes*, which opens the yard's *Lanes* tab, and
/// under it a row per lane, which opens the yard's table scoped to that
/// lane (`scope=<lane key>`). Each row's mark is the tone of the state that
/// most asks for a person among the transfers it holds, and its counts
/// (#2736) are its running, waiting and failed transfers, each opening its
/// scope with that state's pill on. A source with no
/// yard has a rail of no rows. It names its own source's lanes and nothing
/// of any other source. A faulted fixture fails the read; one told to
/// `spin` or `hog` runs past its deadline or its memory cap and is stopped
/// there (#2737: a silent source's rail says why).
pub(crate) fn page_rail(fixture: &Fixture, page: &str) -> Result<Option<PageRail>, SourceError> {
    if page != ROLE {
        return Ok(None);
    }
    match fixture.fault {
        Ok(crate::Fault::Spin) => crate::spin(),
        Ok(crate::Fault::Hog) => crate::hog(),
        _ => {}
    }
    fixture.healthy()?;
    let Some(now) = fixture.lanes else {
        return Ok(Some(PageRail::default()));
    };
    Ok(Some(held_rail(&fixture.id, &lanes::held(now))))
}

/// The rail of the fixture's page drawn from `records`, the mirror's
/// transfers (#2739): the rows and counts [`page_rail`] answers, over the
/// transfers the sync kept, each as it stood when the sync wrote it. `None`
/// for a page that is not the fixture's. A pure draw: a faulted fixture
/// draws what its mirror holds all the same.
pub(crate) fn rail_draw(fixture: &Fixture, page: &str, records: &[PageRecord]) -> Option<PageRail> {
    if page != ROLE {
        return None;
    }
    let held = lanes::recorded(
        records
            .iter()
            .filter(|record| record.kind == lanes::TRANSFER)
            .map(|record| &record.payload),
    );
    Some(held_rail(&fixture.id, &held))
}

/// The yard's rail drawn from the mirror's `counts` (#2826): the rows and
/// counts [`page_rail`] answers, each count the transfers of the mirror in
/// the lane (their parent, `<source>:lane-<key>`) whose chip draws that
/// state's tone, however many records the draw is handed. `None` for a page
/// that is not the fixture's.
#[cfg(since_1_12)]
pub(crate) fn rail_counted(
    fixture: &Fixture,
    page: &str,
    counts: &[knobas_adapter_sdk::spi::page::RecordCount],
) -> Option<PageRail> {
    if page != ROLE {
        return None;
    }
    let source = &fixture.id;
    let n = |lane: Option<&str>, state: &str| {
        let (tone, parent) = (
            tone_of(state),
            lane.map(|key| format!("{source}:lane-{key}")),
        );
        counts
            .iter()
            .filter(|count| count.kind == lanes::TRANSFER && count.tone == Some(tone))
            .filter(|count| parent.is_none() || count.parent == parent)
            .map(|count| usize::try_from(count.count).unwrap_or(usize::MAX))
            .sum()
    };
    Some(rail(source, &n))
}

/// [`tone`] as the SDK's [`Tone`]: the tone a state draws, as the
/// transfer's `state` map declares it (`lanes::payload_paths`).
fn tone_of(state: &str) -> Tone {
    serde_json::from_value(json!(tone(state))).unwrap_or(Tone::Muted)
}

/// The yard's rail over `held`: the group *Lanes*, and under it a row per
/// lane, each with its mark and its counts.
fn held_rail(source: &str, held: &[lanes::Held]) -> PageRail {
    let n = |lane: Option<&str>, state: &str| {
        held.iter()
            .filter(|t| lane.is_none_or(|key| t.lane_key == key) && t.state == state)
            .count()
    };
    rail(source, &n)
}

/// The yard's rail where `n(lane, state)` is how many transfers of `lane`
/// (by its key; `None` for the whole yard) are in `state`: the group
/// *Lanes*, and under it a row per lane, each with its mark and its counts.
fn rail(source: &str, n: &dyn Fn(Option<&str>, &str) -> usize) -> PageRail {
    let mark = |lane: Option<&str>| {
        ["failed", "waiting", "running"]
            .into_iter()
            .find(|state| n(lane, state) > 0)
            .map(tone)
    };
    let rows: Vec<Value> = lanes::LANES
        .iter()
        .map(|(key, name, _)| {
            json!({
                "key": key, "label": name, "tone": mark(Some(*key)), "path": "", "state": { "scope": [key] },
                "counts": counts(&|state| n(Some(*key), state), Some((key, name))),
                // The lane is the transfers' parent (#2753): its menu offers *Keep finished…*.
                "entity": format!("{source}:lane-{key}"),
            })
        })
        .collect();
    let all = |state: &str| n(None, state);
    decoded(json!({
        "rows": [{
            "key": "lanes", "label": "Lanes", "tone": mark(None), "path": "", "state": { "tab": ["lanes"] },
            "rows": rows, "folded": false, "counts": counts(&all, None),
        }],
        "counts": counts(&all, None),
    }))
}

/// The rail's three counts (#2736), in fixed columns: running, waiting,
/// failed, `n(state)` of each. Each opens the yard's table in `lane` (its
/// key and name; `None` for the whole yard) with that state's pill on.
fn counts(n: &dyn Fn(&str) -> usize, lane: Option<(&str, &str)>) -> Vec<Value> {
    ["running", "waiting", "failed"]
        .into_iter()
        .map(|state| {
            let n = n(state);
            let noun = if n == 1 { "transfer" } else { "transfers" };
            let (title, scope) = match lane {
                Some((key, name)) => (
                    format!("{n} {state} {noun} in {name}"),
                    json!({ "scope": [key], "state": [state] }),
                ),
                None => (
                    format!("{n} {state} {noun} in the yard"),
                    json!({ "state": [state] }),
                ),
            };
            let mut count = json!({
                "tone": tone(state), "count": n, "title": title, "path": "", "state": scope,
            });
            // The failed ones are the reader's to read (#3020): knobas draws
            // the unread ones in their place.
            if state == "failed" {
                count["unread"] = json!({ "kind": lanes::TRANSFER, "tone": tone(state) });
            }
            count
        })
        .collect()
}

/// What a transfer's address starts with; its key follows (#2733).
pub(crate) const TRANSFER: &str = "transfer/";

/// An address whose view holds two tables that name no `id` (#2773), which
/// the host refuses: a read of one table's rows could not say which.
const TWO_UNNAMED: &str = "two-unnamed-tables";

/// The source actions on a transfer's row (#2748), declared in the
/// descriptor beside [`crate::BOOK_REPAIR`]: what each is called, the state
/// it may be taken in, and what it does to the transfer's walk (#2790).
pub(crate) const PAUSE: &str = "pause_transfer";
pub(crate) const RESUME: &str = "resume_transfer";
pub(crate) const RETRY: &str = "retry_transfer";
/// The recovery writes of a transfer's toolbar (#2795).
pub(crate) const SKIP: &str = "skip_step";
pub(crate) const ABORT: &str = "abort_transfer";
/// Taken on a transfer that has ended and not failed, as the mockup's
/// *Restart* (#2813): a failed one has *Retry…*.
pub(crate) const RESTART: &str = "restart_transfer";
pub(crate) const DELETE: &str = "delete_transfer";
/// *Recover* (#2802): a waiting transfer runs its step again and walks on.
pub(crate) const RECOVER: &str = "recover_transfer";
const ACTS: [(&str, &[&str], lanes::Act); 8] = [
    (PAUSE, &["running"], lanes::Act::Pause),
    (RESUME, &["paused"], lanes::Act::Resume),
    (RETRY, &["failed"], lanes::Act::Retry),
    (SKIP, &["waiting", "failed"], lanes::Act::Skip),
    (
        ABORT,
        &["running", "paused", "waiting", "failed"],
        lanes::Act::Abort,
    ),
    (RESTART, &["done", lanes::ABORTED], lanes::Act::Restart),
    (
        DELETE,
        &[
            "running",
            "paused",
            "waiting",
            "failed",
            "done",
            lanes::ABORTED,
        ],
        lanes::Act::Delete,
    ),
    (RECOVER, &["waiting"], lanes::Act::Recover),
];

/// Whether transfer write `id` is taken on a transfer in `state`
/// ([`ACTS`]): the one table the toolbar and the write path both read.
fn allows(id: &str, state: &str) -> bool {
    ACTS.iter()
        .any(|(name, from, _)| *name == id && from.contains(&state))
}

/// `actions` as a transfer the yard let go draws them (#2795): each
/// disabled with the reason, since the yard takes no write on a transfer it
/// no longer holds, though its log still opens it.
fn let_go(mut actions: Value, key: &str) -> Value {
    if let Some(all) = actions.as_array_mut() {
        for action in all {
            action["disabled"] = json!(format!("The yard let {key} go: it takes no writes."));
        }
    }
    actions
}

/// The yard's gate (#2749): source actions on the yard's address, which is
/// no item, and what a closed gate is kept under in the kept memory.
pub(crate) const CLOSE_GATE: &str = "close_gate";
pub(crate) const OPEN_GATE: &str = "open_gate";
const GATE: &str = "yard-gate";

/// Whether the yard's gate is closed, as the last gate write that landed
/// left it.
fn gate_closed() -> bool {
    memory::get_text(GATE).is_some_and(|kept| kept == "closed")
}

/// This family's keys in the fixture's descriptor: the row's actions.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    descriptor
        .source_actions
        .extend(ACTS.iter().map(|(id, _, _)| (*id).to_owned()));
    descriptor
        .source_actions
        .extend([CLOSE_GATE, OPEN_GATE].map(str::to_owned));
    // A lane's *Save* (#2872), and a version's *Revert…* (#2876).
    #[cfg(since_1_15)]
    descriptor
        .source_actions
        .extend([crate::lane_settings::SAVE, crate::lane_settings::REVERT].map(str::to_owned));
    // Its *Save* is refused where a changed setting moved since the form was
    // read (#2935), so the queue leaves that to it (#2966). Declared by every
    // build that has the form: the host reads it from a 1.21.0 component and
    // drops it from the older ones.
    #[cfg(since_1_15)]
    descriptor
        .compares_read
        .push(crate::lane_settings::SAVE.to_owned());
    // A lane's *Test*, a direct check (#2874).
    #[cfg(since_1_15)]
    {
        descriptor
            .source_actions
            .push(crate::lane_settings::TEST.to_owned());
        descriptor.direct_actions.push(
            knobas_adapter_sdk::spi::direct::DirectDecl::new(crate::lane_settings::TEST).checking(),
        );
        // Its *Save*, sent directly where the gate code changed (#2875).
        descriptor
            .direct_actions
            .push(knobas_adapter_sdk::spi::direct::DirectDecl::new(
                crate::lane_settings::SAVE,
            ));
    }
    // A waiting transfer's *Recover with changes…*, direct only (#2882).
    #[cfg(since_1_16)]
    {
        descriptor
            .source_actions
            .push(crate::recovery::RECOVER_WITH_CHANGES.to_owned());
        descriptor.direct_actions.push(
            knobas_adapter_sdk::spi::direct::DirectDecl::new(crate::recovery::RECOVER_WITH_CHANGES)
                .only(),
        );
    }
}

/// Perform source action `id` on `entity` (#2748): `None` for an action
/// that is not a row's, so the caller goes on. A transfer the yard does
/// not hold, or one not in the state the action is taken in, is refused
/// with the fixture's reason; a landed one is kept with its instant, and the
/// transfer walks on from there (#2790).
pub(crate) fn write(
    fixture: &Fixture,
    entity: &str,
    id: &str,
    address: Option<&PageAddress>,
) -> Option<Result<WriteReceipt, SourceError>> {
    if id == CLOSE_GATE || id == OPEN_GATE {
        return Some(gate(fixture, id, address));
    }
    let (_, from, act) = ACTS.iter().find(|(name, _, _)| *name == id)?;
    Some((|| {
        fixture.healthy()?;
        let key = fixture.key(entity).unwrap_or_default();
        let Some((now, t)) = fixture.lanes.and_then(|now| {
            lanes::held(now)
                .into_iter()
                .find(|t| t.key == key)
                .map(|t| (now, t))
        }) else {
            return Err(SourceError::protocol(format!(
                "the yard holds no transfer {entity:?}"
            )));
        };
        if !from.contains(&t.state) {
            let from = match from.split_last() {
                Some((last, [])) => (*last).to_owned(),
                Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
                None => String::new(),
            };
            return Err(SourceError::protocol(format!(
                "{id} takes a {from} transfer, and {key} is {}",
                t.state
            )));
        }
        lanes::land(key, *act, now).map_err(SourceError::protocol)?;
        Ok(WriteReceipt { remote_id: None })
    })())
}

/// Close or open the yard's gate (#2749): a write to the yard's address, the
/// page's first, and to nothing else; one that would set the state the gate
/// is in is refused with the fixture's reason.
fn gate(
    fixture: &Fixture,
    id: &str,
    address: Option<&PageAddress>,
) -> Result<WriteReceipt, SourceError> {
    fixture.healthy()?;
    if !address.is_some_and(|a| a.page == ROLE && a.path.is_empty()) {
        return Err(SourceError::protocol(format!(
            "{id} is written to the yard's address, not to {address:?}"
        )));
    }
    let closing = id == CLOSE_GATE;
    if closing == gate_closed() {
        let state = if closing { "closed" } else { "open" };
        return Err(SourceError::protocol(format!(
            "the yard's gate is {state} already"
        )));
    }
    if closing {
        memory::set_text(GATE, "closed").map_err(SourceError::protocol)?;
    } else {
        memory::remove(GATE);
    }
    Ok(WriteReceipt { remote_id: None })
}

/// A row's actions in transfer `t`'s state: the one the state may take,
/// drawn disabled with the reason where it cannot be taken now, none where
/// none can ever apply. Each is bulk-able in the 1.11.0 build (#2799): the
/// rows the reader picks take it together.
fn row_actions(t: &lanes::Held) -> Value {
    let act = |label: &str, id: &str| {
        #[cfg_attr(not(since_1_11), allow(unused_mut))]
        let mut action = json!({ "write_op": "source_action", "label": label, "fields": [], "confirm": null, "values": { "id": id } });
        #[cfg(since_1_11)]
        {
            action["bulk"] = json!(true);
        }
        action
    };
    match t.state {
        "running" => json!([act("Pause", PAUSE)]),
        "paused" => json!([act("Resume", RESUME)]),
        "failed" => {
            let mut retry = act("Retry…", RETRY);
            retry["confirm"] = json!(format!(
                "Retry {} from {}? It runs the step again with what it had.",
                t.key, t.step_name
            ));
            json!([retry])
        }
        "waiting" => {
            let mut pause = act("Pause", PAUSE);
            pause["disabled"] = json!("A waiting transfer can be paused once the yard lets it go.");
            json!([pause])
        }
        _ => json!([]),
    }
}

/// One section holding `blocks`.
fn page(blocks: Vec<Value>) -> Value {
    json!({
        "sections": [{ "id": "page", "title": "Yard", "count": null, "deferred": false, "blocks": blocks }],
        "actions": [],
    })
}

/// The tone a state's chip and fact take, as the transfer kind's state map
/// declares them.
pub(crate) fn tone(state: &str) -> &'static str {
    match state {
        "running" => "info",
        "waiting" => "warn",
        "failed" => "err",
        "done" => "ok",
        _ => "muted",
    }
}

/// The yard's tabs: addresses on the key `tab`. The 1.11.0 build adds
/// *Channels* (#2796), and the 1.15.0 build *Settings* on a lane's own
/// address, which `scoped` says this is (#2872).
fn tabs(scoped: bool) -> Value {
    #[cfg_attr(not(since_1_11), allow(unused_mut))]
    let mut tabs = json!([
        { "name": "Transfers", "key": "tab", "value": null },
        { "name": "Lanes", "key": "tab", "value": "lanes" },
    ]);
    #[cfg(since_1_11)]
    if let Some(all) = tabs.as_array_mut() {
        all.push(json!({ "name": "Channels", "key": "tab", "value": crate::channels::TAB }));
    }
    #[cfg(since_1_15)]
    if let Some(all) = tabs.as_array_mut()
        && scoped
    {
        all.push(json!({ "name": "Settings", "key": "tab", "value": crate::lane_settings::TAB }));
    }
    #[cfg(not(since_1_15))]
    let _ = scoped;
    tabs
}

/// Lane `lane`'s settings (#2872) and its versions (#2876): as the source
/// holds them at `now` (an inspection under way drawn over the settings,
/// #2873), or, where `records` is the mirror's the page is drawn
/// from, as its lane's record holds them. `None` for no lane of the yard,
/// and for a lane the records don't hold.
#[cfg(since_1_15)]
fn lane_settings(
    lane: &str,
    records: Option<&[PageRecord]>,
    now: i64,
) -> Option<(
    crate::lane_settings::Settings,
    crate::lane_settings::History,
    bool,
)> {
    use crate::lane_settings::{History, Settings, gate_set};
    match records {
        None => Some((Settings::at(lane, now)?, History::of(lane)?, gate_set(lane))),
        Some(records) => records
            .iter()
            .find(|record| {
                record.kind == lanes::LANE && record.payload["key"] == format!("lane-{lane}")
            })
            .and_then(|record| {
                let settings = Settings::from_json(&record.payload["settings"])?;
                // A record mirrored before its payload carried versions has
                // its settings alone.
                let history = History::from_json(&record.payload["versions"])
                    .unwrap_or_else(|| History::only(settings.clone()));
                // Whether a gate code is set, never the code (#2875).
                let gate = record.payload["gate"].as_bool().unwrap_or(false);
                Some((settings, history, gate))
            }),
    }
}

/// The yard's ranges (#2734): the value of key `range`, `None` for the
/// key unset, what each is called, and how far back it reaches in seconds.
/// The default is all the yard holds; the last reaches past it, into the
/// yard's log (#2747), whose rows the table reads past the mirror.
const RANGES: [(Option<&str>, &str, i64); 4] = [
    (None, "Last 30 minutes", lanes::HELD_SECS),
    (Some("10m"), "Last 10 minutes", 600),
    (Some("5m"), "Last 5 minutes", 300),
    (Some("2h"), "Last 2 hours", lanes::HISTORY_SECS),
];

/// The states a pill narrows to (#2734), as the key `state`'s values, with
/// their pills' words, in the head's order.
const STATES: [(&str, &str); 5] = [
    ("running", "Running"),
    ("waiting", "Waiting"),
    ("failed", "Failed"),
    ("paused", "Paused"),
    ("done", "Done"),
];

/// The key whose words the yard's table is searched by (#2734): `q`, the
/// search's own, until the 1.17.0 build, which narrows its list as the
/// reader types and reads `ask`, the words the reader asks the server for
/// (#2974), instead.
#[cfg(not(since_1_17))]
const SEARCHED_BY: &str = "q";
#[cfg(since_1_17)]
const SEARCHED_BY: &str = "ask";

/// What the view state narrows the yard's table to (#2734): the states
/// pressed (none: every state), the words searched for in a transfer's key
/// ([`SEARCHED_BY`]), and the range.
struct Narrow<'a> {
    /// The lane the rail picked (#2735), by its key; `None` for the yard.
    scope: Option<&'a str>,
    states: &'a [String],
    search: Option<String>,
    /// Whether the search reads the container's number, not the key: `in`
    /// is `container` (#2824). Only the 1.12.0 build on names `in`, so an
    /// older build is never handed it.
    in_container: bool,
    range: (Option<&'static str>, &'static str, i64),
}

impl<'a> Narrow<'a> {
    fn of(state: &'a ViewState) -> Self {
        let one = |key: &str| state.get(key).and_then(|values| values.first());
        let range = one("range")
            .and_then(|value| {
                RANGES
                    .into_iter()
                    .find(|(v, _, _)| *v == Some(value.as_str()))
            })
            .unwrap_or(RANGES[0]);
        Self {
            scope: one("scope").map(String::as_str),
            states: state.get("state").map_or(&[], Vec::as_slice),
            search: one(SEARCHED_BY)
                .map(|words| words.trim().to_lowercase())
                .filter(|words| !words.is_empty()),
            in_container: one("in").is_some_and(|field| field == "container"),
            range,
        }
    }

    /// Whether the reader set anything: the table then says, with no row,
    /// that nothing matched, not that the yard is empty.
    fn set(&self) -> bool {
        !self.states.is_empty() || self.search.is_some() || self.range.0.is_some()
    }

    /// Whether `t` is in the lane picked, in the range and has the words in
    /// its key: what the pills count.
    fn counts(&self, t: &lanes::Held, now: i64) -> bool {
        self.scope.is_none_or(|lane| t.lane_key == lane)
            && t.started >= now - self.range.2
            && self.search.as_ref().is_none_or(|words| {
                if self.in_container {
                    t.container.to_lowercase().contains(words.as_str())
                } else {
                    t.key.contains(words.as_str())
                }
            })
    }

    /// Whether `t` is a row of the narrowed table.
    fn keeps(&self, t: &lanes::Held, now: i64) -> bool {
        self.counts(t, now) && (self.states.is_empty() || self.states.iter().any(|s| s == t.state))
    }
}

/// The yard's filters (#2734) over `counted`, the transfers in the range
/// that have the words searched for: a pill per state with how many of
/// them are in it, the search field, the range and a note.
fn filters(counted: &[&lanes::Held]) -> Value {
    let pills: Vec<Value> = STATES
        .iter()
        .map(|(state, label)| {
            let n = counted.iter().filter(|t| t.state == *state).count();
            json!({ "label": label, "key": "state", "value": state, "count": n, "tone": tone(state) })
        })
        .collect();
    let options: Vec<Value> = RANGES
        .iter()
        .map(|(value, label, _)| json!({ "label": label, "value": value }))
        .collect();
    // From the 1.12.0 build on, the search offers its field (#2824).
    #[cfg(since_1_12)]
    let (search, note) = (
        json!({ "key": "q", "label": "Find a transfer", "field": {
            "key": "in", "label": "Search in", "options": [
                { "label": "Key", "value": null },
                { "label": "Container", "value": "container" },
            ],
        } }),
        "The search matches a part of the field chosen before it.",
    );
    #[cfg(not(since_1_12))]
    let (search, note) = (
        json!({ "key": "q", "label": "Find a transfer by its key" }),
        "The search matches a part of a transfer's key.",
    );
    // From the 1.17.0 build on (#2974), the search narrows the transfers held
    // as the reader types, and the server's search is the way on, under the
    // table, its field beside it.
    #[cfg(since_1_17)]
    let (search, note) = {
        let (mut search, _before) = (search, note);
        search["ask"] = json!({ "key": "ask", "label": "Ask the server for a transfer" });
        (
            search,
            "The server's search matches a part of the field chosen.",
        )
    };
    json!({
        "type": "filters",
        "pills": pills,
        "search": search,
        "range": { "key": "range", "label": "Started", "options": options },
        "note": note,
    })
}

/// The yard as a whole at `now`, listing `transfers` (what it holds, or
/// what the mirror keeps of it), as the view state `state` narrows it; or
/// the line that this source has none. Its *Channels* tab lists `channels`
/// (#2796), in the lane the rail scoped or the whole yard. A lane's
/// *Settings* tab (#2872, 1.15.0) draws its form, from `records` where the
/// page is drawn from the mirror's, else as the source holds it, widened to
/// `form_fields` fields where the config asks (#2878), and broken as
/// `breaks_view` says.
fn yard(
    source: &str,
    yard: Option<(i64, &[lanes::Held])>,
    state: &ViewState,
    channels: &Channels,
    records: Option<&[PageRecord]>,
    form_fields: usize,
    breaks_view: Option<&str>,
) -> Value {
    let tab = state
        .get("tab")
        .and_then(|values| values.first())
        .map(String::as_str);
    let Some(yard) = yard else {
        return page(vec![
            json!({
                "type": "page_head", "crumbs": [], "title": "Yard", "chip": "off", "tone": "muted",
                "sub": "This source has no yard.", "facts": [], "actions": [],
            }),
            table(
                Vec::new(),
                "Its config does not set \"lanes\": true, so it syncs no lanes and no transfers.",
            ),
        ]);
    };
    let (now, all) = yard;
    let counts: Vec<(&str, usize)> = STATES
        .iter()
        .map(|(state, _)| (*state, all.iter().filter(|t| t.state == *state).count()))
        .collect();
    let held_count = all.len();
    // The chip says what asks for a person first: a failed transfer, then one that waits.
    let held_in = |state: &str| counts.iter().any(|(s, n)| *s == state && *n > 0);
    let (chip, chip_tone) = match ["failed", "waiting"].into_iter().find(|s| held_in(s)) {
        Some(state) => (state, tone(state)),
        None => ("running", "info"),
    };
    let mut facts: Vec<Value> = counts
        .iter()
        .map(|(state, n)| {
            let quiet = *n == 0 || matches!(*state, "done" | "paused");
            json!({ "label": state, "value": n.to_string(), "tone": if quiet { Value::Null } else { json!(tone(state)) } })
        })
        .collect();
    let closed = gate_closed();
    facts.push(json!({ "label": "gate", "value": if closed { "closed" } else { "open" }, "tone": if closed { json!("warn") } else { Value::Null } }));
    // The gate's write targets the address it is pressed on: it names no item (#2749).
    let gate_action = if closed {
        json!({ "write_op": "source_action", "label": "Open the gate", "fields": [], "confirm": null, "values": { "id": OPEN_GATE } })
    } else {
        json!({ "write_op": "source_action", "label": "Close the gate…", "fields": [],
                "confirm": "Close the yard's gate? No transfer starts until it is opened again.", "values": { "id": CLOSE_GATE } })
    };
    #[cfg_attr(not(since_1_11), allow(unused_mut))]
    let mut head_actions = vec![
        json!({
            "write_op": "source_action", "label": "Book repair…", "fields": [], "confirm": null,
            "disabled": "Pick a transfer to book its repair.",
            "values": { "id": crate::BOOK_REPAIR },
        }),
        gate_action.clone(),
    ];
    #[cfg(since_1_11)]
    head_actions.extend(
        Narrow::of(state)
            .scope
            .and_then(|lane| retry_all(source, lane, all)),
    );
    let mut blocks = vec![json!({
        "type": "page_head", "crumbs": [], "title": "Yard", "chip": chip, "tone": chip_tone,
        "sub": format!("{held_count} transfers in {} lanes over the last {} minutes", lanes::LANES.len(), lanes::HELD_SECS / 60),
        "facts": facts,
        "actions": head_actions,
        "tabs": tabs(Narrow::of(state).scope.is_some()),
    })];
    // A lane's settings, read at a pace of a minute (#2872), its history
    // beside them (#2876).
    #[cfg(since_1_15)]
    if tab == Some(crate::lane_settings::TAB)
        && let Some(lane) = Narrow::of(state).scope
    {
        #[cfg(since_1_18)]
        let preview = state
            .get(crate::lane_settings::VERSION_KEY)
            .and_then(|v| v.first())
            .map(String::as_str);
        #[cfg(not(since_1_18))]
        let preview: Option<&str> = None;
        blocks[0]["pace"] = json!("1m");
        blocks.push(match lane_settings(lane, records, now) {
            Some((settings, history, gate)) => {
                let mut tab =
                    crate::lane_settings::tab(source, lane, &settings, &history, gate, preview);
                crate::lane_settings::widen(&mut tab, form_fields, now);
                tab
            }
            None => json!({ "type": "text", "markdown": false, "text": format!("The yard has no lane {lane:?}.") }),
        });
        crate::lane_settings::broken(&mut blocks, breaks_view);
        return page(blocks);
    }
    #[cfg(not(since_1_15))]
    let _ = (records, form_fields, breaks_view);
    #[cfg(since_1_11)]
    if tab == Some(crate::channels::TAB) {
        let scope = Narrow::of(state).scope;
        blocks.push(crate::channels::table(source, channels, scope));
        return page(blocks);
    }
    #[cfg(not(since_1_11))]
    let () = *channels;
    if tab == Some("lanes") {
        blocks.push(lanes_tab(all, closed, gate_action));
    } else {
        blocks.push(json!({ "type": "text", "markdown": false,
                "text": "A transfer takes a step every 10 seconds. The yard keeps each for 30 minutes." }));
        let narrow = Narrow::of(state);
        // A banner for each stopped channel a transfer in scope waits on (#2802).
        #[cfg(since_1_11)]
        blocks.extend(banners(source, all, narrow.scope, channels));
        let counted: Vec<&lanes::Held> = all.iter().filter(|t| narrow.counts(t, now)).collect();
        blocks.push(filters(&counted));
        let kept: Vec<Value> = all
            .iter()
            .filter(|t| narrow.keeps(t, now))
            .map(|t| row(source, t, now))
            .collect();
        #[cfg(since_1_17)]
        let held = kept.len();
        let mut table = table(kept, "No transfer started in the last 30 minutes.");
        // From the 1.17.0 build on (#2974), the reader's words are matched
        // against *Transfer*, *Container*, *Lane and flow*, *At* and the seal
        // and gang, and the table says how many rows the yard and its log
        // hold for the view state.
        #[cfg(since_1_17)]
        {
            for column in [1, 2, 3, 5, 7] {
                table["columns"][column]["searched"] = json!(true);
            }
            table["total"] = json!(held + older_count(source, now, &narrow));
        }
        // Rows past what the mirror keeps are read from the yard's log as the reader reaches the end (#2747).
        table["older"] =
            json!({ "more": "Older transfers", "start": "The start of the yard's log." });
        if narrow.set() {
            // The adapter's words for an empty narrowed table: it searched all of the range, not a page of it.
            table["no_match"] = json!(format!(
                "Searched every transfer of the {}: none matches.",
                narrow.range.1.to_lowercase()
            ));
        }
        blocks.push(table);
    }
    page(blocks)
}

/// *Retry all N…* on the yard's head while it is scoped to `lane` (#2801):
/// an action that names its items, every failed transfer of that lane the
/// yard holds, as entity ids. Pressed, the shell asks once with the count
/// and writes *Retry…* to each, as a bulk of those rows would; a transfer
/// that fails after the press is not among them. `None` where the lane holds
/// no failed transfer. From the 1.11.0 build on.
#[cfg_attr(not(since_1_11), allow(dead_code))]
fn retry_all(source: &str, lane: &str, all: &[lanes::Held]) -> Option<Value> {
    let items: Vec<String> = all
        .iter()
        .filter(|t| t.lane_key == lane && t.state == "failed")
        .map(|t| format!("{source}:{}", t.key))
        .collect();
    if items.is_empty() {
        return None;
    }
    Some(json!({
        "write_op": "source_action", "label": format!("Retry all {}…", items.len()), "fields": [],
        "confirm": "Each runs the step it failed at again with what it had.",
        "values": { "id": RETRY }, "items": items,
    }))
}

/// The *Lanes* tab (#2731), arranged: a side panel holding the yard's facts,
/// beside a note on the gate, with its tone and the gate's action, over a
/// column per lane, each its pace and its counts, on a track of each kind.
fn lanes_tab(all: &[lanes::Held], closed: bool, gate_action: Value) -> Value {
    // A fraction, pixels and a wrap width: what the reader's window shares out.
    let tracks = [
        json!({ "type": "fraction", "fr": 2 }),
        json!({ "type": "pixels", "px": 180 }),
        json!({ "type": "wrap", "px": 160 }),
    ];
    let columns: Vec<Value> = lanes::LANES
        .iter()
        .zip(tracks)
        .map(|((key, name, every), width)| {
            let in_lane = |state: &str| {
                all.iter()
                    .filter(|t| t.lane_key == *key && t.state == state)
                    .count()
                    .to_string()
            };
            let facts: Vec<Value> = ["running", "waiting", "failed"]
                .into_iter()
                .map(|state| json!({ "label": state, "value": in_lane(state), "tone": null }))
                .collect();
            json!({ "width": width, "block": { "type": "stack", "blocks": [
                { "type": "text", "markdown": false,
                  "text": format!("{name}: a transfer starts every {every} seconds.") },
                { "type": "facts", "facts": facts },
            ] } })
        })
        .collect();
    let note = if closed {
        json!({ "type": "note", "tone": "warn", "actions": [gate_action],
                "text": "The gate is closed: no transfer starts until it is opened." })
    } else {
        json!({ "type": "note", "tone": "info", "actions": [gate_action],
                "text": "The gate is open: each lane starts a transfer at its own pace." })
    };
    json!({
        "type": "side_panel",
        "width": { "type": "between", "least": 180, "most": 240 },
        "panel": { "type": "stack", "blocks": [
            { "type": "facts", "facts": [
                { "label": "lanes", "value": lanes::LANES.len().to_string(), "tone": null },
                { "label": "held", "value": all.len().to_string(), "tone": null },
            ] },
            { "type": "text", "markdown": false,
              "text": "A transfer takes a step every 10 seconds. The yard keeps each for 30 minutes." },
        ] },
        "main": { "type": "stack", "blocks": [note, { "type": "columns", "columns": columns }] },
    })
}

/// The yard's table (#2732): a column of each kind the table draws, over
/// `rows`, and the line it draws with none.
fn table(rows: Vec<Value>, empty: &str) -> Value {
    let px = |px: u32| json!({ "type": "pixels", "px": px });
    #[cfg_attr(not(since_1_16), allow(unused_mut))]
    let mut table = json!({
        "type": "table",
        "columns": [
            { "label": "", "kind": "state", "width": px(26) },
            { "label": "Transfer", "kind": "key", "width": { "type": "between", "least": 150, "most": 210 } },
            { "label": "Container", "kind": "mono", "width": px(128) },
            { "label": "Flow", "kind": "text", "width": { "type": "wrap", "px": 64 } },
            { "label": "Step", "kind": "steps", "width": px(84) },
            { "label": "At", "kind": "text", "width": { "type": "wrap", "px": 64 } },
            { "label": "Bay", "kind": "number", "width": px(56) },
            { "label": "Manifest", "kind": "size", "width": px(84) },
            { "label": "Started", "kind": "instant", "width": px(84) },
            { "label": "Took", "kind": "duration", "width": px(84) },
        ],
        "rows": rows,
        "empty": empty,
        "no_match": null,
    });
    // From the 1.16.0 build on (spec #2939, #2941), the lane and the flow as
    // a chip in the flow's place, and the transfer's run on one scale in
    // its start's (a span says when it started): every other column keeps
    // its place, and the chip's room comes from columns drawn narrower, so
    // the table is as wide as before. At 1440 px the chip's least holds a
    // flow's whole name and count, and a part of its lane.
    #[cfg(since_1_16)]
    {
        table["columns"][1]["width"]["least"] = json!(140);
        table["columns"][2]["width"] = px(116);
        table["columns"][3] = json!({ "label": "Lane and flow", "kind": "chip",
            "width": { "type": "between", "least": 162, "most": 240 } });
        table["columns"][4]["width"] = px(72);
        table["columns"][6]["width"] = px(44);
        table["columns"][7]["width"] = px(68);
        table["columns"][8] = json!({ "label": "Run", "kind": "span", "width": px(68) });
        table["columns"][9]["width"] = px(68);
    }
    // From the 1.17.0 build on (#2974), a transfer's seal and gang as named
    // pairs in the manifest's place, as the 1.16.0 chip took the flow's: every
    // other column keeps its place, and the pairs' room comes from *Step*,
    // *Lane and flow* and *Run*, drawn narrower, so the table is as wide as
    // before at 1440 px. Five steps' marks still fit in *Step*.
    #[cfg(since_1_17)]
    {
        table["columns"][3]["width"]["least"] = json!(150);
        table["columns"][4]["width"] = px(64);
        table["columns"][7] = json!({ "label": "Seal and gang", "kind": "pairs",
            "width": { "type": "between", "least": 100, "most": 160 } });
        table["columns"][8]["width"] = px(56);
    }
    table
}

/// How many of the yard's log's transfers past what it holds the view state
/// `narrow` keeps at `now` (#2974): the rows the table reads past the
/// mirror, which its `total` counts.
#[cfg(since_1_17)]
fn older_count(source: &str, now: i64, narrow: &Narrow) -> usize {
    lanes::logged_before(source, now, "", now - narrow.range.2).map_or(0, |logged| {
        logged.iter().filter(|(t, _)| narrow.keeps(t, now)).count()
    })
}

/// Transfer `t`'s seal and gang as named pairs (#2974): its seal's number,
/// the last four digits of its container's backwards, and the gang at its
/// bay, none while it waits.
#[cfg(since_1_17)]
fn seal_and_gang(t: &lanes::Held) -> Value {
    let digits: String = t
        .container
        .chars()
        .filter(char::is_ascii_digit)
        .rev()
        .take(4)
        .collect();
    let gang = if t.state == "waiting" {
        String::new()
    } else {
        format!("Gang {}", t.bay % 6 + 1)
    };
    json!({ "type": "pairs", "pairs": [
        { "name": "seal", "value": format!("SL-{digits}") },
        { "name": "gang", "value": gang },
    ] })
}

/// Transfer `t`'s chip and span cells at `now` (spec #2939, #2941): its lane
/// and its flow, opening the lane on the yard, and gone where the yard no
/// longer runs the flow on the lane ([`lanes::GONE`]); and its run from its
/// start to its end, reaching on while it has none, a loop's passes in
/// pieces.
#[cfg(since_1_16)]
fn chip_and_span(t: &lanes::Held, now: i64) -> [Value; 2] {
    let chip = if (t.lane_key, t.flow) == lanes::GONE {
        json!({ "type": "chip", "name": t.flow, "gone": true })
    } else {
        json!({ "type": "chip", "context": t.lane, "name": t.flow, "count": t.loops(),
                "path": "", "state": { "scope": [t.lane_key] } })
    };
    let pieces: Vec<Value> = t
        .passes(now)
        .into_iter()
        .map(|(from, to)| json!({ "from": lanes::spelled(from), "to": lanes::spelled(to) }))
        .collect();
    let span = json!({ "type": "span", "from": lanes::spelled(t.started),
        "to": t.finished.map(lanes::spelled), "pieces": pieces });
    [chip, span]
}

/// One transfer's row at `now`. A transfer that has not ended counts its
/// time on from its start. From the 1.13.0 build on, one the yard's log
/// still reaches links its *Messages* tab (#2869); one it let go draws no
/// such tab.
fn row(source: &str, t: &lanes::Held, now: i64) -> Value {
    let tone = tone(t.state);
    let (step, took, since) = match t.finished {
        Some(end) => (t.step, end - t.started, Value::Null),
        None => (t.step, now - t.started, json!(lanes::spelled(t.started))),
    };
    #[cfg_attr(not(since_1_13), allow(unused_mut))]
    let mut row = json!({
        "key": t.key,
        "path": format!("{TRANSFER}{}", t.key),
        "entity": format!("{source}:{}", t.key),
        "actions": row_actions(t),
        "cells": [
            { "type": "state", "word": t.state, "tone": tone },
            { "type": "key", "key": t.key, "second": t.lane },
            { "type": "mono", "text": t.container },
            { "type": "text", "text": t.flow },
            { "type": "steps", "step": step, "of": t.steps, "tone": tone },
            { "type": "text", "text": t.step_name },
            { "type": "number", "number": t.bay },
            { "type": "size", "bytes": t.manifest },
            { "type": "instant", "at": lanes::spelled(t.started) },
            { "type": "duration", "seconds": took.max(0), "since": since },
        ],
    });
    #[cfg(since_1_13)]
    if lanes::logged(&t.key, now).is_some() {
        row["links"] = json!([crate::messages::row_link(&t.key)]);
    }
    #[cfg(since_1_16)]
    {
        let [chip, span] = chip_and_span(t, now);
        row["cells"][3] = chip;
        row["cells"][8] = span;
    }
    #[cfg(since_1_17)]
    {
        row["cells"][7] = seal_and_gang(t);
    }
    #[cfg(since_1_19)]
    if let Some(below) = crate::calls::below_state(&t.key, now) {
        row["cells"][0]["below"] = below;
    }
    row
}

/// One transfer's address (#2733): a head with its state and step, and
/// facts, `found` as the yard's log has it. A key the log has no transfer
/// of says so.
/// A transfer's address names a pace of its own (#2743): every 2 seconds, a
/// running thing followed closely, over the reader's choice for the source.
/// Its `trace` (#2790) is drawn from the 1.11.0 build on (an older one is
/// handed none, and draws the head and its facts).
///
/// In the 1.11.0 build (#2792) the head has two tabs, *Overview* (`tab`
/// unset) and *Trace* (`tab=trace`), and a *Steps* block after it drawn from
/// the trace ([`steps`]); the trace is the *Trace* tab's alone, a
/// *Timeline* ([`timeline`], #2794), leading to the entry the address
/// names in `entry` (#2810), as a press on a step does.
/// *Overview* opens with a *Problem* block where the transfer stopped
/// ([`problem`], #2793), then its facts, which an older build draws in the
/// head, with when it started and how long it took, or has taken so far
/// (story 10, #2817). `yard` is the yard's clock and what it holds, which
/// the problem counts, and `channels` the yard's channels, which it names
/// where `found` waits on a stopped one (#2802).
fn transfer(
    source: &str,
    found: Option<&lanes::Held>,
    key: &str,
    trace: Option<&[lanes::Entry]>,
    (tab, entry, shown, lines): (Option<&str>, Option<usize>, &Shown, usize),
    yard: Option<(i64, &[lanes::Held])>,
    channels: &Channels,
) -> Value {
    let now = yard.map(|(now, _)| now);
    let yard = yard.map_or(&[][..], |(_, held)| held);
    let Some(t) = found else {
        return page(vec![json!({
            "type": "page_head", "crumbs": [{ "name": key, "path": null }], "title": "No such transfer",
            "chip": null, "tone": null, "sub": format!("The yard holds no transfer \"{key}\"."),
            "facts": [], "actions": [],
        })]);
    };
    // One opened from the yard's log, which the yard no longer holds, takes
    // no writes (#2795).
    let held = yard.iter().any(|h| h.key == t.key);
    let fact = |label: &str, value: String| json!({ "label": label, "value": value, "tone": null });
    let mut blocks = vec![json!({
        "type": "page_head", "crumbs": [{ "name": t.key, "path": null }],
        "title": format!("{} {}", t.flow, t.container), "chip": t.state, "tone": tone(t.state),
        "sub": format!("At {}, step {} of {}", t.step_name, t.step, t.steps),
        "facts": [
            fact("Lane", t.lane.to_owned()),
            fact("Flow", t.flow.to_owned()),
            fact("Container", t.container.clone()),
            fact("Bay", t.bay.to_string()),
        ],
        "actions": toolbar(source, t, held),
        "pace": "2s",
    })];
    if cfg!(since_1_11) {
        blocks[0]["tabs"] = transfer_tabs();
        // The keys under the title, on every tab (#2972).
        #[cfg(since_1_17)]
        {
            blocks[0]["keys"] = crate::way_in::keys(t);
        }
        let facts = blocks[0]["facts"].take();
        blocks[0]["facts"] = json!([]);
        blocks.extend(trace.map(|trace| on_changes(steps(trace, t, shown), tab, t, trace)));
        blocks.extend(trace.and_then(|trace| model_dialog(t, trace)));
        if tab == Some(TRACE_TAB) {
            blocks.extend(trace.map(|trace| timeline(trace, t, entry, shown)));
        } else if tab == Some("messages")
            && let Some(messages) = messages_tab(t, shown)
        {
            blocks.push(messages);
        } else if cfg!(since_1_14) && tab == Some("variables") {
            blocks.extend(
                trace.and_then(|trace| variables_tab("step_by_step", t, trace, entry, shown)),
            );
        } else if cfg!(since_1_16) && tab == Some("changes") {
            // The same block as *Variables*, drawn as the folded *Changes* (#2948).
            blocks.extend(trace.and_then(|trace| variables_tab("changes", t, trace, entry, shown)));
        } else if let Some(diagram) = diagram_tab(tab, t, trace) {
            blocks.extend(diagram);
        } else if let Some(form) = recovery(source, tab, t, trace, held, lines) {
            blocks.push(form);
        } else {
            let problem = problem(source, t, (yard, held), channels).map(|mut p| {
                linked(&mut p, t, shown);
                recover_with_changes(&mut p, t, held);
                p
            });
            let mut facts = facts;
            if let Some(facts) = facts.as_array_mut() {
                facts.extend(times(t, now));
            }
            let facts = json!({ "type": "facts", "facts": facts });
            let messages = short_messages(t, shown);
            // What started it and what it started (#2982), from the 1.17.0 build on.
            #[cfg(since_1_17)]
            let calls = now.map(|now| crate::calls::tree(t, now));
            #[cfg(not(since_1_17))]
            let calls: Option<Value> = None;
            match way_in(t, trace, entry, shown, yard, (&problem, &messages, &calls)) {
                // The way in holds the call tree in its main column.
                Some(way_in) => blocks.extend(way_in),
                None => {
                    blocks.extend(problem);
                    blocks.push(facts);
                    blocks.extend(messages);
                    blocks.extend(calls);
                }
            }
        }
    }
    page(blocks)
}

/// `t`'s *Overview* as the way in (#2972), from the 1.17.0 build on, once
/// its trace is read: `None` on a draw from the mirror, which reads none, and
/// in an older build, which draws its problem, facts and messages as before,
/// and the call tree under them.
#[cfg(since_1_17)]
fn way_in(
    t: &lanes::Held,
    trace: Option<&[lanes::Entry]>,
    entry: Option<usize>,
    shown: &Shown,
    yard: &[lanes::Held],
    (problem, messages, calls): (&Option<Value>, &Option<Value>, &Option<Value>),
) -> Option<Vec<Value>> {
    let trace = trace.filter(|trace| !trace.is_empty())?;
    let steps = variables_tab("step_by_step", t, trace, entry, shown)?;
    // The lead says how many messages it wrote: the short list's count.
    let written = messages.as_ref().map_or(0, |list| {
        list["total"].as_u64().map_or_else(
            || list["files"].as_array().map_or(0, Vec::len),
            |n| usize::try_from(n).unwrap_or(0),
        )
    });
    let parts = crate::way_in::Parts {
        steps,
        model: model_dialog(t, trace),
        problem: problem.clone(),
        written,
        calls: calls.clone(),
        log: crate::way_in::server_log(trace, &format!("{TRANSFER}{}", t.key)),
    };
    Some(crate::way_in::overview(t, yard, parts))
}
#[cfg(not(since_1_17))]
fn way_in(
    _: &lanes::Held,
    _: Option<&[lanes::Entry]>,
    _: Option<usize>,
    _: &Shown,
    _: &[lanes::Held],
    _: (&Option<Value>, &Option<Value>, &Option<Value>),
) -> Option<Vec<Value>> {
    None
}

/// When `t` started and how long it took, as an *Overview*'s facts (story
/// 10, #2817), from the row's *Started* and *Took*: a transfer that has not
/// finished has taken its time so far at `now`, and with no clock says only
/// when it started.
fn times(t: &lanes::Held, now: Option<i64>) -> Vec<Value> {
    let fact = |label: &str, value: String| json!({ "label": label, "value": value, "tone": null });
    let took = match (t.finished, now) {
        (Some(end), _) => Some(lasted(end - t.started)),
        (None, Some(now)) => Some(format!("{} so far", lasted(now - t.started))),
        (None, None) => None,
    };
    std::iter::once(fact("Started", lanes::spelled(t.started)))
        .chain(took.map(|took| fact("Took", took)))
        .collect()
}

/// `secs` in words, to the second under an hour: `42 s`, `4 min 12 s`,
/// `1 h 4 min`.
fn lasted(secs: i64) -> String {
    let secs = secs.max(0);
    match (secs / 3600, secs % 3600 / 60, secs % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

/// A stopped transfer's *Problem* block (#2793): `None` for one that has not
/// stopped. A failed or a waiting one is headed by the step it stopped at,
/// the fixture's words for why as the detail, and how many other transfers
/// of its lane the yard holds stopped at the same step as the context; a
/// failed one's action is *Retry…*, as its row's is. A waiting one's
/// ([`waiting`], #2802) are *Start REF* where it waits on a stopped channel,
/// whose words are then its detail, and *Recover all N…* where others of
/// its lane wait at the same step. A paused one was held, and a done one
/// finished: neither is a problem. One the yard let go (not `held`) draws
/// its actions disabled.
fn problem(
    source: &str,
    t: &lanes::Held,
    (yard, held): (&[lanes::Held], bool),
    channels: &Channels,
) -> Option<Value> {
    let stopped = |state: &str| matches!(state, "failed" | "waiting");
    if !stopped(t.state) {
        return None;
    }
    let others = yard
        .iter()
        .filter(|o| o.key != t.key && o.lane_key == t.lane_key && o.step_name == t.step_name)
        .filter(|o| stopped(o.state))
        .count();
    let (lane, step) = (t.lane, t.step_name);
    let context = match others {
        0 => format!("No other transfer of the {lane} waits at {step}."),
        1 => format!("1 other transfer of the {lane} waits at {step}."),
        n => format!("{n} other transfers of the {lane} wait at {step}."),
    };
    let (actions, words) = if t.state == "failed" {
        (head_actions(source, t), None)
    } else {
        waiting(source, t, yard, channels)
    };
    let actions = if held {
        actions
    } else {
        let_go(actions, &t.key)
    };
    let detail = words.or_else(|| lanes::stopped_words(&t.key).map(str::to_owned));
    Some(json!({
        "type": "problem", "heading": step, "detail": detail,
        "context": context, "actions": actions,
    }))
}

/// The writes and words of waiting transfer `t`'s problem block (#2802), from
/// the 1.11.0 build on: *Start REF* where it waits on channel REF and REF
/// is stopped in `channels`, and *Recover all N…* where others of its lane
/// wait at its step in `yard`, naming each of them and it. The words are the
/// channel's where it waits on one, `None` for the fixture's own.
#[cfg(since_1_11)]
fn waiting(
    source: &str,
    t: &lanes::Held,
    yard: &[lanes::Held],
    channels: &Channels,
) -> (Value, Option<String>) {
    let mut actions = Vec::new();
    let on = t.waits_on.map(|reference| {
        let stopped = channels
            .iter()
            .find(|s| s.channel.reference == reference && s.state == "stopped");
        (reference, stopped)
    });
    if let Some((_, Some(stopped))) = on {
        actions.push(start(source, stopped.channel));
    }
    let same = |o: &lanes::Held| {
        o.state == "waiting" && o.lane_key == t.lane_key && o.step_name == t.step_name
    };
    if yard.iter().any(|o| o.key != t.key && same(o)) {
        let mut items: Vec<String> = yard
            .iter()
            .filter(|o| o.key == t.key || same(o))
            .map(|o| format!("{source}:{}", o.key))
            .collect();
        let own = format!("{source}:{}", t.key);
        if !items.contains(&own) {
            items.insert(0, own);
        }
        actions.push(recover_all(items));
    }
    let step = t.step_name;
    let words = on.map(|(reference, stopped)| match stopped {
        Some(_) => format!(
            "Channel {reference} is stopped: each transfer that reaches {step} waits there until it is recovered."
        ),
        None => format!(
            "Channel {reference} was stopped when it reached {step}. It runs again: a recovery walks it on."
        ),
    });
    (Value::Array(actions), words)
}

/// Before 1.11.0 a waiting transfer's problem block has no writes.
#[cfg(not(since_1_11))]
fn waiting(_: &str, _: &lanes::Held, _: &[lanes::Held], (): &Channels) -> (Value, Option<String>) {
    (json!([]), None)
}

/// *Start REF* on a banner or a problem block (#2802): the channel's own
/// write, naming its item, since the address is no item. The page's main
/// write there, as the mockup draws it.
#[cfg(since_1_11)]
fn start(source: &str, c: &crate::channels::Channel) -> Value {
    json!({
        "write_op": "source_action", "label": format!("Start {}", c.reference), "fields": [],
        "confirm": null, "primary": true, "values": { "id": crate::channels::START },
        "entity": format!("{source}:{}", c.key()),
    })
}

/// *Recover all N…* over `items`, transfers' entity ids (#2802): an action
/// that names its items (#2801), so the shell asks once with the count and
/// writes *Recover* to each item it names at the press.
#[cfg(since_1_11)]
fn recover_all(items: Vec<String>) -> Value {
    json!({
        "write_op": "source_action", "label": format!("Recover all {}…", items.len()), "fields": [],
        "confirm": "Each runs the step it waits at again and walks on from there.",
        "values": { "id": RECOVER }, "items": items,
    })
}

/// The banners over the yard's table in `scope` (#2802), the 1.11.0
/// build's alone: a `note` for each channel stopped in `channels` that a
/// transfer of `all` in scope waits on, in [`crate::channels::CHANNELS`]'
/// order, saying how many wait and where, with *Start REF* and *Recover all
/// N…* naming them. None where none waits on a stopped channel: a step that
/// uses no channel stops no transfer on one, so it never has a banner.
#[cfg(since_1_11)]
fn banners(
    source: &str,
    all: &[lanes::Held],
    scope: Option<&str>,
    channels: &Channels,
) -> Vec<Value> {
    channels
        .iter()
        .filter(|s| s.state == "stopped")
        .filter_map(|s| {
            let c = s.channel;
            let waiting: Vec<&lanes::Held> = all
                .iter()
                .filter(|t| t.state == "waiting" && t.waits_on == Some(c.reference))
                .filter(|t| scope.is_none_or(|lane| t.lane_key == lane))
                .collect();
            let n = waiting.len();
            if n == 0 {
                return None;
            }
            let at: Vec<&str> = c
                .steps
                .iter()
                .copied()
                .filter(|step| waiting.iter().any(|t| t.step_name == *step))
                .collect();
            let lane = c.lane().1;
            let who = if n == 1 {
                format!("1 transfer of the {lane} waits")
            } else {
                format!("{n} transfers of the {lane} wait")
            };
            let items = waiting
                .iter()
                .map(|t| format!("{source}:{}", t.key))
                .collect();
            Some(json!({
                "type": "note", "tone": "warn",
                "text": format!(
                    "{who} at {}: channel {} is stopped, so each one that reaches {} stops there too.",
                    at.join(" and "),
                    c.reference,
                    c.steps.join(" or ")
                ),
                "actions": [start(source, c), recover_all(items)],
            }))
        })
        .collect()
}

/// What the kept memory counts the page's views under, where the config says
/// `"kept_script": true` (#2942): a test reads it back with `kept:get`, to
/// see a step opened in *Step by step* ask nothing.
pub(crate) const PAGE_ASKS: &str = "page-asks";

/// The value of key `tab` that opens a transfer's *Trace* (#2792).
pub(crate) const TRACE_TAB: &str = "trace";

/// The trace entry `address` leads to (#2810): its `entry`, the place of the
/// entry in the trace a step's press names. `None` where it names none or
/// no place.
fn entry_of(address: &PageAddress) -> Option<usize> {
    #[cfg(since_1_16)]
    if let Some(step) = step_of(address) {
        return Some(step);
    }
    named_entry(address)
}

/// The `entry` `address` names, whatever its tab.
fn named_entry(address: &PageAddress) -> Option<usize> {
    address.state.get("entry")?.first()?.parse().ok()
}

/// The entry the step *Step by step* opens on a transfer's *Variables*, and
/// the folded *Changes* on its *Changes* (#2948),
/// names (spec #2939, #2942, from the 1.16.0 build on): the part of its
/// `step` before any `/`, read as an `entry` is, for the window that holds
/// it. `None` on any other tab.
#[cfg(since_1_16)]
fn step_of(address: &PageAddress) -> Option<usize> {
    let tab = address.state.get("tab").and_then(|tab| tab.first());
    // *Changes* (#2948) opens on the same step as *Variables*.
    if !matches!(
        tab.map(String::as_str),
        Some(crate::variables::TAB | crate::variables::CHANGES_TAB)
    ) {
        return None;
    }
    let step = address.state.get(crate::variables::PICK)?.first()?;
    step.split('/').next()?.parse().ok()
}

/// Which entries of its trace a transfer's address shows (#2861), at most
/// [`TIMELINE_ENTRIES`]. Every part of the page that is drawn from the trace
/// shows the same ones and says so: *Trace*, the steps bar, the messages and
/// the variables.
///
/// Up to the 1.13.0 build the first ones. From 1.14.0 on the newest, or those
/// from `from` on, which *Read the 500 before* names and *Read the newest*
/// leaves out; a window is always full,
/// so one that would run past the trace's end begins earlier. An address that
/// names an entry, or a message, outside of them shows the 500 it stands
/// among, counted from the trace's start: what a link leads to is shown
/// however long the trace has grown since, and a press from one message to
/// the next of the list leaves the list as it is.
pub(crate) struct Shown {
    /// The first one, and the one after the last, as places in the trace.
    pub(crate) first: usize,
    pub(crate) end: usize,
    total: usize,
    /// The messages they wrote, by place.
    #[cfg_attr(not(since_1_13), allow(dead_code))]
    pub(crate) places: Vec<usize>,
    /// What a link to a message carries of the address beside the message:
    /// the entry the reader chose, and the window where it is not the newest,
    /// so that the other tabs are where they left them. `None` where the page
    /// has no *Messages* tab to open, as one drawn from the record knobas
    /// kept ([`kept_tabs`]).
    #[cfg_attr(not(since_1_13), allow(dead_code))]
    pub(crate) messages: Option<Value>,
}

impl Shown {
    fn of(address: &PageAddress, found: Option<&lanes::Held>, trace: &[lanes::Entry]) -> Self {
        let total = trace.len();
        let newest = if cfg!(since_1_14) {
            total.saturating_sub(TIMELINE_ENTRIES)
        } else {
            0
        };
        let value = |key: &str| address.state.get(key)?.first();
        let mut first = value("from")
            .and_then(|from| from.parse().ok())
            .map_or(newest, |from: usize| from.min(newest));
        if let Some(at) = named(address, found, trace).filter(|at| *at < total)
            && !(first..first + TIMELINE_ENTRIES).contains(&at)
        {
            first = (at - at % TIMELINE_ENTRIES).min(newest);
        }
        let end = total.min(first + TIMELINE_ENTRIES);
        let mut stay = json!({});
        if cfg!(since_1_14) {
            if let Some(entry) = named_entry(address) {
                stay["entry"] = json!([entry.to_string()]);
            }
            if end < total {
                stay["from"] = json!([first.to_string()]);
            }
        }
        Self {
            first,
            end,
            total,
            places: wrote(found, &trace[first..end]),
            messages: Some(stay),
        }
    }

    /// The window as a block names it (`view::ViewWindow`); `None` where it
    /// is the whole trace, and before the 1.14.0 build.
    pub(crate) fn part(&self) -> Option<Value> {
        let part = cfg!(since_1_14) && self.end - self.first < self.total;
        part.then(|| json!({ "first": self.first, "last": self.end - 1, "total": self.total }))
    }

    /// Whether the trace's last entry is among them.
    pub(crate) fn to_the_end(&self) -> bool {
        self.end == self.total
    }

    /// The way to the [`TIMELINE_ENTRIES`] before them on tab `tab` (#2861),
    /// as a block's `earlier`; `None` where they begin at the trace's start.
    pub(crate) fn earlier(&self, tab: &str) -> Option<Value> {
        (self.first > 0).then(|| {
            let before = self.first.saturating_sub(TIMELINE_ENTRIES);
            json!({
                "label": format!("Read the {TIMELINE_ENTRIES} before"),
                "state": { "tab": [tab], "from": [before.to_string()] },
            })
        })
    }

    /// The way back to the newest on tab `tab` (#2861), as a block's
    /// `later`; `None` where they end at the trace's last entry.
    pub(crate) fn later(&self, tab: &str) -> Option<Value> {
        (self.part().is_some() && !self.to_the_end())
            .then(|| json!({ "label": "Read the newest", "state": { "tab": [tab] } }))
    }

    /// The view state that opens *Trace* at entry `at`, one of them, in this
    /// same window.
    pub(crate) fn opening(&self, at: usize) -> Value {
        let mut state = json!({ "tab": [TRACE_TAB], "entry": [at.to_string()] });
        if cfg!(since_1_14) && !self.to_the_end() {
            state["from"] = json!([self.first.to_string()]);
        }
        state
    }
}

/// The entry of `trace` that `address` leads to: where the message it picks
/// on *Messages* was written, else its `entry`.
fn named(
    address: &PageAddress,
    found: Option<&lanes::Held>,
    trace: &[lanes::Entry],
) -> Option<usize> {
    #[cfg(since_1_14)]
    if let Some(t) = found
        && address
            .state
            .get("tab")
            .is_some_and(|tab| tab == &[crate::messages::TAB])
        && let Some(key) = address
            .state
            .get(crate::messages::PICK)
            .and_then(|keys| keys.first())
    {
        return crate::messages::entry_of(key, &t.key, t.flow, trace);
    }
    let _ = (found, trace);
    entry_of(address)
}

/// The messages the steps `entries` head wrote, by place.
#[cfg(since_1_13)]
fn wrote(found: Option<&lanes::Held>, entries: &[lanes::Entry]) -> Vec<usize> {
    let Some(t) = found else {
        return Vec::new();
    };
    let heads = entries.iter().filter(|entry| entry.heading);
    heads
        .flat_map(|entry| crate::messages::written_at(t.flow, entry.step, entry.pass))
        .collect()
}
#[cfg(not(since_1_13))]
fn wrote(_: Option<&lanes::Held>, _: &[lanes::Entry]) -> Vec<usize> {
    Vec::new()
}

/// The form of *Recover with changes…* where `tab` opens it (#2882), from
/// the 1.16.0 build on ([`crate::recovery::view`]), or the note saying `t`
/// isn't waiting; `None` for another tab, where there is no trace, and in an
/// older build.
#[cfg(since_1_16)]
fn recovery(
    source: &str,
    tab: Option<&str>,
    t: &lanes::Held,
    trace: Option<&[lanes::Entry]>,
    held: bool,
    lines: usize,
) -> Option<Value> {
    (tab == Some(crate::recovery::TAB))
        .then(|| trace.map(|trace| crate::recovery::view(source, t, trace, held, lines)))
        .flatten()
}
#[cfg(not(since_1_16))]
fn recovery(
    _: &str,
    _: Option<&str>,
    _: &lanes::Held,
    _: Option<&[lanes::Entry]>,
    _: bool,
    _: usize,
) -> Option<Value> {
    None
}

/// Waiting transfer `t`'s *Problem* block `problem` with *Recover with
/// changes…* among its links (#2882), from the 1.16.0 build on, while the
/// yard holds it (`held`).
#[cfg(since_1_16)]
fn recover_with_changes(problem: &mut Value, t: &lanes::Held, held: bool) {
    if t.state != "waiting" || !held {
        return;
    }
    let link = crate::recovery::link(&t.key);
    match problem["links"].as_array_mut() {
        Some(links) => links.push(link),
        None => problem["links"] = json!([link]),
    }
}
#[cfg(not(since_1_16))]
fn recover_with_changes(_: &mut Value, _: &lanes::Held, _: bool) {}

/// A transfer's tabs (#2792), *Overview* and *Trace*, from the 1.13.0 build
/// on *Messages* (`tab=messages`, #2842), and from the 1.14.0 build on
/// *Variables* (`tab=variables`, #2862) and *Diagram* (`tab=diagram`,
/// #2866), from the 1.16.0 build on *Changes* (`tab=changes`, #2948), and no other: a tab a later slice
/// brings is not drawn before it opens something.
fn transfer_tabs() -> Value {
    let mut tabs = json!([
        { "name": "Overview", "key": "tab", "value": null },
        { "name": "Trace", "key": "tab", "value": TRACE_TAB },
    ]);
    #[cfg(since_1_13)]
    if let Some(all) = tabs.as_array_mut() {
        all.push(json!({ "name": "Messages", "key": "tab", "value": crate::messages::TAB }));
    }
    #[cfg(since_1_14)]
    if let Some(all) = tabs.as_array_mut() {
        all.push(json!({ "name": "Variables", "key": "tab", "value": crate::variables::TAB }));
        // The folded *Changes* (spec #2939, #2948), from the 1.16.0 build on.
        #[cfg(since_1_16)]
        all.push(
            json!({ "name": "Changes", "key": "tab", "value": crate::variables::CHANGES_TAB }),
        );
        all.push(json!({ "name": "Diagram", "key": "tab", "value": crate::pictures::TAB }));
    }
    tabs
}

/// The tabs of a transfer drawn from the record knobas kept (#2808):
/// [`transfer_tabs`] without *Messages* (story 2, #2869), which would open on
/// nothing, and *Variables* (#2862) and *Changes* (#2948), whose values open
/// those messages.
#[cfg_attr(not(since_1_11), allow(dead_code))]
fn kept_tabs() -> Value {
    let mut tabs = transfer_tabs();
    if let Some(all) = tabs.as_array_mut() {
        all.retain(|tab| {
            !["messages", "variables", "changes"]
                .iter()
                .any(|gone| tab["value"] == *gone)
        });
    }
    tabs
}

/// A transfer's *Messages* tab (#2842), from the 1.13.0 build on: the
/// messages it wrote, as a file list. Nothing in an older build.
#[cfg(since_1_13)]
fn messages_tab(t: &lanes::Held, shown: &Shown) -> Option<Value> {
    Some(crate::messages::file_list(
        &t.key,
        t.flow,
        flow_steps(t),
        t.state == "failed",
        shown,
    ))
}
#[cfg(not(since_1_13))]
fn messages_tab(_: &lanes::Held, _: &Shown) -> Option<Value> {
    None
}

/// A transfer's *Variables* tab (#2862), from the 1.14.0 build on: what
/// `trace` wrote, as a *values by step* block drawn as `view`, opening on
/// `entry`, and from the 1.17.0 build on with the ways to the window before
/// and back to the newest where `shown` is a part (#2959). Nothing in an
/// older build.
#[cfg(since_1_14)]
fn variables_tab(
    view: &str,
    t: &lanes::Held,
    trace: &[lanes::Entry],
    entry: Option<usize>,
    shown: &Shown,
) -> Option<Value> {
    let about = lanes::about(&t.key).filter(|_| !trace.is_empty())?;
    #[cfg_attr(not(since_1_16), allow(unused_mut))]
    let mut block = crate::variables::values_by_step(view, &t.key, &about, trace, entry, shown);
    // What each step called, and its lines (#2945).
    #[cfg(since_1_16)]
    crate::variables::hand_calls(&mut block, trace, (t.lane_key, t.lane));
    // The ways to the window before and back to the newest, on the tab the
    // block is drawn on (#2959).
    #[cfg(since_1_17)]
    {
        let tab = if view == "changes" {
            crate::variables::CHANGES_TAB
        } else {
            crate::variables::TAB
        };
        if let Some(earlier) = shown.earlier(tab) {
            block["earlier"] = earlier;
        }
        if let Some(later) = shown.later(tab) {
            block["later"] = later;
        }
    }
    Some(block)
}
#[cfg(not(since_1_14))]
fn variables_tab(
    _: &str,
    _: &lanes::Held,
    _: &[lanes::Entry],
    _: Option<usize>,
    _: &Shown,
) -> Option<Value> {
    None
}

/// A transfer's *Diagram* tab where `tab` opens it (#2866), from the 1.14.0
/// build on: its flow's picture with the steps of `trace` marked, and
/// nothing where there is no trace, on a draw from the mirror. `None` for
/// another tab, and in an older build.
#[cfg(since_1_14)]
fn diagram_tab(
    tab: Option<&str>,
    t: &lanes::Held,
    trace: Option<&[lanes::Entry]>,
) -> Option<Vec<Value>> {
    (tab == Some(crate::pictures::TAB))
        .then(|| trace.map_or_else(Vec::new, |trace| crate::pictures::diagram(t.flow, trace)))
}
#[cfg(not(since_1_14))]
fn diagram_tab(_: Option<&str>, _: &lanes::Held, _: Option<&[lanes::Entry]>) -> Option<Vec<Value>> {
    None
}

/// `t`'s picture as a dialog, *Model* (spec #2939, #2949), on every tab
/// from the 1.16.0 build on, after the head and its steps bar. `None` in an
/// older build.
#[cfg(since_1_14)]
fn model_dialog(t: &lanes::Held, trace: &[lanes::Entry]) -> Option<Value> {
    crate::pictures::model(&t.key, t.flow, trace)
}
#[cfg(not(since_1_14))]
fn model_dialog(_: &lanes::Held, _: &[lanes::Entry]) -> Option<Value> {
    None
}

/// The names of the steps of `t`'s flow.
#[cfg(since_1_13)]
fn flow_steps(t: &lanes::Held) -> &'static [&'static str] {
    lanes::FLOWS
        .iter()
        .find(|(flow, _)| *flow == t.flow)
        .map_or(&[][..], |(_, steps)| *steps)
}

/// *Overview*'s short list of `t`'s messages (#2847), after its facts, from
/// the 1.13.0 build on: each row opens the *Messages* tab with it picked.
#[cfg(since_1_13)]
fn short_messages(t: &lanes::Held, shown: &Shown) -> Option<Value> {
    Some(crate::messages::short_list(
        &t.key,
        t.flow,
        flow_steps(t),
        t.state == "failed",
        shown,
    ))
}
#[cfg(not(since_1_13))]
fn short_messages(_: &lanes::Held, _: &Shown) -> Option<Value> {
    None
}

/// `t`'s *Problem* block `problem` with its links (#2847), from the 1.13.0
/// build on: the message its step read and the answer it got.
#[cfg(since_1_13)]
fn linked(problem: &mut Value, t: &lanes::Held, shown: &Shown) {
    let Some(stay) = &shown.messages else { return };
    let links = crate::messages::links(&t.key, t.step, stay);
    if !links.is_empty() {
        problem["links"] = json!(links);
    }
}
#[cfg(not(since_1_13))]
fn linked(_: &mut Value, _: &lanes::Held, _: &Shown) {}

/// The chips of a trace entry `entry` of `t` (#2847), from the 1.13.0 build
/// on: a heading names the messages its step wrote. From the 1.14.0 build on
/// an entry's changes name them ([`changes`]), so a chip is left for one that
/// changed nothing: a step walked again after a *Restart…* (#2860).
#[cfg(since_1_13)]
fn message_chips(entry: &lanes::Entry, t: &lanes::Held, shown: &Shown) -> Vec<Value> {
    let Some(stay) = shown.messages.as_ref().filter(|_| entry.heading) else {
        return Vec::new();
    };
    #[cfg_attr(not(since_1_14), allow(unused_mut))]
    let mut places = crate::messages::written_at(t.flow, entry.step, entry.pass);
    #[cfg(since_1_14)]
    places.retain(|place| {
        let message = Some(crate::variables::Value::Message(*place));
        entry.changes.iter().all(|change| change.after != message)
    });
    crate::messages::chips(&t.key, places, stay)
}
#[cfg(not(since_1_13))]
fn message_chips(_: &lanes::Entry, _: &lanes::Held, _: &Shown) -> Vec<Value> {
    Vec::new()
}

/// What trace entry `entry` of `t` changed (#2860), from the 1.14.0 build
/// on, as a *Timeline* entry's `changes`.
#[cfg(since_1_14)]
fn changes(entry: &lanes::Entry, t: &lanes::Held, shown: &Shown) -> Vec<Value> {
    let held =
        |value: &crate::variables::Value| crate::variables::held(&t.key, t.flow, value, shown);
    let each = entry.changes.iter().map(|change| {
        let mut one = crate::variables::named(change.name, change.local);
        if let Some(before) = &change.before {
            one["before"] = held(before);
        }
        if let Some(after) = &change.after {
            one["after"] = held(after);
        }
        one
    });
    each.collect()
}
#[cfg(not(since_1_14))]
fn changes(_: &lanes::Entry, _: &lanes::Held, _: &Shown) -> Vec<Value> {
    Vec::new()
}

/// A transfer's steps bar from the 1.14.0 build on (#2865): a segment for
/// each step the entries `shown` fall in, in trace order, and one for a loop's
/// passes however many, named by its steps, with a tick for each (`B03`,
/// [`crate::variables::spans`]). A step and a pass before the last passed, one
/// that failed and was walked again or skipped too, since it got past; the
/// last takes the tone of how the trace ends after it, or `info` while it
/// runs. A press opens *Trace* at the step's, or the pass', first entry shown.
#[cfg(since_1_14)]
fn steps(trace: &[lanes::Entry], t: &lanes::Held, shown: &Shown) -> Value {
    let course = lanes::Course::of(t.flow);
    let (names, repeats) = course.map_or((&[][..], None), |course| (course.steps, course.repeats));
    let last = shown.end.saturating_sub(1);
    let spans = if trace.is_empty() {
        Vec::new()
    } else {
        crate::variables::spans(trace, (shown.first, last))
    };
    let ends = match lanes::ends(trace) {
        Some(end) => end.text.clone(),
        None => "Running".to_owned(),
    };
    // What the trace's last span says besides its place: how it ended.
    let tip = |place: String, span: &crate::variables::Span| {
        if span.last + 1 == trace.len() {
            format!("{place}. {ends}")
        } else {
            place
        }
    };
    let mut steps: Vec<Value> = Vec::new();
    for loops in spans.chunk_by(|a, b| a.pass.is_some() && b.pass.is_some()) {
        let (first, end) = (&loops[0], &loops[loops.len() - 1]);
        let state = shown.opening(first.first);
        steps.push(match first.pass {
            None => {
                let place = format!("{}, step {} of {}", first.label, first.step, names.len());
                json!({ "name": first.label, "tone": first.tone, "tip": tip(place, first), "state": state })
            }
            Some(_) => {
                let (from, to) = repeats.map_or((1, 1), |(from, to, _)| (from, to));
                let name = format!("{} to {}", names[from - 1], names[to - 1]);
                let line = crate::variables::loop_line(t.flow).filter(|_| cfg!(since_1_17));
                let place = format!("{name}, steps {from} to {to} of {}", names.len());
                let passes: Vec<Value> = loops
                    .iter()
                    .map(|span| {
                        let pass = format!("pass {}", span.pass.unwrap_or(1));
                        let mut tick = json!({
                            "label": span.label, "tone": span.tone, "tip": tip(pass, span),
                            "state": shown.opening(span.first),
                        });
                        // A Tally's box is only its number (#2962): from
                        // 1.16.0 its tick is left unnamed and hands it.
                        // knobas says *pass 6* itself, so its tip says only
                        // how the run ended, on the last.
                        if cfg!(since_1_16) && t.flow == lanes::TALLY {
                            tick["number"] = tick["label"].take();
                            let tick_ = tick.as_object_mut().expect("a tick");
                            tick_.remove("label");
                            tick_.remove("tip");
                            if span.last + 1 == trace.len() {
                                tick["tip"] = json!(ends.as_str());
                            }
                        }
                        tick
                    })
                    .collect();
                let mut step = json!({
                    "name": name, "tone": end.tone, "tip": tip(place, end), "state": state,
                    "passes": passes,
                });
                if let Some(line) = line {
                    step["loop"] = json!(line);
                }
                step
            }
        });
        // From 1.17.0 a loop says what it runs over (#2976): `Lash`, a loop
        // of one pass, hands that pass, and `Seal`, which found nothing,
        // none, so the bar says `×1` and `×0` as *Step by step* does.
        if cfg!(since_1_17)
            && first.pass.is_none()
            && let Some(line) = crate::variables::loop_line(&first.label)
        {
            let step = steps.last_mut().expect("the step just pushed");
            step["loop"] = json!(line);
            if first.label == "Lash" {
                step["passes"] = json!([{ "label": "gang 1", "tone": first.tone, "state": state }]);
            }
        }
    }
    let mut block = json!({ "type": "steps", "steps": steps });
    if let Some(part) = shown.part() {
        block["window"] = part;
    }
    block
}

/// The steps bar `bar` as the transfer's tab `tab` draws it (#2976, the
/// 1.17.0 build): on *Changes* each step and pass opens that tab at itself,
/// its `step` the value *Changes* picks it by, so knobas marks the one the
/// address stands on there; on every other tab, as [`steps`] made it.
#[cfg(since_1_17)]
fn on_changes(mut bar: Value, tab: Option<&str>, t: &lanes::Held, trace: &[lanes::Entry]) -> Value {
    if tab != Some(crate::variables::CHANGES_TAB) {
        return bar;
    }
    let entry = |state: &Value| {
        state["entry"][0]
            .as_str()
            .and_then(|at| at.parse::<usize>().ok())
    };
    let at = |step: String| json!({ "tab": [crate::variables::CHANGES_TAB], "step": [step] });
    for step in bar
        .get_mut("steps")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let Some(opened) =
            entry(&step["state"]).and_then(|at| crate::variables::opened(t.flow, trace, at))
        else {
            continue;
        };
        step["state"] = at(opened.first.to_string());
        let several = opened
            .looped
            .as_ref()
            .is_some_and(|(_, passes)| *passes > 1);
        // `get_mut`, not an index: indexing a step without passes would give it `"passes": null`.
        let passes = step.get_mut("passes").and_then(Value::as_array_mut);
        for pass in passes.into_iter().flatten() {
            let Some(first) = entry(&pass["state"]) else {
                continue;
            };
            pass["state"] = at(if several {
                format!("{}/{first}", opened.first)
            } else {
                opened.first.to_string()
            });
        }
    }
    bar
}
#[cfg(not(since_1_17))]
fn on_changes(bar: Value, _: Option<&str>, _: &lanes::Held, _: &[lanes::Entry]) -> Value {
    bar
}

/// A transfer's steps bar up to the 1.13.0 build (#2792): a segment for each
/// step its trace
/// reached, in trace order (a step a resume or a retry walks again is
/// reached again), and no tail of steps to come. Each before the last
/// passed; the last takes the tone of how the trace ends after it (failed,
/// waiting, paused, done), or `info` while it runs. A press opens *Trace*
/// at the step's entry, `entry` being its index in the trace.
#[cfg(not(since_1_14))]
fn steps(trace: &[lanes::Entry], _: &lanes::Held, _: &Shown) -> Value {
    let headings: Vec<(usize, &lanes::Entry)> = trace
        .iter()
        .enumerate()
        .filter(|(_, e)| e.heading)
        .collect();
    let last = headings.last().map(|(at, _)| *at);
    let ends = lanes::ends(trace);
    let steps: Vec<Value> = headings
        .iter()
        .map(|(at, entry)| {
            let place = format!("{}, {}", entry.step_name, entry.text.to_lowercase());
            let (tone, tip) = match ends {
                _ if Some(*at) != last => ("ok", place),
                Some(end) => (end.tone, format!("{place}. {}", end.text)),
                None => ("info", format!("{place}. Running")),
            };
            json!({
                "name": entry.step_name, "tone": tone, "tip": tip,
                "state": { "tab": [TRACE_TAB], "entry": [at.to_string()] },
            })
        })
        .collect();
    json!({ "type": "steps", "steps": steps })
}

/// A transfer's trace as a *Timeline* (#2794): an entry each, its instant
/// to the millisecond, its tone, a step's start as a heading, the step as
/// its label and what happened as its text. Where `t` failed or waits, that
/// entry carries a chip of its lane, which opens the yard's table scoped to
/// the lane, the other transfers that stopped beside it. From the 1.13.0
/// build on, a step's heading carries a chip for each message the step
/// wrote, which opens it (#2847), and from the 1.14.0 build on each entry
/// names what it changed (#2860). Those `shown` of a longer trace, with how
/// many there are, where they begin and the way to the ones before (#2861).
/// It leads to `entry` (#2810), its place in the trace, where that is an
/// entry it sends.
fn timeline(trace: &[lanes::Entry], t: &lanes::Held, entry: Option<usize>, shown: &Shown) -> Value {
    let entries: Vec<Value> = trace[shown.first..shown.end]
        .iter()
        .map(|entry| {
            let mut one = json!({
                "at": lanes::spelled_ms(entry.at_ms), "tone": entry.tone,
                "label": entry.step_name, "text": entry.text,
            });
            if entry.heading {
                one["heading"] = json!(true);
            }
            let mut chips = message_chips(entry, t, shown);
            if entry.told == lanes::Told::Rested && matches!(entry.tone, "err" | "warn") {
                chips.push(
                    json!({ "label": t.lane, "path": "", "state": { "scope": [t.lane_key] } }),
                );
            }
            if !chips.is_empty() {
                one["chips"] = json!(chips);
            }
            let changes = changes(entry, t, shown);
            if !changes.is_empty() {
                one["changes"] = json!(changes);
            }
            one
        })
        .collect();
    let mut block = json!({ "type": "timeline", "entries": entries });
    if trace.len() > TIMELINE_ENTRIES {
        block["total"] = json!(trace.len());
    }
    if shown.part().is_some() {
        block["start"] = json!(shown.first);
    }
    if let Some(earlier) = shown.earlier(TRACE_TAB) {
        block["earlier"] = earlier;
    }
    if let Some(later) = shown.later(TRACE_TAB) {
        block["later"] = later;
    }
    if let Some(at) = entry.filter(|at| (shown.first..shown.end).contains(at)) {
        block["focus"] = json!(at - shown.first);
    }
    block
}

/// A transfer's toolbar on its own address (#2795): the writes its state
/// allows and no other, its row's first, then *Skip the step…* (a waiting
/// or failed one), *Abort…* (one that has not ended, or failed),
/// *Restart…* (a done or aborted one, #2813) and *Delete…* (any). The four
/// ask in a sentence that says what will not happen afterwards; *Abort…*
/// and *Delete…* are drawn as a danger. Each names the transfer, since
/// the address is no item, and none is bulk-able.
/// Which states allow which write is [`ACTS`]'. One the yard no longer
/// `held` draws them all disabled with the reason ([`let_go`]).
fn toolbar(source: &str, t: &lanes::Held, held: bool) -> Value {
    let mut actions = head_actions(source, t);
    let (key, step) = (&t.key, t.step_name);
    let ask = |label: &str, id: &str, confirm: String, danger: bool| {
        json!({
            "write_op": "source_action", "label": label, "fields": [], "confirm": confirm,
            "danger": danger, "values": { "id": id }, "entity": format!("{source}:{key}"),
        })
    };
    let mut more = Vec::new();
    if allows(RECOVER, t.state) {
        more.push(recover(source, t));
    }
    if allows(SKIP, t.state) {
        let next =
            lanes::step_after(t).map_or_else(|| "its end".to_owned(), |next| next.to_owned());
        more.push(ask(
            "Skip the step…",
            SKIP,
            format!(
                "Skip {step} of {key}? It goes on at {next} as if {step} had worked. What {step} would have done does not happen."
            ),
            false,
        ));
    }
    if allows(ABORT, t.state) {
        more.push(ask(
            "Abort…",
            ABORT,
            format!(
                "Abort {key}? It ends where it stands, at {step}. No step after it happens, and it can't be recovered afterwards, only restarted from its first step."
            ),
            true,
        ));
    }
    if allows(RESTART, t.state) {
        let first = lanes::first_step(t);
        more.push(ask(
            "Restart…",
            RESTART,
            format!(
                "Restart {key}? It runs again from its first step, {first}, and each step it already ran runs once more. Nothing it did before is undone."
            ),
            false,
        ));
    }
    if allows(DELETE, t.state) {
        more.push(ask(
            "Delete…",
            DELETE,
            format!(
                "Delete {key}? The yard aborts it if it still runs and deletes it with its trace. It can't be undone: nothing finds it afterwards, in the yard or in knobas."
            ),
            true,
        ));
    }
    if let Some(all) = actions.as_array_mut() {
        all.extend(more);
    }
    if held { actions } else { let_go(actions, key) }
}

/// *Recover* on waiting transfer `t`'s own address (#2802): runs the step it
/// waits at again and walks on, asking nothing, as the mockup's.
fn recover(source: &str, t: &lanes::Held) -> Value {
    json!({
        "write_op": "source_action", "label": "Recover", "fields": [], "confirm": null,
        "values": { "id": RECOVER }, "entity": format!("{source}:{}", t.key),
    })
}

/// A transfer's row actions on its own address: each naming the transfer,
/// since the address is no item, and none bulk-able: only a row's action is
/// (battery clause 35).
fn head_actions(source: &str, t: &lanes::Held) -> Value {
    let mut actions = row_actions(t);
    if let Some(all) = actions.as_array_mut() {
        for action in all {
            action["entity"] = json!(format!("{source}:{}", t.key));
            if let Some(fields) = action.as_object_mut() {
                fields.remove("bulk");
            }
        }
    }
    actions
}

/// A path the fixture does not know: its own answer, naming it and, as a
/// fact per key, the view state it was handed.
fn unknown(address: &PageAddress) -> Value {
    let path = &address.path;
    let facts: Vec<Value> = address
        .state
        .iter()
        .map(|(key, values)| json!({ "label": key, "value": values.join(", "), "tone": null }))
        .collect();
    page(vec![
        json!({
            "type": "page_head", "crumbs": [{ "name": path, "path": null }], "title": "No such place",
            "chip": null, "tone": null, "sub": format!("The yard has nothing at \"{path}\"."),
            "facts": facts, "actions": [],
        }),
        json!({ "type": "text", "markdown": false, "text": "Go back to the yard to see its lanes." }),
    ])
}
