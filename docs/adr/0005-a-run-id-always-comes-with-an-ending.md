---
status: accepted
---

# A run id always comes with an ending

`Scheduler::trigger` deduplicates: a source already running is not started again and the in-flight run's id comes back instead. That path discarded the caller's progress sink, so the first-run wizard, whose phase and item count come only from that channel, could wait on "started" for ever. Decided 2026-08-29 (Björn): **a run holds a set of sinks, and any caller that receives a run id receives an ending for it.** An id you cannot observe is not a useful id.

- A caller that attaches to a run that already finished gets a terminal message synthesised from the recorded outcome, failure phase and stored error text included.
- A sink whose listener has gone away is discarded silently and never fails the run. Webview liveness stays irrelevant to a sync, as `ProgressSink` requires.
- The first-run wizard triggers `FirstRun`, not `Manual`, so a first sync carries that spelling whoever starts it.
- "Mirrored N items" means the corpus, read from `SourceSummary.item_count`, never a run's `Upserted` delta. `CONTEXT.md` carries the distinction.

## Rejected

- Each caller reads the run's outcome itself when deduplicated. Hands the same race to every caller.
- One sink per run, last attach wins. Silently displaces whoever attached first.
- One sink per run, first attach wins. Refuses the wizard, which is the case that prompted this.
- A timeout in the wizard. Masks the regression; a long first sync and a hang look the same by wall-clock.
- Stop `add_source` waking the scheduler. Removes a deliberate behaviour: a new source would idle until its first tick.

## Consequences

- No frozen surface changes: `crates/knobas-sync/**` is not in §10.8's list and `item_count` already crosses IPC.
- The contract has its own test: a caller attaching to an already-finished run receives an ending. A later reader who sees only the happy path would simplify it away.

## Amendment (2026-11-22, ux31)

The first-run wizard is gone (`docs/decisions/2026-11-22-no-first-run-screen.md`), and with it `sync_now_with_progress`, the one command that triggered `FirstRun` with a channel. The contract stands: a source's page attaches to the run in flight with `watch_sync` and gets its ending whoever started it, and the wake after *Add a source* still logs the first sync as `first_run`. The engine's claim on a source's first sync (`Scheduler::trigger` with `FirstRun` and a sink) is kept and tested in `knobas-sync`, though no app command asks that way today. The "mirrored N items" sentence went with the wizard; a source's row and page read the corpus from `SourceSummary.item_count` as before.

## Amendment (2026-12-19, #3127, ruled by Fable)

**A run that has its verdict takes no press in.** Between the moment a run's row says "finished" and the moment its source is let go there are a few milliseconds (3 to 64 measured). A trigger that landed there was joined to a run that had read its source already: *Sync now* read nothing, *Accept removal* carried nothing out and *Backfill* read nothing again. Now such a trigger waits until the run is closed, on a sink of its own, and asks again. It is handed a run that began after it asked: one it starts, or the one another waiting press started. The wait is for local statements only, it has no timeout because the watchers always close, and the quit cuts it.

- The verdict is the first step of `Inner::end_run`, before anything a reader could take for "over" is written.
- The ticker does not wait. A source stays due until its row is closed, so a waiting ticker would sync it twice in a row and past a backoff.
- A caller that asks about the source's first sync, which nobody has claimed, is still given that run and its ending.
- A trigger that finds a run still reading is joined to it, as before.

Turned down: a second run beside the one being closed (two open rows, and the purge of a deleted source could be claimed by the wrong run); letting the source go before the row is written (a caller is told "over" while the record says "running"); and each caller asking again for itself, which this decision rejected the first time.
