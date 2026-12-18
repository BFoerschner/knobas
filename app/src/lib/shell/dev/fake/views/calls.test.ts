/**
 * The fake's call tree (#2982) has the shape the fixture's 1.17.0 build sends (`crates/knobas-wasm-fixture/src/calls.rs`):
 * a rail transfer starts feeders, a feeder reefers, a reefer one `Weigh box ×130` group unsent; the way down to the
 * transfer shown sent, the rest unsent. Held as the battery's clause 51 holds the fixture's: one row `here`, every key
 * apart, a branch read's too, none `here` in a branch, never `rows` beside `unsent`, a line with nothing else.
 */
import { expect, test } from "vitest";

import type { CallRow, PageAddress, ViewBlock } from "../../../../ipc/entity";
import type { SourceSummary } from "../../../../ipc/sources";
import { everyBlock } from "../../../../tf/blocks/arrange";
import { BOXES, CALLS_GONE, FIXTURE_PAGE_ROLE, fakePageBranch, fakePageView } from "./adapter-page";

const at = (path: string): PageAddress => ({ page: FIXTURE_PAGE_ROLE, path, state: {} });
/** A source of the fixture whose config turns its yard on, as the fake's `a-yard` is. */
const YARD = { id: "a-yard", adapter_kind: "wasm-fixture", config: { lanes: true } } as unknown as SourceSummary;

function treeOf(path: string): CallRow[] {
  const view = fakePageView(YARD, YARD.id, at(path))!;
  // On the way in (#2972) the tree stands in a panel of the main column.
  const trees = view.sections.flatMap((section) => section.blocks.flatMap(everyBlock)).filter((block): block is Extract<ViewBlock, { type: "call_tree" }> => block.type === "call_tree");
  expect(trees).toHaveLength(1);
  return trees[0]!.rows;
}

function branchOf(path: string, key: string): CallRow[] | null {
  return fakePageBranch(YARD, YARD.id, at(path), key);
}

/** Every row of `rows`, at any depth. */
const every = (rows: readonly CallRow[]): CallRow[] => rows.flatMap((row) => [row, ...every(row.rows ?? [])]);

/** The checks clause 51 holds a tree to, `here` rows of it: `1` for a view's tree, `0` for a branch read's answer. */
function check(rows: readonly CallRow[], here: 0 | 1, besides: ReadonlySet<string> = new Set()): void {
  const all = every(rows);
  expect(all.filter((row) => row.here === true)).toHaveLength(here);
  const keys = all.map((row) => row.key);
  expect(new Set(keys).size, "keys apart").toBe(keys.length);
  for (const key of keys) expect(besides.has(key), `${key} apart from the tree`).toBe(false);
  for (const row of all) {
    expect(row.rows !== undefined && row.unsent !== undefined, `${row.key}: rows beside unsent`).toBe(false);
    if (row.line !== undefined) expect([row.chip, row.state, row.below, row.rows, row.unsent, row.here]).toEqual([undefined, undefined, undefined, undefined, undefined, undefined]);
    else expect(row.chip, row.key).toBeDefined();
  }
}

/** The tree as keys, each indented by its depth, `*` for here, `…n` for n unsent, `×n` for a group. */
function shape(rows: readonly CallRow[], depth = 0): string[] {
  return rows.flatMap((row) => [
    `${"  ".repeat(depth)}${row.line ?? row.key}${row.here === true ? " *" : ""}${row.chip?.count ? ` ×${row.chip.count}` : ""}${row.unsent ? ` …${row.unsent.count ?? "?"}` : ""}`,
    ...shape(row.rows ?? [], depth + 1),
  ]);
}

test("a reefer three levels down: the way from its rail transfer down, itself here, its boxes one group of 130 unsent", () => {
  const rows = treeOf("transfer/reefer-89806313");
  check(rows, 1);
  expect(shape(rows)).toEqual([
    "rail-89806311",
    "  feeder-89806312",
    "    reefer-89806313 *",
    `      reefer-89806313/boxes ×${BOXES} …${BOXES}`,
    "    reefer-89806316 …1",
    "  feeder-89806315 …1",
  ]);
  const here = every(rows).find((row) => row.here === true)!;
  expect(here.chip).toMatchObject({ context: "Reefer lane", path: "transfer/reefer-89806313" });
  expect(here.state?.word).toBeTruthy();
  expect(here.quiet?.map((value) => value.type)).toEqual(["instant", "length"]);
});

test("each row on the way draws the same tree, keyed alike, the mark on itself", () => {
  const keys = (rows: CallRow[]) => every(rows).map((row) => row.key);
  const reefer = treeOf("transfer/reefer-89806313");
  const feeder = treeOf("transfer/feeder-89806312");
  check(feeder, 1);
  expect(shape(feeder)).toEqual(["rail-89806311", "  feeder-89806312 *", "    reefer-89806313 …1", "    reefer-89806316 …1", "  feeder-89806315 …1"]);
  expect(keys(feeder).every((key) => keys(reefer).includes(key))).toBe(true);
});

test("a branch read answers a reefer's boxes and a feeder's reefers, keyed apart from the tree, none here", () => {
  const tree = new Set(every(treeOf("transfer/reefer-89806313")).map((row) => row.key));
  const boxes = branchOf("transfer/reefer-89806313", "reefer-89806313/boxes")!;
  expect(boxes).toHaveLength(BOXES);
  check(boxes, 0, tree);
  expect(boxes[0]).toMatchObject({ chip: { name: "Weigh box", path: null }, quiet: [{ type: "mono", text: "box 1" }, { type: "length", ms: 455 }] });
  const reefers = branchOf("transfer/reefer-89806313", "feeder-89806315")!;
  check(reefers, 0, tree);
  expect(shape(reefers)).toEqual(["reefer-89806319 …1"]);
  expect(branchOf("transfer/reefer-89806313", "nothing-1")).toEqual([]);
});

test("where what started one on the way is no longer in the log, a line says so above the rest", () => {
  const rows = treeOf("transfer/reefer-89806166");
  check(rows, 1);
  expect(shape(rows)).toEqual([CALLS_GONE, "feeder-89806162", "  reefer-89806166 *", `    reefer-89806166/boxes ×${BOXES} …${BOXES}`]);
});

test("a row that ended well over waiting descendants carries below (#3039)", () => {
  // rail-89806302 (i=17, done) -> feeder-89806303 (i=16, done) -> reefer-89806307 (i=12, waiting) & feeder-89806306 (i=13, done) -> reefer-89806310 (i=9, waiting).
  const rows = treeOf("transfer/rail-89806302");
  check(rows, 1);
  const rail = rows[0]!;
  expect(rail.state).toEqual({ word: "done", tone: "ok" });
  expect(rail.below).toEqual({ word: "2 waiting under it", tone: "warn" });
  const feeder = rail.rows!.find((r) => r.key === "feeder-89806303")!;
  expect(feeder.state).toEqual({ word: "done", tone: "ok" });
  expect(feeder.below).toEqual({ word: "1 waiting under it", tone: "warn" });
  // The yard table carries the same `below` on its state cell (#3041).
  const yard = fakePageView(YARD, YARD.id, at(""))!;
  const table = yard.sections.flatMap((s) => s.blocks.flatMap(everyBlock)).find((b): b is Extract<ViewBlock, { type: "table" }> => b.type === "table")!;
  const tableRow = table.rows.find((r) => r.key === "rail-89806302")!;
  expect(tableRow.cells[0]).toEqual({ type: "state", word: "done", tone: "ok", below: { word: "2 waiting under it", tone: "warn" } });
});
