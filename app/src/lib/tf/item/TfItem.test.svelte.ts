/**
 * An item's page (#1201): the block view its own source answers, for an item
 * whose kind no surface draws, such as a custom role's (ADR-0029). The view
 * here is the one the WASM fixture's `view` answers for a survey (#1202).
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { EntityDetail, SourceView } from "../../ipc/entity";
import type { WriteOpPayload } from "../../ipc/sources";
import { refreshProbe, type RefreshProbe } from "../refresh.fixture";
import { toasts } from "../../shell/toasts.svelte";
import TfItem, { type ItemPorts } from "./TfItem.svelte";

const ID = "surveys:survey-1";
const BODY = "quaywright inspection of quay crane 4: hoist brake worn, booked for Tuesday";

/** The mirror's row of a fixture survey, as `get_entity` answers it. */
function detail(over: Partial<EntityDetail> = {}): EntityDetail {
  return {
    row: { entity_id: ID, kind: "survey", source_id: "surveys", title: "Quay crane 4 inspection", updated_at: null, synced_at: "", path: null, state: null },
    source: { id: "surveys", display_name: "Harbour surveys", adapter_kind: "wasm-fixture", enabled: true },
    kind_info: { label: "Survey", plural: "Surveys", monogram: "SV" },
    refreshes: true,
    body_text: BODY,
    author: "harbourmaster",
    payload: { key: "survey-1", title: "<b>never drawn</b>" },
    web_url: null,
    deleted_at: null,
    links: [],
    activity: [],
    builds: [],
    status: null,
    issue_type: null,
    priority: null,
    estimate_seconds: null,
    ...over,
  } as EntityDetail;
}

/** The fixture's survey view: the surveyor as a fact, the body as text. */
const SURVEY_VIEW: SourceView = {
  sections: [
    {
      id: "survey",
      title: "Quay crane 4 inspection",
      count: null,
      deferred: false,
      blocks: [
        { type: "facts", facts: [{ label: "Surveyor", value: "harbourmaster", tone: null }] },
        { type: "text", text: BODY, markdown: false },
      ],
    },
  ],
  actions: [],
};


let target: HTMLElement;
let page: ReturnType<typeof mount> | null = null;
/** What the page handed the write queue. */
let writes: WriteOpPayload[] = [];

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  writes = [];
  probe = refreshProbe();
  toasts.items = [];
});

afterEach(() => {
  if (page) unmount(page);
  page = null;
  target.remove();
});

async function settle() {
  for (let turn = 0; turn < 5; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

/** The page's *Refresh* and *Sync now*, and what they were asked. */
let probe: RefreshProbe;

/** The page's reads as given; its writes land in {@link writes}. */
async function open(reads: Omit<ItemPorts, "submitWrite">, id = ID, back: { hash: string; name: string } | null = null) {
  const ports: ItemPorts = {
    refresh: probe.ports,
    ...reads,
    submitWrite: (payload) => {
      writes.push(payload);
      return Promise.resolve({ id: 1 } as Awaited<ReturnType<ItemPorts["submitWrite"]>>);
    },
  };
  page = mount(TfItem, { target, props: { id, ready: true, back, ports } });
  await settle();
}



test("an item opens the block view its source answers: its facts and its text", async () => {
  const asked: [string, string | null][] = [];
  await open({
    getEntity: () => Promise.resolve(detail()),
    entityView: (id, section) => (asked.push([id, section]), Promise.resolve(SURVEY_VIEW)),
  });

  expect(asked).toEqual([[ID, null]]);
  expect(target.querySelector("h1")?.textContent).toBe("Quay crane 4 inspection");
  expect(target.textContent).toContain("Survey · Harbour surveys");
  const facts = [...target.querySelectorAll("dl dt")].map((dt) => [dt.textContent, dt.nextElementSibling?.textContent]);
  expect(facts).toEqual([["Surveyor", "harbourmaster"]]);
  expect(target.querySelector(".tf-item-text")?.textContent).toBe(BODY);
  expect(target.textContent).not.toContain("Showing the mirror");
  // The payload is never read (ADR-0007).
  expect(target.textContent).not.toContain("never drawn");
});

// -- Refresh (#2107) -----------------------------------------------------------



