/**
 * A call tree block (#2982) as a reader meets it: a tree a screen reader hears with its levels, the row `here` marked
 * and no link, a press that opens a row's address or folds, the keys, a branch read when a row is opened and what it
 * says when that fails, and a group of 130 one row until it is opened.
 */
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

function draw(host: BlockHost = hostWith(new TreeKeep())) {
  drawn = mount(TfBlocks, { target, props: { blocks: [BLOCK], host } });
  flushSync();
}

const tree = () => target.querySelector<HTMLElement>("[role=tree]")!;
const items = () => [...tree().querySelectorAll<HTMLElement>("[role=treeitem]")];
const item = (key: string) => tree().querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`)!;
const words = (el: Element) => el.textContent?.replace(/\s+/g, " ").trim() ?? "";
/** The rows as a reader hears them: level, open or folded, and the mark. */
const heard = () =>
  items().map((one) => `${one.getAttribute("aria-level")}${{ true: "-", false: "+" }[one.getAttribute("aria-expanded") ?? ""] ?? " "}${one.dataset["key"]}${one.getAttribute("aria-current") === "page" ? " *" : ""}`);
const press = (el: Element) => el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, button: 0 }));
const key = (el: Element, name: string) => el.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
const settle = async () => {
  for (let n = 0; n < 4; n += 1) {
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
  expect(items().filter((one) => one.tabIndex === 0).map((one) => one.dataset["key"])).toEqual(["reefer-2"]);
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

test("a press on a row goes to its address; a press on the chevron or on the row here folds", () => {
  draw();
  press(item("feeder-1").querySelector(".tf-cchip")!);
  expect(opened).toEqual(["#/page/yard/transfer/feeder-1"]);
  // Anywhere else on the row it goes through the link, as the shell sees a plain press of it.
  press(item("reefer-3"));
  expect(opened).toEqual(["#/page/yard/transfer/feeder-1", "#/page/yard/transfer/reefer-3"]);
  press(item("feeder-1").querySelector(".tf-prl-fold")!);
  flushSync();
  expect(heard()).toEqual(["1-rail-1", "2+feeder-1", "2+feeder-2"]);
  press(item("feeder-1").querySelector(".tf-prl-fold")!);
  flushSync();
  press(item("reefer-2"));
  flushSync();
  expect(heard()).toEqual(["1-rail-1", "2-feeder-1", "3+reefer-2 *", "3+reefer-3", "2+feeder-2"]);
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
  expect(items().filter((one) => one.tabIndex === 0).map((one) => one.dataset["key"])).toEqual(["feeder-2"]);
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
