/**
 * Direct only, the ask and the address after (spec #2879, #2882): a form's *Save* that asks completes the adapter's
 * sentence head with the changed fields by their labels; a direct write is said in its button's words as the adapter
 * wrote them, never inflected (*Recover, sending…*, *Recover refused*), and one with no answer says it may have gone
 * through and is not sent again.
 */
import { describe, expect, test } from "vitest";

import { askOf, directWordsOf, doingOf, SAVE_WORDS, saidOfReply, type FormBlock } from "./form";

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
  test("keep its button's words as written, never inflected: a verb with no regular ending reads right too", () => {
    expect(doingOf("Recover")).toEqual({ tone: "muted", text: "Recover, sending…" });
    expect(doingOf("Stop")).toEqual({ tone: "muted", text: "Stop, sending…" });
    const words = directWordsOf("Recover");
    expect(words).toMatchObject({ writes: true, done: "Recover, done.", refused: "Recover refused", failed: "Could not send Recover", unsent: "Recover was not sent" });
    expect(saidOfReply({ kind: "refused", reason: "reefer-4711 waits at Lash now" }, words)).toEqual({ tone: "err", text: "Recover refused: reefer-4711 waits at Lash now" });
    expect(saidOfReply({ kind: "unanswered", message: "No answer from the source: it may have been stored" }, words)).toEqual({
      tone: "warn",
      text: "No answer from the source: Recover may have gone through, so it is not sent again.",
    });
  });

  test("a Save the adapter left unlabelled is said in slice 5's words, the shell's own", () => {
    expect(directWordsOf(undefined)).toEqual(SAVE_WORDS);
    expect(doingOf(undefined)).toEqual({ tone: "muted", text: "Saving…" });
  });

  test("a button the adapter labelled Save itself keeps the adapter's words, as any other label does", () => {
    expect(doingOf("Save")).toEqual({ tone: "muted", text: "Save, sending…" });
    expect(directWordsOf("Save")).toMatchObject({ done: "Save, done.", refused: "Save refused", failed: "Could not send Save" });
  });

  test("a label that ends in … for the ask it opens is quoted without it, and an ellipsis inside it stays (#2961)", () => {
    expect(doingOf("Recover…")).toEqual({ tone: "muted", text: "Recover, sending…" });
    expect(doingOf("Recover...")).toEqual({ tone: "muted", text: "Recover, sending…" });
    expect(directWordsOf("Recover…")).toMatchObject({
      done: "Recover, done.",
      refused: "Recover refused",
      failed: "Could not send Recover",
      unanswered: "No answer from the source: Recover may have gone through, so it is not sent again.",
      unsent: "Recover was not sent",
    });
    // Words inside the label are the adapter's and stay; an ellipsis that isn't last is not the button's mark.
    expect(doingOf("Wait… then recover")).toEqual({ tone: "muted", text: "Wait… then recover, sending…" });
  });
});
