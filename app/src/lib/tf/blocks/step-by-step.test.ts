import { describe, expect, it } from "vitest";
import type { ValueColumn } from "../../ipc/entity";
import { drawnBy, firstOpen, lengthWords, passRows, sinceWords, stepRows, walk, whenWords } from "./step-by-step";
import { problemRows } from "./step-calls";

describe("a length of time in words (#2992)", () => {
  it("says hundredths from one second to under a minute, so steps within one second can be told apart", () => {
    const said = [8, 582, 1_000, 1_260, 6_000, 11_330, 59_990, 72_000, 120_000, 3_599_000, 3_720_000].map((ms) => lengthWords(ms));
    expect(said).toEqual(["8 ms", "582 ms", "1.00 s", "1.26 s", "6.00 s", "11.33 s", "59.99 s", "1 min 12 s", "2 min", "59 min 59 s", "1 h 2 min"]);
    expect([14_030, 14_530, 14_640].map((ms) => sinceWords(ms, { from: 0 }))).toEqual(["+14.03 s", "+14.53 s", "+14.64 s"]);
  });

  it("rounds before it chooses the unit, so no unit says a whole one of the next", () => {
    expect([999.4, 999.6, 59_994, 59_996, 3_599_499, 3_599_600].map((ms) => lengthWords(ms))).toEqual(["999 ms", "1.00 s", "59.99 s", "1 min", "59 min 59 s", "1 h 0 min"]);
  });

  it("says the whole seconds one that still runs has reached, never one it has not", () => {
    expect([-5, 0, 400, 999, 1_000, 2_900, 59_999, 60_000, 72_900, 3_599_999].map((ms) => lengthWords(ms, true))).toEqual(
      ["0 s", "0 s", "0 s", "0 s", "1 s", "2 s", "59 s", "1 min", "1 min 12 s", "59 min 59 s"],
    );
  });
});

describe("Step by step's switches (#2944)", () => {
  it("Clock times says when a step began on the clock, to the millisecond, in the reader's zone, as Changes says it", () => {
    const run = { from: Date.parse("2026-12-01T11:59:40Z") };
    // Tests run in Europe/Berlin (`vite.config.ts`): 11:59:40.5 UTC is 12:59:40.500 there.
    expect(whenWords("2026-12-01T11:59:40.5Z", true, run)).toEqual({ words: "12:59:40", ms: ".500" });
    expect(whenWords("2026-12-01T23:00:00.007Z", true, run)).toEqual({ words: "00:00:00", ms: ".007" });
    expect(whenWords("2026-12-01T11:59:40.5Z", false, run), "off, the time since the run began").toEqual({ words: "+500 ms", ms: "" });
    expect(whenWords("2026-12-01T11:59:40.5Z", false, null), "on the clock where the run says no beginning").toEqual({ words: "12:59:40", ms: ".500" });
    expect(whenWords(undefined, true, run)).toBeNull();
  });

  it("with every step open, J and K walk every row drawn: each loop's passes after it", () => {
    const columns: ValueColumn[] = [
      { label: "Pick", tone: "ok", first: 0, last: 1 },
      { label: "Weigh", tone: "ok", first: 2, last: 5, passes: [{ label: "box 1", tone: "ok", first: 2, last: 3 }, { label: "box 2", tone: "ok", first: 4, last: 5 }] },
      { label: "Sail", tone: "ok", first: 6, last: 7 },
    ];
    const rows = stepRows({ columns });
    const path: string[] = [];
    for (let at: string | null = null; ; ) {
      const next = walk(rows, at, 1, undefined, true);
      if (next === null) break;
      path.push((at = next.key));
    }
    expect(path).toEqual(["0", "2", "2/2", "2/4", "6"]);
    expect(walk(rows, "6", -1, undefined, true)?.key).toBe("2/4");
    expect(walk(rows, "6", -1, undefined)?.key, "folded, K from the step after a loop opens the loop").toBe("2");
  });

  it("J and K step over a row not drawn: a pass of a loop closed, a row Only problems hides, also from one", () => {
    const columns: ValueColumn[] = [
      { label: "Pick", tone: "ok", first: 0, last: 1 },
      { label: "Weigh", tone: "warn", first: 2, last: 5, passes: [{ label: "box 1", tone: "ok", first: 2, last: 3 }, { label: "box 2", tone: "warn", first: 4, last: 5 }] },
      { label: "Sail", tone: "err", first: 6, last: 7 },
    ];
    const rows = stepRows({ columns });
    // Every step open, the loop closed: its passes aren't drawn.
    const loopClosed = (row: { pass: unknown }, loop: { key: string }) => row.pass === null || loop.key !== "2";
    expect(walk(rows, "2", 1, undefined, true, loopClosed)?.key).toBe("6");
    expect(walk(rows, "6", -1, undefined, true, loopClosed)?.key).toBe("2");
    // Only problems: Pick and box 1 hidden. From the hidden Pick, J still moves on.
    const problems = (row: { column: ValueColumn }) => row.column.tone !== "ok";
    expect(walk(rows, "0", 1, undefined, true, problems)?.key, "from a hidden row").toBe("2");
    expect(walk(rows, "2", 1, undefined, true, problems)?.key, "over box 1").toBe("2/4");
    expect(walk(rows, null, 1, undefined, true, problems)?.key, "none open: the first drawn").toBe("2");
    expect(walk(rows, "2", -1, undefined, true, problems), "nothing drawn before").toBeNull();
  });

  it("Only problems draws a problem step, a loop one of whose passes is one, and of a loop only its problem passes", () => {
    const columns: ValueColumn[] = [
      { label: "Pick", tone: "ok", first: 0, last: 1 },
      { label: "Weigh", tone: "warn", first: 2, last: 5, passes: [{ label: "box 1", tone: "ok", first: 2, last: 3 }, { label: "box 2", tone: "warn", first: 4, last: 5 }] },
      { label: "Count", tone: "ok", first: 6, last: 9, passes: [{ label: "bay 1", tone: "ok", first: 6, last: 7 }, { label: "bay 2", tone: "ok", first: 8, last: 9, lines: [{ tone: "warn", text: "Bay 2 is full" }] }] },
      { label: "Sail", tone: "err", first: 10, last: 11 },
    ];
    const rows = stepRows({ columns });
    const drawn = (shows: ReturnType<typeof drawnBy>) => rows.flatMap((step) => [step, ...passRows(step, undefined)].filter((row) => shows(row, step)).map(({ column }) => column.label));
    expect(drawn(drawnBy({ problems: false, every: false, closed: new Set() }))).toEqual(["Pick", "Weigh", "box 1", "box 2", "Count", "bay 1", "bay 2", "Sail"]);
    expect(drawn(drawnBy({ problems: true, every: false, closed: new Set() }))).toEqual(["Weigh", "box 2", "Count", "bay 2", "Sail"]);
    // Every step open, Weigh closed by a press: its passes aren't drawn, the loop is.
    expect(drawn(drawnBy({ problems: false, every: true, closed: new Set(["2"]) }))).toEqual(["Pick", "Weigh", "Count", "bay 1", "bay 2", "Sail"]);
    expect(drawn(drawnBy({ problems: false, every: false, closed: new Set(["2"]) })), "a closed row counts only with every step open").toContain("box 1");
    expect(walk(rows, "0", 1, undefined, true, drawnBy({ problems: true, every: false, closed: new Set() }))?.key, "J from the hidden Pick").toBe("2");
  });
});

describe("the row knobas opens by itself where the address names none (#2978)", () => {
  /** Ten steps; the eighth failed, and the ninth and tenth caught or passed on its error: all three are `err`. */
  const failedAt8: ValueColumn[] = Array.from({ length: 10 }, (_, n) => ({ label: `Step ${n + 1}`, tone: n >= 7 ? ("err" as const) : ("ok" as const), first: n * 2, last: n * 2 + 1 }));
  /** A loop whose third pass failed, after a step whose error line was caught. */
  const loop: ValueColumn[] = [
    { label: "Open", tone: "ok", first: 0, last: 1, lines: [{ tone: "err", text: "Caught: the gate stuck" }] },
    {
      label: "Count",
      tone: "err",
      loop: "bays",
      first: 2,
      last: 9,
      passes: [
        { label: "B01", tone: "ok", first: 2, last: 3 },
        { label: "B02", tone: "warn", first: 4, last: 5 },
        { label: "B03", tone: "ok", first: 6, last: 7, lines: [{ tone: "err", text: "One container more than the plan" }] },
        { label: "B04", tone: "err", first: 8, last: 9 },
      ],
    },
    { label: "Close", tone: "err", first: 10, last: 11 },
  ];

  it("opens the first row of an item that did not fail, also where a step of it reported an error that was caught", () => {
    expect(firstOpen(stepRows({ columns: failedAt8 }), false, undefined)).toBe("0");
    expect(firstOpen(stepRows({ columns: loop }), false, undefined)).toBe("0");
  });

  it("opens the first row drawn in err of an item that failed, not the last", () => {
    expect(firstOpen(stepRows({ columns: failedAt8 }), true, undefined)).toBe("14");
  });

  it("opens a loop that failed, and in it its first pass drawn in err, by its tone or a line", () => {
    const columns = loop.map((column, n) => (n === 0 ? { ...column, lines: [] } : column));
    expect(firstOpen(stepRows({ columns }), true, undefined)).toBe("2/6");
  });

  it("a step drawn in err by an error line alone is the one that failed", () => {
    expect(firstOpen(stepRows({ columns: loop }), true, undefined), "Open's caught error draws it in err").toBe("0");
  });

  it("opens a loop alone, no pass of it, where it is the first row, or where no pass of it is in err", () => {
    const [, count] = loop;
    const passes = count!.passes!.map((pass) => ({ ...pass, tone: "ok" as const, lines: [] }));
    const columns: ValueColumn[] = [{ ...count!, passes, tone: "err" }, { label: "Close", tone: "ok", first: 10, last: 11 }];
    expect(firstOpen(stepRows({ columns }), false, undefined)).toBe("2");
    expect(firstOpen(stepRows({ columns }), true, undefined)).toBe("2");
  });

  it("opens the first row of an item that failed with no row in err, and none of a block with no rows", () => {
    const warned = failedAt8.map((column) => ({ ...column, tone: column.tone === "err" ? ("warn" as const) : column.tone }));
    expect(firstOpen(stepRows({ columns: warned }), true, undefined)).toBe("0");
    expect(firstOpen([], true, undefined)).toBeNull();
  });

  it("reckons among the rows it is handed: with Only problems, the first of those", () => {
    const rows = problemRows(stepRows({ columns: failedAt8 }), true);
    expect(firstOpen(rows, false, undefined)).toBe("14");
  });
});
