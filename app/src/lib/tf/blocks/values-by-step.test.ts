/** What a *values by step* block says of each name, and the grid's cells and scroll (#2862), without drawing it. */
import { expect, test } from "vitest";

import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import { cellTip, columnEdges, columnWidth, gridCells, gridWidth, NAMES, scrolledOver, scrolledTo, widened } from "./values-grid";
import { focusColumn, heldAt, ownWords, sinceBefore, valueRows, windowLinks, writesIn, type ValueRow } from "./values-by-step";

const said = (words: string): HeldValue => ({ type: "text", text: words });
const column = (label: string, first: number, last = first): ValueColumn => ({ label, tone: "ok", first, last });
/** A write of `name` at `entry`, from `before` to `after`; `null` for no value. */
const write = (name: string, entry: number, before: string | null, after: string | null, local?: string): ValueWrite => ({
  name, entry, at: "2026-12-01T11:59:40.250Z",
  ...(local === undefined ? {} : { local }),
  ...(before === null ? {} : { before: said(before) }),
  ...(after === null ? {} : { after: said(after) }),
});
const words = (value: HeldValue | undefined) => (value?.type === "text" ? value.text : null);

/** Three steps over entries 3 to 8, and what stood before them. */
const COLUMNS = [column("Map", 3, 4), column("Send", 5, 7), column("Confirm", 8)];
const BLOCK = {
  columns: COLUMNS,
  before: { label: "Before entry 1", values: [{ name: "status", value: said("new") }, { name: "idle", value: said("still") }] },
  writes: [
    write("status", 2, "new", "valid"),
    write("status", 4, "valid", "mapped"),
    write("tries", 5, null, "1", "local to path A"),
    write("tries", 5, null, "7", "local to path B"),
    write("tries", 6, "1", "2", "local to path A"),
    write("tries", 8, "2", null, "local to path A"),
    write("Order", 8, null, "4711"),
  ],
};
const rowOf = (name: string, local?: string): ValueRow => valueRows(BLOCK).find((row) => row.name === name && row.local === local)!;

const passes = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, n) => column(String(from + n), (from + n) * 4, (from + n) * 4 + 3));

test("a row is a name with its line: own names first, each group sorted, and two paths' local ones of one name apart", () => {
  expect(valueRows(BLOCK).map(({ name, local }) => [name, local])).toEqual([
    ["idle", undefined], ["Order", undefined], ["status", undefined],
    ["tries", "local to path A"], ["tries", "local to path B"],
  ]);
  expect(new Set(valueRows(BLOCK).map(({ key }) => key)).size).toBe(5);
  expect(writesIn(rowOf("tries", "local to path A"), 1).map(({ after }) => words(after))).toEqual(["1", "2"]);
});

test("what a name holds once a column is over, and the write that left it so", () => {
  const at = (row: ValueRow, n: number) => {
    const { value, by } = heldAt(row, n, COLUMNS);
    return [words(value), by?.write.entry ?? null, by?.column ?? null];
  };
  // Written once before the first column, then in the first.
  expect([-1, 0, 2].map((n) => at(rowOf("status"), n))).toEqual([["valid", 2, -1], ["mapped", 4, 0], ["mapped", 4, 0]]);
  expect(at(rowOf("idle"), 2)).toEqual(["still", null, null]);
  expect([0, 1, 2].map((n) => at(rowOf("tries", "local to path A"), n))).toEqual([[null, null, null], ["2", 6, 1], [null, 8, 2]]);
});

test("the block opens on the column its focus falls in", () => {
  expect(focusColumn({ columns: COLUMNS, focus: 6 })).toBe(1);
  expect(focusColumn({ columns: COLUMNS })).toBe(2);
  expect(focusColumn({ columns: [] })).toBe(-1);
});

test("a row's cells cover each column once: a value where it was set, a stretch while it holds, a mark where it's gone", () => {
  const cells = (name: string, local?: string) => gridCells(rowOf(name, local), 3).map((cell) => (cell.kind === "set" ? `${words(cell.value)} ${cell.sets}x` : cell.kind === "gone" ? "gone" : `${cell.kind} ${cell.span}`));
  expect(cells("status")).toEqual(["mapped 1x", "holds 2"]);
  expect(cells("idle")).toEqual(["holds 3"]);
  expect(cells("Order")).toEqual(["none 2", "4711 1x"]);
  expect(cells("tries", "local to path A")).toEqual(["none 1", "2 2x", "gone"]);
  const status = gridCells(rowOf("status"), 3)[0]!;
  expect(cellTip(status)).toBe("mapped\nIt was valid.");
});

test("a name gone and set anew in one column is a new value: its line ends there, and it's no change of what it was", () => {
  const columns = [column("6", 0, 3), column("7", 4, 7)];
  const [row] = valueRows({ columns, writes: [write("gross", 2, null, "512 kg", "local to Weigh"), write("gross", 4, "512 kg", null, "local to Weigh"), write("gross", 6, null, "300 kg", "local to Weigh")] });
  const cell = gridCells(row!, 2)[1]!;
  expect(cell).toMatchObject({ kind: "set", sets: 1, ended: true, gone: false });
  expect(cellTip(cell)).toBe("300 kg\nOne before it is gone here.\nIt was 512 kg.");
});

test("what a write took the place of is what the write says, as the other views have it", () => {
  // The values before say one thing and the first write another: the write's word stands, with none where it says none.
  const of = (first: ValueWrite) => {
    const [row] = valueRows({ columns: COLUMNS, before: { label: "Start", values: [{ name: "s", value: said("booked") }] }, writes: [first] });
    return cellTip(gridCells(row!, 3).find((cell) => cell.kind === "set" || cell.kind === "gone")!);
  };
  expect(of(write("s", 5, null, "sent"))).toBe("sent");
  expect(of(write("s", 5, "valid", "sent"))).toBe("sent\nIt was valid.");
  expect(of(write("s", 5, "valid", null))).toBe("Gone here. It was valid.");
});

test("a value the adapter cut says so in each tip it stands in", () => {
  const cut: HeldValue = { type: "text", text: "00001;", cut: true };
  const [row] = valueRows({ columns: COLUMNS, writes: [{ ...write("list", 3, null, "x"), after: cut }, { ...write("list", 8, "x", "short"), before: cut }] });
  const [set, holds, next] = gridCells(row!, 3).map(cellTip);
  expect(set).toBe("00001; (cut by the source)");
  expect(holds).toBe("Still 00001; (cut by the source)");
  expect(next).toBe("short\nIt was 00001; (cut by the source).");
  const [gone] = valueRows({ columns: COLUMNS, writes: [{ ...write("list", 3, "x", null), before: cut }] });
  expect(cellTip(gridCells(gone!, 3)[0]!)).toBe("Gone here. It was 00001; (cut by the source).");
});

test("a column keeps its width whatever joins, and the grid opens with the focus in view", () => {
  const tracks = { before: "Before entry 1", columns: COLUMNS };
  const [step, pass] = [columnWidth("Map to IDoc"), columnWidth("B03")];
  expect(pass).toBeLessThan(step);
  const whole = NAMES + step + columnWidth("Map") + 2 * step;
  expect(scrolledTo(tracks, 2, whole)).toBe(0);
  expect(scrolledTo(tracks, 2, whole - 100)).toBe(100);
  expect(scrolledTo(tracks, 0, whole - 100), "a column in view already").toBe(0);
  expect(columnEdges({ before: "T-1", columns: COLUMNS })[0]!.left, "the column before the first goes by its label too").toBe(columnWidth("T-1"));
});

test("a window that slid on leaves the columns in view where they are", () => {
  const was = { before: "Before entry 1", columns: passes(10, 40) };
  const width = columnWidth("10");
  // Pass 10 and half of 11 fell out at the start, 41 joined.
  const now = { before: "Before entry 1", columns: [{ ...column("11", 46, 47) }, ...passes(12, 41)] };
  expect(scrolledOver(900, was, now)).toBe(900 - width);
  // The one at the left edge fell out: the next one in view stays where it is.
  expect(scrolledOver(200, was, now)).toBe(200 - width);
  // Columns that join at the end move nothing.
  expect(scrolledOver(900, was, { before: "Before entry 1", columns: passes(10, 43) })).toBe(900);
  // The first window brings what stood before it.
  expect(scrolledOver(900, { ...was, before: undefined }, was)).toBe(900 + columnWidth("Before"));
});

test("a column is wider for a chip only as long as the grid still fits its box", () => {
  const tracks = { before: undefined, columns: passes(1, 4) };
  const room = gridWidth(tracks) + 100;
  const wider = widened(tracks, new Map([[2, 60], [1, 70]]), room);
  expect([...wider], "in the columns' order, and what no longer fits stays as it is").toEqual([[tracks.columns[1]!.first, 70]]);
  expect(gridWidth({ ...tracks, wider })).toBe(room - 30);
  expect(columnEdges({ ...tracks, wider }).map(({ left }) => left - columnEdges(tracks)[0]!.left)).toEqual([0, 104, 278, 382]);
});

test("what stood before the first column is said since when, in the label's words", () => {
  expect(["Start", "Before entry 27", "SAP start", "B03", undefined].map(sinceBefore)).toEqual(["since start", "since before entry 27", "since SAP start", "since B03", "since before"]);
});

test("a window's links lead to the address with each one's state, earlier first, and nowhere off a page (#2959)", () => {
  const hrefAt = (state: Record<string, string[]>): string => `#/page?${new URLSearchParams(Object.entries(state).map(([key, [value]]) => [key, value!])).toString()}`;
  const earlier = { label: "Read the 500 before", state: { tab: ["variables"], from: ["0"] } };
  const later = { label: "Read the newest" };
  expect(windowLinks({ earlier, later }, hrefAt)).toEqual([
    { label: "Read the 500 before", href: "#/page?tab=variables&from=0" },
    { label: "Read the newest", href: "#/page?" },
  ]);
  expect(windowLinks({ later }, hrefAt)).toEqual([{ label: "Read the newest", href: "#/page?" }]);
  expect(windowLinks({}, hrefAt)).toEqual([]);
  expect(windowLinks({ earlier, later }, null), "a detail has no view state to lead by").toEqual([]);
});

test("the item's own values are said in knobas' words by the kind, or in the source's where it hands its own (#2976)", () => {
  expect(ownWords({}, "transfer")).toEqual({ heading: "Values of the transfer", title: "Show the transfer's values beside the steps", choice: "The transfer's values" });
  expect(ownWords({ values: "Process variables" }, "process")).toEqual({ heading: "Process variables", title: "Show the process variables beside the steps", choice: "Process variables" });
  expect(ownWords({ values: "BPMN variables" }, "process").title, "a capital that names something stays").toBe("Show the BPMN variables beside the steps");
});
