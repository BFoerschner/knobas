/** *Try it on* (#2562): the panel every renderer's, command's and application's settings page shares. */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { TryOn } from "../../ipc/app";
import TfTryOn from "./TfTryOn.svelte";
import type { TrySource } from "./try-on";

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

async function settle() {
  for (let i = 0; i < 4; i += 1) {
    await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const button = (name: string) => [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === name)!;
const why = () => target.querySelector(".tf-dwhy")?.textContent ?? null;

function open(props: { sources?: TrySource[]; why?: string | null; pick?: (kind: "file" | "folder") => Promise<string | null>; ontry?: (on: TryOn) => unknown }) {
  app = mount(TfTryOn, {
    target,
    props: {
      id: "t",
      sources: props.sources ?? ["text", "file", "folder"],
      why: props.why ?? null,
      pick: props.pick ?? (async () => null),
      ontry: props.ontry ?? (() => undefined),
    },
  });
  flushSync();
}

test("the page's reason comes first, and a refusal is said under the panel", async () => {
  open({ why: "Name it first." });
  expect(why()).toBe("Name it first.");
  unmount(app!);
  open({
    sources: ["folder"],
    pick: async () => "/Users/mara/flows",
    ontry: () => Promise.reject({ code: "invalid", message: "lint runs on a file: choose a file or paste text" }),
  });
  expect(target.querySelector(".tf-seg"), "one source needs no choice").toBeNull();
  button("Choose a folder…").click();
  await settle();
  button("Try it").click();
  await settle();
  expect(target.querySelector("[role=alert]")?.textContent).toBe("lint runs on a file: choose a file or paste text");
});
