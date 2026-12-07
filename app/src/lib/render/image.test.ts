/** An image's bytes as a blob an `<img>` may load (#2256): its type checked, an SVG sanitized. */
import { expect, test } from "vitest";

import { typedImageBlob } from "./image";

test("a type that is not a listed image type is loaded as bytes, never as HTML or SVG", async () => {
  expect(typedImageBlob(new TextEncoder().encode("<b>x</b>"), "text/html").type).toBe("application/octet-stream");
  expect(typedImageBlob(new Uint8Array([1]), "image/png").type).toBe("image/png");
});

test("an SVG blob keeps its drawing and loses its script", async () => {
  const blob = typedImageBlob(new TextEncoder().encode('<svg><script>x()</script><circle r="2"/></svg>'), "image/svg+xml");
  const svg = await blob.text();
  expect(svg).toContain("<circle");
  expect(svg).not.toContain("script");
});
