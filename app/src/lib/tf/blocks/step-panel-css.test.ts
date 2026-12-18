/** Where *Step by step*'s panel stands goes by its block's width, never the window's (#3091): no test lays the sheet out, so this reads it. */
import { expect, test } from "vitest";

import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const sheet = readFileSync(resolve("src/lib/tf/css/blocks.css"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");

/** Every `@media` and `@container` group that holds a rule for the panel or for the box it shares with the table: its words, and its rules. */
const groups = [...sheet.matchAll(/(@(?:media|container)[^{]*)\{((?:[^{}]*\{[^{}]*\})*)\s*\}/g)]
  .map(([, at, body]) => ({ at: at!.trim(), body: body! }))
  .filter(({ body }) => /\.tf-sbs-panel(ed)?(?![\w-])/.test(body));

test("the panel stacks under the table by the width of the block, and no media query does it", () => {
  expect(sheet, "the block is the container the rule names").toMatch(/\.tf-vbs\s*\{\s*container:\s*vbs\s*\/\s*inline-size;/);
  expect(groups.map(({ at }) => at)).toEqual([expect.stringMatching(/^@container vbs \(max-width: \d+px\)$/)]);
  expect(groups[0]!.body).toMatch(/\.tf-sbs-paneled\s*\{\s*grid-template-columns:\s*minmax\(0, 1fr\);/);
  expect(groups[0]!.body).toMatch(/\.tf-sbs-panel\s*\{[^}]*position:\s*static;/);
  const beside = Number(/(\d+)px/.exec(groups[0]!.at)![1]) + 1;
  // Under 903 px *Step* has no 120 px beside the panel. Over 916 the panel stacks at a window of 1,200 px, whose block is 916.
  expect(beside).toBeGreaterThanOrEqual(903);
  expect(beside).toBeLessThanOrEqual(916);
});
