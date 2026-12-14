import { describe, expect, it } from "vitest";
import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import { keptRows, listEntry, loopParts, repeats, repeatWords, same } from "./loop-own";
import { keptOnly, openGroups, openRow, ownGroups, passGroups, stepGroups, stepRows } from "./step-by-step";
import type { ValuesBlock } from "./values-by-step";

const text = (text: string): HeldValue => ({ type: "text", text });
const file = (key: string): HeldValue => ({ type: "file", file: { key, path: `Tally/${key}`, unchanging: true }, opens: { label: key, path: "transfer/1", state: {} } });
const write = (entry: number, name: string, after: string | undefined, more: Partial<ValueWrite> = {}): ValueWrite => ({
  name,
  entry,
  at: `2026-12-01T12:00:${String(entry).padStart(2, "0")}Z`,
  ...(after === undefined ? {} : { after: text(after) }),
  ...more,
});

/** A loop over entries 2 to 9, owning 2 and 9: three passes, 3–4, 5–6, 7–8. */
const loop: ValueColumn = {
  label: "Weigh boxes",
  tone: "ok",
  first: 2,
  last: 9,
  number: "2",
  loop: "once for each box",
  keeps: ["boxes", "box", "index"],
  passes: [
    { label: "1", tone: "ok", first: 3, last: 4 },
    { label: "2", tone: "ok", first: 5, last: 6 },
    { label: "3", tone: "ok", first: 7, last: 8 },
  ],
};
const block: ValuesBlock = {
  type: "values_by_step",
  columns: [{ label: "Unload", tone: "ok", first: 0, last: 1, number: "1" }, loop, { label: "Sail", tone: "ok", first: 10, last: 10, number: "3" }],
  writes: [
    write(0, "unit", "C-1", { side: "in" }),
    write(1, "unit", "C-1", { side: "out" }),
    write(1, "status", "unloaded", { side: "out" }),
    // The loop's own first entry: its list, its entry, and a value of the item.
    write(2, "boxes[0]", "B1"),
    write(2, "boxes[1]", "B2"),
    write(2, "boxes[10]", "B3"),
    write(2, "box", "B1"),
    write(2, "status", "weighing"),
    write(3, "index", "0"),
    write(3, "unit", "C-1", { side: "in" }),
    write(3, "weight", "10 kg"),
    write(4, "unit", "C-1", { side: "out" }),
    write(4, "outcome", "done", { side: "out" }),
    write(5, "index", "1", { before: text("0") }),
    write(5, "box", "B2", { before: text("B1") }),
    write(5, "unit", "C-2", { side: "in" }),
    write(5, "label", "", { side: "in", after: file("m-1") }),
    write(6, "outcome", "done", { side: "out" }),
    write(6, "unit", "C-9", { side: "out" }),
    write(7, "index", "2", { before: text("1") }),
    write(7, "box", "B3", { before: text("B2") }),
    write(7, "unit", "C-2", { side: "in" }),
    write(7, "label", "", { side: "in", after: file("m-1") }),
    write(8, "outcome", "stopped", { side: "out" }),
    write(8, "label", "", { side: "out", after: file("m-1") }),
    // The loop's own last entry: its counter, and a value of the item.
    write(9, "index", "3", { before: text("2") }),
    write(9, "status", "weighed", { before: text("weighing") }),
    write(9, "box", undefined, { before: text("B3") }),
    write(10, "status", "sailing", { before: text("weighed") }),
  ],
  focus: 10,
};
const names = (writes: readonly ValueWrite[]) => writes.map(({ name, entry }) => `${name}@${entry}`);

describe("a loop's own writes (#2947)", () => {
  it("reads a list's entry as its base and its place, and nothing else as one", () => {
    expect(listEntry("boxes[12]")).toEqual({ base: "boxes", at: "12" });
    expect(listEntry("a[b][0]")).toEqual({ base: "a[b]", at: "0" });
    expect(listEntry("boxes")).toBeNull();
    expect(listEntry("boxes[]")).toBeNull();
    expect(listEntry("boxes[x]")).toBeNull();
  });

  it("puts what it wrote at its own entries on its row, before its passes and after them, and a pass's in the pass", () => {
    const parts = loopParts(block.writes, loop);
    expect(parts.own).toHaveLength(4);
    expect(names(parts.own[0]!)).toEqual(["boxes[0]@2", "boxes[1]@2", "boxes[10]@2", "box@2", "status@2"]);
    // No pass holds a write it was not written in, as the panel and *Changes* say it.
    expect(names(parts.passes[0]!)).toEqual(["index@3", "unit@3", "weight@3", "unit@4", "outcome@4"]);
    expect(names(parts.passes[2]!)).not.toContain("status@9");
    // A name let go stands where it was let go, for *Changes*, which lists it as gone; *Step by step* draws it nowhere.
    expect(names(parts.own[3]!)).toEqual(["index@9", "status@9", "box@9"]);
    expect(names(ownGroups(block, loop)[3]!.kept)).toEqual(["index@9"]);
  });

  it("puts every write of a loop that found nothing on its row, in its one part (#2947)", () => {
    const nothing: ValueColumn = { ...loop, passes: [] };
    const parts = loopParts(block.writes, nothing);
    expect(parts.passes).toEqual([]);
    expect(parts.own.map(names)).toEqual([block.writes.filter(({ entry }) => entry >= 2 && entry <= 9).map(({ name, entry }) => `${name}@${entry}`)]);
    const [own] = ownGroups(block, nothing);
    expect(names(own!.set)).toContain("status@2");
    expect(names(own!.kept)).toContain("boxes[0]@2");
    // Open, it draws them on its row alone: no group under it says *Nothing.* beside them.
    const found = { ...block, columns: [block.columns[0]!, nothing, block.columns[2]!] };
    expect(openGroups(found, openRow(stepRows(found), "2"))).toBeNull();
    const quiet = { ...found, writes: block.writes.filter(({ entry }) => entry < 2 || entry > 9) };
    expect(ownGroups(quiet, nothing)).toEqual([null]);
    expect(keptOnly(openGroups(quiet, openRow(stepRows(quiet), "2"))!), "one that wrote nothing says Nothing.").toBe(true);
  });

  it("splits any list of writes by the loop's entries, as Changes hands its own (#2948)", () => {
    const held = block.writes.map((write, n) => ({ write, n }));
    const parts = loopParts(held, loop, ({ write }) => write);
    expect(parts.own[0]!.map(({ n }) => n)).toEqual([3, 4, 5, 6, 7]);
    expect(parts.passes.map((pass) => pass.length)).toEqual(loopParts(block.writes, loop).passes.map((pass) => pass.length));
  });

  it("puts a write between two passes on its row after the pass before, not in that pass", () => {
    const gap: ValueColumn = { ...loop, passes: [loop.passes![0]!, { ...loop.passes![1]!, first: 6 }, loop.passes![2]!] };
    const parts = loopParts(block.writes, gap);
    expect(names(parts.own[1]!)).toEqual(["index@5", "box@5", "unit@5", "label@5"]);
    expect(names(parts.passes[0]!)).not.toContain("box@5");
  });

  it("draws the names it keeps at its own entries in its box, and the item's values there in the groups", () => {
    const [before, , , after] = ownGroups(block, loop);
    expect(names(before!.kept)).toEqual(["boxes[0]@2", "boxes[1]@2", "boxes[10]@2", "box@2"]);
    expect(names(before!.set)).toEqual(["status@2"]);
    expect(keptOnly(before!)).toBe(false);
    expect(names(after!.kept)).toEqual(["index@9"]);
    expect(ownGroups(block, loop)[1]).toBeNull();
    expect(ownGroups(block, { ...loop, passes: [] })).toHaveLength(1);
  });

  it("folds a list to one row of its base, each entry once at its place, and says what a name was before", () => {
    const rows = keptRows([...ownGroups(block, loop)[0]!.kept, write(5, "boxes[1]", "B2b", { before: text("B2") }), write(5, "index", "1", { before: text("0") })]);
    expect(rows).toEqual([
      {
        name: "boxes",
        value: undefined,
        was: undefined,
        list: [
          { at: "0", value: text("B1") },
          { at: "1", value: text("B2b") },
          { at: "10", value: text("B3") },
        ],
      },
      { name: "box", value: text("B1"), was: undefined, list: null },
      { name: "index", value: text("1"), was: text("0"), list: null },
    ]);
  });

  it("keeps the names it keeps out of a pass's Set in the item, and into its box", () => {
    const groups = passGroups(block, loop, 1);
    expect(names(groups.kept)).toEqual(["index@5", "box@5"]);
    expect(groups.set).toEqual([]);
    expect(names(passGroups(block, loop, 0).set)).toEqual(["weight@3"]);
  });

  it("folds no list whose base is also written plain, so no two rows share a name", () => {
    const rows = keptRows([write(2, "boxes", "all"), write(2, "boxes[0]", "B1")]);
    expect(rows.map(({ name, list }) => `${name} ${list === null ? "value" : "list"}`)).toEqual(["boxes value", "boxes[0] value"]);
  });
});

describe("repeats drawn lighter (#2947)", () => {
  it("is the same text, or the same loose file by its key", () => {
    expect(same(text("a"), text("a"))).toBe(true);
    expect(same(text("a"), text("b"))).toBe(false);
    expect(same(text("a"), { type: "text", text: "a", cut: true })).toBe(false);
    expect(same(file("m-1"), { ...file("m-1"), opens: { label: "other", path: "x", state: {} } } as HeldValue)).toBe(true);
    expect(same(file("m-1"), file("m-2"))).toBe(false);
    expect(same(file("m-1"), text("m-1"))).toBe(false);
    expect(same(undefined, text("a"))).toBe(false);
  });

  it("marks a pass's parameter equal to the same name on the same side in the pass before", () => {
    const second = passGroups(block, loop, 1);
    // `unit` C-2 differs from the first pass's C-1, and `label` had none there to repeat; `outcome` is done again.
    expect([...second.repeats].map(([{ name, side }, why]) => `${name} ${side} ${why}`)).toEqual(["outcome out pass before"]);
    const third = passGroups(block, loop, 2);
    const marked = [...third.repeats].map(([{ name, side }, why]) => `${name} ${side} ${why}`);
    expect(marked).toEqual(["unit in pass before", "label in pass before", "label out passed in"]);
    // `outcome` stopped is not the pass before's done.
    expect(marked.some((one) => one.startsWith("outcome"))).toBe(false);
  });

  it("marks a parameter that came back as it was passed in, in a pass and in a step", () => {
    const first = passGroups(block, loop, 0);
    expect([...first.repeats].map(([{ name, side }, why]) => `${name} ${side} ${why}`)).toEqual(["unit out passed in"]);
    // The second pass's `unit` came back C-9, not as the C-2 passed in, and not as the pass before's C-1 either.
    expect([...passGroups(block, loop, 1).repeats.keys()].filter(({ name }) => name === "unit")).toEqual([]);
    const step = stepGroups(block, 0);
    expect([...step.repeats].map(([{ name, side }, why]) => `${name} ${side} ${why}`)).toEqual(["unit out passed in"]);
  });

  it("counts them beside the group's count, as passed in first", () => {
    const went = [write(0, "a", "1", { side: "in" }), write(0, "b", "1", { side: "in" })];
    const came = [write(1, "a", "1", { side: "out" }), write(1, "b", "2", { side: "out" }), write(1, "c", "3", { side: "out" })];
    const before = { passedIn: [write(0, "b", "1", { side: "in" })], cameBack: [write(1, "c", "3", { side: "out" }), write(1, "a", "1", { side: "out" })] };
    const found = repeats(went, came, before);
    expect(repeatWords(went, found)).toEqual(["1 as in the pass before"]);
    expect(repeatWords(came, found)).toEqual(["1 as passed in", "1 as in the pass before"]);
    expect(repeatWords(came, repeats(went, came, null))).toEqual(["1 as passed in"]);
  });

  it("reads each pass beside the one before it alone, whatever is open", () => {
    const rows = stepRows(block);
    const third = openGroups(block, openRow(rows, "2/7"))!;
    expect(third.repeats.size).toBe(3);
  });
});
