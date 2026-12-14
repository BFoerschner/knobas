import { describe, expect, it } from "vitest";
import type { ValueColumn } from "../../ipc/entity";
import { problem, problemRows, rowTone } from "./step-calls";
import { stepRows } from "./step-by-step";

const step = (label: string, more: Partial<ValueColumn> = {}): ValueColumn => ({ label, tone: "ok", first: 0, last: 0, ...more });

describe("what a step called and its lines (#2945)", () => {
  it("draws a step with an err line in that tone, whatever its own", () => {
    expect(rowTone(step("Pick"))).toBe("ok");
    expect(rowTone(step("Pick", { tone: "info", lines: [{ tone: "err", text: "Stopped" }] }))).toBe("err");
    expect(rowTone(step("Pick", { lines: [{ tone: "warn", text: "Retried" }] })), "a warning leaves the row's own tone").toBe("ok");
  });

  it("calls a column a problem where its tone is err or warn or it has a line", () => {
    expect(problem(step("Pick"))).toBe(false);
    expect(problem(step("Pick", { tone: "info" }))).toBe(false);
    expect(problem(step("Pick", { tone: "err" }))).toBe(true);
    expect(problem(step("Pick", { tone: "warn" }))).toBe(true);
    expect(problem(step("Pick", { lines: [{ tone: "warn", text: "Retried" }] }))).toBe(true);
  });

  it("Only problems keeps the problem rows, and a loop where one of its passes is one", () => {
    const columns: ValueColumn[] = [
      step("Pick", { first: 0, last: 0 }),
      step("Lift", { first: 1, last: 1, tone: "err" }),
      step("Weigh", { first: 2, last: 5, loop: "once for each box", passes: [step("box 1", { first: 2, last: 3 }), step("box 2", { first: 4, last: 5, lines: [{ tone: "warn", text: "Heavy" }] })] }),
      step("Sail", { first: 6, last: 6 }),
    ];
    const rows = stepRows({ columns });
    expect(problemRows(rows, false).map(({ column }) => column.label)).toEqual(["Pick", "Lift", "Weigh", "Sail"]);
    expect(problemRows(rows, true).map(({ column }) => column.label)).toEqual(["Lift", "Weigh"]);
  });
});
