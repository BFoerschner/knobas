/** A theme's model: reading what was kept, export and import (ADR-0051). */
import { expect, test } from "vitest";

import { type ImportedTheme, importThemes, REFUSED, ruleFor } from "./themes";

const imported = (text: string): ImportedTheme[] => {
  const result = importThemes(text);
  if ("refused" in result) throw new Error(result.refused);
  return result.themes;
};

/** A VS Code theme, thirty lines: the rules the reading has to choose between. */
const VSCODE = JSON.stringify({
  name: "Fixture Light",
  type: "light",
  colors: { "editor.background": "#FFFFFF" },
  tokenColors: [
    { scope: "comment", settings: { foreground: "#6A737D", fontStyle: "italic" } },
    { scope: ["keyword", "storage"], settings: { foreground: "#D73A49" } },
    { scope: "keyword.control", settings: { foreground: "#AA0000" } },
    { scope: "string", settings: { foreground: "#032F62" } },
    { scope: "string", settings: { foreground: "#0A3069" } },
    { scope: "constant.numeric, constant.language", settings: { foreground: "#005CC5" } },
    { scope: "entity.name.function", settings: { foreground: "#6F42C1" } },
    { scope: "meta.function entity.name.type", settings: { foreground: "#FF0000" } },
    { scope: "entity.name.type", settings: { foreground: "#E36209" } },
    { scope: "entity.name.tag", settings: { foreground: "#22863A" } },
    { scope: "variable.parameter", settings: { foreground: "#24292EFF" } },
    { scope: "punctuation", settings: { foreground: "not-a-colour" } },
  ],
});

test("a VS Code theme's roles: the longest selector wins, a later rule wins a tie, a bad colour is dropped", () => {
  const [theme] = imported(VSCODE);
  expect(theme!.kind).toBe("light");
  expect(theme!.name).toBe("Fixture Light");
  expect(theme!.syntax).toEqual({
    com: "#6A737D",
    kw: "#D73A49",
    // `string.regexp` is a string where no rule names it; `string` twice, the later rule wins.
    str: "#0A3069",
    esc: "#0A3069",
    num: "#005CC5",
    con: "#005CC5",
    fn: "#6F42C1",
    // Not the red of a selector on a parent scope.
    ty: "#E36209",
    tag: "#22863A",
    key: "#22863A",
    // `storage.type.annotation` falls to `storage`, `keyword.operator` to `keyword`.
    attr: "#D73A49",
    op: "#D73A49",
    var: "#24292E",
    link: "#0A3069",
  });
  expect(theme!.italicComments).toBeUndefined();
  // `keyword.control` is longer than `keyword`: a control keyword's rule.
  const rules = JSON.parse(VSCODE).tokenColors;
  expect(ruleFor(rules, "keyword.control.flow")).toBe("#AA0000");
  expect(ruleFor(rules, "keyword.other")).toBe("#D73A49");
});

test("a VS Code theme written with comments and trailing commas is read", () => {
  const text = '{\n  // a comment\n  "name": "C", "type": "dark",\n  "tokenColors": [ { "scope": "string", "settings": { "foreground": "#98C379" } }, ],\n}';
  expect(imported(text)[0]!.syntax.str).toBe("#98C379");
});

test("a file with none of the three keys is refused with the sentence", () => {
  expect(importThemes('{"name": "x"}')).toEqual({ refused: REFUSED });
  expect(importThemes("not json")).toEqual({ refused: REFUSED });
  expect(importThemes("[]")).toEqual({ refused: REFUSED });
  expect("refused" in importThemes(" ".repeat(1024 * 1024 + 1))).toBe(true);
});
