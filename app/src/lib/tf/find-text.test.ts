/** `findIn`: what the find bar counts on a page it has no renderer for. */
import { afterEach, expect, test } from "vitest";

import { findIn } from "./find-text";

afterEach(() => {
  document.body.replaceChildren();
  getSelection()?.removeAllRanges();
});

function page(html: string): HTMLElement {
  const root = document.createElement("div");
  root.innerHTML = html;
  document.body.append(root);
  return root;
}

const said = (ranges: Range[]): string[] => ranges.map((range) => range.toString());

test("any case, literally, with any run of spaces matching any other", () => {
  const root = page("<p>Retry the retry.\n  a.b axb</p>");
  expect(said(findIn(root, "RETRY"))).toEqual(["Retry", "retry"]);
  expect(said(findIn(root, "retry. a"))).toEqual(["retry.\n  a"]);
  expect(said(findIn(root, "a.b"))).toEqual(["a.b"]);
  expect(findIn(root, "   ")).toEqual([]);
});

test("a word split by syntax colours is one match, and a block's edge ends it", () => {
  const root = page('<div class="tf-ln"><span>+ <span class="tf-hl-k">con</span>st JIT<b>TER</b></span></div><div>const</div><p>JIT</p><p>TER</p>');
  expect(said(findIn(root, "const JITTER"))).toEqual(["const JITTER"]);
  expect(said(findIn(root, "const"))).toEqual(["const", "const"]);
  expect(findIn(root, "JITTER")).toHaveLength(1);
});
