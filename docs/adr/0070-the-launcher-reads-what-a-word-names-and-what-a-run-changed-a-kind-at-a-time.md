---
status: accepted
---

# The launcher reads what a word names, and what a run changed, a kind at a time

Spec #3047: Björn's Orchestra instances hold about 300,000 items, 41 % kept messages, 37 % processes and 22 % kept traces, and every process, message and trace title holds `trace_id: <uuid>`. On a synthetic mirror of that shape (2026-12-17) `trace` took 508 ms, the UUIDs' chunks put 9 M rows in the first-letter index, and the picker read every name again after each run that wrote, 250 to 470 ms about every 75 s. Decided by the implementer of #3049, #3052 and #3053 on Opus, inside the spec's rulings; the launcher's answers are the ones `docs/decisions/2026-11-16-a-word-many-rows-hold.md` and ADR-0045 decided.

- **A word that names more than 2,000 rows is walked kind by kind** (#3049, `knobas_search::sql::broad_sql`). Each kind's rows are read newest first off the empty start's index (`sync.item_initial`, migration `0095`), each tested for a name, as far as the kind's ten. A kind the walk ran out of rows in is asked of the names' index, as the text already was. Before, every name of the word was read for its kind and date: 300,490 rows for `trace`, to keep thirty.
- **A kind of no more than 2,000 rows is walked to its end**, for its names and its text, and never asked of the index. The index lists every row of the word, whatever its kind, so 600 channels the word is not in cost a read of 300,490 rows. Walking 2,000 rows costs what ranking 2,000 matches does, the line a query is ranked whole under.
- **The probe counts a query's names first.** Where the query leaves no word out, every row it names is a match, so names past the bound are matches past it and the matches are not counted. The word's places are read once, not twice.
- **A UUID is one value in the first-letter index** (#3052, migration `0113`). A token of 8-4-4-4-12 hex digits in a title or a key is written once, whole, lower case, where it was written as the first characters of each of the up to eight lexemes the parser cut it into. Pasting it finds its item off the words' index, as before. Typing its first characters no longer finds it by its name (Björn, 2026-12-17). The rows written before are rewritten behind the app, by `knobas_core::item_initial::fill`, while the table stays marked whole.
- **The picker reads again only what a run changed** (#3053, migration `0114`). This amends ADR-0045's first point, which read every name again after every run that wrote. Three triggers on `sync.item` note each item an insert, an update of its title, kind, source, date or body, or a delete changes, with its date before the change (`sync.name_change`). The run's stamp of `synced_at` notes nothing. Each read is made in one snapshot and keeps it. The next read takes the notes its snapshot sees and the kept one did not, so a run that commits during a read is taken by the next one, whatever order its notes were numbered in. The picker then merges those items into its names, in their newest-first place, and their words into its words, and deletes the notes it read. It reads every name again where that is cheaper or the only exact way: more than 20,000 changed items, the words newly whole, or a changed item not where it was held.

## Rejected

- **A kind's size stored**, to choose the walk or the index per kind: a migration and a write on every sync, for a choice a probe of the empty start's index at 2,000 rows makes in a fraction of a millisecond.
- **Dropping the UUID from the first-letter index altogether**: the spec says one value. A whole row is what an exact lookup of a pasted id would read.
- **Rewriting the first-letter rows in the migration**: tens of seconds before the window opens on 300,000 items. Unmarking the table instead would make the launcher rank every match until the rewrite ends, seconds for `trace`.
- **The ids a run wrote handed from the sync engine to the picker**: it misses a write that landed, a refresh, a cascade and a source removed. The triggers see every write.
- **A cursor of the last note's number**: a run that commits after a later-numbered one would be skipped for good. The snapshot is the cursor.
- **Notes deleted as they are read, in one statement**: two readers of one database would fail each other's snapshot. The app has one picker, and the notes are deleted after the read.

## Consequences

- `just search-perf` holds a 300k Orchestra case (`tests/orchestra_perf.rs`, `testing::seed_orchestra`), built in release because it times the picker: `trace`, two words, a typo and one to three letters under 100 ms, and the picker's reload after a run of 100 changed items under 10 ms.
- What still grows with the word: the probe's read of the names' index (about 20 ms for 300,000 places), and the index read for a kind of more than 2,000 rows the word is rare in.
- The first-letter index of that mirror holds about 4.6 M rows where it held 8.7 M. The first start after `0113` rewrites the rows of every item that holds a UUID behind the app: 86 s on 302,000 items, a batch of 150 at a time.
- A search waits for the picker's merge, a few milliseconds, where it never waited on a reload; one that holds the names while the merge runs costs the merge a copy of every name.
- One picker reads a database's changes. A second one, as in a test, takes the first one's notes away when it deletes those it read.
- The witnesses: `tests/it/long_words.rs` (the same answer at every walk budget), `tests/it/trace_id.rs` (a pasted id, a key, one row a UUID, the rewrite), `tests/it/picker_reload.rs` (a merged picker answers as a whole read, a run that changed nothing reads nothing), and the Orchestra case.
