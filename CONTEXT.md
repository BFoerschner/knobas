# knobas

A personal work cockpit: external work systems sync into one local database, and one search box, one link graph and one inbox sit on top of the mirror. This glossary is the canonical vocabulary. Code, plans and reviews use these words with exactly these meanings, and never the words under _Avoid_.

## Entities and kinds

<a id="entity"></a>
**Entity**:
Anything with exactly one stable in-app address: a synced item, a context, a note, an asset.
_Avoid_: object, record

<a id="kind"></a>
**Kind**:
The type of an entity: ticket, pr, build, page, repo, branch, commit, note, asset, route, monitor. An adapter may declare a kind **not searchable** (`KindInfo::searchable`, `knobas:adapter@1.20.0`, #3050): its items are mirrored, parented, drawn, opened, linked, backed up and expired as any other, and never enter the search index, the first-letter index, the word list or the picker, nor the launcher's empty box (#3065). For items people open but never look for, such as an integration server's kept messages and traces. Every built-in kind is searchable; Settings › Search names the kinds each source keeps out.
_Avoid_: type, category

<a id="note"></a>
**Note**:
A knobas-owned markdown document with `[[refs]]`, a searchable kind of its own and not an annotation on something else. Its birth and death are each one line in the activity stream; an edit is not a line, and neither is a `[[ref]]`, because autosave fires every 700 ms and the log is append-only. A [worklog](#worklog) draft reads a note's `updated_at` and nothing from the stream.

<a id="capture"></a>
**Capture**:
A [note](#note) made from the global shortcut while another window has the focus, in a small window of its own, created on the first keystroke and never on an empty one. It attaches two ordinary [links](#link), `captured-in` to the [context](#context) the reader stood in and `captured-from` to the foreground entity, as [passive attribution](#passive-attribution) defines it. The in-app *New note* attaches the same two. Never a field on the note.
_Avoid_: quick note, scratch, jot, inbox (that is the stream of things to answer)

<a id="checkout"></a>
**Checkout**:
A clone of a [repo](#kind) on this machine, found under the **clones root** (a directory setting scanned two levels deep, each clone matched to a repo entity by host and owner/repo) or set by hand per repo. Knobas-owned data about the local disk, never a field of the mirrored repo, and never written to: no checkout, no ref moved (ADR-0016). The exceptions are *Clone* and *Clone all*, which clone into a new folder directly under the clones root (ADR-0023), and the fetch of a branch tip the mirror names into its object store, objects only, so *Files* and a compare can read it there (ADR-0041). *Files* and *New pull request* read a checkout that holds the mirror's tips first and check the source behind, in knobas's own process with no `git` started (ADR-0043); a *Files* tab that drew the source's tree while the checkout lacked the tip hands it to the checkout once the fetch lands at the same commit, and reads the checkout's tree a folder at a time, whole at any size (2026-11-13). Where *Open in editor* and *open a terminal here* point; "Open in" on a commit, a range, a pull request or a file at a line runs there too, with that object's checked git names (ADR-0034).
_Avoid_: clone (as a noun for the record: the clone is the directory, the checkout is what knobas knows about it), working copy, local path, worktree (one more checkout, set by hand)

<a id="application"></a>
**Application** (*Open in…*):
A program the reader named for *Open in…*, by a command per object: the repository's (required), and optionally a file's, a commit's, a range's and a pull request's. An application is offered on every *Open in…* for the objects it has a command for, and runs at the [checkout](#checkout) with no shell (ADR-0016, ADR-0034). Added and edited on its page in Settings › Checkouts and Open in, where *It will run* shows each command filled from a repository on this disk and *Try it* runs a saved copy (2026-11-13, `docs/decisions/2026-11-13-open-in-applications-get-a-page.md`). Knobas-owned settings, never synced.
_Avoid_: editor (an application may be a terminal, a file manager or a git client), tool (the *Diff tool* is git's own, not one of these), action, command (a program run and read, Settings › Commands)

<a id="working-tree-state"></a>
**Working tree state**:
Where a [checkout](#checkout)'s working tree stands right now: its branch or detached head, its upstream and how far ahead and behind, and how many paths are changed, untracked or conflicted. Read by read-only `git status` when the checkout panel opens and when the window regains focus; never stored, never polled, and not run again where nothing git reads changed since its last answer (ADR-0021 as amended 2026-11-10; on Windows too since 2026-11-16). It stays git's own answer where a clone's commits are read in knobas's process (ADR-0043): what is changed in a working tree depends on the person's filters and settings. The branch name the mirror holds is compared to it, never passed to git (ADR-0021).
_Avoid_: git status (the command, not the fact), dirty/clean as the whole state, local branch

<a id="working-tree"></a>
**Working tree** (as an end):
The files of a repository's [checkout](#checkout) as they stand on disk, uncommitted changes and the untracked files git does not ignore included, as one end of a comparison: written `~working-tree`, a name git refuses for a branch (ux26, ADR-0049). A head only, against a commit the checkout holds or a branch (then the merge base of its tip and `HEAD`). Always git's own answer, read again when the page is shown, on the window's focus and on a refresh, kept by the checkout's stamp so an untouched tree starts no git; never watched or polled. Ignored files are never listed, read or copied.
_Avoid_: local changes (the tab's two halves, against the index and `HEAD`), worktree (one more checkout), workspace

<a id="syntax-role"></a>
**Syntax role**:
What a run of code is to a reader (a keyword, a string, a key, a type), one of seventeen, carried by every token a highlighter answers and drawn by a class whose colour a [theme](#theme) sets (ADR-0051; `Role` in `render/roles.ts`). Never a colour and never an engine's own name for it.
_Avoid_: role alone (that is a source's [role](#role)), scope, token type, kind (that is an entity's)

<a id="theme"></a>
**Theme**:
A name, a side (light or dark) and colours in two parts: the window's (any of its 55 colours, the rest [derived](#derived)) and code's (a colour for some [syntax roles](#syntax-role), with the diff's colours if it sets them; a role it leaves out draws in ink). A theme may hold either part or both (ADR-0055). Seven come with knobas, each with both; a person's own is a copy or an import, kept on this computer (Settings › Appearance › Theme and Code colours). Colours and nothing else: no font, radius or density.
_Avoid_: colour scheme, palette, skin

<a id="slot"></a>
**Slot**:
Which [theme](#theme) draws for a side: *While light* and *While dark* for the window, and the same two for code, four in all (ADR-0055). A theme only fills a slot of its side.

<a id="colour-blind-mode"></a>
**Colour-blind mode**:
A switch in Settings › Appearance that names each pair of state colours of the drawn themes that read the same under protanopia, deuteranopia or tritanopia (Machado, 2009), with their roles: *Attention and Failed read the same under deuteranopia*. Off until turned on; it warns and changes no colour.
_Avoid_: accessibility mode, high contrast

<a id="follows"></a>
**Follows**:
A code [slot](#slot) that holds no theme of its own draws the window slot's theme of its side, or knobas's where that theme has no code colours. The start; *Set apart* keeps what it draws as its own.
_Avoid_: linked, synced

<a id="derived"></a>
**Derived**:
A window colour worked out from the ones a [theme](#theme) sets, because it sets none (`app-derive.ts`); the editor labels it *auto*. knobas's own two themes are the empty set: every colour derived is knobas's own.
_Avoid_: default, computed, fallback (that is the stylesheet's value behind a token)

## Sync

<a id="source"></a>
**Source**:
One configured external system (a Jira, a Gitea, a TeamCity) that knobas syncs from.
_Avoid_: integration, provider, connector

<a id="adapter"></a>
**Adapter**:
The per-system implementation that speaks a source's API and emits its items.
_Avoid_: plugin, client

<a id="external-adapter"></a>
**External adapter**:
An [adapter](#adapter) installed from a repository that follows the [adapter standard](#adapter-standard), pinned to one release and updated only when the reader asks. Its opposite is a **built-in adapter**, compiled into knobas. Both are held to the same [role](#role) requirements, and an external adapter can do whatever a built-in can, given the [permissions](#permission) it needs.
_Avoid_: plugin, extension, add-on

<a id="permission"></a>
**Permission**:
A power beyond the sandbox's default that an [external adapter](#external-adapter)'s manifest asks for and the reader grants, such as seeing the source's credential or filling the passwords [role](#role). Each is required, so declining it means not installing the adapter, or optional, so the adapter works without it and offers less. The reader's choice covers every source of that adapter.
_Avoid_: grant (what a credential may write), capability, entitlement

<a id="adapter-standard"></a>
**Adapter standard**:
What a repository must contain and implement for knobas to install an [external adapter](#external-adapter) from it.
_Avoid_: plugin standard, plugin API

<a id="source-action"></a>
**Source action**:
A write an adapter declares that belongs to no [role](#role)'s vocabulary, such as *Convert to draft*. The adapter declares its dialog; knobas queues it like any other write without knowing what it does and hands it back to the adapter. On an [adapter page](#adapter-page) it targets an item where the thing is one, and otherwise the page address it was pressed on, which it carries (ADR-0029, amended 2026-12-01). Rows picked together on a page's table take a **bulk action**: one write for each item, each echoed on its own row, and it always asks first, in a sentence that says how many. An action may also name its items itself, such as *Recover all 12…* over the processes that wait on a stopped channel, and they are fixed when it is pressed (grilling of 2026-12-07, #2758).
_Avoid_: custom op, plugin action, batch write (one write with several targets, which the write queue does not have)

<a id="role"></a>
**Role**:
A domain knobas has a working surface for (code host, ticket system, CI, wiki, monitoring, passwords), stated as what a source must provide to fill it: the [kinds](#kind) it emits, the [declared paths](#declared-path) each kind carries, the live reads it answers and the writes it may offer. A source may fill several roles. The shell draws a role's surface for every source that fills it, never for a named source; which sources fill a role is one answer, given by the [mirror](#mirror) to every surface that asks, and a surface never decides its fillers itself. An item whose source fills no role is on no role's surface and stays live everywhere else. A source whose items fit no built-in role declares a **custom role** of its own, whose view opens when one of its items is opened. A custom role has no surface of its own (ADR-0029) unless its adapter brings an [adapter page](#adapter-page).
_Avoid_: capability (the descriptor's flags), type, category, frame (the shell's drawing of a role)

<a id="project"></a>
**Project**:
A source's own grouping of its items, in the source's own word: a Jira project, a TeamCity project, a Confluence space. Gitea's code has none; its repository is a kind, and only a Gitea issue mirrored as a ticket takes its repository as its project, because the ticket system needs one. Scoping to one repo is what the [parent](#parent) relation is for. Where projects nest, a project takes in its subprojects: `project:Payments` matches what sits anywhere beneath it. Not a [context](#context), which is a working set a person builds (ADR-0010).
_Avoid_: container, space (as a synonym; it stays as Confluence's own word), workspace, board

<a id="census"></a>
**Census**:
The whole-corpus report of every [project](#project) a source's live items show (`list_projects`), which the project pickers read. Not a window over the newest items, which would lose a quiet project.

<a id="mirror"></a>
**Mirror**:
The local synced copy of every source's data, with provenance. Readers see its [live items](#live-item); the readers that reach past them are listed under that term. A count of the mirror is a corpus, never a run's [Upserted](#upserted).
_Avoid_: cache, index

<a id="mirror-sample"></a>
**Mirror sample**:
What an external adapter leaves in a [mirror](#mirror), shipped by its own repository as files of items with every name, text and id replaced, so the UI is drawn from data as long, as nested and as numerous as a real server's. Pinned by one commit of that repository, it fills a demo-profile [source](#source) as one sync of it, under the installed component's descriptor (`just orchestra-demo`, #2930). Demo data and a witness for nothing (ADR-0013). Not a [sample](#sample), which is a monitor's reading.
_Avoid_: sample (bare), fixture, snapshot

<a id="by-hand"></a>
**By hand**:
A [source](#source) that syncs only when a person presses *Sync now*: no schedule, no run after a write, and no next run on its sources line ("by hand"). A password manager's sources start this way, because each sync may write a line under the person's name in the manager's audit log (ADR-0056). Settings › Sources › *Syncs* turns it on or off for any source.
_Avoid_: manual sync, paused (a paused source has a schedule it is not running), off

<a id="item"></a>
**Item**:
One mirrored record of a given kind.

<a id="payload"></a>
**Payload**:
The raw source record an item carries verbatim, in the source's own shape, where everything not normalised (title, body text, author, updated time) lives.
_Avoid_: raw data, blob

<a id="payload-read"></a>
**Payload read**:
A read into source-shaped data outside the adapter that shaped it. Permitted only where it can [miss](#miss), in one named statement, with its failure direction pinned (ADR-0007).

<a id="declared-path"></a>
**Declared path**:
Where an adapter says a fact lives in its own payloads (a status, a priority, an assignee, requested reviewers, a merged flag, a project, the commit a code record stands at, the commits a build ran on), carried per entity kind on its descriptor. A reader resolves the declaration; a kind that declares none [misses](#miss).

<a id="parent"></a>
**Parent**:
The entity you can open that an item sits directly inside: a repo for a branch, PR or commit; a build configuration for a build; the parent page for a page; the epic or parent issue for a ticket; the parent asset for an asset and the exposing asset for a route. An adapter declares it per kind as a [declared path](#declared-path). It is never drawn, so it is not a [link](#link); it is something you can open, so it is not a [project](#project). A parent need not be in the [mirror](#mirror). `under:<name>` scopes a search to everything beneath a parent, transitively, matching the declared names exactly and ignoring case, and returns the parent itself when it is mirrored. [Runs](#run) and commits still declare their parent, but the launcher leaves them out of every answer, so `under:` a build configuration answers with its [pipeline](#pipeline) alone and `under:` a repository answers without its commits. A name only left-out kinds sit beneath, such as a repository the mirror does not hold whose commits name it, answers with nothing and says so on a greyed-out token, as `kind:` does when it names a left-out kind and the answer is empty. An asset answers to its own name and `under:` returns it too. A child's searchable text never contains its parent's name; the launcher row's path line shows the chain instead. A title may still name its parent where it means nothing without it (ADR-0018).
_Avoid_: container, scope, holder, repository (as the name of this fact)

<a id="state-chip"></a>
**State chip**:
What a row shows of where its item stands, for a kind whose adapter declares one: a pull request's `open`, `merged` or `closed`, a build's `running`, `queued` or outcome, a ticket's status. Declared as a [declared path](#declared-path) with a value map; each value is drawn with a [tone](#tone) or with none, and a value the map does not name is a [miss](#miss), so no chip. A value with no tone still matches: its chip draws the word in the neutral style and no later candidate is read. The map a reader sees is the adapter's with the reader's [tone overrides](#tone-override) applied. A ticket's state is its status where the adapter declares a tone for the word: on Jira, Done and Resolved are `ok`, In Progress and In Review `info`, Closed `muted`. The status is still the workflow column you move a ticket to. A status those names leave out takes the tone of its Jira status category, read after the name: in progress is `info` and done `ok`, and the chip still says the status; a to-do status, such as To Do, is a miss. The category colours a ticket and never archives its job. The launcher row draws the state as its monogram's tone, not as a chip; room rows, set dots and job sections read it like any other declared state.
_Avoid_: badge, status (the ticket's workflow word the state is read from, not this fact), state (alone)

<a id="tone"></a>
**Tone**:
How loud a value is drawn, in five words the shell owns the colours of: `ok`, `warn`, `err`, `info`, `muted`. An adapter names a tone and never a colour, and a reader may set one per state word with a [tone override](#tone-override). The tone is the fact: what reads it (a build counted as failed for `err`, a row hidden as settled for `ok` and `muted`) follows the override, not only the colour.
_Avoid_: colour, severity, level

<a id="tone-override"></a>
**Tone override**:
A reader's choice of [tone](#tone), or of no colour, for one state word of one entity kind: `FAILURE` on builds drawn `warn`, `Blocked` on tickets drawn `err`. Per kind, never per source or adapter, so it holds for every source of the kind. It replaces the tone of a word an adapter declares, and adds a word the mirror has seen at an open candidate, one whose words the instance invents (a Jira status name). No colour still matches and stops the walk over candidates. Clearing it restores the adapter's tone, or for a seen ticket status its Jira category's.
_Avoid_: custom colour, colour override, theme

<a id="state-colours"></a>
**State colours**:
The reader's [tone overrides](#tone-override), seen per entity kind with every offered word: the words the adapters declare, then the words the mirror has seen at the kind's open candidates. Set in Settings › Appearance, read by every surface that draws a [state chip](#state-chip) and by the ⌘? legend, and never written into the stored parent declaration, so a change recomputes nothing.
_Avoid_: colour scheme, palette

<a id="miss"></a>
**Miss**:
A payload read finding no recognisable shape and contributing nothing: the one failure a payload read is allowed. Guessing is the forbidden alternative.

<a id="upserted"></a>
**Upserted**:
The items one run wrote, new or changed. A per-run delta, not the size of the mirror.
_Avoid_: synced, mirrored (both name the corpus)

<a id="full-sync"></a>
**Full sync**:
A cursor-less run; the source is re-read from the top.
_Avoid_: initial sync, resync

<a id="incremental-sync"></a>
**Incremental sync**:
A run from a cursor, emitting only what changed since.

<a id="cursor"></a>
**Cursor**:
The adapter-owned position that makes the next run incremental.
_Avoid_: checkpoint, offset

<a id="exhaustive"></a>
**Exhaustive**:
A per-kind declaration that a full sync emits that kind's complete corpus. Only exhaustive kinds are swept; a budgeted kind is never exhaustive (ADR-0003).
_Avoid_: complete, full

<a id="budget"></a>
**Budget**:
A cap on how much of a kind a full sync emits per container, such as commits per repo. A budget makes its kind non-exhaustive. On an incremental run it bounds what one run reads, never the delta: what it leaves unread, the next run reads.
_Avoid_: limit, cap

<a id="sweep"></a>
**Sweep**:
The engine pass that tombstones items of an exhaustive kind that a full sync no longer emitted. A run handed a position sweeps a kind too when its adapter walked that kind whole anyway, and says so. An item a [refresh](#refresh) brought in, which no run has handed yet, is spared for a day (#3183).
_Avoid_: cleanup, purge, garbage collection

<a id="purge"></a>
**Purge**:
Dropping a deleted source's items from the [mirror](#mirror) and tombstoning the entities they named, which is what *Remove source and its items* asks for. Applied inside the delete and again when a run in flight at delete time settles. Not a [sweep](#sweep): a sweep reconciles what a full sync no longer emitted; a purge carries out a deletion.
_Avoid_: sweep, cleanup, delete (a purge tombstones the entities; only an [expired](#expiry) item's entity is ever deleted)

<a id="expiry"></a>
**Expiry**:
An item leaving the [mirror](#mirror) because it has rested in a state longer than the reader keeps that state for, though its source still has it. Only for a [kind](#kind) whose adapter declares that its items expire, such as a short-lived process. The reader says how long each state is kept, for the source, for a parent under it and for a group inside that parent, and the nearest setting wins. Where a source is removed and its items are kept, these settings are kept too (#3235). A kind may also declare that its items leave with their parent, as a process's kept messages do: such an item expires once its parent has expired or is a [tombstone](#tombstone), whatever its own state (#2855), and one whose parent the same run refuses on arrival, past its keep time, leaves or is not written at all (#3082). An item that is [linked](#link) or sits in a [job](#job) does not expire. An expired item is **deleted** behind the run that expired it (#3138), unless something the reader made still names it, such as tracked time or a withdrawn link: then it stays hidden until that is gone. If its source hands it again later, it is a new item. Not a [sweep](#sweep), which follows what the source no longer has, and never held by the [tombstone hold](#tombstone-hold). Decided in the grilling of 2026-11-30 for [adapter pages](#adapter-page) (ADR-0068), built with spec #2719 (#2751).
_Avoid_: retention, TTL, cleanup, purge (a removed source's items), sweep

<a id="tombstone"></a>
**Tombstone**:
Marking an item deleted-at-source while keeping the row. Only an [expired](#expiry) item's tombstone is temporary: its rows are deleted soon after (#3138). Tombstoned items leave every reader's view but the ones [Live item](#live-item) names.
_Avoid_: delete, remove

<a id="not-stored"></a>
**Not stored**:
An item a run was handed and the [mirror](#mirror) could not take, because PostgreSQL can't index something in it, such as about 0.9 MB of different words in a text, or because its id holds a NUL (#3231, [ADR-0075](docs/adr/0075-an-item-postgresql-cannot-take-is-left-out-with-a-word.md)). The run goes on, the copy the mirror held stays, and the source's health line names the item until the next run.
_Avoid_: left out (what an adapter says its source refused), skipped, dropped

<a id="tombstone-hold"></a>
**Tombstone hold**:
The engine rolling back a run that would [tombstone](#tombstone) at least ten of a kind's live items and more than half of them, by its [sweep](#sweep) or by the adapter's own tombstones (#2702). Each item counts for the kind the mirror held it live in, whatever kind its tombstone names, and a tombstone for an item that was not live counts for nothing (#3195). Nothing is tombstoned and the cursor stays; the source's health line says what the run would have removed, and the reader re-enters the credential or accepts the removal once. The accept starts the one run it is given to, from the position the held run read. The hold names every kind that would lose that much, and an accept is for all of them, each up to the number the reader was shown; it ends with that run, also where the run fails or knobas quits (#3137). Where the adapter says that it cannot go on from that position, the same run reads the source from the top and sweeps. That walk removes nothing the accept does not cover: it is held for a single item, whatever the share ([ADR-0074](docs/adr/0074-an-adapter-says-when-it-cannot-go-on-from-its-position.md), #3145). Nor does it ask for an item a refresh brought in: the next run does (#3205). The first sync of a source added again over the items it left is held the same way, for a single item: it has no position to check its listing against (#3232). So is a kind at a later run, where the sweep would take an item that the source has never handed since it was added (#3249). An item of that source that a refresh has confirmed since is spared for a day and asked for by its id, as one a refresh brought in. The hold keeps what the adapter said the run left out. A refresh under a parent never uses an accept. A [backfill](#backfill) is refused while a hold stands. The hold is for a credential the product now answers as an anonymous guest, with a 200 and less in it. A first sync into an empty mirror and an empty kind have nothing live and are never held.
_Avoid_: mass-delete guard, quarantine

<a id="live-item"></a>
**Live item**:
An item that is not tombstoned and whose source is enabled, which is what a reader reads unless it is one of the four named here. Both halves are enforced by `sync.live_item`, never by a reader. A source with no configuration row is not disabled; its items stay live. The four readers that reach past the view, each reading `sync.item` for a stated reason: the Monitors roster (`assets::monitor_roster`, exempt from the tombstone half only, since a paused monitor is a tombstone and the roster must keep its Paused chip); the detail read (`get_entity`, exempt from both, since links and notes point at an entity whether its source withdrew it or was turned off, and the panel says which); the paste resolver (`resolve_url`, exempt from both, so a stale link opens what the detail can show); and the checkout read (`knobas_app::checkout::repo_of`, exempt from both, since the clone is still on this disk). A fifth needs a reason of its own and a line here.

<a id="watermark"></a>
**Watermark**:
A sync position that only advances as work completes. Its **ceiling** is the newest position the run witnessed at its start, which the watermark may never pass within that run. A ceiling below where the watermark already stands holds it there. An item dated after the source's present, its own clock at the start of the run, witnesses nothing: it is synced and never a position. From a stored position past the present a run walks the source whole, at most once a day once such a walk met an item. Within that day a run resumes from it and stores that such a walk is owed.

<a id="backfill"></a>
**Backfill**:
A deliberate full sync whose purpose is re-fetching unchanged items after the fetched payload widened. It walks from the top, not from the stored position, sweeps nothing, and keeps the position it ends on, so it is also the way out when an adapter refuses to sync on from a position the server no longer has or one too far behind to catch up. While a [tombstone hold](#tombstone-hold) stands it is refused and reads nothing: the position it would keep is one from which the held removal may not be found again (#3137). The way out of a refused position is then the run itself (#3145). The adapter is still handed the stored position it does not resume from, so that what that position followed and the walk no longer lists comes to rest rather than staying as the last run left it (#2821). A position that still owed a whole walk, as after the source's scope was narrowed, owes it after the backfill too: the next sync walks whole and its [sweep](#sweep) retires what left the scope, unless the tombstone hold stops it (#3142). A record the next sync would have found gone by comparing the source with the stored position stays known to the position the backfill keeps, so the next sync still removes it, unless the hold stops it (#3144). What changed at the source since that position and lies beyond the budget of the walk is still owed too: a pull request or a build that the mirror would go on showing in an old state is read by the walk itself or by the next syncs (#3153). There is no separate cursor reset.
_Avoid_: refetch

<a id="refresh"></a>
**Refresh**:
Reading one item from its source and writing what the source holds into the [mirror](#mirror), outside any run. It moves no [watermark](#watermark) and sweeps nothing, with one exception: a source that reads an item only with what stands under it (a Gitea repository, branch or commit: its repository; a Jira board or filter: the view itself, whose position is the fingerprint of what was delivered for it) walks that one [parent](#parent) as a run would, from where the stored position says it stood, and moves that parent's part of the position with its rows, since the source's change gates compare with the position (ADR-0047). A TeamCity build configuration is walked for its builds above the watermark and moves none, since its watermark is server-wide and its run writes them again (ADR-0047, 2026-11-27). A walk finds no position to start from, and the item gets *Sync now*, when a full sync is owed. It never overlaps a run of its source: a write's refresh stops a run in flight that may stand aside, which a run after it makes up for, or waits for one that may not (ADR-0031, 2026-11-24 and 2026-12-18), and the reader's *Refresh* reads nothing while one is in flight and says the sync is running (2026-11-12), reads the page's own views again at once, and presses once more when that run ends (2026-11-20). It happens when a [write-back](#write-back) lands, on the item the write made or wrote to, with a run of the source following for what the write changed elsewhere; when the reader asks on the item's detail (*Refresh*); and after a [watch](#watch)'s read, for an item a row on screen names that the mirror lacks or holds in another state, a few a read, in the background lane and never while a run holds the source (ADR-0031, 2026-12-01). A source whose adapter cannot read one item, or a kind it does not read one by one, has no refresh: its detail offers *Sync now* instead. For its one item it does what a run does for every item, links on arrival and a monitor's samples and alerts included; an item the source no longer has is tombstoned, unless its adapter keeps it: where the mirror holds the item live, the refresh is handed the payload the mirror holds, and an adapter whose source drops what the mirror is to keep (an integration server's ended process) answers the item from that payload in a state that says so (#2778, ADR-0031 2026-12-04). After a write's refresh, an item of a kind that declares the states its items rest in, and that rests in none of them, is read again at the pace a started run is followed until it rests, at most five items a source at once: a recovered process is followed from *running* to its end (grilling of 2026-12-07, #2758). A failed refresh changes nothing about the write, which has landed. An item a refresh brought into the mirror is kept in mind until a run hands it, or until it is a day old and the source has answered for it, or a read of it fails once it is a week old. Until then a run reads such items again by their id, at most eight of them, and tombstones one the source no longer has (#3183). A backfill reads none, and neither does a walk from the top after a refused position (#3205) or the first run of a source added again over the items it left (#3232). Not a sync: catching a whole source up is a run (ADR-0031).
_Avoid_: single-item sync, resync, refetch

<a id="watch"></a>
**Watch**:
A shown page's own repeated read of its [source](#source): what is on screen and nothing else, read again at a pace the reader sets (the source gives the default, and a view may have one of its own), only while the page is in front and the window is visible. Not the sync, which fills the [mirror](#mirror) in the background whether anyone looks or not. A watch that sees an item the mirror lacks, or holds in another state, [refreshes](#refresh) that item. Nothing moves under the reader when a read lands: a changed row is redrawn in place, a row that stopped matching the filter stays until the reader filters again, drawn in its new state as the source answers it by its key (#2766), and new rows wait while the reader is on the list. Decided in the grilling of 2026-11-30 for [adapter pages](#adapter-page) (ADR-0067), and built in spec #2719 (#2742).
_Avoid_: poll, auto-refresh, live reload, sync (the background run that fills the mirror), refresh (one item read into the mirror)

<a id="credential-health"></a>
**Credential health**:
A source's authentication state as knobas last observed it, per source in the shell. It carries what the last check said went wrong, not what an adapter said about the far end when it went right; that is a [connection note](#connection-note).

<a id="discovered-configuration"></a>
**Discovered configuration**:
A configuration value an adapter learns from the instance during *Test connection* rather than one the user types. It reaches the Add-source dialog on the connection report and fills its field only when the field is empty; a typed value is never replaced. Jira's Epic Link custom field id is one. Not a secret, and never written by *Test connection* itself. A saved source that leaves such a field empty gets it at its next sync, which re-reads the source as a backfill.
_Avoid_: auto-detected, probed

<a id="connection-note"></a>
**Connection note**:
The one line an adapter says about the far end that nothing else on the connection report says, shown wherever a test result is shown and never stored. Not [credential health](#credential-health), which a good sync may rewrite; a note is true of the far end as just found.
_Avoid_: detail (the field's name), diagnostic, warning

<a id="quota"></a>
**Quota**:
How many requests a second, and how many at once, knobas sends one server: one per origin (scheme, host and port), shared by every source on it and by every request knobas makes there, a sync's, a live read's, a write's and an [external adapter](#external-adapter)'s alike; where two sources name different quotas, the stricter governs. The quota decides how many go, and a **lane** decides who goes next: a request a person waits for (a live read behind an open page or a pointer resting on a link, *Test connection*, a write they pressed) takes the next request the quota lets through ahead of any a sync or the write queue's tick has waiting. The sync sends nothing new while a person's request waits or is in flight, and leaves half the burst unspent, so a page's first requests go at once. It stands aside for at most a second without one of its own let through, and then a person's requests let it have the next one, so it is never stopped (2026-11-15). The time a sync request stands aside is not counted against how long it may wait, for at most five minutes more, so a person's reads never make a sync give up on the quota (2026-11-15). Neither lane changes how many requests the server sees (2026-11-13). While a person reads a server, and for five seconds after, the sync keeps at most two requests on it at once, so a person's read meets two of its requests there, not a whole run's; while nobody does, it keeps up to eight, still within the quota, and a person's first read then meets those already sent, and none follows until fewer than two are left. The reads a page leaves behind what it drew, and those asked ahead of a press, are never more than two of the eight (2026-12-18). It goes on standing aside for 150 ms after a person's answer, so a read that needs a second round finds the server as the first left it (2026-11-15).
_Avoid_: rate limit (the code's word, `knobas-http`'s limiter), throttle, priority (the lane is about order, not a share of the quota)

## Links and contexts

<a id="link"></a>
**Link**:
A knobas-owned, typed, bidirectional connection between two entities, one record shape for every pair. One pair carries one active link per relation whichever way it was drawn, and the stored direction is what tells `blocks` from `blocked by`. Links live locally and are never written to a source.
_Avoid_: relation (a link's type), reference

<a id="suggestion"></a>
**Suggestion**:
A machine-proposed link with a stated reason. Accepting makes a link; dismissing persists. The backend still makes them; the app has drawn none since 2026-11-05 (`docs/decisions/2026-11-05-cut-dependencies-and-proposed-links.md`).
_Avoid_: recommendation

<a id="backlink"></a>
**Backlink**:
A page whose body links to this page.
_Avoid_: pages that link here, inbound link

<a id="context"></a>
**Context**:
The working set behind a [job](#job), and nothing else. Membership is explicit adds plus direct links plus one hop out, computed over confirmed links only and never stored; asset membership also counts through ancestors (ADR-0008). Opening a ticket's [page](#ticket-page) promotes its ticket to one, in either mood. The context routes an [alert](#alert) to the inbox, scopes the job's proposals and lists the open jobs; a reader never sees one by name, adds to one or makes one. Its one state is **archived**: a ticket's context is archived exactly while the ticket's status is in its source's declared done-like set, maintained by the sync run, and un-archived when the status leaves it. Ad-hoc contexts are retired; time without a ticket is the ⌘T label timer.
_Avoid_: workspace, project (a source's grouping, ADR-0010), room (retired; a [job](#job) is the working view)

<a id="job"></a>
**Job**:
The ticket you are working on. A job is a ticket's; ad-hoc work has no job. The **chosen job** is the ticket last made the job on purpose: by its [ticket page](#ticket-page)'s foot (*Resume work*, *Work on this*), by running *Start work*'s steps (pressing *Start work* only shows them), by opening a `#/job/<entity id>` address (a bookmark, history, a link, the timer chip, the Tickets preview's *Resume work*), or by starting the timer on it. Reading a ticket never chooses it. `#/job/<entity id>` chooses the ticket and lands on its ticket page, which then sits on the yellow; home is a bare `#/job`, which draws the chosen job's ticket page; with none chosen, home is *All tickets*, where knobas opens, and a chosen job knobas no longer holds is forgotten there (2026-11-20). The choice survives a restart. The chosen job is what the timer, home, the launcher's *Link to* and a view's *This job* fall back to, and its card and row are yellow on the Tickets board and list. There is no job page apart from the ticket page and no Job entry in the nav (spec #2396).
_Avoid_: task, workspace

<a id="link-set"></a>
**Link set**:
A named group of repositories, pipelines, pages, assets and monitors, each a fixed item or a pattern, with rules saying which tickets it applies to (under an epic, sub-tasks of a ticket, in a project, or one ticket by hand). A [job](#job) shows a set's members beside its context's [members](#member), never as members: read when the job is, never stored as links, never walked through (ADR-0025).
_Avoid_: template, bundle

<a id="member"></a>
**Member**:
An entity the membership rule reaches for a given context, computed at read time and never stored. A proposal never makes a member.
_Avoid_: item (the mirror's word)

<a id="ticket-view"></a>
**Ticket view**:
A saved way of looking at tickets in the Tickets view: a name, a group, which tickets (conditions stored as search text, tickets only) and how they show (a [ticket board](#ticket-board) or a list, columns, lanes, card fields). A **Jira view** is one the Jira source keeps for a board or a favourite filter; Jira decides which tickets it holds, and only how it shows is set in knobas. Not a [smart list](#smart-list), which spans every kind and has no layout.
_Avoid_: saved search, filter, board (alone), ticket view for one ticket's page (that is the [ticket page](#ticket-page))

<a id="ticket-page"></a>
**Ticket page**:
One page for a ticket and the [job](#job), at `#/ticket/<entity id>`, under Tickets in the nav the way a run opens under Builds, its breadcrumb *Tickets › KEY*. On the left the card, one card in two moods: on a sheet while the ticket is only read, on the yellow while it is the chosen job, and the yellow is the only difference. The card holds the key with a copy button, the status, the facts list, the sections table (a row per section the ticket reaches, with its count and worst state, opening that section's view on *This job* for this ticket without choosing it; *Sub-tasks* first when the ticket has children), *Open in <source>*, *Link something to it*, and at its foot one action: the decision while reading (*Resume work* or *Work on this*, each choosing the ticket, or *Start work*, which shows the steps and chooses once they run), the timer (*Start timer* or *Stop and log*) once chosen. On the right the reading column: the title, the description with its inline images, the attachments folded to one line, and the whole conversation with its compose box. Every ticket link opens it; opening it chooses no job, and comments and links are writes on any ticket. It is the open detail for [passive attribution](#passive-attribution). Not a [ticket view](#ticket-view), and not the Tickets view's preview pane, which keeps its own drawing (spec #2396).
_Avoid_: ticket view, ticket detail, job page (one page with the ticket page since spec #2396)

<a id="smart-list"></a>
**Smart list**:
A launcher query a reader saved with ⌘S: a row in `knobas.smart_list` holding the raw box text and its name. The only lists there are; knobas ships none. In the [launcher](#launcher) a saved list is kind `list` (monogram `LI`), found behind `#l` by its name or its text, its text as the path line; Enter puts that text back into the box, filters and words, and runs it, and the reader stays in the box. A list can be renamed and deleted, and comes to **need attention** when today's grammar refuses its stored text, an old `list:` or `/source` included: its row is coloured as a warning and says why, and Enter says so instead of applying it. A saved list stores text and never a parse; no migration ever rewrites a stored query, and there is no editor for one. At most eight saved lists, held in `saved::MAX_SAVED_LISTS`; `create` refuses the ninth and nothing else enforces it. The [share export](#share-export) carries saved lists verbatim.
_Avoid_: filter, saved search, built-in list

<a id="favourite"></a>
**Favourite**:
An entity or a [smart list](#smart-list) a reader keeps at the top of the [launcher](#launcher)'s empty box, set with *Favourite* and *Unfavourite* in the Tab sheet: a row in `knobas.favourite` holding the entity id or the list id and a position. The empty box draws them under one Favourites heading, lists and entities together in the order they were favourited, then Recent. Deleting a list forgets its favourite; an entity favourite whose entity is not known yet is kept and drawn once it is. The [share export](#share-export) carries them in the saved lists' part.
_Avoid_: bookmark, starred

<a id="key"></a>
**Key**:
A chord a reader binds in the [launcher](#launcher): a modifier and one letter or digit, read by the key's code and spelled `⌘⇧O` (⌘ ⌃ ⌥ ⇧, then the key). That spelling is what is stored; off the Mac it is drawn by the keys' names, `Ctrl+Shift+O` for `⌃⇧O` and `Win` for ⌘ (2026-11-14, `shell/platform.ts`). A [smart list](#smart-list)'s key (`knobas.list_key`, *Assign key…* in its Tab sheet) opens the launcher on the list from anywhere, launcher closed or not. An action's key (`knobas.action_key`, ⌘B on the action in the Tab sheet) is kept per kind and runs that action on the selected row of the kind, so one chord can mean *Open in VS Code* on a repository and *Approve* on a pull request. Bound in the key panel; the launcher's own chords (⌘K, ⌘S, ⌘B, ⌘D, ⌘?), the shell's (⌘T, ⌘R) and the system's editing and window chords are refused there. The [share export](#share-export) carries both tables in the saved lists' part.
_Avoid_: shortcut, hotkey, binding

## Acting on sources

<a id="write-back"></a>
**Write-back**:
An operation that changes data in a source: status, comment, approval, trigger, worklog, page, pausing a [monitor](#monitor). Links, contexts, notes and [blocks](#block) are never write-back; a [worklog](#worklog) is one.

<a id="compare"></a>
**Compare**:
Where a [pull request](#kind) is proposed: *Into* is its base and *From* its head, any two branches of the repository, the default branch on either side (2026-11-13: a pull request from the default branch brings it into another). *From* may also be the [working tree](#working-tree) (ux26): then nothing is proposed, the form says where the checkout stands, and what it changes is the working tree against *Into*'s merge base with `HEAD`. What it changes and the commits it carries are the source's compare from *Into* to *From*. A branch's own view measures the branch against the default branch, so it speaks for the compare only while *Into* is the default and *From* is not.
_Avoid_: diff page (the diff between any two commits, at its own address), branch view

<a id="account"></a>
**Account**:
A second credential stored beside a source's ordinary one, in the same keychain item: a username and password, optional, for a source whose write channel its ordinary credential cannot open. Uptime Kuma is the only one: its API key opens `/metrics` and nothing else, so a Kuma with only the key reads every monitor and offers no [write-back](#write-back), and adding the account turns pause and resume on. Not an auth method, which is how a source authenticates its ordinary traffic. Added from the Add-source form or from the credential strip the sources view's **Account** button opens.
_Avoid_: second secret, write credential, admin login

<a id="direct-write"></a>
**Direct write**:
A write sent once when the person presses *Save* and answered before the dialog or form says it is saved, never put in the write queue. If the source does not answer, nothing is kept and the dialog or form keeps what was typed. A direct write is not a [write-back](#write-back) in the queue's sense: it cannot wait, retry or be undone from the queue, because it may carry a [protected value](#protected-value) (ADR-0056). It is a write to a password manager (add an entry, edit one, change its password), or, since spec #2870 widened it beyond the passwords role, a source action a source declares may be sent directly: a [form](#source-view)'s *Save* that changes a secret or a [loose file](#loose-file) is sent as one; a directly sent action that changes nothing is a [direct call](#source-view), not a direct write. A source declares which of its source actions may be sent directly, and which of those are checks; any other is refused by name with nothing sent (#2874). After a form's direct write that is done, its item is read back and the view read again, with no run after it (#2875) but one it stopped to go first, which is started again (#2908); an item that has not come to rest is followed until it does (#2882). A source action may be declared **direct only** (spec #2879): never queued, so a form whose *Save* is direct only always sends it as a direct write, whatever changed.
_Avoid_: queued write, write op (for these), sync back

<a id="secrets"></a>
**Secrets**:
The surface (`#/secrets`) and navigation section for [secret entries](#secret-entry) and [secret folders](#secret-folder) from sources filling the `passwords` role (ADR-0056, #2515). Searched in the [launcher](#launcher) behind `#s`, which restricts to `password_entry` items only; `/` outside a field and `⌘/` anywhere on the Secrets page open the launcher pre-seeded with `#s `, while `⌘F` focuses the local filter. Legacy `#/passwords/...` addresses redirect to `#/secrets/...`, and internal database and SPI identifiers (`passwords`, `password_entry`, `password_folder`) stay unchanged.
_Avoid_: Passwords (former surface name), vault

<a id="protected-value"></a>
**Protected value**:
A value a password manager hides behind a reveal: a password, a field the source marks protected, an earlier password, an attachment's bytes. Read live from the source, held in the app process for at most 30 seconds (the *hold*), and written to no table, file, log, cache or queue. A [code key](#code-key) is not a protected value in this sense: it is kept, in the system's password store. A note or a field the source sends openly is not one either: the [mirror](#mirror) holds it (ADR-0056, #2515).
_Avoid_: secret (now the [Secrets](#secrets) surface and its entries), credential (a source's own sign-in), sensitive data, password (for the general term)

<a id="code-key"></a>
**Code key**:
The key a [secret entry](#secret-entry)'s one-time codes are made from, read by a sync and kept in the system's password store, never in the [mirror](#mirror), so codes work offline and read nothing from the source. On Pleasant it is the entry's own `TOTPSecret` or one of four KeePass plugins' custom fields; an account the source does not let see it gets none (ADR-0056).
_Avoid_: TOTP secret (the vendor's word), seed, OTP

<a id="secret-entry"></a>
**Secret entry**:
The [kind](#kind) (`password_entry`) of one password manager record: its username, address, notes, the custom fields the source sends openly, its folder, its rules and rights, and never its [protected value](#protected-value) or [code key](#code-key). Its title stays in the [mirror](#mirror) and never reaches `knobas.entity`, so link lists, link sets, the timer and the standup never name it; it takes part in none of them (ADR-0056, #2515).
_Avoid_: password entry (former UI label), credential (Pleasant's word), login, item (the generic word)

<a id="secret-folder"></a>
**Secret folder**:
The [kind](#kind) (`password_folder`) of a password manager's folder: its name and parent, whether it asks a usage comment, whether the account may add to it. The [Secrets](#secrets) page's tree is drawn from these; the manager's own root is not emitted (ADR-0056, #2515).
_Avoid_: password folder (former UI label), group (Pleasant's word), vault, collection

<a id="section"></a>
**Section**:
A heading of any level on a wiki [page](#kind) and everything under it until the next heading of any level, so a section never holds a heading. The unit knobas edits a page in, one section of prose at a time. A section holding a macro or a table, or sitting inside a table, refuses its edit and offers the source's own editor. A section is edited as text, so lists and inline formatting come back as plain paragraphs, and the surface says so before the edit. The edit that goes out carries the whole page body, so everything outside the section is sent back as it arrived.
_Avoid_: block (a unit of [time](#block)), chunk, fragment

<a id="embed"></a>
**Embed**:
A part of a wiki [page](#kind) that is HTML as its author wrote it, or an `http(s)` URL, which the Docs reader runs in an isolated frame that cannot reach knobas, its storage or its commands. Confluence's `html` and `iframe` macros and its widget connector are embeds. A placeholder draws in its place only when the source's *Run embedded HTML* setting is off, knobas is offline, or the frame fails to load; a placeholder names a part knobas does not draw, where an embed is drawn. A [section](#section) holding one refuses its edit (ADR-0040).
_Avoid_: macro (the source's word for many things), widget, iframe (one way an embed is drawn)

<a id="include"></a>
**Include**:
A part of a wiki [page](#kind) that draws another page, or only that page's excerpt, in a light frame reading "from *page title*" that opens it. The source names the target by space and title; knobas fills it from the [mirror](#mirror) when the page is read, never at sync, so it shows the target as the mirror holds it now, offline too. Its words are found in search on the target's page, not on the page that includes it. A placeholder that names the target and links to it draws instead only when knobas cannot fill it: the target is not mirrored, has no excerpt, sits more than three includes deep, or is already on the path. A [section](#section) holding one refuses its edit (ADR-0040).
_Avoid_: transclusion, embed (an [embed](#embed) runs HTML), excerpt (what an excerpt-include takes from its target)

<a id="collapsible"></a>
**Collapsible**:
A titled part of a wiki [page](#kind) whose blocks the Docs reader draws closed, opening it when the reader arrives on a search hit or an anchor inside it. Confluence's `expand` is one. Its contents are drawn in full once opened and are in the page's search text, where a placeholder draws nothing of what it stands for. A [section](#section) holding one refuses its edit (ADR-0040).
_Avoid_: expand (Confluence's word), accordion, details

<a id="pending-write"></a>
**Pending write**:
An edit queued because its source cannot currently accept it. The queue is a visible, inspectable list, not a count. Delivery is at least once: a write in flight when knobas stops may arrive twice, and knobas re-sends rather than guess and never merges or deduplicates what you wrote (ADR-0012). A write that went out and got no answer is different: if a second arrival would duplicate it, knobas holds it and asks you to check the source (a [held write](#held-write)).

The word has two senses and both are load-bearing. This glossary's sense is the whole open queue, pending, held and refused together, which is why the command that lists it is `pending_writes`. The state machine's sense is narrow: `pending`, `held` and `refused` are three disjoint states of `knobas.write_queue`, and `write_queue::counts().pending` counts only the first. The write-queue list takes the wide sense; the launcher footer's "N pending writes" takes the narrow one, since those are the writes that leave on their own, and the status bar's badge is where a held or refused write asks for a decision.

<a id="held-write"></a>
**Held write**:
A queued write knobas will not send until the user acts, for one of three stated reasons: its target changed after it was queued (resolved by choosing between the two versions side by side; there is no silent last-write-wins), its source was turned off (resolved by re-enabling it), or knobas sent it and the source never answered, so it may have arrived (resolved by checking the source, then *Send again* or *Discard*). The third is only for a write a second arrival would duplicate (a comment, a create, a worklog, an approval, a review, a build, a transition); a write the source refuses on repeat, or that sets what is already set, waits and goes on its own. A create held this way counts as on its way: its page draws it queued, offers no second create, and knobas refuses a second monitor of its name until you send or discard. *Changed* means changed in what the write is about: a write that overwrites holds on what it would overwrite; a move holds when the ticket's status moved, and an edit when a field it sets did, never on a status or value an earlier write of the same person's was going to set; a write that adds holds only when the target's declared state moved or it left the mirror. A file commit's target is the file itself, held when the source says the file changed since it was read. A form's *Save* whose [adapter](#adapter) says it compares the values as read is held the same way, when the source says a value it changes moved. The surface always says which reason. In the state machine it has left `pending`; in the wide sense it is still a pending write.

<a id="echo"></a>
**Echo**:
What a page draws of a write it has queued, muted beside what the source holds: *queued* while the write is open, *sent* once it has landed, gone when a read of the page shows the write itself. A write that is held, refused or withdrawn takes its echo with it. The read it waits for comes when the write's [refresh](#refresh) ends or a run of its source does; on an [adapter page](#adapter-page), which cannot tell what a source action changed, it is a read of the page asked after the write was sent, and the page reads every 2 s for 20 s once it has landed (#2748). A ticket's move and its field edits are echoes too: the card stands in its new column, or shows its new value, with *Queued* then *Sent*, and an open one is drawn again from the queue after a restart.
_Avoid_: optimistic copy, placeholder, ghost, queued mark

<a id="effect"></a>
**Effect**:
What a landed [write-back](#write-back) moves beyond the item it is read back by, as its kind declares it beside its delivery: the target's [parent](#parent) (a merged pull request's repository, whose walk brings the base branch's new head, a deleted head branch and the issues the merge closed); the tickets the target is [linked](#link) to, in whatever source holds them; or the [Jira views](#ticket-view) (a board or a favourite filter, each read by its key) that hold the ticket written or another ticket of its project, at most 8, those holding the ticket first. Each is found in the [mirror](#mirror) and read at once after the write's own [refresh](#refresh), at its own source and in its own place, never by a run; the run of the write's source still follows. An effect whose read was not offered, its source turned off, or that failed shows after the next run of its source (ADR-0064).
_Avoid_: side effect, ripple, consequence, dependent item

<a id="note-on-a-card-or-a-field"></a>
**Note** (on a card or a field):
What a card or a field says of a write the source refused or knobas holds: the source's own sentence, drawn from the queue's open row, gone when that row is discarded or sent.
_Avoid_: error, warning, banner

<a id="reachable-transition"></a>
**Reachable transition**:
A status a ticket's workflow offers from where the ticket stands right now, read from the source and never stored in the database. The window keeps each answer for the session, by the ticket as it stood, asks ahead when a card is rested on, selected or pressed, and asks again whenever a card is picked up; the status menu and the board's columns offer these and only these, and where no answer is held yet a drop is taken and the source decides. The write is unchanged: it names the status, and the adapter resolves and refuses by name. One read on the `Source` trait, refused by name where a source has no workflow.
_Avoid_: available transition, allowed status, workflow step, transition id (Jira's word)

<a id="ticket-field"></a>
**Ticket field**:
One thing of a ticket a person can change besides its status: its summary, assignee, priority, labels, or a field of the source's own. The source says per ticket which it lets a person change, in what kind of control and with which choices, and what it holds now; knobas draws the control where the value is read and sends the change as one write (ADR-0054). An adapter built before 1.6.0 of the adapter interface offers none, and its fields read as text.
_Avoid_: attribute, property, custom field (Jira's word for some of them)

<a id="source-view"></a>
**Source view**:
What an [adapter](#adapter) draws for one of its own kinds when the detail opens, or for one address on its [adapter page](#adapter-page): a live read, never stored in the database, answered as sections of typed **blocks** from one fixed vocabulary (facts, text, entity list, diff, log, settings, actions, a directory's tree, a file). A **timeline** is the block for what a source records of one item as it happens, entry by entry, each with an instant, a tone and a text, such as an integration server's trace of a process; it is not a log, which is lines of text (grilling of 2026-12-07, #2758). A view may name its **zone**, the one its source's server keeps (`UTC`, `Europe/Berlin`): its clock times and days are then said there, and the reader's own clock on hover (#3002). Four more terms are from the grilling of 2026-12-10 (spec #2857). A **values by step** block holds what an item held as it went, such as a process's variables: the writes in the order they happened, the columns they fall in, and, where the adapter hands them, the values before the first column; the shell draws all its views from that one block: the **grid**, a row a name and a column a step, ***At a step***, every name as one step left it, ***Changes***, the writes folded by step and by pass, a row for each that wrote something, and [*Step by step*](#step-by-step), a row for each step taken. A press on a name, a value or a held file's chip in any of them opens the **value dialog** over the page (#2973): its writes, *Every write*, *At each pass of* a loop or, for a file, *Where it stands*, with the file viewer on the one picked. A held file may carry a **tag**, a short word the adapter hands that tells two files of one name apart. A **picture** is the block for an image named as a [loose file](#loose-file), with marks at boxes in the image's pixels, each a label, a tone, a tip, how often and the shape of the item it marks; knobas reads the image when the reader opens the tab that draws it, once a session, and draws it on a light plate. A **pass** is one time round a loop, found and labelled by the adapter and never by the shell: one tick on the loop's one segment in a steps block, and in a values by step block a column nested in its loop's column, of the same shape. A **run of entries** is a stretch of a values by step column's entries with no other column's between them (#2964): where an item ran two paths at once, a step's entries are several runs. It is not a pipeline's [run](#run). A **window** is the part of a longer whole a block shows, by its first and last entry and how many the whole has, and the block says it shows part. Two more terms are from the grilling of 2026-12-10 (spec #2870). A **form** is the block of an entry's fields, each typed (text, long text, number, choice, on/off or secret), with a mark on each field the reader changed saying what it was, an optional *Test* and one *Save*, each naming a source action; a secret field never shows a value, only whether one is set, and a *Save* that changes a secret is a [direct write](#direct-write). A *Save* that changes no secret is queued as a [source action](#source-action) on the form's item, carrying only the changed fields' new values and each one's value as read, so its adapter refuses one that changed on the source since the form was read and the queue holds it with both (#2935). A read under the watch never replaces a field holding the reader's unsaved input, and leaving a form that holds some asks *Discard your changes?*; nothing of it is kept as a draft. A **direct call** is a source action the adapter declares a check, sent at once and never queued, which changes nothing at the source, such as a form's *Test*; its answer is drawn beside the form and nothing is read after it. A **call tree** is the block of items under the items that started them, such as process models that called one another, one of them the item the page shows, marked and not a link; a press on a row's chip opens its item on the same page while a press anywhere else on the row folds or unfolds it, and the tree stays as the reader left it, the mark moved. A row may say its children were not sent, and knobas reads that **branch** from the adapter when the reader opens it (#2982). The shell renders the vocabulary and never learns which adapter drew it. A section may be **deferred**, its blocks read when the reader opens it; a block may name a section that opens in its own tab, which keeps its place and a *Back*. A value a view lets a reader change names the [write-back](#write-back) op that changes it, and the change goes through the write queue, save a form's *Save* that changes a secret, a direct write, sent directly; a form's *Test*, a direct call, is sent directly too and writes nothing (ADR-0020's amendment of 2026-12-12). An **action** is a write a reader starts from the view, drawn in the view's **toolbar** or in its one section; the source declares its dialog, any fixed values, and whether it can be taken now. One it cannot take yet is drawn disabled with the source's reason; one that can never apply is not drawn. An adapter with no view for a kind answers nothing and the detail draws the generic payload projection; a failed read draws the same under a line saying why (ADR-0020). A view the adapter says stands at a fixed commit is kept by the [read cache](#read-cache). Four more terms are from #2972 (`knobas:adapter@1.17.0`). A **panel** is the block that holds one block in a box, its heading in the box, with a quiet line beside the heading, a link at its right end and a quiet foot; it arranges its block as a column does, and is not the detail's panel. A **lead** is the sentence an item's first tab opens with, plain words larger than body text and in no box; an item that stopped opens with its problem instead. A **links block** is the ways in: a row of links to addresses on the page, the first the primary one; it writes nothing, unlike an actions block. **Lives** is a values by step block's third fixed view: a row for each of the item's own names, its values in the order written, each with the step that wrote it.
_Avoid_: page (a wiki kind), template, layout, widget, component (a block), panel for the detail (the detail is the panel; a view fills it; a **panel** block is one block under a heading), variable (an integration server's word for a name of a values by step block), diagram (a picture), iteration (a pass), excerpt (a window), editor, settings form (a form), dry run, validate (a direct call)

<a id="step-by-step"></a>
**Step by step**:
A view of a [values by step](#source-view) block (grilling of 2026-12-13, #2938, spec #2939). A row for each step in the order taken, folded, one open at a time, with a loop's passes as rows under it. Where the address names no step, knobas opens the first, or the first in `err` of an item that failed, without writing the address (#2978). Open, a step shows what was passed in, what came back and what it set in the item, and a panel beside it shows the item's values as that step left them. A loop's own writes, at its entries outside every pass, stand on its row, before its passes, between two or after them; the names it keeps (its list, the entry it stands at, its counter) stand in its own muted box, *The loop's own, set by the engine*, never among the item's values (#2947). A parameter that repeats the pass before, or came back as it was passed in, is drawn lighter. The adapter fixes a block to it with the block's `view`; the open step is in the address, under the state key the block's `pick` names, which knobas writes and reads nothing for.
_Avoid_: run view (a pipeline's [run](#run)), trace view

<a id="parameter"></a>
**Parameter**:
A value passed into one step or pass, or handed back by it (#2938). It belongs to that step alone and is never drawn as held after it or as gone. The item's own values are every other name of the block, save the names a loop keeps, which are the loop's own.
_Avoid_: local (a name one path sees, which may outlive a step)

<a id="expression"></a>
**Expression**:
What the model wrote to fill a [parameter](#parameter) or set a value, such as `count(//entry)`, drawn quietly beside the value (#2938).

<a id="read-cache"></a>
**Read cache**:
The app process's memory of [source views](#source-view) and of files' bytes (a README's image), keyed by what each stands at: a read at a whole commit sha is kept for the session and the same ask is answered from memory with no request to the source; anything else is read live. The adapter says which before the read. Bounded by bytes, least recently used out first; never written to the mirror's tables, and dropped with the built source it was read through when that source's address, configuration or credential changes (ADR-0032). A page's reads are also **held** between sessions in `sync.held_read`, beside the mirror and outside any backup: a page answers from what knobas last read, says from when, and reads the source behind it, so only a read never made waits (ADR-0042); and not every one of those: a view never read is drawn first from the mirror's record of the entity and of the entities under it, where the adapter can draw it (a pull request's overview; a repository's branches and its last commit), said to be as of the last sync. A compare's list of files between two branch names is held too, and its whole diff under the two commits it settled where it fits, so Compare without a clone draws a list read once at once, under the held line, and checks it behind (2026-11-13). Each open pull request's *Files* is held by the sync before anyone opens it, read after a run only when its merge base or head moved, so *Files changed* draws at once on its first open too; such a row is **speculative** until a page draws it, and leaves a full store first (2026-11-15).
_Avoid_: mirror (the database's copy, written by sync), store, snapshot

<a id="answer-cache"></a>
**Answer cache**:
The window's memory of the [mirror](#mirror)'s answers to a page's reads (`app/src/lib/ipc/answer-cache.ts`, 2026-11-12): the last answer to each read that is a function of the mirror and the settings, so a page drawn again, or opened for the first time once its reads were asked in the background (**warmed**: at start, the reads the last session made, and after a run, the ones it dropped), draws in the frame after the press. An answer goes the moment the mirror may have moved under it: a run that changed something drops what a source of its roles could change, and a write or a refresh drops everything (a ticket page's promotion only when it made the context; a visit keeps every read that never reads visits). Not the [read cache](#read-cache), which is the backend's memory of a source's views.
_Avoid_: read cache (the backend's, of source views), store, prefetch

<a id="held-ahead"></a>
**Held ahead**:
A section's page the shell opens hidden once the window is ready and the reader still, before its nav entry is pressed (`app/src/lib/tf/ahead.ts`, 2026-11-15): Tickets, Builds, Code, Monitors, Inbox and Docs, one at a time, each into a free room of *Pages kept open* behind every page held, so its first press shows a page already built. It is a kept page in every other way, reads what it draws and pauses while hidden; a page the reader leaves takes its room first.
_Avoid_: preloaded, prerendered, warmed (the [answer cache](#answer-cache) warms reads, not pages)

<a id="speed-targets"></a>
**Speed targets**:
What a page, a key and a scroll must do on the saved scale database in headless Chrome with the page's main thread slowed (Björn, 2026-11-14): a page usable within 100 ms of its press at CPU 1x, 200 ms at 4x and 300 ms at 6x, a key's rows drawn within 100, 200 and 200 ms, and at 6x a list scrolling with no visible stall. 6x stands for a slow work laptop and weighs as much as the other two. `just open-budget`, `just keys-budget` and `just frame-budget` hold all three (`testenv/perf/README.md`), and a pass that changes what the app draws runs them. A repository's and a pull request's inner pages are held at all three too (`just open-budget --inner`, since 2026-11-15), against the live forge or, on the Mac, a stand-in serving the scale estate's own repositories built again from its seed. The targets hold at every window size, full screen and at high DPI (since 2026-11-15): the budgets run 1440 x 868 at scale 1, and a 4K screen at 200 % and a 1440p screen at 125 % at 4x and 6x.
_Avoid_: performance budget (a budget is the file of lines that holds a target), fast enough

<a id="stored-card"></a>
**Stored card**:
Each ticket's card as the database keeps it beside the [mirror](#mirror) (migration `0075`, `sync.item_card`; since 2026-11-15, `0089`, with its title, its date, its key and title lowered, and its project): every field a [ticket board](#ticket-board) draws, filters and cuts by, under the key of the declarations it was read with, written with the ticket and filled at start for what was there before, and again after an installed adapter changes the declarations (#2774). A source is **whole** (`sync.card_whole`) when every ticket of it has its card under the key and none is under another; a board whose sources are all whole reads the cards and nothing else, and one with a source that is not reads the mirror as before, walking the payload of a ticket with no card. The same answer either way.
_Avoid_: card cache, ticket snapshot, tile (the retired dashboard piece)

<a id="stored-run"></a>
**Stored run**:
What Builds reads of a run, and a commit's own sha, as the database keeps them beside the [mirror](#mirror) (2026-11-15, migration `0088`, `sync.item_run`): a run's fifteen declared fields and a commit's declared sha, under the key of the declarations they were read with, written with the item and filled at start for what was there before. Builds' list, a pipeline's runs and a repository's Builds tab read a run's row where it has one and its payload where it has none, the same answer either way; a run's commit is found by the stored sha.
_Avoid_: run cache, build snapshot

<a id="stored-tree"></a>
**Stored tree**:
A branch's file list as the sync keeps it beside the [mirror](#mirror), for every branch of every repository (2026-11-14, migration `0085`): each directory once by its tree sha, as git keeps it, and each branch pointing at its root tree and the commit it was read at, so branches that share a directory share one copy. After each run the sync reads the branches whose head moved, only the directories it does not hold, behind a person's reads: default branches first, then pull requests' and the person's own, then the rest, a batch a run. A withdrawn branch drops its pointer in the sync's own transaction, and a directory no branch reaches goes. *Files* without a clone draws a branch's tree and *Go to file* from it at once where its pointer stands at the commit the page reads; a tree past 100,000 entries is not stored, and the page says so. A default branch's README is stored with it, its bytes by its blob sha (2026-11-15, migration `0090`), so a landing reads nothing from the forge. A clone still comes first ([ADR-0041](docs/adr/0041-knobas-reads-a-branchs-tree-at-its-checkout-and-fetches-its-tip-there.md)).
_Avoid_: file list cache, snapshot, held read (a page's read of the source, kept between sessions)

<a id="diff"></a>
**Diff**:
The line-by-line difference between two versions of a set of files, as a source view's diff block carries it: per file its path and old path, what happened to it, its line counts and its hunks. Parsed from the unified diff text a git server answers, or that is read at a checkout holding both commits (ADR-0036; only there can whitespace be ignored), by one parser every git adapter shares. At a checkout that text is written in knobas's own process, the bytes `git diff` prints, and by git itself where a setting of the repository's would change them (ADR-0043). Capped per file and per view; a file over the cap keeps its counts and says it was cut. A range's diff may be read as its **file list** first (each file's paths, change and counts, no lines; every file, with no per-view cap) and each file's lines as the reader reaches it, a page at a time: the files and lines are those of the whole read. At a clone the list's **names** come first of all (each file's paths, change and modes, no counts, 2026-11-14), drawn while the counts are read and filled in place. A pull request's diff also carries its **line threads** and may take new line comments.
_Avoid_: patch (the text before it is parsed), changeset, delta

<a id="rendered-comparison"></a>
**Rendered comparison**:
A file of a [diff](#diff) drawn by a renderer on both sides, before and after, in place of its lines: *Lines | Rendered* in its header wherever a renderer can draw both sides (an image, Markdown, a diagram, a PDF, a page, a command renderer's output), *Rendered* in the diff's band for every such file, remembered (ux26). It stands in the **stage**, whose height comes from the kind of renderer and never from what lands in it, so a side that is late moves nothing. Each side is the file's bytes at its end, read at the clone first.
_Avoid_: preview, visual diff (it marks no pixel), side-by-side (that is split, the lines' layout)

<a id="file-pipeline"></a>
**File pipeline**:
The ordered steps between a file's bytes and its renderer (base64 decode, gunzip, jq, XPath, pretty-print, …), each taking bytes or text and giving bytes or text. **XPath** is jq for XML (#2901): an XPath 1.0 expression, read by a port of the XML view's own query engine so it finds what the query field finds, hands on what it found, a line each, an element as its XML and anything else as its text; finding nothing fails the step. The XML view's query offers it as *Use as this file's pipeline*, as the JSON view offers jq. Run in the backend under a size cap and a timeout per step, and kept in the [read cache](#read-cache) by (sha, path, steps). In the viewer it is *Pipeline*, on the open file; in code `file_pipeline`, `PipeStep`, `PipeRun`. A **named pipeline** is one saved with a name and the renderer it ends in, by its name alone or as a default; a default per file pattern names it by id (so editing it changes every pattern that uses it), and *Open with ›* on any value, element, selection or file lists it (#2983); a default saved on a [loose file](#loose-file) is kept for the [adapter page](#adapter-page) it was saved on, its **scope**, and takes only that page's loose files, while one with no scope takes files and loose files alike; a **command step** is one of the person's own programs as a step, under ADR-0033. It also runs on a value of a file (a **value pipeline**, ADR-0059), and has the steps a value is often wrapped in: hex decode, inflate, URL decode, unescape XML or HTML, JSON string, JWT, read as a character set.
_Avoid_: pipeline alone in code or docs (a CI [pipeline](#pipeline)), filter (jq's word for one step), transform

<a id="folder-renderer"></a>
**Folder renderer**:
One of the person's own programs that takes a folder of a repository and makes a picture, text, Markdown, a page or a folder of files out of it, saved in Settings › Renderers and drawn on the Code page in the file's place (ADR-0044, 2026-11-16). It is given `{path}`, a copy of the folder knobas wrote at the commit shown (from the clone's objects, else the forge), and may write `{out}`; it never runs in the checkout. Which folders it takes is two glob lists: a file the folder holds, and the folder's name or path. What it drew is kept by the folder's content, so a revisit draws at once. In code `folder_render`, `FolderRenderer`.
_Avoid_: folder preview, folder plugin, renderer alone (a file's)

<a id="command"></a>
**Command** (*Run…*):
One of the person's own programs, saved in Settings › Commands, that is run once on a press on a file, a folder, the repository, a commit or a comparison, and whose output opens in a dialog (ADR-0060, 2026-11-24). It runs in the [checkout](#checkout) with no shell, as an [application](#application) does, and knobas waits for it and reads what it prints. It never stands in a file's place: a program that should is a renderer. What it is offered on is read from its placeholders. On a [generated folder](#generated-folder) it runs in the folder knobas kept, with its paths, and never in the checkout (2026-11-25). What it runs on is its target: a file, a folder, the repository, a commit, a comparison, files, or a generated file or folder (`OneOffTarget`, `made` and `made_files`). In code `oneoff`, `OneOff`.
_Avoid_: task, tool, action, script, linter (one use of it), renderer

<a id="finding"></a>
**Finding**:
A place in a file of the checkout that a [command](#command)'s output said something about, with a severity and a rule where the program wrote them. Read from the lines, never from a report format. *Problems* lists them.
_Avoid_: diagnostic, issue (a forge's), error (one severity)

<a id="pick"></a>
**Pick** (a folder's):
The [folder renderer](#folder-renderer) a person chose for one folder of one repository, kept for it (`render.folder_picks`, ux26): every place a folder's renderer is chosen writes it, and the folder gets it wherever it is drawn while that renderer is still saved and still takes the folder; else the first saved one that takes it. While several take a folder and none is picked, the Files tree's glyph asks which.
_Avoid_: default (a file pattern's renderer, Settings › Renderers), preference

<a id="generated-folder"></a>
**Generated folder**:
The files a [folder renderer](#folder-renderer) whose command holds `{outdir}` wrote in one run, kept by knobas as plain files under `<clones root>/knobas-rendered/` and drawn on the Code page in the real folder's place, each by the file renderers (ADR-0046, 2026-11-20). Links, `.git` folders and names Windows does not take are left out and said. Kept by the folder's content, a folder per run, never rewritten. In code `Made`, `folder_render::keep`, `folder_render::store`.
_Avoid_: output folder (the tool's own `{outdir}`, before it is kept), render cache, preview

<a id="generated-compare"></a>
**Generated compare**:
A [folder renderer](#folder-renderer) run on one folder at each side of a [diff](#diff), each side in a lane of its own, and what the two runs made compared: for a [generated folder](#generated-folder), only the generated files that differ (added, deleted or changed, sizes first, bytes only where sizes match), the rest counted; for a single output, its two drawings (ux26, ADR-0049). It stands in the diff's file list in place of the folder's real files while the band's *Rendered* is on (a renderer with a glob takes the folder; one with none only by its glyph), and only *Run* runs it. A folder with no changed file under it is never one. Where a side is the [working tree](#working-tree), a file that differs only in line endings is counted apart. In code `FolderCompare`, `folder_render_compare`, `MadeCompare`.
_Avoid_: folder diff (the real files' diff), rendered diff (a file's, a [rendered comparison](#rendered-comparison))

<a id="api-explorer"></a>
**API explorer**:
How an OpenAPI or Swagger file is drawn: a rail that lists its endpoints by tag, by path or by schema, a page for the one picked, and beside it a request a person can send. A spec is a file, so the explorer is its renderer, drawn wherever a file is (ux31, `docs/decisions/2026-11-22-an-api-spec-is-explored-sent-from-and-opened-in-a-client.md`). In code `oas` (`TfOpenApi`, `TfOas…`); a **rail**, a **place** (`get /pets`, `schemas/Pet`, `tags/pets`). Drawn small it is the **inline form** (`TfOasInline`): a Docs code block's *API*, a comparison's two sides.
_Avoid_: Swagger view, Try it out, API client

<a id="xml-view"></a>
**XML view**:
How an XML file is drawn as a document: its own lines in the explorers' pane, with folds, addresses and paths that open, values that can be looked at, and a query (`docs/decisions/2026-11-23-an-xml-file-is-read-as-a-document.md`). It is the default for every XML file. In code `xml` (`TfDocView`, `tf-xv-`); with the JSON view to come, the **document view**, in code and prose only.
_Avoid_: XML viewer, tree view, Checked

<a id="schema-explorer"></a>
**Schema explorer**:
How an XML Schema file is drawn: a rail that lists its elements as a tree, by element or by type, a page for the one picked, and beside it an XML example made from it. It reads the file with every file it reaches as one **schema set** (`docs/decisions/2026-11-23-an-xml-schema-is-explored-across-its-files-and-an-example-is-made-from-it.md`). In code `xsd` (`TfXsd…`, `tf-xsd-`).
_Avoid_: XSD viewer, schema browser, diagram

<a id="schema-set"></a>
**Schema set**:
An XML Schema file and every file it reaches by include, import, redefine and override, read as one model. Each file is found in a fixed order, and says how. In code `SchemaSet`.
_Avoid_: project, workspace, closure

<a id="not-found-here"></a>
**Not found here**:
What a file a schema names is when no step finds it. It is said in place, never fetched by itself.
_Avoid_: missing, unresolved, broken

<a id="outline"></a>
**Outline**:
A document read into columns of numbers, a row a node, in document order, in the document worker. What folds, what a query answers and where a value stands are rows of it. In code `XmlOutline`, `readXml`.
_Avoid_: DOM, tree, AST

<a id="value-viewer"></a>
**Value viewer**:
The file viewer opened on a part of a file (a value, an object or a list as its own JSON, an element with its children, a selection, a line, the whole file), with the pipeline bar on top. A **value pipeline** is a [file pipeline](#file-pipeline) whose first step, `Take`, takes the part out of the file (ADR-0059). What came out is drawn by the JSON, XML or text view with the same right-click, so a part of it opens one more viewer over it, its `Take` cutting from that output; the head says the **way down**, each level's part and chain, and `Esc` closes the top one only (#2983). A chain **kept** for a field applies to every field whose names end the same way, in the files its pattern takes, and opens on a press. A person **looks at** a value.
_Avoid_: decoder, inspector, preview

<a id="loose-file"></a>
**Loose file**:
A file in no repository: bytes a [source](#source) hands over on a press, with a name, its content type and its size where they are known, and the item or [adapter page](#adapter-page) address it belongs to. An integration server's message is one. A [source view](#source-view) names it by a key its adapter owns and never carries its bytes, so a page's held read keeps none of its content. It opens in the file viewer with *Render as*, the [file pipeline](#file-pipeline), and the [commands](#command) that read stdin. It is read whole or not at all. One may name the loose file it follows, and then offers *Compare with before*, which compares what the same chain gives for both. A **file list** is the block that lists loose files beside the viewer, with the picked one in the address. Decided in the grilling of 2026-12-10 (#2759). A loose file that is text may be edited in a form field, as its raw bytes in a character set the reader picks, and sent back by a [direct write](#direct-write), so the edit rests nowhere: an integration server's process recovered with a changed message is one (grilling of 2026-12-10, #2836).
_Avoid_: blob, attachment (a ticket's), artifact (a run's), message (an integration server's word)

<a id="zen-mode"></a>
**Zen mode**:
A file on the Code page shown alone, the repository's crumbs, header, tabs and tree hidden, for a renderer that wants the room (Markdown, PDF, JAR, an image, an API spec, an XML file, a diagram, a page). `Z` or the file header's *Zen*; `Esc` leaves it. A way of reading, never a setting (ux31, `app/src/lib/tf/zen.svelte.ts`).
_Avoid_: full screen, focus mode, fill the window

<a id="pipeline"></a>
**Pipeline**:
What a CI source runs: TeamCity's build configuration, a GitLab pipeline, a Jenkins job. The Builds view is drawn over pipelines and their [runs](#run); the source's own word appears once, in the view's header (ADR-0022).
_Avoid_: build configuration (TeamCity's word), job (a [job](#job))

<a id="run"></a>
**Run**:
One execution of a [pipeline](#pipeline): TeamCity's build, a GitLab pipeline run, a Jenkins build. It has a number, a state, a branch and commit, steps, a log, tests and artifacts (ADR-0022). A [command](#command)'s run is one start of it on one thing; in prose that holds both, *a command's run* and *a build's run*.
_Avoid_: build (TeamCity's word; also the Builds view), execution

<a id="unread-run"></a>
**Unread run**:
A [run](#run) with no mark that reads it, counted in one of five **bubbles** by its state: blue running, green passed, yellow passed with warnings, red failed, grey cancelled (and any end its source gives no colour). A queued run is in none. A run's **mark**, one per run and local only, is got by **opening** its page or by a press (**marked**: *Mark as read*, *Mark all as read*, the Inbox's *Done* on a failed build). A mark taken while the run ran takes only its blue. Green, yellow and grey count the runs that ended after **the instant**, when Builds was last left in this machine's clock, and stay drawn while Builds is in front; *Mark all as read* moves a scope's instant (ADR-0063).
_Avoid_: new run, unseen, notification; *read* for a run only scrolled past

<a id="unread-item"></a>
**Unread item**:
A live item of an [adapter page](#adapter-page)'s kind whose state chip draws a tone the kind says can be read, with no mark. Its **mark** is local only, got by opening the item's address or by *Mark … as read*, and holds for the state and the finished instant the reader saw, so an item that fails anew is unread again (ADR-0073). The rail's count of such a tone and the nav's count the unread items, from the [mirror](#mirror).
_Avoid_: new item (but for the *New* pill), unseen, acknowledged

<a id="checks"></a>
**Checks**:
Whether the commit a pull request, branch or commit stands at is green, from two places drawn apart. The source's own **commit statuses** are a live block of the [source view](#source-view)'s *Overview*. The **builds of a commit** are the [mirror](#mirror)'s: build rows whose declared revision is the sha the code row declares, drawn by the shell as the detail's *Builds* line. Both are drawn failing first, and neither draws anything where nothing reported.
_Avoid_: CI status, pipeline (what runs, not whether a commit is green), check run (GitHub's)

<a id="line-thread"></a>
**Line thread**:
The review conversation on one line of a [diff](#diff), oldest first, on the old or the new side, drawn under its line. One whose line is no longer in the diff is **outdated** and drawn apart at the end of its file; one on a file the diff no longer holds is kept at the end of the diff. A comment the reader wrote and has not sent with a review is **pending**, kept by the shell until a review carries it or the reader discards it, never the mirror's.
_Avoid_: inline comment, annotation, draft review (Gitea's server-side draft)

<a id="unclaimed-write"></a>
**Unclaimed write**:
Something a source made because knobas asked, that knobas has no record of. It happens in one window: a [pending write](#pending-write) withdrawn while in flight, where the source takes the write and the row has already settled as withdrawn. It matters for `create_ticket` and `create_page`: the artefact is at the source and nothing links it to what asked for it. Knobas cannot warn before the fact and says so afterwards, with an *unclaimed* line in the activity log against the container the write was made under, carrying the source's own id for what it made where the source named one. Deleting the artefact is a person's job at the source (ADR-0012).
_Avoid_: orphan, leaked write, ghost ticket

<a id="inbox"></a>
**Inbox**:
The single actionable stream, with actions and snooze: mentions, review requests, failed builds, assignments, credential expiry, [alerts](#alert), and failed sign-ins. A failed sign-in is raised once per episode, the run of consecutive failing verdicts for a source whose [credential health](#credential-health) says the sign-in fails until somebody acts; any other verdict ends the episode and the item.
_Avoid_: notifications, feed

<a id="desktop-notification"></a>
**Desktop notification**:
What the operating system shows for one new [inbox](#inbox) item, when that item's category is switched on and the window is not focused; clicking it opens the item. Per category, all off until somebody says otherwise, once per item, and one rule for every category (`addressOf`). An [alert](#alert) is keyed `alert:<monitor>`, so a monitor that flaps is announced once a session. Nothing that is not an inbox item is ever notified. Always spelled in full.
_Avoid_: notification (bare), alert, toast (the in-window message)

## Time

<a id="timer-target"></a>
**Timer target**:
The one entity (ticket, page, note, repo, asset) or ad-hoc label a running timer is attributed to, and what a [block](#block) records. A [context](#context) is never a target: it is a set, and time on a set has nowhere to go.
_Avoid_: timer context, context

<a id="block"></a>
**Block**:
A knobas-owned stretch of time with a start, an end and a [timer target](#timer-target), the unit everything about time is built from. **Manual** when the timer made it, **passive** when attribution recorded what was open. Blocks stay local; none is written to a source, and a passive block is never logged without a person saying so. A block remembers which [worklog](#worklog) it was logged into and which [context](#context) the timer was started in.
_Avoid_: interval (a worklog's editable span), entry, session

<a id="worklog"></a>
**Worklog**:
The Jira record that one or more [blocks](#block) become when logged, a [write-back](#write-back) through the write queue with a local copy. Sending it changes nothing about the blocks; withdrawing its queued write unlogs them again. A worklog Jira has answered for is not withdrawable that way. At-least-once like every write (ADR-0012).
_Avoid_: time entry, logged time (the timesheet's column)

<a id="digest"></a>
**Digest**:
The standup's generated lists, drawn from the [mirror](#mirror) and the activity stream for the configured usernames, every line linking to its item. *Yesterday* is the newest day before today with any of your activity, at most seven days back; *today* adds the running timer's [target](#timer-target); *blockers* are your items whose status their source declares blocked-like plus those a confirmed link marks blocked by; *infrastructure* is every monitor [alert](#alert) open since the start of the last working day, and is not mine only. The first three are mine only: the source's own attribution (on Jira the assignee), the writes made through knobas, and the local [worklog](#worklog) copy.
_Avoid_: report, summary, standup (the whole flow)

<a id="standup-protocol"></a>
**Standup protocol**:
A [note](#note), one per date, holding attendees, per-person notes and action items. *Publish* creates a Confluence page from it under a configured parent and links note and page; the note stays the editable original. One page per date: a redelivery knobas cannot see is refused by Confluence's per-space title uniqueness rather than duplicated.
_Avoid_: minutes, protocol page (the published copy)

<a id="timesheet"></a>
**Timesheet**:
The week under the day strip, Monday to Sunday with empty weekends collapsed: a row per [timer target](#timer-target) plus one for focused time no [block](#block) covers, and per day the time **tracked** (manual blocks), **offered** (passive ones, beside tracked and never inside it), **logged** ([worklogs](#worklog) pending or sent) and **unlogged**. A worklog waiting on a person shows as **held**. Minute granularity and no rounding: knobas never invents a rounding policy your Jira may not have. *Log all* makes one worklog per day and ticket from that day's unlogged manual blocks and never touches a passive or label one.
_Avoid_: report, timecard, week view

<a id="passive-attribution"></a>
**Passive attribution**:
The opt-in recording of which entity was in the foreground (the open detail, else the asset in the [Tree](#tree)'s pane, else the chosen [job](#job)'s page at home, else nothing) while the window is focused, as passive [blocks](#block) derived from [observations](#observation). A gap stays a gap until a person assigns it; nothing recorded this way reaches a source on its own. Browsing the Tree with nothing selected is a gap. Observations are kept a month.
_Avoid_: automatic tracking, activity tracking (the activity stream's word)

<a id="observation"></a>
**Observation**:
One heartbeat's record of what was in the foreground at a single instant, an entity or nothing, written only while [passive attribution](#passive-attribution) is on. It says nothing about what was open in between, which is why a passive [block](#block) is derived from a run of observations and never from one.
_Avoid_: beat (the heartbeat's tick, which survives as code shorthand; the reader is shown only *observation*)

<a id="observation-horizon"></a>
**Observation horizon**:
The instant before which knobas has thrown its [observations](#observation) away: a fact about what was swept, so a profile nothing has been swept from has no horizon. A day past it is **absent, not zero**, and the day review and the timesheet say so.
_Avoid_: retention cutoff, thirty days ago (the horizon is only what a sweep took)

## Estate

<a id="estate"></a>
**Estate**:
Everything the Assets view holds: the tree of [assets](#asset), their [routes](#route) and the [monitors](#monitor) attached to them. Built by hand and by seed, and it is the real test infrastructure (the development notebook, its VM and Docker engine, and the containers on it), never a fictional one.
_Avoid_: inventory, topology, infrastructure (what the estate models)

<a id="asset"></a>
**Asset**:
A knobas-owned entity (a server, a container, a service, a database, a runtime) with a type, typed and custom properties, and a place in the estate's tree. Its place is its **parent**, a field of its own and never a [link](#link): the tree is structure, relations are links (ADR-0014). Never a mirrored [item](#item): an accepted [import](#import) makes an asset carrying an origin line, after which no sync overwrites what a person edited.
_Avoid_: resource, node, host (one type of asset)

<a id="import"></a>
**Import**:
Loading assets from outside, an estate file or the file an [importer](#importer) produced, with a preview of what is already in the tree and what is new. What it makes are ordinary assets with an origin line.
_Avoid_: sync (the mirror's word), seed (what the test environment does to a source)

<a id="importer"></a>
**Importer**:
A producer of an estate file from a live system (hcloud, a Docker host), offered by the [Import](#import)'s chooser and applied by the same Import. Not a [source](#source) (ADR-0015): it mirrors nothing and appears nowhere sources do, and its credential lives under the `importer:` keychain namespace. **Producer** is the wider word the code and wire carry: every importer is a producer, and the estate file picked off the disk is the one producer that is not an importer. Its witness is the real system: what it produces previews as *already in the tree*.
_Avoid_: import adapter, asset adapter, asset source, connector

<a id="origin-key"></a>
**Origin key**:
The property an [importer](#importer) sets that names the thing it read in the system's own terms (`hcloud_id` for a server; the docker context plus the container name for a container, since a container's id changes on every recreate), which the [Import](#import) matches on when the file's id is not one the tree holds. Every part of a key is a property, including one that repeats a column. The second matching rule beside the id, and the only one.
_Avoid_: external id, foreign key, source id (a [source](#source)'s)

<a id="depends-on-this"></a>
**Depends on this**:
What breaks if an [asset](#asset) goes down: its descendants, and every asset linked to it by `depends-on` or `runs-on`, transitively over both, read from the link's `to` end. The panel in the asset pane that answers *blast radius*. Routes whose target is the asset or anything in its answer break too and are not counted: those not already in the pane's *Reachable via* are listed beneath as *other routes that would break*, and a line says the rest would.
_Avoid_: blast radius (the question, not the panel), dependents, impact, downstream

<a id="route"></a>
**Route**:
A knobas-owned entity an [asset](#asset) exposes: a URL or endpoint, with or without a target asset. An asset is *reachable via* the routes whose target is anywhere on its own containment path: on it, on something that holds it, or on something it holds.
_Avoid_: URL (a route's property), ingress, endpoint (bare)

<a id="monitor"></a>
**Monitor**:
A mirrored [item](#item) of the Uptime Kuma [source](#source), kind `monitor`: one check as Uptime Kuma defines it, with its current state. Attached to an [asset](#asset) by a `monitored-by` [link](#link); never an asset, never created or edited in the mirror by hand. A **monitor name** kept on an asset is the Uptime Kuma name a monitor will answer to; an import records one, so does *Create monitor for this asset*, and every poll resolves whatever names the mirror can now answer to. A monitor created from knobas addresses the source itself, `<source>:monitors`.
_Avoid_: check (one heartbeat of a monitor), probe, healthcheck

<a id="sample"></a>
**Sample**:
One reading of one [monitor](#monitor) at one poll: its state, its response time and when it was taken, appended by the sync engine. A run writes a sample only when the state differs from the monitor's last sample or the last one is a minute old, so every state transition is sampled and the response-time history is at most one point a minute. Knobas-owned, in the backup and never in a [share export](#share-export), swept by a retention setting defaulting to ninety days. **warn** is derived at sample time from the global response-time threshold, so a threshold changed later never redraws what is recorded.
_Avoid_: heartbeat (Uptime Kuma's word, and the app's own beat), datapoint, metric

<a id="alert"></a>
**Alert**:
A [monitor](#monitor)'s transition to down or warn, open until the monitor returns to up; at most one open per monitor. A [sample](#sample) reading `pending` or `maintenance` neither opens nor closes one. Every open alert shows in Monitors, in the Tree and in the launcher's *Open alerts on my jobs* list; it reaches the [inbox](#inbox) only when some unarchived [context](#context) holds the affected asset, directly or through an ancestor, and never while its monitor is hidden on [Monitors](#monitors). **Ack** is knobas-local and clears the inbox item while the alert stays open; the inbox is the only surface an ack clears. It can be taken back: the alert asks again, in the inbox too.
_Avoid_: incident, notification (bare), problem (the rolled-up count on a closed branch)

## Export

<a id="backup-export"></a>
**Backup export**:
Everything knobas owns, notes included; the mirror is excluded, since it re-syncs.

<a id="share-export"></a>
**Share export**:
A curated export in the backup's own format restricted to tables, named `knobas-share-<stamp>.knobas` so retention never deletes it, read by the ordinary restore. Parts: links, assets, contexts, [source](#source) configurations, smart lists with the [favourites](#favourite) and [keys](#key), ticket views, link sets and [state colours](#state-colours) on by default; notes and time (the timer, [blocks](#block) and [worklogs](#worklog)) off. A part whose table is empty is sent off rather than hidden. Because `pg_dump` restricts by table and never by row, the time settings cannot cross and the whole address book of entity rows does. No credential is ever in an archive, so a restored source lands as *missing secret* and at no position, since no archive carries the [mirror](#mirror). Saved queries cross exactly as written. It never carries a [command](#command).

## Surfaces

<a id="adapter-page"></a>
**Adapter page**:
The surface of a custom [role](#role), which its [adapter](#adapter) composes and knobas draws: a section of the nav with addresses of its own, one page per custom role, shared by every [source](#source) that fills the role. Each address on it is answered as a [source view](#source-view), so it is made of the same blocks as an item's detail, and the theme, the keys, the dialogs and the write queue are knobas's on every one. An address is the page, the source, a path the adapter owns and the **view state**: what the reader set on it (the open tab, pills, search, what is picked), under state keys the adapter names for the page in its descriptor, which knobas keeps in the address and hands to every read, so Back, a reload and a copied address restore the screen, and the adapter keeps nothing of the reader's between two reads. An address read before draws its last answer at once, under the held line, and reads the source behind it (ADR-0042). A [kind](#kind) may declare the address its items open at, and such an item opens there from anywhere in knobas. While it is shown it is [watched](#watch). Its nav entry may carry two counts of the items in a state that asks for attention, those waiting for the reader in amber (`warn`) and those failed in red (`err`), which the reader switches off per source. Decided in the grilling of 2026-11-30 (ADR-0066), built in spec #2719.
_Avoid_: plugin page, custom page, dashboard, component (a block), layout tree, frame (a sandboxed one, which ADR-0029 rejects)

<a id="site"></a>
**Site**:
A [source](#source)'s own website shown inside knobas: a native web view under the top bar, one per source, on a page at `#/site/<source id>`, offered once *Open its pages inside knobas* is on for the source. It can reach nothing of knobas, and knobas reads nothing of it but its address and its title. Going to another knobas page hides it and keeps its page alive; closing it is the bar's × or ⌘W, and asks first when the page holds unsaved changes. `Esc` is the site's, and a second `Esc` within half a second goes to the page knobas holds for where the site stands, else for the item it was opened at, never to what opened the site (ADR-0050; #2559).
_Avoid_: browser, tab, web view (the mechanism), embed (a page's own HTML in a frame), room (retired)

<a id="site-session"></a>
**Site session**:
What a [site](#site) keeps on this computer between runs: its cookies, storage and cache, one store per source, apart from knobas's own page and from every other source's. The person signs in there, on the site's own page; no [credential](#credential-health) of knobas's is sent to it. Not in a backup or a share export, removed with its source or by *Forget…*.
_Avoid_: profile (the demo or the real knobas), login (knobas's own to a source), cookie jar

<a id="allowed-address"></a>
**Allowed address**:
An origin a [site](#site) may show besides its source's own: a sign-in host the person said yes to when the site was sent there, or a second address of the same system. Per source, listed in Settings, never taken from a mirrored record. An address outside the list opens the browser. On a password manager's site it is also the only origin besides the source's own that anything may load from, unless the page on top is on an allowed origin, which loads as in a browser (ADR-0050, ux30).
_Avoid_: whitelist, trusted site, base URL (the source's own, which is always allowed)

<a id="web-sign-in"></a>
**Web sign-in**:
A username and password saved for a [site](#site), kept in its source's keychain item beside the credential and typed into the site's own sign-in form: on *Fill sign-in*, and by itself once a page loads where the adapter says its sign-in form is. Only on the source's own origin, with "remember me" ticked; never a one-time code, never a provider's page. Settings shows the username alone (ADR-0050, ux29).
_Avoid_: account (Uptime Kuma's second API credential), saved password (says where, not what), auto-login

<a id="link-handoff"></a>
**Link handoff**:
Opening matching external URLs for an opted-in [source](#source) directly in knobas through the Firefox Native Messaging host (`dev.knobas.desktop`), and any mirrored item's URL through the OS `knobas://open?url=...` scheme, which someone asks for explicitly. Configured per source in Settings › Sources as *Open matching links in knobas*, defaulting to *Known items only* (`known_items`, mirrored items resolved through `resolve_url` and declared `UrlForm` patterns) with an optional *Whole source* (`whole_source`) mode that routes non-item URLs to the source's [site](#site) when *Open its pages inside knobas* is on. Every *Open in browser* action in knobas records a short-lived one-shot bypass in memory so Firefox lets that navigation load normally without looping back into knobas (ADR-0061). The Firefox side is the *knobas link handoff* extension in `extension/firefox/`, whose toolbar button pauses it.
_Avoid_: URL interceptor, redirector, protocol proxy

<a id="update"></a>
**Update**:
A newer knobas than the one running, offered on Settings › Updates and marked by a dot on the Settings cog. knobas
finds it in its own GitHub releases, downloads it on a press, checks it against its own signing keys, backs up, and
restarts into it through the ordinary quit. Never an older version (ADR-0052).
_Avoid_: upgrade, patch, auto-update (nothing installs unasked), adapter update (an [external adapter](#external-adapter)'s)

<a id="channel"></a>
**Channel**:
Which versions knobas offers as an [update](#update): *Releases*, the finished ones and the default, or *Pre-release
builds*, the newest published release or pre-release, whichever is newer. A choice of the installed copy, kept in a
file beside the profile, not in a backup.
_Avoid_: track, ring, beta, nightly

<a id="pre-release-build"></a>
**Pre-release build**:
A version published on GitHub as a pre-release, tagged `vX.Y.Z-<word><number>` (`v3.2.9-ux28`), older than the release
`X.Y.Z` it leads to. Björn's word for it. *Build* alone stays a CI source's.
_Avoid_: beta, nightly, build (a [run](#run))

<a id="launcher"></a>
**Launcher**:
The ⌘K box; one search over everything, under 100 ms. Its text search, and every full-text read of the [mirror](#mirror), runs under PostgreSQL's `english` configuration with no `unaccent`, on purpose and with named gaps (ADR-0030). A word's first characters, one to three letters or digits still being typed, are answered by names, under *Titles* and *Everything* alike: the rows a word of whose title or key begins with them, those whose name begins with them first (a title past its stop words, the text after a title's last `/`, a ticket's key, a pull request's number, the key cell), then the newest, a row a kind at a time until the page is full. A stop word answers as any other start (`s`, `in`, `the`). A business key's value, written last in a title after ` · ` as `name: value` pairs (`trace_id: <uuid>, extOrderId: ORD-2024-0001`), a comma ending a value only before the next pair, is one word whatever its shape, in the names, the words and the picker alike: it is found pasted, typed whole or by any start, and a piece inside it finds nothing (2026-12-17 and 2026-12-18, ADR-0070, ADR-0072). Such an answer counts no match, so its totals are the rows it holds. Under *Everything* the text is asked too where no name holds the characters, and for two or three characters where the names are few, filling no kind's ten rows and not the page: its rows follow the names in the room they leave. The ranking by words alone begins at the fourth character, at a finished word and at anything that is not all letters and digits (2026-11-15 and 2026-11-16, `docs/decisions/2026-11-15-one-letter-is-answered-by-names.md`, `docs/decisions/2026-11-16-two-letters-by-names-and-keys-wait-for-their-answer.md`), and holds while 2,000 rows or fewer hold the query. A query more rows hold is answered by the rows it names, ranked among themselves (the newest of them where it names more than 2,000 too), and under *Everything*, where they leave a kind room, by that kind's newest rows whose text holds it, not ranked; its totals are the rows it holds. At every length the page is dealt a row a kind at a time: every kind's first row, then every kind's second (2026-11-16, `docs/decisions/2026-11-16-a-word-many-rows-hold.md`). Between a key and its answer the list is what it was, the board or the answer before. A wait is said once it has lasted 400 ms: the rows kept are dimmed, and a list that drew nothing says what it waits for. Enter, the arrows, Tab and an action's chord pressed meanwhile wait for the answer and act on it. Beside PostgreSQL's words, every name is also read in memory by a picker, from two typed letters (2026-11-19, ADR-0045, `docs/decisions/2026-11-19-names-are-found-as-a-picker-finds-them.md`): a name that holds every typed word in one piece, in any order, is found by its parts (`proxy` finds `ADProxy`, `mapping service` finds `abcMappingService`), and from four letters one that holds the letters in order as an abbreviation does (`mapsvc`), with one typo where nothing else answered. These names join PostgreSQL's answer without moving a row of it, the loose ones last in their kind, and the matched letters are marked. `'word` is one piece, `^word` a name's start, `word$` its end, `!word` and `-word` leave a name out; a ticket's key is never read loosely. A ticket's key typed with a space or none (`pay 123`, `pay123`, `pay_123`, `pay.123`, any case) is read as the key (`PAY-123`) where the mirror's tickets are numbered under that project, so `top 10` stays two words unless TOP is one: the key is asked beside the words, its rows lead each kind and the tickets come first, the words' answer follows, and a part of the number lists the keys it begins. The Docs search and the Tickets view's and boards' filters read it too, a ticket view's text is counted so, the Tickets view marks the key whole, and the first key typed after a start is read (2026-11-20, `docs/decisions/2026-11-20-a-key-typed-with-a-space-is-the-key.md`). Under *Everything* a typed word is also read against the words the mirror holds (`sync.word`): one nobody wrote is asked again as the nearest written word, or two written words side by side, where the text found nothing; one somebody wrote also asks for the longer words it is part of, whose rows follow the text's. The Docs search reads the same way, kept to pages, and Code's repository filter and Docs' spaces filter rank what they hold by the same rules (`fuzzy_rank`), one to three letters kept anywhere in a row. Under *Everything* a repository is also found by its files' names and text ([files index](#files-index), ADR-0050): a typed word of four letters and more is read as the start of an identifier's part (`adproxy` and `proxy` find `ADProxyServer`), one of three letters as a whole word. A row found by its text and not by its name says where under its title, in one evidence line (the place, then the passage with the words marked, or a file's name and line), and opens there. Settings › Search says what *Everything* matches beyond names and keys, and names the kinds each source keeps out of search (#3051). An item of a kind its adapter declares not searchable is found by nothing here (see [Kind](#kind)).
_Avoid_: command palette, spotlight

<a id="files-index"></a>
**Files index**:
The names and the text of every mirrored repository's files, at its default branch's head, in a tantivy index in the profile (`<profile>/files-1/`, `knobas-files`, ADR-0050), read after each sync from a checkout on this machine where one holds the file, else from the forge. PostgreSQL keeps what it stands at (`sync.code_repo`, `sync.code_file`); bring-up compares the two. A backup does not carry it, as it carries nothing of `sync`: the next syncs read it again. What it keeps of file text is bounded in Settings › Search.
_Avoid_: code search, grep

<a id="text-search"></a>
**Text search**:
A repository's Files tab searching the text of its files, every line holding the words typed or a pattern, in the tree the tab shows: the branch's commit in a clone on this computer, the working tree as git lists it, or, where no clone holds the default branch, the [files index](#files-index)'s copy of it, which the answer names. Words typed apart match in the order typed on one line with anything between (`xy room` finds `xy_room` and `xyRoom`), a `"`-quoted phrase as typed (ADR-0062, amended 2026-11-27). Smart case unless *Aa*; *.\** for a pattern. *Files | Text* in the tree's search box, `Mod+Shift+F`, and *Search in repository* on selected code in a file or a diff (ADR-0062). Not the launcher's search, which finds a repository by its files and never a line in one branch.
_Avoid_: grep, code search, find in files (*Find in file* is ⌘F in one file)

<a id="all-pipelines"></a>
**All pipelines**:
Builds' first rail row and its widest [scope](#run-scope): every pipeline's [runs](#run), newest first, at `#/builds/recent`. A bare Builds opens on it the first time in a session; the launcher says *Builds › All pipelines* (spec #2566).
_Avoid_: Recent (the view it replaced, still the code's word: `TfRecent`, `RECENT_HASH`), all builds, home

<a id="run-scope"></a>
**Run scope**:
Whose [runs](#run) Builds' table lists: the row the rail has selected, drawn as its pill and named by the header. [All pipelines](#all-pipelines), a **folder** (a project by source, or a repository; its pipelines whatever the rail's chips keep, `#/builds/folder/…`), or one [pipeline](#pipeline) on its own page. The rail's tools narrow the rail and never the scope; the filter bar narrows the runs listed in it. *Mark all as read* marks what the scope lists (spec #2566).
_Avoid_: view, filter (the bar's), selection (alone)

<a id="section-s-place"></a>
**Section's place**:
The last address a reader stood on in a section of the nav, however deep (a Docs page or space, a ticket, a pull request at its tab, a run at its tab, a marked monitor, a link set, a source's page in Settings): where the section's nav entry, the gear or `⌘,` comes back to from another section, as the kept page that was left (2026-11-13, `docs/decisions/2026-11-13-a-nav-entry-comes-back-to-where-you-were.md`). Pressed inside the section, the entry goes to the section's own page as it was left instead (its tab, saved view, pipeline or search). Not a card row's narrowing and not home. A launcher row naming a section opens the section's own page, not its place.
_Avoid_: last page, history (Back steps through history; a place is one per section)

<a id="docs-home"></a>
**Docs' home**:
Where Docs opens when nothing in it is chosen: a space's own page or one page, or, with none chosen, Docs' own page (`#/docs`). The Docs entry's first press, the entry pressed inside Docs and the launcher's *Docs* row go there; a [section's place](#section-s-place) in Docs still wins on a return. Set from a space's or a page's right-click menu (*Open Docs here*) or Settings › Docs; one the mirror lost opens `#/docs` (2026-11-17, `docs/decisions/2026-11-17-where-docs-opens-and-the-spaces-it-hides.md`). Knobas-local, a `knobas.setting` row.
_Avoid_: start page, default page (`#/docs` is Docs' own page, which the crumb leads to)

<a id="hidden-space"></a>
**Hidden space**:
A Docs space taken off Docs' browsing: no tree in the rail's list, no tile on Docs' own page, last in the Space picker, and a row of the fold at the end of each list. Search still finds its pages, a link into it opens, and the sync keeps mirroring it. Knobas-local, a `knobas.setting` row a space; a backup carries it and a share export does not.

<a id="coverage"></a>
**Coverage**:
Per query, which sources could answer a filter and which have nothing it can match, measured on the corpus each source contributed and never on what matched. A source that answered and found nobody says something different from one whose items never name a person.
_Avoid_: capability (a static claim on the descriptor; this is a measured one about a corpus), support

<a id="room"></a>
**Room**:
Retired; the app no longer draws one. The hub view a switcher entry opened. The [job](#job) is the working view of one ticket, a [ticket view](#ticket-view) lists tickets, and a [link set](#link-set) gathers what belongs together. Do not use the word for any of these.
_Avoid_: dashboard

<a id="tile"></a>
**Tile**:
Retired; the app no longer draws one. Its successors are the section rows on a [ticket page](#ticket-page)'s card and the views they open. What a tile drew survives as read orders: the **attention** order (settled [tones](#tone) not drawn, the rest loudest first, newest first) and **latest per parent** (only the newest row of each declared [parent](#parent)), both over the [mirror](#mirror) in SQL.
_Avoid_: card, widget, panel (as the name)

<a id="ticket-board"></a>
**Ticket board**:
A ticket view's tickets in columns, each column holding the statuses the view puts on it, optionally split into lanes. Inside the Tickets view its layout toggle says just *Board*, because the view qualifies it (ADR-0024). A card is moved by dragging it to a column, which lights where it can go; a column of several statuses asks which.
_Avoid_: kanban, board (alone, outside the Tickets view)

<a id="mini-board"></a>
**Mini board**:
Retired; the app no longer draws one. The Tickets tile's status-grouped rendering inside a [room](#room), replaced by the [ticket board](#ticket-board). "Board" never stands alone: launcher board, assets board, ticket board, Jira board (ADR-0009).
_Avoid_: kanban, board (unqualified)

<a id="maximised-tile"></a>
**Maximised tile**:
Retired; the app no longer draws one. A gesture that made one [tile](#tile) fill a [room](#room)'s grid.

<a id="tree"></a>
**Tree**:
The Assets view, at `#/assets` and `#/asset/<id>`, the top bar's *Assets* after Monitors (Björn, 2026-11-19); a row, an alert or a search opens it at an asset too, and that page's breadcrumb leads to `#/assets`. It draws the [estate](#estate) as Miller columns, one column per level. Its fixed pane offers *Create monitor for this asset* where a configured [source](#source) offers the op, and shows no control at all where none does. It has no sibling tab.
_Avoid_: board, assets board, columns view

<a id="spine"></a>
**Spine**:
A column of the [Tree](#tree) collapsed to a 30px strip, labelled with the [asset](#asset) of the reader's own path that runs through it, re-expanded by clicking it. What collapses is decided by the width left beside the fixed pane, never by depth.
_Avoid_: breadcrumb (a line of names), rail, collapsed column (as a name)

<a id="wire"></a>
**Wire**:
A line the [Tree](#tree)'s pane draws from a [route](#route)'s row to the asset at the route's far end: the target for a route the asset exposes, the exposer for one it is reachable via. It lands on that asset's row or on the [spine](#spine) hiding its column, dashed when the far end is reached through something rather than pointed at. A far end no open column lists draws nothing, and one with a column or a [spine](#spine) drawn after it is its landing dot alone, since a line to it would cross that column's labels (2026-11-19).
_Avoid_: edge, arrow, connector, link (knobas' relation between entities)

<a id="monitors"></a>
**Monitors**:
A section of its own at `#/monitors`, with two tabs. *Monitors* lists every mirrored [monitor](#monitor) as one row (state, type, what it watches, a 24-hour bar from the [samples](#sample), last check, uptime ratios, certificate days, attached assets, a link to Uptime Kuma), one chip per state above it, and one card per open [alert](#alert). The bar's segment is half an hour, reading as the worst state sampled in it; a half hour with no sample is a **gap**, meaning knobas was not watching. A row pressed opens the monitor beside the roster (`#/monitors/at/<id>`), where its actions are: *Pause* or *Resume* only when its source has an [account](#account) (the button says *queued*, the write goes through the queue, and the [refresh](#refresh) after it lands catches the row up), *Hide*, and *Link an asset…* and *New asset for it…*, which draw its `monitored-by` link to an asset picked in the estate or made for it at the estate's top. A **hidden** monitor leaves the roster for the rows drawn after it under one line (*N hidden monitors*), all of them, nothing folded; every filter and scope applies to it as to the roster, and there the row is dimmed, its state drawn in no tone and no *Ack*, and its open monitor offers *Unhide*. Its [alerts](#alert) reach no [inbox](#inbox), so it raises no [desktop notification](#desktop-notification). Knobas-local and not a [write-back](#write-back): Uptime Kuma goes on checking it, and its alert still opens and closes. *Assets nothing watches* (`#/monitors/unmonitored`) is a roster of every [asset](#asset) with no confirmed `monitored-by` link, a statement about attachment and not attention.
_Avoid_: uptime page, status page (Uptime Kuma's own published page), dashboard, health tab

<a id="type-convention"></a>
**Type convention**:
The child [asset](#asset) types the built-in table records as usually held inside one (`AssetType::suggests`), drawn by the create dialog as *usual here* and by nothing else. An ordering, never a filter: the dialog offers every type and `assets::create` accepts any type under any parent. Not a *suggestion*, which is a machine-proposed [link](#link). The conventions answer to the real estate in `testenv/estate.json`.
_Avoid_: suggestion (a link), rule, constraint, allowed types

<a id="tidewater"></a>
**Tidewater**:
The fictional company whose dataset seeds demos, fixtures and the test environment.
