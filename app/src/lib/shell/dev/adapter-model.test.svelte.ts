/**
 * The picture as a dialog over the fake (spec #2939, #2949): every tab of a transfer holds its flow's picture marked
 * `dialog`, *Model*, which is drawn nowhere on the page and opens from the head's button or `M`. The ring stands on the
 * step the address is on, a press picks a mark and shows its pane, `J` and `K` walk the marks, *Go to this step* and
 * `Enter` open the picked one keeping the tab, and `Esc` changes nothing.
 */
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { SourceView } from "../../ipc/entity";
import { STOPPED_COUNT } from "./fake/views/adapter-page";
import { dialog, head, key, keyOn, openPage, press, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

// jsdom makes no blob URLs: each is named for its blob's type.
beforeEach(() => {
  let n = 0;
  URL.createObjectURL = vi.fn((blob: Blob) => `blob:${++n}:${blob.type}`);
  URL.revokeObjectURL = vi.fn();
});
afterEach(() => {
  Reflect.deleteProperty(URL, "createObjectURL");
  Reflect.deleteProperty(URL, "revokeObjectURL");
});

/**
 * The stopped *Count*: *Open* at entry 0, then its loop of three passes from entry 1, entries 1, 4 and 7. The run numbers
 * them 1 and 2, so the loop's three boxes (*Locate*, *Scan*, *Compare*) each say `2` (spec #2939, *A column*).
 */
const at = (state: string) => `${YARD}/transfer/${STOPPED_COUNT}?${state}`;
/** The view state of the shown address. */
const state = (): Record<string, string> => Object.fromEntries(new URLSearchParams(location.hash.split("?")[1] ?? ""));
/** The head's button that opens the dialog. */
const opener = (): HTMLButtonElement | null => [...(head()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b) === "Model") ?? null;
/** The dialog's marks, as their badges say, `[ring]` where the ring stands and `*` on the picked one. */
/** The dialog's marks from left to right. */
const leftToRight = (): HTMLElement[] => [...(dialog()?.querySelectorAll<HTMLElement>(".tf-picture-mark") ?? [])].sort((a, b) => parseFloat(a.style.left) - parseFloat(b.style.left));
const marks = (): string[] =>
  leftToRight().map((mark) => `${text(mark.querySelector(".tf-picture-badge"))}${mark.classList.contains("tf-picture-ring") ? "[ring]" : ""}${mark.getAttribute("aria-pressed") === "true" ? "*" : ""}`);
/** The mark on the flow's `n`th box, from 1: *Open*, *Locate*, *Scan*, *Compare*. */
const mark = (n: number): HTMLElement => leftToRight()[n - 1]!;
const pane = (): HTMLElement | null => dialog()?.querySelector<HTMLElement>(".tf-model-pane") ?? null;
const goButton = (): HTMLButtonElement | null => [...(dialog()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b).startsWith("Go to this step")) ?? null;

async function opened(how: "button" | "m"): Promise<void> {
  if (how === "button") press(opener()!);
  else key("m");
  await until(() => dialog() !== null && marks().length === 4, `${how} never opened the dialog`);
}
async function escaped(): Promise<void> {
  keyOn(dialog()!, "Escape");
  await until(() => dialog() === null, "Esc never closed the dialog");
}

test("Model and M open the dialog on every tab of the transfer, and the picture marked dialog is drawn nowhere on the page", async () => {
  await openPage(at("tab=trace"));
  await until(() => opener() !== null, "the head never drew Model");
  const tabs = [...(shown()?.querySelectorAll<HTMLAnchorElement>(".tf-tabs a") ?? [])].map((a) => a.getAttribute("href")!);
  expect(tabs.length, "Overview, Trace, Messages, Variables, Diagram").toBeGreaterThanOrEqual(5);
  for (const href of tabs) {
    location.hash = href;
    await until(() => location.hash === href && opener() !== null, `${href} never drew Model`);
    // Diagram draws its own picture inline, as before; the one marked `dialog` stands only in the dialog.
    const inline = href.endsWith("tab=diagram") ? 1 : 0;
    await until(() => (shown()?.querySelectorAll(".tf-picture").length ?? 0) === inline, `${href}: ${inline} picture inline`);
    expect(opener()!.getAttribute("aria-keyshortcuts")).toBe("M");
    await opened("button");
    // Headed in words of its own (#2976), the button keeping the shorter ones.
    expect(text(dialog()!.querySelector("h2"))).toBe("The Count flow, as the yard runs it");
    expect(dialog()!.querySelector("img")?.alt).toBe("Count/model");
    await escaped();
    await opened("m");
    await escaped();
    expect(location.hash, "Esc changes nothing").toBe(href);
  }
});

test("the ring stands on the open step's mark, and on the loop's marks while one of its passes is open", async () => {
  await openPage(at("tab=variables&step=0"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  // It opens on the step the address is on, picked.
  expect(marks()).toEqual(["1[ring]*", "2×3", "2×3", "2×3"]);
  await escaped();
  location.hash = at("tab=variables&step=1%2F4");
  await until(() => state()["step"] === "1/4", "the pass never opened");
  await opened("m");
  expect(marks()).toEqual(["1", "2×3[ring]*", "2×3[ring]", "2×3[ring]"]);
  // Drawn last, on top.
  const order = [...dialog()!.querySelectorAll<HTMLElement>(".tf-picture-mark")].map((one) => leftToRight().indexOf(one) + 1);
  expect(order, "Open first, the loop's boxes after it").toEqual([1, 2, 3, 4]);
  expect(marks().filter((one) => one.includes("[ring]")).length).toBe(3);
});

test("a press picks a mark and moves the ring and its pane to it, J and K walk the marks, and Go to this step and Enter open it on the tab that was open", async () => {
  await openPage(at("tab=trace&entry=2"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("button");
  // On Trace no step is open: nothing is ringed nor picked, and no pane stands.
  expect(marks()).toEqual(["1", "2×3", "2×3", "2×3"]);
  expect(pane()).toBeNull();
  press(mark(4));
  // The ring moves with the pick, onto every mark of the step it names: the loop's three.
  expect(marks()).toEqual(["1", "2×3[ring]", "2×3[ring]", "2×3[ring]*"]);
  expect(dialog(), "a press keeps the dialog open").not.toBeNull();
  expect(text(pane()!.querySelector("h3"))).toBe("2×3 Compare, step 4 of 5, pass 3. Compare failed. The bay holds one container more than its plan.");
  const facts = [...pane()!.querySelectorAll("dt")].map((dt) => `${text(dt)}: ${text(dt.nextElementSibling)}`);
  expect(facts.map((fact) => fact.split(":")[0])).toEqual(["Kind", "Began", "Passes"]);
  expect(facts[0]).toBe("Kind: Check");
  expect(facts[2]).toBe("Passes: 3");
  expect(text(pane()!.querySelector(".tf-cchip"))).toContain("Count bays");
  keyOn(mark(4), "k");
  expect(marks()).toEqual(["1", "2×3[ring]", "2×3[ring]*", "2×3[ring]"]);
  key("k");
  key("k");
  key("k");
  expect(marks(), "K stops at the first").toEqual(["1[ring]*", "2×3", "2×3", "2×3"]);
  expect(text(pane()!.querySelector("h3"))).toBe("1 Open, step 1 of 5");
  key("j");
  expect(marks()).toEqual(["1", "2×3[ring]*", "2×3[ring]", "2×3[ring]"]);
  expect(location.hash, "J and K in the dialog walk no item").toBe(at("tab=trace&entry=2"));
  press(goButton()!);
  await until(() => dialog() === null && state()["step"] === "1", "Go to this step never opened the loop");
  expect(state(), "the tab and every other key kept").toEqual({ tab: "trace", entry: "2", step: "1" });

  await opened("m");
  expect(marks(), "the loop's marks ringed now").toEqual(["1", "2×3[ring]*", "2×3[ring]", "2×3[ring]"]);
  keyOn(mark(2), "k");
  expect(marks(), "the ring left the loop with the pick").toEqual(["1[ring]*", "2×3", "2×3", "2×3"]);
  key("Enter");
  await until(() => dialog() === null && state()["step"] === "0", "Enter never opened the step");
  expect(state()).toEqual({ tab: "trace", entry: "2", step: "0" });
});

test("a mark without detail shows no pane, and Go to this step stands under the picture", async () => {
  const bare = (handlers: Handlers): Handlers => ({
    ...handlers,
    page_view: async (args) => {
      const answer = structuredClone(await handlers["page_view"]!(args)) as SourceView | null;
      for (const block of answer?.sections.flatMap((section) => section.blocks) ?? []) {
        if (block.type === "picture") for (const one of block.marks ?? []) delete one.detail;
      }
      return answer;
    },
  });
  await openPage(at("tab=messages&step=0"), bare);
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  expect(marks()).toEqual(["1[ring]*", "2×3", "2×3", "2×3"]);
  expect(pane()).toBeNull();
  expect(goButton()?.closest(".tf-model-picture"), "under the picture").not.toBeNull();
  press(mark(3));
  expect(pane()).toBeNull();
  press(goButton()!);
  await until(() => dialog() === null && state()["step"] === "1", "Go to this step never opened the loop");
  expect(state()).toEqual({ tab: "messages", step: "1" });
});

test("a mark says the number its step's row says on Step by step, a loop's boxes each the loop's", async () => {
  await openPage(at("tab=variables"));
  await until(() => (shown()?.querySelectorAll("td.tf-sbs-num").length ?? 0) > 0 && opener() !== null, "Step by step never drew");
  const rows = [...shown()!.querySelectorAll("td.tf-sbs-num")].map((cell) => `${text(cell)} ${text(cell.parentElement?.querySelector(".tf-sbs-name"))}`);
  expect(rows).toEqual(["1 Open", "2 Count bays"]);
  await opened("m");
  expect(leftToRight().map((one) => text(one.querySelector(".tf-picture-badge")).replace(/×\d+$/, ""))).toEqual(["1", "2", "2", "2"]);
});

test("Enter straight after M goes to the step the address is on: focus arrives on the picture, not on ×", async () => {
  await openPage(at("tab=trace&step=1%2F4"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  expect(document.activeElement?.closest(".tf-model-picture"), "arrival focus").not.toBeNull();
  keyOn(document.activeElement as HTMLElement, "Enter");
  await until(() => dialog() === null && state()["step"] === "1", "Enter never opened the loop");
  expect(state()).toEqual({ tab: "trace", step: "1" });
});
