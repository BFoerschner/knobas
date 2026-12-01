/**
 * A new answer lands over what is drawn (#2730): what did not change stays the object it was, so nothing drawn from
 * it is drawn again; what changed is the new answer's.
 */
import { expect, test, vi } from "vitest";

import type { PageAddress, ShownView, SourceView, ViewBlock } from "../../ipc/entity";
import { heldBlock, landOver, PageReads } from "./reads.svelte";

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

test("a page hidden before its held answer landed asks for it again when shown on the same address", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const held: ShownView = { ...view(["head", [text("held")]]), held_at: "2026-12-01T10:00:00Z" };
  let answer: (shown: ShownView | null) => void = () => {};
  const pageHeld = vi.fn(() => new Promise<ShownView | null>((resolve) => (answer = resolve)));
  const reads = new PageReads({ pageView: () => new Promise<SourceView | null>(() => {}), pageHeld });
  reads.read("a", address);
  // Hidden: the effect's cleanup lets nothing under way land.
  reads.stop();
  answer(held);
  await Promise.resolve();
  expect(reads.view).toBeNull();
  reads.read("a", address);
  expect(pageHeld).toHaveBeenCalledTimes(2);
  answer(held);
  await vi.waitFor(() => expect(reads.view).not.toBeNull());
  expect(reads.heldAt).toBe("2026-12-01T10:00:00Z");
});

test("a section that holds unsaved input stays as drawn while the rest of the answer lands (#2742)", () => {
  const drawn = view(["form", [text("typed into")]], ["body", [text("c")]]);
  const next = view(["form", [text("read again")]], ["body", [text("C")]]);
  const landed = landOver(drawn, next, new Set(["form"]));
  expect(landed.sections[0]).toBe(drawn.sections[0]);
  expect(landed.sections[1]).toEqual(next.sections[1]);
});

test("a block that holds unsaved input stays as drawn while the rest of its section lands", () => {
  const drawn = view(["page", [text("search: typed"), text("rows 1")]]);
  const next = view(["page", [text("search: asked"), text("rows 2")]]);
  const landed = landOver(drawn, next, new Set([heldBlock("page", 0)]));
  expect(landed.sections[0]!.blocks[0]).toBe(drawn.sections[0]!.blocks[0]);
  expect(landed.sections[0]!.blocks[1]).toEqual(text("rows 2"));
});

test("a read says how it ended: answered, failed, or gone when another read came after it (#2742)", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const answers: ((view: SourceView | null) => void)[] = [];
  const fails: ((why: unknown) => void)[] = [];
  const pageView = vi.fn(() => new Promise<SourceView | null>((resolve, reject) => (answers.push(resolve), fails.push(reject))));
  const reads = new PageReads({ pageView, pageHeld: async () => null });
  const first = reads.read("a", address);
  answers[0]!(view(["head", [text("a")]]));
  await expect(first).resolves.toBe("answered");
  const failing = reads.read("a", address, "tick");
  fails[1]!({ code: "unreachable", message: "down" });
  await expect(failing).resolves.toBe("failed");
  const overtaken = reads.read("a", address, "tick");
  reads.stop();
  answers[2]!(view(["head", [text("b")]]));
  await expect(overtaken).resolves.toBe("gone");
});
