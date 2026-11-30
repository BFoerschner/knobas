/**
 * The shell's one list of sections (#2722): the built-in ones in their order with their names, keys and special cases,
 * and a section added at run time, as an adapter's page is (spec #2719), which every place that enumerates sections
 * reads from the same list.
 */
import { afterEach, expect, test } from "vitest";

import { navigationActions } from "../launcher/actions";
import { sectionFilter, seedName } from "../launcher/section";
import { legacyAddress } from "./address";
import { AHEAD, forgetAhead, openAhead } from "./ahead";
import { takeAhead } from "./kept-pages.svelte";
import { shellCrumbs } from "./TfCrumbs.svelte";
import { escTarget, openerName } from "./escape";
import { parseTfHash, sectionOf } from "./route";
import { addSection, aheadSections, forgetAddedSections, navSections, sectionName } from "./sections.svelte";

afterEach(() => {
  forgetAddedSections();
  forgetAhead();
  takeAhead();
});

const ORCHESTRA = { id: "orchestra", name: "Orchestra", detail: "Processes and their runs on your integration servers" };

test("the built-in sections keep their order, their names and their keys", () => {
  // Written out by hand: a dropped, renamed or reordered section fails here, not in a copy of the list.
  expect(navSections()).toEqual(["tickets", "inbox", "code", "builds", "docs", "secrets", "monitors", "assets", "sets", "time"]);
  expect(navSections().map(sectionName)).toEqual(["Tickets", "Inbox", "Code", "Builds", "Docs", "Secrets", "Monitors", "Assets", "Link sets", "Time"]);
  expect(sectionName("job")).toBe("Job");
  expect(sectionName("settings")).toBe("Settings");
  expect(aheadSections()).toEqual(["tickets", "builds", "code", "monitors", "inbox", "docs"]);
  expect(AHEAD).toEqual(aheadSections());
});

test("an added section has a nav entry after the built-in sections and before Link sets and Time", () => {
  addSection(ORCHESTRA);
  expect(navSections()).toEqual(["tickets", "inbox", "code", "builds", "docs", "secrets", "monitors", "assets", "orchestra", "sets", "time"]);
  expect(sectionName("orchestra")).toBe("Orchestra");
});

test("an added section's addresses are its own: they light its entry, and a deeper one goes up to it", () => {
  addSection(ORCHESTRA);
  const deep = parseTfHash("#/orchestra/xwiki/process/p-1");
  expect(deep).toEqual({ view: "full", section: "orchestra", head: "orchestra", rest: ["xwiki", "process", "p-1"] });
  expect(sectionOf(deep)).toBe("orchestra");
  expect(shellCrumbs(parseTfHash("#/orchestra") as Extract<ReturnType<typeof parseTfHash>, { view: "full" }>)).toEqual([{ name: "Orchestra" }]);
  expect(escTarget(deep, null)?.name, "Esc's *Back to …*").toBe("Orchestra");
  expect(openerName(parseTfHash("#/orchestra"), null)).toBe("Orchestra");
});

test("an added section has a row in the launcher's list of sections, before Link sets", () => {
  addSection(ORCHESTRA);
  const rows = navigationActions();
  const at = rows.findIndex((row) => row.id === "orchestra");
  expect(rows[at]).toEqual({ id: "orchestra", label: "Orchestra", detail: ORCHESTRA.detail, hash: "#/orchestra" });
  expect(rows[at - 1]?.label).toBe("Assets");
  expect(rows[at + 1]?.label).toBe("Link sets");
  // It names no kind letter: `/` on it opens the launcher empty.
  expect(sectionFilter(parseTfHash("#/orchestra"))).toBe("");
});

test("an added section opened ahead goes after the built-in ones", () => {
  addSection({ ...ORCHESTRA, ahead: true });
  expect(aheadSections()).toEqual(["tickets", "builds", "code", "monitors", "inbox", "docs", "orchestra"]);
});

test("a section added while the others are opened ahead is held too, after them", async () => {
  const waiting: (() => void)[] = [];
  const pass = async () => {
    waiting.shift()?.();
    for (let i = 0; i < 5; i += 1) await Promise.resolve();
  };
  openAhead(() => true, () => null, undefined, () => new Promise<void>((resolve) => waiting.push(resolve)));
  await pass();
  expect(takeAhead()).toEqual(["#/tickets"]);
  addSection({ ...ORCHESTRA, ahead: true });
  for (let i = 0; i < 6; i += 1) await pass();
  expect(takeAhead()).toEqual(["#/builds", "#/code", "#/monitors", "#/inbox", "#/docs", "#/orchestra"]);
});

test("a section taken away leaves the nav, the launcher and the addresses", () => {
  const remove = addSection(ORCHESTRA);
  remove();
  expect(navSections()).not.toContain("orchestra");
  expect(navigationActions().map((row) => row.id)).not.toContain("orchestra");
  expect(parseTfHash("#/orchestra")).toEqual({ view: "unknown", hash: "#/orchestra" });
});

test("a section cannot take an address the shell already has", () => {
  for (const id of ["docs", "page", "repo", "ticket", "item", "note", "site", ""]) {
    expect(() => addSection({ ...ORCHESTRA, id }), id).toThrow();
  }
  addSection(ORCHESTRA);
  expect(() => addSection(ORCHESTRA), "twice").toThrow();
  expect(navSections().filter((one) => one === "orchestra")).toHaveLength(1);
});

test("a section cannot take an address the rooms UI handed out, which still redirects", () => {
  // `legacyAddress` reads these only once `parseTfHash` finds no place: a section on one would swallow old bookmarks.
  for (const head of ["ctx", "sources", "standup", "passwords", "entity", "start-work", "monitor"]) {
    expect(legacyAddress(`#/${head}/x`), head).not.toBeNull();
    expect(() => addSection({ ...ORCHESTRA, id: head }), head).toThrow();
    expect(() => addSection({ ...ORCHESTRA, heads: [head] }), `${head} as a head`).toThrow();
  }
});

test("the launcher's section filters keep their grammar and their chip's names", () => {
  expect(seedName("#t ")).toBe("Tickets");
  expect(seedName("#m ")).toBe("Monitors");
  expect(sectionFilter(parseTfHash("#/secrets"))).toBe("#s ");
});
