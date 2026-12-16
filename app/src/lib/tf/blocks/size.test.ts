/**
 * Typed sizes, side-panel stacking (#2914), and column width caps (#2936): a `side_panel` stacks above its main block
 * whenever its own box would leave the main block narrower than {@link SIDE_MAIN_MIN}, or whenever the window matches
 * {@link NARROW}; fixed `pixels` and bounded `between` tracks report their pixel cap through {@link maxPx}.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, describe, expect, test, vi } from "vitest";

import type { ViewBlock } from "../../ipc/entity";
import { foldedSidePanel, maxPx, NARROW, PANEL, PX_BOUNDS, SIDE_GAP, SIDE_MAIN_MIN, sidePanel, sidePanelMinWidth } from "./size";

const originalMatchMedia = window.matchMedia;
const originalResizeObserver = globalThis.ResizeObserver;

afterEach(() => {
  window.matchMedia = originalMatchMedia;
  globalThis.ResizeObserver = originalResizeObserver;
});

function stubMatchMedia(initial: boolean) {
  let matches = initial;
  const listeners = new Set<(event: MediaQueryListEvent) => void>();
  window.matchMedia = vi.fn((query: string) => ({
    matches,
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: (_: string, listener: EventListenerOrEventListenerObject) => {
      if (typeof listener === "function") listeners.add(listener as (event: MediaQueryListEvent) => void);
    },
    removeEventListener: (_: string, listener: EventListenerOrEventListenerObject) => {
      if (typeof listener === "function") listeners.delete(listener as (event: MediaQueryListEvent) => void);
    },
    dispatchEvent: () => true,
  }));
  return {
    set(next: boolean) {
      matches = next;
      for (const listener of listeners) listener({ matches: next, media: NARROW } as MediaQueryListEvent);
    },
    count: () => listeners.size,
  };
}

function stubResizeObserver() {
  let callback: ResizeObserverCallback | null = null;
  let observed = 0;
  let disconnected = 0;
  globalThis.ResizeObserver = class {
    constructor(cb: ResizeObserverCallback) {
      callback = cb;
    }
    observe() {
      observed += 1;
    }
    unobserve() {}
    disconnect() {
      disconnected += 1;
    }
  };
  return {
    fire(width: number, target: HTMLElement) {
      callback?.([{ target, contentBoxSize: [{ inlineSize: width, blockSize: 0 }] } as unknown as ResizeObserverEntry], {} as ResizeObserver);
    },
    observed: () => observed,
    disconnected: () => disconnected,
  };
}

function boxAt(width: number): HTMLDivElement {
  const node = document.createElement("div");
  Object.defineProperty(node, "clientWidth", { value: width, configurable: true });
  return node;
}

test("sidePanelMinWidth computes the narrowest box leaving the main block its minimum width", () => {
  // Lane settings (`wrap 440`): both tracks are 1fr, so main gets 500 only once the box holds 500 + gap + 500.
  expect(sidePanelMinWidth({ type: "wrap", px: 440 })).toBe(SIDE_MAIN_MIN + SIDE_GAP + SIDE_MAIN_MIN);
  // A wrap wider than SIDE_MAIN_MIN requires that panel width plus gap plus mainMin.
  expect(sidePanelMinWidth({ type: "wrap", px: 600 })).toBe(600 + SIDE_GAP + SIDE_MAIN_MIN);
  // Yard Lanes (`between 180..240`): stays side-by-side at 816 px (1,100 px window).
  expect(sidePanelMinWidth({ type: "between", least: 180, most: 240 })).toBe(240 + SIDE_GAP + SIDE_MAIN_MIN);
  expect(sidePanelMinWidth({ type: "between", least: 180, most: 240 })).toBeLessThanOrEqual(816);
  // `between` with `most: null` shares space like `wrap`.
  expect(sidePanelMinWidth({ type: "between", least: 180, most: null })).toBe(SIDE_MAIN_MIN + SIDE_GAP + SIDE_MAIN_MIN);
  // Inverted `between` (`most < least`) clamps its max to `least`.
  expect(sidePanelMinWidth({ type: "between", least: 300, most: 200 })).toBe(300 + SIDE_GAP + SIDE_MAIN_MIN);
  // Fixed pixels and fractions.
  expect(sidePanelMinWidth({ type: "pixels", px: 350 })).toBe(350 + SIDE_GAP + SIDE_MAIN_MIN);
  expect(sidePanelMinWidth({ type: "fraction", fr: 2 })).toBe(3 * SIDE_MAIN_MIN + SIDE_GAP);
  // Default PANEL (`between 200..280`) fits at 816 px too.
  expect(sidePanelMinWidth(null)).toBe(sidePanelMinWidth(PANEL));
  expect(sidePanelMinWidth(undefined)).toBe(280 + SIDE_GAP + SIDE_MAIN_MIN);
});

test("sidePanel stacks a 440 px wrap panel at 816 px (1,100 px window) and sits side-by-side at 1,116 px (1,440 px window)", () => {
  const media = stubMatchMedia(false);
  const ro = stubResizeObserver();
  const node = boxAt(816);
  const stop = sidePanel({ type: "wrap", px: 440 })(node);

  expect(node.style.getPropertyValue("--tf-tracks")).toBe("minmax(0, 1fr)");
  expect(node.classList.contains("tf-bside-stacked")).toBe(true);

  ro.fire(1116, node);
  expect(node.style.getPropertyValue("--tf-tracks")).toBe("minmax(440px, 1fr) minmax(0, 1fr)");
  expect(node.classList.contains("tf-bside-stacked")).toBe(false);

  // Hidden kept-alive tab (`inlineSize = 0`) does not falsely stack on a wide window.
  ro.fire(0, node);
  expect(node.classList.contains("tf-bside-stacked")).toBe(false);

  // Window crossing NARROW stacks even when box width is unmeasured.
  media.set(true);
  expect(node.style.getPropertyValue("--tf-tracks")).toBe("minmax(0, 1fr)");
  expect(node.classList.contains("tf-bside-stacked")).toBe(true);

  stop?.();
  expect(media.count()).toBe(0);
  expect(ro.disconnected()).toBe(1);
});

test("sidePanel leaves a narrow panel (between 180..240) side-by-side at 816 px", () => {
  stubMatchMedia(false);
  stubResizeObserver();
  const node = boxAt(816);
  const stop = sidePanel({ type: "between", least: 180, most: 240 })(node);

  expect(node.style.getPropertyValue("--tf-tracks")).toBe("minmax(180px, 240px) minmax(0, 1fr)");
  expect(node.classList.contains("tf-bside-stacked")).toBe(false);
  stop?.();
});

test("blocks.css unsticks a stacked side panel, gives a long-text label its own width, and wraps a secret tail below 760 px", () => {
  const css = readFileSync(resolve("src/lib/tf/css/blocks.css"), "utf8");
  expect(css).toMatch(/\.tf-bside\.tf-bside-stacked\s*>\s*\.tf-bside-panel\s*\{[^}]*position:\s*static;/);
  expect(css).toMatch(/\.tf-bform-row\.tf-bform-above\s*>\s*:first-child\s*\{[^}]*min-width:\s*0;/);
  expect(css).toMatch(/@container\s+bform\s*\(max-width:\s*760px\)\s*\{[\s\S]*?\.tf-bform-secret-tail\s*\{[^}]*flex:\s*1 0 100%;/);
});

test("blocks.css bounds a folded form-and-table side panel to 816 px, gives form fields 420 px, and flows head facts (#3003)", () => {
  const css = readFileSync(resolve("src/lib/tf/css/blocks.css"), "utf8");
  expect(css).toMatch(/\.tf-bside-folded\s*\{[^}]*max-width:\s*816px;/);
  expect(css).toMatch(/\.tf-bform-f\s*>\s*:is\(input,\s*select,\s*\.tf-bform-choice\)\s*\{[^}]*flex:\s*1 1 420px;[^}]*max-width:\s*420px;/);
  expect(css).toMatch(/\.tf-fhead\s*\+\s*\.tf-facts-flow\s*\{[^}]*display:\s*flex;[^}]*flex-wrap:\s*wrap;/);
  expect(css).toMatch(/\.tf-pv\s+\.tf-fhead\.tf-bhead::after\s*\{[^}]*flex-basis:\s*100%;/);
});

describe("foldedSidePanel (#3003)", () => {
  const table = (rows: number, total?: number): ViewBlock =>
    ({
      type: "table",
      columns: [{ label: "Version", kind: "key", width: null }],
      rows: Array.from({ length: rows }, (_, n) => ({ key: `v${n + 1}`, path: null, cells: [] })),
      empty: "None.",
      no_match: null,
      ...(total === undefined ? {} : { total }),
    }) as ViewBlock;
  const form: ViewBlock = {
    type: "form",
    title: "Lane settings",
    fields: [],
    save: { id: "save" },
  };
  const textBlock: ViewBlock = { type: "text", text: "Note", markdown: false };

  test("folds a bare table panel beside a form under 'History' with its row count or total", () => {
    const one = table(1);
    expect(foldedSidePanel(one, form)).toEqual({ label: "History", count: 1, block: one, unwrapped: false });

    const many = table(3, 12);
    expect(foldedSidePanel(many, form)).toEqual({ label: "History", count: 12, block: many, unwrapped: false });
  });

  test("folds a panel-wrapped table beside a form using the panel heading", () => {
    const inner = table(2);
    const wrapped: ViewBlock = { type: "panel", heading: "Versions", block: inner };
    expect(foldedSidePanel(wrapped, form)).toEqual({ label: "Versions", count: 2, block: inner, unwrapped: true });
  });

  test("does not fold when main is not a form or panel holds no table", () => {
    expect(foldedSidePanel(table(1), textBlock)).toBeNull();
    expect(foldedSidePanel(textBlock, form)).toBeNull();
    expect(foldedSidePanel({ type: "panel", heading: "Info", block: textBlock }, form)).toBeNull();
  });
});

describe("maxPx", () => {
  test("returns clamped pixels for a fixed pixel track", () => {
    expect(maxPx({ type: "pixels", px: 84 })).toBe(84);
    expect(maxPx({ type: "pixels", px: 64.4 })).toBe(64);
    expect(maxPx({ type: "pixels", px: -10 })).toBe(PX_BOUNDS[0]);
    expect(maxPx({ type: "pixels", px: 9999 })).toBe(PX_BOUNDS[1]);
  });

  test("returns the upper bound for a bounded between track, never below least", () => {
    expect(maxPx({ type: "between", least: 64, most: 84 })).toBe(84);
    expect(maxPx({ type: "between", least: 100, most: 70 })).toBe(100);
    expect(maxPx({ type: "between", least: 80, most: null })).toBeNull();
  });

  test("returns null for flexible or unset widths", () => {
    expect(maxPx(null)).toBeNull();
    expect(maxPx(undefined)).toBeNull();
    expect(maxPx({ type: "fraction", fr: 1 })).toBeNull();
    expect(maxPx({ type: "wrap", px: 84 })).toBeNull();
  });
});
