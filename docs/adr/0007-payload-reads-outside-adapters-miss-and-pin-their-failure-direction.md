---
status: accepted
---

# A payload read outside an adapter misses, sits in one named statement, and pins its failure direction

Contract §4.1 normalises four fields, `title`, `body_text`, `author` and `updated_at`, plus the verbatim `payload`; everything else a source knows lives only in the payload, in that source's shape. Four features answered "may code outside an adapter read those shapes?" differently in one day. Decided 2026-08-29 (Björn): **there are two rules, not one contradiction, and both are ratified as they landed.**

**The write direction: refused.** `write_queue::project` never reads payload shapes, because it feeds hold and overwrite decisions. A read that misses there is a missed hold, silently moving a ticket somebody else moved. An adapter-independent alternative (the whole verbatim record) exists and is used.

**The read direction: permitted under three requirements.** Outside an adapter, a structural JSON-path read into an item's `payload`, or into any knobas-owned serde shape addressed from SQL, is allowed only when all three hold:

1. **It misses, never guesses.** An absent or unrecognised shape contributes nothing. A source shaped differently produces no derived item rather than a wrong one. This confines such reads to derivations whose tolerable failure is an absent result, never to a decision where a miss becomes a wrong action.
2. **It is confined to one named statement**, so a second source's spelling is one more `coalesce` or `or` in one place.
3. **Its failure direction is stated and pinned by a test.** Which way a read fails is a per-read fact. `start_work::merge`'s `not exists` over `WriteOp`'s serde shape fails open and is held safe only by its pin. A read of a knobas-owned shape is bound by 2 and 3 too.

The destination is descriptor-declared paths: the adapter tells knobas where its status or merged flag lives, as a §10.8-ratified growth of the frozen descriptor by ADR-0006's mechanism. Each read this ADR governs expires into the declared field as it arrives; the three requirements are the interim discipline.

## Rejected

- One contextual rule spanning both directions ("core may read payload shapes only where absence is the failure mode"). Silent about reads of knobas-owned shapes, whose worst instance fails toward action.
- Bind `knobas-core` only. `knobas-app`'s start-work holds the riskiest read of the set.
- Ban payload reads outside adapters entirely. §4.1 normalises only four fields, so the inbox and suggestions would have nothing to read until the descriptor work landed.
- Design the descriptor field now. Binds later design today for no landed read that was blocked on it.

## Consequences

- A new read arrives with all three requirements or it does not land. "Which way does this fail" is a review question with a required answer.
- The sites this governs reference this ADR; `write_queue::project`'s comment states the write-direction rule.
- `CONTEXT.md` carries the vocabulary: payload, payload read, miss.

## Amended 2026-11-29: the thread and the parent's key are declared paths

Two reads this ADR governed expired into declared fields (spec #2638, milestone 4). The job's conversation read a ticket's comments at Jira's `fields.comment.comments` and the mock adapter's `comments`, each entry's author, time and text at keys of their own (#2682). Context membership and the reach walk read a ticket's parent key at Jira's `fields.parent.key` and `epic.key` (#2684). Each kind now declares both: `KindPaths::comments` with its entries' author, name, time, text and mentioned accounts, and `ParentPath::key` inside the parent it already declares. The built-in adapters declare theirs, the fixed reads are gone, and an external ticket system gets a conversation and epic contexts in its own shape. Both reads still miss rather than guess, and the first sync's data check and battery clause 6 hold the new paths, so a renamed key fails a check instead of switching a feature off.

## Amended 2026-11-29: recorded links and three smaller reads are declared paths

Four more reads expired into declared fields (spec #2638, milestone 4). The link proposals read the links Jira records at `fields.issuelinks` (#2685); the asset proposals and the Monitors roster read what a monitor watches at Uptime Kuma's `url`, `hostname` and `port`; the Inbox read a failed build's status text at TeamCity's `statusText`; and a saved view's warning read the projects a source syncs at Jira's config key `projects` (#2686). Each kind now declares them: `KindPaths::links` with each entry's other end, relation and label, `address`, `status_text`, and `config_projects`, the name of the config key. Kuma writes the address into its payload as one string, which is its own choice of URL over hostname. The built-in adapters declare theirs, the fixed reads are gone, and each read still misses rather than guesses.

## Amended 2026-11-29: a mention is what the adapter declares

The Inbox's *mentioned* rule read no payload: it searched `body_text` for a reader's name after `@` or `[~`, Gitea's and Jira's spellings, through migration `0079`'s stored tokens. A source that writes a mention another way never reached the Inbox (#2683). Each comment entry now declares the accounts it mentions (`CommentPath::mentions`), and the record those it mentions outside its thread (`KindPaths::mentions`: a title, a description, a page's body). Jira, Gitea, Confluence and the mock fill them from their own spellings, migration `0109` stores them with their dates in place of `0079`'s tokens, and no name is read out of a text outside an adapter. The direction of a miss is this ADR's: a kind that declares no mention produces no mention, and a mention is dated by the newest dated entry naming the reader, else the record's `created`, else the item's own date.

## Amended 2026-11-30: a saved view's own shape is declared paths

The saved-view projection still read five values at Jira's payload keys after #2050 moved the query, board type, sub-query and sprint: a view's `kind`, `id`, `query`, `columns` and `keys` (#2709). An external ticket system had saved views only by copying Jira's shape. Each saved-view kind now declares them: `KindPaths::view_kind`, `view_id` (a string or a number, so Jira's numeric board id reads as it is and Jira's cursor does not move), `view_query`, `view_columns` and `view_keys`, a list path whose first candidate leading to an array gives the keys in the source's order. Jira declares its keys, the fixed reads are gone, and each read still misses rather than guesses: a view that declares no kind is a board, and one that declares no keys holds no tickets, which is what a component built before 1.8.0 now gets, since it could not have declared them.
