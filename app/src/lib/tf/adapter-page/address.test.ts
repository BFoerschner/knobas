/**
 * An adapter page's addresses (#2726): the page's section id from its role, and a path the adapter owns kept in the
 * address and read back exactly as written, through the shell's own parser.
 */
import { afterEach, expect, test } from "vitest";

import { parseTfHash } from "../route";
import { addSection, forgetAddedSections } from "../sections.svelte";
import { ADDRESS_FIELD, addressOfWrite, addressTarget, pageHash, pageSectionId, readPagePlace, withAddress } from "./address";

afterEach(() => forgetAddedSections());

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

