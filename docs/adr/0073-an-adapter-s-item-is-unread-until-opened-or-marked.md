---
status: accepted
---

# An adapter's item is unread until it is opened or marked, for what the reader saw

Beside [ADR-0063](0063-a-run-is-unread-until-opened-or-marked-and-counts-in-one-of-five-bubbles.md), which says the same of a build's run, and a companion of [ADR-0066](0066-a-custom-role-may-have-a-page-which-its-adapter-composes-from-blocks.md): the nav's count of a tone whose items can be read follows the marks, where ADR-0066 says the counts are of a state and no unread mark. Decided 2026-12-18 on #3020 (Björn, 2026-12-16, of an adapter page's rail: "any new red bubble actually is something real new. It's something that has to happen locally"). Forks ruled by Fable and by the implementer on Opus are named as such on the issue.

## Decided

- **The adapter says what can be read.** A kind names the tones of its state chip whose items can be (`unread`), and a count of its rail names the kind and tone it counts (`unread` on a `RailCount`). Both came with `knobas:adapter@1.21.0`. A kind or a count that names none is as it was.
- **An item is unread** while its chip draws a tone its kind names, the reader's own tone for a word included, and it has no mark.
- **A mark** is one row in `knobas.item_read` (migration `0121`): the item, when, and what the reader saw, its state and its finished instant. One kind of mark: it is written only for an unread item, so nothing is marked while it runs. Opening the item's address writes it, and so does *Mark … as read*. A press writes one activity line, opening none.
- **A mark is for what was seen.** An item that then holds another state or another finished instant has no mark. The finished instant catches a restart that fails again between two syncs, where the word is the same before and after. A kind that declares no finished instant misses that one.
- **The count is the mirror's alone.** A mark is on an item, and a source's live rail answers a number. A number that led the mirror would be one the reader can neither open nor clear. So a new failure shows with the next run or refresh.
- **Nothing is sent to the source**, and no adapter is told.
- **Nothing is seeded on an upgrade.** At first every such item is unread, so the first count is the one the page showed before. One *Mark all as read* on the nav entry settles it.
- ***Undo* takes back its own press.** The press's instant stands on each of its marks and is handed back with the ids. A mark that went since stays gone, and one written since stays.

## How the count stays off the items

- `sync.kind_count` (`0111`) keeps how many items of a kind share their values at its state and parent paths. `sync.item_readable` keeps one narrow row per item with the hash of those values, and a mark carries the same hash. The unread items under a parent are then the kept count of the items less the number of their marks, however many of either there are.
- **The number of marks is stored**, in `knobas.item_read_count`, one row per source, kind and hash. Four statement triggers on `knobas.item_read` keep it, in the transaction of whatever wrote the marks: a press, an *Undo*, a run's last step, a removed source, a truncated table. Two things write it besides them. A restore loads the marks and their number from one archive, with the triggers off. A full sync counts the source's marks again as its last step, so a number that is ever wrong is right after the next one. Until then too high a number takes unread items off the bubble. Where it says a lane has none left, *New* also lacks those of its items that only the mirror would list.
- The unread items themselves are found by that hash, so marking 500 of 500,000 or listing the three new ones reads no other item's record.

## A run and a press

A run's transaction stays open across its network work (`docs/contract.md` section 10.6(c)). A run that dropped marks as it wrote its batches would make the reader's next mark of those items wait for the whole run (#632's shape). So a run settles the marks once, as its last step before it commits, under a lock every press takes too. A press during the run sees the mirror as committed and marks what the reader sees. The run's last step then compares that mark with what it wrote. It compares only the marks of items the run moved (`sync.item_read_due`), and all of them after a full sync, so a run that brings one item costs the same beside 100,000 marks. A press that meets that step waits for it, a moment, and marks only what was unread before it and still is the same.

## When a mark goes

With its item: expired, tombstoned by the adapter or swept, in the run that did it. One whose item the mirror holds nothing of goes with the source's next full sync, so the marks a backup brings back meet the mirror as it fills. A source removed with its items takes their marks, those of a press it met too. Only an app that quits in the instant between the two leaves them. A kind read for the first time has its marks compared, since no run noted its items before. So have the marks written under a new declaration while a run under the last one was out.

## Rejected

- **A count that leads with the page's live read.** It could count what nobody can open or mark.
- **Seeding the history read, as ADR-0063 did.** Builds' upgrade changed the number the top bar showed. Here it does not change.
- **The mark dropped in each batch**, for the reason above.
- **The marks counted when a count is asked.** Beside 100,000 marks each such count read all of them, 301,408 buffers and 0.6 s where the table was never analyzed, and a run that brought one item compared them all.
- **A mark compared when it is read, and never dropped.** An item that failed, ran and failed again with no finished instant would be read once more.
- **The state and the finished instant read from the payloads when a count is asked.** On 500,000 items such a read took 1.8 to 2.3 s (#2826).

## Consequences

- A kind that names tones costs one row an item in `sync.item_readable`. Its items are read once, before the first run after the adapter declared them, and again when the declaration moves a path, which keeps the marks.
- A page's answer carries the unread numbers beside the adapter's rail (`PageRail::unread`), so the window draws every bubble of a rail, and the same numbers read again after a mark, from one list.
