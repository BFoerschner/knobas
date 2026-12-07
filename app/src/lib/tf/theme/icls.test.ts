/**
 * A JetBrains colour scheme (`.icls`) onto the code roles (Björn, 2026-11-22: "as an option, … when there's time").
 * The fixture is Dracula's own JetBrains scheme at dracula/jetbrains 718eb13e (MIT), pruned to the attributes read.
 */
import { expect, test } from "vitest";

import { fromIcls, importThemes, REFUSED } from "./themes";

const scheme = (attrs: string, head = '<scheme name="Mine" version="142" parent_scheme="Default">') => `${head}<attributes>${attrs}</attributes></scheme>`;
const fg = (name: string, value: string, extra = "") => `<option name="${name}"><value><option name="FOREGROUND" value="${value}" />${extra}</value></option>`;

test("the first attribute present wins, whatever order the file lists them in", () => {
  const t = fromIcls(scheme(fg("DEFAULT_FUNCTION_CALL", "00627a") + fg("DEFAULT_FUNCTION_DECLARATION", "0000ff") + fg("DEFAULT_DOC_COMMENT", "8c8c8c") + fg("DEFAULT_LINE_COMMENT", "808080")))!;
  expect(t.syntax).toEqual({ fn: "#0000FF", com: "#808080" });
  // A role no attribute names draws in ink.
  expect(fromIcls(scheme(fg("DEFAULT_KEYWORD", "0033b3")))!.syntax).toEqual({ kw: "#0033B3" });
});

test("an attribute with no colours of its own takes its base's, and one with its own keeps them", () => {
  const based = fromIcls(scheme('<option name="DEFAULT_KEYWORD" baseAttributes="DEFAULT_FUNCTION_CALL" />' + fg("DEFAULT_FUNCTION_CALL", "00627a")))!;
  expect(based.syntax.kw).toBe("#00627A");
  // An empty `<value />` is no colour of its own either.
  expect(fromIcls(scheme('<option name="DEFAULT_NUMBER" baseAttributes="DEFAULT_STRING"><value /></option>' + fg("DEFAULT_STRING", "067d17")))!.syntax.num).toBe("#067D17");
  const own = fromIcls(scheme('<option name="DEFAULT_KEYWORD" baseAttributes="DEFAULT_STRING"><value><option name="FOREGROUND" value="0033b3" /></value></option>' + fg("DEFAULT_STRING", "067d17")))!;
  expect(own.syntax.kw).toBe("#0033B3");
  // A base that names itself stops.
  expect(fromIcls(scheme('<option name="DEFAULT_KEYWORD" baseAttributes="DEFAULT_KEYWORD" />'))!.syntax).toEqual({});
});

test("XML that is not a whole scheme is refused", () => {
  expect(importThemes("<html><body/></html>")).toEqual({ refused: REFUSED });
  expect(importThemes("<scheme name='broken'")).toEqual({ refused: REFUSED });
  expect(importThemes('<scheme name="cut"><attributes><option name="DEFAULT_KEYWORD">')).toEqual({ refused: REFUSED });
  expect(REFUSED).toContain("JetBrains");
});
