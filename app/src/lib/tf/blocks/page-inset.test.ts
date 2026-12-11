/** An adapter page's content stands on its head's inset (#2866): the stylesheets keep the two lengths equal, at both widths. */
import { expect, test } from "vitest";

import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const sheet = (name: string) => readFileSync(resolve("src/lib/tf/css", name), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
/** The value `prop` takes in the first rule that sets it and whose selectors `selector` finds, in `css`. */
function value(css: string, selector: RegExp, prop: string): string | undefined {
  for (const [, selectors, body] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const set = selector.test(selectors!) ? new RegExp(`${prop}:\\s*([^;]+);`).exec(body!) : null;
    if (set !== null) return set[1]!.trim();
  }
  return undefined;
}

test("what stands under an adapter page's head is inset as the head is, and as it is on a narrow window", () => {
  const blocks = sheet("blocks.css");
  const content = /\.tf-pv section > \.tf-blk > :not\(/;
  expect(value(sheet("chrome.css"), /^\s*\.tf-fhead\s*$/, "padding")).toBe("16px 22px 12px");
  expect(value(blocks, content, "margin-inline")).toBe("var(--page-inset)");
  expect(value(blocks, /^\s*\.tf-pv\s*$/, "--page-inset")).toBe("22px");
  const narrow = /@media \(max-width: 900px\) \{ (\.tf-pv \{[^}]*--page-inset[^}]*\}) \}/.exec(blocks)?.[1] ?? "";
  expect(value(sheet("narrow.css"), /\.tf-fhead/, "padding-left")).toBe("16px");
  expect(value(narrow, /\.tf-pv/, "--page-inset")).toBe("16px");
});
