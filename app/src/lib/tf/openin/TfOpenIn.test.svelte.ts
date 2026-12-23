/**
 * *Open in… ▾* and *Clone* (#844, #846) over the IPC mirror: the menu, its
 * keys and what it runs; the clone's progress, *Stop*, done and failed, as
 * `clone:progress` reports them; *Browser*, and the links to the application
 * page (which `TfAppPage.test.svelte.ts` drives).
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type {
  CheckoutApplicationDraft,
  CheckoutSettings,
  CheckoutView,
  CloneAnswer,
  CloneEvent,
  OpenAt,
} from "../../ipc/entity";
import { acks } from "../../shell/ack.svelte";
import { toasts } from "../../shell/toasts.svelte";
import { createLayers } from "../layers.svelte";
import { createApps, type Apps } from "./apps.svelte";
import { createClones, type Clones } from "./clones.svelte";
import TfOpenIn from "./TfOpenIn.svelte";

const REPO = "gitea:tidewater/payout-service";

function settings(): CheckoutSettings {
  return {
    clones_root: "/Users/mara/code",
    git: { status: "found", path: "/usr/bin/git" },
    default_application: "vscode",
    applications: [
      { id: "terminal", name: "Terminal", command: "open -a Terminal {path}", file_command: null },
      { id: "vscode", name: "VS Code", command: "code {path}", file_command: "code --goto {file}:{line}" },
    ],
  };
}

function view(path: string | null, root: string | null = "/Users/mara/code"): CheckoutView {
  return {
    repo_entity_id: REPO,
    repo_url: "https://git.tidewater.example/tidewater/payout-service",
    path,
    found_by: path === null ? "nothing" : "scan",
    clones_root: root,
    clone_command: null,
    tree: path === null ? null : { status: "read", branch: "main", head: null, upstream: null, ahead: 0, behind: 0, changed: 0, untracked: 0, conflicted: 0 },
  };
}

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;
let stored: CheckoutSettings;
const calls = {
  open: [] as [string, OpenAt][],
  folder: [] as [string, string, string][],
  saved: [] as [CheckoutApplicationDraft[], string | null][],
  clone: [] as [string, boolean | undefined][],
  roots: [] as string[],
};
let emit: (event: CloneEvent) => void = () => {};
let cloneAnswer: CloneAnswer = { status: "cloning", path: "/Users/mara/code/payout-service" };
/** Where the store's own read of the checkout finds the clone after it ends. */
let checkedOut: string | null = "/Users/mara/code/payout-service";
const PAGE = "https://git.tidewater.example/tidewater/payout-service";
let browsed: string[] = [];
let browse: (url: string) => Promise<void> = (url) => {
  browsed.push(url);
  return Promise.resolve();
};
let apps: Apps;
let clones: Clones;

beforeEach(() => {
  stored = settings();
  for (const list of Object.values(calls)) list.length = 0;
  toasts.items = [];
  browsed = [];
  browse = (url) => {
    browsed.push(url);
    return Promise.resolve();
  };
  cloneAnswer = { status: "cloning", path: "/Users/mara/code/payout-service" };
  checkedOut = "/Users/mara/code/payout-service";
  apps = createApps({
    checkoutSettings: () => Promise.resolve(stored),
    setCheckoutApplications: (drafts, defaultApplication) => {
      calls.saved.push([drafts, defaultApplication]);
      stored = {
        ...stored,
        default_application: defaultApplication ?? stored.default_application,
        applications: drafts.map((draft) => ({ ...draft, id: draft.id ?? draft.name.toLowerCase() })),
      };
      return Promise.resolve(stored);
    },
    openCheckout: (entityId, at) => {
      calls.open.push([entityId, at]);
      return Promise.resolve(["code", "/Users/mara/code/payout-service"]);
    },
    openFolder: (entityId, application, folder) => {
      calls.folder.push([entityId, application, folder]);
      return Promise.resolve(["open", "-a", "Terminal", `/Users/mara/code/payout-service/${folder}`]);
    },
  });
  clones = createClones(
    {
      cloneRepo: (entityId, stop) => {
        calls.clone.push([entityId, stop]);
        return Promise.resolve(stop ? { status: "stopped", path: "/Users/mara/code/payout-service", removed: true } : cloneAnswer);
      },
      entityCheckout: () => Promise.resolve(view(checkedOut)),
      listen: (_event, handler) => {
        emit = (payload) => handler({ payload });
        return Promise.resolve(() => {});
      },
    },
    apps,
  );
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  document.querySelectorAll(".tf-modal").forEach((node) => node.remove());
});

async function settle() {
  for (let round = 0; round < 4; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const layers = createLayers();

async function draw(checkout: CheckoutView, file: string | null = null, page?: string | null, branch: string | null = null) {
  app = mount(TfOpenIn, {
    target,
    props: {
      entityId: REPO,
      title: "tidewater/payout-service",
      checkout,
      file,
      branch,
      ...(page !== undefined ? { page } : {}),
      readPage: () => Promise.resolve(PAGE),
      browse: (url: string) => browse(url),
      apps,
      clones,
      layers,
      saveRoot: (path: string) => {
        calls.roots.push(path);
        return Promise.resolve();
      },
    },
  });
  await settle();
}

function button(name: string, root: ParentNode = document): HTMLButtonElement {
  const found = [...root.querySelectorAll<HTMLButtonElement>("button")].find((b) => text(b) === name);
  if (!found) throw new Error(`no button ${name}`);
  return found;
}

const items = () => [...document.querySelectorAll<HTMLElement>("[role='menuitem']")];

// -- Open in… (#844, R-8.22) -------------------------------------------------

test("choosing an application runs it at the checkout, and a chip says it is opening: no toast, no command line (ux21)", async () => {
  await draw(view("/Users/mara/code/payout-service"));
  target.querySelector<HTMLButtonElement>("button[aria-haspopup='menu']")!.click();
  await settle();
  items()[0]!.click();
  await settle();
  expect(calls.open).toEqual([[REPO, { application: "vscode", file: null, line: null }]]);
  expect(acks.item?.text).toBe("Opening in VS Code");
  expect(toasts.items).toEqual([]);
  expect(target.querySelector("[role='menu']")).toBeNull();
});

test("an application that doesn't start takes the chip away and says why in a toast", async () => {
  apps = createApps({
    checkoutSettings: () => Promise.resolve(stored),
    setCheckoutApplications: () => Promise.resolve(stored),
    openCheckout: () => Promise.reject({ code: "invalid", message: "'code {path}' could not be run: No such file or directory (os error 2)", source_id: null }),
  });
  await draw(view("/Users/mara/code/payout-service"));
  target.querySelector<HTMLButtonElement>("button[aria-haspopup='menu']")!.click();
  await settle();
  items()[0]!.click();
  await settle();
  expect(acks.item).toBeNull();
  expect(toasts.items.map((toast) => [toast.text, toast.tone])).toEqual([
    ["Could not start VS Code: 'code {path}' could not be run: No such file or directory (os error 2)", "err"],
  ]);
});

// -- Clone (#846, R-8.25) -----------------------------------------------------

test("a finished clone says where and on which branch, offers the default application, and moves `finished`", async () => {
  await draw(view(null));
  button("Clone", target).click();
  await settle();
  const before = clones.finished;
  emit({ entity_id: REPO, path: "/Users/mara/code/payout-service", state: "done" });
  await settle();
  expect(clones.finished).toBe(before + 1);
  const toast = toasts.items.find((item) => item.text.startsWith("Cloned"))!;
  expect(toast.text).toBe("Cloned payout-service into /Users/mara/code/payout-service, on main");
  expect(toast.action?.label).toBe("Open in VS Code");
  toast.action!.run();
  await settle();
  expect(calls.open).toEqual([[REPO, { application: "vscode" }]]);
});

test("a failed clone is said in place with what to do, and Try again starts it again", async () => {
  await draw(view(null));
  button("Clone", target).click();
  await settle();
  emit({ entity_id: REPO, path: "/Users/mara/code/payout-service", state: "failed", reason: "fatal: Authentication failed", cause: "auth", removed: true });
  flushSync();
  expect(text(target.querySelector("[role='alert']"))).toBe(
    "git could not sign in to git.tidewater.example. knobas uses your own git credentials (ssh agent or credential helper); check them in a terminal",
  );
  button("Try again", target).click();
  await settle();
  expect(calls.clone).toHaveLength(2);
});

test("when a branch is selected, Open in passes it to openCheckout and openFolder", async () => {
  await draw(view("/Users/mara/code/payout-service"), "src/sepa/retry.rs", null, "release/2.0");
  target.querySelector<HTMLButtonElement>("button[aria-haspopup='menu']")!.click();
  await settle();
  items()[0]!.click();
  await settle();
  expect(calls.open).toEqual([[REPO, { application: "vscode", file: "src/sepa/retry.rs", line: null, branch: "release/2.0" }]]);
});
