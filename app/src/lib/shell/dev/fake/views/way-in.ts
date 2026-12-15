/**
 * A transfer's *Overview* as the way in (#2972), as the fixture's 1.17.0 build draws it (`crates/knobas-wasm-fixture/src/
 * way_in.rs`): a lead, the ways in, its problem where it stopped, and its blocks in panels. The run is a table a row a step,
 * built from the *Variables* tab's own values by step block: a row opens *Trace* at its step on a press, *Began* is said
 * from the run's start, *Took* to the millisecond, a step that reported an error takes its tone, and a step that lifted
 * names the two things it called. The model stands inline as the dialog's copy, and the other transfers of the lane
 * beside it, each opening its own *Trace*. The variables are each name's life.
 */
import type { Chip, PageLink, TableRow, Tone, ValueColumn, ViewBlock } from "../../../../ipc/entity";

type Values = Extract<ViewBlock, { type: "values_by_step" }>;

const TRACE_TAB = "trace";
const CHANGES_TAB = "changes";
const MESSAGES_TAB = "messages";

/** The words of a step's tone in its row's state cell; `null` for a step that passed. */
const toneWord = (tone: Tone): string | null => (tone === "err" ? "failed" : tone === "warn" ? "warning" : tone === "info" ? "running" : null);

/** The run as a table (`id` `run`), a row each column of `steps`: as `way_in::run_table`. */
export function runTable(steps: Values, path: string): ViewBlock {
  const start = steps.columns[0]?.began;
  const rows = steps.columns.map((column: ValueColumn): TableRow => {
    const number = column.number ?? "";
    const passes = column.passes;
    const name = `${column.label ?? ""}${passes === undefined ? "" : ` ×${passes.length}`}`;
    const [began, ended] = [column.began, column.ended];
    const took: TableRow["cells"][number] =
      began === undefined ? null : ended === undefined ? { type: "length", ms: 0, since: began } : { type: "length", ms: Math.max(0, Date.parse(ended) - Date.parse(began)) };
    const pieces = (passes ?? []).flatMap((pass) => (pass.began !== undefined && pass.ended !== undefined ? [{ from: pass.began, to: pass.ended }] : []));
    const span: TableRow["cells"][number] = began === undefined ? null : { type: "span", from: began, to: ended ?? null, ...(pieces.length > 0 ? { pieces } : {}) };
    // A step that lifted called its lane's *Restow* and the crane's channel: two chips in one cell.
    const called: Chip[] = column.called === undefined || column.called.length === 0 ? [] : [...column.called, { context: "Channel", name: "CRANE_LIFT", count: null, path: null }];
    const word = toneWord(column.tone);
    return {
      key: `step-${number}`,
      path,
      ...(column.state === undefined ? {} : { state: column.state }),
      ...(word === null ? {} : { tone: column.tone }),
      cells: [
        word === null ? null : { type: "state", word, tone: column.tone },
        { type: "text", text: number },
        { type: "text", text: name },
        began === undefined ? null : { type: "instant", at: began },
        took,
        span,
        called.length === 0 ? null : { type: "chips", chips: called },
      ],
    };
  });
  return {
    type: "table",
    id: "run",
    columns: [
      { label: "", kind: "state", width: { type: "pixels", px: 26 } },
      { label: "", kind: "text", width: { type: "pixels", px: 30 } },
      { label: "Step", kind: "text", width: { type: "between", least: 120, most: 220 } },
      { label: "Began", kind: "instant", width: { type: "pixels", px: 84 }, ...(start === undefined ? {} : { since: start }) },
      { label: "Took", kind: "length", width: { type: "pixels", px: 72 } },
      { label: "Of the run", kind: "span", width: { type: "fraction", fr: 1 } },
      { label: "It called", kind: "chip", width: { type: "between", least: 300, most: 460 } },
    ],
    rows,
    empty: "No step has run yet.",
    no_match: null,
  };
}

/** One other transfer of the lane, as the lane's table lists it. */
export interface LaneTransfer {
  key: string;
  flow: string;
  state: string;
  tone: Tone;
}

/** The other transfers of the lane the yard holds (`id` `lane`): each opens its own *Trace*, so `J` and `K` walk them there. */
function sameLane(others: readonly LaneTransfer[]): ViewBlock {
  return {
    type: "table",
    id: "lane",
    columns: [
      { label: "", kind: "state", width: { type: "pixels", px: 26 } },
      { label: "Transfer", kind: "key", width: null },
    ],
    rows: others.map((other) => ({
      key: other.key,
      path: `transfer/${other.key}`,
      state: { tab: [TRACE_TAB] },
      cells: [
        { type: "state", word: other.state, tone: other.tone },
        { type: "key", key: other.key, second: other.flow },
      ],
    })),
    empty: "No other transfer of the lane is in the yard.",
    no_match: null,
  };
}

/** The lead: how many steps ran and messages were written, and how it went. */
function lead(steps: Values, messages: number, finished: boolean): ViewBlock {
  const ran = steps.columns.length;
  const failed = steps.columns.find((column) => column.tone === "err");
  const how = failed === undefined ? "No step reported a problem." : `Step ${failed.number ?? ""}, ${failed.label ?? ""}, reported an error.`;
  const tone: Tone | null = failed !== undefined ? "err" : finished ? null : "info";
  return { type: "lead", text: `${ran} ${ran === 1 ? "step" : "steps"}, ${messages} ${messages === 1 ? "message" : "messages"} written. ${how}`, ...(tone === null ? {} : { tone }) };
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
  others: readonly LaneTransfer[];
}

/** A transfer's *Overview* (#2972): the lead, the ways in, its problem where it stopped, and its blocks in panels. */
export function overview(parts: Parts): ViewBlock[] {
  const path = `transfer/${parts.key}`;
  const { columns } = parts.steps;
  const messages = parts.messages.type === "file_list" ? parts.messages : null;
  const written = messages?.total ?? messages?.files.length ?? 0;
  const ways: PageLink[] = [{ label: "Step through it", path, state: columns[0]?.state ?? { tab: [TRACE_TAB] } }];
  const last = columns.at(-1);
  if (last !== undefined) ways.push({ label: parts.finished ? "Where it ended" : "Where it stands", path, state: last.state ?? { tab: [TRACE_TAB] } });
  ways.push({ label: "What it changed", path, state: { tab: [CHANGES_TAB] } });
  const lane: ViewBlock = { type: "panel", heading: `With the same lane, ${parts.lane}`, block: sameLane(parts.others) };
  // The model inline, the dialog's copy by its one file key: its panel names no link, so knobas offers *Larger*.
  const model = parts.model?.type === "picture" ? (({ dialog: _dialog, heading: _heading, ...inline }) => inline)(parts.model) : null;
  return [
    lead(parts.steps, written, parts.finished),
    // A stopped transfer's problem answers the lead, and the ways on stand after it.
    ...(parts.problem === null ? [] : [parts.problem]),
    { type: "links", links: ways },
    { type: "panel", heading: "The run, step by step", sub: "a row opens the step in the trace", block: runTable(parts.steps, path) },
    model === null
      ? lane
      : {
          type: "columns",
          columns: [
            { width: { type: "between", least: 320, most: 520 }, block: { type: "panel", heading: `The ${parts.flow} flow`, block: model } },
            { width: { type: "fraction", fr: 1 }, block: lane },
          ],
        },
    {
      type: "panel",
      heading: "Variables, from start to end",
      sub: "each with the step that wrote it",
      link: { label: "every write", path, state: { tab: [CHANGES_TAB] } },
      foot: "From what the transfer started with to the last entry read.",
      block: parts.lives,
    },
    {
      type: "panel",
      heading: "Messages",
      // The list says itself how many of how many it shows.
      link: { label: `all ${written}, side by side`, path, state: { tab: [MESSAGES_TAB] } },
      block: parts.messages,
    },
    { type: "panel", heading: "Facts", block: parts.facts },
  ];
}
