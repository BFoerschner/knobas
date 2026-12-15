/** What the *At a step* and *Changes* views of a *values by step* block draw (#2863), without drawing it. */
import { expect, test } from "vitest";

import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import { valueRows } from "./values-by-step";
import { atColumn, changesOf, firstView, narrowed, pickedColumn, slidBy } from "./values-views";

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
const passes = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, n) => column(String(from + n), (from + n) * 4, (from + n) * 4 + 3));

/** Two passes: `gross` goes and is set anew in the second, `tries` is local to two paths. */
const BLOCK = {
  columns: [column("6", 24, 27), column("7", 28, 31)],
  before: { label: "Before entry 24", values: [{ name: "carrier", value: said("Nordhafen") }, { name: "status", value: said("new") }] },
  writes: [
    write("status", 23, "new", "opened"),
    write("gross", 25, null, "512 kg", "local to Weigh"),
    write("tries", 26, null, "1", "local to path A"),
    write("tries", 26, null, "4", "local to path B"),
    write("gross", 28, "512 kg", null, "local to Weigh"),
    write("status", 29, "opened", "weighing"),
    write("status", 29, "weighing", "weighed"),
    write("gross", 30, null, "300 kg", "local to Weigh"),
  ],
};
const at = (n: number) => {
  const { wrote, own, local, held } = atColumn(valueRows(BLOCK), n, BLOCK.columns);
  return {
    wrote: wrote.map(({ row, left, writes }) => [row.name, words(left.was), left.kind === "gone" ? null : words(left.value), left.kind === "gone" || left.gone, writes]),
    kept: [...own, ...local].map(({ row, value, by }) => [row.name, row.local ?? null, words(value), by?.column ?? null]),
    held,
  };
};

test("every write is a change, in the order they happened, with its column and a key of its own", () => {
  const changes = changesOf(BLOCK);
  expect(changes.map(({ write: w, column: c }) => [w.name, w.entry, c])).toEqual([
    ["status", 23, -1], ["gross", 25, 0], ["tries", 26, 0], ["tries", 26, 0], ["gross", 28, 1], ["status", 29, 1], ["status", 29, 1], ["gross", 30, 1],
  ]);
  expect(new Set(changes.map(({ key }) => key)).size).toBe(changes.length);
  // A window that slid on drops changes at its start, and the others keep their keys.
  const slid = changesOf({ columns: BLOCK.columns.slice(1), writes: BLOCK.writes.slice(4) });
  expect(slid.map(({ key }) => key)).toEqual(changes.slice(4).map(({ key }) => key));
});

test("at a column: each name it wrote once, what it was before and what the column left, then every other name that holds a value and what left it so", () => {
  expect(at(1)).toEqual({
    // In the rows' order, not the writes'. Gone and set anew in one pass: it was 512 kg before the pass, and 300 kg after it.
    wrote: [["status", "opened", "weighed", false, 2], ["gross", "512 kg", "300 kg", false, 2]],
    kept: [["carrier", null, "Nordhafen", null], ["tries", "local to path A", "1", 0], ["tries", "local to path B", "4", 0]],
    held: 5,
  });
  expect(at(0)).toEqual({
    wrote: [["gross", null, "512 kg", false, 1], ["tries", null, "1", false, 1], ["tries", null, "4", false, 1]],
    kept: [["carrier", null, "Nordhafen", null], ["status", null, "opened", -1]],
    held: 5,
  });
  // What stood before the first column: nothing changed there, and a name with no value yet isn't listed.
  expect(at(-1)).toEqual({ wrote: [], kept: [["carrier", null, "Nordhafen", null], ["status", null, "opened", -1]], held: 2 });
});

test("a name that is gone by then is not listed, and counts no more", () => {
  const block = { columns: [column("Lift", 0), column("Stack", 1), column("Sail", 2)], writes: [write("crane", 0, null, "STS-04", "local to Lift"), write("crane", 1, "STS-04", null, "local to Lift")] };
  const drawn = atColumn(valueRows(block), 2, block.columns);
  expect([drawn.wrote, drawn.own, drawn.local, drawn.held]).toEqual([[], [], [], 0]);
  const gone = atColumn(valueRows(block), 1, block.columns);
  expect(gone.held, "gone in the column itself").toBe(0);
  expect(gone.wrote.map(({ left }) => [left.kind, words(left.was)])).toEqual([["gone", "STS-04"]]);
});

test("a name a column wrote and let go again says both, and its history opens at the last of the writes", () => {
  const block = { columns: [column("Scan", 0, 2)], writes: [write("reader", 1, null, "RDR-1", "local to Scan"), write("reader", 2, "RDR-1", null, "local to Scan")] };
  const [reader] = atColumn(valueRows(block), 0, block.columns).wrote;
  expect(reader).toMatchObject({ left: { kind: "set", value: said("RDR-1"), was: undefined, gone: true }, writes: 2, last: { entry: 2 } });
});

test("the grid is first up to nine columns, and At a step past that", () => {
  expect(firstView({ columns: passes(1, 9) })).toBe("grid");
  expect(firstView({ columns: passes(1, 10) })).toBe("at_step");
  expect(firstView({ columns: [] })).toBe("grid");
});

test("the name filter keeps the names that hold its words, and a whole name keeps that one alone", () => {
  const changes = changesOf({ columns: [column("Open", 0, 3)], writes: [write("status", 0, null, "a"), write("statusIn", 1, null, "b"), write("bay", 2, null, "c")] });
  const names = (filter: string) => narrowed(changes, filter).map(({ write: w }) => w.name);
  expect(names("")).toEqual(["status", "statusIn", "bay"]);
  expect(names("  ")).toEqual(["status", "statusIn", "bay"]);
  expect(names("STAT")).toEqual(["status", "statusIn"]);
  expect(names("status")).toEqual(["status"]);
  expect(names("statusI")).toEqual(["statusIn"]);
  expect(names("crane")).toEqual([]);
});

test("a picked column is found again by its last entry, as a window slides on and as it grows", () => {
  const was = passes(10, 40);
  const last = was[4]!.last;
  expect(pickedColumn({ columns: was }, last)).toBe(4);
  // Two passes fell out, and the third is cut at the window's edge.
  const now = [{ ...column("12", 50, 51) }, ...passes(13, 42)];
  expect(pickedColumn({ columns: now }, last)).toBe(2);
  expect(pickedColumn({ columns: now }, was[2]!.last), "the one the window cut").toBe(0);
  // The newest one gains entries.
  expect(pickedColumn({ columns: [column("Open", 0), column("Scan", 1, 5)] }, 2)).toBe(1);
  // Slid out: what stood before the first column, where the block has it, else the first.
  const before = { label: "Before entry 50", values: [] };
  expect(pickedColumn({ columns: now, before }, was[0]!.last)).toBe(-1);
  expect(pickedColumn({ columns: now }, was[0]!.last)).toBe(0);
});

test("how many columns a window that slid on has lost at its start", () => {
  const was = passes(10, 40);
  expect(slidBy(was, [column("12", 50, 51), ...passes(13, 42)])).toBe(2);
  expect(slidBy(was, passes(10, 43)), "joined at the end").toBe(0);
  expect(slidBy([], was)).toBe(0);
  expect(slidBy(was, passes(80, 90)), "none of them left").toBe(0);
  // Read further back: the earlier window brings columns before those drawn.
  expect(slidBy(passes(20, 40), was)).toBe(-10);
});
