/**
 * The picture as a dialog over the fake (spec #2939, #2949, #2977, #2981): every tab of a transfer holds its flow's
 * picture marked `dialog`, *Model*, which is drawn nowhere on the page and opens from the head's button or `M`. The ring
 * stands on the step the address is on. A press on a mark goes to its step at once, keeping the tab. The mark under the
 * pointer, or the one `J` and `K` pick, shows a small card beside it, whose chips the pointer can reach. `Enter` opens
 * the picked one and `Esc` changes nothing. The drawing zooms and moves. A chip opens its item with that item's model
 * open, and history steps back to the first.
 */
import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { SourceView, ViewBlock } from "../../ipc/entity";
import { zoom } from "../../tf/zoom.svelte";
import { LONG, STOPPED_COUNT } from "./fake/views/adapter-page";
import { drawPicturesAs } from "./fake/views/pictures";
import { dialog, head, key, keyOn, openPage, press, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** The dialog's room, as a window of the size Björn opened it at (#2981): jsdom lays nothing out. */
const ROOM = { width: 1800, height: 1500 };
const laidOut = {
  width: Object.getOwnPropertyDescriptor(Element.prototype, "clientWidth")!,
  height: Object.getOwnPropertyDescriptor(Element.prototype, "clientHeight")!,
  scroll: Object.getOwnPropertyDescriptor(Element.prototype, "scrollWidth")!,
};
/** The room a card's value has, in px, and how wide a character of it is drawn: a value over 20 characters is cut. */
const FACT = { room: 200, char: 10 };

// jsdom makes no blob URLs: each is named for its blob's type.
beforeEach(() => {
  let n = 0;
  URL.createObjectURL = vi.fn((blob: Blob) => `blob:${++n}:${blob.type}`);
  URL.revokeObjectURL = vi.fn();
  const room = (side: "width" | "height") => ({
    configurable: true,
    get(this: Element) {
      if (side === "width" && this.matches(".tf-model-card dd")) return FACT.room;
      return this.classList.contains("tf-model-view") ? ROOM[side] : 0;
    },
  });
  Object.defineProperty(Element.prototype, "scrollWidth", {
    configurable: true,
    get(this: Element) {
      return this.matches(".tf-model-card dd") ? Math.max(FACT.room, text(this).length * FACT.char) : 0;
    },
  });
  Object.defineProperty(Element.prototype, "clientWidth", room("width"));
  Object.defineProperty(Element.prototype, "clientHeight", room("height"));
});
afterEach(() => {
  Reflect.deleteProperty(URL, "createObjectURL");
  Reflect.deleteProperty(URL, "revokeObjectURL");
  Object.defineProperty(Element.prototype, "clientWidth", laidOut.width);
  Object.defineProperty(Element.prototype, "clientHeight", laidOut.height);
  Object.defineProperty(Element.prototype, "scrollWidth", laidOut.scroll);
  drawPicturesAs(null);
});

/**
 * The stopped *Count*: *Open* at entry 0, then its loop of three passes from entry 1, entries 1, 4 and 7. The run numbers
 * them 1 and 2, so the loop's three boxes (*Locate*, *Scan*, *Compare*) each say `2` (spec #2939, *A column*).
 */
const at = (state: string, key = STOPPED_COUNT) => `${YARD}/transfer/${key}?${state}`;
/** The view state of the shown address. */
const state = (): Record<string, string> => Object.fromEntries(new URLSearchParams(location.hash.split("?")[1] ?? ""));
/** The head's button that opens the dialog. */
const opener = (): HTMLButtonElement | null => [...(head()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b) === "Model") ?? null;
/** The dialog's marks in reading order: the picture is upright (#2972), so from the top down, then left to right. */
const leftToRight = (): HTMLElement[] =>
  [...(dialog()?.querySelectorAll<HTMLElement>(".tf-picture-mark") ?? [])].sort((a, b) => parseFloat(a.style.top) - parseFloat(b.style.top) || parseFloat(a.style.left) - parseFloat(b.style.left));
/** The dialog's marks, as their badges say, `[ring]` where the ring stands and `*` on the picked one. */
const marks = (): string[] =>
  leftToRight().map((mark) => `${text(mark.querySelector(".tf-picture-badge"))}${mark.classList.contains("tf-picture-ring") ? "[ring]" : ""}${mark.getAttribute("aria-pressed") === "true" ? "*" : ""}`);
/** The mark on the flow's `n`th box, from 1: *Open*, *Locate*, *Scan*, *Compare*. */
const mark = (n: number): HTMLElement => leftToRight()[n - 1]!;
const card = (): HTMLElement | null => dialog()?.querySelector<HTMLElement>(".tf-model-card") ?? null;
const goButton = (): HTMLButtonElement | null => [...(dialog()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b).startsWith("Go to this step")) ?? null;
/** The drawing as it stands in the room: its width drawn and where its corner is. */
const stage = (): HTMLElement => dialog()!.querySelector<HTMLElement>(".tf-model-stage")!;
const drawn = (): { width: number; x: number; y: number } => {
  const [x, y] = [...stage().style.transform.matchAll(/(-?[\d.]+)px/g)].map((m) => Number(m[1]));
  return { width: parseFloat(stage().style.width), x: x!, y: y! };
};
/** A pointer event of `type` on `el` at the room's `x`, `y`. */
function pointer(el: Element, type: string, x = 0, y = 0): void {
  el.dispatchEvent(new MouseEvent(type, { bubbles: type !== "pointerenter" && type !== "pointerleave", cancelable: true, clientX: x, clientY: y, button: 0 }));
  flushSync();
}

async function opened(how: "button" | "m"): Promise<void> {
  if (how === "button") press(opener()!);
  else key("m");
  await until(() => dialog() !== null && marks().length === 4, `${how} never opened the dialog`);
}
async function escaped(): Promise<void> {
  keyOn(dialog()!, "Escape");
  await until(() => dialog() === null, "Esc never closed the dialog");
}

/** The answer of every read, with `change` made to its dialog picture's block. */
function withModel(change: (block: Extract<ViewBlock, { type: "picture" }>, path: string) => Extract<ViewBlock, { type: "picture" }> | null): (handlers: Handlers) => Handlers {
  return (handlers) => ({
    ...handlers,
    page_view: async (args) => {
      const answer = structuredClone(await handlers["page_view"]!(args)) as SourceView | null;
      const path = (args as { address?: { path?: string } } | undefined)?.address?.path ?? "";
      for (const section of answer?.sections ?? []) {
        section.blocks = section.blocks.flatMap((block) => (block.type === "picture" && block.dialog !== undefined ? [change(block, path)].filter((one) => one !== null) : [block]));
      }
      return answer;
    },
  });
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
    // The upright picture (#2972), which the Overview's side column holds too.
    expect(dialog()!.querySelector("img")?.alt).toBe("Count/model-upright");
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
  // It opens on the step the address is on, picked, with no card: nothing is under the pointer or picked by a key.
  expect(marks()).toEqual(["1[ring]*", "2×3", "2×3", "2×3"]);
  expect(card()).toBeNull();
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

test("on Step by step with no step in the address the ring stands on the step knobas opened, and the address stays (#2978)", async () => {
  // The stopped *Count* failed in its loop's third pass: *Step by step* opens the loop and that pass.
  await openPage(at("tab=variables"));
  await until(() => opener() !== null && shown()?.querySelector("tr.tf-sbs-pass.tf-sbs-on") !== null, "Step by step never opened the pass that failed");
  await opened("m");
  expect(marks()).toEqual(["1", "2×3[ring]*", "2×3[ring]", "2×3[ring]"]);
  expect(state(), "the address names no step").toEqual({ tab: "variables" });
  // `Enter` goes to the step the ring stands on, as from one the address names.
  keyOn(document.activeElement as HTMLElement, "Enter");
  await until(() => dialog() === null && state()["step"] !== undefined, "Enter never went to the ringed step");
  expect(state()["step"]).toBe("1");
});

test("on Trace, which draws no Step by step, nothing is ringed: knobas opens a step only where Step by step is drawn (#2978)", async () => {
  await openPage(at("tab=trace"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  expect(marks()).toEqual(["1", "2×3", "2×3", "2×3"]);
});

test("a press on a mark goes to its step at once: on Step by step it opens there, on Changes there, every other key kept", async () => {
  await openPage(at("tab=variables&step=0"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  press(mark(3));
  await until(() => dialog() === null && state()["step"] === "1", "a press never went to the loop");
  expect(state()).toEqual({ tab: "variables", step: "1" });
  await until(() => shown()?.querySelector("tr.tf-sbs-open") !== null, "Step by step never opened the step");

  location.hash = at("tab=changes&entry=2");
  await until(() => state()["tab"] === "changes" && opener() !== null, "Changes never drew");
  await opened("m");
  press(mark(1));
  await until(() => dialog() === null && state()["step"] === "0", "a press never went to Open");
  expect(state()).toEqual({ tab: "changes", entry: "2", step: "0" });
});

test("the mark under the pointer shows its card, the ring staying on the open step; with none under it and none picked, no card", async () => {
  await openPage(at("tab=trace&step=0"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("button");
  pointer(mark(4), "pointerenter");
  expect(marks(), "the ring stays on the open step").toEqual(["1[ring]*", "2×3", "2×3", "2×3"]);
  expect(text(card()!.querySelector("h3"))).toBe("2×3 Compare, step 4 of 5, pass 3. Compare failed. The bay holds one container more than its plan.");
  const facts = [...card()!.querySelectorAll("dt")].map((dt) => `${text(dt)}: ${text(dt.nextElementSibling)}`);
  expect(facts.map((fact) => fact.split(":")[0])).toEqual(["Kind", "Began", "Passes"]);
  expect(text(card()!.querySelector(".tf-cchip"))).toContain("Count bays");
  expect(goButton(), "a mark under the pointer goes by a press on it").toBeNull();
  pointer(mark(4), "pointerleave");
  await until(() => card() === null, "the card stayed with nothing under the pointer");
});

test("the pointer moves from the mark into its card, which stays, and its chip can be pressed", async () => {
  await openPage(at("tab=trace&step=0"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  pointer(mark(2), "pointerenter");
  pointer(mark(2), "pointerleave");
  pointer(card()!, "pointerenter");
  await new Promise((done) => setTimeout(done, 400));
  flushSync();
  expect(card(), "the card stays while the pointer is in it").not.toBeNull();
  const chip = card()!.querySelector<HTMLAnchorElement>("a.tf-cchip")!;
  expect(chip.getAttribute("href")).toContain("tab=variables");
  pointer(card()!, "pointerleave");
  await until(() => card() === null, "the card stayed once the pointer left it");
});

test("J and K pick a mark and show its card with Go to this step, Enter opens it on the tab that was open, Esc changes nothing", async () => {
  await openPage(at("tab=trace&entry=2"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("button");
  // On Trace no step is open: nothing is ringed nor picked, and no card stands.
  expect(marks()).toEqual(["1", "2×3", "2×3", "2×3"]);
  expect(card()).toBeNull();
  key("j");
  expect(marks()).toEqual(["1[ring]*", "2×3", "2×3", "2×3"]);
  expect(text(card()!.querySelector("h3"))).toBe("1 Open, step 1 of 5");
  expect(goButton()?.closest(".tf-model-card"), "Go to this step in the card of the mark picked with the keys").not.toBeNull();
  key("j");
  key("j");
  expect(marks(), "the ring moves with the pick, onto every mark of its step").toEqual(["1", "2×3[ring]", "2×3[ring]*", "2×3[ring]"]);
  key("k");
  key("k");
  key("k");
  expect(marks(), "K stops at the first").toEqual(["1[ring]*", "2×3", "2×3", "2×3"]);
  key("j");
  expect(location.hash, "J and K in the dialog walk no item").toBe(at("tab=trace&entry=2"));
  press(goButton()!);
  await until(() => dialog() === null && state()["step"] === "1", "Go to this step never opened the loop");
  expect(state(), "the tab and every other key kept").toEqual({ tab: "trace", entry: "2", step: "1" });

  await opened("m");
  expect(marks(), "the loop's marks ringed now").toEqual(["1", "2×3[ring]*", "2×3[ring]", "2×3[ring]"]);
  key("k");
  key("Enter");
  await until(() => dialog() === null && state()["step"] === "0", "Enter never opened the step");
  expect(state()).toEqual({ tab: "trace", entry: "2", step: "0" });
  await opened("m");
  key("j");
  await escaped();
  expect(state(), "Esc changes nothing").toEqual({ tab: "trace", entry: "2", step: "0" });
});

test("a mark without detail shows its tip alone, and a press on it goes", async () => {
  const bare = withModel((block) => ({ ...block, marks: (block.marks ?? []).map(({ detail: _, ...mark }) => mark) }));
  await openPage(at("tab=messages&step=0"), bare);
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  pointer(mark(3), "pointerenter");
  expect(text(card()!.querySelector("h3"))).toContain("Scan");
  expect(card()!.querySelector("dl")).toBeNull();
  press(mark(3));
  await until(() => dialog() === null && state()["step"] === "1", "a press never went to the loop");
  expect(state()).toEqual({ tab: "messages", step: "1" });
});

test("a mark with forty facts shows a card of its first four, as one with four does, and says how many more", async () => {
  const many = withModel((block) => ({
    ...block,
    marks: (block.marks ?? []).map((mark, n) =>
      n === 0 ? { ...mark, detail: { facts: Array.from({ length: 40 }, (_, f) => ({ label: `Variable ${f + 1}`, value: `value ${f + 1} `.repeat(f === 0 ? 30 : 1).trim(), tone: null })) } } : mark,
    ),
  }));
  await openPage(at("tab=trace"), many);
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  pointer(mark(1), "pointerenter");
  expect([...card()!.querySelectorAll("dt")].map(text)).toEqual(["Variable 1", "Variable 2", "Variable 3", "Variable 4"]);
  expect(text(card()!.querySelector(".tf-model-more"))).toBe("and 36 more");
  // A long value is cut, and says itself whole on hover; one in full view says nothing twice (#3016).
  const values = () => [...card()!.querySelectorAll("dd")];
  const long = "value 1 ".repeat(30).trim();
  expect(values().every((value) => value.classList.contains("tf-cut"))).toBe(true);
  expect(values().map((value) => value.getAttribute("title"))).toEqual([long, null, null, null]);
  // The card moves on to a mark whose first value is whole, and back.
  pointer(mark(2), "pointerenter");
  expect(text(values()[0])).not.toBe(long);
  expect(values().map((value) => value.getAttribute("title")).filter((title) => title !== null)).toEqual([]);
  pointer(mark(1), "pointerenter");
  expect(values()[0]!.getAttribute("title")).toBe(long);
});

test("no mark in the dialog has a title, the browser's tooltip over its card, and each is still named by its tip (#3016)", async () => {
  await openPage(at("tab=trace&step=0"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  pointer(mark(1), "pointerenter");
  expect(card()).not.toBeNull();
  expect(leftToRight().map((one) => one.getAttribute("title"))).toEqual([null, null, null, null]);
  expect(mark(1).getAttribute("aria-label")).toBe("Open, step 1 of 5");
  expect(mark(4).getAttribute("aria-label")).toBe("Compare, step 4 of 5, pass 3. Compare failed. The bay holds one container more than its plan.");
});

test("a mark says the number its step's row says on Step by step, a loop's boxes each the loop's", async () => {
  await openPage(at("tab=variables"));
  await until(() => (shown()?.querySelectorAll("td.tf-sbs-num").length ?? 0) > 0 && opener() !== null, "Step by step never drew");
  // The steps' rows: the loop is open on the pass that failed (#2978), whose rows are no steps'.
  const rows = [...shown()!.querySelectorAll("tr.tf-sbs-row:not(.tf-sbs-pass) > td.tf-sbs-num")].map((cell) => `${text(cell)} ${text(cell.parentElement?.querySelector(".tf-sbs-name"))}`);
  expect(rows).toEqual(["1 Open", "2 Count bays"]);
  await opened("m");
  expect(leftToRight().map((one) => text(one.querySelector(".tf-picture-badge")).replace(/×\d+$/, ""))).toEqual(["1", "2", "2", "2"]);
});

test("Enter straight after M goes to the step the address is on: focus arrives on the picture, not on ×", async () => {
  await openPage(at("tab=trace&step=1%2F4"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  expect(document.activeElement?.closest(".tf-model-view"), "arrival focus").not.toBeNull();
  keyOn(document.activeElement as HTMLElement, "Enter");
  await until(() => dialog() === null && state()["step"] === "1", "Enter never opened the loop");
  expect(state()).toEqual({ tab: "trace", step: "1" });
});

test("the drawing stands whole and centred, zooms with +, - and the wheel, moves with a drag, and 0 shows it whole again", async () => {
  await openPage(at("tab=trace&step=0"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  // The Count's model is its upright PNG (#2972), 300 × 456: no vector, so whole at its own size, centred in the room.
  await until(() => stage().style.width !== "", "the drawing was never placed");
  expect(drawn()).toEqual({ width: 300, x: 750, y: 522 });
  key("+");
  expect(drawn().width).toBeCloseTo(375, 6);
  key("-");
  expect(drawn().width).toBeCloseTo(300, 6);
  const room = dialog()!.querySelector<HTMLElement>(".tf-model-view")!;
  // The wheel at the room's middle, over the drawing's point 150 px from its left: e^1.2, 3.32 times.
  room.dispatchEvent(new WheelEvent("wheel", { deltaY: -600, clientX: 900, clientY: 750, bubbles: true, cancelable: true }));
  flushSync();
  const zoom = drawn().width / 300;
  expect(zoom, "the wheel zooms in").toBeCloseTo(Math.exp(1.2), 6);
  expect((900 - drawn().x) / zoom, "at the pointer: the drawing's point stays under it").toBeCloseTo(150, 6);
  // Drawn taller than the room less its edge, it moves up and down with a drag.
  const before = drawn();
  pointer(room, "pointerdown", 900, 700);
  pointer(room, "pointermove", 900, 670);
  pointer(room, "pointerup", 900, 670);
  // The click a browser sends after it, which presses nothing.
  press(room);
  expect(drawn().y).toBeCloseTo(before.y - 30, 6);
  key("0");
  expect(drawn()).toEqual({ width: 300, x: 750, y: 522 });
  // The buttons do the same.
  const button = (name: string) => dialog()!.querySelector<HTMLButtonElement>(`.tf-model-zoom button[aria-label="${name}"]`)!;
  press(button("Zoom in"));
  expect(drawn().width).toBeCloseTo(375, 6);
  press(button("Zoom out"));
  press(button("Zoom out"));
  expect(drawn().width).toBeCloseTo(240, 6);
  press(button("Whole"));
  expect(drawn()).toEqual({ width: 300, x: 750, y: 522 });
});

test("⌘ with the wheel over the drawing steps the drawing's zoom, not the window's", async () => {
  await openPage(at("tab=trace&step=0"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  await until(() => stage().style.width !== "", "the drawing was never placed");
  const asked = zoom.asked;
  const room = dialog()!.querySelector<HTMLElement>(".tf-model-view")!;
  room.dispatchEvent(new WheelEvent("wheel", { deltaY: -100, metaKey: true, clientX: 900, clientY: 750, bubbles: true, cancelable: true }));
  flushSync();
  expect([zoom.level, zoom.asked], "the window's zoom stays").toEqual([1, asked]);
  expect(drawn().width, "one step in, as +").toBeCloseTo(375, 6);
});

test("a drag that ends on a mark doesn't press it", async () => {
  await openPage(at("tab=trace&step=0"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  const room = dialog()!.querySelector<HTMLElement>(".tf-model-view")!;
  pointer(mark(3), "pointerdown", 900, 700);
  pointer(mark(3), "pointermove", 860, 700);
  pointer(mark(3), "pointerup", 860, 700);
  press(mark(3));
  expect(dialog(), "the drag's click went nowhere").not.toBeNull();
  expect(state()).toEqual({ tab: "trace", step: "0" });
  // The next press, with no drag, goes.
  pointer(room, "pointerdown", 900, 700);
  press(mark(3));
  await until(() => dialog() === null && state()["step"] === "1", "a press after the drag never went");
});

test("a press on a zoom button or in the card that moves a little is still a press, no drag", async () => {
  await openPage(at("tab=trace&step=0"));
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  await until(() => stage().style.width !== "", "the drawing was never placed");
  const zoomIn = dialog()!.querySelector<HTMLButtonElement>('.tf-model-zoom button[aria-label="Zoom in"]')!;
  pointer(zoomIn, "pointerdown", 1700, 1400);
  pointer(zoomIn, "pointermove", 1690, 1400);
  pointer(zoomIn, "pointerup", 1690, 1400);
  press(zoomIn);
  expect(drawn().width, "the button's click went through").toBeCloseTo(375, 6);
});

test("an SVG grows up to twice its size whole", async () => {
  drawPicturesAs("shapes");
  await openPage(at("tab=trace"));
  await until(() => opener() !== null, "the head never drew Model");
  key("m");
  await until(() => dialog() !== null && dialog()!.querySelector(".tf-model-stage")?.getAttribute("style") !== null, "the dialog never placed the SVG");
  // 880 × 130 in room for 1,752 × 1,452: 1.99 times its width, under the cap of 2.
  expect(drawn().width).toBeCloseTo(1752, 6);
});

test("a drawing of 4,000 × 3,000 opens at its own size on the reader's step, as near the middle as its edge lets it", async () => {
  drawPicturesAs("big");
  await openPage(at("tab=trace&step=1"));
  await until(() => opener() !== null, "the head never drew Model");
  key("m");
  await until(() => dialog() !== null && (dialog()!.querySelector<HTMLElement>(".tf-model-stage")?.style.width ?? "") !== "", "the dialog never placed the drawing");
  // Whole it would stand at 0.438 of its size. Step 1's box is at (3,050, 2,130), 300 × 120: its middle (3,200, 2,190)
  // in the room's (900, 750), x held where the drawing's right edge meets the room's less its 24 px.
  expect(drawn()).toEqual({ width: 4000, x: 1800 - 24 - 4000, y: 750 - 2190 });
});

test("a chip opens its item with that item's model open, history steps back to the first model and on again, and Esc drops it", async () => {
  // Compare's chip leads to the long Tally, whose model is its own.
  const toTally = withModel((block) => ({
    ...block,
    marks: (block.marks ?? []).map((mark) => (mark.detail?.called === undefined ? mark : { ...mark, detail: { ...mark.detail, called: mark.detail.called.map((chip) => ({ ...chip, path: `transfer/${LONG}`, state: { tab: ["trace"] } })) } })),
  }));
  await openPage(at("tab=trace&step=0"), toTally);
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  const first = location.hash;
  pointer(mark(4), "pointerenter");
  press(card()!.querySelector("a.tf-cchip")!);
  await until(() => location.hash === at("tab=trace", LONG), "the chip never opened the Tally");
  await until(() => dialog()?.querySelector("img")?.alt === "Tally/model-upright", "the Tally's model never opened");
  expect(text(dialog()!.querySelector("h2"))).toBe("The Tally flow, as the yard runs it");

  key("[", { metaKey: true });
  await until(() => location.hash === first, "⌘[ never stepped back under the model");
  await until(() => dialog()?.querySelector("img")?.alt === "Count/model-upright", "the Count's model never opened again");
  key("]", { metaKey: true });
  await until(() => location.hash === at("tab=trace", LONG) && dialog()?.querySelector("img")?.alt === "Tally/model-upright", "⌘] never came back to the Tally's model");
  // The mouse's back button steps under it as ⌘[ does.
  window.dispatchEvent(new MouseEvent("mouseup", { button: 3, bubbles: true, cancelable: true }));
  await until(() => location.hash === first && dialog()?.querySelector("img")?.alt === "Count/model-upright", "the mouse's back button never stepped back under the model");
  key("]", { metaKey: true });
  await until(() => location.hash === at("tab=trace", LONG) && dialog()?.querySelector("img")?.alt === "Tally/model-upright", "⌘] never came back to the Tally's model again");

  await escaped();
  key("[", { metaKey: true });
  await until(() => location.hash === first && dialog()?.querySelector("img")?.alt === "Count/model-upright", "the Count's model never opened after Esc and ⌘[");
  await escaped();
  key("]", { metaKey: true });
  await until(() => location.hash === at("tab=trace", LONG) && opener() !== null, "⌘] never came back to the Tally");
  expect(dialog(), "Esc dropped the Tally's model").toBeNull();
});

test("a chip to an item with no model opens its page alone", async () => {
  const noTallyModel = withModel((block, path) => {
    if (path.endsWith(LONG)) return null;
    return { ...block, marks: (block.marks ?? []).map((mark) => (mark.detail?.called === undefined ? mark : { ...mark, detail: { ...mark.detail, called: mark.detail.called.map((chip) => ({ ...chip, path: `transfer/${LONG}`, state: {} })) } })) };
  });
  await openPage(at("tab=trace&step=0"), noTallyModel);
  await until(() => opener() !== null, "the head never drew Model");
  await opened("m");
  pointer(mark(4), "pointerenter");
  press(card()!.querySelector("a.tf-cchip")!);
  await until(() => location.hash === `${YARD}/transfer/${LONG}` && (shown()?.querySelector("h1") ?? null) !== null && opener() === null, "the Tally never opened");
  expect(dialog()).toBeNull();
});

test("a mark J or K picks out of sight is brought into view", async () => {
  drawPicturesAs("shapes");
  await openPage(at("tab=trace"));
  await until(() => opener() !== null, "the head never drew Model");
  key("m");
  await until(() => dialog() !== null && (dialog()!.querySelector<HTMLElement>(".tf-model-stage")?.style.width ?? "") !== "", "the dialog never placed the SVG");
  for (let n = 0; n < 6; n++) key("+");
  // Zoomed in at the middle, the first mark stands left of the room; J picks it and brings it in.
  expect(drawn().x).toBeLessThan(0);
  key("j");
  const zoom = drawn().width / 880;
  const left = drawn().x + 30 * zoom;
  expect(left).toBeGreaterThanOrEqual(24);
  expect(left + 40 * zoom).toBeLessThanOrEqual(ROOM.width - 24);
});
