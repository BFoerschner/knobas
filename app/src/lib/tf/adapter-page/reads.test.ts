/**
 * A new answer lands over what is drawn (#2730): what did not change stays the object it was, so nothing drawn from
 * it is drawn again; what changed is the new answer's.
 */
import { expect, test, vi } from "vitest";

import type { PageAddress, ShownView, SourceView, ViewBlock } from "../../ipc/entity";
import { PageReads } from "./reads.svelte";

const text = (words: string): ViewBlock => ({ type: "text", text: words, markdown: false });
const view = (...sections: [string, ViewBlock[]][]): SourceView => ({
  sections: sections.map(([id, blocks]) => ({ id, title: id, count: null, deferred: false, blocks })),
  actions: [],
});

test("a held answer that lands with the source's answer already in hand is not drawn under it (#2775)", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const held: ShownView = { ...view(["page", [text("held twenty minutes ago")]]), held_at: "2026-12-01T10:00:00Z" };
  const now = view(["page", [text("now")]]);
  // Both reads answered at once, as a page's two reads to a backend that holds both are: the held one in this task, the
  // source's in the next, already queued when the held one lands (each answer comes in a task of its own).
  const reads = new PageReads({
    pageView: () => new Promise<SourceView | null>((resolve) => setTimeout(() => resolve(now), 0)),
    pageHeld: () => Promise.resolve(held),
  });
  // Every answer the page is handed to draw.
  const drawn = vi.spyOn(reads, "view", "set");
  await expect(reads.read("a", address)).resolves.toBe("answered");
  // The held answer is put off a task (`setTimeout(.., 0)`) when it is in hand, which is before the source's answer
  // landed. A task set after `read` answered runs after it, since timers of one delay run in the order they were set:
  // by then the held answer has drawn or been dropped.
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(reads.view, "the source's answer is drawn").toEqual(now);
  expect(reads.heldAt).toBeNull();
  expect(
    drawn.mock.calls.some(([one]) => one?.sections[0]?.blocks[0] === held.sections[0]!.blocks[0]),
    "the held answer, older than what is in hand, never drew: a landing over it would redraw what changed since",
  ).toBe(false);
});

