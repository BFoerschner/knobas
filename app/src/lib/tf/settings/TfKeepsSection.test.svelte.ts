/**
 * A source's keep times in Settings (#2752, ADR-0068): each resting state of
 * each expiring kind with its keep time, the adapter's suggestion the start
 * and marked; a choice saves at once; a source with no expiring kind shows
 * nothing.
 */
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import { reset as resetToasts } from "../../shell/toasts.svelte";
import type { Keep, KindKeeps } from "../../ipc/sources";
import TfKeepsSection, { type KeepsPorts } from "./TfKeepsSection.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | undefined;
let saved: Array<[string, string, string, Keep | null]>;

const TRANSFERS: KindKeeps = {
  kind: "transfer",
  plural: "Transfers",
  states: [
    { value: "done", tone: "ok", suggested: "1d", keep: null },
    { value: "failed", tone: "err", suggested: "7d", keep: "30d" },
  ],
};

function ports(kinds: KindKeeps[]): KeepsPorts {
  let now = structuredClone(kinds);
  return {
    read: () => Promise.resolve(structuredClone(now)),
    save: (source, kind, state, keep) => {
      saved.push([source, kind, state, keep]);
      now = now.map((k) => ({ ...k, states: k.states.map((s) => (k.kind === kind && s.value === state ? { ...s, keep } : s)) }));
      return Promise.resolve(structuredClone(now));
    },
  };
}

async function open(kinds: KindKeeps[]) {
  view = mount(TfKeepsSection, { target, props: { source: "yard", name: "Yard", ports: ports(kinds) } });
  await tick();
  await tick();
  flushSync();
}

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  saved = [];
  resetToasts();
});

afterEach(() => {
  if (view) unmount(view);
  view = undefined;
  target.remove();
});

function selects(): HTMLSelectElement[] {
  return [...target.querySelectorAll<HTMLSelectElement>("select")];
}

test("each resting state lists the six choices, starting at the adapter's suggestion, marked", async () => {
  await open([TRANSFERS]);
  expect(target.querySelector("h2")?.textContent).toBe("Keep finished items");
  const [done, failed] = selects();
  expect(done!.getAttribute("aria-label")).toBe("Keep done transfers");
  expect([...done!.options].map((o) => o.textContent)).toEqual([
    "Do not keep",
    "1 day (suggested)",
    "7 days",
    "30 days",
    "90 days",
    "Forever",
  ]);
  expect(done!.value).toBe("1d");
  expect(failed!.value).toBe("30d");
  expect(target.textContent).toContain("A longer one brings nothing back by itself: what has left the mirror returns only when the source hands it again.");
});

test("a choice saves at once, and the suggestion is saved as following the adapter", async () => {
  await open([TRANSFERS]);
  const [done, failed] = selects();
  done!.value = "none";
  done!.dispatchEvent(new Event("change", { bubbles: true }));
  await tick();
  await tick();
  failed!.value = "7d";
  failed!.dispatchEvent(new Event("change", { bubbles: true }));
  await tick();
  await tick();
  expect(saved).toEqual([
    ["yard", "transfer", "done", "none"],
    ["yard", "transfer", "failed", null],
  ]);
});

test("a source with no expiring kind shows nothing", async () => {
  await open([]);
  expect(target.textContent?.trim()).toBe("");
});
