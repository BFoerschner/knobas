/**
 * The steps bar's own reckoning (#1003, R-9.10; shared since #2791): where its
 * segments go once its width is known, and which step names are drawn as code.
 * The Builds run page and the *Steps* block draw through `TfStepsBar`, which
 * measures the names and calls these.
 */

/**
 * How a segment is drawn: `err` failed, `run` running, `ok` passed, `wait` not
 * started. The Builds run page draws these four.
 */
export type SegmentState = "err" | "run" | "ok" | "wait";

/** One segment of a steps bar, placed in percent of the bar. */
export interface BarSegment {
  name: string;
  state: SegmentState;
  /** What the segment says on hover and to a screen reader: "Checkout, 12s". */
  tip: string;
  x: number;
  width: number;
}

/**
 * The bar's widths once its width is known: each step as wide as its time and,
 * where the bar has room for every name, at least as wide as its own name, so
 * a short step still says what it is. The steps that need more take it, and
 * the rest share what is left by their time. With no room for every name, the
 * short names stay whole and the longest give up their ends, on one width. A
 * step's time is always in its tip.
 */
export function fitSteps<T extends Pick<BarSegment, "name" | "x" | "width">>(segments: readonly T[], barPx: number, room: (name: string) => number): T[] {
  if (barPx <= 0 || segments.length === 0) return [...segments];
  const needs = segments.map((segment) => (room(segment.name) / barPx) * 100);
  const needed = needs.reduce((sum, need) => sum + need, 0);
  let widths: number[];
  if (needed >= 100) {
    // The widest any step may be, so that the steps at it and those under it fill the bar.
    const sorted = [...needs].sort((a, b) => a - b);
    let left = 100;
    let cap = 100 / needs.length;
    for (let i = 0; i < sorted.length; i += 1) {
      cap = left / (sorted.length - i);
      if (sorted[i]! >= cap) break;
      left -= sorted[i]!;
    }
    widths = needs.map((need) => Math.min(need, cap));
  } else {
    const pinned = new Set<number>();
    for (;;) {
      const free = 100 - needs.reduce((sum, need, i) => (pinned.has(i) ? sum + need : sum), 0);
      const shared = segments.reduce((sum, segment, i) => (pinned.has(i) ? sum : sum + segment.width), 0);
      const scale = shared === 0 ? 0 : free / shared;
      const under = segments.findIndex((segment, i) => !pinned.has(i) && segment.width * scale < needs[i]!);
      if (under === -1) {
        widths = segments.map((segment, i) => (pinned.has(i) ? needs[i]! : segment.width * scale));
        break;
      }
      pinned.add(under);
    }
  }
  let x = 0;
  return segments.map((segment, i) => {
    const placed = { ...segment, x, width: widths[i]! };
    x += widths[i]!;
    return placed;
  });
}

/** A step's name that is a command line, not words: it is drawn as code (design system, Type). */
const COMMAND = /^(?:\.{0,2}\/|(?:cargo|npm|npx|pnpm|yarn|make|just|docker|go|gradle|mvn|pytest|python3?|node|bash|sh|kubectl|helm|terraform)\s)|\s--?[a-zA-Z]/;

export function isCommand(name: string): boolean {
  return COMMAND.test(name);
}
