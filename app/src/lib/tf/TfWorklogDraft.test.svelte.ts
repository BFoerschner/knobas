/**
 * The worklog draft in the new shell (#826, R-13.1 to R-13.3): what it shows,
 * which buttons it offers for which opening, what it sends, and how `Esc`
 * leaves it.
 *
 * The ticking and comment rules are `DraftForm`'s and are witnessed by
 * `WorklogDraft.test.svelte.ts`; the one checked again here is the one the
 * prototype states on screen, that the comment follows the boxes until edited.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { drafts } from "./drafts.svelte";

import type { Candidate, DayRecord, Draft, LoggedWork, ReaderDay, Worklog } from "../ipc/time";
import { createLayers, type Layers } from "./layers.svelte";
import TfWorklogDraft from "./TfWorklogDraft.svelte";
import { waitFor } from "../shell/test-wait";
import type { RefusedWritesPort, WriteAsk } from "../shell/refused-writes";

const TICKET = "jira:PAY-231";

function candidate(id: string, source: Candidate["source"], at: string, bullet: string, entity: string | null = TICKET): Candidate {
  return { id, source, at, entity_id: entity, bullet };
}

/** Two blocks, 09:40–11:50 and 13:58–14:32 Berlin: 2h 44m. */
const DRAFT: Draft = {
  entity_id: TICKET,
  day: "2026-09-03",
  started_at: "2026-09-03T07:40:00Z",
  ended_at: "2026-09-03T12:32:00Z",
  seconds: 164 * 60,
  block_ids: [7, 8],
  running_since: null,
  candidates: [
    candidate("item:gitea:c1", "mirror", "2026-09-03T08:02:00Z", "- commit a41f2c PAY-231 backoff jitter", "gitea:a41f2c"),
    candidate("write:97", "write", "2026-09-03T08:20:00Z", "- replied to Jonas on PR #142"),
  ],
  comment: "- commit a41f2c PAY-231 backoff jitter\n- replied to Jonas on PR #142",
};

const DAY: DayRecord = {
  past_horizon: false,
  open: [],
  blocks: [
    {
      title: "Retry SEPA payouts",
      block: { id: 7, started_at: "2026-09-03T07:40:00Z", ended_at: "2026-09-03T09:50:00Z", target: { kind: "entity", entity_id: TICKET }, kind: "manual", ended_by_relaunch: false, worklog_id: null },
    },
    {
      title: null,
      block: { id: 9, started_at: "2026-09-03T10:00:00Z", ended_at: "2026-09-03T11:00:00Z", target: { kind: "label", label: "lunch" }, kind: "manual", ended_by_relaunch: false, worklog_id: null },
    },
    {
      title: "Retry SEPA payouts",
      block: { id: 8, started_at: "2026-09-03T11:58:00Z", ended_at: "2026-09-03T12:32:00Z", target: { kind: "entity", entity_id: TICKET }, kind: "manual", ended_by_relaunch: false, worklog_id: null },
    },
  ],
};

const WORKLOG: Worklog = {
  id: 3,
  entity_id: TICKET,
  started_at: DRAFT.started_at,
  seconds: DRAFT.seconds,
  comment: DRAFT.comment,
  block_ids: DRAFT.block_ids,
  write_queue_id: 11,
  remote_id: null,
  created_at: "2026-09-03T12:33:00Z",
};

let target: HTMLDivElement;
let app: Record<string, unknown> | undefined;

interface RenderOpts {
  draft?: Draft;
  stopped?: boolean;
  logWork?: () => Promise<Worklog>;
  onbeforelog?: () => Promise<void>;
  layers?: Layers;
  refusedWrites?: RefusedWritesPort;
}

function render(opts: RenderOpts = {}) {
  const sent: ({ entityId: string } & ReaderDay & LoggedWork)[] = [];
  const outcomes: string[] = [];
  /** `stop` and `log`, in the order the dialog asked for them. */
  const order: string[] = [];
  const onlogged = vi.fn();
  app = mount(TfWorklogDraft, {
    target,
    props: {
      draft: opts.draft ?? DRAFT,
      stopped: opts.stopped ?? true,
      layers: opts.layers ?? createLayers(),
      onoutcome: (outcome: string) => void outcomes.push(outcome),
      onbeforelog: () => {
        order.push("stop");
        return (opts.onbeforelog ?? (() => Promise.resolve()))();
      },
      onlogged,
      ports: {
        logWork: (entityId: string, when: ReaderDay, work: LoggedWork) => {
          order.push("log");
          sent.push({ entityId, ...when, ...work });
          return (opts.logWork ?? (() => Promise.resolve(WORKLOG)))();
        },
        dayBlocks: () => Promise.resolve(DAY),
        ...(opts.refusedWrites ? { refusedWrites: opts.refusedWrites } : {}),
        listSources: () =>
          Promise.resolve([
            { id: "jira", display_name: "Jira" },
            { id: "gitea", display_name: "Gitea" },
          ]),
      },
    },
  });
  flushSync();
  return { sent, outcomes, order, onlogged };
}

function button(name: string): HTMLButtonElement | undefined {
  return [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => (b.textContent ?? "").trim() === name);
}

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  drafts.reset();
  if (app) unmount(app);
  app = undefined;
  target.remove();
});

/** The dialog's text with template whitespace folded, as a reader sees it. */
const text = () => (target.textContent ?? "").replace(/\s+/g, " ");

test("Log sends the offset at the draft day's midnight, not today's", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  try {
    vi.setSystemTime(new Date(2026, 10, 5, 12));
    const { sent, outcomes } = render();
    button("Log 2h 44m to PAY-231")!.click();
    await waitFor(() => expect(outcomes).toEqual(["logged"]));
    expect(sent[0]!.offsetMinutes).toBe(120);
  } finally {
    vi.useRealTimers();
  }
});

const ODD: Draft = { ...DRAFT, seconds: 163 };

test("a 163 s draft reads Log 2m and sends 120 s, never the 163", async () => {
  const { sent, outcomes } = render({ draft: ODD });
  button("Log 2m to PAY-231")!.click();
  await waitFor(() => expect(outcomes).toEqual(["logged"]));
  expect(sent[0]!.seconds).toBe(120);
});

test("Log stops the clock before it sends, so the running stretch is a block log_work can find", async () => {
  const { order, outcomes } = render();
  button("Log 2h 44m to PAY-231")!.click();
  await waitFor(() => expect(outcomes).toEqual(["logged"]));
  expect(order).toEqual(["stop", "log"]);
});

test("a worklog the source's credential cannot make draws Log disabled saying why, and sends nothing (#2052)", async () => {
  const asked: WriteAsk[][] = [];
  const reason = "This Jira user cannot log work in PAY: it lacks the Work On Issues permission";
  const { sent, order, outcomes } = render({
    refusedWrites: (asks) => {
      asked.push(asks);
      return Promise.resolve([{ entity: TICKET, op: "log_work", reason }]);
    },
  });
  await waitFor(() => expect(button("Log 2h 44m to PAY-231")?.getAttribute("aria-disabled")).toBe("true"));
  expect(asked).toEqual([[{ entity: TICKET, op: "log_work" }]]);
  expect(button("Log 2h 44m to PAY-231")?.title).toBe(reason);
  expect(text()).toContain(reason);
  button("Log 2h 44m to PAY-231")!.click();
  await Promise.resolve();
  flushSync();
  // Neither the clock stopped for it nor a worklog sent; the other answers stay.
  expect(order).toEqual([]);
  expect(sent).toEqual([]);
  button("Stop, log later")!.click();
  expect(outcomes).toEqual(["later"]);
});

