/**
 * *Open in… ▾* on a code object (#2274): the menu offers the applications
 * that accept the object and *Browser*, runs the one picked on the object,
 * and hands *Browser*'s page to the opener. *Diff tool* (#2275) is offered for
 * a range or a pull request whose two shas the checkout holds, and a pull
 * request's applications open its worktree (#2285).
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { CheckoutSettings, CheckoutView, OpenObject } from "../../ipc/entity";
import { acks } from "../../shell/ack.svelte";
import { toasts } from "../../shell/toasts.svelte";
import { createLayers } from "../layers.svelte";
import { createApps, type Apps } from "./apps.svelte";
import TfOpenObject from "./TfOpenObject.svelte";

const REPO = "gitea:tidewater/payout-service";
const WEB = "https://git.tidewater.example/tidewater/payout-service";

function settings(): CheckoutSettings {
  return {
    clones_root: "/Users/mara/code",
    git: { status: "found", path: "/usr/bin/git" },
    default_application: "vscode",
    applications: [
      { id: "terminal", name: "Terminal", command: "open -a Terminal {path}", file_command: null },
      { id: "tig", name: "Tig", command: "tig -C {path}", file_command: null, commit_command: "tig -C {path} show {sha}" },
      {
        id: "vscode",
        name: "VS Code",
        command: "code {path}",
        file_command: "code --goto {file}:{line}",
        range_command: "code --diff {base} {head}",
      },
    ],
  };
}

function view(path: string | null): CheckoutView {
  return {
    repo_entity_id: REPO,
    repo_url: WEB,
    path,
    found_by: path === null ? "nothing" : "scan",
    clones_root: "/Users/mara/code",
    clone_command: null,
    tree: null,
  };
}

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;
let apps: Apps;
let checkoutPath: string | null;
let pageOf: (object: OpenObject) => string | null;
const calls = {
  objects: [] as [string, string | null, OpenObject][],
  opened: [] as string[],
  pages: [] as OpenObject[],
  diffs: [] as [string, string][],
};
/** The shas this test's checkout holds; the Diff tool is offered for two of them. */
let local: string[];
/** What `open_diff_tool` refuses with, or `null` when it starts. */
let diffRefusal: unknown = null;

beforeEach(() => {
  for (const list of Object.values(calls)) list.length = 0;
  toasts.items = [];
  checkoutPath = "/Users/mara/code/payout-service";
  local = [];
  pageOf = (object) => (object.kind === "commit" ? `${WEB}/commit/${object.sha}` : null);
  apps = createApps({
    checkoutSettings: () => Promise.resolve(settings()),
    setCheckoutApplications: () => Promise.resolve(settings()),
    openCheckout: () => Promise.reject(new Error("a code object never opens as a checkout")),
    openObject: (entityId, application, object) => {
      calls.objects.push([entityId, application, object]);
      return Promise.resolve(["tig", "-C", "/Users/mara/code/payout-service", "show", "c90d11e4a7b2"]);
    },
  });
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

async function settle() {
  for (let round = 0; round < 4; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const argvOf = (base: string, head: string) => ["git", "-C", "/Users/mara/code/payout-service", "difftool", "--dir-diff", "--gui", "--no-prompt", base, head, "--"];

async function openMenu(object: OpenObject, ends?: () => Promise<{ base: string; head: string } | null>) {
  app = mount(TfOpenObject, {
    target,
    props: {
      entityId: REPO,
      object,
      ...(ends ? { ends } : {}),
      apps,
      layers: createLayers(),
      ports: {
        entityCheckout: () => Promise.resolve(view(checkoutPath)),
        objectPage: (_entityId: string, asked: OpenObject) => {
          calls.pages.push(asked);
          return Promise.resolve(pageOf(asked));
        },
        openExternal: (url: string) => {
          calls.opened.push(url);
          return Promise.resolve();
        },
        diffTool: (_entityId: string, base: string, head: string) =>
          Promise.resolve(local.includes(base.replace(/\^$/, "")) && local.includes(head) ? argvOf(base, head) : null),
        openDiffTool: (_entityId: string, base: string, head: string) => {
          calls.diffs.push([base, head]);
          return diffRefusal === null ? Promise.resolve(argvOf(base, head)) : Promise.reject(diffRefusal);
        },
      },
    },
  });
  await settle();
  const face = target.querySelector<HTMLButtonElement>("button[aria-haspopup=menu]")!;
  expect(face.className).toContain("tf-ghost");
  face.click();
  await settle();
}

/** What opens the object: every entry but the two links each *Open in…* ends with. */
const items = () => [...target.querySelectorAll<HTMLButtonElement>("button[role=menuitem]")];
const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";

const COMMIT: OpenObject = { kind: "commit", sha: "c90d11e4a7b2" };

test("an application runs on the object, and Browser opens the object's page", async () => {
  await openMenu(COMMIT);
  items()[0]!.click();
  await settle();
  expect(calls.objects).toEqual([[REPO, "tig", COMMIT]]);
  // A chip says it is opening, named by the commit's short sha; no toast, no command line (ux21).
  expect(acks.item?.text).toBe("Opening c90d11e in Tig");
  expect(toasts.items).toEqual([]);

  target.querySelector<HTMLButtonElement>("button[aria-haspopup=menu]")!.click();
  await settle();
  items().find((item) => text(item.querySelector("b")) === "Browser")!.click();
  await settle();
  expect(calls.opened).toEqual([`${WEB}/commit/c90d11e4a7b2`]);
  expect(acks.item?.text).toBe("Opening in the browser");
});

test("a Diff tool that doesn't start takes the chip away and says why in a toast", async () => {
  local = ["7be0e4f15c60", "c90d11e4a7b2"];
  diffRefusal = { code: "invalid", message: "git difftool could not be run: no diff tool is set", source_id: null };
  try {
    await openMenu({ kind: "range", base: "7be0e4f15c60^", head: "c90d11e4a7b2" });
    items()[1]!.click();
    await settle();
    expect(acks.item).toBeNull();
    expect(toasts.items.map((toast) => [toast.text, toast.tone])).toEqual([["Could not start the Diff tool: git difftool could not be run: no diff tool is set", "err"]]);
  } finally {
    diffRefusal = null;
  }
});

