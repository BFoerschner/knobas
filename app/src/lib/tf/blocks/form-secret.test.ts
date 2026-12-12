/**
 * A form's secret field (spec #2870, #2875): it holds no value, only whether one is set; left empty it is unchanged, a
 * typed one is marked *changed* with neither value, goes to a direct *Save* and *Test* as a secret and never in a
 * queued *Save*, and where the source's set changes under it, it says so with no value.
 */
import { describe, expect, test } from "vitest";

import { changedValues, directFields, keptBegan, keptEdits, markOf, NotSent, SAVE_WORDS, saidOfFailure, saidOfReply, saveBlocked, secretChanged, sourceChange, type FormBlock } from "./form";

const gate = { id: "gate", label: "Gate code", kind: { type: "secret" as const, set: true } };
const form: FormBlock = {
  type: "form",
  item: "yard:lane-reefer",
  fields: [{ id: "speed", label: "Speed limit", kind: { type: "number", value: "25" } }, gate],
  save: { id: "save_lane_settings" },
};

describe("a secret field", () => {
  test("left empty it is unchanged: no mark, no edit kept, and Save still waits for a change", () => {
    const edits = keptEdits(form.fields, new Map([["gate", ""]]));
    expect(edits.size).toBe(0);
    expect(markOf(gate, edits)).toBeNull();
    expect(secretChanged(form.fields, edits)).toBe(false);
    expect(saveBlocked(form, edits)).toBe("Change a field to save.");
    expect(directFields(form.fields, edits)[1]).toEqual({ kind: "secret", id: "gate", set: true, edited: null });
  });

  test("typed, it is marked changed with neither value, lets Save go, and is no value of a queued Save", () => {
    const edits = keptEdits(form.fields, new Map([["gate", "Tide-Gauge-7"]]));
    expect(markOf(gate, edits)).toBe("changed");
    expect(secretChanged(form.fields, edits)).toBe(true);
    expect(saveBlocked(form, edits)).toBeNull();
    expect(changedValues(form.fields, edits)).toEqual([]);
    expect(directFields(form.fields, edits)[1]).toEqual({ kind: "secret", id: "gate", set: true, edited: "Tide-Gauge-7" });
  });

  test("a read-only secret is never sent as typed", () => {
    const fields = [{ ...gate, read_only: true }];
    expect(secretChanged(fields, new Map([["gate", "x"]]))).toBe(false);
    expect(directFields(fields, new Map([["gate", "x"]]))[0]).toEqual({ kind: "secret", id: "gate", set: true, edited: null });
  });

  test("where the source's set changes under a typed one, it says so with no value", () => {
    const edits = new Map([["gate", "Tide-Gauge-7"]]);
    const began = keptBegan(form.fields, edits, new Map());
    expect(sourceChange(gate, edits, began)).toBeNull();
    const cleared = { ...gate, kind: { type: "secret" as const, set: false } };
    expect(sourceChange(cleared, edits, began)).toBe("Changed on the source");
    expect(markOf(cleared, edits)).toBe("changed");
  });
});

describe("what a direct Save says", () => {
  test("done, refused with the source's reason, unanswered, and not sent", () => {
    expect(saidOfReply({ kind: "done", line: null }, SAVE_WORDS)).toEqual({ tone: "ok", text: "Saved." });
    expect(saidOfReply({ kind: "refused", reason: "a lane's name can't be blank" }, SAVE_WORDS)).toEqual({ tone: "err", text: "Not saved: a lane's name can't be blank" });
    expect(saidOfReply({ kind: "unanswered", message: "No answer from the source: it may have been stored" }, SAVE_WORDS)).toEqual({ tone: "warn", text: "No answer from the source: it may have been stored" });
    expect(saidOfFailure(new NotSent("Harbour yard did not answer, so nothing was saved: down"), SAVE_WORDS)).toEqual({ tone: "err", text: "Harbour yard did not answer, so nothing was saved: down" });
  });
});
