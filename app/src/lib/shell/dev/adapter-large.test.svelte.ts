/**
 * A panel that is cut opens over the whole window (#3017), on the fixture's page over the fake backend: the panel of a
 * transfer's call tree offers *Larger* while more rows are open than it holds, which draws the same tree in the shell's
 * dialog. What is open in it, its scroll, a branch still being read and the watch's reads carry over both ways, and a
 * press on a row goes where it goes inline, with *Back* coming back to the large view.
 *
 * jsdom lays nothing out: a row is 24 px here, and the tree holds 560 px in its panel and 900 px in the dialog.
 */
import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { SourceView, ViewBlock } from "../../ipc/entity";
import { forgetRemembered } from "../../tf/adapter-page/remembered";
import { mapBlocks } from "../../tf/blocks/arrange";
import { advanceWatch, dialog, fakeClock, head, key, keyOn, openPage, press, reads, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

const REEFER = "reefer-89806313";
const FEEDER = "feeder-89806312";
const SIBLING = "feeder-89806315";
const BOXES = `${REEFER}/boxes`;
const AT = `${YARD}/transfer/${REEFER}`;
const HEADING = "What started it and what it started";

const ROW = 24;
const HOLDS = { inline: 560, large: 900 };

const laidOut = {
  scrollHeight: Object.getOwnPropertyDescriptor(Element.prototype, "scrollHeight")!,
  clientHeight: Object.getOwnPropertyDescriptor(Element.prototype, "clientHeight")!,
};
let sheet: HTMLStyleElement;

beforeEach(() => {
  const rowsOf = (el: Element) => el.querySelectorAll("[role=treeitem]").length * ROW;
  Object.defineProperty(Element.prototype, "scrollHeight", {
    configurable: true,
    get(this: Element) {
      return this.matches("[role=tree]") ? rowsOf(this) : 0;
    },
  });
  Object.defineProperty(Element.prototype, "clientHeight", {
    configurable: true,
    get(this: Element) {
      return this.matches("[role=tree]") ? Math.min(rowsOf(this), this.closest("[role=dialog]") === null ? HOLDS.inline : HOLDS.large) : 0;
    },
  });
  // What the stylesheet says of it: the tree scrolls inside its box.
  sheet = document.createElement("style");
  sheet.textContent = ".tf-ctree { overflow-y: auto; }";
  document.head.append(sheet);
  // A browser says each box once as it is first watched; what changes later is told by the rows.
  globalThis.ResizeObserver = class {
    readonly #said: () => void;
    constructor(said: ResizeObserverCallback) {
      this.#said = () => said([], this as unknown as ResizeObserver);
    }
    observe(): void {
      queueMicrotask(this.#said);
    }
    unobserve(): void {}
    disconnect(): void {}
  } as unknown as typeof ResizeObserver;
});
afterEach(() => {
  Object.defineProperty(Element.prototype, "scrollHeight", laidOut.scrollHeight);
  Object.defineProperty(Element.prototype, "clientHeight", laidOut.clientHeight);
  sheet.remove();
  Reflect.deleteProperty(globalThis, "ResizeObserver");
});

const panels = (): HTMLElement[] => [...(shown()?.querySelectorAll<HTMLElement>(".tf-bpanel") ?? [])];
const panel = (): HTMLElement => panels().find((one) => text(one.querySelector("h3")) === HEADING)!;
const inline = (): HTMLElement | null => panel().querySelector<HTMLElement>("[role=tree]");
const large = (): HTMLElement | null => dialog()?.querySelector<HTMLElement>("[role=tree]") ?? null;
const button = (where: Element | null | undefined, words: string): HTMLButtonElement | null => [...(where?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => text(one) === words) ?? null;
const larger = (): HTMLButtonElement | null => button(panel().querySelector("header"), "Larger");
const item = (tree: HTMLElement | null, key: string): HTMLElement | null => tree?.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`) ?? null;
const fold = (tree: HTMLElement | null, key: string): void => press(item(tree, key)!.querySelector(".tf-prl-fold")!);
/** The keys of the rows drawn in `tree`, an open one marked `-`. */
const rows = (tree: HTMLElement | null): string[] => [...(tree?.querySelectorAll<HTMLElement>("[role=treeitem]") ?? [])].map((row) => `${row.dataset["key"]}${row.getAttribute("aria-expanded") === "true" ? "-" : ""}`);
/** The reader scrolls `tree` to `top`. */
function scrollTo(tree: HTMLElement, top: number): void {
  tree.scrollTop = top;
  tree.dispatchEvent(new Event("scroll"));
}

/** The reefer's page with its 130 boxes open, so its tree is cut. */
async function openCut(change?: (handlers: Handlers) => Handlers): Promise<void> {
  await openPage(AT, change);
  await until(() => item(inline(), BOXES) !== null, "the call tree never drew");
  fold(inline(), BOXES);
  await until(() => rows(inline()).length > 130, "the boxes were never read");
  await until(() => larger() !== null, "Larger never came");
}
async function openLarge(): Promise<void> {
  press(larger()!);
  await until(() => large() !== null, "the large view never opened");
}

test("a tree that fits offers no Larger; opening rows past what its panel holds brings it, and folding them takes it away", async () => {
  await openPage(AT);
  await until(() => item(inline(), BOXES) !== null, "the call tree never drew");
  await until(() => panels().length >= 5, "the other panels never drew");
  await Promise.resolve();
  expect(larger()).toBeNull();
  // Its room in the heading's row is held from the start, out of a reader's hearing, so its coming moves nothing.
  const room = panel().querySelector("header .tf-bpanel-room")!;
  expect(room.getAttribute("aria-hidden")).toBe("true");

  fold(inline(), BOXES);
  await until(() => larger() !== null, "Larger never came");
  expect(panel().querySelector("header .tf-bpanel-room")).toBe(room);
  fold(inline(), BOXES);
  await until(() => larger() === null, "Larger never went");
  // The run's table, the log and the lane's table show everything: none offers it. The model's panel keeps its own.
  expect(panels().filter((one) => button(one.querySelector("header"), "Larger") !== null).map((one) => text(one.querySelector("h3")))).toEqual([expect.stringMatching(/ flow$/)]);
});

test("Larger draws the same tree over the window, what is folded in one is folded in the other, and Smaller and Esc go back to Larger", async () => {
  await openCut();
  const before = rows(inline());
  await openLarge();
  expect(text(dialog()!.querySelector("h2"))).toBe(HEADING);
  expect(rows(large())).toEqual(before);
  expect(inline(), "one tree, drawn once").toBeNull();

  // A row opened in the large view is open inline after Smaller.
  expect(rows(large())).toContain(SIBLING);
  fold(large(), SIBLING);
  await until(() => rows(large()).includes(`${SIBLING}-`) && item(large(), "reefer-89806319") !== null, "the sibling's branch never landed");
  const opened = rows(large());
  press(button(dialog(), "Smaller")!);
  await until(() => dialog() === null, "Smaller never closed it");
  expect(rows(inline())).toEqual(opened);
  expect(document.activeElement).toBe(larger());

  // And folded inline, folded in the large view; Esc goes back too.
  fold(inline(), SIBLING);
  await openLarge();
  expect(rows(large())).toEqual(before);
  keyOn(dialog()!, "Escape");
  await until(() => dialog() === null, "Esc never closed it");
  expect(rows(inline())).toEqual(before);
  expect(document.activeElement).toBe(larger());
});

test("the row at the top of the tree stays at its top, both ways, and a large view the reader didn't scroll leaves the panel where it stood", async () => {
  await openCut();
  scrollTo(inline()!, 480);
  await openLarge();
  expect(large()!.scrollTop).toBe(480);
  scrollTo(large()!, 240);
  press(button(dialog(), "Smaller")!);
  await until(() => inline() !== null, "Smaller never closed it");
  expect(inline()!.scrollTop).toBe(240);

  // Near the end the larger box can't put that row at its top, and stands at its last screen. That is no scroll of the reader's.
  scrollTo(inline()!, 2600);
  const put = Object.getOwnPropertyDescriptor(Element.prototype, "scrollTop")!;
  Object.defineProperty(Element.prototype, "scrollTop", {
    configurable: true,
    get(this: Element) {
      return put.get!.call(this) as number;
    },
    set(this: Element, to: number) {
      put.set!.call(this, this.matches("[role=dialog] [role=tree]") ? Math.min(to, 2400) : to);
    },
  });
  try {
    await openLarge();
    expect(large()!.scrollTop).toBe(2400);
    large()!.dispatchEvent(new Event("scroll"));
    press(button(dialog(), "Smaller")!);
    await until(() => inline() !== null, "Smaller never closed it");
    expect(inline()!.scrollTop).toBe(2600);
  } finally {
    Object.defineProperty(Element.prototype, "scrollTop", put);
  }
});

test("a branch still being read when the large view opens lands there, read once, and so does the watch's read", async () => {
  fakeClock();
  let letBranch: (() => void) | null = null;
  let branches = 0;
  let renamed = false;
  await openCut((handlers) => {
    const [branch, view] = [handlers["page_branch"]!, handlers["page_view"]!];
    return {
      ...handlers,
      page_branch: (args) => {
        if (!Object.values(args).includes(SIBLING)) return branch(args);
        branches += 1;
        return new Promise((resolve) => (letBranch = () => resolve(branch(args))));
      },
      page_view: async (args) => {
        const answer = structuredClone(await view(args)) as SourceView;
        if (!renamed) return answer;
        const rename = (one: ViewBlock): ViewBlock => (one.type === "call_tree" ? { ...one, rows: one.rows.map((row) => ({ ...row, ...(row.chip === undefined ? {} : { chip: { ...row.chip, name: "Renamed by the watch" } }) })) } : one);
        return { ...answer, sections: answer.sections.map((section) => ({ ...section, blocks: section.blocks.map((block) => mapBlocks(block, rename)) })) };
      },
    };
  });
  fold(inline(), SIBLING);
  await until(() => letBranch !== null, "the branch was never asked for");
  await openLarge();
  expect(text(large())).toContain("Reading its");
  letBranch!();
  await until(() => item(large(), "reefer-89806319") !== null, "the branch never landed in the large view");
  expect(branches).toBe(1);

  const tree = large();
  const read = reads.length;
  renamed = true;
  await advanceWatch(2_500);
  await until(() => reads.length > read && text(large()).includes("Renamed by the watch"), "the watch's read never landed in the large view");
  expect(large(), "drawn in place").toBe(tree);
});

test("a press on a row's chip in the large view opens its address, and Back comes back to the large view", async () => {
  await openCut();
  const before = rows(inline());
  scrollTo(inline()!, 480);
  await openLarge();
  press(item(large(), FEEDER)!.querySelector("a.tf-ctree-go")!);
  await until(() => location.hash === `${YARD}/transfer/${FEEDER}` && text(shown()?.querySelector(".tf-crumbs")).includes(FEEDER), "the press never opened the feeder");
  await until(() => dialog() === null && inline() !== null, "the feeder opened under the large view");

  history.back();
  await until(() => location.hash === AT && large() !== null, "Back never came back to the large view");
  expect(rows(large())).toEqual(before);
  expect(large()!.scrollTop).toBe(480);
  expect(item(large(), REEFER)!.getAttribute("aria-current")).toBe("page");

  // Closed, its entry of history stays closed: forward and back again open the page alone.
  keyOn(dialog()!, "Escape");
  await until(() => dialog() === null, "Esc never closed it");
  await until(() => larger() !== null && document.activeElement === larger(), "focus never came to Larger");
  history.forward();
  await until(() => location.hash === `${YARD}/transfer/${FEEDER}`, "forward never went");
  history.back();
  await until(() => location.hash === AT && inline() !== null && item(inline(), REEFER)?.getAttribute("aria-current") === "page", "Back never came");
  await new Promise((resolve) => setTimeout(resolve, 20));
  flushSync();
  expect(dialog()).toBeNull();
});

test("a panel with a link shows it beside Larger and beside Smaller, its quiet line under the title, and the page's keys stay off the large view", async () => {
  await openCut((handlers) => {
    const view = handlers["page_view"]!;
    const dressed = (one: ViewBlock): ViewBlock => (one.type === "panel" && one.heading === HEADING ? { ...one, sub: "up and down the calls", link: { label: "every call", path: "", state: { scope: ["rail"] } } } : one);
    return {
      ...handlers,
      page_view: async (args) => {
        const answer = (await view(args)) as SourceView;
        return { ...answer, sections: answer.sections.map((section) => ({ ...section, blocks: section.blocks.map((block) => mapBlocks(block, dressed)) })) };
      },
    };
  });
  expect(panel().querySelector("header a.tf-bpanel-link")?.getAttribute("href")).toBe(`${YARD}?scope=rail`);
  await openLarge();
  expect(text(dialog()!.querySelector(".tf-dsub"))).toBe("up and down the calls");
  expect(dialog()!.querySelector("a.tf-bpanel-link")?.getAttribute("href")).toBe(`${YARD}?scope=rail`);
  // `M` is the model's, and answers no key pressed in a dialog.
  expect(button(head(), "Model")).not.toBeNull();
  keyOn(large()!, "m");
  key("m");
  expect(text(dialog()!.querySelector("h2"))).toBe(HEADING);
});

test("Back from another tab of the same item comes back to the large view, also where its answer is read anew", async () => {
  // The Overview's second answer is held until the test lets it go, so the tab left stays drawn meanwhile.
  let letOverview: (() => void) | null = null;
  let hold = false;
  await openCut((handlers) => {
    const [view, held] = [handlers["page_view"]!, handlers["page_held"]!];
    const overview = (args: Record<string, unknown>) => Object.keys((args["address"] as { state: object }).state).length === 0;
    return {
      ...handlers,
      page_held: (args) => (hold && overview(args) ? null : held(args)),
      page_view: (args) => (hold && overview(args) ? new Promise((resolve) => (letOverview = () => resolve(view(args)))) : view(args)),
    };
  });
  await openLarge();
  location.hash = `${AT}?tab=trace`;
  await until(() => shown()?.querySelector(".tf-tl-bar") != null && dialog() === null, "Trace never drew");
  // Answers kept in memory are dropped as the page forgets them past its 32nd.
  forgetRemembered();
  hold = true;
  history.back();
  await until(() => location.hash === AT && letOverview !== null, "the Overview was never read anew");
  letOverview!();
  await until(() => large() !== null, "the large view never came back");
});

test("a read that words the panel's heading anew leaves it large, under the new heading", async () => {
  fakeClock();
  let count = 131;
  await openCut((handlers) => {
    const view = handlers["page_view"]!;
    const counted = (one: ViewBlock): ViewBlock => (one.type === "panel" && one.heading === HEADING && count > 131 ? { ...one, heading: `${HEADING} (${count})` } : one);
    return {
      ...handlers,
      page_view: async (args) => {
        const answer = structuredClone(await view(args)) as SourceView;
        return { ...answer, sections: answer.sections.map((section) => ({ ...section, blocks: section.blocks.map((block) => mapBlocks(block, counted)) })) };
      },
    };
  });
  await openLarge();
  const tree = large();
  count = 132;
  await advanceWatch(2_500);
  await until(() => text(dialog()?.querySelector("h2")) === `${HEADING} (132)`, "the new heading never reached the large view");
  expect(large()).toBe(tree);
});

test("a branch that can't be read says so in the large view, and Try again there reads it", async () => {
  let fails = true;
  await openCut((handlers) => {
    const branch = handlers["page_branch"]!;
    return {
      ...handlers,
      page_branch: (args) => {
        if (fails && Object.values(args).includes(SIBLING)) throw { code: "unreachable", message: "the yard is down", source_id: "a-yard" };
        return branch(args);
      },
    };
  });
  await openLarge();
  fold(large(), SIBLING);
  await until(() => button(large(), "Try again") !== null, "the failure was never said");
  fails = false;
  press(button(large(), "Try again")!);
  await until(() => item(large(), "reefer-89806319") !== null, "the branch never landed");
});

test("the picture's panel still opens the model's dialog", async () => {
  await openPage(AT);
  const flow = () => panels().find((one) => / flow$/.test(text(one.querySelector("h3"))));
  await until(() => flow() !== undefined, "the model's panel never drew");
  press(button(flow()!.querySelector("header"), "Larger")!);
  await until(() => dialog()?.classList.contains("tf-model") === true, "the model's dialog never opened");
});
