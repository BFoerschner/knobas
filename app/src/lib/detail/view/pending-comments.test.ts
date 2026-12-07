import { expect, test } from "vitest";

import { createPendingComments } from "./pending-comments.svelte";

const PR = "gitea:tidewater/payout-service#142";

/** A working `Storage`, whose contents the test can read. */
function memoryStorage(): Storage & { map: Map<string, string> } {
  const map = new Map<string, string>();
  return {
    map,
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (key) => map.get(key) ?? null,
    key: (index) => [...map.keys()][index] ?? null,
    removeItem: (key) => void map.delete(key),
    setItem: (key, value) => void map.set(key, value),
  };
}

test("#2276: two comments and the review's words survive a restart, and submitting clears them", () => {
  const storage = memoryStorage();
  const before = createPendingComments(() => storage);
  before.seen(PR, "c90d11");
  before.add(PR, { path: "src/retry.rs", side: "new", line: 27, body: "Is a sub-second retry intended?" });
  before.add(PR, { path: "src/retry.rs", side: "old", line: 28, body: "Why 3?" });
  before.setBody(PR, "Close, two questions.");

  // The app again: a new store over the same storage.
  const after = createPendingComments(() => storage);
  expect(after.of(PR).map((d) => d.body)).toEqual(["Is a sub-second retry intended?", "Why 3?"]);
  expect(after.body(PR)).toBe("Close, two questions.");

  // Submitted: what it sent goes, the words with it.
  after.settle(PR, after.of(PR), "Close, two questions.");
  expect(after.of(PR)).toEqual([]);
  expect(after.body(PR)).toBe("");
  const again = createPendingComments(() => storage);
  expect([again.of(PR), again.body(PR)]).toEqual([[], ""]);
});
