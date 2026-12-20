# Bringing a page

A custom role may bring a page: a section of knobas' nav that your adapter composes from blocks and knobas draws ([ADR-0066](../adr/0066-a-custom-role-may-have-a-page-which-its-adapter-composes-from-blocks.md)). Every source of your adapter that fills the role fills the page, each a top row of its rail. You answer reads with data. You never draw.

Read this page when your items have a place of their own that no built-in surface fits: the processes of an integration server, the transfers of a yard. It needs `knobas:adapter@1.9.0` and the SDK at 1.9.0. An adapter with no page needs none of this, and [quickstart.md](quickstart.md) is all it follows.

The worked example is knobas' own fixture component, `crates/knobas-wasm-fixture`: its custom role `wasm-fixture:survey-desk` brings the page *Survey desk*, a yard of transfers in three lanes (`src/family/pages.rs`, `src/lanes.rs`). Every example below is its, shortened.

## What you cannot do

- **Ship markup, style or script.** Every string you write is text, which knobas interpolates and never renders as markup; a text block you mark `markdown` is drawn by knobas' Markdown component, which builds no markup from it. A size is a typed number, never a CSS length. There is no frame to load a page of your own into.
- **Name a key.** The keys are knobas': `↑` `↓` and `Enter` in a table, `J` and `K` between rows' addresses, `/` to the search, `R` and `⌘R` to read now, `L` to pause, `Esc` back. On a tab whose view draws [*Step by step*](#its-views), or a block fixed to *Changes*, `J` and `K` (and `↓` and `↑`) open the next and the previous row, a step or a pass, and stop at the ends; `⇧J` and `⇧K` then walk the list the page was opened from, keeping the tab, as `J` and `K` do on every other tab ([the ruling of 2026-12-13](../decisions/2026-12-13-j-and-k-walk-the-steps.md)). `M` opens a [picture marked `dialog`](#the-picture-as-a-dialog), and while it is open its keys win: `J` and `K` walk its marks, `Enter` goes to the picked one, `+`, `-` and `0` zoom its drawing, `Esc` closes it. No block carries a shortcut, and `pick` names only the key that holds the open step.
- **Read the reader's settings.** Whether the page's nav entry is hidden, the pace a reader chose, which view of a [values by step](#values-by-step) block they picked and the switches of *Step by step* and *Changes*, whether a source counts on the nav, *Ask before every write*, how long finished items are kept: knobas keeps each and your adapter never sees it.
- **Keep the view state.** The pills, the search, the range, the open tab and the scope are knobas', held in the address and handed to each read. Keep nothing of them between two calls.

## The declaration

A claim of your own custom role carries `page` ([descriptor.md](reference/descriptor.md#a-custom-roles-page)):

```json
{"role": "wasm-fixture:survey-desk", "reads": [],
 "page": {"name": "Survey desk", "state_keys": ["tab", "state", "q", "range", "scope"],
          "pace": "5s", "draws": ["transfer"]}}
```

| Key | What it is |
|---|---|
| `name` | what the nav entry says, at most 32 characters |
| `state_keys` | the keys of the page's view state, at most 16, each 1 to 32 of `a-z`, `0-9`, `-`, `_`. A key you leave out never reaches you, even when an address names it |
| `pace` | how often knobas reads the page again while it is shown: `"2s"`, `"5s"`, `"15s"` (the default), `"1m"`, or `"press"` |
| `draws` | the kinds whose mirrored records draw the page before the source answers |

In Rust: `RoleClaim::new("wasm-fixture:survey-desk", []).with_page_state_keys("Survey desk", &["tab", ..]).with_page_pace(Pace::FiveSeconds).with_page_draws(&["transfer"])`.

## Addresses and view state

An address is the page (your custom role), the source, a path you own, and the view state. knobas writes it in the window's address as `#/wasm-fixture.survey-desk/<source>/<path>?tab=lanes`, keeps it in history, and hands you its JSON:

```json
{"page": "wasm-fixture:survey-desk", "path": "transfer/reefer-89806319", "state": {"state": ["failed", "waiting"]}}
```

- The empty path is the page's first address, which the nav entry opens.
- A path you do not know is still yours to answer: a page head saying so, never none.
- `state` holds only your `state_keys`, each value non-empty and at most 256 characters, a key's values sorted and named once. Read a key's values as a set.
- A tab, a pill, a rail row and a count each change the address and read it. A press that needs nothing new from the source, such as picking a row, reads nothing.

## Reads and draws

Eight exports, each optional, each answering none by default in the SDK's `Adapter` ([interface.md](reference/interface.md#interface-page-views-exported-optional-since-190)):

| Export | SDK | Reads the source? | What it answers |
|---|---|---|---|
| `page-views.page-view` | `page_view(&self, &PageAddress)` | yes | the view of one address |
| `page-views.page-rail` | `page_rail(&self, page)` | yes | the source's rows of the rail |
| `page-views.page-older` | `page_older(&self, &PageAddress, table, before, count)` | yes | a table's rows past what the mirror keeps, as `SyncItem`s |
| `page-views.page-rows` | `page_rows(&self, &PageAddress, table, &[String])` | yes | a table's rows by key, whatever the view state narrows |
| `page-draws.page-draw` | `page_draw(&self, &PageAddress, &[PageRecord])` | no | the view of an address from mirrored records |
| `page-draws.rail-draw` | `rail_draw(&self, page, &[PageRecord])` | no | the rail from mirrored records |
| `rail-counts.rail-draw-with-counts` (1.12.0) | `rail_draw_with_counts(&self, page, &[PageRecord], &[RecordCount])` | no | the rail from mirrored records and the mirror's counts; defaults to `rail_draw` |
| `page-counts.page-draw-with-counts` (1.20.0) | `page_draw_with_counts(&self, &PageAddress, &[PageRecord], &[RecordCount])` | no | a list address's view from mirrored records and the mirror's counts; defaults to `page_draw` |

The two draws are what a page opens with. An address is drawn from the mirror first, from the records of your `draws` kinds (newest first, at most 1,000 of each kind, each `{"id", "kind", "payload"}` as your sync emitted it), and says it is as of the last sync; then `page-view` lands over it. Each kind is capped on its own, so a kind of few items, such as the scenarios a busy server's processes run under, is handed whole however many newer processes there are. Past 1,000 of a kind you hold its newest, not every one, so the rail is handed counts beside them (1.12.0, below). An address that shows an item is handed that item, its parent and its children first, and none of the item's own kind besides them ([Items handed beside an address](#items-handed-beside-an-address)). A draw is a pure call: no HTTP, no kept memory, the docs projection's deadline. Draw with the same blocks and the same code as `page-view`, so that where nothing changed the source's answer lands on the same picture and nothing moves. Answer none for an address the records cannot draw, such as an item the mirror does not hold; the page then waits for the source.

The rail drawn from the mirror is handed the mirror's counts beside the records (1.12.0, `rail-draw-with-counts`, #2826): each `{"kind", "parent", "tone", "count"}`, how many live items of a kind your page `draws` name that parent and draw their state chip in that tone, over every such item the mirror holds, not only the 1,000 newest. `parent` is the parent's entity id (`yard:lane-reefer`), its key read as your kind's `parent` declares it ([descriptor.md](reference/descriptor.md)), the last of a chain; `tone` is the chip's tone as your `state` map draws it, with the reader's own tone for a word over it, as the nav counts it ([The counts](#the-counts)). Either is left out for items that name no parent key or draw no tone, and a parent and tone no item stands in has no count. Count your rail from them, and draw its rows as `rail-draw` does. They say tones, not state words: a rail column that keeps two words of one tone apart can't be counted from them, so count that column from the records, as `rail-draw` does. Where the reader gave a word another tone, the counts follow the reader, so the drawn column can differ from what your `page-rail` answers until it lands. Handed the counts of exactly the records it is handed, it must draw what `rail-draw` draws (battery clause 42). knobas asks it in place of `rail-draw`, and asks `rail-draw` of a component built against 1.11.0 or earlier.

A list is handed the same counts (1.20.0, `page-draw-with-counts`, #3060), so its pills can be counted on a real mirror. A list here is any address that names no item: the page's own, a group's, a lane's scope. Without the counts, a page whose kind has 1,000 items or more draws its pills from the newest 1,000 and they jump when the read lands. Count a pill from the counts where they say what it counts, a parent and a tone. Where the view state narrows further, by a search, a time range or two state words of one tone, count that pill from the records as `page-draw` does. An address that names an item is asked `page-draw` and handed no counts: it draws no pills, and knobas reads no counts for it. Handed the counts of exactly the records it is handed, your list must draw what `page-draw` draws (battery clause 55). knobas reads the counts once for the rail and the list when it draws both at the same moment, as a page's first paint does. It asks `page-draw` of a component built against 1.19.0 or earlier.

knobas holds the last answer of each address it read, by its address and view state, and draws that instead of the mirror where it is newer than the last change to what the address draws: for an address that shows an item, that item, its children of the kinds in `with` and the items `beside` names; for any other, any item of the source. A sync that only sees what the mirror already holds changes nothing ([ADR-0042](../adr/0042-a-page-shows-what-knobas-last-read-and-reads-the-source-behind-it.md)).

### The zone a view's times are said in

knobas says an instant in the reader's clock. Your server writes its logs in its own, so a head that says *Started 14:19:58* can stand over a first entry at *15:19:58*. From 1.21.0 (#3002) a view names its zone once, beside its sections, and every instant of it is said there:

```json
{"zone": "UTC", "sections": [], "actions": []}
```

- **What it holds**: `UTC`, or a place of the IANA database by its name, `Europe/Berlin`. No offset (`+02:00`, `Etc/GMT+2`) and no abbreviation (`CET`): neither names a place whose summer time is kept. Clause 57 fails any other name (`SourceView::check_zone()`), and a name the reader's web view can't resolve reads as none.
- **What follows it**: each clock time and day knobas words from an instant of the view. That is a timeline's entries, a table's `instant` cells at either grain, the hover text of a cell said from a start and of a `span`, *Clock times* on *Step by step* and *Changes*, the value dialog's times and a call tree's quiet instants, and the rows a later read brings into the view. Days turn at that zone's midnight, *yesterday* too.
- **What doesn't**: a length has no zone, and a fact's and a text's words are yours, so write them in the same zone.
- **What the reader sees**: where the zone has another name than theirs, *Times in UTC* beside the *Live* control, on every tab, and both clocks on hover, `14:19:58.330 UTC · 15:19:58.330 here`. An item's detail has no such control, so there only the hover says it. Where the two are one, nothing is added.
- **Name it in your draws too**: `page_draw` and `page_draw_with_counts` answer a view as a read does. One that names no zone says the reader's clock until your answer lands, and then every time on the page changes.

A view that names none is said in the reader's clock, as before. knobas drops `zone` from a component built against 1.20.0 or earlier. The fixture names the one its config's `"zone"` holds (`family/pages.rs`, `zoned`).

## The rail

The rail stacks every source that fills the role, each a top row knobas names. Your `page-rail` answers only your own source's rows, and is never told of the others:

```json
{"rows": [{"key": "lanes", "label": "Lanes", "tone": "err", "path": "", "state": {"tab": ["lanes"]}, "folded": false,
           "counts": [{"tone": "info", "count": 3, "title": "3 running transfers in the yard", "path": "", "state": {"state": ["running"]}}],
           "rows": [{"key": "reefer", "label": "Reefer lane", "tone": "info", "path": "", "state": {"scope": ["reefer"]},
                     "entity": "yard:lane-reefer"}]}],
 "counts": [{"tone": "info", "count": 3, "title": "3 running transfers in the yard", "path": "", "state": {"state": ["running"]}}]}
```

- A row is a scope: its `path` and `state` are the address it opens. The row whose address the page stands on is drawn picked, so name the scope as a key of your view state and narrow the view's table by it.
- `rows` fold under their parent; `folded` starts the fold shut; knobas remembers the reader's folds by `key`. A press on a row that has rows under it, or on a source's top row, opens its address and toggles its fold: a first press on an open row folds it, the next unfolds it, and the page stays on the row. The chevron folds without opening the address. A press on a count, on a row with nothing under it, or with Ctrl, ⌘, ⇧ or ⌥ held folds nothing. A shut top row is a source knobas reads nothing of until it is opened again.
- `counts`, up to three, are bubbles in fixed columns by their place in the list. Keep a column's tone the same down the rail and give a zero rather than leave one out. knobas sums nothing, but for [a count the reader can clear](#a-count-the-reader-can-clear): a group's counts are yours. The rail's own `counts` are the source's top row's.
- `entity` names the item a row is a scope of. Where that item is the parent of a kind that expires, the row's menu offers *Keep finished…*.
- knobas draws at most 7 levels and 500 rows a source.

### A count the reader can clear

On a busy server the failed items of a scope are hundreds, the same yesterday and today, and a new one changes nothing the reader could see. A count may say which items it counts (1.21.0, #3020), so that the reader can mark them as read:

```json
{"tone": "err", "count": 930, "title": "930 aborted processes in Order intake",
 "path": "", "state": {"scope": ["order-intake"], "state": ["aborted"]},
 "unread": {"kind": "transfer", "tone": "err"}}
```

- `kind` is one of your page's `draws`, and `tone` one that kind declares in its own [`unread`](reference/descriptor.md#items-that-can-be-read).
- knobas then draws how many of those items are unread in place of your `count`, and says both in the title, its own first: *3 new, 930 aborted processes in Order intake*. So begin the title with your number. With nothing unread it draws no bubble, and the column stays.
- It counts them in the mirror, so the number follows the sync and not your `page-rail`. On a row with an `entity` it counts the items whose parent that is, as the mirror's counts name it. A row without one sums the rows under it, and the rail's own `counts` count your whole source.
- Keep sending `count` and `title` as you do. knobas draws them as they are for a count whose kind or tone is not declared, and where it can't count a row: one with no `entity` and no row under it that has one.

Leave `unread` off a count the reader cannot clear, such as running items. The battery's clause 58 holds the rest.

## The blocks

A view is sections of blocks from the one vocabulary ([`view::Block`](../../crates/knobas-source/src/view.rs), tagged on `type`), the blocks of an item's detail included. A page's first block is its page head. These are the blocks made for a page.

A `tone`, in whichever block, is one of `ok` (good, or done), `warn` (needs a look), `err` (failed), `info` (in motion, or open) and `muted` (over, and of no further interest). The blocks' types are in the SDK, `knobas_adapter_sdk::spi::view`, and say which fields may be left out. A view that lacks any other does not parse, so its whole read fails, while knobas drops a field it does not know and says nothing. A [unit test](#what-knobas-checks) that reads your JSON into those types finds the first.

### Page head

```json
{"type": "page_head", "crumbs": [{"name": "Reefer lane", "path": "lane/reefer"}], "title": "Yard",
 "chip": "failed", "tone": "err", "sub": "39 transfers in 3 lanes over the last 30 minutes",
 "facts": [{"label": "failed", "value": "1", "tone": "err"}],
 "actions": [{"write_op": "source_action", "label": "Close the gate…", "fields": [],
              "confirm": "Close the yard's gate? No transfer starts until it is opened again.",
              "values": {"id": "close_gate"}}],
 "tabs": [{"name": "Transfers", "key": "tab", "value": null}, {"name": "Lanes", "key": "tab", "value": "lanes"}],
 "pace": "2s"}
```

knobas draws the page's name and the source's before your `crumbs`; each crumb's `path` is an address on the same page and source, `null` for none. `chip` is a state word in `tone`. A tab sets its key to its value, or unsets it for `null`, and the one the address holds is drawn open. `pace`, optional, wins over the reader's choice while this view is shown: `"2s"` for something running and followed closely, `"1m"` or `"press"` for a form. knobas draws its *Live* control last in the toolbar; draw no refresh of your own.

### Table

```json
{"type": "table",
 "columns": [{"label": "", "kind": "state", "width": {"type": "pixels", "px": 26}},
             {"label": "Transfer", "kind": "key", "width": {"type": "between", "least": 150, "most": 210}},
             {"label": "Flow", "kind": "text", "width": {"type": "fraction", "fr": 1}},
             {"label": "Step", "kind": "steps", "width": {"type": "pixels", "px": 84}},
             {"label": "Started", "kind": "instant", "width": null},
             {"label": "Took", "kind": "duration", "width": null}],
 "rows": [{"key": "reefer-89806319", "path": "transfer/reefer-89806319", "entity": "yard:reefer-89806319",
           "cells": [{"type": "state", "word": "running", "tone": "info"},
                     {"type": "key", "key": "reefer-89806319", "second": "Reefer lane"},
                     {"type": "text", "text": "Discharge"},
                     {"type": "steps", "step": 3, "of": 4, "tone": "info"},
                     {"type": "instant", "at": "2026-12-01T11:59:40Z"},
                     {"type": "duration", "seconds": 20, "since": "2026-12-01T11:59:40Z"}],
           "actions": [{"write_op": "source_action", "label": "Pause", "fields": [], "confirm": null, "values": {"id": "pause_transfer"}}]}],
 "empty": "No transfer started in the last 30 minutes.",
 "no_match": null,
 "older": {"more": "Older transfers", "start": "The start of the yard's log."}}
```

- A value is typed and knobas says it in its own words, as Builds says it: `state` (`word`, `tone`, and from 1.19.0 (#3041) optional `below`: `{"word", "tone"}`, the loudest state under the item apart from its own), `text`, `mono`, `key` (with a quiet `second` line), `number`, `instant` (RFC 3339), `duration` (`seconds`; with `since`, it counts on from that instant), `size` (`bytes`), `steps` (marks up to ten, a bar that fills past that). Write no formatted time, length or size into a text cell. Where a `state` cell's own tone is `ok` and `below` is louder, knobas draws the tick in a yellow-green of its own, between the green of `ok` and the yellow of `warn` (#3044), with the combined word as its title and accessible name (*Completed, 1 aborted under it*). The item itself ended well, so the mark is never red or the yellow of a process that waits: it says only that something happened under it, and the words say what. Where its own tone is not `ok` and `below` is louder, knobas adds a small corner dot in that same yellow-green to its own glyph. A [call tree](#call-tree) row looks the same. The colour is the same whatever `below`'s tone is; its tone decides only whether the mark is drawn, by being louder than the cell's own. `below` changes nothing about the row's state word, filters, pills, nav or rail counts, or sorting. Clause 48 holds `below` worded and drops it from a component built against 1.18.0 or earlier in both views and `page-rows`. The fixture's yard draws one where `rail-19956957` and `feeder-39913915` (`done`) stand over `reefer-89806310` (`failed`).
- From 1.16.0 (#2941) two more: `chip` and `span`. A **chip** is in two parts, `context` first and quiet (a scenario), then `name` (a process), with an optional `count` said `×10`; `path` and `state` are the address it opens on the same page, as a row's link: `{"type": "chip", "context": "Rail lane", "name": "Count", "count": 12, "path": "", "state": {"scope": ["rail"]}}`. A press on it is the chip's, and one on the row's own `path` opens it as the row does. With `"gone": true` the source no longer has what it names: knobas keeps `name`, says *no longer on the server* in place of `context`, and the chip leads nowhere, so give it no `path` and no `state`. A **span** is `from` and `to`, RFC 3339 instants, `to` left out (`null`) while it runs, and optional `pieces`, each `{"from", "to"}`, for a loop's passes: `{"type": "span", "from": "2026-12-01T11:58:20Z", "to": "2026-12-01T11:59:50Z", "pieces": [{"from": "2026-12-01T11:58:30Z", "to": "2026-12-01T11:59:00Z"}]}`. A table's span column draws every row on one scale, from the earliest `from` to the latest `to` among its rows, a running span reaching to now and moving on; hand no scale. Clause 48 holds both: a chip worded and setting only `state_keys`, a gone one with no address; a span whose `to` is not before its `from`, its pieces inside it, each ending not before it starts and starting not before the one before it ends. knobas drops both cells from a component built against 1.15.0 or earlier, which draws an empty cell in their place. The same chip is what a [values by step](#columns) column `called` and its `lines` name, and what a [dialog](#the-picture-as-a-dialog) mark's `detail` called: clauses 44 and 45 hold those as clause 48 holds a cell. *Step by step* draws its own span for each step from the column's `began` and `ended`, so hand no span there.
- A `text` or a `mono` column stands at the left. `"align": "end"` on it (1.21.0, #3014) sets its header and its cells at its right edge, as a log says each entry's step at the row's end: `{"label": "Step", "kind": "text", "width": {"type": "pixels", "px": 72}, "align": "end"}`. A text too long for the column is still cut at its end. It is the one word there is, and a column of figures stands at the right by itself: clause 48 fails another word and an `align` on a column of another kind. knobas drops it from a component built against 1.20.0 or earlier.
- An `instant` column says the minute, as Builds does. `"grain": "second"` on it (1.17.0, #2976) says each of its times to the second, `11:30:12` and `yesterday 16:05:09`, as a server's log needs where five events share a minute: `{"label": "Logged", "kind": "instant", "width": null, "grain": "second"}`. It is the one grain there is. A table says a clock time to the millisecond only in a column said from a start (`since`, 1.17.0, [below](#an-items-way-in)): a record read that finely, entry by entry, is a [timeline](#timeline). Clause 48 fails another word, and a grain on a column of another kind. knobas drops it from a component built against 1.16.0 or earlier. Where the column's `width` caps it, a `pixels` width or a `between` with a `most`, knobas shortens a time that does not fit and says it whole on hover (#2936). Each width below counts the cell's 12 px of padding:
  - today: `11:30`, and with `grain` `11:30:12` from 72 px;
  - yesterday: `yesterday 16:05` from 116 px, and with `grain` `yesterday 16:05:09` from 136 px, and narrower as an earlier day of the week;
  - an earlier day of the past week: `Mon 20:15` from 84 px, and with `grain` `Mon 20:15:09` from 104 px, else `14 Dec`;
  - earlier this year: `4 Nov`, and with `grain` `4 Nov 14:32` from 102 px and `4 Nov 14:32:40` from 122 px;
  - another year: `28 Sep 2025` from 98 px, `28 Sep '25` from 84 px, else `28 Sep`, and with `grain` `28 Sep 2025 14:32:40` from 160 px.

  So give a column that is to say every time whole 116 px, or 136 px with `grain` and 160 px where it holds times of another year. A width that grows, a `fraction`, a `wrap` or an open `between`, shortens nothing.
- From 1.17.0 (#2974) a `pairs` cell holds names and values, such as a process's business keys: `{"type": "pairs", "pairs": [{"name": "orderNo", "value": "RW-2026-004185"}, {"name": "customer", "value": ""}]}`, in a column of kind `pairs`. knobas draws each pair as its name, quiet, then its value, strong, side by side, and never breaks a pair between the two. It says an empty value *empty*. A table with a pairs column is two lines high, as one with a key column, and the cell is cut at its second line's end; its title holds every pair. Pairs are not pressable and have no tone. Clause 48 holds at most 16 pairs a cell, each name not blank and apart from the others. knobas drops the cell from a component built against 1.16.0 or earlier, which draws an empty cell in its place.
- A column's `kind` is one of those types; numbers, instants, durations and sizes align right. `width` is a typed size ([below](#sizes)). knobas draws at most 24 columns.
- A view may hold several tables, one in a side panel and one in the main block, say. Give every table but one an `id`, each its own: `"id": "steps"`. `page-rows` and `page-older` name the table they read by its `id`, empty for the table that names none, and knobas lands the rows in that table alone. A view whose tables share an `id`, or where two name none, fails its read, and the battery's clause 33 fails. The table that names none is the list the filters narrow: `Enter` in their search opens or picks in it.
- A row's `key` is its identity, and is unique within its table: of two rows with one key knobas draws the first and drops the other, and `page-rows` answers by key. knobas keeps a row that stays where the reader has it and lands new ones by its own rule. `path` is the address the row opens, where `J` and `K` walk the table's rows. `entity` is the item it is, the id your sync emits. `actions` are its writes ([Writes](#writes)). `links` (1.13.0, #2869) are drawn before them, each a `{"label", "path", "state"}` as a problem block's link is: the fixture's yard links each transfer's *Messages* tab, `{"label": "Messages", "path": "transfer/feeder-39913917", "state": {"tab": ["messages"]}}`, so reading what it sent is one press from the list. A link on the row's own `path` opens it as the row does, and `J` and `K` walk on from there keeping the tab. A link writes nothing. Clause 37 holds a row's links as it holds a problem block's.
- A row's links and actions stay in view at the row's end at every width (#2900, #3015). knobas gives the actions the room the widest row needs, up to what your columns' least widths leave. In a row the first actions stand as you sent them and the rest are behind a *…*, so send the one a row is for first. Where your columns' least widths still don't fit, the last columns are cut, so put first what matters most. A number, a time, a duration or a size that would be cut is not drawn at all, since `1m 55s` cut reads `1m`.
- `empty` is drawn when the scope holds nothing; `no_match` while a filter the reader set matches nothing, so answer it only then, saying what you searched.
- A row an answer leaves out stays where the reader had it until they filter again. knobas asks `page-rows` for those keys, in the background after the read, and draws each row as you answer it, in its new state: answer each as the table `table` names draws it, whatever the address's view state narrows, and leave out a key you no longer know, whose row then stays muted as last answered. Without `page-rows`, every such row stays muted.
- `"searched": true` on a column (1.17.0, #2974) says the reader's words are matched against its cells, and the table narrows as they type. See [a list narrowed as the reader types](#a-list-narrowed-as-the-reader-types). `"total": 3000` on the table says how many rows you hold for the view state handed, where you hold more than you sent. Clause 48 fails a `total` below the rows sent.
- `older` asks for `page-older` as the reader nears the end: the items of the table `table` names before the row keyed `before`, newest first, at most 200, narrowed as that table is. knobas draws them with `page-draw` and takes the rows of the drawn table with the same `id`. Fewer than asked is the start, and the table says `start`.

### Filters

```json
{"type": "filters",
 "pills": [{"label": "Failed", "key": "state", "value": "failed", "count": 1, "tone": "err"}],
 "search": {"key": "q", "label": "Find a transfer by its key"},
 "range": {"key": "range", "label": "Started",
           "options": [{"label": "Last 30 minutes", "value": null}, {"label": "Last 10 minutes", "value": "10m"}]},
 "note": "The search matches a part of a transfer's key."}
```

Each part is bound to a key of your view state. A pill adds its value to the key's values or takes it away, so several can be on; the search's words are its key's one value; a range option of `null` unsets its key. Count the pills over the rows the other filters leave, and answer the narrowed view for the state you are handed.

From 1.12.0 the search may name the field its words are read against, when your source filters by a named field (a business key's name, say). knobas draws the choice inside the search's box, before the glass, and keeps the words typed when the reader changes it:

```json
"search": {"key": "q", "label": "Find an order",
           "field": {"key": "in", "label": "Search in",
                     "options": [{"label": "Order number", "value": null}, {"label": "Customer", "value": "customer"}]}}
```

The choice is its key's one value, as a range is: the option whose `value` is `null` is the field with the key unset, your default. Name the key in `state_keys`, apart from the search's own, and give each option its words and its own value. Battery clause 41 holds this. A component built before 1.12.0 cannot send `field`; where it drew a second filters block with a `range` of field names for the same job, the one search now carries it.

#### A list narrowed as the reader types

From 1.17.0 (#2974) the search can narrow the rows the table holds as the reader types, with no read. Mark the columns whose cells the words are matched against `"searched": true`, on the table that names no `id`. A searched column is a `text`, `mono`, `key`, `chip` or `pairs` column. Then hand the search an `ask`, the way to your own search:

```json
"search": {"key": "q", "label": "Find a process",
           "field": {"key": "in", "label": "Search in",
                     "options": [{"label": "Order number", "value": null}, {"label": "Customer", "value": "customer"}]},
           "ask": {"key": "ask", "label": "Ask the server for a business key"}}
```

- **Leave the search's own key out of `state_keys`.** The words typed are knobas', and nothing is read for them. knobas keeps them in the address under that key, after a short pause or on `Enter`, so Back, a reload and a copied address bring the list back narrowed. Your adapter never sees the key.
- **Name `ask`'s key in `state_keys`**, apart from the search's and the field's. A press on its button sets that key to the words typed and reads, so answer the narrowed view for it as you answered the search's words before. `field`, where you give one, is drawn beside the button, and stands only beside an `ask`.
- **What knobas matches.** One text a row: each searched cell's parts joined by a line break. A text's or a mono's text, a key's key and its second line, a chip's context and name (not a gone chip's context), each pair's value. It ranks them with the app's own rules for names: any words in any order, each a part of a cell or its letters in order within a short stretch, and never across two cells. The best match comes first, with the matched letters marked in the cells, and a pairs cell draws its matched pairs first. Rows the answer left out and older rows read past the mirror are matched as the rows held are. Pill counts stay yours.
- **The order.** Each letter ranks the rows again. Between letters the order holds: a read that lands keeps the rows drawn in their order, and a row that joins stands where it ranks. While the reader is on the table a read moves no row until they leave it or type. With the words cleared, the rows return to their places. `J` and `K` walk the rows drawn, and `Enter` opens the one match or picks the first.
- **The foot.** While words are typed, knobas says under the table how many of the rows held match: *7 of the newest 50 match.*, saying *the newest* only while `older` has more. Where your `total` is past the rows held it adds *The server holds about 3,000.*, exact up to 999. Then come `older.more`, the field and the `ask` button. Older rows are read on a press only while words are typed. Once asked, it says *The server was asked for "RW-2026" in Order number.* and *7 of its 12 match.*, and *Show the list again* unsets `ask`'s key. An asked answer with no row draws your `no_match`.
- With no searched column, the search reads on the pause as before. Clause 41 fails an `ask` beside no searched column, a searched list whose search key is in `state_keys`, a `field` beside a searched list with no `ask`, a blank `ask.label`, and two searches in one view. knobas drops `searched`, `total` and `ask` from a component built against 1.16.0 or earlier.

### Note

```json
{"type": "note", "text": "The gate is closed: no transfer starts until it is opened.", "tone": "warn",
 "actions": [{"write_op": "source_action", "label": "Open the gate", "fields": [], "confirm": null, "values": {"id": "open_gate"}}]}
```

A line with a tone and the writes that answer it. `tone` and `actions` may be left out; a note with no tone is the neutral line.

A note over a table is how a page says why rows stopped, one note for each cause. The fixture draws one over its yard's table for each stopped channel a transfer in scope waits on: *Start REF* names the channel's item in its `entity`, and *Recover all N…* names the transfers that wait in its `items` ([Writes](#writes)). Draw one only where your adapter can tell the cause from what it reads; knobas adds no note of its own.

### Steps

```json
{"type": "steps", "steps": [
  {"name": "Unlash", "tone": "ok", "tip": "Unlash, step 1 of 3", "state": {"tab": ["trace"], "entry": ["0"]}},
  {"name": "Lash", "tone": "err", "tip": "Lash, step 3 of 3. Lash failed. The spreader did not lock onto the container.",
   "state": {"tab": ["trace"], "entry": ["2"]}}]}
```

The steps bar Builds draws a run with (1.11.0): a segment for each step in order, its `name` fitted to the bar's width, toned by `tone`, with `tip` on hover and for a screen reader. A step's `state` is where a press goes: the same page, source and path with that view state in place of the address's own. Every key it sets must be one of your `state_keys`, which the battery's clause 36 holds. A step without `state` is drawn but not pressable. Right after the page head, the bar is drawn in the head, above its tabs; anywhere else it is drawn where it stands. Draw the steps taken, not a tail of steps to come.

`passes` (1.14.0, #2865) makes a step a loop:

```json
{"name": "Locate to Compare", "tone": "err",
 "tip": "Locate to Compare, steps 2 to 4 of 5. Compare failed. The bay holds one container more than its plan.",
 "state": {"tab": ["trace"], "entry": ["1"]}, "passes": [
  {"label": "B01", "tone": "ok", "tip": "pass 1", "state": {"tab": ["trace"], "entry": ["1"]}},
  {"label": "B02", "tone": "ok", "tip": "pass 2", "state": {"tab": ["trace"], "entry": ["4"]}},
  {"label": "B03", "tone": "err", "tip": "pass 3. Compare failed. The bay holds one container more than its plan.",
   "state": {"tab": ["trace"], "entry": ["7"]}}]}
```

Without it, a loop of 130 passes over two steps is 260 segments. With it, knobas draws one segment, *Locate to Compare ×3*, in the tone of the last pass, with a tick for each pass in its own tone, saying how often it ran as *Step by step*'s row does (#2976; *· 3 passes* before). Where the bar has a `window` (below) it says *×125 shown*, since the loop may have run more. Hand the passes that ran, in order, and no tail of passes to come. `label` says which one a pass is, such as the batch it worked on, and stands before its `tip` on hover. Leave the `tip` out where the label says it all. The pass the item stands or stopped in takes the item's tone. Every other takes `ok`, the last one of a loop the item has left too, and one that failed and was walked again. A pass's `state` is where a press on its tick goes, as a step's is, usually the pass's first entry. A tick takes the pointer over the segment's whole height, so the loop's own `state` and `tip` are for the keyboard and a screen reader, and for a press at a pass that has no `state`: send them all the same. knobas finds no loop itself: fold the steps that repeat in your adapter. A pass with no name of its own (1.16.0, #2962) leaves `label` out and hands `number`, its own number as a short text, and its tick says *pass 87*, then its `tip`, so the tip need not say the pass again: `{"number": "87", "tone": "err", "tip": "Compare failed."}`. Clause 36 fails a pass with a blank label, a blank `number` or a blank `tip`, one with neither a `label` nor a `number` or with both, and one whose `state` sets a key that is not one of your `state_keys`.

`loop` (1.17.0, #2976) says what a step loops over, in the line a values by step [column's](#columns) `loop` holds: `{"name": "Seal", "tone": "ok", "tip": "Seal, step 4 of 5", "loop": "once for each customs hold"}`. It makes the step a loop whatever its `passes`, so one that ran no pass says *Seal ×0* in its own tone, as its row on *Step by step* does; without it a step with no `passes` is no loop. knobas says it after the `tip`, *Seal, step 4 of 5 · once for each customs hold*, so leave it out of the tip, and hand the same line to the bar and to the column. A loop that ran once hands its one pass, *Lash ×1*. Clause 36 fails a blank `loop`. knobas drops it from a component built against 1.16.0 or earlier.

**The open step** (#2976): knobas draws a line under the segment of the step the address stands on, where every key of the step's `state` holds the address's value, and under a loop's segment where one of its passes' does, by the rule the [model dialog's ring](#the-picture-as-a-dialog) keeps. On *Step by step*, where the address names no step, it marks the one knobas opened itself, as the ring does (#3006). It compares; you hand nothing for it. So a step leads to where the reader already is only where its `state` names that tab: the bar a *Trace* tab draws marks the step whose `entry` the address holds. To mark the open step on a tab that picks steps by its own key, such as a [values by step](#the-open-step-pick) block's `pick`, hand that tab's bar the states that lead to its steps there: the fixture's *Changes* tab hands `{"tab": ["changes"], "step": ["9"]}`, and a pass `{"tab": ["changes"], "step": ["9/27"]}` (`family/pages.rs`, `on_changes`). Every other tab's bar keeps leading to *Trace*.

`window` (1.14.0, #2861) says the steps are drawn from a part of a longer whole, such as the newest entries of a long trace: `"window": {"first": 27, "last": 526, "total": 527}`, both ends from 0 and inclusive. knobas says *Entries 27 to 526 of 527* at the bar's start. Leave it out where the bar holds every step taken: clause 36 fails a window that is all of its whole, as it does one whose ends are out of order or past `total`.

### Problem

```json
{"type": "problem", "heading": "Step 3, Lash, failed after 10.48 s:", "detail": "The spreader did not lock onto the container.",
 "context": "2 other transfers of the Feeder lane wait at Lash."}
```

Builds' problem block (1.11.0), the one loud thing on a page: `heading` names what stopped, `detail` is your own words drawn preformatted, `context` a quiet line under the actions, and `actions` the writes that answer it ([Writes](#writes)). `detail`, `context` and `actions` may be left out. The example is the fixture's failed transfer as its *Overview* opens from 1.17.0 on ([An item's way in](#an-items-way-in)): headed by the step that failed and how long it ran, its *Retry…* in the head's toolbar and its links among the ways in. A waiting transfer's problem keeps its actions, such as *Recover all 3…*. A blank heading fails the battery's clause 37. Its actions are never bulk-able, but one may name its items: a *Recover all 3…* that names every transfer stopped at the same step answers the problem for all of them at once ([Writes](#writes)).

`links` (1.13.0, #2847) are drawn beside the actions. Each has a `label` and opens an address on the same page and source, its `path` and its `state`, as a timeline's chip does: `{"label": "Message read: ordersOut", "path": "transfer/feeder-39913917", "state": {"tab": ["messages"], "message": ["feeder-39913917-m2"]}}` opens a transfer's message. A link writes nothing, so knobas reads nothing for it until it is pressed and leaves it enabled over a draw from the mirror, where the actions beside it are disabled. Leave `links` out and the block draws as it did before 1.13.0. Clause 37 fails a link without words, and one whose `state` sets a key that is not one of your `state_keys`. On an item's detail, which has no view state, knobas does not draw a link.

### Timeline

```json
{"type": "timeline", "entries": [
  {"at": "2026-12-01T11:57:45.435Z", "tone": "info", "heading": true, "label": "Unlash", "text": "Step 1 of 3"},
  {"at": "2026-12-01T11:58:15.946Z", "tone": "err", "label": "Lash", "text": "Lash failed. The spreader did not lock onto the container.",
   "chips": [{"label": "Feeder lane", "path": "", "state": {"scope": ["feeder"]}}]}],
 "focus": 0}
```

What your source records of one item, entry by entry (1.11.0), such as a trace. The example's address leads to its first entry (`"focus": 0`, see below). Send the entries oldest first. `at` is RFC 3339 to the millisecond, and knobas says it as a clock time with its milliseconds. `tone` marks the entry, and `err` and `warn` are what the *Problems* filter keeps, each under its heading. An entry with `heading` starts a step: it is drawn as a heading, and the *Steps* filter keeps it. `label` stands in a column of its own, the step or the part that wrote it, and `text` says what happened. A chip opens an address on the same page and source, its `path` and its `state`, and every key that state sets must be one of your `state_keys`. `heading`, `chips` and a chip's `state` may be left out. The filter is knobas' own and reads nothing from you. So is *Go to the last entry*, which ends the line beside it where the timeline is long and its entries reach the end of the whole (#2903). When the watch reads the address again, the entries already drawn keep their place and new ones join at the end, so keep an entry's place in the list the same from read to read. Send at most 500 entries (`view::TIMELINE_ENTRIES`). Where you hold more, send 500 and the count in `total`: without a `start` (below) knobas says it shows the first 500 of that many. `focus` is the place in `entries`, from 0, of the entry the address leads to: name it in a step's `state` (a key such as `entry` among your `state_keys`) and answer it here, and a press on that step opens the timeline with that entry marked and brought to the top of the page, unless it is already in view. knobas scrolls only when the timeline lands or `focus` changes, never when the watch reads the same `focus` again, and shows every entry again if its filter hid that one. So answer it from the address alone: a `focus` that moves while the address stays would move the page under the reader. Leave it out where the address leads to no entry. The battery's clause 38 holds all of this, on tabs too, and refuses a `focus` past the entries you sent.

`start` (1.14.0, #2861) is the place in the whole, from 0, of the first entry you send. With it, send the newest entries of a long trace instead of the first, since the end is where the item stands or stopped, and knobas says *Showing entries 27 to 526 of 527*. `total` must stand beside it. `earlier` is the way to the entries before, drawn after those words: `{"label": "Read the 500 before", "state": {"tab": ["trace"], "from": ["0"]}}` opens the same page, source and path with that view state in place of the address's own, so name the open tab in it and a key of your own (`from` here, among your `state_keys`), and answer that window when you are asked for it. Leave `earlier` out where nothing stands before the first entry. `later` is the way back, of the same shape and drawn after it: where entries stand after the last one you send, hand `{"label": "Read the newest", "state": {"tab": ["trace"]}}`, without the `from` key, so that the address shows the newest end again however long the trace has grown. Where the trace is your page's first tab, or the page has no tabs, the plain address shows the newest end: leave `state` out there, or hand it empty. Without `later` only the browser's *Back* leads there. `focus` stays a place in `entries`, so take the window's start off a place in the whole. It then falls as a running trace's window slides, and the page does not move: knobas knows the entry by its place in the whole. The fixture's rules are worth copying (`family/pages.rs`, `Shown`): a step's `entry` counts in the whole, so a link holds while the trace grows, and an address that names an entry outside the newest window shows the window that holds it. That one begins at the multiple of 500 at or before the entry, so it is the same on every read. While a running trace's window slides, knobas keeps the entries still shown where they are. Clause 38 fails a `start` without a `total`, with entries past it or beside no entries, an `earlier` link where `start` is 0 or with an empty `state`, a `later` one where `total` says nothing follows, and either without words or on a key you do not name.

`changes` (1.14.0, #2860) names what an entry changed, such as the variables a process's step set, and knobas draws a line for each under the entry:

```json
{"at": "2026-12-01T11:57:55.125Z", "tone": "info", "heading": true, "label": "Lift", "text": "Step 2 of 3", "changes": [
  {"name": "gang", "before": {"type": "text", "text": "Gang 3"}, "local": "local to Unlash"},
  {"name": "status", "before": {"type": "text", "text": "unlashing"}, "after": {"type": "text", "text": "lifting"}},
  {"name": "ordersOut", "after": {"type": "file",
    "file": {"key": "feeder-39913917-m2", "path": "Restow/ordersOut", "content_type": "application/edifact", "size": 185, "unchanging": true},
    "opens": {"label": "ordersOut", "path": "transfer/feeder-39913917", "state": {"tab": ["messages"], "message": ["feeder-39913917-m2"]}}}}]}
```

Leave out `before` where the name had no value and `after` where it is gone, but not both. `local` is the line of a name that only one path of the item sees, such as `local to Unlash`, the same line a [values by step](#values-by-step) write of it has, so you hand one change to both. knobas draws the change dashed and says the line on hover. A value is a text or a loose file. knobas keeps a text to one line and shows its whole on hover, so send it whole. A text holds at most 64 KiB (`view::VALUE_TEXT`): cut a longer one and set `"cut": true` beside it. A loose file is named as your file list names it ([Loose files](#loose-files)), and is drawn as a chip with the words of `opens`, whose address a press opens. The same file may stand in several values: what one write left is what the next one finds. knobas reads none of its bytes for the trace. Where a change names a message, leave out the entry's own chip for it, or the reader sees it twice. The filter keeps an entry's changes with the entry. Clause 38 fails a change with a blank name, a blank `local` or no value at all, a text past the limit, and a file without a key, a path or a worded link on your `state_keys`.

### File list

```json
{"type": "file_list", "pick": "message", "files": [
  {"file": {"key": "feeder-39913917-m1", "path": "Restow/statusIn", "content_type": "application/gzip",
            "size": 213, "unchanging": true},
   "line": "Written by Unlash"}]}
```

[Loose files](../../CONTEXT.md#loose-file), files in no repository such as an integration server's messages, in your order, each with a `line` under its name (1.13.0, #2842). knobas draws the Code page's viewer beside the picked one and reads its bytes from you only when it opens; a view never carries them. Each `file` is a loose file, whose fields, byte read and worked example are under [Loose files](#loose-files). `line` may be left out. `pick` is one of your `state_keys`: it holds the picked file's key in the address, and with none set knobas picks the first. `[` and `]` move the pick to the file before and after. They are knobas' keys, and you declare none. When the reader steps to the next row of a list with `J` or `K`, knobas keeps the tab, and where the next address draws a file list with nothing picked, it shows the last file whose `path` is the one shown before, else the first (#2846). So give a loose file the same `path` on every item of the same kind. The battery's clause 43 holds `pick` a key the page names, and each loose file of the list as [Loose files](#how-knobas-checks-them) says.

`opens` (1.13.0, #2847) draws the list short, as a transfer's *Overview* does: no viewer, nothing picked, and each row opens the address on the same path with the view state `opens` names and `pick` set to its file, such as `{"tab": ["messages"]}` for the tab that draws the list whole. Clause 43 fails an `opens` that sets a key that is not one of your `state_keys`.

`total` (1.13.0, #2869) says a list is cut at a limit, as a timeline's does: where you hold more loose files than you send, send the first and the count in `total`, and knobas says under the rows that it shows the first of that many. The fixture's *Overview* lists a transfer's first four messages and says how many it wrote. Leave it out where the list is all of them. Clause 43 fails a `total` at or below the files you sent.

`window` (1.14.0, #2861) says the files come from a part of a longer whole, as a steps block's does: where you read the newest entries of a trace, list the files those entries wrote, and knobas says *From entries 27 to 526 of 527* under the rows. `total` would say the first files are shown, which is not so. A file that follows one outside the window leaves out its `follows`. Clause 43 holds the window's ends.

### Values by step

```json
{"type": "values_by_step", "view": "step_by_step", "pick": "step",
 "columns": [
   {"label": "Open", "tone": "ok", "first": 0, "last": 0, "state": {"tab": ["trace"], "entry": ["0"]},
    "number": "1", "kind": "Start", "began": "2026-12-01T11:39:00.487Z", "ended": "2026-12-01T11:39:10.184Z"},
   {"label": "Count bays", "tone": "err", "first": 1, "last": 10, "state": {"tab": ["trace"], "entry": ["1"]},
    "number": "2", "kind": "Subflow", "began": "2026-12-01T11:39:10.184Z", "ended": "2026-12-01T11:40:40.750Z",
    "loop": "once for each bay of the lane", "keeps": ["bays", "bay", "index"],
    "lines": [{"tone": "err", "text": "Compare failed. The bay holds one container more than its plan.",
               "chips": [{"context": "Rail lane", "name": "Compare", "path": "", "state": {"scope": ["rail"]}}]}],
    "passes": [
      {"label": "B01", "tone": "ok", "first": 2, "last": 3, "state": {"tab": ["trace"], "entry": ["2"]},
       "began": "2026-12-01T11:39:20.214Z", "ended": "2026-12-01T11:39:40.162Z"},
      {"label": "B02", "tone": "ok", "first": 4, "last": 6, "state": {"tab": ["trace"], "entry": ["4"]}},
      {"label": "B03", "tone": "err", "first": 7, "last": 10, "state": {"tab": ["trace"], "entry": ["7"]}}]}],
 "writes": [
   {"name": "unit", "side": "in", "expression": "$container", "entry": 0, "at": "2026-12-01T11:39:00.487Z",
    "after": {"type": "text", "text": "HBRU 7742258"}},
   {"name": "statusIn", "entry": 0, "at": "2026-12-01T11:39:00.487Z",
    "after": {"type": "file",
              "file": {"key": "rail-19956946-m1", "path": "Count/statusIn", "size": 213, "unchanging": true},
              "opens": {"label": "statusIn", "path": "transfer/rail-19956946",
                        "state": {"tab": ["messages"], "message": ["rail-19956946-m1"]}}}},
   {"name": "bays[0]", "entry": 1, "at": "2026-12-01T11:39:10.184Z", "after": {"type": "text", "text": "B01"}},
   {"name": "status", "entry": 1, "at": "2026-12-01T11:39:10.184Z",
    "before": {"type": "text", "text": "opening"}, "after": {"type": "text", "text": "counting"}},
   {"name": "index", "entry": 2, "at": "2026-12-01T11:39:20.214Z", "after": {"type": "text", "text": "0"}},
   {"name": "pass", "side": "in", "expression": "position()", "entry": 2, "at": "2026-12-01T11:39:20.214Z",
    "after": {"type": "text", "text": "1"}},
   {"name": "reader", "local": "local to Scan", "entry": 2, "at": "2026-12-01T11:39:20.214Z",
    "after": {"type": "text", "text": "RDR-2"}},
   {"name": "reader", "local": "local to Scan", "entry": 3, "at": "2026-12-01T11:39:30.492Z",
    "before": {"type": "text", "text": "RDR-2"}},
   {"name": "outcome", "side": "out", "entry": 3, "at": "2026-12-01T11:39:30.492Z",
    "after": {"type": "text", "text": "done"}},
   {"name": "pass", "side": "out", "entry": 3, "at": "2026-12-01T11:39:30.492Z",
    "after": {"type": "text", "text": "1"}}],
 "keys": ["carrier", "container"], "unset": ["ordersOut"],
 "focus": 10, "stands": 10}
```

This transfer keeps no start state. One that does sends it as `before` in the same block. This one also called another flow from its *Lift*, lashed with one gang and found no customs hold to seal:

```json
{"type": "values_by_step",
 "before": {"label": "Start", "values": [
   {"name": "carrier", "value": {"type": "text", "text": "Nordhafen Feeder"}},
   {"name": "status", "value": {"type": "text", "text": "booked"}}]},
 "columns": [
   {"label": "Lift", "tone": "ok", "number": "2", "kind": "Crane move", "first": 1, "last": 1,
    "called": [{"context": "Reefer lane", "name": "Restow", "path": "", "state": {"scope": ["reefer"]}}]},
   {"label": "Lash", "tone": "ok", "number": "3", "first": 2, "last": 2, "loop": "once for each lashing gang",
    "passes": [{"label": "gang 1", "tone": "ok", "first": 2, "last": 2}]},
   {"label": "Seal", "tone": "muted", "number": "4", "kind": "Customs seal", "first": 3, "last": 4, "loop": "once for each customs hold"}],
 "keys": ["carrier", "container"], "unset": ["bay"]}
```

What an item held as it went (1.14.0, #2862), such as a process's variables. You send what changed, not every entry's state, and knobas builds its views from it. A press on a name, a value or a file's chip opens it in [the value dialog](#the-value-dialog) over the page (#2973). knobas asks you nothing for any of it. The fixture draws the block on a transfer's *Variables* tab as *Step by step*, and the same block on its *Changes* tab as *Changes* (`variables.rs`, `family/pages.rs`).

#### Its views

`view` (1.16.0, #2942) fixes the block to one view and hides the reader's pick. It is `step_by_step` or `changes`, and clause 44 refuses any other word. Leave it out and the reader picks among three views, as before 1.16.0:

- The **grid** has a row for each name and a column for each of your columns, with a value where a write in that column set it and a line after it while it holds.
- ***At a step*** lists your columns down its side and, for the picked one, each name it wrote once, with the value it left, what the name held before it and how many writes there were past one. Every other name that holds a value then comes after.
- ***Changes*** folds the writes by column: a row for each column that wrote something, open to its writes in order.

The grid comes first for up to nine columns and *At a step* for more, until the reader picks a view for your page. A loop's passes are drawn there as flat columns. On such a block `J` and `K` keep walking the list's items, on *Changes* too, and knobas keeps the open row itself where the block has no `pick`.

***Step by step*** (`"view": "step_by_step"`, #2942 to #2947) is a table of your columns, one row each, in order: its `number`, its label with its `kind` (and a loop's `loop` line), *Began*, *Took*, a bar on the run's length, and *It called*. A loop says `×3` beside its label and draws its bar in a piece per pass. One row is open at a time, and a press anywhere on a row toggles it. Where the address names no step, knobas opens one itself ([below](#the-open-step-pick)). An open step shows *Passed in* and *Came back* in one dashed box, then *Set in the transfer* (the item's own values, named after your kind's word), which a step that set nothing in the item leaves out (#2976); *Came back* says *Nothing.*, since a step always has an answer. A step's error and warning `lines` stand in a row of their own under its row, across it from the name. A panel beside the table lists the item's values as the open step left them, or at the end with none open, each with the step it was set in and what it was before. The reader switches *Clock times*, *Only problems* (rows with an `err` or `warn` tone or a line), *Every step open* and the panel. The panel and its switch say *Values of the transfer*, by your kind's word, unless the block hands `values` (1.17.0, #2976), your source's own word for the item's values as a heading reads it, such as `"values": "Process variables"`: then they say it as written, and so does *Changes*' choice of writes. A step's groups keep your kind's word. Clause 44 fails a blank `values` and one past 40 characters; knobas drops it from a component built against 1.16.0 or earlier.

***Changes*** (`"view": "changes"`, #2948) is a row for each column that wrote something, with its number, label and kind, *Began*, *Took*, the names of the item's values it set and its writes counted in the three groups. Open, it lists its writes in order: *At*, *What* (*passed in*, *came back*, *set*), *Name*, *Value* and *Before*. A loop opens to its passes that wrote something, each folded again. A name typed in the filter opens every row that wrote it. The reader switches *Everything* or the item's own values, *Clock times* and *Every step open*. A legend at the bar's right says what each count's tint is: *→ passed in*, *← came back*, *= set in the transfer* (#2976). The names a loop `keeps` are listed by their full names (`bays[0]`) under *Everything* alone: they are the loop's, so a row neither names them nor counts them among what it set.

***Each name's life*** (`"view": "lives"`, 1.17.0, #2972) is a row for each of the item's own names, its values in the order written: [an item's way in](#an-items-way-in) says how it draws.

knobas keeps the reader's switches per page on their machine. They are not in the address, and your adapter never sees them, as it never sees which view a reader picked.

#### The open step: `pick`

`pick` (1.16.0, #2942) names one of your `state_keys`, which holds the open step or pass. Clause 44 refuses a key your page does not name. knobas writes it: on a press on a row, on `J` and `K`, and from the [model's dialog](#the-picture-as-a-dialog). A press on a tab keeps it, as it keeps every key, so the fixture's *Variables* and *Changes* open on the same step.

- A step is its `first` entry, in the item's whole record: `9`.
- A pass is its loop's entry and its own first entry: `9/27`. A copied link holds however a window moves.
- A loop open with no pass open is its entry alone. A loop that ran once is its entry alone, and opens straight to its one pass.

Where the address names no step, knobas opens one itself (#2978): the first row, and where that is a loop, the loop with none of its passes. Where the item failed, that is where your page head's `tone` is `err` or `warn`, it opens the first row drawn in `err` instead, by its `tone` or an `err` line, and in a loop its first pass drawn so, and brings it into view. So draw in `err` the step that failed and any step after it that caught the error or passed it on, never a step before it: knobas opens the first. An item that completed opens its first row, even where a step caught an error. That opening is knobas', not the reader's: knobas writes nothing to the address, so *Back* goes back, a copied link names no step and your read finds no `pick`. A reader who folds it keeps every row folded while on the item, through the watch and a change of tabs. With *Every step open* on, knobas opens no row itself. With *Only problems* on, it reckons among the rows shown. *Changes* opens none. An item's detail, which has no page head knobas reads, opens its first row. The [model dialog's](#the-picture-as-a-dialog) ring stands on the step knobas opened as on one the address names.

knobas opens the row whose entries hold the part before `/`, and in a loop the pass whose entries hold the part after it. Read the part before `/` as you read an `entry`: it is the block's `focus`, and where you send a [window](#a-long-item) you answer the one that holds it. Read nothing else from it. Where the drawn block has a row for the step, knobas asks you nothing, and its watch goes on reading the address it read before, with the step that was open then. So answer the same block for every step of one window, but for its `focus`.

#### The value dialog

A press on a name, a value or a file's chip, in any view of the block, *Step by step*'s groups, its panel and a loop's box included, opens one dialog over the page (1.17.0, #2973). knobas builds it from the block alone and asks you nothing for it. A [timeline](#timeline)'s `changes` open the same dialog: there each entry that changed something is a column, by its `label`, and each change a write. `Esc` closes it, and the page is as it was.

- **Its writes on the left**, where there is more than one. A name of the item's own lists *Every write* of it, each with your column's label, its pass, and its instant. A parameter pressed in a pass of a loop that ran more than once lists *At each pass of* the loop: the same name on the same `side` at each pass. A message lists *Where it stands*: every name of the block that holds the same loose file `key`, as *passed in as body*, *came back as response* or *set orderMessage*. The write the press came from is picked, and the pick holds through a read of the watch.
- **The file viewer on the right**, on the picked write's value. A message is the loose file the chip names, read as a file list's is, with *Open in Messages* to the address of its `opens`. A text is a loose file of its own, read from the view and never from you: *Render as* by what the text looks like, the pipeline, *Open with ›*, *Download*, *Wrap* and *Copy*. Its chain runs in knobas over the text the page holds ([ADR-0059](../adr/0059-a-value-inside-a-file-is-read-like-a-file.md)). A text you `cut` says so over it.
- **A foot**: the write's `expression`, *Before this write it was …* and its instant.
- **The words stay markable.** A value's text can be marked with the pointer and copied where it stands, in a row, in the panel and in *Changes*. A press that marks nothing opens the dialog.

`open` (1.17.0, #2973) names one of your `state_keys`, apart from `pick`, that opens the dialog from outside the block, such as a way in on an item's *Overview* (*The error it carried*, #2972). Its value is the name of one of the item's own values, with no `side` and no `local` line: `{"label": "The error it carried", "path": "transfer/rail-17", "state": {"tab": ["variables"], "step": ["9"], "value": ["errorMessage"]}}`. knobas opens *Every write* of it at its write in the step `pick` names, else at its latest write, else at what stood before the first column. Closing the dialog drops the key from the address in place, so *Back* leads where the link came from. A name the block doesn't hold opens nothing, and knobas drops the key too. knobas reads the key and writes it, and asks you nothing for it: answer the same block whatever it holds, as for `pick`. A press in the block writes nothing to the address. A name past 256 characters can't be linked, since no view state value is longer. Clause 44 refuses an `open` your page doesn't name in `state_keys`, and one that is `pick`'s. The fixture names `value` (`variables.rs`, `OPEN_VALUE`). knobas drops `open` from a component built against 1.16.0 or earlier.

#### Columns

- **`columns`**, in order: a step, or one pass of a loop, which you label. `first` and `last` are the first and last entry it covers, counted from 0 in the item's whole record, and no entry is in two columns. The columns stand in the order of their `first`. A `label` may not be blank, and only a loop's pass may leave it out, as *A pass's name* below says. `tone` colours its header and *Step by step*'s row. A press on the header opens its `state` in place of the address's own, as a step's does; leave `state` out and the header is not pressable. A label of up to three characters, as a pass often has, gets a narrow column in the grid, and so does a pass left unnamed, a little wider where a file's chip needs the room and the grid has it. Two columns may share a label, and then only their place tells them apart: where an item runs two loops, say which in the label.
- **`number`**, **`kind`**, **`began`** and **`ended`** (1.16.0, #2942) are what *Step by step* says of a step. `number` is a short text, the order the run reached it in, so a window cannot break it: knobas counts nothing. Hand a mark for the step in a [dialog picture](#the-picture-as-a-dialog) the same text as its `label`. `kind` is the step's kind as a word, such as *Crane move*. `began` and `ended` are RFC 3339 instants. A running step has no `ended`, and its *Took* counts on. The run's length, on which every bar is drawn, is the first column's `began` to the latest `ended`, or now while the item runs. No clause reads these four: send `ended` no earlier than `began`.
- **`runs`** (1.17.0, #2964) are a column's entries where they are not one run, as when your engine runs two paths of an item at once and their entries interleave: one path's step holds entries 4, 8, 12 and 13, the other's 6, 7, 9 and 10. Hand each step as one column, its `runs` a list of `{"first", "last"}` in order and apart, with `first` and `last` still its first and last entry: `{"label": "Unlash", "tone": "ok", "first": 1, "last": 5, "runs": [{"first": 1, "last": 2}, {"first": 5, "last": 5}]}`. Leave `runs` out where a column is one run. Don't hand such a step as several columns that share a `number`: each would be a row of *Step by step* and *Changes*. Don't count the entries in another order either: an entry keeps its index however far the trace grows. Clause 44 holds the runs of all columns apart, in place of `first` to `last`. A write belongs to the column one of whose runs holds its entry, and so do `focus`, `stands` and the step a `pick` opens; a step is still picked by its `first`. *At a step* shows what stood after the column's last entry, what the other path wrote before it included. *Began*, *Took* and the bar are the column's `began` and `ended`. The grid draws the columns in the order of their `first` and runs a value on from one to the next in that order, the latest write by entry among them, so where the two paths write one name it may show a value the other path set later. A window cuts a column to the runs it holds, each cut to the window, and leaves out a column none of whose runs it holds. A pass may carry `runs` too, inside its loop's. The fixture's rail transfer numbered 17 of twenty walks a `Discharge` whose `Lift` begins while its `Unlash` runs. A component built against 1.16.0 or earlier has them dropped, and each of its columns is read as one run.
- **A loop** (1.16.0, #2946) is one column with its **`passes`** nested in it, each a column of the same shape, and **`loop`**, a line on what it runs over: *once for each bay of the lane*. The passes lie inside the loop's entries, its runs where it has them, apart and in the order of their `first`.
- **A pass's name** (1.16.0, #2962). Give a pass a `label` where it has a name of its own, such as the bay it worked on: `{"label": "B03", "tone": "ok", "first": 9, "last": 11}`. *Step by step* says *pass 3 of 6 B03*. Where it has none, leave `label` out and hand `number`, the pass's own number as a short text: `{"number": "87", "tone": "ok", "first": 9, "last": 11}`. knobas then says *pass 87 of 130* in a whole loop's row, and *pass 87* wherever a label would stand alone: a cut loop's row, a name's history, the grid's head and the panel's heading. Count from 1, as knobas counts a whole loop's passes: its row says *pass N of M* by the pass's place, and the grid and the panel say your `number`, so the two agree only where the first pass is `1`. knobas counts nothing else, so hand the real number even where the window begins inside the loop. A `label` is a name, never the word *pass* nor *pass 1 of 6*, which knobas says before it: *pass 1 of 6 pass 1* reads wrong. Clause 44 refuses a pass with neither a `label` nor a `number`, a blank `number`, and a `number` beside a `label`. Only a pass may be left unnamed: a step always has its `label`, and its `number` is the order the run reached it. It has no passes, `loop` or `keeps` of its own, and clause 44 refuses one that has any of those three. A loop that found nothing has `loop` and no passes, and draws `×0`. One that ran once has one pass and draws `×1`. An older adapter's flat columns still draw, each a step.
- **A loop's own entries** are its entries outside every pass, those of its runs where it has them. Whatever is written there is drawn on the loop's row where it falls, before its passes, between two or after them, and never in a pass. The fixture's Count writes its list and `status` at its first entry, before pass `B01`.
- **`keeps`** (1.16.0, #2947), on a loop with passes, names what your engine keeps for it, each name once: its list by its base (`bays` for `bays[0]`, `bays[1]`), the entry it stands at, its counter. Their writes go in a muted box, *The loop's own, set by the engine*: in each pass, and on the loop's row at its own entries. They are never among the item's values, and the panel lists them apart while the loop or one of its passes is open. Clause 44 refuses `keeps` on a column with no passes and on a pass.
- **`called`** and **`lines`** (1.16.0, #2945). `called` is what the step called, as [chips](#table) in two parts, which *Step by step* draws under *It called*, each opening its address on your page. Hand a loop's call once with its `count`, and mark one your server no longer has `gone`, with no `path` or `state`: the fixture's rail lane has no *Restow*, so a rail *Lift* hands `{"name": "Restow", "gone": true}`. `lines` are its errors and warnings in order, each `{"tone": "err" or "warn", "text", "chips"}`: the folded row shows the first, the open row all of them, and an `err` line draws the row and its bar in that tone. A loop's column carries the lines of its passes too, so it shows the first problem inside it while folded. Clause 44 holds the tone, a text that isn't blank, and every chip as clause 48 holds a table's.

#### Writes and values

- **`writes`**, in the order they happened: a `name`, the `entry` it happened at, that entry's instant `at` in RFC 3339, and what the name held `before` and `after`. Leave `before` out where it had no value, and `after` where it is gone, as a local one is when its path ends. A write has at least one of them. `local` is the line of a name that only one path of the item sees, such as `local to Scan`. It is drawn beside the name, in a dashed row under the item's own names. Two paths may each hold a local `tries`: a name together with its line is one row, so give every write of it the same line, the one that drops it too. Send the drop at the entry where you first see the name missing. A local name you never drop is drawn as held to the last column.
- **`side`** (1.16.0, #2942) makes a write a parameter: `in` for one passed into the step, `out` for one it handed back. Without it the write sets the item's own value, as before. A parameter belongs to its column. In every view it holds only inside the column it was written in: no line after it, never in the panel, never drawn as gone. So send no write that drops one, and clause 44 refuses a parameter without `after`. A parameter is not a `local`.
- **`expression`** (1.16.0, #2942) is what produced the value, such as `$container`, at most 1 KiB (`view::EXPRESSION`). knobas draws it on one line under the value, whole on hover. Without one, nothing stands in its place.
- **A value** is text or a [loose file](#loose-files). A text has at most 64 KiB (`view::VALUE_TEXT`): cut a longer one and set `"cut": true`, and knobas says it is cut. A file names the loose file and what its chip `opens`: the chip's words, a path and a view state, for a message the tab that lists it with it picked. The same file may stand in several values of a view. knobas reads none of its bytes for this block until the reader opens it in the dialog.
- **A file's `tag`** (1.17.0, #2973) is a short quiet word knobas draws after the chip's words, to tell two files under one name apart: the end of a message's id, `"tag": "412"`, so a write reads *orderMessage 412*, *was orderMessage 411*. A list's entry that holds a file says its index and the tag alone, `[0000] 418`, not its name twice. It is at most 8 characters and not blank (clauses 38 and 44); leave it out where there is none. The fixture tags each message by the end of its id, `m5`. A timeline's changes draw it too. knobas drops it from a component built against 1.16.0 or earlier.
- **`keys`** and **`unset`** (1.16.0, #2944) name names for *Step by step*'s panel, each a name once and none blank (clause 44). A name in `keys` is one of the item's keys, and the panel tags it *key*. A name in `unset` is one the item declares that holds no value yet where the block begins: the panel lists it *not set yet* until a write sets it, and from there shows its value. A parameter is never in it, and neither is a name a loop keeps, which the panel never lists among the item's values. Leave either out where it names nothing.

#### What knobas works out

Hand none of these. knobas works each out from the columns and writes, so a window or an older read can't make them disagree:

- **Repeats.** A pass's parameter is drawn lighter where it equals the same name on the same side in the pass before, and a parameter that came back equal to what was passed in, in a pass or a step. Equal is the same text, cut alike, or the same loose file `key`. The group's heading counts them: *2, 1 as in the pass before*. The fixture's passes hand `pass` back as it was passed in.
- **Counts.** The folded row's `→ 5 ← 1 = 1` on *Changes*, a group's count, a list's entries, *pass 2 of 3* and `×3`.
- **Lists.** Names of the form `base[digits]` are one row `base` with its count, in the panel and in the loop's box. *Changes* and the value dialog list each entry by its full name.
- ***pass N of M*** where the window holds the whole loop. Under a loop the window cuts, at either end, a pass shows its label alone, or *pass 87* by its `number` where it has none, and the loop `×125+` ([A long item](#a-long-item)).
- **The run's length**, from the columns' `began` and `ended`.

#### Where it begins, opens and stands

- **`before`** holds the values that stood before the first column, under your label: `Start` where you know what the item started with. Each is a `name` and its `value`, and for a local name the `local` line its writes have, or it is drawn as another name. Leave `before` out where the block begins at the item's first entry and you don't know what it started with, and no column is drawn for it. The label may not be blank, and a name with its line stands there once. Put every name that held a value then in it, also one whose first write says so in its own `before`: without it here, no view draws the name in the columns before that write. A write at an entry before your first column counts as what stood there, so its value takes the earlier one's place under that label, and clause 44 fails one where you send no `before` to draw it in: give an entry that writes something a column of its own.
- **`focus`** is the entry the block opens on: the one the address names, where you read an `entry` or a `pick` from it, else the one the item stands at. Its column is in view when the grid opens, and *At a step* opens on it and follows it until the reader picks another. A block that has columns names it. Where its `window` leaves that entry out, name the newest entry it covers.
- **`stands`** is the entry the item stands at, whatever the block opens on: where a stopped item stopped, the newest of a running one. The grid draws its column in its tone and *At a step* marks it. Leave it out and knobas takes `focus` for it, which is wrong once the address opens the block on another entry. So send it always, also in a block over an earlier part that does not cover it: no column is then drawn so. `focus` and `stands` count in the item's whole record, as the columns do. A timeline's `focus` is a place among the entries it sends.
- **`window`** says the block covers part of a longer record: `{"first": 27, "last": 526, "total": 527}` for the newest 500 entries of 527, and knobas says *Showing entries 27 to 526 of 527*. Entries stay counted in the whole, so the first column then starts at 27, cut to the window where its pass began before it, and `before` holds what stood there, labelled *Before entry 27*. Leave it out where the block covers everything.
- **`earlier`** and **`later`** (1.17.0, #2959), beside a `window`, are the ways to the entries before it and back to the newest, each `{"label", "state"}` as a [timeline](#timeline)'s, which knobas draws after *Showing entries 27 to 526 of 527* ([A long item](#a-long-item)).

When the watch reads the address again, new columns and writes join and what is drawn stays where it is, so keep the entries a column covers the same from read to read, but for the newest column's and the one a window cuts.

The battery's clause 44 holds the block's shape ([testing.md](testing.md#the-batterys-clauses)). It cannot see whether every write of a local name has the same line, whether `at` is the entry's own instant, whether a text you cut says so, whether a column covers the same entries on the next read, or whether `began` and `ended` are instants in order. Nothing limits how many columns and writes you send, but knobas reads and parses the whole view again at every pace, and each write carries its value before and after. 500 writes of a 64 KiB text are a view of 62 MiB. So where a block has many writes, cut a text far below the limit, to a few KiB, and hand a large value as a [loose file](#loose-files), whose bytes cross only when the reader opens it.

### Picture

```json
{"type": "picture", "width": 1020, "height": 148,
 "file": {"key": "model-count", "path": "Count/model", "content_type": "image/png", "size": 2436,
          "unchanging": true},
 "marks": [
   {"x": 60, "y": 66, "width": 148, "height": 48, "shape": "box", "radius": 5, "label": "1", "tone": "ok",
    "tip": "Open, step 1 of 5", "state": {"tab": ["trace"], "entry": ["0"]}},
   {"x": 624, "y": 66, "width": 148, "height": 48, "shape": "box", "radius": 5, "label": "4", "tone": "err", "count": 3,
    "tip": "Compare, step 4 of 5, pass 3. Compare failed. The bay holds one container more than its plan.",
    "state": {"tab": ["trace"], "entry": ["9"]}}]}
```

An image with marks on it (1.14.0, #2866), such as your server's picture of a process model with the steps a process took. `file` is a [loose file](#loose-files): the view names the image and never carries its bytes. knobas reads them through your `loose_bytes` when the reader opens the tab that draws the block, keeps them for the session, and does not ask again on a watch read that names the same `key`. So mark the file `unchanging`, and give it a `key` that names this one picture in your whole source. knobas keeps the bytes by that key whatever address asked for them, so a key used for two pictures draws the first in both places. A changed picture needs a new key. `content_type` has to be there, one of `image/png`, `image/jpeg`, `image/gif` and `image/svg+xml`.

`width` and `height` are the image's own size in pixels. Send both where you know them, and knobas keeps the picture's room before the bytes arrive. Clause 45 fails one without the other. knobas draws the picture as wide as the block and never larger than its own size, on a light plate in either theme.

An SVG may be one you write yourself. Give its root a `width`, a `height` and a `viewBox` of the size your marks are measured in, and send the same `width` and `height` in the block. knobas takes out what is not plain drawing and loads the rest as an image. Scripts, `<use>`, `<foreignObject>` and animations are gone, so draw a repeated shape again where it stands. `<style>`, markers, gradients, `<text>` and an `<image>` whose data is in the file stay. Nothing outside the file is loaded, so a text is drawn in a font of the reader's machine: name a generic family, and give a text that must fit its box a `textLength`.

A mark is a box in the image's pixels, measured from its top-left corner, with `label` on a badge. Its `x`, `y`, `width` and `height` are whole numbers from 0 up. A fraction or a minus does not parse and fails the whole view, so round them first. knobas draws the mark in `tone`, and it stays on its item as the picture is scaled. `count` says how often what it marks happened, at least 1, and is drawn beside the label as *×3*: mark a loop's step once with how many passes ran it. `tip` is said on hover and is the mark's name to a screen reader, as a step's is: name the step and its state. Without one, the mark is called by its label and count, and hovering says nothing. `state` is the view state a press opens on the same path, as a step's is, and every key it sets must be one of your `state_keys`. `shape`, `radius`, `count`, `tip` and `state` may be left out. Send the marks in the order the item reached them: knobas draws them in that order, and in the [dialog](#the-picture-as-a-dialog) `J` and `K` walk them so. The mark the ring stands on is drawn last, on top.

`shape` says what the item in that box looks like, and knobas draws the mark as it (#2902): the line is 2 px wide at every scale and the shape is filled with a light tint of the tone. `box` is the box itself, its corners rounded by `radius`. `ellipse` fills the box, so an event drawn as a circle is an `ellipse` in a square box. `diamond` runs through the middles of the box's four sides, for a gateway. The badge stands where the shape begins: on a box's top-left corner, on an ellipse's outline at its upper left, on the middle of a diamond's upper-left side. A mark with no `shape` is its box's outline with no tint, which puts a square around a circle, so name the shape wherever you know it. `radius` is in the image's pixels, as the box is, and goes with `box` alone. Leave it out for square corners. It is a whole number from 0 to half the box's smaller side, and clause 45 refuses any other, or one on a mark that is no `box`.

Where your boxes don't fit the picture you have, send no marks and say why in a [note](#note) above it. A wrong mark misleads. knobas adds no line of its own. Where the picture is too large or gone, knobas says so in its place and the rest of your view stands. Where your `loose_bytes` fails, it says *Could not read the picture*, your error's words and *Read again*, so name in the error what did not answer. An item's detail draws no picture, only a line saying so: hand the block on your page.

#### The picture as a dialog

```json
{"type": "picture", "dialog": "Model", "width": 300, "height": 456,
 "file": {"key": "model-count-upright", "path": "Count/model-upright", "content_type": "image/png", "unchanging": true},
 "marks": [
   {"x": 76, "y": 44, "width": 148, "height": 48, "shape": "box", "radius": 5, "label": "1", "tone": "ok",
    "tip": "Open, step 1 of 5", "state": {"step": ["0"]},
    "detail": {"facts": [{"label": "Kind", "value": "Start", "tone": null}]}},
   {"x": 76, "y": 124, "width": 148, "height": 48, "shape": "box", "radius": 5, "label": "2", "tone": "ok", "count": 3,
    "tip": "Locate, step 2 of 5, pass 3", "state": {"step": ["1"]},
    "detail": {"facts": [{"label": "Kind", "value": "Lookup", "tone": null},
                         {"label": "Passes", "value": "3", "tone": null}],
               "called": [{"context": "Count", "name": "Count bays", "count": 3,
                           "path": "transfer/rail-19956946", "state": {"tab": ["variables"], "step": ["1"]}}]}}]}
```

A picture with `dialog` (1.16.0, #2949) is the item's model, drawn over the page and never inline. `dialog` is the words of its button, such as *Model*, and may not be blank. knobas draws the button in the page head and binds `M` while the tab's view holds such a picture. So send the copy on every tab's view where the reader should reach the model. Give it the same file `key` as the picture another tab draws inline, and knobas reads its bytes once a session for both. The fixture sends a *Model* copy on every tab of a transfer, from 1.17.0 on the flow's upright picture, which its *Overview* draws inline in a 380-pixel side column, and keeps the wide picture inline on *Diagram* (`pictures.rs`). A model the side column holds reads best drawn upright, its steps one under the other, at most about 340 pixels wide.

- **The drawing gets all the room** (#2981): the dialog is as large as the window allows, and the drawing is drawn whole in it and centred. A picture of `image/svg+xml` grows up to twice your `width` and `height`, so its words stay in proportion to the page's; a PNG, JPEG or GIF stands at its own size at most. One too large to read whole, under half its own size, opens at its own size with the step the address is on in the middle. The wheel zooms at the pointer, a drag moves it, `+` and `-` zoom, `0` shows it whole again, and three buttons in its corner do the same. `⌘` with the wheel and a pinch zoom the drawing too, not the window. A mark's badge keeps its size at every zoom. So draw the model at the size its words read well at, and send that size.
- **The ring** stands on each mark whose every state key matches the address, or on *Step by step* the step knobas opened itself where the address names none ([above](#the-open-step-pick)), so set only the keys that name the mark's step, as the fixture sets `step`. A pass's `pick` value, `9/27`, matches a mark that names its loop's entry, `9`. Where a mark's key equals the address's, that match comes first. **A press on a mark goes there at once** (#2977): it closes the dialog and sets the mark's `state` over the address, keeping the tab and every other key. So from *Step by step* it opens the step there, and from *Changes* there. A touch screen goes the same way. A drag that ends on a mark is no press on it. `J` and `K` pick the marks in the order you sent them, move the ring onto every mark of the picked step and bring it into view. `Enter` goes to the picked one, as *Go to this step* in its card does. `Esc` closes it and changes nothing. This overtakes #2939's story 63, where a press only picked a mark and filled a pane, and *Go to this step* or `Enter` went there.
- **The card** (#2981) stands beside the mark under the pointer, or beside the one `J` and `K` picked, never on it, and inside the dialog. It says the mark's `tip` under its badge, the first four of its `facts`, each value cut to one line and said whole on hover, how many more there are, and the chips of what it `called`, wrapped and never cut. A mark with forty facts draws a card no larger than one with four, so put first what a reader looks for. The pointer can move from the mark into its card, so its chips can be pressed. With nothing under the pointer and nothing picked with `J` or `K` there is no card, only the drawing.
- **`detail`** on a mark is what its card draws under the mark's `tip`: `facts`, each a `label`, a `value` and a `tone` as a facts block's, and `called`, chips of what the step called, as a [table's](#table). A mark without `detail` draws its `tip` alone. Clause 45 refuses a detail with neither, a fact with a blank label, and a chip clause 48 would refuse.
- **A chip walks down from model to model** (#2981). A press on a chip in the card opens the address it names with the model still open, now that item's own, once its view is drawn. Where that view holds no picture with `dialog`, its page opens alone. History steps while the dialog is open: `⌘[` and the mouse's back button come up to the model the chip was pressed in, still open, and `⌘]` goes down again. knobas keeps the open dialog with each step of history, not in the address, so a pasted address opens no model, and `Esc` closes it for that step. So send the model on every tab of each item a chip can lead to, as on the item it was pressed on.
- **Numbers.** A dialog mark's `label` is the `number` of the [column](#columns) it opens, so the mark and *Step by step*'s row say the same: the fixture's Count is step `2`, and each of its loop's three boxes says `2` with `count` 3. The fixture's inline picture on *Diagram* keeps 1.14.0's numbers, the flow's own steps `1` to `4`, because its marks open *Trace* at an entry and not a step. Choose one numbering for each picture and keep it.

- **`heading`** (1.17.0, #2976) heads the dialog where it says more than the button, `"heading": "The model, version 12"`, and the button keeps `dialog`'s words. knobas composes no heading of its own: without one the dialog is headed with `dialog`'s words. Only beside `dialog`; clause 45 fails a blank one, and one on a picture with no `dialog`. knobas drops it from a component built against 1.16.0 or earlier.
- **Before the bytes come**, the dialog keeps the drawing's room from your `width` and `height`; without them it places the drawing once the image is read. Every picture drawn inline still stands at its own size at most.

knobas drops `dialog` and `detail` from a component built against 1.15.0 or earlier, whose picture is drawn inline as before.

The battery's clause 45 holds the file, the sizes and the marks, and a dialog's words and each detail. `SourceView::check_pictures(&state_keys)` is the same check for a unit test ([What knobas checks](#what-knobas-checks)). The battery reads only the first item of each kind, so call it on the items whose marks are unusual: one in a loop, one with no marks, one whose marks carry details.

### Form

```json
{"type": "form", "item": "yard:lane-reefer", "title": "Lane settings",
 "fields": [
   {"id": "key", "label": "Key", "read_only": true, "kind": {"type": "text", "value": "lane-reefer"}},
   {"id": "note", "label": "Note", "description": "Shown to whoever works the lane.",
    "kind": {"type": "long_text", "value": ""}},
   {"id": "speed", "label": "Speed limit", "hint": "km/h", "kind": {"type": "number", "value": "25"}},
   {"id": "mode", "label": "Mode", "kind": {"type": "choice", "value": "steady",
    "options": [{"value": "steady", "label": "Steady"}, {"value": "rush", "label": "Rush hours"}]}},
   {"id": "night", "label": "Night shifts", "kind": {"type": "on_off", "value": false}},
   {"id": "gate", "label": "Gate code", "kind": {"type": "secret", "set": true}}],
 "save": {"id": "save_lane_settings"}, "test": {"id": "test_lane_settings"}}
```

An entry's fields and one *Save* (1.15.0, #2872), such as the settings of something your server keeps. The fixture draws one on each lane's *Settings* tab (`src/lane_settings.rs`); the example above is the reefer lane's, shortened. Each field has an `id`, the name its value is handed on under, a `label`, and its `kind` with the value your server holds:

| `kind` | It holds | knobas draws |
|---|---|---|
| `text` | `value`, one line | a field of one line |
| `long_text` | `value`, several lines | a field of several lines |
| `number` | `value`, as text: a number, or empty for none | a field; *Save* and *Test* stay off while it doesn't parse as a number |
| `choice` | `value`, one of its `options`, each a `value` and a `label` | a choice of the labels |
| `on_off` | `value`, `true` or `false` | a checkbox |
| `secret` | `set`, whether a value is set, and never the value (#2875) | an empty field that says *set* or *not set* ([below](#a-secret-and-a-save-sent-directly)) |
| `loose_file` | `file`, a [loose file](#naming-one) named by its key and path, and never its bytes (1.16.0, #2883) | the file's path, *Edit*, which opens its text in an editor, and *View* ([below](#a-loose-file-in-a-form)) |

A `description` and a `hint`, such as a unit, are drawn with the field. A `read_only` field is drawn and never edited, and *Test* and a direct *Save* send it as read. `title` names the form. `item` is the entity id the form writes to; leave it out and the form targets the address it stands on, as a page head's action does, and its writes carry the address ([Writes](#writes)).

knobas marks each field the reader changed with what it was and what it is, offers *Reset*, and keeps *Save* off while nothing changed or a number doesn't parse, saying why. A draw from the mirror draws every field read-only, with *Save* and *Test* off, until your answer lands.

#### *Save*, queued

`save` names a source action your descriptor declares in `source_actions`, with an optional `label` (*Save* where none is given) and `disabled`, your reason it can't be pressed now. While the reader typed no secret, *Save* goes through knobas' write queue as any source action does, on `item`. It carries only the changed fields, each new value as text under its `id`, an `on_off` as `"true"` or `"false"`, and from 1.17.0 (#2935) each one's value as read beside it: one JSON object of text by field id, under `"knobas:read"` (`READ_FIELD`). The value as read is the one the reader last saw on the form, a read under the watch included. Where an earlier *Save* of the same item and action is still on its way, it is the value that one is going to store for the field (#2966): the reader read 25, saved 30 and then 35, and the second save says it read 30. The fixture's feeder lane, its speed limit set to 30 from 40, reaches your `write` as:

```rust
WriteOp::SourceAction {
    entity: "yard:lane-feeder".into(),
    id: "save_lane_settings".into(),
    fields: [
        ("speed".into(), "30".into()),
        ("knobas:read".into(), r#"{"speed":"40"}"#.into()),
    ]
    .into(),
}
```

A field that is not in `fields` keeps the value your server holds, so read only what is there, and store nothing under a key that starts `knobas:`. Before you store, read the entry and check each changed field: a value that is neither the one read nor the one to store changed on your server since the form was read, and storing would overwrite it unseen. Refuse such a save with `moved` (`SourceError::Moved`). `WriteOp::moved_since_read`, handed each field's label and the value your server holds now, answers it for you: `current` names each field that moved with its value now, a line each, and `base` holds every changed field's value now as `"knobas:read"` spells it. The same save made against a form that read 35 km/h, `{"speed":"35"}` as read, is refused by the fixture as `Moved { base: r#"{"speed":"40"}"#, current: "Speed limit: 40" }`. knobas holds it and draws *Yours*, each changed value as read and as set (`Speed limit: 35 → 30`), beside your `current` under *On the source now*. *Send mine anyway* sends it again with `base` as its values as read, so it stores unless the field moved again. A value already stored is no move, so a save delivered twice stores once. A save with no `"knobas:read"` is one from an older knobas: check it as you did before 1.17.0. A component built against 1.16.0 or earlier is never handed the key.

The queue also holds the write where the item changed in knobas' mirror after the reader saved, which reads the whole item and not the fields. From 1.21.0 (#2966) it stops doing so for an action you list in the descriptor's [`compares_read`](reference/descriptor.md#compares_read): your `Moved` is the hold, and the queue holds such a save only where the item left the mirror. List it only if your `write` makes the check above for every field the save carries. knobas echoes the write on the form, *Save queued* and then *Save sent*, and once it lands reads the page again: draw the values your server now holds.

#### *Test*, a direct call

`test`, where you give one, draws *Test* beside *Save* (#2874). It names a source action your descriptor declares in `source_actions` and in `direct_actions` as a check, `{"id": "test_lane_settings", "check": true}`, with an optional `label` and `disabled`. A check changes nothing at the source. knobas sends it directly through [`direct-action`](reference/interface.md#interface-direct-actions-exported-optional-since-1150), never queued, with every field of the form in its order, each as read and as edited, whether or not the reader changed any. Your `disabled` or a number that doesn't parse holds it off, as do a draw from the mirror and a *Test* or direct *Save* still out. The fixture's *Test* refuses a speed limit over 40 km/h. Pressed on the reefer lane with 45 typed, it sends:

```json
{"id": "test_lane_settings", "entity": "yard:lane-reefer",
 "fields": [
   {"kind": "plain", "id": "key", "read": "lane-reefer", "edited": "lane-reefer"},
   {"kind": "plain", "id": "name", "read": "Reefer lane", "edited": "Reefer lane"},
   {"kind": "plain", "id": "note", "read": "", "edited": ""},
   {"kind": "plain", "id": "speed", "read": "25", "edited": "45"},
   {"kind": "plain", "id": "mode", "read": "steady", "edited": "steady"},
   {"kind": "plain", "id": "night", "read": "false", "edited": "false"},
   {"kind": "secret", "id": "gate", "set": true, "edited": null}]}
```

and the fixture answers:

```json
{"answer": "refused", "reason": "Reefer lane can't be set faster than 40 km/h: 45 km/h is over it"}
```

A plain field is `{"kind": "plain", "id", "read", "edited"}`, both text and the same where the reader left the field alone. A secret is `{"kind": "secret", "id", "set", "edited"}`, its `edited` null unless the reader typed one, so *Test* gets a secret only where it was typed. A form that names no `item` sends its address beside `entity` as `address`.

Answer `done`, with a `line` (a `tone` and a `text`) where you have one to say, or `refused` with your reason. knobas draws the answer in the form's foot, before its buttons: your line, *The test passed. Nothing was saved.* where you send none, or *The test failed:* and your reason. It stays until a field changes, a read changes a value it sent, or *Test* is pressed again. A failure is an error, as a write's is, said after *Could not test:*. One that went out and got no answer, `unconfirmed`, is said as *No answer from the source: it may have been stored*, and knobas never sends it again. knobas reads nothing after a check, so change nothing in one. While the source did not answer its last read, *Test* fails at once, saying so, and nothing is sent.

#### A secret, and a *Save* sent directly

A `secret` field (#2875) carries no value, only whether one is `set`. Never hand the secret back, in the view, the item's payload or a log line. knobas draws the field empty, says *set* or *not set* with it, and lets the reader show what they typed. Left empty, it is unchanged.

A *Save* while the reader typed a secret is a [direct write](../../CONTEXT.md#direct-write): no queue may hold a secret, so knobas sends your `save` action directly through `direct-action`, with every field as read and as edited and the secret as typed. Declare it in `direct_actions` too, without `check`: `{"id": "save_lane_settings"}`. It stays in `source_actions`, and a *Save* with no secret typed is still queued, with the changed fields alone and never a secret. The fixture's reefer lane, its gate code typed and its speed limit set to 30, sends:

```json
{"id": "save_lane_settings", "entity": "yard:lane-reefer",
 "fields": [
   {"kind": "plain", "id": "key", "read": "lane-reefer", "edited": "lane-reefer"},
   {"kind": "plain", "id": "name", "read": "Reefer lane", "edited": "Reefer lane"},
   {"kind": "plain", "id": "note", "read": "", "edited": ""},
   {"kind": "plain", "id": "speed", "read": "25", "edited": "30"},
   {"kind": "plain", "id": "mode", "read": "steady", "edited": "steady"},
   {"kind": "plain", "id": "night", "read": "false", "edited": "false"},
   {"kind": "secret", "id": "gate", "set": true, "edited": "7421"}]}
```

and the fixture answers:

```json
{"answer": "done"}
```

Find what changed yourself, where `read` and `edited` differ, and check inside the action that the item hasn't moved since it was read, before you send anything: knobas compares nothing for a direct write. A secret's value as read is its `set`. The fixture compares each setting's `read` and the gate code's `set` with the lane as it is now, and refuses with the first that moved. Answer `done`, with a `line` where you have one to say (knobas says *Saved.* where you have none), or `refused` with your reason, which knobas says after *Not saved:* while the form keeps the reader's input; a failure is said after *Could not save:*. While the source did not answer its last read, a direct *Save* fails at once, saying so, and nothing is sent, as *Test* does. While the call is out the form says *Saving…* and none of its fields can be changed. After `done` knobas drops the typed secret, reads the form's `item` back as a refresh does, with no run after it (a sync it stopped to go first is started again), and reads the page again (a form that names no `item`: the page alone). After a refusal or no answer it reads the page again too, so a *Save* refused because the item moved shows what the item holds now and can be sent again at once. So let the item's payload say whether a secret is set, as the fixture's lane says `"gate": true`, and never what it is. A call that went out and got no answer is said as one that may have been stored, and knobas never sends it again.

The host holds a direct call as it holds a password write ([interface.md](reference/interface.md#interface-direct-actions-exported-optional-since-1150)): every log line you write during it is dropped, none of its requests is sent a second time, and every secret value it carried is redacted from your error and from your answer's `line` and `reason`. The fixture logs the code it was handed, and the host drops that line.

#### Under the watch

Set the page head's `pace` to `1m` on the address that draws a form, so the watch reads it once a minute. A read lands field by field: a field the reader hasn't touched takes your new value, and one they edited keeps their input and says *Now 30 on the source* where your value under it changed (a secret says *Changed on the source* where whether one is set changed). While a field holds unsaved input, leaving the page asks the reader first. *Discard* drops a *Test* or direct *Save* still waiting behind the source's reads in flight, never sent; one already out can't be called back, so a direct *Save* already sent still lands at your source, and its answer is drawn nowhere. You draw nothing for either: send the values your server holds on every read. The fixture's lanes are under inspection from each hour's 40th minute to its 45th, which changes their note and night shifts, so you can watch a read land under an edit.

#### The history beside a form

There is no history block (#2876). To show the versions an entry went through, as the fixture does for a lane, draw one `side_panel` after the head: its `panel` a [table](#table) of the versions, its `main` the form. The feeder lane after the save above:

```json
{"type": "side_panel", "width": {"type": "wrap", "px": 440},
 "panel": {"type": "table",
   "columns": [{"label": "Version", "kind": "key"}, {"label": "Saved", "kind": "instant"},
               {"label": "Changed", "kind": "text"}],
   "rows": [
     {"key": "Version 2", "entity": "yard:lane-feeder",
      "cells": [{"type": "key", "key": "Version 2", "second": "current"},
                {"type": "instant", "at": "2026-12-01T12:00:00Z"},
                {"type": "text", "text": "Speed limit 30"}]},
     {"key": "Version 1", "entity": "yard:lane-feeder",
      "actions": [{"write_op": "source_action", "label": "Revert…",
                   "values": {"id": "revert_lane_settings", "version": "1"},
                   "confirm": "Revert Feeder lane to version 1? Its settings are set as they were then and kept as version 3. Version 2 stays in the history."}],
      "cells": [{"type": "key", "key": "Version 1", "second": null}, null,
                {"type": "text", "text": "First settings"}]}]},
 "main": {"type": "form", "item": "yard:lane-feeder", "title": "Lane settings"}}
```

- One row per version, newest first. Its `key` and its key cell say `Version N`, its `entity` is the form's `item`, so a row's action writes to the entry, and it has no `path`, since a version opens nothing.
- The newest says `current` in its key cell's `second`, or `current, back to version N` after a revert; an older revert says `back to version N`. Say it in words: a table's state cell draws only a glyph.
- *Changed* names each field that changed as its label and the value it took, such as `Speed limit 30`; the row below holds what it was. Say `nothing` for an empty value, a choice by its option's label, an on/off as `on` or `off`, `First settings` for the first version and `Nothing changed` where a save changed nothing. A secret that changed is `Gate code changed`, never the code. A table cell is cut at its end, never wrapped, so keep it short.
- *Revert…* is a row action on every version but the newest: a source action you declare, the version in its `values`, and a `confirm` sentence, which knobas asks before it queues the write. It is queued like every row action, echoed on its row, and the page is read again once it lands, so the form and the history change together. Keep a revert as a new version, so the version in use stays in the history. Where the entry holds a version's values again, draw its *Revert…* disabled with your reason (the fixture's: *The lane holds these settings now.*) and refuse it in `write` too.
- From 1.18.0 (#3019), an earlier version's row can also offer a *Preview* button as a row link (`"links": [{"label": "Preview", "path": "…", "state": {"version": ["1"]}}]`) beside *Revert…*, opening the form's own address with a view state that returns that version's values as [proposed values](#proposed-values).
- Give the panel a `wrap` width of at least what the table needs: every column's least, 102 px where a row has a link, and what its actions need, which is at least 46 px for a *…* that holds them. A narrower panel cuts the table's last columns, never its links or actions ([Table](#table)). A `between` width takes its most before the form gets any of the rest, which squeezed the form to 260 px on a 1,100 px window.

#### Proposed values

From 1.18.0 (#3019) a form can hold values the adapter proposes, such as an earlier version from its history, which knobas sets into the fields as if the reader had typed them:

```json
{"type": "form", "item": "yard:lane-reefer", "title": "Lane settings",
 "proposal": {
   "from": "The values of version 1.",
   "dismiss": {"scope": ["reefer"], "tab": ["settings"]},
   "unchanged_secrets": ["gate"]
 },
 "fields": [
   {"id": "speed", "label": "Speed limit", "hint": "km/h",
    "kind": {"type": "number", "value": "30", "proposed": "25"}},
   {"id": "gate", "label": "Gate code", "kind": {"type": "secret", "set": true}}
 ],
 "save": {"id": "save_lane_settings"}}
```

- Each editable value field (`text`, `long_text`, `number`, `choice`, `on_off`) takes an optional `proposed` of the same type as its `value` (`bool` for `on_off`). knobas sets each differing proposed value as an edit, marked with what the field was (*was X*), enables *Save* and *Reset*, and treats it as an edit when a watch read lands meanwhile.
- `proposal` is required whenever any field carries `proposed`. `from` says where the values come from in your words; knobas draws it over the form followed by *Nothing is saved yet.* and *Dismiss*, and brings the form into view. `dismiss`, optional, names the view state on the same page and path that *Dismiss*, *Reset*, and a landed *Save* return to.
- Leaving the preview (or pressing *Preview* on another row) asks nothing while the reader has not typed anything themselves; once they change a field, leaving asks once (*Discard your changes?*).
- A `secret` field can never carry `proposed`, since no view holds a secret. Name the ids of any `secret` fields that differed in the proposed version in `proposal.unchanged_secrets`; knobas names them by their labels in the banner and says they stay as they are.
- Clause 53 holds `proposed` and `proposal`: `proposed` only on editable fields and only with a `proposal` on the form, a proposed number finite or empty, a proposed choice among its options, `proposal.from` not blank, `proposal.dismiss` setting only keys your page names in `state_keys`, and each id in `unchanged_secrets` naming a `secret` field of the form once. `SourceView::check_form_proposals(&keys)` is the same check for a unit test. A component built against 1.17.0 or earlier has `proposal` and every field's `proposed` dropped by the host.

#### Direct only, the ask and the address after

From 1.16.0 (spec #2879) a form can recover something rather than store settings: the fixture's waiting transfer offers *Recover with changes…* as a link on its *Problem* block, which opens the transfer's address at `tab=recover`.

- **Direct only.** Declare the `save` action `{"id": "recover_with_changes", "only": true}` in `direct_actions` ([descriptor.md](reference/descriptor.md#direct_actions)). knobas then always sends *Save* through `direct-action`, with every field as read and as edited, whatever changed, and never queues it.
- **The ask.** `"save": {"id": "recover_with_changes", "label": "Recover…", "ask": "Recover transfer rail-4711"}`. On the press knobas asks once, completing your sentence head with the labels of the changed fields: *Recover transfer rail-4711 with changes to status?* Without `ask`, *Save* asks nothing.
- **The address after.** `"after": {}` names a view state on the same page and path, here the transfer's *Overview*, which knobas opens once a direct write is done. Without it the form stays and is read again.

Check inside the action that the target hasn't moved since the form was read: the fixture holds a read-only field with the step the transfer waits at and refuses with a reason where it waits elsewhere or no longer waits. After a done direct write knobas reads the item back and, where its kind declares resting states, follows it until it rests. A component built against 1.15.0 has `only`, `ask` and `after` dropped. The battery's clause 49 holds a direct-only action to no `check` and off every button knobas queues, an `ask` to words, and `after` to keys your page names in `state_keys`. Draw such a form on a page, never on an item's detail, which sends nothing directly. While a direct-only *Save* is out knobas says *Recover, sending…*, and its answer in the button's words as you wrote them: *Recover, done.* where you send no `line`, *Recover refused: …* with your reason, *Could not send Recover: …* with the error, and, while the source did not answer its last read, that *Recover* was not sent. It never inflects your label, so write one that reads well before a comma. End it with `…` where the *Save* has an `ask`, as any label that asks first ends: the button reads *Recover…*, and wherever knobas quotes it, the dialog's primary and every line above, it drops that last `…` and nothing else.

#### What holds a form

The battery's clause 46 holds every field's `id` not blank, apart from the form's others, and neither `id` nor one that starts with `knobas:`, which knobas uses itself; each label not blank; a choice's value among its options; a number's value a number or empty; `save` (and `test`) a source action you declare; `test` one you declare in `direct_actions` as a check; and, on a form with a `secret` field, `save` one you declare in `direct_actions` with no `check`. `SourceView::check_forms(&source_actions, &direct_actions)` is the same check for a unit test. Clause 47 holds `direct_actions` themselves: each one of your source actions, named once, and every source action you don't declare there refused by `direct_action` by name. Install holds the first half too (the **direct actions** rule), and the local check names each action you send directly; handed an instance (`--views`), it holds every form your pages draw to clause 46 as well ([What knobas checks](#what-knobas-checks)). The battery never sends an action you declare direct, so send *Test* and a direct *Save* yourself, against a test instance ([testing.md](testing.md#writes)), and read the item back after the save. Clause 59 holds `compares_read` to source actions you declare, each named once (install's **compares read** rule too); that your `write` does compare is yours to show, with `refuses_a_moved_save` against a test instance ([testing.md](testing.md#writes)). Clause 49 holds a direct-only action, the ask and the address after ([above](#direct-only-the-ask-and-the-address-after)), clause 50 a loose-file field ([below](#a-loose-file-in-a-form)), and clause 53 proposed values and `proposal` ([above](#proposed-values)); the local check's `--views` holds all three.

### A loose file in a form

From 1.16.0 (spec #2879, #2883) a form's field may hold a [loose file](#loose-files), so a reader can change a message before they recover the transfer that waits on it. The field names the file as a file list does and never carries its bytes:

```json
{"id": "desadvOut", "label": "desadvOut",
 "kind": {"type": "loose_file",
          "file": {"key": "reefer-89806313-m4", "path": "Load/desadvOut", "content_type": "text/plain", "size": 121}}}
```

The fixture's recovery form (`src/recovery.rs`) draws each text variable of the waiting transfer as a text field and each message variable as such a field, its `file` the message the variable holds now (`messages::current_file`).

What knobas does with it:

- **Reads it once, when the form opens.** knobas reads the bytes through your `loose_bytes`, once while the form is drawn, by `key`; a read under the watch that names the same key reads nothing, and a new key is read once. An `unchanging` file comes from the session's read cache. No byte of it enters the view, the held read or a backup.
- **Edits it as text.** *Edit* opens the bytes in an editor, read as UTF-8. Where they aren't valid UTF-8, knobas offers *Read as Windows-1252* until the reader types, and saves the text in the set the reader read it in. It refuses to edit a binary file (a NUL byte, or a format known by its first bytes, such as gzip), a file longer than the read's cap, a file gone, and a read that failed, and says why. It keeps *Save* off while the text holds a character the set can't hold (*Line 3 holds "ő", which Windows-1252 can't hold.*) and while the reader edits bytes that aren't UTF-8 read as UTF-8.
- **Lets the reader check the edit** (#2884). *View* draws the text as edited in the viewer, read-only, with *Render as* and the pipeline; the fixture's `invoiceOut`, the XML with a PDF inside, is on every transfer waiting at its third step or later. A chain built there is for looking: your action gets the raw edit, never what a chain gave. A changed file also offers *Show changes*, the line diff of the text as read and as edited. Nothing for you to declare.
- **Marks it changed, without sides.** A changed file is marked *changed*, its label joins the [ask](#direct-only-the-ask-and-the-address-after), and a key that moves under an edit says *Written again on the source*.
- **Sends it directly.** A changed file makes *Save* a direct write, as a changed secret does: it never enters the queue. A done direct write drops the edit with the secrets.

`direct-action` hands each loose-file field as a bytes value:

```json
{"kind": "bytes", "id": "desadvOut", "read": "reefer-89806313-m4", "edited": "RURJX0RDNDAgODAwIDAwMDAwMDAw…"}
```

`read` is the file's key as the form read it. `edited` is the bytes as edited, base64. A field the reader left alone carries the bytes as read, so compare them yourself, as you compare a plain field's `read` and `edited`. `edited` is `null` only where knobas never read the bytes whole: too large, gone, or a failed read. In Rust, `DirectField::Bytes { id, read, edited }`, and `DirectAction::bytes(id)` gives the bytes. The host refuses a bytes value past 50 MiB and hands none to a component built against 1.15.0, whose loose-file fields it drops from the view.

Two things are yours:

- **Check that the target hasn't moved.** knobas compares nothing. The fixture's `messages::rewrite` refuses where the variable's key is no longer `read`: *desadvOut of reefer-89806313 is reefer-89806313-m4-r1 now, not reefer-89806313-m4: it was written again since the form was read.* It checks every message before it writes any. Where the bytes differ from the version read, it writes a new version, `reefer-89806313-m4-r1`, which `follows` the one before at the same `path`, so *Messages* lists it as written again and offers *Compare with before*. Write a changed file as a new version and never over the one read.
- **Keep the bytes out of your errors.** The host drops every log line you write during a direct action, and takes out of your error and your answer's `line` and `reason` every run of 8 bytes or more of a loose file the action carried, read as UTF-8 and, where the file isn't UTF-8, as Windows-1252. A shorter quote, or one you escaped or encoded first, gets through. So name the field and the fault, never the content: *ordersOut is no EDIFACT interchange*, not the segment it starts with. The fixture quotes that segment in ISO 8859-1 on purpose, so a test can see the host take it out; don't copy it.

The battery's clause 50 holds each loose-file field's `key` and `path` not blank, and a form that holds one saved by an action you declare in `direct_actions` with no `check`, on your page and on every item's detail. `SourceView::check_loose_fields(&direct_actions)` is the same check for a unit test.

### Call tree

From 1.17.0 (#2982) a view may hold a `call_tree` block: items under the items that started them, one of them the item the page shows. A reader jumps up and down in it, from a process to the one that called it and to the ones it called. The fixture's reefer transfer three levels down, on its *Overview* in the panel *What started it and what it started* ([An item's way in](#an-items-way-in)), shortened:

```json
{"type": "call_tree", "rows": [
  {"key": "rail-19956958", "chip": {"context": "Rail lane", "path": "transfer/rail-19956958"}, "rows": [
    {"key": "feeder-39913916", "chip": {"context": "Feeder lane", "path": "transfer/feeder-39913916"}, "rows": [
      {"key": "reefer-89806311", "here": true,
       "chip": {"context": "Reefer lane", "path": "transfer/reefer-89806311"},
       "quiet": [{"type": "instant", "at": "2026-12-01T11:57:00Z"}],
       "rows": [{"key": "reefer-89806311/boxes", "chip": {"context": "Reefer lane", "name": "Weigh box", "count": 130},
                 "unsent": {"count": 130}}]},
      {"key": "reefer-89806312", "unsent": {"count": 1}}]},
    {"key": "feeder-39913917", "unsent": {"count": 2}}]}]}
```

`rows` are the tops, each a row with the rows it started under it. A row has:

- **`key`**, apart from every other row of the tree, the rows a branch read brings included. knobas keeps a row folded or open by it while the reader jumps, so give an item the same key on every address that draws it.
- **`chip`**, what it is, the [chip in two parts](#table) a table's cell holds: `context` (a scenario) and `name` (a process model), and `count` where the row is the same thing started many times (`create api ×130`). A press on the chip opens its `path` and `state` on the same page; a press anywhere else on the row folds or unfolds it. A chip with no `path` leads nowhere, and a `gone` one says *no longer on the server*.
- **`state`**, `{"word", "tone"}`, drawn as a state is in a table, and up to two **`quiet`** values after it, typed as a table's cells are: `text`, `mono`, `number`, `instant`, `duration`, `size` or, from 1.21.0 (#3014), `length`. A clock time and a length, say. knobas says each in its own words. Most of what a server starts takes less than a second, which a `duration` says as `0s`: hand `{"type": "length", "ms": 842}`, said as a table's [`length`](#an-items-way-in) is, `842 ms`, with `since` while it runs. knobas drops a quiet `length` from a component built against 1.20.0 or earlier, in a tree and in a branch read.
- **`below`** (1.19.0, #3039), `{"word", "tone"}`, the loudest state among whatever stands under the row, sent or not, apart from its own `state` (*1 failed under it*, `err`; *waiting for recovery under it*, `warn`). Left out where nothing under it needs saying. The source says it — knobas does not work it out — so a folded or `unsent` row can still show that something beneath it failed. Drawn the same way as a [table's `state` cell](#table) (#3041) so a reader learns it once, in the mark's one yellow-green whatever `below`'s tone (#3044): a tick in it when the row's own tone is `ok` and `below` is louder, a small corner dot in it on the row's own glyph when non-`ok`, or a small dot in it where the row has no `state` of its own. `word` is in the title and accessible name, folded and open alike, and the mark is redrawn in place under the watch. A component built against 1.18.0 or earlier has `below` dropped from its views and branch reads. The fixture's yard draws one where a rail and feeder transfer that ended well stand over a failed reefer (`rail-19956957` → `feeder-39913915` → `reefer-89806310`).
- **`rows`**, its children you sent, or **`unsent`**, `{"count"}`, that it has children you did not send, with their number where you know it. Never both.
- **`here`** on exactly one row: the item the page shows. knobas draws it marked and not as a link.

A row you can't say an item for is a **`line`** in place of a chip, on a row of its own with nothing else: *What started it is no longer on the server*, *Looking for what started it*. The fixture draws one above a feeder whose rail transfer the yard's log no longer reaches.

What knobas does with it:

- **Opens on the row `here`.** The way from the top down to it is open, and so is what it started. Every other row starts folded, sent or not. Send the rows on the way with all their children, and the rest with `unsent`.
- **Reads a branch when it is opened.** A row with `unsent` asks your `page-branch` for its children when the reader opens it (`Source::page_branch`, in the WIT [`page-branches`](reference/interface.md#interface-page-branches-exported-optional-since-1170)), handed the address and the row's `key`. Answer them as the tree's rows, none `here`, keyed apart from every row the tree holds. A read that fails is said in the row's place, with a way to read it again. A component that exports no `page-branch` answers none, and the row says its children can't be read; the battery refuses that for a row you sent `unsent`. A branch whose children went since you sent the tree answers no rows, and the row says nothing is under it now. The fixture answers a feeder's reefers and a reefer's 130 boxes (`calls::branch`).
- **Keeps the tree while the reader jumps.** A press on a row's chip opens its address; a press anywhere else on the row folds or unfolds it. **Alt+click** (Option+click on macOS) anywhere on a row, its chip included, folds or unfolds it and every row under it without opening its address (#3038): unsent branches are read breadth-first up to the shared tree caps (8 lazy reads and 500 rows at most; rows past the caps stay folded), and a branch already read is not read again. Where the next address draws a call tree too, knobas keeps what the reader folded and unfolded, the branches it read and the tree's scroll, and moves the mark to the new row `here` (opening the rows above it while keeping its own fold where the tree held it). *Back* goes back row by row. So draw the same tree, keyed alike, on every address it holds.
- **Keeps it under the watch.** A new answer of the address redraws each row's chip, state, `below` mark and quiet values in place and folds and scrolls nothing; an answer that brings a new row on the way to `here` opens it. A branch the reader opened stays as last read until the reader folds it and opens it again.
- **Walks it by keyboard.** `↑` and `↓` walk the rows, `←` folds a row or goes to its parent, `→` opens it, `Enter` opens its address. A screen reader hears a tree with levels. These are knobas' keys; you declare none.

Hold a tree to at most 2,000 rows, counted through every level, and a branch read's answer too: send a branch past that unsent. One view holds one call tree.

The battery's clause 51 holds the tree of each view it reads, and reads each row you sent `unsent` once, holding its answer to the same rules with no row `here`; an answer of none is a fault. `SourceView::check_call_trees(&state_keys)` and `call_tree::check_rows(on, &rows, &state_keys, here)` are the same checks for a unit test.

### A long item

A [steps](#steps) bar, a [timeline](#timeline), [values by step](#values-by-step) and a [file list](#file-list) may all be drawn from one trace. Where that trace is longer than the 500 entries a timeline takes, read it from its newest end and cut all four at the same window, so that a step, an entry, a value and a file agree (1.14.0, #2861). The fixture has a transfer whose trace has 527 entries and sends this of it:

| Block | Its window | How it counts |
|---|---|---|
| `timeline` | `"start": 27, "total": 527`, with `earlier` as the way to the entries before; on an earlier window, `later` as the way to the newest | `focus` is a place in the `entries` you send, so the trace's last entry is 499 |
| `values_by_step` | `"window": {"first": 27, "last": 526, "total": 527}`, with what stood there in `before`; from 1.17.0, `earlier` and `later` as a timeline's, on the tab it is drawn on, which a page with no timeline hands here (#2959) | columns, writes, `focus` and `stands` count in the whole trace, so its last entry is 526 |
| `steps` | the same `window` | it names no entry; a step's or a pass's `state` holds whatever your address needs |
| `file_list` | the same `window` | it names no entry; send the files those entries wrote |

- Work out the window once for each address and hand it to every block. The fixture does it in `Shown` (`family/pages.rs`). No clause compares the windows of two blocks, so a page whose bar and timeline disagree passes the battery. Test that yourself.
- An earlier window moves `focus` and leaves `stands` alone: the item stands at 526 in every window.
- In an address, count an entry in the whole trace. A link then leads to the same entry however far the trace has grown. Take the window's start off it for a timeline's `focus`, and for nothing else.
- A press on a tab changes the tab's key and keeps the rest of the view state, so `entry` and `from` reach every tab: answer each for the same window. A press on anything else that has a `state` (a step, a pass, a column, a mark, a chip, a value, a link) puts it in place of the whole view state. So while an earlier window is shown, name `from` in each of them but `later`, or the press may lead out of it. A link to another tab, such as a message's, names the address's `entry` too, or the step the reader chose is lost on the way back.
- A loop's pass is a tick on the bar and a column in values by step. knobas does not match one with the other, so give a pass the same label and tone in both. Leave out the steps and passes that ended before the window. The fixture cuts the pass the window begins in and keeps it as a pass. You may draw what is left of it as steps instead, if both blocks do.
- A loop the window cuts, at its start or its end, is drawn as far as the window holds it. knobas then says each pass by its label alone, with no *pass N of M*, and the loop `×125+`: the passes drawn, and more. It works the cut out from the window, so a loop that truly begins on the window's first entry is taken as cut too. The fixture's transfer of 527 entries cuts its *Weigh boxes* loop at the newest window's start, and at the end of the window before.
- A values by step block's [`pick`](#the-open-step-pick) counts in the whole trace, as `entry` does. Read the part before `/` as the entry, and answer the window that holds it: `9/27`, a pass of a loop at 9, opens the window holding entry 9 (`step_of` in the fixture's `family/pages.rs`). knobas then opens the row whose entries hold 9, and in it the pass whose entries hold 27. A link to a pass in a loop longer than one window may therefore open the loop without the pass, since the window holding the loop's entry need not hold the pass. That is a known limit, not a fault of yours.
- What the window's first entry wrote is known only beside the entry before it. Read that one too, or put what the first entry held in `before`, under a label that says so, and send no write and no change for it.
- A value in `before` may name a message an entry before the window wrote, which the file list of that window does not hold. Where the address picks a file outside the newest window, answer the window its entry stands in, as the fixture does for its *Messages* tab. A pick the list does not hold draws *This list holds no file* in the viewer's place.
- A [picture](#picture) has no window of its own. Where its marks come from a part of the trace, say so in a note above it.
- A page whose trace is drawn as [*Step by step*](#values-by-step) or *Changes* and not as a timeline hands the ways between windows to its values by step block (1.17.0, #2959): `earlier` and `later`, each `{"label", "state"}` as a timeline's, drawn after *Showing entries 27 to 526 of 527* in both views. Without them nothing on such a page leads to the entries before the newest window, nor back from an earlier one. Clause 44 holds them as clause 38 holds a timeline's: no `earlier` on a window that begins at entry 0 or with an empty `state`, no `later` on one that holds the last entry, each worded and setting only keys among your `state_keys`, and neither without a `window`. Give each the block's own tab. The fixture hands them on *Variables* and *Changes*, beside the timeline its *Trace* keeps. The steps bar and the file list have no links: a press on a tab keeps `from`, so the block's two links reach every tab. A component built against 1.16.0 or earlier has both dropped, and its block says its window alone.
- Where a block holds the whole trace, leave out its `window`, or a timeline's `start`, `total`, `earlier` and `later`, or a values by step block's `earlier` and `later`. The clauses refuse a window that is all of its whole.

### Columns, a stack and a side panel

Three blocks arrange others and draw nothing of their own; a [panel](#an-items-way-in) (1.17.0) arranges one under its heading. Each holds whole blocks: a column holds one block, a side panel one panel block and one main block, and a stack puts several under each other, which is how several stand in one column.

```json
{"type": "side_panel", "width": {"type": "between", "least": 180, "most": 240},
 "panel": {"type": "facts", "facts": [{"label": "lanes", "value": "3", "tone": null}]},
 "main": {"type": "stack", "blocks": [
   {"type": "note", "text": "The gate is open: each lane starts a transfer at its own pace.", "tone": "info"},
   {"type": "columns", "columns": [
     {"width": {"type": "fraction", "fr": 2}, "block": {"type": "text", "text": "Reefer lane: a transfer starts every 20 seconds.", "markdown": false}},
     {"width": {"type": "pixels", "px": 180}, "block": {"type": "text", "text": "Feeder lane: a transfer starts every 45 seconds.", "markdown": false}},
     {"width": {"type": "wrap", "px": 160}, "block": {"type": "text", "text": "Rail lane: a transfer starts every 90 seconds.", "markdown": false}}]}]}}
```

The side panel's block stays in view while the main one scrolls beside it; a panel with no `width` takes knobas' own. On a window 900 px wide or less knobas stacks every arrangement in reading order: columns left to right, the panel before the main block. A side panel stacks so on a wide window too, inside a column say, wherever its own box cannot hold the panel, an 18 px gap and 500 px for the main block (#2914). The panel counts as its `pixels`, or a `between`'s `most`; as its `least` or 500 px, whichever is more, for a `between` with no `most`, and so its `px` for a `wrap`; and as 500 px a part for a `fraction`. So a panel of knobas' own width or of 280 px stacks in a box narrower than 798 px. You cannot choose either width.

### An item's way in

From 1.17.0 (#2972) an item's first tab can be the way into it, as Orchestra's process *Overview* is: one sentence on how it went, the ways in under it, and each of its blocks in a panel under a heading. The fixture's transfer *Overview* is one (`way_in.rs`). Keep it to what matters most. The fixture's has two columns: the run step by step, what started it and what it started, and what the server logged in the main column, and the model and the other transfers of its lane beside them. Nothing stands under the columns. It hands no facts, no messages and no variables: the head's keys, the lead and the other tabs say those (Björn, 2026-12-15).

```json
[{"type": "lead", "text": "4 steps, 5 messages written. No step reported a problem."},
 {"type": "links", "links": [
   {"label": "Step through it", "path": "transfer/reefer-89806316", "state": {"tab": ["trace"], "entry": ["0"]}},
   {"label": "The slowest step: Berth, 28 % of the time", "path": "transfer/reefer-89806316", "state": {"tab": ["trace"], "entry": ["0"]}},
   {"label": "Where it ended", "path": "transfer/reefer-89806316", "state": {"tab": ["trace"], "entry": ["4"]}},
   {"label": "What it changed", "path": "transfer/reefer-89806316", "state": {"tab": ["changes"]}}]},
 {"type": "columns", "columns": [
   {"width": {"type": "fraction", "fr": 1}, "block": {"type": "stack", "blocks": [
     {"type": "panel", "heading": "The run, step by step", "sub": "a row opens the step in the trace",
      "block": {"type": "table", "id": "run", "...": "below"}},
     {"type": "panel", "heading": "What started it and what it started",
      "block": {"type": "call_tree", "rows": ["..."]}},
     {"type": "panel", "heading": "What the server logged for it", "sub": "5 entries of its trace",
      "link": {"label": "every entry", "path": "transfer/reefer-89806316", "state": {"tab": ["trace"]}},
      "block": {"type": "timeline", "entries": ["..."]}}]}},
   {"width": {"type": "pixels", "px": 380}, "block": {"type": "stack", "blocks": [
     {"type": "panel", "heading": "The Discharge flow", "block": {"type": "picture", "...": "the dialog's copy"}},
     {"type": "panel", "heading": "With the same lane, Reefer lane", "block": {"type": "table", "id": "lane", "...": ""}}]}}]}]
```

- A **`lead`** is one sentence, or two, plain words larger than body text and in no box: what happened, in counts, and how it went. It has no tone and draws no mark: the head's state chip and steps bar say how the item stands. Leave out what the head already says, such as how long it took. Hand no `note` in its place. An item that stopped hands no lead: its problem block opens the tab and says it, headed by the step that failed and how long it ran (*Step 2, Lift, failed after 5.48 s:*).
- A **`links`** block is the ways in: one to eight `{"label", "path", "state"}`, each opening an address on the page, the first drawn as the primary button. A link writes nothing. They are the default buttons, the size a page's head draws. A process that stopped moves its problem block's links here, after the first, *Open the step that failed*, and its problem hands no actions, which its head's toolbar holds. On an item's detail, which stands on no page, none is drawn. knobas draws the blocks in the order you hand them, so the order is yours: the fixture hands a stopped transfer's problem block, then its links, and a running or completed one's lead, then its links.
- A **`panel`** is one block in a box, its heading in the box: a header band on the table head's tint with the `heading`, a quiet `sub` line beside it (under it, and wrapped, where it doesn't fit; never cut, #3014) and a `link` at its right end, then the block, then a quiet `foot` on the same tint. The box is the block's frame, so a table, a list, a [call tree](#call-tree) or facts in it draws no border of its own. The block may be any but a page head or a panel, at any depth: a `stack` for several, a `columns` to set two side by side. A panel arranges its block, as a column does. A `stack` that is the panel's own block is its content (#3014): each block in it draws as it would alone in the panel, with a rule between two and no gap, so a [filters](#filters) block stands under the heading, over the table it narrows. Some blocks draw otherwise in a panel, and you choose none of it:
  - A `facts` block is a grid of pairs filled across, each label quiet beside its value, four pairs a row on a wide page. A fact's value is your words: say an instant as you would to a reader, with its zone, not as RFC 3339.
  - A `file_list` is a line a file, its name as the chip *Variables* draws a held file by, then its `line` and size, quiet. Its count line is the panel's `foot`, so hand none.
  - A `timeline` has no bar, a rule between entries, and each entry's `label` at the row's end, such as *step 2, Lift*. Its count line is the panel's `foot`. An entry is not pressed: the panel's `link` is the way to the whole.
  - A `values_by_step` block with `"view": "lives"` draws each value with the step that wrote it after it, on one line.
- **A block that is cut, larger** (#3017). knobas holds a [call tree](#call-tree) at a height and scrolls it inside its panel. While more rows are open than fit, the panel offers *Larger*, which shows the same tree over the whole window, with the panel's heading, `sub`, `link` and `foot`; *Smaller* or `Esc` goes back. What the reader opened and where they scrolled is the same in both, and *Back* from a row opened there comes back to it. It is knobas' alone, on a page and not on an item's detail: you hand nothing for it. A table, a timeline or a file list draws whole in a panel and offers none, so where you send only its first rows, your `link` leads to the rest.
- **The model, larger.** A panel with no `link` whose block is, or stacks, an inline [picture](#picture) of the same file `key` as the view's [dialog picture](#the-picture-as-a-dialog) gets knobas' own *Larger*, which opens the dialog as `M` does. That inline copy also draws the dialog's legend under it: a step it reached by its number, *reported an error* where a mark is `err`, *ran n times* where one has a `count`.
- A page head's **`keys`** are the item's keys, `[{"name": "orderNo", "value": "4711"}]`, drawn as one row of chips under the title, name quiet and value strong, an empty value said *empty*. Hand them in the head of every tab. A key text you cannot cut into pairs is one pair, your word for it as its name: `{"name": "Business key", "value": "4711 / ACME"}`.

**The run as a table.** Five things serve a table whose rows are the steps of the item it stands on:

```json
{"type": "table", "id": "run",
 "columns": [{"label": "", "kind": "mono", "width": {"type": "pixels", "px": 34}},
             {"label": "Step", "kind": "text", "width": {"type": "between", "least": 120, "most": 220}},
             {"label": "Began", "kind": "instant", "width": null, "since": "2026-12-01T11:58:20.000Z"},
             {"label": "Took", "kind": "length", "width": {"type": "pixels", "px": 72}},
             {"label": "Of the run", "kind": "span", "width": {"type": "fraction", "fr": 1}},
             {"label": "It called", "kind": "chip", "width": null},
             {"label": "It set", "kind": "mono", "width": null}],
 "rows": [{"key": "step-4", "path": "transfer/rail-89806311", "state": {"tab": ["trace"], "entry": ["9"]}, "tone": "err",
           "cells": [{"type": "mono", "text": "4"},
                     {"type": "text", "text": "Lift"},
                     {"type": "instant", "at": "2026-12-01T11:58:20.040Z"},
                     {"type": "length", "ms": 18},
                     {"type": "span", "from": "2026-12-01T11:58:20.040Z", "to": "2026-12-01T11:58:20.058Z"},
                     {"type": "chips", "chips": [{"context": "Rail lane", "name": "Restow", "path": "", "state": {"scope": ["rail"]}},
                                                 {"context": "Channel", "name": "CRANE_LIFT"}]},
                     {"type": "mono", "text": "gang, status, bay"}]}],
 "empty": "No step has run yet.", "no_match": null}
```

- A row's **`state`** is the view state it opens with, in place of the address's own, beside its `path`: a press anywhere on the row, or `Enter`, opens both. A row whose address is the one its table stands on, a step's row opening the item's own *Trace*, opens there as a tab does and starts no walk, so the keys there stay that tab's. Rows that open other addresses go with the press as the list `J` and `K` walk, each step opening the next row's path and state. Clause 37 holds the state: only beside a `path`, and only `state_keys`.
- A **`length`** is a length to the millisecond, said as *Step by step* says one: `8 ms`, `1.26 s`, `1 min 12 s`, with hundredths from one second to under a minute (#2992). With `since`, an RFC 3339 instant, it runs and knobas counts it on from there in whole seconds. Its column is `"kind": "length"`. Hand no length worded as text.
- An `instant` column's **`since`** is the start it says its times from, the run's first entry: each cell is said `+40 ms`, its clock time to the millisecond in its title. Not beside `grain`.
- A row's **`tone`** draws it as *Step by step* draws a step's row: `err` and `warn` mark its start, its first words after any state cell and its span; `info` its span; `muted` quiets its words; `ok` nothing. Where it marks the row, knobas says *Error:* or *Warning:* to a screen reader before its first words, so the run needs no `state` column; hand one where you have a word of your own.
- In a table with a column said from a start (`since`), the first `text` column is drawn strong, as *Step by step* draws a step's name. Hand the step's number as `mono`, before it.
- A table none of whose columns has a label draws no header row.
- A **`chips`** cell holds one to eight chips, each as a `chip` cell's: knobas draws the first three and says how many more, every chip named in the cell's title. It may stand in a `chip` column.

**Each name's life.** A [values by step](#values-by-step) block with `"view": "lives"` draws a row for each of the item's own names, never a parameter or a local one: its values in the order written, what stood before the first step first, an arrow between two, under each the step that wrote it (after it, on one line, in a panel) (`3 Map order`, its column's `number` and `label`, a link where the column has a `state`). A list, names `base[digits]`, is one row of its entries. A name written more than five times shows its first two and last two writes and *n more writes* between, which opens its history. The loop's own names stand last under *The loop's own, set by the engine*. It needs nothing the block does not already hold for *Step by step*. The fixture hands none: its *Overview* holds no variables (Björn, 2026-12-15).

Clause 52 holds the panel, the lead, the links and the head's keys: a heading not blank and at most 80 characters, a `sub` and `foot` not blank where given, a link worded and on your `state_keys`, no panel or page head inside a panel; a lead not blank and at most 300 characters; one to eight links, each worded and on your keys; at most 16 keys, each named and apart. Clause 48 holds the `chips`, a length's `since` and a column's `since`; clause 44 takes `lives`. (Clause 51 is the [call tree](#call-tree)'s.) The ways knobas draws these, a panel's box, the default buttons, the facts' grid, a toned row's word and the strong name, were ruled on 2026-12-15 against the mockup (`docs/decisions/2026-12-15-an-item-s-way-in-drawn-as-the-mockup.md`). knobas drops all of it from a component built against 1.16.0 or earlier and repairs nothing: a panel stands as its block, a lead and a links block draw nothing, a length and a chips cell are empty, and a `lives` block offers the reader's own views.

### Sizes

A length is a typed number, never a string: `{"type": "pixels", "px": 26}`, `{"type": "fraction", "fr": 2}` (a share of the room the fixed tracks leave), `{"type": "between", "least": 150, "most": 210}` (`most` `null` for a share of the rest), or `{"type": "wrap", "px": 160}` (at least that, and a share of the rest). knobas clamps pixels to 0 to 3,840 and fractions to 1 to 100, so a size out of bounds is drawn at the nearest bound. A `null` width is one share. In a table a column that states no least, a `fraction` or a `null` width, keeps 96 px (#2900).

## The watch

While a page is in front and the window visible, knobas reads the address in front again by itself, one pace after the last answer landed: the [watch](../../CONTEXT.md#watch). As an author you meet it this way:

- `page-view` runs again and again for the same address. Answer from the source each time; it is not the sync, and it never starts one.
- Reads never overlap for one address, and at most four of a source's page reads are out at once. A read the watch makes goes behind a person's reads. A source that does not answer is asked less often, up to once a minute, and the status bar names it.
- An answer lands over what is drawn and replaces only what changed, block by block, so an unchanged block keeps its place. A block holding a field the reader is typing in stays as drawn until the field is left. Keep a row's `key` stable, and answer the same blocks in the same order for the same state.
- knobas knows a block by its place among its siblings. A block that comes and goes with the source's state, such as a note shown only while a gate is closed, moves every block after it, and a table after it is drawn afresh: its rows sort again, the rows the reader kept go and the pick is lost. Put such a block after the table, or answer it always and change only its words and tone, as the fixture's gate note does.
- The pace is the view's own `pace`, else the reader's choice for the source, else your `RolePage.pace`. Name a pace the server can bear.
- After a write from the page lands, knobas reads the page every 2 s for 20 s.
- The rail is read with the page, for every source the reader has open in it.

## Writes

A page head's toolbar, a table row's `actions`, an `actions` block, a note's `actions` and a problem block's `actions` are view actions, declared as every source action is ([writes.md](writes.md)): `write_op` `"source_action"`, its id in `values`, listed in `source_actions`. Each goes through knobas' write queue and reaches your `write`. An action targets the item it names in its own `entity`, else its row's `entity`, else the address it was pressed on. A write to an address carries that address in `fields` under `"knobas:address"` (`ADDRESS_FIELD`); read it with `WriteOp::address()`, and never name a dialog field with the `knobas:` prefix. Draw an action the item cannot take now with its `disabled` reason. A row's action that makes sense for many items at once, such as *Pause* or *Retry…*, says `"bulk": true` (1.11.0): its table then draws a box on every row, and the rows the reader picks take it together, one write for each. Only a row's action is bulk-able; the battery's clause 35 fails one marked so on a toolbar, a page head, an actions block, a note or a problem block. While rows are picked, a bar over the table's header offers each bulk-able action they carry, matched across rows by its `write_op` and `values` (not its label). It acts on the picked rows where that action is enabled, one write for each item, and says how many it leaves out, followed by their `disabled` reasons: *Pause 2… (1 left out: A waiting transfer can be paused once the yard lets it go.)*. A row whose action names no item, on a row that names none, takes no part, and neither does an item a row before it already takes; the bar says so beside the count. On an item's detail such a row acts on the detail's item, alone and in a bulk, since the detail's view is of that item. A detail draws the boxes and the bar as a page does, and each write echoes there too: on its row, or after the title for an action off a table. A bulk always asks, in knobas' sentence with the count, then your action's `confirm` where it has one; a `confirm` that names its row is said once per row, up to three. Its writes are queued in one command in the table's order, all or none, and each row echoes its own. An action off a table row may name the items it acts on itself, as entity ids in `"items"` (1.11.0), such as *Recover all 12…* on a note over the processes that wait on a stopped channel: pressed, it asks once with the count, then your `confirm`, and queues one write for each item, each echoed on its row where a table draws it. knobas writes to the items your view named when the reader pressed it, so one that stops afterwards is left out until your next read names it. Such an action needs no picking: clause 39 fails one on a table row, one also marked bulk-able, one that also names an `entity`, and one that names an item twice or blank. After it lands, answer the next read with the state the write set: the echo where it was pressed, *queued* then *sent*, goes once a read shows it.

A thing the reader writes to is an item of a kind of yours, synced and refreshed as one, as the fixture's channels are (`src/channels.rs`: *Start*, *Stop…* and *Reset* on each row name the channel's item). Its writes then get the queue's hold when the item changed after the write was queued, and the read-back after it lands. Only what is no item, such as the fixture's gate, targets the address. A write that deletes an item (the fixture's *Delete…* on a transfer) is followed by a refresh that answers gone, even handed the payload knobas keeps, so knobas tombstones it: the record kept of what the server let go of on its own is for housekeeping, not for a delete the reader asked for.

## A kind's address

An item has one place. A kind your page draws may say its items open there, at an address built from the item's key, instead of on their detail ([descriptor.md](reference/descriptor.md#where-a-kinds-items-open)):

```json
{"kind": "transfer", "opens_at": {"page": "wasm-fixture:survey-desk", "path": "transfer/{key}"}}
```

Such an item opens there from the launcher, a job's row and a link. Keep answering `view` for the kind: an item whose source was removed opens its detail. From 1.16.0 its `opens_at` may also name the kinds of its children handed beside it there ([Items handed beside an address](#items-handed-beside-an-address)).

## The counts

A kind's `nav_counts` names the tones of its state chip that count on the page's nav entry: `"nav_counts": ["warn", "err"]`, each a tone the kind's own `state` map draws ([descriptor.md](reference/descriptor.md#tones-that-count-on-the-nav)). knobas counts the mirror's live items of the kind per tone, over the sources whose count switch is on, and asks your adapter nothing. The rail's counts are separate: you answer them in `page-rail`, and draw them from the mirror's counts in `rail-draw-with-counts` (1.12.0), which knobas counts as it counts these, by tone with the reader's tones over yours, and also by parent and over every kind the page draws. A tone the kind also names in `unread` (1.21.0) counts its unread items here ([A count the reader can clear](#a-count-the-reader-can-clear)).

## Expiry

A kind of many short-lived items may leave the mirror once they have rested in a finished state long enough, while the source still has them ([descriptor.md](reference/descriptor.md#a-kind-whose-items-expire)):

```json
{"kind": "transfer", "expiry": {"finished": [["finished"]],
  "rest": [{"value": "done", "keep": "1d"}, {"value": "failed", "keep": "7d"}],
  "group": {"label": "Flow", "at": [["flow"]]}}}
```

knobas expires them; you keep handing every item as you do and tombstone nothing yourself. How long each resting state is kept is the reader's, starting from your `keep`, and you never see it. An item the reader linked or put in a job never expires; a link knobas only proposes does not keep it. The first sync checks `finished` and `group` on real records: where no resting record resolves one, expiry is off for the kind and the source's health line names the path. An expired item is gone from the mirror, so the page's draws do not have it: a search or a range that reaches it is answered by `page-view` and `page-older`. knobas deletes it soon after the run, unless something the reader made still names it, and takes it for a new item if you hand it again in a state that is kept (#3138). A tombstone you hand for an item it no longer holds is ignored and does not count toward the hold. The same resting states end the follow after a write: an item a write leaves in any other state is refreshed until it rests ([writes.md](writes.md#followed-until-it-rests)).

Items that only mean something under their parent, such as the messages you keep of a process, declare `"leaves_with_parent": true` instead (1.21.0, #2855). After each run, knobas expires each one whose parent has expired or is tombstoned, unless the reader linked it or put it in a job. The kind needs a `parent` with a `key`. It does not need an `expiry`, and may have one. A parent that comes back live does not bring them back: hand them again if your source still has them. A process that had already finished when you first handed it, in a state the reader does not keep, is never written. Neither are the messages the same run hands with it or after it, and any the mirror already holds expire at that run's end (#3082). So hand an item that leaves with its parent in a run that also hands the parent, the parent first. An item whose parent the mirror never held stays, and that includes one you hand in a later run than its refused parent, or alone after its parent expired and was deleted (#3138): it leaves once a run hands the parent again.

## An item the source no longer has

From 1.11.0 knobas hands a view the payload it keeps of the item: `Adapter::view_with_payload(entity, section, payload)` for an item's detail and `Adapter::page_view_with_payload(address, payload)` for an address a kind's `opens_at` builds ([reference/interface.md](reference/interface.md#interface-payload-views-exported-optional-since-1110)). The payload is the record your sync last emitted, as the mirror holds it, and only for an item the mirror still holds: never one expired or tombstoned. Each defaults to its call without the payload, so implement them only where the source forgets items the mirror keeps, as the fixture's yard lets a transfer go 30 minutes after it starts, and drops it from its log after 2 hours. The battery's clause 34 asks them, handed the payload your sync emitted, of every live item's detail and of the address clause 31 opens, and holds each to what its plain call draws: the same sections and the same standing ([testing.md](testing.md#the-batterys-clauses)).

Read the source first. Draw from the payload only when the source answers that it no longer has the item, and say so in the view: the fixture's dropped transfer has its page head with the payload's state, a sub that says *The yard no longer has this transfer. Drawn from what knobas kept.*, no actions and no `pace`, and its *Trace* tab draws a timeline rebuilt from the record (`family/pages.rs`, `dropped`). Where the payload is not one of your items, answer as the plain call would, *No such transfer*. A write that deletes an item still ends in a refresh that answers gone, even handed the payload ([Writes](#writes)).

## Items handed beside an address

From 1.16.0 an address can be drawn from the item it shows and from named items under it, on a read and on a draw alike (#2937). Name the kinds in the shown kind's `opens_at`, under `with`:

```json
{"kind": "transfer", "opens_at": {"page": "wasm-fixture:survey-desk",
  "path": "transfer/{key}", "with": ["trace"]}}
```

Each kind in `with` is a child of the shown kind: its first `parent` declaration names that kind, with `names` the shown item answers to at the same paths and `key` where its key sits. It must come first because knobas keeps a child under the first parent declaration that reads. The fixture's trace says `{"kind": "transfer", "at": ["transfer"], "names": [["key"]], "key": [["key"]]}`. knobas finds a child by those names, as `under:` does, and keeps only one whose key is the shown item's ([descriptor.md](reference/descriptor.md#where-a-kinds-items-open)). Install refuses a kind in `with` that the descriptor does not declare, one named twice, and one whose first `parent` declaration does not name and key the shown kind.

What knobas hands:

- **A read** of the address is asked `Adapter::page_view_with_items(address, payload, children)` in place of `page_view_with_payload`. `payload` is the shown item's, as [above](#an-item-the-source-no-longer-has). `children` are its live children of those kinds, each a `PageRecord` (`{"id", "kind", "payload"}`), newest first, at most 16. It is empty where the mirror holds none.
- **A draw** of the address is handed the shown item's record, its parent's and the same children first, then the newest records of each other kind of the page's `draws`, each record once. They come first whatever the cap of 1,000, and whether or not their kinds are in `draws`. A shown item older than the newest 1,000 of its kind is still handed, so the draw and the read land on the same picture. No other item of the shown item's own kind is handed, so a process with a thousand siblings costs what one with none does: draw nothing from its siblings, and write what the item's page needs of them into its own record at sync (#3055). The parent is the first of the kind's `parent` declarations whose key names an item the mirror holds. This holds for every kind that `opens_at` the address, with or without `with`.

Draw from the children what the mirror holds and your server can no longer change. The Orchestra adapter (`BFoerschner/knobas-adapter-orchestra`, an integration server's) keeps an ended process's trace as an item of its own under the process. From the trace it draws the process's *Trace*, *Messages*, *Variables* and *Diagram* with no read of the server, and they still draw while the server is down. Read the server for what can still change. The fixture shows the shape: with `"traces": true` its yard keeps each ended transfer's trace as a `trace` item keyed `trace:<transfer key>`. An ended transfer handed that trace is drawn from its record and the trace, on the read and on the draw, even with the yard down (`family/pages.rs`, `page_view_with_items`, and `traces.rs`).

A kind with no `with` is asked as before. So is a component built against 1.15.0 or earlier: knobas drops its `with` and never hands it the children. The SDK's default `page_view_with_items` asks `page_view_with_payload`.

### An item beside it, by a key

From 1.20.0 the shown kind can also name items that are not its children, under `beside` in its `opens_at` (#3066). A process is drawn from its process model of its own version, and that model is a child of the process's scenario, not of the process. knobas can't know your key format, so you say how the shown item's payload builds the other item's key, part by part:

```json
{"kind": "process", "opens_at": {"page": "orchestra:processes", "path": "process/{key}",
  "beside": [{"kind": "model", "key": [
    {"text": "model:"}, {"at": [["scenarioID", "scenario"]]},
    {"text": "|"}, {"at": [["modelNumber"]]},
    {"text": "|"}, {"at": [["versionTag"]]}]}]}}
```

A `text` part is written as it stands. An `at` part is the first usable string of its candidate paths, the same rule as every declared path. If an `at` part reads nothing, there is no key and nothing is handed. A number or a value your payload spells another way is not read: write the string you need into the record at sync. knobas looks up `<source>:<key>` of that kind in the mirror. If it holds that item live, then:

- **A read** of the address is asked `page_view_with_items`, the item in `children` after the real children, each record once. Your kind is asked `page_view_with_items` whenever it declares `beside`, even when no key reads or the mirror holds no such item.
- **A draw** of the address is handed its record after the shown item's, its parent's and its children's, whatever the cap of 1,000 and whatever the page's `draws`.
- **The held answer** gives way when that item changes or is tombstoned, as for a change to a child. A change to any other item of that kind keeps it.

The fixture's transfer names the channel it waits on, `[{"text": "channel-"}, {"at": [["waits_on"]]}]`. Install refuses a `beside` of a kind the descriptor does not declare, a key with no `at` part (it would hand one item beside every item), and an `at` part with no path or an empty one. A component built against 1.19.0 or earlier has its `beside` dropped.

## Loose files

A loose file is a file in no repository, such as a message an integration server passed between two steps ([ADR-0069](../adr/0069-a-loose-file-is-named-in-a-view-and-read-on-a-press.md), 1.13.0). Your view names it by a key you own, and knobas opens it in the Code page's viewer, with *Render as*, the pipeline, the value viewer and *Run…*. An image a [picture](#picture) block names is drawn in the view instead. The view names the file and never carries its content. knobas asks for the bytes through one byte read, and only when a person presses to open the file or the tab that draws the picture. The watch never asks for them, so the answer knobas holds for the page keeps the name, the path and the size and nothing else.

The worked example is the fixture's transfers (`src/messages.rs`). Every transfer lists the messages its steps wrote on a *Messages* tab, and a failed one lists three more, one for each outcome of the byte read that gives no fresh bytes. The Rust below is the fixture's own code; `the_guide_s_loose_file_example_is_the_fixture_s_own_code` in `crates/knobas-wasm-host/tests/it/loose_files.rs` fails when it drifts from it.

### Naming one

A loose file is the `file` of an entry of a [file list](#file-list), and from 1.14.0 also of a value in a timeline entry's [`changes`](#timeline) or in [values by step](#values-by-step), and of a [picture](#picture). Its fields are the same in each:

| Field | What it is |
|---|---|
| `key` | yours, not blank, and no other file of the view's file lists has it. Values may name the same file again, in one view or in several. knobas hands it back to the byte read. A key you mark `unchanging` names one file for the whole session, wherever your views name it, so make it name that file and nothing else: the fixture's is the transfer's key and the message's place, `feeder-39913917-m1` |
| `path` | not blank. The viewer shows it and the reader's renderer defaults match it, so compose it as a file's path: the fixture's is the flow and the message's name, `Restow/statusIn`. Give a loose file the same `path` on every read and on every item of the same kind: `J` and `K` keep the file whose path was shown, and a saved default finds it by its path. So leave an ending off unless you know it for every such file before you read its bytes. A path that gained one once its content type was known would no longer match the same file on the next item. A reader's default for `Restow/statusIn.*` takes `Restow/statusIn` too |
| `content_type` | where you know it, which may be only after a first read of the bytes: leave it out until then and send it from the next view on, as the fixture does with `invoiceOut`. The file a reader has open is not drawn anew when the type arrives. It picks the renderer where no default takes the path, and ends the name *Download* saves a file with no pipeline under. Where the path has no ending and the type is unknown, knobas opens a text that is XML or JSON as that |
| `size` | in bytes, where you know it, so it too may come after a first read. Past 50 MiB, the pipeline's input cap, knobas says the file is too large without asking you |
| `unchanging` | `true` where the file never changes once written. knobas then keeps its bytes, and what each pipeline gave over them, for the session by your `key`. Left out, the file is read again on each press. A message written a second time is a new loose file with a key of its own |
| `item` | `{"kind": …, "key": …}`, the item the file is where your sync keeps it as one. Where knobas' mirror holds that item live, it hands the item's payload to the byte read ([The payload](#the-payload)). Left out where you keep none |
| `follows` | the key of the loose file this one follows, such as the earlier version of a message written again ([A file written again](#a-file-written-again)). knobas reads it in a file list alone |

Only `key` and `path` are required, and for a picture `content_type` and `unchanging` too. The fixture builds each message's entry from its table of messages. It names a `late` one's type and size only once its byte read left a note in the [kept memory](reference/interface.md#interface-memory-imported-since-180):

```rust
let key = key(transfer, place);
let known = !message.late || memory::get_text(&learned(&key)).is_some();
let mut file = json!({
    "key": key,
    "path": format!("{flow}/{}", message.name),
    "unchanging": message.unchanging,
});
if known {
    file["content_type"] = json!(message.content_type);
    file["size"] = json!(message.bytes.len());
}
if let Some(place) = message.follows {
    file["follows"] = json!(self::key(transfer, place));
}
// …
json!({ "file": file(transfer, flow, place), "line": format!("Written by {step}") })
// …
json!({ "type": "file_list", "pick": PICK, "files": files })
```

### The byte read

`Adapter::loose_bytes` (1.13.0) answers one loose file's bytes, written into the host's `ByteSink`. knobas hands it the address whose view named the file (`LooseAt::Page`; `LooseAt::Item`, an item's detail, is never handed, since knobas opens no file there), the file's `key`, and the payload of its `item` where there is one ([reference](reference/interface.md#interface-loose-files-exported-optional-since-1130)). The fixture's implementation checks its health and hands the rest to `messages.rs`:

```rust
#[cfg(since_1_13)]
fn loose_bytes(
    &self,
    at: &view::LooseAt,
    key: &str,
    payload: Option<&serde_json::Value>,
    sink: &mut knobas_adapter_sdk::ByteSink,
) -> Result<Option<knobas_adapter_sdk::LooseAnswer>, SourceError> {
    self.healthy()?;
    // …
    messages::loose_bytes(at, key, payload, sink)
}
```

It answers one of four outcomes, and knobas says each in its own words in the file's place:

| `LooseAnswer` | When | What you wrote | What the reader sees |
|---|---|---|---|
| `Read` | your server has the file | the whole file | the file |
| `Kept { at }` | your server no longer has it, and the payload you were handed holds it | the whole file, from the payload | the file, under a line that says the server no longer has it and when the source kept it (`at`, RFC 3339) |
| `TooLarge { size }` | the file is past `sink.cap()` or your server's own limit | nothing | its size where you know it, and whose limit refused it |
| `Gone` | your server no longer has it, and no payload you were handed holds it | nothing | that the server no longer has it |

Never answer part of a file: knobas reads a loose file whole or not at all. A write past the cap fails, and knobas answers the read as too large whatever you then return, so pass the sink's error on with `?`. You may refuse a key no view of that address named, or an address that names no loose file, as `SourceError::Protocol`, where you can tell, as the fixture does. Once your server dropped the item you cannot say what its view once named, and that is when you answer `Kept` or `Gone` ([The payload](#the-payload)). The battery asks no such key. A failure to read is an error like any other read's. `Ok(None)`, the default, says your adapter reads no loose files at all: then name none.

The fixture's read answers the three outcomes of a failed transfer's extra messages by their keys, and reads a message from its table up to its own limit, 1 MiB:

```rust
pub(crate) fn loose_bytes(
    at: &LooseAt,
    key: &str,
    payload: Option<&Value>,
    sink: &mut ByteSink,
) -> Result<Option<LooseAnswer>, SourceError> {
    let transfer = match at {
        LooseAt::Page(PageAddress { page, path, .. }) if page == crate::ROLE => {
            path.strip_prefix(crate::family::pages::TRANSFER)
        }
        _ => None,
    }
    .ok_or_else(|| SourceError::protocol(format!("no view of {at:?} names a loose file")))?;
    // A failed transfer's three more (#2843).
    if key == format!("{transfer}-big") {
        return Ok(Some(LooseAnswer::TooLarge { size: Some(BIG) }));
    }
    if key == format!("{transfer}-gone") {
        return Ok(Some(LooseAnswer::Gone));
    }
    if key == format!("{transfer}-kept") {
        let Some((bytes, at)) = payload.and_then(|payload| unkept(payload, key)) else {
            return Ok(Some(LooseAnswer::Gone));
        };
        sink.write(&bytes)?;
        return Ok(Some(LooseAnswer::Kept { at }));
    }
    // …
    let message = (1..=MESSAGES.len())
        .find(|place| key == self::key(transfer, *place))
        .map(|place| &MESSAGES[place - 1])
        .ok_or_else(|| {
            SourceError::protocol(format!("transfer {transfer} wrote no message {key:?}"))
        })?;
    if message.bytes.len() as u64 > sink.cap().min(LIMIT) {
        return Ok(Some(LooseAnswer::TooLarge {
            size: Some(message.bytes.len() as u64),
        }));
    }
    sink.write(message.bytes)?;
    if message.late {
        // A few bytes a message opened. A memory that is full leaves the
        // list as it was: the message is read all the same.
        let _ = memory::set_text(&learned(key), "read");
    }
    Ok(Some(LooseAnswer::Read))
}
```

### The payload

A server forgets files, and your sync may keep some as items of a kind of yours. Name that item in the loose file's `item`, and while the mirror holds it live, knobas hands the byte read the payload your sync last emitted for it, as it hands a view the payload of an item the source no longer has ([An item the source no longer has](#an-item-the-source-no-longer-has)). knobas never reads the payload's bytes itself. Read your server first, and answer from the payload only when the server no longer has the file. Where the mirror holds no such item, expired or never synced, you are handed `None`: answer `Gone`.

The fixture syncs a failed transfer's `statusOut` as an item of its kind `message`, its bytes in hex in the payload with when they were kept (`kept_items`), and names that item in the entry:

```rust
json!({
    "file": {
        "key": format!("{transfer}-kept"), "path": format!("{flow}/statusOut"),
        "content_type": "application/xml", "size": kept.len(), "unchanging": true,
        "item": { "kind": MESSAGE, "key": item_key(transfer) },
    },
    "line": format!("Written by {last}"),
}),
```

The item's kind must be one of your `entity_kinds`: knobas looks the item up in the mirror by it.

### A file written again

Where your server writes a message a second time, as an integration server writes a variable again, name the new one as a loose file of its own and set its `follows` to the key of the one before. The viewer then offers *Compare with before* in its header: it runs the reader's pipeline over both files and compares what each gave, so two gzipped JSON bodies compare as JSON. knobas offers it where the same file list holds the file followed, so list both in one block. The fixture's fifth message is `statusIn` written again, following the first.

Give a version written again the same `path` as the one it follows, so the reader's defaults match it, and `J` and `K` land on the newest, the last of the list with that path. knobas tells files at one path apart when the reader saves one with *Download*: it counts each by its place among the files of the view at that path, whether or not they follow one another. The first `statusIn` keeps the plain name, the second saves as `statusIn-2`, and the third as `statusIn-3`. An ending comes after the count: the one the pipeline's last step gives, or with no pipeline the one the content type names (`statusIn-2.gz`), and none where neither is known. From its `follows`, the list also says *written again* on its row.

### Opening one from elsewhere

The pick is in the address, under the `state_keys` key your file list names in `pick`, so anything that opens an address opens a loose file. The fixture opens a message with the transfer's path and its *Messages* tab:

```rust
pub(crate) fn opening(transfer: &str, place: usize, stay: &Value) -> (String, Value) {
    let path = format!("{}{transfer}", crate::family::pages::TRANSFER);
    let mut state = stay.clone();
    state["message"] = json!([key(transfer, place)]);
    state["tab"] = json!([TAB]);
    (path, state)
}
```

`stay` is what the address keeps beside the message: its `entry`, and its `from` where it shows an earlier window ([A long item](#a-long-item)).

Three ways use it. The message stands among the [`changes`](#timeline) of the trace entry that wrote it, or as a chip of an entry that wrote it again unchanged. It is a value in [values by step](#values-by-step). And the [links](#problem) of a stopped transfer's *Problem* block open the message its step read and the answer it got. A fourth way needs no address of its own. *Overview*'s short list is a file list with `opens` set to the *Messages* tab ([File list](#file-list)), and knobas sets `pick` on each row. A fifth opens the tab without a pick: each transfer's row of the yard has a [link](#table) to its *Messages* tab (`row_link`, #2869), which picks the first. Each opens a message in one press, and none reads its bytes until then.

### What knobas does with it

- **Reads on a press.** The byte read is a person's read: it goes in the interactive lane and counts toward the four of the source's page reads in flight. Opening a file reads it, however it was opened, and opening the tab that draws a picture reads the picture. The watch and a draw from the mirror never do, and neither does a value that names a file.
- **Keeps an unchanging file for the session.** Its bytes and each pipeline's result over them go into the read cache, in memory, by the source and your `key`. A second press asks you nothing, unless the cache dropped them to make room or the source was built again, as it is after its settings change. Only bytes are kept: a read that answered too large or gone is asked again. Any other file is read again on each press, and nothing of its pipeline's results is kept. The cache is the app's: a test that calls your component through `knobas_wasm_host` reaches your `loose_bytes` each time.
- **Writes nothing to disk.** No byte of a loose file goes into the held read, a table, a log or a backup. The one press that writes its content to disk is *Download*.
- **Offers commands that read stdin.** *Run…* on a loose file lists only the reader's commands whose stdin is the file and that hold no placeholder, since there is no checkout for one to name. It hands them what the pipeline gave and runs them in an empty folder removed when the run ends. A place in their output links nowhere.
- **Matches the reader's defaults by `path`.** A default the reader saves on a loose file may be scoped to your page, so a file of the same `path` opens the same way on every item of the page.

On an item's detail, knobas draws a file list but opens no file from it, and draws a line in a picture's place: name loose files on your page.

### How knobas checks them

The contract battery's clause 43 holds every `file_list` block of the views it reads on your page, the tabs included, and the `item` of a loose file in any block ([testing.md](testing.md#the-batterys-clauses)). The key and the path of a file a value names are clause 38's or 44's, and a picture's are clause 45's. Each refusal names the fault, and the four on a loose file's own fields also say what to change. The table says it for all of them:

| The battery's message, after `clause 43:` | What to do |
|---|---|
| `a loose file at "…" has a blank key: give it a key of your own that names this file, …` | set `key`, such as the id your server gives the file |
| `loose file "…" has a blank path: give it one that is the same on every read, …` | compose `path` from what names the file on every read |
| `two loose files of the view share the key "…": …` | make each key name one file across every file list of the view. Each tab is a view of its own, so a tab may list a key the next tab lists too |
| ``loose file "…" follows "…", which no file list of the view names: list the file it follows in the same view, or leave out `follows`; …`` | list the earlier file in the same block, or drop `follows` |
| ``loose file "…" names an item of kind "…", which is not one of the source's entity_kinds (…): name a kind your descriptor declares, or leave out `item`; …`` | declare the kind in `entity_kinds`, or drop `item` |
| ``a file list picks by key "…", which its page does not name in `state_keys` (…)`` | add the key to the page's `state_keys` |
| ``a short file list's rows open key "…", which its page does not name in `state_keys` (…)`` | set only keys of `state_keys` in `opens` |
| ``a file list's `total` is … beside … files: it is set only where the source holds more than it sent`` | send `total` only past the files you send, or leave it out |
| `a file list's window is … to … of …: …` | send the first and the last entry your files come from, counted from 0 in the whole, and leave `window` out where they come from all of it |

These rules live in your views, which `knobas-adapter-check` reads only when you hand it an instance (`--views`, below). Without one it names the page and says nothing of its blocks. You do not need an instance to check them, though: call `check_file_lists(&state_keys)` and `check_loose_items(&kinds)` in a unit test, as [What knobas checks](#what-knobas-checks) shows. They are clause 43's own functions, and each answers the first fault in the words above.

## What knobas checks

Install and update refuse a page's fault in one sentence each ([checklist.md](checklist.md#the-gate)): the **pages** rule (a page on your own custom role, one per role, its name, `state_keys` and `draws`), **expiry**, **leaves with parent**, **opens at**, **nav counts** and **unread**, the **direct actions** rule (each of `direct_actions` one of your `source_actions`, named once, and none direct only and a check), and the **compares read** rule (each of `compares_read` one of your `source_actions`, named once). The contract battery holds the same six as clauses 29 to 32, 56 and 58, the direct actions rule as the first half of clause 47 and the last as clause 59, with their data halves: clause 30 checks the finished instant on real records, and clause 31 wants `page-view` to answer a view at the address of each such kind's first record. Clause 33 holds the tables of the views it reads, each page's first address and clause 31's, to name themselves apart, and fails a page's first address whose `page-view` fails: through knobas' host, a view whose tables do not name themselves apart is such a failed read. Clause 42 hands each page that `draws` kinds the full sync's live records of them and the counts of exactly those records, and holds that `rail-draw-with-counts` (1.12.0) draws what `rail-draw` draws from the records alone.

What your blocks say is in your views, which no install check reads. The battery holds them against a running source, and each rule is also a function of `view::SourceView` that you can call in a unit test. [testing.md](testing.md#the-batterys-clauses) says what each clause wants.

| What it holds | Clause | In a unit test | On an item's detail too |
|---|---|---|---|
| the `id` of each table | 33 | `check_tables()` | no |
| where an action may say `bulk` | 35 | `check_bulk()` | yes |
| a `steps` block, its `passes`, a step's `loop` and its `window` | 36 | `check_steps(&state_keys)` | yes |
| a `problem` block's heading | 37 | `check_problems()` | yes |
| the links of a `problem` block and of a table's row | 37 | `check_problem_links(&state_keys)` | yes |
| a `timeline`, its `start`, its `earlier` and `later` links and its entries' `changes`, a held file's `tag` | 38 | `check_timelines(&state_keys)` | yes |
| an action that names its `items` | 39 | `check_named_items()` | yes |
| a search's `field`, and its `ask` beside a list narrowed as the reader types | 41 | `check_search_fields(&state_keys)` | no |
| a `file_list` and its `window` | 43 | `check_file_lists(&state_keys)` | no |
| the `item` a loose file names, in whichever block | 43 | `check_loose_items(&kinds)` | no |
| a `values_by_step` block: its `view`, `pick` and `open`, a loop's `passes` and `keeps`, a parameter's `after`, an `expression`, what a step `called`, its `lines`, `keys`, `unset` and `values`, a held file's `tag` | 44 | `check_values_by_step(&state_keys)` | yes |
| a `picture`, its `marks`, its `dialog` and `heading` and each mark's `detail` | 45 | `check_pictures(&state_keys)` | no |
| a `form`, its fields and its `save` and `test` actions | 46 | `check_forms(&source_actions, &direct_actions)` | no |
| direct only: no queued button offering such an action, a form's `ask` and its `after` | 49 | `check_direct_only(&direct_actions, &state_keys)` | yes, where no form may be saved by a direct-only action |
| a form's loose-file fields and the action that saves them | 50 | `check_loose_fields(&direct_actions)` | yes |
| a table's `chip`, `span` and `pairs` cells, a column's `grain`, `align` and `searched`, and a table's `total` | 48 | `check_table_cells(&state_keys)` | yes |
| a `call_tree`: one a view, its rows, their keys, chips and lines, `quiet` values, `unsent` and the one row `here`; each branch read's answer | 51 | `check_call_trees(&state_keys)`; a branch's answer `call_tree::check_rows(on, &rows, &state_keys, false)` | yes |
| a `panel`, a `lead`, a `links` block and a page head's `keys` | 52 | `check_page_parts(&state_keys)` | yes |
| the view's `zone` | 57 | `check_zone()` | yes |

Each answers the first fault in words. `state_keys` are your page's, and an item's detail has none: hand `&[]` for one, so a step, a chip or a column that sets a key fails there.

The battery reads each page's first address, the address each row of its rail opens, the address of the first item of each kind that [opens on your page](#a-kinds-address), and every tab a page head of those names. It never opens the page of a kind's second item, nor follows a link that sets any key but a tab's. So a loop, a cut loop, a step that called something gone, a window or a picture without marks passes unseen unless the first item happens to have one. Hold those in a unit test: build the JSON of each address as your `page_view` does, from a recorded answer, read it into the SDK's `SourceView`, and call the functions of the blocks you draw.

```rust
use knobas_adapter_sdk::spi::view::SourceView;

let descriptor = MyAdapter.descriptor();
let json = my_page_view(&address, &recorded);
let view: SourceView = serde_json::from_value(json).expect("a view knobas can read");
for held in [
    view.check_steps(&state_keys),
    view.check_timelines(&state_keys),
    view.check_file_lists(&state_keys),
    view.check_loose_items(&["transfer", "message"]),
    view.check_values_by_step(&state_keys),
    view.check_pictures(&state_keys),
    view.check_table_cells(&state_keys),
    view.check_forms(&descriptor.source_actions, &descriptor.direct_actions),
    view.check_direct_only(&descriptor.direct_actions, &state_keys),
    view.check_loose_fields(&descriptor.direct_actions),
    view.check_call_trees(&state_keys),
] {
    assert_eq!(held, Ok(()), "{address:?}");
}
```

The fixture is held so on every tab of every transfer of its yard, and on every tab of the window before where a trace has one (`every_tab_of_every_transfer_keeps_its_blocks_clauses` in `crates/knobas-wasm-host/tests/it/pages.rs`). Take at least these: an item that stopped and one that still runs, one with a loop of several passes, one that ran once and one that found nothing, one whose step called something gone, one longer than you send and its earlier window, one with a value past 64 KiB, and one whose marks don't fit its picture.

Run the local check over your release before you publish it ([testing.md](testing.md#static-what-install-checks)):

```sh
cargo run -p knobas-wasm-host --bin knobas-adapter-check -- dist/knobas-adapter.json --views instance.json
```

It runs install's own checks. On success it names each page it held to the page rules, each kind a write is followed on until it rests, with the end it is followed to ([writes.md](writes.md#followed-until-it-rests)), and each source action you send directly: `source action test_lane_settings may be sent directly, as a check that changes nothing`, or `source action save_lane_settings may be sent directly, as a write` (a write you declare direct is still queued where the reader typed no secret and changed no loose file), or, for one you declare direct only, `source action recover_with_changes is sent only directly, as a write, and never queued`. It refuses one you declare direct only and a check, as install does (clause 49). It reads your descriptor as knobas loads it, so a component that exports no `direct-action` names none: its `direct_actions` are dropped, and a form's *Test* then fails clause 46. On a refusal it prints install's reason, then every static rule the descriptor breaks, each in install's words, where install names only the first. With `--views` and an instance of your adapter ([testing.md](testing.md#reading-your-views---views)), it then reads your pages as the battery does: each page's first address, each address your rail's rows open and every tab a head names, on its own address. It holds each view to the view clauses, 46, 49 and 50 among them, and names every fault with its clause and address. Leave `--views` out and it reads nothing at run time. A rule names its first fault, so fix and run it again until it passes.

## Checklist for a page

- [ ] The role is your own custom role, `<adapter_kind>:<name>`, and its claim carries `page` with a `name`.
- [ ] Every key a tab, pill, search, range, rail row or count sets is in `state_keys`.
- [ ] `page-view` answers the empty path, each path you hand out, and an unknown path with a head of its own; a page head is the first block.
- [ ] `page-draw` and `rail-draw` draw from records with the code `page-view` and `page-rail` use, and answer none where the records cannot draw the address.
- [ ] From 1.12.0, `rail-draw-with-counts` counts the rail from the counts it is handed, not the records; the battery's clause 42 passes.
- [ ] From 1.20.0, `page-draw-with-counts` counts a list's pills from the counts where they say what a pill counts, and from the records where the view state narrows further; the battery's clause 55 passes.
- [ ] A row's `key` is stable across reads and unique within its table; `no_match` is set only while a filter is.
- [ ] A view with several tables gives every table but one an `id`, each its own.
- [ ] `page-older` reads the table it names, narrows by the view state as that table does, and answers fewer than asked at the start.
- [ ] `page-rows` answers each key it knows as the table it names draws the row, whatever the view state narrows, and leaves out the rest.
- [ ] Every action is in `source_actions`; a write to an address reads it with `WriteOp::address()`.
- [ ] `opens_at`, `nav_counts`, `unread`, `expiry` and `leaves_with_parent` keep their rules, and each rail count's `unread` names a kind and tone declared so; the battery's clauses 29 to 33, 56 and 58 pass.
- [ ] Each kind an `opens_at` names in `with` is declared, and its first `parent` declaration names and keys the opening kind.
- [ ] Each `beside` of an `opens_at` is of a declared kind, by a key with at least one `at` part, each with a path that is not empty.
- [ ] A `steps`, `problem` or `timeline` block sets only `state_keys` in the state of a step, a pass, a chip, an `earlier` or a `later` link, and a timeline's `focus` comes from the address alone; the battery's clauses 36 to 38 pass, on tabs and details too.
- [ ] A table's `chip` cell sets only `state_keys`, a gone one names no address, and a `span` cell's `to` and `pieces` lie at or after its `from`, the pieces in order; clause 48 passes, on tabs and details too (1.16.0).
- [ ] A loop is one step with its `passes`, each labelled, and no step or pass to come is sent; clause 36 passes.
- [ ] An entry's `changes` name only what the entry changed, each with a value before or after, a text past 64 KiB cut and marked `cut`; clause 38 passes.
- [ ] An item longer than you send is read from its newest end, and every block drawn from it says the same window ([A long item](#a-long-item)); clauses 36, 38, 43 and 44 pass, on the earlier window too.
- [ ] From 1.17.0, a page that draws its trace as *Step by step* or *Changes* and has no timeline gives its values by step block `earlier` and `later` on the block's own tab ([A long item](#a-long-item)); clause 44 passes on the newest window and the one before.
- [ ] A search's `field`, where you send one, is on a key of `state_keys` other than the search's, each option worded and its own value, none blank; clause 41 passes.
- [ ] Only a table row's action says `"bulk": true`, and its `confirm` reads after knobas' sentence with the count; an action that names `items` stands off a table row and names no `entity`; clauses 35 and 39 pass.
- [ ] A kind whose items move after a write declares where they rest and is refreshed by id ([writes.md](writes.md#followed-until-it-rests)).
- [ ] Each loose file has a key of your own and a path that is the same on every read and every item, marks `unchanging` only a file that never changes, names an `item` only of a kind you declare and `follows` only a file of the same list, and `loose_bytes` answers it whole or not at all; clause 43 passes ([Loose files](#loose-files)).
- [ ] A `values_by_step` block counts its entries in the item's whole record, gives every write of a local name the same `local` line, cuts a text past 64 KiB and says `cut`, and names its `focus` and where the item `stands`; clause 44 passes.
- [ ] From 1.16.0, a block drawn as *Step by step* or *Changes* says so in `view` and names its `pick` among `state_keys`; your read takes the part of `pick` before `/` as an entry, for `focus` and the window, and draws the same block for every step of one window ([The open step](#the-open-step-pick)).
- [ ] Each column says its `number` (the same text as its dialog mark's `label`), `kind`, `began` and, once it ended, `ended`; a loop is one column with `loop` and its `passes`, `keeps` on the loop alone, and no `number`, `loop`, `passes` or `keeps` on a pass ([Columns](#columns)).
- [ ] From 1.17.0, a step whose entries interleave with another path's is one column with its `runs`, never several columns that share a `number` ([Columns](#columns)).
- [ ] From 1.17.0, an item's way in hands a `lead`, `links` and its blocks in `panel`s, each headed; a step's row opens its address with `state`; lengths are `length` cells or a column said from a `since`, never worded text; the head hands `keys` on every tab; clauses 37, 44, 48 and 51 pass, on tabs and details too ([An item's way in](#an-items-way-in)).
- [ ] From 1.17.0, a loose file that stands under one name beside another file of that name carries a `tag`, at most 8 characters, such as the end of its id; and where a link opens a value from outside the block, its values by step block names that key in `open`, and the link sets it to the name with `pick` on its step ([The value dialog](#the-value-dialog)).
- [ ] A parameter is a write with `side` and an `after`, at the step it belongs to, never dropped, never in `unset`; an `expression` is at most 1 KiB; `keys` and `unset` name each name once; a call your server no longer has is a `gone` chip with no address; clause 44 passes.
- [ ] No repeat, count, *pass N of M*, list folding or run length is handed: knobas works each out ([What knobas works out](#what-knobas-works-out)).
- [ ] A `picture` block's file has a key that names one picture in your whole source and says `unchanging`, its width and height go out together or not at all, each mark's box lies within them and its `radius` is on a `box` alone, and a picture your marks don't fit goes out without them under a note; clause 45 passes.
- [ ] A picture the reader opens with `M` says `dialog`, goes out on every tab's view under the key its inline copy has, sets in each mark's `state` only the keys that name its step, sends its marks in the order the item reached them and a `detail` with facts or chips where you have them; clause 45 passes ([The picture as a dialog](#the-picture-as-a-dialog)).
- [ ] A `form`'s fields each have an `id` of your own, apart from the others and never `id` or `knobas:…`, a label, and the value your server holds; a `secret` field says only whether one is `set`, and no view, payload or log line holds the secret ([Form](#form)).
- [ ] A queued *Save* reads only the fields it is handed; a form's `test` is declared in `direct_actions` as a check and changes nothing; a form with a `secret` field has its `save` declared there too, without `check`, and checks inside the action that the item hasn't moved; a *Save* whose `write` compares every value as read is in `compares_read` (1.21.0); clauses 46, 47 and 59 pass.
- [ ] `direct_action` answers each action you declare direct and refuses every other by name, `protocol` with no status; after a direct *Save*, a refresh of the item says whether a secret is set and never what it is.
- [ ] A form's history, where you draw one, is a table in a side panel, a row per version, newest first and marked current in words, with *Revert…* a queued row action that asks.
- [ ] An action that only a form sends, such as a recovery, is declared direct only and no check, and no button of yours offers it; its `ask` has words, its `after` sets only `state_keys`, and its form stands on a page, never a detail; clause 49 passes ([Direct only](#direct-only-the-ask-and-the-address-after)).
- [ ] A loose-file field names its file by a key and a path, its form is saved by a direct write, and your action checks that the key it was read with is still current, writes a changed file as a new version that `follows` the one read, and never quotes the bytes in an error, a `line` or a log line; clause 50 passes ([A loose file in a form](#a-loose-file-in-a-form)).
- [ ] A `call_tree` marks exactly one row `here`, keys every row apart from every other and alike on every address that draws it, sends the way to the row `here` with its children and the rest `unsent`, and holds at most 2,000 rows; `page_branch` answers each row you sent `unsent`, none `here`; clause 51 passes ([Call tree](#call-tree)).
- [ ] The local check passes, names your page, each kind you expect a write to be followed on, and each action you send directly; with `--views` and a test instance, it names each address it read and no fault.
