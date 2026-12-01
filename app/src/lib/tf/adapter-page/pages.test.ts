/**
 * The installed adapter pages as the nav holds them (#2726): an entry for each page an enabled source fills, none for
 * one no source fills, and an entry under its new name when an update renamed the page.
 */
import { expect, test } from "vitest";

import type { InstalledPage } from "../../ipc/sources";
import { aheadSections, navSections, sectionName } from "../sections.svelte";
import { holdPages, installedPage } from "./pages.svelte";

const page = (role: string, name: string, sources: string[]): InstalledPage => ({
  role,
  name,
  adapter_kind: role.split(":")[0]!,
  pace: "15s",
  sources: sources.map((id) => ({ id, display_name: id })),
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
