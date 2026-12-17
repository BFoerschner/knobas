/**
 * **A call tree block's logic** (#2982, `docs/adapters/pages.md` *Call tree*): items under the items that started them,
 * one of them the item the page shows (`here`). What the block keeps while the reader jumps from row to row is one
 * {@link TreeState}: the keys open, the branches read, and the row last `here`, and each answer is placed over it
 * ({@link placed}). Pure: the page keeps the state (`call-tree.svelte.ts`), the block draws {@link visible}.
 *
 * - **Opens on `here`.** The first answer opens the way from the top down to `here`, and `here` itself; every other row
 *   starts folded, sent or not.
 * - **The watch** (the same `here`) folds nothing and opens any row new on the way to `here`. **Another `here`** (a
 *   press on a chip, *Back*) keeps every fold and opens the rows above the new `here`, keeping `here`'s own fold where
 *   the tree held it before. An answer that shares **no key** with what is kept starts fresh.
 * - **A branch** is read when a row whose children were not sent (`unsent`) is opened: {@link toRead} names those open
 *   with nothing read yet. Rows the answer sends for a key stand over a branch read for it; a key it sends unsent keeps
 *   its read branch drawn. Read again, the last read stays drawn while the new one is out.
 */
import type { CallRow } from "../../ipc/entity";
import { collectDescendants } from "../tree-alt";

/** What a branch read of a row's children brought. */
export interface Branch {
  /** The rows last read; absent before a read brought any, and after one failed or read none. */
  readonly rows?: readonly CallRow[];
  /** The source reads no branch. */
  readonly none?: boolean;
  /** Why the last read failed. */
  readonly failed?: string;
  /** A read is out. */
  readonly reading: boolean;
}

/** What a branch read answered: its rows, that the source reads none, or why it failed. */
export type BranchAnswer = { rows: readonly CallRow[] } | { none: true } | { failed: string };

/** What a call tree keeps while the reader jumps in it. */
export interface TreeState {
  /** The keys of the rows open. */
  readonly open: ReadonlySet<string>;
  /** The branches read, by the key of the row they are the children of. */
  readonly branches: ReadonlyMap<string, Branch>;
  /** The key of the row `here` in the answer last placed; `null` before one. */
  readonly here: string | null;
  /** Every row of the answer last placed, at any depth, by its key. */
  readonly sent: ReadonlyMap<string, CallRow>;
  /** The answer last placed started the tree afresh: the block brings `here` into view once. */
  readonly fresh: boolean;
}

export const EMPTY_TREE: TreeState = { open: new Set(), branches: new Map(), here: null, sent: new Map(), fresh: false };

/** Every row of `rows`, at any depth, by its key. */
function rowsIn(rows: readonly CallRow[], into = new Map<string, CallRow>()): Map<string, CallRow> {
  for (const one of rows) {
    into.set(one.key, one);
    if (one.rows !== undefined) rowsIn(one.rows, into);
  }
  return into;
}

/** The keys from the top of `rows` down to the row keyed `key`, it last, through the rows sent; `null` where none is. */
export function wayTo(rows: readonly CallRow[], key: string): string[] | null {
  for (const one of rows) {
    if (one.key === key) return [key];
    const below = one.rows === undefined ? null : wayTo(one.rows, key);
    if (below !== null) return [one.key, ...below];
  }
  return null;
}

/** The keys from the top of `rows` down to the row whose chip leads to `path`, walking read branches too; `null` for none. */
export function wayToPath(rows: readonly CallRow[], state: TreeState, path: string): string[] | null {
  for (const one of rows) {
    if (one.chip?.path === path) return [one.key];
    const below = knownChildren(one, state);
    const found = below === undefined ? null : wayToPath(below, state, path);
    if (found !== null) return [one.key, ...found];
  }
  return null;
}

/**
 * `state` with `here` moved at once to the row whose chip leads to `path` (#3035), keeping every fold and opening any
 * folded ancestor on the way to it; `state` as it was where no row leads there.
 */
export function marked(rows: readonly CallRow[], state: TreeState, path: string): TreeState {
  const way = wayToPath(rows, state, path);
  if (way === null) return state;
  const here = way.at(-1)!;
  const ancestors = way.slice(0, -1);
  const allOpen = ancestors.every((key) => state.open.has(key));
  if (here === state.here && allOpen) return state;
  const open = allOpen ? state.open : new Set([...state.open, ...ancestors]);
  return { ...state, open, here, fresh: false };
}

/** The key of the row `here` in `rows`, at any depth; `null` for none. */
function hereIn(rows: readonly CallRow[]): string | null {
  for (const one of rows) {
    if (one.here === true) return one.key;
    const below = one.rows === undefined ? null : hereIn(one.rows);
    if (below !== null) return below;
  }
  return null;
}

/** Every key `state` keeps: of the answer last placed, and of every branch it read. */
function keptKeys(state: TreeState): Set<string> {
  const kept = new Set(state.sent.keys());
  for (const [key, branch] of state.branches) {
    kept.add(key);
    if (branch.rows !== undefined) for (const one of rowsIn(branch.rows).keys()) kept.add(one);
  }
  return kept;
}

/** `rows` with `here` dropped at every depth: a branch carried from an earlier address holds no row `here`. */
function withoutHere(rows: readonly CallRow[]): CallRow[] {
  return rows.map(({ here: _here, rows: below, ...rest }) => (below === undefined ? rest : { ...rest, rows: withoutHere(below) }));
}

/**
 * `state`'s branches, with the children the last answer sent of a row the next answer sends unsent, `next`, as that
 * row's branch read: the reader jumped from a row that sent them to one that does not, and they stand as they stood,
 * read again once the reader folds the row and opens it again. A branch already read stays.
 */
function carried(state: TreeState, next: ReadonlyMap<string, CallRow>): ReadonlyMap<string, Branch> {
  let branches: Map<string, Branch> | null = null;
  for (const [key, was] of state.sent) {
    if (was.rows === undefined || was.rows.length === 0 || next.get(key)?.unsent === undefined || state.branches.has(key)) continue;
    (branches ??= new Map(state.branches)).set(key, { rows: withoutHere(was.rows), reading: false });
  }
  return branches ?? state.branches;
}

/** `rows`, an answer of the address, placed over what `state` keeps. */
export function placed(state: TreeState, rows: readonly CallRow[]): TreeState {
  const sent = rowsIn(rows);
  const here = hereIn(rows);
  const way = here === null ? [] : (wayTo(rows, here) ?? []);
  const kept = keptKeys(state);
  if (![...sent.keys()].some((key) => kept.has(key))) {
    return { open: new Set(way), branches: new Map(), here, sent, fresh: true };
  }
  const branches = carried(state, sent);
  if (here === state.here) {
    const added = way.filter((key) => !kept.has(key));
    const open = added.length === 0 ? state.open : new Set([...state.open, ...added]);
    return { ...state, open, branches, sent, fresh: false };
  }
  const openWay = here !== null && kept.has(here) ? way.slice(0, -1) : way;
  return { ...state, open: new Set([...state.open, ...openWay]), branches, here, sent, fresh: false };
}

/** `state` with the row keyed `key` open (`open`) or folded. */
export function toggled(state: TreeState, key: string, open: boolean): TreeState {
  if (state.open.has(key) === open) return state;
  const next = new Set(state.open);
  if (open) next.add(key);
  else next.delete(key);
  return { ...state, open: next };
}

/** `state` with a read of the children of the row keyed `key` out: its last rows stay drawn until it lands. */
export function reading(state: TreeState, key: string): TreeState {
  const was = state.branches.get(key);
  const branches = new Map(state.branches);
  branches.set(key, was?.rows === undefined ? { reading: true } : { rows: was.rows, reading: true });
  return { ...state, branches };
}

/** `state` with the read of the children of the row keyed `key` landed. */
export function landed(state: TreeState, key: string, answer: BranchAnswer): TreeState {
  const branches = new Map(state.branches);
  branches.set(key, { ...answer, reading: false });
  return { ...state, branches };
}

/** One line of the tree as drawn: a row, or what stands in place of a row's children. */
export type Line =
  | {
      kind: "row";
      key: string;
      row: CallRow;
      /** Its level, the tops 0. */
      depth: number;
      /** The key of the row it is under; `null` for a top. */
      parent: string | null;
      /** How many siblings it has, itself counted, and its place among them from 1. */
      size: number;
      pos: number;
      open: boolean;
      /** It has children, or may have: sent, or unsent. */
      expandable: boolean;
      here: boolean;
    }
  /** Its children are being read: `count` where the source knows it. */
  | { kind: "reading"; parent: string; depth: number; count: number | null }
  /** The source reads no branch. */
  | { kind: "none"; parent: string; depth: number; count: number | null }
  /** The read failed. */
  | { kind: "failed"; parent: string; depth: number; error: string }
  /** The read brought none. */
  | { kind: "empty"; parent: string; depth: number };

/** The key a line is focused and walked by: a row's own, else its row's and its kind. */
export function lineKey(line: Line): string {
  return line.kind === "row" ? line.key : `${line.parent}\u001f${line.kind}`;
}

/** Whether `row` was sent with children. */
const sentChildren = (row: CallRow): boolean => row.rows !== undefined && row.rows.length > 0;

/** Whether `row` has children or may have: sent, or unsent, never a `line`. */
export const isExpandable = (row: CallRow): boolean => row.line === undefined && (sentChildren(row) || row.unsent !== undefined);

/** Whether `row`'s children are read as a branch: it says they were not sent, and none were. */
export const readsBranch = (row: CallRow): boolean => row.unsent !== undefined && !sentChildren(row);

/** The children of `row` held in `row.rows` or in a branch read that brought rows; `undefined` where none are held. */
const knownChildren = (row: CallRow, state: TreeState): readonly CallRow[] | undefined =>
  sentChildren(row) ? row.rows : state.branches.get(row.key)?.rows;

/** The row keyed `key` in `rows`, walking read branches too; `null` for none. */
export function rowByKey(rows: readonly CallRow[], state: TreeState, key: string): CallRow | null {
  for (const one of rows) {
    if (one.key === key) return one;
    const below = knownChildren(one, state);
    if (below !== undefined) {
      const found = rowByKey(below, state, key);
      if (found !== null) return found;
    }
  }
  return null;
}

/**
 * The children of `row` already held in memory (sent, or a branch read that brought rows or `none`): `undefined` where
 * a branch read is needed, `[]` for a leaf, a line or a source that reads no branch.
 */
export function childrenOf(row: CallRow, state: TreeState): readonly CallRow[] | undefined {
  const held = knownChildren(row, state);
  if (held !== undefined) return held;
  if (row.line !== undefined || row.unsent === undefined) return [];
  return state.branches.get(row.key)?.none === true ? [] : undefined;
}

/**
 * `state` with `rootKey` and every known descendant under it (sent or held in a read branch) folded (#3038). Kept
 * branches stay cached so reopening via Alt+click does not read them again.
 */
export function foldedSubtree(rows: readonly CallRow[], state: TreeState, rootKey: string): TreeState {
  const root = rowByKey(rows, state, rootKey);
  if (root === null) return toggled(state, rootKey, false);
  const all = collectDescendants([root], (one) => childrenOf(one, state) ?? [], Number.POSITIVE_INFINITY);
  let next: Set<string> | null = null;
  for (const one of all) {
    if (!(next ?? state.open).has(one.key)) continue;
    (next ??= new Set(state.open)).delete(one.key);
  }
  return next === null ? state : { ...state, open: next };
}

/** What stands under `row` once open: the rows sent, else its branch read's, else a note for where that stands. */
function under(row: CallRow, state: TreeState): readonly CallRow[] | Exclude<Line, { kind: "row" }>["kind"] | null {
  if (row.rows !== undefined && row.rows.length > 0) return row.rows;
  if (row.unsent === undefined) return null;
  const branch = state.branches.get(row.key);
  if (branch?.rows !== undefined) return branch.rows.length === 0 && !branch.reading ? "empty" : branch.rows;
  if (branch === undefined || branch.reading) return "reading";
  return branch.none === true ? "none" : "failed";
}

/** The lines drawn of `rows` under what `state` keeps: each row, and under each open one what it holds, in order. */
export function visible(rows: readonly CallRow[], state: TreeState): Line[] {
  const lines: Line[] = [];
  const walk = (level: readonly CallRow[], depth: number, parent: string | null) => {
    level.forEach((row, n) => {
      const expandable = isExpandable(row);
      const open = expandable && state.open.has(row.key);
      lines.push({ kind: "row", key: row.key, row, depth, parent, size: level.length, pos: n + 1, open, expandable, here: state.here !== null && row.key === state.here });
      if (!open) return;
      const below = under(row, state);
      if (below === null) return;
      if (Array.isArray(below)) return walk(below, depth + 1, row.key);
      const count = row.unsent?.count ?? null;
      const at = { parent: row.key, depth: depth + 1 };
      if (below === "reading" || below === "none") lines.push({ kind: below, ...at, count });
      else if (below === "empty") lines.push({ kind: "empty", ...at });
      else lines.push({ kind: "failed", ...at, error: state.branches.get(row.key)?.failed ?? "" });
    });
  };
  walk(rows, 0, null);
  return lines;
}

/** The keys of the rows drawn open whose children were not sent and of which nothing is read yet: each is read now. */
export function toRead(rows: readonly CallRow[], state: TreeState): string[] {
  return visible(rows, state).flatMap((line) => (line.kind === "row" && line.open && readsBranch(line.row) && !state.branches.has(line.key) ? [line.key] : []));
}

/** What a key does on the line keyed `at`: focus another line, fold or open a row, or go to its address. */
export type KeyAct = { focus: string } | { fold: string } | { unfold: string } | { go: string } | null;

/** What `key` does on the line keyed `at` among `lines` (`↑`, `↓`, `←`, `→`, `Home`, `End`, `Enter`); `null` for nothing. */
export function onKey(lines: readonly Line[], at: string, key: string): KeyAct {
  const n = lines.findIndex((line) => lineKey(line) === at);
  if (n < 0) return null;
  const line = lines[n]!;
  const focus = (other: Line | undefined): KeyAct => (other === undefined ? null : { focus: lineKey(other) });
  switch (key) {
    case "ArrowDown":
      return focus(lines[n + 1]);
    case "ArrowUp":
      return focus(lines[n - 1]);
    case "Home":
      return n === 0 ? null : focus(lines[0]);
    case "End":
      return n === lines.length - 1 ? null : focus(lines.at(-1));
    case "ArrowLeft":
      if (line.kind === "row" && line.open) return { fold: line.key };
      return line.parent === null ? null : { focus: line.parent };
    case "ArrowRight":
      if (line.kind !== "row" || !line.expandable) return null;
      if (!line.open) return { unfold: line.key };
      return focus(lines[n + 1]?.depth === line.depth + 1 ? lines[n + 1] : undefined);
    case "Enter":
      return { go: at };
    default:
      return null;
  }
}
