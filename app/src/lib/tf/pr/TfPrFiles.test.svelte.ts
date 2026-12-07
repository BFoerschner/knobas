/**
 * *Files changed* (#842, R-8.17), mounted over stand-in reads shaped like
 * `knobas-source-gitea`'s *Files* section (`view/pr.rs`): the file list and
 * its filter, *Viewed* through its two commands, threads under their lines
 * and the outdated apart, and a `+` that keeps a comment pending.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { DiffFile, SourceView } from "../../ipc/entity";
import { createPendingComments, type PendingCommentStore } from "../../detail/view/pending-comments.svelte";
import type { QueuedWrite, WriteOpPayload } from "../../ipc/sources";
import { forgetEchoes } from "../queued.svelte";
import TfPrFiles from "./TfPrFiles.svelte";

const PR = "gitea:tidewater/payout-service#142";

const RETRY: DiffFile = {
  path: "src/sepa/retry.rs",
  old_path: null,
  change: "modified",
  additions: 2,
  deletions: 1,
  hunks: [
    {
      header: "@@ -1,3 +1,4 @@",
      lines: [
        { kind: "context", old: 1, new: 1, text: "use std::time::Duration;" },
        { kind: "del", old: 2, new: null, text: "pub const JITTER: f64 = 0.2;" },
        { kind: "add", old: null, new: 2, text: "pub const JITTER: f64 = 0.1;" },
        { kind: "context", old: 3, new: 3, text: "" },
      ],
    },
    { header: "@@ -20,2 +21,3 @@", lines: [{ kind: "add", old: null, new: 21, text: "let jitter = rng.gen_range(-JITTER..JITTER);" }] },
  ],
  truncated: false,
  threads: [
    {
      side: "new",
      line: 21,
      outdated: false,
      comments: [{ author: "jonas", body: "Should the jitter be bounded?", at: null }],
      id: "4088",
      resolved_by: null,
      replies: true,
    },
    { side: "new", line: 8, outdated: true, comments: [{ author: "priya", body: "Ten attempts is **a lot**.", at: null }], id: "4060", resolved_by: null, replies: false },
  ],
};
const NOTE: DiffFile = {
  path: "docs/backoff.md",
  old_path: null,
  change: "added",
  additions: 1,
  deletions: 0,
  hunks: [{ header: "@@ -0,0 +1 @@", lines: [{ kind: "add", old: null, new: 1, text: "# Backoff" }] }],
  truncated: false,
  threads: [],
};

function filesView(commentable = true): SourceView {
  return {
    sections: [
      {
        id: "files",
        title: "Files",
        count: 2,
        deferred: false,
        blocks: [{ type: "diff", files: [RETRY, NOTE], truncated: false, commentable: commentable ? { write_op: "submit_review", reply: null, resolve: null, head: null } : null, gone: [] }],
      },
    ],
    actions: [],
  };
}

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
/** The reader's name at the source. */
let reader: string | null = null;
let pending: PendingCommentStore;
let viewed: string[];
let asked: (string | null)[];

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  pending = createPendingComments(() => null);
  viewed = [];
  asked = [];
  sent = [];
  refreshed = [];
  stored = new Map();
});

afterEach(() => {
  forgetEchoes();
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

/**
 * The ticks as the app keeps them (`knobas_core::viewed`, #2276): by the
 * blob a file held when ticked, or by the head where its diff named none.
 */
let stored: Map<string, string | null>;
const viewedNow = (blobs: Record<string, string>) =>
  [...stored].filter(([path, blob]) => (blob === null ? !(path in blobs) : blobs[path] === blob)).map(([path]) => path).sort();

/** What `submit_write` was handed, and the `item:refreshed` handler the page listens with. */
let sent: WriteOpPayload[];
let refreshed: ((event: { payload: unknown }) => void)[];

async function draw(answer: SourceView | (() => SourceView) = filesView(), writes: boolean | Record<string, SourceView> = false) {
  /** Other sections' answers by section id (#2273): a pick's compare, a file at a sha. */
  const others = typeof writes === "object" ? writes : {};
  for (const path of viewed) if (!stored.has(path)) stored.set(path, null);
  view = mount(TfPrFiles, {
    target,
    props: {
      prId: PR,
      me: reader,
      entityView: async (id: string, section: string | null) => {
        asked.push(id === PR ? section : `${id} ${section}`);
        return (section !== null && others[section]) || (typeof answer === "function" ? answer() : answer);
      },
      // A pick reads its diff local-first (Spec 6 of the review of spec #2234): here the source's compare answers it.
      rangeDiff: async (id: string, base: string, head: string, ignoreWhitespace: boolean) => {
        asked.push(`${id} range:${base}...${head}${ignoreWhitespace ? " -w" : ""}`);
        const block = others[`compare:${base}...${head}`]?.sections[0]?.blocks.find((b) => b.type === "diff");
        if (block?.type !== "diff") throw { code: "not_found", message: "no such compare" };
        return { files: block.files, truncated: block.truncated, range: block.range ?? null, read_at: "source" as const };
      },
      viewedFiles: async (_id: string, blobs: Record<string, string>) => viewedNow(blobs),
      setViewed: async (_id: string, path: string, on: boolean, blobs: Record<string, string>) => {
        if (on) stored.set(path, blobs[path] ?? null);
        else stored.delete(path);
        viewed = viewedNow(blobs);
        return [...viewed];
      },
      pending,
      submitWrite: writes === true
        ? async (payload: WriteOpPayload) => {
            sent.push(payload);
            return { id: sent.length, state: "pending" } as QueuedWrite;
          }
        : null,
      listen: async (event: string, handler: (event: { payload: unknown }) => void) => {
        if (event === "item:refreshed") refreshed.push(handler);
        return () => {};
      },
      follower: { follow: () => () => {} },
    },
  });
  await settle();
}

async function settle() {
  for (let n = 0; n < 4; n += 1) {
    await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  flushSync();
}

const squash = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const cards = () => [...target.querySelectorAll<HTMLElement>(".tf-diff")];
/** A file's card: the diffs follow the tree's order, so `docs/` comes first. */
const card = (path: string) => cards().find((one) => one.dataset["file"]?.endsWith(path));
const RETRY_CARD = () => card("retry.rs");

/** The files at a head: each file's blob, and the commentable diff's head, as Gitea's *Files* section answers. */
function at(head: string, blobs: { retry: string; note: string }, threads: DiffFile["threads"] = RETRY.threads, resolve = true): SourceView {
  const base = filesView();
  const block = base.sections[0]!.blocks[0]!;
  if (block.type !== "diff") throw new Error("a diff");
  block.files = [
    { ...RETRY, blob: blobs.retry, threads },
    { ...NOTE, blob: blobs.note },
  ];
  block.commentable = { write_op: "submit_review", reply: "reply_to_thread", resolve: resolve ? "resolve_thread" : null, head };
  return base;
}

test("#2277: Reply… queues a reply on the thread's line, drawn queued until the read after it holds it", async () => {
  let reply: string | null = null;
  const thread = () => [
    {
      ...RETRY.threads[0]!,
      comments: [...RETRY.threads[0]!.comments, ...(reply === null ? [] : [{ author: "knobas", body: reply, at: null }])],
    },
    RETRY.threads[1]!,
  ];
  await draw(() => at("c90d11", { retry: "1111111", note: "2222222" }, thread()), true);
  const card = RETRY_CARD()!;
  [...card.querySelectorAll<HTMLButtonElement>(".tf-thread button")].find((b) => b.textContent === "Reply…")!.click();
  flushSync();
  const box = card.querySelector<HTMLTextAreaElement>(".tf-thread textarea")!;
  box.value = "Bounded to ±10 % now.";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  [...card.querySelectorAll<HTMLButtonElement>(".tf-thread button")].find((b) => b.textContent === "Reply")!.click();
  await settle();
  expect(sent).toEqual([
    {
      ReplyToThread: {
        entity: PR,
        thread: "4088",
        comment: { path: "src/sepa/retry.rs", line: 21, side: "new", body: "Bounded to ±10 % now." },
      },
    },
  ]);
  expect(squash(card.querySelector(".tf-thread"))).toBe("jonas Should the jitter be bounded? You Queued Bounded to ±10 % now. Reply… Resolve");

  // The write landed: its refresh reads the files again, and the reply is the source's now.
  reply = "Bounded to ±10 % now.";
  for (const hear of refreshed) hear({ payload: { entity_id: PR, write_id: 1 } });
  await settle();
  expect(asked).toEqual(["files", "files"]);
  expect(squash(RETRY_CARD()!.querySelector(".tf-thread"))).toBe("jonas Should the jitter be bounded? knobas Bounded to ±10 % now. Reply… Resolve");
});
