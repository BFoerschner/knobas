/**
 * The marks of a find and of the launcher where highlights do not inherit (#2887): the rules for every element come
 * with `data-sel-each`, put on `<html>` before the first mark is drawn, and only in an engine that needs them.
 */
import { afterEach, beforeEach, expect, test, vi } from "vitest";

/** An engine whose highlights inherit, or do not: what a style read of a probe's child answers. */
function engine(inherits: boolean) {
  vi.spyOn(navigator, "userAgent", "get").mockReturnValue("an engine");
  return vi.spyOn(window, "getComputedStyle").mockReturnValue({ backgroundColor: inherits ? "rgb(1, 2, 3)" : "rgba(0, 0, 0, 0)" } as CSSStyleDeclaration);
}
const marked = () => document.documentElement.hasAttribute("data-sel-each");

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  document.documentElement.removeAttribute("data-sel-each");
});

test("an engine whose highlights inherit draws marks through <html> alone, and is asked once", async () => {
  const read = engine(true);
  const { readyMarks } = await import("./selection");
  readyMarks();
  readyMarks();
  expect(marked()).toBe(false);
  expect(read).toHaveBeenCalledTimes(1);
});

test("an engine whose highlights do not inherit gets the rules for every element with the first match drawn", async () => {
  engine(false);
  const drawn = new Map<string, unknown>();
  vi.stubGlobal("Highlight", class extends Set { priority = 0; });
  vi.stubGlobal("CSS", { highlights: { set: (name: string, value: unknown) => drawn.set(name, marked() ? value : "drawn too early"), get: (name: string) => drawn.get(name), delete: () => {} } });
  const { drawMatches } = await import("../find-text");
  expect(marked()).toBe(false);
  drawMatches([document.createRange()], 0);
  expect(marked()).toBe(true);
  expect([...drawn.values()]).not.toContain("drawn too early");
});

test("the launcher's first mark asks too", async () => {
  engine(false);
  const highlights = new Map<string, unknown>();
  vi.stubGlobal("Highlight", class extends Set {});
  vi.stubGlobal("CSS", { highlights });
  const { markTitle } = await import("../../launcher/marks");
  const span = document.createElement("span");
  span.textContent = "Retry window";
  markTitle(() => ({ title: "Retry window", marks: [0, 5] }))(span);
  expect(marked()).toBe(true);
  expect((highlights.get("tf-pick") as Set<Range>).size).toBe(1);
});
