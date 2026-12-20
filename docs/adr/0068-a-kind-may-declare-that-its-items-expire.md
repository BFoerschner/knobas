---
status: accepted
---

# A kind may declare that its items expire

Amends the [tombstone hold](../../CONTEXT.md#tombstone-hold)'s entry in `docs/contract.md` §4.1, *Full sync = reconcile* (#2702), for [adapter pages](../../CONTEXT.md#adapter-page) ([ADR-0066](0066-a-custom-role-may-have-a-page-which-its-adapter-composes-from-blocks.md)). Spec #2719, origin #2635, the grilling of 2026-11-30. Accepted with #2720 (2026-11-30).

## Why

An integration server runs a great many short-lived items, and its source keeps them long after they finished. A kind of such items has no way to leave the mirror while its source still has them. The [sweep](../../CONTEXT.md#sweep) removes only what a full sync of an exhaustive kind no longer emitted ([ADR-0003](0003-per-kind-full-sync-exhaustive.md)). And since #2702 a run that would tombstone at least ten of a kind's live items and more than half of them is rolled back. So such a kind would fill the mirror. An adapter that tombstoned its finished items, or stopped emitting them on an exhaustive kind, would hold its own sync.

## Decided

### The declaration

- **A kind may declare that its items [expire](../../CONTEXT.md#expiry)**: where an item's finished instant is, which states rest with the keep time the adapter suggests for each, and optionally a group with its label, read from a declared path. The parent is the one the kind already declares.
- **Install and update check that an expiring kind declares where its finished instant is**, and refuse it otherwise.
- **The first sync checks the paths on real records**, as for any declared path: the finished instant and the group must resolve. A miss does not stop the sync. Expiry is off for that kind, and the health line names the path.

### The reader's keep time

- **A keep time per resting state, at three levels**: the source, a parent, and a group inside a parent. The nearest setting wins, then the adapter's suggestion.
- **The choices are *do not keep*, 1 day, 7 days, 30 days, 90 days and *forever*.**
- **The source's level is set on its page in Settings.** A parent's and a group's are set on the adapter page, from that scope's menu, in a dialog the shell owns. All three are carried in a backup and dropped with their source. (*Amended by #3235, 2026-12-20: they go only where the source's items go too. A source removed with its items kept and added again under the same id finds them. Without them its first run would expire what the reader chose to keep. Times left under an id whose items are gone are dropped when a source is added under it.*)

### knobas enforces it

- **knobas enforces expiry, because an adapter has no view of the mirror.** It does not know what the mirror holds, the keep times are the reader's, and its own tombstones would count toward the hold.
- **An item past its keep time leaves every reader's view as a tombstoned one does, marked as expired.** The check runs on arrival, so *do not keep* never writes a finished item, and after each run of the source.
- **An item that is [linked](../../CONTEXT.md#link) or sits in a [job](../../CONTEXT.md#job) does not expire**, so nothing the reader put somewhere goes missing.
- **An expired item is not counted by the tombstone hold and raises no health line.** A kind built to expire does not look broken. When the source emits the item again in a state that is kept, it is live again.
- **A shorter keep time takes effect at the next run. A longer one brings nothing back by itself.**
- **An expired item is still found by searching the page**, read from the source as rows older than the mirror keeps ([ADR-0067](0067-a-shown-page-is-watched-and-a-watch-may-write-the-mirror.md)).

### An item may leave with its parent

*Amended 2026-12-18 (#2855).* Some items have no life of their own. The messages an integration server keeps of a process have no finished instant while the process waits, rest in no state of theirs, and must stay for as long as a linked process does. No keep time of their own can say that.

- **A kind may declare that its items leave the mirror with their parent.** It is a flag beside the keep times, and a kind may declare either or both. Install and update refuse it on a kind that declares no path to its parent's key.
- **After each run, a live item of such a kind expires once its parent has expired or is a tombstone**, whoever tombstoned the parent and in whichever run. It leaves as any expired item does: marked as expired, not counted by the tombstone hold, and counted in what the run removed. An item under one that just left leaves in the same run.
- **What keeps such an item is the same exemption, asked of the item itself**: it is linked, or sits in a job. A linked parent never expires, so its items stay with it. An item whose parent the mirror never held stays, because a parent need not be mirrored. *Amended 2026-12-18 (#3082)*: a parent the run refused on arrival takes along the items of such a kind that the same run hands or that the mirror holds live. The ones handed with it or after it are not written, and the others expire at the run's end. An item handed in a later run that does not hand the parent stays, where the mirror never held that parent.
- **The run remembers the parents it refused** (#3082), in memory and for its own length. Nothing is stored: a table of every parent ever refused would grow as fast as the items it is there to stop. A parent the same run later writes is forgotten, and what was refused in between is not brought back. Where the run's data check turns a kind's expiry off, the run forgets the parents it refused of that kind and the items refused under them: nothing more leaves on their account.
- **A refresh that walks a parent** (ADR-0047) refuses as a run does, for the walk's length: items it hands with or after a parent it refused are not written. Nothing runs after a walk, so an item it does not hand waits for a run.
- **A parent that comes back live brings no item back.** Each is live again only when its source hands it again. An adapter that hands an item once does not get it back.
- **The parent is found by the key the kind declares**, as its keep time finds it, and never by a name. knobas stores it per item (`sync.item_leaves_with`, migration `0120`), so a run reads an item's record again only when the item or the declaration changed.

### An expired item is deleted

*Amended 2026-12-20 (#3138).* Until then an expired item kept its rows for good, as any tombstone does. A mirror whose kinds have keep times gathered them without end, and every search read all of them: beside 200,000, a word in one source cost 32,265 buffers against 10,241. Björn: "after an item is expired obviously it should be deleted." Fable ruled the rest.

- **The run marks, and a pass behind it deletes** (`knobas_sync::expired_rows`): both of the item's rows, and with them everything knobas derived from it. The pass runs once after each start and after every run, one at a time, in batches of 1,000 with a pause between them, and then vacuums what a search reads once at least a thousand items and a fiftieth of the mirror were deleted since the last time. What expired before this goes the same way. A batch takes only rows nobody holds, so nothing waits for it, and a quit loses at most the batch it cut, which the next start takes again. A pass that breaks off, with its connection gone or on an error, is made again by the scheduler's tick, twice at most (#3191, 2026-12-20).
- **The same pass marks the mirror's pages all visible again** (#3172, amended 2026-12-20), whether or not anything expired. A run stamps every row it saw, which takes the mark off the row's page, and autovacuum doesn't reliably give it back. Past 1,000 unmarked pages and a fiftieth of the file, the pass vacuums `sync.item`. Where somebody's open transaction holds the marks back, or they are missing with nobody open, the scheduler's tick asks for a pass for the marks alone: until that transaction is over, or once more. After five passes that vacuumed and left marks missing, nothing is waited for until a run ends.
- **Only what expired.** An item the sweep or its adapter tombstoned keeps its rows, and so does one that is only hidden because its source is off. One that did expire goes whether its source is on, off or removed.
- **What a reader made keeps its item.** An expired item keeps both rows, hidden as before, while one of these names it: a link in any state but a proposal nobody answered, a job, tracked or observed time, a worklog, a write in the queue, sent or not, a link set's member or rule, the steps of a *Start work*, a checkout path set by hand, a hidden monitor. It goes at the first pass after the last of them is gone. No folder or file of a checkout is ever touched.
- **A write to the source goes through without the item's rows.** The source still has the item, and an adapter's page draws it from there with its actions, past its keep time too. A comment, a move or a page's action about it is queued and sent as before, and the queue and the standup name it by its id.
- **knobas records nothing of its own about an item that is gone.** A panel can stay open on one. The time a person states and a link set's member have no foreign key to it and nothing to send, so their writers hold the item first (`knobas_core::hold`) and answer "… is not in knobas: it expired, or it was never here". Before, a timer was accepted on any id; since time draws its title from the item, it would show a bare id for good, and the reader can give it a label instead. A link, a checkout path and a hidden monitor are refused by their key. A note is saved without the link. What knobas observes by itself is kept as it is, with the id.
- **What goes or stays beside it.** A proposal nobody answered is knobas's own and goes with the item. A favourite, *Hide here*, an inbox decision and the history's lines stay where they are.
- **An expired parent stays while a live item leaves with it**, so that a later run still finds that item.
- **An item the source hands again after its rows went comes in as a new one.**
- **An item that leaves with its parent is not brought in alone.** A refresh, a watch's catch-up or a direct write writes none that the mirror doesn't hold live, under a parent it doesn't hold live either, unless the same read hands the parent. A run that hands such an item alone after its parent was deleted does write it, and it stays until a run hands the parent again. knobas keeps no list of the parents that left, for the reason given above: it would grow as fast as the items did.
- **An adapter's tombstone for an item that isn't there is nothing.** For a kind that expires or leaves with its parent, one of an item the mirror doesn't hold, or holds expired, is neither written nor counted toward the hold. Written, it would stay for good, since it is not marked as expired. (*Amended by #3195, 2026-12-20: the hold counts no tombstone for an item that was not live, of any kind, so a source that clears its old items never holds its own sync by them.*)

## Rejected

- **Deleting in the run** (#3138). A run holds what it touched until it commits, across its network work, and a reader's link to such an item would wait for it.
- **Dropping only the mirror's row and keeping the entity**, as a removed source's purge does (#3138). Every search reads the set of withdrawn entities, so it would stay as large.
- **Copying the parent's keep time to its items** (#2855). It needs a finished instant per item, and it would expire the items of a parent that is linked and stays.
- **The adapter tombstoning its finished items.** It has no view of the mirror and none of the reader's keep times, and its tombstones count toward the hold, so a busy hour would hold its own sync.
- **Leaving it to what the sync keeps.** An item the sync stops emitting is swept only on an exhaustive kind, and the sweep then counts toward the hold as well.
- **Exempting a whole kind from the hold.** The hold guards against a credential the product now answers as an anonymous guest, and such an answer can empty any kind. Expiry removes by a finished instant and a keep time only, which a guest's answer cannot cause.
  *Amended 2026-12-18 (#2855): an item that leaves with its parent is the exception. A run that tombstones too few parents for the hold to stop it takes their items along, uncounted. The hold still judges the parents first, and a run it stops expires nothing.*
- **One keep time for every state**, which could not keep failures longer than successes. **A keep time per source only**, where a noisy scenario would decide for a quiet one.

## Where this differs from the mockup's README

- Keep times are new. The README's sync keeps each process that stopped and says nothing of how an item leaves the mirror.

## Consequences

- The tombstone hold's entry in `docs/contract.md` §4.1 is amended with a dated note by the ticket that builds the exemption: an expired item is not counted. The [sweep](../../CONTEXT.md#sweep) and ADR-0003 are unchanged. Expiry is not a sweep, and it applies to any kind that declares it.
  *Amended 2026-12-01 (#2770, the early review's M1): a run's count of what it removed without the adapter handing a tombstone, `swept` in its report and the run log, also counts what it expired, so a run whose only change was that items expired says it changed the mirror and the nav's counts are read again. The count keeps its frozen name and no column is added; the mechanism stays apart: the sweep's rule, the hold and ADR-0003 are as above, and a backfill, which never sweeps, may still expire.*
- Migrations gain the mark that an item expired, and whatever the keep settings at a parent and a group need beyond settings rows (contract §10.8). The source crate gains the declaration and its battery clause, and the IPC schema the keep settings.
- Open until a real server is read, and the adapter's spec to settle: the suggested keep times.
