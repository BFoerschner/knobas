import { expect, test } from "vitest";

import { hintStore, hintable, hintedPaths, keepHint } from "./xsd-hint";
import type { KeptStorage } from "../tf/kept-value";

function memory(): KeptStorage & { held: Map<string, string> } {
  const held = new Map<string, string>();
  return { held, getItem: (k) => held.get(k) ?? null, setItem: (k, v) => void held.set(k, v), removeItem: (k) => void held.delete(k) };
}
const NOW = Date.UTC(2026, 10, 25);
const SET = ["schemas/openTRANS_ORDER_1_0.xsd", "schemas/bmecat_2005.xsd", "@repo/gitea%3At%2Fc/x/y.xsd", "@download/ab12", "@knobas/xml.xsd"];

test("only paths the walk makes are taken; an address, a question, a climb or a control character is not", () => {
  for (const ok of SET) expect(hintable(ok)).toBe(true);
  for (const no of ["", "/etc/passwd", "../x.xsd", "a/../../x.xsd", "a//b.xsd", "./a.xsd", "https://example.com/a.xsd", "file:///a.xsd", "c:/a.xsd", "?index", "?elsewhere:urn:a", "@repo/", "@repo/x", "@download/", "@other/a.xsd", "a\\b.xsd", "a\u0000b", "a\nb", "x".repeat(1025), 5, null]) expect(hintable(no)).toBe(false);
  // A set that read one such path keeps no hint.
  const held = memory();
  const store = hintStore(() => held);
  keepHint(store, "k", ["a.xsd", "https://example.com/b.xsd"], NOW);
  expect(hintedPaths(store, "k", NOW)).toEqual([]);
});

