/**
 * A pass the adapter leaves unnamed (#2962): it hands its own `number` in place of a `label`, and knobas says it
 * *pass 87* wherever a pass's label would stand alone, *pass 1 of 6* in a whole loop's row. A named pass reads as before.
 */
import { describe, expect, it } from "vitest";
import type { StepPass, ValueColumn } from "../../ipc/entity";
import { labelOrPass } from "../pass-name";
import { blockSegments } from "../steps-bar";
import { openRow, passHead, passRows, stepRows } from "./step-by-step";
import { panelOf } from "./step-panel";
import { columnWords, flatBlock, type ValuesBlock } from "./values-by-step";
import { columnWidth, trackWidth } from "./values-grid";

const pass = (first: number, more: Partial<ValueColumn>): ValueColumn => ({ tone: "ok", first, last: first, ...more });

/** A loop Lift (1–6) of six passes, the first two unnamed, then one named; Pick (0) before it. */
const block = (window?: ValuesBlock["window"]): ValuesBlock => ({
  type: "values_by_step",
  view: "step_by_step",
  pick: "step",
  columns: [
    { label: "Pick", tone: "ok", first: 0, last: 0, number: "1" },
    {
      label: "Lift",
      tone: "ok",
      first: 1,
      last: 6,
      number: "2",
      loop: "once for each lift",
      passes: [pass(1, { number: "87" }), pass(2, { number: "88" }), pass(3, { label: "B03" }), pass(4, { label: "B04" }), pass(5, { label: "B05" }), pass(6, { label: "B06" })],
    },
  ],
  writes: [],
  ...(window === undefined ? {} : { window }),
});

const loopRow = (window?: ValuesBlock["window"]) => stepRows(block(window))[1]!;

describe("a pass the adapter leaves unnamed (#2962)", () => {
  it("reads pass 1 of 6 in a whole loop's row, with nothing after it", () => {
    const [first, , third] = passRows(loopRow(), undefined);
    expect(passHead(first!.pass!, first!.column)).toEqual({ said: "pass 1 of 6", label: null });
    expect(passHead(third!.pass!, third!.column)).toEqual({ said: "pass 3 of 6", label: "B03" });
  });

  it("reads pass 87 in a cut loop's row, the number the adapter hands, and a named one its label alone", () => {
    const window = { first: 1, last: 6, total: 300 };
    const [first, , third] = passRows(loopRow(window), window);
    expect(passHead(first!.pass!, first!.column)).toEqual({ said: "pass 87", label: null });
    expect(passHead(third!.pass!, third!.column)).toEqual({ said: null, label: "B03" });
  });

  it("reads pass 87 at the grid's head, in a name's history and at a step, and a named one its label", () => {
    const { columns } = flatBlock(block());
    expect(columns.map(labelOrPass)).toEqual(["Pick", "pass 87", "pass 88", "B03", "B04", "B05", "B06"]);
    expect(columnWords({ columns, before: "Start" }, 1)).toBe("pass 87");
    expect(columnWords({ columns, before: "Start" }, -1)).toBe("Start");
    // Its column is narrow, as a named pass's is: *pass 87* fits it, and the loop is as wide either way.
    expect(trackWidth({ columns, before: undefined }, 1)).toBe(columnWidth("B03"));
    expect(trackWidth({ columns, before: undefined }, 3)).toBe(columnWidth("B03"));
    expect(trackWidth({ columns, before: undefined }, 0)).toBe(columnWidth("Pick"));
  });

  it("reads pass 87 in the panel's heading, and a named one pass B03", () => {
    const rows = stepRows(block());
    expect(panelOf(block(), openRow(rows, "1/1")).heading).toBe("as step 2, Lift, pass 87, left them");
    expect(panelOf(block(), openRow(rows, "1/3")).heading).toBe("as step 2, Lift, pass B03, left them");
  });

  it("reads pass 87 on a tick of the steps bar, before its tip, and a named one its label", () => {
    const passes: StepPass[] = [
      { number: "87", tone: "ok" },
      { number: "88", tone: "err", tip: "stopped" },
      { label: "B03", tone: "ok", tip: "done" },
    ];
    const [loop] = blockSegments([{ name: "Lift", tone: "ok", tip: "Lift", passes }]);
    expect(loop!.passes!.map(({ tip }) => tip)).toEqual(["pass 87", "pass 88: stopped", "B03: done"]);
  });
});
