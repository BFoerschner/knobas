/** What opens in a line (the XML view's design, 2026-11-23, sections 13 and 14): a path that climbs out is no link. */
import { expect, test } from "vitest";

import { joinPath, pathLike } from "./doc-links";

test("a path that climbs out of the repository is none, and image/png is no path", () => {
  expect(joinPath("orders/a.xml", "../../x.png")).toBeNull();
  expect(pathLike("image/png")).toBe(false);
  expect(pathLike("a/b")).toBe(false);
  expect(pathLike("1.2.3")).toBe(false);
  expect(pathLike("pom.xml")).toBe(true);
  expect(pathLike("https://a.example/x.png")).toBe(false);
});
