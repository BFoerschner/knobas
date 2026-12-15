/**
 * A form's loose-file field (spec #2879, #2883): its value as read is its loose file's key, an edit is the reader's
 * text. Edited, even to nothing, it is marked *changed*, named in the ask, never a value of a queued *Save*, and goes to
 * a direct *Save* as bytes; left alone, it is handed back as read. A character the picked set can't hold keeps *Save*
 * off with its reason, and a version written again under the edit says so.
 */
import { describe, expect, test } from "vitest";

import { askOf, changedValues, directFields, directShape, keptBegan, keptEdits, looseChanged, markOf, saveBlocked, sourceChange, type FormBlock } from "./form";

const file = { key: "rail-1-m2", path: "Discharge/ordersOut", content_type: "application/edifact", size: 185, unchanging: true };
const orders = { id: "ordersOut", label: "ordersOut", kind: { type: "loose_file" as const, file } };
const status = { id: "status", label: "status", kind: { type: "text" as const, value: "held" } };
const form: FormBlock = {
  type: "form",
  item: "yard:rail-1",
  fields: [status, orders],
  save: { id: "recover_with_changes", label: "Recover", ask: "Recover transfer rail-1" },
  after: {},
};
const AS_READ = Uint8Array.from([0x55, 0x4e, 0x41, 0xfc]);
const EDITED = Uint8Array.from([0x55, 0x4e, 0x42, 0xfc]);

describe("a loose-file field", () => {
  test("left alone, it is unchanged, and goes to a direct Save with the bytes as read", () => {
    const edits = keptEdits(form.fields, new Map());
    expect(markOf(orders, edits)).toBeNull();
    expect(looseChanged(form.fields, edits)).toBe(false);
    expect(saveBlocked(form, edits)).toBe("Change a field to save.");
    expect(directFields(form.fields, edits, () => AS_READ)[1]).toEqual({ kind: "bytes", id: "ordersOut", read: "rail-1-m2", edited: "VU5B/A==" });
    // Never read whole: nothing to hand back.
    expect(directFields(form.fields, edits, () => null)[1]).toEqual({ kind: "bytes", id: "ordersOut", read: "rail-1-m2", edited: null });
  });

  test("edited, even to nothing, it is marked changed, asked about by its label, and never a queued value", () => {
    for (const text of ["UNBü", ""]) {
      const edits = keptEdits(form.fields, new Map([["ordersOut", text]]));
      expect(markOf(orders, edits)).toBe("changed");
      expect(looseChanged(form.fields, edits)).toBe(true);
      expect(saveBlocked(form, edits)).toBeNull();
      expect(changedValues(form.fields, edits)).toEqual([]);
      expect(askOf(form, edits)).toBe("Recover transfer rail-1 with changes to ordersOut?");
    }
    const edits = new Map([["ordersOut", "UNBü"]]);
    expect(directFields(form.fields, edits, () => EDITED)[1]).toEqual({ kind: "bytes", id: "ordersOut", read: "rail-1-m2", edited: "VU5C/A==" });
    expect(directShape(form.fields, edits)).toContain("UNBü");
  });

  test("a character the set can't hold keeps Save off with its reason", () => {
    const edits = new Map([["ordersOut", "Kőszeg"]]);
    const why = "ordersOut: Line 1 holds “ő”, which Windows-1252 can't hold.";
    expect(saveBlocked(form, edits, why)).toBe(why);
  });

  test("a version written again under the edit says so", () => {
    const edits = new Map([["ordersOut", "UNB"]]);
    const began = keptBegan(form.fields, edits, new Map());
    expect(began.get("ordersOut")).toBe("rail-1-m2");
    const again = { ...orders, kind: { type: "loose_file" as const, file: { ...file, key: "rail-1-m2-r1", follows: "rail-1-m2" } } };
    expect(sourceChange(again, edits, began)).toBe("Written again on the source");
    expect(sourceChange(orders, edits, began)).toBeNull();
  });
});
