import { flushSync } from "svelte";
import { afterEach, expect, test, vi } from "vitest";

import { growWindowsNow, placeWindowsNow, Windowed } from "../../shell/windowed.svelte";
import { tableWindow } from "./table-window";

afterEach(() => {
  vi.restoreAllMocks();
  document.body.innerHTML = "";
});

/**
 * #2768: a table's row is ten cells, several times a list row's work, and a swap of the default seven rows at 46 px cost a
 * 6x frame twice its 16.7 ms, so the yard of 3,000 transfers scrolled at 50 fps. Scrolled steadily, the table's window
 * changes three rows' worth at a time, and up to two more where a frame's 50 px step carries the view past the margin
 * and a row partly in (five at most with 36 px rows): a swap that fits a frame more often, and still not on every row.
 */
test.each([
  ["a key column (two lines, 46 px)", true],
  ["one line (36 px)", false],
])("a table's window changes three to five rows at a time under a steady scroll, not seven to ten: %s", (_, twoLines) => {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(
    () => ({ width: 900, height: 800, top: 0, bottom: 800, left: 0, right: 900, x: 0, y: 0, toJSON: () => ({}) }) as DOMRect,
  );
  document.body.innerHTML = '<div style="overflow-y: auto"></div>';
  const list = document.querySelector("div")!;
  let scrolled = 0;
  Object.defineProperty(list, "scrollTop", { get: () => scrolled, set: (px: number) => (scrolled = px) });
  Object.defineProperty(list, "clientHeight", { value: 800 });
  const win = new Windowed({ count: () => 3000, key: (i) => i, ...tableWindow(twoLines), scrolls: true });
  const stop = $effect.root(() => {
    win.list(list);
  });
  flushSync();
  placeWindowsNow();
  flushSync();
  growWindowsNow();
  flushSync();
  // 3,000 px a second at 60 frames: 50 px a frame, for 6,000 px.
  const brought: number[] = [];
  let end = win.end;
  for (let px = 50; px <= 6000; px += 50) {
    scrolled = px;
    list.dispatchEvent(new Event("scroll"));
    flushSync();
    if (win.end !== end) brought.push(win.end - end);
    end = win.end;
  }
  expect(brought.length).toBeGreaterThan(0);
  expect(Math.max(...brought)).toBeLessThanOrEqual(5);
  expect(Math.min(...brought)).toBeGreaterThanOrEqual(3);
  stop();
});
