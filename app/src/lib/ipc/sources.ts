/**
 * Sources, secrets, credential health, sync and diagnostics — one function per
 * `#[tauri::command]` in `crates/knobas-app/src/commands/sources.rs`.
 *
 * The types are generated from the Rust (`./generated/sources.ts`, contract
 * §2.6 as amended by #1325): a field is explained in its Rust doc comment and
 * nowhere else. The `invoke` functions stay hand-written, pinned to the Rust
 * by `commands::sources`'s barrel test. Argument names are camelCase because
 * Tauri renames command *arguments*; **struct fields keep their Rust
 * snake_case spelling**, which is why the types are snake_case and the
 * functions are not.
 *
 * There is deliberately no function here that reads a secret back. There is no
 * command behind one either — `sources_crud::nothing_in_the_ipc_surface_reads_a_secret_back`
 * scans the Rust side to keep it that way.
 */
import { Channel } from "@tauri-apps/api/core";
import { cancelRead } from "./entity";
import { invoke } from "./invoke";
import type {
  DirectReply,
  LookingAgain,
  LooseRead,
  AdapterPreview,
  AdapterStatus,
  ConnectionReport,
  CredentialHealth,
  DbStats,
  CaughtUp,
  EntityRefresh,
  InstalledAdapter,
  InstalledPage,
  PageCounts,
  Keep,
  KindKeeps,
  KindStateColours,
  PageOlder,
  NewSource,
  ParentKindKeeps,
  QueueCounts,
  QueuedWrite,
  Removal,
  RoleRun,
  SecretInput,
  SeenRow,
  SourceDescriptor,
  SourceDraft,
  SourcePatch,
  SourceSummary,
  SourceSyncStatus,
  SyncProgress,
  SyncReport,
  SyncRunRow,
  ToneChoice,
  UpdatePreview,
  ValuesView,
  WriteOpPayload,
} from "./generated/sources";
import type { CallRow, DirectAction, LooseAt, LooseFile, Pace, PageAddress, PageRail, PipeRun, PipeStep, ShownView, SourceView, TableRow, UnreadList } from "./generated/entity";

export type {
  AdapterLimits,
  AdapterPermission,
  HeldPermission,
  AdapterPreview,
  AdapterSource,
  AdapterStatus,
  AuthMethod,
  AuthState,
  BuildParameter,
  CloneFrom,
  ConnectionReport,
  CredentialHealth,
  DbStats,
  Frame,
  InstalledAdapter,
  InstalledPage,
  PageCounts,
  PageOlder,
  PageSource,
  ToneCount,
  IpcErrorCode,
  Keep,
  KeepFrom,
  KindKeeps,
  LevelKeep,
  ParentKindKeeps,
  ScopeKeeps,
  StateKeep,
  KindPaths,
  ListPath,
  Markup,
  MergeStyle,
  MonitorKind,
  NewSource,
  ParentPath,
  PayloadPath,
  ProjectPath,
  PullRequestState,
  Assignee,
  LabelChange,
  QueueCounts,
  QueuedWrite,
  EntityRefresh,
  CaughtUp,
  DirectReply,
  LooseRead,
  SeenRow,
  RefreshEnd,
  RefreshEnded,
  LookingAgain,
  WriteUnread,
  Unread,
  UnreadWhy,
  Removal,
  ReviewComment,
  ReviewSide,
  ReviewVerdict,
  RoleClaim,
  RoleMiss,
  RolePage,
  RoleRun,
  SecretAccount,
  SecretInput,
  SourceCount,
  SourceDescriptor,
  SourceDraft,
  SourcePatch,
  SourceSummary,
  SourceSyncStatus,
  StatePath,
  StateValue,
  SyncOutcome,
  SyncPhase,
  SyncProgress,
  SyncReport,
  SyncRunRow,
  SyncTrigger,
  Trigger,
  TriggerPath,
  TriggerValue,
  KindStateColours,
  StateWordColour,
  ToneChoice,
  ToneOrigin,
  UpdateCheck,
  UpdatePreview,
  UpdateStyle,
  ValuesView,
  WaitReason,
  WriteOpPayload,
  WriteState,
} from "./generated/sources";

/**
 * Register the mock source if it is not registered yet, then run a full sync
 * from it. Idempotent: calling it twice leaves one source and the same items.
 */
export function demoLoad(): Promise<SyncReport> {
  return invoke<SyncReport>("demo_load");
}

// -- §2.2: sources, secrets, credential health --------------------------------

/**
 * *State colours* (spec #2463): per kind a configured source declares a state
 * for, each offered word — declared words in declared order, then the words
 * the mirror has seen at the kind's open candidates, alphabetically — with its
 * declared tone, the reader's override and the tone it draws.
 */
export function stateColours(): Promise<KindStateColours[]> {
  return invoke<KindStateColours[]>("state_colours");
}

/**
 * Set one word's tone override, `"none"` for *No colour*, and get back what
 * {@link stateColours} now reads. Emits `EVENTS.activityNew`.
 */
export function setToneOverride(kind: string, word: string, tone: ToneChoice): Promise<KindStateColours[]> {
  return invoke<KindStateColours[]>("set_tone_override", { kind, word, tone });
}

/**
 * Clear `kind`'s override for `word`, or every override of `kind` for `null`
 * (*Reset all*), and get back what {@link stateColours} now reads. Emits
 * `EVENTS.activityNew` when it cleared something.
 */
export function clearToneOverrides(kind: string, word: string | null): Promise<KindStateColours[]> {
  return invoke<KindStateColours[]>("clear_tone_overrides", { kind, word });
}

/**
 * One descriptor template per compiled-in adapter kind (`id === adapter_kind`).
 *
 * Answers before the database is up — nothing is instantiated and no keychain
 * is touched — so the Add-source form is drawable on a cold start.
 */
export function listAdapters(): Promise<SourceDescriptor[]> {
  return invoke<SourceDescriptor[]>("list_adapters");
}

/**
 * What installing from `manifest` would install (#2031), every check run
 * and nothing written: a GitHub repository URL (its latest release), a
 * manifest URL, or a local `knobas-adapter.json`. A refused install rejects
 * with `invalid` and the check's reason; a kind already taken with
 * `conflict`; a release nobody answers for with `unreachable`.
 */
export function previewInstallAdapter(manifest: string): Promise<AdapterPreview> {
  return invoke<AdapterPreview>("preview_install_adapter", { manifest });
}

/**
 * Install an external adapter (#1202, #1209) once the reader confirmed its
 * preview: `sha256` is the preview's `confirm_sha256`, over the artifact,
 * hosts, limits and permissions it showed, and a release it does not match
 * rejects with `invalid`. `declined` are the ids of the optional permissions
 * the reader switched off (#2660); a required one there rejects with
 * `invalid`. Refuses as the preview refuses.
 */
export function installAdapter(manifest: string, sha256: string, declined: string[]): Promise<InstalledAdapter> {
  return invoke<InstalledAdapter>("install_adapter", { manifest, sha256, declined });
}

export function listInstalledAdapters(): Promise<AdapterStatus[]> {
  return invoke<AdapterStatus[]>("list_installed_adapters");
}

/**
 * Every installed adapter page (spec #2719, #2725), each with the enabled
 * sources that fill its custom role, in the order their adapters were
 * installed (#2727): what the nav draws an entry for (one with no source, or
 * hidden, gets none) and Settings lists. Changes nothing.
 */
export function installedPages(): Promise<InstalledPage[]> {
  return invoke<InstalledPage[]>("installed_pages");
}

/**
 * Hide the nav entry of the page of custom role `role`, or show it again (#2727); answers whether it is now hidden. A
 * setting row keyed by the page's role, carried in a backup and dropped when its adapter is uninstalled. The page's
 * addresses open either way.
 */
export function setPageHidden(role: string, hidden: boolean): Promise<boolean> {
  return invoke<boolean>("set_page_hidden", { role, hidden });
}

/**
 * Every installed page's counts for its nav entry (#2741): the mirror's live items in each tone a kind of its adapter
 * counts on the nav, over its sources whose *Count on the navigation* is on. Reads the mirror; asks no source.
 */
export function pageCounts(): Promise<PageCounts[]> {
  return invoke<PageCounts[]>("page_counts");
}

/** Whether source `sourceId`'s items count on its page's nav entry (#2741): on by default. */
export function countedOnNav(sourceId: string): Promise<boolean> {
  return invoke<boolean>("counted_on_nav", { id: sourceId });
}

/** Switch whether source `sourceId`'s items count on its page's nav entry; answers whether they now do. */
export function setCountedOnNav(sourceId: string, on: boolean): Promise<boolean> {
  return invoke<boolean>("set_counted_on_nav", { id: sourceId, on });
}

/**
 * The view of `address` on source `sourceId`'s adapter page (spec #2719,
 * #2726): that one source's answer, read live and kept nowhere. `null` is no
 * page; a path the adapter does not know is its own view of it. `behind`
 * (#2744): the watch's tick, in the background lane, standing aside for a
 * person's reads of the same server; the first read of an address and a
 * pressed read are a person's.
 *
 * `signal` (#3057): the page left the read. It is sent under a name of its
 * own, and an abort while it is out asks the backend to call it off
 * (`cancel_read`), which drops the guest call and every request it has not
 * sent. The answer then rejects as called off.
 *
 * `unread`: the list narrowed to its unread items, the *New* pill (#3020).
 */
export function pageView(sourceId: string, address: PageAddress, behind = false, signal?: AbortSignal, unread?: UnreadList): Promise<SourceView | null> {
  return namedRead("page", signal, (named) => invoke<SourceView | null>("page_view", { sourceId, address, behind, ...named, ...(unread === undefined ? {} : { unread }) }));
}

/**
 * A page's read, {@link pageView}'s and {@link pageRail}'s: `ask` with no name where no `signal` is handed, else under
 * a name of its own (`<kind>:<uuid>`, the command's `read`), and an abort while it is out asks the backend to call it
 * off (`cancel_read`).
 */
function namedRead<T>(kind: string, signal: AbortSignal | undefined, ask: (named: { read?: string }) => Promise<T>): Promise<T> {
  if (signal === undefined) return ask({});
  const read = `${kind}:${crypto.randomUUID()}`;
  const callOff = () => void cancelRead(read).catch(() => undefined);
  const answer = ask({ read });
  signal.addEventListener("abort", callOff, { once: true });
  return answer.finally(() => signal.removeEventListener("abort", callOff));
}

/**
 * Send a source action directly (`direct_action`, spec #2870, #2874): a form's *Test*, at once and never queued, to the
 * source its target names, which declares it direct. *Done* with the source's line, *refused* with its reason, or
 * *unanswered* when it went out and none came; a failure is an error, as any write's.
 */
export function directAction(action: DirectAction): Promise<DirectReply> {
  return invoke<DirectReply>("direct_action", { action });
}

/** What the byte read of a loose file came to (#2843), and its bytes: none but where it was read or kept. */
export interface LooseGot {
  read: LooseRead;
  bytes: Uint8Array;
}

/**
 * The bytes of loose file `file` that source `sourceId`'s view of `at` named (spec #2838, #2842, #2843, ADR-0069): read
 * live on the press that opens it, a person's read. The answer is one of four outcomes: read now, kept (with when),
 * too large (with its size and whose limit) or gone. Rejects with `invalid` for a source whose adapter reads no loose
 * files, and otherwise as {@link pageView} does.
 */
export async function looseBytes(sourceId: string, at: LooseAt, file: LooseFile): Promise<LooseGot> {
  const answer = await invoke<ArrayBuffer | ArrayLike<number>>("loose_bytes", { sourceId, at, file });
  return unframeLoose(answer instanceof ArrayBuffer ? new Uint8Array(answer) : Uint8Array.from(answer));
}

/** The raw answer of `loose_bytes`: a line of {@link LooseRead}'s JSON, then the bytes. */
export function frameLoose(read: LooseRead, bytes: Uint8Array = new Uint8Array()): Uint8Array {
  const head = new TextEncoder().encode(`${JSON.stringify(read)}\n`);
  const framed = new Uint8Array(head.length + bytes.length);
  framed.set(head);
  framed.set(bytes, head.length);
  return framed;
}

/** {@link frameLoose} read back: JSON never holds a raw line break, so the first one ends the outcome. */
export function unframeLoose(raw: Uint8Array): LooseGot {
  const end = raw.indexOf(0x0a);
  if (end < 0) throw new Error("the loose file's byte read answered no outcome");
  return { read: JSON.parse(new TextDecoder().decode(raw.subarray(0, end))) as LooseRead, bytes: raw.slice(end + 1) };
}

/**
 * A file pipeline over that loose file (#2842): `steps` over its bytes, read as {@link looseBytes} reads them, in the
 * backend. The loose file's path names what the steps give. A step that fails is an answer.
 */
export function loosePiped(sourceId: string, at: LooseAt, file: LooseFile, steps: PipeStep[]): Promise<PipeRun> {
  return invoke<PipeRun>("loose_piped", { sourceId, at, file, steps });
}

/**
 * *Download* on that loose file (#2849, ADR-0059): what `steps` gave over it, saved to the Downloads folder under
 * `name`, or where that is `null` the last part of the name the run gives its output (`statusIn.json.gz` through gunzip
 * is `statusIn.json`), ended by its content type where it has no ending of its own (#2891), a free name beside a file
 * there; answers the path. The value viewer gives its own name (#2845). `version` is its place among the files of its
 * view at its path, which counts a later one's name. The backend runs the chain again where {@link loosePiped} runs it, so the decoded bytes never cross here. Rejects with
 * the failed step and what it said, and writes nothing then.
 */
export function loosePipedSave(sourceId: string, at: LooseAt, file: LooseFile, steps: PipeStep[], name: string | null = null, version: number | null = null): Promise<string> {
  return invoke<string>("loose_piped_save", { sourceId, at, file, steps, name, version });
}

/**
 * The rail of source `sourceId`'s adapter page `page`, its custom role (spec #2719, #2735): that source's rows alone,
 * read live; `null` for no rail. The page stacks every source's rail into one tree. `behind` (#2744): the watch's
 * tick, in the background lane, as `pageView`'s. Handed a `signal`, it is sent under a name (`read`, #3066 bundle) and
 * called off at the backend when the signal aborts, as `pageView`'s: the tick a person's read takes the slot of.
 */
export function pageRail(sourceId: string, page: string, behind = false, signal?: AbortSignal): Promise<PageRail | null> {
  return namedRead("rail", signal, (named) => invoke<PageRail | null>("page_rail", { sourceId, page, behind, ...named }));
}

/**
 * Each expiring kind of source `sourceId` with each resting state's keep time (#2752, ADR-0068): what its page in
 * Settings lists. Empty for a source of an adapter with no expiring kind.
 */
export function sourceKeeps(sourceId: string): Promise<KindKeeps[]> {
  return invoke<KindKeeps[]>("source_keeps", { sourceId });
}

/**
 * Set how long source `sourceId` keeps `state` of `kind`, or put it back to the adapter's suggestion with `null`
 * (#2752), answering its keep times after it. The next run applies it; a longer time brings nothing back by itself.
 */
export function setSourceKeep(sourceId: string, kind: string, state: string, keep: Keep | null): Promise<KindKeeps[]> {
  return invoke<KindKeeps[]>("set_source_keep", { sourceId, kind, state, keep });
}

/**
 * The keep times for parent `parent` (an entity id) of source `sourceId` and for each group seen under it, per
 * expiring kind under it (#2753): what the adapter page's *Keep finished…* dialog lists, with where each comes from.
 */
export function parentKeeps(sourceId: string, parent: string): Promise<ParentKindKeeps[]> {
  return invoke<ParentKindKeeps[]>("parent_keeps", { sourceId, parent });
}

/**
 * Set how long `parent`, or group `group` inside it, keeps `state` of `kind`, or put it back to inherit with `null`
 * (#2753), answering the parent's keep times after it. The next run applies it.
 */
export function setParentKeep(sourceId: string, parent: string, group: string | null, kind: string, state: string, keep: Keep | null): Promise<ParentKindKeeps[]> {
  return invoke<ParentKindKeeps[]>("set_parent_keep", { sourceId, parent, group, kind, state, keep });
}

/**
 * The rows of `address`'s table `table` (its `id`, empty for the table that names none, #2773) on source `sourceId`
 * before the row keyed `before` (empty: a table with no row), read from the source (spec #2719, #2747): its items past
 * what the mirror keeps, drawn as that table's rows and stored nowhere, at most `count`; `end` once the source has no
 * older one. `null` is no older rows.
 */
export function pageOlder(sourceId: string, address: PageAddress, table: string, before: string, count: number): Promise<PageOlder | null> {
  return invoke<PageOlder | null>("page_older", { sourceId, address, table, before, count });
}

/**
 * The rows of `address`'s table `table` (its `id`, empty for the table that names none, #2773) on source `sourceId`
 * keyed `keys`, read from the source whatever the address's view state narrows (spec #2719, #2766, ADR-0067): the rows a
 * watch's read of the address left out, each as that table draws it, a key the source no longer knows left out. Always
 * in the background lane. `null` is no rows by key.
 */
export function pageRows(sourceId: string, address: PageAddress, table: string, keys: readonly string[]): Promise<TableRow[] | null> {
  return invoke<TableRow[] | null>("page_rows", { sourceId, address, table, keys });
}

/**
 * The children of the row keyed `key` of `address`'s call tree on source `sourceId` (#2982), read when the reader opens a
 * row whose children were not sent: the tree's rows, none `here`. A person's read, in the interactive lane; the page
 * counts it toward the source's four in flight. `null` is no branch read, which the row says.
 */
export function pageBranch(sourceId: string, address: PageAddress, key: string): Promise<CallRow[] | null> {
  return invoke<CallRow[] | null>("page_branch", { sourceId, address, key });
}

/**
 * After a watch's read of source `sourceId`'s page `page` (spec #2719, #2746, ADR-0067): the rows on screen that name an
 * item, top first. The backend compares each with the mirror and refreshes the items it lacks or holds in another state,
 * a few a read, in the background lane, none while a run of the source holds its lock; what it moved tells
 * `item:refreshed`, as any refresh.
 */
export function pageCatchUp(sourceId: string, page: string, rows: SeenRow[]): Promise<CaughtUp> {
  return invoke<CaughtUp>("page_catch_up", { sourceId, page, rows });
}

/**
 * The rail of source `sourceId`'s adapter page `page` drawn from the mirror (spec #2719, #2739): its rows and the
 * counts of its last sync, asking the source nothing; `null` where nothing is drawn (a source that never synced, an
 * adapter that draws nothing from the mirror), and the source's row stands alone.
 */
export function pageRailDrawn(sourceId: string, page: string): Promise<PageRail | null> {
  return invoke<PageRail | null>("page_rail_drawn", { sourceId, page });
}

/**
 * The last answer read for `address` on source `sourceId`'s adapter page (#2730, ADR-0042), with when it was read
 * (`held_at`): held between sessions by the address and its view state. `null` where none is held. Asks the source
 * nothing: the page draws it at once and reads {@link pageView} behind it.
 */
export function pageHeld(sourceId: string, address: PageAddress, unread?: UnreadList): Promise<ShownView | null> {
  return invoke<ShownView | null>("page_held", { sourceId, address, ...(unread === undefined ? {} : { unread }) });
}

/**
 * The pace the reader chose for source `sourceId`'s adapter page (#2743, ADR-0067), or `null` for the source's default
 * (`InstalledPage.pace`). A setting row keyed by the source, carried in a backup.
 */
export function pagePace(sourceId: string): Promise<Pace | null> {
  return invoke<Pace | null>("page_pace", { id: sourceId });
}

/** Store the reader's pace for source `sourceId`'s page, `null` for its default; answers what is now stored. */
export function setPagePace(sourceId: string, pace: Pace | null): Promise<Pace | null> {
  return invoke<Pace | null>("set_page_pace", { id: sourceId, pace });
}

/**
 * Whether every write from an adapter page to source `sourceId` asks first (#2750), the reader's *Ask before every
 * write*: off by default. A setting row keyed by the source, carried in a backup.
 */
export function pageAsksFirst(sourceId: string): Promise<boolean> {
  return invoke<boolean>("page_asks_first", { id: sourceId });
}

/** Turn source `sourceId`'s *Ask before every write* on or off; answers what is now stored. */
export function setPageAsksFirst(sourceId: string, on: boolean): Promise<boolean> {
  return invoke<boolean>("set_page_asks_first", { id: sourceId, on });
}

/**
 * The view of a *values by step* block the reader picked on the page of custom role `page` (#2863), or `null` for none.
 * A setting row keyed by the page's role, so it covers every source and item of it; carried in a backup and dropped when
 * its adapter is uninstalled.
 */
export function pageValuesView(page: string): Promise<ValuesView | null> {
  return invoke<ValuesView | null>("page_values_view", { page });
}

/** Keep the view picked on the page of custom role `page`; answers what is now stored. */
export function setPageValuesView(page: string, view: ValuesView): Promise<ValuesView | null> {
  return invoke<ValuesView | null>("set_page_values_view", { page, view });
}

/** Check every installed adapter for a newer release; changes no install. */
export function checkAdapterUpdates(): Promise<AdapterStatus[]> {
  return invoke<AdapterStatus[]>("check_adapter_updates");
}

/**
 * The latest release beside what is installed (#2031), every check run and
 * nothing switched. A refusal rejects with `invalid` and is recorded on the
 * row as an update's is.
 */
export function previewUpdateAdapter(kind: string): Promise<UpdatePreview> {
  return invoke<UpdatePreview>("preview_update_adapter", { kind });
}

/**
 * Update to the latest release after every static check, held to the
 * release its preview showed (`sha256`, the release's `confirm_sha256`). A refusal rejects with
 * `invalid` and its reason, and the installed version stays. `declined` are
 * the ids of the optional permissions the release newly asks for that the
 * reader switched off (#2660); an earlier choice stays.
 */
export function updateAdapter(kind: string, sha256: string, declined: string[]): Promise<AdapterStatus> {
  return invoke<AdapterStatus>("update_adapter", { kind, sha256, declined });
}

/**
 * Switch an installed adapter's optional permission on or off (#2661): the
 * choice stored and the adapter's sources built again. Answers the adapter's
 * row; a required permission, or one it does not ask for, rejects with
 * `invalid`.
 */
export function switchAdapterPermission(kind: string, permission: string, held: boolean): Promise<AdapterStatus> {
  return invoke<AdapterStatus>("switch_adapter_permission", { kind, permission, held });
}

/**
 * Uninstall, with one answer per source of the adapter (`invalid` when one
 * is missing): each source removed as `deleteSource` removes it.
 */
export function uninstallAdapter(kind: string, removals: Removal[]): Promise<void> {
  return invoke<void>("uninstall_adapter", { kind, removals });
}

export function listSources(): Promise<SourceSummary[]> {
  return invoke<SourceSummary[]>("list_sources");
}

export function addSource(input: NewSource): Promise<SourceSummary> {
  return invoke<SourceSummary>("add_source", { input });
}

export function updateSource(id: string, patch: SourcePatch): Promise<SourceSummary> {
  return invoke<SourceSummary>("update_source", { id, patch });
}

/** *Run embedded HTML* for one source (#2440): on until set. */
export function runEmbeddedHtml(id: string): Promise<boolean> {
  return invoke<boolean>("run_embedded_html", { id });
}

/** Store *Run embedded HTML* for one source, and get back what is now stored. */
export function setRunEmbeddedHtml(id: string, on: boolean): Promise<boolean> {
  return invoke<boolean>("set_run_embedded_html", { id, on });
}

export function deleteSource(id: string, purgeItems: boolean): Promise<void> {
  return invoke<void>("delete_source", { id, purgeItems });
}

/**
 * Store a credential for a saved source and test it. Write-only: nothing reads
 * one back.
 */
export function setSourceSecret(id: string, secret: SecretInput): Promise<CredentialHealth> {
  return invoke<CredentialHealth>("set_source_secret", { id, secret });
}

/** *Test connection*. Writes nothing — not to Postgres, not to the keychain. */
export function testSource(draft: SourceDraft): Promise<ConnectionReport> {
  return invoke<ConnectionReport>("test_source", { draft });
}

export function credentialHealth(): Promise<CredentialHealth[]> {
  return invoke<CredentialHealth[]>("credential_health");
}

// -- §2.3: sync, status, the run log, diagnostics ------------------------------

/**
 * Start a sync of one configured source; resolves with its `sync_run.id` as
 * soon as the run is recorded, **not** when it finishes — watch
 * `EVENTS.syncState` for that. Triggering a source that is already syncing
 * returns the run already in flight.
 *
 * Use {@link watchSync} when you are drawing per-item progress: it attaches a
 * channel to the run in flight. No channel here because `Option<Channel<_>>`
 * is not a valid Tauri command argument (`Channel` has no `Deserialize`
 * impl); the evidence is in `crates/knobas-app/tests/it/ipc.rs`.
 */
export function syncNow(sourceId: string): Promise<number> {
  return invoke<number>("sync_now", { sourceId });
}

/**
 * Watch the source's run in flight on `progress`, whoever started it (#1384).
 * Resolves with that run's id, after which the channel hears the run's
 * remaining progress and its ending; resolves with `null` on an idle source,
 * which starts nothing and sends nothing.
 *
 * This is how a page that did not start a run draws it: per-item progress
 * goes on a channel and nowhere else, so a page that opens on a scheduled run
 * joins it here. There is no detach: the channel is enrolled until the run
 * ends, and a page that leaves stops listening to it.
 */
export function watchSync(sourceId: string, progress: Channel<SyncProgress>): Promise<number | null> {
  return invoke<number | null>("watch_sync", { sourceId, progress });
}

/**
 * **Backfill** one source: re-read it from the top and rewrite every mirrored
 * item, ignoring the position it has stored. Same shape as {@link syncNow} —
 * the run id resolves immediately and the run is watched on
 * `EVENTS.syncState` — and pressing it twice does not start two full
 * re-reads: the second press gets the first one's id.
 *
 * What it is for: a *payload widening*. A scheduled sync re-fetches what
 * changed upstream, and widening an adapter's field list changes nothing
 * upstream, so an item nobody has touched keeps the narrower record for ever.
 * This is the only thing that reaches it.
 *
 * It is the longest run a source ever does, and it deliberately tombstones
 * nothing — the reasoning is on `knobas_sync::run_backfill`. That is also why
 * it appears in {@link listSyncRuns} under its own trigger, `"backfill"`,
 * rather than as a `"manual"` run: it is the one run whose `swept` counts no
 * sweep, only what expired (#2770), so the log has to say which run it was.
 *
 * Rejects with `conflict` while an ordinary sync of the source is reading
 * (#3135): nothing is started, and the id is always a backfill's.
 * Rejects with `unauthorized` while a held removal waits for the reader's
 * answer (#3137), and starts nothing then either.
 */
export function backfillSource(sourceId: string): Promise<number> {
  return invoke<number>("backfill_source", { sourceId });
}

/**
 * Accept the removal a run was held back for (#2702), and start the one run
 * that may carry it out, up to what the hold says; the run after that is
 * guarded again. `kind` and `tombstones` are the removal the page shows. Resolves with that run's id at once, as {@link syncNow}
 * does. The source's health, its `hold` now `accepted`, arrives on
 * `EVENTS.sourceHealth` first, and what the run made of the hold after it,
 * perhaps before this resolves (#3137). A source with no held run rejects
 * `not_found`, and so does one whose held removal is of another kind or of
 * more than the page shows, which then arrives on `EVENTS.sourceHealth`. One
 * that another run is reading rejects `conflict`. Nothing is accepted then.
 */
export function acceptTombstones(sourceId: string, kind: string, tombstones: number): Promise<number> {
  return invoke<number>("accept_tombstones", { sourceId, kind, tombstones });
}

/**
 * Start a sync for every enabled source that does not need a human, in id
 * order. Returns one run id per source it started.
 */
export function syncAll(): Promise<number[]> {
  return invoke<number[]>("sync_all");
}

/**
 * A role view's *Sync now* (#2106): one incremental run of each enabled
 * source that fills `role`, started or joined, one per source in id order.
 * Who fills the role is the mirror's answer, never the surface's. Returns as
 * soon as the runs are recorded; each ends on `EVENTS.syncState` under its
 * `run_id`. A role nobody enabled fills answers `[]`.
 */
export function syncRole(role: string): Promise<RoleRun[]> {
  return invoke<RoleRun[]>("sync_role", { role });
}

/**
 * The repositories knobas looks at again now, after a branch moved (ADR-0064 rule 2, #2585): each schedule and the
 * sides it still looks for. `looking:again` tells each change; this is the read on start.
 */
export function lookingAgain(): Promise<LookingAgain[]> {
  return invoke<LookingAgain[]>("looking_again");
}

/**
 * An item's detail's *Refresh* (#2107): read `entityId` from its source and
 * resolve once the refresh has ended, with how it ended. A refresh that read
 * something also ends on `EVENTS.itemRefreshed` with no write.
 */
export function refreshEntity(entityId: string, behind = false): Promise<EntityRefresh> {
  // `behind`: a page asks it by itself (the repository page's walk when shown), in the background lane.
  return invoke<EntityRefresh>("refresh_entity", { entityId, behind });
}

/**
 * What every source is doing, and when it goes next.
 *
 * The authoritative read: `EVENTS.syncState` is a hint that something moved and
 * may be missed while the webview is still mounting. Call this on mount.
 */
export function syncStatus(): Promise<SourceSyncStatus[]> {
  return invoke<SourceSyncStatus[]>("sync_status");
}

/**
 * The per-source sync log the diagnostics view reads: errors, durations
 * (`finished_at - started_at`), item counts. `sourceId: null` spans every
 * source. `limit` is clamped to 500.
 */
export function listSyncRuns(sourceId: string | null, limit: number): Promise<SyncRunRow[]> {
  return invoke<SyncRunRow[]>("list_sync_runs", { sourceId, limit });
}

export function dbStats(): Promise<DbStats> {
  return invoke<DbStats>("db_stats");
}

/** Rebuild the FTS index. Concurrent — searches keep working meanwhile. */
export function reindexFts(): Promise<void> {
  return invoke<void>("reindex_fts");
}

// -- The write queue (issue #42) ----------------------------------------------

/**
 * Every write knobas still owes a source, newest first — pending, held and
 * refused alike.
 *
 * The authoritative read. There is no `write:*` event: every queue transition
 * already writes an activity line, so refresh on `EVENTS.activityNew` rather
 * than waiting for a second channel that would say the same thing.
 */
export function pendingWrites(): Promise<QueuedWrite[]> {
  return invoke<QueuedWrite[]>("pending_writes");
}

/** The counts the shell badge shows. */
export function writeQueueCounts(): Promise<QueueCounts> {
  return invoke<QueueCounts>("write_queue_counts");
}

/**
 * Flush the queue now — one source, or every source when `sourceId` is `null`.
 *
 * Impatience rather than necessity: the scheduler's own tick already does
 * this. It therefore does not fail for a source that is still down — the write
 * stays queued with its reason updated.
 *
 * **It cannot release a held write.** A flush decides nothing on the user's
 * behalf; {@link applyHeldWrite} is the only thing that moves one.
 */
export function flushWrites(sourceId: string | null): Promise<void> {
  return invoke<void>("flush_writes", { sourceId });
}

/**
 * *I know, and I still mean it*: release a held write and send it.
 *
 * The version the user was shown becomes the version the write is measured
 * against. A change arriving **after** they looked holds it again — what they
 * consented to overwrite is what they saw.
 *
 * Rejects with `conflict` if the write is no longer held.
 */
export function applyHeldWrite(id: number): Promise<void> {
  return invoke<void>("apply_held_write", { id });
}

/**
 * *Edit and send*: replace a held or refused write's payload with one the user
 * has just written.
 *
 * `payload` is the row's own {@link QueuedWrite.payload}, edited. It may not
 * name a different operation or a different target — that is a *new* write,
 * because a queued one holds a place in its entity's queue and a snapshot of
 * that entity. Both refusals arrive as `invalid`.
 */
export function amendWrite(id: number, payload: WriteOpPayload): Promise<void> {
  return invoke<void>("amend_write", { id, payload });
}

/**
 * Withdraw a write — cancelling a pending one and conceding a held one are the
 * same act on the same row. The row is kept, tombstoned.
 *
 * Rejects with `conflict` if there was nothing open left to withdraw.
 */
export function discardWrite(id: number): Promise<void> {
  return invoke<void>("discard_write", { id });
}
