/**
 * The job's conversation (#819) and its Connections drawer (#820), mounted
 * with stand-ins for every read and write. What the backend does with the two
 * conversation reads is `crates/knobas-app/tests/it/conversation_ipc.rs`'s.
 *
 * The suite runs in Europe/Berlin, so the visit at 07:00Z reads 09:00.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { EntityDetail, LinkEntry, Thread } from "../../ipc/entity";
import type { WriteOpPayload } from "../../ipc/sources";
import type { WriteFollower } from "../../shell/follow-write";
import { toasts } from "../../shell/toasts.svelte";
import { drafts } from "../drafts.svelte";
import { forgetEchoes } from "../queued.svelte";

import { createLayers, type Layers } from "../layers.svelte";

import type { JobPorts } from "./ports";
import TfJob from "./TfJob.svelte";
import { sourceFacts } from "./source-facts.fixture";

const ID = "jira:PAY-231";
const VISIT = "2026-10-15T07:00:00Z";

let target: HTMLElement;
let job: ReturnType<typeof mount> | null = null;
const calls = {
  writes: [] as WriteOpPayload[],
  unlinks: [] as string[],
  links: [] as [string, string, string | undefined, string | undefined][],
  reads: 0,
};

beforeEach(() => {
  calls.writes.length = 0;
  calls.unlinks.length = 0;
  calls.links.length = 0;
  calls.reads = 0;
  toasts.items.length = 0;
  target = document.createElement("div");
  document.body.appendChild(target);
});

/** What a page queued is held for the session (#1424), and each test is one. */
afterEach(() => {
  drafts.reset();
  forgetEchoes();
  if (job) unmount(job);
  job = null;
  target.remove();
});

async function settle() {
  for (let turn = 0; turn < 8; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

function link(id: string, otherId: string, kind: string, title: string): LinkEntry {
  return {
    link: {
      id,
      from_id: otherId,
      to_id: ID,
      relation: "implements",
      origin: "manual",
      note: "why",
      created_by: "mara",
      created_at: "2026-10-01T10:00:00Z",
      confirmed_at: "2026-10-01T10:00:00Z",
      rule: null,
      rule_class: null,
      reason: null,
    },
    other: { entity_id: otherId, kind, title, deleted_at: null },
  };
}

const PR = link("link:1", "gitea:tidewater/payout-service#142", "pr", "Idempotent retry window");
const PAGE = link("link:2", "confluence:ENG-SEPA", "page", "SEPA payout retry design");

function ticket(links: LinkEntry[] = [PR, PAGE]): EntityDetail {
  return {
    row: {
      entity_id: ID,
      kind: "ticket",
      source_id: "jira",
      title: "Retry failed SEPA payouts",
      updated_at: null,
      synced_at: "2026-10-15T09:00:00Z",
      path: null,
      state: null,
    },
    source: { id: "jira", display_name: "Jira", adapter_kind: "jira", enabled: true },
    kind_info: null,
    refreshes: true,
    body_text: "",
    author: null,
    payload: {},
    web_url: null,
    deleted_at: null,
    links,
    activity: [],
    builds: [],
    status: "In Progress",
    issue_type: null,
    priority: null,
    estimate_seconds: null,
    description: null,
    markup: "text",
  };
}

/** Eight old comments, the reader's own after the visit, and two new ones, one naming the reader. */
function thread(): Thread {
  const old = Array.from({ length: 8 }, (_, n) => ({
    author: n % 2 ? "Priya Nair" : "Lena Hoffmann",
    at: `2026-08-${12 + n}T08:00:00Z`,
    body: `old comment ${n}`,
    mine: false,
    mentions_me: false,
    markup: "text" as const,
  }));
  return {
    comments: [
      ...old,
      { author: "Mara Lindqvist", at: "2026-10-15T07:30:00Z", body: "Starting.", mine: true, mentions_me: false, markup: "text" as const },
      { author: "Jonas Becker", at: "2026-10-15T08:00:00Z", body: "Left a comment on the PR.", mine: false, mentions_me: false, markup: "text" as const },
      { author: "Lena Hoffmann", at: "2026-10-15T10:45:00Z", body: "[~mara] will the queue get an SLA?", mine: false, mentions_me: true, markup: "text" as const },
    ],
    me: ["mara"],
  };
}

function ports(over: Partial<JobPorts> = {}): JobPorts {
  let links = [PR, PAGE];
  return {
    listSources: () => Promise.resolve([sourceFacts("jira")]),
    getEntity: (id) => {
      calls.reads += 1;
      return id === ID ? Promise.resolve(ticket(links)) : Promise.reject({ code: "not_found", message: "", source_id: null });
    },
    promoteContext: (id) => Promise.resolve({ id: "ctx:1", kind: "ticket", title: "", anchor_id: id, created_at: "", archived_at: null }),
    listEntities: () => Promise.resolve({ rows: [], total: 0, tally: null, groups: null }),
    submitWrite: (payload) => {
      calls.writes.push(payload);
      return Promise.resolve({} as never);
    },
    visitEntity: () => Promise.resolve(VISIT),
    entityThread: () => Promise.resolve(thread()),
    createLink: (from, to, relation, note) => {
      calls.links.push([from, to, relation, note]);
      links = [PR, PAGE];
      return Promise.resolve({} as never);
    },
    unlink: (id) => {
      calls.unlinks.push(id);
      links = links.filter((entry) => entry.link.id !== id);
      return Promise.resolve();
    },
    search: () => Promise.reject(new Error("not in this test")),
    launcherHome: () => Promise.resolve({ recent: [], favourites: [], stale_sources: [] } as never),
    jobReach: () => Promise.resolve([]),
    jobLinkSets: () => Promise.resolve({ sets: [], parent: null }),
    hideLinkSetMember: (_ticket, _member, hidden) => Promise.resolve(hidden),
    getAsset: () => Promise.reject(new Error("not in this test")),
    startWork: {
      flow: () => Promise.resolve([]),
      run: () => Promise.resolve([]),
      retry: () => Promise.resolve([]),
      skip: () => Promise.resolve([]),
      amend: () => Promise.resolve([]),
    },
    ...over,
  };
}

function open(over: { ports?: JobPorts; layers?: Layers; follower?: WriteFollower; toMention?: boolean } = {}) {
  job = mount(TfJob, {
    target,
    props: {
      segment: "PAY-231",
      ...(over.toMention ? { toMention: true } : {}),
      timer: { current: null, elapsed: null },
      layers: over.layers ?? createLayers(),
      ontimer: () => {},
      onstarttimer: () => {},
      ports: over.ports ?? ports(),
      today: () => new Date(2026, 9, 15, 14, 0),
      ...(over.follower ? { follower: over.follower } : {}),
    },
  });
  flushSync();
}

function squash(node: Element | null | undefined): string {
  return node?.textContent?.replace(/\s+/g, " ").trim() ?? "";
}

// ---- the conversation in the reading column (R-5.2 to R-5.4, #2399) ----

test("Comment queues a Comment write and clears the box; a refused one keeps the text", async () => {
  open();
  await settle();
  const box = target.querySelector<HTMLTextAreaElement>("textarea[aria-label='Comment on PAY-231']")!;
  const send = [...target.querySelectorAll<HTMLButtonElement>(".tf-compose button")].find((b) => squash(b) === "Comment")!;
  expect(send.disabled).toBe(true);
  box.value = "Priya, can you decide the SLA?";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  send.click();
  await settle();
  expect(calls.writes).toEqual([{ Comment: { entity: ID, body: "Priya, can you decide the SLA?" } }]);
  expect(box.value).toBe("");
  // *Comment* goes off with its draft: focus goes to the box, as ⌘Enter leaves it there (F-266).
  expect(document.activeElement).toBe(box);
  expect(toasts.items.map((t) => t.text)).toContain("Queued: comment on PAY-231.");

  job && unmount(job);
  job = null;
  open({ ports: ports({ submitWrite: () => Promise.reject({ code: "invalid", message: "no", source_id: null }) }) });
  await settle();
  const again = target.querySelector<HTMLTextAreaElement>("textarea")!;
  again.value = "kept";
  again.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  [...target.querySelectorAll<HTMLButtonElement>(".tf-compose button")][0]!.click();
  await settle();
  expect(again.value).toBe("kept");
});

// ---- a queued comment is drawn at once (#1424) ----

// ---- the Connections drawer (R-4.3, R-6.1, R-6.2) ----

// ---- link sets on the job (#867, R-4.4, R-6.2, R-7.5) ----

