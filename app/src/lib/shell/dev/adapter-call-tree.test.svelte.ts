/**
 * A transfer's call tree on the fixture's page over the fake backend (#2982): a reefer three levels down draws the way
 * from its rail transfer down to it, itself marked, and what it started; a press on its parent opens the parent with the
 * tree standing as it was and the mark moved, and *Back* goes back; the watch draws it anew and folds and scrolls
 * nothing.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import type { CallRow, ShownView, SourceView, ViewBlock } from "../../ipc/entity";
import { mapBlocks } from "../../tf/blocks/arrange";
import { advanceWatch, fakeClock, openPage, press, reads, shown, text, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();

const REEFER = "reefer-89806313";
const FEEDER = "feeder-89806312";
const RAIL = "rail-89806311";
const SIBLING = "feeder-89806315";

const tree = () => shown()?.querySelector<HTMLElement>("[role=tree]") ?? null;
const item = (key: string) => tree()?.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`) ?? null;
/** The rows as a reader hears them: level, `-` open, `+` folded, the key, `*` for the row the page shows. */
const heard = () =>
  [...(tree()?.querySelectorAll<HTMLElement>("[role=treeitem]") ?? [])].map(
    (one) => `${one.getAttribute("aria-level")}${{ true: "-", false: "+" }[one.getAttribute("aria-expanded") ?? ""] ?? " "}${one.dataset["key"]}${one.getAttribute("aria-current") === "page" ? " *" : ""}`,
  );
const marked = () => tree()?.querySelector<HTMLElement>("[aria-current=page]")?.dataset["key"] ?? null;
const fold = (key: string) => press(item(key)!.querySelector(".tf-prl-fold")!);
const headText = () => text(shown()?.querySelector("header.tf-bhead") ?? null);
const crumbsText = () => text(shown()?.querySelector(".tf-crumbs") ?? null);
const statusNote = () => text(shown()?.querySelector(".tf-heldnote[role=status]") ?? null);

/** The feeder's answer, held back until the test lets it go: what is drawn while it is out. */
let letFeeder: (() => void) | null = null;

async function openReefer(
  holdFeeder = false,
  feederHeld?: (handlers: Record<string, (args: Record<string, unknown>) => unknown>, args: Record<string, unknown>) => unknown,
): Promise<void> {
  letFeeder = null;
  await openPage(`${YARD}/transfer/${REEFER}`, (handlers) => {
    const pageView = handlers["page_view"]!;
    const pageHeld = handlers["page_held"]!;
    return {
      ...handlers,
      page_view: (args) => {
        const answer = pageView(args);
        if (!holdFeeder || (args["address"] as { path: string }).path !== `transfer/${FEEDER}`) return answer;
        holdFeeder = false;
        return new Promise((resolve) => (letFeeder = () => resolve(answer)));
      },
      ...(feederHeld === undefined
        ? {}
        : {
            page_held: (args) =>
              (args["address"] as { path: string }).path === `transfer/${FEEDER}` ? feederHeld(handlers, args) : pageHeld(args),
          }),
    };
  });
  await until(() => marked() === REEFER, "the call tree never drew");
}

test("a transfer three levels down draws the way from the top to it, itself marked, and what it started", async () => {
  await openReefer();
  expect(tree()!.getAttribute("aria-label")).toBe("Call tree");
  expect(heard()).toEqual([`1-${RAIL}`, `2-${FEEDER}`, `3-${REEFER} *`, `4+${REEFER}/boxes`, "3+reefer-89806316", `2+${SIBLING}`]);
  // What it started: its boxes, one row of 130 until opened.
  expect(text(item(`${REEFER}/boxes`))).toContain("Weigh box×130");
  // The row it is leads nowhere; its parent is a link to the parent's address.
  expect(item(REEFER)!.querySelector("a")).toBeNull();
  expect(item(FEEDER)!.querySelector("a")?.getAttribute("href")).toBe(`${YARD}/transfer/${FEEDER}`);
});

const EXPECTED_ON_FEEDER = [
  `1-${RAIL}`,
  `2-${FEEDER} *`,
  `3-${REEFER}`,
  `4+${REEFER}/boxes`,
  "3+reefer-89806316",
  `2-${SIBLING}`,
  "3+reefer-89806319",
];

test("a jump with a mirror draw that has no tree lands the draw at once, moves here at once, and loses no row (#3035); Back goes back", async () => {
  await openReefer(true, async (handlers, args) => {
    const full = (await handlers["page_view"]!(args)) as SourceView;
    const head = full.sections[0]!.blocks[0]!;
    const noTree: ShownView = {
      sections: [{ id: "page", title: "Page", count: null, deferred: false, blocks: [head, { type: "text", text: "Drawn from mirror without tree", markdown: false }] }],
      actions: [],
      held_at: "2026-12-01T10:00:00Z",
      drawn: true,
    };
    return noTree;
  });
  // The reader opened the sibling feeder, whose reefers the source reads on the press.
  fold(SIBLING);
  await until(() => item("reefer-89806319") !== null, "the sibling's branch was never read");
  const reeferTitle = headText();

  press(item(FEEDER)!.querySelector(".tf-cchip")!);
  // Before the source answers, the mirror's draw of the feeder (which holds no tree) lands at once: head, crumbs and
  // panels are the feeder's, the mark is already on the feeder, and every row of the tree (including the opened sibling
  // branch) stays.
  await until(
    () => location.hash === `${YARD}/transfer/${FEEDER}` && letFeeder !== null && crumbsText().includes(FEEDER),
    "the mirror draw never landed before the source answered",
  );
  flushSync();
  expect(headText()).not.toBe(reeferTitle);
  expect(text(shown())).toContain("Drawn from mirror without tree");
  expect(statusNote()).toContain("As of the last sync");
  expect(marked()).toBe(FEEDER);
  expect(heard()).toEqual(EXPECTED_ON_FEEDER);

  letFeeder!();
  await until(() => statusNote() === "", "the source answer never cleared the synced note");
  flushSync();
  expect(marked()).toBe(FEEDER);
  expect(heard()).toEqual(EXPECTED_ON_FEEDER);

  history.back();
  await until(() => marked() === REEFER, "Back never brought the mark back to the reefer");
  expect(location.hash).toBe(`${YARD}/transfer/${REEFER}`);
  expect(heard()).toContain(`2-${SIBLING}`);
});

test("a jump with a mirror draw that holds a smaller tree lands the draw at once and loses no row (#3035)", async () => {
  const smaller: CallRow[] = [
    {
      key: RAIL,
      chip: { context: "Rail lane", name: "Discharge", count: null, path: `transfer/${RAIL}` },
      rows: [{ key: FEEDER, here: true, chip: { context: "Feeder lane", name: "Load", count: null, path: `transfer/${FEEDER}` } }],
    },
  ];
  await openReefer(true, async (handlers, args) => {
    const full = (await handlers["page_view"]!(args)) as SourceView;
    const trimmed: SourceView = {
      ...full,
      sections: full.sections.map((section) => ({
        ...section,
        blocks: section.blocks.map((block) => mapBlocks(block, (one): ViewBlock => (one.type === "call_tree" ? { type: "call_tree", rows: smaller } : one))),
      })),
    };
    return { ...trimmed, held_at: "2026-12-01T10:00:00Z", drawn: true } satisfies ShownView;
  });
  fold(SIBLING);
  await until(() => item("reefer-89806319") !== null, "the sibling's branch was never read");
  const drawn = tree();

  press(item(FEEDER)!.querySelector(".tf-cchip")!);
  await until(
    () => location.hash === `${YARD}/transfer/${FEEDER}` && letFeeder !== null && crumbsText().includes(FEEDER),
    "the mirror draw with a smaller tree never landed before the source answered",
  );
  flushSync();
  expect(statusNote()).toContain("As of the last sync");
  expect(marked()).toBe(FEEDER);
  expect(tree(), "the block was not drawn anew").toBe(drawn);
  expect(heard()).toEqual(EXPECTED_ON_FEEDER);

  letFeeder!();
  await until(() => statusNote() === "", "the source answer never cleared the synced note");
  flushSync();
  expect(tree()).toBe(drawn);
  expect(marked()).toBe(FEEDER);
  expect(heard()).toEqual(EXPECTED_ON_FEEDER);
});

test("a jump with no mirror draw moves here at once, keeps every row, and says that it reads (#3035)", async () => {
  await openReefer(true, () => null);
  fold(SIBLING);
  await until(() => item("reefer-89806319") !== null, "the sibling's branch was never read");
  const drawn = tree();

  press(item(FEEDER)!.querySelector(".tf-cchip")!);
  await until(() => location.hash === `${YARD}/transfer/${FEEDER}` && letFeeder !== null, "the press never asked for the parent");
  await new Promise((resolve) => setTimeout(resolve, 20));
  flushSync();
  expect(tree()).toBe(drawn);
  expect(marked()).toBe(FEEDER);
  expect(heard()).toEqual(EXPECTED_ON_FEEDER);
  expect(statusNote()).toMatch(/^Reading .+…$/);

  letFeeder!();
  await until(() => crumbsText().includes(FEEDER) && statusNote() === "", "the source answer never landed");
  flushSync();
  expect(tree()).toBe(drawn);
  expect(marked()).toBe(FEEDER);
  expect(heard()).toEqual(EXPECTED_ON_FEEDER);
});

test("the watch draws the tree anew without folding or scrolling anything", async () => {
  fakeClock();
  await openReefer();
  fold(FEEDER);
  fold(SIBLING);
  await until(() => item("reefer-89806319") !== null, "the sibling's branch was never read");
  const before = heard();
  const box = tree()!;
  const scrolled: number[] = [];
  Object.defineProperty(box, "scrollTop", { configurable: true, get: () => 40, set: (to: number) => scrolled.push(to) });
  const read = reads.length;

  await advanceWatch(2_500);
  await until(() => reads.length > read, "the watch never read the address again");
  await advanceWatch(0);
  expect(tree()).toBe(box);
  expect(heard()).toEqual(before);
  expect(scrolled, "the watch's answer scrolled the tree").toEqual([]);
});
