/** Folder renderers' pure half (ADR-0044): a folder glob matches as the backend does. */
import { expect, test } from "vitest";

import { folderMatches } from "./folder";

test("a folder glob matches the folder's name, or with a slash its whole path, as the backend does", () => {
  expect(folderMatches("flows", "app/flows")).toBe(true);
  expect(folderMatches("flows", "flows/app")).toBe(false);
  expect(folderMatches("app/*", "app/flows")).toBe(true);
  expect(folderMatches("app/*", "lib/app/flows")).toBe(false);
  expect(folderMatches("FL*", "x/flows")).toBe(true);
});
