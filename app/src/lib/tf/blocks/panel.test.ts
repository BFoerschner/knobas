/** What the shell adds to a panel (#3017): which panel is which in a view, what may be cut in one, and whether it is. */
import { afterEach, beforeEach, expect, test } from "vitest";

import type { ViewBlock } from "../../ipc/entity";
import { cutIn, mayBeHeld, panelKeys } from "./panel";

type Panel = Extract<ViewBlock, { type: "panel" }>;
const TREE: ViewBlock = { type: "call_tree", rows: [] };
const TEXT: ViewBlock = { type: "text", text: "a text", markdown: false };
const panel = (heading: string, block: ViewBlock = TEXT): Panel => ({ type: "panel", heading, block });

test("a panel's key is its heading, and one of the same heading says which it is, whatever stands between them", () => {
  const [calls, log, again] = [panel("Calls"), panel("Log"), panel("Calls")];
  const keys = panelKeys([calls, log, again]);
  expect(keys.get(calls)).toBe("Calls");
  expect(keys.get(log)).toBe("Log");
  expect(new Set(keys.values()).size, "each its own").toBe(3);
  // A read that brings a panel between them moves no key.
  const next = [panel("Calls"), panel("New"), panel("Log"), panel("Calls")];
  expect(panelKeys(next).get(next[3]!)).toBe(keys.get(again));
});

test("a call tree may be held at a height, alone or in a panel's stack, and no other block", () => {
  expect(mayBeHeld(TREE)).toBe(true);
  expect(mayBeHeld({ type: "stack", blocks: [TEXT, TREE] })).toBe(true);
  expect(mayBeHeld({ type: "stack", blocks: [TEXT, TEXT] })).toBe(false);
  // Deeper, a stack is no content of the panel's own (#3014), and what it holds is not measured.
  expect(mayBeHeld({ type: "stack", blocks: [{ type: "stack", blocks: [TREE] }] })).toBe(false);
  expect(mayBeHeld(TEXT)).toBe(false);
});

/** Each box's own observers, told by hand: jsdom lays nothing out. */
let sized: (() => void)[] = [];
let box: HTMLElement;
beforeEach(() => {
  sized = [];
  globalThis.ResizeObserver = class {
    constructor(said: ResizeObserverCallback) {
      sized.push(() => said([], this as unknown as ResizeObserver));
    }
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
  } as unknown as typeof ResizeObserver;
  box = document.createElement("div");
  document.body.append(box);
});
afterEach(() => {
  box.remove();
  Reflect.deleteProperty(globalThis, "ResizeObserver");
});
/** A block's element `holds` px high with `rows` px in it, scrolling inside where `scrolls`. */
function element(rows: number, holds: number, scrolls = true): HTMLElement {
  const one = document.createElement("div");
  one.style.overflowY = scrolls ? "auto" : "visible";
  Object.defineProperty(one, "scrollHeight", { value: rows, configurable: true });
  Object.defineProperty(one, "clientHeight", { value: holds });
  return one;
}

test("a block is cut where it scrolls inside its own box, and one that only runs on is not", async () => {
  const heard: (HTMLElement | null)[] = [];
  const long = element(900, 560, false);
  box.append(long);
  const stop = cutIn((cut) => heard.push(cut))(box) as () => void;
  sized[0]!();
  expect(heard).toEqual([null]);

  // The block is drawn anew, held at a height now.
  const held = element(900, 560);
  long.replaceWith(held);
  await Promise.resolve();
  sized[0]!();
  expect(heard.at(-1)).toBe(held);
  // A row gone from it, and it fits: told with no change of its box's size.
  Object.defineProperty(held, "scrollHeight", { value: 560 });
  held.append(document.createElement("i"));
  await Promise.resolve();
  expect(heard.at(-1)).toBeNull();
  stop();
});

test("in a panel's stack the block that is cut is the one named, and a box whose block is drawn elsewhere says nothing", async () => {
  const heard: (HTMLElement | null)[] = [];
  const tree = element(900, 560);
  for (const one of [element(40, 40, false), tree]) {
    const part = document.createElement("div");
    part.className = "tf-bpanel-box tf-bpanel-part";
    part.append(one);
    box.append(part);
  }
  const stop = cutIn((cut) => heard.push(cut))(box) as () => void;
  sized[0]!();
  expect(heard).toEqual([tree]);
  box.replaceChildren();
  await Promise.resolve();
  sized[0]!();
  expect(heard).toEqual([tree]);
  stop();
});
