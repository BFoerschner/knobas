/**
 * An adapter page's addresses (#2726): the page's section id from its role, and a path the adapter owns kept in the
 * address and read back exactly as written, through the shell's own parser.
 */
import { afterEach, expect, test } from "vitest";

import { parseTfHash } from "../route";
import { addSection, forgetAddedSections } from "../sections.svelte";
import { ADDRESS_FIELD, addressOfWrite, addressTarget, ON_ITEM, pageHash, pageSectionId, readPagePlace, readShows, readViewState, withAddress, withState, type ViewState } from "./address";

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
    expect(readPagePlace(route.rest), hash).toEqual({ source, path, state: {} });
  }
});

test("the page's own address names no source, and the empty path", () => {
  expect(readPagePlace([])).toEqual({ source: null, path: "", state: {} });
  expect(pageHash("x.y", "yard", "")).toBe("#/x.y/yard");
  expect(pageHash("x.y", "yard", "lane/reefer")).toBe("#/x.y/yard/lane/reefer");
});

test("an address keeps its view state, through the shell's parser, whatever its values hold (#2729)", () => {
  const section = pageSectionId("wasm-fixture:survey-desk");
  addSection({ id: section, name: "Survey desk", detail: "A page" });
  const cases: [string, string, ViewState][] = [
    ["yard", "", { tab: ["lanes"] }],
    ["yard", "lane/reefer", { state: ["failed", "waiting"], q: ["a&b=c / d?e#f %20 ü"] }],
    ["yard b", "a?b", { tab: ["x"] }],
  ];
  for (const [source, path, state] of cases) {
    const hash = pageHash(section, source, path, state);
    const route = parseTfHash(hash);
    if (route.view !== "full") throw new Error(`${hash} is no page address`);
    expect(route.section, hash).toBe(section);
    expect(readPagePlace(route.rest, route.query), hash).toEqual({ source, path, state });
  }
  const first = parseTfHash(`#/${section}?tab=lanes`);
  if (first.view !== "full") throw new Error("no page address");
  expect(readPagePlace(first.rest, first.query)).toEqual({ source: null, path: "", state: { tab: ["lanes"] } });
});

test("one screen has one address: keys and a key's values in one order, each once, none empty (#2729)", () => {
  const one = pageHash("x.y", "yard", "", { state: ["waiting", "failed", "waiting"], b: ["1"], a: [""] });
  expect(one).toBe("#/x.y/yard?b=1&state=failed&state=waiting");
  expect(pageHash("x.y", "yard", "", { b: ["1"], state: ["failed", "waiting"] })).toBe(one);
  expect(readViewState("state=waiting&state=failed&x&=1&b=")).toEqual({ state: ["failed", "waiting"] });
  expect(withState({ tab: ["lanes"], q: ["x"] }, "tab", [])).toEqual({ q: ["x"] });
  expect(withState({ q: ["x"] }, "tab", ["lanes"])).toEqual({ q: ["x"], tab: ["lanes"] });
});

test("a built-in section's address keeps a ? as it did", () => {
  const route = parseTfHash("#/docs/search/what?");
  expect(route).toEqual({ view: "full", section: "docs", head: "docs", rest: ["search", "what?"] });
});

test("#2749: a write pressed on an address targets its place under its source, as the backend spells it, whatever state is set", () => {
  // The vector `PageAddress::target`'s test pins in `crates/knobas-source/src/page.rs`.
  expect(addressTarget("yard", { page: "wasm-fixture:survey-desk", path: "transfer/reefer-1" })).toBe("yard:wasm-fixture:survey-desk/transfer/reefer-1");
  expect(addressTarget("yard", { page: "wasm-fixture:survey-desk", path: "" })).toBe("yard:wasm-fixture:survey-desk/");
});

test("#2749: a source action carries its address in its fields, beside the dialog's answers, as the backend reads it", () => {
  // The key and spelling `ADDRESS_FIELD` and `WriteOp::address` pin in `crates/knobas-source/src/lib.rs`.
  expect(ADDRESS_FIELD).toBe("knobas:address");
  const at = { page: "wasm-fixture:survey-desk", path: "", state: { tab: ["lanes"] } };
  const payload = withAddress({ SourceAction: { entity: "yard:wasm-fixture:survey-desk/", id: "close_gate", fields: { why: "storm" } } }, at);
  expect(payload).toEqual({
    SourceAction: { entity: "yard:wasm-fixture:survey-desk/", id: "close_gate", fields: { why: "storm", "knobas:address": '{"page":"wasm-fixture:survey-desk","path":"","state":{"tab":["lanes"]}}' } },
  });
  expect(addressOfWrite(payload !== null && "SourceAction" in payload ? payload.SourceAction.fields : null)).toEqual(at);
  // One on an item carries none, and nothing but a source action takes one.
  expect(withAddress({ SourceAction: { entity: "yard:reefer-1", id: "pause_transfer", fields: {} } }, null)).toEqual({ SourceAction: { entity: "yard:reefer-1", id: "pause_transfer", fields: {} } });
  expect(withAddress({ Comment: { entity: "yard:reefer-1", body: "hi" } }, at)).toEqual({ Comment: { entity: "yard:reefer-1", body: "hi" } });
  expect(addressOfWrite({})).toBeNull();
  expect(addressOfWrite({ [ADDRESS_FIELD]: "the yard" }), "a field that holds no address").toBeNull();
});

test("#2749: a read of one address settles the echoes of writes to it and to items, never one pressed at another address", () => {
  const yard = addressTarget("yard", { page: "wasm-fixture:survey-desk", path: "" });
  const transfer = addressTarget("yard", { page: "wasm-fixture:survey-desk", path: "transfer/reefer-1" });
  expect(readShows("head", yard, yard)).toBe(true);
  expect(readShows("head", yard, transfer), "the gate's echo waits for a read of the yard").toBe(false);
  expect(readShows(ON_ITEM, "yard:reefer-1", transfer)).toBe(true);
});
