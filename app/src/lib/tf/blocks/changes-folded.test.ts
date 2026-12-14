/**
 * The folded *Changes*' rows (#2948): an open loop lists only the passes that wrote something, and `J` and `K` walk past
 * the others, also from one *Step by step* opened.
 */
import { describe, expect, test } from "vitest";

import type { ValueColumn, ValueWrite } from "../../ipc/entity";
import { foldedRows, listedBy, loopParts } from "./changes-folded";
import { stepRows, walk } from "./step-by-step";
import type { Change } from "./values-views";

const column = (label: string, first: number, last: number, passes?: ValueColumn[]): ValueColumn => ({ label, tone: "ok", first, last, ...(passes === undefined ? {} : { passes }) });
const change = (name: string, entry: number): Change => {
  const write: ValueWrite = { name, entry, at: new Date(Date.UTC(2026, 11, 14, 12, 0, entry)).toISOString(), after: { type: "text", text: name } };
  return { write, column: 0, key: `${name}@${entry}`, row: name };
};

// A step, a loop of four passes of which the first and the third wrote nothing, and a step after it.
const columns = [column("Open", 0, 0), column("Each", 1, 9, [column("p1", 1, 2), column("p2", 3, 4), column("p3", 5, 6), column("p4", 7, 8)]), column("Close", 10, 10)];
const steps = stepRows({ columns });
const folded = foldedRows(steps, [change("a", 0), change("b", 3), change("c", 7), change("d", 9), change("e", 10)], "Before");
const keys = (from: string | null, by: 1 | -1) => walk(steps, from, by, undefined, false, listedBy(folded))?.key ?? null;

describe("an open loop on Changes", () => {
  test("lists no row for a pass that wrote nothing", () => {
    const parts = loopParts(folded[1]!, undefined)!;
    expect(parts.map((part) => ("pass" in part ? part.pass.column.label : part.own.map(({ write }) => write.name).join()))).toEqual(["p2", "p4", "d"]);
  });

  test("J and K walk its listed passes and nothing else", () => {
    expect(keys("0", 1)).toBe("1");
    expect(keys("1", 1)).toBe("1/3");
    expect(keys("1/3", 1)).toBe("1/7");
    expect(keys("1/7", 1)).toBe("10");
    expect(keys("1/7", -1)).toBe("1/3");
    expect(keys("1/3", -1)).toBe("1");
  });

  test("with none open, J opens the first listed row and K the last", () => {
    expect(keys(null, 1)).toBe("0");
    expect(keys(null, -1)).toBe("10");
  });

  test("J and K go on from a pass Changes lists no row for", () => {
    expect(keys("1/5", 1), "the next listed pass").toBe("1/7");
    expect(keys("1/5", -1), "the listed pass before").toBe("1/3");
    expect(keys("1/1", -1), "its loop, from before its first listed pass").toBe("1");
    expect(keys("1/1", 1)).toBe("1/3");
  });
});

describe("a step that wrote nothing on Changes", () => {
  // A step that wrote, one that wrote nothing, a loop whose passes wrote nothing, and a step that wrote.
  const quiet = [column("Open", 0, 0), column("Seal", 1, 1), column("Each", 2, 6, [column("p1", 2, 3), column("p2", 4, 5)]), column("Close", 7, 7)];
  const all = stepRows({ columns: quiet });
  const rows = foldedRows(all, [change("a", 0), change("e", 7)], "Before");
  const from = (picked: string, by: 1 | -1) => walk(all, picked, by, undefined, false, listedBy(rows))?.key ?? null;

  test("has no row, and J and K go to the listed row after it and the one before it, not to the ends", () => {
    expect(rows.map(({ row }) => row.column.label)).toEqual(["Open", "Close"]);
    expect(from("1", 1)).toBe("7");
    expect(from("1", -1)).toBe("0");
    expect(from("2", -1), "a loop that wrote nothing").toBe("0");
    expect(from("2/4", 1), "a pass of a loop that wrote nothing").toBe("7");
    expect(from("8", 1), "past the last listed row").toBeNull();
  });
});
