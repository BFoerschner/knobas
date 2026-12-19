/**
 * An answer of the newest items and not the best matches says so (#3119): one quiet line under the last row, which is no
 * row itself, in the words of the scope the answer was asked in.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { AnswerOrder, LauncherHome, SearchHit, SearchQuery, SearchResponse } from "../ipc";
import { createFilesPass } from "./files-pass.svelte";
import Launcher from "./Launcher.svelte";
import { createScope } from "./scope.svelte";

const EVERYTHING = "Too many items match to rank them all. Matching names come first, then the newest of each kind. Add a word or a filter to get the best matches.";
const TITLES = "Too many names match to rank them all. These are the newest of each kind. Add a word or a filter to get the best matches.";

let target: HTMLElement;
let app: ReturnType<typeof mount> | undefined;

const HOME = { recent: [], favourites: [], sources: [], pending_writes: 0, notes_shown: true } as unknown as LauncherHome;

function hit(n: number): SearchHit {
  return { entity_id: `gitea:repo-${n}`, kind: "repo", source_id: "gitea", updated_at: null, synced_at: "2026-12-16T11:56:00Z", path: null, state: null, title: `payout-${n}`, rank: 1, snippet: [], excerpts: [] };
}

function response(raw: string, order: AnswerOrder, rows: number): SearchResponse {
  return {
    interpreted: { text: raw, prefix: null, filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] }, unknown_tokens: [], left_out_tokens: [] },
    groups: rows === 0 ? [] : [{ kind: "repo", label: "Repository", plural: "Repositories", monogram: "RP", total: rows, hits: Array.from({ length: rows }, (_, n) => hit(n)) }],
    total: rows,
    took_ms: 3,
    coverage: [],
    order,
  };
}

/** The launcher open in a scope, each query answered as `answer` says, after `waits` ms. */
function open(answer: (query: SearchQuery) => SearchResponse, { titles = false, waits = 0, pass = createFilesPass() } = {}) {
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
        search: async (query: SearchQuery) => {
          if (waits > 0) await new Promise((done) => setTimeout(done, waits));
          return answer(query);
        },
        launcherHome: async () => HOME,
      },
    },
  });
  flushSync();
}

const list = () => target.querySelector<HTMLElement>('[role="listbox"][aria-label="Results"]')!;
const said = () => list().querySelector<HTMLElement>(".tf-ln-order");
const words = () => said()?.textContent?.trim().replace(/\s+/g, " ") ?? null;

function key(text: string) {
  const input = target.querySelector("input")!;
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}
async function type(text: string) {
  key(text);
  await vi.advanceTimersByTimeAsync(500);
  flushSync();
}

beforeEach(() => {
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

test("an answer of the newest says so under the last row, above the files still to read, and is no row", async () => {
  const pass = createFilesPass();
  pass.heard({ source_id: "gitea", done: 12, owed: 52 });
  open((query) => response(query.raw, "newest", 40), { pass });
  await type("payout");

  expect(words()).toBe(EVERYTHING);
  const options = [...list().querySelectorAll('[role="option"]')];
  expect(options).toHaveLength(40);
  expect(options.at(-1)!.compareDocumentPosition(said()!)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  expect(said()!.nextElementSibling).toBe(list().querySelector(".tf-ln-pass"));
  expect(said()!.closest('[role="option"]')).toBeNull();
  expect(said()!.querySelector("button, a, [tabindex]")).toBeNull();
});

test("under Titles it speaks of names", async () => {
  open((query) => response(query.raw, "newest", 3), { titles: true });
  await type("payout");
  expect(words()).toBe(TITLES);
});

test("every match ranked, and letters answered by names, say nothing", async () => {
  for (const order of ["whole", "names"] as const) {
    open((query) => response(query.raw, order, 12));
    await type("pay");
    expect(list().querySelectorAll('[role="option"]'), order).toHaveLength(12);
    expect(said(), order).toBeNull();
    unmount(app!);
    app = undefined;
  }
});

test("as it comes and goes while somebody types, no row moves: it is after every one of them in every frame", async () => {
  open((query) => response(query.raw, query.raw === "ledger" ? "newest" : query.raw === "led" ? "names" : "whole", 40), { waits: 30 });
  let seen = 0;
  for (const text of ["led", "ledger", "ledger x", "ledger"]) {
    key(text);
    for (let ms = 0; ms < 400; ms += 4) {
      await vi.advanceTimersByTimeAsync(4);
      flushSync();
      const line = said();
      if (line === null) continue;
      seen += 1;
      const after = [...list().querySelectorAll('[role="option"]')].filter((option) => line.compareDocumentPosition(option) & Node.DOCUMENT_POSITION_FOLLOWING);
      expect(after, `${text}, ${ms} ms after the key`).toEqual([]);
      expect(list().querySelectorAll('[role="option"]').length, `${text}, ${ms} ms after the key`).toBe(40);
    }
    expect(said() !== null, text).toBe(text === "ledger");
  }
  expect(seen).toBeGreaterThan(0);
});

test("an arrow to the last row brings the line into sight, and an arrow or a pointer on another row doesn't move the list", async () => {
  open((query) => response(query.raw, "newest", 3));
  await type("payout");
  Object.defineProperty(list(), "scrollHeight", { value: 900, configurable: true });
  const down = async () => {
    target.querySelector("input")!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", code: "ArrowDown", bubbles: true, cancelable: true }));
    await vi.advanceTimersByTimeAsync(20);
    flushSync();
  };
  await down();
  expect(list().scrollTop).toBe(0);
  const options = [...list().querySelectorAll('[role="option"]')];
  options.at(-1)!.dispatchEvent(new Event("pointermove", { bubbles: true }));
  flushSync();
  expect(list().scrollTop).toBe(0);
  await down();
  expect(options.at(-1)!.getAttribute("aria-selected")).toBe("true");
  expect(list().scrollTop).toBe(900);
});

test("the words stay those of the answer on the screen until the other scope has answered", async () => {
  open((query) => response(query.raw, "newest", 3), { waits: 100 });
  await type("payout");
  expect(words()).toBe(EVERYTHING);
  [...target.querySelectorAll("button")].find((button) => button.textContent?.trim() === "Everything")!.click();
  flushSync();
  expect(words()).toBe(EVERYTHING);
  await vi.advanceTimersByTimeAsync(500);
  flushSync();
  expect(words()).toBe(TITLES);
});
