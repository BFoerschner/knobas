/**
 * The protocol's two pure rules (issue #289).
 *
 * The action-item fixture is **the same body** `knobas_app::protocol`'s
 * `action_items_are_the_bullets_under_their_own_heading` uses, and the
 * expectations are the same three items. That is what keeps one rule with two
 * implementations from becoming two rules: a change to either side that made
 * them disagree fails here or there.
 */
import { expect, test } from "vitest";

import { actionItems, protocolDayOf, publishableSources } from "./protocol";

/** The fixture the Rust battery uses, character for character. */
const BODY = `# Standup 2026-09-03

## Notes

- Jonas is on the payout retry
- [ ] this looks like an action item and is not one

## Action items

- [ ] Ask Ines about the SEPA retry
- [x] Book the postmortem
* Star bullets count
-
- [ ]

## Attendees

- Mara
`;

function source(id: string, kind: string, enabled = true) {
  return { id, display_name: id.toUpperCase(), adapter_kind: kind, enabled };
}

test("only the bullets under the action-items heading are action items", () => {
  expect(actionItems(BODY)).toEqual([
    { text: "Ask Ines about the SEPA retry", done: false },
    { text: "Book the postmortem", done: true },
    { text: "Star bullets count", done: false },
  ]);
});

test("an empty bullet is not an action item", () => {
  // The template ships exactly this, and a *Create ticket* button on it would
  // file a ticket called nothing.
  expect(actionItems("## Action items\n\n- [ ] \n")).toEqual([]);
});

test("an adapter that does not declare create_page offers nothing, whatever it is called", () => {
  // The same source id, the same adapter kind, one declaration removed. If the
  // rule read the name or the kind instead of the declaration, this would
  // still be offered — and `submit_write` would refuse the op it queued.
  expect(
    publishableSources([source("confluence", "confluence")], [
      { adapter_kind: "confluence", write_ops: ["comment"] },
    ]),
  ).toEqual([]);
});

test("a title that is not exactly a protocol's names no day", () => {
  for (const title of [
    "Standup notes",
    "standup 2026-09-03",
    "Standup 2026-09-03 (copy)",
    " Standup 2026-09-03",
    "Standup 2026-9-3",
    "Standup 2026-02-30",
    "Standup 2026-13-01",
    "Untitled note",
  ]) {
    expect(protocolDayOf(title), title).toBeNull();
  }
});
