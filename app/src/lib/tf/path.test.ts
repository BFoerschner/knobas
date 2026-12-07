import { expect, test } from "vitest";

import { programOf } from "./path";

test("a command's program is its first word, quotes grouping it as the backend splits it", () => {
  expect(programOf(String.raw`"C:\Program Files\Some Vendor\bin\orchestra-render.exe" --profile "C:\Users\x\a b.json"`)).toBe(
    String.raw`C:\Program Files\Some Vendor\bin\orchestra-render.exe`,
  );
  expect(programOf("  plantuml -tsvg -pipe")).toBe("plantuml");
  expect(programOf("'/Users/some one/bin/tool'")).toBe("/Users/some one/bin/tool");
  expect(programOf("/opt/x/b\"a b\"c --y")).toBe("/opt/x/ba bc");
  expect(programOf("")).toBe("");
});
