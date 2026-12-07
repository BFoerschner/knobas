/**
 * Settings › Appearance › Code colours (`TfThemesSection.svelte`, ADR-0051): the two slots, the editor of one theme,
 * its contrast rows and their fix, the swatch's panel, import, and Delete with Undo.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import { plainPort } from "../../render/port";
import { reset as resetToasts, toasts } from "../../shell/toasts.svelte";
import type { KeptStorage } from "../kept-value";
import { createThemes, type Themes, type ThemeRoot } from "../themes.svelte";
import { createTheme } from "../theme.svelte";
import TfThemesSection from "./TfThemesSection.svelte";

function memory(seed: Record<string, string> = {}): KeptStorage & { data: Map<string, string> } {
  const data = new Map(Object.entries(seed));
  return { data, getItem: (k) => data.get(k) ?? null, setItem: (k, v) => void data.set(k, v), removeItem: (k) => void data.delete(k) };
}
function root(): ThemeRoot & { props: Map<string, string> } {
  const props = new Map<string, string>();
  return { props, style: { setProperty: (k: string, v: string) => void props.set(k, v), removeProperty: (k: string) => (props.delete(k), "") }, setAttribute: () => {}, removeAttribute: () => {} };
}

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
let storage: ReturnType<typeof memory>;
let html: ReturnType<typeof root>;
let themes: Themes;

function draw(seed: Record<string, string> = {}): void {
  storage = memory(seed);
  html = root();
  themes = createThemes(() => storage, () => html);
  view = mount(TfThemesSection, { target, props: { themes, mode: createTheme(), render: plainPort, prefersDark: () => false } });
  flushSync();
}

const q = <E extends Element = HTMLElement>(selector: string) => target.querySelector<E>(selector);

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  resetToasts();
});
afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

test("importing a VS Code theme shows it in the editor and offers to fix what is under 4.5:1", async () => {
  draw();
  const input = q<HTMLInputElement>('input[type="file"]')!;
  const text = JSON.stringify({ name: "Sunny Light", type: "light", tokenColors: [{ scope: "string", settings: { foreground: "#E5C07B" } }] });
  Object.defineProperty(input, "files", { value: [new File([text], "sunny.json")], configurable: true });
  input.dispatchEvent(new Event("change", { bubbles: true }));
  for (let i = 0; i < 20 && q(".tf-thm-edh h2")?.textContent !== "Sunny Light"; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 5));
    flushSync();
  }
  expect(q(".tf-thm-edh h2")?.textContent).toBe("Sunny Light");
  // Shown, not put in a slot. Its one `string` rule colours escapes and links too: three colours under 4.5:1.
  expect(themes.slot("light")).toBe("knobas-light");
  const toast = toasts.items.at(-1)!;
  expect(toast.text).toBe("Imported Sunny Light as a light theme. 3 colours are under their mark.");
  toast.action!.run();
  flushSync();
  expect(q('[data-role="str"]')!.classList.contains("tf-low")).toBe(false);
});
