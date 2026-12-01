/**
 * A new answer lands over what is drawn (#2730): what did not change stays the object it was, so nothing drawn from
 * it is drawn again; what changed is the new answer's.
 */
import { expect, test } from "vitest";

import type { SourceView, ViewBlock } from "../../ipc/entity";
import { landOver } from "./reads.svelte";

const text = (words: string): ViewBlock => ({ type: "text", text: words, markdown: false });
const view = (...sections: [string, ViewBlock[]][]): SourceView => ({
  sections: sections.map(([id, blocks]) => ({ id, title: id, count: null, deferred: false, blocks })),
  actions: [],
});

test("an unchanged section and an unchanged block keep their objects; a changed one is the new answer's", () => {
  const drawn = view(["head", [text("a"), text("b")]], ["body", [text("c")]]);
  const next = view(["head", [text("a"), text("B")]], ["body", [text("c")]], ["more", [text("d")]]);
  const landed = landOver(drawn, next);
  expect(landed).toEqual(next);
  expect(landed.sections[1]).toBe(drawn.sections[1]);
  expect(landed.sections[0]!.blocks[0]).toBe(drawn.sections[0]!.blocks[0]);
  expect(landed.sections[0]!.blocks[1]).toBe(next.sections[0]!.blocks[1]);
  expect(landed.sections[2]).toBe(next.sections[2]);
});

test("the same answer again is what is drawn; with nothing drawn it is the new one", () => {
  const drawn = view(["head", [text("a")]]);
  expect(landOver(drawn, view(["head", [text("a")]]))).toBe(drawn);
  const next = view(["head", [text("a")]]);
  expect(landOver(null, next)).toBe(next);
});
