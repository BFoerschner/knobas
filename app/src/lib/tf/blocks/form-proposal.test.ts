/**
 * Pure form-proposal logic (#3019): `proposedValue`, `proposedEdits`, `proposalLine`, and `unchangedSecretsLine`.
 */
import { describe, expect, test } from "vitest";
import type { FormField, FormProposal } from "../../ipc/entity";
import { LABELS_FIELD, markOf, proposalLine, proposedEdits, proposedValue, queuedValues, READ_FIELD, unchangedSecretsLine } from "./form";

const FIELDS: FormField[] = [
  { id: "key", label: "Key", read_only: true, kind: { type: "text", value: "lane-reefer", proposed: "ignored" } },
  { id: "name", label: "Name", kind: { type: "text", value: "Reefer lane", proposed: "Reefer lane" } },
  { id: "note", label: "Note", kind: { type: "long_text", value: "", proposed: "Old note" } },
  { id: "speed", label: "Speed limit", kind: { type: "number", value: "30", proposed: "25" } },
  {
    id: "mode",
    label: "Mode",
    kind: {
      type: "choice",
      value: "rush",
      proposed: "steady",
      options: [
        { value: "steady", label: "Steady" },
        { value: "rush", label: "Rush hours" },
      ],
    },
  },
  { id: "night", label: "Night shifts", kind: { type: "on_off", value: true, proposed: false } },
  { id: "gate", label: "Gate code", kind: { type: "secret", set: true } },
  { id: "token", label: "API token", kind: { type: "secret", set: false } },
];

describe("proposedValue and proposedEdits", () => {
  test("extracts proposed values for every editable kind, skipping read-only, equal, and value-less fields", () => {
    expect(proposedValue({ type: "text", value: "a" })).toBeNull();
    expect(proposedValue({ type: "text", value: "a", proposed: "b" })).toBe("b");
    expect(proposedValue({ type: "on_off", value: true, proposed: false })).toBe("false");
    expect(proposedValue({ type: "secret", set: true })).toBeNull();

    const edits = proposedEdits(FIELDS);
    expect([...edits.entries()]).toEqual([
      ["note", "Old note"],
      ["speed", "25"],
      ["mode", "steady"],
      ["night", "false"],
    ]);
    expect(markOf(FIELDS[3]!, edits)).toBe("was 30 → is 25");
    expect(markOf(FIELDS[4]!, edits)).toBe("was Rush hours → is Steady");
    expect(markOf(FIELDS[5]!, edits)).toBe("was on → is off");
    expect(queuedValues(FIELDS, edits)).toEqual({
      note: "Old note",
      speed: "25",
      mode: "steady",
      night: "false",
      [READ_FIELD]: JSON.stringify({ note: "", speed: "30", mode: "rush", night: "true" }),
      [LABELS_FIELD]: JSON.stringify({ note: "Note", speed: "Speed limit", mode: "Mode", night: "Night shifts" }),
    });
  });
});

describe("proposalLine and unchangedSecretsLine", () => {
  test("adds Nothing is saved yet. without doubling terminal punctuation", () => {
    expect(proposalLine({ from: "The values of 24.06.2025, 08:28." })).toBe("The values of 24.06.2025, 08:28. Nothing is saved yet.");
    expect(proposalLine({ from: "The values of version 1" })).toBe("The values of version 1. Nothing is saved yet.");
    expect(proposalLine({ from: "  The values of 19.08.2026, 16:20, by lena.kette!  " })).toBe("The values of 19.08.2026, 16:20, by lena.kette! Nothing is saved yet.");
  });

  test("names unchanged secrets by their field labels in singular or plural", () => {
    const base: FormProposal = { from: "The values of version 1." };
    expect(unchangedSecretsLine(FIELDS, base)).toBeNull();
    expect(unchangedSecretsLine(FIELDS, { ...base, unchanged_secrets: [] })).toBeNull();
    expect(unchangedSecretsLine(FIELDS, { ...base, unchanged_secrets: ["gate"] })).toBe("Gate code differed in this version and stays as it is.");
    expect(unchangedSecretsLine(FIELDS, { ...base, unchanged_secrets: ["gate", "token"] })).toBe("Gate code and API token differed in this version and stay as they are.");
  });
});
