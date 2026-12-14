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
