/**
 * The installed adapter pages as the nav holds them (#2726, #2727): an entry for each page an enabled source fills, none
 * for one no source fills, an entry under its new name when an update renamed the page, the entries in the order the
 * answer has them, and a page the reader hid with its section and no entry.
 */
import { expect, test } from "vitest";

import type { InstalledPage } from "../../ipc/sources";
import { aheadSections, navSections, placeSections, sectionName, sectionOfHead } from "../sections.svelte";
import { itemHash } from "../job/job";
import { thingOfHash } from "../context/thing";
import { holdPages, installedPage } from "./pages.svelte";

const page = (role: string, name: string, sources: string[], item_paths: Record<string, string> = {}, hidden = false): InstalledPage => ({
  role,
  name,
  adapter_kind: role.split(":")[0]!,
  pace: "15s",
  sources: sources.map((id) => ({ id, display_name: id })),
  item_paths,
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
  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard"], {}, true)]);
  expect(navSections()).not.toContain("wasm-fixture.survey-desk");
  expect(aheadSections()).not.toContain("wasm-fixture.survey-desk");
  expect(sectionOfHead("wasm-fixture.survey-desk"), "its addresses still read as its section").toBe("wasm-fixture.survey-desk");
  expect(placeSections().at(-1), "the launcher lists it after the cog").toBe("wasm-fixture.survey-desk");
  expect(installedPage("wasm-fixture.survey-desk")?.sources.map((one) => one.id)).toEqual(["yard"]);

  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard"], {}, false)]);
  expect(added()).toEqual(["Assets", "Survey desk", "Link sets", "Time"]);
});

test("an item of a kind its page opens opens there, at the path its key completes (#2740)", () => {
  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard", "quay"], { transfer: "transfer/{key}" })]);
  expect(itemHash({ entity_id: "yard:reefer-89806319", kind: "transfer" })).toBe("#/wasm-fixture.survey-desk/yard/transfer/reefer-89806319");
  expect(itemHash({ entity_id: "quay:rail-7", kind: "transfer" })).toBe("#/wasm-fixture.survey-desk/quay/transfer/rail-7");
  // A key holding a `/` keeps it between segments, each encoded, as every page path is.
  expect(itemHash({ entity_id: "yard:a b/c?", kind: "transfer" })).toBe("#/wasm-fixture.survey-desk/yard/transfer/a%20b/c%3F");
});

test("an item opens its detail where its kind declares no address, its source fills no page, or no page is installed (#2740)", () => {
  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard"], { transfer: "transfer/{key}" })]);
  // A kind that declares none.
  expect(itemHash({ entity_id: "yard:lane-reefer", kind: "lane" })).toBe("#/item/yard%3Alane-reefer");
  // A source removed, or switched off: the page has it no more.
  expect(itemHash({ entity_id: "gone:reefer-1", kind: "transfer" })).toBe("#/item/gone%3Areefer-1");
  // The adapter uninstalled: no page answered.
  holdPages([]);
  expect(itemHash({ entity_id: "yard:reefer-1", kind: "transfer" })).toBe("#/item/yard%3Areefer-1");
});

test("a source that fills two pages opens each kind on the page that opens it (#2740)", () => {
  holdPages([
    page("harbour:desk", "Desk", ["yard"], { transfer: "transfer/{key}" }),
    page("harbour:quay", "Quay", ["yard"], { berth: "berth/{key}" }),
  ]);
  expect(itemHash({ entity_id: "yard:reefer-1", kind: "transfer" })).toBe("#/harbour.desk/yard/transfer/reefer-1");
  expect(itemHash({ entity_id: "yard:b-4", kind: "berth" })).toBe("#/harbour.quay/yard/berth/b-4");
  // Each address is its item only on the page that opens the kind.
  expect(thingOfHash("#/harbour.quay/yard/berth/b-4")).toEqual({ kind: "item", id: "yard:b-4", hash: "#/harbour.quay/yard/berth/b-4" });
  expect(thingOfHash("#/harbour.quay/yard/transfer/reefer-1")).toBeNull();
  expect(thingOfHash("#/harbour.desk/yard/berth/b-4")).toBeNull();
});

test("an item's address on a page is the item to a right-click, as its detail's was (#2740)", () => {
  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard"], { transfer: "transfer/{key}" })]);
  const item = (id: string, hash: string) => ({ kind: "item", id, hash });
  expect(thingOfHash("#/wasm-fixture.survey-desk/yard/transfer/reefer-1")).toEqual(
    item("yard:reefer-1", "#/wasm-fixture.survey-desk/yard/transfer/reefer-1"),
  );
  // Its view state is the page's, not the item's; a key holding `/` comes back whole.
  expect(thingOfHash("#/wasm-fixture.survey-desk/yard/transfer/a%20b/c?tab=log")).toEqual(
    item("yard:a b/c", "#/wasm-fixture.survey-desk/yard/transfer/a%20b/c"),
  );
  // An address that is no item's, a source that fills no page, a page that is not held.
  expect(thingOfHash("#/wasm-fixture.survey-desk/yard/lane/reefer")).toBeNull();
  expect(thingOfHash("#/wasm-fixture.survey-desk/yard")).toBeNull();
  expect(thingOfHash("#/wasm-fixture.survey-desk/gone/transfer/reefer-1")).toBeNull();
  expect(thingOfHash("#/other.desk/yard/transfer/reefer-1")).toBeNull();
});

test("an address two kinds' paths could both be is no one item's (#2740)", () => {
  holdPages([page("wasm-fixture:survey-desk", "Survey desk", ["yard"], { transfer: "transfer/{key}", lane: "{key}" })]);
  expect(thingOfHash("#/wasm-fixture.survey-desk/yard/transfer/reefer-1")).toBeNull();
  expect(thingOfHash("#/wasm-fixture.survey-desk/yard/reefer")).toEqual({ kind: "item", id: "yard:reefer", hash: "#/wasm-fixture.survey-desk/yard/reefer" });
});
