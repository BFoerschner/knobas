/** Where *Step by step*'s panel stands goes by its block's width, never the window's (#3091): no test lays the sheet out, so this reads it. */
import { expect, test } from "vitest";

import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const sheet = readFileSync(resolve("src/lib/tf/css/blocks.css"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");

/** Every at-rule whose group holds a rule for `name`, as its words before the brace. */
function groupsWith(name: string): string[] {
  return [...sheet.matchAll(/(@(?:media|container)[^{]*)\{((?:[^{}]*\{[^{}]*\})*)\s*\}/g)].filter(([, , body]) => body!.includes(name)).map(([, at]) => at!.trim());
}

test("the panel stacks under the table by the width of the block, and no media query does it", () => {
  expect(sheet, "the block is the container the rule names").toMatch(/\.tf-vbs\s*\{\s*container:\s*vbs\s*\/\s*inline-size;/);
  const groups = [...groupsWith(".tf-sbs-paneled"), ...groupsWith(".tf-sbs-panel ")];
  expect(new Set(groups).size, `one rule stacks it: ${groups.join(", ")}`).toBe(1);
  const widest = Number(/^@container vbs \(max-width: (\d+)px\)$/.exec(groups[0]!)?.[1]);
  // Under 903 px *Step* has no 120 px beside the panel. Over 916 the panel would stack again at a window of 1,241 px, where the rail widens.
  expect(widest + 1).toBeGreaterThanOrEqual(903);
  expect(widest + 1).toBeLessThanOrEqual(916);
});
