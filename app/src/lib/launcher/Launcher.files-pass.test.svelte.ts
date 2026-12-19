/**
 * The files pass under the launcher's results (#3004): said where an answer looked through files and repositories are still
 * owed a read, under the last row, and with no read of the launcher's own.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { LauncherHome, SearchHit, SearchQuery, SearchResponse } from "../ipc";
import { createFilesPass } from "./files-pass.svelte";
import Launcher from "./Launcher.svelte";
import { createScope } from "./scope.svelte";

let target: HTMLElement;
let app: ReturnType<typeof mount> | undefined;
/** Every call the launcher made of its ports, by name. */
let calls: string[] = [];

const HOME = { recent: [], favourites: [], sources: [], pending_writes: 0, notes_shown: true } as unknown as LauncherHome;

function hit(n: number): SearchHit {
  return { entity_id: `gitea:repo-${n}`, kind: "repo", source_id: "gitea", updated_at: null, synced_at: "2026-12-16T11:56:00Z", path: null, state: null, title: `payout-${n}`, rank: 1, snippet: [], excerpts: [] };
}

function response(raw: string, rows: number, kinds: string[], sources: string[]): SearchResponse {
  return {
    interpreted: { text: raw, prefix: null, filters: { sources, kinds, updated_within_days: null, mine: false, authors: [] }, unknown_tokens: [], left_out_tokens: [] },
    groups: rows === 0 ? [] : [{ kind: "repo", label: "Repository", plural: "Repositories", monogram: "RP", total: rows, hits: Array.from({ length: rows }, (_, n) => hit(n)) }],
    total: rows,
    took_ms: 3,
    coverage: [],
    order: "whole",
  };
}

/** The launcher open over `pass`, its answers holding `rows` rows of `kinds`' filter. */
function open(pass: ReturnType<typeof createFilesPass>, { titles = false, rows = 3, kinds = [] as string[], sources = [] as string[] } = {}) {
  const kept = new Map([["knobas.launcher.scope", titles ? "titles" : "everything"]]);
  app = mount(Launcher, {
    target,
    props: {
      open: true,
      places: [],
      onnavigate: () => {},
      onclose: () => {},
      ontimer: undefined,
      pass,
      scope: createScope(() => ({ getItem: (key: string) => kept.get(key) ?? null, setItem: () => {}, removeItem: () => {} })),
      ports: {
        search: async (query: SearchQuery) => (calls.push("search"), response(query.raw, rows, kinds, sources)),
        launcherHome: async () => (calls.push("launcherHome"), HOME),
      },
    },
  });
  flushSync();
}

const list = () => target.querySelector<HTMLElement>('[role="listbox"][aria-label="Results"]')!;
const foot = () => list().querySelector<HTMLElement>(".tf-ln-pass");
async function type(text: string) {
  const input = target.querySelector("input")!;
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await vi.advanceTimersByTimeAsync(500);
  flushSync();
}

beforeEach(() => {
  calls = [];
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance", "requestAnimationFrame", "cancelAnimationFrame"] });
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  vi.useRealTimers();
  target.remove();
});

test("while repositories are owed the last thing under the results says how many are read, and it goes with the last", async () => {
  const pass = createFilesPass();
  pass.heard({ source_id: "gitea", done: 12, owed: 52 });
  open(pass);
  await type("payout");

  expect(foot()!.textContent?.trim()).toBe("Files of 52 repositories still to read");
  expect(list().lastElementChild).toBe(foot());

  pass.heard({ source_id: "gitea", done: 64, owed: 0 });
  flushSync();
  expect(foot()!.textContent?.trim()).toBe("");
  // Its room stays: a list scrolled to its end doesn't slip.
  expect(list().lastElementChild).toBe(foot());
});

test("the line stands through the next key's answer, in every frame", async () => {
  const pass = createFilesPass();
  pass.heard({ source_id: "gitea", done: 12, owed: 52 });
  open(pass);
  await type("payout");
  const input = target.querySelector("input")!;
  input.value = "payouts";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  for (let ms = 0; ms < 300; ms += 4) {
    await vi.advanceTimersByTimeAsync(4);
    flushSync();
    expect(list().querySelector(".tf-ln-pass .tf-prog"), `${ms} ms after the key`).not.toBeNull();
  }
  expect(calls.filter((call) => call === "search").length).toBeGreaterThan(1);
});

test("an answer that finds nothing says so, and that files are still being read", async () => {
  const pass = createFilesPass();
  pass.heard({ source_id: "gitea", done: 0, owed: 1 });
  open(pass, { rows: 0 });
  await type("payout");
  expect(list().textContent).toContain("Nothing matches");
  expect(foot()!.textContent?.trim()).toBe("Files of 1 repository still to read");
});

test("a pass over within 400 ms draws no bar", async () => {
  const pass = createFilesPass();
  open(pass);
  await type("payout");
  pass.heard({ source_id: "gitea", done: 62, owed: 2 });
  await vi.advanceTimersByTimeAsync(399);
  flushSync();
  expect(list().querySelector(".tf-prog")).toBeNull();
  pass.heard({ source_id: "gitea", done: 64, owed: 0 });
  await vi.advanceTimersByTimeAsync(1_000);
  flushSync();
  expect(list().querySelector(".tf-prog")).toBeNull();
});

test("nothing is said where files weren't looked through: the board, Titles, a filter with no repositories in it", async () => {
  const pass = createFilesPass();
  pass.heard({ source_id: "gitea", done: 12, owed: 52 });
  open(pass);
  await vi.advanceTimersByTimeAsync(500);
  flushSync();
  expect(foot()).toBeNull();
  // The board's own read and no other: the pass is never asked for.
  expect(calls).toEqual(["launcherHome"]);
  unmount(app!);

  open(pass, { titles: true });
  await type("payout");
  expect(foot()).toBeNull();
  unmount(app!);

  open(pass, { kinds: ["ticket"] });
  await type("payout");
  expect(foot()).toBeNull();
  unmount(app!);

  open(pass, { sources: ["jira"] });
  await type("payout");
  expect(foot()).toBeNull();
});
