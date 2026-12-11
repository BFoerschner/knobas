/**
 * What a form's *Test* sends and says (spec #2870, #2874): every field, as read and as edited; *Test* held off by a
 * number that doesn't parse or the source's reason, never by nothing having changed; and its answer in its tone.
 */
import { describe, expect, test } from "vitest";

import { directFields, saidOf, testBlocked, type FormBlock } from "./form";

const form: FormBlock = {
  type: "form",
  item: "yard:lane-reefer",
  title: "Lane settings",
  fields: [
    { id: "key", label: "Key", read_only: true, kind: { type: "text", value: "lane-reefer" } },
    { id: "speed", label: "Speed limit", kind: { type: "number", value: "25" } },
    { id: "night", label: "Night shifts", kind: { type: "on_off", value: false } },
  ],
  save: { id: "save_lane_settings" },
  test: { id: "test_lane_settings" },
};

describe("directFields", () => {
  test("every field goes, changed or not, as read and as edited; a read-only one as read", () => {
    const edits = new Map([
      ["speed", "45"],
      ["key", "lane-other"],
    ]);
    expect(directFields(form.fields, edits)).toEqual([
      { kind: "plain", id: "key", read: "lane-reefer", edited: "lane-reefer" },
      { kind: "plain", id: "speed", read: "25", edited: "45" },
      { kind: "plain", id: "night", read: "false", edited: "false" },
    ]);
  });
});

describe("testBlocked", () => {
  test("Test is on with nothing changed, off for a number that doesn't parse, and off with the source's reason", () => {
    expect(testBlocked(form, new Map())).toBeNull();
    expect(testBlocked(form, new Map([["speed", "fast"]]))).toBe("Speed limit is not a number.");
    expect(testBlocked({ ...form, test: { id: "test_lane_settings", disabled: "Read from the mirror." } }, new Map())).toBe("Read from the mirror.");
    const { test: _, ...untested } = form;
    expect(testBlocked(untested, new Map([["speed", "fast"]])), "no Test").toBeNull();
  });
});

describe("saidOf", () => {
  test("the source's line in its tone, done where it has none, a refusal's reason as an error, and no answer as a warning", () => {
    expect(saidOf({ kind: "done", line: { tone: "info", text: "Fine by the yard." } }, "Test")).toEqual({ tone: "info", text: "Fine by the yard." });
    expect(saidOf({ kind: "done", line: null }, "Try")).toEqual({ tone: "ok", text: "Try: done." });
    expect(saidOf({ kind: "refused", reason: "over 40 km/h" }, "Test")).toEqual({ tone: "err", text: "over 40 km/h" });
    expect(saidOf({ kind: "unanswered", message: "No answer from the source: it may have been stored" }, "Test")).toEqual({ tone: "warn", text: "No answer from the source: it may have been stored" });
  });
});
