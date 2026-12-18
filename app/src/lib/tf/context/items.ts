/**
 * What a right-click's menu offers (2026-11-16, `docs/decisions/2026-11-16-right-click-menus.md`): one table, per
 * thing, of items that are each something the app already does. Pure: the menu draws what this answers and carries
 * out each item's {@link Act} in one place (`TfContextMenu.svelte`'s `carry`), so the table is read and tested without
 * a DOM.
 *
 * The rules, Fable's (xhigh) rulings on Björn's question:
 * - The order is the same on every kind: *Open*, its pages, what it does, *Link to ⟨job⟩*; a rule; *Open in ⟨default
 *   application⟩*, *Open in… ▸*, *Open in ⟨source⟩*; a rule; the copies. *Open* is first, so the release of the press
 *   that opened the menu never lands on a write.
 * - The launcher sheet's actions (`sheet.ts`) are the kinds' own, by the same ids and labels, one-press ones only: a
 *   flow (*Merge…*, *Create pull request…*, *Add to a set…*) stays in the launcher, and so do *Approve* and *Merge*,
 *   which others see and one press doesn't take back.
 * - Nothing here waits for a read: the menu opens in the frame it is asked for. What needs one (a page on the web, a
 *   checkout, a title) is read when the menu opens, and an item names the read in its {@link Text}; the count and
 *   the order of the rows never depend on a read, only a label may (*Clone* in the default application's slot).
 */
import { sheetActions, type SheetAction, type SheetContext } from "../../launcher/sheet";
import type { CheckoutSettings, CheckoutView, EntityDetail } from "../../ipc/entity";
import type { WriteOpPayload } from "../../ipc/sources";
import { keyOf } from "../../time/format";
import { diffHash, shaOfCommit, WORKING_TREE } from "../diff/address";
import { appPageHash } from "../openin/app-page";
import { commandFor, joinInside, menuOrder, objectMenu, repoName } from "../openin/openin";
import { compareHash, fileHash, folderRenderHash, lineHash, renderedHash, repoHash } from "../repo/repo";
import { tabHash } from "../builds/pipeline";
import { runTabHash } from "../builds/run";
import { counted, thousands } from "../counted";
import type { ItemMarked, ScopeMarks, Thing } from "./thing";
import type { OneOff } from "../../ipc/oneoff";
import { takesCommit, takesFile, takesFolder, takesMadeFile, takesMadeFolder, takesRepository } from "../../render/oneoff";
import { commandPageHash } from "../settings/command-page";
import { stateWord } from "../state-word";
import type { NamedPipeline } from "../../ipc/app";
import { FILTER_PAST, openWithRows, type Opens } from "../../render/open-with";

/** A value an item copies or opens: given, or read when the menu opened. */
export type Text =
  | string
  /** The item's page at its source (`entity_head`'s `web_url`). */
  | { read: "web" }
  /** The item's title (`entity_head`'s row). */
  | { read: "title" }
  /** A ticket's key and title, as the job card copies them. */
  | { read: "key-title" }
  /** A path inside the checkout on this disk. */
  | { read: "full-path"; path: string }
  /** A code object's page on the forge (`object_page`), read with the repository's default branch. */
  | { read: "forge" };

/** Where an application runs: a repository's (or branch's) checkout, or a folder, a file or a commit of it. */
export type CodeAt =
  | { kind: "repository" }
  | { kind: "folder"; path: string }
  | { kind: "file"; path: string; line: number | null; lines?: [number, number] | null }
  | { kind: "commit"; sha: string }
  /** A file or folder of a generated folder (ADR-0046), `path` from its top: a command runs on the folder knobas kept. */
  | { kind: "made"; renderer: string; folder: string; path: string; dir: boolean; line: number | null; lines?: [number, number] | null };

/** What choosing an item does. `TfContextMenu`'s `carry` is the one reader. */
export type Act =
  | { do: "go"; hash: string }
  /** *Render with ⟨name⟩* on a folder (ux26): the folder's pick is kept, then the address. */
  | { do: "render-with"; hash: string; repoId: string; folder: string; renderer: string }
  | { do: "copy"; text: Text; said: string }
  /** The document's own copy of the selection, so a page's `copy` handler still shapes what lands. */
  | { do: "copy-selection" }
  | { do: "search"; text: string }
  /** *Search in repository* (ADR-0062): the repository's Files tab, *Text* filled with the words. */
  | { do: "search-repo"; repoId: string; text: string }
  /** The browser, on purpose: an item named *Open in browser*. */
  | { do: "browser"; url: Text }
  /** *Open in ⟨source⟩*: its site inside knobas when the source's pages open there (ADR-0050), else the browser. */
  | { do: "web"; url: Text; source: string }
  /** A web address of a source knobas mirrors: what it names, opened in the app, resolved when chosen. */
  | { do: "in-knobas"; url: string }
  | { do: "timer"; entityId: string }
  | { do: "link"; entityId: string }
  | { do: "write"; payload: WriteOpPayload; said: string; sourceId: string | null; where?: { label: string; hash: string } }
  | { do: "ack"; monitorId: string; own?: () => void }
  /** The Inbox page's own writes on a line (`inbox.svelte.ts`). */
  | { do: "inbox"; op: "ack" | "done"; key: string; title: string }
  /** Run application `app` (by id) on `at` of the checkout of `entityId`; `folderOnly` is an application with no file command, which opens the file's folder. */
  | { do: "app"; entityId: string; app: string; name: string; at: CodeAt }
  | { do: "clone"; repoId: string }
  /** Make a Docs space or page Docs' home (`title` what it is called), or with `id` `null` go back to Docs' own page. */
  | { do: "docs-home"; kind: "space" | "page"; id: string | null; title: Text }
  /** Hide a Docs space from Docs' browsing, or show it again. */
  | { do: "docs-hide"; id: string; name: string; hidden: boolean }
  /** Mark one run read or unread (ux18). */
  | { do: "run-read"; id: string; read: boolean }
  /** *Mark all as read* on a pipeline linked outside the Builds rail (ux18, #2575): every unread run of it. */
  | { do: "pipeline-read"; id: string }
  /**
   * *Mark N runs as read* (#2527, #2543): every red and blue run of `pipelines` by the backend, what the pages hold of
   * them drawn read at once (#2630), with *Undo* on the toast.
   */
  | { do: "runs-read"; pipelines: readonly string[] }
  /** *Move to ▸ ⟨status⟩* on a ticket (ADR-0054): the page offering moves makes it. */
  | { do: "move"; entityId: string; status: string }
  /** *Assign to…* on a ticket (ADR-0054, section 26): the page offering field edits opens its people picker at the card. */
  | { do: "assign"; entityId: string }
  /** *Priority ▸ ⟨name⟩* on a ticket: the page offering field edits queues it. */
  | { do: "priority"; entityId: string; value: string; label: string }
  /** A page's own deed for a thing it drew (a document view's value): run where the page handed it. */
  | { do: "run"; run: () => void }
  /** A command of Settings › Commands run on where the menu was opened (ADR-0060): the dialog opens with it. */
  | { do: "oneoff"; entityId: string; command: string; at: CodeAt }
  /**
   * Run application `app` (by id, `null` the default) on a generated folder's file or folder (ADR-0046): the kept folder
   * the page holds when it is chosen (ADR-0060 amended 2026-11-25).
   */
  | { do: "made-app"; repoId: string; renderer: string; folder: string; rel: string; dir: boolean; line: number | null; app: string | null; name: string };

export interface Item {
  id: string;
  label: string;
  /** What a copy will copy, drawn on the right in the code face; `null` for none. */
  hint?: string | null;
  act?: Act;
  /** Why it can't be chosen now; `null` or absent where it can. */
  disabled?: string | null;
  /** *Open in… ▸*: its second level. */
  sub?: Entry[];
  /** Its second level has a filter at its top, which narrows the rows by name as typed (#2983). */
  filter?: boolean;
}

export type Entry = Item | { rule: true };

/** What the menu knows when it opens and learns while it is open. */
export interface MenuFacts {
  /** `entity_head` of the thing (or of a code thing's repository), once answered. */
  head?: EntityDetail | null;
  /** The checkout of a code thing's repository, once answered; `undefined` while it reads. */
  checkout?: CheckoutView | null;
}

export interface MenuContext {
  /** The chosen job, *Link to ⟨job⟩*'s other end. */
  job: { entityId: string; label: string } | null;
  /** Whether the shell takes *Start timer*. */
  canTime: boolean;
  /** Settings › Open in…'s applications, `null` until read. */
  apps: CheckoutSettings | null;
  /** A source's display name by its id, for *Open in ⟨source⟩*; absent, *Open in browser*. */
  sourceName: (sourceId: string) => string | null;
  /** Whether a web address is on a source knobas mirrors (its base URL). */
  mirrored: (url: string) => boolean;
  /** Whether a source's pages open inside knobas (ADR-0050): *Open in browser* then follows *Open in ⟨source⟩*. */
  opensInside?: (sourceId: string) => boolean;
  /** The page's own thing: drawn without *Open*, since that is where the reader stands. */
  own?: boolean;
  /** The folder renderers that take a folder of a repository (ADR-0044), in the person's order; absent, none. */
  renders?: (repoId: string, path: string) => readonly { id: string; name: string; output?: string }[];
  /** Where Docs opens and the spaces it hides (`docs-choices.svelte.ts`); absent, no Docs item is offered. */
  docs?: { isHome(kind: "space" | "page", id: string): boolean; hidden: ReadonlySet<string> };
  /** Whether a failed run is marked read (`runs-read.svelte.ts`, ux18); absent, no mark is offered. */
  runs?: { isRead(runId: string): boolean };
  /** The repository the selected words are code of (`repoOfSelection`): *Search in repository* is offered for it. */
  searchRepo?: string | null;
  /** Whether a repository is known to be cloned here (ux26): a commit offers *Compare with working tree* only then. */
  checkout?: (repoId: string) => boolean;
  /**
   * Where a ticket can go, from the page that draws it (ADR-0054, `moves.svelte.ts`'s `MoveProvider`): *Move to ▸*.
   * Absent, or `null` for a ticket the page does not hold, the item is left out, so every other ticket menu is as it was.
   */
  moves?: (entityId: string) => MoveOffer | null;
  /** Settings › Commands' commands, in the person's order (ADR-0060); absent or `null`, no Run group. */
  commands?: readonly OneOff[] | null;
  /** The generated folder a page keeps now for a renderer and a folder (ADR-0046): where *Copy full path* points. */
  made?: (repoId: string, renderer: string, folder: string) => { dir: string } | null;
  /** A ticket's fields a card edits (section 26, `card-fields.svelte.ts`): *Assign to…* and *Priority ▸*; absent or `null`, left out. */
  fields?: (entityId: string) => FieldOffer | null;
  /**
   * The saved pipelines *Open with ›* lists, last used first (`open-with.ts`, #2983), and what keeps a pick as the last
   * used; absent, it lists the fixed steps only.
   */
  openWith?: { saved: readonly NamedPipeline[]; use: (id: string) => void };
}

/**
 * *Open with ›* for each part (#2983): `Open with` where there is one, `Open ⟨what⟩ with` where there are several. Its
 * rows are `open-with.ts`' with a filter past {@link FILTER_PAST}; a saved pipeline picked is kept as the last used.
 */
export function openWithItems(opens: readonly Opens[], ctx: MenuContext): Item[] {
  const rows = openWithRows(ctx.openWith?.saved ?? []);
  const filter = rows.filter((row) => !("rule" in row)).length > FILTER_PAST;
  return opens.map((part, index) => ({
    id: opens.length === 1 ? "open-with" : `open-with-${index}`,
    label: opens.length === 1 ? "Open with" : `Open ${part.what} with`,
    filter,
    sub: rows.map((row): Entry => {
      if ("rule" in row) return RULE;
      const how = row.how;
      const run = () => {
        if (how !== null && "named" in how) ctx.openWith?.use(how.named.id);
        part.open(how);
      };
      return { id: row.id, label: row.label, act: { do: "run", run } };
    }),
  }));
}

/** What a card's menu offers of its fields (`card-fields.svelte.ts`): each `null` where the source does not list it. */
export interface FieldOffer {
  /** *Assign to…*, disabled with the source's or the credential's reason. */
  assign: { disabled: string | null } | null;
  /** *Priority ▸*: the source's priorities, the ticket's own marked, or what is still asked. */
  priority: { options: { value: string; label: string }[]; current: string | null; asking: string | null; disabled: string | null } | null;
}

/** *Assign to…* and *Priority ▸* on a ticket. */
export function fieldItems(entityId: string, offer: FieldOffer | null): Item[] {
  if (offer === null) return [];
  const items: Item[] = [];
  if (offer.assign !== null) items.push({ id: "assign", label: "Assign to…", act: { do: "assign", entityId }, disabled: offer.assign.disabled });
  const priority = offer.priority;
  if (priority !== null) {
    if (priority.disabled !== null) items.push({ id: "priority", label: "Priority", disabled: priority.disabled });
    else {
      const sub: Entry[] = [];
      if (priority.asking !== null) sub.push({ id: "priority-asking", label: priority.asking, disabled: priority.asking });
      for (const one of priority.options) {
        const own = one.value === priority.current;
        sub.push({ id: `priority:${one.value}`, label: one.label, act: { do: "priority", entityId, value: one.value, label: one.label }, disabled: own ? `It is ${one.label} now.` : null });
      }
      items.push({ id: "priority", label: "Priority", sub });
    }
  }
  return items;
}

/** What *Move to ▸* offers on a ticket (`moves.svelte.ts`). */
export interface MoveOffer {
  statuses: string[];
  asking: string | null;
  unsure: string | null;
  disabled: string | null;
}

/** *Move to ▸* on a ticket: the statuses it can reach, the current one left out; disabled with the reason where it cannot move. */
export function moveItem(entityId: string, offer: MoveOffer | null): Item[] {
  if (offer === null) return [];
  if (offer.disabled !== null) return [{ id: "move", label: "Move to", disabled: offer.disabled }];
  const sub: Entry[] = [];
  if (offer.asking !== null) sub.push({ id: "move-asking", label: offer.asking, disabled: offer.asking });
  if (offer.unsure !== null) sub.push({ id: "move-unsure", label: offer.unsure, disabled: offer.unsure });
  // The status in the board's words (a forge's `closed` reads *Closed*, as its column does); the act carries the source's own.
  for (const status of offer.statuses) sub.push({ id: `move:${status}`, label: stateWord(status), act: { do: "move", entityId, status } });
  return [{ id: "move", label: "Move to", sub }];
}

const RULE: Entry = { rule: true };

/** The source an entity id names: what comes before its first `:`. */
export function sourceOf(entityId: string): string {
  const at = entityId.indexOf(":");
  return at < 0 ? "" : entityId.slice(0, at);
}


/** The words of a selection worth searching for: one line, 80 characters or fewer. */
export function searchable(text: string): boolean {
  return text.length <= 80 && !/[\r\n]/.test(text);
}

/**
 * The menu for `thing` (or none) and the words selected where the press was (or none), in the order it is drawn. `opens`
 * are an area's parts (`opensArea`): their *Open with ›* follows the thing's first group, and a `value` thing's own
 * parts win over them unless text is selected at the press (a selection wins, #3021).
 */
export function menuFor(thing: Thing | null, selection: string | null, ctx: MenuContext, facts: MenuFacts = {}, opens: readonly Opens[] = []): Entry[] {
  const pickArea = selection !== null && opens.length > 0 && thing?.kind === "value";
  const mine = thing === null ? [] : thingEntries(pickArea ? { ...thing, opens } : thing, ctx, facts);
  const area = opens.length === 0 || thing?.kind === "value" ? [] : openWithItems(opens, ctx);
  const cut = mine.findIndex((entry) => "rule" in entry);
  const own = area.length === 0 ? mine : mine.length === 0 ? area : cut === -1 ? [...mine, RULE, ...area] : [...mine.slice(0, cut), RULE, ...area, ...mine.slice(cut)];
  if (selection === null) return own;
  const words: Entry[] = [{ id: "copy-sel", label: "Copy", act: { do: "copy-selection" } }];
  if (searchable(selection)) {
    const shown = selection.length > 24 ? `${selection.slice(0, 23)}…` : selection;
    words.push({ id: "search-sel", label: `Search knobas for “${shown}”`, act: { do: "search", text: selection } });
    if (ctx.searchRepo) words.push({ id: "search-repo", label: "Search in repository", act: { do: "search-repo", repoId: ctx.searchRepo, text: selection } });
  }
  return own.length === 0 ? words : [...words, RULE, ...own];
}

/** The kinds the launcher's table names a thing by. */
const SHEET_KIND: Partial<Record<Thing["kind"], string>> = {
  ticket: "ticket",
  pr: "pr",
  repo: "repo",
  pipeline: "pipeline",
  monitor: "monitor",
  page: "page",
  branch: "branch",
  asset: "asset",
};

/** The sheet's one-press actions the menu takes (`sheet.ts`), by id: the kind's own, and the pair with the job. */
const FROM_SHEET = new Set(["work", "timer", "diff", "talk", "prs", "branches", "run", "link"]);

/**
 * The sheet's actions for an entity, as the menu takes them, with `extras` (the menu's own pages for the kind) after
 * the kind's own and before *Link to ⟨job⟩*, which ends the group on every kind.
 */
function fromSheet(kind: string, id: string, title: string, ctx: MenuContext, extras: Item[] = []): Entry[] {
  const sheet: SheetContext = { job: ctx.job, canTime: ctx.canTime, apps: [], favourites: new Set() };
  const actions = sheetActions({ kind: "entity", entityId: id, entityKind: kind, title, sourceId: sourceOf(id), path: null }, sheet);
  const items = actions.filter((action) => FROM_SHEET.has(action.id)).flatMap((action) => sheetItem(action, id));
  const link = items.filter((item) => item.id === "link");
  return [...items.filter((item) => item.id !== "link"), ...extras, ...link];
}

function sheetItem(action: SheetAction, id: string): Item[] {
  const does = action.does;
  switch (does.kind) {
    case "go":
      return [{ id: action.id, label: action.label, act: { do: "go", hash: does.hash } }];
    case "timer":
      return [{ id: action.id, label: action.label, act: { do: "timer", entityId: id } }];
    case "link":
      return [{ id: action.id, label: action.label, act: { do: "link", entityId: id } }];
    case "write":
      return [{ id: action.id, label: action.label, act: { do: "write", payload: does.payload, said: does.said, sourceId: sourceOf(id), ...(does.where ? { where: does.where } : {}) } }];
    default:
      return [];
  }
}

/**
 * *Open in ⟨source⟩*: the source's name when it is known, else the browser. When the source's pages open inside knobas
 * (ADR-0050), *Open in browser* follows it, so the browser stays one press away; with them off both would do the same.
 */
function inSource(id: string, ctx: MenuContext): Item[] {
  const source = sourceOf(id);
  const name = ctx.sourceName(source);
  if (!name) return [{ id: "web", label: "Open in browser", act: { do: "browser", url: { read: "web" } } }];
  const web: Item = { id: "web", label: `Open in ${name}`, act: { do: "web", url: { read: "web" }, source } };
  return ctx.opensInside?.(source) === true ? [web, { id: "web-browser", label: "Open in browser", act: { do: "browser", url: { read: "web" } } }] : [web];
}

/**
 * A file's, a folder's or a line's page on its repository's code host: *Open in ⟨source⟩* where the source is known,
 * as `inSource` names an item's (the build-header pass, 2026-11-20: it said *Open in browser* while the source was known).
 */
function inForge(repoId: string, ctx: MenuContext): Item[] {
  const source = sourceOf(repoId);
  const name = ctx.sourceName(source);
  if (!name) return [{ id: "forge", label: "Open in browser", act: { do: "browser", url: { read: "forge" } } }];
  // Its site inside knobas when the source's pages open there (ADR-0050), with the browser one press away after it.
  const web: Item = { id: "forge", label: `Open in ${name}`, act: { do: "web", url: { read: "forge" }, source } };
  return ctx.opensInside?.(source) === true ? [web, { id: "forge-browser", label: "Open in browser", act: { do: "browser", url: { read: "forge" } } }] : [web];
}

/** The copy of the item's page at its source. */
function copyLink(): Item {
  return { id: "copy-link", label: "Copy link", act: { do: "copy", text: { read: "web" }, said: "Copied the link" } };
}

/** The menu's lines between *Open* and the copies, with the rules: empty groups leave no rule. */
function grouped(...groups: Entry[][]): Entry[] {
  const out: Entry[] = [];
  for (const group of groups) {
    if (group.length === 0) continue;
    if (out.length > 0) out.push(RULE);
    out.push(...group);
  }
  return out;
}

/** *Mark 88 as read* on a scope of an adapter page's rail (#3020), its number the row's own; nothing at none. */
function readScope(marks: ScopeMarks | null): Item[] {
  return marks === null || marks.count === 0 ? [] : [{ id: "read-scope", label: `Mark ${thousands(marks.count)} as read`, act: { do: "run", run: () => marks.mark() } }];
}

/** *Mark as read* or *Mark as unread* on an item of an adapter page's list (#3020); nothing on one that can't be read. */
function readItem(marked: ItemMarked | undefined): Item[] {
  return marked === undefined ? [] : [{ id: marked.read ? "unread" : "read", label: marked.read ? "Mark as unread" : "Mark as read", act: { do: "run", run: () => marked.toggle() } }];
}

/** *Mark 3 runs as read*, *Mark 1 run as read*: N the red and blue of `pipelines`; nothing at none (#2527, #2543, #2575). */
function readRuns(unread: number, pipelines: readonly string[]): Item[] {
  return unread === 0 ? [] : [{ id: "read-runs", label: `Mark ${counted(unread, "run", "runs")} as read`, act: { do: "runs-read", pipelines } }];
}

function open(hash: string, ctx: MenuContext): Item[] {
  return ctx.own ? [] : [{ id: "open", label: "Open", act: { do: "go", hash } }];
}

/**
 * *Open Docs here* on a Docs space or page (PR #2479, 2026-11-17): it becomes Docs' home, where the Docs entry and the
 * launcher's Docs row go; on Docs' home it reads *Stop opening Docs here*, which goes back to Docs' own page.
 */
function docsHome(kind: "space" | "page", id: string, title: Text, ctx: MenuContext): Item[] {
  if (ctx.docs === undefined) return [];
  return ctx.docs.isHome(kind, id)
    ? [{ id: "docs-home", label: "Stop opening Docs here", act: { do: "docs-home", kind, id: null, title } }]
    : [{ id: "docs-home", label: "Open Docs here", act: { do: "docs-home", kind, id, title } }];
}

function thingEntries(thing: Thing, ctx: MenuContext, facts: MenuFacts): Entry[] {
  const title = facts.head?.row.title ?? "";
  switch (thing.kind) {
    case "ticket": {
      const key = keyOf(thing.id);
      return grouped(
        [...open(thing.hash, ctx), ...fromSheet("ticket", thing.id, title, ctx, [...moveItem(thing.id, ctx.moves?.(thing.id) ?? null), ...fieldItems(thing.id, ctx.fields?.(thing.id) ?? null)])],
        inSource(thing.id, ctx),
        [
          { id: "copy-key", label: "Copy key", hint: key, act: { do: "copy", text: key, said: `Copied ${key}` } },
          { id: "copy-key-title", label: "Copy key and title", act: { do: "copy", text: { read: "key-title" }, said: `Copied ${key} and its title` } },
          copyLink(),
        ],
      );
    }
    case "pr":
      return grouped(
        [...open(thing.hash, ctx), ...fromSheet("pr", thing.id, title, ctx)],
        inSource(thing.id, ctx),
        [{ id: "copy-title", label: "Copy title", act: { do: "copy", text: { read: "title" }, said: "Copied the title" } }, copyLink()],
      );
    case "repo": {
      const name = keyOf(thing.id);
      return grouped(
        [...open(thing.hash, ctx), ...fromSheet("repo", thing.id, title, ctx, [{ id: "commits", label: "Commits", act: { do: "go", hash: repoHash(thing.id, "commits") } }])],
        [...openIn(thing.id, thing.id, { kind: "repository" }, ctx, facts), ...inSource(thing.id, ctx)],
        runIn(thing.id, { kind: "repository" }, ctx, facts),
        [
          { id: "copy-name", label: "Copy name", hint: name, act: { do: "copy", text: name, said: `Copied ${name}` } },
          fullPath("", facts),
          copyLink(),
        ],
      );
    }
    case "branch":
      return grouped(
        [...open(thing.hash, ctx), ...fromSheet("branch", thing.id, title, ctx)],
        [...openIn(thing.id, null, { kind: "repository" }, ctx, facts), ...inSource(thing.id, ctx)],
        [{ id: "copy-name", label: "Copy name", act: { do: "copy", text: { read: "title" }, said: "Copied the branch name" } }, copyLink()],
      );
    case "branch-name":
      return grouped(
        [
          { id: "compare", label: "Compare", act: { do: "go", hash: repoHash(thing.repoId, "compare", encodeURIComponent(thing.name)) } },
          { id: "compare-working", label: "Compare with working tree", act: { do: "go", hash: compareHash(thing.repoId, WORKING_TREE, thing.name) } },
          { id: "builds", label: "Builds", act: { do: "go", hash: repoHash(thing.repoId, "builds", encodeURIComponent(thing.name)) } },
        ],
        [{ id: "copy-name", label: "Copy name", hint: thing.name, act: { do: "copy", text: thing.name, said: `Copied ${thing.name}` } }],
      );
    case "commit": {
      const sha = shaOfCommit(thing.id);
      const copies: Item[] = sha
        ? [
            { id: "copy-sha", label: "Copy hash", hint: sha.slice(0, 12), act: { do: "copy", text: sha, said: `Copied ${sha.slice(0, 7)}` } },
            { id: "copy-short", label: "Copy short hash", hint: sha.slice(0, 7), act: { do: "copy", text: sha.slice(0, 7), said: `Copied ${sha.slice(0, 7)}` } },
          ]
        : [];
      const code = thing.repoId !== null && sha !== null ? openIn(thing.repoId, thing.repoId, { kind: "commit", sha }, ctx, facts) : [];
      // The working tree against this commit (ux26), where the repository is known to be cloned here.
      const working: Item[] =
        thing.repoId !== null && sha !== null && ctx.checkout?.(thing.repoId) === true
          ? [{ id: "compare-working", label: "Compare with working tree", act: { do: "go", hash: diffHash(thing.repoId, sha, WORKING_TREE) } }]
          : [];
      const runs = thing.repoId !== null && sha !== null ? runIn(thing.repoId, { kind: "commit", sha }, ctx, facts) : [];
      return grouped([...open(thing.hash, ctx), ...working], [...code, ...inSource(thing.id, ctx)], runs, [...copies, copyLink()]);
    }
    case "run":
      return grouped(
        [
          ...open(thing.hash, ctx),
          ...(thing.pipelineId === null
            ? []
            : [
                // Its pipeline's page (Builds' *Recent*, 2026-11-25): a row there names the pipeline without linking it.
                { id: "pipeline", label: "Open pipeline", act: { do: "go", hash: tabHash(thing.pipelineId, "runs") } } satisfies Item,
                { id: "log", label: "Log", act: { do: "go", hash: runTabHash(thing.pipelineId, thing.id, "log") } } satisfies Item,
                { id: "tests", label: "Tests", act: { do: "go", hash: runTabHash(thing.pipelineId, thing.id, "tests") } } satisfies Item,
              ]),
          {
            id: "rerun",
            label: "Re-run",
            act: {
              do: "write",
              payload: { RerunBuild: { entity: thing.id } },
              said: "re-run this run",
              sourceId: sourceOf(thing.id),
              ...(thing.pipelineId === null ? {} : { where: { label: "Show in runs", hash: tabHash(thing.pipelineId, "runs") } }),
            },
          },
          // A finished failed run can be marked; any other is read by its nature and offers neither (ux18).
          ...(thing.failed === true && ctx.runs !== undefined
            ? [
                ctx.runs.isRead(thing.id)
                  ? ({ id: "unread", label: "Mark as unread", act: { do: "run-read", id: thing.id, read: false } } satisfies Item)
                  : ({ id: "read", label: "Mark as read", act: { do: "run-read", id: thing.id, read: true } } satisfies Item),
              ]
            : []),
        ],
        inSource(thing.id, ctx),
        [copyLink()],
      );
    case "pipeline":
      return grouped(
        [
          ...open(thing.hash, ctx),
          ...fromSheet("pipeline", thing.id, title, ctx),
          // Every failed run of it, older ones too (ux18): counted on the Builds rail (#2527, #2543), *Mark all* elsewhere.
          // Both with *Undo* on the toast.
          ...(ctx.runs === undefined
            ? []
            : thing.unread !== undefined
              ? readRuns(thing.unread, [thing.id])
              : [{ id: "read-all", label: "Mark all as read", act: { do: "pipeline-read", id: thing.id } } satisfies Item]),
        ],
        inSource(thing.id, ctx),
        [{ id: "copy-name", label: "Copy name", act: { do: "copy", text: { read: "title" }, said: "Copied the name" } }, copyLink()],
      );
    case "monitor":
    case "page":
    case "asset":
    case "set":
    case "note":
    case "item": {
      const sheetKind = SHEET_KIND[thing.kind];
      const own = sheetKind === undefined ? [] : fromSheet(sheetKind, thing.id, title, ctx);
      const ack: Item[] = thing.kind === "monitor" && thing.alerting === true ? [{ id: "ack", label: "Acknowledge", act: { do: "ack", monitorId: thing.id, ...(thing.ack ? { own: thing.ack } : {}) } }] : [];
      const web = thing.kind === "set" || thing.kind === "note" ? [] : inSource(thing.id, ctx);
      const copies: Item[] = [
        { id: "copy-title", label: thing.kind === "page" || thing.kind === "note" ? "Copy title" : "Copy name", act: { do: "copy", text: { read: "title" }, said: "Copied" } },
        ...(web.length > 0 ? [copyLink()] : []),
      ];
      const home = thing.kind === "page" ? docsHome("page", thing.id, { read: "title" }, ctx) : [];
      return grouped([...open(thing.hash, ctx), ...own, ...ack, ...home, ...("marked" in thing ? readItem(thing.marked) : [])], web, copies);
    }
    case "space": {
      const hidden = ctx.docs?.hidden.has(thing.id) ?? false;
      return grouped(
        [
          ...open(thing.hash, ctx),
          ...docsHome("space", thing.id, thing.name, ctx),
          ...(ctx.docs === undefined
            ? []
            : [{ id: "docs-hide", label: hidden ? "Unhide" : "Hide from Docs", act: { do: "docs-hide", id: thing.id, name: thing.name, hidden: !hidden } } satisfies Item]),
        ],
        [{ id: "copy-name", label: "Copy name", act: { do: "copy", text: thing.name, said: "Copied the name" } }],
      );
    }
    case "value": {
      const does = thing.does;
      const line: Thing = { kind: "line", repoId: thing.repoId, path: thing.path, line: thing.line };
      const lineRows = thingEntries(line, ctx, facts).filter((entry) => thing.link || !("id" in entry) || (entry.id !== "copy-link" && entry.id !== "copy-path"));
      return grouped(
        [{ id: "look", label: "Look at this value", hint: "Space", act: { do: "run", run: () => does.look() } }],
        openWithItems(thing.opens, ctx),
        [
          { id: "copy-xpath", label: "Copy XPath", act: { do: "run", run: () => does.copyXPath() } },
          { id: "like", label: "Query for elements like this", act: { do: "run", run: () => does.like() } },
        ],
        lineRows,
      );
    }
    case "file":
    case "folder":
    case "line": {
      const line = thing.kind === "line" ? thing.line : null;
      const lines = thing.kind === "line" ? (thing.lines ?? null) : null;
      const at: CodeAt = thing.kind === "folder" ? { kind: "folder", path: thing.path } : { kind: "file", path: thing.path, line, ...(lines ? { lines } : {}) };
      const hash = thing.kind === "folder" ? null : line === null ? fileHash(thing.repoId, thing.path) : lineHash(thing.repoId, thing.path, line);
      const pathLine = line === null ? thing.path : `${thing.path}:${line}`;
      return grouped(
        [
          ...(hash === null || ctx.own ? [] : [{ id: "open", label: "Open", act: { do: "go", hash } } satisfies Item]),
          ...(thing.kind === "folder" ? [] : [{ id: "history", label: "History", act: { do: "go", hash: repoHash(thing.repoId, "commits") } } satisfies Item]),
          // A folder a folder renderer takes: its drawing, by each that takes it (ADR-0044).
          ...(thing.kind === "folder"
            ? (ctx.renders?.(thing.repoId, thing.path) ?? []).map(
                (r): Item => ({ id: `render-${r.id}`, label: `Render with ${r.name}`, act: {
                    do: "render-with",
                    repoId: thing.repoId,
                    folder: thing.path,
                    renderer: r.id,
                    // A folder of files is browsed in the folder's place (ADR-0046); the rest are drawn in the file's.
                    hash: r.output === "folder" ? renderedHash(thing.repoId, r.id, thing.path) : folderRenderHash(thing.repoId, r.id, thing.path),
                  },
                }),
              )
            : []),
        ],
        [
          ...openIn(thing.repoId, thing.repoId, at, ctx, facts),
          ...inForge(thing.repoId, ctx),
        ],
        runIn(thing.repoId, at, ctx, facts),
        [
          {
            id: "copy-path",
            label: line === null ? "Copy path" : "Copy path and line",
            hint: pathLine,
            act: { do: "copy", text: pathLine, said: `Copied ${pathLine}` },
          },
          fullPath(thing.path, facts),
          {
            id: "copy-link",
            label: line === null ? "Copy link" : "Copy link to line",
            act: { do: "copy", text: { read: "forge" }, said: "Copied the link" },
          },
        ],
      );
    }
    case "made": {
      // A generated folder's file, line or folder (Fable, 2026-11-25): what acts on the folder knobas kept, nothing that
      // acts on the repository's file of its path (no History, Render with, page on the source, Clone or link).
      const kept = ctx.made?.(thing.repoId, thing.renderer, thing.folder) ?? null;
      const hash = thing.dir ? null : renderedHash(thing.repoId, thing.renderer, thing.folder, thing.rel, thing.line === null ? undefined : { line: thing.line });
      const pathLine = thing.line === null ? thing.rel : `${thing.rel}:${thing.line}`;
      const full = kept === null ? null : thing.rel === "" ? kept.dir : joinInside(kept.dir, thing.rel);
      return grouped(
        hash === null || ctx.own ? [] : [{ id: "open", label: "Open", act: { do: "go", hash } }],
        madeOpenIn(thing, ctx),
        runIn(thing.repoId, { kind: "made", renderer: thing.renderer, folder: thing.folder, path: thing.rel, dir: thing.dir, line: thing.line, ...(thing.lines ? { lines: thing.lines } : {}) }, ctx, facts),
        [
          ...(thing.rel === ""
            ? []
            : [{ id: "copy-path", label: thing.line === null ? "Copy path" : "Copy path and line", hint: pathLine, act: { do: "copy", text: pathLine, said: `Copied ${pathLine}` } } satisfies Item]),
          {
            id: "copy-full",
            label: "Copy full path",
            act: { do: "copy", text: full ?? "", said: "Copied the full path" },
            disabled: full === null ? "Not kept now: open it to have it made again" : null,
          },
        ],
      );
    }
    case "inbox": {
      // The Inbox page's buttons for the line, in its order (`rowActions`); *Snooze…* asks, so it stays on the row.
      const acts: Item[] = [];
      for (const op of thing.ops) {
        if (op === "rerun_build" && thing.entityId !== null) {
          acts.push({ id: "rerun", label: "Re-run", act: { do: "write", payload: { RerunBuild: { entity: thing.entityId } }, said: `re-run ${thing.title}`, sourceId: thing.sourceId } });
        } else if (op === "ack") {
          acts.push({ id: "ack", label: "Acknowledge", act: { do: "inbox", op: "ack", key: thing.key, title: thing.title } });
        } else if (op === "done") {
          acts.push({ id: "done", label: "Done", act: { do: "inbox", op: "done", key: thing.key, title: thing.title } });
        }
      }
      return grouped([...(thing.open === null ? [] : [{ id: "open", label: "Open", act: { do: "go", hash: thing.open } } satisfies Item]), ...acts]);
    }
    case "pipeline-folder":
      return grouped(ctx.runs === undefined ? [] : readRuns(thing.unread, thing.pipelines), [
        { id: "copy-name", label: "Copy name", act: { do: "copy", text: thing.name, said: "Copied the name" } },
      ]);
    case "scope": {
      // A rail scope that is a parent (#2753): how long its finished items stay, set in the shell's dialog.
      const keep = thing.keep;
      return grouped([...readScope(thing.marks ?? null), ...(keep === null ? [] : [{ id: "keep", label: "Keep finished…", act: { do: "run", run: () => keep() } } satisfies Item])], [
        { id: "copy-name", label: "Copy name", act: { do: "copy", text: thing.label, said: "Copied the name" } },
      ]);
    }
    case "page-entry":
      return [...open(thing.hash, ctx), { id: "read-all", label: "Mark all as read", act: { do: "run", run: () => thing.mark() } }];
    case "test":
      return [{ id: "copy-name", label: "Copy name", hint: thing.name, act: { do: "copy", text: thing.name, said: "Copied the test's name" } }];
    case "web": {
      const knobas: Item[] = ctx.mirrored(thing.url) ? [{ id: "in-knobas", label: "Open in knobas", act: { do: "in-knobas", url: thing.url } }] : [];
      return grouped(
        [...knobas, { id: "browser", label: "Open in browser", act: { do: "browser", url: thing.url } }],
        [{ id: "copy-link", label: "Copy link address", act: { do: "copy", text: thing.url, said: "Copied the link" } }],
      );
    }
  }
}

/** *Copy full path*: the path inside the checkout on this disk; greyed once the read says there is none. */
function fullPath(path: string, facts: MenuFacts): Item {
  const none = facts.checkout !== undefined && (facts.checkout === null || facts.checkout.path === null);
  return {
    id: "copy-full",
    label: "Copy full path",
    act: { do: "copy", text: { read: "full-path", path }, said: "Copied the full path" },
    disabled: none ? "Not cloned on this machine" : null,
  };
}

/**
 * The code slot: *Open in ⟨default application⟩*, flat, and *Open in… ▸* with every application that opens `at`, then
 * *Add an application* and *Manage applications*, as every *Open in…* ends. Not cloned (the read said so): *Clone
 * ⟨repository⟩* in the default's slot, and *Open in…* greyed. `repoId` is the repository *Clone* and the application
 * page take; `null` for a branch, whose repository the backend finds.
 */
function openIn(entityId: string, repoId: string | null, at: CodeAt, ctx: MenuContext, facts: MenuFacts): Item[] {
  const apps = ctx.apps === null ? [] : at.kind === "commit" ? objectMenu(ctx.apps, "commit") : menuOrder(ctx.apps);
  const notCloned = facts.checkout !== undefined && (facts.checkout === null || facts.checkout.path === null);
  const name = repoId === null ? "" : repoName(keyOf(repoId));
  const run = (app: { id: string; name: string }): Act => ({ do: "app", entityId, app: app.id, name: app.name, at: { ...at } });
  const first = apps[0];
  const slot: Item =
    notCloned && repoId !== null
      ? { id: "clone", label: `Clone ${name}`, act: { do: "clone", repoId } }
      : first
        ? { id: "open-default", label: `Open in ${first.app.name}`, act: run(first.app), disabled: notCloned ? "Not cloned on this machine" : null }
        : { id: "open-default", label: "Open in an application", act: { do: "go", hash: appPageHash({ repo: repoId, ...tryObject(at) }) } };
  const sub: Entry[] = [
    ...apps.map(({ app, isDefault }) => ({ id: `app-${app.id}`, label: app.name, hint: isDefault ? "default" : null, act: run(app) }) satisfies Item),
    ...(apps.length > 0 ? [RULE] : []),
    { id: "add-app", label: "Add an application", act: { do: "go", hash: appPageHash({ repo: repoId, ...tryObject(at) }) } },
    { id: "manage-apps", label: "Manage applications", act: { do: "go", hash: "#/settings/checkouts" } },
  ];
  return [slot, { id: "open-in", label: "Open in…", sub, disabled: notCloned ? "Not cloned on this machine" : null }];
}

/**
 * *Open in ⟨default⟩* and *Open in… ▸* on a generated folder's file or folder (ADR-0046): the person's applications on
 * the folder knobas kept, as the generated folder's bar offers them, an application whose command needs `{url}` greyed.
 * Never *Clone* and never greyed for a repository not cloned: the kept folder is on this disk.
 */
function madeOpenIn(thing: Extract<Thing, { kind: "made" }>, ctx: MenuContext): Item[] {
  const apps = ctx.apps === null ? [] : menuOrder(ctx.apps);
  const file = thing.dir ? null : thing.rel;
  const run = (app: { id: string; name: string }): Act => ({ do: "made-app", repoId: thing.repoId, renderer: thing.renderer, folder: thing.folder, rel: thing.rel, dir: thing.dir, line: thing.line, app: app.id, name: app.name });
  const needsPage = (app: (typeof apps)[number]["app"]) => (commandFor(app, file).includes("{url}") ? `${app.name}'s command needs a page on the source, and a generated folder has none` : null);
  const first = apps[0];
  const slot: Item = first
    ? { id: "open-default", label: `Open in ${first.app.name}`, act: run(first.app), disabled: needsPage(first.app) }
    : { id: "open-default", label: "Open in an application", act: { do: "go", hash: appPageHash({ repo: thing.repoId }) } };
  const sub: Entry[] = [
    ...apps.map(({ app, isDefault }) => ({ id: `app-${app.id}`, label: app.name, hint: isDefault ? "default" : null, act: run(app), disabled: needsPage(app) }) satisfies Item),
    ...(apps.length > 0 ? [RULE] : []),
    { id: "add-app", label: "Add an application", act: { do: "go", hash: appPageHash({ repo: thing.repoId }) } },
    { id: "manage-apps", label: "Manage applications", act: { do: "go", hash: "#/settings/checkouts" } },
  ];
  return [slot, { id: "open-in", label: "Open in…", sub }];
}

/**
 * The Run group (ADR-0060, section 8), after the *Open in* group: *Run ⟨command⟩*, flat, the first command in the
 * person's order that takes the thing, and *Run… ▸* with every command that takes it, then *Add a command* and *Manage
 * commands*. With none that takes it, the flat row is *Run a command…* and goes to a new command's page. Two rows
 * whatever the read, greyed where the repository is not cloned here. No Run group until the commands were read.
 */
function runIn(repoId: string, at: CodeAt, ctx: MenuContext, facts: MenuFacts): Item[] {
  if (ctx.commands === null || ctx.commands === undefined) return [];
  const known = { repo: repoId, top: null };
  const takes = ctx.commands.filter((c) =>
    at.kind === "commit"
      ? takesCommit(c, known)
      : at.kind === "made"
        ? at.dir
          ? takesMadeFolder(c, at.path, null, known)
          : takesMadeFile(c, at.path, known)
        : at.kind === "file"
          ? takesFile(c, at.path, known)
          : at.kind === "folder"
            ? takesFolder(c, at.path, null, known) || (at.path === "" && takesRepository(c, known))
            : takesRepository(c, known) || takesFolder(c, "", null, known),
  );
  // A generated folder is run where knobas kept it: never greyed for a repository not cloned (Fable, 2026-11-25).
  const notCloned = at.kind !== "made" && facts.checkout !== undefined && (facts.checkout === null || facts.checkout.path === null);
  const off = notCloned ? "Not cloned on this machine" : null;
  const run = (c: OneOff): Act => ({ do: "oneoff", entityId: repoId, command: c.id, at: { ...at } });
  const add = commandPageHash({ repo: repoId, on: at.kind === "file" || at.kind === "folder" ? at.path : "" });
  if (at.kind === "commit" && takes.length === 0) return [];
  const first = takes[0];
  const slot: Item = first ? { id: "run-first", label: `Run ${first.name}`, act: run(first), disabled: off } : { id: "run-first", label: "Run a command…", act: { do: "go", hash: add } };
  const sub: Entry[] = [
    ...takes.map((c) => ({ id: `run-${c.id}`, label: c.name, hint: c.command, act: run(c) }) satisfies Item),
    ...(takes.length > 0 ? [RULE] : []),
    { id: "add-command", label: "Add a command", act: { do: "go", hash: add } },
    { id: "manage-commands", label: "Manage commands", act: { do: "go", hash: "#/settings/commands" } },
  ];
  return [slot, { id: "run-in", label: "Run…", hint: "X", sub, disabled: off }];
}

/** What the application page tries a new application on, from where the menu was opened. */
function tryObject(at: CodeAt): { kind: "file" | "commit"; value: string } | Record<string, never> {
  if (at.kind === "file") return { kind: "file", value: at.path };
  if (at.kind === "commit") return { kind: "commit", value: at.sha };
  return {};
}
