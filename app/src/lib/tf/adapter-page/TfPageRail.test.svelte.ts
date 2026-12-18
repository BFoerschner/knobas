// An adapter page's rail (#2971): a press on a source's or a group's row opens its address and toggles its fold.
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { PageRail, RailRow } from "../../ipc/entity";
import type { KeptStorage } from "../kept-value";
import { pickedLine, RailMemory, railTree, type RailAnswer, type RailHere } from "./rail.svelte";
import TfPageRail from "./TfPageRail.svelte";

/** A `localStorage` of its own, which a second memory over it reads as a restart would. */
function storage(): KeptStorage {
  const held = new Map<string, string>();
  return {
    getItem: (key) => held.get(key) ?? null,
    setItem: (key, value) => void held.set(key, value),
    removeItem: (key) => void held.delete(key),
  };
}

function row(key: string, label: string, rows: RailRow[] = [], folded = false): RailRow {
  return { key, label, tone: null, path: key, state: {}, rows, folded, counts: [] };
}

/** Orchestra's rail: a group *Lanes* holding *Reefer*, with a count, and a leaf *Loose* beside it. */
const RAIL: PageRail = {
  rows: [
    { ...row("lanes", "Lanes", [row("reefer", "Reefer")]), counts: [{ tone: "err", count: 3, title: "3 failed in Lanes", path: "lanes", state: { status: ["failed"] } }] },
    row("loose", "Loose"),
  ],
  counts: [],
};

let rail: ReturnType<typeof mount> | null = null;
/** Where the page stands, as the shell sets it from the address a press opened. */
let here = $state<RailHere | null>(null);
let target: HTMLElement;
/** The addresses the presses opened: each click that reached a link and was let through, as the webview would follow it. */
let opened: string[] = [];
const follow = (event: MouseEvent) => {
  const link = (event.target as Element | null)?.closest?.("a[href]");
  if (link !== null && link !== undefined && !event.defaultPrevented) opened.push(link.getAttribute("href") ?? "");
};

beforeEach(() => {
  opened = [];
  here = null;
  window.addEventListener("click", follow);
});

afterEach(() => {
  window.removeEventListener("click", follow);
  if (rail) unmount(rail);
  rail = null;
  target?.remove();
});

/** Mount the rail over `kept`, drawn as the page draws it: the lines shown of the tree, which follows the memory. */
function mountRail(kept: KeptStorage) {
  const memory = new RailMemory("orchestra", () => kept);
  const answers = new Map<string, RailAnswer>([["s1", { rail: RAIL, failed: null }]]);
  const tree = () => railTree("orchestra", [{ id: "s1", name: "Orchestra" }], answers, memory);
  const lines = () => tree()
    .filter((entry) => entry.shown)
    .map((entry) => entry.line);
  target = document.createElement("div");
  document.body.append(target);
  rail = mount(TfPageRail, {
    target,
    props: {
      id: "rail",
      name: "Orchestra",
      get lines() {
        return lines();
      },
      get picked() {
        return pickedLine(tree(), here);
      },
      memory,
      onpick: () => {},
      onmark: () => {}, onkeep: () => {},
    },
  });
  flushSync();
  return memory;
}

/** The labels of the rows drawn. */
function shown(): string[] {
  return [...target.querySelectorAll(".tf-prl-row .tf-prl-nm")].map((name) => name.textContent ?? "");
}

function rowOf(label: string): HTMLElement {
  const name = [...target.querySelectorAll<HTMLElement>(".tf-prl-nm")].find((one) => one.textContent === label);
  if (name === undefined) throw new Error(`no row ${label}`);
  return name.closest<HTMLElement>(".tf-prl-row")!;
}

function nameOf(label: string): HTMLAnchorElement {
  return rowOf(label).querySelector<HTMLAnchorElement>(".tf-prl-nm")!;
}

/** A press of `on`: a plain left click unless `init` says otherwise. */
function press(on: Element, init: MouseEventInit = {}) {
  on.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, button: 0, detail: 1, ...init }));
  flushSync();
}

describe("a press on a row of an adapter page's rail (#2971)", () => {
  it("on a group's name opens it and folds it; a second press unfolds it, and the page stays on the group", () => {
    mountRail(storage());
    expect(shown()).toEqual(["Orchestra", "Lanes", "Reefer", "Loose"]);

    press(nameOf("Lanes"));
    expect(opened).toEqual(["#/orchestra/s1/lanes"]);
    expect(shown()).toEqual(["Orchestra", "Lanes", "Loose"]);
    expect(nameOf("Lanes").getAttribute("aria-expanded")).toBe("false");

    press(nameOf("Lanes"));
    expect(opened).toEqual(["#/orchestra/s1/lanes", "#/orchestra/s1/lanes"]);
    expect(shown()).toEqual(["Orchestra", "Lanes", "Reefer", "Loose"]);
    expect(nameOf("Lanes").getAttribute("aria-expanded")).toBe("true");
  });

  it("that folds the picked group leaves the page on the group, drawn picked", () => {
    mountRail(storage());
    here = { source: "s1", path: "reefer", state: {} };
    flushSync();
    expect(rowOf("Reefer").getAttribute("aria-current")).toBe("true");

    press(nameOf("Lanes"));
    here = { source: "s1", path: "lanes", state: {} };
    flushSync();
    expect(shown()).toEqual(["Orchestra", "Lanes", "Loose"]);
    expect(rowOf("Lanes").getAttribute("aria-current")).toBe("true");

    press(nameOf("Lanes"));
    flushSync();
    expect(shown()).toEqual(["Orchestra", "Lanes", "Reefer", "Loose"]);
    expect(rowOf("Lanes").getAttribute("aria-current"), "the group stays picked, the row under it does not take the pill").toBe("true");
  });

  it("on a source's name opens the source's page and shuts it; a second press opens it again", () => {
    const memory = mountRail(storage());
    press(nameOf("Orchestra"));
    expect(opened).toEqual(["#/orchestra/s1"]);
    expect(shown()).toEqual(["Orchestra"]);
    expect(memory.isShut("s1")).toBe(true);
    expect(nameOf("Orchestra").getAttribute("aria-expanded")).toBe("false");

    press(nameOf("Orchestra"));
    expect(opened).toEqual(["#/orchestra/s1", "#/orchestra/s1"]);
    expect(shown()).toEqual(["Orchestra", "Lanes", "Reefer", "Loose"]);
    expect(memory.isShut("s1")).toBe(false);
  });

  it("on the row's free end, beside its name, opens the address and folds, as on the name", () => {
    mountRail(storage());
    press(rowOf("Lanes"));
    expect(opened).toEqual(["#/orchestra/s1/lanes"]);
    expect(shown()).toEqual(["Orchestra", "Lanes", "Loose"]);
    press(rowOf("Lanes").querySelector(".tf-prl-ub")!);
    expect(opened).toEqual(["#/orchestra/s1/lanes", "#/orchestra/s1/lanes"]);
    expect(shown()).toEqual(["Orchestra", "Lanes", "Reefer", "Loose"]);
  });

  it("on the chevron folds alone and opens nothing", () => {
    mountRail(storage());
    press(rowOf("Lanes").querySelector(".tf-prl-fold")!);
    expect(opened).toEqual([]);
    expect(shown()).toEqual(["Orchestra", "Lanes", "Loose"]);
    press(rowOf("Lanes").querySelector(".tf-prl-fold")!);
    expect(opened).toEqual([]);
    expect(shown()).toEqual(["Orchestra", "Lanes", "Reefer", "Loose"]);
  });

  it("on a count opens the count's address and folds nothing", () => {
    mountRail(storage());
    press(rowOf("Lanes").querySelector("a.tf-ub")!);
    expect(opened).toEqual(["#/orchestra/s1/lanes?status=failed"]);
    expect(shown()).toEqual(["Orchestra", "Lanes", "Reefer", "Loose"]);
  });

  it("on a leaf opens its address only, and its name says no fold", () => {
    mountRail(storage());
    press(nameOf("Loose"));
    expect(opened).toEqual(["#/orchestra/s1/loose"]);
    expect(shown()).toEqual(["Orchestra", "Lanes", "Reefer", "Loose"]);
    expect(nameOf("Loose").hasAttribute("aria-expanded")).toBe(false);
  });

  it("that opens elsewhere (Ctrl, ⌘, ⇧, ⌥) folds nothing", () => {
    mountRail(storage());
    for (const key of ["ctrlKey", "metaKey", "shiftKey", "altKey"] as const) {
      press(nameOf("Lanes"), { [key]: true });
      expect(shown(), key).toEqual(["Orchestra", "Lanes", "Reefer", "Loose"]);
    }
  });

  it("by Enter on the name (a click with no count) does as a press", () => {
    mountRail(storage());
    nameOf("Lanes").focus();
    press(nameOf("Lanes"), { detail: 0 });
    expect(opened).toEqual(["#/orchestra/s1/lanes"]);
    expect(shown()).toEqual(["Orchestra", "Lanes", "Loose"]);
  });

  it("leaves the fold as it was after a restart", () => {
    const kept = storage();
    mountRail(kept);
    press(nameOf("Lanes"));
    press(nameOf("Orchestra"));
    unmount(rail!);
    rail = null;
    target.remove();

    mountRail(kept);
    expect(shown()).toEqual(["Orchestra"]);
    press(nameOf("Orchestra"));
    expect(shown()).toEqual(["Orchestra", "Lanes", "Loose"]);
  });
});
