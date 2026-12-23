---
status: accepted
---

# Refresh is an optional read of one item, serialized behind its source's run

After a write landed, knobas caught the mirror up with an incremental run of the whole source, which several send paths skip, so a write could draw *queued* until the next scheduled run. Decided 2026-10-25 (Björn, refresh-after-write grilling): **a [refresh](../../CONTEXT.md#refresh) is a new, optional `Source` read of one item by id. It answers the same `SyncItem` a run emits, goes through the same item write, and takes the source's run lock instead of checking an item version.**

- **Optional.** An adapter that cannot read one item, or an external one built against an older WIT minor version, falls back to a run: its detail draws *Sync now* where others draw *Refresh*. In the WIT world (ADR-0028) it is an additive minor version and a §10.8 entry.
- **After every landed write, from every send path.** The item the write made (by the receipt's `remote_id`) or wrote to is refreshed first, then a run of the source follows, waited for as `sync_after_write` waits, for what the write changed elsewhere.
- **Serialized, not versioned.** A refresh waits for an in-flight run of its source and reads after it commits, because item writes overwrite unconditionally (`ITEM_UPSERT`) and a run fetches inside its transaction. *Amended 2026-11-12 (`docs/decisions/2026-11-12-a-page-asks-for-what-it-draws.md`): a run holds the lock for the whole run, minutes for a large one, so the reader's* Refresh *takes it only if it is free and otherwise reads nothing and says the sync is running; a landed write's refresh still waits. Serialized either way.*
- **A run's per-item work, for one item.** Links on arrival, a monitor's samples and alerts, the context follow and the saved-view projection, plus an event the shell re-reads on. No "synced" activity line. An id the source no longer answers for is tombstoned.
- **A failed refresh is only a failed read.** The write stays `sent`, its [echo](../../CONTEXT.md#echo) says *sent*, and the next run settles it.

## Amended 2026-11-24: a run stands aside for a landed write's read-back

The pr-state fix (`docs/decisions/2026-11-24-a-pull-requests-state-shows-at-once.md`, Fable's ruling 1). A run holds the source's lock for its whole walk of the forge, and every landed write starts one, so a second write's read-back waited out the first's whole run: create a pull request, merge it, and *Merged* waited 3.5 s at seed size, minutes at Björn's.

- **Serialized still, never beside a run.** The read-back asks for the lock first; once it waits, the run in its way is stopped (`Scheduler::stand_aside`): its future is dropped, its transaction rolls back, and Postgres hands the lock to the read-back, so a run started in the gap queues behind it. The run after the write starts again from the same stored position.
- **Ends as a quit-cancelled run does**: its row closed with `stood aside: a landed write's read-back went first, write N`, its watchers told once, no verdict on the credential, the backoff untouched, not counted as a failure.
- **Never stopped**, and the read-back waits as before: a run a person pressed or joined, a first sync or a backfill, a source with no stored position (its run owes a full sync and its sweep), a source with no run that ended `ok` within max(10 min, twice its interval), and a read-back that never waits on the lock (nothing in flight, a kind the adapter does not read).

## Amended 2026-11-25: a run a landed write started is read on to its end

The TeamCity run fix (`docs/decisions/2026-11-25-a-started-run-moves-on-at-once.md`, Fable's ruling). A landed *Run* is read back as TeamCity queued it, and nothing read it again until the source's next scheduled run, 300 s on the live sources: every page said *queued* while the agent ran it.

- **The read-back goes on while the item is a run in flight.** Where the item a landed write was read back by is a run (its kind's frame) with no `finished` instant, it is refreshed by id again under `Lock::Try`: every 2 s for 30 s, every 5 s up to 5 min, every 15 s after, as a person's read for the first 30 s and then in the background lane. A run of the source holding its lock skips the tick. It ends when the run finished or is gone, after 2 h, after 5 failed reads in a row, when the source is turned off or removed, or at the quit; at most 5 runs of a source at once. Not polling for somebody else's change: the press started the process, and reading it to its end is that write's read-back.
- **A refresh that finds the item as the mirror holds it is `Unchanged`** (only stamped, as a run leaves an unchanged row), and tells nothing unless a write is being read back, as a walk with no news. So a build waiting an hour for an agent costs the window nothing.
- **A refresh's event with no write behind it drops what a run of its source drops** in the window's answers, not every answer; a failed one drops nothing.

## Amended 2026-11-27: a started run brings its chain

#2594, ADR-0064's *build chain* group. A run waits on others before it starts (TeamCity's snapshot dependencies), and the press that queued it queued them too; the run after the write caught them queued and nothing read them again until the next scheduled run.

- **A run kind may declare the runs a run waits on** (`waits_on`, a list of item keys in the run's own source). TeamCity asks each build for `snapshot-dependencies(build(id))` and writes their keys beside the record as `waitsOn`. The chain is read from the started run's own record, never by searching.
- **On every read of a followed run, each run it waits on that the mirror does not hold as finished is followed too**: read by id at once, since it may not be mirrored yet, then as the started run is, to the same ends, and it brings its own. It keeps the clock of the run that brought it, so the chain's 30 s as a person's read and its 2 h end where the started run's do.
- **A chain counts against the 5 runs of a source run by run, and only a write's own run makes room.** A run of a chain joins only a free slot and stops nobody; one left out joins on a later read of the run that waits on it, once a slot frees. So the started run is never stopped by its own chain, and a source has at most 5 follows reading at once however long the chain.

## Amended 2026-12-01: a watch refreshes too

Spec #2719, #2746, [ADR-0067](0067-a-shown-page-is-watched-and-a-watch-may-write-the-mirror.md). A watched adapter page sees an item change before the sync does, and the launcher and the nav's counts lagged behind what the page had just shown.

- **After a watch's read, the rows on screen that name an item are compared with the mirror** (`knobas_app::sources::catch_up`). A row names its item by id (`TableRow::entity`); the shell derives none. An item the mirror lacks, or holds in another state than the row's state cell shows (the chip's word or the value it matched, in any case), is refreshed. An expired item is held, and compared as a live one, until its rows are deleted (#3138, [ADR-0068](0068-a-kind-may-declare-that-its-items-expire.md)): a row that still lists it then asks once, and the refresh writes nothing.
- **A reader's refresh in the background lane.** Under the try lock, as the reader's *Refresh*: a run holding the source's lock ends the catch-up with nothing read; it never waits and never makes a run stand aside. Only for a kind the adapter reads one item of; an item the mirror never held has no kind yet, and is asked for only when every kind the page draws from (else every kind the adapter declares) is.
- **Bounded, and no loop.** At most four items a read, one after another, top row first; a failed one ends the catch-up and is tried again at the next read. A refresh that did not bring the item in as its row shows it (gone, past its keep time, or a word the mirror does not use) is remembered with the row's state, in memory, and asked again only once the row shows another.

## Amended 2026-12-04: a refresh is handed the payload the mirror holds

#2778, from the Orchestra adapter (`BFoerschner/knobas-adapter-orchestra`, `docs/decisions.md`). An integration server removes an ended process by its own housekeeping, and the mirror is then the only place the process can still be read, so the mirror is to keep it and only the reader's keep time ([ADR-0068](0068-a-kind-may-declare-that-its-items-expire.md)) removes it. A refresh is handed the id alone and the source answers nothing for it, so an adapter could answer only *gone*, which tombstones the item. Expiry is the other half: there an item leaves the mirror while its source still has it; here it stays though its source no longer has it.

- **Where the mirror holds the item live, the refresh is handed its payload**, as the last sync or refresh wrote it, read inside the lock (`Source::refresh_with_payload`, `payload-refresh.refresh-with-payload` in `knobas:adapter@1.10.0`). For an id it holds no live item of, never held, tombstoned or expired, the refresh is asked as before, so a refresh cannot raise what the mirror let go.
- **The answer is unchanged.** An adapter whose source dropped the item answers it rebuilt from the payload, its state changed to one it declares, typically in the `muted` tone, and the engine writes it as any refreshed item. An item the source still has is answered as `refresh` answers it, and clause 13 holds both reads to the sync. A run is not handed the mirror's payloads, so a run that meets the dropped item hands it from what its cursor keeps, the cost the issue measured. A read through which a run asks for one item's payload is left until a run needs it. The default asks `refresh`, so every adapter that reads its items from the source alone is unchanged.
- **Rejected: a fourth answer, *gone, and kept*, naming the state the item takes.** knobas would then write into a payload the adapter handed over, at a state path, and every other field the adapter would change for a dropped item (a finished instant, a line of text) would need an answer of its own. Handed the payload, the adapter builds the item it would have built, and the answer stays the three it was.

## Amended 2026-12-07: a written item is followed until it rests

#2786, spec #2784. The read-back of 2026-11-25 followed only a run, so a write to an item of any other kind, such as an integration server's process recovered and walking its steps again, was read once and then waited for the source's next scheduled run.

- **The read-back follows any kind that declares the states its items rest in**, not only a kind whose frame is a run. The declaration is the one expiry already reads ([ADR-0068](0068-a-kind-may-declare-that-its-items-expire.md)). After a write's refresh, an item whose state is none of its kind's resting states is read again on the schedule above (every 2 s for 30 s, every 5 s up to 5 min, every 15 s after) until it rests, whether its page is shown or not.
- **Whether an item rests is decided by its state alone.** Expiry's own test also wants a finished instant; the follow does not use that test.
- **The ends and the cap stay.** It ends when the item rests or is gone, after 2 h, after 5 failed reads in a row, when the source is turned off or removed, or at the quit. A source follows at most 5 items at once, runs and other items together, and a newer follow still stops the oldest: after a bulk *Recover* of 50, the last five whose writes landed are followed, and the rest catch up through the watch while the page is shown and through the sync otherwise.
- **A run is followed as before.** The run rule is tried first, so a run kind that also declares resting states is followed once.

## Amended 2026-12-18: a run stands aside for a direct write too

#2908. The note of 2026-11-24 covered a queued write's read-back. A [direct write](../../CONTEXT.md#direct-write) (ADR-0056) also puts its item into the mirror under the source's lock before it answers, so *Saving…* lasted as long as the run in flight: a form's *Save*, whose item is read back, and a password write, whose answered entry is written as it came.

- **As for a queued write**: the write's item asks for the lock first, and once it waits, the run in its way is stopped. The runs that are never stopped are the ones listed on 2026-11-24, unchanged, and the direct write waits for those.
- **The row says a direct write went first and gives no number**, since a direct write has no queue row: `stood aside: a direct write's item went into the mirror first`. The queued write's sentence is as it was. Every row that begins `stood aside: ` counts as no failure.
- **The stopped run is started again** (Fable's ruling), in the background once the write's item is in the mirror or could not be written, as the run after a queued write is started. No run follows a direct write (ADR-0056), and the stopped run's row ends now, so without this the source's next run would be a whole interval away, and what a stopped run after a queued write was to bring in would wait as long. Whoever waits for the follow-up of a queued write waits for the run started again too. A direct write that stopped nothing is still followed by no run, and a source synced by hand gets none.
- **One write stops a run.** A second write that finds the run already stopped stops nothing, so the row speaks of the write that did, and one direct write starts it again. A run a person joins a moment before the stop is theirs and is not stopped.
- **The write looks for a run in its way for the whole of its 3 s** (#3075), queued or direct, counted from when its work began, so a run that starts after that and takes the lock first is stopped too. It is stopped only while it holds the source's lock and somebody waits for that lock. A run waiting behind a write that holds the lock goes on, as does one while only another source's lock is waited for.

## Amended 2026-12-20: an item a refresh brought in, until a run hands it

#3183. *Consequences* below says the next incremental run delivers a refreshed item again. That is false where the source's listing lags behind the item, as Confluence's search index does for a page just created: the run doesn't meet it, and no position names it. A whole walk in that time retired it, and one deleted before any run met it stayed.

- **The engine keeps it in mind** (`sync.item_brought_in`, migration `0125`) from the refresh that brought it into the mirror, new or back from a tombstone, until a run hands it. After a day one answer of the source is enough to forget it, and after a week the first read of it that fails. One no run has asked for is never forgotten by its age (#3208).
- **The sweep spares it for a day**, and for another if it left the mirror and a refresh brought it back.
- **Each run asks for it again** by its id, after the hold has judged the run: at most eight, those never asked for first, and none after the first read that fails. *Gone* tombstones it and counts as removed by that run. Any other answer writes nothing. So a refresh is now also asked inside a run, under the same lock.
- **An item that a removed source left counts as brought in too** (#3249), where the source added again under its id has not handed it and a refresh finds it there. The mirror held it live, but no position names it, and a whole walk over a lagging listing would take it the moment after the source confirmed it. After its day it is an ordinary item. A walk under a parent brings its own position, and a password's direct write notes nothing, as before.
- **Three runs ask for none**: a backfill, which removes nothing, and two that remove nothing that no accept covers ([ADR-0074](0074-an-adapter-says-when-it-cannot-go-on-from-its-position.md)): a walk from the top after a refused position (#3205), and the first run of a source added again over the items it left (#3232). Each forgets only the items it handed and leaves the rest, however old, to the next run.

## Rejected

- Keep the run after a write and fix the paths that skip it. A run of a whole Jira is not instant, and *Refresh* on a detail has no run-shaped answer. The run stays as the follow-up.
- A version guard on the item write. Jira's `/search` rounds `updated` to the second where `/issue/{key}` keeps milliseconds, so two reads of one issue cannot be ordered.
- A required read. It would refuse every external adapter whose API cannot read by id, and Kuma has only `/metrics`.
- Write the write's own payload into the mirror. The receipt carries an id and nothing else.

## Consequences

- ADR-0003 is unaffected: a refresh never sweeps and moves no watermark, so the next incremental run delivers the item again inside its overlap window. *Amended 2026-11-20 by [ADR-0047](0047-a-refresh-under-a-parent-walks-it-as-a-run-and-moves-its-position.md): a refresh under a parent (a Gitea repository, branch or commit) walks that parent as a run would and moves that parent's part of the position with its rows; still no sweep.*
- `sync.item` has a second writer beside `run_once`, under the same lock and item path: only the sync crate writes the mirror, under the source's lock.
- Hold detection compares mirror projections, so a refresh between two queued writes on one item can hold the second, as the post-write run already could.
