/** Commands' pure half (ADR-0060): pieces, endings, findings, copies and the twins of the Rust rules. */
import { expect, test } from "vitest";

import twin from "./oneoff-twin.json";

import type { OneOff } from "../ipc/oneoff";
import { check, fill, kindOf, shown, takesLoose } from "./oneoff";

test("fill makes the words the backend will run, one argument a path", () => {
  const at = { root: "/c/payout-service", file: "src/a b;$(x).ts", dir: "src" };
  expect(fill("eslint --max-warnings 0 {file}", at)).toEqual({ argv: ["eslint", "--max-warnings", "0", "/c/payout-service/src/a b;$(x).ts"] });
  expect(fill("git blame -- {relfile} {reldir} {name}", at)).toEqual({ argv: ["git", "blame", "--", "src/a b;$(x).ts", "src", "payout-service"] });
  expect(fill("x {relfile}", { ...at, file: "-rf" })).toEqual({ error: "{relfile} would be '-rf', which a program would read as an option: use {file}" });
  expect(fill("x {sha}", at)).toEqual({ error: "there is no {sha} here" });
  expect(fill("p {files}", { ...at, files: ["a", "b"] })).toEqual({ argv: ["p", "/c/payout-service/a", "/c/payout-service/b"] });
  expect(shown(["eslint", "/a b/c.ts", ""])).toBe('eslint "/a b/c.ts" ""');
});

test("the twin holds to the Rust: the shared cases of oneoff-twin.json", () => {
  for (const c of twin.cases) {
    expect(kindOf(c.command, c.stdin as "none" | "file" | "selection"), c.command).toBe(c.kind);
    const said = check(c.command, c.stdin as "none" | "file" | "selection");
    if (c.refused === null) expect(said, c.command).toBeNull();
    else expect(said, c.command).toContain(c.refused);
  }
});

test("a file pattern takes a loose file by its path or by its content type's ending, and hides no command where neither says (#2891)", () => {
  const checker = { command: "edicheck --strict", stdin: "file", files: ["*.edi"], repos: [], repo_holds: [] } as unknown as OneOff;
  const takes = (path: string, type: string | null) => takesLoose(checker, path, type);
  expect(takes("Shipping/ordersOut.edi", null)).toBe(true);
  expect(takes("Shipping/ordersOut", "application/edifact")).toBe(true);
  expect(takes("Shipping/orderXml", "application/xml")).toBe(false);
  expect(takes("Shipping/orderXml.xml", null)).toBe(false);
  // Nothing says what these are: text is text, EDIFACT or not.
  expect(takes("Shipping/ordersOut", null)).toBe(true);
  expect(takes("Shipping/ordersOut", "application/octet-stream")).toBe(true);
  expect(takes("Shipping/ordersOut", "text/plain; charset=iso-8859-1")).toBe(true);
});
