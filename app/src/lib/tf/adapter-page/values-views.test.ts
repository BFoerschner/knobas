/** Where the reader stood in a *values by step* block, per address (spec #2857): what is kept, and how much of it. */
import { afterEach, expect, test } from "vitest";

import { forgetValuesViews, keepPlace, placeAt } from "./values-views.svelte";

afterEach(forgetValuesViews);

const at = (picked: number | null) => ({ picked, filter: "", history: null });

test("a place is kept for the last hundred addresses, the one left longest ago let go first", () => {
  for (let n = 0; n < 100; n++) keepPlace(`a${n}`, at(n));
  // Touched again, so it's no longer the oldest.
  keepPlace("a0", at(7));
  keepPlace("a100", at(100));
  expect([placeAt("a0"), placeAt("a1"), placeAt("a2"), placeAt("a100")]).toEqual([at(7), undefined, at(2), at(100)]);
});

test("a block as it opens by itself keeps nothing, and takes back what was kept", () => {
  keepPlace("a", { picked: null, filter: "box", history: null });
  expect(placeAt("a")?.filter).toBe("box");
  keepPlace("a", at(null));
  expect(placeAt("a")).toBeUndefined();
});
