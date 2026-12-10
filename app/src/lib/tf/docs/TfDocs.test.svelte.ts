/**
 * Docs (#859): what a reader sees over the IPC mirror. The bridge is injected;
 * what the backend reads is `crates/knobas-app/tests/it/docs_ipc.rs`'s.
 */
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeAll, beforeEach, expect, type MockInstance, test, vi } from "vitest";

import type { DocBlock, DocPage, DocsTree, TableCell, WriteAsk } from "../../ipc/entity";
import type { QueuedWrite } from "../../ipc/sources";
import { credentialSaved } from "../../shell/credential-saved.svelte";
import type { WriteFollower } from "../../shell/follow-write";

import { installFindKey } from "../filter-keys";

import { forgetEchoes } from "../queued.svelte";

import { docViewModule } from "../render/doc/doc-module";

import TfDocs, { type DocsPorts } from "./TfDocs.svelte";

// A code block's views (API, Schema, XML view) load their code on the first press: held before the tests, as
// `TfFileViewer`'s are. A cold import of the XML view on a busy machine outlasted `vi.waitFor`'s second (#2604's gate, load 60).
// A code block's views load their component on the first press, and in jsdom (no worker) their engines load their model
// on the first call: the API view's `openapi`, the XSD view's `xsd-answer` and `xsd-known`, the XML view's `doc-model`.
// Cold, under load, any one of them outlasts `vi.waitFor`'s one second, so all are loaded
// before the first test (PR #2607; #2572's run).
beforeAll(async () => {
  await Promise.all([
    docViewModule(),
    import("../render/TfOasInline.svelte"),
    import("../render/xsd/TfXsdInline.svelte"),
    import("../../render/openapi"),
    import("../../render/xsd-answer"),
    import("../../render/xsd-known"),
    import("../../render/doc-model"),
  ]);
});

const TREE: DocsTree = {
  spaces: [
    {
      source_id: "confluence",
      source_name: "confluence",
      key: "OPS",
      name: "Operations",
      pages: [
        { entity_id: "confluence:1", title: "Ops home", parent: null },
        { entity_id: "confluence:2", title: "On-call handbook", parent: "confluence:1" },
      ],
    },
    { source_id: "confluence", source_name: "confluence", key: "ENG", name: "Engineering", pages: [{ entity_id: "confluence:9", title: "Eng home", parent: null }] },
  ],
  last_read: "confluence:2",
  for_you: [],
};

function text(t: string) {
  return { type: "text" as const, text: t, strong: false, emphasis: false, code: false };
}

function para(t: string): DocBlock {
  return { type: "paragraph", text: [text(t)] };
}

function cell(header: boolean, blocks: DocBlock[], colspan = 1, rowspan = 1): TableCell {
  return { header, blocks, colspan, rowspan };
}

const PAGE: DocPage = {
  entity_id: "confluence:2",
  source_id: "confluence",
  source_name: "Confluence",
  title: "On-call handbook",
  space: { key: "OPS", name: "Operations" },
  ancestors: [{ title: "Ops home", entity_id: "confluence:1" }],
  editor: "tomasz",
  editor_name: "Tomasz Wójcik",
  updated_at: "2026-07-02T09:00:00Z",
  web_url: "http://wiki.example/pages/2",
  readable: true,
  version: 31,
  labels: ["ops", "on-call"],
  blocks: [
    { type: "panel", kind: "warning", title: null, blocks: [{ type: "paragraph", text: [text("Old topology, see "), { type: "issue", key: "OPS-77", entity_id: "jira:OPS-77", title: "On-call runbook outdated", status: "To Do" }] }] },
    { type: "heading", level: 2, text: [text("Ledger")] },
    {
      type: "paragraph",
      text: [
        text("Ask "),
        { type: "mention", user: "mara", name: "Mara Lindqvist", me: true },
        text(" or "),
        { type: "mention", user: "priya", name: "Priya Nair", me: false },
        text(", see "),
        { type: "page_link", text: "the runbook", title: "Runbook", space: null, entity_id: "confluence:7" },
      ],
    },
    { type: "code", code: "select 1;", language: "sql" },
    { type: "table", rows: [[cell(true, [para("After")])], [cell(false, [para("15 min")])]] },
    { type: "placeholder", name: "roadmap" },
  ],
  comments: [{ id: "65700", author: "priya", author_name: "Priya Nair", at: "2026-08-19T10:00:00Z", blocks: [{ type: "paragraph", text: [text("Rewriting it.")] }] }],
  sent_comments: [],
  me: ["mara"],
  sections: [{ number: 1, text: null, refusal: "code" }],
  history: [],
  backlinks: [],
  work: [],
  writes: [],
  run_embeds: true,
};

const QUEUED: QueuedWrite = {
  id: 1,
  source_id: "confluence",
  entity_id: "confluence:2",
  op: "comment",
  payload: {} as QueuedWrite["payload"],
  target_snapshot: null,
  state: "pending",
  wait_reason: null,
  detail: null,
  queued_at: "2026-10-16T10:00:00Z",
  attempted_at: null,
  attempts: 0,
  held_snapshot: null,
  settled_at: null,
  source_enabled: true,
};

let target: HTMLDivElement;
let view: ReturnType<typeof mount> | null = null;

/** ⌘F's one ladder, which the shell installs. */
let stopFindKey = (): void => {};

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  stopFindKey = installFindKey();
});

/** What a page queued is held for the session (#1424), and each test is one. */
afterEach(() => {
  stopFindKey();
  forgetEchoes();
  if (view) unmount(view);
  view = null;
  target.remove();
});

function ports(over: Partial<DocsPorts> = {}): DocsPorts {
  return {
    docsTree: vi.fn(async () => TREE),
    docsPage: vi.fn(async () => PAGE),
    docsSearch: vi.fn(async () => null),
    docsExportMarkdown: vi.fn(async () => ({ file: "x.md", folder: "/d" })),
    docsEditSection: vi.fn(async () => QUEUED),
    docsCreatePage: vi.fn(async () => QUEUED),
    submitWrite: vi.fn(async () => QUEUED),
    visitEntity: vi.fn(async () => null),
    jobReach: vi.fn(async () => []),
    // The page's row is not read: no *Refresh*, no banner (#2136).
    getEntity: vi.fn(async (id: string) => Promise.reject({ code: "not_found", message: `${id} is not in the mirror`, source_id: null })),
    openExternal: vi.fn(async () => {}),
    copy: vi.fn(async () => {}),
    ...over,
  };
}

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

async function draw(rest: string[], io = ports(), follower?: WriteFollower): Promise<DocsPorts> {
  const props = $state({ ready: true, rest, job: null, ports: io, ...(follower ? { follower } : {}) });
  view = mount(TfDocs, { target, props });
  await settle();
  return io;
}

// -- the search, the find bar, the outline and the writes (#860 to #862) --

const button = (label: string) => [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === label);
/** The page header's *New page…*, which the tree's stands beside with the same words (F-457). */
const pageNewPage = () => [...target.querySelectorAll(".tf-rd-page .tf-fhead .tf-acts button")].find((b) => b.textContent?.trim() === "New page…") as HTMLButtonElement | undefined;

const RICH: DocPage = {
  ...PAGE,
  sections: [{ number: 1, text: "Ask Mara.", refusal: null }],
  history: [
    { number: 31, by: "tomasz", by_name: "Tomasz Wójcik", at: "2026-07-02T09:00:00Z", message: null },
    { number: 1, by: "mara", by_name: "Mara Lindqvist", at: "2026-01-02T09:00:00Z", message: null },
  ],
  backlinks: [{ entity_id: "confluence:5", title: "Payout design", space_key: "ENG" }],
  work: [{ entity_id: "jira:OPS-77", key: "OPS-77", title: "On-call runbook outdated", status: "To Do", linked: false }],
  writes: ["comment", "update_page", "create_page"],
};

let media: MockInstance<typeof window.matchMedia> | null = null;
afterEach(() => {
  media?.mockRestore();
  media = null;
});

const observers = new Set<() => void>();
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  observers.clear();
});

test("a backlink the answer names twice draws the page, listed and counted once (#2711)", async () => {
  const twice = { ...RICH, backlinks: [...RICH.backlinks, ...RICH.backlinks] };
  await draw(["confluence:2"], ports({ docsPage: vi.fn(async () => twice) }));
  const foot = target.querySelector(".tf-rd-linked")!;
  expect(foot.querySelector("h3")?.textContent).toBe("Linked from 1 page");
  expect([...foot.querySelectorAll("a")].map((a) => a.textContent?.trim())).toEqual(["Payout design"]);
});

// -- below 900px the tree is a drawer over the page (#2084) --

test("Edit section opens the text, saves it through the queue against the version read; a refused one says why", async () => {
  const io = await draw(["confluence:2"], ports({ docsPage: vi.fn(async () => RICH) }));
  button("Edit section…")!.click();
  await settle();
  const box = target.querySelector<HTMLTextAreaElement>("textarea[aria-label='Section text']")!;
  expect(box.value).toBe("Ask Mara.");
  expect(target.querySelector(".tf-sec-edit .tf-dim")?.textContent).toBe(
    "Text, lists and panels. Saved to Confluence through the write queue.",
  );
  box.value = "Ask Priya.";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  button("Save section")!.click();
  await settle();
  expect(io.docsEditSection).toHaveBeenCalledWith("confluence:2", 1, 31, "Ask Priya.");
  expect(target.querySelector("textarea[aria-label='Section text']")).toBeNull();

  if (view) unmount(view);
  target.innerHTML = "";
  await draw(["confluence:2"], ports({ docsPage: vi.fn(async () => ({ ...RICH, sections: [{ number: 1, text: null, refusal: "table" as const }] })) }));
  const refused = button("Edit section…")!;
  expect(refused.disabled).toBe(true);
  expect(refused.title).toBe(
    "This section has a table, code or a macro. knobas edits text-only sections; edit this one in Confluence.",
  );
});

test("a comment goes through the queue; copy link and the actions a source does not take", async () => {
  const io = await draw(["confluence:2"], ports({ docsPage: vi.fn(async () => RICH) }));
  const box = target.querySelector<HTMLTextAreaElement>("textarea[aria-label='Comment on this page']")!;
  const brought: Element[] = [];
  box.closest<HTMLElement>(".tf-compose")!.scrollIntoView = function (this: Element) {
    brought.push(this);
  };
  box.value = "Done.";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  [...target.querySelectorAll<HTMLButtonElement>(".tf-compose button")][0]!.click();
  await settle();
  expect(io.submitWrite).toHaveBeenCalledWith({ Comment: { entity: "confluence:2", body: "Done." } });
  // *Comment* goes off with its draft: focus goes to the box, as ⌘Enter leaves it there (F-266).
  expect(document.activeElement).toBe(box);
  expect(brought, "all of the box in view, *Comment* too (F-162)").toEqual([box.closest(".tf-compose")]);
  button("More")!.click();
  await settle();
  button("Copy link")!.click();
  await settle();
  expect(io.copy).toHaveBeenCalledWith("#/page/confluence%3A2\nhttp://wiki.example/pages/2");

  if (view) unmount(view);
  target.innerHTML = "";
  await draw(["confluence:2"]);
  expect(button("Comment")).toBeUndefined();
  expect(pageNewPage()).toBeUndefined();
  expect(button("Edit section…")).toBeUndefined();
});

test("New page asks for the space, the parent and the title, and queues the plain text", async () => {
  const io = await draw(["confluence:2"], ports({ docsPage: vi.fn(async () => RICH) }));
  pageNewPage()!.click();
  await settle();
  const dialog = document.querySelector("[role='dialog']")!;
  expect(dialog.querySelector<HTMLSelectElement>("select[aria-label='Space']")?.value).toBe("confluence/OPS");
  const under = dialog.querySelector<HTMLSelectElement>("select[aria-label='Under']")!;
  expect(under.value).toBe("confluence:2");
  expect([...under.options].map((o) => o.textContent)).toEqual(["Ops home", "Ops home › On-call handbook"]);
  const title = dialog.querySelector<HTMLInputElement>("input[aria-label='Title']")!;
  title.value = "Rota";
  title.dispatchEvent(new Event("input", { bubbles: true }));
  const text = dialog.querySelector<HTMLTextAreaElement>("textarea[aria-label='Page text']")!;
  text.value = "## Who\n- Mara";
  text.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  [...dialog.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Create page")!.click();
  await settle();
  expect(io.docsCreatePage).toHaveBeenCalledWith({ parent: "confluence:2", title: "Rota", text: "## Who\n- Mara" }, null);
  expect(document.querySelector("[role='dialog']")).toBeNull();
});

test("the writes the page's credential cannot make are drawn disabled saying why, and queue nothing (#2053)", async () => {
  const reason = (op: string) => `This Confluence user cannot ${op} in Operations`;
  const asked: WriteAsk[][] = [];
  const io = await draw(
    ["confluence:2"],
    ports({
      docsPage: vi.fn(async () => RICH),
      refusedWrites: vi.fn(async (asks: WriteAsk[]) => {
        asked.push(asks);
        return asks.map((ask) => ({ ...ask, reason: reason(ask.op) }));
      }),
    }),
  );
  expect(asked).toEqual([
    ["comment", "update_page", "create_page"].map((op) => ({ entity: "confluence:2", op })),
  ]);
  const drawn = (label: string) => [...target.querySelectorAll("button")].filter((b) => b.textContent?.trim() === label);
  const refused: [string, string, number][] = [
    ["Comment", "comment", 1],
    ["New page…", "create_page", 2],
    ["Edit section…", "update_page", 1],
  ];
  for (const [label, op, count] of refused) {
    const buttons = drawn(label);
    expect(buttons, label).toHaveLength(count);
    for (const b of buttons) {
      expect(b.getAttribute("aria-disabled"), label).toBe("true");
      expect(b.title, label).toBe(reason(op));
      b.click();
    }
  }
  await settle();
  expect(document.querySelector("[role='dialog']")).toBeNull();
  expect(target.querySelector("textarea[aria-label='Section text']")).toBeNull();
  const box = target.querySelector<HTMLTextAreaElement>("textarea[aria-label='Comment on this page']")!;
  box.value = "Done.";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  [...target.querySelectorAll<HTMLButtonElement>(".tf-compose button")][0]!.click();
  await settle();
  expect(io.submitWrite).not.toHaveBeenCalled();
});

test("a credential saved through the prompt asks the open page's writes again, and *Comment* is offered (#2712)", async () => {
  const refuse = { value: true };
  const reason = "Comments go in under an account: add one to this source's credential in Settings.";
  const io = await draw(
    ["confluence:2"],
    ports({
      docsPage: vi.fn(async () => RICH),
      refusedWrites: vi.fn(async (asks: WriteAsk[]) => (refuse.value ? asks.filter((ask) => ask.op === "comment").map((ask) => ({ ...ask, reason })) : [])),
    }),
  );
  const comment = () => [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Comment")!;
  expect(comment().getAttribute("aria-disabled")).toBe("true");
  expect(comment().title).toBe(reason);
  refuse.value = false;
  credentialSaved();
  await settle();
  expect(io.refusedWrites).toHaveBeenCalledTimes(2);
  expect(comment().getAttribute("aria-disabled")).toBeNull();
  expect(comment().title).toBe("");
});

// ---- *This job* (#863, R-2.5, R-2.8) ----

// -- what Docs queued is drawn at once (#1424) --------------------------------

// ---- a sync run's end reads Docs again (#2072) ----

// ---- the echo's one lifecycle: queued, sent, gone on the refresh's read (#2102) ----

// ---- Refresh on a Docs page (#2136) ----

// -- Typed words, the find bar and the way back (Round 12) --

// ---- what a press answers, and where words go (Round 13) ----

// ---- A schema, an XML and a JSON block (D1, the XML view's design section 28; the XSD design section 28) ----

