/**
 * `?fake-ipc`: what a transfer held as it went (#2859, spec #2857), as the fixture's 1.14.0 build derives it
 * (`crates/knobas-wasm-fixture/src/variables.rs`, whose names, kinds and rules these are): a trace entry's changes, the
 * start state a *Load* keeps, the variables before an entry, and the steps and passes of a trace. The values follow the
 * fake's own transfers, so a number differs from the fixture's where its transfers do. {@link valuesByStepOf} draws them
 * as a transfer's *Variables* tab (#2862), and {@link valueOf} one value of a trace entry's change (#2860).
 */
import type { HeldValue as BlockValue, Tone, ValueColumn, ValueWrite, ViewBlock, WriteSide } from "../../../../ipc/entity";
import { messageFile, messageName, messageOpens, messagesWrittenAt, type ViewState } from "./messages";

/** The value of key `tab` that opens a transfer's *Variables* (#2862). */
export const VARIABLES_TAB = "variables";
/** The value of key `tab` that opens a transfer's *Changes* (spec #2939, #2948), as the fixture's 1.16.0 build names it: the same block, folded. */
export const CHANGES_TAB = "changes";
/** The most of a text a block's value has, as `knobas_source::view::VALUE_TEXT` (battery clause 44). */
const VALUE_TEXT = 64 * 1024;

/** The flow whose transfers keep the values they started with. */
const STARTED = "Load";
/** The flow that counts twelve bays, three steps a bay, and the one that weighs 130 boxes, two steps a box. */
export const COUNT = "Count";
export const TALLY = "Tally";
/** How many bytes the failed count's `packingList` has: past the 64 KiB a block takes. */
export const LONG_TEXT = 70_000;

/** What a variable holds: text, or the transfer's message at a place, from 1 (`messages.ts`' `messageFile`). */
export type HeldValue = { text: string } | { message: number };

/** A variable and what it holds at one moment; `local` is the step it is local to, `null` for the transfer's own. */
export interface Variable {
  name: string;
  local: string | null;
  value: HeldValue;
}

/** One write of a trace entry: `before` is `null` where it had no value, `after` where it is gone with its step. */
export interface Change {
  name: string;
  local: string | null;
  before: HeldValue | null;
  after: HeldValue | null;
}

/** What a trace entry tells, as the fixture's `lanes::Told`: `tried` is its n-th attempt. */
export type Told = "began" | "worked" | "rested" | { tried: number };

/** One entry of a transfer's trace, as the fixture's `lanes::Entry` (#2790, #2859). */
export interface Entry {
  at: number;
  tone: Tone;
  heading: boolean;
  /** The step, from 1, and the pass of the loop it was made in, from 1; `null` outside a loop. */
  step: number;
  pass: number | null;
  stepName: string;
  text: string;
  told: Told;
  changes: Change[];
}

/** The entries of one step, or of one pass of a loop, as the fixture's `variables::Span`. */
export interface Span {
  /** The step's name, or the value of the variable that names the pass. */
  label: string;
  pass: number | null;
  /** The step, or the pass' first one in the window, from 1. */
  step: number;
  /** Its first and last entry, as indices in the whole trace. */
  first: number;
  last: number;
  /** Its entries as runs, `[first, last]`, where they are not one: a step of a transfer that walks two paths at once (#2964). */
  runs?: [number, number][];
  /** `ok` for each before the last; the last's is how the transfer came to rest, `info` while it runs. */
  tone: Tone;
}

/** Whether `span`'s entries, its runs where it has them (#2964), hold entry `at`. */
const spanHolds = (span: Pick<Span, "first" | "last" | "runs">, at: number): boolean =>
  span.runs === undefined ? span.first <= at && at <= span.last : span.runs.some(([first, last]) => first <= at && at <= last);

/** The two steps of a paired transfer's *Discharge* that run at once (#2964), as the fixture's `lanes::AT_ONCE`. */
export const AT_ONCE = ["Unlash", "Lift"] as const;

/** The transfer a trace is of: what its variables are derived from. */
export interface About {
  /** Whether it walks two paths at once (#2964): its {@link AT_ONCE} steps run side by side. */
  paired?: boolean;
  flow: string;
  /** Its place in the fake's log, which its numbers follow. */
  seed: number;
  container: string;
  bay: number;
  fails: boolean;
}

/** How a flow is walked: its steps once each, but for a loop's, which are walked pass after pass. */
export interface Course {
  steps: string[];
  /** The first and the last step the loop repeats, and its passes. */
  repeats: [number, number, number] | null;
  stepSecs: number;
}

/** The course of the flow named `flow`, whose steps are `steps`. */
export function courseOf(flow: string, steps: string[]): Course {
  if (flow === COUNT) return { steps, repeats: [2, 4, 12], stepSecs: 10 };
  if (flow === TALLY) return { steps, repeats: [3, 4, 130], stepSecs: 1 };
  return { steps, repeats: null, stepSecs: 10 };
}

/** The steps of a walk in order, each with its pass: as many as the walk has places. */
export function placesOf({ steps, repeats }: Course): { step: number; pass: number | null }[] {
  const once = steps.map((_, at) => ({ step: at + 1, pass: null }));
  if (repeats === null) return once;
  const [first, last, passes] = repeats;
  const looped = Array.from({ length: passes }, (_, n) => once.slice(first - 1, last).map(({ step }) => ({ step, pass: n + 1 })));
  return [...once.slice(0, first - 1), ...looped.flat(), ...once.slice(last)];
}

const INSTRUCTIONS =
  "Keep upright. Plug in within 30 minutes of landing and log the set point. Do not stack above tier 3, and leave the door side clear for the customs inspection booked at the gate.";

/** The values `about` started with, by name; `null` for a flow that keeps none. */
export function startOf(about: About): Variable[] | null {
  if (about.flow !== STARTED) return null;
  const started: [string, string][] = [["carrier", "Nordhafen Feeder"], ["container", about.container], ["instructions", INSTRUCTIONS], ["status", "booked"]];
  return started.map(([name, text]) => ({ name, local: null, value: { text } }));
}

/** Fill each of `entries`, the whole trace of `about` oldest first, with what it changed; answers them. */
export function filled(about: About, entries: Omit<Entry, "changes">[]): Entry[] {
  const held = held0(about);
  return entries.map((entry) => {
    const changes = changesOf(about, entry, held);
    apply(held, changes);
    return { ...entry, changes };
  });
}

/** Every variable as it stood before entry `at` of `trace`, `about`'s whole one, by name; at its length, as it stands now. */
export function heldBefore(about: About, trace: readonly Entry[], at: number): Variable[] {
  const held = held0(about);
  for (const entry of trace.slice(0, at)) apply(held, entry.changes);
  return [...held.values()].sort((a, b) => (a.name < b.name ? -1 : 1));
}

const held0 = (about: About) => new Map((startOf(about) ?? []).map((one) => [one.name, one]));

function apply(held: Map<string, Variable>, changes: readonly Change[]): void {
  for (const { name, local, after } of changes) {
    if (after === null) held.delete(name);
    else held.set(name, { name, local, value: after });
  }
}

type Set_ = [name: string, local: boolean, value: HeldValue];
const REST: Partial<Record<Tone, string>> = { ok: "done", err: "stopped", warn: "waiting" };

/** What `entry` writes over `held`: what was local to a step that is over goes first. */
function changesOf(about: About, entry: Omit<Entry, "changes">, held: ReadonlyMap<string, Variable>): Change[] {
  const sets: Set_[] = [];
  if (entry.told === "began") sets.push(...began(about, entry));
  else if (entry.told === "worked") {
    if (about.flow === TALLY && entry.step === 4) sets.push(["weight", false, { text: `${upTo(entry.pass, (n) => gross(about, n))} kg` }]);
  } else if (entry.told === "rested") sets.push(["status", false, { text: REST[entry.tone] ?? "held" }]);
  else sets.push(["attempt", true, { text: String(entry.told.tried) }]);

  const over = entry.told === "began" || (entry.told === "rested" && entry.tone === "ok");
  // But for a step that runs on beside the one that begins (#2964).
  const beside = (local: string | null) => about.paired === true && entry.stepName === AT_ONCE[1] && local === AT_ONCE[0];
  const written: Change[] = [...held.values()]
    .filter(({ name, local }) => over && local !== null && !beside(local) && !sets.some((set) => set[0] === name))
    .map(({ name, local, value }) => ({ name, local, before: value, after: null }));
  for (const [name, local, value] of sets) {
    const last = written.filter((change) => change.name === name).at(-1);
    const before = last === undefined ? (held.get(name)?.value ?? null) : last.after;
    if (!stands(before, value)) written.push({ name, local: local ? entry.stepName : null, before, after: value });
  }
  return written;
}

/** Whether `held` already stands for `value`: the same text, or the same message or a later version of it. */
function stands(held: HeldValue | null, value: HeldValue): boolean {
  if (held === null) return false;
  if ("message" in held) return "message" in value && value.message <= held.message;
  return "text" in value && value.text === held.text;
}

/** What the start of `entry`'s step sets, in order. */
function began(about: About, { step, pass, stepName }: Omit<Entry, "changes">): Set_[] {
  const { flow } = about;
  const own = (name: string, text: string): Set_ => [name, false, { text }];
  const local = (name: string, text: string): Set_ => [name, true, { text }];
  const short = flow !== COUNT && flow !== TALLY;
  const stopped = about.fails && flow === COUNT && pass === 3;
  return [
    own("status", STATUS[flow]?.[step - 1] ?? ""),
    ...(step === 1 ? [own("container", about.container)] : []),
    ...(flow === "Discharge" && step === 1 ? [own("instructions", INSTRUCTIONS)] : []),
    ...(flow === COUNT && step === 1 ? [own("differences", "0"), own("packingList", packingList(about))] : []),
    ...(flow === COUNT && step === 2 ? [own("bay", bayName(pass ?? 1))] : []),
    ...(flow === COUNT && step === 3 ? [own("counted", String(upTo(pass, (n) => inBay(about, n))))] : []),
    ...(stopped && step === 4 ? [own("differences", "1")] : []),
    ...(flow === TALLY && step === 3 ? [own("box", String(pass ?? 1))] : []),
    ...(short && step === 2 ? [own("bay", bayName(about.bay))] : []),
    ...messagesWrittenAt(flow, step, pass).map((place): Set_ => [messageName(place), false, { message: place }]),
    ...(stepName === "Unlash" ? [local("gang", `Gang ${(about.seed % 6) + 1}`)] : []),
    ...(stepName === "Lift" ? [local("crane", `STS-0${(about.seed % 8) + 1}`)] : []),
    ...(stepName === "Lash" ? [local("rods", String((about.seed % 9) + 8))] : []),
    ...(stepName === "Scan" ? [local("reader", `RDR-${((pass ?? 1) % 3) + 1}`)] : []),
    ...(stepName === "Compare" ? [local("expected", String(inBay(about, pass ?? 1) - (stopped ? 1 : 0)))] : []),
    ...(stepName === "Weigh" ? [local("gross", `${gross(about, pass ?? 1)} kg`)] : []),
  ];
}

/** What `status` says while a step runs, by flow: one word for a whole loop, so its passes do not each write it. */
const STATUS: Record<string, string[]> = {
  Discharge: ["berthing", "unlashing", "lifting", "stacking"],
  Load: ["picking", "lifting", "lashing", "sealing", "sailing"],
  Restow: ["unlashing", "lifting", "lashing"],
  [COUNT]: ["opening", "counting", "counting", "counting", "closing"],
  [TALLY]: ["unloading", "zeroing", "weighing", "weighing"],
};

const bayName = (bay: number) => `B${String(bay).padStart(2, "0")}`;
const upTo = (pass: number | null, of: (n: number) => number) => Array.from({ length: pass ?? 1 }, (_, n) => of(n + 1)).reduce((a, b) => a + b, 0);
/** How many containers a count finds in the bay of `pass`, and what box `pass` of a tally weighs, in kg. */
const inBay = ({ seed }: About, pass: number) => 3 + ((seed + pass * 7) % 5);
const gross = ({ seed }: About, pass: number) => 180 + ((seed * 31 + pass * 377) % 900);

/** A count's packing list, a line a pallet: three, or for the one that fails {@link LONG_TEXT} bytes of them. */
function packingList({ container, fails }: About): string {
  const line = (_: unknown, n: number) => `${String(n + 1).padStart(5, "0")};${container};pallet;${((n + 1) % 24) + 1}\n`;
  if (!fails) return Array.from({ length: 3 }, line).join("");
  return Array.from({ length: Math.ceil(LONG_TEXT / 24) }, line).join("").slice(0, LONG_TEXT);
}

/** The entry that says how `trace` ends: how the transfer came to rest, its last; `undefined` while it runs. */
export function endsOf(trace: readonly Entry[]): Entry | undefined {
  const last = trace.at(-1);
  return last?.told === "rested" ? last : undefined;
}

/**
 * The steps and passes of `trace`, a whole one, whose entries lie in `first` to `last` (indices, both in), each cut to
 * them: a block's columns and a steps bar's segments. Consecutive ones with a pass are one loop.
 */
export function spansOf(trace: readonly Entry[], first = 0, last = trace.length - 1): Span[] {
  const spans: Span[] = [];
  // What names the pass, held from entry to entry: a pass walked again may find it set and write no change.
  let name: string | undefined;
  /** Takes entry `at` on `span`: on its last run where it follows it, else as a run of its own (#2964). */
  const take = (span: Span, at: number) => {
    if (at <= span.last) return;
    if (at > span.last + 1) span.runs = [...(span.runs ?? [[span.first, span.last]]), [at, at]];
    else if (span.runs !== undefined) span.runs[span.runs.length - 1]![1] = at;
    span.last = at;
  };
  for (const [at, entry] of trace.entries()) {
    // What a step says that runs beside the one begun after it (#2964): it goes on that step's own span, as a run of its own.
    let of = -1;
    if (!entry.heading && entry.told === "worked") {
      spans.forEach((span, n) => {
        if (span.step === entry.step && span.pass === entry.pass) of = n;
      });
    }
    if (of >= 0 && of + 1 < spans.length) {
      take(spans[of]!, at);
      continue;
    }
    const open = spans.at(-1);
    if (open === undefined || (entry.heading && (entry.pass === null || entry.pass !== open.pass))) {
      spans.push({ label: entry.stepName, pass: entry.pass, step: entry.step, first: at, last: at, tone: "ok" });
    }
    const span = spans.at(-1)!;
    take(span, at);
    const named = entry.changes.filter(({ name }) => name === "bay" || name === "box").at(-1)?.after;
    if (named != null && "text" in named) name = named.text;
    if (entry.pass !== null && name !== undefined) span.label = name;
  }
  const end = spans.at(-1);
  if (end !== undefined) end.tone = endsOf(trace)?.tone ?? "info";
  // Each cut to the runs the window holds (#2964), each run to the window.
  return spans.flatMap((span): Span[] => {
    const runs = (span.runs ?? [[span.first, span.last]]).filter(([from, to]) => to >= first && from <= last).map(([from, to]): [number, number] => [Math.max(from, first), Math.min(to, last)]);
    if (runs.length === 0) return [];
    const { runs: _runs, ...rest } = span;
    const cut = { ...rest, first: runs[0]![0], last: runs.at(-1)![1], step: runs[0]![0] > span.first ? trace[runs[0]![0]]!.step : span.step };
    return [runs.length > 1 ? { ...cut, runs } : cut];
  });
}

/** The view-state key that holds the step *Step by step* opens (#2942), as the fixture's `variables::PICK`. */
export const STEP_PICK = "step";

/** The view-state key a link opens a value by in the value dialog (#2973), as the fixture's `variables::OPEN_VALUE`. */
export const OPEN_VALUE = "value";

/** The kind of the step named `step`, as the fixture's `variables::kind`. */
const KINDS: Record<string, string> = {
  Berth: "Berthing",
  Unlash: "Lashing",
  Lash: "Lashing",
  Lift: "Crane move",
  Unload: "Crane move",
  Stack: "Stacking",
  Pick: "Yard pick",
  Seal: "Customs seal",
  Sail: "Departure",
  Open: "Start",
  Locate: "Lookup",
  Scan: "Scanner read",
  Compare: "Check",
  Close: "End",
  Zero: "Scale reset",
};

/** A parameter of one step, as the fixture's `variables::parameter`. */
const parameter = (side: WriteSide, name: string, text: string, expression?: string): Omit<ValueWrite, "entry" | "at"> => ({
  name,
  side,
  after: { type: "text", text },
  ...(expression === undefined ? {} : { expression }),
});

/** One step of a run as *Step by step* draws it (#2946), as the fixture's `variables::RunStep`: a span, or a loop over its passes. */
interface RunStep {
  span: Span;
  loop: string | undefined;
  passes: Span[];
}

/** Each loop of the yard (#2946), as the fixture's `variables::LOOPS`: `[flow's step, label, kind, loop]`. */
const LOOPS: [string, string, string, string][] = [
  [COUNT, "Count bays", "Subflow", "once for each bay of the lane"],
  [TALLY, "Weigh boxes", "Subflow", "once for each box on the wagon"],
  ["Lash", "Lash", "Lashing", "once for each lashing gang"],
  ["Seal", "Seal", "Customs seal", "once for each customs hold"],
];

/** What the loop that step `step` of the yard is runs over (#2976), as the fixture's `variables::loop_line`: a step's `loop` on the bar. */
export const loopLine = (step: string): string | undefined => LOOPS.find(([name]) => name === step)?.[3];

/** Whether `span` is the loop that found nothing (#2946), as the fixture's `variables::found_nothing`: passed nothing, handing nothing back. */
const foundNothing = (span: Span): boolean => span.pass === null && span.label === "Seal";

/**
 * The names the engine keeps for each loop of several passes (#2947), as the fixture's `variables::KEEPS`: its list,
 * named by its base (`bays[0]`), the entry it stands at, its counter.
 */
const KEEPS: Record<string, [string, string, string]> = { [COUNT]: ["bays", "bay", "index"], [TALLY]: ["boxes", "box", "index"] };

/**
 * The steps of a run of flow `flow` from its `spans` (#2946), as the fixture's `variables::steps`. A loop of several
 * passes owns its first entry and, once the run went on past it, its last (#2947): its passes begin an entry after it and
 * end one before. A window that cuts a pass leaves it whole.
 */
function stepsOf(flow: string, spans: readonly Span[], trace: readonly Entry[]): RunStep[] {
  const steps: RunStep[] = [];
  const found = (name: string) => LOOPS.find(([of]) => of === name);
  for (const span of spans) {
    if (span.pass !== null) {
      const open = steps.at(-1);
      if (open !== undefined && open.passes.at(-1)?.pass != null) {
        open.span = { ...open.span, last: span.last, tone: span.tone };
        open.passes.push(span);
        continue;
      }
      const [, label, , loop] = found(flow)!;
      steps.push({ span: { ...span, label }, loop, passes: [span] });
      continue;
    }
    const loop = found(span.label);
    steps.push({ span, loop: loop?.[3], passes: loop === undefined || span.label !== "Lash" ? [] : [{ ...span, label: "gang 1" }] });
  }
  for (const step of steps) {
    if (step.passes.length < 2 || step.passes[0]!.pass === null) continue;
    const head = step.passes[0]!;
    const begins = head.first === 0 || trace[head.first - 1]!.pass !== head.pass;
    if (head.pass === 1 && begins && head.first < head.last) step.passes[0] = { ...head, first: head.first + 1 };
    const tail = step.passes.at(-1)!;
    const wentOn = trace[tail.last + 1] !== undefined && trace[tail.last + 1]!.pass === null;
    if (wentOn && tail.first < tail.last) step.passes[step.passes.length - 1] = { ...tail, last: tail.last - 1 };
  }
  return steps;
}

/**
 * Where entry `at` of a run of flow `flow` stands as *Step by step* opens it (#2949), as the fixture's
 * `variables::opened`: the step's number in the run as its column says it, the first entry of the step or loop that holds
 * it, and for a loop of passes its label and how many passes ran it. `null` past the trace.
 */
export function openedOf(flow: string, trace: readonly Entry[], at: number): { number: number; first: number; looped: { label: string; passes: number } | null } | null {
  const steps = stepsOf(flow, spansOf(trace), trace);
  const n = steps.findIndex(({ span }) => spanHolds(span, at));
  const step = steps[n];
  if (step === undefined) return null;
  const looped = step.passes.some((pass) => pass.pass !== null) ? { label: step.span.label, passes: step.passes.length } : null;
  return { number: n + 1, first: step.span.first, looped };
}

/** The kind of the step named `step`, as the fixture's `variables::kind_of`. */
export const kindOf = (step: string): string => KINDS[step] ?? "Scale read";

/**
 * What the steps of a transfer's run are as *Step by step* draws them (#2942), as the fixture's `variables::Run`: every
 * step of the whole trace, a loop's passes inside it (#2946), so a number holds across windows, when each began and
 * ended, and its parameters.
 */
function runOf(flow: string, trace: readonly Entry[]) {
  const iso = (ms: number) => new Date(ms).toISOString();
  const rested = endsOf(trace) === undefined ? undefined : trace.at(-1)?.at;
  /** When what ends at entry `last` ended: as the entry after it began, or where the run came to rest. */
  const endedAt = (last: number) => trace[last + 1]?.at ?? (last + 1 === trace.length ? rested : undefined);
  const times = (from: number, to: number) => {
    const end = endedAt(to);
    return { began: iso(trace[from]!.at), ...(end === undefined ? {} : { ended: iso(end) }) };
  };
  // Each step and pass of the whole trace; a loop's own entries (#2947) lie in none.
  const spans: Span[] = [];
  const steps: { first: number; last: number; runs?: [number, number][]; kind: string }[] = [];
  const loops: { names: [string, string, string]; first: number; last: number; head: boolean; tail: boolean; passes: { first: number; label: string }[] }[] = [];
  for (const step of stepsOf(flow, spansOf(trace), trace)) {
    const looped = step.passes[0]?.pass != null;
    steps.push({ first: step.span.first, last: step.span.last, ...(step.span.runs === undefined ? {} : { runs: step.span.runs }), kind: looped ? LOOPS.find(([name]) => name === flow)![2] : (KINDS[trace[step.span.first]!.stepName] ?? "Scale read") });
    if (!looped) {
      spans.push(step.span);
      continue;
    }
    const names = KEEPS[flow];
    if (names !== undefined && step.passes.length > 1)
      loops.push({
        names,
        first: step.span.first,
        last: step.span.last,
        head: step.passes[0]!.first > step.span.first,
        tail: step.passes.at(-1)!.last < step.span.last,
        passes: step.passes.map(({ first, label }) => ({ first, label })),
      });
    spans.push(...step.passes);
  }
  const text = (text: string) => ({ type: "text" as const, text });
  const list = (kept: (typeof loops)[number]) => kept.passes.map(({ label }, n) => ({ name: `${kept.names[0]}[${n}]`, label }));
  return {
    describe(first: number): Pick<ValueColumn, "number" | "kind" | "began" | "ended"> {
      const n = steps.findIndex((step) => spanHolds(step, first));
      if (n < 0) return {};
      return { number: String(n + 1), kind: steps[n]!.kind, ...times(steps[n]!.first, steps[n]!.last) };
    },
    /** When the pass at entry `first` began and ended (#2946). */
    times(first: number): Pick<ValueColumn, "began" | "ended"> {
      const span = spans.find((span) => spanHolds(span, first));
      return span === undefined ? {} : times(span.first, span.last);
    },
    passedIn({ container }: About, at: number) {
      const span = spans.find(({ first }) => first === at);
      if (span === undefined || foundNothing(span)) return [];
      return [parameter("in", "unit", container, "$container"), ...(span.pass === null ? [] : [parameter("in", "pass", String(span.pass), "position()")])];
    },
    cameBack(at: number) {
      const n = spans.findIndex(({ last }) => last === at);
      if (n <= 0 || endedAt(at) === undefined || foundNothing(spans[n]!)) return [];
      // A pass hands its place back as it was passed in (#2947).
      const pass = spans[n]!.pass;
      return [parameter("out", "outcome", REST[spans[n]!.tone] ?? "held"), ...(pass === null ? [] : [parameter("out", "pass", String(pass))])];
    },
    /**
     * What a loop's engine writes at entry `at`, `when` there (#2947): its list where it owns its first entry, before
     * anything; its counter as each pass begins, before what is passed in; and where it owns its last entry, the counter
     * of every pass, after the rest.
     */
    /** The names the loop of the whole run that holds entry `at` keeps (#2947), as a column says them; none outside one. */
    keepsAt(at: number): Pick<ValueColumn, "keeps"> {
      const kept = loops.find(({ first, last }) => first <= at && at <= last);
      return kept === undefined ? {} : { keeps: [...kept.names] };
    },
    kept(at: number, when: "before" | "after"): Omit<ValueWrite, "entry" | "at">[] {
      const kept = loops.find(({ first, last }) => first <= at && at <= last);
      if (kept === undefined) return [];
      const counter = (n: number) => ({ name: kept.names[2], after: text(String(n)), ...(n > 0 ? { before: text(String(n - 1)) } : {}) });
      const writes: Omit<ValueWrite, "entry" | "at">[] = [];
      if (when === "before" && kept.head && at === kept.first) writes.push(...list(kept).map(({ name, label }) => ({ name, after: text(label) })));
      const n = kept.passes.findIndex(({ first }) => first === at);
      if (n >= 0 && when === "before") writes.push(counter(n));
      if (when === "after" && kept.tail && at === kept.last) writes.push(counter(kept.passes.length));
      return writes;
    },
    /** What a loop's engine kept before entry `at`, where a window begins inside the loop (#2947): its list, and its counter once a pass began. */
    keptBefore(at: number): { name: string; value: { type: "text"; text: string } }[] {
      const kept = loops.find(({ first, last }) => first < at && at <= last);
      if (kept === undefined) return [];
      const values = kept.head ? list(kept).map(({ name, label }) => ({ name, value: text(label) })) : [];
      const n = kept.passes.filter(({ first }) => first <= at - 1).length - 1;
      return n < 0 ? values : [...values, { name: kept.names[2], value: text(String(n)) }];
    },
  };
}

/** A name with the line of a local one, as the fixture's `variables::named`: in the block's writes and values and a trace entry's changes. */
export const named = (name: string, local: string | null) => ({ name, ...(local === null ? {} : { local: `local to ${local}` }) });

/** What a variable of transfer `transfer` of flow `flow` held, as the fixture's `variables::held` hands it to a block. */
export function valueOf(transfer: string, flow: string, held: HeldValue, stay: ViewState): BlockValue {
  // Its tag is the end of the message's id (#2973), as the fixture's 1.17.0 build hands it.
  if ("message" in held) return { type: "file", file: messageFile(transfer, flow, held.message), opens: messageOpens(transfer, held.message, stay), tag: `m${held.message}` };
  return held.text.length > VALUE_TEXT ? { type: "text", text: held.text.slice(0, VALUE_TEXT), cut: true } : { type: "text", text: held.text };
}

/** A tally's box is only its number (#2962): its pass is left unnamed and hands it, as the fixture's 1.16.0 build. */
export function unnamed<T extends { label?: string; number?: string }>(flow: string, pass: T): T {
  if (flow !== TALLY) return pass;
  const { label, ...rest } = pass;
  return { ...rest, number: label } as T;
}

/**
 * Transfer `transfer`'s *Variables* tab (#2862), as the fixture's `variables::values_by_step`: the writes of `trace`, its
 * whole one, a column a step and a column a pass; of a long trace the entries the address shows (`first` to before `end`,
 * #2861), with what it held before them. It opens on `entry` where the block covers it, else on the newest of them, and a column's
 * header on what `opening` answers for its first entry. The transfer stands at its last entry, whatever the address says.
 */
export function valuesByStepOf(transfer: string, about: About, trace: readonly Entry[], entry: number | undefined, { first, end, stay }: { first: number; end: number; stay: ViewState }, opening: (at: number) => Record<string, string[]>, view?: "changes" | "lives"): ViewBlock {
  const last = end - 1;
  const value = (held: HeldValue) => valueOf(transfer, about.flow, held, stay);
  const started = first === 0 ? startOf(about) : heldBefore(about, trace, first);
  const run = runOf(about.flow, trace);
  const column = ({ label, tone, first, last, runs }: Span): ValueColumn => ({
    label,
    tone,
    first,
    last,
    state: opening(first),
    // A step of a transfer that walks two paths at once (#2964).
    ...(runs === undefined ? {} : { runs: runs.map(([first, last]) => ({ first, last })) }),
  });
  const spans = spansOf(trace, first, last);
  return {
    type: "values_by_step",
    view: view ?? "step_by_step",
    pick: STEP_PICK,
    open: OPEN_VALUE,
    columns: stepsOf(about.flow, spans, trace).map(({ span, loop, passes }) => ({
      ...column(span),
      ...run.describe(span.first),
      ...(loop === undefined ? {} : { loop, passes: passes.map((pass) => ({ ...unnamed(about.flow, column(pass)), ...run.times(pass.first) })) }),
      // Whatever passes the window holds: the loop of the whole run keeps them, and writes them in this window too.
      ...(loop === undefined || passes.length === 0 ? {} : run.keepsAt(span.first)),
    })),
    writes: trace.slice(first, end).flatMap(({ at, changes }, n) => {
      const stamp = (write: Omit<ValueWrite, "entry" | "at">): ValueWrite => ({ ...write, entry: first + n, at: new Date(at).toISOString() });
      return [
        ...run.kept(first + n, "before").map(stamp),
        ...run.passedIn(about, first + n).map(stamp),
        ...changes.map(({ name, local, before, after }) =>
          stamp({ ...named(name, local), ...(before === null ? {} : { before: value(before) }), ...(after === null ? {} : { after: value(after) }) }),
        ),
        ...run.cameBack(first + n).map(stamp),
        ...run.kept(first + n, "after").map(stamp),
      ];
    }),
    ...(started === null ? {} : { before: { label: first === 0 ? "Start" : `Before entry ${first}`, values: [...started.map((one) => ({ ...named(one.name, one.local), value: value(one.value) })), ...(first > 0 ? run.keptBefore(first) : [])] } }),
    focus: entry !== undefined && entry >= first && entry <= last ? entry : last,
    stands: trace.length - 1,
    ...(end - first === trace.length ? {} : { window: { first, last, total: trace.length } }),
    ...panelNames(trace, spans, started, KEEPS[about.flow] ?? []),
  };
}

/** The names of a transfer's keys, which *Step by step*'s panel tags *key* (#2944), as the fixture's `variables::KEYS`. */
export const KEYS = ["carrier", "container"];

/**
 * The block's {@link KEYS} and its one name not set yet (#2944), as the fixture's `panel_names`: the first of the
 * transfer's own names the window writes after its first step that held no value before it.
 */
function panelNames(trace: readonly Entry[], spans: readonly Span[], started: readonly Variable[] | null, kept: readonly string[]): { keys: string[]; unset?: string[] } {
  const head = spans[0];
  if (head === undefined) return { keys: KEYS };
  const seen = new Set<string>();
  for (let at = head.first; at <= spans.at(-1)!.last; at += 1)
    for (const { name, local, after } of trace[at]!.changes) {
      // A name the flow's loop keeps is the loop's, never one of the item's (#2947).
      if (local !== null || after === null || kept.includes(name)) continue;
      if (at > head.last && !seen.has(name) && !(started ?? []).some((held) => held.name === name)) return { keys: KEYS, unset: [name] };
      seen.add(name);
    }
  return { keys: KEYS };
}
