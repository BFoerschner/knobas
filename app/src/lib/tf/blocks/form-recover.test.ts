/**
 * Direct only, the ask and the address after (spec #2879, #2882): a form's *Save* that asks completes the adapter's
 * sentence head with the changed fields by their labels; a direct write is said in its button's own words, *Recovering…*
 * and *Not recovered*, and one with no answer says it may have happened and is not sent again.
 */
import { describe, expect, test } from "vitest";

import { askOf, doingOf, SAVE_WORDS, saidOfReply, writeWords, type FormBlock } from "./form";

const form: FormBlock = {
  type: "form",
  item: "yard:reefer-4711",
  fields: [
    { id: "waitsAt", label: "Waits at", read_only: true, kind: { type: "text", value: "Weigh" } },
    { id: "status", label: "status", kind: { type: "text", value: "held" } },
    { id: "note", label: "note", kind: { type: "long_text", value: "" } },
    { id: "gate", label: "Gate code", kind: { type: "secret", set: true } },
  ],
  save: { id: "recover_with_changes", label: "Recover", ask: "Recover transfer reefer-4711" },
  after: {},
};

describe("the ask", () => {
  test("completes the sentence head with the changed fields by their labels, in the form's order", () => {
    expect(askOf(form, new Map([["status", "released"]]))).toBe("Recover transfer reefer-4711 with changes to status?");
    expect(askOf(form, new Map([["note", "x"], ["status", "released"]]))).toBe("Recover transfer reefer-4711 with changes to status and note?");
    expect(askOf(form, new Map([["gate", "Tide"], ["note", "x"], ["status", "released"]]))).toBe("Recover transfer reefer-4711 with changes to status, note and Gate code?");
  });

  test("a field edited back to its value as read is no change, and a form that asks nothing asks nothing", () => {
    expect(askOf(form, new Map([["status", "held"]]))).toBe("Recover transfer reefer-4711?");
    expect(askOf({ ...form, save: { id: "save_lane_settings" } }, new Map([["status", "released"]]))).toBeNull();
  });
});

describe("a direct write's words", () => {
  test("are its button's: Recovering…, Recovered., Not recovered, Could not recover", () => {
    expect(doingOf("Recover")).toEqual({ tone: "muted", text: "Recovering…" });
    const words = writeWords("Recover");
    expect(words).toMatchObject({ writes: true, done: "Recovered.", refused: "Not recovered", failed: "Could not recover" });
    expect(saidOfReply({ kind: "refused", reason: "reefer-4711 waits at Lash now" }, words)).toEqual({ tone: "err", text: "Not recovered: reefer-4711 waits at Lash now" });
    expect(saidOfReply({ kind: "unanswered", message: "No answer from the source: it may have been stored" }, words)).toEqual({
      tone: "warn",
      text: "No answer from the source: it may have been recovered, so it is not sent again.",
    });
  });

  test("Save's are slice 5's", () => {
    expect(writeWords("Save")).toEqual(SAVE_WORDS);
    expect(doingOf("Save")).toEqual({ tone: "muted", text: "Saving…" });
  });
});
