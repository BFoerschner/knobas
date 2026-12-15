/**
 * A transfer's call tree on the fixture's page over the fake backend (#2982): a reefer three levels down draws the way
 * from its rail transfer down to it, itself marked, and what it started; a press on its parent opens the parent with the
 * tree standing as it was and the mark moved, and *Back* goes back; the watch draws it anew and folds and scrolls
 * nothing.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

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

/** The feeder's answer, held back until the test lets it go: what is drawn while it is out. */
let letFeeder: (() => void) | null = null;

async function openReefer(holdFeeder = false): Promise<void> {
  await openPage(`${YARD}/transfer/${REEFER}`, (handlers) => {
    const pageView = handlers["page_view"]!;
    return {
      ...handlers,
      page_view: (args) => {
        const answer = pageView(args);
        if (!holdFeeder || (args["address"] as { path: string }).path !== `transfer/${FEEDER}`) return answer;
        holdFeeder = false;
        return new Promise((resolve) => (letFeeder = () => resolve(answer)));
      },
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

test("a press on its parent opens the parent: the tree stands as it was, a branch read with it, and the mark moves; Back goes back", async () => {
  await openReefer(true);
  // The reader opened the sibling feeder, whose reefers the source reads on the press.
  fold(SIBLING);
  await until(() => item("reefer-89806319") !== null, "the sibling's branch was never read");
  const drawn = tree();

  press(item(FEEDER)!.querySelector(".tf-cchip")!);
  // Until the parent's answer lands the tree stands, the reefer's page drawn with it: nothing goes blank, and the
  // mirror's draw of the feeder, which holds no tree, is not drawn over it.
  await until(() => location.hash === `${YARD}/transfer/${FEEDER}` && letFeeder !== null, "the press never asked for the parent");
  await new Promise((resolve) => setTimeout(resolve, 20));
  flushSync();
  expect(tree()).toBe(drawn);
  expect(marked()).toBe(REEFER);
  letFeeder!();
  await until(() => marked() === FEEDER, "the mark never moved to the parent");
  expect(tree(), "the block was not drawn anew").toBe(drawn);
  expect(heard()).toEqual([
    `1-${RAIL}`,
    `2-${FEEDER} *`,
    // Open as the reader left it: the feeder's answer sends its boxes unsent, so they are read and stand as they stood.
    `3-${REEFER}`,
    `4+${REEFER}/boxes`,
    "3+reefer-89806316",
    `2-${SIBLING}`,
    "3+reefer-89806319",
  ]);

  history.back();
  await until(() => marked() === REEFER, "Back never brought the mark back to the reefer");
  expect(location.hash).toBe(`${YARD}/transfer/${REEFER}`);
  expect(heard()).toContain(`2-${SIBLING}`);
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
