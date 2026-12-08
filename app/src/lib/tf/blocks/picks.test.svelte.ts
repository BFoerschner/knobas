/**
 * `Picks.keep` (#2799): a pick of a row the table no longer draws goes, the others stay, and a shift-click no longer
 * stretches from a row that went.
 */
import { expect, test } from "vitest";

import { Picks } from "./picks.svelte";

test("keep drops the picks of rows no longer drawn and keeps the others", () => {
  const picks = new Picks();
  picks.flip("a");
  picks.flip("c");
  picks.keep(["a", "b"]);
  expect([...picks.keys]).toEqual(["a"]);
  picks.keep([]);
  expect(picks.size).toBe(0);
});

test("a shift-click after the anchor's row went picks that row alone", () => {
  const picks = new Picks();
  picks.flip("a");
  picks.flip("c");
  picks.keep(["a", "b", "d"]);
  picks.stretch(["a", "b", "c", "d"], "d");
  expect([...picks.keys].sort()).toEqual(["a", "d"]);
});
