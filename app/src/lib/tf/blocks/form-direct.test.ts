/**
 * What a form's *Test* sends and says (spec #2870, #2874): every field, as read and as edited; *Test* held off by a
 * number that doesn't parse or the source's reason, never by nothing having changed; and its answer in its tone.
 */
import { describe, expect, test } from "vitest";

import { directFields, NotSent, saidOfFailure, saidOfReply, TEST_WORDS, testBlocked, type FormBlock } from "./form";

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

describe("saidOfReply", () => {
  test("the source's line in its tone, passed where it has none, a refusal's reason as a failed test, and no answer as a warning", () => {
    expect(saidOfReply({ kind: "done", line: { tone: "info", text: "Fine by the yard." } }, TEST_WORDS)).toEqual({ tone: "info", text: "Fine by the yard." });
    expect(saidOfReply({ kind: "done", line: null }, TEST_WORDS)).toEqual({ tone: "ok", text: "The test passed. Nothing was saved." });
    expect(saidOfReply({ kind: "refused", reason: "over 40 km/h" }, TEST_WORDS)).toEqual({ tone: "err", text: "The test failed: over 40 km/h" });
    expect(saidOfReply({ kind: "unanswered", message: "No answer from the source: it may have been stored" }, TEST_WORDS)).toEqual({ tone: "warn", text: "No answer from the source: it may have been stored" });
  });

  test("an error says it could not test, and a silent source's words stand as they are", () => {
    expect(saidOfFailure({ code: "unreachable", message: "the yard is down" }, TEST_WORDS)).toEqual({ tone: "err", text: "Could not test: the yard is down" });
    expect(saidOfFailure(new NotSent("Yard did not answer, so nothing was tested: down"), TEST_WORDS)).toEqual({ tone: "err", text: "Yard did not answer, so nothing was tested: down" });
    expect(saidOfFailure(new Error("Yard did not answer, so nothing was tested: down"), TEST_WORDS), "the words alone are no refusal").toEqual({
      tone: "err",
      text: "Could not test: Yard did not answer, so nothing was tested: down",
    });
  });
});
