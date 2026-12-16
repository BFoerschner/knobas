/**
 * Pure narrowing, active-row tracking, and option-only commit rules for a form's searchable `choice` box (#3018).
 */
import { describe, expect, test } from "vitest";

import type { ChoiceOption } from "../../ipc/entity";
import {
  CHOICE_SEARCH_FROM,
  choiceLabel,
  exactChoiceOnBlur,
  filterChoiceOptions,
  isSearchableChoice,
  resolveActiveIndex,
  stepActiveIndex,
} from "./choice-box";

function makeOptions(count: number): ChoiceOption[] {
  return Array.from({ length: count }, (_, i) => ({
    value: `cred-${String(i + 1).padStart(2, "0")}`,
    label: `Credential ${String(i + 1).padStart(2, "0")} (${i % 2 === 0 ? "SAP" : "SFTP"} prod)`,
  }));
}

describe("choice-box", () => {
  test("short lists stay a select; lists at or above CHOICE_SEARCH_FROM become searchable", () => {
    expect(isSearchableChoice(makeOptions(CHOICE_SEARCH_FROM - 1))).toBe(false);
    expect(isSearchableChoice(makeOptions(CHOICE_SEARCH_FROM))).toBe(true);
    expect(isSearchableChoice(makeOptions(60))).toBe(true);
  });

  test("filterChoiceOptions shows all options until typed, then narrows by every word anywhere in the label", () => {
    const options = makeOptions(60);
    // Focus alone (typed=false) shows every option even though the box holds the picked label.
    expect(filterChoiceOptions(options, options[0]!.label, false)).toHaveLength(60);
    // Blank typed query shows every option.
    expect(filterChoiceOptions(options, "   ", true)).toHaveLength(60);
    // Substring anywhere in the label, case-insensitive, keeps the adapter's order.
    const hits = filterChoiceOptions(options, "sftp 4", true);
    expect(hits.map((o) => o.value)).toEqual(["cred-04", "cred-14", "cred-24", "cred-34", "cred-40", "cred-42", "cred-44", "cred-46", "cred-48", "cred-54"]);
    // Non-matching text leaves nothing.
    expect(filterChoiceOptions(options, "does-not-exist", true)).toEqual([]);
  });

  test("choiceLabel returns the option label or falls back to the raw value", () => {
    const options = makeOptions(10);
    expect(choiceLabel(options, "cred-03")).toBe("Credential 03 (SAP prod)");
    expect(choiceLabel(options, "missing")).toBe("missing");
  });

  test("resolveActiveIndex keeps the active option by value across fresh arrays, else clamps fallback", () => {
    const first = makeOptions(12);
    // Fresh array with two extra options prepended shifts cred-05 from index 4 to index 6.
    const shifted: ChoiceOption[] = [
      { value: "new-a", label: "Alpha" },
      { value: "new-b", label: "Beta" },
      ...first.map((o) => ({ ...o })),
    ];
    expect(resolveActiveIndex(shifted, { value: "cred-05", fallback: 4 })).toBe(6);
    // Active option removed: falls back to clamped previous index.
    expect(resolveActiveIndex(first.slice(0, 3), { value: "cred-05", fallback: 4 })).toBe(2);
    // Empty list: -1.
    expect(resolveActiveIndex([], { value: "cred-01", fallback: 0 })).toBe(-1);
  });

  test("stepActiveIndex moves one step within bounds and handles empty or unset index", () => {
    const options = makeOptions(10);
    expect(stepActiveIndex(options, 0, 1)).toBe(1);
    expect(stepActiveIndex(options, 0, -1)).toBe(0);
    expect(stepActiveIndex(options, 9, 1)).toBe(9);
    expect(stepActiveIndex(options, -1, 1)).toBe(0);
    expect(stepActiveIndex(options, -1, -1)).toBe(9);
    expect(stepActiveIndex([], 0, 1)).toBe(-1);
  });

  test("exactChoiceOnBlur only takes a unique exact label match after typing, leaving other text unchanged", () => {
    const options: ChoiceOption[] = [
      { value: "a", label: "SAP Production" },
      { value: "b", label: "SFTP Backup" },
      { value: "c1", label: "Duplicate" },
      { value: "c2", label: "Duplicate" },
    ];
    // Not typed yet -> null.
    expect(exactChoiceOnBlur(options, "SAP Production", false)).toBeNull();
    // Exact case-insensitive trimmed match -> takes that option.
    expect(exactChoiceOnBlur(options, "  sftp backup  ", true)).toEqual({ value: "b", label: "SFTP Backup" });
    // Partial match -> null (only an option can be taken).
    expect(exactChoiceOnBlur(options, "sftp", true)).toBeNull();
    // Blank -> null.
    expect(exactChoiceOnBlur(options, "   ", true)).toBeNull();
    // Ambiguous duplicate label -> null.
    expect(exactChoiceOnBlur(options, "Duplicate", true)).toBeNull();
  });
});
