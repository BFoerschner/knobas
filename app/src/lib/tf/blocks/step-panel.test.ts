import { describe, expect, it } from "vitest";
import type { HeldValue, ValueWrite } from "../../ipc/entity";
import { openRow, passRows, stepRows } from "./step-by-step";
import { panelOf, type PanelValue } from "./step-panel";
import type { ValuesBlock } from "./values-by-step";

const text = (text: string): HeldValue => ({ type: "text", text });
const write = (entry: number, name: string, after: string | undefined, more: Partial<ValueWrite> = {}): ValueWrite => ({
  name,
  entry,
  at: `2026-12-01T12:00:${String(entry).padStart(2, "0")}Z`,
  ...(after === undefined ? {} : { after: text(after) }),
  ...more,
});

/** Three steps: Pick (0–1), a loop Weigh (2–5) of two passes, Sail (6–7). */
const block: ValuesBlock = {
  type: "values_by_step",
  view: "step_by_step",
  pick: "step",
  columns: [
    { label: "Pick", tone: "ok", first: 0, last: 1, number: "1" },
    {
      label: "Weigh",
      tone: "ok",
      first: 2,
      last: 5,
      number: "2",
      loop: "once for each box",
      passes: [
        { label: "box 1", tone: "ok", first: 2, last: 3 },
        { label: "box 2", tone: "ok", first: 4, last: 5 },
      ],
    },
    { label: "Sail", tone: "ok", first: 6, last: 7, number: "3" },
  ],
  writes: [
    write(0, "unit", "C-1", { side: "in" }),
    write(0, "status", "picking", { before: text("booked") }),
    write(1, "crane", "STS-2", { local: "local to Pick" }),
    write(2, "weight", "10 kg"),
    write(4, "weight", "20 kg", { before: text("10 kg") }),
    write(5, "outcome", "done", { side: "out" }),
    write(6, "status", "sailing", { before: text("picking") }),
    write(7, "sealedBy", "Customs"),
  ],
  before: { label: "Start", values: [{ name: "carrier", value: text("Nordhafen Feeder") }, { name: "status", value: text("booked") }] },
  focus: 7,
  keys: ["carrier"],
  unset: ["sealedBy"],
};

const rows = stepRows(block);
const open = (picked: string | null) => openRow(rows, picked, block.window);
const said = ({ name, value, key, unset, since, here, was }: PanelValue) => ({
  name,
  value: value?.type === "text" ? value.text : value,
  ...(key ? { key } : {}),
  ...(unset ? { unset } : {}),
  ...(since === null ? {} : { since }),
  ...(here ? { here, was: was?.type === "text" ? was.text : was } : {}),
});

describe("Step by step's panel (#2944)", () => {
  it("says the item's own values at the end with nothing open, each since the step that left it so", () => {
    const panel = panelOf(block, open(null));
    expect(panel.heading).toBe("at the end");
    expect(panel.values.map(said)).toEqual([
      { name: "carrier", value: "Nordhafen Feeder", key: true, since: "since start" },
      { name: "sealedBy", value: "Customs", since: "since 3 Sail" },
      { name: "status", value: "sailing", since: "since 3 Sail" },
      { name: "weight", value: "20 kg", since: "since 2 Weigh" },
    ]);
  });

  it("follows the open step: what it changed is set here with what it was, a name set later is not set yet", () => {
    const panel = panelOf(block, open("0"));
    expect(panel.heading).toBe("as step 1, Pick, left them");
    expect(panel.values.map(said)).toEqual([
      { name: "carrier", value: "Nordhafen Feeder", key: true, since: "since start" },
      { name: "sealedBy", value: undefined, unset: true },
      { name: "status", value: "picking", here: true, was: "booked" },
    ]);
  });

  it("never lists a parameter or a value local to one path", () => {
    const names = [null, "0", "2", "2/4", "6"].flatMap((picked) => panelOf(block, open(picked)).values.map(({ name }) => name));
    expect(names).not.toContain("unit");
    expect(names).not.toContain("outcome");
    expect(names).not.toContain("crane");
  });

  it("stands at an open pass's end, naming the pass, and says since its loop's step", () => {
    const loop = rows[1]!;
    expect(passRows(loop, undefined).map(({ key }) => key)).toEqual(["2/2", "2/4"]);
    const first = panelOf(block, open("2/2"));
    expect(first.heading).toBe("as step 2, Weigh, pass box 1, left them");
    expect(first.values.find(({ name }) => name === "weight")).toMatchObject({ here: true, was: undefined });
    const later = panelOf(block, open("6"));
    expect(later.values.find(({ name }) => name === "weight")).toMatchObject({ here: false, since: "since 2 Weigh" });
  });

  it("names a step by its label alone where the adapter hands no number", () => {
    const bare: ValuesBlock = { ...block, columns: block.columns.map(({ number: _, ...column }) => column) };
    const panel = panelOf(bare, openRow(stepRows(bare), "6"));
    expect(panel.heading).toBe("as Sail left them");
    expect(panelOf(bare, null).values.find(({ name }) => name === "status")?.since).toBe("since Sail");
  });

  it("leaves out a value let go, and a name nobody wrote that is not unset", () => {
    const gone: ValuesBlock = { ...block, writes: [...block.writes, write(7, "carrier", undefined, { before: text("Nordhafen Feeder") })], unset: [] };
    expect(panelOf(gone, null).values.map(({ name }) => name)).toEqual(["sealedBy", "status", "weight"]);
  });
});

describe("Step by step's panel and what a loop keeps (#2947)", () => {
  /** Unload (0–1), a loop Weigh boxes (2–7) that keeps `boxes`, `box` and `index`, of two passes 3–4 and 5–6, Sail (8). */
  const loop: ValuesBlock = {
    type: "values_by_step",
    columns: [
      { label: "Unload", tone: "ok", first: 0, last: 1, number: "1" },
      {
        label: "Weigh boxes",
        tone: "ok",
        first: 2,
        last: 7,
        number: "2",
        loop: "once for each box",
        keeps: ["boxes", "box", "index"],
        passes: [
          { label: "1", tone: "ok", first: 3, last: 4 },
          { label: "2", tone: "ok", first: 5, last: 6 },
        ],
      },
      { label: "Sail", tone: "ok", first: 8, last: 8, number: "3" },
    ],
    writes: [
      write(1, "tags[0]", "fragile"),
      write(1, "tags[1]", "cold"),
      write(2, "boxes[0]", "B1"),
      write(2, "boxes[1]", "B2"),
      write(2, "box", "B1"),
      write(3, "index", "0"),
      write(3, "weight", "10 kg"),
      write(5, "index", "1", { before: text("0") }),
      write(5, "box", "B2", { before: text("B1") }),
      write(7, "index", "2", { before: text("1") }),
      write(8, "box", "crate", { before: text("B2") }),
    ],
    focus: 8,
  };
  const loopRows = stepRows(loop);
  const at = (picked: string | null) => panelOf(loop, openRow(loopRows, picked));
  const listed = ({ name, list, since, here }: PanelValue) => ({ name, entries: list?.map(({ at, value }) => `[${at}] ${value.type === "text" ? value.text : ""}`), since, here });

  it("lists what the loop keeps after the item's values, as the open pass left it, and never among them", () => {
    const panel = at("2/5");
    expect(panel.values.map(({ name }) => name)).toEqual(["tags", "weight"]);
    expect(panel.loop?.map(said)).toEqual([
      { name: "box", value: "B2", here: true, was: "B1" },
      { name: "boxes", value: undefined, since: "since 2 Weigh boxes" },
      { name: "index", value: "1", here: true, was: "0" },
    ]);
    expect(panel.loop?.map(listed)[1]).toEqual({ name: "boxes", entries: ["[0] B1", "[1] B2"], since: "since 2 Weigh boxes", here: false });
  });

  it("shows the loop's section with the loop itself open, everything it kept set there", () => {
    const panel = at("2");
    expect(panel.loop?.map(({ name, here }) => `${name} ${here}`)).toEqual(["box true", "boxes true", "index true"]);
    expect(panel.loop?.find(({ name }) => name === "boxes")?.since).toBeNull();
  });

  it("has no loop's section where no loop is open, and the loop's names still stand nowhere among the item's", () => {
    for (const picked of [null, "0", "8"]) {
      const panel = at(picked);
      expect(panel.loop).toBeNull();
      expect(panel.values.map(({ name }) => name)).not.toContain("index");
      expect(panel.values.map(({ name }) => name)).not.toContain("boxes");
    }
    // A name the loop keeps, written after it, is the item's own there.
    expect(at(null).values.find(({ name }) => name === "box")).toMatchObject({ since: "since 3 Sail" });
  });

  it("folds a list among the item's values to one row with its entries", () => {
    const tags = (picked: string | null) => listed(at(picked).values.find(({ name }) => name === "tags")!);
    expect(tags(null)).toEqual({ name: "tags", entries: ["[0] fragile", "[1] cold"], since: "since 1 Unload", here: false });
    expect(tags("0")).toMatchObject({ name: "tags", here: true, since: null });
  });

  it("carries what the loop kept before a window that begins inside it into its section", () => {
    const cut: ValuesBlock = {
      ...loop,
      columns: loop.columns.slice(1),
      writes: loop.writes.filter(({ entry }) => entry >= 5),
      before: { label: "Before entry 5", values: [{ name: "boxes[0]", value: text("B1") }, { name: "index", value: text("0") }, { name: "weight", value: text("10 kg") }] },
      window: { first: 5, last: 8, total: 9 },
    };
    cut.columns[0] = { ...cut.columns[0]!, first: 5, passes: [cut.columns[0]!.passes![1]!] };
    const panel = panelOf(cut, openRow(stepRows(cut), "5/5", cut.window));
    expect(panel.values.map(({ name }) => name)).toEqual(["weight"]);
    expect(panel.loop?.map(({ name }) => name)).toEqual(["box", "boxes", "index"]);
    expect(panel.loop?.find(({ name }) => name === "boxes")?.since).toBe("since before entry 5");
  });
});
