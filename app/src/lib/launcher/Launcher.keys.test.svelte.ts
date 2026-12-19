/**
 * Keys (#2429, spec #2419 stories 43 to 48): ⌘B on a selected action, or
 * *Assign key…* on a saved list, opens the panel that shows the keys as they
 * are pressed; Enter or OK keeps them, Backspace clears, Esc and Cancel leave
 * things as they were, and the box's own chords are refused. A bound action
 * chord runs the action on the selected row of its kind, opening the sheet
 * first for a flow or the link; a bound list chord applies the list.
 *
 * Driven through the keyboard with fake ports and a key store over a fake
 * backend that keeps what it is told; the assertions are what is drawn, what
 * was written and what ran.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { ActionKey, LauncherHome, ListKey, SearchHit, SearchQuery, SearchResponse } from "../ipc";
import type { CheckoutSettings, ViewAction } from "../ipc/entity";
import { acks } from "../shell/ack.svelte";
import { reset as resetToasts, toasts } from "../shell/toasts.svelte";
import Launcher from "./Launcher.svelte";
import { createKeys } from "./keys.svelte";
import { DEBOUNCE_MS } from "./session.svelte";

let target: HTMLElement;
let app: ReturnType<typeof mount> | undefined;

const HITS: Record<string, Partial<SearchHit> & { kind: string; entity_id: string; title: string }> = {
  ticket: { kind: "ticket", entity_id: "jira:PAY-231", title: "Retry failed SEPA payouts" },
  pr: { kind: "pr", entity_id: "gitea:acme/svc#142", title: "Backoff", source_id: "gitea", path: "acme/svc" },
  repo: { kind: "repo", entity_id: "gitea:acme/svc", title: "acme/svc", source_id: "gitea" },
  list: { kind: "list", entity_id: "sepa-payouts", title: "sepa payouts", source_id: "list", path: "#t sepa" },
};

function response(raw: string): SearchResponse {
  const one = HITS[raw.trim()];
  const hits = one ? [{ source_id: "jira", updated_at: null, synced_at: "2026-08-25T11:56:00Z", path: null, state: null, rank: 1, snippet: [], ...one } as SearchHit] : [];
  return {
    interpreted: { text: raw.trim(), prefix: null, filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] }, unknown_tokens: [], left_out_tokens: [] },
    groups: one ? [{ kind: one.kind, label: one.kind, plural: `${one.kind}s`, monogram: "XX", total: 1, hits }] : [],
    total: hits.length,
    took_ms: 1,
    coverage: [],
    order: "whole",
  };
}

const HOME = { recent: [], favourites: [], sources: [], pending_writes: 0, notes_shown: true } as unknown as LauncherHome;

const APPS = {
  applications: [
    { id: "idea", name: "IntelliJ", command: "idea {path}", file_command: null },
    { id: "code", name: "VS Code", command: "code {path}", file_command: null },
  ],
  default_application: "code",
} as unknown as CheckoutSettings;

const JOB = { entityId: "jira:PAY-999", label: "PAY-999" };

/** A backend that keeps the keys it is told, by the tables' rules: one chord per list, one per action on a kind. */
function keyBackend(lists: { list_id: string; chord: string }[] = [], actions: ActionKey[] = []) {
  const backend = {
    lists: [...lists],
    actions: [...actions],
    keys: vi.fn(async () => ({
      lists: backend.lists.map((key): ListKey => ({ ...key, label: "sepa payouts", text: "#t sepa" })),
      actions: [...backend.actions],
    })),
    bindListKey: vi.fn(async (listId: string, chord: string | null) => {
      backend.lists = [...backend.lists.filter((key) => key.list_id !== listId && key.chord !== chord), ...(chord ? [{ list_id: listId, chord }] : [])];
    }),
    bindActionKey: vi.fn(async (kind: string, actionId: string, chord: string | null) => {
      backend.actions = [
        ...backend.actions.filter((key) => key.kind !== kind || (key.action_id !== actionId && key.chord !== chord)),
        ...(chord ? [{ kind, chord, action_id: actionId }] : []),
      ];
    }),
  };
  return backend;
}

function mountIt(backend = keyBackend()) {
  const calls = {
    navigate: vi.fn(),
    createLink: vi.fn(async () => ({})),
    submitWrite: vi.fn(async () => ({})),
    openCheckout: vi.fn(async () => ["code", "/src/svc"]),
    branches: vi.fn(async () => [{ name: "main", isDefault: true }]),
    mergeAction: vi.fn(async (): Promise<ViewAction | null> => null),
    checkoutSettings: vi.fn(async () => APPS),
    backend,
  };
  app = mount(Launcher, {
    target,
    props: {
      open: true,
      // These tests type a kind's word to reach its row; *Go to* has its own.
      places: [],
      onnavigate: calls.navigate,
      onclose: () => {},
      ontimer: vi.fn(),
      openEntity: JOB,
      keys: createKeys(backend),
      ports: { search: async (query: SearchQuery) => response(query.raw), launcherHome: async () => HOME },
      sheetPorts: {
        createLink: calls.createLink,
        submitWrite: calls.submitWrite as never,
        copyText: vi.fn(async () => {}),
        openCheckout: calls.openCheckout,
        checkoutSettings: calls.checkoutSettings,
        repoOf: vi.fn(async () => "gitea:acme/svc"),
        branches: calls.branches,
        linkSets: vi.fn(async () => []),
        mergeAction: calls.mergeAction,
      },
    },
  });
  flushSync();
  return calls;
}

async function settle() {
  for (let i = 0; i < 8; i += 1) await Promise.resolve();
  flushSync();
}

const input = () => target.querySelector("input")!;

async function type(text: string) {
  input().value = text;
  input().dispatchEvent(new Event("input", { bubbles: true }));
  vi.advanceTimersByTime(DEBOUNCE_MS);
  await settle();
}

function press(key: string, options: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options });
  input().dispatchEvent(event);
  flushSync();
  return event;
}

/** A chord as a keyboard sends it: the key's character and its code. */
function chord(letter: string, mods: KeyboardEventInit = { metaKey: true }) {
  const code = /^[0-9]$/.test(letter) ? `Digit${letter}` : `Key${letter.toUpperCase()}`;
  return press(mods.shiftKey ? letter.toUpperCase() : letter.toLowerCase(), { code, ...mods });
}

const lastToast = () => toasts.items.at(-1)?.text;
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
  resetToasts();
});

test("an action's chord runs it on the selected row of its kind without opening the sheet", async () => {
  const calls = mountIt(keyBackend([], [{ kind: "repo", chord: "⌘⇧O", action_id: "open-code" }]));
  await settle();
  await type("repo");
  expect(chord("o", { metaKey: true, shiftKey: true }).defaultPrevented).toBe(true);
  await settle();
  expect(calls.openCheckout).toHaveBeenCalledWith("gitea:acme/svc", { application: "code" });
  expect(acks.item?.text).toBe("Opening in VS Code");
  expect(lastToast()).toBeUndefined();
});
