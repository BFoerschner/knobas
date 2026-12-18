// Generated from the Rust types by ts-rs; do not edit. Regenerate with `cargo test -p knobas-app --lib ipc_mirror` (crates/knobas-app/src/ipc_mirror.rs).
import type { SecretText } from "./passwords";
import type { BuildParameter, Markup, ReviewSide, Trigger, WriteState } from "./sources";

/**
 * One input of a [`ViewAction`]'s dialog. The reader's answer reaches the
 * shell's payload table as text under `name`.
 */
export type ActionField = { 
/**
 * The key the value is handed on under, in the op's own words
 * (`"style"`, `"delete_branch"`). Unique within one action.
 */
name: string, 
/**
 * The field's label, in the reader's language.
 */
label: string, 
/**
 * How it asks: one line, several, one of a few, or a checkbox.
 */
kind: FieldKind, 
/**
 * What the field starts with: a text's prefill, a choice's preselected
 * option (`None` picks the first), a flag's `"true"` (`None` or anything
 * else starts unchecked). A flag answers `"true"` or `"false"`.
 */
value: string | null, 
/**
 * The dialog will not send without it: a text with something other than
 * blanks in it, a choice with an option picked, a flag checked.
 */
required: boolean, 
/**
 * What an empty text field says (`"default branch"`).
 */
placeholder: string | null, };

/**
 * What became of filing a ticket from an action item.
 */
export type ActionItemTicket = { 
/**
 * The write queue row carrying the create.
 */
write_id: number, 
/**
 * The ticket's title as filed: the action item's words, trimmed. What
 * the tab matches an item by when it reads a protocol's
 * [`owed_tickets`](crate::protocol::Protocol::owed_tickets) (#1951).
 */
title: string, 
/**
 * The queue's own word for where that write stands (#779): `pending`
 * while it is on its way, `sent` once it landed, `refused` or `held`
 * when it will not go on its own, `discarded` once withdrawn.
 */
state: WriteState, 
/**
 * Whether the create is held as one its source may have taken (#1125):
 * sent once and never answered, so the ticket may exist. Such a create
 * is on its way until the reader sends it again or discards it, and the
 * tab offers no second *Create ticket* for it (Björn's ruling on #1966);
 * `false` for every other state, a drift hold included.
 */
may_have_landed: boolean, 
/**
 * The queue's or the source's sentence about the write. Untrusted text.
 */
detail: string | null, 
/**
 * The ticket, as an entity id, once the mirror has it.
 *
 * `None` for a create that is still queued, and for one that landed at a
 * source whose re-read has not brought the ticket back yet. Both are "not
 * yet", and the note is unlinked in both -- there is nothing to link to.
 */
ticket_entity_id: string | null, 
/**
 * Whether the note and the ticket are linked.
 */
linked: boolean, };

/**
 * One line of the activity log.
 */
export type ActivityRow = { id: number, 
/**
 * RFC 3339 on the wire.
 */
at: string, 
/**
 * `"user"`; `"knobas"` for an action knobas took on its own (the
 * start-work flow's reverse direction); or `"sync:<source_id>"` for a
 * synced event.
 */
actor: string, verb: string, entity_id: string | null, 
/**
 * Free-form jsonb, so §2.6 maps it to `unknown`.
 *
 * Not `Record<string, unknown>`: the Rust type is any JSON value, and only
 * `activity::insert` coerces a JSON `null` to `{}`. A row written with a
 * string, a number or an array is well-typed here and would make the
 * narrower declaration a lie, the kind that type-checks in the frontend
 * and throws at runtime. Narrow it with a check where you read it.
 */
detail: unknown, };

/**
 * An archive's contents and what it says about itself: the JAR view's first read.
 *
 * The entries are columns, sorted by name, so 10,000 entries cross the bridge as one string and three arrays rather
 * than 10,000 objects. Folders are not listed: the view makes them from the names.
 */
export type ArchiveIndex = { 
/**
 * What later reads of this archive name it by (`archive_entry`, `archive_class`, a nested JAR's index).
 */
handle: string, 
/**
 * `jar`, `war`, `ear`, `aar`, `boot-jar` (Spring Boot's fat JAR) or `boot-war`.
 */
kind: string, 
/**
 * The archive's own size, in bytes.
 */
size: number, 
/**
 * Every entry's unpacked and packed sizes, summed.
 */
total: number, packed: number, 
/**
 * The entries' names, one a line.
 */
names: string, sizes: Array<number>, packed_sizes: Array<number>, 
/**
 * Each entry's CRC-32 as its directory declares it, aligned with `sizes`: what a comparison of two archives tells a
 * changed entry by, with no entry read.
 */
crcs: Array<number>, 
/**
 * [`flag`]s per entry.
 */
flags: Array<number>, 
/**
 * The manifest's main section, in its order.
 */
manifest: Array<[string, string]>, 
/**
 * Maven's coordinates found inside, the archive's own first where one matches its name.
 */
maven: Array<Maven>, 
/**
 * The Java release most of its classes are compiled for (`Java 17`), from a sample; `null` with no classes.
 */
release: string | null, 
/**
 * A multi-release JAR's versions (`META-INF/versions/<n>/`).
 */
releases: Array<number>, 
/**
 * The JARs inside it (`BOOT-INF/lib/`, `WEB-INF/lib/`, an EAR's modules): its dependency list.
 */
libs: Array<Lib>, 
/**
 * Bytes before the archive (a launch script).
 */
prefix: number, 
/**
 * What the reading passed over: unsafe names, encrypted entries, duplicates.
 */
warnings: Array<string>, };

/**
 * One entry of a run's artifact folder (#856).
 */
export type ArtifactEntry = { 
/**
 * From the artifacts' root, `/`-separated, no leading `/`.
 */
path: string, name: string, 
/**
 * In bytes; `None` for a folder.
 */
size: number | null, folder: boolean, 
/**
 * How many entries a folder holds, where the source says.
 */
children: number | null, };

/**
 * The head of a text artifact (#856).
 */
export type ArtifactPreview = { 
/**
 * The text, at most [`PREVIEW_BYTES_MAX`] bytes of it; `None` for a file
 * that is not text.
 */
text: string | null, 
/**
 * The file is longer than [`text`](Self::text).
 */
truncated: boolean, };

/**
 * One file attached to an item, as [`resolve_attachments`] reads it off the
 * record (#2404). `EntityDetail.attachments` on the wire. Every optional
 * fact is `null` where the source did not say, never a guess.
 */
export type Attachment = { 
/**
 * The source's id for the file: what a later read of its bytes names.
 */
id: string, name: string, mime: string | null, 
/**
 * Bytes.
 */
size: number | null, author: string | null, created: string | null, 
/**
 * Where the source serves the bytes: what *Open* hands the browser.
 */
content_url: string, 
/**
 * Where the source serves a small preview, for an image.
 */
thumbnail_url: string | null, };

/**
 * What [`attachment_bytes`] and [`artifact_bytes`] answer: the file's media
 * type and its bytes in base64, which the shell draws as a `data:` image (the
 * webview loads nothing from the source itself).
 */
export type AttachmentBytes = { 
/**
 * The media type the mirror's list gives the file (an artifact's name
 * gives it), else `application/octet-stream`.
 */
mime: string, 
/**
 * The whole file, base64 (standard alphabet, padded).
 */
data: string, };

/**
 * Which of the Code tile's groups a row is drawn under (#712): what needs
 * me first. Under [`EntityOrder::Attention`], in this order.
 *
 * "Me" is the row's **own source's** configured username, trimmed, and
 * compared case-sensitively as the inbox and the standup compare it. A pull request
 * and a branch are knobas' own words (`0001_init.sql`), and the inbox's
 * review rule names `pr` the same way.
 *
 * - `review_requested`: Open pull requests whose declared reviewers include me
 *   (Gitea's `requested_reviewers`, as the inbox reads it). Whether I reviewed
 *   since the last push is not in the mirror -- it holds no reviews and no
 *   push times -- so #712's clause asking it is dropped.
 * - `my_pull_requests`: Open pull requests I opened.
 * - `open_pull_requests`: Every other open pull request.
 * - `my_branches`: Branches whose last commit is mine and that no open pull
 *   request of the same repo is opened from (its declared `head`).
 * - `branches`: Branches of a source with no configured identity, in a room
 *   where another source has one (ruled 2026-10-13 on #712): nobody can say
 *   whose they are, so they are not hidden as somebody else's. The tile draws
 *   them as it drew every branch before, newest first.
 * - `other_branches`: Every other branch: somebody else's, or one an open pull
 *   request already stands for. The tile draws these only maximised.
 */
export type AttentionGroup = "review_requested" | "my_pull_requests" | "open_pull_requests" | "my_branches" | "branches" | "other_branches";

/**
 * A page of a board past its first cards (ux18: a ticket view that shows
 * every ticket reads each column's next cards as its window nears its last,
 * and its list in pages sorted here). Bound as the cards statement's `$8`.
 */
export type BoardPage = { 
/**
 * How many of each column's cards to pass over, in its order, before
 * the cap keeps its next ones.
 */
after: number, 
/**
 * Only these statuses (`null` the column of no status), ranked as one
 * column: a view's column that gathers several. Every status when absent.
 */
statuses?: Array<string | null>, 
/**
 * Where the column stands in each status (the ux18 Windows pass): the
 * last card it holds of each, in the board's order. The page is then the
 * cards past every mark of their own status, ranked as one, so a column
 * that gathers several statuses, and holds the first cards of each from
 * the board's first read, reads every card it does not hold and none it
 * does. An `after` over the statuses ranked as one skipped cards: a
 * column holding fifty of each of two statuses, the first three hundred
 * cards of them all of one, never read numbers 51 to 100 of it. A mark
 * is a card, not a count, so a sync that adds or takes a card above it
 * moves no page. Every card of a status with no mark.
 */
frontier?: Array<BoardPageMark>, 
/**
 * Only the lane of this key, on a board read in lanes.
 */
lane?: string, 
/**
 * The list sorted here by this header (`key`, `summary`, `status`,
 * `priority`, `assignee`, `updated`), every ticket in one rank, and
 * [`MiniBoard::order`] says the order. The board's own order when absent.
 */
sort?: string, 
/**
 * `ascending` or `descending`, with `sort`.
 */
direction?: string, 
/**
 * The statuses in the order the list's *Status* sorts them.
 */
status_order?: Array<string | null>, 
/**
 * The priorities, lowercased, in the order the list's *Priority* sorts
 * them; one it does not name sorts after them.
 */
priority_order?: Array<string>, };

/**
 * A status's mark in a page ([`Page::frontier`]): the last card a column
 * holds of it.
 */
export type BoardPageMark = { 
/**
 * The status, `null` the column of no status.
 */
status: string | null, 
/**
 * The card's id.
 */
id: string, };

/**
 * A branch of a repository as the mirror holds it, with the open pull
 * request opened from it (the forge-rounds pass, 2026-11-15): what the
 * repository header's *New pull request* is decided on, with no read of the
 * branch's own view.
 */
export type BranchPull = { entity_id: string, 
/**
 * Its name, as the branch's record is titled.
 */
name: string, 
/**
 * The commit at its head as the mirror holds it (declared `commit`).
 */
tip: string | null, 
/**
 * The repository's default branch, by the repository's declared
 * `default_branch`.
 */
is_default: boolean, 
/**
 * The open pull request opened from it, as [`REPO_PULL_HEADS`] finds it.
 */
pull: PullHead | null, };

/**
 * How many runs stand in each of the five bubbles (ADR-0063), unread.
 */
export type BubbleCounts = { 
/**
 * Running, no mark of any kind.
 */
blue: number, 
/**
 * Passed, ended after the instant, no mark reads it.
 */
green: number, 
/**
 * Passed with warnings, as green.
 */
yellow: number, 
/**
 * Failed, no mark reads it, however long ago.
 */
red: number, 
/**
 * Cancelled, or an end no tone names, as green.
 */
grey: number, };

/**
 * One row of a [`Block::CallTree`](crate::view::Block::CallTree), or of a
 * branch read's answer.
 *
 * Every string in it is source text, interpolated.
 */
export type CallRow = { 
/**
 * Names the row apart from every other of its tree, the rows a branch
 * read brings included: what a branch read is asked by, and what the
 * shell keeps a row folded or open by while the reader jumps. The
 * source's own id, never parsed.
 */
key: string, 
/**
 * What the row is: a chip in two parts, leading to its `path` and
 * `state` on the same page and source. A chip with a `count` is the
 * same thing started that many times, its children the many. `None`
 * for a line.
 */
chip?: Chip, 
/**
 * What isn't known, said on a row of its own in place of a chip:
 * *what started it is no longer on the server*, *looking for what
 * started it*. A line has no state, no quiet value, no `here` and no
 * children. `None` for a row with a chip.
 */
line?: string, 
/**
 * Its state: a word the shell draws by its tone. Left out for none.
 */
state?: CallState, 
/**
 * The loudest state of what stands under this row, sent or not, apart
 * from its own `state` (#3039, 1.19.0): a word and a tone, drawn as a
 * small mark after the row's own state. Left out where nothing under it
 * needs saying.
 */
below?: CallState, 
/**
 * Up to [`QUIET_MOST`] values drawn quiet after it, in order: text, a
 * monospaced id, a number, an instant, a length, a size. Left out when
 * empty.
 */
quiet?: Array<ViewValue>, 
/**
 * Its children that were sent, in the source's order. Left out when
 * empty.
 */
rows?: Array<CallRow>, 
/**
 * Its children were not sent: the shell reads them when the row is
 * opened. Never beside `rows`. Left out for a row whose children were
 * all sent, or that has none.
 */
unsent?: Unsent, 
/**
 * The item the page shows: drawn marked and leading nowhere, the way
 * from the top down to it and its own children open. Exactly one row
 * of a tree; none of a branch read's. Left out when `false`.
 */
here?: boolean, };

/**
 * A row's state: `word` drawn by its `tone`.
 */
export type CallState = { word: string, tone: Tone, };

/**
 * One half of the uncommitted diff, as a diff block carries it.
 *
 * Issue #824.
 */
export type CappedDiff = { files: Array<DiffFile>, 
/**
 * A cap cut this half: the per-view cap of the parser, or the read cap
 * that stopped git.
 */
truncated: boolean, };

/**
 * What the main window last told this module about where the reader is.
 *
 * Both halves are optional and their absences mean different things, which is
 * why this is a pair of `Option`s rather than one `Option` of a pair: a
 * **derived** room -- *All work*, a source, a project -- has no context at
 * all, and a reader browsing with nothing open has no foreground, and either
 * can be true without the other.
 *
 * Issue #503. The two ids a capture attaches, and nothing else: `context` is
 * the **stored** room's `ctx:` entity; `foreground` is the **foreground** as
 * `CONTEXT.md`'s *Passive attribution* defines it, which is `shell/timer.ts`'s
 * `roomForeground` and no second spelling of it.
 */
export type CaptureContext = { 
/**
 * The `ctx:` entity of the last **stored** room, or `None`.
 */
context: string | null, 
/**
 * The foreground entity, or `None`.
 */
foreground: string | null, };

/**
 * The shortcut as the settings pane draws it.
 *
 * Two fields and three states, and the third is the one this shape exists for:
 * nothing stored (`accelerator: None`), stored and registered
 * (`refusal: None`), and stored but **not** registered, which is an
 * accelerator and a sentence saying why.
 *
 * Issue #503. With nothing stored no key is taken from any other application
 * until somebody chooses one. A refusal is the sentence to show -- the plugin
 * could not parse the accelerator, or the operating system would not give the
 * combination up -- because *which* refusal it was is the whole of what the
 * reader can act on.
 */
export type CaptureShortcut = { 
/**
 * What is stored, or `None` when nothing is -- the default, in which case
 * no shortcut is registered and knobas has taken no key from anybody.
 */
accelerator: string | null, 
/**
 * Why the stored accelerator is not registered, or `None` when it is (or
 * when there is nothing to register, or notes are hidden).
 */
refusal: string | null, 
/**
 * *Show notes and quick capture* (#832). Off, the stored accelerator is
 * kept and not registered.
 *
 * D10. Off, `refusal` is `None` too.
 */
shown: boolean, 
/**
 * How many notes there are (#832): Settings › Notes and capture draws
 * the count beside the switch, from this one read.
 */
note_count: number, 
/**
 * When the newest note was last changed, or `None` with no notes.
 *
 * RFC 3339 on the wire.
 */
last_note_at: string | null, };

/**
 * What [`card_reads`] answers: the ticket's reach, and each section's rows
 * read through it, in the order the sections were asked.
 */
export type CardRows = { reached: Array<Reached>, 
/**
 * One list per section asked, in order: its page from offset 0. A
 * section whose read failed answers no rows, as its row then draws
 * nothing.
 */
sections: Array<Array<EntityRow>>, };

/**
 * One pipeline of a chain (#857).
 */
export type ChainStep = { 
/**
 * The pipeline's [`EntityRef`](knobas_spi_types::entity::EntityRef) in string
 * form, of the same source.
 */
pipeline: string, 
/**
 * What the source calls the pipeline.
 */
name: string, };

/**
 * One step of the chain a run is in (#857, R-9.13): the step's pipeline,
 * its name in the source's word, and its run on the run's branch read
 * through the run kind's declarations (`None` where it has not run there).
 */
export type ChainStepRow = { pipeline_id: string, name: string, run: RunRow | null, };

/**
 * A character set the *read as* step reads bytes in.
 */
export type Charset = "windows1252" | "iso_8859_15" | "utf16le" | "utf16be";

/**
 * One application on the *Open in…* menu.
 *
 * Issue #844, R-8.21, #2274. It accepts the objects it has a command for:
 * every application a repository and a file, and a commit, a range or a
 * pull request when it has that command.
 */
export type CheckoutApplication = { 
/**
 * Stable id: what `open_checkout` takes and the default names.
 */
id: string, 
/**
 * What the menu says, e.g. "VS Code".
 */
name: string, 
/**
 * The command that opens the checkout.
 */
command: string, 
/**
 * The command that opens a file, if the application has one.
 */
file_command: string | null, 
/**
 * The command that opens a commit; without one the application is not
 * offered for a commit.
 */
commit_command?: string | null, 
/**
 * The command that opens a range of commits.
 */
range_command?: string | null, 
/**
 * The command that opens a pull request.
 */
pull_request_command?: string | null, 
/**
 * The command that opens an API spec (ux31): `{file}` the spec as
 * shown and `{collection}` a folder of requests, both written by knobas,
 * and `{name}` the API's title. An application with one may have no
 * repository command (Bruno opens no checkout).
 */
api_command?: string | null, };

/**
 * An application as a person typed it in the dialog: a new one has no id
 * yet.
 */
export type CheckoutApplicationDraft = { 
/**
 * The id it already has; `None` or blank for a new one.
 */
id: string | null, name: string, command: string, 
/**
 * Blank is no file command.
 */
file_command: string | null, 
/**
 * Blank is none: not offered for a commit.
 */
commit_command?: string | null, 
/**
 * Blank is none: not offered for a range.
 */
range_command?: string | null, 
/**
 * Blank is none: not offered for a pull request.
 */
pull_request_command?: string | null, 
/**
 * Blank is none: not offered for an API spec.
 */
api_command?: string | null, };

/**
 * How a checkout was arrived at, or that it was not.
 *
 * - `override`: A path this repository's override carries. Set by hand, and it
 *   wins.
 * - `scan`: A clone the scan matched under the clones root.
 * - `nothing`: Neither -- *no checkout*, with the clone command to copy.
 *
 * Issue #499. `nothing` is a state, not a failure.
 */
export type CheckoutFoundBy = "override" | "scan" | "nothing";

/**
 * One repo's or branch's checkout in [`views`]' answer.
 *
 * The scale pass (PR #2479, 2026-11-10).
 */
export type CheckoutOf = { 
/**
 * The id it was asked for.
 */
entity_id: string, 
/**
 * What [`view`] answers for it.
 */
checkout: CheckoutView, };

/**
 * What Settings › Checkouts draws, and what every *Open in…* menu reads.
 *
 * Issue #844, R-13a.3.
 */
export type CheckoutSettings = { clones_root: string | null, git: GitFound, 
/**
 * The default's id; `None` only when there are no applications.
 */
default_application: string | null, 
/**
 * In the order the person put them.
 */
applications: Array<CheckoutApplication>, };

/**
 * What a repo or branch detail draws for its checkout.
 *
 * Issue #499. A **checkout** (`CONTEXT.md`) is knobas-owned data about the
 * local disk, never a field of the mirrored repo: knobas issues no clone, no
 * checkout and no fetch from this view (ADR-0016).
 */
export type CheckoutView = { 
/**
 * The repo entity the answer belongs to: the entity asked about when it
 * is a repo, its repository when it is a branch, and `None` when a branch
 * has no repo in the mirror.
 *
 * The frontend needs it to *set* an override, which is keyed on the
 * repository and never on the branch -- a per-branch path would be a
 * second answer to one question and would go stale the moment somebody
 * switched branches in that tree.
 */
repo_entity_id: string | null, 
/**
 * The repository's own stored URL, as the mirror holds it. `None` where
 * the adapter reported no page for it, which is the same P5 miss
 * *Open in browser* answers by being absent.
 */
repo_url: string | null, 
/**
 * Where the clone is, if there is one.
 */
path: string | null, found_by: CheckoutFoundBy, 
/**
 * The configured clones root, so the panel can say *no clones root set*
 * rather than *no checkout* when that is the actual state.
 */
clones_root: string | null, 
/**
 * `git clone <the repo's URL>` -- **text to copy, never run** (ADR-0016).
 * `None` exactly when [`repo_url`](Self::repo_url) is.
 */
clone_command: string | null, 
/**
 * Where the working tree at [`path`](Self::path) stands, read by
 * read-only git when the view is asked for (ADR-0021). `None` exactly
 * when there is no path.
 *
 * Issue #704.
 */
tree: TreeRead | null, };

/**
 * A chip in two parts (spec #2939, #2941, `knobas:adapter@1.16.0` and
 * later): `context`, drawn first and quiet (a scenario), and `name`, drawn
 * second (a process), with `count`, where given, said `×10`. A press opens
 * `path` with `state` on the same page and source, as a problem block's
 * link does; `None` is a chip that opens nothing. Every key the state names
 * is one the page names (battery clause 48 for a table's).
 *
 * **`gone`**: the source no longer has what it names. The chip keeps
 * `name`, says *no longer on the server* in place of `context`, and leads
 * nowhere: it names no path and no state.
 *
 * A table's [`ViewValue::Chip`], and the shape other blocks name a call by.
 */
export type Chip = { 
/**
 * Absent on the wire reads as empty, as a gone chip may leave it.
 */
context: string, name: string, count: number | null, path: string | null, 
/**
 * Absent on the wire reads as empty; left out when empty.
 */
state?: Record<string, string[]>, 
/**
 * Absent on the wire reads as `false`; left out when `false`.
 */
gone?: boolean, };

/**
 * One option of a [`FieldKind::Choice`]: the `value` the op takes, and the
 * `label` the reader sees.
 */
export type ChoiceOption = { 
/**
 * What the op takes when this option is picked (`"squash"`).
 */
value: string, 
/**
 * What the reader sees (`"Squash"`).
 */
label: string, };

/**
 * The outline of one class, interface, enum, record, annotation or module.
 */
export type ClassOutline = { 
/**
 * The class file's major version.
 */
major: number, minor: number, 
/**
 * The Java release the version is (`Java 17`, `Java 1.4`), with `preview` where the minor says so.
 */
release: string, 
/**
 * `class`, `interface`, `enum`, `record`, `@interface` or `module`.
 */
kind: string, 
/**
 * The modifiers before the kind (`public abstract sealed`).
 */
modifiers: string, 
/**
 * The binary name, dotted (`com.example.Foo$Bar`).
 */
name: string, 
/**
 * Type parameters as written (`<T extends Comparable<T>>`), or empty.
 */
type_params: string, 
/**
 * The superclass, `null` for `Object`, an interface, an enum's `Enum` and a record's `Record`.
 */
extends: string | null, 
/**
 * The interfaces implemented (an interface's: extended).
 */
implements: Array<string>, 
/**
 * What a `sealed` class permits.
 */
permits: Array<string>, annotations: Array<string>, 
/**
 * A record's components (`String name`).
 */
components: Array<string>, fields: Array<Member>, methods: Array<Member>, 
/**
 * Members the compiler made (bridges, lambdas' bodies, `access$000`), not listed.
 */
synthetic: number, source_file: string | null, deprecated: boolean, 
/**
 * A module's `requires`, `exports` and `opens`, one line each.
 */
module: Array<string>, };

/**
 * One clone of a run that failed.
 *
 * The smoothness pass (PR #2479).
 */
export type CloneAllFailure = { entity_id: string, name: string, reason: string, };

/**
 * What *Clone all* would do, said before it starts.
 *
 * The smoothness pass (PR #2479).
 */
export type CloneAllPlan = { 
/**
 * Where the clones go; `None` when no clones root is set, and nothing
 * can be cloned.
 */
root: string | null, 
/**
 * The repositories it would clone, by name, in order.
 */
names: Array<string>, sources: Array<CloneAllSource>, 
/**
 * Repositories already on this machine, which it leaves alone.
 */
already: number, 
/**
 * Repositories it cannot clone, each with its reason.
 */
skipped: Array<CloneAllSkipped>, };

/**
 * A repository *Clone all* would not clone, and why.
 *
 * The smoothness pass (PR #2479).
 */
export type CloneAllSkipped = { entity_id: string, name: string, reason: string, };

/**
 * One source's share of a plan.
 *
 * The smoothness pass (PR #2479).
 */
export type CloneAllSource = { source_id: string, name: string, 
/**
 * Its repositories this run would clone.
 */
repositories: number, };

/**
 * Where a run of *Clone all* is: the `clone:all` payload and
 * [`state`]'s answer.
 *
 * The smoothness pass (PR #2479).
 */
export type CloneAllState = { 
/**
 * Each run's own number, so the shell tells a new run from the last.
 */
run: number, 
/**
 * How many it set out to clone.
 */
total: number, 
/**
 * Cloned so far.
 */
cloned: number, 
/**
 * Found already cloned in the clones root when its turn came.
 */
adopted: number, failed: Array<CloneAllFailure>, 
/**
 * The repositories cloning right now, by name.
 */
current: Array<string>, 
/**
 * Every repository has had its turn.
 */
finished: boolean, };

/**
 * What `clone_repo` answers.
 *
 * - `cloning`: The clone started, or was already running; events follow.
 * - `adopted`: The folder was already a clone of this repository; nothing ran.
 * - `stopped`: A running clone was stopped. `removed` says whether the
 *   half-made folder is gone.
 * - `not_cloning`: A stop was asked for and no clone of this repository was
 *   running.
 */
export type CloneAnswer = { "status": "cloning", path: string, } | { "status": "adopted", path: string, } | { "status": "stopped", path: string, removed: boolean, } | { "status": "not_cloning" };

/**
 * What one clone reports while it runs and when it ends.
 *
 * The `clone:progress` payload (#823): the repo entity being cloned, the
 * folder, and its state.
 */
export type CloneEvent = { 
/**
 * The repo entity being cloned (a branch's repository when a branch was
 * asked about).
 */
entity_id: string, 
/**
 * The folder it is cloning into.
 */
path: string, } & ({ "state": "progress", phase: string, percent: number, } | { "state": "done" } | { "state": "failed", reason: string, cause: CloneFailureCause, removed: boolean, } | { "state": "stopped", removed: boolean, });

/**
 * [`clone::FailureCause`], on the wire.
 *
 * - `auth`: git could not sign in with the person's own credentials.
 * - `disk_full`: The disk is full.
 * - `other`: The network, the server, or anything else; the reason says which.
 *
 * Why a clone failed (#823).
 */
export type CloneFailureCause = "auth" | "disk_full" | "other";

/**
 * Where a clone is.
 *
 * - `progress`: Running: git's step, and the whole clone from 0 to 100.
 * - `done`: Finished; the scan now finds the folder.
 * - `failed`: git failed. `reason` is git's own line
 *   (`clone::failure_reason`); `removed` says whether the half-made folder is
 *   gone.
 * - `stopped`: Stopped by [`stop`]. `removed` says whether the folder is gone.
 *
 * Issue #823.
 */
export type CloneState = { "state": "progress", phase: string, percent: number, } | { "state": "done" } | { "state": "failed", reason: string, cause: CloneFailureCause, removed: boolean, } | { "state": "stopped", removed: boolean, };

/**
 * What Code draws beside one mirrored row (#966, #973, #986): a pull
 * request's, branch's or commit's author, whether it is mine, and a
 * repository's language and teams.
 *
 * Not on [`EntityRow`]: a room line and a launcher row are one wire shape
 * over two structs (`commands::search`'s pin), read by a dozen statements,
 * and these four facts are Code's alone. Code asks for the rows it holds.
 */
export type CodeFacts = { 
/**
 * The row asked about.
 */
entity_id: string, 
/**
 * The row's §4.1 author, as its source spells the account: Gitea's
 * login of a pull request's opener, of a commit's author, of a branch
 * tip's author. `None` where the source named none.
 */
author: string | null, 
/**
 * The name to call [`author`](Self::author) by, through the kind's
 * declared `reporter_name` (F-107): Gitea's profile name of a pull
 * request's opener. Absent on the wire where the account is the only
 * name, and a reader then draws the account.
 */
author_name?: string, 
/**
 * Whether `author` is its own source's configured username, trimmed,
 * compared as the attention read compares it (#712). `false` for a
 * source with no username, whose rows are nobody's.
 */
mine: boolean, 
/**
 * A repository's declared language; `None` on a miss (Gitea's `""`).
 */
language: string | null, 
/**
 * A repository's declared teams, in the record's order; empty on a miss.
 */
teams: Array<string>, };

/**
 * One column of a [`Block::Columns`](crate::view::Block::Columns): its track
 * and the block it holds (a [`Block::Stack`](crate::view::Block::Stack) for
 * several).
 *
 * `width` is the column's track: pixels, a fraction of the room the fixed
 * tracks leave, a least and a most, or a wrap width, which is a least the
 * column keeps and a share of the rest, as a table's column takes it. `None`
 * (left out on the wire) is one fraction.
 */
export type Column = { width: Size | null, block: ViewBlock, };

/**
 * The kind of a [`TableColumn`]: what its cells hold, which sets how the
 * column aligns (numbers, instants, durations and sizes right) and how its
 * header reads. A cell holding another kind of value is drawn as its own
 * value says.
 */
export type ColumnKind = "state" | "text" | "mono" | "key" | "number" | "instant" | "duration" | "size" | "steps" | "chip" | "span" | "pairs" | "length";

/**
 * How a reader comments on a [`Block::Diff`]'s lines (issue #709).
 */
export type Commenting = { 
/**
 * The [`WriteOp`](crate::WriteOp) identifier the comments are sent
 * through (`submit_review`). The shell offers to comment only where the
 * source's descriptor declares it and the shell can queue it, as for an
 * action.
 */
write_op: string, 
/**
 * The identifier a reply to one of the diff's threads goes through
 * (`reply_to_thread`, #2277), on the threads that say they take one
 * ([`LineThread::replies`](crate::diff::LineThread::replies)); `None`
 * offers no reply. Absent on the wire reads as `None`.
 */
reply: string | null, 
/**
 * The identifier resolving or reopening a thread goes through
 * (`resolve_thread`, #2277), on every thread with an id; `None` where
 * the source cannot resolve threads (Forgejo 17 has no endpoint for it).
 * Absent on the wire reads as `None`.
 */
resolve: string | null, 
/**
 * The head commit the diff's line comments are written against, in the
 * source's spelling (#2276): the shell keeps the reader's unsent
 * comments by pull request and this commit. `None` where the source did
 * not say. Absent on the wire reads as `None`.
 */
head: string | null, };

/**
 * A mirrored commit's repository: what *By repository* on the Builds list
 * groups a pipeline by, through the commits its runs built.
 */
export type CommitRepository = { commit_id: string, repo_id: string, repo_title: string, };

/**
 * What kind of working set this is.
 *
 * Stored as lowercase text in `knobas.context.kind`, whose
 * `context_kind_chk` (migration 0010) allows exactly these spellings --
 * and `ALL` is what the test that pins the two together walks.
 *
 * - `epic`: A promoted epic: members start from its tickets.
 * - `ticket`: A promoted ticket: focused on the one piece of work.
 * - `adhoc`: A label the user minted; no source system behind it.
 */
export type ContextKind = "epic" | "ticket" | "adhoc";

/**
 * One context, as `knobas.context` holds it.
 *
 * Issue #47.
 */
export type ContextRow = { 
/**
 * `ctx:<uuid>` -- a local id (`RESERVED_NAMESPACES`), and also the id of
 * this context's `knobas.entity` row.
 */
id: string, kind: ContextKind, title: string, 
/**
 * The promoted entity this context is about; `None` for an ad-hoc label.
 */
anchor_id: string | null, 
/**
 * RFC 3339 on the wire.
 */
created_at: string, 
/**
 * RFC 3339 on the wire, or `None` while the context is live.
 */
archived_at: string | null, };

/**
 * One step of a [`Block::Tree`]'s or [`Block::File`]'s trail: a
 * directory's (or the file's own) name and the section that opens it.
 *
 * Issue #711. A section a block names opens **in the tab it is drawn in**,
 * read with `entity_view(entity, section)`; the id is the source's and never
 * parsed.
 */
export type Crumb = { name: string, section: string, };

/**
 * What happened to one file.
 *
 * - `renamed`: Moved, with or without edits; `old_path` names where from.
 * - `binary`: A binary file changed (or was added or deleted): no lines to
 *   draw.
 */
export type DiffChange = "added" | "modified" | "deleted" | "renamed" | "binary";

/**
 * One file of a diff.
 */
export type DiffFile = { 
/**
 * Where the file is after the change (where it was, for a deletion).
 */
path: string, 
/**
 * Where it was before, for a rename or a copy; `None` otherwise.
 */
old_path: string | null, change: DiffChange, 
/**
 * Added lines, counted over the whole file even where it was cut.
 */
additions: number, 
/**
 * Removed lines, counted the same way.
 */
deletions: number, hunks: Array<Hunk>, 
/**
 * Some of this file's lines were cut by the ceiling.
 */
truncated: boolean, 
/**
 * How alike the two sides of a rename or copy are, in percent, where
 * git says (`similarity index 92%`; #2268).
 */
similarity?: number, 
/**
 * The file's mode before and after, where it changed (`old mode
 * 100644` / `new mode 100755`; #2268): an executable bit set or cleared.
 */
old_mode?: string, new_mode?: string, 
/**
 * The review conversations on this file's lines (issue #709): what a
 * source that keeps line comments read for it, in the order the file
 * reads -- empty from the parser, which knows only the text. Absent on
 * the wire reads as empty, so a diff drawn before #709 decodes.
 *
 * The outdated ones last.
 */
threads: Array<LineThread>, 
/**
 * The blob the file holds after the change, as the diff's `index` line
 * names it (abbreviated as the server printed it; the blob before, for a
 * deletion): what *Viewed* is kept by (#2276), so a file whose content
 * did not change stays viewed through a new commit. `None` where the
 * diff names none.
 */
blob?: string, };

/**
 * One line of a hunk, with its number on each side it exists on.
 */
export type DiffLine = { kind: "context" | "add" | "del", 
/**
 * The line's number before the change; `None` for an added line.
 */
old: number | null, 
/**
 * The line's number after the change; `None` for a removed line.
 */
new: number | null, 
/**
 * The line without its `+`, `-` or ` ` marker.
 */
text: string, };

/**
 * The two commits a [`Block::Diff`] is between (#2273, #2310, spec #2234
 * step 6): the diff is `base`'s tree to `head`'s.
 *
 * `repository` is the entity both commits belong to, the one whose sections
 * read the diff between any two of its commits (`compare:<base>...<head>`)
 * and a file at one of them (`file@<sha>:<path>`), and whose byte read takes
 * a commit; at a whole sha each read stands at a fixed commit, so the app
 * keeps it (ADR-0032). A pull request's diff also lists its `commits`, newest
 * first, and the head the viewer last reviewed at (`reviewed`), which is
 * how a reader picks one commit, a range or *since my last review*.
 */
export type DiffRange = { 
/**
 * The repository's entity id.
 */
repository: string, 
/**
 * The old side's commit, its whole sha: the merge base of a pull
 * request, the commit before a range.
 */
base: string, 
/**
 * The new side's commit, its whole sha.
 */
head: string, 
/**
 * The commits from `base` (not included) to `head`, newest first, where
 * the source lists them (a pull request's); empty otherwise.
 */
commits: Array<RangeCommit>, 
/**
 * The head's whole sha at the viewer's latest submitted review of a
 * pull request; `None` for one the viewer never reviewed, and for any
 * other diff.
 */
reviewed?: string, };

/**
 * The answer the *Local changes* tab draws: the diff, or why there is none.
 * The same four arms as the working tree's
 * [`TreeRead`](super::working_tree::TreeRead).
 *
 * - `read`: git answered.
 * - `no_git`: No `git` on `PATH`.
 * - `not_a_repo`: The path is not a git working tree, or not there at all.
 * - `failed`: git ran and did not answer: it timed out, or refused with
 *   `reason`.
 *
 * Issue #824. None of the arms is an error.
 */
export type DiffRead = { "status": "read" } & UncommittedDiff | { "status": "no_git" } | { "status": "not_a_repo" } | { "status": "failed", reason: string, };

/**
 * Where a [`RangeDiff`] was read.
 *
 * - `checkout`: local read-only git at the repository's checkout, which
 *   holds both commits (ADR-0036).
 * - `source`: the source's compare read, kept by sha pair (ADR-0032), or
 *   for one commit its own diff section, kept by sha (#2319).
 *
 * Issue #2272.
 */
export type DiffReadAt = "checkout" | "source";

/**
 * One line of one list: what it is about, and why it is here.
 *
 * Story 59 -- *"every digest line links to the commit, PR, worklog, comment
 * or transition it came from, so that a line is something I can check"* -- is
 * what the first three fields are for, and [`reason`](Self::reason) is what
 * the rest of the row is for. The reason is produced **here**, by the rule
 * that made the line, and not re-rendered from [`verb`](Self::verb) at
 * display time: the discipline `knobas_core::inbox::InboxItem::reason` and
 * `suggest::SuggestionEntry::reason` both record, and for the same reason --
 * a line whose provenance cannot be shown is not shippable.
 *
 * Issue #288.
 */
export type DigestLine = { 
/**
 * The item to open, as an entity id -- what the view addresses.
 *
 * `None` for exactly one line: a running timer on an **ad-hoc label**,
 * which has no item behind it (`CONTEXT.md`'s timer target). The inbox's
 * credential expiry carries the same absence for the same reason -- a
 * line that pointed somewhere wrong would be worse than one that says it
 * has nowhere to point.
 *
 * The view draws that line as text rather than as a link: "DB config for
 * the migration" is a legal thing to be working on, and a digest that
 * dropped it would leave the reader's own afternoon out of their standup.
 */
entity_id: string | null, 
/**
 * The entity's kind, for the monogram. `None` with `entity_id`.
 */
kind: string | null, 
/**
 * What the line is about, in the source's own words -- or the ad-hoc
 * label, for the one line that has no entity. Untrusted text: render it
 * as text.
 *
 * Never as markup (gotcha 7).
 */
title: string, 
/**
 * **Which source.** A `source_config.id` for anything the mirror saw or a
 * write was addressed to; [`KNOBAS`] for a line that is knobas' own
 * record of an act -- a worklog copy, a running timer -- and has no
 * source behind it.
 */
source: string, 
/**
 * **Which verb**, as one word: [`ATTRIBUTED`] for the mirror half,
 * [`LOG_WORK`], [`TIMER`], [`BLOCKED_STATUS`], [`BLOCKED_BY`] -- or, for
 * a write, **the write queue's own `op`**.
 *
 * A `String` and deliberately not an enum, which is where this differs
 * from its near-twin `knobas_core::inbox::InboxItem::category`. That
 * vocabulary is closed and this one is not: a `WriteOp` identifier is the
 * *adapter's* (ADR-0006 grows the set, and an out-of-process adapter can
 * name one this binary has never heard of), so an enum here would need an
 * `Other(String)` arm and would then be a closed type pretending. The
 * five knobas-owned words are consts above so that no reader has to
 * spell one twice.
 *
 * On the wire: `attributed`, `log_work`, `timer`, `blocked_status`,
 * `blocked_by`, or a write's op (`comment`, `transition`, …). A view that
 * branches on it must have a default arm.
 *
 * `attributed`, not `authored`: interfaces §4.1's `author` is whoever the
 * **adapter** says a record belongs to, and Jira's says the assignee, so a
 * mirror line means "the source attributes this to you", never "you wrote
 * it".
 */
verb: string, 
/**
 * Why this line is here, as a person says it, naming the source by its
 * display name: *you merged it in Tidewater Gitea*, never an op code or
 * a source id.
 */
reason: string, 
/**
 * When it happened -- and for a blocker, when the item last moved, which
 * is what the list is ordered by.
 *
 * RFC 3339 on the wire.
 */
at: string, };

/**
 * A source action sent directly: what
 * [`Source::direct_action`](crate::Source::direct_action) is handed.
 */
export type DirectAction = { 
/**
 * The source action's id, one the descriptor declares direct.
 */
id: string, 
/**
 * Its target, an entity id in this source's namespace: the form's item,
 * or, for a form that names none, the address's
 * [`target`](PageAddress::target).
 */
entity: string, 
/**
 * The page address the form was drawn on, where it targets that rather
 * than an item. Left out when `None`.
 */
address?: PageAddress, 
/**
 * Every field of the form, in its order.
 */
fields: Array<DirectField>, };

/**
 * The bytes a [`DirectField::Bytes`] carries (#2883): base64 on the wire
 * (`string` in TypeScript), and a `Debug` that names only how many there
 * are, so a log line of the action never holds a message.
 */
export type DirectBytes = string;

/**
 * One field of the form a direct action is sent from: every field, changed
 * or not, by its id.
 */
export type DirectField = { "kind": "plain", id: string, read: string, edited: string, } | { "kind": "secret", id: string, set: boolean, edited: SecretText | null, } | { "kind": "bytes", id: string, read: string, edited: DirectBytes | null, };

/**
 * A line a direct action answers with: drawn beside the form in its tone.
 */
export type DirectLine = { tone: Tone, text: string, };

/**
 * One step of a page's parent chain.
 */
export type DocAncestor = { title: string, entity_id: string | null, };

/**
 * A page that links to the one being read.
 */
export type DocBacklink = { entity_id: string, title: string, space_key: string | null, };

/**
 * One block of a page body. The fixed set R-10.11 names, and nothing else.
 *
 * Internally tagged (`{"type": "heading", ...}`) so the TypeScript mirror is
 * a discriminated union on `type`.
 *
 * - `heading`: A section heading. `level` is 1 to 6 as the source wrote it;
 *   the reader draws every level as a section head.
 * - `list`: A list. A nested list's items are drawn as a list inside their
 *   item. An item may carry a checked state: a task list is a list whose
 *   items say whether they are done ([`ListItem`]).
 * - `code`: A code block, verbatim, with the language the source named.
 * - `table`: A table, row by row; a header cell says so, and a cell holds
 *   blocks and may span columns and rows.
 * - `panel`: An info, note, warning or tip panel, with the blocks inside it.
 * - `collapsible`: A titled part the reader draws closed, with the blocks
 *   inside it, opened when the reader arrives on a search hit inside it
 *   (spec #2432). Confluence's `expand` is one; its words are the page's.
 * - `include`: Another page of the source drawn in place (spec #2432): the
 *   page by `title` and `space` as a page link names one, and whether only
 *   its `excerpt` is wanted. The adapter leaves the rest empty; knobas fills
 *   it when the reader is read, from the mirror as it is now: `entity_id`
 *   the mirrored page, `blocks` what it includes, or `unfilled` why it
 *   could not ([`Unfilled`]).
 * - `placeholder`: Something the source has that the reader does not draw: the
 *   source's own name for it (a Confluence macro's `ac:name`). Never dropped,
 *   so a page with a part knobas cannot draw says so (story 134).
 * - `embed`: Something the page runs rather than says (spec #2432, #2440):
 *   `name` is the source's word for it (Confluence's `html` macro), and
 *   `content` what runs. The shell draws it in an isolated frame, never in
 *   its own document.
 *
 * Source text, never markup, but for an embed's `html`, which is markup to
 * run and never to draw.
 */
export type DocBlock = { "type": "heading", level: number, text: Array<DocInline>, } | { "type": "paragraph", text: Array<DocInline>, } | { "type": "list", ordered: boolean, items: Array<DocListItem>, } | { "type": "code", code: string, language: string | null, } | { "type": "table", rows: Array<Array<TableCell>>, } | { "type": "panel", kind: PanelKind, title: string | null, blocks: Array<DocBlock>, } | { "type": "collapsible", title: string, blocks: Array<DocBlock>, } | { "type": "include", title: string, space: string | null, excerpt: boolean, entity_id: string | null, blocks: Array<DocBlock>, unfilled: Unfilled | null, } | { "type": "placeholder", name: string, } | { "type": "embed", name: string, content: DocEmbedContent, };

/**
 * One comment on a page.
 */
export type DocComment = { 
/**
 * The source's id for the comment, where it names one: Confluence's
 * content id, the id its comment write answered (#2074). Docs drops a
 * queued comment by it once the read holds it, whatever the words say by
 * then. `None` from a source whose comments carry no id.
 */
id: string | null, 
/**
 * The author's account name, the spelling `@me` matches. `None` where the
 * record names nobody.
 */
author: string | null, 
/**
 * The author's display name, where the record carries one.
 */
author_name: string | null, 
/**
 * When it was written, RFC 3339, as the source wrote it.
 */
at: string | null, blocks: Array<DocBlock>, };

/**
 * What a [`DocBlock::Embed`] runs.
 *
 * - `html`: A document as its author wrote it, byte for byte, scripts
 *   included: the shell serves it from its own origin under a policy of its
 *   own, in a sandboxed frame (#2440). Source markup, never drawn in the
 *   app's document.
 * - `url`: A page the author framed (#2441): an absolute `http` or `https`
 *   URL, the shell's frame `src`, in the same sandbox. Built only through
 *   [`EmbedContent::url`], which refuses any other scheme.
 */
export type DocEmbedContent = { "kind": "html", html: string, } | { "kind": "url", url: string, };

/**
 * What *Export as Markdown* wrote.
 *
 * Issue #861.
 */
export type DocExport = { 
/**
 * The file's name, `page_file_name(title)`.
 */
file: string, 
/**
 * The folder it is in, absolute.
 */
folder: string, };

/**
 * A page that needs the reader, and who asked.
 */
export type DocForYou = { entity_id: string, title: string, space_key: string | null, 
/**
 * The display name of who mentioned the reader: the newest comment that
 * does, else the page's editor when the body does. `None` where the
 * record does not say (a mention typed as a plain `@name`).
 */
by_name: string | null, };

/**
 * One page the Docs search found.
 */
export type DocHit = { entity_id: string, title: string, space: DocSpaceRef | null, 
/**
 * The parent chain as one line (`Engineering › Payments`), `None` at the
 * top of a space.
 */
path: string | null, 
/**
 * The best sentence, cut around its first match.
 */
snippet: DocSnippet, 
/**
 * How often the needles occur in the title and the indexed text.
 */
matches: number, editor: string | null, editor_name: string | null, updated_at: string | null, };

/**
 * One run of text inside a block.
 *
 * - `text`: Words, with the marks the source put on them.
 * - `link`: A link out of the docs source, to a web address.
 * - `page_link`: A link to another page of the docs source, by its title and
 *   space. `entity_id` is the mirrored page it names, filled by knobas when
 *   the reader is read; the adapter leaves it `None`.
 * - `issue`: A ticket reference (a Confluence Jira-issue macro), drawn as a
 *   live chip. The adapter fills `key`; knobas fills the rest from the mirror
 *   when the reader is read, and leaves them `None` for a ticket it does not
 *   hold.
 * - `mention`: A mention of a person. `user` is the account name where the
 *   source says it (the spelling `@me` matches), `name` the display name where
 *   it is known. `me` is filled by knobas when the reader is read.
 * - `break`: A hard line break inside a block.
 */
export type DocInline = { "type": "text", text: string, strong: boolean, emphasis: boolean, code: boolean, } | { "type": "link", text: string, href: string, } | { "type": "page_link", text: string, title: string, space: string | null, entity_id: string | null, } | { "type": "issue", key: string, entity_id: string | null, title: string | null, status: string | null, } | { "type": "mention", user: string | null, name: string | null, me: boolean, } | { "type": "break" };

/**
 * One item of a [`DocBlock::List`]: its blocks, and for a task its checked
 * state (spec #2432, *The vocabulary is the seam*).
 *
 * `checked` is `None` for an ordinary item, `Some(true)` for a task that is
 * done and `Some(false)` for one that is not. The shell draws the state and
 * never changes it.
 */
export type DocListItem = { checked: boolean | null, blocks: Array<DocBlock>, };

/**
 * One page in a space's tree.
 */
export type DocNode = { entity_id: string, title: string, 
/**
 * The page above it, where its declared parent is a mirrored page of the
 * same space; `None` for a page at the top of what the mirror holds.
 */
parent: string | null, 
/**
 * How many pages hang directly under it, so a fold is drawn as one
 * before its pages are read (the instant-open pass, 2026-11-12).
 */
children?: number, 
/**
 * Where it comes in its space's [`DocSpace::pages`] read whole: what puts
 * the pages read in parts back in the space's order.
 */
ord?: number, };

/**
 * One page, as the reader draws it.
 */
export type DocPage = { entity_id: string, source_id: string, 
/**
 * The source's configured name, falling back to its id: what *Open in …*
 * and the placeholder name (R-10.18 keeps those two source-specific).
 */
source_name: string, title: string, space: DocSpaceRef | null, 
/**
 * The parent chain, outermost first: each ancestor's title, and the
 * mirrored page it is where the mirror holds it.
 */
ancestors: Array<DocAncestor>, 
/**
 * Who made this version (contract §4.1's `author`).
 *
 * In the source's account spelling.
 */
editor: string | null, 
/**
 * The editor's display name, where the source's record carries one.
 */
editor_name: string | null, updated_at: string | null, 
/**
 * The page in the source (*Open in Confluence*).
 */
web_url: string | null, 
/**
 * Whether the source's adapter projects its pages. `false` draws the
 * header and says the body cannot be read; every field below is empty.
 */
readable: boolean, version: number | null, labels: Array<string>, blocks: Array<DocBlock>, comments: Array<DocComment>, 
/**
 * The comment writes to this page that settled as sent with an id the
 * source named for the comment, oldest first (#2074). Docs drops a
 * queued comment once [`DocPage::comments`] holds a comment of that id,
 * whatever its words say by then; a mark whose write is not here falls
 * back to the words.
 */
sent_comments: Array<DocSentComment>, 
/**
 * The identity `@me` resolves to, so the reader can say *You* for the
 * editor and a comment's author.
 */
me: Array<string>, 
/**
 * The page's sections, numbered as the anchors are, each with its text
 * or why knobas does not edit it (#862).
 */
sections: Array<DocSection>, 
/**
 * The versions the record names, newest first (#861).
 */
history: Array<DocVersion>, 
/**
 * The page's backlinks: the live pages of the same source whose body
 * links to this one, by title (#861, *Linked from*).
 */
backlinks: Array<DocBacklink>, 
/**
 * The tickets the page references or is linked to in knobas, with their
 * status now (#861, *Work it belongs to*).
 */
work: Array<DocWork>, 
/**
 * Which Docs writes this page's source takes: `comment`, `update_page`,
 * `create_page`, each where its adapter declares it and (for the two
 * page writes) writes the source's markup (#862).
 */
writes: Array<DocWrite>, 
/**
 * Whether this page's source runs its embeds: *Run embedded HTML*, on
 * until the reader turns it off for the source ([`run_embedded_html`],
 * #2440). Off, the shell draws each embed as a placeholder.
 */
run_embeds: boolean, };

/**
 * One section of a page body: a top-level heading and what follows it up to
 * the next one (#862).
 */
export type DocSection = { 
/**
 * 1 for the first top-level heading.
 */
number: number, 
/**
 * The section's body as the plain text the editor opens with (`- ` for
 * a list item, a blank line between paragraphs, and a panel as a quote
 * whose first line is its kind in bold, `> **Info** <title>`, #975),
 * `None` when it is refused.
 */
text: string | null, 
/**
 * Why knobas does not edit it, `None` when it does.
 */
refusal: SectionRefusal | null, };

/**
 * A comment write knobas sent to a page, and the id the source gave the
 * comment (`knobas.write_queue.remote_id`, stamped by the settle from the
 * write's receipt): the pair a queued comment is matched to its comment by.
 */
export type DocSentComment = { 
/**
 * The queued write's id, the one `submit_write` answered.
 */
write_id: number, 
/**
 * The source's id for the comment it made: [`DocComment::id`].
 */
comment_id: string, };

/**
 * A hit's snippet: where it is, and its text with the matches marked.
 *
 * Source text, never markup.
 */
export type DocSnippet = { 
/**
 * The section heading it sits under, `None` before the first one.
 */
section: string | null, 
/**
 * The comment's author's display name when it is a comment's; `Some("")`
 * for a comment whose record named nobody.
 */
comment_by: string | null, segments: Array<{ text: string, hit: boolean, }>, };

/**
 * One space and its pages.
 */
export type DocSpace = { source_id: string, 
/**
 * What its source is called, its id where the name is blank: how Docs
 * tells two spaces of one name apart, the live one and the mock's
 * *Engineering* (the live run on #2479).
 */
source_name: string, key: string, 
/**
 * The space's name, `None` where no page of it carries one knobas can
 * read.
 */
name: string | null, 
/**
 * Every live page of the space, in the source's sibling order where it
 * gives one, else by title (#953). An outline ([`outline`]) or a branch
 * ([`nodes`]) holds some of them, and every page above each it holds.
 */
pages: Array<DocNode>, 
/**
 * How many live pages the space has, whether or not [`DocSpace::pages`]
 * holds them all (the instant-open pass, 2026-11-12).
 */
page_count?: number, };

/**
 * A space, named.
 */
export type DocSpaceRef = { key: string, name: string | null, };

/**
 * One version of a page, as the record names it.
 */
export type DocVersion = { number: number | null, 
/**
 * The account that made it.
 */
by: string | null, by_name: string | null, 
/**
 * When, RFC 3339, as the source wrote it.
 */
at: string | null, 
/**
 * The version's message, where the editor left one.
 */
message: string | null, };

/**
 * A ticket a page belongs to.
 */
export type DocWork = { entity_id: string, 
/**
 * The entity id past its namespace (`PAY-231`): the job's address.
 */
key: string, title: string, status: string | null, 
/**
 * Whether a knobas link draws it (else the body references it).
 */
linked: boolean, };

/**
 * [`DOC_WRITES`] as the generated TypeScript's `DocWrite` union (#1326): a
 * Docs write a page's source takes, one entry of [`DocPage::writes`]. Never
 * built: the wire carries the op identifier as a string, and this enum only
 * names the union. `the_doc_write_union_is_the_list` pins it to the list.
 */
export type DocWrite = "comment" | "update_page" | "create_page";

/**
 * The reader's choices about Docs.
 */
export type DocsChoices = { 
/**
 * Where Docs opens; `None` opens its home, `#/docs`.
 */
home: DocsHome | null, 
/**
 * The spaces hidden from Docs' browsing, as `<source>/<key>`, sorted.
 * Search still finds their pages and links into them still open.
 */
hidden: Array<string>, };

/**
 * The Docs search's answer (#860, R-10.3).
 */
export type DocsHits = { 
/**
 * Every page the query admits, before the limit.
 */
total: number, took_ms: number, 
/**
 * The words and phrases the reader marks, lowercased: each word, each
 * quoted phrase whole, never one left out.
 */
needles: Array<string>, 
/**
 * What the grammar could not read.
 */
unknown_tokens: Array<string>, 
/**
 * The best pages, best first.
 */
hits: Array<DocHit>, };

/**
 * Where Docs opens when nothing in it is chosen: the nav entry's first press,
 * after a restart too, and the launcher's *Docs* row.
 */
export type DocsHome = { kind: DocsHomeKind, 
/**
 * A space as `<source>/<key>`, or a page's entity id.
 */
id: string, 
/**
 * What it was called when it was chosen, so Settings names it after the
 * mirror lost it.
 */
title: string, };

/**
 * What Docs' home is: a space's own page, or one page.
 */
export type DocsHomeKind = "space" | "page";

/**
 * What [`nodes`] reads: pages by id, each with the path to it drawn open.
 */
export type DocsNodesAsked = { 
/**
 * Pages whose branch is wanted: each page, every page above it, and the
 * pages directly under each of those, so a tree draws the way to it open.
 */
pages: Array<string>, 
/**
 * Folds opened: the pages directly under each.
 */
folds: Array<string>, 
/**
 * Spaces wanted whole, as `<source>/<key>` (the front end's `spaceId`).
 */
spaces: Array<string>, };

/**
 * Every space the mirror holds pages of, and the page read last.
 */
export type DocsTree = { 
/**
 * Ordered by source, then key.
 */
spaces: Array<DocSpace>, 
/**
 * The page the reader opened most recently (`visit_entity`), while it is
 * still a live page; the Docs home's *Continue reading* opens it.
 */
last_read: string | null, 
/**
 * *For you* (#860, R-10.2): the pages whose mention of the reader is in
 * the inbox now, newest first.
 */
for_you: Array<DocForYou>, };

/**
 * What one download streams (#854's *Download log*, #856's downloads).
 * Tagged on `kind`.
 *
 * - `log`: The run's whole log.
 * - `file`: One artifact file.
 * - `folder`: One artifact folder, as a zip.
 * - `all`: Every artifact, as a zip.
 */
export type DownloadTarget = { "kind": "log" } | { "kind": "file", path: string, } | { "kind": "folder", path: string, } | { "kind": "all" };

/**
 * The way to another part of a [`Block::Timeline`] than the one it shows, the
 * one before it (`earlier`) or one after it (`later`) (spec #2857, #2861,
 * `knobas:adapter@1.14.0` and later), and from 1.17.0 of a
 * [`Block::ValuesByStep`]'s window (#2959): words, such as *Read the 500
 * before* or *Read the newest*, and the view state a press opens, on the
 * same page, source and path in place of the address's own. Every key it
 * names is one the page names
 * ([`RolePage::state_keys`](crate::role::RolePage::state_keys)), and an
 * `earlier` link names at least one; a `later` link's empty state is the
 * plain address (battery clauses 38 and 44).
 */
export type EarlierLink = { label: string, 
/**
 * Absent on the wire reads as empty; left out when empty.
 */
state?: Record<string, string[]>, };

/**
 * One id, as a page draws it beside the id: what kind of thing it is, its
 * title and its state chip. The same columns, read by the same rules, as
 * the detail read's row ([`crate::detail`]), so a brief and a detail of
 * one id agree.
 */
export type EntityBrief = { entity_id: string, kind: string, source_id: string, 
/**
 * Raw source text. Render it as text, never as markup (gotcha 7).
 */
title: string, 
/**
 * The state chip, by `crate::declared_state!` as every row reads it;
 * `None` on the ADR-0007 miss.
 */
state: StateChip | null, };

/**
 * Everything the slide-over draws for one entity (interfaces §2.5).
 */
export type EntityDetail = { row: EntityRow, source: SourceRef, 
/**
 * The adapter's own label and monogram for this kind.
 *
 * Resolved from the adapter registry by the row's `adapter_kind` -- see
 * [`kind_info_for`]. `None` for a kind the adapter does not declare, and
 * for a source with no configuration row at all (which `run_once`
 * produces). Both cases fall through to the frontend's §3a humaniser,
 * which is what §3a asks for when nothing declares anything.
 */
kind_info: KindInfo | null, 
/**
 * Whether the item's adapter reads one item **of its kind** by id
 * (#2107, #2146, ADR-0031): its descriptor declares `Capability::Refresh`
 * and the kind's `KindInfo::refreshes`. The detail draws
 * *Refresh* where it does and *Sync now* where it does not, both only
 * while [`SourceRef::enabled`]. Off the adapter's template, so the read
 * builds no source; `false` for a source with no configuration row or
 * an adapter not installed. An instance that answers *not offered* all
 * the same gets the run in its place.
 */
refreshes: boolean, 
/**
 * Untrusted source text. Rendered as text, never as markup (gotcha 7).
 */
body_text: string, author: string | null, 
/**
 * The source record **verbatim** (§3a): what the generic detail view
 * projects. It is untrusted text all the way down.
 *
 * `unknown` in the shell, per §2.6's `serde_json::Value` mapping: project
 * it as text, never as markup (interfaces §2.5, gotcha 7).
 */
payload: unknown, 
/**
 * Where the item lives in its own system, or `None` when the adapter
 * reported no page -- in which case *Open in browser* is absent (P5).
 */
web_url: string | null, 
/**
 * Set when the source withdrew the entity. The mirror row survives, so
 * links and notes still resolve (§5a).
 *
 * RFC 3339 on the wire, `None` while the source still has it.
 */
deleted_at: string | null, 
/**
 * Every link this entity takes part in, newest first, each with the end
 * the reader is *not* on already resolved.
 *
 * Read undirected by [`knobas_core::link::entries_of`], so a link drawn
 * from either end is on both ends' detail, and hydrated there, so the
 * panel draws a kind and a title rather than a raw id -- including for a
 * target the source withdrew. [`create_link`] and [`unlink`] are what
 * move it.
 */
links: Array<LinkEntry>, 
/**
 * This entity's own history, newest first (spec §12.1).
 */
activity: Array<ActivityRow>, 
/**
 * The mirrored builds that ran on the commit this entity stands at
 * (#710): for a pull request its head commit, for a branch its tip, for
 * a commit itself -- whatever its kind declares as `commit` -- the rows
 * whose declared `revision` names that sha. Failing first, then running,
 * then the rest by tone, newest first within one; at most
 * [`DETAIL_BUILDS`]. Empty for a kind that declares no commit, which is
 * every kind but code, and for a commit nothing mirrored ran on.
 */
builds: Array<EntityRow>, 
/**
 * A ticket's status as its source declares it (#760), read once beside
 * the row by the rule the mini board reads it by
 * ([`declared_string!`](knobas_core::declared_string)); the ticket detail's
 * select shows it as the ticket's current one.
 *
 * `None` for anything that is not a ticket, for a ticket whose source
 * declares no status or whose record does not carry it (the board's
 * terminal group, "No status"), and for a withdrawn ticket or a disabled
 * source's, which the board does not draw either.
 */
status: string | null, 
/**
 * A ticket's type in its source's own word (#816, `Story`, `Bug`), read
 * through the declared `issue_type` path; the job card draws it. `None`
 * where nothing is declared or the record misses it (ADR-0007).
 */
issue_type: string | null, 
/**
 * A ticket's priority in its source's own word (#816), through the
 * declared `priority` path. `None` on a miss.
 */
priority: string | null, 
/**
 * A ticket's original estimate in seconds (#816), through the declared
 * `estimate` path: a whole JSON number or nothing, never zero for a
 * miss. The ticket page's card draws it again on the Logged row (#2403).
 */
estimate_seconds: number | null, 
/**
 * Who filed a ticket (#2403), through the declared `reporter` path, by
 * the account's username as [`author`](Self::author) carries the
 * assignee: the ticket page card's *Reporter*, in full ink when it is
 * the reader. Absent on the wire on a miss (ADR-0007).
 */
reporter?: string, 
/**
 * The name to call the reporter by (F-107), through the declared
 * `reporter_name` path. Absent where the account is the only name.
 */
reporter_name?: string, 
/**
 * The name to call [`author`](Self::author) by on a ticket, its assignee
 * (F-107), through the declared `assignee_name` path: what the ticket's
 * comments call the same person. Absent where the account is the only name.
 */
author_name?: string, 
/**
 * When a ticket was filed (#2403), through the declared `created` path.
 * Absent on the wire on a miss.
 */
created?: string, 
/**
 * The time logged on a ticket in seconds, by everyone (#2403), through
 * the declared `time_spent` path: the card's *Logged* row, against
 * [`estimate_seconds`](Self::estimate_seconds). Absent on a miss, never
 * zero for one.
 */
time_spent_seconds?: number, 
/**
 * The synced worklog summed per author, ordered by author (#2403): the
 * card's share of the logged time that is the reader's, the entries
 * whose author is the source's username. Absent where the record
 * carries no worklog.
 */
logged_by?: Array<LoggedBy>, 
/**
 * A ticket's labels through the declared `labels` path (#2400), the
 * ticket page card's *Labels* row; the mini board reads them by the same
 * rule. `None`, absent on the wire, where there are none, so the row is
 * not drawn (ADR-0007); never an empty list.
 */
labels?: Array<string>, 
/**
 * A ticket's attachment list through the declared `attachments` path
 * (#2404): the ticket page's Attachments section. The list, never the
 * bytes. `None`, absent on the wire, where there are none, so no section
 * is drawn (ADR-0007); never an empty list.
 */
attachments?: Array<Attachment>, 
/**
 * A repository's default branch as its source declares it (#2307),
 * through the kind's `default_branch` path: what the repository page
 * draws its tabs on before the branch list answers. Absent on the wire
 * where nothing is declared or the record misses it (ADR-0007).
 */
default_branch?: string, 
/**
 * How the tree of this kind's view names its sections by path (#2298),
 * resolved from the adapter registry by the row's `adapter_kind` as
 * [`kind_info`](Self::kind_info) is: what a deep file link reads before
 * any listing names its sections (#2244). Absent on the wire for a kind
 * that draws no tree or an adapter that declares none.
 */
tree?: TreeSections, 
/**
 * A ticket's description as its source wrote it (#2308), through the
 * declared `description` path; untrusted text. `None` where nothing is
 * declared or the record misses it: the reader then draws no
 * description. Not [`body_text`](Self::body_text), the search text.
 */
description: string | null, 
/**
 * How the source writes this kind's prose (#2308), as its kind declares:
 * the shell draws `markdown` and `jira_wiki` with its Markdown component
 * and `text` as text. `text` where nothing is declared.
 */
markup: Markup, };

/**
 * Which slice of the corpus a room wants.
 *
 * Both lists are *unfiltered when empty*, which is why they are bound as
 * `NULL` rather than as an empty array: `= any('{}')` matches nothing, and a
 * room whose filter said "no sources in particular" would come back empty.
 * Do not "helpfully" send every known id instead of an empty list.
 *
 * Deserialize only: a filter is something the frontend *sends*, and its
 * TypeScript is generated from this struct (#1326), so a field added here is
 * a field the shell's type has without a round trip to prove it.
 */
export type EntityFilter = { 
/**
 * Source ids to include; empty means every source.
 */
sources: Array<string>, 
/**
 * Kinds to include; empty means every kind.
 */
kinds: Array<string>, 
/**
 * Only items the source dated within this many days. Items the source
 * never dated are excluded by the window, because the window is about the
 * source's own timestamp.
 */
updated_within_days: number | null, 
/**
 * Only members of this stored context (`ctx:<id>`), by the fixed one-hop
 * rule (§16.11, ADR-0008). `None` is unscoped -- every derived room. The
 * membership is resolved server-side per read rather than shipped as an
 * id list, so a page and its `total` always describe the same instant.
 *
 * The fixed rule is the seed, its direct links, one hop, and what the
 * assets among them hold.
 */
context: string | null, 
/**
 * Only items carrying this project key, in the source's own word
 * (ADR-0010, issue #208). `None` is unscoped, the same "empty means
 * unfiltered" the two lists above have.
 *
 * It narrows **within** [`Self::sources`] and never instead of them: a
 * project key is unique only inside its own source, so a project room
 * sets both and a filter carrying the key alone would union two sources'
 * `PAY` into one room. Where a key is read from is the **source's** to
 * say since #277, and it is the same read the census behind the
 * switcher's project rooms takes -- one macro over one declaration, so a
 * room can never disagree with the list of rooms about what a project
 * is.
 *
 * A record whose payload carries no readable project key matches no
 * value of this field, so it is in no project room and still in *All
 * work* and its source's room: absence, never a wrong room.
 */
project: string | null, order: EntityOrder, 
/**
 * Whether to reach past `sync.live_item` for entities withdrawn upstream
 * (§5a: links and notes may point at them).
 */
include_deleted: boolean, 
/**
 * Only what this ticket reaches (#817): the job-reach read
 * (`crate::reach`), resolved server-side per read as
 * [`Self::context`] is. `None` is unscoped. With a context as well, a
 * row must be in both. Absent on the wire reads as `None`, so a caller
 * written before #817 is unscoped as it was.
 */
reach?: string | null, 
/**
 * Only what this role's surface draws (#1294, ADR-0029 as amended on
 * 2026-10-19): the rows of the sources that **fill** the role, which the
 * mirror answers per read (`sources::crud::fillers`). With
 * [`Self::sources`] as well, the fillers among them. With
 * [`Self::kinds`] empty it also narrows to the role's kinds (CI's are
 * the run kinds its fillers declare, #1344: a pipeline is the
 * `pipelines` read's); with kinds named, to the role's among them. An unknown role has no fillers, so its page is
 * empty, never an error. `None` is unscoped, and absent on the wire
 * reads as `None`, as [`Self::reach`] does.
 */
role?: string | null, 
/**
 * Only rows that name a parent by this name (#2479's query audit): a
 * repository page asks for its own pull requests by the repository's
 * name, `owner/name`, and not for every pull request of its source.
 * Read from the stored parents (`sync.item_parent`, ADR-0019), the
 * child arm, compared case-insensitively as `item_parent_name_idx`
 * indexes it: every name a parent answers to, so a bare repository name
 * two owners share matches both owners' rows. It narrows to a superset
 * of the rows whose path line is that name, and a caller that wants the
 * path line exactly keeps those (`repoPrs` in the app). `None` is
 * unscoped, and absent on the wire reads as `None`, as [`Self::reach`]
 * does.
 */
parent?: string | null, };

/**
 * The orderings a room reads in: the two plain ones, and since #680 the two
 * tile orders.
 *
 * - `updated_desc`: Newest first, by the source's own timestamp. Undated items
 *   last.
 * - `title_asc`: Alphabetical by title.
 * - `attention`: **What needs attention first** (#680): a room's Code tile. A
 *   row whose declared state is **settled** -- tone `ok` (done and good: a
 *   merged pull request) or `muted` (over: a closed one) -- is not in the set.
 *   What is left is ordered by its state's tone, loudest first (`err`, `warn`,
 *   `info`), then rows with no state, each run newest first.
 *
 *   Driven by the declared state and its tone, never by a kind or an adapter:
 *   a kind whose source declares no state, and a record whose declared state
 *   misses, has no tone, so nothing hides it and it sorts by recency (§3a; the
 *   ADR-0007 miss fails toward drawing the row).
 * - `latest_per_parent`: **One row per parent, its latest** (#680): a room's
 *   Builds tile. Where a row's kind declares a state, its rows are grouped by
 *   the parent chain their kind declares (ADR-0018) -- every name each parent
 *   answers to, so two configurations sharing a display name stay two -- and
 *   only the newest of each group is kept: a configuration's health is its
 *   latest build. The kept rows are ordered by tone, every tone drawn (`err`,
 *   `warn`, `info`, `ok`, `muted`, then no state), each run newest first.
 *
 *   A kind that declares no state is not grouped, and a row whose parent
 *   misses stands alone: both fall back to recency (§3a), so a source that
 *   never said what its builds' outcomes are draws every build.
 *
 * Both tile orders read the live corpus only.
 */
export type EntityOrder = "updated_desc" | "title_asc" | "attention" | "latest_per_parent";

/**
 * One page of a room, plus the size of the set it was cut from.
 */
export type EntityPage = { rows: Array<EntityRow>, 
/**
 * The whole filtered set, before `limit`/`offset`. `0` for an empty page.
 */
total: number, 
/**
 * Under a tile order ([`EntityOrder::Attention`],
 * [`EntityOrder::LatestPerParent`]), the set counted by kind and tone,
 * in no particular order; `None` under the plain orders, whose header
 * is `total` alone (#680).
 */
tally: Array<KindTally> | null, 
/**
 * Under [`EntityOrder::Attention`] in a room where some row's source has
 * a configured identity, the set's non-empty [`AttentionGroup`]s in draw
 * order, each with its count (#712). The rows arrive group by group, so
 * a page read from offset 0 is cut into its groups by these counts.
 * `None` under every other order and in a room nobody is "me" in, which
 * draws as it did before.
 */
groups: Array<GroupTally> | null, };

/**
 * One line in a room: what a tile draws, and nothing more.
 *
 * Deliberately not the mirror row. `body_text` and `payload` are the detail
 * view's business (the app's `EntityDetail`), and a room that fetched them would pull
 * the whole corpus into the webview to render five columns of it.
 */
export type EntityRow = { 
/**
 * `"<namespace>:<key>"` -- `mock:PAY-231`. The kind is not part of it.
 */
entity_id: string, kind: string, source_id: string, 
/**
 * Raw source text. Render it as text, never as markup (gotcha 7).
 */
title: string, 
/**
 * When the *source* says the item changed.
 *
 * `None` where the source never said (interfaces §4.1 normalization):
 * the mirror keeps the hole rather than filling it with `now()`, so a row
 * that has never been dated is distinguishable from one changed this
 * second.
 *
 * RFC 3339 on the wire. The room sorts an undated row last rather than
 * first.
 */
updated_at: string | null, 
/**
 * When knobas last saw it. Always known -- it is knobas' own clock.
 *
 * RFC 3339 on the wire.
 */
synced_at: string, 
/**
 * Where this row sits **inside its source**, as one line -- a Confluence
 * page's ancestor path, `Engineering \u{203a} Payments` (#284, ratified
 * as a contract §10.8 exception under that ticket's criterion 5).
 *
 * Since #596 it is the **parent chain** the row's kind declares
 * (ADR-0018) -- `owner/repo` for a Gitea branch, pull request or commit,
 * a page's ancestors since Confluence declared them (#599) -- and nothing
 * else since #646 retired the undeclared ancestor read.
 *
 * `None` for every row whose kind declares no parent or whose declared
 * parent misses: the ADR-0007 **miss**. Joined by
 * `crate::path_line_read!`, the one expression that spells it, so
 * this row and the launcher's cannot disagree about what a path is.
 *
 * This struct and `knobas_search::EntityRow` are pinned to **one wire
 * shape** by `knobas-app`'s `commands::search` test; the field is on both.
 */
path: string | null, 
/**
 * The item's state chip -- a pull request's `open` / `merged` /
 * `closed`, a build's `running` or outcome (#666) -- resolved by
 * `crate::declared_state!` from the state the row's kind declares,
 * beside the path line and wherever it is read. `None` for a kind that
 * declares none and for a value the declaration does not name: the
 * ADR-0007 **miss**, so a row shows no chip rather than a wrong one.
 *
 * On both `EntityRow`s, pinned to one wire shape like `path`.
 *
 * `text` is source text: render it as text.
 */
state: StateChip | null, 
/**
 * The row's key cell (#2452, spec #2419 story 19): what a person reads
 * beside the title to know where the thing sits -- a pull request's
 * repository, a page's space, a pipeline's project, a monitor's type.
 * Resolved from the kind's declarations when the row is written
 * (`sync.item.key_cell`, migration `0068`), and indexed at the title's
 * weight so *Titles* finds it (#2451). Absent for a ticket (its key is
 * its id), for a row whose declarations name none, and for every row of
 * a corpus knobas owns: the ADR-0007 **miss**, and the launcher falls
 * back to the path line, then the kind's word.
 *
 * Optional on the wire and left out when absent, so a reader written
 * before it, and a fixture that never sets it, read the same row.
 */
cell?: string, };

/**
 * One thing a [`TimelineEntry`] changed (spec #2857, #2860): a name and what
 * it held before and after, such as a process's variable. Drawn as *name
 * before → after*. At least one of the two values is there (battery clause
 * 38).
 */
export type EntryChange = { 
/**
 * Source text, interpolated. Not blank (battery clause 38).
 */
name: string, 
/**
 * `None` where it had no value. Left out when `None`.
 */
before?: HeldValue, 
/**
 * `None` where it is gone, as a step's own value is once the step is
 * over. Left out when `None`.
 */
after?: HeldValue, 
/**
 * The line of a name that is local to one path through the item, such as
 * `local to Map order`, as a [`ValueWrite`]'s; `None` for the item's
 * own. The change is drawn dashed and says the line on hover. Not blank
 * (battery clause 38). Left out when `None`.
 */
local?: string, };

/**
 * What a [`TreeEntry`] is, as git records it.
 */
export type EntryKind = "dir" | "file" | "symlink" | "submodule";

/**
 * A stretch of one end's text.
 */
export type EvidenceExcerpt = { 
/**
 * The end the text is from.
 */
entity_id: string, 
/**
 * The text in order; the marked parts are the match. Parts rather than
 * offsets, so no reader has to agree with Rust on what a character is.
 */
parts: Array<EvidencePart>, };

/**
 * One run of an excerpt's text.
 */
export type EvidencePart = { text: string, 
/**
 * The match: the key, the host or a shared word.
 */
marked: boolean, };

/**
 * One label and its value.
 */
export type Fact = { label: string, value: string, 
/**
 * Colour, only where something is wrong or moving (the Signal design).
 */
tone: Tone | null, 
/**
 * The account of the person the fact names, where its label or value
 * names them by the source's display name: what the app compares with
 * the source's configured username, and what a write about them sends.
 * A Gitea review's *approved by Mara Lindqvist* is `mara`. Absent on
 * the wire when `None`, so a fact without one keeps its old shape.
 */
account?: string, };

/**
 * The `checkout:fetched` payload: a fetch behind a read landed, and the
 * tree of `entity_id` can now be read at its checkout.
 *
 * The smoothness pass (PR #2479, ADR-0041).
 */
export type Fetched = { entity_id: string, 
/**
 * The commit that landed.
 */
commit: string, };

/**
 * How an [`ActionField`] asks. Internally tagged (`{"type": "choice", ...}`),
 * a union on `type` in the TypeScript mirror as [`Block`] is.
 *
 * - `text`: One line. `suggestions` are offered as the reader types and none
 *   is picked: a run's branch suggests the branches recent builds ran on.
 * - `long_text`: Several lines of Markdown: a description, a comment. Drawn as
 *   a plain text area; the shell never renders it (ADR-0020 rule 5).
 * - `choice`: One of `options`, picked.
 * - `flag`: A checkbox.
 */
export type FieldKind = { "type": "text", suggestions: Array<string>, } | { "type": "long_text" } | { "type": "choice", options: Array<ChoiceOption>, } | { "type": "flag" };

/**
 * One choice of a `choice` or `search` field, or a label on offer.
 */
export type FieldOption = { 
/**
 * What is written: the account, the option's id or name.
 */
value: string, 
/**
 * What a person reads.
 */
label: string, 
/**
 * A second, muted word: the account under a person's name.
 */
hint?: string, };

/**
 * A searched field's choices for what was typed
 * ([`Source::field_options`](crate::Source::field_options)).
 */
export type FieldOptions = { options: Array<FieldOption>, 
/**
 * Every choice there is for `typed` is here. `false`: the source has
 * more than it sent, and a longer `typed` asks again.
 */
complete: boolean, };

/**
 * One row of a [`Block::FileList`] (spec #2838, #2842): the loose file and
 * the line drawn under its name (for a message, the step that wrote it).
 * Every string is source text, interpolated.
 */
export type FileListEntry = { file: LooseFile, 
/**
 * Left out when `None`.
 */
line?: string, };

/**
 * A [`LineThread`] on a file the diff no longer holds (issue #709): written
 * on `path` in an earlier round, which a later push reverted or dropped.
 * Outdated by definition -- there is no line left to be on -- and drawn in
 * the diff's own outdated list, never dropped.
 */
export type FileThread = { path: string, thread: LineThread, };

/**
 * One pill of a [`Block::Filters`](crate::view::Block::Filters): one value
 * of key `key`, on while the address holds it. Several pills of one key may
 * be on at once: a press adds its value to the key's values, or takes it
 * away.
 */
export type FilterPill = { 
/**
 * What the pill says: `Failed`.
 */
label: string, key: string, value: string, 
/**
 * How many of the scope's items the pill would show, drawn after the
 * label; `None` draws no count. A count, never a string: the shell
 * says it in its own words.
 */
count: number | null, 
/**
 * The count's colour; `None` draws it in the plain ink.
 */
tone: Tone | null, };

/**
 * The choice of range of a [`Block::Filters`](crate::view::Block::Filters):
 * one of `options`, key `key`'s one value.
 */
export type FilterRange = { key: string, 
/**
 * The word before the choice: `Started`.
 */
label: string, 
/**
 * In the order drawn. The one whose `value` is `None` is the range
 * the address has with the key unset.
 */
options: Array<RangeOption>, };

/**
 * The search field of a [`Block::Filters`](crate::view::Block::Filters):
 * what is typed is key `key`'s one value, set after a short pause or on
 * `Enter`; an empty field unsets it.
 */
export type FilterSearch = { key: string, 
/**
 * The field's placeholder and its name for a screen reader: `Find a
 * transfer by its key`.
 */
label: string, 
/**
 * What the typed words are matched against, chosen beside the field
 * (#2824, interface 1.12.0 only): one of the [`SearchField`]'s
 * options. `None`, the default and all an older component sends, is a
 * search with no choice. Left out on the wire when `None`.
 */
field?: SearchField, 
/**
 * The read that asks the source, where the view's list narrows locally
 * (#2974, `knobas:adapter@1.17.0` and later): beside a table column
 * marked `searched` the search's box narrows the rows held and reads
 * nothing, and the table's foot offers this way on, which sets `ask`'s
 * key to the words typed and reads. `field`, where given, is drawn with
 * it. Battery clause 41. Left out when `None`.
 */
ask?: SearchAsk, };

/**
 * A source action a [`Block::Form`] sends (spec #2870): *Save*, which is
 * queued on the form's target, and *Test* (#2874).
 */
export type FormAction = { 
/**
 * The source action's id, one the descriptor declares in
 * [`SourceDescriptor::source_actions`](crate::SourceDescriptor::source_actions)
 * (battery clause 46).
 */
id: string, 
/**
 * The button's words. `None` is the shell's *Save* or *Test*. Left out
 * when `None`.
 */
label?: string, 
/**
 * Why it can't be pressed now, as a [`ViewAction`]'s `disabled` says:
 * the source's answer, drawn as the button's tooltip. Left out when
 * `None`.
 */
disabled?: string, 
/**
 * *Save*'s **ask** (spec #2879, #2882, `knobas:adapter@1.16.0` and
 * later): the head of the sentence the shell asks once on the press,
 * in the adapter's words, such as *Recover transfer T-4711*. The shell
 * completes it with the changed fields by their labels: *Recover
 * transfer T-4711 with changes to status?* Not blank (battery clause
 * 49). `None`, the default, asks nothing. A component built against an
 * earlier minor has it dropped by the host. Left out when `None`.
 */
ask?: string, };

/**
 * One field of a [`Block::Form`] (spec #2870, #2872): an id, a label, what it
 * says under and beside itself, whether the reader may change it, and its
 * kind with its value as the source holds it. A queued *Save* carries the
 * changed fields' new values by `id`.
 */
export type FormField = { 
/**
 * The name *Save* hands the field's value on under, in the source's own
 * words. Not blank, apart from the form's other fields', and neither `id`
 * nor one that starts with `knobas:` (battery clause 46).
 */
id: string, 
/**
 * What the reader sees, in their language. Not blank (clause 46).
 */
label: string, 
/**
 * A line under the field, what it is for. Left out when `None`.
 */
description?: string, 
/**
 * A short word beside the field, such as its unit (`km/h`). Left out
 * when `None`.
 */
hint?: string, 
/**
 * The reader can't change it: drawn as its value, never edited. Left out
 * when `false`.
 */
read_only?: boolean, 
/**
 * How it asks, and the value the source holds.
 */
kind: FormKind, };

/**
 * A [`FormField`]'s kind and its value as the source holds it, internally
 * tagged (`{"type": "number", "value": "40"}`), a union on `type` in the
 * TypeScript mirror as [`FieldKind`] is. *Save* hands every value on as
 * text: on/off as `"true"` or `"false"`.
 *
 * - `text`: one line.
 * - `long_text`: several lines, drawn as a plain text area.
 * - `number`: text the shell checks as a number before *Save* sends it; the
 *   value as read is a number, or empty for none (battery clause 46).
 * - `choice`: one of `options`, by its value, which is among them (clause
 *   46).
 * - `on_off`: a switch.
 * - `secret` (#2875): no value, only whether one is set. A form that holds
 *   one saves by a source action the descriptor declares direct and no
 *   check (clause 46), since a *Save* that changes it is sent directly.
 */
export type FormKind = { "type": "text", value: string, 
/**
 * A value the adapter proposes to stand as an edit (#3019,
 * `knobas:adapter@1.18.0` and later). Left out when `None`.
 */
proposed?: string, } | { "type": "long_text", value: string, proposed?: string, } | { "type": "number", value: string, proposed?: string, } | { "type": "choice", value: string, options: Array<ChoiceOption>, proposed?: string, } | { "type": "on_off", value: boolean, proposed?: boolean, } | { "type": "secret", set: boolean, } | { "type": "loose_file", file: LooseFile, };

/**
 * Where a [`Block::Form`]'s proposed values come from (#3019,
 * `knobas:adapter@1.18.0` and later): drawn over the form with *Nothing is
 * saved yet.* and *Dismiss*, the view state *Dismiss* and *Reset* return to,
 * and any secret fields the proposed version had differently that stay as they
 * are.
 */
export type FormProposal = { 
/**
 * Where the proposed values come from, in the adapter's words, such as
 * `"The values of 24.06.2025, 08:28."` or `"The values of version 1."`.
 * Not blank (battery clause 53).
 */
from: string, 
/**
 * View state on the form's page and path that drops the proposal, opened
 * by *Dismiss*, *Reset*, and once a *Save* lands. Sets only keys the page
 * names (battery clause 53). Left out when `None`.
 */
dismiss?: { [key in string]: Array<string> }, 
/**
 * Field ids of `secret` fields on this form that differed in the proposed
 * version and stay as they are, since no view holds a secret. Each names
 * a `secret` field of the form, once (battery clause 53). Left out when
 * empty.
 */
unchanged_secrets?: Array<string>, };

/**
 * The `git` knobas runs at a checkout, as Settings › Checkouts says it.
 *
 * Where it is and nothing more: knobas runs git only for `status`, `diff`
 * and `clone` (ADR-0021, ADR-0026, ADR-0023), so it does not ask git its
 * version.
 *
 * - `found`: The `git` on `PATH`.
 * - `no_git`: None, or Apple's shim without the Command Line Tools.
 * - `failed`: The Command Line Tools probe did not answer.
 *
 * Issue #844.
 */
export type GitFound = { "status": "found", path: string, } | { "status": "no_git" } | { "status": "failed", reason: string, };

/**
 * How many rows of the set one [`AttentionGroup`] holds.
 */
export type GroupTally = { group: AttentionGroup, count: number, };

/**
 * What a name held at one moment (spec #2857): text, or a loose file.
 */
export type HeldValue = { "type": "text", 
/**
 * Source text, at most [`VALUE_TEXT`] bytes.
 */
text: string, 
/**
 * The adapter cut it. Left out when false.
 */
cut?: boolean, } | { "type": "file", 
/**
 * The same file may stand in several values of a view.
 */
file: LooseFile, 
/**
 * Gives the chip's words and the address a press opens.
 */
opens: PageLink, 
/**
 * A short quiet tag drawn beside the chip's words, and in place of
 * them in a list's entry (`[0000] 418`), to tell two files of one
 * name apart (#2973, `knobas:adapter@1.17.0` and later): e.g. the
 * end of a message's id. Not blank, at most [`FILE_TAG_MOST`]
 * characters (battery clauses 38 and 44). Left out when `None`.
 */
tag?: string, };

/**
 * One `@@` hunk.
 */
export type Hunk = { 
/**
 * The `@@ -a,b +c,d @@ context` line as the server sent it.
 */
header: string, lines: Array<DiffLine>, };

/**
 * The seven kinds of demand the inbox distinguishes.
 *
 * Serialized as its stored spelling, which is also the first half of every
 * [`InboxItem::key`]. **No CHECK pins it**: no column holds a category,
 * because no table holds an item -- `knobas.inbox_state` stores the composed
 * key as opaque text and nothing constrains it. It is declared with
 * [`crate::closed_vocabulary!`] all the same (#1989), for the rest of what the
 * macro gives: `ALL` and `as_str` from the variant list, so a category cannot
 * be missing from `ALL`, and the codec the stream's statement decodes its
 * computed `category` column through.
 *
 * - `review_request`: Somebody is waiting on your review of a pull request.
 * - `mention`: Somebody wrote your name at you.
 * - `failed_build`: A build on your work went red.
 * - `new_assignment`: Work arrived: a ticket somebody else pointed at you.
 * - `credential_expiry`: A credential knobas holds stops working soon.
 * - `failed_sign_in`: A source refuses knobas' sign-in, or knobas holds no
 *   credential for it, so it takes nothing until somebody acts.
 * - `alert`: A monitor watching something in the estate is down or slow, and a
 *   context holds the asset it watches.
 *
 * The shell's union is generated from this enum, so a category added here
 * makes a total `switch` over it fail `svelte-check` rather than fall through
 * to a label nobody notices.
 */
export type InboxCategory = "review_request" | "mention" | "failed_build" | "new_assignment" | "credential_expiry" | "failed_sign_in" | "alert";

/**
 * One line of the stream, with the actions this source can really perform.
 *
 * **Nested, not flattened** -- `{item, actions}` -- which is #53's ratified
 * shape for exactly this pairing and is recorded there as a decision rather
 * than a habit: the item is `knobas_core`'s record and the actions are this
 * crate's answer about it, and a flattened bag would make a later reader
 * guess which half a field came from.
 */
export type InboxEntry = { item: InboxItem, 
/**
 * `knobas_source::WriteOp` identifiers, in the order the category asks
 * for them, filtered to what this item's source declares.
 *
 * Empty is a real answer and not a missing one: a credential expiry has
 * nothing to ask a source for, and a source with no write capability
 * offers nothing on any of its items. *Open*, *snooze* and *done* are not
 * in here -- they are knobas' own and always available.
 *
 * Best first; dispatch one with `submit_write`. **Render exactly these and
 * no others**: an op absent from this list is one the source cannot
 * perform, and a button for it would fail on press.
 */
actions: Array<string>, };

/**
 * One line of the stream.
 *
 * Everything a reader needs to judge an item without opening it (#45, story
 * 7): which source it came from, what it is about, and why it is here.
 *
 * **Derived, not stored.** There is no inbox table: every field here is
 * computed from the mirror when the stream is read, which is why an item
 * leaves on its own when the thing it was about is resolved at the source.
 */
export type InboxItem = { 
/**
 * `'<category>:<subject>'` -- what snooze and done are keyed on, and what
 * the interface hands back when the user answers.
 *
 * Stable across syncs: the category is a fixed word and the subject is an
 * entity id (or a source id, for a credential expiry or a failed
 * sign-in). The shell never
 * composes one: it hands back the string it was given, to
 * `snooze_inbox_item` and `complete_inbox_item`.
 */
key: string, 
/**
 * Which demand this is. Decoded from the statement's text column so the
 * wire form is the enum rather than a bare string.
 */
category: InboxCategory, 
/**
 * The source that owes this item -- a `source_config.id`, which is also
 * the entity namespace.
 */
source_id: string, 
/**
 * The entity to open. `None` only for credential expiry and a failed
 * sign-in, whose subject is a source and not an entity: the inbox is a
 * way in, not a dead end (story 8), and an item with no entity behind it
 * says so by carrying none rather than by pointing somewhere wrong.
 *
 * An item with no entity has no *Open*, and that is honest rather than
 * incomplete.
 */
entity_id: string | null, 
/**
 * The entity's kind, for the monogram. `None` with `entity_id`.
 */
kind: string | null, 
/**
 * What the item is about, in the source's own words.
 *
 * Raw source text. Render it as text, never as markup (gotcha 7).
 */
title: string, 
/**
 * Why this is in the stream, as a sentence -- produced by the rule, not
 * re-rendered from the category at display time. The same discipline
 * `suggest::SuggestionEntry::reason` gets: a demand whose reason cannot
 * be shown is not shippable.
 *
 * Also raw text.
 *
 * **It leads with the subject or stays short (F-115).** Where the reason
 * names the subject, the subject is its first word (*knobas-jira is down*,
 * *Payout_IntegrationTests #1187 failed*); what would bury it goes in
 * [`detail`](Self::detail).
 */
reason: string, 
/**
 * What the row says after the subject, on its second line: an alert's
 * asset path above the asset, a failed build's own status text. Reachable
 * without leading the row (F-115). Raw text; absent on the wire where a
 * rule has none.
 */
detail?: string, 
/**
 * When the item last moved. The stream's ordering, and what *done* is
 * measured against.
 *
 * RFC 3339 on the wire.
 */
occurred_at: string, 
/**
 * Where a human reads this in the source's own UI, when the mirror knows.
 */
web_url: string | null, 
/**
 * When this item comes back, for the rows on the snoozed shelf. `None` on
 * the stream itself.
 *
 * RFC 3339 on the wire.
 */
snoozed_until: string | null, };

/**
 * Which shelf a read wants.
 *
 * Serialized snake_case because it crosses the IPC boundary as a command
 * argument: the inbox view and the snoozed panel are one read with one
 * predicate, and asking for the shelf by name is what keeps them from
 * becoming two statements that can disagree about what "snoozed" means.
 *
 * - `stream`: What needs you now. This is the inbox.
 * - `snoozed`: What you deferred, and when it comes back.
 *
 * One derivation with one predicate, asked for one side or the other, so the
 * two shelves can never overlap or leave a gap.
 */
export type InboxShelf = "stream" | "snoozed";

/**
 * The stream and the snoozed shelf together, and how many need you now:
 * what the window's inbox holds, from one run of the derivation.
 *
 * `count` is the stream's length, the number [`inbox_count`] answers
 * (`crate::commands::entity::inbox_count`): one statement decides both
 * shelves, so the badge cannot disagree with the list under it.
 */
export type InboxShelves = { 
/**
 * What needs you now, newest first: `inbox_items` of the stream.
 */
stream: Array<InboxEntry>, 
/**
 * What you deferred, newest first: `inbox_items` of the snoozed shelf.
 */
snoozed: Array<InboxEntry>, 
/**
 * How many items are on the stream.
 */
count: number, };

/**
 * What a *Mark … as read* covers (ADR-0073).
 */
export type ItemMarkScope = { "type": "items", source_id: string, items: Array<string>, } | { "type": "under", source_id: string, entities: Array<string>, of: Array<UnreadOf>, } | { "type": "source", source_id: string, } | { "type": "page", page: string, };

/**
 * What a *Mark … as read* wrote: what its *Undo* hands back.
 */
export type ItemMarks = { 
/**
 * The items it marked, by entity id; one already read is not among
 * them.
 */
items: Array<string>, 
/**
 * The press's instant, which each of its marks carries.
 */
at: string, };

/**
 * What some items stand at: what a list draws its dots by, and which way
 * each row's menu marks it. An item that cannot be read is in neither.
 */
export type ItemsStand = { unread: Array<string>, read: Array<string>, };

/**
 * One of a parent ticket's own links: the far end.
 */
export type JobLink = { entity_id: string, kind: string, title: string | null, 
/**
 * The state dot on its drawer row (F-036). Absent on the wire where the
 * entity says none.
 */
state?: StateChip, };

/**
 * What a job shows beside its own links (#867): the sets that apply, by
 * name, and the parent behind R-7.3's switch.
 */
export type JobLinkSets = { 
/**
 * The sets that apply, by name.
 */
sets: Array<JobSet>, 
/**
 * `None` with no parent, an epic for one, or R-7.3's switch off.
 */
parent: JobParent | null, };

/**
 * One member of a set that applies to a job (#867): what the drawer's
 * group lists, and whether *Hide here* hid it on this ticket.
 */
export type JobMember = { 
/**
 * The member's kind, one of [`MEMBER_KINDS`]: the row's section.
 */
kind: LinkSetMemberKind, entity_id: string, 
/**
 * The entity's own kind, what the row links by; `None` when knobas has
 * no entity of that id.
 */
entity_kind: string | null, title: string | null, 
/**
 * Hidden on this ticket by *Hide here* (R-7.5).
 */
hidden: boolean, 
/**
 * The state dot on its drawer row (F-036), as the set's editor reads it.
 * Absent on the wire where the entity says none.
 */
state?: StateChip, };

/**
 * The parent whose own links a sub-task shows (R-7.3).
 */
export type JobParent = { 
/**
 * The parent ticket's entity id.
 */
ticket: string, title: string | null, links: Array<JobLink>, };

/**
 * One pipeline on a job, with every reason it is there (#850): branches
 * first, then pull requests, then links, as prototype-6 lists them.
 */
export type JobPipeline = { pipeline_id: string, reasons: Array<PipelineReason>, };

/**
 * One set that applies to a job (R-4.4, R-6.2): the chip's name, the reason
 * (the first of its rules that matches, in the set's order) and its members.
 */
export type JobSet = { id: string, name: string, 
/**
 * The first of its rules that matches the ticket, in the set's order: the
 * reason.
 */
via: LinkSetRuleRow, members: Array<JobMember>, };

/**
 * Display metadata for one entity kind an adapter emits, and whether a full
 * sync of that kind is exhaustive.
 */
export type KindInfo = { 
/**
 * Matches [`SyncItem::kind`], e.g. `"ticket"`.
 */
id: string, 
/**
 * Singular label, e.g. `"Ticket"`.
 */
label: string, 
/**
 * Plural label, e.g. `"Tickets"`.
 */
plural: string, 
/**
 * Two-character monogram for the item chip, e.g. `"JI"`.
 */
monogram: string, 
/**
 * Whether a `cursor: None` sync emits the **complete** current corpus
 * *of this kind*.
 *
 * This is the precondition of the full-sync sweep (interfaces §4.1):
 * after an exhaustive full sync, every row of this source **and this
 * kind** whose `synced_at` predates the run is an item the source stopped
 * returning, and the engine tombstones it -- which is the only way a hard
 * delete upstream ever reaches knobas.
 *
 * `false` says the full sync of this kind is a *window*, not the world:
 * TeamCity emits the newest N builds per configuration, so a sweep after
 * it would tombstone the entire build history on every run. Vanished
 * items of such a kind are never swept, and the mirror keeps what it last
 * saw.
 *
 * **Per kind, not per source** (ADR-0003, ratified 2026-08-27). One
 * adapter routinely walks some kinds exhaustively and budgets others:
 * Gitea enumerates every repository and every branch, but bounds commits
 * and pull requests with `commits_per_repo` / `prs_per_repo`. A single
 * per-source flag forced one answer for all four -- `true` licensed the
 * sweep to tombstone every commit past the cap on every full sync, and
 * `false` left repo-row retirement and branch hard deletes inexpressible.
 *
 * A **budgeted kind is non-exhaustive by definition**; declaring
 * otherwise is the defect class of Jira's `MAX_PAGES` and the 2026-08-25
 * Gitea budget ruling.
 *
 * M2: mock all `true`, Jira `ticket` `true`, Gitea `repo`/`branch`
 * `true` and `commit`/`pr` `false`, TeamCity both `false`. It is a claim
 * the adapter makes about its own read path -- the battery cannot check
 * it without knowing the remote corpus, so the adapter's own integration
 * tests are what hold it honest.
 */
full_sync_exhaustive: boolean, };

/**
 * How many rows of one kind, in one tone, a tile order drew (#680).
 *
 * What a tile's header phrases ("2 open pull requests · 5 branches", "1
 * failing · 7 build configurations"), counted over the whole ordered set
 * rather than the page, as [`EntityPage::total`] is.
 */
export type KindTally = { kind: string, 
/**
 * The tone of the rows' state chip; `None` for rows that have none.
 */
tone: Tone | null, count: number, };

/**
 * One status of a lane: its cards by id, newest first, and its count.
 *
 * Issue #939.
 */
export type LaneColumn = { 
/**
 * As [`MiniBoardColumn::status`].
 *
 * `None` is the terminal group.
 */
status: string | null, 
/**
 * The ids of the cards kept, each in [`MiniBoard::columns`].
 *
 * Newest first, or in the saved view's order.
 */
ids: Array<string>, 
/**
 * How many of the lane's tickets stand in this status, kept or not.
 */
total: number, };

/**
 * What a board's lanes split by (R-3.5): the Tickets view's *Lanes*
 * switch, spelled as a ticket view stores it.
 *
 * - `epic`: The epic: the ticket's path line, as the card draws it.
 * - `issuetype`: The ticket's type.
 * - `label`: The ticket's first label.
 */
export type LaneField = "epic" | "assignee" | "priority" | "issuetype" | "label";

/**
 * A JAR inside the archive.
 */
export type Lib = { 
/**
 * Its entry's name (`BOOT-INF/lib/spring-core-6.1.2.jar`).
 */
entry: string, 
/**
 * From its file name: `spring-core`, `6.1.2`.
 */
name: string, version: string | null, size: number, };

/**
 * One comment of a [`LineThread`]. Source text, like every string of a view:
 * `body` is the source's Markdown, drawn by the shell's one Markdown
 * component, sanitized (ADR-0020 rule 5, #2261).
 */
export type LineComment = { 
/**
 * Who wrote it, as the source names them (a login): what the app
 * compares with the source's configured username.
 */
author: string, 
/**
 * The name to call [`author`](Self::author) by, the profile's name where
 * the source keeps one (F-107); absent on the wire where the login is
 * the only name, and the shell then draws the login.
 */
author_name?: string, body: string, 
/**
 * When, as the source's RFC 3339 instant; `None` where it sent none.
 */
at: string | null, };

/**
 * What a [`ViewAction`] does with the reader's pending line comments (issue
 * #709). The comments are the shell's -- written on a commentable
 * [`Block::Diff`] and kept until sent or discarded -- and the action only
 * says whether they go with it.
 *
 * - `none`: The action never sends them (*Comment…*, *Merge…*).
 * - `sends`: The action sends them when there are some, and is drawn either
 *   way (*Approve…*, *Request changes…*): its dialog lists what goes with it.
 * - `requires`: The action sends them and is drawn only while there are some
 *   (*Submit review…*, a review that is the comments and nothing else).
 */
export type LineComments = "none" | "sends" | "requires";

/**
 * One conversation on one line of a file's diff (issue #709, `CONTEXT.md`
 * **Line thread**): the comments a review left there, oldest first.
 *
 * `line` counts on `side`, as a [`ReviewComment`](crate::ReviewComment)'s
 * does: the file as it was (`old`) or as it becomes (`new`). The shell draws
 * the thread under the line holding that number on that side.
 *
 * **Outdated is the source's answer** (ADR-0007): the line is no longer in
 * this diff as it was when the comment was made -- gone, or another text in
 * its place since a later push. An outdated thread is drawn muted at the end
 * of its file, never on a line it was not written about.
 */
export type LineThread = { side: ReviewSide, line: number, outdated: boolean, comments: Array<LineComment>, 
/**
 * The source's id for the thread, which a reply or a resolve names
 * ([`WriteOp::ReplyToThread`](crate::WriteOp::ReplyToThread),
 * [`WriteOp::ResolveThread`](crate::WriteOp::ResolveThread); #2277);
 * `None` where the source offers neither on it. Absent on the wire
 * reads as `None`.
 */
id: string | null, 
/**
 * Who resolved the thread, as the source names them; `None` while it is
 * open (#2277). The shell draws a resolved thread collapsed. Absent on
 * the wire reads as `None`.
 */
resolved_by: string | null, 
/**
 * The name to call [`resolved_by`](Self::resolved_by) by, as
 * [`LineComment::author_name`] is the author's (F-107). Absent on the
 * wire where the login is the only name.
 */
resolved_by_name?: string, 
/**
 * Whether the source takes a reply on this thread (#2277): Gitea places
 * a reply by line on the current head, so an outdated thread takes none.
 * Absent on the wire reads as `false`.
 */
replies: boolean, 
/**
 * The commit an outdated thread was written on, its whole sha as the
 * source names it (#2318, spec #2234 story 84): where its words still
 * read in context. `None` on a thread that is not outdated, and where
 * the source names none. Absent on the wire reads as `None`.
 */
commit?: string, 
/**
 * An outdated thread's line as it read at [`commit`](Self::commit):
 * the hunk the source kept with the comment, ending on that line
 * (#2318). `None` on a thread that is not outdated, and where the
 * source kept none. Absent on the wire reads as `None`.
 */
hunk?: Hunk, };

/**
 * The end of a link that the reader is **not** looking at.
 *
 * A link row carries two ids and nothing else, and an id is not something a
 * person recognises: the panel has to say *what* was linked (spec §5a, #40's
 * story 9). Resolved here rather than by a second read per row, because a
 * detail view drawing ten links would otherwise make ten round trips.
 */
export type LinkEnd = { 
/**
 * `"<namespace>:<key>"`: the address a row navigates to.
 */
entity_id: string, kind: string, 
/**
 * The entity's own title. Untrusted source text: render it as text.
 *
 * Never as markup (gotcha 7).
 */
title: string, 
/**
 * Set when the source withdrew this entity.
 *
 * Not a filter -- a *fact* the reader is shown. A link may point at
 * something that vanished upstream, and hiding it would be a link that
 * dangles silently (#40's story 10).
 *
 * RFC 3339 on the wire. Not a reason to hide the row: §5a keeps the entity
 * so a link never dangles, and the panel marks it instead.
 */
deleted_at: string | null, 
/**
 * The state dot on its row in the Connections drawer (F-036): what the far
 * end's own declared state says, or an asset's health. Not read here,
 * because [`entries_of`] binds no declarations and most of its readers
 * draw no dot; `get_entity` fills it for a ticket. Absent on the wire
 * otherwise, and where the far end declares no state.
 */
state?: StateChip, };

/**
 * One link, as a detail view draws it: the record, and its other end.
 *
 * Which end `other` holds depends on whose detail was read: `A -> B` hydrates
 * `B` on A's panel and `A` on B's. Direction and the inverse-label wording are
 * the frontend's (`detail/relations.ts`), computed from `link.from_id` against
 * the entity being viewed.
 */
export type LinkEntry = { link: LinkRow, 
/**
 * The end that is not the entity this was read for.
 *
 * Which end that is depends on who is reading, which is why this cannot
 * be resolved once and cached on the row: `A -> B` hydrates `B` on A's
 * detail and `A` on B's.
 */
other: LinkEnd, };

/**
 * One active link, as seen from either of its ends.
 */
export type LinkRow = { id: string, from_id: string, to_id: string, 
/**
 * What kind of link this is: `"related"` unless one was named.
 *
 * Always **lower case**: the backend folds it on write, so `Blocks` and
 * `blocks` are one relation and one panel group rather than two. Key the
 * curated list and the inverse-label lookup on this spelling; capitalize
 * for display from the whole string.
 */
relation: string, 
/**
 * Where the link came from:
 *
 * - `manual`: Drawn by the user.
 * - `suggested`: Proposed by knobas and confirmed by the user.
 * - `imported`: Restored from an export.
 * - `source`: Mirrored from a relation the source system already states.
 * - `implied`: Drawn by knobas as a consequence of what the user wrote: a
 *   note's `[[ref]]` links are the population (`crate::note`'s
 *   `reconcile_refs`, which owns every row of this origin).
 */
origin: "manual" | "suggested" | "imported" | "source" | "implied", 
/**
 * Why the link exists, in the user's own words -- `None` unless one was
 * given.
 *
 * The column has been in the schema since `0001` and reached nothing
 * until Links v1 wired it through (#40): store row, DTO, TypeScript
 * mirror. Nullable rather than defaulted to `""`, because "no reason
 * recorded" and "a reason recorded as nothing" are different facts and
 * only one of them is worth a line in the panel.
 */
note: string | null, created_by: string, 
/**
 * RFC 3339 on the wire.
 */
created_at: string, 
/**
 * When the user said yes -- and, by being `None`, the whole difference
 * between a link and a [proposal](crate::suggest).
 *
 * A row this is `None` on is a suggestion knobas made and nobody has
 * accepted. It is not in the graph: [`entries_of`] reads
 * `knobas.confirmed_link`, which cannot contain it, and the tray reads
 * `knobas.proposed_link`, which cannot contain anything else. Every link
 * that predates migration `0007` carries its own `created_at` here.
 *
 * RFC 3339 on the wire. A confirmed row is in `EntityDetail.links` and
 * never in `roomSuggestions`; an unconfirmed one the other way round, and
 * the two reads cannot overlap. Every link drawn by hand is confirmed the
 * moment it is written.
 */
confirmed_at: string | null, 
/**
 * The named detection rule that proposed this link, or `None` for one a
 * person drew.
 *
 * Deliberately not a closed vocabulary: rules are expected to grow, and a
 * constrained column would make each new one a migration. The *class*
 * below is the closed axis.
 *
 * Examples: `"branch_name_key"`, `"similar_text"`. Branch on `rule_class`,
 * and show `rule` only as provenance: a closed list in the shell would
 * have to ship before a new detector could.
 */
rule: string | null, 
/**
 * Which class of evidence [`rule`](Self::rule) is, or `None` for a link a
 * person drew.
 *
 * The axis a reader calibrates trust on and the one a badge should show:
 * `exact_key` is "the two ends name each other", `similarity` is a guess
 * from overlapping text, `source_relation` is a relation the source system
 * already states.
 */
rule_class: "exact_key" | "similarity" | "source_relation" | null, 
/**
 * Why knobas proposed this link, in the detector's own words -- "the
 * branch name contains PAY-231".
 *
 * Stored, not rendered from [`rule`](Self::rule) at display time: a
 * suggestion whose reason cannot be shown is not shippable (#41), and a
 * reason assembled by whichever surface happens to draw it is one that
 * can be missing from the next surface. `link_proposal_chk` (migration
 * `0007`) refuses an unconfirmed row without one.
 *
 * `None` for a link a person drew. Raw text: render it as text.
 */
reason: string | null, };

/**
 * One set, as its editor draws it (R-7.7): the row, and the tickets it shows
 * on now (*Shows on N tickets now*).
 */
export type LinkSetDetail = { 
/**
 * The tickets it shows on now, in key order.
 */
shows_on: Array<RuleTicket>, 
/**
 * A slug: `#/sets/<id>` opens the set.
 */
id: string, name: string, description: string, members: Array<LinkSetMemberRow>, 
/**
 * Its patterns, in order (#868).
 */
patterns: Array<LinkSetPatternRow>, rules: Array<LinkSetRuleRow>, 
/**
 * How many live tickets its rules match now.
 */
tickets: number, 
/**
 * How many of those are yours.
 */
mine: number, };

/**
 * What `save_link_set` takes: the whole set, members and rules in order.
 */
export type LinkSetDraft = { 
/**
 * `None` makes a new set with an id from its name; an id saves over that
 * set.
 */
id: string | null, name: string, description: string, members: Array<LinkSetMember>, 
/**
 * The patterns, in order, after the fixed members. Absent reads as
 * none, so a draft written before #868 still saves.
 */
patterns: Array<LinkSetPattern>, rules: Array<LinkSetRule>, };

/**
 * R-7.10's hint (#870): "You linked Dashboard_Build by hand to PAY-240 and 2
 * more tickets under PAY-200. Add it to Payout stack?"
 *
 * An item linked by hand to two or more tickets under the epic a set's rule
 * names, which the set does not hold yet.
 */
export type LinkSetHint = { set_id: string, set_name: string, 
/**
 * The epic the set's rule names, a ticket entity id.
 */
epic: string, 
/**
 * What *Add to …* adds: the item, as a member of its kind.
 */
member: LinkSetMember, 
/**
 * The item's title.
 */
title: string, 
/**
 * The tickets under the epic it is linked to by hand, in key order.
 */
tickets: Array<string>, };

/**
 * One fixed member: an entity of one of [`MEMBER_KINDS`].
 */
export type LinkSetMember = { kind: LinkSetMemberKind, entity_id: string, };

/**
 * [`MEMBER_KINDS`] as the generated TypeScript's `LinkSetMemberKind` union
 * (#1326): what a link-set member can be, R-7.7's five panels. Never built:
 * the wire carries the kind as a string, checked against the list, and this
 * enum only names the union a member's `kind` is in the shell.
 * `the_kind_unions_are_the_kind_lists` pins it to the list.
 */
export type LinkSetMemberKind = "repo" | "pipeline" | "page" | "asset" | "monitor";

/**
 * A member as the views draw it: a fixed member, or one item a pattern
 * matches.
 */
export type LinkSetMemberRow = { kind: LinkSetMemberKind, entity_id: string, 
/**
 * The item's title, or `None` when knobas has no entity of that id.
 */
title: string | null, 
/**
 * The line beside the name (#1008): for an asset its type and
 * environment; for a mirrored item its declared chain of groups (a
 * pipeline's project path), else its declared project and parent chain
 * (a page's space and path). `None` where nothing is declared.
 */
line: string | null, 
/**
 * The dot (#1008): a pipeline's newest run's declared state, a mirrored
 * item's own declared state, an asset's health. `None` draws no tone.
 */
state: StateChip | null, };

/**
 * One pattern member (R-7.2): a kind of [`PATTERN_KINDS`] and a query in the
 * search grammar that reads as a [`knobas_search::Pattern`].
 *
 * Issue #868. For pipelines and pages; the query reads like `project:Payouts
 * name:Payout_*`.
 */
export type LinkSetPattern = { kind: LinkSetMemberKind, query: string, };

/**
 * What the pattern dialog shows (R-7.7, "Matches now: N"): what the query
 * would match, the projects to pick from, and why the query is not a
 * pattern, if it is not.
 */
export type LinkSetPatternPreview = { count: number, matches: Array<LinkSetMemberRow>, projects: Array<LinkSetPatternProject>, 
/**
 * `None` for a query that is a pattern; then *Add pattern* saves it.
 */
refusal: string | null, };

/**
 * A project or space the items of a pattern's kind sit in, for the
 * pattern dialog's dropdown.
 */
export type LinkSetPatternProject = { source_id: string, key: string, name: string | null, 
/**
 * The project's chain of names, outermost first and ending in its own
 * (#1019: `Payments`, `Payouts`); empty for a source whose projects do
 * not nest.
 */
path: Array<string>, };

/**
 * A pattern member as the editor draws it: its query and what it matches
 * now, "(N match now)".
 */
export type LinkSetPatternRow = { kind: LinkSetMemberKind, query: string, 
/**
 * How many live items it matches now.
 */
count: number, 
/**
 * The first [`MATCHES_SHOWN`] of them, by title.
 */
matches: Array<LinkSetMemberRow>, };

/**
 * One set, as the Link sets view lists it (R-7.6).
 */
export type LinkSetRow = { 
/**
 * A slug: `#/sets/<id>` opens the set.
 */
id: string, name: string, description: string, members: Array<LinkSetMemberRow>, 
/**
 * Its patterns, in order (#868).
 */
patterns: Array<LinkSetPatternRow>, rules: Array<LinkSetRuleRow>, 
/**
 * How many live tickets its rules match now.
 */
tickets: number, 
/**
 * How many of those are yours.
 */
mine: number, };

/**
 * One rule (R-7.1): a ticket entity id for `epic`, `parent` and `manual`;
 * `<source id>:<project key>` for `project`.
 */
export type LinkSetRule = { kind: LinkSetRuleKind, value: string, };

/**
 * [`RULE_KINDS`] as the generated TypeScript's `LinkSetRuleKind` union
 * (#1326): what a rule matches on, R-7.1. Never built, as [`MemberKind`]
 * is not, and pinned to the list by the same test.
 */
export type LinkSetRuleKind = "epic" | "parent" | "project" | "manual";

/**
 * A rule as the views draw it.
 */
export type LinkSetRuleRow = { kind: LinkSetRuleKind, value: string, 
/**
 * The rule's ticket's title, or its project's name; `None` when knobas
 * has none.
 */
title: string | null, };

/**
 * One directory of a tree read at a checkout (the big-folder pass of PR
 * #2479, 2026-11-13): what *Files* draws for a folder, read when it opens,
 * instead of the whole tree at the tab's open.
 */
export type LocalDir = { 
/**
 * The whole sha the tree was read at.
 */
commit: string, 
/**
 * When the mirror last stored that tip (RFC 3339), for a read at the
 * mirror's tip; `None` for a read at a commit named.
 */
as_of: string | null, 
/**
 * The directory, from the top (`""` the top itself).
 */
dir: string, 
/**
 * Its entries, each by its whole path, in git's order.
 */
entries: Array<LocalEntry>, 
/**
 * Every entry of the directory is here. `false` only where the read of
 * a tree past [`KEPT_CAP`] was cut in or before it: the shell reads it
 * from the source instead.
 */
complete: boolean, };

/**
 * One entry of a tree read at a checkout.
 *
 * The smoothness pass (PR #2479).
 */
export type LocalEntry = { 
/**
 * The whole path from the top (`src/lib.rs`).
 */
path: string, kind: EntryKind, 
/**
 * A file's size in bytes; `None` for a directory or a submodule.
 */
size: number | null, };

/**
 * Every file of a tree read at a checkout, by its whole path (the big-folder
 * pass): what *Go to file* filters.
 */
export type LocalPaths = { 
/**
 * The whole sha the tree was read at.
 */
commit: string, 
/**
 * The files and links, in git's order.
 */
entries: Array<LocalEntry>, 
/**
 * The read stopped at [`KEPT_CAP`].
 */
truncated: boolean, };

/**
 * A repository's whole tree at one commit, as its checkout holds it.
 *
 * The smoothness pass (PR #2479).
 */
export type LocalTree = { 
/**
 * The whole sha it was read at: the mirror's tip of the branch.
 */
commit: string, 
/**
 * When the mirror last stored that tip (RFC 3339): how old the guess
 * that it is still the tip is.
 */
as_of: string | null, 
/**
 * Every directory and file, in git's order.
 */
entries: Array<LocalEntry>, 
/**
 * [`ENTRY_CAP`] or the read's own cap stopped it short.
 */
truncated: boolean, };

/**
 * One line of a log.
 */
export type LogLine = { 
/**
 * Its place in the whole log, from 1.
 */
number: number, 
/**
 * The time the source stamped it with, as the source wrote it (`10:06:12`).
 */
time: string | null, 
/**
 * The line, without the source's stamp and status marks.
 */
text: string, 
/**
 * `err` or `warn` where the source marked the line so; `None` otherwise.
 */
tone: Tone | null, 
/**
 * The index into [`RunLog::steps`] of the step the line belongs to;
 * `None` for a line before, between or after the steps.
 */
step: number | null, };

/**
 * One step of a run, as a range of its log's lines.
 */
export type LogStep = { 
/**
 * The step's name as the source gave it.
 */
name: string, 
/**
 * The step's first line (its heading) and its last, both in the whole log.
 */
first: number, last: number, 
/**
 * How long it took, in seconds, where the log's stamps say.
 */
seconds: number | null, 
/**
 * `err` when a line in it is an error, else `warn` when one is a warning.
 */
tone: Tone | null, };

/**
 * The time one account logged on a ticket, in seconds (#2403): its entries
 * in the declared worklog, summed.
 */
export type LoggedBy = { 
/**
 * The account, as the source spells it: matched against the configured
 * username as the assignee is.
 */
author: string, seconds: number, };

/**
 * What a view that names a loose file answered for (spec #2838, #2842): an
 * address on the adapter's page (`{"page": PageAddress}`), or an item's
 * detail (`{"item": "<source>:<key>"}`). [`Source::loose_bytes`](crate::Source::loose_bytes)
 * is handed it back with the loose file's key.
 */
export type LooseAt = { "page": PageAddress } | { "item": string };

/**
 * A loose file (spec #2838, ADR-0069; CONTEXT.md *loose file*): a file in no
 * repository that a view names and the source hands over only on a press,
 * through [`Source::loose_bytes`](crate::Source::loose_bytes). A view never
 * carries a byte of its content, so a held read (`sync.held_read`) keeps
 * its name, path and size and nothing else.
 */
export type LooseFile = { 
/**
 * The adapter's own name for it, which the byte read is handed back:
 * for an integration server's message, its id. Not empty, and apart
 * from every other loose file the view lists (battery clause 43); a
 * [`HeldValue`] may name one again.
 */
key: string, 
/**
 * The path the adapter composes, which the viewer shows and the
 * renderer defaults match as a file's: for a message, its scenario and
 * its variable (`Shipping/desadvIn`). The same on every read and for
 * every item that has the file, since a step from item to item keeps the
 * file at the path shown: so it has an ending only where that is known
 * before the bytes are read. Not empty (battery clause 43).
 */
path: string, 
/**
 * Its media type where known (`application/xml`): the renderer it opens
 * with where no default's pattern matches its path. Left out when
 * `None`.
 */
content_type?: string, 
/**
 * Its size in bytes where known. Left out when `None`.
 */
size?: number, 
/**
 * Whether its bytes never change: a message once written is never
 * written again, and a new version is a new loose file. Left out when
 * `false`.
 */
unchanging?: boolean, 
/**
 * The key of the loose file this one follows, where there is one: a
 * message written again follows the one written before it, and the
 * viewer offers *Compare with before* on it (#2848). Among the files a
 * file list names, one that a list of the same view names too (battery
 * clause 43); a [`HeldValue`]'s is not read. Left out when `None`.
 */
follows?: string, 
/**
 * The item it is, where the source keeps it as one (#2843): for a
 * message a server no longer has, the item of a message kind whose
 * payload holds its bytes. Where the mirror holds that item live,
 * knobas hands its payload to the byte read, and never reads it itself
 * (ADR-0007). Its kind is one of the descriptor's `entity_kinds`
 * (battery clause 43). Left out when `None`.
 */
item?: LooseItem, };

/**
 * The item a [`LooseFile`] is (#2843): its kind, one of the source's, and
 * its key, as the sync emits it (`EntityRef::key`).
 */
export type LooseItem = { kind: string, key: string, };

/**
 * What a [`PictureMark`] says in the dialog's pane (spec #2939, #2949):
 * facts, as a facts block's, and the chips of what it called. Not empty,
 * each fact labelled, each chip worded and on the page's keys (battery
 * clause 45). The adapter hands it, so the dialog says what a step did on
 * a tab with no values by step block.
 */
export type MarkDetail = { 
/**
 * Absent on the wire reads as empty; left out when empty.
 */
facts?: Array<Fact>, 
/**
 * Absent on the wire reads as empty; left out when empty.
 */
called?: Array<Chip>, };

/**
 * What a *Mark … as read* covers (ADR-0063): every run, the runs of a set of
 * pipelines, runs by id, or any union of them. *Everything* needs no list
 * from the page, so a press before the pipeline list has loaded marks what
 * it says (#2555).
 */
export type MarkScope = { 
/**
 * Every run of every live pipeline.
 */
everything: boolean, 
/**
 * The live pipelines whose runs it covers, by entity id.
 */
pipelines: Array<string>, 
/**
 * Runs by entity id, whatever their state: a live run named here is
 * marked.
 */
runs: Array<string>, };

/**
 * The shape of what a [`PictureMark`] marks (#2902), within the mark's box.
 * The shell draws its outline in the mark's tone, the line 2 px wide at
 * every scale, fills it with a light tint of the tone, and puts the badge
 * where the shape begins.
 */
export type MarkShape = "box" | "ellipse" | "diamond";

/**
 * One artifact's Maven coordinates, found inside the archive.
 */
export type Maven = { group: string, artifact: string, version: string, 
/**
 * `pom.xml`'s `<name>`, where it has one.
 */
name: string | null, description: string | null, packaging: string | null, 
/**
 * The folder it was found in (`META-INF/maven/org.x/y/`).
 */
path: string, };

/**
 * One field or method.
 */
export type Member = { annotations: Array<string>, 
/**
 * `public static final`, in the order the language writes them.
 */
modifiers: string, 
/**
 * A method's type parameters (`<T>`), or empty.
 */
type_params: string, 
/**
 * The field's type, the method's return type, empty for a constructor.
 */
ty: string, name: string, 
/**
 * A method's parameters as written (`String id, int limit`); `null` for a field.
 */
params: string | null, 
/**
 * What a method declares it throws.
 */
throws: Array<string>, 
/**
 * A constant's value as source would spell it (`42`, `"x"`).
 */
value: string | null, deprecated: boolean, 
/**
 * An enum's constant.
 */
constant: boolean, };

/**
 * One room's tickets as the mini board draws them.
 *
 * Issue #177.
 */
export type MiniBoard = { 
/**
 * The observed status columns, in display order: the four of [`LEADING`]
 * first where the corpus shows them, every other observed status after
 * them alphabetically, and the terminal group last.
 */
columns: Array<MiniBoardColumn>, 
/**
 * Per source that put a card on this board, the statuses its own corpus
 * shows -- what the ticket detail's status select falls back to when the
 * workflow read fails (#179, and #498 for why it is the fallback rather
 * than the offer).
 */
sources: Array<SourceStatuses>, 
/**
 * The board in lanes (#939), when it was asked for in lanes
 * ([`Scope::lanes`]); empty otherwise. Biggest first. Each lane names
 * its cards by id; the cards themselves are in [`Self::columns`], once.
 */
lanes: Array<MiniBoardLane>, 
/**
 * How many lanes there are past [`Self::lanes`], which a read that
 * asked for its first lanes ([`Lanes::first`]) did not send.
 */
more_lanes: number, 
/**
 * The cards in the order a list sorted on the server draws them
 * ([`Page::sort`], ux18), by id; absent on every other read, whose
 * columns keep their own order.
 */
order?: Array<string>, };

/**
 * One ticket on the board.
 *
 * Issue #177.
 */
export type MiniBoardCard = { 
/**
 * The ticket's stable in-app address, which is what a click opens.
 */
entity_id: string, 
/**
 * Which source this ticket came from -- the same source whose statuses
 * [`MiniBoard::sources`] lists.
 */
source_id: string, 
/**
 * The source's own key for it (`PAY-231`), i.e. `entity_id` past its
 * namespace.
 */
key: string, title: string, 
/**
 * The ticket's own status, in the source's words (#1423): the status
 * it stands in on [`read_scoped`]'s board, carried on the card because
 * a saved view's column gathers several statuses under the view's name
 * ([`MiniBoardColumn::status`]). `None` for the terminal group.
 */
status: string | null, 
/**
 * `None` where the record carries no readable priority; see
 * [`priority_read!`].
 *
 * The card omits it rather than guessing (ADR-0007).
 */
priority: string | null, 
/**
 * The ticket's type in its source's words (`Story`, `Bug`), at the
 * declared `issue_type` path (#810); `None` on a miss, drawn as nothing.
 */
issue_type: string | null, 
/**
 * The account it is assigned to, at the declared `assignee` path, in the
 * spelling the source uses for an account; `None` for an unassigned
 * ticket and on a miss.
 */
assignee: string | null, 
/**
 * The name to call that account by, at the declared `assignee_name` path
 * (F-107), so the card's avatar is the one a ticket's page draws. Absent
 * where the account is the only name; never matched against anything.
 */
assignee_name?: string, 
/**
 * When the source last changed it, or `None` where it never said.
 *
 * RFC 3339 on the wire.
 */
updated_at: string | null, 
/**
 * The ticket's declared parent chain as one line (its epic, for Jira):
 * `knobas_core::path_line_read!`, the line every other row draws.
 *
 * `None` where no parent is declared or it misses.
 */
path: string | null, 
/**
 * The title of the item its direct parent names (#894): the epic's
 * name beside [`Self::path`]'s key, `PAY-200 Payout reliability`. The
 * parent's last declared position, its first name; the mirrored live
 * item of the parent's kind at `<source>:<name>` in the same source,
 * and only if that item answers to the name as its declarations say.
 * `None` for a ticket with no parent, an epic the mirror does not hold,
 * and an item that does not answer to the name (ADR-0007).
 */
parent_title: string | null, 
/**
 * Whether [`Self::assignee`] is one of the configured usernames
 * ([`Scope::identity`]), ignoring case. `false` when no identity was
 * given ([`read`], [`read_capped`]); the `mini_board` command always
 * gives it, and the rooms' tile simply does not draw it.
 */
mine: boolean, 
/**
 * The labels it carries, at the declared `labels` path (#811's field),
 * in the record's order; empty on a miss. The Tickets view's *Label*
 * lanes read the first (#813, R-3.5).
 */
labels: Array<string>, 
/**
 * How many comments it has, at the declared `comment_count` path
 * (#894): a whole JSON number, `Some(0)` when the source said none, and
 * `None` on a miss. The card draws "N comments" above zero only.
 */
comment_count: number | null, 
/**
 * The signals around it (#815, R-3.8), in the order a card draws them:
 * [`crate::signals`]' reader, the one `has:` asks too.
 */
signals: Array<Signal>, };

/**
 * One column: a status, and the cards standing in it (#177).
 *
 * The count the column header shows is [`total`](Self::total) (#753): on a
 * capped read `cards` holds only the newest, so its length is not the count.
 */
export type MiniBoardColumn = { 
/**
 * The status, in the source's own words -- or `None` for the terminal
 * group: tickets whose mirrored record carries no status this read
 * recognizes. The words on screen for that group are the shell's ("No
 * status"); what crosses the bridge is the absence itself.
 *
 * On a saved view's board (a Jira view's, #877) it is the view
 * column's **name**, which gathers several statuses: read a ticket's
 * status from [`MiniBoardCard::status`], never from here (#1423).
 */
status: string | null, 
/**
 * Newest first: all of them, or the newest of them where the read was
 * capped ([`read_capped`]).
 */
cards: Array<MiniBoardCard>, 
/**
 * How many tickets stand in this column, `cards` or not (#753). Equal to
 * `cards.len()` on an uncapped read; the header draws this one.
 */
total: number, };

/**
 * One lane of a laned board: the value its tickets share, how many they
 * are, and its own columns, each capped and counted as a board's column is.
 *
 * Issue #939.
 */
export type MiniBoardLane = { 
/**
 * What its tickets share, in the source's words; `""` for the lane of
 * tickets with none of it.
 */
key: string, 
/**
 * How many tickets stand in it.
 */
count: number, 
/**
 * Its statuses, in the board's column order; only those it has.
 */
columns: Array<LaneColumn>, };

/**
 * The commit the mirror names for a branch's tree: its declared `commit`
 * as the last sync stored it, and when that was.
 *
 * The smoothness pass (PR #2479, ADR-0041).
 */
export type MirrorTip = { 
/**
 * The whole sha the mirror holds for the branch's tip.
 */
commit: string, 
/**
 * When the mirror stored it (RFC 3339).
 */
as_of: string | null, };

/**
 * One name and what it held, in a [`ValuesBefore`].
 */
export type NamedValue = { 
/**
 * Not blank (battery clause 44).
 */
name: string, 
/**
 * As a [`ValueWrite`]'s. Left out when `None`.
 */
local?: string, value: HeldValue, };

/**
 * What *New page* asks for (R-10.16).
 *
 * Issue #862.
 */
export type NewPage = { 
/**
 * The page it goes under, a mirrored page of the space.
 */
parent: string, title: string, 
/**
 * The editor's plain text: `## ` a section, `- ` a list item.
 */
text: string, };

/**
 * Everything the note view draws for one note (#46).
 *
 * Deliberately **not** [`EntityDetail`], and the difference is not tidiness:
 * that DTO is shaped around a mirrored item -- a source, a `payload`, a
 * `web_url`, a `synced_at` -- and a note has none of those. Half of it would
 * be filled in with placeholders that a reader could not tell from real ones.
 * A note is an entity and shares the address space; it is not a mirror row.
 *
 * `refs` and `links` overlap and both are here because they answer different
 * questions. `refs` is *the body's own list*, in body order, including the
 * ones that resolve to nothing -- which is what the editor draws chips from
 * and what makes an unresolved ref visible (story 10). `links` is the panel
 * #53 built: every link this note takes part in, in either direction, so the
 * note shows what points at it as well as what it points at.
 */
export type NoteDetail = { note: NoteRow, 
/**
 * The `[[refs]]` the body names, in body order, resolved where they
 * resolve.
 */
refs: Array<NoteRef>, 
/**
 * Every link this note takes part in, each with its other end resolved --
 * the ref links it derived, plus anything drawn by hand from either side.
 */
links: Array<LinkEntry>, };

/**
 * One link a caller asks a new note to be born with (#502).
 *
 * An **input** DTO: the frontend sends these and nothing sends them back. It
 * is a pair rather than two named fields (`capturedIn`, `capturedFrom`)
 * because the command's job is *draw these links with the note*, and the two
 * words are the caller's vocabulary, not the command's -- exactly as
 * [`create_link_inner`] takes a relation rather than knowing what `blocks`
 * means. The capture window (#503) and the in-app *New note* pass the same
 * two, and a third caller with a third relation needs no argument here.
 *
 * The note is always the **from** end, so `captured-in` reads *captured in*
 * from the note and *captured here* from the context; see
 * [`knobas_core::note::BornLink`].
 */
export type NoteLinkInput = { 
/**
 * The other end's entity id.
 */
target_id: string, 
/**
 * The relation the link carries, folded to lower case like every other
 * relation this module writes.
 *
 * Required, and blank is refused rather than defaulted. `create_link`'s
 * relation is an `Option` and its absence means *nobody named one*, which
 * [`DEFAULT_RELATION`] answers; here the caller is drawing a link the
 * reader never saw a dialog for, so `""` is a caller bug and a link
 * labelled `related` that nobody asked for would be the wrong sentence in
 * the panel rather than an error anybody could find.
 */
relation: string, };

/**
 * One `[[ref]]` the body names, and what it points at -- if anything.
 *
 * `target` is `None` for an **unresolved** ref: nothing carries that id, so it
 * creates no link and is drawn as unresolved rather than as plain text, which
 * is how a typo is discoverable. A `target` whose `deleted_at` is set is the
 * other case entirely: the ref resolves, the link exists, and the chip is
 * marked withdrawn.
 */
export type NoteRef = { 
/**
 * The text between the brackets as the body wrote it, trimmed of the
 * whitespace around it ([`parse_refs`]): `[[ jira:PAY-231 ]]` is
 * `jira:PAY-231`.
 *
 * Not necessarily a well-formed entity id: a typo is a ref that resolves
 * to nothing, and showing it back is how the user finds the typo (#46
 * story 10).
 */
target_id: string, 
/**
 * The entity it names, when one exists.
 *
 * [`None`] is an **unresolved** ref: it is visible as unresolved and it
 * creates no link. `Some` with `deleted_at` set is a ref whose target was
 * withdrawn upstream -- still a ref, still a link, and marked (story 9).
 */
target: LinkEnd | null, };

/**
 * One note.
 *
 * Notes are the first kind knobas *owns* rather than mirrors: nothing synced
 * this and nothing can re-fetch it, which is why it is in the backup and never
 * written to a source.
 */
export type NoteRow = { 
/**
 * `note:<uuid>`, and also the id of this note's `knobas.entity` row.
 *
 * Also this note's entity id, so it links like anything else.
 */
id: string, 
/**
 * The note's name. Never blank -- see [`UNTITLED`].
 *
 * A note the user has not named is "Untitled note".
 */
title: string, 
/**
 * Markdown the user typed. **Untrusted text**: render it as text, never as
 * markup (roadmap §4 gotcha 7). It is the user's own here rather than a
 * source's, which changes who is at fault and nothing else.
 *
 * There is no `{@html}` anywhere in the shell: a `[[ref]]` becomes a chip
 * by parsing the body into tokens and drawing them, not by turning the
 * string into HTML.
 */
body_md: string, 
/**
 * RFC 3339 on the wire.
 */
created_at: string, 
/**
 * RFC 3339 on the wire. Moves on every save.
 */
updated_at: string, };

/**
 * What an export wrote.
 *
 * *Export notes as Markdown* (#832).
 */
export type NotesExport = { 
/**
 * How many notes were written, one file each.
 */
count: number, 
/**
 * The folder they are in, absolute.
 */
folder: string, };

/**
 * The `notification:clicked` payload (#339): the `address` the notification
 * was sent with.
 */
export type NotificationClicked = { address: string, };

/**
 * What the frontend asks to have shown: the `notify` command's argument
 * (#339).
 *
 * `address` is where the click goes, the inbox's own `addressOf` hash
 * (`lib/inbox/address.ts`, shared with the inbox row's *Open* since #447);
 * the backend carries it unread and hands it back on
 * `EVENTS.notificationClicked`, so both ends of the click path stay the
 * frontend's.
 */
export type NotificationDraft = { title: string, body: string, 
/**
 * Where the click goes -- the store's own `addressOf`, carried through
 * unread so the two ends of the click path stay the frontend's.
 */
address: string, };

/**
 * What an application is opened on (#2274).
 *
 * - `repository`: the checkout.
 * - `file`: a file in the repository, relative to it, at a line, read `at` a
 *   commit or branch (the page's; the checkout is the working tree as left).
 * - `commit`: one commit, by its sha.
 * - `range`: the diff between two commits or branches, as the diff address
 *   names them (`base` may be `<sha>^`).
 * - `pull_request`: by its number, with its base and head as the page knows
 *   them, and the head's branch. An application opens it in its worktree
 *   under the clones root (#2285, ADR-0035), never in the person's checkout.
 */
export type OpenObject = { "kind": "repository" } | { "kind": "file", path: string, line: number | null, at: string | null, } | { "kind": "commit", sha: string, } | { "kind": "range", base: string, head: string, } | { "kind": "pull_request", number: number, base: string, head: string, branch: string, 
/**
 * The pull request's own entity id, when the page has one: knobas's
 * bookkeeping of its worktree (#2285), read against the mirror to
 * tell a closed one. Never an argument and never a placeholder.
 */
item?: string | null, };

/**
 * Which kind of [`Object`]: what an application declares it accepts by
 * having a command for it.
 */
export type OpenObjectKind = "repository" | "file" | "commit" | "range" | "pull_request" | "api_spec";

/**
 * How often a shown page is read again by itself (spec #2719, #2742,
 * ADR-0067): the watch's pace. One of the five the reader picks from in the
 * *Live* control, so an adapter, a view and a reader all name a pace the
 * menu offers. On the wire as `"2s"`, `"5s"`, `"15s"`, `"1m"` and
 * `"press"`.
 *
 * A source's default is its page's ([`RolePage::pace`](crate::role::RolePage::pace)),
 * [`Pace::FALLBACK`] where the descriptor names none; a page head may name
 * one of its own ([`Block::PageHead`](crate::view::Block::PageHead)'s
 * `pace`), which wins while that view is shown.
 */
export type Pace = "2s" | "5s" | "15s" | "1m" | "press";

/**
 * One address on a page, less its source (spec #2719, ADR-0066).
 */
export type PageAddress = { 
/**
 * The custom role whose page this is, as its claim names it
 * (`wasm-fixture:survey-desk`).
 */
page: string, 
/**
 * The path the adapter owns: its own words, which knobas never takes
 * apart, keeps in the address as written, and hands back. Empty is the
 * page's first address, which its nav entry opens.
 */
path: string, 
/**
 * The view state, empty when nothing is set. Absent on the wire reads
 * as empty.
 */
state: Record<string, string[]>, };

/**
 * One crumb of a [`Block::PageHead`] (spec #2719): a place on the page,
 * below the source, by its name and the path of its address on the same
 * page and source. `None` links nowhere: the address itself, or a place
 * with no address of its own.
 */
export type PageCrumb = { name: string, path: string | null, };

/**
 * Words that open an address on the same page and source, its path and its
 * view state, as a timeline's chip does: a link of a [`Block::Problem`]
 * (spec #2838, #2847), and what the chip of a [`HeldValue::File`] opens
 * (#2862). Every key the state names is one the page names
 * ([`RolePage::state_keys`](crate::role::RolePage::state_keys), battery
 * clause 37 for a problem's and a table row's, 38 for what a held file of an
 * entry's change opens, 44 for one of a values by step block).
 */
export type PageLink = { label: string, path: string, 
/**
 * Absent on the wire reads as empty; left out when empty.
 */
state?: Record<string, string[]>, };

/**
 * The rail of one source's page (spec #2719, #2735): what
 * [`Source::page_rail`](crate::Source::page_rail) answers. knobas stacks the
 * rails of every source that fills the role into one tree, each source a
 * top row it names itself, so an adapter answers its own source's rows and
 * never knows of its siblings.
 */
export type PageRail = { 
/**
 * The rows under the source's own top row, in the order drawn.
 */
rows: Array<RailRow>, 
/**
 * The counts on the source's own top row (#2736), as a row's are:
 * the whole source's, as the adapter counts them.
 */
counts: Array<RailCount>, 
/**
 * The unread items the rail's counts mean (#3020, ADR-0073), by kind,
 * tone and parent, as the mirror holds them: what knobas draws in place
 * of each count that names an [`unread`](RailCount::unread). knobas
 * writes it beside the adapter's rail; one an adapter sends is dropped.
 * Off the wire when empty.
 */
unread?: Array<UnreadCount>, };

/**
 * One tab of a [`Block::PageHead`] (#2729): the address with view-state key
 * `key` set to `value`, or with `key` unset where `value` is `None` (the
 * tab the address opens on when it sets nothing). The key is one the page
 * names ([`RolePage::state_keys`](crate::role::RolePage::state_keys)).
 */
export type PageTab = { name: string, key: string, value: string | null, };

/**
 * One pair of a [`ViewValue::Pairs`] cell (#2974), and of a page head's
 * `keys` (#2972): a name, such as a business key's (`orderNo`), and the
 * value it holds, `""` for none.
 */
export type Pair = { name: string, value: string, };

/**
 * Which panel a [`DocBlock::Panel`] is.
 */
export type PanelKind = "info" | "note" | "warning" | "tip";

/**
 * The field a parameter is asked with. Tagged on `type`.
 *
 * - `text`: Free text: anything typed is the value.
 * - `select`: One of a fixed list, in the source's order.
 * - `checkbox`: On or off, each with the value it sends.
 */
export type ParameterKind = { "type": "text" } | { "type": "select", options: Array<ParameterOption>, } | { "type": "checkbox", checked: string, unchecked: string, };

/**
 * One value a [`ParameterKind::Select`] offers.
 */
export type ParameterOption = { 
/**
 * What the run sends.
 */
value: string, 
/**
 * What the source shows for it, where it differs from the value.
 */
label: string | null, };

/**
 * How one parameter is asked for when a run is started (#852): the
 * source's own spec of it, parsed. A parameter the source says nothing
 * about, or says something the adapter cannot read, is [`ParameterKind::Text`].
 */
export type ParameterSpec = { 
/**
 * The parameter's full name, as in [`PipelineSettings::parameters`].
 */
name: string, 
/**
 * What the source shows instead of the name, where it sets one.
 */
label: string | null, 
/**
 * What the source says about the value, such as what empty means.
 */
hint: string | null, kind: ParameterKind, };

/**
 * One mark on a [`Block::Picture`] (spec #2857, #2866): a box in the
 * image's own pixels, drawn as the shape it names in its tone, or as the
 * box's outline where it names none, with its label on a badge where the
 * shape begins. Within the picture's width and height where those are given
 * (battery clause 45).
 */
export type PictureMark = { 
/**
 * The box's left edge, from the image's.
 */
x: number, 
/**
 * The box's top edge, from the image's.
 */
y: number, width: number, height: number, 
/**
 * The shape of what it marks (#2902). `None` draws the box's outline,
 * with no tint. Left out when `None`.
 */
shape?: MarkShape, 
/**
 * How round the corners of a [`MarkShape::Box`] are, in the image's
 * pixels; `None` is square. From 0 to half the box's smaller side, and
 * with no other shape (battery clause 45). Signed, so that a view with
 * a negative one is read and the battery says what is wrong with it.
 * Left out when `None`.
 */
radius?: number, 
/**
 * What the badge says: for a step, its number. Not blank (battery
 * clause 45).
 */
label: string, tone: Tone, 
/**
 * How often what it marks happened, drawn beside the label (*×6*): for
 * a step of a loop, how many passes ran it. Not 0 (battery clause 45).
 * Left out when `None`.
 */
count?: number, 
/**
 * Said on hover and to a screen reader as the mark's name, as a
 * [`Step`]'s `tip` is: for a step, its name and its state. Not blank
 * where given (battery clause 45). `None` says nothing on hover, and
 * the label and count name the mark. Left out when `None`.
 */
tip?: string, 
/**
 * The view state a press goes to, on the same page, source and path, in
 * place of the address's own, as a [`Step`]'s: every key it names is one
 * the page names (battery clause 45). `None` draws a mark no press
 * reaches. Left out when `None`.
 */
state?: Record<string, string[]>, 
/**
 * What the dialog's pane says of the mark once it is picked (spec
 * #2939, #2949, `knobas:adapter@1.16.0` and later), under its `tip`.
 * `None` draws no pane. A component built against an earlier minor has
 * it dropped by the host. Left out when `None`.
 */
detail?: MarkDetail, };

/**
 * A step that gave no output.
 */
export type PipeFailure = { 
/**
 * Its place in the pipeline, from 0.
 */
index: number, name: string, why: PipeWhy, 
/**
 * What it said, in one line.
 */
error: string, input: PipeInput, };

/**
 * A data format the pretty-print and convert steps read and write.
 */
export type PipeFormat = "json" | "yaml" | "toml";

/**
 * The head of the input a failed step was given.
 */
export type PipeInput = { 
/**
 * Its whole size in bytes.
 */
size: number, 
/**
 * Its first 4 KiB as text, or, when it is not text, its first 256
 * bytes as a hex dump.
 */
head: string, 
/**
 * The head is a hex dump.
 */
binary: boolean, };

/**
 * A pipeline's output: text where it is UTF-8, else bytes in base64.
 */
export type PipeOutput = { "kind": "text", text: string, } | { "kind": "bytes", base64: string, size: number, };

/**
 * What a pipeline answered.
 */
export type PipeRun = { "outcome": "done", name: string, output: PipeOutput, } | { "outcome": "failed", failure: PipeFailure, };

/**
 * One step of a pipeline.
 */
export type PipeStep = { "step": "base64_decode" } | { "step": "base64_encode" } | { "step": "gunzip" } | { "step": "unzstd" } | { "step": "bunzip2" } | { "step": "unxz" } | { "step": "jq", filter: string, } | { "step": "xpath", expression: string, } | { "step": "pretty", format: PipeFormat, } | { "step": "convert", from: PipeFormat, to: PipeFormat, } | { "step": "hex_dump" } | { "step": "command", id: string, } | { "step": "take", from: number, to: number, read: TakeAs, } | { "step": "hex_decode" } | { "step": "inflate" } | { "step": "url_decode" } | { "step": "unescape" } | { "step": "json_string" } | { "step": "jwt" } | { "step": "charset", charset: Charset, };

/**
 * Why a step stopped.
 */
export type PipeWhy = "error" | "too_large" | "timed_out";

/**
 * One pipeline's unread runs by bubble. A pipeline with none is not
 * answered.
 */
export type PipelineCounts = { 
/**
 * The pipeline's entity id.
 */
pipeline: string, 
/**
 * Its runs in each bubble.
 */
counts: BubbleCounts, };

/**
 * Why a pipeline is on a job (#850, R-9.1, R-9.2). Tagged on `kind`, so a
 * link set (#866) joins as one more arm without changing these.
 *
 * - `branch`: One of its runs built a branch the job reaches: a reached
 *   branch, by its title, or the branch a reached pull request is opened from
 *   (its declared `head`). *your branch*.
 * - `pr_check`: One of its runs checked a pull request the job reaches: it ran
 *   on the pull request's declared `commit` (its head), or the job reaches the
 *   run through the pull request. *PR check*.
 * - `linked`: The job reaches the pipeline, or one of its runs, some other
 *   way: a direct link, the parent's links (R-7.3), or a link set (#866).
 *   `step` and `origin` are the reach's own ([`knobas_core::reach::Reached`]).
 */
export type PipelineReason = { "kind": "branch", branch: string, } | { "kind": "pr_check", pr: string, } | { "kind": "linked", step: string, origin: ReachOrigin, };

/**
 * One repository a pipeline builds.
 *
 * Issue #851.
 */
export type PipelineRepository = { 
/**
 * What the source calls the checkout.
 */
name: string, 
/**
 * Where it fetches from, never with a credential. `None` where the
 * adapter could not take the credential out, or the source names none.
 */
url: string | null, 
/**
 * The branch a run builds when it names none.
 */
default_branch: string | null, 
/**
 * The mirrored repository this URL is, filled by the app (the adapter
 * cannot see another source's mirror) and `None` where the mirror holds
 * none. An adapter leaves it `None`.
 */
entity_id: string | null, };

/**
 * One pipeline in the Builds list (R-9.4a, #848).
 *
 * `source_name` is the configured source's display name: the one place the
 * source's word appears, in the list's header line (ADR-0022). `recent` is
 * its last runs newest first, at most [`PIPELINE_RECENT`]: the strip, the
 * latest time, and whether the latest run failed.
 */
export type PipelineRow = { entity_id: string, source_id: string, source_name: string, name: string, group: string | null, 
/**
 * The chain of groups it sits in, outermost first (#849): the declared
 * `group_path`. Empty where the source declares none or the record
 * carries none; the list then draws it under its `group`.
 */
path: Array<string>, 
/**
 * Whether the reader pinned it (#849): knobas-local, never the
 * source's ([`PINS_SETTING`]).
 */
pinned: boolean, web_url: string | null, recent: Array<RunRow>, };

/**
 * A pipeline's own instant before a mark moved it.
 */
export type PipelineSeen = { 
/**
 * The pipeline's entity id.
 */
pipeline: string, 
/**
 * Its own instant before, `None` where it had none.
 */
before: string | null, };

/**
 * A pipeline's settings, read live (#851).
 *
 * A secret parameter's value is never sent.
 */
export type PipelineSettings = { 
/**
 * The repositories the pipeline checks out, in the source's order. Most
 * pipelines build one.
 */
repositories: Array<PipelineRepository>, 
/**
 * What starts a run on its own, in the source's order.
 */
triggers: Array<PipelineTrigger>, 
/**
 * The parameters every run starts from, in the source's order. A secret's
 * value is never sent (`Setting::secret`).
 */
parameters: Array<Setting>, 
/**
 * The write op a parameter's default is changed through, where the
 * source declares one (`set_parameter`); `None` draws them read-only.
 */
parameter_write_op: string | null, 
/**
 * How each parameter is asked for in the Run… dialog (#852, R-9.7): one
 * per entry of `parameters`, by name, in the same order. Absent from an
 * older peer's answer, which reads as every parameter plain text.
 */
parameter_specs: Array<ParameterSpec>, 
/**
 * The chain the pipeline is a step of (#857, R-9.13): every pipeline it
 * is joined to by the source's dependencies (TeamCity's snapshot
 * dependencies), this one included, in the order they run. Empty for a
 * pipeline in no chain, and absent from an older peer's answer.
 */
chain: Array<ChainStep>, 
/**
 * The steps a run of the pipeline takes (#1016, R-9.10): the enabled
 * ones by name, in the order a run's log numbers them. The run page draws
 * the ones a running run's log has not reached yet as *not started*.
 * Empty where the source does not name every step ahead of time, and
 * absent from an older peer's answer.
 */
steps: Array<string>, };

/**
 * One trigger of a pipeline: its kind in the source's word and what it
 * fires on.
 *
 * Issue #851.
 */
export type PipelineTrigger = { 
/**
 * The kind of trigger, in the source's word (`VCS`, `Schedule`).
 */
name: string, 
/**
 * When and for what it fires, as labelled values (`When`: `daily at
 * 02:00`). Only what the adapter knows to be safe to show.
 */
facts: Array<Fact>, 
/**
 * Switched off at the source.
 */
disabled: boolean, };

/**
 * One project the live corpus shows.
 *
 * Flat, and carrying its source rather than being grouped under it: the
 * switcher wants a room list, and grouping here would only be ungrouped
 * there.
 *
 * ADR-0010, issue #208.
 */
export type Project = { 
/**
 * Which source shows it.
 *
 * Half of the identity, not decoration: a project key is unique only
 * inside its own source, so this is what keeps two sources' `PAY` two
 * projects and two rooms.
 */
source_id: string, 
/**
 * The source's own key for it (`PAY`).
 */
key: string, 
/**
 * The source's own name for it, or `None` where no name is readable.
 *
 * `None` rather than a copy of the key: what to *label* a room with is
 * the shell's decision, and a name knobas invented would be
 * indistinguishable on the wire from one the source said.
 */
name: string | null, };

/**
 * Everything said for and against one proposal.
 *
 * Issue #836.
 */
export type ProposalEvidence = { link_id: string, 
/**
 * The reason the rule stored, unchanged.
 */
reason: string | null, 
/**
 * The text the evidence was found in, with the match marked. Empty for a
 * rule whose evidence is not in any end's text (a relation the source
 * records).
 */
excerpts: Array<EvidenceExcerpt>, 
/**
 * *Also found*: what supports the proposal. May be empty.
 */
support: Array<string>, 
/**
 * *Speaks against it*. Never empty: [`NOTHING_AGAINST`] when nothing does.
 */
against: Array<string>, };

/**
 * A date's protocol: the note, and what became of publishing it.
 *
 * `CONTEXT.md`'s **standup protocol**: a note, one per date, holding
 * attendees, per-person notes and action items. Not a kind of its own, which
 * is why this carries a `note_id` and everything else about it is read through
 * `get_note` like any other note.
 */
export type Protocol = { 
/**
 * The date this protocol is for, as the reader's own calendar spells it.
 *
 * `YYYY-MM-DD` on the wire.
 */
day: string, 
/**
 * The note's entity id.
 */
note_id: string, 
/**
 * The title the published page carries -- what a second publish for this
 * date would collide with, shown so the reader knows what they are about
 * to put in the wiki.
 */
page_title: string, 
/**
 * The publication, when there has been one.
 */
publication: Publication | null, 
/**
 * The tickets this protocol's action items filed that it does not link
 * yet, oldest first (#1951): each create that still owes the note its
 * link, sent or not, and not withdrawn. A reload reads an item filed
 * here as on its way from this (pending, sent, or held as unconfirmed:
 * [`ActionItemTicket::may_have_landed`](crate::commands::entity::ActionItemTicket::may_have_landed),
 * #1966) rather than offering *Create ticket* again; the read links
 * each one whose ticket the mirror now holds, and names it no more.
 */
owed_tickets: Array<ActionItemTicket>, 
/**
 * Whether the note says something the page was not last sent (F-327):
 * [`to_storage`] of its body against the newest body the queue carried to
 * the page. `false` with no publication.
 */
changed_since: boolean, 
/**
 * Whether the mirror holds the page at a later version than knobas last
 * wrote, so somebody edited it at the source since (F-327). *Publish
 * again* would replace their edit, so it is refused while this is true.
 */
page_moved: boolean, 
/**
 * The newest *Publish again*, while it has not landed (F-327).
 */
again: Republication | null, };

/**
 * What became of a date's publication, as far as knobas can tell.
 */
export type Publication = { 
/**
 * The write queue row that carries it.
 */
write_id: number, 
/**
 * The queue's own word for where the write stands.
 */
state: WriteState, 
/**
 * The source's sentence, when it had one. Untrusted source text.
 */
detail: string | null, 
/**
 * The page, as an entity id, once the source has named it.
 *
 * `None` while the write is still in flight -- and *not* the same fact as
 * [`linked`](Self::linked) being false, which additionally means the
 * mirror has not caught up.
 */
page_entity_id: string | null, 
/**
 * Whether note and page are linked yet.
 */
linked: boolean, };

/**
 * Where protocols are published: which Confluence, and under which page.
 *
 * Both halves, because neither is enough. The source id is what routes the
 * write (interfaces §4.1 makes it the entity namespace), and with two
 * Confluence sources configured a parent id alone would name a page in an
 * instance nobody chose -- story 68 in one struct field.
 *
 * `parent` is a **mirrored page entity id** (`confluence:98400`), not a raw
 * content id and not a space: `WriteOp::CreatePage` says so, and it is what a
 * reader picks out of the mirror. The space key the op also needs is *not*
 * stored here -- it is read off the parent's own record at publish time, so
 * the pair can never disagree about which space the parent is in.
 *
 * Issue #289, spec #272 stories 67-68.
 */
export type PublishTarget = { 
/**
 * The Confluence source's instance id.
 */
source_id: string, 
/**
 * The parent page, as an entity id.
 */
parent: string, };

/**
 * An open pull request of a repository, by the branch it is opened from: what
 * puts a branch in the Builds tab's *Pull requests* group.
 */
export type PullHead = { 
/**
 * The branch it is opened from, as the source names it (declared `head`).
 */
branch: string, entity_id: string, 
/**
 * Its key as the source writes it (`#142`), where the record carries one.
 */
cell: string | null, };

/**
 * A worktree, as Settings › Checkouts lists it.
 *
 * - `closed`: The mirror holds the pull request closed or merged.
 *
 * Issue #2285.
 */
export type PullRequestWorktree = { repo_entity_id: string, number: number, path: string, closed: boolean, };

/**
 * One count of a [`RailRow`] (#2736): how many of the row's items are in
 * a state, drawn as a bubble in `tone`, and the way in: a press opens
 * `path` with `state`, the row's scope with that state's pill on.
 */
export type RailCount = { tone: Tone, 
/**
 * A zero draws nothing and keeps its column; past 999 it draws
 * *999+*.
 */
count: number, 
/**
 * What it counts, as its title says it: `3 failed transfers in
 * Reefer lane`.
 */
title: string, path: string, state: Record<string, string[]>, 
/**
 * That it counts items the reader can read, and which (#3020,
 * ADR-0073): knobas then draws how many of them are unread under the
 * row's `entity`, from the mirror, in place of `count`, and says both
 * in the title, its own before this one. `None` for a count that is the
 * adapter's own, which nothing the reader does clears. Off the wire
 * when `None`.
 */
unread?: UnreadOf, };

/**
 * One pipeline as the Builds rail draws it (#2571): a [`PipelineRow`]
 * without its strip, which the rail has not drawn since 2026-11-13. The
 * whole list was 571 KB at Björn's scale, most of it the twelve runs of
 * every pipeline.
 *
 * `recent` is the runs the rail reads, newest first by when each was made
 * (started, else the source's own time; the front's `runMade`): the latest
 * of its last [`PIPELINE_RECENT`] (its glyph, its time, *Failing*), then
 * every other one of them still in flight (*Running*). `commits` is the
 * mirrored commits those twelve built, each once, newest first: what *By
 * repository* groups it by. What the rail's right-click counts is the
 * counts' (`crate::run_read::RUN_COUNTS`, #2630), not the list's.
 */
export type RailPipeline = { entity_id: string, source_id: string, source_name: string, name: string, group: string | null, 
/**
 * The chain of groups it sits in, outermost first, as [`PipelineRow::path`].
 */
path: Array<string>, pinned: boolean, web_url: string | null, recent: Array<RunRow>, commits: Array<string>, };

/**
 * One row of a [`PageRail`]: a scope of the page, whose address shows its
 * items, and the rows under it.
 */
export type RailRow = { 
/**
 * The row's identity among its siblings, the same on the next read:
 * what the shell remembers a fold by.
 */
key: string, label: string, 
/**
 * The row's mark, coloured by the tone of what is in it; `None` draws
 * none.
 */
tone: Tone | null, 
/**
 * The address the row opens, on the same page and source: its path
 * and its view state (the scope picked is a key of it). The shell marks
 * the row whose address the page stands on as picked.
 */
path: string, state: Record<string, string[]>, 
/**
 * The rows under it, which fold under it. Empty for a leaf.
 */
rows: Array<RailRow>, 
/**
 * Whether the row's fold starts shut, until the reader opens it. The
 * reader's own choice is remembered over it.
 */
folded: boolean, 
/**
 * Up to three counts (#2736), drawn in fixed columns down the rail,
 * one column each by its place in the list: keep a column's tone the
 * same on every row, and give a zero rather than leave one out, so the
 * columns line up. A group row's counts are the adapter's own: the
 * shell sums nothing, but for a count that says what can be read
 * ([`RailCount::unread`]). Past three are not drawn.
 */
counts: Array<RailCount>, 
/**
 * The item the row is a scope of, by entity id, where it is one: a
 * parent of an expiring kind's items (#2753), whose menu then offers
 * *Keep finished…*. Off the wire when `None`.
 */
entity?: string, };

/**
 * One commit of a [`DiffRange`]: its whole sha, its subject and a quiet
 * second reading (author, age) as a commit row has.
 */
export type RangeCommit = { sha: string, title: string, meta: string | null, };

/**
 * The diff between two commits of a repository, from wherever it was read.
 *
 * Issue #2272.
 */
export type RangeDiff = { files: Array<DiffFile>, 
/**
 * A cap cut it (ADR-0020 rule 6).
 */
truncated: boolean, 
/**
 * The two whole shas it is between, where they are settled; `None` for
 * a range from before the repository's first commit, and where the
 * source did not name them.
 */
range: DiffRange | null, 
/**
 * Local git or the source. Whitespace is ignored only at `checkout`:
 * the source's API cannot return a diff with whitespace ignored.
 */
read_at: DiffReadAt, 
/**
 * Two branch names read at the checkout between the tips the mirror
 * holds for them (ADR-0041): when the mirror stored the newer of the
 * two (RFC 3339). The source may have moved since, so the page checks
 * it with `entity_source_range_diff` behind the answer. `None` for a
 * diff between two shas, and for every source read. Absent on the wire
 * when `None`.
 */
predicted_at?: string, 
/**
 * Where the working tree stood when this was read, where the head is
 * the working tree ([`END`](working::END), ux26): the page's
 * epoch. Absent on every other answer.
 */
working?: WorkingAt, };

/**
 * One file [`range_file_pages`] is asked for: as the list named it.
 */
export type RangeFileAsk = { path: string, old_path: string | null, };

/**
 * One page of one file's lines.
 */
export type RangeFilePage = { 
/**
 * The file as the whole read parses it, `hunks` holding this page's
 * lines only.
 */
file: DiffFile, 
/**
 * The line this page starts at, counted over all the file's hunks.
 */
from: number, 
/**
 * The page's first hunk goes on from the last page's last one: its
 * lines belong at the end of that hunk, under no header of their own.
 */
continues: boolean, 
/**
 * Where the next page starts; `None` on the last.
 */
next: number | null, };

/**
 * The files a range changes, without their lines: what Compare, *Open as
 * diff* and a pull request's *Files changed* list first.
 */
export type RangeFiles = { 
/**
 * Each file as the whole read parses it, with `hunks` empty: its paths,
 * change, counts, modes and blob.
 */
files: Array<DiffFile>, 
/**
 * The list was cut (past 16 MiB of git's listing; the source's ceiling).
 */
truncated: boolean, 
/**
 * As [`RangeDiff::range`]: the two whole shas a file's lines are read
 * between ([`range_file`]).
 */
range: DiffRange | null, 
/**
 * As [`RangeDiff::read_at`].
 */
read_at: DiffReadAt, 
/**
 * As [`RangeDiff::predicted_at`].
 */
predicted_at?: string, 
/**
 * The list is what knobas last read of the source's compare between
 * these two branch names, held between visits and sessions (RFC 3339,
 * when it was read; the forge-waits pass of PR #2479, 2026-11-13): the
 * page draws it at once under the held line and asks the source's list
 * behind it ([`source_range_files`]). Absent on every other answer.
 */
held_at?: string, 
/**
 * The first page of the files a page draws first, where the lines are
 * in hand as the list is answered (the ux18 pass, 2026-11-17): the
 * source's compare just read, or the one knobas held or kept, between
 * two whole shas. Each is what [`range_file`] answers for its file from
 * line 0, whole, in the page's draw order ([`first_pages`]), so the
 * page draws the first files' lines with the list, with no second
 * read. Absent on every other answer (a checkout's list holds no text):
 * the page asks for the lines as before.
 */
first_pages?: Array<RangeFilePage>, 
/**
 * Where the working tree stood when this was read, where the head is
 * the working tree ([`END`](super::working::END), ux26): the page's
 * epoch. Absent on every other answer.
 */
working?: WorkingAt, };

/**
 * The names of the files a range changes, without their counts (the
 * stored-compare pass, 2026-11-14, [`range_names`]): what Compare draws
 * while the list with counts is read beside it. Compact on the wire, a
 * tenth of [`RangeFiles`]' bytes per file at 10,000 files, since the page
 * draws it on the way to its first frame: the page makes each file of it
 * as the list with counts names it, `additions` and `deletions` `0`, no
 * file `binary` and no blob.
 */
export type RangeNames = { 
/**
 * Each file's path (where it is after the change), in the list's order.
 */
paths: Array<string>, 
/**
 * Each file's change, one letter a file in the same order: `A` added,
 * `D` deleted, `M` modified, `R` renamed.
 */
changes: string, 
/**
 * Each renamed file: its place in `paths`, where it was, and how alike
 * the two sides are in percent.
 */
renamed: Array<[number, string, number | null]>, 
/**
 * Each file whose mode changed: its place in `paths`, and the mode
 * before and after.
 */
modes: Array<[number, string, string]>, 
/**
 * The listing was cut (past 16 MiB of git's listing).
 */
truncated: boolean, 
/**
 * The two commits the files' lines are read between: the merge base
 * and the head, as [`RangeFiles::range`] names them.
 */
range: DiffRange, 
/**
 * As [`RangeFiles::predicted_at`]: when the mirror last stored the two
 * tips the names were read between; empty for the working tree.
 */
predicted_at: string, 
/**
 * Where the working tree stood when this was read, where the head is
 * the working tree ([`END`](super::working::END), ux26): the page's
 * epoch. Absent on every other answer.
 */
working?: WorkingAt, };

/**
 * One option of a [`FilterRange`]: its words and the value it sets, `None`
 * for the key unset (the adapter's default range).
 */
export type RangeOption = { 
/**
 * `Last 30 minutes`.
 */
label: string, value: string | null, };

/**
 * Where a reached entity's path came from.
 *
 * Tagged on `kind`; #866's link sets joined as the third arm without
 * changing the two before it.
 *
 * - `own`: The ticket's own links, its context's adds, and where those lead.
 * - `parent`: The parent ticket's own links (R-7.3), labelled "Parent
 *   PAY-231".
 * - `link_set`: A member of a link set whose rule matches the ticket (#866,
 *   ADR-0025), labelled with the set's name.
 *
 * A link set's arm is named as the reader named the set.
 */
export type ReachOrigin = { "kind": "own" } | { "kind": "parent", 
/**
 * The parent ticket's entity id.
 */
ticket: string, } | { "kind": "link_set", 
/**
 * The set's id, its address: `#/sets/<set>`.
 */
set: string, 
/**
 * The set's name, as the reader gave it.
 */
name: string, };

/**
 * One entity a ticket reaches.
 *
 * Issue #817.
 */
export type Reached = { entity_id: string, 
/**
 * What `entity_id` is: `pr`, `build`, `asset`, `monitor`.
 */
kind: string, 
/**
 * The first step of the path that brought it in: an entity id. Equal to
 * `entity_id` when the entity is itself the first step -- linked to the
 * ticket directly, or one of the parent's own links.
 *
 * What the row's reason names.
 */
step: string, origin: ReachOrigin, };

/**
 * Where a page of *Recent* ends: its last run's stored instant, in the
 * database's own spelling, and its id. Handed back as it came to read the
 * next page; nothing else reads it.
 */
export type RecentCursor = { made: string, entity_id: string, };

/**
 * What *Recent* asks for beyond its page: every field empty asks for every run.
 */
export type RecentFilter = { 
/**
 * The sources, by id; empty for every CI source.
 */
sources: Array<string>, 
/**
 * The results the Runs filter's chips name (`Failed`, `Running`,
 * `Queued`, `Passed`); empty for any.
 */
results: Array<string>, 
/**
 * Only the runs the reader started (*Mine*).
 */
mine: boolean, 
/**
 * Only the runs built on these branches (*This job*); `None` for any.
 */
branches: Array<string> | null, 
/**
 * Only the runs of these pipelines, by entity id (#2570: a folder's
 * scope); empty for every pipeline. Ids and not a folder's path, because
 * *By repository*'s folders are not the source's.
 */
pipelines: Array<string>, };

/**
 * A pipeline as *Recent* names it beside its runs: its name, its chain of
 * groups and its source, as the Builds list names it ([`PipelineRow`]).
 */
export type RecentPipeline = { entity_id: string, source_id: string, source_name: string, name: string, group: string | null, 
/**
 * The chain of groups it sits in, outermost first, as [`PipelineRow::path`].
 */
path: Array<string>, };

/**
 * One run in Builds' *Recent* (2026-11-25): the run as a pipeline's runs
 * draw it, and the id of the pipeline it sits under, which
 * [`RecentRuns::pipelines`] names.
 */
export type RecentRun = { pipeline_id: string, run: RunRow, };

/**
 * A page of *Recent*: its runs newest first, the pipelines they sit under,
 * and where the next page starts, `None` once the mirror holds no more.
 */
export type RecentRuns = { runs: Array<RecentRun>, pipelines: Array<RecentPipeline>, next: RecentCursor | null, };

/**
 * A write the source's credential cannot make, or one field of it the write
 * cannot carry, and why, in words a person can act on: *This TeamCity user cannot run builds in Payout: it lacks the
 * Run build permission*.
 */
export type RefusedWrite = { entity: string, op: string, 
/**
 * The [`WriteAsk::field`] refused, or `None` for the write itself.
 */
field?: string, reason: string, };

/**
 * A repository's Builds tab in one answer: the pipelines that built its
 * commits ([`RepoPipelineRow`]) and its open pull requests' branches.
 */
export type RepoBuilds = { pipelines: Array<RepoPipelineRow>, pull_requests: Array<PullHead>, };

/**
 * One pipeline that builds a repository, for the repository's Builds tab
 * (the repo-builds pass, 2026-11-13, `mockups/builds/repo-builds.md`): the
 * pipeline as the Builds list names it, and its newest run on each branch
 * among the runs that built one of the repository's mirrored commits.
 *
 * `latest` holds one run per branch, newest first; the branch is as the run
 * spells it, so `refs/heads/main` and `main` are two entries where a source
 * writes both.
 */
export type RepoPipelineRow = { entity_id: string, source_id: string, source_name: string, name: string, group: string | null, 
/**
 * The chain of groups it sits in, outermost first, as [`PipelineRow::path`].
 */
path: Array<string>, web_url: string | null, latest: Array<RunRow>, };

/**
 * A *Publish again* that has not landed (F-327): the newest `UpdatePage` on the
 * date's page, pending, held or refused. A sent one is simply the page.
 */
export type Republication = { 
/**
 * The write queue row that carries it.
 */
write_id: number, 
/**
 * The queue's own word for where the write stands.
 */
state: WriteState, 
/**
 * The queue's or the source's sentence. Untrusted source text.
 */
detail: string | null, };

/**
 * A ticket a rule or a set applies to.
 */
export type RuleTicket = { entity_id: string, title: string, mine: boolean, };

/**
 * The unread runs of every pipeline the Builds list draws, by bubble
 * ([`run_counts`]): what the top bar, the rail and the rows draw. A folder
 * is the sum of its pipelines; everything is [`RunCounts::total`].
 */
export type RunCounts = { 
/**
 * Each pipeline with an unread run, by entity id.
 */
pipelines: Array<PipelineCounts>, 
/**
 * Every pipeline's summed.
 */
total: BubbleCounts, 
/**
 * Whether Builds is in front ([`builds_in_front`]): then green, yellow
 * and grey count only the runs that ended before it came in front, the
 * visit's (question 2 on #2554), and [`RunCounts::fresh`] names them.
 */
visiting: boolean, 
/**
 * While [`RunCounts::visiting`], the runs green, yellow and grey count,
 * so a row can draw its dot; empty otherwise.
 */
fresh: Array<string>, };

/**
 * A range of a run's log (#854).
 */
export type RunLog = { 
/**
 * The lines asked for, in order.
 */
lines: Array<LogLine>, 
/**
 * The run's steps over the **whole** log, in order, whether or not their
 * lines are in [`lines`](Self::lines).
 */
steps: Array<LogStep>, 
/**
 * How many lines the whole log has.
 */
total: number, };

/**
 * The marks a person's runs carry, split by what each does (ADR-0063): what
 * the window holds as its set, and what a mark answers it wrote.
 */
export type RunMarks = { 
/**
 * The runs a mark reads: opened, or marked after they finished. A failed
 * one is not red, a passed one not green, a running one not blue.
 */
read: Array<string>, 
/**
 * The runs marked while they ran: out of the blue, and red again if
 * they fail.
 */
while_running: Array<string>, };

/**
 * One preset, as `save_run_preset` takes it and `run_presets` answers it.
 *
 * Issue #852: what a run of one pipeline starts from, saved under a name.
 * Knobas-local.
 */
export type RunPreset = { 
/**
 * The pipeline's entity id; never checked against the mirror.
 */
pipeline_id: string, 
/**
 * As the reader typed it, trimmed.
 */
name: string, 
/**
 * `None` is the pipeline's default branch.
 */
branch: string | null, 
/**
 * The overrides only, in the order the reader saw them.
 */
parameters: Array<BuildParameter>, clean_checkout: boolean, first_in_queue: boolean, };

/**
 * One run of a pipeline, as the Builds view draws it (#848): every field
 * read through the run kind's declared paths (ADR-0007), and nothing else.
 *
 * `started` and `finished` are the declared ISO 8601 instants, basic or
 * extended (`crate::payload::parse_instant`); a run in flight has no
 * `finished`, a queued one neither. `duration_seconds` is the one from the
 * other, only where both are read.
 *
 * On the wire `started` and `finished` are RFC 3339, `None` while queued or in
 * flight.
 */
export type RunRow = { entity_id: string, 
/**
 * The run's number in the source's own spelling; a queued TeamCity
 * build has none yet.
 */
number: string | null, 
/**
 * The declared state chip (#666): its text in the source's word and the
 * tone the shell draws it in.
 */
state: StateChip | null, branch: string | null, started: string | null, finished: string | null, 
/**
 * Whole seconds, only where both instants were read.
 */
duration_seconds: number | null, 
/**
 * The source's own timestamp for the row, what runs are ordered by.
 */
updated_at: string | null, web_url: string | null, 
/**
 * How the run was started (#961): the declared `trigger`, in the
 * shell's words.
 *
 * `None` where the declaration misses.
 */
trigger: Trigger | null, 
/**
 * Who started it, as the source spells the account: the declared
 * `started_by`. A run a change or a schedule started has none.
 */
started_by: string | null, 
/**
 * Whether `started_by` is one of the configured usernames, the identity
 * behind `@me` (*Started by me*, *you*).
 */
started_by_me: boolean, 
/**
 * The commit it built: the first of the declared `revision`s (#710), a
 * full sha.
 */
revision: string | null, 
/**
 * The mirrored commit `revision` names (#1004): the live item of kind
 * `commit` whose declared `commit` is that sha, what the run page's
 * *Commit* opens. `None` where the mirror holds no such commit.
 */
commit_id: string | null, 
/**
 * The machine it ran on: the declared `agent` (#1004). A queued run has
 * none.
 */
agent: string | null, 
/**
 * What it is doing now, in the source's words: the declared
 * `current_step` (#1004). Only a run in flight has one.
 */
current_step: string | null, 
/**
 * Its test summary (#1448, R-9.6): the declared `tests_failed`,
 * `tests_passed` and `tests_ignored`. `None` for a run that ran no
 * tests, which declares none of the three.
 */
tests: TestSummary | null, };

/**
 * One test of a run.
 */
export type RunTest = { 
/**
 * The source's id for the test across runs: what [`TestOutcome`]s are
 * asked by. `None` where the source has none.
 */
id: string | null, 
/**
 * The test's full name as the source gave it.
 */
name: string, 
/**
 * The module or class it is in: its name up to the last `::` or `.`.
 */
module: string | null, status: TestStatus, 
/**
 * The source mutes its failure.
 */
muted: boolean, 
/**
 * It passed in the run before and fails in this one.
 */
new_failure: boolean, duration_ms: number | null, 
/**
 * What the source says about a failure: the assertion, the stack.
 */
details: string | null, };

/**
 * A run's tests (#855).
 */
export type RunTests = { 
/**
 * The run's tests, failed ones first, at most [`TESTS_MAX`].
 */
tests: Array<RunTest>, 
/**
 * The run has more tests than [`tests`](Self::tests) holds.
 */
truncated: boolean, };

/**
 * The way from a list narrowed locally to the source's own search (#2974):
 * a button worded `label`, *Ask the server for a business key*, that sets
 * key `key` to the words typed. A key the page names, apart from the
 * search's own and its field's.
 */
export type SearchAsk = { key: string, label: string, };

/**
 * The choice of field of a [`FilterSearch`] (#2824, interface 1.12.0
 * only): one of `options`, key `key`'s one value, drawn joined to the
 * search field before it. A source that filters by a named field (a
 * business key's name, say) offers the names here and reads the typed words
 * against the one chosen. Battery clause 41 holds its shape.
 */
export type SearchField = { 
/**
 * A key the page names in `state_keys`, not the search's own.
 */
key: string, 
/**
 * The choice's name for a screen reader: `Search in`.
 */
label: string, 
/**
 * In the order drawn, at least one. The one whose `value` is `None` is
 * the field the address has with the key unset.
 */
options: Array<SearchFieldOption>, };

/**
 * One option of a [`SearchField`]: its words and the value it sets, `None`
 * for the key unset (the adapter's default field).
 */
export type SearchFieldOption = { 
/**
 * `Order number`.
 */
label: string, value: string | null, };

/**
 * Why a section is edited in the source and not in knobas (R-10.13): a text
 * box round-trips plain text, and what it cannot hold would be lost.
 *
 * - `table`: A table.
 * - `code`: A code block.
 * - `macro`: A macro, a layout, a mention, a page or ticket link: markup of
 *   the source's own that text cannot carry. An info, note, warning or tip
 *   panel is edited (#975) unless it carries more than a title.
 * - `formatting`: Bold, italics, links, a nested or a numbered list, which the
 *   text box would flatten.
 */
export type SectionRefusal = "table" | "code" | "macro" | "formatting";

/**
 * What a scope's mark did to the instants ([`move_seen`]), which its *Undo*
 * hands back to [`put_back_seen`].
 */
export type SeenMove = { 
/**
 * The instant it moved them to.
 */
to: string, 
/**
 * Whether it moved the one instant, `at` ([`MarkScope::everything`]).
 */
everything: boolean, 
/**
 * `at` before, where `everything`.
 */
at: string | null, 
/**
 * Each pipeline's own before, for [`MarkScope::pipelines`].
 */
pipelines: Array<PipelineSeen>, };

/**
 * One named value of a [`Block::Settings`].
 */
export type Setting = { name: string, 
/**
 * The value as the source holds it. Empty for a `secret` one: the
 * adapter never sends a password's value to the shell.
 */
value: string, 
/**
 * Set by something above this entity (a TeamCity project's parameter
 * seen on a configuration).
 */
inherited: boolean, secret: boolean, 
/**
 * Whether the block's `write_op` may change it.
 */
editable: boolean, description: string | null, };

/**
 * A page's view as [`LiveSources::shown`] answers it (ADR-0042): the view,
 * and when it was read where it is what knobas held rather than a read made
 * now. On the wire it is the view's own object with `held_at` beside its
 * fields, absent for a read made now.
 */
export type ShownView = { held_at?: string, 
/**
 * The rows ADR-0020 rule 7 drew as plain text because the mirror has not
 * synced their entity yet, each with the id its adapter named for it
 * (the third smoothness pass of PR #2479): a page may *read* through it,
 * as the repository page reads a branch made on the forge since the last
 * sync, but never link to it, since no item page holds it. Absent on the
 * wire when empty.
 */
unsynced?: Array<Unsynced>, 
/**
 * Where the section is a branch's tree the sync does not store because
 * it is past the cap (100,000 entries; the stored-trees pass of PR
 * #2479), how many entries it holds at least: the page says so, and
 * its folders are read from the source as before. Absent on the wire
 * otherwise.
 */
tree_unkept?: number, 
/**
 * Drawn from the mirror's records, not read (#2738, ADR-0042): the
 * view an adapter's page draws with no network, as of the sync at
 * `held_at`, which the page says, and whose actions it offers none of
 * until the source has answered. Absent on the wire when not.
 */
drawn?: boolean, sections: Array<ViewSection>, 
/**
 * What a reader can do to the entity, drawn as a toolbar between the
 * detail's header and the tabs, on every tab (issue #702, spec #701).
 * Empty draws no toolbar. Absent on the wire reads as empty, so a view
 * drawn before the toolbar decodes.
 *
 * A [`Block::Actions`] is for an action that belongs to one section; an
 * action is in one place or the other, never both.
 */
actions: Array<ViewAction>, 
/**
 * The zone this view's instants are said in (#3002,
 * `knobas:adapter@1.21.0` and later): `UTC` or a place of the IANA
 * database, `Europe/Berlin`, such as the zone the source's server
 * writes into its logs. The shell then says every clock time and day
 * it words from an instant of the view in it, and the reader's own
 * clock in the time's title. No offset and no abbreviation: neither
 * knows summer time (battery clause 57, [`SourceView::check_zone`]). A
 * name the web view can't resolve reads as none. `None`, the default,
 * says the reader's clock. Left out when `None`.
 */
zone?: string, };

/**
 * One signal on one ticket: what the card and the list row draw.
 *
 * Issue #815.
 */
export type Signal = { kind: SignalKind, 
/**
 * The words drawn beside the dot (*blocked by OPS-77*).
 *
 * Other examples: *build failed*, *PR #142 open*.
 */
text: string, tone: Tone, };

/**
 * Which fact a [`Signal`] states: the four values `has:` takes.
 *
 * - `failing-build`: A build in the ticket's reach is red.
 * - `blocker`: Something is in the ticket's way.
 * - `open-pr`: A pull request of the ticket's is open.
 * - `review-for-me`: One of those asks the user for a review.
 *
 * Issue #815.
 */
export type SignalKind = "failing-build" | "blocker" | "open-pr" | "review-for-me";

/**
 * A length the adapter gives as numbers, never as a style (spec #2719,
 * *Blocks*): a table column's width, and the track of a block that
 * arranges others. The shell clamps each number to its bounds and applies
 * it in its one way of setting a length.
 */
export type Size = { "type": "pixels", px: number, } | { "type": "fraction", fr: number, } | { "type": "between", least: number, most: number | null, } | { "type": "wrap", px: number, };

/**
 * Which source an entity came from, as the detail view names it.
 *
 * Every field falls back to the source id, because `run_once` syncs sources
 * that have no `knobas.source_config` row (tests, ad-hoc imports, interfaces
 * §1). An entity whose source was deleted still has to render.
 */
export type SourceRef = { id: string, 
/**
 * The configured display name, falling back to the id: `run_once` syncs
 * sources that were never configured, so there is not always a name.
 */
display_name: string, 
/**
 * The *adapter* kind (`jira`, `mock`), not the instance id.
 */
adapter_kind: string, 
/**
 * Whether the user has this source turned on, **as of this read** --
 * derived in the [`DETAIL`] statement, never stored (issue #204).
 *
 * The detail reaches past `sync.live_item` on purpose (§5a), so it opens
 * entities every other reader hides -- and since migration `0012` there
 * are two reasons a reader hides one. `deleted_at` marks the first
 * (withdrawn upstream); this marks the second (turned off by the user),
 * and the banner needs both because the remedies differ: nothing undoes
 * a withdrawal, one click undoes a disable -- which is also why it is
 * derived: a stored marker would still say "off" after that click.
 *
 * `true` for a source with no configuration row, matching `0012`'s
 * `coalesce(enabled, true)`: absence of configuration is not a decision
 * the user made.
 */
enabled: boolean, };

/**
 * The statuses one source's live ticket corpus shows, in the board's order.
 *
 * Issue #177.
 */
export type SourceStatuses = { source_id: string, 
/**
 * Never carries the terminal group: "no status" is something a ticket can
 * be *in*, not something it can be moved to.
 */
statuses: Array<string>, };

/**
 * What [`Source::view`](crate::Source::view) answers for one entity: its
 * sections, in the order the shell draws them as tabs. The first is the one a
 * detail opens on.
 */
export type SourceView = { sections: Array<ViewSection>, 
/**
 * What a reader can do to the entity, drawn as a toolbar between the
 * detail's header and the tabs, on every tab (issue #702, spec #701).
 * Empty draws no toolbar. Absent on the wire reads as empty, so a view
 * drawn before the toolbar decodes.
 *
 * A [`Block::Actions`] is for an action that belongs to one section; an
 * action is in one place or the other, never both.
 */
actions: Array<ViewAction>, 
/**
 * The zone this view's instants are said in (#3002,
 * `knobas:adapter@1.21.0` and later): `UTC` or a place of the IANA
 * database, `Europe/Berlin`, such as the zone the source's server
 * writes into its logs. The shell then says every clock time and day
 * it words from an instant of the view in it, and the reader's own
 * clock in the time's title. No offset and no abbreviation: neither
 * knows summer time (battery clause 57, [`SourceView::check_zone`]). A
 * name the web view can't resolve reads as none. `None`, the default,
 * says the reader's clock. Left out when `None`.
 */
zone?: string, };

/**
 * One part of a [`ViewValue::Span`] (spec #2939, #2941): a loop's pass,
 * from `from` to `to`, both RFC 3339 instants.
 */
export type SpanPiece = { from: string, to: string, };

/**
 * The four lists, and which day the first of them is about.
 *
 * Issues #288 and #932. `CONTEXT.md`'s **digest**, drawn from the mirror and
 * the activity stream for the configured usernames. Mine only (bar
 * [`infrastructure`](Self::infrastructure)): it describes the person the
 * sources were configured as, never a colleague.
 */
export type StandupDigest = { 
/**
 * The day [`yesterday`](Self::yesterday) is really about, in the reader's
 * own reckoning -- Friday, on a Monday.
 *
 * `None` when the rule found nothing inside [`LOOKBACK_DAYS`], which is a
 * week of silence and not an error. The view says so; a date filled in
 * anyway would be a heading over an empty list claiming that day was
 * quiet, when what happened is that no day was found.
 *
 * `"2026-08-28"` on the wire.
 */
yesterday_day: string | null, 
/**
 * The newest earlier day with any of the user's activity, newest first.
 */
yesterday: Array<DigestLine>, 
/**
 * What has been touched since the day's own midnight, plus the running
 * timer's target, newest first.
 */
today: Array<DigestLine>, 
/**
 * The user's items a source calls stuck or a link calls blocked.
 *
 * An item can be on this list twice, once for each reason: they are two
 * different facts about it, and collapsing them would throw one of them
 * away.
 */
blockers: Array<DigestLine>, 
/**
 * The monitor alerts since the last working day (#932, R-13.4): every
 * [alert](knobas_sync::alerts) that was open at any point from the start
 * of [`yesterday_day`](Self::yesterday_day) -- or of today, when no such
 * day was found -- to the end of today, newest first.
 *
 * **Not mine only**, unlike the three lists above: a monitor has no owner
 * in the mirror, and the standup asks what happened to the estate, not
 * what happened to you. A monitor's restart is not here: the mirror
 * records a state change, not why it changed.
 *
 * One line per alert: `kind` `"monitor"`, `verb` `"down"` or `"warn"`,
 * `reason` the duration (`was down 12 min`, `is still down`) and `at` when
 * it began.
 */
infrastructure: Array<DigestLine>, };

/**
 * What happened to one step.
 *
 * Stored as lowercase text in `knobas.start_work_step.outcome`, whose
 * `start_work_outcome_chk` (migration 0008) allows exactly these
 * spellings.
 *
 * - `pending`: Planned; nothing has been attempted.
 * - `running`: Dispatched, no answer yet -- what tells a slow step from a
 *   stuck one (story 11).
 * - `succeeded`: The effect exists at the source.
 * - `queued`: The source could not take the write, so it is a **pending
 *   write** and will go when the source can (story 15).
 *
 *   Deliberately neither a success nor a failure. The flow's completion
 *   and the write's delivery are different events and the two must not be
 *   conflated: a queued step has changed nothing at the source yet, so the
 *   sequence waits rather than reporting a step that has not happened.
 * - `failed`: The source refused, or knobas could not go on.
 * - `skipped`: The user chose not to run it (story 14).
 */
export type StartWorkOutcome = "pending" | "running" | "succeeded" | "queued" | "failed" | "skipped";

/**
 * One step of one flow.
 *
 * Issue #44. `payload` is untyped on the wire for `submit_write`'s reason:
 * `WriteOp` grows per milestone.
 */
export type StartWorkStep = { id: number, 
/**
 * The ticket the flow is about -- and the flow's identity.
 */
ticket_id: string, step: StartWorkStepKind, 
/**
 * Where the step sits in the sequence.
 *
 * The stepper renders in this order.
 */
position: number, outcome: StartWorkOutcome, 
/**
 * **The proposal**, as the user last left it: the serialized
 * `knobas_source::WriteOp` a dispatching step will submit, or the link's
 * relation.
 */
payload: unknown, 
/**
 * The `knobas.write_queue` row this step dispatched, once it has one.
 *
 * What makes a retry safe: a step whose write is still open is retried by
 * acting on *that* write rather than by queueing a second one.
 */
write_id: number | null, 
/**
 * What happened, in whoever's words. Untrusted source text.
 */
detail: string | null, updated_at: string, };

/**
 * The steps a start-work flow is made of.
 *
 * Stored as lowercase text in `knobas.start_work_step.step`, whose
 * `start_work_step_chk` (migration 0008) allows exactly these spellings --
 * and `ALL` is what the test that pins the two together walks.
 *
 * Three of the four are `knobas_source::WriteOp` identifiers and one is
 * not: [`LinkPullRequest`](Step::LinkPullRequest) is a **knobas link**,
 * created through the link store and never written to either source,
 * which is the whole reason the relationship survives regardless of what
 * Jira or Gitea happens to record (story 9).
 *
 * - `create_branch`: The branch, in the repository the user chose.
 * - `create_pull_request`: The draft pull request, from that branch.
 * - `link_pull_request`: The knobas link from the pull request back to the
 *   ticket.
 * - `transition`: The ticket, to In Progress.
 */
export type StartWorkStepKind = "create_branch" | "create_pull_request" | "link_pull_request" | "transition";

/**
 * The chip a row draws: the resolved [`KindPaths::state`].
 *
 * `EntityRow.state` on the wire. `text` is source text (or the adapter's
 * rename of it) and is drawn as text. `tone` is `None` for a value its map
 * declares without one: a chip in the neutral style, an uncoloured
 * monogram (spec #2463).
 */
export type StateChip = { text: string, tone: Tone | null, };

/**
 * One step of a [`Block::Steps`] (spec #2784, #2792): its name drawn in
 * its segment, the segment's tone, and the tip said on hover and to a
 * screen reader. `state` is the view state a press goes to, on the same
 * page, source and path, in place of the address's own: every key it names
 * is one the page names
 * ([`RolePage::state_keys`](crate::role::RolePage::state_keys), battery
 * clause 36). `None` draws a step no press reaches. Left out when `None`.
 */
export type Step = { name: string, tone: Tone, tip: string, state?: Record<string, string[]>, 
/**
 * The passes it ran, in order, where the step is a loop (spec #2857,
 * #2865, `knobas:adapter@1.14.0` and later): one segment however many,
 * with a tick for each, in the tone of its last pass in place of `tone`,
 * and how many ran after its name. The adapter finds them: the shell
 * folds no steps. Left out when empty, so a step without passes is as it
 * was.
 */
passes?: Array<StepPass>, 
/**
 * What the step loops over, as a line, where it is a loop (#2976,
 * `knobas:adapter@1.17.0` and later): the line a values by step
 * column's `loop` holds, such as `once for each box`. It makes the step
 * a loop whatever its `passes`, so one that ran none says `×0` on the
 * bar. Said after its tip on hover and to a screen reader, so leave it
 * out of the tip. Not blank (battery clause 36). Left out when `None`.
 */
loop?: string, };

/**
 * One time round a loop, a [`Step`] with `passes` (spec #2857, #2865): drawn
 * as a tick on the loop's one segment, in its tone. On hover and to a screen
 * reader the tick says its label, then its tip where it has one.
 */
export type StepPass = { 
/**
 * What the pass is told by, such as the batch it worked on (`B03`): a
 * name, never the word *pass* nor *pass N of M*. Not blank (battery
 * clause 36). Left out for a pass with no name of its own, which hands
 * its `number` instead (#2962, 1.16.0). Left out when `None`.
 */
label?: string, 
/**
 * The pass's own number as a short text, such as `87`, where it has no
 * `label` (#2962, 1.16.0): the tick says *pass 87*. knobas counts
 * nothing, so a window can't break it. Never beside a `label`, and not
 * blank (battery clause 36). Left out when `None`.
 */
number?: string, 
/**
 * The pass the item stands or stopped in has the item's.
 */
tone: Tone, 
/**
 * Said after the label. Not blank (battery clause 36); `None` where the
 * label says it all. Left out when `None`.
 */
tip?: string, 
/**
 * The view state a press on the tick goes to, as a step's: every key it
 * names is one the page names (battery clause 36). `None` draws a tick
 * no press reaches. Left out when `None`.
 */
state?: Record<string, string[]>, };

/**
 * One proposal, as the tray draws it: the row, and **both** its ends.
 *
 * Both, unlike [`crate::link::LinkEntry`], which resolves the end the reader is
 * not on. The tray is not read from either end -- it is read from a room -- so
 * there is no "here" for it to leave out, and #41's story 20 wants both ends
 * openable before deciding.
 */
export type SuggestionEntry = { link: LinkRow, from: LinkEnd, to: LinkEnd, };

/**
 * An item with proposals the tray does not draw, and how many (#774).
 */
export type SuggestionMore = { item: LinkEnd, 
/**
 * The item's proposals in the room that the tray did not draw.
 */
more: number, };

/**
 * One page of a room's proposals, and how many there are in all.
 *
 * `total` is the whole room, not the page -- #41's story 19 is "see how many
 * suggestions are waiting, so that I can choose when to spend attention on
 * them", and a number capped by `limit` answers a different question. Same
 * shape and same reason as [`EntityPage`].
 */
export type SuggestionPage = { rows: Array<SuggestionEntry>, 
/**
 * Every proposal in the room, before `limit`.
 *
 * The number the Proposed links badge shows.
 */
total: number, 
/**
 * Items holding more proposals than one item shows (#774), most hidden
 * first. The bound is applied by `suggest::proposals`.
 */
more: Array<SuggestionMore>, };

/**
 * One cell of a [`DocBlock::Table`] (#2436): the blocks it holds, as a page
 * body's are (paragraphs, lists, code, panels, a nested table, a
 * placeholder), and the columns and rows it spans, each at least 1.
 *
 * `header` is per cell: a first row of header cells is the table's header
 * row, and a header cell opening a body row heads that row (a header column).
 */
export type TableCell = { header: boolean, blocks: Array<DocBlock>, colspan: number, rowspan: number, };

/**
 * One column of a [`Block::Table`](crate::view::Block::Table).
 */
export type TableColumn = { 
/**
 * The header. Empty draws none, as a state column's; a table none of
 * whose columns has a label, and which picks no rows, draws no header
 * row (#2972).
 */
label: string, kind: ColumnKind, 
/**
 * The column's width; `None` is one fraction of the room the fixed
 * widths leave.
 */
width: Size | null, 
/**
 * How finely an `instant` column says its times (#2976,
 * `knobas:adapter@1.17.0` and later): [`GRAIN_SECOND`] says each to the
 * second, `11:30:12`, as a server's log needs where five events share
 * a minute. Only on an `instant` column, and only that word (battery
 * clause 48). `None`, the default, says the minute, as Builds does. A
 * table says a clock time to the millisecond only in a column said from
 * a start (`since`, #2972). Left out when `None`.
 */
grain?: string, 
/**
 * The reader's words are matched against this column's cells (#2974,
 * `knobas:adapter@1.17.0` and later): as they type in the filters'
 * search, knobas narrows the rows it holds, with no read, best match
 * first. Only on a column of [`SEARCHED_KINDS`], in the table that names
 * no `id`, in a view whose filters block has a search (battery clause
 * 48). Left out when `false`.
 */
searched?: boolean, 
/**
 * The start an `instant` column says its times from (#2972,
 * `knobas:adapter@1.17.0` and later), RFC 3339, such as a run's first
 * entry: its cells are said as *Step by step* says a step's *Began*,
 * `+40 ms`, each with its clock time to the millisecond in its title.
 * Only on an `instant` column and never beside `grain` (battery clause
 * 48). `None`, the default, says each on the clock. Left out when
 * `None`.
 */
since?: string, 
/**
 * Where the column's header and cells stand (#3014,
 * `knobas:adapter@1.21.0` and later): [`ALIGN_END`] sets them at its
 * right edge, as a log says each entry's step at the row's end. A text
 * too long is still cut at its end. Only on a `text` or a `mono`
 * column, and only that word (battery clause 48); a column of figures
 * stands at the right by itself. `None`, the default, sets them at the
 * left. Left out when `None`.
 */
align?: string, };

/**
 * That a [`Block::Table`](crate::view::Block::Table) reads its rows past
 * what the mirror keeps from the source (spec #2719, #2747): as the reader
 * scrolls to its end, or its end is in view, knobas asks
 * [`Source::page_older`](crate::Source::page_older) for the items before
 * its last row and draws them under it, until the source says there are
 * no more. The adapter's words for the two things the shell says of it.
 */
export type TableOlder = { 
/**
 * The press that reads the next rows where the end is not reached by
 * scrolling (`"Older transfers"`).
 */
more: string, 
/**
 * The line said once the source has no older row (`"The start of the
 * yard's history."`).
 */
start: string, };

/**
 * One row of a [`Block::Table`](crate::view::Block::Table). Every row is
 * one height, whatever its cells hold.
 */
export type TableRow = { 
/**
 * The row's identity, unique in the table and the same on the next
 * read while it is the same row (an item's key): what the shell keeps a
 * drawn row by.
 */
key: string, 
/**
 * One value a column, in the columns' order; `None` draws an empty
 * cell, and so does a column past the row's last value.
 */
cells: Array<ViewValue | null>, 
/**
 * The path of the address the row opens, on the same page and source
 * (#2733): a press or `Enter` opens it, and from there `J` and `K` step
 * through the rows of the table that have one, in its order. `None` is
 * a plain row. Absent on the wire reads as `None`.
 */
path: string | null, 
/**
 * The item the row is (#2748), as an entity id: what the row's actions
 * target unless one names another (a [`ViewAction::entity`]), and what
 * the shell finds the row's echo by. `None` is a row that is no item;
 * its actions target the item they name, or else the page address the
 * row stands on (#2749). Left out when unset.
 *
 * [`ViewAction::entity`]: crate::view::ViewAction::entity
 */
entity?: string, 
/**
 * The row's actions (#2748): source actions drawn at the row's end, in
 * the room of one row, each queued through the write queue as a
 * toolbar's is. One the row cannot take now is drawn disabled with its
 * `disabled` reason; one that can never apply to it is left out. Left
 * out when empty.
 */
actions?: Array<ViewAction>, 
/**
 * The row's links (spec #2838, story 57, #2869, interface 1.13.0):
 * words that open an address on the same page and source, as a
 * problem block's links do, drawn at the row's end before its actions.
 * A press is the link's, never the row's: one whose `path` is the
 * row's opens it as the row does, with its view state, so `J` and `K`
 * step on from there (a transfer's *Messages* tab, one press from the
 * yard). A link is no write. Worded, and naming only keys its page
 * names (battery clause 37). On an item's detail, which has no view
 * state, none is drawn. Left out when empty.
 */
links?: Array<PageLink>, 
/**
 * The view state the row opens with (#2972, `knobas:adapter@1.17.0` and
 * later), in place of the address's own, as a link's: a step's row opens
 * its item's *Trace* at that step. Only beside a `path`, and naming only
 * keys its page names (battery clause 37). A row whose address is the
 * one its table stands on opens as a tab does, and starts no walk. A
 * component built against an earlier minor has it dropped by the host.
 * Left out when empty.
 */
state?: Record<string, string[]>, 
/**
 * The row's tone (#2972, `knobas:adapter@1.17.0` and later), drawn as
 * *Step by step* draws a step's: `err` and `warn` mark its start, its
 * first words and its span, `info` its span, `muted` quiets its words,
 * and `ok` draws nothing. Where it marks the row, knobas says *Error:*
 * or *Warning:* to a screen reader before its first words, so a table
 * needs no `state` cell for it; hand one where you have a word of your
 * own. A component built against an earlier minor has it dropped by the
 * host. Left out when `None`.
 */
tone?: Tone, };

/**
 * How [`PipeStep::Take`] reads the bytes it cuts out of the file.
 */
export type TakeAs = "bytes" | "xml_text" | "xml_attribute" | "json_string";

/**
 * How one test came out in one run: its history, newest first (#855).
 */
export type TestOutcome = { 
/**
 * The run, as an entity id.
 */
run: string, number: string | null, branch: string | null, status: TestStatus, };

/**
 * How a test came out.
 */
export type TestStatus = "failed" | "passed" | "ignored";

/**
 * A run's test summary (#1448): how many tests failed, passed and were
 * ignored. A count the run's record leaves out while another reads is
 * zero.
 */
export type TestSummary = { failed: number, passed: number, ignored: number, };

/**
 * One file with matching lines.
 */
export type TextFile = { 
/**
 * From the repository's top.
 */
path: string, 
/**
 * Its first [`MOST_PER_FILE`] matching lines.
 */
hits: Array<TextHit>, 
/**
 * How many more lines of it match.
 */
more: number, };

/**
 * What a search found.
 */
export type TextFound = { from: TextFrom, 
/**
 * The commit read: the clone's, or the working tree's `HEAD`.
 */
commit: string | null, 
/**
 * The branch the files index reads, for [`TextFrom::Index`].
 */
branch: string | null, 
/**
 * The files whose lines match, in path order.
 */
files: Array<TextFile>, 
/**
 * Paths whose name holds the text, when asked ([`TextQuery::names`]).
 */
names: Array<string>, 
/**
 * How many files were read.
 */
searched: number, 
/**
 * How many were skipped: binary, or over [`FILE_CAP`].
 */
skipped: number, 
/**
 * The search stopped at [`MOST_HITS`] lines (or the names at
 * [`MOST_NAMES`]): there are more.
 */
cut: boolean, 
/**
 * The pattern does not parse: what is wrong with it.
 */
invalid: string | null, 
/**
 * Why nothing could be searched, for [`TextFrom::None`].
 */
why: string | null, 
/**
 * A newer search stopped this one: draw nothing of it.
 */
stale: boolean, };

/**
 * Where an answer's lines were read.
 */
export type TextFrom = "clone" | "working_tree" | "index" | "none";

/**
 * One matching line.
 */
export type TextHit = { 
/**
 * From 1.
 */
line: number, 
/**
 * The line, cut around its first hit when long, in parts.
 */
parts: Array<TextPart>, };

/**
 * One part of a line shown: matched or not.
 */
export type TextPart = { 
/**
 * Raw file text: drawn as text, never as markup.
 */
text: string, hit: boolean, };

/**
 * What the reader asked: the words, and the two switches beside them.
 */
export type TextQuery = { 
/**
 * What is typed: words, matched in order on one line with anything
 * between (a `"`-quoted phrase as typed, text with no space as one
 * literal), or a pattern when `regex` is on.
 */
text: string, 
/**
 * *Aa*: match the case typed. Off, the case is smart: a query with an
 * upper-case letter matches its case, one without matches every case.
 */
case_sensitive: boolean, 
/**
 * *.\**: `text` is a regular expression (Rust's `regex` syntax).
 */
regex: boolean, 
/**
 * Also answer the paths whose name holds `text` (*Search in
 * repository*, which may be a file's name as well as its text).
 */
names: boolean, };

/**
 * A ticket's thread, oldest first.
 *
 * Issue #819.
 */
export type Thread = { 
/**
 * In the source's order, oldest first.
 */
comments: Array<ThreadComment>, 
/**
 * The accounts `@me` resolves to, so the shell can mark `@name` in a body
 * by the same identity this read matched.
 */
me: Array<string>, };

/**
 * One comment of a thread.
 *
 * Issue #819.
 */
export type ThreadComment = { 
/**
 * Who wrote it, as the source names them to a person (Jira's
 * `displayName`), else their account. `None` when the record says nobody.
 */
author: string | null, 
/**
 * When it was written. `None` when the source's stamp is absent or reads
 * as no time: such a comment keeps its place in the source's order.
 *
 * RFC 3339 on the wire.
 */
at: string | null, 
/**
 * The text as the source wrote it, untrusted. Drawn by
 * [`markup`](Self::markup), never as HTML.
 */
body: string, 
/**
 * How the source writes it (#2308), as the ticket's kind declares:
 * `jira_wiki` for Jira, `text` where nothing is declared.
 */
markup: Markup, 
/**
 * The reader wrote it: its author's account is one of the identity's.
 */
mine: boolean, 
/**
 * The comment mentions the reader (R-5.3): one of the accounts its
 * kind declares it mentions (`CommentPath::mentions`, #2683) is one
 * `@me` resolves to. The adapter reads them out of its own spelling;
 * knobas reads no name out of the text, as the Inbox's *mentioned*
 * rule reads none.
 */
mentions_me: boolean, };

/**
 * One thing of a ticket a person can change, with the value the source
 * holds now.
 */
export type TicketField = { 
/**
 * `title`, `assignee`, `priority` or `labels` for the four the op names.
 * Any other id is the adapter's own, and its value goes in
 * `EditTicket::fields` under it.
 */
id: string, 
/**
 * What the field is called, in the reader's language (*Assignee*, *Due date*).
 */
label: string, kind: TicketFieldKind, 
/**
 * What the source holds now, in the form the kind takes; `null` for none.
 */
value: unknown, 
/**
 * What the value reads as where it is not the value itself: a person's
 * name for an account, a choice's label for its value.
 */
shown?: string, 
/**
 * It may not be cleared.
 */
required: boolean, 
/**
 * Why it cannot be changed now, in words a person can act on; absent is
 * editable. (*Not on this ticket's edit screen in Jira.*)
 */
readonly?: string, };

/**
 * The control a [`TicketField`] takes, and so the form of its value.
 *
 * - `text`: one line of text. Value: a string.
 * - `choice`: one of `options`, all of them here. Value: an option's `value`.
 * - `search`: one of a list too long to send with every ticket, read through
 *   `field_options`. Value: an option's `value`. `scope` names the list in
 *   the adapter's own words, so one answer serves every ticket whose field
 *   names the same scope. `person`: the options are accounts.
 * - `labels`: several short names. Value: an array of strings. `create`: a
 *   name the source has not seen may be added. With `scope`, the names on
 *   offer are read through `field_options`; without, the shell offers the
 *   ones the mirror holds for the source.
 * - `date`: a calendar day. Value: `YYYY-MM-DD`.
 * - `number`: a number. Value: a JSON number.
 * - `flag`: yes or no. Value: a boolean.
 *
 * The kinds are documented here and not on each variant because the
 * generated TypeScript carries a type's doc but not a variant's (#1325).
 */
export type TicketFieldKind = { "type": "text" } | { "type": "choice", options: Array<FieldOption>, } | { "type": "search", scope: string, person: boolean, } | { "type": "labels", scope: string | null, create: boolean, } | { "type": "date" } | { "type": "number" } | { "type": "flag" };

/**
 * What a person may change on one ticket besides its status, in the order
 * the source would show them.
 */
export type TicketFields = { fields: Array<TicketField>, };

/**
 * A chip of a [`TimelineEntry`] (spec #2784, #2794): words that open an
 * address on the same page and source, its path and its view state, as a
 * rail's row does. Every key the state names is one the page names
 * ([`RolePage::state_keys`](crate::role::RolePage::state_keys), battery
 * clause 38).
 */
export type TimelineChip = { label: string, path: string, 
/**
 * Absent on the wire reads as empty; left out when empty.
 */
state?: Record<string, string[]>, };

/**
 * One entry of a [`Block::Timeline`] (spec #2784, #2794). Every string is
 * source text, interpolated.
 */
export type TimelineEntry = { 
/**
 * When it happened, in RFC 3339 to the millisecond
 * (`2026-12-01T11:59:40.250Z`); the shell says it as a clock time with
 * its milliseconds. Never before the entry before it (battery clause
 * 38).
 */
at: string, 
/**
 * The entry's mark: `err` and `warn` are what the *Problems* filter
 * keeps.
 */
tone: Tone, 
/**
 * Whether it heads the entries after it, up to the next heading (a
 * step's start): drawn as a heading, and what the *Steps* filter keeps.
 * Left out when `false`.
 */
heading?: boolean, 
/**
 * What the entry is of, in a column of its own: the step it falls in,
 * the part that wrote it.
 */
label: string, text: string, 
/**
 * Addresses the entry names, each drawn as a chip after its text. Left
 * out when empty.
 */
chips?: Array<TimelineChip>, 
/**
 * What the entry changed, in order, each drawn as a line under it (spec
 * #2857, #2860, `knobas:adapter@1.14.0` and later): a filter that keeps
 * the entry keeps them. One name may stand twice, where the entry wrote
 * it twice. Left out when empty, so an entry without changes is as it
 * was.
 */
changes?: Array<EntryChange>, };

/**
 * What a value means to a reader, in the shell's five words.
 *
 * * `ok`: done and good (a merged pull request, a passing build).
 * * `warn`: needs a look, nothing has failed yet.
 * * `err`: failed (a failing build).
 * * `info`: in motion or open (an open pull request, a running build).
 * * `muted`: over and of no further interest (a closed pull request).
 *
 * Serialized lowercase, the spelling the TypeScript mirror and a declared
 * path's value map both use.
 *
 * The adapter says which; the shell owns the colours.
 */
export type Tone = "ok" | "warn" | "err" | "info" | "muted";

/**
 * One entry of a [`Block::Tree`].
 */
export type TreeEntry = { name: string, kind: EntryKind, 
/**
 * A file's size in bytes; `None` for a directory or a submodule.
 */
size: number | null, 
/**
 * The section that opens it in the same tab; `None` for one that cannot
 * be opened here (a submodule is another repository).
 */
section: string | null, };

/**
 * The answer the checkout panel draws: a state, or why there is none.
 *
 * None of these is an error. A checkout panel is worth drawing without a
 * state, and each arm is a sentence the panel says.
 *
 * - `read`: git answered.
 * - `no_git`: No `git` on `PATH`.
 * - `not_a_repo`: The path is not a git working tree, or not there at all.
 * - `failed`: git ran and did not answer: it timed out, or refused with
 *   `reason`.
 *
 * Issue #704.
 */
export type TreeRead = { "status": "read" } & WorkingTreeState | { "status": "no_git" } | { "status": "not_a_repo" } | { "status": "failed", reason: string, };

/**
 * How a source names the sections of a tree by their path (#2298): what a
 * link to a file several directories deep reads before any listing has
 * named its sections (#2244). The id of a directory below the top is `dir`
 * followed by its path from the top (`src/lib`), a file's `file` followed
 * by its path (`src/lib.rs`); the top is the tab's own section.
 *
 * Declared by the adapter for each kind whose view draws a tree, and carried
 * to the shell on the entity's detail, so the shell builds an id only from
 * the source's own words and never takes one apart (ADR-0020 rule 3). Only a
 * prefetch: the section a listing names is the one the shell keeps, and an
 * id the source refuses goes unheard.
 */
export type TreeSections = { 
/**
 * What a directory's path follows in its section id (Gitea: `files:`).
 */
dir: string, 
/**
 * What a file's path follows in its section id (Gitea: `file:`).
 */
file: string, };

/**
 * What is uncommitted at a checkout.
 *
 * Issue #824, ADR-0026.
 */
export type UncommittedDiff = { 
/**
 * Changed in the working tree and not staged (`git diff`).
 */
unstaged: CappedDiff, 
/**
 * Staged and not committed (`git diff --cached`).
 */
staged: CappedDiff, 
/**
 * Paths git does not track and does not ignore, in git's order; a new
 * directory once, with its trailing `/`.
 */
untracked: Array<string>, 
/**
 * More than [`MAX_UNTRACKED`] paths were untracked; the rest are not
 * listed.
 */
untracked_truncated: boolean, 
/**
 * The checkout's stamp this was read at, as hex (ux26): the page's
 * epoch, so a re-read on focus that brings a new one reads its rendered
 * sides again. Absent where the stamp could not read the checkout.
 */
stamp?: string, };

/**
 * Why knobas could not fill a [`DocBlock::Include`] when the reader was read.
 *
 * - `not_mirrored`: The mirror holds no page of that title in that space of
 *   the same source (another space, no access, deleted).
 * - `no_excerpt`: The page is mirrored, but marks no excerpt.
 * - `too_deep`: The include sits more than [`INCLUDE_DEPTH`] includes deep.
 * - `cycle`: The page is already on the way here: a page including itself,
 *   or one including a page that includes it.
 */
export type Unfilled = "not_mirrored" | "no_excerpt" | "too_deep" | "cycle";

/**
 * How many items of `kind` under one parent are unread in `tone` (#3020):
 * part of [`PageRail::unread`], never zero.
 */
export type UnreadCount = { kind: string, tone: Tone, 
/**
 * The parent's entity id, as a row's [`entity`](RailRow::entity) names
 * it; `None` for items that name no parent.
 */
parent?: string, count: number, };

/**
 * A list narrowed to its unread items (the *New* pill): which ones.
 */
export type UnreadList = { 
/**
 * The kind and tone, as the rail's count names them.
 */
of: UnreadOf, 
/**
 * The parents they stand under, by entity id; `None` for the whole
 * source.
 */
under?: Array<string>, };

/**
 * The items a [`RailCount`] counts that can be read (#3020): those of
 * `kind`, one of the page's `draws`, whose state chip draws `tone`, one of
 * the tones the kind declares can be read
 * ([`KindPaths::unread`](crate::KindPaths::unread)). On the wire
 * `{"kind": "transfer", "tone": "err"}`. Clause 59 holds a rail to it
 * ([`PageRail::check_unread`]); knobas leaves a count that names another
 * kind or tone the adapter's own.
 */
export type UnreadOf = { kind: string, tone: Tone, };

/**
 * A row's children that were not sent.
 */
export type Unsent = { 
/**
 * How many, where the source knows. Never 0. Left out where unknown.
 */
count?: number, };

/**
 * One row of a [`ShownView`] whose entity the mirror does not hold yet: its
 * section, its title as drawn, and the id the adapter named for it.
 */
export type Unsynced = { section: string, title: string, entity_id: string, };

/**
 * What a pasted URL resolved to: the entity, and the kind that says where it
 * opens (issue #496).
 *
 * Deliberately not an [`EntityRow`] and not an [`EntityDetail`]. A paste
 * answers one question -- *which entity is this link* -- and the frontend
 * then navigates to that entity's own address, at which point the detail is
 * fetched by the read that already exists. Answering with a row here would
 * make every paste pay for a title and a path nothing on the way draws, and
 * would put a second statement in the tree that has to keep in step with
 * `sync.live_item`'s columns.
 *
 * `kind` rather than only the id because an entity id names a *namespace*
 * and a key (`gitea:acme/svc#142`), not a kind, and the address an entity
 * opens at is `#/<kind>/<id>` -- or, for an asset or a route, the Tree's own
 * encoder. The frontend has one function that turns the pair into an
 * address; it has nothing that turns an id alone into one.
 */
export type UrlMatch = { entity_id: string, kind: string, };

/**
 * One column of a [`Block::ValuesByStep`] (spec #2857, #2862): a step, or
 * one pass of a loop.
 */
export type ValueColumn = { 
/**
 * What it is told by. Not blank (battery clause 44). A loop's pass may
 * leave it out where it has no name of its own, and hands its `number`
 * instead (#2962, 1.16.0): a step always has one. A name, never the
 * word *pass* nor *pass N of M*, which knobas says before it. Left out
 * when `None`.
 */
label?: string, 
/**
 * How it ended, or stands: drawn on its header, and on the whole column
 * where the item stands in it (the block's `stands`).
 */
tone: Tone, 
/**
 * The first and the last entry it covers, both inclusive, from 0 in the
 * item's whole record.
 */
first: number, last: number, 
/**
 * The view state a press on its header goes to, on the same page, source
 * and path, in place of the address's own, as a [`Step`]'s. Every key it
 * names is one the page names (battery clause 44). `None` draws a header
 * no press reaches. Left out when `None`.
 */
state?: Record<string, string[]>, 
/**
 * A short text, the order the run reached the step in, such as `9`
 * (spec #2939, #2942, 1.16.0): *Step by step* draws it before the
 * name. The picture's mark for the step carries the same text as its
 * `label`. On a loop's pass with no `label`, the pass's own number
 * (#2962), said *pass 87*; never beside a pass's `label`, and not blank
 * (battery clause 44). knobas counts nothing, so a window can't break
 * it. Left out when `None`.
 */
number?: string, 
/**
 * The step's kind as a word, such as `Service call` (1.16.0): drawn
 * beside its name. Left out when `None`.
 */
kind?: string, 
/**
 * When it began, in RFC 3339 (1.16.0): *Step by step*'s *Began*, and
 * where its bar starts on the run's length. Left out when `None`.
 */
began?: string, 
/**
 * When it ended, in RFC 3339 (1.16.0). A running step has none, and its
 * *Took* counts on. Left out when `None`.
 */
ended?: string, 
/**
 * What the step loops over, as a line, such as `once for each
 * $created_msg/entry` (spec #2939, #2946, 1.16.0): it makes the column
 * a loop, drawn with how often it ran (`×10`), even one whose `passes`
 * are empty because it found nothing. Not blank (battery clause 44).
 * Left out when `None`.
 */
loop?: string, 
/**
 * The loop's passes, in order (spec #2939, #2946, 1.16.0), each a
 * column of the same shape with its `label`, as a [`Step`]'s passes are
 * since 1.14.0. They lie inside the loop's entries, apart and in order,
 * and a pass has no passes or `loop` of its own (clause 44). The loop's
 * entries outside every pass are its own. Left out when empty, so a
 * column without passes is as it was.
 */
passes?: Array<ValueColumn>, 
/**
 * The names the engine keeps for a loop (spec #2939, #2947, 1.16.0):
 * its list, the entry it stands at, its counter. A list is named by its
 * base, `items` for the writes `items[0]`, `items[1]`. Their writes in
 * the loop are its own, drawn in its box, and never stand among the
 * item's values. Only on a column with passes, each name once
 * (battery clause 44). Left out when empty.
 */
keeps?: Array<string>, 
/**
 * What the step called, as chips (spec #2939, #2945, 1.16.0): *Step by
 * step*'s *It called*. A loop hands each once, with its `count`. Each
 * worded and on the page's keys, a gone one leading nowhere (battery
 * clause 44). Left out when empty.
 */
called?: Array<Chip>, 
/**
 * Its errors and warnings, in order (1.16.0): the folded row shows the
 * first, the open row all of them. Left out when empty.
 */
lines?: Array<ValueLine>, 
/**
 * Its entries where they are not one run (#2964, 1.17.0), as an engine
 * that runs two paths of an item at once hands them: one path's step
 * holds entries 4, 8, 12 and 13, the other's 6, 7, 9 and 10. In order
 * and apart, the first beginning at `first` and the last ending at
 * `last`; the runs of all a block's columns stand apart, and so do those
 * of a loop's passes, each inside its loop's runs (battery clause 44).
 * A write belongs to the column one of whose runs holds its entry. A
 * window cuts a column to the runs it holds. A component built against
 * an earlier minor has them dropped by the host. Left out when empty: a
 * column without runs is one run, `first` to `last`.
 */
runs?: Array<ValueRun>, };

/**
 * An error or a warning of a [`ValueColumn`] (spec #2939, #2945, 1.16.0):
 * its `tone`, [`Tone::Err`] or [`Tone::Warn`], its words, and the chips it
 * names, such as the process it failed in (battery clause 44).
 */
export type ValueLine = { tone: Tone, 
/**
 * Not blank.
 */
text: string, 
/**
 * Left out when empty.
 */
chips?: Array<Chip>, };

/**
 * One run of a [`ValueColumn`]'s entries (#2964, 1.17.0): from `first` to
 * `last`, both inclusive, from 0 in the item's whole record.
 */
export type ValueRun = { first: number, last: number, };

/**
 * One write of a [`Block::ValuesByStep`] (spec #2857, #2862): a name was set,
 * changed or let go at one entry. It has a `before`, an `after` or both
 * (battery clause 44).
 */
export type ValueWrite = { 
/**
 * Not blank (battery clause 44).
 */
name: string, 
/**
 * The line of a name that is local to one path of the item, such as
 * `local to Map order`; `None` for the item's own. Two paths may each
 * hold a local one of the same name, so a name together with its line is
 * what a row of the grid is. Left out when `None`.
 */
local?: string, 
/**
 * The entry it happened at, from 0 in the item's whole record.
 */
entry: number, 
/**
 * The entry's instant, in RFC 3339, and none before the last write's
 * (battery clause 44).
 */
at: string, 
/**
 * What it held before; `None` where it had no value. Left out when
 * `None`.
 */
before?: HeldValue, 
/**
 * What it holds from here on; `None` where it is gone, as a local one is
 * with its path. Left out when `None`.
 */
after?: HeldValue, 
/**
 * A parameter of its column's step, passed in or handed back (spec
 * #2939, #2942, 1.16.0): it holds only inside that column, in every
 * view, and is never drawn as gone, so it has an `after` (battery
 * clause 44). `None`, the default, sets the item's own value. Left out
 * when `None`.
 */
side?: WriteSide, 
/**
 * What produced the value, such as `count(//entry)` (1.16.0): drawn on
 * one line under it, whole on hover. At most [`EXPRESSION`] bytes
 * (battery clause 44). Left out when `None`.
 */
expression?: string, };

/**
 * The values that stood before a [`Block::ValuesByStep`]'s first column (spec
 * #2857, #2862), under a label of their own: `Start` where the adapter knows
 * what the item started with, `Before entry 27` at a window's edge.
 */
export type ValuesBefore = { 
/**
 * Not blank (battery clause 44).
 */
label: string, 
/**
 * Each name with its line once (battery clause 44).
 */
values: Array<NamedValue>, };

/**
 * One write a view offers: a toolbar button ([`SourceView::actions`]) or one
 * in a [`Block::Actions`].
 *
 * **The source declares the dialog** (issue #702): its `fields`, its
 * sentence, its tone. The shell draws any action's dialog without knowing
 * which op it is, hands the values the reader gave, by field `name`, to its
 * table of payloads (`app/src/lib/detail/view/actions.ts`, one entry per op),
 * and draws no action whose op has no entry there or that the source's
 * descriptor does not declare.
 *
 * An action with no fields, no sentence, no `with_settings` and not
 * `danger` queues on the button, with no dialog; its fixed `values` go with
 * it.
 *
 * Issues #667 and #702.
 */
export type ViewAction = { 
/**
 * The [`WriteOp`](crate::WriteOp) identifier the action queues.
 */
write_op: string, 
/**
 * The button's words, in the reader's language (`"Merge…"`). The
 * dialog's own button is the label without its ellipsis.
 */
label: string, 
/**
 * What the dialog asks for, in order. Empty when the op takes nothing.
 */
fields: Array<ActionField>, 
/**
 * The dialog's sentence, asking the reader to confirm.
 */
confirm: string | null, 
/**
 * The entity's main write here (*Merge…* on a pull request): drawn filled.
 */
primary: boolean, 
/**
 * A write that destroys something (*Delete branch…*): drawn in the error
 * tone, and always through its dialog, never on the button.
 */
danger: boolean, 
/**
 * Why the action cannot be taken right now, in the reader's language
 * (*Not mergeable: …*). `Some` draws the button disabled with this as
 * its tooltip and accessible description, so the reader learns why
 * rather than wondering where the button went. **The source's answer**,
 * read in the adapter; the shell never decides it (ADR-0007).
 */
disabled: string | null, 
/**
 * The dialog also offers the entity's own settings -- the view's
 * [`Block::Settings`] of this entity -- to change for this one write,
 * and sends only those the reader changed (a run's parameter overrides,
 * #669).
 */
with_settings: boolean, 
/**
 * Answers the source fixes, by the name the op's payload reads them
 * under: never drawn, handed to the shell's payload table with the
 * dialog's values (issue #705). What lets one op be two actions --
 * *Approve…* and *Request changes…* are both `submit_review`, told apart
 * by `verdict` -- without the shell reading the label. A name here is
 * never also a field's.
 */
values: Record<string, string>, 
/**
 * The entity the write targets where it is not the view's own, as an
 * entity id (issue #707): a branch's *New branch…* and *Open pull
 * request…* are created in the branch's **repository**, the container
 * those ops target. `None` targets the entity the view is of, as every
 * action did before. The shell never derives it from the view's id; it
 * takes this one as given, as it takes a [`Block::Settings`]' `entity`.
 * Absent on the wire reads as `None`.
 */
entity: string | null, 
/**
 * Whether the action sends the reader's pending line comments on the
 * entity's diff (issue #709; [`Block::Diff`]'s `commentable`). Absent on
 * the wire reads as [`LineComments::None`].
 */
line_comments: LineComments, 
/**
 * The action may be taken on several rows at once (spec #2784, #2799):
 * a [`TableRow`](crate::table::TableRow)'s action marked so makes its
 * table draw a box on every row, and the rows the reader picks take it
 * together, one write for each (CONTEXT.md *bulk action*). Only a table
 * row's action is bulk-able. Off by default; left out of the wire when
 * off, so a view that marks none reads as before. Interface 1.11.0 and
 * newer.
 */
bulk?: boolean, 
/**
 * The items the action acts on, as entity ids (spec #2784, #2801).
 * Pressed, it behaves as a bulk of them: one ask with their count, one
 * write for each, and each item's echo on its row where one is drawn
 * (CONTEXT.md *bulk action*). The shell takes the ids the view drew at
 * the press, so an item that stops afterwards is not written to.
 * *Recover all N…* on a banner or a problem block is one. Such an
 * action is no row action and needs no picking: it stands off a table
 * row, is not bulk-able, and names no [`entity`](Self::entity)
 * (battery clause 39, [`SourceView::check_named_items`]). Empty by
 * default; left out of the wire when empty, so a view that names none
 * reads as before. Interface 1.11.0 and newer.
 */
items?: Array<string>, };

/**
 * One typed piece of a section. The vocabulary the shell draws, and nothing
 * else.
 *
 * Internally tagged (`{"type": "diff", ...}`) so the TypeScript mirror is a
 * discriminated union on `type`.
 *
 * - `facts`: Label and value pairs: a commit's sha and author, a build's
 *   outcome.
 * - `text`: Prose: a commit message, a pull request's description. `markdown`
 *   says the source writes Markdown there, and the shell draws it with its
 *   one Markdown component, sanitized (ADR-0020 rule 5, #2261); without it
 *   the text is drawn as text.
 * - `entities`: A list of things, each of which may be an address (ADR-0020
 *   rule 7): a commit's parents, a pull request's commits, a build's changes.
 * - `diff`: A diff, parsed by [`crate::diff`] and capped there. `truncated`
 *   says the per-view cap cut it: some file after the cut carries its counts
 *   and no lines.
 *
 *   `commentable` says the reader may write line comments on it (issue #709):
 *   a pull request's diff, while a review can still be given. The shell keeps
 *   what the reader writes as pending comments of the entity the view is of,
 *   and they go with the toolbar actions that take them
 *   ([`ViewAction::line_comments`]). `None` -- a commit's diff, a closed pull
 *   request's -- draws no way to comment. Absent on the wire reads as `None`.
 * - `log`: Plain text with meaningful lines, drawn monospace: a build log's
 *   tail. `truncated` says this is the end of something longer.
 * - `settings`: Named values a reader may be allowed to change (ADR-0020 rule
 *   4): a build configuration's parameters. `entity` is what an edit targets
 *   and `write_op` is the [`WriteOp`](crate::WriteOp) identifier that changes
 *   a value; a view never writes.
 * - `actions`: Writes a reader can start from this section, one button each
 *   (issue #667, ADR-0020 rule 4). An action of the whole entity belongs in
 *   [`SourceView::actions`], the toolbar (issue #702); this block is for one
 *   that belongs to one section, and never repeats a toolbar action.
 *
 *   Whether an action can be taken is the source's answer, read in the adapter
 *   ([`ViewAction::disabled`]); the shell never decides it by reading a fact's
 *   label or the payload (ADR-0007). The shell additionally draws an action
 *   only where the source's descriptor declares its `write_op`, and queues it
 *   through the write queue against the entity the view is of. A view never
 *   writes.
 * - `tree`: One directory of a tree of files (issue #711): a repository's at a
 *   branch. `trail` leads from the tree's top to this directory; each entry
 *   that can be opened names the section that opens it.
 *
 *   **A section a block names opens in the tab it is drawn in**: the shell
 *   reads it with `view(entity, section)` as it reads a deferred tab, and
 *   draws the answer in place of this block's section, under the same tab. So
 *   walking a tree is one tab whose content changes, and the ids are the
 *   source's own (`files:src/lib`); the shell never parses them.
 *
 *   `truncated` says the source's cap cut the listing (Gitea's adapter keeps
 *   1,000 entries), and `url` is the directory's page at the source, where the
 *   rest is.
 * - `file`: One file of a tree (issue #711), drawn monospace with line
 *   numbers. `trail` leads from the tree's top to the file, the file last.
 *
 *   `text` is empty for a `binary` file. `truncated` says a cap cut the text
 *   (the source's own: Gitea's adapter keeps 1 MB and 10,000 lines), and `url`
 *   is the file's page at the source, where the rest is. `language` is a hint
 *   from the file's name (`"rust"`, `"markdown"`), `None` where the source has
 *   none. The shell picks how to draw a file from its name, not from this
 *   hint: it highlights every file's text (#2254), and may draw a Markdown
 *   file rendered, with the raw text a toggle away.
 *
 * - `page_head`: The head of an address on an adapter page (spec #2719,
 *   ADR-0066): its crumbs, a title with a state chip, a sub line, facts and
 *   a toolbar of actions, drawn as a page's header is. The shell draws the
 *   page's name and the source's before `crumbs`, so an adapter names
 *   neither: each crumb is a place below the source, a [`PageCrumb`], the
 *   last the address itself. `chip` is the state word drawn beside the
 *   title, coloured by `tone`, as a row's is. An action queues as a
 *   toolbar action does, against the item or address the view is of.
 *   `tabs` are addresses ([`PageTab`], #2729): each sets one key of the
 *   view state. Every string is source text, interpolated.
 * - `table`: A table of an adapter page (spec #2719, #2732): typed
 *   [`TableColumn`]s, each with a [`ColumnKind`] and a typed [`Size`] for
 *   its width, and [`TableRow`]s of typed [`ViewValue`]s the shell says in
 *   its own words. Rows are drawn in the order given, one height each, and
 *   only those in view are drawn. With no row the table draws `no_match`
 *   where the adapter gave one (a filter is set), else `empty`. A view
 *   that holds several names each apart by its `id` (#2773), which the
 *   reads of one table's rows name.
 * - `columns`, `stack`, `side_panel`: Blocks that arrange others (spec
 *   #2719, #2731; [`crate::arrange`]). `columns` puts blocks side by side,
 *   each [`Column`] holding one block on a typed track ([`Size`]); `stack`
 *   puts blocks under each other, which is how several stand in one column;
 *   `side_panel` keeps `panel` in view, on a typed `width`, while `main`
 *   scrolls beside it. None draws anything of its own, and below the width
 *   the shell chooses each stacks its blocks in reading order.
 * - `note`: A line with a tone and actions (spec #2719, #2731): what asks for
 *   a look, such as a gate that is closed, with the writes that answer it.
 *   `tone` `None` is the neutral line; each action queues as an actions
 *   block's does.
 * - `filters`: The filters of an adapter page (spec #2719, #2734): pills
 *   with counts ([`FilterPill`]), a search field ([`FilterSearch`]), a
 *   choice of range ([`FilterRange`]) and a note, each bound to a key of
 *   the view state. A press changes the address with that key changed and
 *   reads it again: the adapter answers the narrowed view. Drawn as a filter
 *   bar; `/` outside a field goes to its search field. On a detail, which
 *   has no view state, it draws nothing.
 * - `timeline`: What a source records of one item as it happens, entry by
 *   entry (spec #2784, #2794; CONTEXT.md *timeline*): an ordered list of
 *   [`TimelineEntry`]s, each an instant to the millisecond, a tone, whether
 *   it heads the entries after it, a label, a text and chips that open an
 *   address. The shell says the instant and draws the tone in its own way,
 *   and filters the entries itself, calling nobody: *Everything*, *Steps*
 *   (the headings) and *Problems* (the entries in the `err` and `warn`
 *   tones, each under the heading it falls under). Read again by the
 *   watch, the entries drawn keep their place and new ones join at the end.
 *   At most [`TIMELINE_ENTRIES`]; past that the source sends a window of
 *   them, says how many it holds in `total` and, from 1.14.0 on, where the
 *   window begins in `start`, with the way to the entries before it
 *   ([`EarlierLink`], #2861). An entry may name what it changed
 *   ([`EntryChange`], #2860, `knobas:adapter@1.14.0` and later), a line each
 *   under it. `focus` names the entry the address
 *   leads to (#2810), which the shell marks and brings into view when the
 *   timeline lands or `focus` changes, and shows again where its filter
 *   hid it. `knobas:adapter@1.11.0` and later.
 * - `steps`: The steps bar Builds draws a run with (spec #2784, #2792): an
 *   ordered list of [`Step`]s, each a name, a tone and a tip, drawn as one
 *   segment each, the names fitted to the bar's width. A step that names a
 *   view state is pressed to go there, the same page, source and path with
 *   that view state, so the adapter decides where a step leads (an entry of
 *   a trace, a tab); one that names none is not pressable. A step with
 *   passes is a loop ([`StepPass`], #2865, 1.14.0): one segment with a tick
 *   for each, pressed as a step is. Drawn right after
 *   a page head, it is part of that head, above its tabs, as the run page's
 *   bar is. One drawn from a part of a longer whole says which in `window`
 *   ([`ViewWindow`], #2861, 1.14.0). `knobas:adapter@1.11.0` and later.
 * - `problem`: Builds' problem block (spec #2784, #2793): what stopped and
 *   why, the one loud thing on a page. `heading` names it, drawn in the
 *   error colour; `detail` is the source's own words, drawn preformatted;
 *   `context` a quiet line (how many others stopped there); `actions`
 *   the writes that answer it, each queued as an actions block's is.
 *   `None` and empty draw none. `knobas:adapter@1.11.0` and later.
 * - `file_list`: Loose files in the order the adapter gives (spec #2838,
 *   #2842, ADR-0069; CONTEXT.md *file list*), each a [`FileListEntry`]: a
 *   [`LooseFile`] and a line drawn under its name. The shell draws the
 *   viewer beside the picked one, reading its bytes on the press
 *   ([`Source::loose_bytes`](crate::Source::loose_bytes)); the view carries
 *   none of them. `pick` is the key of the view state that names the picked
 *   file's key: with none set the first is picked, and that pick is not
 *   written to the address; a key the list does not hold draws a line in
 *   the viewer saying so. A list cut at a limit sends the first and says
 *   how many there are in `total` (#2869); one whose files come from a part
 *   of a longer whole says which in `window` (#2861, 1.14.0). Battery
 *   clause 43.
 *   `knobas:adapter@1.13.0` and later.
 * - `values_by_step`: What an item held as it went (spec #2857, #2862;
 *   CONTEXT.md *values by step*): `writes` in the order they happened, each
 *   a [`ValueWrite`] of one name, and the `columns` they fall in, each a
 *   [`ValueColumn`] over a range of entries (a step, or one pass of a
 *   loop). The shell builds three views from them, the grid (a row a name
 *   and a column a column), *At a step* and *Changes*, and each name's
 *   history, and asks nobody. `before` holds the values that stood before
 *   the first column, under a label of their own; `focus` is the entry the
 *   block opens on, and `stands` the one the item stands at. Entries are
 *   counted from 0 in the item's whole record,
 *   also where `window` says that the block covers part of it. The block
 *   carries no entries itself. Battery clause 44. `knobas:adapter@1.14.0`
 *   and later.
 * - `picture`: An image with marks on it (spec #2857, #2866; CONTEXT.md
 *   *picture*), for an integration server the picture of a process model
 *   with the steps a process took. `file` names the image as a
 *   [`LooseFile`] that never changes, of one of [`PICTURE_TYPES`], so its
 *   bytes are never in the view: the shell reads them
 *   ([`Source::loose_bytes`](crate::Source::loose_bytes)) when the reader
 *   opens the place that draws the block, and keeps them for the session.
 *   It is drawn at the block's width, never above its own size, on a light
 *   plate in either theme, each [`PictureMark`] on its box at every width.
 *   An image that can't be read is a line in its place saying why. A source
 *   that can't place its marks hands none, and says so in a `note` of its
 *   own. For an adapter's page: an item's detail reads no bytes and says so
 *   in its place. Battery clause 45. `knobas:adapter@1.14.0` and later.
 * - `form`: An entry's fields to change and one *Save* (spec #2870, #2872;
 *   CONTEXT.md *form*): an optional `title`, [`FormField`]s in order, each
 *   with its [`FormKind`] and the value the source holds, and the
 *   [`FormAction`] *Save* queues. The shell marks each field the reader
 *   changed with what it was and what it is, offers *Reset*, and disables
 *   *Save* while nothing changed or a number doesn't parse. *Save* queues
 *   its source action on `item`, or on the page address where the form names
 *   none, with the changed fields' new values by field id, and echoes on the
 *   form as a page head's write does; the queue holds it where the item
 *   changed since it was read. After it lands the view is read again. Over a
 *   draw from the mirror the fields are read-only and *Save* is disabled.
 *   `test` is a source action sent at once for *Test* (#2874). Battery clause
 *   46. `knobas:adapter@1.15.0` and later.
 * - `call_tree`: Items under the items that started them, one of them the
 *   item the page shows (#2982; CONTEXT.md *call tree*), which a reader jumps
 *   up and down in: each a [`CallRow`](crate::call_tree::CallRow) with a
 *   chip in two parts that leads to an address of the page, a state and up
 *   to two quiet values, or a line saying what isn't known. The row `here`
 *   is marked and leads nowhere; the shell opens the block on it, the way
 *   from the top down to it open and its own children open, and keeps what
 *   the reader unfolded while they jump. A row whose children were not sent
 *   says so, with their number where known, and the shell reads them when
 *   it is opened ([`Source::page_branch`](crate::Source::page_branch)). At
 *   most one a view. Battery clause 51. `knobas:adapter@1.17.0` and later.
 * - `panel`: One block in a box (#2972; CONTEXT.md *panel*), its heading
 *   in the box on the table head's tint: `heading`, a quiet `sub` beside
 *   it, a `link` at its right end that opens an address on the page, the
 *   block, and a quiet `foot` under it on the same tint. It arranges its one
 *   block, as a column does. Battery clause 52. `knobas:adapter@1.17.0` and
 *   later.
 * - `lead`: The one sentence an item's first tab opens with (#2972), plain
 *   words larger than body text and in no box. Battery clause 52.
 *   `knobas:adapter@1.17.0` and later.
 * - `links`: The ways in (#2972; CONTEXT.md *links block*): a row of
 *   buttons, each a [`PageLink`] to an address on the page, the first the
 *   primary one. A link is no write. Battery clause 52.
 *   `knobas:adapter@1.17.0` and later.
 *
 * Named `ViewBlock` in the generated TypeScript (#1326), because the shell's
 * barrel already exports a time-tracking `Block`.
 */
export type ViewBlock = { "type": "facts", facts: Array<Fact>, } | { "type": "text", text: string, markdown: boolean, } | { "type": "entities", title: string | null, rows: Array<ViewRow>, } | { "type": "diff", files: Array<DiffFile>, truncated: boolean, commentable: Commenting | null, 
/**
 * The threads on files this diff no longer holds (issue #709): each
 * outdated, drawn in a list at the end of the diff. Absent on the
 * wire reads as empty.
 */
gone: Array<FileThread>, 
/**
 * The two commits the diff is between, where the source names them
 * (#2273, #2310): what a reader reads a file whole at, and a pull
 * request's commits to pick from. Absent on the wire when `None`.
 */
range?: DiffRange, } | { "type": "log", text: string, truncated: boolean, } | { "type": "settings", title: string | null, entity: string, write_op: string, values: Array<Setting>, } | { "type": "actions", actions: Array<ViewAction>, } | { "type": "tree", trail: Array<Crumb>, entries: Array<TreeEntry>, 
/**
 * The source's cap cut the listing; the rest is at `url`.
 */
truncated: boolean, 
/**
 * The directory's page at its source.
 */
url: string | null, 
/**
 * The section that lists every file of the tree at the commit this
 * listing was read at (#2311): what *Go to file* filters, named by
 * the source so the shell builds no id. Its answer is one `Tree`
 * whose entries are the files below the top, each `name` the whole
 * path from the top (`src/lib.rs`), in the source's order, and
 * `truncated` where the source or its cap stopped short. `None`
 * where the source has no such read, and on that answer itself.
 * Absent on the wire when `None`.
 */
paths?: string, 
/**
 * The whole git sha of the commit the listing was read at, where the
 * source has one (the smoothness pass, PR #2479): what the shell
 * holds its checkout's copy of the same tree to, read first, so a
 * branch that moved since the mirror's sync is noticed. Compared,
 * never parsed or sent back. `None` where the source cannot say.
 * Absent on the wire when `None`.
 */
commit?: string, 
/**
 * The listing was read on its own, because the whole tree the source
 * reads at once (the one `paths` names) was cut before this
 * directory (the big-folder pass of PR #2479, 2026-11-13): every entry
 * is here, and the shell says that folders past the cut are read one
 * at a time. `None` for a listing drawn from the whole tree, and where
 * the source reads no whole tree. Absent on the wire when `None`.
 */
read_alone?: boolean, } | { "type": "file", trail: Array<Crumb>, path: string, 
/**
 * Empty for a binary file.
 */
text: string, 
/**
 * A hint from the file's name (`"rust"`, `"markdown"`); nothing is
 * highlighted.
 */
language: string | null, 
/**
 * The file's size in bytes, as the source reports it.
 */
size: number, 
/**
 * A cap cut the text; the rest is at `url`.
 */
truncated: boolean, binary: boolean, 
/**
 * The file's page at its source.
 */
url: string | null, 
/**
 * The file's blob sha at the ref drawn (#883): the version an edit
 * of it is made against, `WriteOp::CommitFile`'s `base_sha`. `None`
 * where the source has none; absent on the wire reads as `None`.
 */
sha: string | null, 
/**
 * The commit the file was read at (#2256): what
 * [`Source::file_bytes`](crate::Source::file_bytes) takes back to
 * read this file's bytes, or a file beside it (a README's relative
 * image), at the same commit. The source's own id, never parsed by
 * the shell; `None` where the source has none, and the byte read
 * then reads at the entity's moving reference. Absent on the wire
 * reads as `None`.
 */
commit: string | null, } | { "type": "page_head", 
/**
 * The places from the source down to this address, top first; the
 * shell draws the page's and the source's name before them. Empty
 * draws those two alone.
 */
crumbs: Array<PageCrumb>, title: string, 
/**
 * The item's keys (#2972, `knobas:adapter@1.17.0` and later), such as
 * a process's business keys: drawn as one row of chips that wraps,
 * under the title and before `sub`, each its name quiet and its value
 * strong, an empty value said *empty*. At most
 * [`PAIRS_MOST`](crate::table::PAIRS_MOST), each name not blank and
 * apart (battery clause 52). A key text that cannot be cut into pairs
 * is one pair, the source's word for it as its name. A component
 * built against an earlier minor has it dropped by the host. Left out
 * when empty.
 */
keys?: Array<Pair>, 
/**
 * The state word drawn as a chip beside the title. `None` draws none.
 */
chip: string | null, 
/**
 * The chip's colour; `None` draws the neutral chip.
 */
tone: Tone | null, 
/**
 * The quiet line under the title. `None` draws none.
 */
sub: string | null, 
/**
 * Label and value pairs, drawn as a facts block draws them.
 */
facts: Array<Fact>, 
/**
 * The toolbar, as [`SourceView::actions`] is a detail's.
 */
actions: Array<ViewAction>, 
/**
 * The page's tabs (#2729), each an address: the same page, source
 * and path with one key of the view state set to one value. The
 * shell draws the tab whose value the address holds as the open one,
 * and a press changes the address and reads. Left out when empty.
 */
tabs?: Array<PageTab>, 
/**
 * A pace of the view's own (#2743, ADR-0067): while this view is
 * shown the watch reads it at this pace, over the reader's choice
 * and the source's default, and the *Live* control says so. A
 * running thing followed closely names `2s`; a form names `1m` or
 * `press`. Left out when unset.
 */
pace?: Pace, } | { "type": "table", 
/**
 * Which table of the view this is (#2773): what a read by key
 * ([`Source::page_rows`](crate::Source::page_rows)) and a read past
 * the mirror ([`Source::page_older`](crate::Source::page_older))
 * name, so the adapter answers for this table and the shell lands
 * the rows in it. Empty, the default, for a view's one table; with
 * several, every table but one names itself, each apart from the
 * others ([`SourceView::check_tables`]). Left out when empty.
 */
id?: string, columns: Array<TableColumn>, 
/**
 * In the order the adapter lists them; the shell keeps it.
 */
rows: Array<TableRow>, 
/**
 * The line drawn when there is no row and no filter is set: what
 * the scope holds is nothing.
 */
empty: string, 
/**
 * The line drawn when there is no row because the filter the reader
 * set matched nothing. `None` while no filter is set, and `empty`
 * is drawn. Absent on the wire reads as `None`.
 */
no_match: string | null, 
/**
 * The rows past what the mirror keeps are read from the source as
 * the reader reaches the table's end (#2747), on an adapter page.
 * `None`, the default, is a table whose rows are all its answer's.
 */
older?: TableOlder, 
/**
 * How many rows the source holds for the view state handed, where it
 * holds more than it sent (#2974, `knobas:adapter@1.17.0` and
 * later): a narrowed table's foot says *The server holds about
 * 3,000.* Not below the rows sent (battery clause 48). Left out when
 * `None`.
 */
total?: number, } | { "type": "filters", 
/**
 * In the order drawn; pills of one key draw as one group.
 */
pills: Array<FilterPill>, search: FilterSearch | null, range: FilterRange | null, 
/**
 * A quiet line after the filters: what the search matches, what
 * the counts are of. `None` draws none.
 */
note: string | null, } | { "type": "columns", columns: Array<Column>, } | { "type": "stack", blocks: Array<ViewBlock>, } | { "type": "side_panel", 
/**
 * The panel's track; `None` is the shell's own width for a panel.
 */
width: Size | null, panel: ViewBlock, main: ViewBlock, } | { "type": "note", text: string, tone: Tone | null, actions: Array<ViewAction>, } | { "type": "timeline", 
/**
 * Oldest first, at most [`TIMELINE_ENTRIES`] (battery clause 38).
 */
entries: Array<TimelineEntry>, 
/**
 * How many entries the source holds, where it holds more than it
 * sent: without a `start` the shell says the first are shown and how
 * many there are.
 * `None`, the default, is a timeline whose entries are all of it.
 * Left out when `None`.
 */
total?: number, 
/**
 * The place in `entries` (from 0) of the entry the address leads
 * to, which the shell brings into view and marks (#2810): a step
 * of a [`Block::Steps`] names it in its view state, and the source
 * answers it here. Below `entries.len()` (battery clause 38). The
 * shell scrolls to it when the timeline lands or `focus` changes,
 * never on a read that leaves it the same. `None`, the default, is
 * a timeline that leads to no entry. Left out when `None`.
 */
focus?: number, 
/**
 * The place in the whole (from 0) of the first entry sent, where the
 * timeline shows a window of a longer one (spec #2857, #2861,
 * `knobas:adapter@1.14.0` and later): with `total` the shell says
 * *entries 27 to 526 of 527*. `focus` stays a place in `entries`.
 * Only beside a `total` (battery clause 38). `None`, the default,
 * leaves `total` its meaning: the first are shown. Left out when
 * `None`.
 */
start?: number, 
/**
 * The way to the entries before the first one sent (spec #2857,
 * #2861, `knobas:adapter@1.14.0` and later), drawn in the
 * timeline's note. Only where `start` is past 0, and its `state`
 * names a key (battery clause 38). Left out when `None`.
 */
earlier?: EarlierLink, 
/**
 * The way back to the entries after the last one sent (spec #2857,
 * `knobas:adapter@1.14.0` and later), such as *Read the newest*,
 * drawn in the timeline's note after `earlier`. Only where `total`
 * says entries stand after it (battery clause 38). Its `state` is
 * empty where the plain address shows the newest end: the timeline
 * is on the page's first tab, or the page has no tabs. Left out
 * when `None`.
 */
later?: EarlierLink, } | { "type": "steps", 
/**
 * In the order drawn, the first at the bar's start.
 */
steps: Array<Step>, 
/**
 * Which entries of the whole its steps are drawn from, where that is
 * a part (spec #2857, #2861, `knobas:adapter@1.14.0` and later): the
 * shell says so at the bar's start. `None`, the default, is a bar of
 * every step taken. Left out when `None`.
 */
window?: ViewWindow, } | { "type": "problem", 
/**
 * Not blank (battery clause 37).
 */
heading: string, 
/**
 * Absent on the wire reads as `None`.
 */
detail: string | null, 
/**
 * Absent on the wire reads as `None`.
 */
context: string | null, actions: Array<ViewAction>, 
/**
 * Links drawn beside its actions (spec #2838, #2847, interface
 * 1.13.0): each opens an address on the same page and source, such
 * as the message the failed step read. A link is no write: it reads
 * nothing until pressed and stays enabled over a draw from the
 * mirror. Absent on the wire reads as empty, and left out when
 * empty, so a problem block without links is as it was. Worded, and
 * naming only keys its page names (battery clause 37).
 */
links?: Array<PageLink>, } | { "type": "file_list", 
/**
 * In the adapter's order, the first picked where `pick` names none.
 */
files: Array<FileListEntry>, 
/**
 * The view-state key that holds the picked file's key: one its page
 * names ([`RolePage::state_keys`](crate::role::RolePage::state_keys),
 * battery clause 43).
 */
pick: string, 
/**
 * Where set, the list is drawn short, without the viewer (spec
 * #2838, #2847: a transfer's *Overview*), and a row opens the
 * address on the same page and path with this view state and `pick`
 * set to its file's key: the tab that draws the list whole. Every key
 * it names is one the page names (battery clause 43). `None`, the
 * default, is the list with its viewer. Left out when `None`.
 */
opens?: Record<string, string[]>, 
/**
 * How many loose files the source holds, where it holds more than
 * it sent (spec #2838, story 16, #2869): the list is cut at a limit,
 * and the shell says the first are shown and how many there are, as
 * a [`Block::Timeline`]'s `total` does. Past `files.len()` (battery
 * clause 43). `None`, the default, is a list that is all of them.
 * Left out when `None`.
 */
total?: number, 
/**
 * Which entries of a longer whole, such as a trace, the files come
 * from, where that is a part (spec #2857, #2861,
 * `knobas:adapter@1.14.0` and later): the shell says which under the
 * rows, where `total` would say the first are shown. `None`, the
 * default, is a list drawn from the whole. Left out when `None`.
 */
window?: ViewWindow, } | { "type": "values_by_step", 
/**
 * The view the block is drawn in, which the reader can't switch
 * (spec #2939, #2942, `knobas:adapter@1.16.0` and later): one of
 * [`VALUES_VIEWS`], [`STEP_BY_STEP`], [`VALUES_CHANGES`] or, from
 * 1.17.0, [`VALUES_LIVES`] (#2972) (battery clause 44). A component
 * built against an earlier minor that names `lives` has it dropped
 * by the host. `None`, the default, offers the reader the grid, *At
 * a step* and *Changes*, as before. Left out when `None`.
 */
view?: string, 
/**
 * The view-state key that holds the open step in *Step by step*
 * (spec #2939, #2942, 1.16.0): its first entry in the whole record,
 * such as `9`. An open pass (#2946) is its loop's first entry, `/`
 * and the pass's first entry, such as `9/27`; a loop of one pass is
 * its loop's entry alone. knobas writes it on a press and reads
 * nothing for it: the adapter reads the part before any `/` as it
 * reads an `entry`, to answer the window that holds that entry. One
 * of the keys the page names (battery clause 44). `None`, the
 * default, opens no step. Left out when `None`.
 */
pick?: string, 
/**
 * The view-state key that names a value to open in the value dialog
 * from a link outside the block (#2973, `knobas:adapter@1.17.0` and
 * later), such as *The error it carried* on *Overview* (#2972): the
 * value's name, opened at the step `pick` names where it holds a
 * write of it, else its latest write. One of the keys the page names,
 * apart from `pick` (battery clause 44). Left out when `None`.
 */
open?: string, 
/**
 * In the order of their `first`, and apart: no entry in the runs of
 * two (battery clause 44). A column's runs (#2964) may lie between
 * another's, where two paths of the item ran at once.
 */
columns: Array<ValueColumn>, 
/**
 * In the order they happened, each in a column's range, one of its
 * runs (#2964), or before the first one (battery clause 44).
 */
writes: Array<ValueWrite>, 
/**
 * The values that stood before the first column, such as those the
 * item started with. `None`, the default, draws no such column. Left
 * out when `None`.
 */
before?: ValuesBefore, 
/**
 * The entry the block opens on: the one the address names, where
 * the adapter reads one from it, else the one the item stands or
 * stopped at, or the newest the block covers where its `window`
 * leaves that one out. Counted from 0 in the item's whole record, unlike a
 * [`Block::Timeline`]'s `focus`, which is a place among that block's
 * own entries. It falls in a column, and is absent only where the
 * block has none (battery clause 44). Left out when `None`.
 */
focus?: number, 
/**
 * The entry the item stands at: where a stopped one stopped, the
 * newest one of a running item, whatever the block opens on. Its
 * column is drawn in its tone in the grid and marked in *At a step*.
 * Counted from 0 in the item's whole record, unlike a
 * [`Block::Timeline`]'s `focus`. It falls in a column, or among the
 * entries of the whole that `window` leaves out, and then no column
 * is drawn so (battery clause 44): an entry the item stands at has a
 * column, though it wrote nothing. `None`, the default, is an item
 * that stands at `focus`, or a block without columns. Left out when
 * `None`.
 */
stands?: number, 
/**
 * Which of the item's entries the block covers, where it is not all
 * of them: the shell says so. Every column and write lies in it
 * (battery clause 44). `None`, the default, is a block that covers
 * them all. Left out when `None`.
 */
window?: ViewWindow, 
/**
 * The way to the entries before the window (#2959,
 * `knobas:adapter@1.17.0` and later), as a [`Block::Timeline`]'s
 * `earlier`: drawn after the words that say the window. Only beside
 * a `window` whose `first` is past 0, and its `state` names a key
 * (battery clause 44). A component built against an earlier minor
 * has it dropped by the host. Left out when `None`.
 */
earlier?: EarlierLink, 
/**
 * The way back to the newest entries (#2959, 1.17.0), as a
 * [`Block::Timeline`]'s `later`, drawn after `earlier`. Only beside
 * a `window` that ends before the last entry (battery clause 44).
 * Its `state` is empty where the plain address shows the newest
 * end. A component built against an earlier minor has it dropped
 * by the host. Left out when `None`.
 */
later?: EarlierLink, 
/**
 * Names of the item's keys (spec #2939, #2944, 1.16.0): *Step by
 * step*'s panel tags each *key*. Each named once and not blank
 * (battery clause 44). Left out when empty.
 */
keys?: Array<string>, 
/**
 * Names the item declares and nothing has written yet (1.16.0): the
 * panel lists each as *not set yet* until a write sets it. A
 * parameter is never one. Each named once and not blank (clause 44).
 * Left out when empty.
 */
unset?: Array<string>, 
/**
 * The source's own word for the item's values, as a heading reads,
 * such as `Process variables` (#2976, 1.17.0): *Step by step*'s
 * panel, its switch and *Changes*' choice of writes say it in place
 * of *Values of the transfer*. The groups of a step keep the kind's
 * word (*Set in the transfer*). Not blank, at most
 * [`VALUES_WORD_MOST`] characters (battery clause 44). Left out when
 * `None`.
 */
values?: string, } | { "type": "picture", 
/**
 * The image, of one of [`PICTURE_TYPES`] and never changing. Its
 * key names this one image wherever the source names it: knobas
 * keeps the bytes by the key for the session, whatever address
 * asked for them (battery clause 45).
 */
file: LooseFile, 
/**
 * The image's own width in pixels where known, with `height`,
 * which the marks' boxes lie within; by the two the shell keeps the
 * picture's room before the bytes are there. One without the other
 * is refused (battery clause 45). Left out when `None`.
 */
width?: number, 
/**
 * Its height, with `width`. Left out when `None`.
 */
height?: number, 
/**
 * Drawn in order, a later one over an earlier. Absent on the wire
 * reads as empty; left out when empty: the picture alone.
 */
marks?: Array<PictureMark>, 
/**
 * The words of the button that opens it as a dialog, such as
 * *Model* (spec #2939, #2949, `knobas:adapter@1.16.0` and later).
 * Such a picture is drawn only as the dialog, never inline: knobas
 * draws the button in the page head and binds `M` while the view
 * holds one. Not blank (battery clause 45). A component built
 * against an earlier minor has it dropped by the host, and its
 * picture is drawn inline. Left out when `None`.
 */
dialog?: string, 
/**
 * The dialog's heading, where it says more than its button, such as
 * *The model, version 12* (#2976, 1.17.0): the shell composes none.
 * Only beside `dialog`, and not blank (battery clause 45). `None`
 * heads the dialog with `dialog`'s words. Dropped with `dialog` from
 * a component built against an earlier minor. Left out when `None`.
 */
heading?: string, } | { "type": "form", 
/**
 * The item *Save* targets, as an entity id. `None`, the default, is
 * the page address the form is drawn on, as a source action pressed
 * there targets it. Left out when `None`.
 */
item?: string, 
/**
 * Drawn over the fields. Left out when `None`.
 */
title?: string, 
/**
 * In the order drawn, each id apart (battery clause 46).
 */
fields: Array<FormField>, 
/**
 * The source action *Save* queues, one the descriptor declares
 * (battery clause 46).
 */
save: FormAction, 
/**
 * The source action *Test* sends (#2874). `None`, the default, draws
 * no *Test*. Left out when `None`.
 */
test?: FormAction, 
/**
 * The **address after** (spec #2879, #2882, `knobas:adapter@1.16.0`
 * and later): a view state on the page and path the form is drawn
 * on, which the shell opens once a *Save* sent as a direct write is
 * done, such as `{}` for a page's first tab. Sets only keys the page
 * names (battery clause 49). `None`, the default, keeps the form,
 * read again. A component built against an earlier minor has it
 * dropped by the host. Left out when `None`.
 */
after?: { [key in string]: Array<string> }, 
/**
 * Where the form's proposed values come from (#3019,
 * `knobas:adapter@1.18.0` and later): drawn over the form with
 * *Nothing is saved yet.* and *Dismiss*. Required whenever any field
 * carries `proposed` (battery clause 53). A component built against an
 * earlier minor has `proposal` and every field's `proposed` dropped by
 * the host. Left out when `None`.
 */
proposal?: FormProposal, } | { "type": "call_tree", 
/**
 * The tops, in the source's order, each with the rows it started
 * (battery clause 51).
 */
rows: Array<CallRow>, } | { "type": "panel", 
/**
 * Not blank, at most [`PANEL_HEADING_MOST`] characters (battery
 * clause 52).
 */
heading: string, 
/**
 * A quiet line beside the heading, such as *a row opens the step in
 * the trace*. Not blank. Left out when `None`.
 */
sub?: string, 
/**
 * Words at the heading's right end that open an address on the same
 * page and source, such as *every write*: worded, naming only keys
 * its page names (battery clause 52). `None`, where the block is the
 * inline copy of the view's dialog picture (one file `key`), draws
 * the shell's *Larger*, which opens the dialog. Left out when `None`.
 */
link?: PageLink, 
/**
 * A quiet line under the block, such as *The first 8 of 21, in the
 * order they were written.* Not blank. Left out when `None`.
 */
foot?: string, 
/**
 * Any block but a page head or a panel, a stack for several; no
 * panel stands inside it at any depth (battery clause 52).
 */
block: ViewBlock, } | { "type": "lead", 
/**
 * Not blank, at most [`LEAD_MOST`] characters (battery clause 52).
 * Plain words with no mark before them: the head's state chip and
 * steps bar say how it stands (ruled 2026-12-15).
 */
text: string, } | { "type": "links", 
/**
 * One to [`LINKS_MOST`], each worded and naming only keys its page
 * names (battery clause 52); the first is drawn as the primary.
 */
links: Array<PageLink>, };

/**
 * The payload of the shell's `view:fresh` event (#2242): a view the shell
 * was answered from memory was read again behind, and its answer moved, so
 * a page showing it reads it again (from memory, now the fresh answer).
 */
export type ViewFresh = { entity_id: string, section: string | null, 
/**
 * The source's failure, where the read behind an answer older than
 * [`HELD_AFTER`] failed (ADR-0042): the page keeps what it drew, says
 * from when it is and why it was not read now, and reads nothing again.
 * Absent on every other telling.
 */
failed?: string, };

/**
 * One row of an [`Block::Entities`] list.
 *
 * `entity_id` is an address only where the mirror holds that entity: the
 * adapter names what it would be, and the app clears it for an entity the
 * mirror does not hold, so the shell draws that row as plain text (ADR-0020
 * rule 7). `url` is the source's own page for the row, when it has one.
 */
export type ViewRow = { entity_id: string | null, title: string, 
/**
 * A quiet second reading: a short sha, a time, a branch.
 */
meta: string | null, tone: Tone | null, 
/**
 * A short state word drawn as a chip (`merged`, `failed`), coloured by
 * `tone`.
 */
chip: string | null, url: string | null, 
/**
 * Who the row is by, as the source names the account (#2311): a
 * commit's author, for the avatar and name a last-commit strip draws.
 * `meta` still reads in full without it. Absent on the wire when `None`.
 */
author?: string, };

/**
 * One tab of a view.
 *
 * A **deferred** section is expensive to read -- a pull request's files, a
 * build's log. The whole-view read carries its `id`, `title` and `count` with
 * `blocks` empty; the shell reads its blocks when the reader first opens the
 * tab, by calling `view` again with the section's `id` (ADR-0020 rule 3).
 */
export type ViewSection = { 
/**
 * Stable within one kind's view (`"overview"`, `"diff"`): what a deferred
 * read names. Unique within one view.
 */
id: string, 
/**
 * The tab's label, in the reader's language (`"Diff"`).
 */
title: string, 
/**
 * What the tab counts, drawn beside its title -- files changed, failed
 * tests. `None` draws no count.
 */
count: number | null, 
/**
 * Whether `blocks` is read on first open rather than with the view.
 */
deferred: boolean, blocks: Array<ViewBlock>, };

/**
 * A value the shell says in its own words: one cell of a
 * [`Block::Table`](crate::view::Block::Table), and what a fact may come to
 * carry beside its string (spec #2719: a typed fact value is an added
 * optional field).
 *
 * Every string in it is source text, interpolated.
 */
export type ViewValue = { "type": "state", word: string, tone: Tone, below?: CallState, } | { "type": "text", text: string, } | { "type": "mono", text: string, } | { "type": "key", key: string, second: string | null, } | { "type": "number", number: number, } | { "type": "instant", at: string, } | { "type": "duration", seconds: number, since: string | null, } | { "type": "size", bytes: number, } | { "type": "steps", step: number, of: number, tone: Tone, } | { "type": "chip" } & Chip | { "type": "span", from: string, to: string | null, 
/**
 * Left out when empty.
 */
pieces?: Array<SpanPiece>, } | { "type": "pairs", pairs: Array<Pair>, } | { "type": "length", ms: number, 
/**
 * Left out when `None`.
 */
since?: string, } | { "type": "chips", chips: Array<Chip>, };

/**
 * Which part of a longer whole a block covers (spec #2857), both ends from 0
 * and inclusive: `{ first: 27, last: 526, total: 527 }` is the newest 500
 * entries of 527.
 */
export type ViewWindow = { first: number, last: number, total: number, };

/**
 * Where the working tree stood when an answer was read: what the page keeps
 * as its epoch, and what Compare's line says about the checkout.
 */
export type WorkingAt = { 
/**
 * The checkout's stamp, as hex: the same while nothing in it changed.
 */
stamp: string, 
/**
 * `HEAD`'s whole sha; `None` before the first commit.
 */
head: string | null, 
/**
 * The branch `HEAD` is on; `None` for a detached head.
 */
branch: string | null, 
/**
 * The listed files that are untracked.
 */
untracked: Array<string>, 
/**
 * More files were untracked than knobas lists ([`MAX_UNTRACKED`]).
 */
untracked_truncated: boolean, };

/**
 * What a checkout's working tree is doing right now.
 *
 * Issue #704.
 */
export type WorkingTreeState = { 
/**
 * The branch checked out; `None` for a detached head.
 */
branch: string | null, 
/**
 * The commit checked out; `None` in a repository with no commit yet.
 */
head: string | null, 
/**
 * The upstream the branch tracks, as git names it (`origin/main`).
 */
upstream: string | null, 
/**
 * Commits on the branch its upstream does not have: *to push*. Zero
 * without an upstream, or with one whose ref is not on disk.
 */
ahead: number, 
/**
 * Commits on the upstream the branch does not have: *to pull*.
 */
behind: number, 
/**
 * Tracked paths that differ from `HEAD`, staged or not, renames as one.
 */
changed: number, 
/**
 * Paths git does not track and does not ignore. A new directory counts
 * once, however many files it holds (`--untracked-files=normal`).
 */
untracked: number, 
/**
 * Paths with an unresolved merge conflict.
 */
conflicted: number, };

/**
 * One write a surface would offer: `op` on `entity`, or one field of it
 * ([`field`](Self::field), #2055).
 *
 * `entity` is an [`EntityRef`](knobas_spi_types::entity::EntityRef) in
 * string form, the address every [`WriteOp`](crate::WriteOp) carries. For a
 * create it is the container the write acts in (a project, a space), the
 * entity the create's own payload names.
 */
export type WriteAsk = { entity: string, 
/**
 * A [`WriteOp`](crate::WriteOp) identifier, as `write_ops` spells it.
 */
op: string, 
/**
 * One field of the op's payload, by the name the payload carries it
 * under (`parameters`, `first_in_queue` on a `run_build`): may the
 * write carry it set? `None` asks about the write itself (#2055).
 *
 * A field can need more than its write: a TeamCity user may run a
 * build and not override its parameters for that run, or not put it
 * first in the queue. Such an ask is answered by what the field needs
 * beyond the write. An adapter that tells no field apart answers it as
 * it answers the write, which is still true: a write the credential
 * cannot make carries no field.
 */
field?: string, };

/**
 * Which way a parameter of one step went (spec #2939, #2942, 1.16.0): a
 * [`ValueWrite`] with a side is the step's own, not the item's.
 */
export type WriteSide = "in" | "out";
