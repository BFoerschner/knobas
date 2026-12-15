/**
 * The steps bar's own reckoning (#1003, R-9.10; shared since #2791): where its
 * segments go once its width is known, and which step names are drawn as code.
 * The Builds run page and the *Steps* block draw through `TfStepsBar`, which
 * measures the names and calls these.
 */

import type { Step, StepPass, Tone } from "../ipc/entity";
import type { ViewState } from "./adapter-page/address";
import { ringed } from "./blocks/model";
import { thousands } from "./counted";
import { labelOrPass } from "./pass-name";

/**
 * How a segment is drawn: `err` failed, `run` running, `ok` passed, `wait` not
 * started. The Builds run page draws these four. `warn` and `muted` are a
 * *Steps* block's alone (#2792), the tones Builds never draws: a step that
 * waits, and one held (paused).
 */
export type SegmentState = "err" | "run" | "ok" | "wait" | "warn" | "muted";

/**
 * The fill each state's segment takes, as the theme's colour key (`builds.css`
 * draws `.tf-sbseg.tf-<state>` with it; `steps-bar.test.ts` holds the two
 * equal, and a block's five and Builds' four apart under each colour
 * blindness, by fill or by `MARKED`).
 */
export const SEGMENT_FILL: Record<SegmentState, "okBg" | "err" | "info" | "rule" | "warn"> = {
  ok: "okBg",
  err: "err",
  run: "info",
  wait: "rule",
  warn: "warn",
  muted: "rule",
};

/**
 * The states drawn with a mark beside their fill, a dashed edge, so a reader tells them apart without their colour
 * (#2792): `warn`'s amber reads close to `err`'s red under protanopia and deuteranopia in knobas Light, and the quiet
 * grey of `muted` and of Builds' `wait` close to `ok`'s pale green (#2809). Every pair of one bar's states that reads
 * close by its fills has one marked and one not (`steps-bar.test.ts`). `wait` and `muted` draw alike; they never share
 * a bar.
 */
export const MARKED: ReadonlySet<SegmentState> = new Set(["wait", "warn", "muted"]);

/**
 * The segment a *Steps* block's tone draws (#2792): Builds' passed, failed and
 * running where a tone means what they do, and a state of its own for each tone
 * Builds never draws, `warn` and `muted` (a held step is not one not yet
 * started, Builds' `wait`).
 */
export const TONE_SEGMENT: Record<Tone, SegmentState> = { ok: "ok", err: "err", info: "run", muted: "muted", warn: "warn" };

/** A *Steps* block's step as a segment: its share of the bar, which the bar fits to the names. */
type BlockSegment = BarSegment & { step: Step };

/**
 * A *Steps* block's steps as the bar's segments (#2792), in order, each an equal share before fitting. A loop (#2865) is
 * one segment, in the tone of its last pass, its name followed by how many ran as *Step by step*'s row says it, `×10`
 * (#2976); one the adapter names a `loop` that ran none says `×0`, in its own tone, its loop line after its tip. It takes the root of their number in
 * shares, so its ticks have room and a hundred passes still leave the other steps theirs. A bar drawn from a `part` of a
 * longer whole holds the passes of that part alone, and says so: *×125 shown* of a loop that ran 130 times.
 */
export function blockSegments(steps: readonly Step[], part = false): BlockSegment[] {
  const shares = steps.map((step) => Math.sqrt(Math.max(1, step.passes?.length ?? 1)));
  const all = shares.reduce((sum, share) => sum + share, 0);
  let before = 0;
  return steps.map((step, i) => {
    const [x, width] = [(before / all) * 100, (shares[i]! / all) * 100];
    before += shares[i]!;
    const last = step.passes?.at(-1);
    // A loop's line is said after its tip (#2976), so the adapter leaves it out of the tip.
    const tip = step.loop === undefined ? step.tip : `${step.tip} · ${step.loop}`;
    const ran = `×${thousands(step.passes?.length ?? 0)}${part ? " shown" : ""}`;
    // A step the adapter says is a loop that ran no pass is one still, `×0` in its own tone (#2976).
    if (step.passes === undefined || last === undefined) return { name: step.loop === undefined ? step.name : `${step.name} ${ran}`, state: TONE_SEGMENT[step.tone], tip, x, width, step };
    // A tick the adapter leaves unnamed is *pass 87*, by the number it hands (#2962).
    const passes = step.passes.map((pass) => {
      const told = labelOrPass(pass);
      return { state: TONE_SEGMENT[pass.tone], tip: pass.tip === undefined ? told : `${told}: ${pass.tip}` };
    });
    return { name: `${step.name} ${ran}`, state: TONE_SEGMENT[last.tone], tip, x, width, step, passes };
  });
}

/** One pass of a loop (#2865), drawn as a tick on its segment. */
export interface BarPass {
  state: SegmentState;
  /** What the tick says on hover and to a screen reader: the pass's label, then its tip where it has one. */
  tip: string;
}

/** One segment of a steps bar, placed in percent of the bar. */
export interface BarSegment {
  name: string;
  state: SegmentState;
  /** What the segment says on hover and to a screen reader: "Checkout, 12s". */
  tip: string;
  x: number;
  width: number;
  /** The passes of a loop, in order (#2865); a step that is none has no such field, as Builds' have none. */
  passes?: readonly BarPass[];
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

/**
 * The steps and passes of a *Steps* bar open at an address of view state `at` (#2976): each whose every key holds the
 * address's value, by the rule the model dialog's ring keeps (`model.ts`), so a pass `9/27` keeps its loop `9` open
 * where nothing equals. A segment is drawn open where it or one of its passes is. knobas compares; the adapter hands
 * each step the state that leads to it on the tab it is drawn on.
 */
export function openSteps(steps: readonly Step[], at: ViewState): Set<Step | StepPass> {
  return ringed<Step | StepPass>(everyStop(steps), at);
}

/** Each step of `steps`, then its passes: every place of a bar a press opens. */
const everyStop = (steps: readonly Step[]): (Step | StepPass)[] => steps.flatMap((step) => [step, ...(step.passes ?? [])]);

/** Every key the states of `steps` and their passes name: what {@link openSteps} reads of an address. */
export const stateKeys = (steps: readonly Step[]): string[] => [...new Set(everyStop(steps).flatMap((one) => Object.keys(one.state ?? {})))];
