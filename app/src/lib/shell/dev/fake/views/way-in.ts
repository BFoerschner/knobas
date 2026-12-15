/**
 * A transfer's *Overview* as the way in (#2972), as the fixture's 1.17.0 build draws it (`crates/knobas-wasm-fixture/src/
 * way_in.rs`), laid out as the mockup's: the lead, or where it failed the problem, then the ways in, then a main column and
 * a side column. The main column holds the run, a table a row a step built from the *Variables* tab's own values by step
 * block, and what the server logged for it, the trace's first entries. The side column holds the model, inline as the
 * dialog's copy, and the other transfers of the lane. Under them the variables, each name's life, beside the messages,
 * one line each; the facts last.
 */
import type { Chip, PageLink, TableRow, Tone, ValueColumn, ViewBlock } from "../../../../ipc/entity";
import { lengthWords } from "../../../../tf/blocks/step-by-step";
import type { Entry } from "./variables";

type Values = Extract<ViewBlock, { type: "values_by_step" }>;
type Cell = TableRow["cells"][number];

const TRACE_TAB = "trace";
const CHANGES_TAB = "changes";
const MESSAGES_TAB = "messages";

/** How many of the trace's entries the server's log shows, as the fixture's `LOGGED`. */
const LOGGED = 12;
/** The side column's width, in pixels, as the mockup's. */
const SIDE = 380;

const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/** An instant of RFC 3339 as a fact says it, `11:58:35 on 1 December (UTC)`, as the fixture's `said`; anything else as handed. */
export function said(at: string): string {
  if (!/^\d{4}-\d\d-\d\dT/.test(at)) return at;
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return at;
  const two = (n: number) => String(n).padStart(2, "0");
  return `${two(when.getUTCHours())}:${two(when.getUTCMinutes())}:${two(when.getUTCSeconds())} on ${when.getUTCDate()} ${MONTHS[when.getUTCMonth()]} (UTC)`;
}

/** A step's or a pass' length in ms; `null` while it runs. */
const took = (column: ValueColumn): number | null =>
  column.began === undefined || column.ended === undefined ? null : Math.max(0, Date.parse(column.ended) - Date.parse(column.began));

/** The names step `column` wrote, in the order it first wrote each, out of the block's `writes`, as the fixture's `wrote`. */
function wrote(column: ValueColumn, writes: Values["writes"]): string[] {
  const names: string[] = [];
  for (const write of writes) if (write.entry >= column.first && write.entry <= column.last && !names.includes(write.name)) names.push(write.name);
  return names;
}

/** The run as a table (`id` `run`), a row each column of `steps`: as `way_in::run_table`. */
export function runTable(steps: Values, path: string): ViewBlock {
  const start = steps.columns[0]?.began;
  const rows = steps.columns.map((column: ValueColumn): TableRow => {
    const number = column.number ?? "";
    const passes = column.passes;
    const name = `${column.label ?? ""}${passes === undefined ? "" : ` ×${passes.length}`}`;
    const [began, ended] = [column.began, column.ended];
    const length = took(column);
    const lasted: Cell = length !== null ? { type: "length", ms: length } : began === undefined ? null : { type: "length", ms: 0, since: began };
    const pieces = (passes ?? []).flatMap((pass) => (pass.began !== undefined && pass.ended !== undefined ? [{ from: pass.began, to: pass.ended }] : []));
    const span: Cell = began === undefined ? null : { type: "span", from: began, to: ended ?? null, ...(pieces.length > 0 ? { pieces } : {}) };
    // A step that lifted called its lane's *Restow* and the crane's channel: two chips in one cell.
    const called: Chip[] = column.called === undefined || column.called.length === 0 ? [] : [...column.called, { context: "Channel", name: "CRANE_LIFT", count: null, path: null }];
    const set = wrote(column, steps.writes);
    return {
      key: `step-${number}`,
      path,
      ...(column.state === undefined ? {} : { state: column.state }),
      ...(column.tone === "err" || column.tone === "warn" || column.tone === "info" ? { tone: column.tone } : {}),
      cells: [
        { type: "mono", text: number },
        { type: "text", text: name },
        began === undefined ? null : { type: "instant", at: began },
        lasted,
        span,
        called.length === 0 ? null : { type: "chips", chips: called },
        set.length === 0 ? null : { type: "mono", text: set.join(", ") },
      ],
    };
  });
  return {
    type: "table",
    id: "run",
    columns: [
      { label: "", kind: "mono", width: { type: "pixels", px: 34 } },
      { label: "Step", kind: "text", width: { type: "between", least: 120, most: 220 } },
      { label: "Began", kind: "instant", width: { type: "pixels", px: 84 }, ...(start === undefined ? {} : { since: start }) },
      { label: "Took", kind: "length", width: { type: "pixels", px: 72 } },
      { label: "Of the run", kind: "span", width: { type: "fraction", fr: 1 } },
      { label: "It called", kind: "chip", width: { type: "between", least: 320, most: 400 } },
      { label: "It set", kind: "mono", width: { type: "between", least: 120, most: 200 } },
    ],
    rows,
    empty: "No step has run yet.",
    no_match: null,
  };
}

/**
 * What the server logged for the run, as the fixture's `server_log`: the trace's first entries as a timeline, each its
 * time, a dot in its tone, its words and its step, in a panel that links to *Trace*; knobas says the count line as the
 * panel's foot. `null` for an empty trace.
 */
export function serverLog(trace: readonly Entry[], path: string): ViewBlock | null {
  if (trace.length === 0) return null;
  return {
    type: "panel",
    heading: "What the server logged for it",
    sub: `${trace.length} ${trace.length === 1 ? "entry" : "entries"} of its trace`,
    link: { label: "every entry", path, state: { tab: [TRACE_TAB] } },
    block: {
      type: "timeline",
      entries: trace.slice(0, LOGGED).map((entry) => ({
        at: new Date(entry.at).toISOString(),
        tone: entry.tone,
        label: entry.pass === null ? `step ${entry.step}, ${entry.stepName}` : `step ${entry.step}, ${entry.stepName}, pass ${entry.pass}`,
        text: entry.text,
      })),
      ...(trace.length > LOGGED ? { total: trace.length } : {}),
    },
  };
}

/** One other transfer of the lane, as the lane's table lists it. */
export interface LaneTransfer {
  key: string;
  flow: string;
  state: string;
  tone: Tone;
  /** When it started, in milliseconds. */
  started: number;
}

/** The other transfers of the lane the yard holds (`id` `lane`), one line each: as the fixture's `same_lane`. */
function sameLane(lane: string, others: readonly LaneTransfer[]): ViewBlock {
  return {
    type: "panel",
    heading: `With the same lane, ${lane}`,
    sub: `${others.length} ${others.length === 1 ? "transfer" : "transfers"}`,
    foot: `The other transfers of the ${lane} the yard holds.`,
    block: {
      type: "table",
      id: "lane",
      columns: [
        { label: "", kind: "instant", grain: "second", width: { type: "pixels", px: 72 } },
        { label: "", kind: "state", width: { type: "pixels", px: 26 } },
        { label: "", kind: "chip", width: null },
      ],
      rows: others.map((other) => ({
        key: other.key,
        path: `transfer/${other.key}`,
        state: { tab: [TRACE_TAB] },
        cells: [
          { type: "instant", at: new Date(Math.floor(other.started / 1000) * 1000).toISOString().replace(".000Z", "Z") },
          { type: "state", word: other.state, tone: other.tone },
          // No address of its own: a press is the row's, so `J` and `K` walk the lane.
          { type: "chip", context: other.flow, name: other.key, count: null, path: null },
        ],
      })),
      empty: "No other transfer of the lane is in the yard.",
      no_match: null,
    },
  };
}

/** The lead: how many steps ran and messages were written, how often a loop ran, and that no step reported a problem. */
function lead(steps: Values, messages: number): ViewBlock {
  const ran = steps.columns.length;
  const loop = steps.columns.find((column) => column.passes !== undefined);
  const looped = loop === undefined ? "" : ` Step ${loop.number ?? ""}, ${loop.label ?? ""}, ran ${loop.passes!.length} times.`;
  return { type: "lead", text: `${ran} ${ran === 1 ? "step" : "steps"}, ${messages} ${messages === 1 ? "message" : "messages"} written.${looped} No step reported a problem.` };
}

/** The ways in, as the fixture's `ways`. */
function ways(columns: readonly ValueColumn[], path: string, finished: boolean, moved: readonly PageLink[]): ViewBlock {
  const stateOf = (column: ValueColumn | undefined) => column?.state ?? { tab: [TRACE_TAB] };
  const way = (label: string, state: Record<string, string[]>): PageLink => ({ label, path, state });
  const through = way("Step through it", stateOf(columns[0]));
  const failed = columns.find((column) => column.tone === "err");
  const links: PageLink[] = [];
  if (failed !== undefined) links.push(way("Open the step that failed", stateOf(failed)), ...moved, through);
  else {
    links.push(through);
    const loop = columns.find((column) => column.passes !== undefined);
    if (loop !== undefined) {
      const passes = loop.passes!;
      links.push(way(`The loop: ${loop.label ?? ""}, ${passes.length} passes`, stateOf(loop)));
      const slowest = passes
        .map((pass, n) => ({ pass, n, ms: took(pass) }))
        .filter((one): one is { pass: ValueColumn; n: number; ms: number } => one.ms !== null)
        .reduce<{ pass: ValueColumn; n: number; ms: number } | null>((best, one) => (best === null || one.ms > best.ms ? one : best), null);
      if (slowest !== null) links.push(way(`The slowest pass: ${slowest.n + 1} of ${passes.length}, ${lengthWords(slowest.ms)}`, stateOf(slowest.pass)));
    } else if (finished) {
      const lengths = columns.flatMap((column) => {
        const ms = took(column);
        return ms === null ? [] : [{ column, ms }];
      });
      const whole = lengths.reduce((sum, one) => sum + one.ms, 0);
      const slowest = lengths.reduce<{ column: ValueColumn; ms: number } | null>((best, one) => (best === null || one.ms > best.ms ? one : best), null);
      if (slowest !== null && whole > 0 && lengths.length > 1)
        links.push(way(`The slowest step: ${slowest.column.label ?? ""}, ${Math.floor((slowest.ms * 100 + Math.floor(whole / 2)) / whole)} % of the time`, stateOf(slowest.column)));
    }
  }
  const last = columns.at(-1);
  if (last !== undefined && failed === undefined) links.push(way(finished ? "Where it ended" : "Where it stands", stateOf(last)));
  links.push(way("What it changed", { tab: [CHANGES_TAB] }));
  return { type: "links", links };
}

/**
 * A failed transfer's problem headed as the mockup's, as the fixture's `headed`: no actions, which the head's toolbar
 * holds, and no links, which stand among the ways in and are handed back.
 */
function headed(problem: ViewBlock, columns: readonly ValueColumn[]): [ViewBlock, PageLink[]] {
  const failed = columns.find((column) => column.tone === "err");
  if (failed === undefined || problem.type !== "problem") return [problem, []];
  const ms = took(failed);
  const named = `Step ${failed.number ?? ""}, ${failed.label ?? ""}`;
  const { links, ...rest } = problem;
  return [{ ...rest, actions: [], heading: ms === null ? `${named}, failed:` : `${named}, failed after ${lengthWords(ms)}:` }, links ?? []];
}

/** What an *Overview* draws once its trace is read. */
export interface Parts {
  key: string;
  flow: string;
  /** The lane's name. */
  lane: string;
  finished: boolean;
  steps: Values;
  lives: Values;
  model: ViewBlock | null;
  problem: ViewBlock | null;
  facts: ViewBlock;
  messages: ViewBlock;
  /** What the server logged for it, a panel (`serverLog`). */
  log: ViewBlock | null;
  others: readonly LaneTransfer[];
}

/** A transfer's *Overview* (#2972), as the fixture's `way_in::overview`. */
export function overview(parts: Parts): ViewBlock[] {
  const path = `transfer/${parts.key}`;
  const { columns } = parts.steps;
  const messages = parts.messages.type === "file_list" ? parts.messages : null;
  const written = messages?.total ?? messages?.files.length ?? 0;
  // The model inline, the dialog's copy by its one file key: its panel names no link, so knobas offers *Larger*.
  const model = parts.model?.type === "picture" ? (({ dialog: _dialog, heading: _heading, ...inline }) => inline)(parts.model) : null;
  const main: ViewBlock[] = [
    { type: "panel", heading: "The run, step by step", sub: "a row opens the step in the trace", block: runTable(parts.steps, path) },
    ...(parts.log === null ? [] : [parts.log]),
  ];
  const side: ViewBlock[] = [...(model === null ? [] : [{ type: "panel", heading: `The ${parts.flow} flow`, block: model } satisfies ViewBlock]), sameLane(parts.lane, parts.others)];
  const facts = parts.facts.type === "facts" ? { ...parts.facts, facts: parts.facts.facts.map((fact) => ({ ...fact, value: said(fact.value) })) } : parts.facts;
  // A stopped transfer opens with its problem, which says what the lead would; any other with the lead.
  const [opening, moved] = parts.problem === null ? [lead(parts.steps, written), []] : headed(parts.problem, columns);
  return [
    opening,
    ways(columns, path, parts.finished, moved),
    {
      type: "columns",
      columns: [
        { width: { type: "fraction", fr: 1 }, block: { type: "stack", blocks: main } },
        { width: { type: "pixels", px: SIDE }, block: { type: "stack", blocks: side } },
      ],
    },
    {
      type: "columns",
      columns: [
        {
          width: { type: "fraction", fr: 4 },
          block: {
            type: "panel",
            heading: "Variables, from start to end",
            link: { label: "every write", path, state: { tab: [CHANGES_TAB] } },
            block: parts.lives,
          },
        },
        {
          width: { type: "fraction", fr: 3 },
          // knobas says the list's count line as the panel's foot.
          block: { type: "panel", heading: "Messages", link: { label: `all ${written}, side by side`, path, state: { tab: [MESSAGES_TAB] } }, block: parts.messages },
        },
      ],
    },
    { type: "panel", heading: "Facts", block: facts },
  ];
}
