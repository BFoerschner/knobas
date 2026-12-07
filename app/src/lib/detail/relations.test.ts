/**
 * How a link reads from the side you are standing on.
 *
 * A link record is directed (`from_id → to_id`) and one word describes it, but
 * the two ends do not read the same sentence: `PAY-231 blocks PAY-228` is the
 * same row as `PAY-228 blocked by PAY-231`. Spec §5a's story 7 asks for
 * exactly that, and getting it wrong is not a cosmetic bug — it inverts the
 * meaning of every row in the panel.
 */
import { expect, test } from "vitest";

import type { LinkEntry } from "../ipc/entity";
import {
  DEFAULT_RELATION,
  bornWith,
  drawn,
  groupLinks,
  readingFor,
} from "./relations";

function entry(over: { relation?: string; from?: string; to?: string; id?: string } = {}): LinkEntry {
  const from = over.from ?? "mock:PAY-231";
  const to = over.to ?? "mock:PAY-228";
  return {
    link: {
      id: over.id ?? "00000000-0000-0000-0000-000000000001",
      from_id: from,
      to_id: to,
      relation: over.relation ?? DEFAULT_RELATION,
      origin: "manual",
      note: null,
      created_by: "user",
      created_at: "2026-08-28T09:30:00Z",
      confirmed_at: "2026-08-28T09:30:00Z",
      rule: null,
      rule_class: null,
      reason: null,
    },
    other: { entity_id: to, kind: "ticket", title: "Retry storm", deleted_at: null },
  };
}

/**
 * Grouping is by the *reading*, not by the stored relation.
 *
 * The same word on two rows can be two different sentences: a `blocks` link
 * drawn from here and one drawn at here are "blocks" and "blocked by", and one
 * header over both would say the opposite of the truth for half of them.
 */
test("rows group by how they read from the viewed entity, not by the stored relation", () => {
  const viewed = "mock:PAY-231";
  const groups = groupLinks(
    [
      entry({ id: "a", relation: "blocks", from: viewed, to: "mock:PAY-228" }),
      entry({ id: "b", relation: "blocks", from: "mock:PAY-400", to: viewed }),
      entry({ id: "c", relation: "blocks", from: viewed, to: "mock:PAY-500" }),
    ],
    viewed,
  );

  expect(groups.map((group) => group.reading)).toEqual(["blocks", "blocked by"]);
  expect(groups[0]!.entries.map((item) => item.link.id)).toEqual(["a", "c"]);
  expect(groups[1]!.entries.map((item) => item.link.id)).toEqual(["b"]);
});

/**
 * Issue #445: *Link to…* draws a monitor's attachment **from either end**,
 * and both ends read the right way round.
 *
 * The stored word is one word — `monitored-by`, `knobas_app::assets`'
 * `MONITORED_BY`, which the import writes and every estate read filters on —
 * and it is a sentence about the *asset*: `knobas-gitea monitored by gitea`.
 * A reader standing on the **monitor** who picks that word would draw the row
 * backwards and get `gitea monitored by knobas-gitea`, which is the opposite
 * of the truth. So `monitors` is offered from that end, and it is the same
 * row: `inverseOf` says which word is stored, and the ends are swapped.
 *
 * Asserted as literal words and literal ids, never by re-running `drawn`'s own
 * rule: a table with `monitors` and `monitored-by` transposed would satisfy
 * any expectation computed the way the code computes it.
 */
test("monitors, picked from a monitor, stores monitored-by with the asset at the from end", () => {
  expect(drawn("monitors", "kuma:7", "asset:knobas-gitea")).toEqual({
    fromId: "asset:knobas-gitea",
    toId: "kuma:7",
    relation: "monitored-by",
  });

  // And the row that produces reads the right sentence from each end — which
  // is the whole reason for the swap.
  const row = entry({ relation: "monitored-by", from: "asset:knobas-gitea", to: "kuma:7" });
  expect(readingFor(row, "kuma:7")).toBe("monitors");
  expect(readingFor(row, "asset:knobas-gitea")).toBe("monitored by");
});

// --- the two links a captured note is born with (#502, #503) -----------------

/**
 * The pair a room or a capture hands in becomes the two born links, in that
 * order.
 *
 * Here rather than in either caller because the function is one and the callers
 * are two (`shell/Room.svelte`'s *New note*, `capture/capture.svelte.ts`'s
 * window): what each of them hands in is its own test's, and what the pair
 * becomes is this one's.
 */
test("the room and the foreground become the two born links, in that order", () => {
  expect(bornWith({ context: "ctx:sepa", foreground: "mock:PAY-231" })).toEqual([
    { target_id: "ctx:sepa", relation: "captured-in" },
    { target_id: "mock:PAY-231", relation: "captured-from" },
  ]);
});
