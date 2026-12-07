/**
 * The ticket page's fields as controls (ADR-0054, the 2026-11-21 ruling's sections 25 and 27): each control queues the
 * `EditTicket` it should and nothing else in it, draws at once with its chip, leaves a note when refused, and stays
 * text where the source or the credential says no; an adapter that offers no edits draws its facts as text and one
 * line; `a` and `e` open the assignee and the summary; the facts do not move when the fields land late.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

// The pickers rank through the app's ranking (#2535): here a letters-in-order stand-in.
vi.mock("../../ipc/search", async (actual) => ({ ...(await actual<object>()), ...(await import("../filter/test-fuzzy")).fuzzyIpc() }));

import type { EntityDetail, TicketFields } from "../../ipc/entity";
import type { QueuedWrite, WriteOpPayload } from "../../ipc/sources";
import { toasts } from "../../shell/toasts.svelte";
import { forgetEchoes } from "../queued.svelte";
import { createLayers } from "../layers.svelte";
import { forgetFields } from "../tickets/fields.svelte";
import type { FieldPorts } from "./field-edits.svelte";
import type { JobPorts } from "./ports";
import { chosenJob } from "./chosen.svelte";
import TfJob from "./TfJob.svelte";
import { sourceFacts } from "./source-facts.fixture";

const ID = "jira:PAY-231";
let target: HTMLElement;
let job: ReturnType<typeof mount> | null = null;
let writes: WriteOpPayload[] = [];

beforeEach(() => {
  writes = [];
  toasts.items.length = 0;
  chosenJob.choose(ID);
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  forgetEchoes();
  forgetFields();
  if (job) unmount(job);
  job = null;
  target.remove();
});

async function settle() {
  for (let turn = 0; turn < 10; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

function ticket(): EntityDetail {
  return {
    row: { entity_id: ID, kind: "ticket", source_id: "jira", title: "Retry failed SEPA payouts", updated_at: "2026-10-15T09:00:00Z", synced_at: "2026-10-15T09:00:00Z", path: null, state: null },
    source: { id: "jira", display_name: "Jira", adapter_kind: "jira", enabled: true },
    kind_info: null,
    refreshes: true,
    body_text: "",
    author: "ben",
    author_name: "Ben Okafor",
    payload: {},
    web_url: null,
    deleted_at: null,
    links: [],
    activity: [],
    builds: [],
    status: "In Progress",
    issue_type: "Story",
    priority: "High",
    estimate_seconds: null,
    labels: ["sepa"],
    description: null,
    markup: "text",
  } as EntityDetail;
}

const FIELDS: TicketFields = {
  fields: [
    { id: "title", label: "Summary", kind: { type: "text" }, value: "Retry failed SEPA payouts", required: true },
    { id: "assignee", label: "Assignee", kind: { type: "search", scope: "PAY", person: true }, value: "ben", shown: "Ben Okafor", required: false },
    {
      id: "priority",
      label: "Priority",
      kind: { type: "choice", options: ["Highest", "High", "Low"].map((p) => ({ value: p, label: p })) },
      value: "High",
      required: false,
    },
    { id: "labels", label: "Labels", kind: { type: "labels", scope: null, create: true }, value: ["sepa"], required: false },
  ],
};

function fieldPorts(over: Partial<FieldPorts> & { answer?: TicketFields | null; late?: Promise<void>; queue?: QueuedWrite[] } = {}): FieldPorts {
  return {
    ticketFields: async () => {
      await over.late;
      return over.answer === undefined ? FIELDS : over.answer;
    },
    fieldOptions: async () => ({
      options: [
        { value: "mara", label: "Mara Lindqvist", hint: "mara" },
        { value: "ben", label: "Ben Okafor", hint: "ben" },
      ],
      complete: true,
    }),
    pendingWrites: async () => over.queue ?? [],
    discardWrite: async () => {},
    ...over,
  };
}

function ports(fields: FieldPorts, over: Partial<JobPorts> = {}): JobPorts {
  return {
    listSources: () => Promise.resolve([sourceFacts("jira")]),
    getEntity: (id) => (id === ID ? Promise.resolve(ticket()) : Promise.reject({ code: "not_found", message: id, source_id: null })),
    promoteContext: (id) => Promise.resolve({ id: "ctx:1", kind: "ticket", title: "t", anchor_id: id, created_at: "", archived_at: null }),
    listEntities: () => Promise.resolve({ rows: [], total: 0, tally: null, groups: null }),
    submitWrite: (payload) => {
      writes.push(payload);
      return Promise.resolve({ id: writes.length, state: "pending" } as QueuedWrite);
    },
    visitEntity: () => Promise.resolve(null),
    entityThread: () => Promise.resolve({ comments: [], me: ["mara"] }),
    createLink: () => Promise.resolve({} as never),
    unlink: () => Promise.resolve(),
    search: () => Promise.reject(new Error("not in this test")),
    launcherHome: () => Promise.reject(new Error("not in this test")),
    jobReach: () => Promise.resolve([]),
    jobLinkSets: () => Promise.resolve({ sets: [], parent: null }),
    hideLinkSetMember: (_t, _m, hidden) => Promise.resolve(hidden),
    getAsset: (id) => Promise.reject({ code: "not_found", message: id, source_id: null }),
    startWork: { flow: () => Promise.resolve([]), run: () => Promise.resolve([]), retry: () => Promise.resolve([]), skip: () => Promise.resolve([]), amend: () => Promise.resolve([]) },
    refusedWrites: () => Promise.resolve([]),
    listen: () => Promise.resolve(() => {}),
    fields,
    ...over,
  };
}

function open(p: JobPorts) {
  job = mount(TfJob, {
    target,
    props: { segment: "PAY-231", timer: { current: null, elapsed: null }, layers: createLayers(), ontimer: () => {}, onstarttimer: () => {}, ports: p },
  });
  flushSync();
}

test("a refused edit leaves a note under its field, in the source's words, with × that discards it", async () => {
  const discarded: number[] = [];
  const refused = {
    id: 7,
    source_id: "jira",
    entity_id: ID,
    op: "edit_ticket",
    payload: { EditTicket: { entity: ID, title: null, assignee: null, priority: null, labels: { add: ["bank"], remove: [] }, fields: {} } },
    state: "refused",
    detail: "Jira: Field 'labels' cannot be set. It is not on the appropriate screen, or unknown.",
    held_snapshot: null,
  } as unknown as QueuedWrite;
  open(ports(fieldPorts({ queue: [refused], discardWrite: async (id) => void discarded.push(id) })));
  await settle();
  const note = target.querySelector<HTMLElement>(".tf-fact-note")!;
  expect(note.textContent).toContain("Not labelled bank.");
  expect(note.textContent).toContain("Field 'labels' cannot be set.");
  note.querySelector<HTMLElement>(".tf-fact-x")!.click();
  await settle();
  expect(discarded).toEqual([7]);
});

// ---- a source's own fields (ADR-0054, step 10) ----

