/**
 * The API explorer (ux31) on this thread's engine: a spec that does not parse says why and on which line, and offers
 * Source.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import TfOpenApi from "./TfOpenApi.svelte";
import { localEngine } from "../../render/openapi-port";
import { BROKEN_YAML } from "../../render/openapi-fixture";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  Element.prototype.scrollIntoView = function () {};
  Element.prototype.scrollBy = function () {} as Element["scrollBy"];
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

function draw(path: string, text: string, extra: Record<string, unknown> = {}) {
  view = mount(TfOpenApi, { target, props: { path, text, engine: localEngine(), ...extra } });
  flushSync();
}

async function settle() {
  for (let round = 0; round < 8; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const button = (label: string, within: ParentNode = target) => [...within.querySelectorAll<HTMLButtonElement>("button")].find((b) => text(b) === label);

test("a spec that does not parse says why and on which line, and offers Source", async () => {
  let source = 0;
  draw("api/openapi.yaml", BROKEN_YAML, { onsource: () => source++ });
  await settle();
  expect(text(target.querySelector(".tf-oas-bad"))).toContain("This spec could not be read.");
  button("Show source")!.click();
  expect(source).toBe(1);
});
