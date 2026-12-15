/**
 * An adapter page's addresses (#2726): the page's section id from its role, and a path the adapter owns kept in the
 * address and read back exactly as written, through the shell's own parser.
 */
import { afterEach, expect, test } from "vitest";

import type { SourceView } from "../../ipc/entity";
import { parseTfHash } from "../route";
import { addSection, forgetAddedSections } from "../sections.svelte";
import { ADDRESS_FIELD, addressOfWrite, addressTarget, onlyPicked, pageHash, pageSectionId, readPagePlace, withAddress } from "./address";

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

/** An address as the page spells it to read: `[source, address]` in one string. */
const asked = (state: Record<string, string[]>, path = "transfer/load-1"): string => JSON.stringify(["yard", { page: "survey-desk", path, state }]);
/** An answer whose values by step block picks by `step` and draws the steps that begin at entries 1, 4 and 9. */
const drawn = { sections: [{ blocks: [{ type: "values_by_step", pick: "step", open: "value", columns: [{ first: 1 }, { first: 4 }, { first: 9 }] }] }] } as unknown as SourceView;

test("only a step the drawn block has a row for, or none, is the page's to write: anything else is read (#2942, #2973)", () => {
  const was = asked({ tab: ["variables"], step: ["1"] });
  expect(onlyPicked(was, asked({ tab: ["variables"], step: ["4"] }), drawn), "another drawn step").toBe(true);
  expect(onlyPicked(was, asked({ tab: ["variables"], step: ["9/27"] }), drawn), "a pass of a drawn step, read before the /").toBe(true);
  expect(onlyPicked(was, asked({ tab: ["variables"] }), drawn), "the step closed").toBe(true);
  expect(onlyPicked(asked({ tab: ["variables"] }), asked({ tab: ["variables"], step: ["4"] }), drawn), "a step opened").toBe(true);
  expect(onlyPicked(asked({ tab: ["variables"], step: ["4"], value: ["status"] }), asked({ tab: ["variables"], step: ["4"] }), drawn), "closing an externally opened value dialog asks nothing").toBe(true);
  expect(onlyPicked(was, asked({ tab: ["variables"], step: ["4"], value: ["error"] }), drawn), "opening a value on a drawn step asks nothing").toBe(true);
  expect(onlyPicked(was, asked({ tab: ["variables"], step: ["12"], value: ["error"] }), drawn), "a step in another window still asks the source even with open set").toBe(false);
  expect(onlyPicked(was, asked({ tab: ["variables"], step: ["12"] }), drawn), "a step in another window: the source answers that window").toBe(false);
  expect(onlyPicked(was, asked({ tab: ["trace"], step: ["1"] }), drawn), "another key").toBe(false);
  expect(onlyPicked(was, asked({ tab: ["variables"], step: ["1"] }, "transfer/load-2"), drawn), "another item").toBe(false);
  expect(onlyPicked(was, asked({ tab: ["variables"], step: ["4", "9"] }), drawn), "two steps").toBe(false);
  expect(onlyPicked(was, asked({ tab: ["variables"], value: ["a", "b"] }), drawn), "two open values").toBe(false);
  expect(onlyPicked(was, asked({ tab: ["variables"], step: ["4"] }), null), "nothing drawn yet").toBe(false);
  const unpicked = { sections: [{ blocks: [{ type: "values_by_step", columns: [{ first: 1 }, { first: 4 }] }] }] } as unknown as SourceView;
  expect(onlyPicked(was, asked({ tab: ["variables"], step: ["4"] }), unpicked), "a block that picks by no key").toBe(false);
});
