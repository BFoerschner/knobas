import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { TextFound } from "../../ipc/entity";
import { TextSearch, type TextPort } from "./text-search.svelte";

function found(over: Partial<TextFound> = {}): TextFound {
  return { from: "clone", commit: "abc", branch: null, files: [], names: [], searched: 1, skipped: 0, cut: false, invalid: null, why: null, stale: false, ...over };
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

test("an older answer landing after a newer one, and a stale one, are dropped", async () => {
  const answers: ((value: TextFound) => void)[] = [];
  const port: TextPort = () => new Promise((resolve) => answers.push(resolve));
  const search = new TextSearch(port, () => ({ at: "r", commit: null, working: true, branch: null }));
  search.typed = "a";
  search.ask(true);
  await vi.advanceTimersByTimeAsync(0);
  search.typed = "ab";
  search.ask(true);
  await vi.advanceTimersByTimeAsync(0);
  answers[1]!(found({ searched: 2 }));
  await vi.advanceTimersByTimeAsync(0);
  answers[0]!(found({ searched: 1 }));
  await vi.advanceTimersByTimeAsync(0);
  expect(search.found?.searched).toBe(2);
  search.ask(true);
  await vi.advanceTimersByTimeAsync(0);
  answers[2]!(found({ searched: 3, stale: true }));
  await vi.advanceTimersByTimeAsync(0);
  expect(search.found?.searched).toBe(2);
  // The newest question stopped by another search is asked once more, and answered.
  expect(answers).toHaveLength(4);
  expect(search.reading).toBe(true);
  answers[3]!(found({ searched: 4 }));
  await vi.advanceTimersByTimeAsync(0);
  expect(search.found?.searched).toBe(4);
  expect(search.reading).toBe(false);
});
