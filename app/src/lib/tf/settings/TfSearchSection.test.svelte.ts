/**
 * Settings › Search names the kinds each source keeps out of search (#3051), against a stand-in for its read: a
 * source whose adapter declares kinds not searchable gets a line with their plural labels, and one that keeps every
 * kind in gets none.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { SearchSettings } from "../../ipc/search";
import TfSearchSection from "./TfSearchSection.svelte";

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

function settings(kept_out: SearchSettings["kept_out"]): SearchSettings {
  return {
    everything: { ticket_text: true, pr_text: true, page_text: true, build_logs: true, file_names: true, file_text: true },
    tickets: 0,
    pull_requests: 0,
    pages: 0,
    pipelines: 0,
    files: 0,
    text_files: 0,
    kept_mb: 0,
    text_bytes: 0,
    repositories_read: 0,
    repositories: 0,
    left_out: {},
    kept_out,
  };
}

async function shown(answer: SearchSettings): Promise<void> {
  view = mount(TfSearchSection, {
    target,
    props: { read: () => Promise.resolve(answer), listen: () => Promise.resolve(() => {}) },
  });
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
}

/** The section's lines, a source and its kinds each. */
function keptOut(): string[] {
  const section = target.querySelector('section[aria-label="Kept out of search"]');
  if (section === null) return [];
  return [...section.querySelectorAll(".tf-stg-row")].map((row) => row.textContent?.replace(/\s+/g, " ").trim() ?? "");
}

test("a source whose adapter keeps kinds out of search is listed with their plural labels", async () => {
  await shown(settings([{ source: "Orchestra prod", kinds: ["Messages", "Traces"] }]));

  expect(keptOut()).toEqual(["Orchestra prod Messages, Traces"]);
  expect(target.querySelector('section[aria-label="Kept out of search"] h2')?.textContent).toBe("Kept out of search");
});

test("a source that keeps every kind in adds no line, and with none the section is not drawn", async () => {
  await shown(settings([{ source: "Orchestra prod", kinds: ["Messages"] }]));
  expect(keptOut()).toEqual(["Orchestra prod Messages"]);
  unmount(view!);
  view = null;

  await shown(settings([]));
  expect(target.querySelector('section[aria-label="Kept out of search"]')).toBeNull();
  expect(target.querySelector('section[aria-label="Everything also matches"]')).not.toBeNull();
});
