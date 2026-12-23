# Syncing

`sync` is most of an adapter. It reads the source and hands items to the sink; knobas writes them into the mirror, indexes them and draws them. This page is the set of rules a sync is held to, each with the check that holds it. The function shapes are in [reference/interface.md](reference/interface.md#interface-source-exported-required).

## One call, one run

knobas calls `sync(cursor)` on the source's schedule, never below the descriptor's `min_sync_interval_secs` (default 60). Each call is one run under the manifest's deadline, ten minutes of the component's own running time by default; its waits on requests and on the sink do not count ([http.md](http.md#pacing-and-time)). The host makes a fresh component for the call, so the cursor you return is the only thing the next run knows.

```rust
fn sync(&self, cursor: Option<Cursor>, sink: &mut Sink) -> Result<Cursor, SourceError>
```

`None` is a **full sync**: read the source from the top. knobas asks for one on a source's first run and on a **backfill**, which a reader starts by hand from the source's page to re-fetch unchanged items after a release widens what a payload holds. A backfill of a source with a stored cursor asks `sync_anew` instead, handed that cursor, which is `sync(None)` unless you implement it ([below](#a-backfill-and-the-cursor-it-discards)). So does a run whose cursor you refused while a removal is held back ([below](#a-cursor-you-cannot-go-on-from)). It runs no periodic full sync. Every other run is incremental, from the cursor your previous run returned.

## The rules

Each rule is held by the contract battery (`knobas_source::contract::battery`), by clause number, or by the engine at run time.

1. **A full sync hands over at least one item**, every id parses as `<source id>:<key>` with the source's own id, and every kind is one the descriptor declares. Clause 1.
2. **An idle run hands nothing and returns the cursor it was given, byte for byte.** The engine compares the two to decide whether anything happened. A cursor stamped with the time of the call turns every five-minute poll into an activity line. Clause 2, and the battery checks it by running an incremental sync right after a full one.
3. **The sink's error is yours to return, never to swallow.** `sink.item(item)?`. A sink fails when the mirror cannot write; a run that carries on and returns a fresh cursor would skip what the sink dropped. Clause 7 hands you a sink that fails on the first item.
4. **Faults are classified the same way in `test_connection` and in `sync`.** A credential that worked when the source was added fails mid-sync months later, and the reader sees the class: `Unauthorized` puts *Re-enter* on screen. Clauses 3 and 4.
5. **Every declared path lands on your own records or reads as nothing.** Clause 6, and the role data check on the source's first sync. [Declared paths](#declared-paths-and-the-trap-of-a-string).
6. **A refresh answers what a sync would hand over for that id.** Clause 13. [Refresh](#refresh).
7. **A backfill walks from the top, whatever cursor it is handed.** Clause 40. [A backfill and the cursor it discards](#a-backfill-and-the-cursor-it-discards).

## Items

```rust
SyncItem {
    entity: EntityRef::new(&self.id, key),   // the source id, your stable key
    kind: "page".into(),                     // a kind the descriptor declares
    title,                                   // what lists and the launcher show
    body_text,                               // what full-text search indexes
    author: Some(account),                   // the account name, as `username` spells it
    updated_at,                              // the source's own change time
    payload: raw_record,                     // the source's record, for declared paths
    web_url: Some(url),                      // where a person reads it in the source
    deleted: false,
}
```

- **The key** is yours and must not move: an item whose key changes is a new item, and the old one lingers until something tombstones it. Prefer the source's immutable id where it has one. The XWiki adapter uses the page's full name, which XWiki keeps for a page's life; a rename there is a move, and the sync hands the old name over as deleted.
- **The payload** is the source's record in its own shape. Keep what your projection, view and declared paths read, and drop the bulk you never read (hypermedia links, translations). Facts the record lacks but a reader needs (a page's parent chain, display names) go in an object of your own beside the record. The XWiki adapter keeps them under `knobas`.
- **Business keys in the title.** Write an item's business keys last in its title, after ` · `, as `name: value` pairs separated by `, `: `itokeb frame · trace_id: 4eb1a580-253e-5727-8b6a-c890815b70e6, extOrderId: ORD-2024-0001`. The launcher reads each value as one word, whatever its shape: it finds the item by the value pasted, typed whole or by any start, and a piece inside it (`253e` or `c890` in the trace id above) finds nothing, in the launcher's names, its words and its picker (#3052, #3063). A value may hold spaces, may hold a comma and may be empty: a comma ends a value only where what follows it starts a pair, a name and a colon and then a space or the end (`customer: Smith, John, ref: K-1`). A title whose part after its last ` · ` does not start with such a pair holds no keys, and its words are words.
- **`author`** is compared with the source's `username` config for "my items", so spell it the way a person types their login.
- **`body_text`** is what search reads. For a `page` of a docs source knobas ignores it and builds the text from your projection ([docs-sources.md](docs-sources.md)).

## Cursors

The cursor is an opaque string. Make it a small JSON object with a version, so a later release can tell its own cursors from yours:

```json
{"v":2,"since":1794482667000,"pages":["Tidewater.WebHome", "..."]}
```

Read a cursor your adapter cannot parse, or one of an older version, as `None` and walk the source from the top. That is how an upgrade that changes the cursor's shape starts over. The engine still sees a run handed a position, so that walk sweeps nothing unless you say you walked a kind whole ([Deletions](#deletions)).

Take the position from **the same clock** the next incremental read filters on. XWiki stamps a page's version in its history up to a second later than the page record's own `modified`. The XWiki adapter's first release took its position from the records and its incremental read from the history, so a page edited at the boundary came back on the next idle run, and clause 2 failed. It now reads the history's newest instant before the walk.

**Never take a position from a record dated after the source's present** (#3227). An import, or a server whose clock was wrong, can date a record in 2099. Taken as the position, every later run asks for what is newer than that, finds nothing and ends fine, and correcting the record doesn't help. So read the source's own clock once at the start of a run: a field of its status call, or the `Date` header of an answer, and your own clock only where it says neither. Hand the record like any other. Take the position from the newest record at or before that present, and the present itself only where there is none, since no record witnesses a clock. Remember the records dated ahead apart from the others, or the newest-first cap on what you recognise drops the real ones. If a stored position is past the present already, walk the source whole: what changed since it jumped is unread. Keep that position until a walk has read a record, since it is what says the walk is owed. After one that did, make no other for this for a day. A run that finds the position ahead within that day resumes from it and records in its cursor that a walk is owed, also when it hands nothing, and the first run after the day makes it. The clock may pass the position before the day is over, and then nothing else tells that changes went unread.

`knobas_adapter_sdk::spi::watermark` does this arithmetic for a minute-resolution query. Since #3227 `advanced` takes the source's present as its second argument, so a call written before doesn't compile against the new SDK. A component already built keeps working.

```rust
use knobas_adapter_sdk::spi::watermark::{self, Bounds, Jql};

// Once, at the start of the run. `stored` and `stored_offset` are the cursor's,
// `offset_secs` is the server's UTC offset now.
let present = server_time.unwrap_or(machine_now);
let since = watermark::since(stored, stored_offset, offset_secs);
let resumes = !watermark::starts_past::<Jql>(since, offset_secs, present);
// `None` walks the source from the top.
let since = since.filter(|_| resumes);

// After the walk. `ceiling` is the newest stamp at or before `present`, probed
// before the walk; `newest` is the newest the walk handed.
let bounds = Bounds { previous: stored.filter(|_| resumes), ceiling };
let next = watermark::advanced::<Jql, _>(bounds, present, newest, offset_secs, &seen_in_window);
```

Where the source's query is bounded to the second and has no overlap, as the built-in Gitea adapter's is, keep the records dated ahead in a set of their own beside the ones on the watermark's second. And where a budget stops a walk, reading the source again means reading on over as many runs as it takes: leave a position without a lower end, and take the newest believable date only once the walk got there. Where a walk cut earlier is still to be continued, finish that first, because it knows exactly what is unread. And judge no kind of record that this run does not read: dropped meanwhile, its position would be gone when the kind is switched on again. Record the read as owed wherever a run leaves such a position, whatever kept it from reading the source again, and also where the read found no believable date. Don't drop a position for that where the next run could not do without one. And store that the read was made, though it handed nothing, or every run makes it. The same goes for a date your cursor keeps for a walk it has to continue: where that is past the source's present, put it back to one you can vouch for and store that at once, also in a run that does not read the kind (#3239).

Move the position only for changes in scope. A sync of two spaces that advanced its cursor for an edit in a third would hand nothing and return a new cursor: an idle run that looks busy.

### A backfill and the cursor it discards

A backfill walks the source from the top and does not resume from the stored cursor. It sweeps nothing (`knobas_sync::run_backfill`), and the cursor it returns is stored, so the next run is incremental again, unless a walk from the top was still owed (below). When a cursor is stored, knobas hands it to you all the same, through `Adapter::sync_anew(discarded, sink)` (1.12.0, #2821):

```rust
fn sync_anew(&self, discarded: Cursor, sink: &mut Sink) -> Result<Cursor, SourceError>
```

The default is `sync(None, sink)`, which is right for a cursor that is a position in time or in a list and records neither its scope nor the items it holds, over a walk from the top that reads everything. Implement it when your cursor **follows items**, as an integration server's holds every process that has not ended, with what a run needs to hand each one again. The walk from the top lists only what the source lists now. A process that ended and dropped out of the listing, or that the server's housekeeping let go, is in no walk, and since a backfill sweeps nothing, the mirror would keep it `running` for good. Hand what the walk lists, then each item `discarded` followed that the walk did not list, as it stands now, rebuilt from what the cursor keeps where the source dropped it (the state your `refresh_with_payload` answers for it, [Refresh](#refresh)). Then return a new cursor, as a full sync does.

Implement it too when your cursor **records its scope**, so that a run under another one walks a kind whole ([below](#saying-you-walked-a-kind-whole)). A reader can take a space out and press *Backfill* before the next sync. The backfill sweeps nothing. If its cursor names the new scope, the next run has nothing left to compare, and the removed space's pages stay in the mirror. So where a run from `discarded` would have walked a kind whole, return a cursor a run would walk it whole from, for example one that records no scope. The next sync then sweeps what left. Where `discarded` was taken under today's scope, record the scope as usual, or every backfill costs a second whole walk (#3142).

Implement it as well when your cursor **remembers what the source holds**, so that a run finds a record gone by comparing the two. A walk from the top returns a cursor that no longer names a record deleted just before it, and nothing would ever remove that record from the mirror (#3144). Two shapes do:

- **The cursor lists the records**, as a list of pages or a repository's branches does. Keep each entry of `discarded` that your walk did not list in the cursor you return, as it stood. The next run finds it missing and hands it gone.
- **The cursor is one digest of everything**, and any other digest makes your run walk whole. Where the walk found what `discarded` names, return the walk's cursor. Otherwise return one that matches nothing, and the next run walks whole and is swept after. Don't return `discarded` itself: the source may go back to that state, and the mirror then holds what the backfill wrote in between.

Implement it, last, when your walk from the top **has a budget**, as one that reads the newest 200 pull requests of a repository does. What changed between `discarded` and the oldest record the walk read was read by nobody, and an item the mirror holds there keeps its old state: a merged pull request stays open (#3153). The built-in adapters do one of two things. Gitea's returns the old watermark with a note of where its walk stopped, and the next runs read the rest. TeamCity's cursor names the builds that were running, and its `sync_anew` reads those by id. Don't carry the old watermark where a backfill is how a reader gets past one too far behind.

From `sync_anew`, hand an item gone only where a run from `discarded` would do so at once. A backfill that hands most of a kind gone is held like any run. The reader's accept then starts an ordinary run from the old cursor, and if that run doesn't find the items gone too, it ends the hold and removes nothing. Keep the rest in the cursor you return, so that the next run finds it.

Where your walk met nothing at all, return `discarded` as it was handed to you. The walk read nothing, and a cursor without its position would have the next sync walk whole, and be swept after, sooner than it should (#3227).

A `discarded` you cannot read is no reason to fail. A backfill is also how a reader gets past a cursor your `sync` refuses, so walk without it. Clause 40 hands it the cursor of the full sync it just ran and holds that the walk hands every item that sync handed, none tombstoned, and that a run from the cursor it returns hands nothing. The fixture's yard is a worked example (`lanes::anew` in `crates/knobas-wasm-fixture`). [The reference](reference/interface.md#interface-backfill-exported-optional-since-1120) has the rest.

## Deletions

There are two ways a deleted record leaves the mirror.

- **The sweep.** After a run the engine started without a cursor, knobas tombstones every item of each kind declared `full_sync_exhaustive` that the run did not touch. Declare a kind exhaustive only when a full sync really hands over all of it. One handed item is enough for that sweep, so on a run without a cursor hand nothing of a kind from a side walk (the pages new comments lead to, say) when its main walk met none (#3182). A kind your full sync budgets (the newest 100 builds) is not exhaustive, or every run would tombstone the rest.
- **A tombstone you hand over.** An item with `deleted: true`, its entity set, the kind you handed it live under, and anything for the rest. knobas tombstones it.

The engine starts a run without a cursor for a source's first run, when there is usually nothing to sweep, for a backfill, which deliberately sweeps nothing (`knobas_sync::run_backfill`; it is handed the cursor it discards, [above](#a-backfill-and-the-cursor-it-discards)), and for the first run after a backup is restored, which clears every source's cursor. Otherwise the sweep runs for an established source in two cases: the adapter says it walked a kind whole, or it refused its cursor while a removal was held back, and the run then read the source from the top ([below](#a-cursor-you-cannot-go-on-from)).

A first run can meet live items. The reader removed the source with its items kept and then added it again under the same id. You are handed no cursor, so you can't check what your listing left out. knobas holds that run back if it would remove a single item, until the reader accepts the removal or a later sync finds the items (#3232). Hand what you find, as in any first sync. A later run is held the same way for an item you have not handed since the source was added, if its sweep would take it (#3249). You need do nothing for it. Where a run is held, the line you said with `sink.left_out` is shown with the hold, since some of what it would remove may be in the part you did not read.

**An item a refresh brought in is spared for a day** (#3183). After a write lands, knobas reads the new item by its id, and your next run may not meet it yet if your listing lags. Your cursor can't name it either, since a refresh moves no cursor. The same holds for an item that a removed source left, once a refresh finds it there (#3249). So knobas keeps it in mind until a run hands it, or until it is a day old and you have answered for it, or a read of it fails once it is a week old. For a day the sweep leaves it alone. Until it is forgotten, a run asks for such items again, at most eight of them. A backfill asks for none, and neither does the read from the top that follows a position you refused, nor a first run over items a removed source left ([Refresh](#refresh)).

### Saying you walked a kind whole

A run handed a cursor sometimes walks a kind from the top anyway: the reader changed the scope (a space added or taken out), so the old position no longer applies, or the cursor was one your adapter cannot read. Once that walk has ended, say so for each kind it walked whole:

```rust
for page in self.walk_every_page()? {
    sink.item(page)?;
}
sink.walked_whole("page");
```

The engine then sweeps that kind as after a run without a cursor: the pages of a space taken out of the scope, and every page deleted since, are tombstoned. The sweep's other conditions still hold: the kind is declared `full_sync_exhaustive`, the run handed at least one item of it, the run is no backfill, and `sync` returns `Ok`. A failed run sweeps nothing. And a run that would retire at least ten of a kind's live items and more than half of them, counting the sweep and your own `deleted: true` items alike, is rolled back and held until the reader accepts it once in Settings (*Accept removal*); a refresh under a parent is held the same way. If that walk read a search index, first check what it did not meet: read each record your old cursor names and the walk lacks by its id, and hand the ones still there and in scope, or the sweep takes live records the index had not caught up with. If the source refuses one of those reads, don't say the walk was whole. The built-in Confluence adapter does this (#3171). Where the reader asked for nothing and your adapter starts the walk itself, as for a position past the source's present, and the old cursor names no record to compare it with, don't say it whole. Store the names the walk met, and make another a day later that is compared with them (#3227). If you can tell that a record is still there but can't build its item, as the built-in Jira adapter can't, don't say it either, and make the walk again later (#3186). Put an end to that: an index may never list some record, so after a day Jira's walk is swept whatever it misses. That day counts from the walk under the present scope, so a changed scope starts it anew (#3221). Bound those reads as well: a renamed project or a narrower filter can leave thousands of records unmet. Over 500 Jira's run reads none and leaves it to the walk a day later (#3206). And a record your cursor names that is out of the scope may be in it under a new name: a reader who renames a project at the source often changes the scope to match (#3211). Where the read of one record is the last word on it, as the built-in Confluence adapter's is, no walk needs to be swept unread: it asks for 500 a day and drops the names of the ones it found gone, so that the next walk asks for others. Their rows are still there, so its cursor also records that a walk is owed for them. It says the walk was whole once none is left (#3224). Say it only of a walk that ended: said of a walk that stopped early, at a budget or a page cap, it tombstones what the walk never reached. It is a declaration, not a read: the sink answers nothing, so an adapter cannot ask what the mirror holds. Since 1.8.0 (`sink.walked-whole`); a component built on 1.7.0 or earlier cannot say it.

### Deletions on an incremental run

An incremental run that walks only what changed cannot say it walked anything whole. So **an incremental sync must find deletions itself**, or the mirror keeps deleted records for ever. Three ways, best first:

1. The source reports them: a change feed with delete events, a trash or audit list. Hand each over as deleted.
2. The cursor remembers what the source holds, and each run lists ids and tombstones the missing ones. The XWiki adapter keeps every page's full name in its cursor, about 60 bytes a page, and lists the synced spaces on every run. The built-in Gitea adapter keeps each repository's name with its branches. Where the listing lacks one, it reads that repository by name and hands it gone on a 404 only, since a listing paged by number can miss a row that is still there (#3152). The built-in Confluence adapter keeps every page's id. Its listing is the search index, which lags and is rebuilt, so it reads each missing page by id before it calls one gone (#3152). Do the same wherever your listing comes from an index.
3. The cursor carries a digest per record, and each run reads everything and hands over only what changed. The [quickstart](quickstart.md)'s memo board does this.

**Before you diff a listing for deletions, check it was served as the configured login.** A server that answers a dead credential as the guest, with `200`, lists only what the guest may see, and a diff against that tombstones the rest. Find what names the user on each listing answer (a response header, a field of the body) and compare it with the configured login on every answer, not once per call; an answer served as anyone else fails the run as `Unauthorized` before you hand anything. The XWiki adapter's v0.2.1 holds every listing to its `XWiki-User` header after v0.2.0, served as the guest, tombstoned all 17 pages of the test wiki. A kept who-am-I is no substitute ([memory.md](memory.md)).

**knobas holds back a run that would tombstone most of a kind.** Before a run with ten tombstones or more commits, the engine counts per kind what it would retire: the sweep's rows and the live items you hand as deleted alike, each for the kind knobas holds it in. When that is at least ten items and more than half of the kind's live items, the run is rolled back: nothing is tombstoned, the cursor does not move, and the source's row in Settings says how many of which kind the run would have removed and asks the reader to check the credential or accept the removal once. It covers a guest answer your own check missed, but it is the last line, not your check: a guest that sees half the wiki still retires the other half one run at a time. A first sync into an empty mirror and an empty kind have nothing to retire and are never held.

## A cursor you cannot go on from

Your server may no longer have what the cursor names: a journal it rotated, a sequence it reset, changes it keeps for 30 days. If you can walk without it, do that, as the built-in adapters do: walk from the top, and say `walked_whole` for each kind you read whole. If you can't, or won't without the reader's word, say so and fail:

```rust
let Some(changes) = self.changes_since(&cursor)? else {
    let why = "the server no longer has the changes since this source's last sync";
    sink.position_refused(why);
    return Err(SourceError::protocol(why));
};
```

The run fails with your error, and the reader's way on is *Backfill*, which asks `sync_anew`.

While knobas holds a removal back, *Backfill* is refused, because it sweeps nothing and could lose the removal. The note is what gets the reader out. knobas drops what your walk handed and asks `sync_anew` in the same run, and sweeps. That walk removes nothing the reader has not accepted: with no accept, or with one item more or another kind going than they were shown, it is held again and shows its own numbers. Your `refresh` isn't asked after this walk for an item a refresh brought in ([Refresh](#refresh)). The next run asks. Where fewer go than they accepted, the source's row gives both numbers. So hand from `sync_anew` what you still can of the cursor it is given.

This walk is swept, and a backfill's is not. A record that your listing missed and that you only kept in the cursor you return is safe in a backfill. Here, if its kind is `full_sync_exhaustive`, the sweep takes it: the reader is asked to accept its removal, and it is retired if they do. Where your listing lags behind the source, as a search index does, read each missing record by its id before you leave it out.

Say it only for the cursor. A server that doesn't answer, or an answer you can't use, is a failure like any other, and under a hold the note would have the source read whole for it. Clause 60 hands your `sync` a cursor you didn't write and asks that it succeeds or says this first.

Since 1.22.0 (`sink.position-refused`, #3145). A component built on 1.21.0 or earlier can't say it: *Accept removal* runs from the stored cursor, fails with your error, and the hold stays. Its reader can install a release of your adapter built on 1.22.0 and press *Accept removal* or *Sync now* again, or remove the source and add it anew.

## What the source left out

A source sometimes refuses part of what a run reads while the rest answers: an optional API the licence does not cover, a listing the account may not open. The run still succeeds. Say what it left out, in one line, and the source's row in Settings shows it beside the last sync:

```rust
match self.read_boards() {
    Ok(boards) => hand_over(sink, boards)?,
    Err(SourceError::Unauthorized { status: Some(403) }) => {
        sink.left_out("boards unavailable: the licence does not cover them (403)");
    }
    Err(error) => return Err(error),
}
```

- Use it for a refusal that is not about the credential. A credential the source refused is still `SourceError::Unauthorized`, and fails the run.
- Say each thing left out at most once. The engine keeps the last line a run said, so say the one that matters most last.
- A run that says nothing clears the line a previous run left, and a run that fails leaves it as it was. So a source that starts serving the part again loses the line on its next good run.
- The host takes any spelling of the source's secret out of the line before it is stored.

Since 1.8.0 (`sink.left-out`); a component built on 1.7.0 or earlier shows no line.

### An item knobas can't store

PostgreSQL can't index every item. About 0.9 MB of different words in a text is too much for the search index. So is a value of some kilobytes in the title, the author, the web address, the id, or a declared path such as a status, an assignee, a project, a reviewer or a mention. knobas doesn't store such an item, nor one whose id holds a NUL. It keeps the copy it had and goes on with the run (#3231). Once a run commits, the source's row names the item, before your own line and whatever version you are built on. knobas tries it again when you hand it again. If your source allows such texts, as a page with a log pasted into it, hand the part worth searching as `body_text`.

More than 100 items that can't be stored fail the run. A refresh or a write that brings even one fails.

Two things are repaired, and the item is stored: a NUL is taken out of the texts and the payload, and a date of 4713 BC or before is read as none.

## Progress

`sink.walked(done, of, unit)` drives the progress bar: before each unit of your outer walk and once after the last, `unit` a plural noun printed as is (`"pages"`). It returns nothing and cannot fail. A run that hands nothing still reports `0 of 0`.

## Several requests at once

A built-in Gitea or TeamCity adapter sends several requests at once inside a sync. Do the same with the SDK client's `send_all`: it hands every request to the host before it waits on any, and answers each one in the order given.

```rust
let client = Client::new(&self.base_url);
let [comments, tags, history] = client
    .send_all([
        client.get(&format!("/pages/{key}/comments")),
        client.get(&format!("/pages/{key}/tags")),
        client.get(&format!("/pages/{key}/history")),
    ])
    .try_into()
    .expect("three requests, three answers");
let comments: Vec<Comment> = comments?.json()?;
let tags: Vec<Tag> = tags?.json()?;
```

One request's failure is its own: the others' answers are kept, so a page whose tags 404 still gets its comments. The host drives the set together under the same rules as a built-in's requests: the source's rate (each request still waits on the instance's quota), and in a sync at most eight to the instance in flight at once, or two while a person reads that server and for five seconds after, so a person's first read finds at most eight of the sync's on the server, and, once those are answered, the reads after it at most two. One more waits for a place. A request to another declared host is not paced. The time a request waits does not count against the call's deadline ([http.md](http.md#pacing-and-time)).

Send a set where the requests do not depend on each other: the records of one listing page, the parts of one record. A request whose URL comes from another's answer waits for it.

## Errors

The SDK's client returns these for you ([http.md](http.md#the-sdks-client)); an adapter that reads a status itself returns the same.

| The failure | Return |
|---|---|
| 401 or 403, or no credential to send | `SourceError::Unauthorized { status }` |
| No answer: refused, DNS, TLS, a timeout on a read | `SourceError::Unreachable(detail)` |
| An answer you cannot use: another status, a body that does not decode, a base URL that is no instance of your product | `SourceError::Protocol { status, message }` |
| The sink refused an item | the sink's own error, unchanged |

`message` is what the reader sees on the source's health line. Say what to do: the XWiki adapter answers a 404 from the REST root with *"… does not answer as XWiki's REST API: the base URL is the XWiki web app, usually ending in /xwiki"*.

Check what an unauthenticated request really gets. XWiki serves a request whose basic auth failed as the guest, with `200`, wherever guests may read. A wrong password would have synced what a guest sees, so the XWiki adapter asks whom XWiki served the request as (the `XWiki-User` response header) in `test_connection`, `sync`, `write` and `refresh`, and since v0.2.1 on every listing's answer, and answers `Unauthorized` when it is not the configured user. A check at the start of a call is not enough when the login is kept between calls: the kept name outlives a password changed in the product.

## Declared paths, and the trap of a string

A declared path is a list of object keys from the payload root. `at(payload, path)` walks it and stops at the first missing key, `null` or non-object; anything short of the end is a miss. Clause 6 then tells "the source has no value here" from "the adapter named a key its records do not have" by one test: did the walk stop at an object without the next key?

So a path that runs into a **string** reads as the source saying nothing, on every record, and no check fails. The XWiki adapter's first descriptor declared the project at `["space", "key"]` while its pages kept XWiki's own `space`, a string, at the root: every page had no project, and the static checks and the data check passed. Only the labels path, which ran into an object, tripped clause 6. Write a unit test that resolves every declared path on a payload your sync builds; the XWiki adapter's is `the_declared_paths_land_on_a_page_payload` in `adapter/src/descriptor.rs`.

## Refresh

After a write lands, knobas reads the item back so the mirror shows the change before the next run. An adapter that can read one item by id:

1. declares `Capability::Refresh`, and `refreshes: true` on each kind it reads;
2. implements `Adapter::refresh(entity)`, answering `RefreshAnswer::Item` (exactly what `sync` would hand over for that id: same kind, title and payload), `Gone` (the source no longer has it), or `NotOffered` (not this kind).

**`refresh` is also asked after a run.** Where a refresh brought an item into the mirror and no run has handed it yet, knobas asks for it again once your `sync` has returned (#3183). Not after a backfill, not after the `sync_anew` of [a cursor you cannot go on from](#a-cursor-you-cannot-go-on-from), and not after a first run over items a removed source left (#3232). The next run asks then. It asks up to eight times, one after another and under the run's lock, so answer quickly, and it stops at the first read that fails. `Gone` retires the item. Any other answer, and a failed read, change nothing. Answer `Gone` for an item your configured scope no longer covers too, since `sync` would not hand it: such an item is otherwise kept when the reader narrows the scope.

A failed read is an error with `sync`'s classification, never `Gone`. Clause 13 refreshes every item the full sync handed over and compares, so build both through one function. The XWiki adapter's `Run::item` is called by both; it is also why a refresh lists the synced spaces first, since a page's payload names the titles of the pages it links to.

**A source that drops what the mirror keeps.** An integration server's housekeeping removes an ended process after some hours, and from then the mirror is the only place it can still be read. `Gone` would take it out of every view. Implement `Adapter::refresh_with_payload(entity, payload)` too (1.10.0, #2778): knobas asks it in place of `refresh` for an item it holds live, handing `payload`, what your last sync or refresh handed over for it. For an item the source no longer has, answer `RefreshAnswer::Item` rebuilt from `payload`, title, body text and web address as your sync builds them, its state changed to one you declare for it, in the `muted` tone; for one it still has, answer as `refresh` does. Give that state a keep time if the kind expires: the reader's keep time is then what removes the item. A run that meets the dropped item should hand it the same way, from what its cursor keeps, since a run is not handed the mirror's payloads. The default asks `refresh`. [The reference](reference/interface.md#interface-payload-refresh-exported-optional-since-1100) has the rest.

**Drawing what the source dropped.** The refresh keeps such an item, but a view handed its id alone can only say the source no longer has it. Implement `Adapter::view_with_payload(entity, section, payload)` (1.11.0, #2808): knobas asks it in place of the view for an item it holds live, a read now and a read behind alike, handing the same payload. For an item the source no longer has, draw the view from `payload` and say so; for one it still has, answer as `view_with_standing` does, which is the default. It answers with a standing, as `view_with_standing` does: `WithStanding::unsaid(view)` says none. A page address that shows an item, one whose path is its kind's `opens_at` with the key filled in, is asked `Adapter::page_view_with_payload(address, payload)` the same way; its default is `page_view`. [The reference](reference/interface.md#interface-payload-views-exported-optional-since-1110) has the rest.
