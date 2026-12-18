/**
 * A call tree block (#2982) as a reader meets it: a tree a screen reader hears with its levels, the row `here` marked
 * and no link, a press that opens a row's address or folds, the keys, a branch read when a row is opened and what it
 * says when that fails, and a group of 130 one row until it is opened.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { CallRow, ViewBlock } from "../../ipc/entity";
import { TreeKeep } from "./call-tree.svelte";
import TfBlocks, { type BlockHost } from "./TfBlocks.svelte";

const chip = (context: string, name: string, path: string | null, count: number | null = null) => ({ context, name, count, path });

/** The fixture's reefer three levels down: rail › feeder › reefer (here) › its boxes, a group of 130 unsent. */
const ROWS: CallRow[] = [
  {
    key: "rail-1",
    chip: chip("Rail lane", "Discharge", "transfer/rail-1"),
    state: { word: "done", tone: "ok" },
    rows: [
      {
        key: "feeder-1",
        chip: chip("Feeder lane", "Load", "transfer/feeder-1"),
        state: { word: "running", tone: "info" },
        rows: [
          {
            key: "reefer-2",
            here: true,
            chip: chip("Reefer lane", "Restow", "transfer/reefer-2"),
            state: { word: "waiting", tone: "warn" },
            quiet: [{ type: "text", text: "noon" }, { type: "duration", seconds: 125, since: null }],
            rows: [{ key: "reefer-2/boxes", chip: chip("Reefer lane", "Weigh box", null, 130), unsent: { count: 130 } }],
          },
          { key: "reefer-3", chip: chip("Reefer lane", "Restow", "transfer/reefer-3"), unsent: { count: 1 } },
        ],
      },
      { key: "feeder-2", chip: chip("Feeder lane", "Load", "transfer/feeder-2"), unsent: { count: 2 } },
    ],
  },
];
const BLOCK = { type: "call_tree", rows: ROWS } as const satisfies ViewBlock;

let target: HTMLElement;
let drawn: ReturnType<typeof mount> | null = null;
/** The keys the block asked to read, in order, and how each is answered. */
let asked: string[] = [];
let answer: (key: string) => Promise<CallRow[] | null>;
/** The addresses the presses opened: each click that reached a link and was let through, as the webview would follow it. */
let opened: string[] = [];
const follow = (event: MouseEvent) => {
  const link = (event.target as Element | null)?.closest?.("a[href]");
  if (link !== null && link !== undefined && !event.defaultPrevented) opened.push(link.getAttribute("href") ?? "");
};

function hostWith(keep: TreeKeep, reads = true): BlockHost {
  return {
    hrefOf: (id) => `#/entity/${id}`,
    hrefOfPath: (path) => `#/page/yard/${path}`,
    place: null,
    viewState: null,
    openRow: null,
    leftRow: () => null,
    act: () => {},
    ...(reads
      ? {
          callTree: {
            keep: () => keep,
            branch: (key: string) => {
              asked.push(key);
              return answer(key);
            },
          },
        }
      : {}),
  };
}

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  asked = [];
  answer = () => Promise.resolve([]);
  opened = [];
  window.addEventListener("click", follow);
});

afterEach(() => {
  window.removeEventListener("click", follow);
  if (drawn !== null) unmount(drawn);
  drawn = null;
  target.remove();
});

function draw(host: BlockHost = hostWith(new TreeKeep()), block: ViewBlock = BLOCK) {
  if (drawn !== null) unmount(drawn);
  drawn = mount(TfBlocks, { target, props: { blocks: [block], host } });
  flushSync();
}

const tree = () => target.querySelector<HTMLElement>("[role=tree]")!;
const items = () => [...tree().querySelectorAll<HTMLElement>("[role=treeitem]")];
const item = (key: string) => tree().querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`)!;
const words = (el: Element) => el.textContent?.replace(/\s+/g, " ").trim() ?? "";
/** The rows as a reader hears them: level, open or folded, and the mark. */
const heard = () =>
  items().map((one) => `${one.getAttribute("aria-level")}${{ true: "-", false: "+" }[one.getAttribute("aria-expanded") ?? ""] ?? " "}${one.dataset["key"]}${one.getAttribute("aria-current") === "page" ? " *" : ""}`);
const tabbableKeys = () => items().filter((one) => one.tabIndex === 0).map((one) => one.dataset["key"]);
const press = (el: Element, init: MouseEventInit = {}) => el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, button: 0, ...init }));
const key = (el: Element, name: string) => el.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
const settle = async (rounds = 4) => {
  for (let n = 0; n < rounds; n += 1) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
};

test("a screen reader hears a tree with levels, the way down to the row here open, the rest folded", () => {
  draw();
  expect(tree().getAttribute("aria-label")).toBe("Call tree");
  expect(heard()).toEqual(["1-rail-1", "2-feeder-1", "3-reefer-2 *", "4+reefer-2/boxes", "3+reefer-3", "2+feeder-2"]);
  expect(item("reefer-2").getAttribute("aria-setsize")).toBe("2");
  expect(item("reefer-2").getAttribute("aria-posinset")).toBe("1");
  // The row here holds the keys at first, and is no link.
  expect(tabbableKeys()).toEqual(["reefer-2"]);
  expect(item("reefer-2").querySelector("a")).toBeNull();
  expect(item("feeder-1").querySelector("a")?.getAttribute("href")).toBe("#/page/yard/transfer/feeder-1");
  // Its state as a table's state cell says it, then its quiet values in the shell's words.
  expect(item("reefer-2").querySelector(".tf-rg")?.getAttribute("aria-label")).toBe("Waiting");
  expect(words(item("reefer-2").querySelector(".tf-ctree-quiet")!)).toBe("noon 2m 05s");
});

test("a group of 130 is one row until it is opened", () => {
  draw();
  expect(words(item("reefer-2/boxes"))).toContain("×130");
  expect(item("reefer-2/boxes").querySelector("a")).toBeNull();
  expect(items()).toHaveLength(6);
});

test("a press on a row's chip opens its address; a press anywhere else on the row folds it (#3026)", () => {
  draw();
  // Chip opens the address and changes no fold.
  press(item("feeder-1").querySelector(".tf-cchip")!);
  flushSync();
  expect(opened).toEqual(["#/page/yard/transfer/feeder-1"]);
  expect(heard()).toEqual(["1-rail-1", "2-feeder-1", "3-reefer-2 *", "4+reefer-2/boxes", "3+reefer-3", "2+feeder-2"]);
  // Empty room, state, chevron and quiet values fold or unfold and open no address.
  press(item("feeder-1"));
  flushSync();
  expect(heard()).toEqual(["1-rail-1", "2+feeder-1", "2+feeder-2"]);
  press(item("feeder-1").querySelector(".tf-rg")!);
  flushSync();
  expect(heard()).toEqual(["1-rail-1", "2-feeder-1", "3-reefer-2 *", "4+reefer-2/boxes", "3+reefer-3", "2+feeder-2"]);
  press(item("feeder-1").querySelector(".tf-prl-fold")!);
  flushSync();
  expect(heard()).toEqual(["1-rail-1", "2+feeder-1", "2+feeder-2"]);
  press(item("feeder-1").querySelector(".tf-prl-fold")!);
  flushSync();
  press(item("reefer-2").querySelector(".tf-ctree-quiet")!);
  flushSync();
  expect(heard()).toEqual(["1-rail-1", "2-feeder-1", "3+reefer-2 *", "3+reefer-3", "2+feeder-2"]);
  // Pressing the rest of a folded unsent row unfolds it and reads its branch without opening its address.
  press(item("reefer-3"));
  flushSync();
  expect(asked).toEqual(["reefer-3"]);
  expect(opened).toEqual(["#/page/yard/transfer/feeder-1"]);
});

test("modified (other than Alt alone) and middle presses fold nothing (#3026, #3038)", () => {
  draw();
  for (const mod of [{ ctrlKey: true }, { metaKey: true }, { shiftKey: true }, { ctrlKey: true, altKey: true }, { button: 1 }]) {
    press(item("feeder-1"), mod);
    flushSync();
    expect(item("feeder-1").getAttribute("aria-expanded"), JSON.stringify(mod)).toBe("true");
  }
  // A modified press on a chip still lets the link through without folding.
  press(item("feeder-1").querySelector(".tf-cchip")!, { metaKey: true });
  flushSync();
  expect(opened).toEqual(["#/page/yard/transfer/feeder-1"]);
  expect(item("feeder-1").getAttribute("aria-expanded")).toBe("true");
});

test("on a row with nothing under it, pressing outside the chip only takes the keys; pressing the chip opens it (#3026)", () => {
  const leafBlock: ViewBlock = {
    type: "call_tree",
    rows: [
      { key: "lost", line: "What started it is no longer in the yard" },
      {
        key: "top",
        here: true,
        chip: chip("Rail lane", "Discharge", "transfer/top"),
        rows: [{ key: "leaf", chip: chip("Feeder lane", "Load", "transfer/leaf"), state: { word: "done", tone: "ok" } }],
      },
    ],
  };
  draw(hostWith(new TreeKeep()), leafBlock);
  expect(tabbableKeys()).toEqual(["top"]);
  press(item("leaf"));
  flushSync();
  expect(opened).toEqual([]);
  expect(tabbableKeys()).toEqual(["leaf"]);
  press(item("lost"));
  flushSync();
  expect(opened).toEqual([]);
  expect(tabbableKeys()).toEqual(["lost"]);
  press(item("leaf").querySelector(".tf-cchip")!);
  flushSync();
  expect(opened).toEqual(["#/page/yard/transfer/leaf"]);
});

test("cursor says link over a chip link, fold over the rest of an expandable row, and default on a leaf (#3026)", () => {
  const css = readFileSync(resolve("src/lib/tf/css/blocks.css"), "utf8");
  expect(css).toMatch(/\.tf-ctree\s+\.tf-tr\s*\{[^}]*cursor:\s*default;/);
  expect(css).toMatch(/\.tf-ctree\s+\.tf-ctree-row\[aria-expanded\]\s*\{[^}]*cursor:\s*pointer;/);
  expect(css).toMatch(/\.tf-ctree-go\s*\{[^}]*cursor:\s*pointer;/);
});

test("the keys walk the rows, fold and open them, and Enter goes to the row", async () => {
  draw();
  const here = item("reefer-2");
  here.focus();
  key(here, "ArrowUp");
  await settle();
  expect(document.activeElement).toBe(item("feeder-1"));
  key(item("feeder-1"), "ArrowLeft");
  flushSync();
  expect(heard()).toEqual(["1-rail-1", "2+feeder-1", "2+feeder-2"]);
  key(item("feeder-1"), "ArrowRight");
  flushSync();
  expect(heard()).toContain("3-reefer-2 *");
  key(item("feeder-1"), "End");
  await settle();
  expect(document.activeElement).toBe(item("feeder-2"));
  expect(tabbableKeys()).toEqual(["feeder-2"]);
  key(item("feeder-2"), "Enter");
  expect(opened).toEqual(["#/page/yard/transfer/feeder-2"]);
});

test("the keys are the tree's only: J and K go on to the page", () => {
  draw();
  const j = new KeyboardEvent("keydown", { key: "j", bubbles: true, cancelable: true });
  item("reefer-2").dispatchEvent(j);
  expect(j.defaultPrevented).toBe(false);
});

test("opening a row whose children were not sent reads them, says so while it reads, and draws them", async () => {
  let land: (rows: CallRow[]) => void = () => {};
  answer = () => new Promise((resolve) => (land = resolve));
  draw();
  press(item("reefer-2/boxes").querySelector(".tf-prl-fold")!);
  flushSync();
  expect(asked).toEqual(["reefer-2/boxes"]);
  expect(words(tree())).toContain("Reading its 130 children…");
  land(Array.from({ length: 130 }, (_, n) => ({ key: `box-${n + 1}`, chip: chip("Reefer lane", "Weigh box", null), state: { word: "done", tone: "ok" } })));
  await settle();
  expect(items().filter((one) => one.dataset["key"]?.startsWith("box-"))).toHaveLength(130);
  expect(item("box-1").getAttribute("aria-level")).toBe("5");
});

test("a branch read that fails says why, and Try again reads it again", async () => {
  answer = () => Promise.reject(new Error("the yard did not answer"));
  draw();
  press(item("feeder-2").querySelector(".tf-prl-fold")!);
  await settle();
  expect(words(tree())).toContain("Could not read them: the yard did not answer");
  answer = () => Promise.resolve([{ key: "reefer-9", chip: chip("Reefer lane", "Restow", "transfer/reefer-9") }]);
  const again = [...tree().querySelectorAll("button")].find((button) => words(button) === "Try again")!;
  press(again);
  await settle();
  expect(asked).toEqual(["feeder-2", "feeder-2"]);
  expect(heard()).toContain("3 reefer-9");
});

test("folded and opened again, a branch is read again", async () => {
  answer = () => Promise.resolve([{ key: "reefer-9", chip: chip("Reefer lane", "Restow", "transfer/reefer-9") }]);
  draw();
  const fold = () => press(item("feeder-2").querySelector(".tf-prl-fold")!);
  fold();
  await settle();
  fold();
  flushSync();
  fold();
  await settle();
  expect(asked).toEqual(["feeder-2", "feeder-2"]);
});

test("on an item's detail, which stands on no page, a row opens nothing and an unsent one says it can't be read here", () => {
  draw({ ...hostWith(new TreeKeep(), false), hrefOfPath: () => null });
  expect(tree().querySelectorAll("a")).toHaveLength(0);
  press(item("feeder-2"));
  flushSync();
  expect(words(tree())).toContain("Its 2 children can't be read here.");
});

test("after moving to a row above, only the new row is marked here and the old one is a link again (#3028)", () => {
  const keep = new TreeKeep();
  const host = hostWith(keep);
  const deep: ViewBlock = {
    type: "call_tree",
    rows: [
      {
        key: "top",
        chip: chip("Rail lane", "Discharge", "transfer/top"),
        rows: [
          {
            key: "child",
            chip: chip("Feeder lane", "Load", "transfer/child"),
            rows: [{ key: "grandchild", here: true, chip: chip("Reefer lane", "Restow", "transfer/grandchild") }],
          },
        ],
      },
    ],
  };
  const above: ViewBlock = {
    type: "call_tree",
    rows: [
      {
        key: "top",
        here: true,
        chip: chip("Rail lane", "Discharge", "transfer/top"),
        rows: [{ key: "child", chip: chip("Feeder lane", "Load", "transfer/child"), unsent: { count: 1 } }],
      },
    ],
  };
  draw(host, deep);
  expect(heard()).toEqual(["1-top", "2-child", "3 grandchild *"]);
  draw(host, above);
  expect(heard()).toEqual(["1-top *", "2-child", "3 grandchild"]);
  expect(item("top").querySelector("a")).toBeNull();
  expect(item("grandchild").querySelector("a")?.getAttribute("href")).toBe("#/page/yard/transfer/grandchild");
});

test("pressing the chip of a row held folded leaves it folded when its page draws (#3026)", () => {
  const keep = new TreeKeep();
  const host = hostWith(keep);
  draw(host);
  // Fold feeder-1, then press its chip and draw its page's tree over the same TreeKeep.
  press(item("feeder-1"));
  flushSync();
  expect(heard()).toEqual(["1-rail-1", "2+feeder-1", "2+feeder-2"]);
  press(item("feeder-1").querySelector(".tf-cchip")!);
  expect(opened).toEqual(["#/page/yard/transfer/feeder-1"]);
  const onFeeder: ViewBlock = {
    type: "call_tree",
    rows: [
      {
        key: "rail-1",
        chip: chip("Rail lane", "Discharge", "transfer/rail-1"),
        rows: [
          {
            key: "feeder-1",
            here: true,
            chip: chip("Feeder lane", "Load", "transfer/feeder-1"),
            rows: [
              { key: "reefer-2", chip: chip("Reefer lane", "Restow", "transfer/reefer-2"), unsent: { count: 1 } },
              { key: "reefer-3", chip: chip("Reefer lane", "Restow", "transfer/reefer-3"), unsent: { count: 1 } },
            ],
          },
          { key: "feeder-2", chip: chip("Feeder lane", "Load", "transfer/feeder-2"), unsent: { count: 2 } },
        ],
      },
    ],
  };
  draw(host, onFeeder);
  expect(heard()).toEqual(["1-rail-1", "2+feeder-1 *", "2+feeder-2"]);
});

test("a press that leaves keeps the tree anchored in its scroller across both the mirror draw and the source answer (#3035)", async () => {
  target.className = "tf-scroller";
  target.scrollTop = 100;
  let treeTop = 300;
  target.getBoundingClientRect = () => ({ top: 0, bottom: 800, left: 0, right: 800, width: 800, height: 800, x: 0, y: 0, toJSON: () => ({}) });

  const fromA = JSON.stringify(["yard", { page: "yard", path: "transfer/reefer-2", state: {} }]);
  const toB = JSON.stringify(["yard", { page: "yard", path: "transfer/feeder-1", state: {} }]);
  const keep = new TreeKeep();
  const state = $state({ drawn: fromA as string | null, synced: false });
  const host: BlockHost = { ...hostWith(keep), drawn: () => state.drawn, synced: () => state.synced };
  draw(host);
  tree().getBoundingClientRect = () => ({ top: treeTop, bottom: treeTop + 200, left: 0, right: 400, width: 400, height: 200, x: 0, y: treeTop, toJSON: () => ({}) });

  // Clicking the chip records anchor at 300 from A to feeder-1.
  press(item("feeder-1").querySelector(".tf-cchip")!);
  expect(keep.anchor).toEqual({ top: 300, from: fromA, to: "transfer/feeder-1" });

  // Stage 1: mark moves immediately while A is still drawn -> anchor is kept and scroll is untouched.
  keep.mark("transfer/feeder-1");
  flushSync();
  await settle();
  expect(target.scrollTop).toBe(100);
  expect(keep.anchor).toEqual({ top: 300, from: fromA, to: "transfer/feeder-1" });

  // Stage 2: mirror draw for B lands and shifts the tree down by 120 px -> scroller adjusts by +120 and keeps anchor for the source answer.
  treeTop = 420;
  state.drawn = toB;
  state.synced = true;
  flushSync();
  await settle();
  expect(target.scrollTop).toBe(220);
  expect(keep.anchor).toEqual({ top: 300, from: fromA, to: "transfer/feeder-1" });

  // Folding a row while waiting on the mirror draw does not yank the scroller back to anchor.
  target.scrollTop = 150;
  treeTop = 370;
  press(item("feeder-1"));
  flushSync();
  await settle();
  expect(target.scrollTop).toBe(150);

  // Stage 3: source answer for B lands and shifts the tree to 260 (-40 from 300) -> scroller adjusts by -40 and clears anchor.
  treeTop = 260;
  state.synced = false;
  flushSync();
  await settle();
  expect(target.scrollTop).toBe(110);
  expect(keep.anchor).toBeNull();
});

test("Alt+click folds an open row and all below it, and on a chip opens no address (#3038)", () => {
  const keep = new TreeKeep();
  draw(hostWith(keep));
  expect(heard()).toEqual(["1-rail-1", "2-feeder-1", "3-reefer-2 *", "4+reefer-2/boxes", "3+reefer-3", "2+feeder-2"]);

  // Alt+click on feeder-1's chip folds feeder-1 and reefer-2 under it without opening feeder-1's link.
  press(item("feeder-1").querySelector(".tf-cchip")!, { altKey: true });
  flushSync();
  expect(opened).toEqual([]);
  expect(heard()).toEqual(["1-rail-1", "2+feeder-1", "2+feeder-2"]);

  // Plain-clicking feeder-1 back open shows reefer-2 was folded too.
  press(item("feeder-1"));
  flushSync();
  expect(heard()).toEqual(["1-rail-1", "2-feeder-1", "3+reefer-2 *", "3+reefer-3", "2+feeder-2"]);
});

test("Alt+click on a folded row opens its whole subtree, reading unsent branches once and keeping folds under watch (#3038)", async () => {
  let landBoxes: (rows: CallRow[]) => void = () => {};
  answer = (key) => {
    if (key === "reefer-2/boxes") return new Promise((resolve) => (landBoxes = resolve));
    if (key === "reefer-3") return Promise.resolve([{ key: "reefer-3/box-1", chip: chip("Reefer lane", "Weigh box", null) }]);
    return Promise.resolve([]);
  };
  const keep = new TreeKeep();
  const host = hostWith(keep);
  draw(host);
  // Fold feeder-1 subtree first.
  press(item("feeder-1"), { altKey: true });
  flushSync();
  expect(heard()).toEqual(["1-rail-1", "2+feeder-1", "2+feeder-2"]);

  // Alt+click feeder-1 again: opens feeder-1, reefer-2, reefer-3 (BFS depth 1), then reefer-2/boxes (depth 2, reading).
  press(item("feeder-1").querySelector(".tf-cchip")!, { altKey: true });
  await settle();
  expect(opened).toEqual([]);
  expect(words(tree())).toContain("Reading its 130 children…");
  landBoxes([{ key: "box-1", chip: chip("Reefer lane", "Weigh box", null) }]);
  await settle();
  expect(asked).toEqual(["reefer-3", "reefer-2/boxes"]);
  expect(heard()).toEqual(["1-rail-1", "2-feeder-1", "3-reefer-2 *", "4-reefer-2/boxes", "5 box-1", "3-reefer-3", "4 reefer-3/box-1", "2+feeder-2"]);

  // Watch redraw preserves what Alt+click opened.
  draw(host, { type: "call_tree", rows: structuredClone(ROWS) });
  expect(heard()).toEqual(["1-rail-1", "2-feeder-1", "3-reefer-2 *", "4-reefer-2/boxes", "5 box-1", "3-reefer-3", "4 reefer-3/box-1", "2+feeder-2"]);

  // Alt+click fold then Alt+click open does not re-read branches already read.
  press(item("feeder-1"), { altKey: true });
  flushSync();
  press(item("feeder-1"), { altKey: true });
  await settle();
  expect(asked).toEqual(["reefer-3", "reefer-2/boxes"]);
  expect(heard()).toEqual(["1-rail-1", "2-feeder-1", "3-reefer-2 *", "4-reefer-2/boxes", "5 box-1", "3-reefer-3", "4 reefer-3/box-1", "2+feeder-2"]);
});

test("Alt+click respects LAZY_FETCH_CAP and leaves rows past the cap folded, and shows Try again on failure (#3038)", async () => {
  const many: ViewBlock = {
    type: "call_tree",
    rows: [
      {
        key: "top",
        here: true,
        chip: chip("Rail lane", "Discharge", "transfer/top"),
        rows: Array.from({ length: 10 }, (_, n) => ({
          key: `child-${n + 1}`,
          chip: chip("Feeder lane", "Load", `transfer/child-${n + 1}`),
          unsent: { count: 1 },
        })),
      },
    ],
  };
  answer = (key) => (key === "child-2" ? Promise.reject(new Error("boom")) : Promise.resolve([{ key: `${key}/leaf`, chip: chip("Reefer lane", "Restow", null) }]));
  const keep = new TreeKeep();
  draw(hostWith(keep), many);
  // Fold top first so Alt+click opens it and its children.
  press(item("top"));
  flushSync();
  press(item("top"), { altKey: true });
  await settle(16);
  expect(asked).toHaveLength(8);
  // First 8 children opened (child-2 shows Try again); 9 and 10 stayed folded.
  expect(item("child-1").getAttribute("aria-expanded")).toBe("true");
  expect(item("child-2").getAttribute("aria-expanded")).toBe("true");
  expect(words(tree())).toContain("Could not read them: boom");
  expect(item("child-8").getAttribute("aria-expanded")).toBe("true");
  expect(item("child-9").getAttribute("aria-expanded")).toBe("false");
  expect(item("child-10").getAttribute("aria-expanded")).toBe("false");
});

test("Alt+click respects TREE_EXPAND_CAP and leaves expandable rows past 500 folded (#3038)", async () => {
  const wide: ViewBlock = {
    type: "call_tree",
    rows: [
      {
        key: "root",
        here: true,
        chip: chip("Rail lane", "Discharge", "transfer/root"),
        rows: Array.from({ length: 505 }, (_, n) => ({
          key: `branch-${n + 1}`,
          chip: chip("Feeder lane", "Load", null),
          rows: [{ key: `leaf-${n + 1}`, chip: chip("Reefer lane", "Restow", null) }],
        })),
      },
    ],
  };
  const keep = new TreeKeep();
  draw(hostWith(keep), wide);
  press(item("root"));
  flushSync();
  press(item("root"), { altKey: true });
  await settle();
  // root + 499 branches = 500 opened; branch-500..505 stay folded.
  expect(item("branch-499").getAttribute("aria-expanded")).toBe("true");
  expect(item("branch-500").getAttribute("aria-expanded")).toBe("false");
  expect(item("branch-505").getAttribute("aria-expanded")).toBe("false");
});

test("Alt+click on a leaf or line row only takes the keys and opens no address (#3038)", () => {
  const leafBlock: ViewBlock = {
    type: "call_tree",
    rows: [
      { key: "lost", line: "What started it is no longer in the yard" },
      {
        key: "top",
        here: true,
        chip: chip("Rail lane", "Discharge", "transfer/top"),
        rows: [{ key: "leaf", chip: chip("Feeder lane", "Load", "transfer/leaf"), state: { word: "done", tone: "ok" } }],
      },
    ],
  };
  draw(hostWith(new TreeKeep()), leafBlock);
  press(item("leaf").querySelector(".tf-cchip")!, { altKey: true });
  flushSync();
  expect(opened).toEqual([]);
  expect(tabbableKeys()).toEqual(["leaf"]);
  press(item("lost"), { altKey: true });
  flushSync();
  expect(tabbableKeys()).toEqual(["lost"]);
});

test("a row with below draws the unified state glyph in the mark's one colour (tick for ok, corner dot for non-ok, dot when stateless) and updates in place under the watch (#3039, #3041, #3044)", () => {
  const keep = new TreeKeep();
  const host = hostWith(keep);
  const withBelow = (below: CallRow["below"]): ViewBlock => ({
    type: "call_tree",
    rows: [
      {
        key: "rail-1",
        here: true,
        chip: chip("Rail lane", "Discharge", "transfer/rail-1"),
        state: { word: "done", tone: "ok" },
        ...(below !== undefined ? { below } : {}),
        rows: [
          {
            key: "feeder-1",
            chip: chip("Feeder lane", "Load", "transfer/feeder-1"),
            state: { word: "done", tone: "ok" },
            ...(below !== undefined ? { below } : {}),
            unsent: { count: 2 },
          },
          {
            key: "feeder-paused",
            chip: chip("Feeder lane", "Load", "transfer/feeder-paused"),
            state: { word: "paused", tone: "muted" },
            ...(below !== undefined ? { below } : {}),
          },
          {
            key: "group-1",
            chip: chip("Reefer lane", "Weigh box", null, 130),
            ...(below !== undefined ? { below } : {}),
            unsent: { count: 130 },
          },
          {
            key: "feeder-2",
            chip: chip("Feeder lane", "Load", "transfer/feeder-2"),
            state: { word: "done", tone: "ok" },
          },
        ],
      },
    ],
  });
  draw(host, withBelow({ word: "1 aborted under it", tone: "err" }));
  // Drawn on open row (rail-1) and folded unsent row (feeder-1) as a tick in the mark's colour, not red, with no separate dot.
  for (const k of ["rail-1", "feeder-1"]) {
    const rowEl = item(k);
    const glyph = rowEl.querySelector<SVGSVGElement>(".tf-rg")!;
    expect(glyph).not.toBeNull();
    expect([...glyph.classList]).toEqual(["tf-rg", "tf-rg-below"]);
    expect(glyph.querySelector(".tf-rg-line")).not.toBeNull();
    expect(glyph.querySelector(".tf-rg-x")).toBeNull();
    expect(glyph.querySelector(".tf-rg-below")).toBeNull();
    expect(glyph.getAttribute("aria-label")).toBe("Done, 1 aborted under it");
    expect(glyph.querySelector("title")?.textContent).toBe("Done, 1 aborted under it");
    expect(rowEl.querySelector(".tf-ctree-below")).toBeNull();
  }
  // Non-ok row (paused) keeps its own muted glyph and adds the corner dot in the mark's colour.
  const pausedGlyph = item("feeder-paused").querySelector<SVGSVGElement>(".tf-rg")!;
  expect(pausedGlyph.classList.contains("tf-rg-muted")).toBe(true);
  expect([...pausedGlyph.querySelector(".tf-rg-below")!.classList]).toEqual(["tf-rg-below"]);
  expect(pausedGlyph.getAttribute("aria-label")).toBe("Paused, 1 aborted under it");
  expect(pausedGlyph.querySelector("title")?.textContent).toBe("Paused, 1 aborted under it");

  // Stateless group row falls back to the standalone dot, in the mark's colour too.
  const groupMark = item("group-1").querySelector(".tf-ctree-below")!;
  expect(groupMark).not.toBeNull();
  expect([...groupMark.classList]).toEqual(["tf-dot", "tf-below", "tf-ctree-below"]);
  expect(groupMark.getAttribute("title")).toBe("1 aborted under it");
  expect(groupMark.getAttribute("aria-label")).toBe("1 aborted under it");

  // Plain ok row without below stays green with no below mark.
  const okGlyph = item("feeder-2").querySelector<SVGSVGElement>(".tf-rg")!;
  expect(okGlyph.classList.contains("tf-rg-ok")).toBe(true);
  expect(okGlyph.getAttribute("aria-label")).toBe("Done");
  expect(item("feeder-2").querySelector(".tf-ctree-below")).toBeNull();

  // Under the watch, redrawn in place without changing folds.
  draw(host, withBelow({ word: "waiting for recovery under it", tone: "warn" }));
  const updated = item("rail-1").querySelector<SVGSVGElement>(".tf-rg")!;
  expect([...updated.classList]).toEqual(["tf-rg", "tf-rg-below"]);
  expect(updated.querySelector(".tf-rg-line")).not.toBeNull();
  expect(updated.getAttribute("aria-label")).toBe("Done, waiting for recovery under it");
  expect(updated.querySelector("title")?.textContent).toBe("Done, waiting for recovery under it");
  expect(item("rail-1").getAttribute("aria-expanded")).toBe("true");
  expect(item("feeder-1").getAttribute("aria-expanded")).toBe("false");

  // Once cleared under the watch, the tick returns to ok in place.
  draw(host, withBelow(undefined));
  const cleared = item("rail-1").querySelector<SVGSVGElement>(".tf-rg")!;
  expect(cleared.classList.contains("tf-rg-ok")).toBe(true);
  expect(cleared.getAttribute("aria-label")).toBe("Done");
  expect(item("group-1").querySelector(".tf-ctree-below")).toBeNull();
});

test("a row says a length to the millisecond in a table cell's words, and one that runs the whole seconds it has reached (#3014)", () => {
  const since = new Date(Date.now() - 2_900).toISOString();
  const row = (name: string, quiet: CallRow["quiet"]): CallRow => ({ key: name, chip: chip("Orders", name, null), quiet: quiet! });
  draw(undefined, {
    type: "call_tree",
    rows: [{ ...row("create", [{ type: "length", ms: 842 }]), here: true, rows: [row("ship", [{ type: "length", ms: 1_260 }]), row("pack", [{ type: "length", ms: 2_500, since }])] }],
  });
  expect(items().map((one) => words(one.querySelector(".tf-ctree-quiet")!))).toEqual(["842 ms", "1.26 s", "2 s"]);
});

test("a row's start is said in the zone its view names, the reader's clock in its title (#3002)", () => {
  const block: ViewBlock = { type: "call_tree", rows: [{ key: "a", chip: chip("Orders", "create", null), here: true, quiet: [{ type: "instant", at: "2026-12-16T11:30:00Z" }] }] };
  draw({ ...hostWith(new TreeKeep()), zone: () => "UTC" }, block);
  const time = tree().querySelector("time")!;
  expect([words(time), time.title]).toEqual(["11:30", "today 11:30 UTC · today 12:30 here"]);
  draw(undefined, block);
  expect([words(tree().querySelector("time")!), tree().querySelector("time")!.title]).toEqual(["12:30", "today 12:30"]);
});
