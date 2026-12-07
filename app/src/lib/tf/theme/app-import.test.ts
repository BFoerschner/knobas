/** A VS Code theme's `colors` read onto the window's colours (ADR-0055, 3.10). */
import { expect, test } from "vitest";

import { appFromVsCode } from "./app-import";

/** A small VS Code theme where several keys of a row are present, so the first one present must win. */
const VSCODE = {
  name: "Forty Lines",
  type: "dark",
  colors: {
    "editor.background": "#1E1E1E",
    "editor.foreground": "#D4D4D4",
    foreground: "#FFFFFF",
    "sideBar.background": "#181818",
    "activityBar.background": "#333333",
    "list.hoverBackground": "#2A2D2E",
    "editor.lineHighlightBackground": "#282828",
    "input.background": "#252525",
    "dropdown.background": "#3C3C3C",
    "editorGroup.border": "#444444",
    "panel.border": "#808080",
    "button.background": "#4A9CE8",
    "button.foreground": "#FFFFFF",
    focusBorder: "#007FD4",
    "textLink.foreground": "#3794FF",
    "editor.findMatchHighlightBackground": "#EA5C0055",
    "editor.selectionBackground": "#264F78",
    "terminal.ansiGreen": "#0DBC79",
    "gitDecoration.addedResourceForeground": "#81B88B",
    "terminal.ansiYellow": "#E5E510",
    "terminal.ansiRed": "#CD3131",
    errorForeground: "#F48771",
    "terminal.ansiBlue": "#2472C8",
  },
};

test("a VS Code theme's colours are read by the table, each from the first key of its row that is present", () => {
  const { kind, set, from } = appFromVsCode(VSCODE);
  expect(kind).toBe("dark");
  expect(set.sheet).toBe("#1E1E1E");
  expect([set.ink, from.ink]).toEqual(["#D4D4D4", "editor.foreground"]);
  expect([set.paper, from.paper]).toEqual(["#181818", "sideBar.background"]);
  expect([set.sheet2, from.sheet2]).toEqual(["#2A2D2E", "list.hoverBackground"]);
  expect([set.field, from.field]).toEqual(["#252525", "input.background"]);
  expect([set.rule, from.rule]).toEqual(["#444444", "editorGroup.border"]);
  expect([set.primary, set.onPrimary]).toEqual(["#4A9CE8", "#FFFFFF"]);
  // A button that does not stand off the panel at 3:1 is refused, and its words with it.
  expect(appFromVsCode({ ...VSCODE, colors: { ...VSCODE.colors, "button.background": "#0E639C" } }).set.primary).toBeUndefined();
  expect([set.ok, from.ok]).toEqual(["#0DBC79", "terminal.ansiGreen"]);
  expect([set.err, from.err]).toEqual(["#CD3131", "terminal.ansiRed"]);
  expect(set.info).toBe("#2472C8");
});
