/**
 * The *Timeline* block's own reading (spec #2784, #2794): which of its entries a filter keeps, and how an entry's instant
 * is said. The filter is the block's and calls nobody: a press answers in the frame after it, with no read.
 */
import type { EntryChange, HeldValue, TimelineEntry, ValueColumn, ValueWrite } from "../../ipc/entity";
import { scrollerOf } from "../../shell/near-view";
import { thousands } from "../counted";
import { bothClocks, wallOf, type ViewZone } from "../../time/zone";
import { windowWords, type ValuesBlock } from "./values-by-step";

/** What the timeline shows: every entry, the headings, or the problems under their headings. */
export type TimelineShow = "all" | "steps" | "problems";

/** The filter's choices in the order drawn, with their words. */
export const SHOWS: readonly (readonly [TimelineShow, string])[] = [
  ["all", "Everything"],
  ["steps", "Steps"],
  ["problems", "Problems"],
];

/** Whether an entry is a problem: one in the error or the warning tone. */
const problem = (entry: TimelineEntry) => entry.tone === "err" || entry.tone === "warn";

/**
 * The places in `entries` that `show` keeps, in order. *Steps* keeps the headings. *Problems* keeps each entry in the
 * error or warning tone with the heading it falls under (the last heading before it) once, before the first problem
 * under it; a heading that is itself a problem is kept as one. A place is the entry's index, so an entry keeps its key
 * whatever the filter, and entries the watch adds join at the end.
 */
export function shownEntries(entries: readonly TimelineEntry[], show: TimelineShow): number[] {
  if (show === "all") return entries.map((_, at) => at);
  if (show === "steps") return entries.flatMap((entry, at) => (entry.heading === true ? [at] : []));
  const kept: number[] = [];
  let under: number | null = null;
  let headed = false;
  entries.forEach((entry, at) => {
    if (entry.heading === true) {
      under = at;
      headed = false;
    }
    if (!problem(entry)) return;
    if (under !== null && !headed && under !== at) kept.push(under);
    headed = true;
    kept.push(at);
  });
  return kept;
}

/** The part of a timeline's kept entries that is drawn, by their places in it: from `from` to before `to`. */
export interface Part {
  from: number;
  to: number;
}

/** How many entries above the one an address leads to are drawn with it, for a reader who scrolls back at once. */
const ABOVE = 10;

/**
 * What the first frame draws of `many` entries for an address that leads to the one at `at` (#2868): from the top where
 * that is among the first `usual` ones, as a list that leads nowhere draws, else the entry with a few above it. `view`
 * entries fill the window, so the entry can stand at its top; near the end, where fewer follow it, more stand above it.
 */
export function firstPart(at: number, many: number, usual: number, view: number): Part {
  if (at < usual) return { from: 0, to: Math.max(usual, at + view) };
  const to = Math.min(many, at + view);
  return { from: Math.min(at - ABOVE, to - usual), to };
}

/**
 * The room in px `entries` take while they are not drawn (#2868), by what each holds, as `blocks.css` draws it at its own
 * text size: what is drawn under them stands within a few px of its place, and {@link holdInView} takes up the rest.
 */
export function roomOf(entries: readonly TimelineEntry[]): number {
  const height = ({ heading, changes = [] }: TimelineEntry) => 27 + (heading === true ? 11 : 0) + (changes.length === 0 ? 0 : 3 + 23 * changes.length);
  return entries.reduce((sum, entry) => sum + height(entry), 0);
}

/**
 * Whether `el` stands wholly inside the window and every box that scrolls it up and down, as drawn now (#2810): the
 * page's scroller, and a side panel's where it stands in one. An entry the address leads to that does is left where it
 * is. Read once, when `focus` lands or changes, after the layout its scroll would read anyway.
 */
export function wholeInView(el: Element): boolean {
  const box = el.getBoundingClientRect();
  if (box.top < 0 || box.bottom > window.innerHeight) return false;
  for (let at = el.parentElement; at !== null; at = at.parentElement) {
    const y = getComputedStyle(at).overflowY;
    if (y !== "auto" && y !== "scroll") continue;
    const port = at.getBoundingClientRect();
    if (box.top < port.top || box.bottom > port.bottom) return false;
  }
  return true;
}

/** What a scroller still owes of the px {@link holdInView} moved it: it stands on whole ones, and a watch would add the rests up. */
const owed = new WeakMap<Element, number>();

/**
 * Holds what a reader sees of `list` where it stands while entries leave or join above it (#2861, ADR-0067: nothing moves once
 * drawn): a running trace's window slides as it grows, and no browser the app runs in holds the place itself. Called
 * before the list is drawn anew, it answers what to call after. A reader who has not scrolled into the list watches it
 * slide: there is nothing above them to leave. The room of entries not drawn (`aria-hidden`) holds no place of theirs.
 */
export function holdInView(list: Element): () => void {
  const scroller = scrollerOf(list);
  const port = scroller?.getBoundingClientRect();
  if (scroller === null || port === undefined || list.getBoundingClientRect().top >= port.top) return () => {};
  const seen = [...list.children].filter((el) => el.getAttribute("aria-hidden") !== "true").flatMap((el): [Element, number][] => {
    const { top, bottom } = el.getBoundingClientRect();
    return bottom > port.top && top < port.bottom ? [[el, top]] : [];
  });
  return () => {
    const kept = seen.find(([el]) => el.isConnected);
    if (kept === undefined) return;
    const was = scroller.scrollTop;
    const by = kept[0].getBoundingClientRect().top - kept[1] + (owed.get(scroller) ?? 0);
    scroller.scrollTop = was + by;
    const rest = by - (scroller.scrollTop - was);
    owed.set(scroller, Math.abs(rest) < 1 ? rest : 0);
  };
}

/** The most of a text value its line draws: more than the widest line holds, so the line's own end cuts it first. */
const LINE_LENGTH = 240;

/** A text value on its one line (#2860): its spaces and line breaks run together, a long one's end left off, and an ellipsis where that or the source cut it. */
export function valueLine({ text, cut }: Extract<HeldValue, { type: "text" }>): string {
  const line = text.slice(0, LINE_LENGTH).replace(/\s+/g, " ").trim();
  return text.length > LINE_LENGTH || cut === true ? `${line}…` : line;
}

/** A text value whole, as it is said on hover, with a word where the source cut it. */
export function wholeValue(value: Extract<HeldValue, { type: "text" }>): string {
  return value.cut === true ? `${value.text}\n(cut by the source)` : value.text;
}

const pad = (n: number, width = 2) => String(n).padStart(width, "0");

/**
 * An entry's instant as the timeline says it, in the reader's clock or the zone the view names (`zone`, #3002): the time
 * of day (`11:59:40`) and its milliseconds (`.250`), drawn quieter. Empty for an instant that is not one.
 */
export function entryClock(at: string, zone: ViewZone = null): { clock: string; ms: string } {
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return { clock: "", ms: "" };
  const { hours, minutes, seconds, ms } = wallOf(when, zone);
  return { clock: `${pad(hours)}:${pad(minutes)}:${pad(seconds)}`, ms: `.${pad(ms, 3)}` };
}

/** What such a time says on hover where the view names another zone than the reader's: both clocks (#3002). `undefined` where it has one. */
export function entryTitle(at: string, zone: ViewZone): string | undefined {
  const [there, here] = [entryClock(at, zone), entryClock(at)];
  return zone === null || there.clock === "" ? undefined : bothClocks(`${there.clock}${there.ms}`, zone, `${here.clock}${here.ms}`);
}

/**
 * The quiet line beside the filter: how many entries are shown, and of a timeline past its limit, that these are the
 * first of how many, or which ones of the whole where it says where they begin (`start`, #2861). `null` where there is
 * nothing to say: every entry is shown and the source holds no more.
 */
export function shownLine(shown: number, sent: number, total: number | undefined, start?: number): string | null {
  const held = total !== undefined && total > sent ? total : null;
  if (held !== null && start !== undefined && sent > 0) {
    const part = windowWords({ first: start, last: start + sent - 1, total: held });
    return shown === sent ? `Showing ${part}.` : `${thousands(shown)} of ${part}.`;
  }
  const of = held === null ? null : `the first ${thousands(sent)} of ${thousands(held)} entries`;
  if (shown === sent) return of === null ? null : `Showing ${of}.`;
  return `${thousands(shown)} of ${of ?? `${thousands(sent)} entries`}.`;
}

/** Change `change` of the entry at `entry` in the whole, at instant `at`, as a write of a values by step block (#2973). */
export const changeWrite = ({ name, local, before, after }: EntryChange, entry: number, at: string): ValueWrite => ({
  name,
  entry,
  at,
  ...(local === undefined ? {} : { local }),
  ...(before === undefined ? {} : { before }),
  ...(after === undefined ? {} : { after }),
});

/**
 * A timeline's changes as the writes of a values by step block (#2973), so the value dialog lists a name's writes, or
 * where a message stands, from a trace as it does from the block: a column an entry that changed something, by its
 * label and tone, at its place in the whole (`first` the place of the first entry); a write each of its changes.
 */
export function timelineValues(entries: readonly TimelineEntry[], first: number): ValuesBlock {
  const columns: ValueColumn[] = [];
  const writes: ValueWrite[] = [];
  entries.forEach((entry, at) => {
    if (entry.changes === undefined || entry.changes.length === 0) return;
    const place = first + at;
    columns.push({ label: entry.label, tone: entry.tone, first: place, last: place });
    for (const change of entry.changes) writes.push(changeWrite(change, place, entry.at));
  });
  return { type: "values_by_step", columns, writes };
}
