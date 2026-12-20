---
status: accepted
---

# An item PostgreSQL can't take is left out with a word, and stops nothing else

Decided 2026-12-20 on #3231, ruled by Fable.

## Why

A run writes everything in one transaction. One item the database refused failed the run, and every later run met the same item, so the source stood still until somebody changed the item. PostgreSQL 18.6 was measured to refuse a text with 0.9 MB of different words, which makes more than the 1 MiB a search vector may have, a value of some kilobytes in a title, an author, a web address, an id or a declared path that an index covers, a NUL anywhere, and a date before 4713 BC.

## Decided

- **Two things are repaired before the write, because nothing a reader could see is lost.** A NUL is taken out of every text and out of the payload, keys included. A date of 4713 BC or before is read as no date.
- **Everything else is stored whole or not at all.** Each batch is written under a savepoint. Where the database answers `54000`, its code for a size limit, the batch is halved until the item stands alone. That item is left out and the rest is written.
- **Only that code is about the item.** A lock, a full disk, a lost connection, a cancelled statement and a mistake in a migration fail the run as before. So does a run of which more than 100 items can't be stored.
- **The copy the mirror holds stays** and is stamped as seen, so neither the sweep nor the [tombstone hold](../../CONTEXT.md#tombstone-hold) takes it for gone. An item handed as deleted needs nothing of what it holds: its copy is tombstoned.
- **A run says it, and a read outside a run fails.** The source's row gives the count and up to three ids, before the adapter's own line. A run that is held says nothing of them: it stored nothing at all, and the copies that stay are none of what it would remove. The next run that commits names them. The activity line keeps the count and up to 20. A refresh, a walk under a parent and a direct write have no row to say it on, so they fail and write nothing. Ids only, since a title may be one that stays in the mirror ([ADR-0056](0056-passwords-are-a-role-and-a-secret-never-rests.md)).
- **An id is never changed.** Without its NUL it would name another item.
- **The item is tried each time it is handed**: when it changes, on a walk from the top and on a refresh.

## What it costs

Measured on #3231 with 100,000 small items, so 200 batches, against the code before. The first sync took as long. A run that changed nothing took 4.1 s where it took 3.7 s. PostgreSQL shows other sessions 64 subtransactions of a transaction and no more, and a batch's savepoint is one once the batch has written. So from its 65th batch until it commits, a run of more than 32,000 items makes every reader look up the writer of each row the run touched. A count over all 100,000 items beside a run that rewrote them took 71 ms where it took 64 ms at the median, and the same at the 95th percentile. A read of 50 items by id took the same. Ruled acceptable.

## Still open

The row's line lasts until the next run that doesn't meet the item, and the position has moved past it by then. The item is still not stored, and only the activity line says so. Closing that needs a list of such items, and so a table (#3243).

Two more, read from the code and not measured. For a kind that leaves with its parent, the run stores the parent's id after the batches, under an index too. A parent key of some kilobytes there still fails every run. And an item is stored without its parent where the parent itself could not be stored, so nothing takes it along later unless the source hands it as gone or the parent again.

## Rejected

- **Guessing the sizes before the write.** They depend on the words' stems and on how the index compresses a value, so a guess would also leave out items the database takes.
- **Cutting a text to fit.** The mirror would hold something else than the source, and nobody could see it. PostgreSQL names the index and not the value, so the engine doesn't know what to cut either.
- **Writing item by item after a refusal.** It costs 500 attempts where halving costs about nine.
- **A savepoint only where a look at the lengths finds a long value.** The look would have to know every index, and where it is wrong the run fails as it did before.
- **A savepoint over several batches.** The items of all of them would wait in memory, and a refusal would undo batches whose counts have moved.
- **Larger batches.** They move the 32,000 and don't remove it.
- **Changing the indexes.** Some fifteen of them have the limit, and the next one would bring it back.
