/** The Docs reader's rules (#859): which page an address opens, the tree, the header's words. */
import { expect, test } from "vitest";

import type { DocPage, DocsTree } from "../../ipc/entity";
import {
  backlinkGroups,
  docsSearchHash,
  foldsHolding,
  pagesByLevel,
  pagesByPath,
  placeOf,
  blockWords,
  readingMinutes,
  wordCount,
  spaceHash,
  spaceId,
  spaceOfPage,
  spaceAt,
} from "./docs";
import { parseTfHash } from "../route";

const TREE: DocsTree = {
  spaces: [
    {
      source_id: "confluence",
      source_name: "confluence",
      key: "ENG",
      name: "Engineering",
      pages: [
        { entity_id: "confluence:2", title: "Payments", parent: "confluence:9" },
        { entity_id: "confluence:9", title: "Engineering home", parent: null },
        { entity_id: "confluence:3", title: "SEPA payout retry design", parent: "confluence:2" },
      ],
    },
    { source_id: "confluence", source_name: "confluence", key: "OPS", name: "Operations", pages: [{ entity_id: "confluence:5", title: "On-call handbook", parent: null }] },
  ],
  last_read: "confluence:5",
  for_you: [],
};

test("the three addresses read as the home, a space, and a page with its section", () => {
  expect(placeOf([])).toEqual({ kind: "home" });
  expect(placeOf(["space", "OPS"])).toEqual({ kind: "space", source: null, key: "OPS" });
  expect(placeOf(["space", "wiki:OPS"])).toEqual({ kind: "space", source: "wiki", key: "OPS" });
  expect(placeOf(["confluence:3"])).toEqual({ kind: "page", id: "confluence:3", section: null });
  expect(placeOf(["confluence:3", "2"])).toEqual({ kind: "page", id: "confluence:3", section: 2 });
});

test("a search's address round-trips through the router whatever the words hold (#2425)", () => {
  for (const words of ["sepa retry", "a/b", "\"exact phrase\" -draft", "100% #1 ?x=y"]) {
    const hash = docsSearchHash(words);
    expect(hash.startsWith("#/docs/search/")).toBe(true);
    const route = parseTfHash(hash);
    expect(route.view === "full" && route.section === "docs" ? placeOf(route.rest) : null).toEqual({ kind: "search", words });
  }
});

test("a space's pages by level: the top of its tree, then each level below, then a page whose parent it does not hold (F-407)", () => {
  const page = (id: string, parent: string | null) => ({ entity_id: id, title: id, parent });
  const space = {
    source_id: "c",
    source_name: "c",
    key: "ADR",
    name: null,
    pages: [page("deep", "one"), page("one", "index"), page("lost", "gone"), page("index", null), page("two", "index")],
  };
  expect(pagesByLevel(space).map((p) => p.entity_id)).toEqual(["index", "one", "two", "deep", "lost"]);
});

/** A second source mirroring ENG too, as a Markdown wiki does during a move (D9). */
const TWO: DocsTree = {
  ...TREE,
  spaces: [
    ...TREE.spaces,
    { source_id: "wiki", source_name: "wiki", key: "ENG", name: "Engineering", pages: [{ entity_id: "wiki:home", title: "Eng (wiki)", parent: null }] },
  ],
};

test("a space's address names its source where two sources hold the key, and opens that source's space (#1455)", () => {
  const second = spaceOfPage(TWO, "wiki:home")!;
  const hash = spaceHash(TWO.spaces, second);
  expect(hash).toBe("#/docs/space/wiki%3AENG");
  const opened = spaceAt(placeOf(["space", decodeURIComponent(hash.split("/").at(-1)!)]), TWO)!;
  expect(spaceId(opened)).toBe("wiki/ENG");
  expect(spaceHash(TWO.spaces, TWO.spaces[0]!)).toBe("#/docs/space/confluence%3AENG");
});

test("a parent loop the backend let through still ends the walk up", () => {
  const loop = { ...TREE.spaces[0]!, pages: [
    { entity_id: "a", title: "A", parent: "b" },
    { entity_id: "b", title: "B", parent: "a" },
  ] };
  expect([...foldsHolding(loop, "a")].sort()).toEqual(["a", "b"]);
});

test("words are counted as a split on white space counts them, across blocks, without joining the page", () => {
  const split = (text: string) => text.split(/\s+/).filter(Boolean).length;
  for (const text of ["", " ", "one", " two  words ", "tab\tnew\nline\r\nend", "nb\u00a0sp\u2003em\u3000ideo\ufeffbom", "\u2028a\u2029b\u202fc\u205fd\u1680e", "x\u200by"])
    expect(wordCount(text), JSON.stringify(text)).toBe(split(text));
  const run = (text: string) => ({ type: "text", text, strong: false, emphasis: false, code: false });
  const page = {
    blocks: [
      { type: "paragraph", text: [run("half"), run("word "), run("and more")] },
      { type: "code", code: "let x = 1;\nlet y = 2;" },
      { type: "heading", level: 2, text: [run("A heading")] },
    ],
  } as unknown as DocPage;
  const joined = page.blocks.map(blockWords).join(" ").split(/\s+/).filter(Boolean).length;
  expect(joined).toBe(13);
  expect(readingMinutes({ blocks: Array.from({ length: 50 }, () => page.blocks).flat() } as DocPage)).toBe(Math.round((50 * joined) / 220));
});

// -- the search and the find bar (#860) --

import { stem, stemsOf } from "./docs";

test("stems are the backend's: a long word loses one ending", () => {
  expect(stem("Reviews")).toBe("review");
  expect(stem("retrying")).toBe("retry");
  expect(stem("runs")).toBe("runs");
  expect(stemsOf(" retry  Retries a ")).toEqual(["retry", "retri"]);
});

test("a space's pages are in order of their path, so a folder's pages stand together (F-452)", () => {
  const pages = [
    { entity_id: "a", title: "Carrier event model", parent: "t" },
    { entity_id: "b", title: "Booking API v3 guide", parent: "bk" },
    { entity_id: "t", title: "Tracking", parent: null },
    { entity_id: "bk", title: "Booking", parent: null },
    { entity_id: "bf", title: "Booking flow", parent: null },
    { entity_id: "c", title: "Aardvark", parent: "t" },
  ];
  expect(pagesByPath({ pages }).map((row) => row.label)).toEqual([
    "Booking",
    "Booking › Booking API v3 guide",
    "Booking flow",
    "Tracking",
    "Tracking › Aardvark",
    "Tracking › Carrier event model",
  ]);
});

test("a parent loop on a bad answer still ends a page's path", () => {
  const pages = [
    { entity_id: "x", title: "X", parent: "y" },
    { entity_id: "y", title: "Y", parent: "x" },
  ];
  expect(pagesByPath({ pages }).map((row) => row.label)).toEqual(["X › Y", "Y › X"]);
});


test("a backlink the answer names twice is listed once (#2711)", () => {
  const handbook = { entity_id: "wiki:2", title: "Harbour handbook", space_key: "HARB" };
  const groups = backlinkGroups([handbook, { ...handbook }], [], "wiki");
  expect(groups).toEqual([{ key: "HARB", name: null, links: [handbook] }]);
});
