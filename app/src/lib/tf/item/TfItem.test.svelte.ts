/**
 * An item's page (#1201): the block view its own source answers, for an item
 * whose kind no surface draws, such as a custom role's (ADR-0029). The view
 * here is the one the WASM fixture's `view` answers for a survey (#1202).
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { EntityDetail, SourceView, TableRow, ViewAction, ViewBlock } from "../../ipc/entity";
import type { WriteOpPayload } from "../../ipc/sources";
import { refreshProbe, type RefreshProbe } from "../refresh.fixture";
import { toasts } from "../../shell/toasts.svelte";
import type { WriteFollower } from "../../shell/follow-write";
import { echoWrite, forgetEchoes } from "../queued.svelte";
import TfItem, { type ItemPorts } from "./TfItem.svelte";
import { dialog } from "../../shell/test-dom";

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
/** What the page handed the write queue, one write at a time. */
let writes: WriteOpPayload[] = [];
/** What the page handed the write queue as one command, each bulk's writes (#2811). */
let bulks: WriteOpPayload[][] = [];
/** Why the write queue refuses a bulk, or `null` while it takes them. */
let bulkRefused: string | null = null;
/** The id the write queue gives the next write it takes. */
let nextWrite = 1;
/** The state the write queue answers a write in: `pending`, or `sent` for one that left at once. */
let answeredAs: "pending" | "sent" = "pending";
/** The bridge's events the page listens to, by name: what a test emits through {@link emit} (#2812). */
let ears: Map<string, ((event: { payload: unknown }) => void)[]>;
/** Each followed write's ear for the queue: a test calls it with `undefined` once the write left the open rows. */
let heard: Map<number, (row: undefined) => void>;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  writes = [];
  bulks = [];
  bulkRefused = null;
  nextWrite = 1;
  answeredAs = "pending";
  ears = new Map();
  heard = new Map();
  probe = refreshProbe();
  toasts.items = [];
});

afterEach(() => {
  if (page) unmount(page);
  page = null;
  target.remove();
  forgetEchoes();
});

/** The bridge sends `event` with `payload` to the page's ears, then the page's reads land. */
async function emit(event: string, payload: unknown) {
  for (const ear of ears.get(event) ?? []) ear({ payload });
  await settle();
}

/** The queue moved: write `id` left its open rows as sent. */
async function sent(id: number) {
  heard.get(id)!(undefined);
  await settle();
}

async function settle() {
  for (let turn = 0; turn < 5; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

/** The page's *Refresh* and *Sync now*, and what they were asked. */
let probe: RefreshProbe;

/** The write queue's follow, which hears a write leave only when a test says so ({@link sent}). */
const FOLLOWER: WriteFollower = {
  follow: (id, hear) => {
    heard.set(id, hear as (row: undefined) => void);
    return () => heard.delete(id);
  },
};

/** The page's reads as given; its writes land in {@link writes}. Answers its props, which a test may change. */

async function open(reads: Omit<ItemPorts, "submitWrite" | "submitWrites" | "listen" | "follower">, id = ID, back: { hash: string; name: string } | null = null) {
  const ports: ItemPorts = {
    refresh: probe.ports,
    ...reads,
    submitWrite: (payload) => {
      writes.push(payload);
      return Promise.resolve({ id: nextWrite++, state: answeredAs } as Awaited<ReturnType<ItemPorts["submitWrite"]>>);
    },
    submitWrites: (payloads) => {
      if (bulkRefused !== null) return Promise.reject(new Error(bulkRefused));
      bulks.push(payloads);
      return Promise.resolve(payloads.map(() => ({ id: nextWrite++, state: answeredAs }) as Awaited<ReturnType<ItemPorts["submitWrite"]>>));
    },
    listen: (event, handler) => {
      ears.set(event, [...(ears.get(event) ?? []), handler]);
      return Promise.resolve(() => ears.set(event, (ears.get(event) ?? []).filter((one) => one !== handler)));
    },
    follower: FOLLOWER,
  };
  const props = $state({ id, ready: true, back, ports });
  page = mount(TfItem, { target, props });
  await settle();
  return props;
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




// -- A table's row actions (#2811, ADR-0020 as amended 2026-12-01 and 2026-12-07) --

const LANE = "yard:lane-reefer";

/** A row action the fixture's yard draws on a running transfer: bulk-able, asking nothing of its own. */
const pause = (over: Partial<ViewAction> = {}): ViewAction => ({
  write_op: "source_action",
  label: "Pause",
  fields: [],
  confirm: null,
  primary: false,
  danger: false,
  entity: null,
  values: { id: "pause_transfer" },
  disabled: null,
  with_settings: false,
  line_comments: "none",
  bulk: true,
  ...over,
});

const transfer = (key: string, actions: ViewAction[]): TableRow => ({ key, cells: [{ type: "key", key, second: null }], path: null, entity: `yard:${key}`, actions });

/** A lane's detail: a table of its transfers, each row naming its transfer, two of them pausable. */
const LANE_VIEW: SourceView = {
  sections: [
    {
      id: "lane",
      title: "Reefer lane",
      count: null,
      deferred: false,
      blocks: [
        {
          type: "table",
          columns: [{ label: "Transfer", kind: "key", width: null }],
          rows: [transfer("reefer-1", [pause()]), transfer("reefer-2", [pause()]), transfer("reefer-3", [pause({ disabled: "A waiting transfer can be paused once the yard lets it go." })])],
          empty: "No transfer in this lane.",
          no_match: null,
        },
      ],
    },
  ],
  actions: [],
};

const laneDetail = () =>
  detail({ row: { entity_id: LANE, kind: "lane", source_id: "yard", title: "Reefer lane", updated_at: null, synced_at: "", path: null, state: null }, source: { id: "yard", display_name: "Harbour yard", adapter_kind: "wasm-fixture", enabled: true } } as Partial<EntityDetail>);

async function openLane() {
  await open({ getEntity: () => Promise.resolve(laneDetail()), entityView: () => Promise.resolve(LANE_VIEW) }, LANE);
}

/** The drawn row whose text holds `key`. */
function rowOf(key: string): HTMLElement {
  const row = [...target.querySelectorAll<HTMLElement>("[role=row]")].find((one) => one.textContent?.includes(key));
  if (row === undefined) throw new Error(`no row ${key}`);
  return row;
}

const buttonIn = (el: ParentNode | null, words: string) => [...(el?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => one.textContent?.trim() === words);

test("a row's action on a detail targets the row's item, and its dialog names the row", async () => {
  await openLane();
  buttonIn(rowOf("reefer-2"), "Pause")!.click();
  flushSync();

  expect(dialog()?.textContent).toContain("Pause on reefer-2");
  buttonIn(dialog(), "Pause")!.click();
  await settle();
  expect(writes).toEqual([{ SourceAction: { entity: "yard:reefer-2", id: "pause_transfer", fields: {} } }]);
});

test("a detail's table with a bulk-able row action draws pick boxes, and a bulk asks, then queues one write for each row's item in one command", async () => {
  await openLane();
  const boxes = () => [...target.querySelectorAll<HTMLInputElement>("input[type=checkbox]")];
  expect(boxes().map((one) => one.getAttribute("aria-label"))).toEqual(["Pick every row", "Pick reefer-1", "Pick reefer-2", "Pick reefer-3"]);

  boxes()[0]!.click();
  flushSync();
  const bar = target.querySelector<HTMLElement>("[role=toolbar]");
  buttonIn(bar, "Pause 2…")!.click();
  flushSync();

  expect(dialog()?.textContent).toContain("Pause on 2 rows");
  expect(dialog()?.textContent).toContain("Pause on 2 of the 3 picked rows goes to Harbour yard, one write for each.");
  buttonIn(dialog(), "Pause 2")!.click();
  await settle();

  expect(writes).toEqual([]);
  expect(bulks).toEqual([
    [
      { SourceAction: { entity: "yard:reefer-1", id: "pause_transfer", fields: {} } },
      { SourceAction: { entity: "yard:reefer-2", id: "pause_transfer", fields: {} } },
    ],
  ]);
  expect(dialog()).toBeNull();
  expect(boxes().filter((one) => one.checked)).toEqual([]);
  expect(toasts.items.map((one) => one.text)).toEqual(["Queued: pause on 2 rows."]);
});

test("on a detail, a row that names no item acts on the detail's item, pressed alone and in a bulk, and a bulk takes it once", async () => {
  const bare = (key: string): TableRow => {
    const { entity: _, ...row } = transfer(key, [pause()]);
    return row;
  };
  const view: SourceView = { ...LANE_VIEW, sections: [{ ...LANE_VIEW.sections[0]!, blocks: [{ ...(LANE_VIEW.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "table" }>), rows: [bare("slot-1"), bare("slot-2"), transfer("reefer-1", [pause()])] }] }] };
  await open({ getEntity: () => Promise.resolve(laneDetail()), entityView: () => Promise.resolve(view) }, LANE);

  buttonIn(rowOf("slot-1"), "Pause")!.click();
  flushSync();
  buttonIn(dialog(), "Pause")!.click();
  await settle();
  expect(writes).toEqual([{ SourceAction: { entity: LANE, id: "pause_transfer", fields: {} } }]);

  [...target.querySelectorAll<HTMLInputElement>("input[type=checkbox]")][0]!.click();
  flushSync();
  const bar = target.querySelector<HTMLElement>("[role=toolbar]");
  expect(bar?.textContent).toContain("(1 left out: An item two rows name is acted on once.)");
  buttonIn(bar, "Pause 2…")!.click();
  flushSync();
  buttonIn(dialog(), "Pause 2")!.click();
  await settle();
  expect(bulks).toEqual([
    [
      { SourceAction: { entity: LANE, id: "pause_transfer", fields: {} } },
      { SourceAction: { entity: "yard:reefer-1", id: "pause_transfer", fields: {} } },
    ],
  ]);
});

test("words typed into a bulk's ask and kept are that bulk's, not its first row's own dialog's nor a bulk over other rows'", async () => {
  const note = pause({ fields: [{ name: "note", label: "Note", kind: { type: "text" }, required: false, placeholder: null }] } as Partial<ViewAction>);
  const view: SourceView = { ...LANE_VIEW, sections: [{ ...LANE_VIEW.sections[0]!, blocks: [{ ...(LANE_VIEW.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "table" }>), rows: [transfer("reefer-1", [note]), transfer("reefer-2", [note])] }] }] };
  await open({ getEntity: () => Promise.resolve(laneDetail()), entityView: () => Promise.resolve(view) }, LANE);
  const typed = () => dialog()!.querySelector<HTMLInputElement>("input[aria-label=Note]")!;

  [...target.querySelectorAll<HTMLInputElement>("input[type=checkbox]")][0]!.click();
  flushSync();
  buttonIn(target.querySelector<HTMLElement>("[role=toolbar]"), "Pause…")!.click();
  flushSync();
  typed().value = "hold for the crane";
  typed().dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  dialog()!.querySelector<HTMLButtonElement>("[aria-label=Close]")!.click();
  flushSync();

  buttonIn(rowOf("reefer-1"), "Pause")!.click();
  flushSync();
  expect(typed().value).toBe("");
  dialog()!.querySelector<HTMLButtonElement>("[aria-label=Close]")!.click();
  flushSync();
  buttonIn(target.querySelector<HTMLElement>("[role=toolbar]"), "Pause…")!.click();
  flushSync();
  expect(typed().value, "the bulk's ask keeps its own").toBe("hold for the crane");
  dialog()!.querySelector<HTMLButtonElement>("[aria-label=Close]")!.click();
  flushSync();

  // reefer-1 unpicked: a bulk over reefer-2 alone is another bulk, and starts empty.
  [...target.querySelectorAll<HTMLInputElement>("input[type=checkbox]")][1]!.click();
  flushSync();
  buttonIn(target.querySelector<HTMLElement>("[role=toolbar]"), "Pause…")!.click();
  flushSync();
  expect(typed().value, "a bulk over other rows starts empty").toBe("");
});

test("on a detail, a row action that names its item targets that item, and the header's targets the detail's item", async () => {
  const view: SourceView = {
    ...LANE_VIEW,
    sections: [{ ...LANE_VIEW.sections[0]!, blocks: [{ ...(LANE_VIEW.sections[0]!.blocks[0] as Extract<SourceView["sections"][number]["blocks"][number], { type: "table" }>), rows: [transfer("reefer-1", [pause({ entity: "yard:reefer-9" })])] }] }],
    actions: [pause({ label: "Hold", bulk: false, values: { id: "hold_lane" } })],
  };
  await open({ getEntity: () => Promise.resolve(laneDetail()), entityView: () => Promise.resolve(view) }, LANE);

  buttonIn(rowOf("reefer-1"), "Pause")!.click();
  flushSync();
  buttonIn(dialog(), "Pause")!.click();
  await settle();
  buttonIn(target.querySelector(".tf-acts"), "Hold")!.click();
  flushSync();
  expect(dialog()?.textContent).toContain("Hold on Reefer lane");
  buttonIn(dialog(), "Hold")!.click();
  await settle();

  expect(writes).toEqual([
    { SourceAction: { entity: "yard:reefer-9", id: "pause_transfer", fields: {} } },
    { SourceAction: { entity: LANE, id: "hold_lane", fields: {} } },
  ]);
});

test("on a detail, an action that names its items asks once with the count and queues one write for each of them (#2801)", async () => {
  const view: SourceView = { ...LANE_VIEW, actions: [pause({ label: "Retry all 2…", bulk: false, values: { id: "retry_transfer" }, items: ["yard:reefer-4", "yard:reefer-7"] })] };
  await open({ getEntity: () => Promise.resolve(laneDetail()), entityView: () => Promise.resolve(view) }, LANE);

  buttonIn(target.querySelector(".tf-acts"), "Retry all 2")!.click();
  flushSync();
  expect(dialog()?.textContent).toContain("Retry all 2 goes to Harbour yard as one write for each of the 2 items it names.");
  buttonIn(dialog(), "Retry all 2")!.click();
  await settle();

  expect(writes).toEqual([]);
  expect(bulks).toEqual([
    [
      { SourceAction: { entity: "yard:reefer-4", id: "retry_transfer", fields: {} } },
      { SourceAction: { entity: "yard:reefer-7", id: "retry_transfer", fields: {} } },
    ],
  ]);
  expect(toasts.items.map((one) => one.text)).toEqual(["Queued: retry all 2."]);
});

test("a bulk on a detail the write queue refuses queues nothing, keeps its ask open and the rows picked", async () => {
  bulkRefused = "the queue is closed";
  await openLane();
  target.querySelector<HTMLInputElement>("input[type=checkbox]")!.click();
  flushSync();
  buttonIn(target.querySelector("[role=toolbar]"), "Pause 2…")!.click();
  flushSync();
  buttonIn(dialog(), "Pause 2")!.click();
  await settle();

  expect(bulks).toEqual([]);
  expect(dialog()?.textContent).toContain("Pause on 2 rows");
  expect(toasts.items.map((one) => one.text)).toEqual(["Could not queue the writes: the queue is closed"]);
  expect([...target.querySelectorAll<HTMLInputElement>("input[type=checkbox]")].filter((one) => one.checked)).toHaveLength(4);
});

test("a bulk's ask open on a detail goes when the reader goes on to another item", async () => {
  const props = await open({ getEntity: (id) => Promise.resolve(id === LANE ? laneDetail() : detail()), entityView: (id) => Promise.resolve(id === LANE ? LANE_VIEW : SURVEY_VIEW) }, LANE);
  target.querySelector<HTMLInputElement>("input[type=checkbox]")!.click();
  flushSync();
  buttonIn(target.querySelector("[role=toolbar]"), "Pause 2…")!.click();
  flushSync();
  expect(dialog()?.textContent).toContain("Pause on 2 rows");

  props.id = ID;
  await settle();

  expect(target.textContent).toContain(detail().row.title);
  expect(dialog()).toBeNull();
});

// -- Echoes on a detail (#2812, ADR-0020 as amended 2026-12-07: each row echoes its own write) --

/** The action cell of the drawn row whose text holds `key`: its buttons, or its echo. */
const actionsOf = (key: string) => {
  const cells = rowOf(key).querySelectorAll("[role=cell], [role=gridcell]");
  return (cells[cells.length - 1]?.textContent ?? "").replace(/\s+/g, " ").trim();
};

/** The lane's detail, counting each read of its view. */
async function openLaneCounting(answer: () => SourceView = () => LANE_VIEW): Promise<{ reads: number }> {
  const count = { reads: 0 };
  await open({ getEntity: () => Promise.resolve(laneDetail()), entityView: () => (count.reads++, Promise.resolve(answer())) }, LANE);
  return count;
}

test("a row's write on a detail echoes on its row, queued then sent, and goes once the read its refresh brings lands", async () => {
  const count = await openLaneCounting();
  buttonIn(rowOf("reefer-2"), "Pause")!.click();
  flushSync();
  buttonIn(dialog(), "Pause")!.click();
  await settle();

  expect(actionsOf("reefer-2")).toBe("Pause queued");
  expect(buttonIn(rowOf("reefer-2"), "Pause")).toBeUndefined();
  expect(actionsOf("reefer-1")).toBe("Pause");

  await sent(1);
  expect(actionsOf("reefer-2")).toBe("Pause sent");

  // The write's refresh ended (ADR-0031): the detail reads its view again, which shows the state itself.
  const before = count.reads;
  await emit("item:refreshed", { entity_id: "yard:reefer-2", write_id: 1 });
  expect(count.reads).toBe(before + 1);
  expect(actionsOf("reefer-2")).toBe("Pause");
});

test("a bulk on a detail echoes each row's own write on its row", async () => {
  await openLaneCounting();
  target.querySelector<HTMLInputElement>("input[type=checkbox]")!.click();
  flushSync();
  buttonIn(target.querySelector("[role=toolbar]"), "Pause 2…")!.click();
  flushSync();
  buttonIn(dialog(), "Pause 2")!.click();
  await settle();

  expect([actionsOf("reefer-1"), actionsOf("reefer-2"), actionsOf("reefer-3")]).toEqual(["Pause queued", "Pause queued", "Pause"]);
  await sent(2);
  expect([actionsOf("reefer-1"), actionsOf("reefer-2")]).toEqual(["Pause queued", "Pause sent"]);
});

test("a write pressed in a detail's header echoes after its title, and the rows keep their buttons", async () => {
  await open({ getEntity: () => Promise.resolve(laneDetail()), entityView: () => Promise.resolve({ ...LANE_VIEW, actions: [pause({ label: "Hold", bulk: false, values: { id: "hold_lane" } })] }) }, LANE);
  buttonIn(target.querySelector(".tf-acts"), "Hold")!.click();
  flushSync();
  buttonIn(dialog(), "Hold")!.click();
  await settle();

  expect(target.querySelector("h1")?.textContent?.replace(/\s+/g, " ").trim()).toBe("Reefer lane Hold queued");
  expect([actionsOf("reefer-1"), actionsOf("reefer-2")]).toEqual(["Pause", "Pause"]);
});

test("a detail's echo stays through a read knobas held from before it was asked, and goes on the read made since", async () => {
  let heldAt: string | undefined = undefined;
  const count = await openLaneCounting(() => (heldAt === undefined ? LANE_VIEW : { ...LANE_VIEW, held_at: heldAt }));
  answeredAs = "sent";
  buttonIn(rowOf("reefer-2"), "Pause")!.click();
  flushSync();
  buttonIn(dialog(), "Pause")!.click();
  await settle();
  expect(actionsOf("reefer-2")).toBe("Pause sent");

  // *Refresh* reads what knobas held a minute ago: it shows nothing of the write.
  heldAt = new Date(Date.now() - 60_000).toISOString();
  const first = count.reads;
  await emit("item:refreshed", { entity_id: "yard:reefer-2", write_id: null });
  expect(count.reads).toBe(first + 1);
  expect(actionsOf("reefer-2")).toBe("Pause sent");

  // The read behind it moved (ADR-0042): the view read again is one made now.
  heldAt = new Date(Date.now() + 1_000).toISOString();
  await emit("view:fresh", { entity_id: LANE, section: null });
  expect(count.reads).toBe(first + 2);
  expect(actionsOf("reefer-2")).toBe("Pause");
});

test("an adapter page's echo on an item does not draw on a detail that draws its row", async () => {
  echoWrite("yard:reefer-1", "action", "Pause", { write: { id: 40 }, surface: "page:yard" });
  await openLaneCounting();
  expect(actionsOf("reefer-1")).toBe("Pause");
});

test("on a detail, an action that names its items echoes each item on its row (#2801, #2812)", async () => {
  const view: SourceView = { ...LANE_VIEW, actions: [pause({ label: "Pause all 2…", bulk: false, items: ["yard:reefer-1", "yard:reefer-2"] })] };
  await open({ getEntity: () => Promise.resolve(laneDetail()), entityView: () => Promise.resolve(view) }, LANE);
  buttonIn(target.querySelector(".tf-acts"), "Pause all 2")!.click();
  flushSync();
  buttonIn(dialog(), "Pause all 2")!.click();
  await settle();

  expect([actionsOf("reefer-1"), actionsOf("reefer-2"), actionsOf("reefer-3")]).toEqual(["Pause all 2 queued", "Pause all 2 queued", "Pause"]);
  expect(target.querySelector("h1")?.textContent?.trim()).toBe("Reefer lane");
});

test("a detail's echo goes with the read that shows its write drawn, not while that read waits on the item's", async () => {
  let item: () => Promise<EntityDetail> = () => Promise.resolve(laneDetail());
  await open({ getEntity: () => item(), entityView: () => Promise.resolve(LANE_VIEW) }, LANE);
  answeredAs = "sent";
  buttonIn(rowOf("reefer-2"), "Pause")!.click();
  flushSync();
  buttonIn(dialog(), "Pause")!.click();
  await settle();
  expect(actionsOf("reefer-2")).toBe("Pause sent");

  // The refresh's read: the view answers at once, the item later. Until both land the old view is drawn, so the echo stands.
  let landItem: () => void = () => {};
  item = () => new Promise((resolve) => (landItem = () => resolve(laneDetail())));
  await emit("item:refreshed", { entity_id: "yard:reefer-2", write_id: null });
  expect(actionsOf("reefer-2")).toBe("Pause sent");

  landItem();
  await settle();
  expect(actionsOf("reefer-2")).toBe("Pause");
});

test("a detail's echo sent before it opened goes with the read on opening, and stays through a held one", async () => {
  echoWrite("yard:reefer-2", "action", "Pause", { write: { id: 41, state: "sent" }, surface: "item" });
  await openLaneCounting(() => ({ ...LANE_VIEW, held_at: new Date(Date.now() - 60_000).toISOString() }));
  expect(actionsOf("reefer-2")).toBe("Pause sent");
  unmount(page!);
  page = null;

  await openLaneCounting();
  expect(actionsOf("reefer-2")).toBe("Pause");
});

test("a detail says its times in the zone its view names, and a section read by itself in its own (#3002)", async () => {
  const log = (at: string): SourceView["sections"][number]["blocks"] => [{ type: "timeline", entries: [{ at, tone: "info", label: "Crane", text: "Moved" }] }];
  const section = (id: string, deferred: boolean, blocks: SourceView["sections"][number]["blocks"]) => ({ id, title: id, count: null, deferred, blocks });
  await open({
    getEntity: () => Promise.resolve(detail()),
    entityView: (_: string, asked?: string | null) =>
      Promise.resolve(
        asked === "later"
          ? { zone: "Pacific/Auckland", sections: [section("later", false, log("2026-12-01T14:19:58.330Z"))], actions: [] }
          : { zone: "UTC", sections: [section("now", false, log("2026-12-01T14:19:58.330Z")), section("later", true, [])], actions: [] },
      ),
  });
  const times = () => [...target.querySelectorAll("time")].map((one) => [one.textContent, one.title]);
  expect(times()).toEqual([["14:19:58.330", "14:19:58.330 UTC · 15:19:58.330 here"]]);
  expect(target.querySelector(".tf-live-zone"), "a detail has no Live control and no word").toBeNull();
  buttonIn(target, "Show later")!.click();
  await settle();
  expect(times()[1]).toEqual(["03:19:58.330", "03:19:58.330 Pacific/Auckland · 15:19:58.330 here"]);
});
