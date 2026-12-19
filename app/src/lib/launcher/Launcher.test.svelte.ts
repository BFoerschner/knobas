/**
 * The launcher as a reader meets it: the overlay, its keyboard, and what a row
 * actually renders.
 *
 * The pieces that are pure — debounce, sequencing, selection — are pinned in
 * `session.test.svelte.ts`. What is here is everything that only exists once
 * there is a DOM: that source text stays text, that the group order on screen
 * is the backend's, that `Esc` unwinds one rung at a time and does not reach
 * the shell, and that `Tab` steals nothing.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { Excerpt, LauncherHome, Segment, SearchResponse } from "../ipc";
import type { StateChip } from "../ipc/entity";
import Launcher from "./Launcher.svelte";
import { DEBOUNCE_MS } from "./session.svelte";

const NOW = new Date("2026-08-25T12:00:00Z");

function hit(over: {
  entity_id: string;
  kind: string;
  title: string;
  source_id?: string;
  snippet?: Segment[];
  excerpts?: Excerpt[];
  synced_at?: string;
  path?: string | null;
  state?: StateChip | null;
  cell?: string;
}) {
  return {
    entity_id: over.entity_id,
    kind: over.kind,
    source_id: over.source_id ?? "jira",
    updated_at: null,
    synced_at: over.synced_at ?? "2026-08-25T11:56:00Z",
    path: over.path ?? null,
    state: over.state ?? null,
    ...(over.cell === undefined ? {} : { cell: over.cell }),
    title: over.title,
    rank: 1,
    snippet: over.snippet ?? [],
    excerpts: over.excerpts ?? [],
  };
}

/** Three groups in the engine's fixed order, so the DOM order means something. */
function response(over: Partial<SearchResponse> = {}): SearchResponse {
  return {
    interpreted: {
      text: "sepa",
      prefix: null,
      filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] },
      unknown_tokens: [],
      left_out_tokens: [],
    },
    groups: [
      {
        kind: "ticket",
        label: "Ticket",
        plural: "Tickets",
        monogram: "TK",
        total: 42,
        hits: [
          hit({
            entity_id: "jira:PAY-231",
            kind: "ticket",
            title: "Retry failed SEPA payouts",
            snippet: [
              { text: "the ", hit: false },
              { text: "SEPA", hit: true },
              { text: " batch", hit: false },
            ],
          }),
        ],
      },
      {
        kind: "pr",
        label: "Pull request",
        plural: "Pull requests",
        monogram: "PR",
        total: 1,
        hits: [hit({ entity_id: "gitea:acme/svc#142", kind: "pr", title: "Backoff", source_id: "gitea" })],
      },
      {
        kind: "build",
        label: "Build",
        plural: "Builds",
        monogram: "BU",
        total: 1,
        hits: [hit({ entity_id: "teamcity:1187", kind: "build", title: "#1187", source_id: "teamcity" })],
      },
    ],
    total: 44,
    took_ms: 7,
    coverage: [],
    order: "whole",
    ...over,
  };
}

const HOME: LauncherHome = {
  recent: [
    {
      entity_id: "jira:PAY-240",
      kind: "ticket",
      source_id: "jira",
      title: "Reconcile mandates",
      updated_at: null,
      synced_at: "2026-08-25T11:58:00Z",
      path: null,
      state: null,
    },
  ],
  favourites: [],
  sources: [],
  pending_writes: 0,
  notes_shown: true,
};

let target: HTMLDivElement;
let app: Record<string, unknown> | undefined;

function open(props: Record<string, unknown> = {}) {
  app = mount(Launcher, {
    target,
    props: {
      open: true,
      onnavigate: () => {},
      onclose: () => {},
      // Spelled out rather than omitted: `ontimer` is required so a shell
      // cannot drop it silently, and a fixture with no timer says so.
      ontimer: undefined,
      now: NOW,
      ports: {
        search: async () => response(),
        launcherHome: async () => HOME,
      },
      ...props,
    },
  });
  flushSync();
  return app;
}

/**
 * Let the injected promises settle and the DOM catch up.
 *
 * **Three of what, and why that is not the hazard #86 was.** The count here is
 * a count of **microtask** turns, and a microtask turn is a step down a
 * promise chain rather than an interval of time: every promise these tests
 * await is made by an already-resolved value — an injected `ports.search`, a
 * `vi.mock` factory — so three turns is either always enough or never enough,
 * and a loaded machine cannot change which. `App.test.svelte.ts` had a fixed
 * budget of **macrotask** ticks waiting on a real `await import()`, and that
 * is a time budget wearing a count's clothes: how long module resolution takes
 * is a property of the machine, so the budget lost the race 2 runs in 6 under
 * a parallel fan-out (#86). Nothing in this file dynamically imports anything.
 *
 * The 90 ms debounce is not a counterexample: `setTimeout` is fake in this
 * file, and {@link debounced} moves its clock past the debounce, so no test
 * waits on the wall clock (#2048). The same reading applies to the other
 * microtask-count `settle()` helpers in this repo (`SourcesView`,
 * `Diagnostics`, `AddSource`): none of the components they drive
 * dynamically imports anything either.
 */
async function settle() {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
}

/**
 * Past the session's debounce, and the search it sends settled. The debounce
 * is the only timer the launcher arms, so the fake clock moving 90 ms on is
 * the whole wait (#2048; it was a real 120 ms sleep).
 */
async function debounced() {
  vi.advanceTimersByTime(DEBOUNCE_MS);
  await settle();
}

function press(key: string, options: KeyboardEventInit = {}) {
  const input = target.querySelector("input");
  const event = new KeyboardEvent("keydown", {
    key,
    bubbles: true,
    cancelable: true,
    ...options,
  });
  input?.dispatchEvent(event);
  flushSync();
  return event;
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  vi.useRealTimers();
  target.remove();
});
/**
 * Roadmap §4 gotcha 7, as a rendered fact rather than as a source scan.
 *
 * `house-rules.test.ts` refuses `{@html}` anywhere in the app, which is the
 * *rule*. This is the *thing*: a title and a snippet segment carrying markup
 * come out of the DOM as characters, with no element behind them. A row that
 * reached for `innerHTML` in some other way — a `setHTML`, an SVG
 * `foreignObject`, a future refactor — would pass the source scan and fail
 * here.
 */
test("markup in source text is rendered as characters, not as elements", async () => {
  const nasty = '<script>alert(1)</script><img src=x onerror="alert(2)">';
  open({
    ports: {
      launcherHome: async () => HOME,
      search: async () =>
        response({
          groups: [
            {
              kind: "ticket",
              label: "Ticket",
              plural: "Tickets",
              monogram: "TK",
              total: 1,
              hits: [
                hit({
                  entity_id: "jira:XSS-1",
                  kind: "ticket",
                  title: nasty,
                  snippet: [
                    { text: '<b onclick="steal()">', hit: false },
                    { text: nasty, hit: true },
                  ],
                }),
              ],
            },
          ],
        }),
    },
  });
  await settle();
  target.querySelector("input")!.value = "xss";
  target.querySelector("input")!.dispatchEvent(new Event("input", { bubbles: true }));
  await debounced();

  const row = target.querySelector(".tf-ln-res");
  expect(row, "the hit rendered").not.toBeNull();
  expect(row!.textContent).toContain("<script>alert(1)</script>");
  expect(row!.textContent).toContain('onerror="alert(2)"');
  // Nothing was parsed: no element the text merely *looks* like exists.
  expect(target.querySelectorAll("script")).toHaveLength(0);
  expect(target.querySelectorAll("img")).toHaveLength(0);
  expect(target.querySelectorAll("b")).toHaveLength(0);
});

test("Enter on a row navigates to its address and closes the overlay", async () => {
  const onnavigate = vi.fn();
  const onclose = vi.fn();
  open({ onnavigate, onclose });
  await settle();
  target.querySelector("input")!.value = "sepa";
  target.querySelector("input")!.dispatchEvent(new Event("input", { bubbles: true }));
  await debounced();

  press("ArrowDown");
  press("Enter");
  await settle();

  // The second row is the PR, and its key carries a `#` and a `/` — both of
  // which have to survive the address or the PR page opens on nothing.
  expect(onnavigate).toHaveBeenCalledWith("#/pr/gitea%3Aacme%2Fsvc%23142");
  expect(onclose).toHaveBeenCalledTimes(1);
  expect(target.querySelector(".tf-launch")).toBeNull();
});

/** Type a query and let the debounce and the injected search settle. */
async function search(text: string) {
  target.querySelector("input")!.value = text;
  target.querySelector("input")!.dispatchEvent(new Event("input", { bubbles: true }));
  await debounced();
}

const PASTED = "https://jira.example/browse/PAY-231";

/**
 * Story 9: *"a link from chat is one paste away from its detail"*.
 *
 * The seam is the whole overlay: text into the box, and the address the shell
 * is handed out. What the shell then does with that address is the shell's,
 * which is the same division every other row in this component follows.
 */
test("a pasted link that resolves opens the entity it names", async () => {
  const navigated: string[] = [];
  const closed = vi.fn();
  open({
    onnavigate: (hash: string) => navigated.push(hash),
    onclose: closed,
    ports: {
      search: async () => response(),
      launcherHome: async () => HOME,
      resolveUrl: async () => ({ entity_id: "jira:PAY-231", kind: "ticket" }),
    },
  });
  await settle();
  await search(PASTED);

  // The ticket-first shell's job, never the rooms UI's `#/ticket/…` (#1085).
  expect(navigated).toEqual(["#/ticket/jira%3APAY-231"]);
  expect(closed, "the overlay gets out of the way first").toHaveBeenCalled();
});

function typeInBox(raw: string) {
  const input = target.querySelector("input")!;
  input.value = raw;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

test("a rejected search shows the reason, never 'Nothing matches'", async () => {
  open({
    ports: {
      launcherHome: async () => HOME,
      search: async () => {
        throw { code: "internal", message: "index is rebuilding" };
      },
    },
  });
  await settle();
  typeInBox("sepa");
  await debounced();
  expect(target.textContent).toContain("index is rebuilding");
  expect(target.textContent).not.toContain("Nothing matches");
});

