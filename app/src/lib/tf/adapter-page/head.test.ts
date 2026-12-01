/**
 * A view's page head (#2770): the first block of its first section, as the contract puts it (`Source::page_view`, "a
 * page head first"), read one way for the Live control's place, the page's title and its own pace.
 */
import { expect, test } from "vitest";

import type { SourceView, ViewBlock } from "../../ipc/entity";
import { pageHead } from "./head";
import { viewPace } from "./paces.svelte";

const head: ViewBlock = { type: "page_head", crumbs: [], title: "Transfer reefer-1", chip: null, tone: null, sub: null, facts: [], actions: [], pace: "2s" };
const text: ViewBlock = { type: "text", text: "x", markdown: false };
const view = (...sections: ViewBlock[][]): SourceView => ({ actions: [], sections: sections.map((blocks, n) => ({ id: `s${n}`, title: null, count: null, deferred: false, blocks })) });

test("a view's page head is the first block of its first section, and nowhere else", () => {
  expect(pageHead(view([head, text]))?.title).toBe("Transfer reefer-1");
  expect(viewPace(view([head, text]))).toBe("2s");
  expect(pageHead(view([text, head])), "a head below another block is a block like any").toBeNull();
  expect(pageHead(view([text], [head])), "nor one in a later section").toBeNull();
  expect(pageHead(view()), "a view with no section").toBeNull();
  expect(pageHead(null)).toBeNull();
});
