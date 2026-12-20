---
status: accepted
---

# An adapter says when it cannot go on from its position, and under a hold the run reads from the top

Beside [ADR-0028](0028-an-external-adapter-is-a-sandboxed-wasm-component-installed-from-a-release.md), for the [tombstone hold](../../CONTEXT.md#tombstone-hold) (#2702, #3137). Ruled by Fable on #3145, again on its review, and on #3205 (2026-12-20).

## Why

A held run keeps the source's position, so that the run the reader accepts finds the same removal again. While the hold stands nothing reads the source by itself, so the position can age. An adapter whose server no longer has it, or that is too far behind to catch up, then fails every run from it. The accept's run fails, the hold asks again, and a [backfill](../../CONTEXT.md#backfill), which is the way out of such a position, is refused while a hold stands. Removing the source and adding it again was all that was left. No built-in adapter gets there: each of them walks in full when it can't read its position.

## Decided

- **The adapter says it.** `Sink::position_refused(why)`, `sink.position-refused` from `knobas:adapter@1.22.0`: the position this sync was handed is one it can't go on from. It says so and then returns the error it returned before. The note counts only on a run that was handed a position and fails.
- **While a hold stands, the same run reads from the top.** What the refused walk wrote is rolled back. The engine asks `sync_anew` with the refused position, so the adapter can bring to rest what that position followed, and sweeps.
- **The walk from the top removes nothing without an accept that covers it.** It is held when it would tombstone one live item the reader has not accepted: any item with no accept, an item of a kind the accept does not name, or more of a kind than it names. The threshold of ten items and more than half of a kind is not applied to it. That threshold is for runs that go on from a position. The engine starts this walk itself, it sweeps every exhaustive kind, and it starts it only while it holds a removal back. It doesn't ask the source again for an item a refresh brought in either ([ADR-0031](0031-refresh-is-an-optional-read-of-one-item-serialized-behind-the-run.md), #3183). That question comes after the hold has judged a run, and what it removes was shown to nobody. It waits for the next run (#3205).
- **Every run that can settle a hold does this**, and not only the accept's. A reader who re-entered the credential and presses *Sync now* gets out too, with nothing removed.
- **Where that walk removes fewer of a kind than were held back, the source's row gives both numbers.** It names no items, because the hold keeps counts. Fewer go where a kind's tombstones come from comparing a listing with the position and `sync_anew` can't read it, where a kind is not `full_sync_exhaustive`, where the walk handed nothing of a kind, and where a refresh removed some in the meantime.
- **With no hold nothing changes.** The run fails with the adapter's error, and *Backfill* is open to the reader.
- **A refresh under a parent never reads from the top**, and no accept is for it.

An adapter built against 1.21.0 or earlier can't say it. Its run fails as before and the hold stays, until a release of it built against 1.22.0 is installed or the source is removed and added again.

## Rejected

- **A new case of the error.** `source-error` is a closed variant in the type of nearly every function, so a new case changes what an older component is linked against. A minor version only adds.
- **Guessing it from `protocol`.** A deadline, knobas' own rate limit and a changed answer all fail that way, and each would have had the source read whole.
- **A second button for the reader.** They accepted the removal. That the position is gone is nothing they can judge.
- **A backfill under a hold.** It sweeps nothing, and the position it stores is one the removal may never be found from again, which is why #3137 refuses it.
