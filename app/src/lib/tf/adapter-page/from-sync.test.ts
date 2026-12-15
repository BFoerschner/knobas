/**
 * A view drawn from the mirror offers no write until the source answers (#2738, #2789): every block that carries a
 * write has it held, wherever an arrangement holds the block, and every other block is drawn as it is.
 */
import { expect, test } from "vitest";

import type { FormAction, SourceView, ViewAction, ViewBlock } from "../../ipc/entity";
import { BLOCKS_WITH_WRITES, FROM_SYNC, fromSync } from "./from-sync";

const PRESS: ViewAction = {
  write_op: "source_action",
  label: "Restart",
  fields: [],
  confirm: null,
  primary: false,
  danger: false,
  entity: null,
  values: {},
  disabled: null,
  with_settings: false,
  line_comments: "none",
};
const REFUSED: ViewAction = { ...PRESS, label: "Delete", disabled: "The adapter's own reason" };
const fact = { label: "State", value: "running", tone: null };

/** One block of every type: a block type this does not name fails the type check. */
const ONE_OF_EACH: { [T in ViewBlock["type"]]: Extract<ViewBlock, { type: T }> } = {
  facts: { type: "facts", facts: [fact] },
  text: { type: "text", text: "Hello", markdown: false },
  entities: { type: "entities", title: null, rows: [{ entity_id: null, title: "One", meta: null, tone: null, chip: null, url: null }] },
  diff: { type: "diff", files: [], truncated: false, commentable: { write_op: "comment", reply: "reply", resolve: "resolve", head: null }, gone: [] },
  log: { type: "log", text: "line", truncated: false },
  settings: {
    type: "settings",
    title: null,
    entity: "e",
    write_op: "set_setting",
    values: [{ name: "n", value: "v", inherited: false, secret: false, editable: true, description: null }],
  },
  actions: { type: "actions", actions: [PRESS, REFUSED] },
  tree: { type: "tree", trail: [], entries: [], truncated: false, url: null },
  file: { type: "file", trail: [], path: "a", text: "", language: null, size: 0, truncated: false, binary: false, url: null, sha: null, commit: null },
  page_head: { type: "page_head", crumbs: [], title: "Order 7", chip: null, tone: null, sub: null, facts: [], actions: [PRESS] },
  table: {
    type: "table",
    columns: [],
    rows: [
      { key: "a", cells: [], path: null, actions: [PRESS, REFUSED] },
      { key: "b", cells: [], path: null },
    ],
    empty: "Nothing",
    no_match: "No match",
  },
  filters: { type: "filters", pills: [], search: null, range: null, note: null },
  columns: { type: "columns", columns: [] },
  stack: { type: "stack", blocks: [] },
  panel: { type: "panel", heading: "Facts", block: { type: "text", text: "p", markdown: false } },
  lead: { type: "lead", text: "2 steps." },
  links: { type: "links", links: [{ label: "Step through it", path: "thing/1", state: { tab: ["trace"] } }] },
  side_panel: { type: "side_panel", width: null, panel: { type: "text", text: "p", markdown: false }, main: { type: "text", text: "m", markdown: false } },
  note: { type: "note", text: "Stopped", tone: null, actions: [PRESS] },
  file_list: { type: "file_list", pick: "message", files: [{ file: { key: "m-1", path: "Load/statusIn", size: 213, unchanging: true }, line: "Written by Pick" }] },
  values_by_step: {
    type: "values_by_step",
    columns: [{ label: "Lift", tone: "ok", first: 0, last: 1 }],
    writes: [{ name: "status", entry: 0, at: "2026-12-01T11:59:40.250Z", after: { type: "text", text: "lifting" } }],
    focus: 1,
  },
  picture: {
    type: "picture",
    file: { key: "model-load", path: "Load/model", content_type: "image/png", unchanging: true },
    marks: [{ x: 1, y: 2, width: 3, height: 4, label: "1", tone: "ok", state: { tab: ["trace"] } }],
  },
  timeline: {
    type: "timeline",
    entries: [{ at: "2026-12-01T11:59:40.250Z", tone: "info", heading: true, label: "Lift", text: "Step 1 of 2", chips: [{ label: "crane-4", path: "crane/crane-4", state: { tab: ["trace"] } }] }],
    total: 1204,
  },
  steps: { type: "steps", steps: [{ name: "Load", tone: "err", tip: "Load failed", state: { tab: ["trace"] } }] },
  problem: { type: "problem", heading: "Lift", detail: "The crane did not answer.", context: null, actions: [PRESS, REFUSED] },
  call_tree: {
    type: "call_tree",
    rows: [
      {
        key: "rail-1",
        chip: { context: "Rail lane", name: "Discharge", count: null, path: "transfer/rail-1" },
        state: { word: "running", tone: "info" },
        rows: [{ key: "feeder-2", here: true, chip: { context: "Feeder lane", name: "Load", count: null, path: "transfer/feeder-2" }, unsent: { count: 2 } }],
      },
    ],
  },
  form: {
    type: "form",
    item: "yard:lane-reefer",
    fields: [
      { id: "key", label: "Key", read_only: true, kind: { type: "text", value: "lane-reefer" } },
      { id: "speed", label: "Speed limit", hint: "km/h", kind: { type: "number", value: "25" } },
    ],
    save: { id: "save_lane_settings" },
    test: { id: "test_lane_settings", disabled: "The adapter's own reason" },
  },
};

const held = { ...PRESS, disabled: FROM_SYNC };

/** Each block that carries a write, as a draw from the mirror draws it: an independent, worked answer per block. */
const HELD: { [T in (typeof BLOCKS_WITH_WRITES)[number]]: ViewBlock } = {
  page_head: { ...ONE_OF_EACH.page_head, actions: [held] },
  actions: { type: "actions", actions: [held, REFUSED] },
  note: { ...ONE_OF_EACH.note, actions: [held] },
  problem: { ...ONE_OF_EACH.problem, actions: [held, REFUSED] },
  table: {
    ...ONE_OF_EACH.table,
    no_match: null,
    rows: [
      { key: "a", cells: [], path: null, actions: [held, REFUSED] },
      { key: "b", cells: [], path: null },
    ],
  },
  settings: { ...ONE_OF_EACH.settings, values: [{ ...ONE_OF_EACH.settings.values[0]!, editable: false }] },
  diff: { ...ONE_OF_EACH.diff, commentable: null },
  form: {
    ...ONE_OF_EACH.form,
    fields: [
      { id: "key", label: "Key", read_only: true, kind: { type: "text", value: "lane-reefer" } },
      { id: "speed", label: "Speed limit", hint: "km/h", read_only: true, kind: { type: "number", value: "25" } },
    ],
    save: { id: "save_lane_settings", disabled: FROM_SYNC },
    test: { id: "test_lane_settings", disabled: "The adapter's own reason" },
  },
};

const view = (blocks: ViewBlock[]): SourceView => ({
  actions: [PRESS],
  sections: [{ id: "overview", title: "Overview", count: null, deferred: false, blocks }],
});

test("a draw from the mirror holds the write of every block that carries one, and draws every other as it is", () => {
  const blocks = Object.values(ONE_OF_EACH) as ViewBlock[];
  const drawn = fromSync(view(blocks));
  expect(drawn.actions).toEqual([held]);
  drawn.sections[0]!.blocks.forEach((block, n) => {
    const expected = (HELD as Partial<Record<string, ViewBlock>>)[block.type] ?? blocks[n];
    expect(block, block.type).toEqual(expected);
  });
});

test("a block an arrangement holds has its write held too, at any depth", () => {
  const nested: ViewBlock = {
    type: "columns",
    columns: [{ width: null, block: { type: "stack", blocks: [{ type: "side_panel", width: null, panel: ONE_OF_EACH.note, main: ONE_OF_EACH.table }] } }],
  };
  expect(fromSync(view([nested])).sections[0]!.blocks[0]).toEqual({
    type: "columns",
    columns: [{ width: null, block: { type: "stack", blocks: [{ type: "side_panel", width: null, panel: HELD.note, main: HELD.table }] } }],
  });
});

// The blocks the generated types (made from the source crate's `Block`) give a write. A write is whatever names a
// `write_op`, as `refuse_writes` asks `refused` once for each `write_op` a view offers: an action wherever it sits (a
// list, a row, a single field, optional or not), a settings block's write, a diff's line comments; and a form's *Save*
// or *Test* (#2872), a source action named by its id, which `refuse_writes` asks about as `source_action`. It is looked for
// anywhere within the block, but not inside a block it arranges, which `mapBlocks` holds on its own. The source crate's
// `refuse_writes` holds exactly these, by name, with no wildcard arm; the shell's list must be the same set, or this file
// fails the type check.
type Depth = 0[];
type NamesWrite<T, D extends Depth = []> = D["length"] extends 6
  ? false
  : T extends ViewBlock
    ? false
    : T extends readonly (infer E)[]
      ? NamesWrite<E, [...D, 0]>
      : T extends object
        ? // A map by any key (a step's view state, #2792) names no field: only what it maps to can name a write.
          string extends keyof T
          ? NamesWrite<T[string], [...D, 0]>
          : "write_op" extends keyof T
            ? true
            : T extends FormAction
              ? true
              : true extends { [K in keyof T]-?: NamesWrite<T[K], [...D, 0]> }[keyof T]
                ? true
                : false
        : false;
// The block's own fields, so it is not taken for a block it arranges.
type CarriesWrite<B> = NamesWrite<Omit<B, "type">>;
type WithWrites = { [T in ViewBlock["type"]]: CarriesWrite<Extract<ViewBlock, { type: T }>> extends true ? T : never }[ViewBlock["type"]];
type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false;
const agree: Same<(typeof BLOCKS_WITH_WRITES)[number], WithWrites> = true;

test("the shell and the source crate agree on which blocks carry a write", () => {
  expect(agree).toBe(true);
  expect([...BLOCKS_WITH_WRITES].sort()).toEqual(["actions", "diff", "form", "note", "page_head", "problem", "settings", "table"]);
});
