/**
 * The fixture's adapter page as data (spec #2719, #2726): what `page_view` answers under `?fake-ipc` for a source of
 * the installed fake `wasm-fixture`, shaped as the real fixture's page (`crates/knobas-wasm-fixture/src/family/pages.rs`)
 * answers it. The page's first address is the yard, with a source whose config sets `"lanes": true`, its transfers in a
 * table; a source without it says it has no yard, in the table's empty line; any other path is the fixture's own answer for a place it does not know. A source whose
 * config sets `"fault": "unreachable"` fails the read, as the fixture does.
 *
 * The view state (#2729): the page names its keys ({@link FIXTURE_PAGE_STATE_KEYS}), and the backend hands the adapter
 * only those (a key it did not name is dropped here too). The yard's head has the tabs *Transfers* and *Lanes*; on
 * *Lanes* it arranges its blocks (#2731): a side panel of the yard's facts beside a note on the gate, with the gate's
 * action, over a column per lane, each its pace and its counts. On *Transfers* its filters (#2734) narrow the table: `state` a pill per state,
 * several at once, `q` words of a transfer's key (or of its container's number with `in=container`, the search's choice of
 * field, #2824), `range` how far back. A place it does not know names the state it was
 * handed, a fact per key.
 *
 * Writes (#2748): a transfer's row names its item and carries the actions its state may take, as the fixture's do:
 * *Pause* a running one and *Resume* a paused one ask nothing, *Retry…* a failed one asks in a sentence, a waiting one's
 * *Pause* is disabled with the fixture's reason, a done one has none. Each is bulk-able (#2799). A row action the fake's queue sends
 * ({@link fakeYardAction}) keeps the state it set, so the next read shows it. A transfer's own address carries the
 * toolbar its state allows (#2795): its row's action, then *Skip the step…*, *Abort…*, *Restart…* (#2813) and *Delete…*,
 * each asking in the fixture's sentence; a landed delete makes the yard forget the transfer, so no read and no launcher finds it. The yard's head carries *Close the gate…*
 * (a sentence) or *Open the gate* (none), which name no item and so target the address (#2749); the head's fact *gate*
 * says what the last one set.
 *
 * A stopped channel (#2802): two of the reefer lane's transfers wait on `REEFER_PLUG_OUT` at *Stack*. Over the yard's
 * table in a scope that holds them stands a note for the channel with *Start REEFER_PLUG_OUT* and *Recover all 2…*;
 * their problem block names the channel and offers the same, and *Recover* is on a waiting transfer's toolbar.
 *
 * Two paths at once (#2964), as the fixture's 1.17.0 build has one: {@link PAIRED} walks a *Discharge* whose *Lift*
 * begins while its *Unlash* runs, so the two steps' trace entries interleave and each is one column of two runs.
 *
 * Loops (#2859, spec #2857), as the fixture's 1.14.0 build has them: {@link COUNTED} walked twelve passes over three
 * steps, {@link STOPPED_COUNT} stopped in its third, and {@link LONG}'s trace holds 527 entries over 130 passes. Every
 * transfer's trace carries what each entry changed (`variables.ts`), which *Trace* draws (#2860); {@link transferTrace}
 * answers it. A trace past 500 entries is shown from its newest end ({@link shownOf}, #2861), and a loop is one segment
 * of the steps bar with a tick for each pass (#2865).
 *
 * A lane's own address (`scope=<lane>`) has a *Settings* tab (#2872, the fixture's 1.15.0 build), read at a minute's
 * pace, drawing the lane's settings as a form (`lane-settings.ts`) with the lane's history beside it (#2876); its *Save*
 * and a version's *Revert…* keep what they set.
 *
 * *Recover with changes…* (spec #2879, #2882, the fixture's 1.16.0 build): a waiting transfer's problem block links its
 * form at `tab=recover`, the step it waits at read-only, its text variables as fields and each message it holds as a
 * loose-file field (#2883) ({@link recoveryOf}), saved by
 * `recover_with_changes`, which the page's adapter declares direct only, asking *Recover transfer <key>* and opening
 * *Overview* once done. Sent directly ({@link fakeYardDirect}), it is refused with the fixture's reason where the
 * transfer moved on since the form was read, or a message was written again since; done, it runs again, keeping the new
 * values and each changed message as a new version (`messages.ts`' `fakeRewrite`). A transfer that isn't waiting
 * answers the form's address with a note.
 */
import type { CallRow, Chip, DirectAction, EarlierLink, EntryChange, FormField, ItemMarks, ItemMarkScope, ItemsStand, PageAddress, PageRail, RailCount, RailRow, Size, SourceView, Step, TableColumn, TableRow, TimelineChip, Tone, UnreadCount, ValueColumn, ViewAction, ViewBlock, ViewValue } from "../../../../ipc/entity";
import type { DirectReply, Keep, KeepFrom, KindKeeps, PageOlder, ParentKindKeeps, SourceSummary } from "../../../../ipc/sources";
import { keepSeed, onFakeReset } from "../../fake-seed";
import { keyOf } from "../../../../time/format";
import { addressOfWrite } from "../../../../tf/adapter-page/address";
import { CHANNEL_ORDER, CHANNELS_TAB, channelOf, channelStopped, channelsTable, fakeChannelAction } from "./adapter-channels";
import { currentMessageFile, fakeRewrite, MESSAGE_PICK, MESSAGES_TAB, messageChips, messageEntry, messageLinks, messagesOf, messagesWrittenAt, shortMessagesOf, type TracePart, type ViewState } from "./messages";
import { DIAGRAM_TAB, diagramOf, modelOf } from "./pictures";
import { overview as wayIn, serverLog } from "./way-in";
import { fakeLaneSave, laneSettings, laneSettingsPace, SETTINGS_TAB, SETTINGS_TAB_OF, VERSION_KEY, type YardAnswer } from "./lane-settings";
import { AT_ONCE, COUNT, TALLY, courseOf, loopLine, openedOf, endsOf, filled, heldBefore, named, OPEN_VALUE, placesOf, spansOf, STEP_PICK, VARIABLES_TAB, CHANGES_TAB, unnamed, valueOf, valuesByStepOf, type About, type Entry, type HeldValue, type Span } from "./variables";

/** The fixture's custom role, whose page this is. */
export const FIXTURE_PAGE_ROLE = "wasm-fixture:survey-desk";

function page(blocks: ViewBlock[]): SourceView {
  return { sections: [{ id: "page", title: "Yard", count: null, deferred: false, blocks }], actions: [] };
}

function head(fields: Partial<Extract<ViewBlock, { type: "page_head" }>> & { title: string }): ViewBlock {
  return { type: "page_head", crumbs: [], chip: null, tone: null, sub: null, facts: [], actions: [], ...fields };
}

/** The key the words asked of the server stand under (#2974), as the fixture's 1.17.0 build names it. */
export const ASK = "ask";

/**
 * The keys of the page's view state, as the fixture's descriptor names them. As its 1.17.0 build (#2974), `q`, the
 * search's own key, is not among them: the yard's list narrows as the reader types, and the words are knobas' own. `ask`
 * is what the reader asks the server for instead. `value` is the name a link opens in the value dialog (#2973).
 */
export const FIXTURE_PAGE_STATE_KEYS: readonly string[] = ["tab", "state", ASK, "range", "scope", "entry", "in", MESSAGE_PICK, "from", STEP_PICK, OPEN_VALUE, VERSION_KEY];

/** Where the fixture's kinds open on its page (#2740), as its descriptor declares them: a transfer at `transfer/<key>`. */
export const FIXTURE_ITEM_PATHS: Readonly<Record<string, string>> = { transfer: "transfer/{key}" };

/** The yard's ranges (#2734): the value of key `range` (`null`: unset, the default), its words, how far back in seconds. */
const RANGES: [string | null, string, number][] = [
  [null, "Last 30 minutes", 1800],
  ["10m", "Last 10 minutes", 600],
  ["5m", "Last 5 minutes", 300],
  // Past what the yard holds, into its log (#2747): the rows past the table are read from it.
  ["2h", "Last 2 hours", 7200],
];

/** The states a pill narrows to, as the key `state`'s values, with the pills' words. */
const STATE_PILLS: [State, string][] = [
  ["running", "Running"],
  ["waiting", "Waiting"],
  ["failed", "Failed"],
  ["paused", "Paused"],
  ["done", "Done"],
];

/** The yard's filters (#2734) over `counted`, the transfers in the range that have the words searched for. */
function yardFilters(counted: Transfer[]): ViewBlock {
  return {
    type: "filters",
    pills: STATE_PILLS.map(([state, label]) => ({
      label,
      key: "state",
      value: state,
      count: counted.filter((one) => one.state === state).length,
      tone: TONE[state],
    })),
    // The search's choice of field (#2824), as the fixture's 1.12.0 build offers it. As its 1.17.0 build (#2974), the
    // search narrows the transfers held as the reader types, and the server's search is the way on, its field beside it.
    search: {
      key: "q",
      label: "Find a transfer",
      field: {
        key: "in",
        label: "Search in",
        options: [
          { label: "Key", value: null },
          { label: "Container", value: "container" },
        ],
      },
      ask: { key: ASK, label: "Ask the server for a transfer" },
    },
    range: { key: "range", label: "Started", options: RANGES.map(([value, label]) => ({ label, value })) },
    note: "The server's search matches a part of the field chosen.",
  };
}

/** The yard's tabs: addresses on the key `tab`. */
const TABS = [
  { name: "Transfers", key: "tab", value: null },
  { name: "Lanes", key: "tab", value: "lanes" },
  { name: "Channels", key: "tab", value: CHANNELS_TAB },
];

/** Each lane and how often a transfer starts in it, in seconds: the *Lanes* tab's lines. */
const LANE_PACES: [string, number][] = [
  ["Reefer lane", 20],
  ["Feeder lane", 45],
  ["Rail lane", 90],
];

type State = "running" | "waiting" | "failed" | "paused" | "done" | "aborted";
const TONE: Record<State, Tone> = { running: "info", waiting: "warn", failed: "err", paused: "muted", done: "ok", aborted: "muted" };
const LANES = ["Reefer lane", "Feeder lane", "Rail lane"];
const FLOWS: [string, string[]][] = [
  ["Discharge", ["Berth", "Unlash", "Lift", "Stack"]],
  ["Load", ["Pick", "Lift", "Lash", "Seal", "Sail"]],
  ["Restow", ["Unlash", "Lift", "Lash"]],
];
/**
 * The transfers that walk a flow with a loop (#2859), by place in the log, newest first: the flow, its steps and the
 * place in its walk it stands at (a count's 38, its third pass' last, and the tally's last). Their fates stay
 * {@link fateOf}'s: one done that the yard holds, two failed ones past it.
 */
const COUNT_STEPS = ["Open", "Locate", "Scan", "Compare", "Close"];
const LOOPED: Readonly<Record<number, [flow: string, steps: string[], place: number]>> = {
  20: [COUNT, COUNT_STEPS, 38],
  62: [COUNT, COUNT_STEPS, 10],
  74: [TALLY, ["Unload", "Zero", "Place", "Weigh"], 262],
};
/** The key of the log's transfer `i`, whose lane is `lane`. */
const keyAt = (i: number, lane: string) => `${lane}-${89806319 - i}`;
/** The count that walked its twelve passes, the one that stopped in its third, and the transfer of 527 trace entries. */
export const COUNTED = keyAt(20, "rail");
export const STOPPED_COUNT = keyAt(62, "rail");
export const LONG = keyAt(74, "rail");
/** The log's place of the rail transfer that walks two paths at once (#2964), as the fixture's `lanes::PAIRED`: a done *Discharge*. */
const PAIRED_AT = 38;
/** Its key. */
export const PAIRED = keyAt(PAIRED_AT, "rail");
/** How many transfers the yard holds: the newest of its log. */
const HELD = 39;
/** How many transfers the yard's log keeps past what it holds, back about two hours (#2747). */
const PAST_HELD = 121;
/** How many transfers the yard holds now: {@link HELD}, or more at scale (`?fake-page=<n>`, the frame budget's yard, #2755). */
let yardHeld = HELD;
onFakeReset(() => {
  yardHeld = HELD;
});

/** The yard holds `count` transfers (`?fake-page=<n>`), at least its own 39: a table of thousands to scroll (#2755). */
export function holdYard(count: number): void {
  yardHeld = Math.max(HELD, Math.trunc(count));
}

/** The most entries a timeline may send, as `knobas_source::view::TIMELINE_ENTRIES` (battery clause 38). */
const TIMELINE_ENTRIES = 500;
/** How many entries each transfer's trace holds: 0 for the fixture's own, or more at scale (`?fake-page-trace=<n>`, the frame budget's trace, #2806). */
let traceLength = 0;
onFakeReset(() => {
  traceLength = 0;
});

/**
 * Each transfer's trace holds `count` entries (`?fake-page-trace=<n>`), at most a timeline's 500: entries under each
 * step's heading fill it, so *Trace* is a list to scroll (#2806). Its steps and how it came to rest stay the fixture's.
 * The entries are spread again at each read, so a running transfer's trace is redrawn rather than grown in place, and its
 * last step's entries can run past now: the switch is for scrolling a trace that came to rest.
 */
export function lengthenTraces(count: number): void {
  traceLength = Math.min(TIMELINE_ENTRIES, Math.max(0, Math.trunc(count)));
}

/** Whether a failed transfer passes its error on to the steps after it (`?fake-page-passed-on`, #2978). */
let passedOn = false;
onFakeReset(() => {
  passedOn = false;
});

/**
 * Each failed transfer of a flow without a loop fails at its second step and walks on to its last, each step after it
 * catching the error and passing it on (`?fake-page-passed-on`, #2978), as an Orchestra process's error handlers do: the
 * step that failed and every one after it is drawn in `err`, for a shot of *Step by step* opening the first of them.
 */
export function passOnFailures(on: boolean): void {
  passedOn = on;
}

/** The step a failed transfer fails at where it passes its error on ({@link passOnFailures}). */
const PASSES_ON_FROM = 2;
/** Whether a transfer in state `state` of flow `flow` walks on past the step it failed at ({@link passOnFailures}). */
const passesOn = (state: State, flow: string, paired: boolean): boolean => passedOn && state === "failed" && flow !== COUNT && flow !== TALLY && !paired;

/** How many steps further than its fate left it each running transfer has walked ({@link walkOn}). */
let walked = 0;
onFakeReset(() => {
  walked = 0;
});

/**
 * Each running transfer walks `steps` further (#2859), to its last step at most, where it runs on: its next read has a
 * longer trace, as a watch read of the fixture's does.
 */
export function walkOn(steps: number): void {
  walked += steps;
}

/** Whether a waiting transfer's row carries four actions (`?fake-page-actions`, #3015). */
let fourActions = false;
onFakeReset(() => {
  fourActions = false;
});

/**
 * A waiting transfer's row carries *Skip the step…*, *Recover*, *Abort…* and *Delete…* (`?fake-page-actions`, #3015), as
 * the Orchestra adapter's list sends a process that waits for recovery: the fixture's own rows carry one action at most.
 */
export function carryFourActions(on: boolean): void {
  fourActions = on;
}

/** How many new transfers join the top of the yard's table at each read (`?fake-page-joins=<n>`, #2773), and so far. */
let joinsPerRead = 0;
let joined = 0;
onFakeReset(() => {
  joinsPerRead = 0;
  joined = 0;
});

/**
 * Each read of the yard's first address brings `count` new transfers above the rest (`?fake-page-joins=<n>`, #2773):
 * the yard moves between reads, so a probe can scroll down and watch rows join above what the reader looks at.
 */
export function joinYard(count: number): void {
  joinsPerRead = Math.max(0, Math.trunc(count));
}

/**
 * The log's transfers that wait on a stopped channel at the fake's instant (#2802), by place, newest first: two of the
 * reefer lane's discharges reached *Stack* while `REEFER_PLUG_OUT` was stopped, as the fixture's walk stops them.
 */
const ON_CHANNEL: Readonly<Record<number, string>> = { 9: "REEFER_PLUG_OUT", 12: "REEFER_PLUG_OUT" };

/**
 * The fate of the log's transfer `i`, newest first: the yard's first 39 give the head's counts, 3 running, 4 waiting
 * (two of them on a stopped channel, #2802), 1 failed, 1 paused; one after them is done, or failed every twelfth.
 */
function fateOf(i: number): State {
  if (i >= HELD) return i % 12 === 2 ? "failed" : "done";
  if (ON_CHANNEL[i] !== undefined) return "waiting";
  return i < 3 ? "running" : i === 5 || i === 11 ? "waiting" : i === 8 ? "failed" : i === 14 ? "paused" : "done";
}

/**
 * A yard's transfers in the tones its page's entry counts (#2741): the waiting ones (`warn`) and the failed (`err`) of
 * those the yard holds, which are the ones the mirror has; the log's older ones are past it.
 */
export function fakeYardCounts(): { warn: number; err: number } {
  const held = Array.from({ length: yardHeld }, (_, i) => fateOf(i));
  return { warn: held.filter((fate) => TONE[fate] === "warn").length, err: held.filter((fate) => TONE[fate] === "err").length };
}

/** The yard's table, as the fixture's (`family/pages.rs`) draws it: a column of each kind. */
export function yardTable(rows: TableRow[], empty: string): ViewBlock {
  const px = (n: number): Size => ({ type: "pixels", px: n });
  const column = (label: string, kind: TableColumn["kind"], width: Size): TableColumn => ({ label, kind, width });
  return {
    type: "table",
    columns: [
      column("", "state", px(26)),
      column("Transfer", "key", { type: "between", least: 140, most: 210 }),
      column("Container", "mono", px(116)),
      // The lane and the flow as a chip in the flow's place, and the transfer's run on one scale in its start's (spec
      // #2939, #2941), as the 1.16.0 fixture: every other column keeps its place, and the table is as wide as before.
      // The chip's least holds a flow's whole name and count, and a part of its lane, at 1440 px: its room comes from
      // *Transfer*, *Container*, *Step*, *Bay*, *Manifest*, *Run* and *Took*, each drawn as narrow as what it holds.
      // As the 1.17.0 fixture (#2974), a transfer's seal and gang as named pairs in the manifest's place, their room from
      // *Lane and flow*, *Step* and *Run*, drawn narrower, so the table is as wide as before at 1440 px.
      column("Lane and flow", "chip", { type: "between", least: 150, most: 240 }),
      column("Step", "steps", px(64)),
      column("At", "text", { type: "wrap", px: 64 }),
      column("Bay", "number", px(44)),
      column("Seal and gang", "pairs", { type: "between", least: 100, most: 160 }),
      column("Run", "span", px(56)),
      column("Took", "duration", px(68)),
    ],
    rows,
    empty,
    no_match: null,
  };
}

/** The columns of the yard's table the reader's words are matched against (#2974), as the fixture's 1.17.0 build marks them. */
export const SEARCHED_COLUMNS = [1, 2, 3, 5, 7];

/** Transfer's seal and gang as named pairs (#2974), as the fixture's `seal_and_gang`: its seal the last four digits of its container's backwards, no gang while it waits. */
function sealAndGang(container: string, bay: number, state: State): TableRow["cells"][number] {
  const digits = [...container.replace(/\D/g, "")].reverse().slice(0, 4).join("");
  return { type: "pairs", pairs: [
    { name: "seal", value: `SL-${digits}` },
    { name: "gang", value: state === "waiting" ? "" : `Gang ${(bay % 6) + 1}` },
  ] };
}

/** The lane and the flow the yard no longer runs together, as the fixture's `lanes::GONE`: its chip is gone (#2941). */
export const GONE_CHIP = { lane: "Rail lane", flow: "Restow" };

/** A chip of `named`, a flow or a step, on the lane keyed `lane`, opening the yard at it; gone where the yard no longer runs the two (#2945). */
function laneChip(lane: string, named: string): Chip {
  const name = LANES.find((one) => one.split(" ")[0]!.toLowerCase() === lane)!;
  return name === GONE_CHIP.lane && named === GONE_CHIP.flow ? { context: "", name: named, count: null, path: null, gone: true } : { context: name, name: named, count: null, path: "", state: { scope: [lane] } };
}

/**
 * `block`, a transfer's values by step block, with what each step called and its lines (spec #2939, #2945), as the
 * fixture's `variables::hand_calls`: a `Lift` calls its lane's `Restow`, gone on the rail lane; each `err` or `warn`
 * entry of a step or a pass, its heading aside, is a line, an error naming the lane and the step it stopped at in a chip.
 * And its ways to the window before and back to the newest, `links` (#2959).
 */
function withCalls(block: ViewBlock, trace: readonly Entry[], lane: string, links: { earlier?: EarlierLink; later?: EarlierLink }): ViewBlock {
  if (block.type !== "values_by_step") return block;
  const calls = (column: ValueColumn): ValueColumn => {
    // Its entries, its runs where it has them (#2964).
    const entries = (column.runs ?? [{ first: column.first, last: column.last }]).flatMap(({ first, last }) => trace.slice(first, last + 1));
    const lines = entries.filter((e) => !e.heading && (e.tone === "err" || e.tone === "warn")).map((e) => ({ tone: e.tone, text: e.text, ...(e.tone === "err" ? { chips: [laneChip(lane, e.stepName)] } : {}) }));
    return {
      ...column,
      ...(entries.some((e) => e.heading && e.stepName === "Lift") ? { called: [laneChip(lane, "Restow")] } : {}),
      ...(lines.length === 0 ? {} : { lines }),
    };
  };
  return { ...block, ...links, columns: block.columns.map((column) => ({ ...calls(column), ...(column.passes === undefined ? {} : { passes: column.passes.map(calls) }) })) };
}

/** An instant in ms as RFC 3339 to the second, as the fixture spells one. */
const spelled = (ms: number) => new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");

/**
 * Transfer's chip and span cells (spec #2939, #2941), as the fixture's `chip_and_span`: its lane and flow, opening the
 * lane on the yard, `×N` for a flow whose loop runs N passes, gone where the yard no longer runs the flow on the lane; and
 * its run from its start to its end, open while it runs, its loop's passes by `place` in pieces, cut at `until`.
 */
function chipAndSpan(lane: string, flow: string, course: ReturnType<typeof courseOf>, place: number, started: number, ended: number | null, now: number): [TableRow["cells"][number], TableRow["cells"][number]] {
  const laneKey = lane.split(" ")[0]!.toLowerCase();
  const gone = lane === GONE_CHIP.lane && flow === GONE_CHIP.flow;
  const chip: TableRow["cells"][number] = gone
    ? { type: "chip", context: "", name: flow, count: null, path: null, gone: true }
    : { type: "chip", context: lane, name: flow, count: course.repeats?.[2] ?? null, path: "", state: { scope: [laneKey] } };
  const until = ended ?? now;
  const pieces: { from: string; to: string }[] = [];
  if (course.repeats !== null) {
    const [first, last, passes] = course.repeats;
    const long = last + 1 - first;
    const at = (n: number) => Math.min(until, started + n * course.stepSecs * 1000);
    for (let pass = 1; pass <= passes; pass++) {
      const begins = first + long * (pass - 1);
      if (begins > place) break;
      pieces.push({ from: spelled(at(begins - 1)), to: spelled(at(begins - 1 + long)) });
    }
  }
  return [chip, { type: "span", from: spelled(started), to: ended === null ? null : spelled(ended), ...(pieces.length > 0 ? { pieces } : {}) }];
}

/** One of the yard's transfers at an instant: its row, and what its address says. */
interface Transfer {
  row: TableRow;
  state: State;
  /** When it started, in milliseconds. */
  started: number;
  /** Its lane's key (`reefer`), which the rail's `scope` names (#2735). */
  lane: string;
  /** Its container's number (`QWRU 1234567`), which the search reads with `in=container` (#2824). */
  container: string;
  head: { title: string; chip: State; sub: string; facts: [string, string][] };
  /** Its flow's steps, and the one it stands at, from 1 (#2792). */
  steps: string[];
  step: number;
  /** Its place in its walk, from 1 (#2859): its step, but in a flow with a loop, whose steps are walked again. */
  place: number;
  /** What its variables are derived from (#2859). */
  about: About;
  /** The channel it waits on, by reference (#2802): the one its step uses, stopped when it got there; else `null`. */
  waitsOn: string | null;
}

/**
 * The states a landed row action set (#2748), by transfer key: the fixture keeps them in its kept memory. A deleted
 * one (#2795) the yard has forgotten: no read finds it.
 */
const HOLDS = new Map<string, State | "deleted">();
/** Whether the yard's gate is closed (#2749): a key in the same kept memory. */
const GATE = new Set<string>();
keepSeed(HOLDS, GATE);

/**
 * A transfer's source actions (#2748, #2795), as the fixture declares them: the states each is taken in, and the state
 * it sets. A skipped step walks on, running, and a restarted one runs again (#2813; the fake keeps its step, as for
 * every row action: the fixture walks it from its first); a delete forgets the transfer.
 */
const ACTS: Record<string, [State[], State | "deleted"]> = {
  pause_transfer: [["running"], "paused"],
  resume_transfer: [["paused"], "running"],
  retry_transfer: [["failed"], "running"],
  skip_step: [["waiting", "failed"], "running"],
  recover_transfer: [["waiting"], "running"],
  abort_transfer: [["running", "paused", "waiting", "failed"], "aborted"],
  restart_transfer: [["done", "aborted"], "running"],
  delete_transfer: [["running", "paused", "waiting", "failed", "done", "aborted"], "deleted"],
};

/** Whether transfer write `id` is taken on a transfer in `state` ({@link ACTS}), as the fixture's `allows`. */
function allows(id: string, state: State): boolean {
  return ACTS[id]?.[0].includes(state) ?? false;
}

/** `actions` as a transfer the yard let go draws them (#2795), as the fixture's `let_go`: each disabled with the reason. */
function letGo(actions: ViewAction[], key: string): ViewAction[] {
  return actions.map((one) => ({ ...one, disabled: `The yard let ${key} go: it takes no writes.` }));
}

function action(label: string, id: string, fields: Partial<ViewAction> = {}): ViewAction {
  return { write_op: "source_action", label, fields: [], confirm: null, primary: false, danger: false, entity: null, values: { id }, disabled: null, with_settings: false, line_comments: "none", ...fields };
}

/** The actions a transfer in `state` may take, as the fixture's `row_actions`: each bulk-able, as in its 1.11.0 build (#2799). */
function rowActions(state: State, key: string, at: string): ViewAction[] {
  if (state === "running") return [action("Pause", "pause_transfer", { bulk: true })];
  if (state === "paused") return [action("Resume", "resume_transfer", { bulk: true })];
  if (state === "failed") return [action("Retry…", "retry_transfer", { bulk: true, confirm: `Retry ${key} from ${at}? It runs the step again with what it had.` })];
  if (state === "waiting") return [action("Pause", "pause_transfer", { bulk: true, disabled: "A waiting transfer can be paused once the yard lets it go." })];
  return [];
}

/**
 * A transfer's toolbar on its own address (#2795), as the fixture's `toolbar`: its row's actions, then *Skip the
 * step…* (waiting, failed), *Abort…* (not ended, or failed), *Restart…* (done, aborted; #2813) and *Delete…* (any), each
 * asking in the fixture's sentence; each names the transfer, since the address is no item, and none is bulk-able. One
 * the yard no longer holds (`takes` false) draws them all disabled with the reason.
 */
function toolbar(one: Transfer, takes: boolean): ViewAction[] {
  const entity = one.row.entity ?? null;
  const key = one.row.key;
  const step = one.steps[one.step - 1]!;
  const own = (one.row.actions ?? []).map(({ bulk: _bulk, ...rest }) => ({ ...rest, entity }));
  const more: ViewAction[] = [];
  // *Recover* a waiting one (#2802): runs its step again and walks on, asking nothing.
  if (allows("recover_transfer", one.state)) more.push(action("Recover", "recover_transfer", { entity }));
  if (allows("skip_step", one.state)) {
    const next = one.steps[one.step] ?? "its end";
    more.push(action("Skip the step…", "skip_step", { entity, confirm: `Skip ${step} of ${key}? It goes on at ${next} as if ${step} had worked. What ${step} would have done does not happen.` }));
  }
  if (allows("abort_transfer", one.state)) {
    more.push(action("Abort…", "abort_transfer", { entity, danger: true, confirm: `Abort ${key}? It ends where it stands, at ${step}. No step after it happens, and it can't be recovered afterwards, only restarted from its first step.` }));
  }
  if (allows("restart_transfer", one.state)) {
    more.push(action("Restart…", "restart_transfer", { entity, confirm: `Restart ${key}? It runs again from its first step, ${one.steps[0]!}, and each step it already ran runs once more. Nothing it did before is undone.` }));
  }
  if (allows("delete_transfer", one.state)) {
    more.push(action("Delete…", "delete_transfer", { entity, danger: true, confirm: `Delete ${key}? The yard aborts it if it still runs and deletes it with its trace. It can't be undone: nothing finds it afterwards, in the yard or in knobas.` }));
  }
  return takes ? [...own, ...more] : letGo([...own, ...more], key);
}

/**
 * A `SourceAction` on a yard transfer (#2748): what landing it does, the state it sets kept, or why the fixture
 * refuses it, or a lane's values now where a queued *Save* was made against others (#2935); `null` for a write that is
 * no row action of the yard.
 */
export function fakeYardAction(payload: unknown): YardAnswer | null {
  const op = (payload as { SourceAction?: { entity?: string; id?: string; fields?: Record<string, string> } } | null)?.SourceAction;
  // The gate (#2749): written to the yard's address, the page's first, and to nothing else.
  if (op?.id === "close_gate" || op?.id === "open_gate") {
    const closing = op.id === "close_gate";
    const address = addressOfWrite(op.fields);
    if (address?.page !== FIXTURE_PAGE_ROLE || address.path !== "") return { refused: `${op.id} is written to the yard's address` };
    if (closing === GATE.has("closed")) return { refused: `the yard's gate is ${closing ? "closed" : "open"} already` };
    return { apply: () => (closing ? GATE.add("closed") : GATE.delete("closed")) };
  }
  // A lane's *Save* (#2872) targets the lane's item.
  const lane = fakeLaneSave(op);
  if (lane !== null) return lane;
  // A channel's writes (#2796) target the channel's item.
  const channel = fakeChannelAction(op);
  if (channel !== null) return channel;
  const acts = op?.id === undefined ? undefined : ACTS[op.id];
  if (op?.entity === undefined || acts === undefined) return null;
  const key = keyOf(op.entity);
  const found = transfers(Date.now(), "").find((one) => one.row.key === key);
  if (found === undefined) return { refused: `the yard holds no transfer "${op.entity}"` };
  const [from, to] = acts;
  if (!from.includes(found.state)) return { refused: `${op.id} takes a ${from.join(" or ")} transfer, and ${key} is ${found.state}` };
  return { apply: () => HOLDS.set(key, to) };
}

/** The four actions of `one`, a waiting transfer, on its row ({@link carryFourActions}): its toolbar's, *Skip the step…* first. */
function waitingActions(one: Transfer): ViewAction[] {
  const taken = toolbar({ ...one, row: { ...one.row, actions: [] } }, true);
  return [...taken.filter(({ values }) => values["id"] === "skip_step"), ...taken.filter(({ values }) => values["id"] !== "skip_step")];
}

/** The yard's transfers at `now`, newest first. */
function transfers(now: number, sourceId: string): Transfer[] {
  const held = logged(now, sourceId).slice(0, yardHeld);
  return fourActions ? held.map((one) => (one.state === "waiting" ? { ...one, row: { ...one.row, actions: waitingActions(one) } } : one)) : held;
}

/**
 * When the yard was first read: its transfers started before it and stay started then, as the fixture's start on the
 * clock and not on the read (#2745: a read again changes no row that did not change), and its range counts back from
 * it, so the fake yard never empties as a session ages. Reset after every test.
 */
let yardAt: number | null = null;
onFakeReset(() => {
  yardAt = null;
});

/**
 * How many seconds before the yard's clock the log's transfer `i` started: 45 s apart, and at scale the yard's all in
 * its last 30 minutes, so its default range holds every one, and the log past it after.
 */
function startedBefore(i: number): number {
  if (i === 0) return 20;
  if (yardHeld === HELD) return i * 45 + 25;
  return i < yardHeld ? 20 + i * (1700 / yardHeld) : 1800 + (i - yardHeld) * 45 + 25;
}

/** The instant the yard's range counts back from: when it was first read. */
const yardClock = (now: number) => (yardAt ??= now);

/** The yard's log at `now`, newest first (#2747): the transfers it holds, then older ones; one that has not ended counts its time on from its start. */
function logged(now: number, sourceId: string): Transfer[] {
  const at0 = yardClock(now);
  const key = JSON.stringify([at0, yardHeld, walked, sourceId, [...HOLDS]]);
  if (loggedOnce?.key !== key) loggedOnce = { key, all: loggedAt(at0, sourceId) };
  return loggedOnce.all.map((one) => counting(one, now));
}

/**
 * The log as {@link loggedAt} last built it, by what it was built from: a read builds only the rows still counting
 * (#2755: a yard of 3,000 built anew at each read cost the frame budget's page a long task the backend's answer, off the
 * page's thread, does not).
 */
let loggedOnce: { key: string; all: Transfer[] } | null = null;
onFakeReset(() => {
  loggedOnce = null;
});

/** `one` at `now`: a transfer that has not ended counts its time on from its start. */
function counting(one: Transfer, now: number): Transfer {
  const at = one.row.cells.findIndex((cell) => cell?.type === "duration" && cell.since !== null);
  if (at < 0) return one;
  const cells = [...one.row.cells];
  cells[at] = { type: "duration", seconds: Math.round((now - one.started) / 1000), since: (one.row.cells[at] as { since: string }).since };
  return { ...one, row: { ...one.row, cells } };
}

/** The log with the yard's clock at `at0`, every row built. */
function loggedAt(at0: number, sourceId: string): Transfer[] {
  const now = at0;
  const all = Array.from({ length: yardHeld + PAST_HELD }, (_, i) => i).flatMap((i): Transfer[] => {
    const fate = fateOf(i);
    const looped = LOOPED[i];
    const paired = i === PAIRED_AT;
    const [flow, steps] = looped ?? FLOWS[paired ? 0 : i % 3]!;
    const course = courseOf(flow, steps);
    const lane = LANES[i % 3]!;
    const started = at0 - startedBefore(i) * 1000;
    const key = keyAt(i, lane.split(" ")[0]!.toLowerCase());
    // Where its fate left it; a landed row action sets its state, not its step. A deleted one is gone (#2795).
    const held = HOLDS.get(key);
    if (held === "deleted") return [];
    const state = held ?? fate;
    // One that waits on a channel stopped at the step that uses it, the last of a discharge (#2802).
    const channel = ON_CHANNEL[i] ?? null;
    const stands = fate === "done" || channel !== null || passesOn(state, flow, paired) ? steps.length : fate === "running" ? Math.min(steps.length, 1 + (i % 3) + (state === "running" ? walked : 0)) : steps.length - 1;
    const place = looped?.[2] ?? stands;
    const step = placesOf(course)[place - 1]!.step;
    const ended = state === "done" || state === "failed" || state === "aborted";
    const took = ended ? place * course.stepSecs : Math.round((now - started) / 1000);
    const at = new Date(started).toISOString().replace(/\.\d{3}Z$/, "Z");
    const container = `QWRU ${String(1234567 + i * 7919).padStart(7, "0")}`;
    const bay = 1 + ((i * 7) % 40);
    const head = {
      title: `${flow} ${container}`,
      chip: state,
      sub: `At ${steps[step - 1]!}, step ${step} of ${steps.length}`,
      facts: [["Lane", lane], ["Flow", flow], ["Container", container], ["Bay", String(bay)]] as [string, string][],
    };
    const [chip, span] = chipAndSpan(lane, flow, course, place, started, ended ? started + took * 1000 : null, now);
    const row: TableRow = {
      key,
      path: `transfer/${key}`,
      entity: `${sourceId}:${key}`,
      actions: rowActions(state, key, steps[step - 1]!),
      // The transfer's *Messages* tab, one press from the yard (story 57, #2869), as the fixture's `messages::row_link`.
      links: [{ label: "Messages", path: `transfer/${key}`, state: { tab: ["messages"] } }],
      cells: [
        { type: "state", word: state, tone: TONE[state] },
        { type: "key", key, second: lane },
        { type: "mono", text: container },
        chip,
        { type: "steps", step, of: steps.length, tone: TONE[state] },
        { type: "text", text: steps[step - 1]! },
        { type: "number", number: bay },
        sealAndGang(container, bay, state),
        span,
        { type: "duration", seconds: took, since: ended ? null : at },
      ],
    };
    return [
      { row, head, state, started, lane: lane.split(" ")[0]!.toLowerCase(), container, steps, step, place, about: { flow, seed: i, container, bay, fails: fate === "failed", ...(paired ? { paired } : {}) }, waitsOn: state === "waiting" ? channel : null },
    ];
  });
  const byKey = new Map(all.map((one) => [one.row.key, one]));
  for (const one of all) {
    const below = belowOf(one, byKey);
    const cell = one.row.cells[0];
    if (below !== undefined && cell?.type === "state") one.row.cells[0] = { ...cell, below };
  }
  return all;
}

/**
 * The yard's transfers as the mirror holds them (#2740), for every fixture source whose yard is on: what the launcher
 * finds and what `get_entity` answers, shaped as the fake corpus's entries (`corpus.ts`), so a transfer opens from
 * them as from the real mirror. The entity id is `<source>:<key>`, the key the one its row's address names.
 */
export function fakeYardEntries(sources: readonly SourceSummary[], now = Date.now()) {
  return sources
    .filter((source) => source.adapter_kind === "wasm-fixture" && (source.config as Record<string, unknown> | null)?.["lanes"] === true)
    .flatMap((source) =>
      transfers(now, source.id).map((one) => ({
        entity_id: `${source.id}:${one.row.key}`,
        kind: "transfer",
        title: one.head.title,
        updated_at: new Date(one.started).toISOString(),
        body_text: one.head.sub,
        author: null,
        web_url: null,
        deleted_at: null,
        payload: { source: source.id, path: one.head.facts[0]![1], chip: { text: one.state, tone: TONE[one.state] } } as Record<string, unknown>,
      })),
    );
}

/** The fixture source holding lane `id` (`<source>:lane-<key>`) with its yard on, and the lane's name, if one does. */
function laneOf(sources: readonly SourceSummary[], id: string): { source: SourceSummary; key: string; name: string } | null {
  const at = id.indexOf(":lane-");
  const source = sources.find((one) => one.id === id.slice(0, at) && one.adapter_kind === "wasm-fixture" && (one.config as Record<string, unknown> | null)?.["lanes"] === true);
  const name = LANES.find((lane) => lane.split(" ")[0]!.toLowerCase() === id.slice(at + 6));
  return at <= 0 || source === undefined || name === undefined ? null : { source, key: id.slice(at + 6), name };
}

/**
 * A lane as the mirror holds it (#2811), for `get_entity`: a lane's kind opens at no address, so `#/item/<source>:lane-<key>`
 * draws its detail.
 */
export function fakeLaneEntry(sources: readonly SourceSummary[], id: string) {
  const lane = laneOf(sources, id);
  if (lane === null) return undefined;
  return { entity_id: id, kind: "lane", title: lane.name, updated_at: null, body_text: "", author: null, web_url: null, deleted_at: null, payload: { source: lane.source.id } as Record<string, unknown> };
}

/**
 * A lane's detail (#2811): its transfers as the yard's table, each row naming its transfer and carrying the yard's row
 * actions, so the detail's pick boxes and bulk bar can be looked at under `?fake-page`. A deliberate divergence: the
 * fixture's lanes draw no view.
 */
export function fakeLaneView(sources: readonly SourceSummary[], id: string): SourceView | undefined {
  const lane = laneOf(sources, id);
  if (lane === null) return undefined;
  const rows = transfers(Date.now(), lane.source.id).filter((one) => one.lane === lane.key).map((one) => one.row);
  return { sections: [{ id: "transfers", title: lane.name, count: null, deferred: false, blocks: [yardTable(rows, `No transfer in the ${lane.name.toLowerCase()}.`)] }], actions: [] };
}

/** The fixture's words for where a transfer stopped, by its state. */
const STOPPED: Partial<Record<State, string>> = {
  failed: "The crane did not answer within 30 s.",
  waiting: "Waits for a free straddle carrier.",
  paused: "Paused by the yard's planner.",
};
/** Why a failed transfer stopped (#2859): a flow with a loop has words of its own, as the fixture's `stopped_words`. */
const failedWords = ({ flow }: About) =>
  flow === COUNT ? "The bay holds one container more than its plan." : flow === TALLY ? "The scale did not answer, three times over." : STOPPED.failed!;

/**
 * A transfer's trace, as the fixture derives it from the clock (`lanes::trace`): a heading for each step it reached,
 * 10 s apart, then how it came to rest, if it has. A tally's steps are a second apart and say besides that they worked,
 * or where it failed each of three attempts (#2859). Each entry carries what it changed (`variables.ts`).
 */
function traceOf(one: Transfer): Entry[] {
  const n = one.steps.length;
  const course = courseOf(one.about.flow, one.steps);
  const apart = course.stepSecs * 1000;
  type Bare = Omit<Entry, "changes">;
  const entries = placesOf(course).slice(0, one.place).flatMap(({ step, pass }, i): Bare[] => {
    const stepName = one.steps[step - 1]!;
    const line = (after: number, fields: Pick<Bare, "tone" | "text" | "told">): Bare => ({ at: one.started + i * apart + after, heading: fields.told === "began", step, pass, stepName, ...fields });
    const heading = line(120, { tone: "info", text: `Step ${step} of ${n}${pass === null ? "" : `, pass ${pass}`}`, told: "began" });
    // A paired transfer's two steps say what each did in turn (#2964), as the fixture's `Trace::at_once`.
    const worked = (text: string, of = step) => ({ ...line(0, { tone: "info", text, told: "worked" }), step: of, stepName: one.steps[of - 1]! });
    if (one.about.paired === true && stepName === AT_ONCE[0]) return [heading, { ...worked("Unlashed bays 1 to 6"), at: heading.at + 300 }];
    if (one.about.paired === true && stepName === AT_ONCE[1]) {
      return [heading, ...[worked("Lifted from bays 1 to 6"), worked("Unlashed bays 7 to 12", step - 1), worked("Lifted from bays 7 to 12")].map((entry, n) => ({ ...entry, at: heading.at + 300 + n * 100 }))];
    }
    if (passesOn(one.state, one.about.flow, one.about.paired === true) && step >= PASSES_ON_FROM) {
      const failing = one.steps[PASSES_ON_FROM - 1]!;
      const text = step === PASSES_ON_FROM ? `${stepName} failed. ${failedWords(one.about)}` : `${stepName} caught the error of ${failing} and passed it on.`;
      return [heading, line(300, { tone: "err", text, told: "worked" })];
    }
    if (one.about.flow !== TALLY) return [heading];
    if (one.state !== "failed" || i + 1 < one.place) return [heading, line(500, { tone: "info", text: `${stepName} worked`, told: "worked" })];
    return [heading, ...[1, 2, 3].map((n) => line(400 + n * 50, { tone: "warn", text: `No answer from the scale, attempt ${n} of 3`, told: { tried: n } }))];
  });
  const { step, pass } = entries.at(-1)!;
  const at = one.started + (one.place - 1) * apart + apart * 0.56;
  const name = one.steps[one.step - 1]!;
  const rest: Record<State, [Tone, string] | null> = {
    done: ["ok", "Done"],
    failed: ["err", passesOn(one.state, one.about.flow, one.about.paired === true) ? `Ended on the error of ${one.steps[PASSES_ON_FROM - 1]!}.` : `${name} failed. ${failedWords(one.about)}`],
    waiting: ["warn", one.waitsOn === null ? `Waits at ${name}. ${STOPPED.waiting}` : `Waits at ${name}. Channel ${one.waitsOn} is stopped.`],
    paused: ["muted", `Paused at ${name}. ${STOPPED.paused}`],
    aborted: ["muted", `Aborted at ${name}.`],
    running: null,
  };
  const ends = rest[one.state];
  const long = lengthened(entries, traceLength - entries.length - (ends === null ? 0 : 1));
  const trace = filled(one.about, ends === null ? long : [...long, { at, tone: ends[0], heading: false, step, pass, stepName: name, text: ends[1], told: "rested" }]);
  // At the frame budget's scale each entry put between writes two variables (#2860), as a long trace's do.
  return traceLength === 0 ? trace : trace.map((entry, n) => (entry.text.startsWith("Checkpoint ") ? { ...entry, changes: countedAt(n) } : entry));
}

/** What entry `n` of a lengthened trace changed: the transfer's own count of checkpoints, and a reading of its step's. */
function countedAt(n: number): Entry["changes"] {
  const was = (text: string) => (n === 0 ? null : { text });
  return [
    { name: "checkpoints", local: null, before: was(String(n - 1)), after: { text: String(n) } },
    { name: "reading", local: "step", before: was(`${(n * 37) % 900} kg`), after: { text: `${(n * 37 + 37) % 900} kg` } },
  ];
}

/**
 * The trace of the transfer keyed `key` in the log of fixture source `sourceId`, whole, and what its variables are
 * derived from (#2859): what `variables.ts`' `startOf`, `heldBefore` and `spansOf` take. `null` for a key it lacks.
 */
export function transferTrace(key: string, sourceId = "yard"): { about: About; trace: Entry[] } | null {
  const one = logged(Date.now(), sourceId).find((one) => one.row.key === key);
  return one === undefined ? null : { about: one.about, trace: traceOf(one) };
}

/**
 * `headings` with `more` entries spread after them, each step's under its heading and before the next step and the
 * rest (5.6 s into the last step), a millisecond apart or more, so the trace stays oldest first (#2806).
 */
function lengthened(headings: Omit<Entry, "changes">[], more: number): Omit<Entry, "changes">[] {
  if (more <= 0 || headings.length === 0) return headings;
  const each = Math.ceil(more / headings.length);
  const gap = Math.max(1, Math.floor(5_400 / (each + 1)));
  let left = more;
  return headings.flatMap((heading) => {
    const lines = Math.min(each, left);
    left -= lines;
    return [heading, ...Array.from({ length: lines }, (_, j) => ({ ...heading, at: heading.at + (j + 1) * gap, heading: false, text: `Checkpoint ${j + 1} of ${heading.stepName}`, told: "worked" as const }))];
  });
}

/** The entries of a trace a transfer's address shows (#2861), as the fixture's `Shown`: `end` is the one after the last. */
interface Shown {
  first: number;
  end: number;
  /** The window, where it is not the whole trace, with the messages its entries wrote. */
  part: TracePart | null;
  /** What a link to a message carries of the address beside the message: the entry chosen, and the window where it isn't the newest. */
  stay: ViewState;
}

/**
 * Which entries of `trace` the address with view state `state` shows, as the fixture's `Shown::of`: the newest
 * {@link TIMELINE_ENTRIES}, or those from `from` on, never fewer; and where it leads to an entry, or picks a message,
 * outside of them, the ones it stands among, counted from the trace's start.
 */
function shownOf(trace: Entry[], one: Transfer, state: PageAddress["state"]): Shown {
  const number = (key: string) => (/^\d+$/.test(state[key]?.[0] ?? "") ? Number(state[key]![0]) : undefined);
  const newest = Math.max(0, trace.length - TIMELINE_ENTRIES);
  let first = Math.min(number("from") ?? newest, newest);
  const picked = state["tab"]?.[0] === MESSAGES_TAB ? state[MESSAGE_PICK]?.[0] : undefined;
  const at = picked === undefined ? entryOf(state) : messageEntry(picked, one.row.key, one.about.flow, trace);
  if (at !== undefined && at < trace.length && (at < first || at >= first + TIMELINE_ENTRIES)) first = Math.min(at - (at % TIMELINE_ENTRIES), newest);
  const end = Math.min(trace.length, first + TIMELINE_ENTRIES);
  const chosen = number("entry");
  const stay = { ...(chosen === undefined ? {} : { entry: [String(chosen)] }), ...(end === trace.length ? {} : { from: [String(first)] }) };
  const places = trace.slice(first, end).flatMap((entry) => (entry.heading ? messagesWrittenAt(one.about.flow, entry.step, entry.pass) : []));
  return { first, end, part: end - first < trace.length ? { window: { first, last: end - 1, total: trace.length }, places } : null, stay };
}

/**
 * The entry the view state `state` leads to, as the fixture's `entry_of`: on *Variables* the step *Step by step* opens
 * (#2942), and on *Changes* the same one (#2948), the part of its `step` before any `/`, else the `entry` it names.
 */
function entryOf(state: PageAddress["state"]): number | undefined {
  const number = (said: string | undefined) => (/^\d+$/.test(said ?? "") ? Number(said) : undefined);
  const tab = state["tab"]?.[0];
  const step = tab === VARIABLES_TAB || tab === CHANGES_TAB ? number(state[STEP_PICK]?.[0]?.split("/")[0]) : undefined;
  return step ?? number(state["entry"]?.[0]);
}

/** The view state that opens *Trace* at entry `at` in the window `shown`, as the fixture's `Shown::opening`. */
function openingAt(at: number, trace: Entry[], shown: Shown): Record<string, string[]> {
  return { tab: ["trace"], entry: [String(at)], ...(shown.end === trace.length ? {} : { from: [String(shown.first)] }) };
}

/**
 * The steps bar `bar` as the transfer's tab `tab` draws it (#2976), as the fixture's `on_changes`: on *Changes* each step
 * and pass opens that tab at itself, by the value *Changes* picks it by, so knobas marks the one the address stands on.
 */
function onChanges(bar: ViewBlock, tab: string | undefined, flow: string, trace: Entry[]): ViewBlock {
  if (tab !== CHANGES_TAB || bar.type !== "steps") return bar;
  const entry = (state: Record<string, string[]> | undefined) => (state?.["entry"]?.[0] === undefined ? undefined : Number(state["entry"][0]));
  const at = (step: string) => ({ tab: [CHANGES_TAB], [STEP_PICK]: [step] });
  const steps = bar.steps.map((step): Step => {
    const first = entry(step.state);
    const opened = first === undefined ? null : openedOf(flow, trace, first);
    if (opened === null) return step;
    const several = (opened.looped?.passes ?? 0) > 1;
    const passes = step.passes?.map((pass) => {
      const its = entry(pass.state);
      return its === undefined ? pass : { ...pass, state: at(several ? `${opened.first}/${its}` : String(opened.first)) };
    });
    return { ...step, state: at(String(opened.first)), ...(passes === undefined ? {} : { passes }) };
  });
  return { ...bar, steps };
}

/**
 * A transfer's steps bar (#2792), as the fixture's `steps`: a segment per step the entries `shown` fall in, one for a
 * loop's passes however many, with a tick for each (#2865). Each before the last passed, the last is toned by how the
 * trace ends after it (or running), and each opens *Trace* at its first entry shown.
 */
function stepsOf(trace: Entry[], one: Transfer, shown: Shown): ViewBlock {
  const { steps: names, repeats } = courseOf(one.about.flow, one.steps);
  const ends = endsOf(trace)?.text ?? "Running";
  const tip = (place: string, span: Span) => (span.last + 1 === trace.length ? `${place}. ${ends}` : place);
  const steps: Step[] = [];
  let looped = false;
  for (const span of spansOf(trace, shown.first, shown.end - 1)) {
    const state = openingAt(span.first, trace, shown);
    if (span.pass === null || repeats === null) {
      // A loop says what it runs over (#2976): *Lash*, a loop of one pass, hands that pass, *Seal*, which found nothing, none.
      const line = loopLine(span.label);
      const passes = span.label === "Lash" ? [{ label: "gang 1", tone: span.tone, state }] : undefined;
      steps.push({ name: span.label, tone: span.tone, tip: tip(`${span.label}, step ${span.step} of ${names.length}`, span), state, ...(line === undefined ? {} : { loop: line, ...(passes === undefined ? {} : { passes }) }) });
      looped = false;
      continue;
    }
    const [from, to] = repeats;
    const name = `${names[from - 1]} to ${names[to - 1]}`;
    const line = loopLine(one.about.flow);
    if (!looped) steps.push({ name, tone: span.tone, tip: "", state, passes: [], ...(line === undefined ? {} : { loop: line }) });
    looped = true;
    const loop = steps.at(-1)!;
    loop.tone = span.tone;
    loop.tip = tip(`${name}, steps ${from} to ${to} of ${names.length}`, span);
    // A tally's box is only its number (#2962): its tick is left unnamed, and as knobas says *pass 6* itself, its tip
    // says only how the run ended, on the last.
    const told = one.about.flow !== TALLY ? tip(`pass ${span.pass}`, span) : span.last + 1 === trace.length ? ends : undefined;
    loop.passes!.push(unnamed(one.about.flow, { label: span.label, tone: span.tone, ...(told === undefined ? {} : { tip: told }), state }));
  }
  return { type: "steps", steps, ...(shown.part === null ? {} : { window: shown.part.window }) };
}

/**
 * The ways from the window `shown` of a trace of `total` entries to the 500 before it and back to the newest, on tab
 * `tab`, as the fixture's `Shown::earlier` and `Shown::later`: a timeline's (#2861), and a values by step block's (#2959).
 */
function windowLinksOf(shown: Shown, tab: string, total: number): { earlier?: EarlierLink; later?: EarlierLink } {
  return {
    ...(shown.first === 0 ? {} : { earlier: { label: `Read the ${TIMELINE_ENTRIES} before`, state: { tab: [tab], from: [String(Math.max(0, shown.first - TIMELINE_ENTRIES))] } } }),
    ...(shown.part === null || shown.end === total ? {} : { later: { label: "Read the newest", state: { tab: [tab] } } }),
  };
}

/**
 * A transfer's trace as a *Timeline* (#2794), as the fixture's `timeline`: an entry each, a step's start a heading, the
 * step its label; where it failed or waits, a chip of its lane that opens the yard's table scoped to it. It leads to
 * `entry` (#2810), the place a step's press names, where the trace holds it. Of a long trace, the entries `shown`, with
 * where they begin, the way to the ones before and the way back to the newest (#2861).
 */
function timelineOf(trace: Entry[], one: Transfer, entry: number | undefined, shown: Shown): ViewBlock {
  const lane = one.head.facts[0]![1];
  return {
    type: "timeline",
    entries: trace.slice(shown.first, shown.end).map((entry) => ({
      at: new Date(entry.at).toISOString(),
      tone: entry.tone,
      ...(entry.heading ? { heading: true } : {}),
      label: entry.stepName,
      text: entry.text,
      ...chipsOf(entry, one, lane, shown.stay),
      ...changesOf(entry, one, shown.stay),
    })),
    ...(shown.part === null ? {} : { total: trace.length, start: shown.first }),
    ...windowLinksOf(shown, "trace", trace.length),
    // The entry the address leads to (#2810), where it is one the timeline sends.
    ...(entry !== undefined && entry >= shown.first && entry < shown.end ? { focus: entry - shown.first } : {}),
  };
}

/** The flow transfer `one` runs, as its *Flow* fact names it. */
const flowOf = (one: Transfer) => one.head.facts.find(([label]) => label === "Flow")?.[1] ?? "";

/** What an entry changed (#2860), as the fixture's `changes`: each variable's value before and after, local or its own. */
function changesOf(entry: Entry, one: Transfer, stay: ViewState): { changes?: EntryChange[] } {
  const held = (value: HeldValue) => valueOf(one.row.key, one.about.flow, value, stay);
  const changes = entry.changes.map(
    ({ name, local, before, after }): EntryChange => ({
      ...named(name, local),
      ...(before === null ? {} : { before: held(before) }),
      ...(after === null ? {} : { after: held(after) }),
    }),
  );
  return changes.length === 0 ? {} : { changes };
}

/**
 * An entry's chips: a step's heading names the messages the step wrote (#2847) that its changes do not name (#2860), and
 * where it failed or waits, a chip of its lane opens the yard's table scoped to it.
 */
function chipsOf(entry: Entry, one: Transfer, lane: string, stay: ViewState): { chips?: TimelineChip[] } {
  const changed = entry.changes.flatMap(({ after }) => (after !== null && "message" in after ? [after.message] : []));
  const wrote = entry.heading ? messagesWrittenAt(one.about.flow, entry.step, entry.pass) : [];
  const chips = messageChips(one.row.key, wrote.filter((place) => !changed.includes(place)), stay);
  if (entry.told === "rested" && (entry.tone === "err" || entry.tone === "warn")) chips.push({ label: lane, path: "", state: { scope: [one.lane] } });
  return chips.length === 0 ? {} : { chips };
}

/**
 * *Start REF* on a banner or a problem block (#2802), as the fixture's `start`: the channel's write, naming its item,
 * the main write there.
 */
function startChannel(sourceId: string, reference: string): ViewAction {
  return action(`Start ${reference}`, "start_channel", { primary: true, entity: `${sourceId}:channel-${reference}` });
}

/** *Recover all N…* over `items` (#2802), as the fixture's `recover_all`: an action that names its items (#2801). */
function recoverAll(items: string[]): ViewAction {
  return action(`Recover all ${items.length}…`, "recover_transfer", { confirm: "Each runs the step it waits at again and walks on from there.", items });
}

/**
 * A waiting transfer's problem writes and words (#2802), as the fixture's `waiting`: *Start REF* where it waits on a
 * stopped channel, *Recover all N…* where others of its lane wait at its step in `held`, naming each and it; the
 * channel's words where it waits on one.
 */
function waitingOf(one: Transfer, held: Transfer[], sourceId: string): [ViewAction[], string | null] {
  const step = one.steps[one.step - 1]!;
  const same = (o: Transfer) => o.state === "waiting" && o.lane === one.lane && o.steps[o.step - 1] === step;
  const actions: ViewAction[] = [];
  const stopped = one.waitsOn !== null && channelStopped(one.waitsOn);
  if (one.waitsOn !== null && stopped) actions.push(startChannel(sourceId, one.waitsOn));
  if (held.some((o) => o.row.key !== one.row.key && same(o))) {
    const items = held.filter((o) => o.row.key === one.row.key || same(o)).map((o) => `${sourceId}:${o.row.key}`);
    const own = `${sourceId}:${one.row.key}`;
    actions.push(recoverAll(items.includes(own) ? items : [own, ...items]));
  }
  const words =
    one.waitsOn === null
      ? null
      : stopped
        ? `Channel ${one.waitsOn} is stopped: each transfer that reaches ${step} waits there until it is recovered.`
        : `Channel ${one.waitsOn} was stopped when it reached ${step}. It runs again: a recovery walks it on.`;
  return [actions, words];
}

/**
 * The banners over the yard's table in `scope` (#2802), as the fixture's `banners`: a warn note for each stopped
 * channel a transfer of `all` in scope waits on, in the fixture's channel order, saying how many wait and where, with
 * *Start REF* and *Recover all N…* naming them.
 */
function bannersOf(all: Transfer[], scope: string | undefined, sourceId: string): ViewBlock[] {
  return CHANNEL_ORDER.filter(channelStopped).flatMap((reference): ViewBlock[] => {
    const waiting = all.filter((one) => one.state === "waiting" && one.waitsOn === reference && (scope === undefined || one.lane === scope));
    const channel = channelOf(reference);
    if (waiting.length === 0 || channel === undefined) return [];
    const at = channel.steps.filter((step) => waiting.some((one) => one.steps[one.step - 1] === step));
    const n = waiting.length;
    const who = n === 1 ? `1 transfer of the ${channel.laneName} waits` : `${n} transfers of the ${channel.laneName} wait`;
    return [
      {
        type: "note",
        tone: "warn",
        text: `${who} at ${at.join(" and ")}: channel ${reference} is stopped, so each one that reaches ${channel.steps.join(" or ")} stops there too.`,
        actions: [startChannel(sourceId, reference), recoverAll(waiting.map((one) => `${sourceId}:${one.row.key}`))],
      },
    ];
  });
}

/**
 * A stopped transfer's problem block (#2793), as the fixture's `problem`: a failed or a waiting one is headed by the step
 * it stopped at, the fixture's words as the detail, and how many other transfers of its lane in `held` stopped at that
 * step as the context; a failed one's action is its row's *Retry…*, a waiting one's those of {@link waitingOf} (#2802).
 * One the yard let go (`takes` false) draws them disabled. `null` for one that has not stopped.
 */
function problemOf(one: Transfer, held: Transfer[], actions: ViewAction[], sourceId: string, takes: boolean, stay: ViewState): ViewBlock | null {
  const stopped = (state: State) => state === "failed" || state === "waiting";
  if (!stopped(one.state)) return null;
  const step = one.steps[one.step - 1]!;
  const others = held.filter((o) => o.row.key !== one.row.key && o.lane === one.lane && o.steps[o.step - 1] === step && stopped(o.state)).length;
  const lane = one.head.facts[0]![1];
  const context =
    others === 0 ? `No other transfer of the ${lane} waits at ${step}.` : others === 1 ? `1 other transfer of the ${lane} waits at ${step}.` : `${others} other transfers of the ${lane} wait at ${step}.`;
  // Its links (#2847): the message its step read and the answer it got; a waiting one it holds, its form (#2882).
  const links = [...messageLinks(one.row.key, one.step, stay), ...(one.state === "waiting" && takes ? [RECOVER_LINK(one.row.key)] : [])];
  if (one.state === "failed") return { type: "problem", heading: step, detail: failedWords(one.about), context, actions, links };
  const [waits, words] = waitingOf(one, held, sourceId);
  return { type: "problem", heading: step, detail: words ?? STOPPED.waiting ?? null, context, actions: takes ? waits : letGo(waits, one.row.key), links };
}

/** The value of key `tab` that opens a waiting transfer's form of *Recover with changes…* (#2882). */
export const RECOVER_TAB = "recover";

/** The source action that form's *Save* sends, declared direct only (#2882). */
export const RECOVER_WITH_CHANGES = "recover_with_changes";

/** The problem block's link to waiting transfer `key`'s form (#2882), as the fixture's `recovery::link`. */
const RECOVER_LINK = (key: string) => ({ label: "Recover with changes…", path: `transfer/${key}`, state: { tab: [RECOVER_TAB] } });

/** The values a done recovery kept, by transfer key (#2882): the fixture's kept memory. */
const RECOVERED = new Map<string, Record<string, string>>();
onFakeReset(() => RECOVERED.clear());

/** The values transfer `key`'s last done recovery kept (#2882); `undefined` for none. */
export function fakeRecovered(key: string): Readonly<Record<string, string>> | undefined {
  return RECOVERED.get(key);
}

/**
 * What `tab=recover` draws for transfer `one` (#2882), as the fixture's `recovery::view`: while it waits and the yard
 * holds it (`takes`), a form of the step it waits at, read-only, and its text variables as it holds them now; else a
 * note saying it isn't waiting.
 */
function recoveryOf(sourceId: string, one: Transfer, trace: readonly Entry[], takes: boolean): ViewBlock {
  const key = one.row.key;
  if (one.state !== "waiting" || !takes) {
    return { type: "note", tone: "info", text: `${key} is not waiting at a step, so there is nothing to recover with changes.`, actions: [] };
  }
  const step = one.steps[one.step - 1]!;
  const variables = heldBefore(one.about, trace, trace.length).flatMap((variable): FormField[] => {
    // A message, a loose-file field (#2883).
    if (!("text" in variable.value)) return [{ id: variable.name, label: variable.name, kind: { type: "loose_file", file: currentMessageFile(key, one.about.flow, variable.value.message) } }];
    const value = variable.value.text;
    const kind = value.length > 80 || value.includes("\n") ? ("long_text" as const) : ("text" as const);
    return [{ id: variable.name, label: variable.name, ...(variable.local === null ? {} : { description: `Local to ${variable.local}` }), kind: { type: kind, value } }];
  });
  return {
    type: "form",
    item: one.row.entity ?? `${sourceId}:${key}`,
    title: `Recover ${key} at ${step}`,
    fields: [{ id: "waitsAt", label: "Waits at", read_only: true, kind: { type: "text", value: step } }, ...variables],
    save: { id: RECOVER_WITH_CHANGES, label: "Recover…", ask: `Recover transfer ${key}` },
    after: {},
  };
}

/**
 * A source action sent directly to the yard (#2882): *Recover with changes…*, as the fixture's `recovery::recover`,
 * refused with the fixture's reason where the transfer no longer waits at the step the form was read at; done, it runs
 * again and keeps the new values. `null` for any other, which the caller answers.
 */
export function fakeYardDirect(action: DirectAction): DirectReply | null {
  if (action.id !== RECOVER_WITH_CHANGES) return null;
  const key = keyOf(action.entity);
  const found = transfers(Date.now(), "").find((one) => one.row.key === key);
  if (found === undefined) return { kind: "refused", reason: `The yard no longer holds ${key}.` };
  if (found.state !== "waiting") return { kind: "refused", reason: `${key} is ${found.state} now, not waiting: it moved on since the form was read.` };
  const step = found.steps[found.step - 1]!;
  const read = action.fields.find((field) => field.id === "waitsAt");
  const at = read?.kind === "plain" ? read.read : undefined;
  if (at !== step) return { kind: "refused", reason: `${key} waits at ${step} now, not at ${at ?? "the step the form was read at"}: it moved on since the form was read.` };
  // Each message as handed back (#2883): the version read is still the one its variable holds, else refused; a changed one
  // is written again.
  const messages = action.fields.flatMap((field) => (field.kind === "bytes" ? [{ ...field, bytes: field.edited === null ? null : Uint8Array.from(atob(field.edited), (c) => c.charCodeAt(0)) }] : []));
  for (const message of messages) {
    const refused = fakeRewrite(key, message.id, message.read, null, false);
    if (refused !== null) return { kind: "refused", reason: refused };
  }
  for (const message of messages) fakeRewrite(key, message.id, message.read, message.bytes, true);
  const values: Record<string, string> = {};
  for (const field of action.fields) if (field.kind === "plain" && field.id !== "waitsAt") values[field.id] = field.edited;
  RECOVERED.set(key, values);
  HOLDS.set(key, "running");
  return { kind: "done", line: null };
}

/**
 * When a transfer started and how long it took, as its *Overview*'s facts (story 10, #2817), from its row's *Started* and
 * *Took*: one that counts on has taken its time so far. The fixture's `family/pages.rs::times` says them the same way.
 */
function timesOf(row: TableRow): [string, string][] {
  const times: [string, string][] = [];
  for (const cell of row.cells) {
    if (cell?.type === "instant") times.push(["Started", cell.at]);
    if (cell?.type === "span") times.push(["Started", cell.from]);
    if (cell?.type === "duration") times.push(["Took", `${lasted(cell.seconds)}${cell.since === null ? "" : " so far"}`]);
  }
  return times;
}

/** `secs` in words, to the second under an hour (`42 s`, `4 min 12 s`, `1 h 4 min`), as the fixture's `lasted`. */
function lasted(secs: number): string {
  const [h, m, s] = [Math.floor(secs / 3600), Math.floor((secs % 3600) / 60), secs % 60];
  if (h > 0) return `${h} h ${m} min`;
  return m > 0 ? `${m} min ${s} s` : `${s} s`;
}

/**
 * A transfer's address (#2733): a head with its state and step, and facts; one past the yard opens from its log (#2747),
 * as a row read past the mirror does; a key the log does not hold says so. Its head has the tabs *Overview* and *Trace*
 * (`tab=trace`) and, where its trace is read (`traced`: not on a draw from the mirror, which keeps none), its steps bar
 * (#2792); *Trace* draws the trace as a *Timeline* (#2794), and *Variables* what it wrote by step (#2862). *Overview* opens with a problem block where it stopped (#2793), then its facts,
 * which end with when it started and how long it took (story 10, #2817).
 */
function transferPage(key: string, lanes: boolean, sourceId: string, tab: string | undefined, held: Transfer[] = logged(Date.now(), sourceId), traced = true, state: PageAddress["state"] = {}): SourceView {
  const found = lanes ? held.find((one) => one.row.key === key) : undefined;
  if (found === undefined) {
    return page([head({ title: "No such transfer", crumbs: [{ name: key, path: null }], sub: `The yard holds no transfer "${key}".` })]);
  }
  const { title, chip, sub, facts } = found.head;
  const trace = traced ? traceOf(found) : null;
  const entry = entryOf(state);
  // The mirror's record draws no trace, but says which entries its messages come from, as the fixture's does.
  const shown = shownOf(trace ?? traceOf(found), found, state);
  // Its row's actions, each naming the transfer, since the address is no item (#2748).
  // One opened from the yard's log, which the yard no longer holds, takes no writes (#2795).
  const yard = traced ? transfers(Date.now(), sourceId) : held;
  const takes = yard.some((one) => one.row.key === key);
  const own = (found.row.actions ?? []).map(({ bulk: _bulk, ...one }) => ({ ...one, entity: found.row.entity ?? null }));
  const actions = takes ? own : letGo(own, key);
  // The others it counts are what the yard holds, or on a draw from the mirror what the mirror keeps.
  const problem = problemOf(found, yard, actions, sourceId, takes, shown.stay);
  const factsBlock: ViewBlock = { type: "facts", facts: [...facts, ...timesOf(found.row)].map(([label, value]) => ({ label, value, tone: null })) };
  const fact = (label: string) => facts.find(([named]) => named === label)?.[1] ?? "";
  // Once its trace is read, the way in (#2972), as the fixture's 1.17.0 build draws it; a draw from the mirror keeps the facts.
  const stepByStep = () =>
    trace === null ? null : withCalls(valuesByStepOf(key, found.about, trace, entry, shown, (at) => openingAt(at, trace, shown)), trace, found.lane, {});
  // Built for *Overview* alone: another tab, a trace of 500 entries among them, pays nothing for it.
  const overview = (): ViewBlock[] => {
    const messages = shortMessagesOf(key, flowOf(found), found.steps, shown.stay, chip === "failed", shown.part);
    // What started it and what it started (#2982), as the fixture's 1.17.0 build draws it; not from the mirror.
    const calls = traced ? callTreeOf(found, held) : null;
    const steps = stepByStep();
    return trace === null || trace.length === 0 || steps?.type !== "values_by_step"
      ? [...(problem === null ? [] : [problem]), factsBlock, messages, ...(calls === null ? [] : [calls])]
      : wayIn({
          key,
          flow: found.about.flow,
          lane: fact("Lane"),
          finished: chip !== "running" && chip !== "waiting" && chip !== "paused",
          steps,
          model: modelOf(key, found.about.flow, trace),
          problem,
          // The lead says how many messages it wrote: the short list's count.
          written: messages.type === "file_list" ? (messages.total ?? messages.files.length) : 0,
          // The way in holds the call tree in its main column.
          calls,
          log: serverLog(trace, `transfer/${key}`),
          others: yard
            .filter((one) => one.lane === found.lane && one.row.key !== key)
            .map((one) => ({ key: one.row.key, flow: flowOf(one), state: one.state, tone: TONE[one.state], started: one.started, step: one.steps[one.step - 1] ?? "" })),
        });
  };
  return page([
    // A transfer's address names a pace of its own (#2743), as the fixture's does.
    head({ title, chip, tone: TONE[chip], sub, crumbs: [{ name: key, path: null }], pace: "2s",
      // The keys under the title, on every tab (#2972), as the fixture's 1.17.0 build names them.
      keys: [
        { name: "Container", value: fact("Container") },
        { name: "Bay", value: fact("Bay") },
      ],
      actions: toolbar(found, takes),
      tabs: [
        { name: "Overview", key: "tab", value: null },
        { name: "Trace", key: "tab", value: "trace" },
        // Its messages (#2842), as the fixture's 1.13.0 build names them.
        { name: "Messages", key: "tab", value: MESSAGES_TAB },
        // What it held by step (#2862), as the fixture's 1.14.0 build names it.
        { name: "Variables", key: "tab", value: VARIABLES_TAB },
        // The same block folded (#2948), as the fixture's 1.16.0 build names it.
        { name: "Changes", key: "tab", value: CHANGES_TAB },
        // Its flow's picture (#2866), as the fixture's 1.14.0 build names it.
        { name: "Diagram", key: "tab", value: DIAGRAM_TAB },
      ] }),
    ...(trace === null ? [] : [onChanges(stepsOf(trace, found, shown), tab, found.about.flow, trace)]),
    // Its picture as a dialog (#2949), on every tab, as the fixture's 1.16.0 build sends it.
    ...(trace === null ? [] : [modelOf(key, found.about.flow, trace)].filter((block) => block !== null)),
    ...(tab === "trace"
      ? trace === null
        ? []
        : [timelineOf(trace, found, entry, shown)]
      : tab === MESSAGES_TAB
        ? [messagesOf(key, flowOf(found), found.steps, chip === "failed", shown.part)]
        : tab === VARIABLES_TAB || tab === CHANGES_TAB
          ? trace === null
            ? []
            : [
                withCalls(
                  valuesByStepOf(key, found.about, trace, entry, shown, (at) => openingAt(at, trace, shown), tab === CHANGES_TAB ? "changes" : undefined),
                  trace,
                  found.lane,
                  // The ways to the window before and back to the newest, on this tab (#2959).
                  windowLinksOf(shown, tab, trace.length),
                ),
              ]
          : tab === DIAGRAM_TAB
            ? trace === null
              ? []
              : diagramOf(found.about.flow, trace)
            : tab === RECOVER_TAB
              ? trace === null
                ? []
                : [recoveryOf(sourceId, found, trace, takes)]
            : overview()),
  ]);
}

// ---- the call tree (#2982), as the fixture's `calls.rs` draws it ----

/** How many boxes a reefer transfer weighs, as the fixture's `calls::BOXES`. */
export const BOXES = 130;
/** The line said where what started a transfer is no longer in the yard, as the fixture's `calls::GONE`. */
export const CALLS_GONE = "What started it is no longer in the yard";
/** What a reefer's group of boxes is keyed by after its own key, and a box after its reefer's, before its number. */
const GROUP = "/boxes";
const BOX = "/box-";

/**
 * Who started whom in the fake's log, by a transfer's place in it (newest 0): the fixture's rule (a rail transfer starts
 * feeders, a feeder the reefers that start after it) over the fake's lanes, which take turns, so in each nine places
 * the oldest rail starts the two feeders after it, the first feeder two reefers and the second one, and the next rail
 * one feeder, which starts none. The rest start nothing.
 */
const STARTS: Readonly<Record<number, readonly number[]>> = { 8: [7, 4], 7: [6, 3], 4: [0], 5: [1] };

/** A transfer's place in the log, from its key (`reefer-89806313` is 6); `null` for no transfer's key. */
function placeOf(key: string): number | null {
  const match = /^(rail|feeder|reefer)-(\d+)$/.exec(key);
  if (match === null) return null;
  const i = 89806319 - Number(match[2]);
  return i >= 0 && LANES[i % 3]!.toLowerCase().startsWith(match[1]!) ? i : null;
}

/** The place of what started the transfer at `i`; `null` for a top. */
function parentAt(i: number): number | null {
  const [base, m] = [i - (i % 9), i % 9];
  const up = Object.entries(STARTS).find(([, started]) => started.includes(m));
  return up === undefined ? null : base + Number(up[0]);
}

/** The places of the transfers the one at `i` started, in the order they started (the oldest first). */
const startedAt = (i: number): number[] => (STARTS[i % 9] ?? []).map((m) => i - (i % 9) + m);

/** The transfer key at place `i`. */
const keyAtPlace = (i: number) => keyAt(i, LANES[i % 3]!.split(" ")[0]!.toLowerCase());

/** The transfer at place `i` in `held`, the log; `undefined` where the log holds none there (past its end, deleted). */
const heldAt = (held: ReadonlyMap<string, Transfer>, i: number) => held.get(keyAtPlace(i));

/** Every strict descendant transfer of `one` held in `held`. */
function descendantsOf(one: Transfer, held: ReadonlyMap<string, Transfer>): Transfer[] {
  const i = placeOf(one.row.key);
  if (i === null) return [];
  const out: Transfer[] = [];
  for (const at of startedAt(i)) {
    const child = heldAt(held, at);
    if (child !== undefined) {
      out.push(child, ...descendantsOf(child, held));
    }
  }
  return out;
}

/** The loudest state among all strict descendant transfers of `one` (#3039, #3041): `failed` (`err`) over `waiting` (`warn`). */
function belowOf(one: Transfer, held: ReadonlyMap<string, Transfer>): CallRow["below"] {
  const all = descendantsOf(one, held);
  const failed = all.filter((t) => t.state === "failed").length;
  if (failed > 0) return { word: `${failed} failed under it`, tone: "err" };
  const waiting = all.filter((t) => t.state === "waiting").length;
  if (waiting > 0) return { word: `${waiting} waiting under it`, tone: "warn" };
  return undefined;
}

/** The row of `one`: its lane and flow as the chip, leading to its address; its state; when it started and how long it took. */
function callRow(one: Transfer, held: ReadonlyMap<string, Transfer>): CallRow {
  const cell = one.row.cells.find((cell) => cell?.type === "duration");
  // To the millisecond, as the fixture's 1.21.0 build says it (#3014).
  const took: ViewValue | null = cell?.type === "duration" ? { type: "length", ms: cell.seconds * 1_000, ...(typeof cell.since === "string" ? { since: cell.since } : {}) } : null;
  const below = belowOf(one, held);
  return {
    key: one.row.key,
    chip: { context: LANES.find((lane) => lane.toLowerCase().startsWith(one.lane))!, name: one.about.flow, count: null, path: `transfer/${one.row.key}` },
    state: { word: one.state, tone: TONE[one.state] },
    ...(below !== undefined ? { below } : {}),
    quiet: [{ type: "instant", at: spelled(one.started) }, ...(took === null ? [] : [took])],
  };
}

/** `row` with its children not sent, `count` of them. */
const unsentRow = (row: CallRow, count: number): CallRow => ({ ...row, unsent: { count } });

/** The row of a reefer's boxes: one, counted, leading nowhere. */
const groupOf = (one: Transfer): CallRow => ({ key: `${one.row.key}${GROUP}`, chip: { context: "Reefer lane", name: "Weigh box", count: BOXES, path: null } });

/** The rows of what the transfer `one` started, each with its own children unsent: a reefer's group of boxes, the transfers it started that the log holds. */
function childRows(one: Transfer, held: ReadonlyMap<string, Transfer>): CallRow[] {
  if (one.lane === "reefer") return [unsentRow(groupOf(one), BOXES)];
  const i = placeOf(one.row.key);
  return (i === null ? [] : startedAt(i))
    .flatMap((at) => heldAt(held, at) ?? [])
    .map((child) => {
      const n = childRows(child, held).length;
      return n === 0 ? callRow(child, held) : unsentRow(callRow(child, held), n);
    });
}

/**
 * The call tree of `found`, as the fixture's `calls::tree` draws it: the way from its top down to it, each transfer on
 * the way with what it started sent and the rest unsent; `found` marked `here`, what it started sent and their children
 * unsent. Where what started one on the way is no longer in the log, a line says so above the rest.
 */
function callTreeOf(found: Transfer, held: readonly Transfer[]): ViewBlock {
  const byKey = new Map(held.map((one) => [one.row.key, one]));
  let below: CallRow = { ...callRow(found, byKey), here: true };
  const own = childRows(found, byKey);
  if (own.length > 0) below.rows = own;
  let lost = false;
  for (let i = placeOf(found.row.key), up = i === null ? null : parentAt(i); up !== null; up = parentAt(up)) {
    const above = heldAt(byKey, up);
    if (above === undefined) {
      lost = true;
      break;
    }
    const key = below.key;
    const rows = childRows(above, byKey).map((child) => (child.key === key ? below : child));
    below = { ...callRow(above, byKey), rows };
  }
  return { type: "call_tree", rows: [...(lost ? [{ key: `${found.row.key}/lost`, line: CALLS_GONE }] : []), below] };
}

/** The boxes of the reefer `one`, each a row that leads nowhere, weighed in turn over its first 40 s: those weighed by `now` are done. */
function boxesOf(one: Transfer, now: number): CallRow[] {
  return Array.from({ length: BOXES }, (_, n) => {
    const done = one.started + ((n + 1) * 40_000) / BOXES <= now;
    return {
      key: `${one.row.key}${BOX}${n + 1}`,
      chip: { context: "Reefer lane", name: "Weigh box", count: null, path: null },
      state: done ? { word: "done", tone: "ok" } : { word: "waiting", tone: "muted" },
      // How long its weighing took, under a second for the first ones (#3014), as the fixture's 1.21.0 build.
      quiet: [{ type: "mono", text: `box ${n + 1}` }, ...(done ? [{ type: "length" as const, ms: 412 + 43 * (n + 1) }] : [])],
    };
  });
}

/**
 * The children of row `key` of a transfer's call tree (#2982), as the fixture's `page_branch` answers them: a transfer's,
 * each with its own unsent, or a reefer's boxes; none for a key of no row. `null` for another page and a source with no
 * yard; an unreachable fixture fails the read.
 */
export function fakePageBranch(source: SourceSummary | undefined, sourceId: string, address: PageAddress, key: string, now = Date.now()): CallRow[] | null {
  if (source === undefined) throw { code: "not_found", message: `no source with id "${sourceId}"`, source_id: sourceId };
  if (source.adapter_kind !== "wasm-fixture" || address.page !== FIXTURE_PAGE_ROLE) return null;
  const config = (source.config ?? {}) as Record<string, unknown>;
  if (config["fault"] === "unreachable") {
    throw { code: "unreachable", message: "the fixture was told to be unreachable", source_id: sourceId };
  }
  if (config["lanes"] !== true) return null;
  const held = logged(now, sourceId);
  const reefer = key.endsWith(GROUP) ? held.find((one) => one.row.key === key.slice(0, -GROUP.length)) : undefined;
  if (reefer !== undefined) return boxesOf(reefer, now);
  const byKey = new Map(held.map((one) => [one.row.key, one]));
  const one = byKey.get(key);
  return one === undefined ? [] : childRows(one, byKey);
}

/**
 * The yard at the fake's one instant, listing `all` (what it holds, or what the mirror keeps of it), as view state
 * `state` narrows it: every state held, a failed transfer among them.
 */
function yard(state: PageAddress["state"], sourceId: string, all: Transfer[] = transfers(Date.now(), sourceId)): SourceView {
  const tab = state["tab"]?.[0];
  const scope = state["scope"]?.[0];
  // A lane's settings (#2872): its own address has a *Settings* tab, read at a minute's pace, drawing its form, and
  // beside it the lane's history (#2876).
  const settings = tab === SETTINGS_TAB && scope !== undefined ? laneSettings(sourceId, scope, state[VERSION_KEY]?.[0]) : null;
  const [rangeValue, rangeWords] = RANGES.find(([value]) => value !== null && value === state["range"]?.[0]) ?? RANGES[0]!;
  const words = (state[ASK]?.[0] ?? "").trim().toLowerCase();
  const states = state["state"] ?? [];
  const now = yardClock(Date.now());
  const { counts: inRange, keeps } = narrowing(state, now);
  const counted = all.filter(inRange);
  const kept = all.filter(keeps);
  const table = yardTable(
    kept.map((one) => one.row),
    "No transfer started in the last 30 minutes.",
  );
  // Rows past what the mirror keeps are read from the yard's log as the reader reaches the end (#2747).
  (table as Extract<ViewBlock, { type: "table" }>).older = { more: "Older transfers", start: "The start of the yard's log." };
  // As the fixture's 1.17.0 build (#2974): the columns the reader's words are matched against, and how many rows the yard
  // and its log hold for the view state.
  const listed = table as Extract<ViewBlock, { type: "table" }>;
  listed.columns = listed.columns.map((column, c) => (SEARCHED_COLUMNS.includes(c) ? { ...column, searched: true } : column));
  listed.total = kept.length + logged(Date.now(), sourceId).slice(yardHeld).filter(keeps).length;
  if (rangeValue !== null || words !== "" || states.length > 0) {
    (table as Extract<ViewBlock, { type: "table" }>).no_match = `Searched every transfer of the ${rangeWords.toLowerCase()}: none matches.`;
  }
  const held = (one: State) => all.filter((t) => t.state === one).length;
  const counts: [string, number, "info" | "warn" | "err" | null][] = [
    ["running", held("running"), "info"],
    ["waiting", held("waiting"), "warn"],
    ["failed", held("failed"), "err"],
    ["paused", held("paused"), null],
    ["done", held("done"), null],
  ];
  return page([
    head({
      title: "Yard",
      chip: "failed",
      tone: "err",
      sub: `${all.length} transfers in 3 lanes over the last 30 minutes`,
      facts: [...counts.map(([label, n, tone]) => ({ label, value: String(n), tone })), { label: "gate", value: GATE.has("closed") ? "closed" : "open", tone: GATE.has("closed") ? "warn" : null }],
      actions: [
        {
          write_op: "source_action",
          label: "Book repair…",
          fields: [],
          confirm: null,
          primary: false,
          danger: false,
          entity: null,
          values: { id: "book_repair" },
          disabled: "Pick a transfer to book its repair.",
          with_settings: false,
          line_comments: "none",
        },
        // The gate names no item: it targets the address it is pressed on (#2749).
        gateAction(),
        ...retryAll(state["scope"]?.[0], all),
      ],
      tabs: scope === undefined ? TABS : [...TABS, SETTINGS_TAB_OF],
      ...(settings === null ? {} : { pace: laneSettingsPace() }),
    }),
    ...(settings !== null
      ? [settings]
      : tab === CHANNELS_TAB
      ? [channelsTable(sourceId, state["scope"]?.[0])]
      : tab === "lanes"
      ? [lanesTab(all)]
      : [
          { type: "text", text: "A transfer takes a step every 10 seconds. The yard keeps each for 30 minutes.", markdown: false } as ViewBlock,
          // A banner for each stopped channel a transfer in scope waits on (#2802).
          ...bannersOf(all, state["scope"]?.[0], sourceId),
          yardFilters(counted),
          table,
        ]),
  ]);
}

/**
 * *Retry all N…* on the yard's head while it is scoped to `lane` (#2801), as the fixture's `retry_all`: an action that
 * names its items, every failed transfer of that lane. None where the lane holds no failed one, or no lane is picked.
 */
function retryAll(lane: string | undefined, all: Transfer[]): ViewAction[] {
  if (lane === undefined) return [];
  const items = all.filter((one) => one.lane === lane && one.state === "failed").flatMap((one) => (one.row.entity == null ? [] : [one.row.entity]));
  if (items.length === 0) return [];
  return [action(`Retry all ${items.length}…`, "retry_transfer", { confirm: "Each runs the step it failed at again with what it had.", items })];
}

/** The yard's gate's action (#2749): open a closed gate, which asks nothing, or close an open one, which asks. */
function gateAction(): ViewAction {
  return GATE.has("closed")
    ? action("Open the gate", "open_gate")
    : action("Close the gate…", "close_gate", { confirm: "Close the yard's gate? No transfer starts until it is opened again." });
}

/** A column per lane, on a track of each kind: a fraction, pixels and a wrap width. */
const LANE_TRACKS: Size[] = [
  { type: "fraction", fr: 2 },
  { type: "pixels", px: 180 },
  { type: "wrap", px: 160 },
];

/**
 * The *Lanes* tab (#2731), as the fixture's `lanes_tab`: a side panel holding the yard's facts, beside a note on the
 * gate with its tone and the gate's action, over a column per lane, each its pace and its counts.
 */
function lanesTab(all: Transfer[]): ViewBlock {
  const closed = GATE.has("closed");
  const columns = LANE_PACES.map(([name, every], n) => {
    const lane = name.split(" ")[0]!.toLowerCase();
    const inLane = (state: State) => String(all.filter((one) => one.lane === lane && one.state === state).length);
    const facts = (["running", "waiting", "failed"] as const).map((state) => ({ label: state, value: inLane(state), tone: null }));
    return {
      width: LANE_TRACKS[n] ?? null,
      block: {
        type: "stack",
        blocks: [
          { type: "text", text: `${name}: a transfer starts every ${every} seconds.`, markdown: false },
          { type: "facts", facts },
        ],
      } satisfies ViewBlock,
    };
  });
  return {
    type: "side_panel",
    width: { type: "between", least: 180, most: 240 },
    panel: {
      type: "stack",
      blocks: [
        {
          type: "facts",
          facts: [
            { label: "lanes", value: String(LANE_PACES.length), tone: null },
            { label: "held", value: String(all.length), tone: null },
          ],
        },
        { type: "text", text: "A transfer takes a step every 10 seconds. The yard keeps each for 30 minutes.", markdown: false },
      ],
    },
    main: {
      type: "stack",
      blocks: [
        closed
          ? { type: "note", tone: "warn", actions: [gateAction()], text: "The gate is closed: no transfer starts until it is opened." }
          : { type: "note", tone: "info", actions: [gateAction()], text: "The gate is open: each lane starts a transfer at its own pace." },
        { type: "columns", columns },
      ],
    },
  };
}

/**
 * What view state `state` narrows the yard's table to at `now`: `counts`, a transfer in the lane picked, the range and
 * with the words searched for (what the pills count); `keeps`, one of those in a state pressed too (a row).
 */
function narrowing(state: PageAddress["state"], now: number): { counts: (one: Transfer) => boolean; keeps: (one: Transfer) => boolean } {
  const [, , rangeSecs] = RANGES.find(([value]) => value !== null && value === state["range"]?.[0]) ?? RANGES[0]!;
  const words = (state[ASK]?.[0] ?? "").trim().toLowerCase();
  const states = state["state"] ?? [];
  const scope = state["scope"]?.[0];
  const searched = (one: Transfer) => (state["in"]?.[0] === "container" ? one.container.toLowerCase() : one.row.key);
  const counts = (one: Transfer) =>
    (scope === undefined || one.lane === scope) && one.started >= now - rangeSecs * 1000 && (words === "" || searched(one).includes(words));
  return { counts, keeps: (one) => counts(one) && (states.length === 0 || states.includes(one.state)) };
}

/**
 * The rows of the yard's table after the row keyed `before` (empty: a table with no row, the log past what the yard
 * holds), read from its log (#2747), as the fixture's `page_older` answers and the backend draws them: narrowed as the
 * table is, newest first, at most `count`; `end` once fewer remain. `null` for an address that lists no transfers and a
 * table other than the yard's, which names none (#2773).
 */
export function fakePageOlder(source: SourceSummary | undefined, sourceId: string, address: PageAddress, table: string, before: string, count: number): PageOlder | null {
  if (source === undefined) throw { code: "not_found", message: `no source with id "${sourceId}"`, source_id: sourceId };
  if (source.adapter_kind !== "wasm-fixture" || address.page !== FIXTURE_PAGE_ROLE || address.path !== "" || table !== "") return null;
  const config = (source.config ?? {}) as Record<string, unknown>;
  if (config["fault"] === "unreachable") {
    throw { code: "unreachable", message: "the fixture was told to be unreachable", source_id: sourceId };
  }
  if (config["lanes"] !== true) return null;
  const all = logged(Date.now(), sourceId);
  const from = before === "" ? yardHeld : all.findIndex((one) => one.row.key === before) + 1;
  if (from === 0) return null;
  const { keeps } = narrowing(address.state, yardClock(Date.now()));
  const rows = all.slice(from).filter(keeps).map((one) => one.row);
  return { rows: rows.slice(0, count), end: rows.length <= count };
}

/**
 * The yard's rows keyed `keys` (#2766), as the fixture's `page_rows` answers them: each transfer the yard holds as its
 * table draws the row, whatever the view state narrows, in the order asked; a key the yard holds none of is left out.
 * `null` for an address that lists no transfers and a table other than the yard's, which names none (#2773).
 */
export function fakePageRows(source: SourceSummary | undefined, sourceId: string, address: PageAddress, table: string, keys: readonly string[]): TableRow[] | null {
  if (source === undefined) throw { code: "not_found", message: `no source with id "${sourceId}"`, source_id: sourceId };
  if (source.adapter_kind !== "wasm-fixture" || address.page !== FIXTURE_PAGE_ROLE || address.path !== "" || table !== "") return null;
  const config = (source.config ?? {}) as Record<string, unknown>;
  if (config["fault"] === "unreachable") {
    throw { code: "unreachable", message: "the fixture was told to be unreachable", source_id: sourceId };
  }
  if (config["lanes"] !== true) return null;
  const held = new Map(transfers(Date.now(), sourceId).map((one) => [one.row.key, one.row]));
  return keys.flatMap((key) => held.get(key) ?? []);
}

/** `view` saying its times in the `zone` of `source`'s config (#3002), as the fixture's `zoned`: a read and a draw alike. */
function zoned(source: SourceSummary | undefined, view: SourceView | null): SourceView | null {
  const zone = ((source?.config ?? {}) as Record<string, unknown>)["zone"];
  return view === null || typeof zone !== "string" ? view : { ...view, zone };
}

/** The view of `address` on `source`'s page, as the fixture answers it; `null` for another page. */
export const fakePageView = (source: SourceSummary | undefined, sourceId: string, address: PageAddress): SourceView | null => zoned(source, readView(source, sourceId, address));

function readView(source: SourceSummary | undefined, sourceId: string, address: PageAddress): SourceView | null {
  if (source === undefined) throw { code: "not_found", message: `no source with id "${sourceId}"`, source_id: sourceId };
  if (source.adapter_kind !== "wasm-fixture" || address.page !== FIXTURE_PAGE_ROLE) return null;
  const config = (source.config ?? {}) as Record<string, unknown>;
  if (config["fault"] === "unreachable") {
    throw { code: "unreachable", message: "the fixture was told to be unreachable", source_id: sourceId };
  }
  if (address.path.startsWith("transfer/")) {
    return transferPage(address.path.slice("transfer/".length), config["lanes"] === true, sourceId, address.state["tab"]?.[0], undefined, true, address.state);
  }
  const state = Object.fromEntries(Object.entries(address.state).filter(([key]) => FIXTURE_PAGE_STATE_KEYS.includes(key)));
  if (address.path !== "") {
    const facts = Object.entries(state).map(([label, values]) => ({ label, value: values.join(", "), tone: null }));
    return page([
      head({ title: "No such place", crumbs: [{ name: address.path, path: null }], sub: `The yard has nothing at "${address.path}".`, facts }),
      { type: "text", text: "Go back to the yard to see its lanes.", markdown: false },
    ]);
  }
  if (config["lanes"] !== true) {
    return page([
      head({ title: "Yard", chip: "off", tone: "muted", sub: "This source has no yard." }),
      yardTable([], 'Its config does not set "lanes": true, so it syncs no lanes and no transfers.'),
    ]);
  }
  const view = yard(state, sourceId);
  if (joinsPerRead === 0 || Object.keys(state).length > 0) return view;
  joined += joinsPerRead;
  const table = view.sections[0]!.blocks.find((block) => block.type === "table");
  const like = table?.type === "table" ? table.rows.at(-1) : undefined;
  if (table?.type !== "table" || like === undefined) return view;
  // Newest first: the last to join stands at the top.
  const fresh = Array.from({ length: joined }, (_, n) => {
    const key = `joined-${joined - n}`;
    return { ...like, key, path: `transfer/${key}`, entity: `${sourceId}:${key}` };
  });
  table.rows = [...fresh, ...table.rows];
  return view;
}

/** How many of the newest transfers the fake mirror keeps whatever their state, as the fixture's sync keeps 5 a lane. */
const MIRROR_NEWEST = 5;

/** The transfers the fake mirror holds: every one not done, and the newest few. */
function mirrored(sourceId: string): Transfer[] {
  return transfers(Date.now(), sourceId).filter((one, n) => n < MIRROR_NEWEST || one.state !== "done");
}

/**
 * The view of `address` on `source`'s page drawn from the fake mirror (#2738), as the fixture's `page_draw` draws it:
 * the yard from the transfers its sync keeps (every one not done, and the newest few), a transfer's address from its
 * record; `null` where the mirror draws nothing: another page, a source with no yard, a transfer the mirror lacks, a
 * place the fixture does not know. Pure: a source that does not answer is drawn all the same.
 */
export const fakePageDraw = (source: SourceSummary | undefined, address: PageAddress): SourceView | null => zoned(source, drawnView(source, address));

function drawnView(source: SourceSummary | undefined, address: PageAddress): SourceView | null {
  if (source === undefined || source.adapter_kind !== "wasm-fixture" || address.page !== FIXTURE_PAGE_ROLE) return null;
  const config = (source.config ?? {}) as Record<string, unknown>;
  if (config["lanes"] !== true) return null;
  const mirror = mirrored(source.id);
  if (address.path.startsWith("transfer/")) {
    const key = address.path.slice("transfer/".length);
    return mirror.some((one) => one.row.key === key) ? transferPage(key, true, source.id, address.state["tab"]?.[0], mirror, false, address.state) : null;
  }
  if (address.path !== "") return null;
  return yard(Object.fromEntries(Object.entries(address.state).filter(([key]) => FIXTURE_PAGE_STATE_KEYS.includes(key))), source.id, mirror);
}

/**
 * The rail of `source`'s page (#2735), as the fixture answers it: a group *Lanes* that opens the *Lanes* tab, and a row
 * per lane that opens the table scoped to it, each marked by the tone of what most asks for a person in it. A source
 * with no yard has no rows; another page has no rail.
 */
export function fakePageRail(source: SourceSummary | undefined, sourceId: string, page: string): PageRail | null {
  if (source === undefined) throw { code: "not_found", message: `no source with id "${sourceId}"`, source_id: sourceId };
  if (source.adapter_kind !== "wasm-fixture" || page !== FIXTURE_PAGE_ROLE) return null;
  const config = (source.config ?? {}) as Record<string, unknown>;
  if (config["fault"] === "unreachable") {
    throw { code: "unreachable", message: "the fixture was told to be unreachable", source_id: sourceId };
  }
  if (config["lanes"] !== true) return { rows: [], counts: [] };
  return yardRail(sourceId, transfers(Date.now(), sourceId));
}

/**
 * The rail of `source`'s page drawn from the fake mirror (#2739), as the fixture's `rail_draw` draws it: the rows and
 * counts of the transfers its sync keeps; `null` for another page or a source that never synced (no yard). Pure: a
 * source that does not answer is drawn all the same.
 */
export function fakeRailDraw(source: SourceSummary | undefined, page: string): PageRail | null {
  if (source === undefined || source.adapter_kind !== "wasm-fixture" || page !== FIXTURE_PAGE_ROLE) return null;
  const config = (source.config ?? {}) as Record<string, unknown>;
  return config["lanes"] === true ? yardRail(source.id, mirrored(source.id)) : null;
}

/** The yard's rail over `all`: the group *Lanes*, a row per lane, each marked and counted. */
function yardRail(sourceId: string, all: Transfer[]): PageRail {
  const mark = (of: Transfer[]): Tone | null => {
    const state = (["failed", "waiting", "running"] as const).find((one) => of.some((t) => t.state === one));
    return state === undefined ? null : TONE[state];
  };
  // Three columns (#2736): running, waiting, failed, each opening its scope with that state's pill on.
  const counts = (of: Transfer[], lane: [string, string] | null): RailCount[] =>
    (["running", "waiting", "failed"] as const).map((state) => {
      const count = of.filter((t) => t.state === state).length;
      const noun = count === 1 ? "transfer" : "transfers";
      return {
        tone: TONE[state],
        count,
        title: `${count} ${state} ${noun} in ${lane === null ? "the yard" : lane[1]}`,
        path: "",
        state: lane === null ? { state: [state] } : { scope: [lane[0]], state: [state] },
        // The failed ones are the reader's to read (#3020).
        ...(state === "failed" ? { unread: { kind: "transfer", tone: TONE[state] } } : {}),
      };
    });
  const lanes: RailRow[] = LANES.map((name) => {
    const key = name.split(" ")[0]!.toLowerCase();
    const of = all.filter((t) => t.lane === key);
    // The lane is the transfers' parent (#2753): its menu offers *Keep finished…*.
    return { key, label: name, tone: mark(of), path: "", state: { scope: [key] }, rows: [], folded: false, counts: counts(of, [key, name]), entity: `${sourceId}:lane-${key}` };
  });
  return {
    rows: [{ key: "lanes", label: "Lanes", tone: mark(all), path: "", state: { tab: ["lanes"] }, rows: lanes, folded: false, counts: counts(all, null) }],
    counts: counts(all, null),
    unread: fakeUnread(sourceId),
  };
}

/** The reader's marks on the fake's transfers (#3020), by entity id: the press's instant. */
const MARKS = new Map<string, string>();
let presses = 0;

/** Tests only: nothing marked. */
export function forgetFakeMarks(): void {
  MARKS.clear();
  presses = 0;
}

/** The failed transfers of the fake's mirror of `sourceId`, by entity id with their lane's. */
function failedOf(sourceId: string): { id: string; lane: string }[] {
  return mirrored(sourceId)
    .filter((one) => one.state === "failed")
    .map((one) => ({ id: `${sourceId}:${one.row.key}`, lane: `${sourceId}:lane-${one.lane}` }));
}

/** The unread numbers beside the rail, as `page_unread` answers them. */
export function fakeUnread(sourceId: string): UnreadCount[] {
  const per = new Map<string, number>();
  for (const { id, lane } of failedOf(sourceId)) if (!MARKS.has(id)) per.set(lane, (per.get(lane) ?? 0) + 1);
  return [...per].map(([parent, count]) => ({ kind: "transfer", tone: "err", parent, count }));
}

/** `mark_items_read` over the fake's failed transfers of `sources`. */
export function fakeMark(scope: ItemMarkScope, sources: readonly string[]): ItemMarks {
  const at = new Date(Date.UTC(2026, 11, 1, 12, 0, 0, ++presses)).toISOString();
  const unread = (scope.type === "page" ? sources : [scope.source_id]).flatMap(failedOf).filter(({ id }) => !MARKS.has(id));
  const items = unread
    .filter(({ id, lane }) => (scope.type === "items" ? scope.items.includes(id) : scope.type === "under" ? scope.entities.includes(lane) : true))
    .map(({ id }) => id);
  for (const id of items) MARKS.set(id, at);
  return { items, at };
}

/** `mark_items_unread`: with `at`, only that press's marks. */
export function fakeUnmark(items: readonly string[], at: string | undefined): string[] {
  return items.filter((id) => MARKS.has(id) && (at === undefined || MARKS.get(id) === at) && MARKS.delete(id));
}

/** `mark_item_opened`: the transfer `address` shows, where it was unread. */
export function fakeOpened(sourceId: string, address: PageAddress): string | null {
  const key = /^transfer\/([^/]+)$/.exec(address.path)?.[1];
  return key === undefined ? null : (fakeMark({ type: "items", source_id: sourceId, items: [`${sourceId}:${key}`] }, []).items[0] ?? null);
}

/** `items_stand`. */
export function fakeStand(sourceId: string, items: readonly string[]): ItemsStand {
  const failed = failedOf(sourceId).filter(({ id }) => items.includes(id));
  return { unread: failed.filter(({ id }) => !MARKS.has(id)).map(({ id }) => id), read: failed.filter(({ id }) => MARKS.has(id)).map(({ id }) => id) };
}

/** `view` narrowed to its unread transfers, as `page_view` answers it with the *New* pill on. */
export function fakeNarrowed<V extends { sections: SourceView["sections"] }>(view: V, sourceId: string): V {
  const unread = new Set(failedOf(sourceId).filter(({ id }) => !MARKS.has(id)).map(({ id }) => id));
  return {
    ...view,
    sections: view.sections.map((section) => ({
      ...section,
      blocks: section.blocks.map((block) => {
        if (block.type !== "table") return block;
        // Past the mirror no item has a mark, so nothing older is offered, as the backend answers it.
        const { older: _older, total: _total, ...rest } = block;
        return { ...rest, rows: block.rows.filter((row) => row.entity !== undefined && unread.has(row.entity)) };
      }),
    })),
  };
}

/**
 * A source's keep times (#2752), as the backend answers `source_keeps`: the fixture's transfers rest when done
 * (a day suggested) or failed (a week), with what the reader set in this window. Any other adapter has none.
 */
export function fakeKeeps(sources: readonly SourceSummary[], kept: ReadonlyMap<string, ReadonlyMap<string, Keep>>, sourceId: string): KindKeeps[] {
  const source = sources.find((one) => one.id === sourceId);
  if (source === undefined) throw { code: "not_found", message: `no source with id "${sourceId}"`, source_id: sourceId };
  if (source.adapter_kind !== "wasm-fixture") return [];
  const set = kept.get(sourceId);
  const state = (value: string, tone: Tone, suggested: Keep) => ({ value, tone, suggested, keep: set?.get(`transfer\0${value}`) ?? null });
  return [{ kind: "transfer", plural: "Transfers", states: [state("done", "ok", "1d"), state("failed", "err", "7d")] }];
}

/**
 * A lane's keep times (#2753), as the backend answers `parent_keeps`: the lane and each flow the yard runs, each state
 * set there or inheriting the nearest of the lane's, the source's and the adapter's suggestion. The lane must be one of
 * the fixture's.
 */
export function fakeParentKeeps(sources: readonly SourceSummary[], kept: ReadonlyMap<string, ReadonlyMap<string, Keep>>, sourceId: string, parent: string): ParentKindKeeps[] {
  const source = sources.find((one) => one.id === sourceId);
  const lanes = LANES.map((name) => `${sourceId}:lane-${name.split(" ")[0]!.toLowerCase()}`);
  if (source === undefined || source.adapter_kind !== "wasm-fixture" || !lanes.includes(parent)) {
    throw { code: "not_found", message: `no item ${parent}`, source_id: sourceId };
  }
  const set = kept.get(sourceId);
  const at = (state: string, group: string | null) => set?.get(`transfer\0${state}\0${parent}\0${group ?? ""}`) ?? null;
  const rest: [string, Tone, Keep][] = [
    ["done", "ok", "1d"],
    ["failed", "err", "7d"],
  ];
  const scope = (group: string | null) => ({
    group,
    states: rest.map(([value, tone, suggested]) => {
      const fromSource = set?.get(`transfer\0${value}`) ?? null;
      const fromParent = group === null ? null : at(value, null);
      const [inherited, from]: [Keep, KeepFrom] =
        fromParent !== null ? [fromParent, "parent"] : fromSource !== null ? [fromSource, "source"] : [suggested, "adapter"];
      return { value, tone, keep: at(value, group), inherited, from };
    }),
  });
  return [{ kind: "transfer", plural: "Transfers", group_label: "Flow", scopes: [scope(null), ...["Discharge", "Load", "Restow"].map(scope)] }];
}
