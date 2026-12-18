---
status: accepted
---

# A shown page is watched, and a watch may write the mirror

Widens [ADR-0042](0042-a-page-shows-what-knobas-last-read-and-reads-the-source-behind-it.md) and [ADR-0031](0031-refresh-is-an-optional-read-of-one-item-serialized-behind-the-run.md), for [adapter pages](../../CONTEXT.md#adapter-page) ([ADR-0066](0066-a-custom-role-may-have-a-page-which-its-adapter-composes-from-blocks.md)). Spec #2719, origin #2635, the grilling of 2026-11-30 over the clickdummy in `mockups/orchestra/`. Accepted with #2720 (2026-11-30).

*Amended 2026-12-01 (#2766): the new state of a row that stopped matching the filter is read from the source by its key. The adapter filters, so its answer for the address leaves the row out and cannot say its state. After each read of the address that answered, the page asks the adapter for the rows its tables hold that the answer left out (`Source::page_rows`, `page-views.page-rows` in `knobas:adapter@1.9.0`), as the mockup reads each process that left its list by id. The read goes in the background lane and counts toward the source's four in flight. Each row the adapter answers is drawn in its new state where it stood, tinted where that changed it. A key the adapter no longer knows is muted, as last answered; so is every such row of an adapter that reads no rows by key, which is the default.*

*Amended 2026-12-11 (spec #2870, #2873): a watch read never replaces a field that holds unsaved input, and it lands on a form block field by field, while the reader types too. A field the reader hasn't touched takes the value read. One that holds an edit keeps it, and where the source's value under it changed since the edit began, it says what the source holds now, "Now 30 on the source" (a secret field, #2875: "Changed on the source"), its mark's was the new value. Until then the page kept the whole block as drawn while focus was in one of its text fields. While any field holds unsaved input, a change of address asks "Discard your changes?" first: Back, a tab, `J` and `K`, a crumb, the rail, the launcher, a link. Nothing of the edit is kept once the form is gone, in memory or in browser storage.*

*Amended 2026-12-17 (spec #3047, #3057): a read the page leaves is called off. A later read of the page, a draw, the page gone, or the page hidden while a tick is out aborts the read under way: the page names each source read it sends (`page_view`'s `read`) and asks the backend to call it off (`cancel_read`), which drops the guest call and every request it has not sent, and its slot of the four is freed at once. A source's ticks share one of the four, so at most one is out, and a person's read that waits goes before any tick that waits: a page opened while others tick is read at once. The cap stays four, kept in the app.*

*Amended 2026-12-18 (spec #3047, the Fable ruling for Björn on #3057; built on #3066's round): an opened page never waits behind a tick. A person's read that finds all four of a source's slots taken while a tick holds one calls that tick off: the backend gets `cancel_read`, the slot is freed at once, and the read takes it. A tick called off so counts no failure and reads again one pace on. The rail's reads are named as the page's are (`page_rail`'s `read`, `rail:<uuid>`), so its tick gives way the same. A person's read that finds four person's reads out still waits; none of them is called off.*

## Why

knobas reads a source in two ways: the sync, every few minutes, and a page's one read behind what it drew (ADR-0042). A list that changes every few seconds, such as an integration server's processes, has neither. The reader would press ⌘R again and again, and the list would jump under the pointer each time. And only a run or a refresh writes the mirror, so the launcher and the counts lag behind what the page has just shown.

## Decided

### Three reads

| | When | What | Kept |
|---|---|---|---|
| **The sync** | on the source's schedule, whether anyone looks or not | what the adapter keeps of each kind | the mirror |
| **The [watch](../../CONTEXT.md#watch)** | at a pace, only while the page is shown | the address in front, and nothing else | in memory as any live read (ADR-0032), and held as a page's read (ADR-0042) |
| **A read on a press** | never by itself | one thing the reader asked for, such as a message's content | nowhere |

- **What the sync keeps of a kind is the adapter's business.** A watch is never a full sync.

### A page opens from the mirror

- **A page opens at once from the mirror**, through the draw with no network, and says that it is as of the last sync. Only a read never made waits for the source.
- **Where knobas holds a read of that address** made since the source's items last changed, it draws that and says from when (ADR-0042). The last read of an address is held as any page's is, by its address and its view state.
- **The watch then reads the source** for the address in front and lands over what is drawn, replacing only what changed.
- **A filter is drawn from the mirror first** and then asked of the source. Rows older than what the mirror keeps are read from the source as the reader scrolls or searches.

### The watch's rules

- **The shell runs it**, for the one page in front, while the window is visible. Nothing is read while the window is hidden or another page is in front, and one read is made on the reader's return.
- **The pace is the reader's choice per source**: 2 s, 5 s, 15 s, a minute, or only on a press. The source's default is a constant in its descriptor. A view's answer may name a pace of its own, which overrides both while that view is shown.
- **`L` pauses. `R` and `⌘R` read now.** Either reads the address in front and nothing else.
- **After a write from the page, the pace is 2 s for 20 s.**
- **A source that does not answer is asked half as often each time, up to a minute.** The page keeps its last answer under ADR-0042's held line, and the status bar names the source.
- **A page's reads are held to four in flight per source**, where the watch issues them. A tick rides the background lane. The first read of an address and a pressed read are a person's.
- **No read replaces a form field that holds unsaved input.**
- **The *Live* control stands where a page's *Refresh* stands.** It says the pace and counts down to the next read. Its menu says the pace, that this is not the sync and when the source last synced, and offers *Read now* and *Sync now*.

### Nothing moves under the reader

- **A table lands a read by the rule the app already has for its own lists** (`app/src/lib/tf/held-order.svelte.ts`, `land-in-place.ts`), without the *Show N new* button. A changed row is redrawn in place and tinted once. A row that stopped matching the filter stays, in its new state, until the reader filters again. New rows join at once while the reader is off the list, and wait while the pointer is on it or a row is picked.
- **Scrolled down, new rows join above** and the rows in view keep their place.
- **Every row is one height**, so a row that gains an action does not grow. A running row's duration counts between reads.

### A watch may write the mirror

- **After a watch's read, each row that names an item is compared with the mirror.** An item the mirror lacks, or holds in another state than the row shows, is [refreshed](../../CONTEXT.md#refresh) (ADR-0031), so the launcher and the nav's counts are current while the reader looks.
- **Only rows on screen, in the background lane, and not while a run of the source is in flight.** A refresh a watch asks for takes the source's lock only if it is free, as the reader's *Refresh* does (ADR-0031, amended 2026-11-12), and otherwise skips. It never waits for a run and never makes one stand aside, as a landed write's read-back does (ADR-0031, amended 2026-11-24), so it never competes with the sync.
- **Only for a kind the adapter can read one item of.** Otherwise the next run brings it.
- **The watch writes nothing itself.** The refresh is the one path that puts a single item into the mirror outside a run.

### No Inbox entry and no notification

- **An adapter page raises no Inbox entry and no desktop notification** for its items, whether a watch saw them or a refresh or a run wrote them. The nav's counts (ADR-0066) are the signal. A source's failed sign-in is raised as for any source.

## Rejected

- **A shorter sync interval in place of a watch.** A run reads the whole source whether anyone looks; a watch reads what is on screen, which is cheap enough to repeat every few seconds and costs nothing while nobody looks.
- **A watch that writes its rows into the mirror itself.** A row is a view's answer, shaped for drawing. The mirror takes what a run or a refresh emits, with links on arrival and the rest of a run's per-item work (ADR-0031).
- **A *Show N new* button.** Björn, 2026-11-30: "it's bad". New rows join when the reader is off the list instead, with nothing to press.
- **An Inbox entry for what a watch sees.** A watch that saw a process stop would put it in the Inbox within seconds of a glance at the page, and not at all while the page is shut. The nav's counts say the same from the mirror whether the page is open or not.

## Where this differs from the mockup's README

- A watch writes the mirror, through a refresh of the items it sees and the mirror lacks. This answers the README's open question 1.
- Nothing goes to the Inbox. The README lists the Inbox among what the sync's mirror feeds.

## Consequences

- ADR-0020's rule 1 (a view is read when the detail opens) is amended in place, with a dated note, by the ticket that builds the watch: a view on an adapter page is read again at the watch's pace. ADR-0031 is amended on who refreshes, and ADR-0042 on a page address being held and drawn from the mirror.
- The cap of four is kept in the app, where the watch issues its reads. The HTTP crate does not change.
- The IPC schema gains reads for a view and for older rows, and the per-source default pace setting, carried in a backup and dropped with its source (contract §10.8).
- A migration is owed for the held read of a page address only if the held read's key cannot take an address as it is. #2730 settled it: the key takes one as it is, and no migration was needed (ADR-0042's note).
- Open until a real server is read, and the adapter's spec to settle: the right default pace.
