import { expect, test } from "vitest";

import { runPreview, splitWords } from "./openin";

// Björn runs Windows (2026-11-13): a checkout there is `C:\Users\...`, with backslashes and often a space.
const WIN = "C:\\Users\\Tëst Üser\\src\\knobas";

test("It will run splits the command as the backend does, then fills each word, so a path with a space stays one argument", () => {
  expect(splitWords('"C:\\Program Files\\Tool\\tool.exe" --open {path}')).toEqual(["C:\\Program Files\\Tool\\tool.exe", "--open", "{path}"]);
  expect(splitWords("a '' b")).toEqual(["a", "", "b"]);
  expect(runPreview('"C:\\Program Files\\Tool\\tool.exe" --open {path}', { path: WIN, object: { kind: "repository" }, url: null })).toBe(
    '"C:\\Program Files\\Tool\\tool.exe" --open "C:\\Users\\Tëst Üser\\src\\knobas"',
  );
  expect(runPreview('tool "unclosed', { path: WIN, object: { kind: "repository" }, url: null })).toBeNull();
});

