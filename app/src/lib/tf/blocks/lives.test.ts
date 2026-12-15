/**
 * A name's life (#2972): the third view of a *values by step* block, a row a name of the item's own with its values in
 * the order written, a list as one row, a long life cut in its middle, the loop's own names last.
 */
import { expect, test } from "vitest";

import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import { byWords, lives } from "./lives";

const text = (text: string): HeldValue => ({ type: "text", text });
const at = (entry: number) => `2026-12-01T12:00:${String(entry).padStart(2, "0")}Z`;
const write = (name: string, entry: number, after: string | undefined, more: Partial<ValueWrite> = {}): ValueWrite => ({
  name,
  entry,
  at: at(entry),
  ...(after === undefined ? {} : { after: text(after) }),
  ...more,
});
const step = (number: string, label: string, first: number, last: number, more: Partial<ValueColumn> = {}): ValueColumn => ({ label, number, tone: "ok", first, last, ...more });

const words = (values: readonly { value: HeldValue | undefined }[]) => values.map(({ value }) => (value === undefined ? "gone" : value.type === "text" ? value.text : value.opens.label));

test("a name's values stand in the order written, what stood before first, each with the step that wrote it", () => {
  const columns = [step("1", "Order received", 0, 1), step("3", "Map order", 2, 4)];
  const { own, loop } = lives({
    columns,
    writes: [write("status", 1, "open"), write("status", 3, "mapped"), write("total", 4, "12")],
    before: { label: "At the start", values: [{ name: "status", value: text("new") }] },
  });
  expect(own.map((life) => life.name)).toEqual(["status", "total"]);
  expect(words(own[0]!.drawn.head)).toEqual(["new", "open", "mapped"]);
  expect(own[0]!.drawn.head.map((one) => byWords(one, "At the start"))).toEqual(["At the start", "1 Order received", "3 Map order"]);
  expect(loop).toEqual([]);
});

test("a parameter and a name local to one path have no life of their own; a name let go says so", () => {
  const { own } = lives({
    columns: [step("1", "Lift", 0, 3)],
    writes: [write("unit", 0, "C-1", { side: "in" }), write("gross", 1, "500 kg", { local: "local to Lift" }), write("bay", 2, "B29"), write("bay", 3, undefined)],
  });
  expect(own.map((life) => life.name)).toEqual(["bay"]);
  expect(words(own[0]!.drawn.head)).toEqual(["B29", "gone"]);
});

test("a life of more than five writes is cut in its middle: the first two, how many between, the last two", () => {
  const writes = [1, 2, 3, 4, 5, 6, 7].map((n) => write("count", n, String(n)));
  const [count] = lives({ columns: [step("1", "Count", 0, 9)], writes }).own;
  expect(words(count!.drawn.head)).toEqual(["1", "2"]);
  expect(count!.drawn.between).toBe(3);
  expect(words(count!.drawn.tail)).toEqual(["6", "7"]);
  expect(count!.values).toHaveLength(7);
  const five = lives({ columns: [step("1", "Count", 0, 9)], writes: writes.slice(0, 5) }).own[0]!;
  expect([words(five.drawn.head), five.drawn.between, five.drawn.tail]).toEqual([["1", "2", "3", "4", "5"], 0, []]);
});

test("a list is one row of its entries, each the newest value at its place", () => {
  const [lines] = lives({
    columns: [step("1", "Split", 0, 5)],
    writes: [write("lines[0]", 1, "A"), write("lines[1]", 2, "B"), write("lines[0]", 3, "A2"), write("lines[10]", 4, "K")],
  }).own;
  expect(lines!.name).toBe("lines");
  expect(lines!.list?.map((entry) => [entry.at, words([entry])[0]])).toEqual([
    ["0", "A2"],
    ["1", "B"],
    ["10", "K"],
  ]);
});

test("the loop's own names stand last; a declared name nothing wrote is not set yet; a key is tagged", () => {
  const loop = step("5", "Send lines", 2, 6, { loop: "once for each line", keeps: ["line", "index"], passes: [step("5", "line 1", 3, 4), step("5", "line 2", 5, 6)] });
  const { own, loop: kept } = lives({
    columns: [step("1", "Start", 0, 1), loop],
    writes: [write("orderNo", 1, "4711"), write("line", 3, "L1"), write("index", 3, "0"), write("sent", 4, "1"), write("line", 5, "L2")],
    keys: ["orderNo"],
    unset: ["invoice", "sent"],
  });
  expect(own.map((life) => [life.name, life.key, life.unset])).toEqual([
    ["orderNo", true, false],
    ["sent", false, false],
    ["invoice", false, true],
  ]);
  expect(kept.map((life) => life.name)).toEqual(["line", "index"]);
  expect(words(kept[0]!.drawn.head)).toEqual(["L1", "L2"]);
});
