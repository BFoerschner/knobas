/**
 * An adapter page's addresses (#2726): the page's section id from its role, and a path the adapter owns kept in the
 * address and read back exactly as written, through the shell's own parser.
 */
import { afterEach, expect, test } from "vitest";

import { parseTfHash } from "../route";
import { addSection, forgetAddedSections } from "../sections.svelte";
import { pageHash, pageSectionId, readPagePlace } from "./address";

afterEach(() => forgetAddedSections());

test("a page's section id is its role with the colon a dot", () => {
  expect(pageSectionId("wasm-fixture:survey-desk")).toBe("wasm-fixture.survey-desk");
});

test("an address keeps the adapter's path as written, through the shell's parser", () => {
  const section = pageSectionId("wasm-fixture:survey-desk");
  addSection({ id: section, name: "Survey desk", detail: "A page" });
  for (const [source, path] of [
    ["yard", ""],
    ["yard", "lane/reefer"],
    ["yard b", "a b/c%2Fd/ü?x#y"],
    ["yard", "a//b"],
  ] as const) {
    const hash = pageHash(section, source, path);
    const route = parseTfHash(hash);
    if (route.view !== "full") throw new Error(`${hash} is no page address`);
    expect(route.section, hash).toBe(section);
    expect(readPagePlace(route.rest), hash).toEqual({ source, path });
  }
});

test("the page's own address names no source, and the empty path", () => {
  expect(readPagePlace([])).toEqual({ source: null, path: "" });
  expect(pageHash("x.y", "yard", "")).toBe("#/x.y/yard");
  expect(pageHash("x.y", "yard", "lane/reefer")).toBe("#/x.y/yard/lane/reefer");
});
