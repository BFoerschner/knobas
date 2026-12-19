/**
 * A viewer's room (#3005): from its top to its scroller's bottom edge, and kept so when what stands above it changes.
 *
 * jsdom lays nothing out, so a small stand-in does: a block is as tall as its `data-h`, or as its children together, and
 * stands under the blocks before it. Its `ResizeObserver` answers, as a browser's does, for an observed box whose height
 * is no longer the one it last said.
 */
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { fitRoom, ROOM_FLOOR } from "./frame-room";

const GAP = 14;

const heightOf = (el: Element): number => {
  if ((el as HTMLElement).hidden) return 0;
  const own = (el as HTMLElement).dataset["h"];
  return own !== undefined ? Number(own) : [...el.children].reduce((sum, child) => sum + heightOf(child), 0);
};
const shown = (el: Element): boolean => el.closest("[hidden]") === null;
/** Where `el` stands in the window: under what comes before it, in its parent, less what the pane has scrolled. */
const topOf = (el: Element): number => {
  if (el === pane) return PANE_TOP;
  let top = el.parentElement === pane ? PANE_TOP - pane.scrollTop : topOf(el.parentElement!);
  for (let before = el.previousElementSibling; before !== null; before = before.previousElementSibling) top += heightOf(before);
  return top;
};

/** What an observer is told of `el`: nothing but 0 for one drawn without a box of its own, whatever it holds. */
const sizeOf = (el: Element): number => (getComputedStyle(el).display === "contents" ? 0 : heightOf(el));

/** Every observer alive, with the height each box was last said to have. */
let observers: { seen: Map<Element, number>; tell: () => void }[] = [];
class Boxes implements ResizeObserver {
  #own = { seen: new Map<Element, number>(), tell: () => this.#tell([], this) };
  #tell: ResizeObserverCallback;
  constructor(tell: ResizeObserverCallback) {
    this.#tell = tell;
    observers.push(this.#own);
  }
  observe(el: Element) {
    if (!this.#own.seen.has(el)) this.#own.seen.set(el, sizeOf(el));
  }
  unobserve(el: Element) {
    this.#own.seen.delete(el);
  }
  disconnect() {
    this.#own.seen.clear();
  }
}
/** A frame: child lists that changed are told, then every observer of a box that changed its height. */
async function frame() {
  await Promise.resolve();
  for (const o of observers) {
    const changed = [...o.seen].filter(([el, was]) => sizeOf(el) !== was);
    for (const [el] of changed) o.seen.set(el, sizeOf(el));
    if (changed.length > 0) o.tell();
  }
}

const PANE_TOP = 50;
let pane: HTMLElement;
let head: HTMLElement;
let box: HTMLElement;
let stop: (() => void) | void;

const block = (h: number): HTMLElement => {
  const el = document.createElement("div");
  el.dataset["h"] = String(h);
  return el;
};
const room = () => box.style.getPropertyValue("--tf-room");
/** The box's bottom edge in the window, with the room it was given. */
const bottom = () => topOf(box) + Number.parseInt(room(), 10);

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", Boxes);
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    return shown(this) ? new DOMRect(0, topOf(this), 900, heightOf(this)) : new DOMRect();
  });
  vi.spyOn(Element.prototype, "getClientRects").mockImplementation(function (this: Element) {
    return (shown(this) ? [this.getBoundingClientRect()] : []) as unknown as DOMRectList;
  });
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(function (this: Element) {
    return heightOf(this);
  });
  // The page: a pane of 800 px that scrolls, a head of 200 in it, and a card whose own header of 40 is over the box.
  pane = block(800);
  pane.style.overflowY = "auto";
  const page = document.createElement("div");
  const card = document.createElement("article");
  head = block(200);
  box = block(300);
  card.append(block(40), box);
  page.append(head, card);
  pane.append(page);
  document.body.append(pane);
});
afterEach(() => {
  stop?.();
  pane.remove();
  observers = [];
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

test("a box takes the room from its top to its pane's bottom edge", () => {
  stop = fitRoom()(box);
  expect(room()).toBe("546px"); // 800 - 200 - 40, less the gap
});

test("a head that grows or shrinks by 40 px after the box drew moves its bottom edge back, with no window resize", async () => {
  stop = fitRoom()(box);
  const at = bottom();
  expect(at).toBe(PANE_TOP + 800 - GAP);

  head.dataset["h"] = "240";
  await frame();
  expect(bottom()).toBe(at);

  head.dataset["h"] = "160";
  await frame();
  expect(bottom()).toBe(at);
});

test("a banner that comes above the box, or goes, changes its room", async () => {
  stop = fitRoom()(box);
  const at = bottom();
  const banner = block(32);
  head.after(banner);
  await frame();
  expect(bottom()).toBe(at);

  // The banner is watched from then on.
  banner.dataset["h"] = "64";
  await frame();
  expect(bottom()).toBe(at);

  banner.remove();
  await frame();
  expect(room()).toBe("546px");
});

test("a block drawn without a box of its own is watched by what it holds", async () => {
  // An adapter page's blocks are `display: contents` (`.tf-blk`): they have no size to watch.
  const block1 = document.createElement("section");
  block1.style.display = "contents";
  const facts = block(60);
  block1.append(facts);
  head.after(block1);
  stop = fitRoom()(box);
  const at = bottom();
  facts.dataset["h"] = "100";
  await frame();
  expect(bottom()).toBe(at);
  block1.append(block(20));
  await frame();
  expect(bottom()).toBe(at);
});

test("a pane that grows gives its room to the box", async () => {
  stop = fitRoom()(box);
  pane.dataset["h"] = "1100";
  await frame();
  expect(room()).toBe("846px");
});

test("a scrolled page gives the same room, and a scroll asks for none", () => {
  pane.scrollTop = 120;
  stop = fitRoom()(box);
  expect(room()).toBe("546px");
  const asked = vi.mocked(Element.prototype.getBoundingClientRect).mock.calls.length;
  pane.scrollTop = 300;
  pane.dispatchEvent(new Event("scroll"));
  expect(vi.mocked(Element.prototype.getBoundingClientRect).mock.calls.length).toBe(asked);
});

test("a box kept on a hidden page holds its room, and takes what it has when the page is back", async () => {
  stop = fitRoom()(box);
  const page = pane.firstElementChild as HTMLElement;
  page.hidden = true;
  head.hidden = true;
  await frame();
  expect(room()).toBe("546px");

  page.hidden = false;
  head.hidden = false;
  head.dataset["h"] = "230";
  await frame();
  expect(room()).toBe("516px");
});

test("a pane as tall as what it holds gives the room up to its most, not what the box takes now", () => {
  pane.dataset["h"] = "540"; // the 240 above the box and the 300 it starts with
  pane.style.maxHeight = "700px";
  stop = fitRoom()(box);
  expect(room()).toBe("446px");
});

test("a box that starts low takes the least room, and the pane scrolls", () => {
  head.dataset["h"] = "700";
  stop = fitRoom()(box);
  expect(room()).toBe(`${ROOM_FLOOR}px`);
});

test("the room is said to who asks, once for each that differs", async () => {
  const said: number[] = [];
  stop = fitRoom((px) => said.push(px))(box);
  head.dataset["h"] = "240";
  await frame();
  await frame();
  expect(said).toEqual([546, 506]);
});
