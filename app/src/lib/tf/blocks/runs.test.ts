/**
 * A column whose entries are not one run (#2964): an item that ran two paths at once. `Lift`'s entries are 1, 2 and 5,
 * `Scan`'s 3, 4 and 6. Each view finds a write's, a pick's and `stands`' column by the runs, and *At a step* shows what
 * stood after a column's last entry, what the other path wrote before it included.
 */
import { expect, test } from "vitest";

import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import { loopParts } from "./loop-own";
import { cutTo } from "./runs";
import { panelOf } from "./step-panel";
import { gridCells } from "./values-grid";
import { atColumn } from "./values-views";
import { openRow, passRows, passWords, runLength, stepRows, timesWords } from "./step-by-step";
import { flatBlock, focusColumn, heldAt, placedWrites, standsColumn, valueRows, type ValuesBlock } from "./values-by-step";

const said = (words: string): HeldValue => ({ type: "text", text: words });
const words = (value: HeldValue | undefined) => (value?.type === "text" ? value.text : null);
const write = (name: string, entry: number, before: string | null, after: string, local?: string): ValueWrite => ({
  name, entry, at: `2026-12-01T12:00:${String(entry).padStart(2, "0")}Z`,
  ...(local === undefined ? {} : { local }),
  ...(before === null ? {} : { before: said(before) }),
  after: said(after),
});
const runs = (...pairs: [number, number][]) => pairs.map(([first, last]) => ({ first, last }));

const COLUMNS: ValueColumn[] = [
  { label: "Berth", tone: "ok", first: 0, last: 0 },
  { label: "Lift", tone: "ok", first: 1, last: 5, runs: runs([1, 2], [5, 5]) },
  { label: "Scan", tone: "ok", first: 3, last: 6, runs: runs([3, 4], [6, 6]) },
  { label: "Stack", tone: "ok", first: 7, last: 7 },
];
const BLOCK: ValuesBlock = {
  type: "values_by_step",
  columns: COLUMNS,
  writes: [
    write("status", 0, null, "berthing"),
    write("crane", 1, null, "STS-1"),
    write("status", 2, "berthing", "lifting"),
    write("reader", 3, null, "RDR-1"),
    write("status", 4, "lifting", "scanning"),
    write("crane", 5, "STS-1", "STS-2"),
    write("status", 6, "scanning", "scanned"),
    write("status", 7, "scanned", "stacked"),
  ],
  focus: 4,
  stands: 5,
};
const rowOf = (name: string) => valueRows(BLOCK).find((row) => row.name === name)!;

test("a write falls in the column whose runs hold its entry, though another path's column began after it", () => {
  expect(placedWrites(BLOCK).map(({ write: { entry }, column }) => [entry, column])).toEqual([
    [0, 0], [1, 1], [2, 1], [3, 2], [4, 2], [5, 1], [6, 2], [7, 3],
  ]);
});

test("focus and stands open the column whose runs hold them", () => {
  expect(focusColumn(BLOCK)).toBe(2);
  expect(standsColumn(BLOCK)).toBe(1);
  expect(standsColumn({ ...BLOCK, stands: 6 })).toBe(2);
});

test("At a step: what stood after the column's last entry, what the other path wrote before it included", () => {
  // Lift ends at entry 5: Scan set `status` at 4, after Lift last set it at 2.
  expect(words(heldAt(rowOf("status"), 1, COLUMNS).value)).toBe("scanning");
  expect(words(heldAt(rowOf("status"), 2, COLUMNS).value)).toBe("scanned");
  // Scan ends at entry 6, after Lift's second crane.
  expect(words(heldAt(rowOf("crane"), 2, COLUMNS).value)).toBe("STS-2");
  const lift = atColumn(valueRows(BLOCK), 1, COLUMNS);
  // A name the column wrote says what it left, and what stood after its last entry where the other path wrote it later.
  expect(lift.wrote.map(({ row, writes, left, stands }) => [row.name, writes, left.kind === "set" ? words(left.value) : null, words(stands?.value), stands?.by.column ?? null])).toEqual([
    ["crane", 2, "STS-2", null, null],
    ["status", 1, "lifting", "scanning", 2],
  ]);
  expect(lift.own.map(({ row, value, by }) => [row.name, words(value), by?.column])).toEqual([["reader", "RDR-1", 2]]);
});

test("the grid draws a row's writes column by column, though they go back and forth between two paths", () => {
  expect(gridCells(rowOf("status"), 4).map(({ at, kind }) => [at, kind])).toEqual([
    [0, "set"], [1, "set"], [2, "set"], [3, "set"],
  ]);
  // Scan sets `gate` at entry 3, Lift at 5: Stack's cell runs on Lift's, the later, though Scan's column comes after.
  const gate = valueRows({ columns: COLUMNS, writes: [write("gate", 3, null, "A"), write("gate", 5, "A", "B")] })[0]!;
  const cells = gridCells(gate, 4);
  expect(cells.map((cell) => [cell.at, cell.kind, "value" in cell ? words(cell.value) : null])).toEqual([
    [0, "none", null], [1, "set", "B"], [2, "set", "A"], [3, "holds", "B"],
  ]);
});

test("a pick opens the step whose runs hold its entry, and a step is still picked by its first", () => {
  const rows = stepRows(BLOCK);
  expect(rows.map(({ key }) => key)).toEqual(["0", "1", "3", "7"]);
  expect(openRow(rows, "5")?.step.column.label).toBe("Lift");
  expect(openRow(rows, "3")?.step.column.label).toBe("Scan");
  expect(openRow(rows, "6")?.step.column.label).toBe("Scan");
});

test("the panel says a value is set here only where the open step's runs hold its write", () => {
  const panel = panelOf(BLOCK, openRow(stepRows(BLOCK), "1"));
  expect(panel.values.map(({ name, value, here, since }) => [name, words(value), here, since])).toEqual([
    ["crane", "STS-2", true, null],
    ["reader", "RDR-1", false, "since Scan"],
    ["status", "scanning", false, "since Scan"],
  ]);
});

test("a loop's passes are found by their runs, and another path's write between them is none of the loop's", () => {
  const loop: ValueColumn = {
    label: "Weigh", tone: "ok", first: 1, last: 6, runs: runs([1, 2], [5, 6]), loop: "once for each box",
    passes: [
      { number: "1", tone: "ok", first: 1, last: 5, runs: runs([1, 1], [5, 5]) },
      { number: "2", tone: "ok", first: 2, last: 6, runs: runs([2, 2], [6, 6]) },
    ],
  };
  const writes = [1, 2, 3, 5, 6].map((entry) => write("box", entry, null, String(entry)));
  const parts = loopParts(writes, loop);
  expect(parts.passes.map((pass) => pass.map(({ entry }) => entry))).toEqual([[1, 5], [2, 6]]);
  expect(parts.own.flat()).toEqual([]);
});

test("a loop's own entries before its first pass are cut to its runs there, and the columns stand by their first", () => {
  const loop: ValueColumn = {
    label: "Weigh", tone: "ok", first: 1, last: 8, runs: runs([1, 2], [5, 8]), loop: "once for each box",
    passes: [{ number: "1", tone: "ok", first: 6, last: 8 }],
  };
  const flat = flatBlock({ type: "values_by_step", columns: [loop, { label: "Scan", tone: "ok", first: 3, last: 4 }], writes: [], focus: 3 });
  expect(flat.columns.map(({ label, number, first, last, runs }) => [label ?? number, first, last, runs])).toEqual([
    ["Weigh", 1, 5, runs([1, 2], [5, 5])],
    ["Scan", 3, 4, undefined],
    ["1", 6, 8, undefined],
  ]);
  expect(cutTo(loop, 3, 4)).toBeNull();
  expect(cutTo(loop, 2, 6)).toMatchObject({ first: 2, last: 6, runs: runs([2, 2], [5, 6]) });
});

test("a loop's passes that interleave keep their runs apart when flattened, and its own entry goes to the last pass begun before it", () => {
  const scan: ValueColumn = {
    label: "Scan", tone: "ok", first: 3, last: 9, runs: runs([3, 4], [6, 9]), loop: "once for each reader",
    passes: [
      { label: "RDR-1", tone: "ok", first: 3, last: 6, runs: runs([3, 3], [6, 6]) },
      { label: "RDR-2", tone: "ok", first: 4, last: 4 },
      { label: "RDR-3", tone: "ok", first: 8, last: 9 },
    ],
  };
  const flat = flatBlock({ ...BLOCK, columns: [COLUMNS[0]!, COLUMNS[1]!, scan, { label: "Stack", tone: "ok", first: 10, last: 10 }] });
  expect(flat.columns.map(({ label, first, last, runs }) => [label, first, last, runs])).toEqual([
    ["Berth", 0, 0, undefined],
    ["Lift", 1, 5, runs([1, 2], [5, 5])],
    ["RDR-1", 3, 6, runs([3, 3], [6, 6])],
    ["RDR-2", 4, 7, runs([4, 4], [7, 7])],
    ["RDR-3", 8, 9, undefined],
    ["Stack", 10, 10, undefined],
  ].sort((a, b) => (a[1] as number) - (b[1] as number)));
  const all = flat.columns.flatMap((column) => (column.runs ?? [{ first: column.first, last: column.last }]).map((run) => [run.first, run.last] as const));
  for (const [n, [first, last]] of all.entries()) for (const [, [from, to]] of [...all.entries()].filter(([m]) => m !== n)) expect(last < from || first > to, `${first}-${last} and ${from}-${to}`).toBe(true);
  const placed = placedWrites({ columns: flat.columns, writes: [write("box", 6, null, "1"), write("box", 7, "1", "2")] });
  expect(placed.map(({ column }) => flat.columns[column]!.label)).toEqual(["RDR-1", "RDR-2"]);
});

test("a loop's own entry after its pass stands in that pass's column, not in the other path's that began between", () => {
  const scan: ValueColumn = {
    label: "Scan", tone: "ok", first: 1, last: 7, runs: runs([1, 2], [6, 7]), loop: "once for each reader",
    passes: [{ number: "1", tone: "ok", first: 1, last: 2 }],
  };
  const lift: ValueColumn = { label: "Lift", tone: "ok", first: 3, last: 5 };
  const flat = flatBlock({ type: "values_by_step", columns: [scan, lift], writes: [], focus: 1 });
  expect(flat.columns.map(({ label, number }) => label ?? number)).toEqual(["1", "Lift"]);
  const placed = placedWrites({ columns: flat.columns, writes: [write("index", 4, null, "1"), write("index", 7, "1", "2")] });
  expect(placed.map(({ column }) => column)).toEqual([1, 0]);
});

test("a loop counts its passes over all of its runs: ×3, and its third is pass 3 of 3", () => {
  const loop: ValueColumn = {
    label: "Weigh", tone: "ok", first: 1, last: 9, runs: runs([1, 2], [5, 6], [9, 9]), loop: "once for each box",
    passes: [
      { number: "1", tone: "ok", first: 1, last: 2 },
      { number: "2", tone: "ok", first: 5, last: 6 },
      { number: "3", tone: "ok", first: 9, last: 9 },
    ],
  };
  const block = { columns: [loop, { label: "Scan", tone: "ok" as const, first: 3, last: 8, runs: runs([3, 4], [7, 8]) }] };
  const [weigh] = stepRows(block);
  expect(timesWords(weigh!.column, undefined)).toBe("×3");
  expect(passRows(weigh!, undefined).map(({ pass }) => passWords(pass!))).toEqual(["pass 1 of 3", "pass 2 of 3", "pass 3 of 3"]);
});

test("a step of the other path that still runs ends the run at now", () => {
  const at = (s: number) => `2026-12-01T12:00:${String(s).padStart(2, "0")}Z`;
  const columns: ValueColumn[] = [
    { label: "Lift", tone: "info", first: 0, last: 5, runs: runs([0, 1], [5, 5]), began: at(0) },
    { label: "Scan", tone: "ok", first: 2, last: 4, began: at(10), ended: at(20) },
  ];
  expect(runLength(columns, Date.parse(at(59)))).toEqual({ from: Date.parse(at(0)), to: Date.parse(at(59)) });
});

test("the run ends with the step that ended last, though another path's began after it", () => {
  const at = (s: number) => `2026-12-01T12:00:${String(s).padStart(2, "0")}Z`;
  const columns: ValueColumn[] = [
    { label: "Lift", tone: "ok", first: 0, last: 5, runs: runs([0, 1], [5, 5]), began: at(0), ended: at(30) },
    { label: "Scan", tone: "ok", first: 2, last: 4, began: at(10), ended: at(20) },
  ];
  expect(runLength(columns, Date.parse(at(59)))).toEqual({ from: Date.parse(at(0)), to: Date.parse(at(30)) });
});
