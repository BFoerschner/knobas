/**
 * The folded *Changes*' rows (#2948): an open loop lists only the passes that wrote something, and `J` and `K` walk past
 * the others, also from one *Step by step* opened.
 */
import { describe, expect, test } from "vitest";

import type { ValueColumn, ValueWrite } from "../../ipc/entity";
import { changesParts, foldedRows, listedBy, tally } from "./changes-folded";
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
/** Where `J` (1) or `K` (-1) goes from `from`, with the loop open where `open` says so, as *Changes* walks: over every pass. */
const keys = (from: string | null, by: 1 | -1, open = (key: string) => from?.split("/")[0] === key) => walk(steps, from, by, undefined, true, listedBy(folded, open))?.key ?? null;

describe("an open loop on Changes", () => {
  test("lists no row for a pass that wrote nothing", () => {
    const parts = changesParts(folded[1]!, undefined)!;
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

  test("with the loop drawn open, as Every step open or the filter opens it, K from the row after it walks back into its listed passes", () => {
    const drawn = () => true;
    expect(keys("10", -1, drawn)).toBe("1/7");
    expect(keys("1/7", -1, drawn)).toBe("1/3");
    expect(keys("1/3", -1, drawn)).toBe("1");
    expect(keys("0", 1, drawn)).toBe("1");
    expect(keys("1", 1, drawn)).toBe("1/3");
    expect(keys("1/7", 1, drawn)).toBe("10");
    // Closed, as a press closes it with every step open, its passes are stepped over both ways.
    const shut = () => false;
    expect(keys("10", -1, shut)).toBe("1");
    expect(keys("0", 1, shut)).toBe("1");
    expect(keys("1", 1, shut)).toBe("10");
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
  const from = (picked: string, by: 1 | -1) => walk(all, picked, by, undefined, true, listedBy(rows, (key) => picked.split("/")[0] === key))?.key ?? null;

  test("has no row, and J and K go to the listed row after it and the one before it, not to the ends", () => {
    expect(rows.map(({ row }) => row.column.label)).toEqual(["Open", "Close"]);
    expect(from("1", 1)).toBe("7");
    expect(from("1", -1)).toBe("0");
    expect(from("2", -1), "a loop that wrote nothing").toBe("0");
    expect(from("2/4", 1), "a pass of a loop that wrote nothing").toBe("7");
    expect(from("8", 1), "past the last listed row").toBeNull();
  });
});

describe("a folded row's counts", () => {
  test("count no name its loop keeps, and name none (#2947, ruling of 2026-12-14)", () => {
    const loop = { ...column("Count", 0, 3), keeps: ["bays", "index"] };
    const writes = [change("bays[0]", 0), change("index", 1), change("status", 1), { ...change("unit", 2), write: { ...change("unit", 2).write, side: "in" as const } }];
    expect(tally(writes, loop)).toEqual({ set: ["status"], counts: { in: 1, out: 0, set: 1 } });
    expect(tally(writes, column("Step", 0, 3)).counts.set, "a step keeps nothing").toBe(3);
  });
});
