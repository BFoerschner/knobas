/**
 * Rules that cost a style on every element drawn, or restyle a page's box on every row that comes or goes (#2887): a
 * scroll pays for them on each row, on every page, whatever the rule is for.
 */
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { expect, test } from "vitest";

const SHEETS = readdirSync(import.meta.dirname).filter((file) => file.endsWith(".css")).map((file) => [file, readFileSync(join(import.meta.dirname, file), "utf8")] as const);

/** Every selector of every sheet, comments out, with the sheet it is in. */
const selectors = SHEETS.flatMap(([file, css]) =>
  [...css.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/(?:^|[{};])\s*([^{}@;]+)\{/g)].map((m) => ({ file, selector: m[1]!.trim() })),
);

test("a highlight's rule names one element, or every element only where highlights do not inherit", () => {
  const named = selectors.flatMap(({ file, selector }) =>
    selector
      .split(/,(?![^(]*\))/)
      .map((one) => one.trim())
      .filter((one) => /::(?:highlight|selection)\b/.test(one))
      .map((one) => ({ file, one })),
  );
  expect(named.length).toBeGreaterThan(5);
  // Bare, or after a space: every element's own. Chromium then works out a style for each name on each element drawn.
  const every = named.filter(({ one }) => /(?:^|[\s>+~])::(?:highlight|selection)\b/.test(one) && !/\[data-(?:hl|sel)-each\]/.test(one));
  expect(every.map(({ file, one }) => `${file}: ${one}`)).toEqual(["code.css: .tf-pdf-text ::selection"]);
});

test("no rule asks with :has() what the page's box holds, outside zen mode", () => {
  const asked = selectors.filter(({ selector }) => /\.tf-full(?:\.[\w-]+)*:has\(/.test(selector) && !selector.includes(".tf-zen"));
  expect(asked).toEqual([]);
});
