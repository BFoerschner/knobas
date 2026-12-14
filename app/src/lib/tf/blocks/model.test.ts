/**
 * The picture as a dialog (spec #2939, #2949): which marks the ring stands on, how `J` and `K` walk the marks, and the
 * address *Go to this step* opens.
 */
import { describe, expect, test } from "vitest";

import type { PictureMark } from "../../ipc/entity";
import { goTo, ringed, ringedPick, walkMarks } from "./model";

const mark = (label: string, state?: Record<string, string[]>): PictureMark => ({ x: 0, y: 0, width: 10, height: 10, label, tone: "ok", ...(state === undefined ? {} : { state }) });

/** Whether the ring stands on mark `one` among `marks` at `state`. */
const rings = (one: PictureMark, state: Record<string, string[]>, marks: PictureMark[] = [one]): boolean => ringed(marks, state).has(one);

describe("ringed", () => {
  test("a mark whose every key holds the address's value", () => {
    expect(rings(mark("1", { step: ["9"] }), { tab: ["variables"], step: ["9"] })).toBe(true);
    expect(rings(mark("1", { step: ["9"] }), { step: ["12"] })).toBe(false);
    expect(rings(mark("1", { step: ["9"], tab: ["trace"] }), { step: ["9"], tab: ["variables"] }), "every key").toBe(false);
  });

  test("a pass's value rings the mark of its loop's entry, and only that", () => {
    expect(rings(mark("2", { step: ["9"] }), { step: ["9/27"] })).toBe(true);
    expect(rings(mark("2", { step: ["9"] }), { step: ["90/27"] })).toBe(false);
    expect(rings(mark("2", { step: ["9/27"] }), { step: ["9"] }), "a mark naming a pass is no loop's").toBe(false);
  });

  test("a mark that opens nothing, or a key the address lacks, has no ring", () => {
    expect(rings(mark("1"), { step: ["9"] })).toBe(false);
    expect(rings(mark("1", {}), { step: ["9"] })).toBe(false);
    expect(rings(mark("1", { step: ["9"] }), {})).toBe(false);
  });

  test("a value equal to a mark's rings that mark alone, though another's is a part of it before a slash", () => {
    const [src, lib] = [mark("1", { folder: ["src"] }), mark("2", { folder: ["src/lib"] })];
    expect(rings(lib, { folder: ["src/lib"] }, [src, lib])).toBe(true);
    expect(rings(src, { folder: ["src/lib"] }, [src, lib]), "no ring beside an equal one").toBe(false);
  });
});

describe("ringedPick", () => {
  test("the ring moves onto every mark of the step the picked one names", () => {
    const [open, ...loop] = [mark("1", { step: ["0"] }), mark("2", { step: ["1"] }), mark("2", { step: ["1"] }), mark("3", { step: ["2"] })];
    const ring = ringedPick([open, ...loop], loop[1]!);
    expect([open, ...loop].map((one) => ring.has(one))).toEqual([false, true, true, false]);
  });

  test("a picked mark that names no step carries the ring alone", () => {
    const [bare, other] = [mark("1"), mark("2", { step: ["0"] })];
    expect([...ringedPick([bare, other], bare)]).toEqual([bare]);
  });
});

describe("walkMarks", () => {
  test("J and K step one mark, stopping at the ends", () => {
    expect(walkMarks(1, 1, 4)).toBe(2);
    expect(walkMarks(1, -1, 4)).toBe(0);
    expect(walkMarks(3, 1, 4)).toBe(3);
    expect(walkMarks(0, -1, 4)).toBe(0);
  });

  test("with none picked, J picks the first and K the last", () => {
    expect(walkMarks(null, 1, 4)).toBe(0);
    expect(walkMarks(null, -1, 4)).toBe(3);
    expect(walkMarks(null, 1, 0)).toBeNull();
  });
});

describe("goTo", () => {
  test("sets the mark's keys over the address, keeping the tab and every other key", () => {
    expect(goTo({ tab: ["trace"], entry: ["4"], step: ["9/27"] }, mark("3", { step: ["12"] }))).toEqual({ tab: ["trace"], entry: ["4"], step: ["12"] });
  });
});
