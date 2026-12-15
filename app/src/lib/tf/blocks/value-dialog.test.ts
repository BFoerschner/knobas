/**
 * Unit tests for the value dialog's pure model (`value-dialog.ts`, #2973):
 *
 * - *Every write* for an item's own, local or folded-list name (including `before`, picking the pressed write, hiding
 *   the left list when there is only one entry).
 * - *At each pass of `<loop>`* for a parameter of a loop's pass (picking the pressed pass, keeping non-loop parameters
 *   scoped to their step).
 * - *Where it stands* for a held loose file (every name holding the same `file.key`, with *passed in as …*, *came back
 *   as …*, *set …*, `before` holding it, and `fromBefore` fallback).
 * - External link resolution (`askForOpenParam`), `followedInBlock`, `safeTryName`, and `valueWords` with file tags.
 */
import { describe, expect, test } from "vitest";

import type { HeldValue, LooseFile, ValueWrite } from "../../ipc/entity";
import { askForOpenParam, buildValueDialog, followedInBlock, safeTryName, standingRole } from "./value-dialog";
import { valueWords, type ValuesBlock } from "./values-by-step";
import { BEFORE } from "./values-views";

const text = (s: string, cut?: boolean): HeldValue => (cut === undefined ? { type: "text", text: s } : { type: "text", text: s, cut });

const loose = (key: string, path: string, follows?: string): LooseFile => ({
  key,
  path,
  size: 120,
  format: "xml",
  ...(follows === undefined ? {} : { follows }),
});

const fileVal = (key: string, label: string, path: string, tag?: string, follows?: string): Extract<HeldValue, { type: "file" }> => ({
  type: "file",
  file: loose(key, path, follows),
  opens: { label, path: "transfer/reefer-1", state: { tab: ["messages"], file: [key] } },
  ...(tag === undefined ? {} : { tag }),
});

const msg411 = fileVal("m-411", "orderMessage", "messages/411.xml", "411");
const msg412 = fileVal("m-412", "orderMessage", "messages/412.xml", "412", "m-411");
const msg418 = fileVal("m-418", "bayMsg", "messages/418.xml", "418");

const wStatus1: ValueWrite = { entry: 1, at: "2026-08-19T14:00:01Z", name: "status", before: text("new"), after: text("queued"), expression: "stage.init" };
const wStatus2: ValueWrite = { entry: 4, at: "2026-08-19T14:00:04Z", name: "status", before: text("queued"), after: text("lifted"), expression: "stage.lift" };
const wSingle: ValueWrite = { entry: 4, at: "2026-08-19T14:00:04Z", name: "crane", after: text("C-04") };

const wBodyIn: ValueWrite = { entry: 4, at: "2026-08-19T14:00:04.100Z", name: "body", side: "in", after: msg412 };
const wRespOut: ValueWrite = { entry: 4, at: "2026-08-19T14:00:04.500Z", name: "response", side: "out", after: msg412 };
const wOrderSet: ValueWrite = { entry: 5, at: "2026-08-19T14:00:05.000Z", name: "orderMessage", before: msg411, after: msg412, expression: "response" };

const wBayIn1: ValueWrite = { entry: 11, at: "2026-08-19T14:00:11Z", name: "bay", side: "in", after: text("B01") };
const wBayOut1: ValueWrite = { entry: 12, at: "2026-08-19T14:00:12Z", name: "bay", side: "out", after: text("B01-ok") };
const wBayIn2: ValueWrite = { entry: 14, at: "2026-08-19T14:00:14Z", name: "bay", side: "in", after: text("B02") };
const wBayIn3: ValueWrite = { entry: 17, at: "2026-08-19T14:00:17Z", name: "bay", side: "in", after: text("B03") };
const wBayList0: ValueWrite = { entry: 12, at: "2026-08-19T14:00:12Z", name: "bays[0000]", after: msg418 };
const wBayList1: ValueWrite = { entry: 15, at: "2026-08-19T14:00:15Z", name: "bays[0001]", after: text("B02") };
const wLocalGone: ValueWrite = { entry: 15, at: "2026-08-19T14:00:15Z", name: "temp", local: "Count bays", before: text("a") };

const sampleBlock: ValuesBlock = {
  type: "values_by_step",
  pick: "step",
  open: "value",
  before: {
    label: "Start",
    values: [
      { name: "status", value: text("new") },
      { name: "orderMessage", value: msg411 },
    ],
  },
  columns: [
    { first: 1, last: 2, label: "Intake", number: 1 },
    { first: 4, last: 5, label: "Lift", number: 2 },
    {
      first: 10,
      last: 18,
      label: "Count bays",
      number: 3,
      passes: [
        { first: 11, last: 12, label: "B01" },
        { first: 14, last: 15, label: "B02" },
        { first: 17, last: 18, label: "B03" },
      ],
    },
  ],
  writes: [wStatus1, wStatus2, wSingle, wBodyIn, wRespOut, wOrderSet, wBayIn1, wBayOut1, wBayIn2, wBayIn3, wBayList0, wBayList1, wLocalGone],
};

describe("buildValueDialog", () => {
  test("lists Every write for a name, includes before, and picks the pressed write", () => {
    const m = buildValueDialog(sampleBlock, { kind: "name", name: "status", write: wStatus1 }, "transfer");
    expect(m.title).toBe("status");
    expect(m.subtitle).toBe("Set in the transfer");
    expect(m.kind).toBe("writes");
    expect(m.listHeading).toBe("Every write");
    expect(m.entries.map((e) => [e.step, e.value?.type === "text" ? e.value.text : undefined])).toEqual([
      ["Start", "new"],
      ["1 Intake", "queued"],
      ["2 Lift", "lifted"],
    ]);
    expect(m.picked).toBe(1);
    expect(m.entries[1]?.expression).toBe("stage.init");
    expect(m.entries[1]?.before).toEqual(text("new"));

    const mBefore = buildValueDialog(sampleBlock, { kind: "name", name: "status", write: BEFORE }, "transfer");
    expect(mBefore.picked).toBe(0);
  });

  test("single write leaves one entry so the dialog hides its left list", () => {
    const m = buildValueDialog(sampleBlock, { kind: "name", name: "crane", write: wSingle }, "transfer");
    expect(m.entries).toHaveLength(1);
    expect(m.picked).toBe(0);
    expect(m.entries[0]?.step).toBe("2 Lift");
  });

  test("local name stays separate and supports dropped (gone) write", () => {
    const m = buildValueDialog(sampleBlock, { kind: "name", name: "temp", local: "Count bays", write: wLocalGone }, "transfer");
    expect(m.subtitle).toBe("Count bays");
    expect(m.entries).toHaveLength(1);
    expect(m.entries[0]?.value).toBeUndefined();
    expect(m.entries[0]?.before).toEqual(text("a"));
  });

  test("folded list base name gathers all indexed entries", () => {
    const m = buildValueDialog(sampleBlock, { kind: "name", name: "bays", list: true }, "transfer");
    expect(m.entries).toHaveLength(2);
    expect(m.entries[0]?.step).toContain("[0000]");
    expect(m.entries[1]?.step).toContain("[0001]");
  });

  test("parameter of a loop's pass lists At each pass of <loop> on the same side and picks the pressed pass", () => {
    const m = buildValueDialog(sampleBlock, { kind: "name", name: "bay", side: "in", write: wBayIn2 }, "transfer");
    expect(m.kind).toBe("passes");
    expect(m.listHeading).toBe("At each pass of Count bays");
    expect(m.subtitle).toBe("Passed in");
    expect(m.entries.map((e) => [e.step, e.value?.type === "text" ? e.value.text : undefined])).toEqual([
      ["pass 1 of 3 B01", "B01"],
      ["pass 2 of 3 B02", "B02"],
      ["pass 3 of 3 B03", "B03"],
    ]);
    expect(m.picked).toBe(1);
  });

  test("parameter of a non-loop step stays scoped to that step and its side", () => {
    const m = buildValueDialog(sampleBlock, { kind: "name", name: "body", side: "in", write: wBodyIn }, "transfer");
    expect(m.kind).toBe("writes");
    expect(m.entries).toHaveLength(1);
    expect(m.entries[0]?.step).toBe("2 Lift");
  });

  test("message lists Where it stands with every name holding the same loose file and picks the pressed write", () => {
    const m = buildValueDialog(sampleBlock, { kind: "file", file: msg412, write: wRespOut }, "transfer");
    expect(m.title).toBe("orderMessage");
    expect(m.tag).toBe("412");
    expect(m.subtitle).toBe("messages/412.xml");
    expect(m.kind).toBe("stands");
    expect(m.listHeading).toBe("Where it stands");
    expect(m.entries.map((e) => [e.step, e.role])).toEqual([
      ["2 Lift", "passed in as body"],
      ["2 Lift", "came back as response"],
      ["2 Lift", "set orderMessage"],
    ]);
    expect(m.picked).toBe(1);
  });

  test("message opened from a before chip resolves to its prior holding write or before entry", () => {
    const m = buildValueDialog(sampleBlock, { kind: "file", file: msg411, write: wOrderSet, fromBefore: true }, "transfer");
    expect(m.entries).toHaveLength(1);
    expect(m.entries[0]?.step).toBe("Start");
    expect(m.entries[0]?.role).toBe("held as orderMessage");
    expect(m.picked).toBe(0);
  });
});

describe("askForOpenParam and helpers", () => {
  test("resolves name at the picked step, pass, or latest write", () => {
    expect(askForOpenParam(sampleBlock, "status", "1")).toEqual({
      kind: "name",
      name: "status",
      local: undefined,
      side: undefined,
      write: wStatus1,
    });
    expect(askForOpenParam(sampleBlock, "status", null)).toEqual({
      kind: "name",
      name: "status",
      local: undefined,
      side: undefined,
      write: wStatus2,
    });
    expect(askForOpenParam(sampleBlock, "bay", "10/14")).toEqual({
      kind: "name",
      name: "bay",
      local: undefined,
      side: "in",
      write: wBayIn2,
    });
    expect(askForOpenParam(sampleBlock, "missing", "1")).toBeNull();
    expect(askForOpenParam(sampleBlock, "bays", null)).toEqual({ kind: "name", name: "bays", list: true });
  });

  test("followedInBlock finds the loose file a file follows", () => {
    expect(followedInBlock(sampleBlock, msg412.file)).toEqual(msg411.file);
    expect(followedInBlock(sampleBlock, msg411.file)).toBeNull();
  });

  test("standingRole, safeTryName, and valueWords with file tags", () => {
    expect(standingRole({ name: "body", side: "in" })).toBe("passed in as body");
    expect(standingRole({ name: "response", side: "out" })).toBe("came back as response");
    expect(standingRole({ name: "orderMessage" })).toBe("set orderMessage");
    expect(safeTryName("bays[0000]")).toBe("bays_0000_");
    expect(safeTryName("...")).toBe("value");
    expect(valueWords(msg412)).toBe("orderMessage 412");
    expect(valueWords(fileVal("k", "plain", "p.xml"))).toBe("plain");
  });
});
