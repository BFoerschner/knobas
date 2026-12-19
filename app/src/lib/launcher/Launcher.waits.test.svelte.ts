/**
 * Between a key and its answer (2026-11-16,
 * `docs/decisions/2026-11-16-two-letters-by-names-and-keys-wait-for-their-answer.md`): the list keeps what it drew
 * until the answer to the box's text lands, a wait is said only once it has lasted, and a key that acts on a row
 * waits for the answer, so what a row of keys opens does not depend on how fast it was typed.
 *
 * Driven through the box with a search whose every answer the test lets through by hand, over a board that holds a
 * row: the row Enter would open if it did not wait.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { LauncherHome, SearchHit, SearchQuery, SearchResponse } from "../ipc";
import Launcher from "./Launcher.svelte";
import { createScope } from "./scope.svelte";
import { DEBOUNCE_MS } from "./session.svelte";

let target: HTMLElement;
let app: ReturnType<typeof mount> | undefined;

function hit(raw: string, n: number): SearchHit {
  return {
    entity_id: `jira:${raw.toUpperCase()}-${n}`,
    kind: "ticket",
    source_id: "jira",
    updated_at: null,
    synced_at: "2026-08-25T11:56:00Z",
    path: null,
    state: null,
    title: `${raw} ticket ${n}`,
    rank: 1,
    snippet: [],
    excerpts: [],
  };
}

/** `rows` tickets named after what was typed. */
function response(raw: string, rows: number): SearchResponse {
  return {
    interpreted: {
      text: raw,
      prefix: null,
      filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] },
      unknown_tokens: [],
      left_out_tokens: [],
    },
    groups: rows === 0 ? [] : [{ kind: "ticket", label: "Ticket", plural: "Tickets", monogram: "TK", total: rows, hits: Array.from({ length: rows }, (_, n) => hit(raw, n)) }],
    total: rows,
    took_ms: 3,
    coverage: [],
    order: "whole",
  };
}

/** A board with one row: what the empty box draws, and what must never open for words. */
const HOME = {
  recent: [{ entity_id: "jira:OLD-1", kind: "ticket", source_id: "jira", title: "A recent ticket", updated_at: null, synced_at: "2026-08-25T11:58:00Z", path: null, state: null }],
  favourites: [],
  sources: [],
  pending_writes: 0,
  notes_shown: true,
} as unknown as LauncherHome;


interface Asked {
  raw: string;
  answer: (rows?: number) => void;
  fail: () => void;
}

/** Mounts the launcher open, under *Titles*; each search waits in `asked` until the test answers it. */
function open(props: Record<string, unknown> = {}, launcherHome: () => Promise<LauncherHome> = async () => HOME) {
  const asked: Asked[] = [];
  const onnavigate = vi.fn();
  const onclose = vi.fn();
  const kept = new Map<string, string>([["knobas.launcher.scope", "titles"]]);
  app = mount(Launcher, {
    target,
    props: {
      open: true,
      places: [],
      onnavigate,
      onclose,
      ontimer: undefined,
      scope: createScope(() => ({
        getItem: (key: string) => kept.get(key) ?? null,
        setItem: (key: string, value: string) => void kept.set(key, value),
        removeItem: (key: string) => void kept.delete(key),
      })),
      ports: {
        search: (query: SearchQuery) =>
          new Promise<SearchResponse>((resolve, reject) => {
            asked.push({
              raw: query.raw,
              answer: (rows = 3) => resolve(response(query.raw, rows)),
              fail: () => reject({ code: "internal", message: "index is rebuilding" }),
            });
          }),
        launcherHome,
      },
      ...props,
    },
  });
  flushSync();
  return { asked, onnavigate, onclose };
}

async function settle() {
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
  flushSync();
}

const input = () => target.querySelector("input")!;

/** A key into the box, with no turn after it: its answer is owed. */
function type(text: string) {
  input().value = text;
  input().dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

function press(key: string) {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
  input().dispatchEvent(event);
  flushSync();
  return event;
}

const list = () => target.querySelector<HTMLElement>('[role="listbox"][aria-label="Results"]')!;
const text = () => list().textContent ?? "";

beforeEach(() => {
  // The clock too: whether a key is asked at once or waits for the keys to pause is read off `Date.now()`, and a
  // test that types two keys "at once" on a loaded machine would otherwise find them 90 ms apart.
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  vi.useRealTimers();
  target.remove();
});

test("a search that fails opens nothing for the keys that waited, and one that finds nothing has no row to open", async () => {
  const { asked, onnavigate, onclose } = open();
  await settle();
  type("p");
  press("Enter");
  asked[0]!.fail();
  await settle();
  expect(onnavigate).not.toHaveBeenCalled();
  expect(target.textContent).toContain("index is rebuilding");

  type("zz");
  vi.advanceTimersByTime(DEBOUNCE_MS);
  press("Enter");
  asked.at(-1)!.answer(0);
  await settle();
  expect(onnavigate).not.toHaveBeenCalled();
  expect(onclose).not.toHaveBeenCalled();
  expect(text()).toContain("Nothing matches");
});

