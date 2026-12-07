/** What a user renderer's output becomes before a frame draws it (#2262): HTML and SVG run nothing. */
import { expect, test } from "vitest";

import { frameDocument } from "./command";

test("HTML output loses its scripts and handlers before it reaches the frame", () => {
  const doc = frameDocument(
    "html",
    `<p>hello</p><script>parent.document.title = "owned"</script><img src="x" onerror="alert(1)"><a href="javascript:alert(2)">x</a>`,
  );

  expect(doc).toContain("<p>hello</p>");
  expect(doc).not.toMatch(/<script/i);
  expect(doc).not.toMatch(/onerror/i);
  expect(doc).not.toMatch(/javascript:/i);
});

test("SVG output is sanitized and drawn as an image, which runs nothing", () => {
  const doc = frameDocument("svg", `<svg><script>alert(1)</script><rect width="4" height="4" onload="alert(2)"/></svg>`);

  const src = /<img[^>]* src="data:image\/svg\+xml;base64,([^"]+)"/.exec(doc)?.[1];
  expect(src).toBeDefined();
  const svg = new TextDecoder().decode(Uint8Array.from(atob(src!), (c) => c.charCodeAt(0)));
  expect(svg).toContain("<rect");
  expect(svg).not.toMatch(/<script|onload/i);
});
