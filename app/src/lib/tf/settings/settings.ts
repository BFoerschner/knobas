/**
 * Settings in the ticket-first shell (#830): its sections, its addresses, and
 * how a source reads on the Sources list and on a source's own page, in
 * prototype-6's words.
 *
 * Pure. The components hand in what the IPC answered and draw what comes
 * back, so every sentence on these pages can be tested as a string.
 */
import { appPagePlace } from "../openin/app-page";
import { folderPagePlace } from "./folder-page";
import { commandPagePlace } from "./command-page";
import type { AuthMethod, CredentialHealth, SourceSummary, SourceSyncStatus, SyncRunRow } from "../../ipc/sources";
import type { ExpiryNote } from "../../shell/health.svelte";
import { ago } from "../../shell/time";
import { clockLabel, secondsLabel, stampLabel } from "../../time/format";
import { CI, CODE_HOST, MONITORING, TICKET_SYSTEM, WIKI } from "../roles.svelte";
import { IDENTITY_FIELD } from "../../sources/new-source";
import { silentLine, stoppedAt } from "../adapter-page/watch.svelte";
import type { Walk } from "../../sources/walk";

/** A section of Settings, in prototype-6's order (`STG`). */
export type SettingsSection =
  | "sources"
  | "checkouts"
  | "commands"
  | "time"
  | "notifications"
  | "standup"
  | "monitoring"
  | "docs"
  | "search"
  | "notes"
  | "backup"
  | "appearance"
  | "theme"
  | "code-colours"
  | "fonts"
  | "performance"
  | "renderers"
  | "api-servers"
  | "keyboard"
  | "logs"
  | "updates";

/** A row of the navigation: a section, and the sections under it. */
export interface SettingsNode {
  key: SettingsSection;
  name: string;
  children?: readonly SettingsNode[];
}

/**
 * The left-hand navigation, top to bottom, with prototype-6's names, as a tree fixed in code (the subtrees ruling,
 * 2026-11-21, `docs/decisions/2026-11-21-settings-has-subtrees.md`). A row is a section, and a parent is a section with a
 * page of its own. What a person makes (a source, an application, a folder renderer, a theme) is never a row: its page
 * lights its section's row and the crumbs carry its name. Child keys are unique across the tree.
 */
export const SETTINGS_TREE: readonly SettingsNode[] = [
  { key: "sources", name: "Sources" },
  { key: "checkouts", name: "Checkouts and Open in" },
  // A person's own programs, run on a press and read in a dialog (ADR-0060).
  { key: "commands", name: "Commands" },
  { key: "time", name: "Time" },
  { key: "notifications", name: "Desktop notifications" },
  { key: "standup", name: "Standup" },
  { key: "monitoring", name: "Monitoring" },
  { key: "docs", name: "Docs" },
  { key: "search", name: "Search" },
  { key: "notes", name: "Notes and capture" },
  { key: "backup", name: "Backup and export" },
  {
    key: "appearance",
    name: "Appearance",
    children: [
      // The whole window's colours (ADR-0055), the first child, as the subtrees ruling reserved it.
      { key: "theme", name: "Theme" },
      { key: "code-colours", name: "Code colours" },
      { key: "fonts", name: "Fonts" },
    ],
  },
  { key: "performance", name: "Performance" },
  { key: "renderers", name: "Renderers" },
  // The API explorer's servers (ux31): a name and an address, no secret.
  { key: "api-servers", name: "API servers" },
  { key: "keyboard", name: "Keyboard" },
  { key: "logs", name: "Logs and database" },
  // knobas updates itself (ADR-0052): last, at the top level; it needs no database.
  { key: "updates", name: "Updates" },
];

/** Every section in the navigation's order, a parent before its children, with its name. */
export const SETTINGS_SECTIONS: readonly (readonly [SettingsSection, string])[] = SETTINGS_TREE.flatMap((node) => [
  [node.key, node.name] as const,
  ...(node.children ?? []).map((child) => [child.key, child.name] as const),
]);

/** The section a section sits under, or `null` for one at the top. */
export function settingsParent(section: SettingsSection): SettingsSection | null {
  return SETTINGS_TREE.find((node) => node.children?.some((child) => child.key === section))?.key ?? null;
}

/** A section's name. */
export function settingsName(section: SettingsSection): string {
  return SETTINGS_SECTIONS.find(([key]) => key === section)?.[1] ?? "Sources";
}

/** The child of `parent` that `key` names, or `null`. */
function childOf(parent: string, key: string | undefined): SettingsSection | null {
  return SETTINGS_TREE.find((node) => node.key === parent)?.children?.find((child) => child.key === key)?.key ?? null;
}

/** A section at the top of the tree that `key` names, or `null`. Fonts' address from before it had a parent still lands. */
function topOf(key: string | undefined): SettingsSection | null {
  if (key === "fonts") return "fonts";
  return SETTINGS_TREE.find((node) => node.key === key)?.key ?? null;
}

/** Where in Settings the reader is: a section, or one source's page. */
export type SettingsPlace =
  | { section: SettingsSection }
  | { section: "sources"; source: string; add?: ListAddition; reenter?: boolean };

/** A value an address adds to a list field of a source's config, unsaved (#879). */
export interface ListAddition {
  field: string;
  value: string;
}

/**
 * Read what follows `#/settings`. `source/<id>` is a source's page, which
 * lights Sources in the navigation; an unknown section is Sources, as in the
 * prototype (`STGV[sec] || STGV.sources`). `source/<id>/add/<field>/<value>`
 * is that page with `value` added to its list field `field`, unsaved: a Jira
 * view's *Sync WEB too* (#879, R-3.23).
 */
export function settingsPlace(rest: readonly string[]): SettingsPlace {
  const [head, arg, verb, field, value] = rest;
  if (head === "source" && arg && verb === "add" && field && value)
    return { section: "sources", source: arg, add: { field, value } };
  // The status bar's *Re-enter password*: the page with its prompt already open.
  if (head === "source" && arg && verb === "reenter") return { section: "sources", source: arg, reenter: true };
  if (head === "source" && arg) return { section: "sources", source: arg };
  const child = head === undefined ? null : childOf(head, arg);
  if (child !== null) return { section: child };
  return { section: topOf(head) ?? "sources" };
}

/**
 * `#/settings/sources/add`: Settings › Sources with *Add a source* already open (ux31), the address Tickets' empty
 * state sends a fresh profile to. Closing the dialog replaces it with `#/settings/sources`, so the dialog keeps one host.
 */
export const ADD_SOURCE_HASH = "#/settings/sources/add";

/** Whether what follows `#/settings` is {@link ADD_SOURCE_HASH}. */
export function addsSource(rest: readonly string[]): boolean {
  return rest.length === 2 && rest[0] === "sources" && rest[1] === "add";
}

/** Whether what follows `#/settings` names a section or a source's page: an address that names neither has no page. */
export function settingsKnows(rest: readonly string[]): boolean {
  const [head, arg] = rest;
  if (addsSource(rest)) return true;
  // Checkouts' application page (PR #2479, 2026-11-13); anything else under it names nothing.
  if (head === "checkouts" && rest.length > 1) return appPagePlace(rest) !== null;
  // A command's page (ADR-0060); anything else under Commands names nothing.
  if (head === "commands" && rest.length > 1) return commandPagePlace(rest) !== null;
  // A folder renderer's page (ADR-0044); anything else under Renderers names nothing.
  if (head === "renderers" && rest.length > 1) return folderPagePlace(rest) !== null;
  if (head === undefined) return true;
  if (head === "source") return !!arg;
  // A child's page (the subtrees ruling, 2026-11-21); anything else under a section names nothing.
  if (rest.length > 1) return rest.length === 2 && childOf(head, arg) !== null;
  return topOf(head) !== null;
}

/** The address of a section of Settings: a child's under its parent's (`#/settings/appearance/fonts`). */
export function settingsHash(section: SettingsSection): string {
  const parent = settingsParent(section);
  return parent === null ? `#/settings/${section}` : `#/settings/${parent}/${section}`;
}

/** The address of a source's page; with `add`, the page with that value added to a list field (#879). */
export function sourceHash(id: string, add?: ListAddition): string {
  const page = `#/settings/source/${encodeURIComponent(id)}`;
  return add ? `${page}/add/${encodeURIComponent(add.field)}/${encodeURIComponent(add.value)}` : page;
}

/** A state dot's tone. */
export type Tone = "ok" | "warn" | "err" | "run" | "muted";

/** What one source reads as, on its row and at the top of its page. */
export interface SourceState {
  tone: Tone;
  /** The row's last column: *Synced 4 min ago*, *Sign-in failed*. */
  text: string;
  /** The credential needs the reader: err tone and *Re-enter password* (or *token*). */
  failed: boolean;
  /**
   * The whole of what the last sync could not store (#3231) or left out, the latter in the adapter's words, whenever `text` reads it, short or cut (#2985):
   * the source's page draws it under its last sync. Absent when `text` reads anything else.
   */
  said?: string;
}

/** How many characters of a source's own words a row or the status bar carries before it cuts them (#2985). */
const SAID_CHARS = 200;

/**
 * A source's own words where a row or the status bar has room for a line or two (#2985): an adapter's left-out line
 * ran to 5,000 characters, and the row grew to fit it. Cut at a word near the limit, ending in `…`.
 */
export function clipSaid(words: string): string {
  if (words.length <= SAID_CHARS) return words;
  const head = words.slice(0, SAID_CHARS);
  const space = head.lastIndexOf(" ");
  const cut = space >= SAID_CHARS - 40 ? head.slice(0, space) : head;
  return `${cut.replace(/[\s,;:.]+$/, "")}…`;
}

/** Credential states the reader has to fix, and what the row calls them, in the source's noun. */
const FAILED: Partial<Record<CredentialHealth["state"], (noun: string) => string>> = {
  unauthorized: () => "Sign-in failed",
  missing_secret: (noun) => `No ${noun} stored`,
};

/** `a`, `a and b`, `a, b and c`. */
export function listed(words: string[]): string {
  return words.length <= 1 ? (words[0] ?? "") : `${words.slice(0, -1).join(", ")} and ${words.at(-1)}`;
}

/** A removal a run was held back for (#2702). */
export type Hold = NonNullable<CredentialHealth["hold"]>;

/**
 * Every kind a hold names, since *Accept removal* accepts them all (#3137): *15 of 20 tickets and 12 of 15 branches*
 * while it is asked about, *15 tickets and 12 branches* once it is accepted.
 */
function heldItems(hold: Hold): string {
  return listed(
    [hold, ...(hold.others ?? [])].map((held) =>
      hold.accepted ? `${held.tombstones} ${held.plural}` : `${held.tombstones} of ${held.live} ${held.plural}`,
    ),
  );
}

/**
 * A run the tombstone hold held back (#2702), in a row's or the status bar's
 * words: what it would have removed, or that the removal is accepted. It is
 * logged `unauthorized`, but no sign-in failed, so neither says so.
 */
export function holdWords(hold: Hold): string {
  return hold.accepted ? `removal of ${heldItems(hold)} accepted` : `sync held, would remove ${heldItems(hold)}`;
}

/**
 * A run that ended in `error`, in a row's or the status bar's words (#2929): *failed 3 min ago*, and where the host
 * stopped an external adapter, the limit it was stopped at (ADR-0028). No health is written for such a run, so the
 * health still holds the last good run's left-out line; neither place shows it. The error is the listed run's only
 * while that run is the one `status` describes: until the source list is read again after a run, it holds the run
 * before.
 */
export function failedWords(
  lastRun: SyncRunRow | null | undefined,
  status: Pick<SourceSyncStatus, "run_id"> | null,
  finished: string,
  now: Date,
): string {
  const same = lastRun != null && (status?.run_id == null || status.run_id === lastRun.id);
  const limit = stoppedAt(same ? lastRun.error : null);
  const text = `failed ${ago(finished, now)}`;
  return limit ? `${text}, stopped at ${limit}` : text;
}

/** The role word an expiring kind's miss comes under (`knobas_sync::expiry::MISS_ROLE`, #2751). */
const EXPIRY_MISS = "expiry";

/**
 * A source's health line. `unanswered` is why its page's latest rail read failed, until it answers again (#2737,
 * `adapter-page/watch.svelte.ts`): the line says why, naming the limit an external adapter was stopped at (ADR-0028).
 */
export function sourceState(
  source: Pick<SourceSummary, "enabled" | "last_run" | "role_misses" | "auth_kind">,
  health: CredentialHealth | null,
  status: SourceSyncStatus | null,
  now: Date = new Date(),
  unanswered: string | null = null,
): SourceState {
  // A run in flight wins over a hold (final review of #2638, finding 12):
  // the run the reader's accept started reads Syncing…, not the hold in red.
  const hold = health?.hold;
  if (hold && status?.running) return { tone: "run", text: "Syncing…", failed: false };
  if (hold) {
    const words = holdWords(hold);
    return { tone: "err", text: words.charAt(0).toUpperCase() + words.slice(1), failed: true };
  }
  const failure = health ? FAILED[health.state] : undefined;
  if (failure) return { tone: "err", text: failure(secretNoun(source.auth_kind)), failed: true };
  if (status?.running) return { tone: "run", text: "Syncing…", failed: false };
  if (!source.enabled) return { tone: "muted", text: "Paused", failed: false };
  // Its page's rail did not answer (#2737): below what a run found wrong, above a run that went right.
  const silent: SourceState | null = unanswered === null ? null : { tone: "warn", text: clipSaid(silentLine(unanswered)), failed: false };
  const finished = status?.last_finished_at ?? source.last_run?.finished_at ?? null;
  if (!finished) return silent ?? { tone: "muted", text: "Not synced yet", failed: false };
  if (health?.state === "unreachable") {
    return { tone: "warn", text: `Unreachable, synced ${ago(finished, now)}`, failed: false };
  }
  const outcome = status?.last_outcome ?? source.last_run?.outcome ?? null;
  if (outcome === "error") {
    const words = failedWords(source.last_run, status, finished, now);
    return { tone: "warn", text: words.charAt(0).toUpperCase() + words.slice(1), failed: false };
  }
  if (silent !== null) return silent;
  // A sync on a good credential that left part of the source out says what
  // (#2374): Jira Software refusing the boards is not a sign-in failure.
  if (health?.state === "ok" && health.detail) {
    return { tone: "warn", text: `Synced ${ago(finished, now)}, ${clipSaid(health.detail)}`, failed: false, said: health.detail };
  }
  const misses = source.role_misses;
  if (misses.length > 0) {
    const [first] = misses;
    const more = misses.length > 1 ? ` and ${misses.length - 1} more` : "";
    return {
      tone: "warn",
      text: `Synced ${ago(finished, now)}, ${first!.role === EXPIRY_MISS ? "expiry off" : `${roleWord(first!.role)} not drawn`} (${first!.path})${more}`,
      failed: false,
    };
  }
  return { tone: "ok", text: `Synced ${ago(finished, now)}`, failed: false };
}

/** How the health line names each built-in role: on the row, and in *Not drawn …*. */
const ROLE_WORDS: Record<string, { word: string; as: string }> = {
  [CODE_HOST]: { word: "code host", as: "as a code host" },
  [TICKET_SYSTEM]: { word: "ticket system", as: "as a ticket system" },
  [CI]: { word: "CI", as: "as CI" },
  [WIKI]: { word: "wiki", as: "as a wiki" },
  [MONITORING]: { word: "monitoring", as: "for monitoring" },
};

/** A role as the health line says it: *ticket system*, *CI*. A custom role keeps its own name. */
export function roleWord(role: string): string {
  return ROLE_WORDS[role]?.word ?? role;
}

/**
 * The lines on top of a source's page for the roles its records did not fill
 * (#1199, ADR-0028): which surface leaves it out, and the declared path that
 * missed. *Not drawn as a ticket system: no ticket resolves priority at
 * fields.priority.name. Its tickets stay searchable and linkable.*
 */
export function roleMissLines(source: Pick<SourceSummary, "kinds" | "role_misses">): string[] {
  return source.role_misses.map((miss) => {
    const kind = source.kinds.find((info) => info.id === miss.kind);
    const one = (kind?.label ?? miss.kind).toLowerCase();
    const many = (kind?.plural ?? miss.kind).toLowerCase();
    // An expiring kind whose path missed (#2751): its expiry is off.
    if (miss.role === EXPIRY_MISS) return `Finished ${many} stay in the mirror: no ${one} resolves ${miss.field} at ${miss.path}.`;
    const as = ROLE_WORDS[miss.role]?.as ?? `as ${miss.role}`;
    return `Not drawn ${as}: no ${one} resolves ${miss.field} at ${miss.path}. Its ${many} stay searchable and linkable.`;
  });
}

/**
 * What a source holds: *213 tickets* when it brings one kind, *213 items*
 * when it brings several. The count is one number across kinds, so a split
 * by kind would be a guess.
 */
export function holdings(source: Pick<SourceSummary, "item_count" | "kinds">): string {
  const n = source.item_count.toLocaleString("en-GB");
  const only = source.kinds.length === 1 ? source.kinds[0]! : null;
  if (only) return `${n} ${(source.item_count === 1 ? only.label : only.plural).toLowerCase()}`;
  return `${n} ${source.item_count === 1 ? "item" : "items"}`;
}

/** The address as the row shows it: without its scheme. */
export function bareAddress(url: string): string {
  return url.replace(/^[a-z]+:\/\//i, "").replace(/\/$/, "");
}

/** An interval in prototype-6's words: *1 min*, *15 min*, *1 hour*. */
export function intervalWords(secs: number): string {
  if (secs % 3600 === 0) return secs === 3600 ? "1 hour" : `${secs / 3600} hours`;
  if (secs % 60 === 0) return `${secs / 60} min`;
  return `${secs} s`;
}

/**
 * The class a credential expiry reading draws in (#1499): plain in the row's
 * own grey, amber in the warning tone, expired in the failure tone.
 */
export const EXPIRY_CLASS: Record<ExpiryNote["tone"], string> = { plain: "", amber: "tf-stg-warnt", fail: "tf-stg-errt" };

/**
 * The line under *Fetch everything again* on a source's page. A backfill runs
 * with no stored position and keeps the one it ends on, so besides reading
 * fields a knobas update added it is the way out of a sync that stopped on a
 * position the server no longer has: TeamCity's refusal of a deleted newest
 * build names it (#1477). There is no separate cursor reset.
 */
export const BACKFILL_HINT =
  "Reads everything again and forgets where the last sync stopped: after a knobas update reads more fields, or when a sync stopped and names Backfill. Takes a few minutes; the app stays usable.";

/**
 * The schedules *Every* can offer (#1188). A source is offered the steps at or
 * above its adapter's floor (`SourceDescriptor.min_sync_interval_secs`), which
 * is also what the backend refuses under.
 */
export const INTERVALS: readonly number[] = [20, 30, 45, 60, 300, 900, 1800, 3600];

/**
 * *Every*'s options: the steps at or above `floor`, plus the stored one if it
 * is not among them. The floor is the adapter's declaration, never a table of
 * kinds here.
 */
export function intervalOptions(current: number, floor: number): number[] {
  const offered = INTERVALS.filter((secs) => secs >= floor);
  return offered.includes(current) ? offered : [...offered, current].sort((a, b) => a - b);
}

/**
 * The value *Syncs* stores for *Only when I press Sync now* (ADR-0056): not
 * an interval, so the stored interval survives and a source set back to a
 * schedule returns to it.
 */
export const BY_HAND = "hand";

/** One of *Syncs*'s options: *Every 5 min*, or *Only when I press Sync now*. */
export function syncsWords(value: number | typeof BY_HAND): string {
  return value === BY_HAND ? "Only when I press Sync now" : `Every ${intervalWords(value)}`;
}

/**
 * What choosing an option of *Syncs* sends: a source on a schedule sends its
 * interval and `sync_by_hand: false`, by hand sends `sync_by_hand: true` and
 * leaves the interval as stored.
 */
export function syncsPatch(value: string): { sync_interval_secs?: number; sync_by_hand: boolean } {
  return value === BY_HAND ? { sync_by_hand: true } : { sync_interval_secs: Number(value), sync_by_hand: false };
}

/**
 * The note under *Syncs* while a source syncs only by hand. The second and
 * third sentences are for a password source (one that fills the Passwords
 * role), where the codes are made on this machine.
 */
export function byHandNote(name: string, passwords: boolean): string {
  const first = `Nothing is read from ${name} in the background.`;
  return passwords
    ? `${first} It syncs when you press Sync now, here or on the Secrets page. One-time codes keep working between syncs.`
    : `${first} It syncs when you press Sync now.`;
}

/**
 * The line under a source's name: *Jira Data Center, 177 tickets. Syncs every
 * 5 min, last 4 min ago.* A source by hand: *Syncs only when you press Sync
 * now, last at 10:22.*
 */
export function sourceLine(
  source: Pick<SourceSummary, "item_count" | "kinds" | "enabled" | "sync_interval_secs" | "last_run"> &
    Partial<Pick<SourceSummary, "sync_by_hand">>,
  adapterName: string,
  status: SourceSyncStatus | null,
  now: Date = new Date(),
): string {
  const head = `${adapterName}, ${holdings(source)}.`;
  const finished = status?.last_finished_at ?? source.last_run?.finished_at ?? null;
  const last = finished ? `last ${ago(finished, now)}` : "not synced yet";
  if (!source.enabled) return `${head} Paused, ${last}.`;
  if (source.sync_by_hand) {
    const at = finished ? `last at ${clockLabel(finished, now, true)}` : "not synced yet";
    return `${head} Syncs only when you press Sync now, ${at}.`;
  }
  return `${head} Syncs every ${intervalWords(source.sync_interval_secs)}, ${last}.`;
}


/** Why a sync was held back, for the reader to choose: accept the removal, sync again later or re-enter the credential. */
function heldAlert(name: string, word: string, hold: Hold): string {
  const ways = `If they were removed in ${name}, accept the removal. If ${name} may not list them yet, sync again later. If the ${word} is wrong, re-enter it.`;
  // The first sync of a source added again over the items it left (#3232): the source may still have what it didn't find.
  if (hold.no_position) {
    return `knobas already holds items of ${name}, and this sync had no earlier one to go on from. It would have removed ${heldItems(hold)} that it did not find, so nothing changed. ${ways}`;
  }
  // A later sync of such a source, over items none of its syncs has found (#3249).
  if (hold.never_handed) {
    return `A sync of ${name} would have removed ${heldItems(hold)}, so nothing changed. knobas held some of them before ${name} was added, and no sync since has found them. ${ways}`;
  }
  return `A sync of ${name} would have removed ${heldItems(hold)}, so nothing changed. If the ${word} changed or stopped working, re-enter it; if they were removed in ${name}, accept the removal.`;
}

/** The alert on top of a source's page, or `null` when its credential works. */
export function credentialAlert(
  name: string,
  word: "Password" | "Token",
  health: CredentialHealth | null,
  status: SourceSyncStatus | null,
  now: Date = new Date(),
): string | null {
  // A run held back for removing most of a kind (#2702) is logged
  // `unauthorized`, but the credential was not refused: say what was held.
  const hold = health?.hold;
  if (hold?.accepted) {
    return `Removal accepted. The next sync of ${name} removes the ${heldItems(hold)} it no longer finds.`;
  }
  if (hold) {
    // Some of what it would have removed may be in the part the sync did not read (#3249). Nobody can tell from the
    // adapter's line, so the words are a condition.
    const unread = hold.left_out
      ? ` This sync also did not read everything: ${hold.left_out.trim().replace(/\.+$/, "")}. If the items it would have removed may be in the part it did not read, sync again later. If you accept, knobas removes those items until a sync reads them again.`
      : "";
    return heldAlert(name, word.toLowerCase(), hold) + unread;
  }
  if (health?.state === "unauthorized") {
    const at = status?.last_outcome === "unauthorized" ? status.last_finished_at : health.checked_at;
    return `Sign-in failed ${ago(at, now)} (401). Writes to ${name} wait in the queue until you re-enter the ${word.toLowerCase()}.`;
  }
  if (health?.state === "missing_secret") {
    return `No ${word.toLowerCase()} is stored for ${name}. Writes to ${name} wait in the queue until you enter one.`;
  }
  return null;
}

/**
 * What the credential is called on the Password row and in its dialog, and
 * the one place every *Re-enter …* and *no … stored* takes its noun from (#1405).
 */
export function secretWord(auth: AuthMethod | null | undefined): "Password" | "Token" {
  return auth === "UserPassword" || auth === null || auth === undefined ? "Password" : "Token";
}

/** The same word inside a sentence: *no token stored*, *re-enter the password*. */
export function secretNoun(auth: AuthMethod | null | undefined): "password" | "token" {
  return secretWord(auth) === "Password" ? "password" : "token";
}

/** The fix for a credential the reader has to re-enter: *Re-enter password*, *Re-enter token*. */
export function reenterWords(auth: AuthMethod | null | undefined): string {
  return `Re-enter ${secretNoun(auth)}`;
}

/**
 * The fix for a credential, by whether one is stored: *Enter token* where none
 * is, so nothing claims there was one to re-enter; else {@link reenterWords}.
 */
export function credentialFix(auth: AuthMethod | null | undefined, state: CredentialHealth["state"] | undefined): string {
  return state === "missing_secret" ? `Enter ${secretNoun(auth)}` : reenterWords(auth);
}

/** One row of *Sync runs*. */
export interface RunRow {
  id: number;
  started: string;
  took: string;
  result: string;
  /** What the source said, behind *Details*, where the result is a sentence of knobas's own (#1478). */
  detail: string | null;
  tone: "ok" | "err" | "run";
}

/** *14:28* today, else *yesterday 14:28* or *2026-10-12 14:28* (`stampLabel`, #1986). */
export function startedWords(iso: string, now: Date = new Date()): string {
  return stampLabel(iso, now, true) || "—";
}

/**
 * A watched run's line (#1384), the reading on a source's page (once the first-run wizard's too):
 * *120 of 300 repositories · 1,240 items · 1m 23s*, without the walk until the
 * run reports one and without the total when the adapter has none.
 */
export function runProgressWords(items: number, elapsedMs: number, walk: Walk | null): string {
  const parts = [`${items.toLocaleString("en-GB")} items`, secondsLabel(Math.round(elapsedMs / 1000))];
  if (walk !== null) {
    const of = walk.of === undefined ? "" : ` of ${walk.of.toLocaleString("en-GB")}`;
    parts.unshift(`${walk.walked.toLocaleString("en-GB")}${of} ${walk.unit}`.trimEnd());
  }
  return parts.join(" · ");
}

/** Why a run happened, where it says more than *updated*. */
const TRIGGER_NOTE: Partial<Record<SyncRunRow["trigger"], string>> = {
  first_run: ", first sync",
  backfill: ", backfill",
};

/**
 * One row of *Sync runs*, for the source it ran on. A refused run names the
 * source's credential (#1405). An unreachable run says the source did not
 * answer, and keeps the transport error (the HTTP client's message with the
 * whole request URL) as its detail rather than its sentence (#1478).
 */
export function runRow(
  run: SyncRunRow,
  source: Pick<SourceSummary, "id" | "display_name" | "auth_kind">,
  now: Date = new Date(),
): RunRow {
  const started = startedWords(run.started_at, now);
  const row = { id: run.id, started, detail: null };
  if (run.finished_at === null || run.outcome === null) {
    return { ...row, took: "—", result: "Running…", tone: "run" };
  }
  const took = secondsLabel(Math.max(0, Math.round((new Date(run.finished_at).getTime() - new Date(run.started_at).getTime()) / 1000)));
  if (run.outcome === "unauthorized") {
    return { ...row, took, result: `${run.error ?? "401 Unauthorized"}. Re-enter the ${secretNoun(source.auth_kind)}.`, tone: "err" };
  }
  if (run.outcome === "unreachable") {
    const name = source.display_name || source.id;
    return { ...row, took, result: `${name} did not answer.`, detail: run.error, tone: "err" };
  }
  if (run.outcome !== "ok") {
    return { ...row, took, result: run.error ?? "Failed", tone: "err" };
  }
  const parts = [`${run.upserted.toLocaleString("en-GB")} updated`];
  if (run.deleted + run.swept > 0) parts.push(`${(run.deleted + run.swept).toLocaleString("en-GB")} removed`);
  return { ...row, took, result: parts.join(", ") + (TRIGGER_NOTE[run.trigger] ?? ""), tone: "ok" };
}

/**
 * The config property a source keeps its user in, by the convention every
 * adapter follows (`sources/new-source.ts`): `username`. Keyed on the name so
 * this page holds no table of adapters.
 */
export { IDENTITY_FIELD };

/** Whether an adapter's config schema declares the identity field. */
export function declaresUser(schema: unknown): boolean {
  if (typeof schema !== "object" || schema === null) return false;
  const properties = (schema as { properties?: unknown }).properties;
  return typeof properties === "object" && properties !== null && IDENTITY_FIELD in properties;
}

/** The user stored in a source's config, or `""`. */
export function userOf(config: unknown): string {
  if (typeof config !== "object" || config === null) return "";
  const value = (config as Record<string, unknown>)[IDENTITY_FIELD];
  return typeof value === "string" ? value : "";
}
