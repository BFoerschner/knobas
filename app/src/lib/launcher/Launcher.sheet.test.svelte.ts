/**
 * The Tab sheet (#2426, spec #2419 stories 22-38): Tab lifts the selected row
 * under the box, the box narrows the row's actions, and each action is an
 * address or a write of the app. Driven through the keyboard with fake ports;
 * the assertions are what is drawn, where the launcher went and what it wrote.
 *
 * The search fixture answers a word with one hit of the kind it names
 * (`repo` → a repository), so each test types the kind it is about.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { LauncherHome, SearchHit, SearchQuery, SearchResponse } from "../ipc";
import type { CheckoutSettings, InboxItem, LinkSetDraft, LinkSetRow, ViewAction } from "../ipc/entity";
import { reset as resetToasts, toasts } from "../shell/toasts.svelte";
import Launcher from "./Launcher.svelte";
import { DEBOUNCE_MS } from "./session.svelte";

let target: HTMLElement;
let app: ReturnType<typeof mount> | undefined;

const HITS: Record<string, Partial<SearchHit> & { kind: string; entity_id: string; title: string }> = {
  ticket: { kind: "ticket", entity_id: "jira:PAY-231", title: "Retry failed SEPA payouts" },
  pr: { kind: "pr", entity_id: "gitea:acme/svc#142", title: "Backoff", source_id: "gitea", path: "acme/svc" },
  repo: { kind: "repo", entity_id: "gitea:acme/svc", title: "acme/svc", source_id: "gitea" },
  branch: { kind: "branch", entity_id: "gitea:acme/svc@main", title: "main", source_id: "gitea", path: "acme/svc" },
  pipeline: { kind: "pipeline", entity_id: "teamcity:Pay_Build", title: "Pay build", source_id: "teamcity" },
  monitor: { kind: "monitor", entity_id: "kuma:7", title: "payout-api", source_id: "kuma", cell: "http" },
  page: { kind: "page", entity_id: "confluence:ENG:SEPA", title: "SEPA design", source_id: "confluence" },
  view: { kind: "view", entity_id: "my-open", title: "My open", source_id: "view" },
  set: { kind: "set", entity_id: "payments", title: "Payments", source_id: "set" },
  list: { kind: "list", entity_id: "sepa-payouts", title: "sepa payouts", source_id: "list", path: "#t sepa" },
};

function response(raw: string): SearchResponse {
  const word = raw.trim();
  const inbox = word === "#i";
  const one = HITS[word];
  const hits = one
    ? [
        {
          source_id: "jira",
          updated_at: null,
          synced_at: "2026-08-25T11:56:00Z",
          path: null,
          state: null,
          rank: 1,
          snippet: [],
          ...one,
        } as SearchHit,
      ]
    : [];
  return {
    interpreted: {
      text: inbox ? "" : word,
      prefix: null,
      filters: { sources: [], kinds: inbox ? ["inbox"] : [], updated_within_days: null, mine: false, authors: [] },
      unknown_tokens: [],
      left_out_tokens: [],
    },
    groups: one ? [{ kind: one.kind, label: one.kind, plural: `${one.kind}s`, monogram: "XX", total: 1, hits }] : [],
    total: hits.length,
    took_ms: 1,
    coverage: [],
  };
}

const HOME = { recent: [], favourites: [], sources: [], pending_writes: 0, notes_shown: true } as unknown as LauncherHome;

const APPS: CheckoutSettings = {
  applications: [
    { id: "idea", name: "IntelliJ", command: "idea {path}", file_command: null },
    { id: "code", name: "VS Code", command: "code {path}", file_command: null },
  ],
  default_application: "code",
} as unknown as CheckoutSettings;

const LINE: InboxItem = {
  key: "failed_build:teamcity:1187",
  category: "failed_build",
  source_id: "teamcity",
  entity_id: "teamcity:1187",
  kind: "build",
  title: "Pay build failed",
  reason: "failed",
  occurred_at: "2026-08-25T11:00:00Z",
  snoozed_until: null,
} as unknown as InboxItem;

const JOB = { entityId: "jira:PAY-999", label: "PAY-999" };

/** A repository's branches as its Branches view lists them: not the default first, so the sheet puts it there. */
const BRANCHES = [
  { name: "feature/PAY-231-retry", isDefault: false },
  { name: "main", isDefault: true },
  { name: "release/2.1", isDefault: false },
];

function mountIt(props: Record<string, unknown> = {}) {
  const calls = {
    navigate: vi.fn(),
    timer: vi.fn(),
    createLink: vi.fn(async () => ({})),
    submitWrite: vi.fn(async () => ({})),
    ackAlert: vi.fn(async () => ({})),
    unackAlert: vi.fn(async () => ({})),
    copyText: vi.fn(async () => {}),
    openCheckout: vi.fn(async () => ["code", "/src/svc"]),
    repoOf: vi.fn(async () => "gitea:acme/svc"),
    clone: vi.fn(async () => {}),
    inboxAck: vi.fn(async () => {}),
    inboxUnack: vi.fn(async () => {}),
    inboxDone: vi.fn(async () => {}),
    branches: vi.fn(async (_repoId: string) => BRANCHES),
    // No sets unless a test gives some: the table's other rows stay as they were.
    linkSets: vi.fn(async (): Promise<LinkSetRow[]> => []),
    saveLinkSet: vi.fn(async (_draft: LinkSetDraft) => ({})),
    inboxSnooze: vi.fn(async (_key: string, _until: Date) => {}),
    mergeAction: vi.fn(async (_prId: string): Promise<ViewAction | null> => null),
    renameSmartList: vi.fn(async (_id: string, _label: string) => {}),
    deleteSmartList: vi.fn(async (_id: string) => {}),
    searched: [] as string[],
  };
  app = mount(Launcher, {
    target,
    props: {
      open: true,
      // These tests type a kind's word to reach its row; *Go to* has its own.
      places: [],
      onnavigate: calls.navigate,
      onclose: () => {},
      ontimer: calls.timer,
      openEntity: JOB,
      inbox: { count: 1, items: [LINE], actions: { [LINE.key]: ["rerun_build"] } },
      ports: {
        search: async (query: SearchQuery) => {
          calls.searched.push(query.raw);
          return response(query.raw);
        },
        launcherHome: async () => HOME,
        renameSmartList: calls.renameSmartList,
        deleteSmartList: calls.deleteSmartList,
      },
      sheetPorts: {
        createLink: calls.createLink,
        submitWrite: calls.submitWrite as never,
        ackAlert: calls.ackAlert,
        unackAlert: calls.unackAlert,
        copyText: calls.copyText,
        openCheckout: calls.openCheckout,
        checkoutSettings: async () => APPS,
        repoOf: calls.repoOf,
        clone: calls.clone,
        inboxAck: calls.inboxAck,
        inboxUnack: calls.inboxUnack,
        inboxDone: calls.inboxDone,
        branches: calls.branches,
        linkSets: calls.linkSets,
        saveLinkSet: calls.saveLinkSet,
        inboxSnooze: calls.inboxSnooze,
        mergeAction: calls.mergeAction,
      },
      ...props,
    },
  });
  flushSync();
  return calls;
}

async function settle() {
  for (let i = 0; i < 6; i += 1) await Promise.resolve();
  flushSync();
}

const input = () => target.querySelector("input")!;

async function type(text: string) {
  input().value = text;
  input().dispatchEvent(new Event("input", { bubbles: true }));
  vi.advanceTimersByTime(DEBOUNCE_MS);
  await settle();
}

/** Typing while the sheet is open: no debounce, nothing sent. */
function narrow(text: string) {
  input().value = text;
  input().dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

function press(key: string, options: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options });
  input().dispatchEvent(event);
  flushSync();
  return event;
}

/** Type `word`, wait for its row, and Tab onto it. */
async function sheetOn(word: string) {
  await type(word);
  press("Tab");
  await settle();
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
  resetToasts();
});

test("a second Enter while a write is out sends nothing", async () => {
  const calls = mountIt();
  await settle();
  await sheetOn("pipeline");
  narrow("run");
  press("Enter");
  press("Enter");
  await settle();
  expect(calls.submitWrite).toHaveBeenCalledTimes(1);
});

test("a failed write says why in a toast and keeps the sheet", async () => {
  const calls = mountIt();
  calls.submitWrite.mockRejectedValueOnce(new Error("source refused"));
  await settle();
  await sheetOn("pipeline");
  narrow("run");
  press("Enter");
  await settle();
  expect(toasts.items.at(-1)?.tone).toBe("err");
  expect(target.querySelector('[role="dialog"]')).not.toBeNull();
});
