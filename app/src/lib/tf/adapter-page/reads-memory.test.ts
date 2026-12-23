/**
 * The page's last 32 answers, kept by address for the session (#3058): an address among them paints from memory in
 * the frame it is opened, and is read from the source only once its pace has passed since that answer. The draws of
 * the addresses `J` and `K` lead to are kept there too, asked of the mirror alone.
 */
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { Pace, PageAddress, ShownView, SourceView } from "../../ipc/entity";
import { SUITE_NOW } from "../../shell/test-clock";
import { paceInForce } from "./paces.svelte";
import { REMEMBERED_MOST } from "./remembered";
import { PageReads } from "./reads.svelte";

const PACE: Pace = "15s";
const PACE_MS = 15_000;

const at = (path: string): PageAddress => ({ page: "yard", path, state: {} });
const answer = (words: string): SourceView => ({
  sections: [{ id: "page", title: "page", count: null, deferred: false, blocks: [{ type: "text", text: words, markdown: false }] }],
  actions: [],
});
const drawnText = (reads: PageReads) => {
  const block = reads.view?.sections[0]?.blocks[0];
  return block?.type === "text" ? block.text : null;
};

/** What the page asked of the backend, in order: `view <path>` for a source read, `held <path>` for the mirror's. */
let asked: string[] = [];
/** Each path's source answer: what the source holds now. */
let holds: Map<string, string>;
/** Each path's mirror draw, `page_held`'s answer. */
let draws: Map<string, ShownView>;

function pageReads(pace: (view: SourceView) => Pace = () => PACE): PageReads {
  return new PageReads(
    {
      pageView: (_source, address) => {
        asked.push(`view ${address.path}`);
        return Promise.resolve(answer(holds.get(address.path) ?? `${address.path} from the source`));
      },
      pageHeld: (_source, address) => {
        asked.push(`held ${address.path}`);
        return Promise.resolve(draws.get(address.path) ?? null);
      },
    },
    () => new Set(),
    null,
    pace,
  );
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: SUITE_NOW });
  asked = [];
  holds = new Map();
  draws = new Map();
});

afterEach(() => {
  vi.useRealTimers();
});

test("an address read within its pace paints from memory in the frame it opens, with no call to the backend", async () => {
  const reads = pageReads();
  await expect(reads.read("a", at("transfer/1"))).resolves.toBe("answered");
  await expect(reads.read("a", at("transfer/2"))).resolves.toBe("answered");
  await settled();
  asked = [];
  holds.set("transfer/1", "transfer/1 changed since");
  vi.setSystemTime(SUITE_NOW + PACE_MS - 1_000);

  const back = reads.read("a", at("transfer/1"));
  expect(drawnText(reads), "painted before anything was awaited").toBe("transfer/1 from the source");
  expect(reads.drawn).toBe(JSON.stringify(["a", at("transfer/1")]));
  expect(reads.heldAt, "an answer within its pace is drawn as current").toBeNull();
  expect(reads.synced).toBe(false);
  await expect(back).resolves.toBe("remembered");
  await settled();
  expect(asked, "no source read and no held answer asked").toEqual([]);
  expect(drawnText(reads)).toBe("transfer/1 from the source");
  expect(reads.answeredAt, "when the remembered answer was read, for the watch's next read").toBe(SUITE_NOW);
});

test("past its pace an address paints from memory under the time it was read, and is read from the source behind", async () => {
  const reads = pageReads();
  await reads.read("a", at("transfer/1"));
  await reads.read("a", at("transfer/2"));
  await settled();
  asked = [];
  holds.set("transfer/1", "transfer/1 now");
  vi.setSystemTime(SUITE_NOW + PACE_MS + 1_000);

  const back = reads.read("a", at("transfer/1"));
  expect(drawnText(reads), "painted before anything was awaited").toBe("transfer/1 from the source");
  expect(reads.heldAt, "said to be as of when it was read").toBe(new Date(SUITE_NOW).toISOString());
  await expect(back).resolves.toBe("answered");
  await settled();
  expect(asked, "the source read behind, and no held answer asked").toEqual(["view transfer/1"]);
  expect(drawnText(reads)).toBe("transfer/1 now");
  expect(reads.heldAt).toBeNull();
});

test("a press and the watch's tick read the source even within the pace", async () => {
  const reads = pageReads();
  await reads.read("a", at("transfer/1"));
  asked = [];
  await expect(reads.read("a", at("transfer/1"), "press")).resolves.toBe("answered");
  await expect(reads.read("a", at("transfer/1"), "tick")).resolves.toBe("answered");
  expect(asked).toEqual(["view transfer/1", "view transfer/1"]);
});

test("an address past REMEMBERED_MOST pushes out the one least recently shown", async () => {
  const reads = pageReads();
  for (let n = 1; n <= REMEMBERED_MOST; n += 1) await reads.read("a", at(`transfer/${n}`));
  // The first is shown again, so the second is now the one least recently shown.
  await expect(reads.read("a", at("transfer/1"))).resolves.toBe("remembered");
  await expect(reads.read("a", at(`transfer/${REMEMBERED_MOST + 1}`))).resolves.toBe("answered");
  await settled();
  asked = [];

  await expect(reads.read("a", at("transfer/1")), "still remembered").resolves.toBe("remembered");
  await expect(reads.read("a", at("transfer/3")), "still remembered").resolves.toBe("remembered");
  expect(asked).toEqual([]);
  const second = reads.read("a", at("transfer/2"));
  expect(reads.view, "pushed out: nothing to paint").toBeNull();
  await expect(second).resolves.toBe("answered");
  await settled();
  expect(asked).toEqual(["held transfer/2", "view transfer/2"]);
});

test("the J and K neighbours' draws are asked of the mirror alone, and opening one paints its draw at once", async () => {
  const reads = pageReads();
  draws.set("transfer/3", { ...answer("transfer/3 from the mirror"), held_at: "2026-12-16T11:00:00Z", drawn: true });
  draws.set("transfer/1", { ...answer("transfer/1 from the mirror"), held_at: "2026-12-16T11:00:00Z", drawn: true });
  await reads.read("a", at("transfer/2"));
  await settled();
  asked = [];

  reads.ahead("a", at("transfer/1"));
  reads.ahead("a", at("transfer/3"));
  // Asked again before the first answered: one ask each.
  reads.ahead("a", at("transfer/3"));
  await settled();
  expect(asked, "the mirror's draw alone, once each, and no source read").toEqual(["held transfer/1", "held transfer/3"]);
  expect(drawnText(reads), "what is drawn stays").toBe("transfer/2 from the source");
  asked = [];

  const next = reads.read("a", at("transfer/3"));
  expect(drawnText(reads), "J paints the drawn-ahead draw before anything was awaited").toBe("transfer/3 from the mirror");
  expect(reads.synced, "drawn from the mirror, as of the last sync").toBe(true);
  expect(reads.heldAt).toBe("2026-12-16T11:00:00Z");
  await expect(next).resolves.toBe("answered");
  await settled();
  expect(asked, "read from the source behind, the held answer not asked again").toEqual(["view transfer/3"]);
  expect(drawnText(reads)).toBe("transfer/3 from the source");
  expect(reads.synced).toBe(false);
});

test("an address already remembered is not drawn ahead again, and a draw ahead never replaces the source's answer", async () => {
  const reads = pageReads();
  draws.set("transfer/1", { ...answer("transfer/1 from the mirror"), held_at: "2026-12-16T11:00:00Z", drawn: true });
  await reads.read("a", at("transfer/1"));
  await reads.read("a", at("transfer/2"));
  await settled();
  asked = [];
  reads.ahead("a", at("transfer/1"));
  await settled();
  expect(asked).toEqual([]);
  await expect(reads.read("a", at("transfer/1"))).resolves.toBe("remembered");
  expect(drawnText(reads)).toBe("transfer/1 from the source");
});

test("a write sent on a source leaves its remembered answers drawn, but read behind", async () => {
  const reads = pageReads();
  await reads.read("a", at("transfer/1"));
  await reads.read("a", at("transfer/2"));
  await settled();
  asked = [];
  reads.wrote("a");
  const back = reads.read("a", at("transfer/1"));
  expect(drawnText(reads)).toBe("transfer/1 from the source");
  await expect(back).resolves.toBe("answered");
  expect(asked).toEqual(["view transfer/1"]);
});

test("a mirror draw whose pace in force is press settles immediately without calling pageView and keeps writes enabled", async () => {
  const action = {
    write_op: "source_action",
    label: "Recover",
    fields: [],
    confirm: null,
    primary: true,
    danger: false,
    entity: "a:p1",
    values: {},
    disabled: null,
    with_settings: false,
    line_comments: "none" as const,
  };
  const pressView: SourceView = {
    sections: [
      {
        id: "page",
        title: "page",
        count: null,
        deferred: false,
        blocks: [
          { type: "page_head", title: "Order", chip: "completed", tone: "ok", sub: null, crumbs: [], facts: [], tabs: [], actions: [action], pace: "press" },
          { type: "text", text: "ended from mirror", markdown: false },
        ],
      },
    ],
    actions: [action],
  };
  draws.set("process/1", { ...pressView, held_at: "2026-12-16T11:00:00Z", drawn: true });
  const reads = pageReads((v) => {
    const head = v.sections[0]?.blocks[0];
    return head?.type === "page_head" && head.pace !== undefined ? head.pace : "15s";
  });

  await expect(reads.read("a", at("process/1"))).resolves.toBe("remembered");
  expect(asked, "only pageHeld asked; pageView never called").toEqual(["held process/1"]);
  expect(reads.checking).toBe(false);
  expect(reads.synced).toBe(true);
  expect(reads.heldAt).toBe("2026-12-16T11:00:00Z");
  expect(reads.view?.actions[0]?.disabled, "writes are not disabled by fromSync when no live read is pending").toBeNull();

  // Revisiting from session memory asks nothing at all, even hours later.
  asked = [];
  vi.setSystemTime(SUITE_NOW + 3_600_000);
  await expect(reads.read("a", at("process/2"))).resolves.toBe("answered");
  asked = [];
  await expect(reads.read("a", at("process/1"))).resolves.toBe("remembered");
  expect(asked).toEqual([]);
  expect(reads.checking).toBe(false);

  // Explicit R press still reads the source live.
  await expect(reads.read("a", at("process/1"), "press")).resolves.toBe("answered");
  expect(asked).toEqual(["view process/1"]);
});

test("a fresh non-drawn held answer skips pageView on first open", async () => {
  draws.set("transfer/fresh", {
    ...answer("from held_read 3s ago"),
    held_at: new Date(SUITE_NOW - 3_000).toISOString(),
  });
  const reads = pageReads();
  await expect(reads.read("a", at("transfer/fresh"))).resolves.toBe("remembered");
  expect(asked).toEqual(["held transfer/fresh"]);
  expect(drawnText(reads)).toBe("from held_read 3s ago");
  expect(reads.heldAt).toBeNull();
  expect(reads.checking).toBe(false);
});

test("a press-paced view stays fresh in memory across revisits until a write invalidates it", async () => {
  const reads = pageReads(() => "press");
  await expect(reads.read("a", at("transfer/p1"))).resolves.toBe("answered");
  await expect(reads.read("a", at("transfer/p2"))).resolves.toBe("answered");
  asked = [];
  vi.setSystemTime(SUITE_NOW + 86_400_000);
  await expect(reads.read("a", at("transfer/p1"))).resolves.toBe("remembered");
  expect(asked).toEqual([]);

  // After a write, reopening reads behind.
  reads.wrote("a");
  await expect(reads.read("a", at("transfer/p1"))).resolves.toBe("answered");
  expect(asked).toEqual(["view transfer/p1"]);
});

test("reader choice 'press' overrides adapter view paces while other choices respect view pace", () => {
  expect(paceInForce("15s", "press", "5s")).toEqual({ pace: "press", whose: "reader" });
  expect(paceInForce("2s", "press", "5s")).toEqual({ pace: "press", whose: "reader" });
  expect(paceInForce("1m", "press", "5s")).toEqual({ pace: "press", whose: "reader" });
  expect(paceInForce("press", "5s", "15s")).toEqual({ pace: "press", whose: "view" });
  expect(paceInForce("15s", "5s", "5s")).toEqual({ pace: "15s", whose: "view" });
  expect(paceInForce(null, "1m", "5s")).toEqual({ pace: "1m", whose: "reader" });
  expect(paceInForce(null, null, "5s")).toEqual({ pace: "5s", whose: "source" });
});
