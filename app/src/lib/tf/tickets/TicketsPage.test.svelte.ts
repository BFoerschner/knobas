/**
 * Tickets in the ticket-first shell (#810): the ticket board and the list
 * over `mini_board`, the filter bar sending its query to the server, the
 * outlined selected card, and no preview beside them (ux18).
 */
import { wordAlternatives } from "./needles";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, onTestFinished, test, vi } from "vitest";

import type { ContextRow, LanesAsked, MiniBoard, MiniBoardCard } from "../../ipc/entity";
import type { TicketView, TicketViewDraft, TicketViewRow } from "../../ipc/search";
import { toasts } from "../../shell/toasts.svelte";
import TicketsPage, { type TicketsPorts } from "./TicketsPage.svelte";
import { sourceRoles } from "../roles.svelte";
import { LANE_FIELDS, laneOf } from "./tickets";
import { until } from "../../shell/test-wait";

// Every command that reaches the bridge past the page's ports, by name: the
// page takes its reads through `ports`, so the list stays empty unless a read
// bypasses them (as `promote_context` would have, #1030).
const bridged = vi.hoisted(() => [] as string[]);
vi.mock("@tauri-apps/api/core", async (original) => ({
  ...(await original<typeof import("@tauri-apps/api/core")>()),
  invoke:(command: string) => {
    bridged.push(command);
    return Promise.reject(new Error("no bridge in this suite"));
  },
}));

// The local filters rank through the app's ranking (#2535): here a letters-in-order stand-in, its held ranking counted.
vi.mock("../../ipc/search", async (actual) => {
  const fuzzy = (await import("../filter/test-fuzzy")).fuzzyIpc();
  return { ...(await actual<object>()), ...fuzzy, fuzzyRankHeld: vi.fn(fuzzy.fuzzyRankHeld) };
});

// The board laid over its echoes, counted (the ux30 end gate): a write's answer must not lay it over again.
vi.mock("./echo-board", async (original) => {
  const real = await original<typeof import("./echo-board")>();
  return { ...real, withStatusEchoes: vi.fn(real.withStatusEchoes) };
});
let target: HTMLElement;
let page: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  bridged.length = 0;
  location.hash = "#/tickets";
  target = document.createElement("div");
  document.body.appendChild(target);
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

function card(key: string, title: string, extra: Partial<MiniBoardCard> = {}): MiniBoardCard {
  return {
    entity_id: `jira:${key}`,
    source_id: "jira",
    key,
    title,
    // The harness's board puts the status it stands in on each card.
    status: null,
    priority: null,
    issue_type: null,
    assignee: null,
    updated_at: null,
    path: null,
    parent_title: null,
    mine: false,
    labels: [],
    comment_count: null,
    signals: [],
    ...extra,
  };
}

/** Twelve To Do, one In Progress and five Done tickets; PAY-1 is mine. */
const CORPUS: { status: string; card: MiniBoardCard }[] = [
  ...Array.from({ length: 12 }, (_, i) => ({
    status: "To Do",
    card: card(`PAY-${i + 1}`, i === 0 ? "Retry failed SEPA payouts" : `Ticket ${i + 1}`, {
      mine: i === 0,
      assignee: i === 0 ? "mara.lindqvist" : "jonas.becker",
      issue_type: "Story",
      priority: "High",
      path: i === 0 ? "PAY-200" : null,
      parent_title: i === 0 ? "Payout reliability" : null,
      comment_count: i === 0 ? 3 : null,
      updated_at: `2026-08-${String(22 - i).padStart(2, "0")}T10:00:00Z`,
    }),
  })),
  {
    status: "In Progress",
    card: card("PAY-40", "Payout dashboard latency", {
      mine: true,
      // An epic the mirror does not hold (#894), and a count of none.
      path: "PAY-300",
      comment_count: 0,
      assignee: "mara.lindqvist",
      assignee_name: "Mara Lindqvist",
      signals: [
        { kind: "failing-build", text: "build failed", tone: "err" },
        { kind: "open-pr", text: "PR #142 open", tone: "info" },
      ],
    }),
  },
  ...Array.from({ length: 5 }, (_, i) => ({ status: "Done", card: card(`PAY-${50 + i}`, `Done ${i}`) })),
];

interface Harness {
  ports: TicketsPorts;
  /** How often the retired contexts read was made: none (#1502). */
  contextReads: number;
  reads: { perColumn: number | null; query: string | null; lanes?: LanesAsked }[];
  /** The ticket views the views read answers with (#812); the writes change it. */
  views: TicketViewRow[];
  saved: TicketViewDraft[];
  deleted: string[];
  /** Every `hide_saved_view` (#878): the view and whether it was hidden. */
  hidden: [string, boolean][];
  /** Every `open_saved_view` (#878). */
  opened: string[];
  /** Every `translate_ticket_view` (#1208). */
  translated: string[];
}

/**
 * A whole board in lanes (#939), as `mini_board` answers: each lane's
 * column capped at `perColumn`, lanes biggest first (ties by key here), the
 * first `lanes.first` sent and the rest counted.
 */
function inLanes(whole: MiniBoard, lanes: LanesAsked, perColumn: number | null): MiniBoard {
  const keys = [...new Set(whole.columns.flatMap((column) => column.cards.map((card) => laneOf(card, lanes.by))))];
  const ranked = keys
    .map((key) => {
      const columns = whole.columns
        .map((column) => {
          const ids = column.cards.filter((card) => laneOf(card, lanes.by) === key).map((card) => card.entity_id);
          return { status: column.status, ids: perColumn === null ? ids : ids.slice(0, perColumn), total: ids.length };
        })
        .filter((cell) => cell.total > 0);
      return { key, count: columns.reduce((all, cell) => all + cell.total, 0), columns };
    })
    .sort((a, b) => b.count - a.count || a.key.localeCompare(b.key));
  const sent = ranked.slice(0, lanes.first);
  const kept = new Set(sent.flatMap((lane) => lane.columns.flatMap((cell) => cell.ids)));
  return {
    columns: whole.columns.map((column) => ({ ...column, cards: column.cards.filter((card) => kept.has(card.entity_id)) })),
    sources: whole.sources,
    lanes: sent,
    more_lanes: ranked.length - sent.length,
  };
}

/** Board reads answered over {@link CORPUS}, the query read as words that must all appear. */
function harness(
  contexts: ContextRow[] = [],
  views: TicketViewRow[] = [],
  corpus: { status: string; card: MiniBoardCard }[] = CORPUS,
): Harness {
  const reads: Harness["reads"] = [];
  const h: Harness = {
    reads,
    contextReads: 0,
    views,
    saved: [],
    deleted: [],
    hidden: [],
    opened: [],
    translated: [],
    ports: {
      views: () => Promise.resolve(h.views.map((row) => ({ ...row }))),
      saveView: (draft) => {
        h.saved.push(draft);
        const id = draft.id ?? draft.name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
        const made: TicketView = {
          ...draft,
          id,
          position: draft.position ?? h.views.length,
        };
        h.views = [...h.views.filter((row) => row.id !== id), { ...made, count: 1, unreadable: null, saved_view_source: null }].sort(
          (a, b) => a.position - b.position,
        );
        return Promise.resolve(made);
      },
      deleteView: (id) => {
        h.deleted.push(id);
        h.views = h.views.filter((row) => row.id !== id);
        return Promise.resolve();
      },
      hideView: (id, hidden) => {
        h.hidden.push([id, hidden]);
        const row = h.views.find((each) => each.id === id);
        if (row?.saved_view_source) row.saved_view_source = { ...row.saved_view_source, hidden };
        return Promise.resolve();
      },
      translateView: (id) => {
        h.translated.push(id);
        return Promise.resolve(null);
      },
      openView: (id) => {
        h.opened.push(id);
        const row = h.views.find((each) => each.id === id);
        if (row?.saved_view_source) row.saved_view_source = { ...row.saved_view_source, new: false };
        return Promise.resolve();
      },
      board: (perColumn, query, _savedView, lanes) => {
        reads.push(lanes ? { perColumn, query, lanes } : { perColumn, query });
        // Grammar keys narrow nothing here; the reads record them. The words are what the filter holds, a phrase whole:
        // not the needles, which add the key a key typed with a space spells, to mark, never to narrow (ux26).
        const words = wordAlternatives(query ?? "").flatMap((alternative) => alternative.holds);
        const kept = corpus.filter(({ card }) =>
          words.every((word) => `${card.key} ${card.title}`.toLowerCase().includes(word)),
        );
        const board: MiniBoard = { columns: [], sources: [], lanes: [], more_lanes: 0 };
        for (const status of ["To Do", "In Progress", "Done"]) {
          // Each card carries the status it stands in (#1423).
          const cards = kept.filter((entry) => entry.status === status).map((entry) => ({ ...entry.card, status }));
          if (cards.length === 0) continue;
          board.columns.push({
            status,
            cards: lanes || perColumn === null ? cards : cards.slice(0, perColumn),
            total: cards.length,
          });
        }
        if (lanes) return Promise.resolve(inLanes(board, lanes, perColumn));
        return Promise.resolve(board);
      },
      // No longer a port: a page that still asked would count here (#1502).
      ...{
        contexts: () => {
          h.contextReads++;
          return Promise.resolve(contexts);
        },
      },
      suggestions: () =>
        Promise.resolve({
          fields: [
            { key: "issuetype", value: "Story", detail: "" },
            { key: "issuetype", value: "Bug", detail: "" },
            { key: "assignee", value: "@me", detail: "you" },
          ],
          parents: [],
        }),
    },
  };
  return h;
}

/** Opens the page; the filter's typing pause is none unless a test asks for one. */
async function open(h: Harness, _timed: string | null = null, viewId: string | null = null, typingPause = 0) {
  page = mount(TicketsPage, { target, props: { ready: true, ports: h.ports, viewId, typingPause } });
  await settle();
}

const count = () => target.querySelector(".tf-fcount")!.textContent;
const field = () => target.querySelector<HTMLInputElement>(".tf-fbar input[data-filter]")!;

function type(input: HTMLInputElement, char: string) {
  const at = input.selectionStart ?? input.value.length;
  input.value = input.value.slice(0, at) + char + input.value.slice(at);
  input.setSelectionRange(at + 1, at + 1);
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

const lanesSelect = () => target.querySelector<HTMLSelectElement>('select[aria-label="Lanes"]');
function chooseLanes(value: string) {
  const select = lanesSelect()!;
  select.value = value;
  select.dispatchEvent(new Event("change", { bubbles: true }));
}
// ---- ticket views (#812) ----

function view(id: string, name: string, group: string, position: number, extra: Partial<TicketViewRow> = {}): TicketViewRow {
  return {
    id,
    name,
    group,
    position,
    query: "",
    layout: "board",
    columns: [],
    lanes: "none",
    card_fields: ["type", "signals", "comments", "assignee"],
    list_columns: ["key", "summary", "status", "priority", "signals", "assignee", "updated"],
    list_sort: null,
    show_all: false,
    saved_view: null,
    count: 3,
    unreadable: null,
    saved_view_source: null,
    ...extra,
  };
}

function menuOf(name: string): HTMLButtonElement {
  return target.querySelector<HTMLButtonElement>(`button[aria-label="More for ${name}"]`)!;
}

function menuItem(label: string): HTMLButtonElement {
  return [...target.querySelectorAll<HTMLButtonElement>("[role=menuitem]")].find((b) => b.textContent === label)!;
}

const dialog = () => document.querySelector<HTMLElement>("[role=dialog]");

test("a card counts its comments above zero and names its epic", async () => {
  await open(harness());
  const mine = target.querySelector('.tf-tcard[data-entity="jira:PAY-1"]')!;
  expect(mine.querySelector(".tf-comments")!.textContent).toBe("3 comments");
  expect(mine.querySelector(".tf-cep")!.textContent).toBe("PAY-200 Payout reliability");

  // A count of none draws nothing, nor does a count that never answered,
  // and an epic the mirror does not hold is its key alone (ADR-0007).
  const other = target.querySelector<HTMLElement>('.tf-tcard[data-entity="jira:PAY-40"]')!;
  expect(other.querySelector(".tf-comments")).toBeNull();
  expect(target.querySelector('.tf-tcard[data-entity="jira:PAY-2"] .tf-comments')).toBeNull();
  expect(other.querySelector(".tf-cep")!.textContent).toBe("PAY-300");
});

test("a view whose text the grammar cannot read opens as text with a line naming the part, and reads no tickets", async () => {
  const h = harness([], [
    view("next", "Next sprint", "Mine", 0, { query: "sprint:next retry", count: null, unreadable: "sprint:next" }),
  ]);
  await open(h, null, "next");
  expect(h.reads).toEqual([]);
  expect(target.querySelector(".tf-q")!.textContent).toBe("sprint:next retry");
  expect(target.querySelector(".tf-vw-warn")!.textContent!.replace(/\s+/g, " ").trim()).toBe(
    "The search cannot read sprint:next in this view, so it shows no tickets.",
  );
  expect(target.querySelector(".tf-fbar input[data-filter]")).toBeNull();
  expect(target.querySelector(".tf-views .tf-vw-row .tf-count")).toBeNull();
});

test("Save as a view saves the view's text plus the chips, dropdowns and words, with how the tickets show", async () => {
  const h = harness([], [view("pay", "Payments (PAY)", "Projects", 0, { query: "project:PAY" })]);
  await open(h, null, "pay");
  [...target.querySelectorAll<HTMLButtonElement>(".tf-fchips button")].find((b) => b.textContent === "Story")!.click();
  type(field(), "r");
  target.querySelector<HTMLButtonElement>('[aria-label="Layout"] button:last-child')!.click();
  await settle();
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Save as a view…")!.click();
  await settle();
  expect(dialog()!.querySelector("h2")!.textContent).toBe("New view");
  expect(dialog()!.querySelector("code")!.textContent).toBe("project:PAY issuetype:Story r");
  expect(dialog()!.textContent).toContain("Kept in knobas. No source sees it.");
  const create = [...dialog()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Create view")!;
  expect(create.disabled).toBe(true);
  const name = dialog()!.querySelector<HTMLInputElement>("input")!;
  name.value = "PAY stories";
  name.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  expect(create.disabled).toBe(false);
  create.click();
  await settle();
  expect(h.saved).toEqual([
    expect.objectContaining({
      id: null,
      name: "PAY stories",
      group: "Projects",
      query: "project:PAY issuetype:Story r",
      layout: "list",
      saved_view: null,
    }),
  ]);
  expect(dialog()).toBeNull();
  expect(location.hash).toBe("#/tickets/pay-stories");
  expect(toasts.items.at(-1)!.text).toBe("Created PAY stories");
});

// ---- the view editor (#814) ----

/**
 * The preview reads a moment after a change (`ViewEditor`'s debounce): wait for that read
 * to reach the harness, then let its answer draw. A fixed 200 ms sleep here lost the race
 * on a two-core runner (#2048). The preview asks for nine cards a column, or whole lanes
 * (`null`); the editor's statuses read asks for one and the page's own reads for 8 or 50.
 */
async function previewed(h: Harness) {
  const sent = h.reads.length;
  const preview = (read: Harness["reads"][number]) => read.perColumn === 9 || read.perColumn === null;
  await until(() => h.reads.slice(sent).some(preview), "the preview's debounced read");
  await settle();
}

const inDialog = (label: string) =>
  [...dialog()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent!.trim() === label)!;

test("Edit view opens the text as conditions, saves over the view under its id, and keeps a text left alone as typed", async () => {
  const h = harness([], [view("bugs", "Bugs", "Mine", 0, { query: 'issuetype:Bug   assignee:me "sepa retry"' })]);
  await open(h, null, "bugs");
  [...target.querySelectorAll<HTMLButtonElement>(".tf-board-head button")].find((b) => b.textContent === "Edit view…")!.click();
  await previewed(h);
  expect(dialog()!.querySelector("h2")!.textContent).toBe("Edit Bugs");
  const fields = [...dialog()!.querySelectorAll<HTMLSelectElement>('select[aria-label="Field"]')].map((s) => s.value);
  expect(fields).toEqual(["issuetype", "assignee"]);
  // `me` is the Me the suggestions offer as `@me`.
  expect(inDialog("Me").getAttribute("aria-pressed")).toBe("true");
  expect(dialog()!.querySelector<HTMLInputElement>('input[aria-label="Words in the key or summary"]')!.value).toBe('"sepa retry"');
  inDialog("Save view").click();
  await settle();
  expect(h.saved.at(-1)).toEqual(
    expect.objectContaining({ id: "bugs", position: 0, query: 'issuetype:Bug   assignee:me "sepa retry"' }),
  );
  expect(toasts.items.at(-1)!.text).toBe("Saved Bugs");

  // Changed, it writes new text.
  menuOf("this view").click();
  await settle();
  menuItem("Edit view…").click();
  await previewed(h);
  inDialog("Story").click();
  await settle();
  inDialog("Save view").click();
  await settle();
  expect(h.saved.at(-1)!.query).toBe('issuetype:Bug issuetype:Story assignee:me "sepa retry"');
});

/**
 * Two sources besides Jira (#1200): `tracker`, of an adapter kind the shell
 * has never seen, fills the ticket system; `notes` fills only the wiki,
 * though it has ticket-kind items. TRK-2 is a ticket whose source declares
 * none of the lane and column paths.
 */
const TRACKER_CORPUS: { status: string; card: MiniBoardCard }[] = [
  {
    status: "To Do",
    card: card("TRK-1", "Rotate the relay keys", {
      entity_id: "tracker:TRK-1",
      source_id: "tracker",
      path: "TRK-9",
      parent_title: "Relay hardening",
      assignee: "ada.byron",
      priority: "P1",
      issue_type: "Chore",
      labels: ["infra"],
      updated_at: "2026-08-21T10:00:00Z",
    }),
  },
  {
    status: "In Progress",
    card: card("TRK-2", "Undeclared fields", { entity_id: "tracker:TRK-2", source_id: "tracker" }),
  },
  { status: "To Do", card: card("NOTE-1", "A page's to-do", { entity_id: "notes:NOTE-1", source_id: "notes" }) },
];

/**
 * {@link harness} over {@link TRACKER_CORPUS}, its board asked for a role
 * narrowed to `fillers`, as `mini_board` narrows to the sources the mirror
 * says fill it (#1299). `roles` is every role a board read asked for.
 */
function trackerHarness(fillers: string[] = ["tracker"]) {
  const h = harness([], [], TRACKER_CORPUS);
  const whole = h.ports.board;
  const roles: (string | undefined)[] = [];
  h.ports.board = async (perColumn, query, savedView, lanes, role) => {
    roles.push(role);
    const board = await whole(perColumn, query, savedView, lanes);
    if (role === undefined) return board;
    const kept = (column: MiniBoard["columns"][number]) => column.cards.filter((c) => fillers.includes(c.source_id));
    const columns = board.columns
      .map((column) => ({ ...column, cards: kept(column), total: kept(column).length }))
      .filter((column) => column.total > 0);
    const ids = new Set(columns.flatMap((column) => column.cards.map((c) => c.entity_id)));
    const laned = board.lanes
      .map((lane) => ({ ...lane, columns: lane.columns.map((cell) => ({ ...cell, ids: cell.ids.filter((id) => ids.has(id)) })) }))
      .map((lane) => ({ ...lane, columns: lane.columns.map((cell) => ({ ...cell, total: cell.ids.length })) }))
      .map((lane) => ({ ...lane, count: lane.columns.reduce((all, cell) => all + cell.total, 0) }))
      .filter((lane) => lane.count > 0);
    return { ...board, columns, lanes: laned };
  };
  return { h, roles };
}

const keysOnBoard = () => [...target.querySelectorAll(".tf-tcard")].map((el) => el.textContent!.match(/[A-Z]+-\d+/)![0]);

test("a source of any adapter kind that fills the ticket system has its tickets on the board, the list and every lane (#1200, #1299)", async () => {
  const { h, roles } = trackerHarness();
  await open(h);

  expect(roles[0]).toBe("ticket-system");
  expect(keysOnBoard().sort()).toEqual(["TRK-1", "TRK-2"]);
  expect(count()).toBe("2 tickets");

  // Every lane option: TRK-1 under its value, TRK-2, which declares none of them, under none.
  const expected: Record<string, string[]> = {
    epic: ["No epic 1", "TRK-9 1"],
    assignee: ["Unassigned 1", "ada.byron 1"],
    priority: ["No priority 1", "P1 1"],
    issuetype: ["Chore 1", "No type 1"],
    label: ["infra 1", "No label 1"],
  };
  for (const [field] of LANE_FIELDS.filter(([field]) => field !== "none")) {
    chooseLanes(field);
    await settle();
    expect(roles.at(-1)).toBe("ticket-system");
    expect(target.querySelector(".tf-empty")).toBeNull();
    const heads = [...target.querySelectorAll(".tf-lane h2")].map((h2) => h2.textContent!.replace(/\s+/g, " ").trim());
    expect(heads.sort()).toEqual(expected[field]!.slice().sort());
    expect(keysOnBoard().sort()).toEqual(["TRK-1", "TRK-2"]);
  }
  chooseLanes("none");
  await settle();

  [...target.querySelectorAll<HTMLButtonElement>('[aria-label="Layout"] button')].find((b) => b.textContent === "List")!.click();
  await settle();
  const listed = [...target.querySelectorAll<HTMLElement>(".tf-tbl tbody tr")].map((tr) =>
    [...tr.querySelectorAll("td")].map((td) => td.textContent!.trim()),
  );
  expect(listed.map((cells) => cells[0]).sort()).toEqual(["TRK-1", "TRK-2"]);
  const bare = listed.find((cells) => cells[0] === "TRK-2")!;
  // Key, Summary, Status, Priority, Signals, Assignee, Updated: nothing declared, nothing drawn.
  expect(bare).toEqual(["TRK-2", "Undeclared fields", "In progress", "", "", "Unassigned", "never"]);
});

// ---- moving a ticket (ADR-0054, ticket-edit decisions sections 3 to 12) ----

/** The move ports a test drives: the writes queued, the follow's ears, and the events the page listens to. */
function movable(h: Harness, reach: string[] = ["In Progress", "Done"], submit?: (payload: unknown) => Promise<unknown>) {
  const sent: unknown[] = [];
  const ears = new Map<number, ((row: unknown) => void)[]>();
  const heard = new Map<string, (event: { payload: unknown }) => void>();
  let id = 100;
  sourceRoles.take([{ id: "jira", display_name: "Tidewater Jira", roles: [], role_misses: [], write_ops: ["transition"] }]);
  onTestFinished(() => sourceRoles.forget());
  h.ports.listen = (event, handler) => {
    heard.set(event, handler);
    return Promise.resolve(() => {});
  };
  h.ports.moves = {
    submitWrite: (payload) => {
      sent.push(payload);
      if (submit) return submit(payload) as never;
      return Promise.resolve({ id: id++, state: "pending", entity_id: (payload as { Transition: { entity: string } }).Transition.entity } as never);
    },
    discardWrite: () => Promise.resolve(),
    reachableTransitions: () => Promise.resolve(reach),
    follower: {
      follow: (write, hear) => {
        const all = ears.get(write) ?? [];
        all.push(hear as (row: unknown) => void);
        ears.set(write, all);
        return () => ears.set(write, (ears.get(write) ?? []).filter((one) => one !== hear));
      },
    },
    pendingWrites: () => Promise.resolve([]),
    listen: () => Promise.resolve(() => {}),
  };
  return { sent, ears, heard };
}

/** The cards' keys in the board column headed `status`, top to bottom. */
const inColumn = (status: string) => {
  const col = [...target.querySelectorAll(".tf-col")].find((one) => one.querySelector("h3")!.textContent!.trim().startsWith(status));
  return [...(col?.querySelectorAll<HTMLElement>(".tf-tcard") ?? [])].map((one) => one.dataset.entity!.replace("jira:", ""));
};
const chipOf = (key: string) => target.querySelector(`[data-entity="jira:${key}"] .tf-twrite .tf-won`)?.textContent ?? null;

test("a move from the card's menu stands the card at the top of its new column with Queued before the queue answers, and a read that shows it settles it in place", async () => {
  const corpus = CORPUS.map((entry) => ({ ...entry }));
  const h = harness([], [], corpus);
  const { heard } = movable(h, ["In Progress", "Done"], () => new Promise(() => {}));
  await open(h);
  const { moveProvider } = await import("./moves.svelte");
  moveProvider()!.move("jira:PAY-3", "In Progress");
  flushSync();
  expect(inColumn("In progress")).toEqual(["PAY-3", "PAY-40"]);
  expect(inColumn("To do")).not.toContain("PAY-3");
  expect(chipOf("PAY-3")).toBe("Queued");
  // A board read that still says the old status keeps it where it was moved.
  heard.get("sync:state")?.({ payload: { source_id: "jira", running: false } });
  await settle();
  expect(inColumn("In progress")).toEqual(["PAY-3", "PAY-40"]);
  expect(chipOf("PAY-3")).toBe("Queued");
  // The source moved it: the read shows it, the chip goes and nothing moves.
  const box = target.querySelector('[data-entity="jira:PAY-3"]')!.getBoundingClientRect();
  corpus.find((entry) => entry.card.key === "PAY-3")!.status = "In Progress";
  heard.get("sync:state")?.({ payload: { source_id: "jira", running: false } });
  await settle();
  expect(chipOf("PAY-3")).toBeNull();
  expect(inColumn("In progress")[0]).toBe("PAY-3");
  expect(target.querySelector('[data-entity="jira:PAY-3"]')!.getBoundingClientRect()).toEqual(box);
});

test("a refused move puts the card back in its column at its place, with the source's note", async () => {
  const h = harness();
  const { ears } = movable(h);
  await open(h);
  const before = inColumn("To do");
  const { moveProvider, ticketNotes } = await import("./moves.svelte");
  moveProvider()!.move("jira:PAY-3", "Done");
  await settle();
  expect(inColumn("To do")).not.toContain("PAY-3");
  const write = [...ears.keys()].at(-1)!;
  for (const hear of [...ears.get(write)!]) hear({ id: write, state: "refused", entity_id: "jira:PAY-3", detail: "No move from To Do to Done.", held_snapshot: null });
  await settle();
  expect(inColumn("To do")).toEqual(before);
  expect(chipOf("PAY-3")).toBeNull();
  ticketNotes["jira:PAY-3"] = { write, tone: "err", lead: "Not moved to Done.", words: "No move from To Do to Done." };
  flushSync();
  expect(target.querySelector('[data-entity="jira:PAY-3"] .tf-trefused')?.textContent).toContain("Not moved to Done. No move from To Do to Done.");
});

// ---- a ticket's fields from its card (ADR-0054, ticket-edit decisions section 26) ----

const PEOPLE = [
  { value: "mara.lindqvist", label: "Mara Lindqvist" },
  { value: "jonas.becker", label: "Jonas Becker" },
];

/** Moves and field edits on, every write into one list in the order queued; the ticket's fields as a Jira answers them. */
function editable(h: Harness, reach: string[] = ["In Progress", "Done"]) {
  const moving = movable(h, reach);
  sourceRoles.take([{ id: "jira", display_name: "Tidewater Jira", roles: [], role_misses: [], write_ops: ["transition", "edit_ticket"] }]);
  let id = 500;
  const asked: string[] = [];
  h.ports.fields = {
    submitWrite: (payload) => {
      moving.sent.push(payload);
      return Promise.resolve({ id: id++, state: "pending" } as never);
    },
    refused: () => Promise.resolve([]),
    fields: {
      ticketFields: (entityId) => {
        asked.push(entityId);
        const one = CORPUS.find((entry) => entry.card.entity_id === entityId)?.card;
        return Promise.resolve({
          fields: [
            { id: "assignee", label: "Assignee", kind: { type: "search", scope: "PAY", person: true }, value: one?.assignee ?? null, required: false },
            { id: "priority", label: "Priority", kind: { type: "choice", options: [{ value: "High", label: "High" }, { value: "Low", label: "Low" }] }, value: one?.priority ?? null, required: true },
          ],
        });
      },
      fieldOptions: () => Promise.resolve({ options: PEOPLE, complete: true }),
    },
    follower: { follow: () => () => {} },
  };
  // The page's moves' writes are counted in the same list: `movable` pushes them.
  return { ...moving, asked };
}

test("Priority from a card's menu queues EditTicket with that priority alone, drawn on the card at once", async () => {
  const h = harness();
  const { sent } = editable(h);
  await open(h);
  const { fieldProvider } = await import("./card-fields.svelte");
  fieldProvider()!.priority("jira:PAY-3", "Low", "Low");
  flushSync();
  expect(target.querySelector('[data-entity="jira:PAY-3"] .tf-tkind')?.textContent ?? "").not.toContain("High");
  expect(chipOf("PAY-3")).toBe("Setting, queued");
  await settle();
  expect(sent).toEqual([{ EditTicket: { entity: "jira:PAY-3", title: null, assignee: null, priority: "Low", labels: null, fields: {} } }]);
});
