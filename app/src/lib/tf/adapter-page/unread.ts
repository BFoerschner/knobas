/**
 * **What an adapter page's rail counts as new** (#3020, ADR-0073), pure: how many of a row's items are unread, from the
 * numbers knobas puts beside the adapter's rail (`PageRail.unread`), and the key of the address a list is narrowed to
 * them by.
 *
 * A row with an `entity` counts the unread items whose parent it is; one without sums the rows under it; a source's top
 * row counts its whole source. A row with neither can't be counted: its count stays the adapter's own, which nothing
 * clears.
 */
import type { PageRail, RailCount, RailRow, Tone, UnreadCount, UnreadList, UnreadOf } from "../../ipc/entity";
import type { ViewState } from "./address";

/**
 * The address's key for a list narrowed to its unread items, the *New* pill. knobas' own, beside the keys the adapter
 * names: no page can name it (a key is `[a-z0-9_-]`), and no adapter is handed it.
 */
export const NEW_KEY = "knobas:new";

const TONES: readonly Tone[] = ["ok", "warn", "err", "info", "muted"];

/** The value {@link NEW_KEY} holds for `of`: `transfer.err`. */
export function newValue(of: UnreadOf): string {
  return `${of.kind}.${of.tone}`;
}

/** What `state` is narrowed to, or `null` for a whole list: one value, a kind and a tone either side of its last dot. */
export function newOf(state: ViewState): UnreadOf | null {
  const values = state[NEW_KEY] ?? [];
  if (values.length !== 1) return null;
  const dot = values[0]!.lastIndexOf(".");
  const tone = TONES.find((one) => one === values[0]!.slice(dot + 1));
  return dot <= 0 || tone === undefined ? null : { kind: values[0]!.slice(0, dot), tone };
}

/** `state` as the adapter is handed it and its rail rows spell it: without knobas' own key. */
export function withoutNew(state: ViewState): ViewState {
  if (!(NEW_KEY in state)) return state;
  const { [NEW_KEY]: _, ...rest } = state;
  return rest;
}

/** The parents a row's unread items stand under, once each: itself, else those of the rows under it. */
export function parentsOf(row: Pick<RailRow, "entity" | "rows">): string[] {
  if (row.entity !== undefined && row.entity !== null) return [row.entity];
  return [...new Set(row.rows.flatMap(parentsOf))];
}

/** How many items of `of` are unread under `parents`, or in the whole source for `null`. */
export function unreadUnder(unread: readonly UnreadCount[], of: UnreadOf, parents: readonly string[] | null): number {
  return unread
    .filter((one) => one.kind === of.kind && one.tone === of.tone && (parents === null || (one.parent !== undefined && parents.includes(one.parent))))
    .reduce((sum, one) => sum + one.count, 0);
}

/** What a rail row's *Mark … as read* marks and how many it says; `null` for a row whose items knobas can't tell. */
export interface RowMarks {
  /** The parents, or `null` for the whole source. */
  parents: string[] | null;
  /** What its counts name, once each; none means everything that can be read. */
  of: UnreadOf[];
  /** How many are unread in all of them. */
  count: number;
}

/** What `counts` name, once each. */
function named(counts: readonly RailCount[]): UnreadOf[] {
  const of: UnreadOf[] = [];
  for (const { unread: one } of counts) {
    if (one !== undefined && !of.some((held) => held.kind === one.kind && held.tone === one.tone)) of.push(one);
  }
  return of;
}

/** The {@link RowMarks} of a row with `counts` over `parents`. */
export function rowMarks(unread: readonly UnreadCount[], counts: readonly RailCount[], parents: string[] | null): RowMarks | null {
  if (parents !== null && parents.length === 0) return null;
  const of = named(counts);
  const all = of.length > 0 ? of : unread.filter((one, at) => unread.findIndex((other) => other.kind === one.kind && other.tone === one.tone) === at);
  return { parents, of, count: all.reduce((sum, one) => sum + unreadUnder(unread, one, parents), 0) };
}

/**
 * `count` as the rail draws it, over `parents`: one that names what can be read holds the unread ones, says both in its
 * title and opens the list narrowed to them. Any other, and one over no parent at all, is the adapter's own.
 */
export function countNew(unread: readonly UnreadCount[], count: RailCount, parents: readonly string[] | null): { count: number; title: string; state: ViewState } {
  const of = count.unread;
  if (of === undefined || (parents !== null && parents.length === 0)) return { count: count.count, title: count.title, state: count.state };
  const fresh = unreadUnder(unread, of, parents);
  return { count: fresh, title: `${fresh} new, ${count.title}`, state: { ...count.state, [NEW_KEY]: [newValue(of)] } };
}

/** Whether `rail` says items of `of` can be read: a count of it names them, or one is unread. */
export function railNames(rail: PageRail, of: UnreadOf): boolean {
  const same = (one: UnreadOf) => one.kind === of.kind && one.tone === of.tone;
  const names = (counts: readonly RailCount[]) => named(counts).some(same);
  const down = (rows: readonly RailRow[]): boolean => rows.some((row) => names(row.counts) || down(row.rows));
  return names(rail.counts) || down(rail.rows) || (rail.unread ?? []).some(same);
}

/** The list an address narrows to its unread items, for the backend; `undefined` for a whole list. */
export function unreadList(state: ViewState, parents: readonly string[] | null): UnreadList | undefined {
  const of = newOf(state);
  if (of === null) return undefined;
  return parents === null || parents.length === 0 ? { of } : { of, under: [...parents] };
}
