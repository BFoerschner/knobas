/**
 * The pull request page (#841, R-8.15, R-8.16, R-8.20), mounted over stand-in
 * reads: the header and its toolbar, the tabs and their counts, Overview with
 * its checks and *Ready to merge?*, Conversation and its comment box, and
 * Commits. What the source's view holds is
 * `knobas-source-gitea`'s (`view/pr.rs`, its tests and `gitea-live`); here
 * it is a stand-in shaped like it.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type {
  CheckoutView,
  EntityDetail,
  EntityRow,
  Fact,
  SourceView,
  ViewAction,
  ViewRow,
} from "../../ipc/entity";
import type { WriteOpPayload } from "../../ipc/sources";
import { createPendingComments, type PendingCommentStore } from "../../detail/view/pending-comments.svelte";
import { health } from "../../shell/health.svelte";
import { toasts } from "../../shell/toasts.svelte";
import type { Hear, WriteFollower } from "../../shell/follow-write";
import { forgetEchoes } from "../queued.svelte";
import TfPr, { type PrPorts } from "./TfPr.svelte";
import { echoFollower } from "../echo-events.fixture";

const REPO = "gitea:tidewater/payout-service";
const PR = `${REPO}#142`;
const C1 = `${REPO}@c90d11e4a7b2`;
const C2 = `${REPO}@a41f2c08d3e9`;
const RUN = "teamcity:Payout_IntegrationTests#1187";
const RUN_URL = "https://ci.example.test/build/1187";

function row(entity_id: string, kind: string, title: string, extra: Partial<EntityRow> = {}): EntityRow {
  return {
    entity_id,
    kind,
    source_id: "gitea",
    title,
    updated_at: "2026-08-22T10:30:00Z",
    synced_at: "2026-08-22T14:30:00Z",
    path: null,
    state: null,
    ...extra,
  };
}

const fact = (label: string, value: string, tone: Fact["tone"] = null): Fact => ({ label, value, tone });
const vrow = (entity_id: string | null, title: string, chip: string | null, tone: ViewRow["tone"] = null, meta: string | null = null, url: string | null = null): ViewRow => ({
  entity_id,
  title,
  meta,
  tone,
  chip,
  url,
});

function action(write_op: string, label: string, extra: Partial<ViewAction> = {}): ViewAction {
  return {
    write_op,
    label,
    fields: [],
    confirm: null,
    primary: false,
    danger: false,
    disabled: null,
    with_settings: false,
    values: {},
    entity: null,
    line_comments: "none",
    ...extra,
  } as ViewAction;
}

const EDIT = action("edit_pull_request", "Edit…", {
  fields: [
    { name: "title", label: "Title", kind: { type: "text", suggestions: [] }, value: "SEPA retry", required: true, placeholder: null },
    { name: "body", label: "Description", kind: { type: "long_text" }, value: "Closes PAY-231.", required: false, placeholder: null },
  ],
});
const CLOSE = action("edit_pull_request", "Close", {
  values: { state: "closed" },
  danger: true,
  confirm: "Close feature/PAY-231-sepa-retry → main without merging it?",
});
const UPDATE = action("update_pull_request_branch", "Update branch…", {
  confirm: "Bring feature/PAY-231-sepa-retry up to date with main?",
  fields: [
    {
      name: "style",
      label: "How",
      kind: { type: "choice", options: [{ value: "merge", label: "Merge main in" }, { value: "rebase", label: "Rebase onto main" }] },
      value: null,
      required: true,
      placeholder: null,
    },
  ],
});
const MERGE = action("merge_pull_request", "Merge…", { primary: true, disabled: "1 of 2 required approvals" });
const COMMENT = action("comment", "Comment…");

function prView(actions: ViewAction[] = [COMMENT, EDIT, CLOSE, UPDATE, MERGE], state = "open"): SourceView {
  return {
    sections: [
      {
        id: "overview",
        title: "Overview",
        count: null,
        deferred: false,
        blocks: [
          {
            type: "facts",
            facts: [
              fact("State", state, state === "open" ? "info" : "muted"),
              fact("Author", "mara"),
              fact("Branches", "feature/PAY-231-sepa-retry → main"),
              fact("Mergeable", "no: 1 of 2 required approvals", "warn"),
              fact("Approvals", "1 of 2", "warn"),
              fact("Conflicts", "none with main", "ok"),
              fact("Review", "approved by priya", "ok"),
            ],
          },
          {
            type: "entities",
            title: "Checks",
            rows: [
              vrow(null, "Payout_IntegrationTests #1187", "failure", "err", "41 passed, 1 failed", RUN_URL),
              vrow(null, "Payout_Lint #904", "success", "ok", null, "https://ci.example.test/build/904"),
            ],
          },
          { type: "text", text: "Retries SEPA payouts.", markdown: true },
        ],
      },
      { id: "files", title: "Files", count: 3, deferred: true, blocks: [] },
      {
        id: "commits",
        title: "Commits",
        count: 2,
        deferred: false,
        blocks: [
          {
            type: "entities",
            title: null,
            rows: [vrow(C1, "PAY-231: jitter in backoff", "c90d11e4a7", null, "mara · 2h"), vrow(C2, "PAY-231 backoff jitter", "a41f2c08d3", null, "mara · 6h")],
          },
        ],
      },
      {
        id: "conversation",
        title: "Conversation",
        count: 2,
        deferred: false,
        blocks: [
          { type: "facts", facts: [fact("jonas", "2026-08-22 09:30"), fact("Review", "commented")] },
          { type: "text", text: "Should the jitter be bounded?", markdown: true },
          { type: "facts", facts: [fact("mara", "2026-08-22 10:20")] },
          { type: "text", text: "Bounded to ±10 %.", markdown: true },
        ],
      },
    ],
    actions,
  };
}

function detail(author: string): EntityDetail {
  return {
    row: row(PR, "pr", "SEPA retry with exponential backoff", { path: "tidewater/payout-service", state: { text: "open", tone: "info" } }),
    author,
    links: [],
    source: { id: "gitea", display_name: "Tidewater Gitea", adapter_kind: "gitea", enabled: true },
    refreshes: true,
    deleted_at: null,
  } as unknown as EntityDetail;
}

const CLONED: CheckoutView = {
  repo_entity_id: REPO,
  repo_url: null,
  path: "/Users/mara/code/payout-service",
  found_by: "scan",
  clones_root: "/Users/mara/code",
  clone_command: null,
  tree: { status: "read", branch: "feature/PAY-231-sepa-retry", head: null, upstream: null, ahead: 0, behind: 0, changed: 1, untracked: 0, conflicted: 0 },
};

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
let writes: WriteOpPayload[];
let pending: PendingCommentStore;

beforeEach(() => {
  writes = [];
  pending = createPendingComments(() => null);
  target = document.createElement("div");
  document.body.appendChild(target);
});

/** What a page queued is held for the session (#1424), and each test is one. */
afterEach(() => {
  forgetEchoes();
  health.replace([]);
  if (view) unmount(view);
  view = null;
  target.remove();
  location.hash = "";
});

function ports(over: Partial<PrPorts> & { pr?: SourceView; author?: string; checkout?: CheckoutView } = {}): PrPorts {
  return {
    getEntity: async () => detail(over.author ?? "mara"),
    entityView: async () => over.pr ?? prView(),
    listEntities: async () => ({ rows: [row(REPO, "repo", "tidewater/payout-service"), row("gitea:tidewater/ledger", "repo", "tidewater/ledger")], total: 2 }) as never,
    entityCheckout: async () => over.checkout ?? CLONED,
    resolveUrl: async (url) => (url === RUN_URL ? { entity_id: RUN, kind: "build" } : null),
    listSources: async () => [{ id: "gitea", config: { username: "mara" } }] as never,
    submitWrite: async (payload) => {
      writes.push(payload);
      return {} as never;
    },
    prViewedFiles: async () => [],
    setPrFileViewed: async () => [],
    ...over,
  };
}

async function draw(rest: string[], with_: PrPorts = ports(), follower?: WriteFollower) {
  view = mount(TfPr, { target, props: { ready: true, rest, back: { hash: "#/code", name: "Code" }, ports: with_, pending, ...(follower ? { follower } : {}) } });
  await settle();
}

async function settle() {
  for (let n = 0; n < 6; n += 1) {
    await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  flushSync();
}

const text = (selector: string) => target.querySelector(selector)?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const button = (name: string) =>
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === name) ??
  [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === name);

const chipRow = () => [...target.querySelectorAll(".tf-tabs .tf-chip")].map((c) => c.textContent?.trim());

test("Edit sends only what changed, and the header says an edit is queued", async () => {
  await draw([PR]);
  button("Edit…")!.click();
  flushSync();
  const title = document.querySelector<HTMLInputElement>(".tf-formgrid input[type=text]")!;
  expect(title.value).toBe("SEPA retry");
  title.value = "SEPA retry with backoff";
  title.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  [...document.querySelectorAll<HTMLButtonElement>(".tf-dialog footer button")].find((b) => b.textContent?.trim() === "Save changes")!.click();
  await settle();
  expect(writes).toEqual([{ EditPullRequest: { entity: PR, title: "SEPA retry with backoff", body: null, state: null } }]);
  expect(document.querySelector(".tf-dialog")).toBeNull();
  expect(text(".tf-tabs")).toContain("Saving edit, queued");
});

const mergeAction = (disabled: string | null) =>
  action("merge_pull_request", "Merge…", {
    primary: true,
    disabled,
    confirm: "Merge feature/PAY-231-sepa-retry into main?",
    fields: [
      {
        name: "style",
        label: "Style",
        kind: {
          type: "choice",
          options: [
            { value: "merge", label: "Merge commit" },
            { value: "rebase", label: "Rebase" },
            { value: "squash", label: "Squash" },
          ],
        },
        value: null,
        required: true,
        placeholder: null,
      },
      { name: "delete_branch", label: "Delete branch after merge", kind: { type: "flag" }, value: "true", required: false, placeholder: null },
      {
        name: "message",
        label: "Squash commit message",
        kind: { type: "text", suggestions: [] },
        value: "SEPA retry with exponential backoff (#142)",
        required: false,
        placeholder: null,
      },
    ],
  });

const dialogButton = (name: string) =>
  [...document.querySelectorAll<HTMLButtonElement>(".tf-dialog footer button")].find((b) => b.textContent?.trim() === name)!;

/** Queue a close through Close's dialog. */
async function queueClose() {
  button("Close…")!.click();
  flushSync();
  dialogButton("Close pull request").click();
  await settle();
}

const holdOf = (name: string) => {
  const b = button(name)!;
  return [b.getAttribute("aria-disabled"), b.title];
};

const chips = () => [...target.querySelectorAll(".tf-fhead .tf-sub .tf-chip, .tf-tabs .tf-chip")].map((c) => c.textContent?.trim());

test("a close the queue refuses drops its chip and its holds, and says why", async () => {
  let hear: Hear = () => {};
  const follower: WriteFollower = {
    follow: (_id, h) => {
      hear = h;
      return () => {};
    },
  };
  const numbered = ports({
    pr: prView([COMMENT, EDIT, CLOSE, mergeAction(null)]),
    submitWrite: async (payload) => {
      writes.push(payload);
      return { id: 31 } as never;
    },
  });
  await draw([PR], numbered, follower);
  await queueClose();
  expect(holdOf("Merge…")).toEqual(["true", "Closing, queued"]);
  hear({ id: 31, state: "refused", detail: "403 Forbidden" } as never);
  flushSync();
  expect(chips()).toEqual(["Open"]);
  expect(holdOf("Merge…")).toEqual([null, ""]);
  expect(toasts.items.at(-1)!.text).toBe("Close was refused: 403 Forbidden");
});

test("the same choice pressed twice is two writes, and the page stays drawn (F-261, the key of F-257)", async () => {
  const label = action("source_action", "Add label", {
    values: { id: "add_label" },
    fields: [{ name: "label", label: "Label", kind: { type: "choice", options: [{ value: "backport", label: "backport" }] }, value: null, required: true, placeholder: null }],
  });
  let id = 0;
  await draw(
    [PR],
    ports({
      pr: prView([EDIT, UPDATE, label, mergeAction(null)]),
      submitWrite: async (payload) => {
        writes.push(payload);
        return { id: ++id } as never;
      },
    }),
    echoFollower().follower,
  );
  for (const n of [1, 2]) {
    button("Add label…")!.click();
    flushSync();
    document.querySelector<HTMLInputElement>(".tf-formgrid input[value=backport]")!.click();
    flushSync();
    dialogButton("Add label").click();
    await settle();
    expect(chipRow()).toEqual(Array.from({ length: n }, () => "Add label backport, queued"));
  }
  // The app's own write keeps one chip, whatever was chosen in its dialog.
  for (const n of [1, 2]) {
    button("Update branch…")!.click();
    flushSync();
    document.querySelector<HTMLInputElement>(".tf-formgrid input[value=merge]")!.click();
    flushSync();
    dialogButton("Update branch").click();
    await settle();
    expect(chipRow().filter((chip) => chip?.startsWith("Updating branch"))).toEqual(["Updating branch, queued"]);
    expect(writes.length).toBe(2 + n);
  }
  expect(text("h1")).toContain("SEPA retry");
});

