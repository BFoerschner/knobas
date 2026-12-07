/**
 * The application page (PR #2479, 2026-11-13, in place of #844's dialog): the
 * fields and placeholders, *It will run* filled from a repository picked on
 * this disk, *Try it* (only a saved template runs, ADR-0016, #1643) and its
 * take-back on leaving, *Save*, *Remove* and the way back.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { CheckoutApplicationDraft, CheckoutSettings, EntityRow, OpenObject } from "../../ipc/entity";
import { toasts } from "../../shell/toasts.svelte";
import { pageContext } from "../kept-pages.svelte";
import { appPagePlace } from "./app-page";
import { createApps, type Apps } from "./apps.svelte";
import { forgetAppDrafts } from "./app-drafts.svelte";
import TfAppPage from "./TfAppPage.svelte";
import type { TryReads } from "./try-reads";

const PAYOUT = "gitea:tidewater/payout-service";
const LEDGER = "gitea:tidewater/ledger";
const ROOT = "C:\\Users\\Tëst Üser\\src";

function settings(): CheckoutSettings {
  return {
    clones_root: ROOT,
    git: { status: "found", path: "/usr/bin/git" },
    default_application: "vscode",
    applications: [
      { id: "terminal", name: "Terminal", command: "wt -d {path}", file_command: null },
      { id: "vscode", name: "VS Code", command: "code.cmd {path}", file_command: "code.cmd --goto {file}:{line}" },
    ],
  };
}

const row = (entityId: string): EntityRow => ({ entity_id: entityId, title: entityId.slice("gitea:".length), source_id: "gitea" }) as EntityRow;

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;
let stored: CheckoutSettings;
let saved: [CheckoutApplicationDraft[], string | null][];
let opened: [string, string, OpenObject][];
let left: number;
let shown: boolean;
let checkouts: Record<string, string | null>;
let holdSave: Promise<void> | null;
let apps: Apps;

const reads: TryReads = {
  repos: () => Promise.resolve([row(PAYOUT), row(LEDGER), row("gitea:tidewater/not-here")]),
  checkouts: (ids) => Promise.resolve(ids.map((entityId) => ({ entityId, path: checkouts[entityId] ?? null, clonesRoot: ROOT }))),
  files: () => Promise.resolve(["Cargo.toml", "README.md", "src/lib.rs"]),
  commits: () =>
    Promise.resolve([
      { sha: "c90d11e4a7b2", title: "Retry the payout once" },
      { sha: "7be0e4f15c60", title: "Read the ledger" },
    ]),
  prs: () => Promise.resolve([{ id: `${PAYOUT}#142`, number: 142, title: "Idempotent retry window" }]),
  prEnds: () => Promise.resolve({ base: "main", head: "feature/retry" }),
  page: () => Promise.resolve(null),
};

/** The window's storage, which this test environment has none of. */
function memoryStorage(): Storage {
  const items = new Map<string, string>();
  return {
    get length() {
      return items.size;
    },
    clear: () => items.clear(),
    getItem: (key) => items.get(key) ?? null,
    key: (index) => [...items.keys()][index] ?? null,
    removeItem: (key) => void items.delete(key),
    setItem: (key, value) => void items.set(key, String(value)),
  };
}

beforeEach(() => {
  vi.stubGlobal("localStorage", memoryStorage());
  stored = settings();
  saved = [];
  opened = [];
  left = 0;
  shown = true;
  holdSave = null;
  checkouts = { [PAYOUT]: `${ROOT}\\payout-service`, [LEDGER]: `${ROOT}\\ledger` };
  toasts.items = [];
  forgetAppDrafts();
  apps = createApps({
    checkoutSettings: () => Promise.resolve(stored),
    setCheckoutApplications: async (drafts, defaultApplication) => {
      saved.push([drafts, defaultApplication]);
      if (holdSave) await holdSave;
      stored = {
        ...stored,
        default_application: defaultApplication,
        applications: drafts.map((draft) => ({
          id: draft.id ?? draft.name.toLowerCase(),
          name: draft.name,
          command: draft.command,
          file_command: draft.file_command ?? null,
          ...(draft.commit_command ? { commit_command: draft.commit_command } : {}),
          ...(draft.pull_request_command ? { pull_request_command: draft.pull_request_command } : {}),
        })),
      };
      return stored;
    },
    openCheckout: () => Promise.resolve([]),
    openObject: (entityId, application, object) => {
      opened.push([entityId, application ?? "", object]);
      return Promise.resolve(["ran"]);
    },
  });
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target?.remove();
  vi.unstubAllGlobals();
});

async function settle() {
  for (let round = 0; round < 6; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";

async function draw(address: string) {
  const at = appPagePlace(address.replace(/^#\/settings\//, "").split("/").map(decodeURIComponent))!;
  app = mount(TfAppPage, { target, props: { at, apps, reads, leave: () => (left += 1) }, context: pageContext(() => shown) });
  await settle();
}

function field(id: string): HTMLInputElement {
  return target.querySelector<HTMLInputElement>(`#tf-app-${id}`)!;
}

function type(id: string, value: string) {
  const input = field(id);
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

function button(name: string): HTMLButtonElement {
  const found = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => text(b) === name);
  if (!found) throw new Error(`no button ${name}`);
  return found;
}

/** The line under a command: what it will run, or what it waits for. */
function line(id: string): string {
  return text(field(id).closest(".tf-appcmd")!.querySelector(".tf-apprun code, .tf-apprun .tf-dim"));
}

test("adding: placeholders insert, It will run fills the repository it came from, the warnings speak, and Add saves the whole list and goes back", async () => {
  await draw("#/settings/checkouts/add/gitea%3Atidewater%2Fpayout-service");
  expect(text(target.querySelector("h1"))).toBe("Add an application");
  expect(target.querySelector<HTMLSelectElement>("#tf-app-repo")!.value).toBe(PAYOUT);
  const add = button("Add application");
  expect(add.disabled).toBe(true);
  expect(text(target.querySelector(".tf-dwhy"))).toBe("Name it, and give its command.");

  type("name", "MyGitViewer");
  type("command", "MyGitViewer");
  expect([...target.querySelectorAll(".tf-banner[role='status']")].map(text)).toEqual([
    "The command has no {path}, so the program won’t know which repository to open.",
  ]);
  field("command").focus();
  field("command").dispatchEvent(new FocusEvent("focus"));
  button("{path} the checkout folder").click();
  await settle();
  expect(field("command").value).toBe("MyGitViewer {path}");
  // Filled as the backend runs it: the Windows checkout is one argument, in double quotes.
  expect(line("command")).toBe('MyGitViewer "C:\\Users\\Tëst Üser\\src\\payout-service"');
  expect(target.querySelectorAll(".tf-banner[role='status']")).toHaveLength(0);

  add.click();
  await settle();
  expect(saved).toHaveLength(1);
  expect(saved[0]![0].map((draft) => [draft.id, draft.name, draft.command])).toEqual([
    ["terminal", "Terminal", "wt -d {path}"],
    ["vscode", "VS Code", "code.cmd {path}"],
    [null, "MyGitViewer", "MyGitViewer {path}"],
  ]);
  expect(saved[0]![1]).toBe("vscode");
  expect(toasts.items.map((toast) => toast.text)).toContain("Added MyGitViewer. It is in every Open in… menu.");
  expect(left).toBe(1);
});

test("Remove takes it out at once, with Undo on its toast, and goes back", async () => {
  await draw("#/settings/checkouts/app/vscode");
  button("Remove").click();
  await settle();
  expect(saved.at(-1)![0].map((draft) => draft.id)).toEqual(["terminal"]);
  const toast = toasts.items.find((item) => item.text === "Removed VS Code")!;
  expect(toast.action?.label).toBe("Undo");
  expect(left).toBe(1);
  toast.action!.run();
  await settle();
  expect(saved.at(-1)).toEqual([
    [
      { id: "terminal", name: "Terminal", command: "wt -d {path}", file_command: null, commit_command: null, range_command: null, pull_request_command: null, api_command: null },
      { id: "vscode", name: "VS Code", command: "code.cmd {path}", file_command: "code.cmd --goto {file}:{line}", commit_command: null, range_command: null, pull_request_command: null, api_command: null },
    ],
    "vscode",
  ]);
});
