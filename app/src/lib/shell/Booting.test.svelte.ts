/**
 * The boot screen while a start counts what it does (#2980): an adapter's changed declarations read the stored
 * items again, and the screen says how far it is, with a bar. A step that counts nothing draws neither.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { DbState } from "../ipc/app";
import Booting from "./Booting.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

function boot(db: DbState) {
  view = mount(Booting, { target, props: { db, version: "3.4.0", demo: false, onretry: () => {} } });
  flushSync();
}

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";

test("a step that counts says why, how far it is, and fills its bar that far", () => {
  boot({
    state: "starting",
    detail: "An adapter was updated. Reading the items again, once.",
    progress: { done: 62_000, total: 148_000 },
  });

  expect(text(target)).toContain("An adapter was updated. Reading the items again, once.");
  expect(text(target)).toContain("62,000 of 148,000 items");
  const bar = target.querySelector<HTMLElement>("[role=progressbar]");
  expect(bar?.getAttribute("aria-valuenow")).toBe("62000");
  expect(bar?.getAttribute("aria-valuemax")).toBe("148000");
  expect(bar?.querySelector<HTMLElement>("i")?.style.width).toBe("41.9%");
});

test("a step that counts nothing draws no count and no bar", () => {
  boot({ state: "starting", detail: "storing the adapters' declarations" });

  expect(text(target)).toBe("Starting the local database storing the adapters' declarations");
  expect(target.querySelector("[role=progressbar]")).toBeNull();
});
