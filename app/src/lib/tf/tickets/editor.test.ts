/** The view editor's pure rules (#814): text to conditions and back, the board's columns, the preview's counts. */
import { describe, expect, test } from "vitest";

import { conditionsText, moveColumn, onePerStatus, parseConditions, storedColumns, type EditColumn } from "./editor";

describe("text to conditions to text", () => {
  // One text per grammar key of #811 and the two built keys the editor
  // offers (`under:` for Epic, `updated:`), each as the editor writes it.
  test.each([
    ['project:PAY issuetype:Bug -status:Done label:"tech debt" sepa retry'],
    ['-status:Done status:"To Do"'],
    ["under:PAY-200"],
  ])("%s", (text) => {
    expect(conditionsText(parseConditions(text))).toBe(text);
  });

  test("reads each key into its field, sign and values", () => {
    expect(parseConditions('project:PAY -status:Done status:"In Review" -status:"To Do" refund').conditions).toEqual([
      { field: "project", negated: false, values: ["PAY"] },
      { field: "status", negated: true, values: ["Done", "To Do"] },
      { field: "status", negated: false, values: ["In Review"] },
    ]);
    expect(parseConditions("has:blocker under:PAY-200 updated:30d assigned:week sprint:current").conditions).toEqual([
      { field: "signal", negated: false, values: ["blocker"] },
      { field: "epic", negated: false, values: ["PAY-200"] },
      { field: "updated", negated: false, values: ["30d"] },
      { field: "assigned", negated: false, values: ["week"] },
      { field: "sprint", negated: false, values: ["current"] },
    ]);
  });

  test("anything that is not a condition stays as typed in the words, in its order", () => {
    const read = parseConditions('is:mine sepa project:PAY "partial refund" /jira');
    expect(read.words).toBe('is:mine sepa "partial refund" /jira');
    expect(conditionsText(read)).toBe('project:PAY is:mine sepa "partial refund" /jira');
    // ... and the conditions round-trip from there.
    expect(parseConditions(conditionsText(read))).toEqual(read);
  });

  test("a condition with no value writes nothing; a key with an empty value is a word", () => {
    expect(conditionsText({ conditions: [{ field: "status", negated: false, values: [] }], words: "" })).toBe("");
    expect(parseConditions("status:").words).toBe("status:");
  });
});

describe("the board's columns", () => {
  const statuses = ["To Do", "In Progress", "In Review", "Done"];

  test("one column per status is stored as none of its own; anything else as typed, a blank limit as none", () => {
    expect(storedColumns(onePerStatus(statuses), statuses)).toEqual([]);
    const own: EditColumn[] = [
      { name: "Open", statuses: ["To Do"], limit: null },
      { name: "Working", statuses: ["In Progress", "In Review"], limit: 0 },
      { name: "Shipped", statuses: ["Done"], limit: 4 },
    ];
    expect(storedColumns(own, statuses)).toEqual([
      { name: "Open", statuses: ["To Do"], limit: null },
      { name: "Working", statuses: ["In Progress", "In Review"], limit: null },
      { name: "Shipped", statuses: ["Done"], limit: 4 },
    ]);
    // Reordered, it is the reader's own.
    expect(storedColumns(moveColumn(onePerStatus(statuses), 0, 1), statuses)).toHaveLength(4);
  });
});
