/**
 * The installed adapter pages as the nav holds them (#2726, #2727): an entry for each page an enabled source fills, none
 * for one no source fills, an entry under its new name when an update renamed the page, the entries in the order the
 * answer has them, and a page the reader hid with its section and no entry.
 */
import { expect, test } from "vitest";

import type { InstalledPage } from "../../ipc/sources";
import { aheadSections, navSections, placeSections, sectionName, sectionOfHead } from "../sections.svelte";
import { holdPages, installedPage } from "./pages.svelte";

const page = (role: string, name: string, sources: string[], hidden = false): InstalledPage => ({
  role,
  name,
  adapter_kind: role.split(":")[0]!,
  pace: "15s",
  sources: sources.map((id) => ({ id, display_name: id })),
  hidden,
});

/** The nav's last four sections, by name. */
const added = () => navSections().slice(-4).map(sectionName);

test("a page an enabled source fills has an entry before Link sets and Time; one no source fills has none", () => {
  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard"]), page("orchestra:integration", "Orchestra", [])]);
  expect(added()).toEqual(["Assets", "Survey desk", "Link sets", "Time"]);
  expect(installedPage("wasm-fixture.survey-desk")?.sources.map((one) => one.id)).toEqual(["yard"]);
  expect(installedPage("orchestra.integration")).toBeUndefined();

  holdPages([page("wasm-fixture:survey-desk", "Survey desk", []), page("orchestra:integration", "Orchestra", ["prod"])]);
  expect(added()).toEqual(["Assets", "Orchestra", "Link sets", "Time"]);
  expect(installedPage("wasm-fixture.survey-desk")).toBeUndefined();
});

test("a page renamed by an update has its entry under the new name, once", () => {
  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard"])]);
  holdPages([page("wasm-fixture:survey-desk", "Survey dusk", ["yard"])]);
  expect(added()).toEqual(["Assets", "Survey dusk", "Link sets", "Time"]);
  expect(sectionName("wasm-fixture.survey-desk")).toBe("Survey dusk");
});

test("a page is opened ahead of its first press, after the built-in sections (#2729)", () => {
  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard"])]);
  expect(aheadSections().at(-1)).toBe("wasm-fixture.survey-desk");
});

test("two adapters' entries stand in the order the answer has them, and keep it when one comes back (#2727)", () => {
  // The backend answers in the order the adapters were installed: Survey desk first, though Orchestra sorts before it.
  const both = [page("wasm-fixture:survey-desk", "Survey desk", ["yard"]), page("orchestra:integration", "Orchestra", ["prod"])];
  holdPages(both);
  expect(added()).toEqual(["Survey desk", "Orchestra", "Link sets", "Time"]);

  holdPages([page("wasm-fixture:survey-desk", "Survey desk", []), page("orchestra:integration", "Orchestra", ["prod"])]);
  expect(added()).toEqual(["Assets", "Orchestra", "Link sets", "Time"]);
  holdPages(both);
  expect(added(), "the fixture's source back on: its entry stands first again, not after Orchestra").toEqual(["Survey desk", "Orchestra", "Link sets", "Time"]);
});

test("a page the reader hid has no entry and is not opened ahead, and its address and launcher row stay (#2727)", () => {
  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard"], true)]);
  expect(navSections()).not.toContain("wasm-fixture.survey-desk");
  expect(aheadSections()).not.toContain("wasm-fixture.survey-desk");
  expect(sectionOfHead("wasm-fixture.survey-desk"), "its addresses still read as its section").toBe("wasm-fixture.survey-desk");
  expect(placeSections().at(-1), "the launcher lists it after the cog").toBe("wasm-fixture.survey-desk");
  expect(installedPage("wasm-fixture.survey-desk")?.sources.map((one) => one.id)).toEqual(["yard"]);

  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard"], false)]);
  expect(added()).toEqual(["Assets", "Survey desk", "Link sets", "Time"]);
});
