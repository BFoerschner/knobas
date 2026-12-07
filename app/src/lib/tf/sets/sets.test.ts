/** Link sets' words (#866): a rule's line in prototype-6's spelling, and the per-kind contents. */
import { expect, test } from "vitest";

import { patternQuery } from "./sets";

test("the pattern dialog's fields are written in the search grammar the backend reads", () => {
  expect(patternQuery("pipeline", "Payouts", "Payout_*")).toBe("project:Payouts name:Payout_*");
  expect(patternQuery("pipeline", "", "")).toBe("name:*");
  expect(patternQuery("pipeline", "PSP client", "Psp*")).toBe('project:"PSP client" name:Psp*');
  expect(patternQuery("page", "OPS", "")).toBe("project:OPS");
  expect(patternQuery("page", "OPS", "On-call handbook")).toBe('project:OPS under:"On-call handbook"');
});
