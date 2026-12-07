/**
 * What a stop opens in the ticket-first shell, and what each of the draft's
 * buttons does to the clock (#826, R-13.1 to R-13.3; #896).
 *
 * The claims that matter are about **time not getting lost**: the draft opens
 * over the running clock, so *Keep running* touches nothing; the clock stops
 * only on *Log*, *Stop, log later* or *Discard*; and a switch to another
 * ticket must not start the new timer before the reader has said what happens
 * to the old one (R-13.2).
 */
import { expect, test } from "vitest";

import type { AdHocBlock, Block, Draft, ReaderDay, RunningTimer, TimerTarget } from "../ipc/time";
import type { ToastSpec } from "../shell/toasts.svelte";
import { createDraftFlow, type DraftFlowPorts } from "./drafting.svelte";

const PAY: TimerTarget = { kind: "entity", entity_id: "jira:PAY-231" };

function block(target: TimerTarget, id = 10): Block {
  return {
    id,
    started_at: "2026-09-03T09:00:00Z",
    ended_at: "2026-09-03T10:30:00Z",
    target,
    kind: "manual",
    ended_by_relaunch: false,
    worklog_id: null,
  };
}

const DRAFT: Draft = {
  entity_id: "jira:PAY-231",
  day: "2026-09-03",
  started_at: "2026-09-03T09:00:00Z",
  ended_at: "2026-09-03T10:30:00Z",
  seconds: 90 * 60,
  block_ids: [],
  running_since: "2026-09-03T09:00:00Z",
  candidates: [],
  comment: "",
};

interface Over {
  draft?: Draft | null;
  offer?: AdHocBlock | null;
  running?: TimerTarget | null;
  since?: string;
  /** Toasts answer with an id, as the real stack does. */
  ids?: boolean;
}

/** A clock and a backend that answer like the real ones, with a log of what was asked. */
function rig(over: Over = {}) {
  const log: string[] = [];
  const asked: ReaderDay[] = [];
  const adHocAsked: ReaderDay[] = [];
  const toasts: ToastSpec[] = [];
  const dismissed: number[] = [];
  const since = over.since ?? "2026-09-03T09:00:00Z";
  let running: RunningTimer | null =
    over.running === null ? null : { target: over.running ?? PAY, started_at: since, last_heartbeat: since };
  const ports: DraftFlowPorts = {
    timer: {
      get current() {
        return running;
      },
      stop: () => {
        log.push("stop");
        const closed = running ? { ...block(running.target), started_at: running.started_at } : null;
        running = null;
        return Promise.resolve(closed);
      },
      start: (target) => {
        log.push(`start ${target.kind === "entity" ? target.entity_id : target.label}`);
        running = { target, started_at: "2026-09-03T10:31:00Z", last_heartbeat: "2026-09-03T10:31:00Z" };
        return Promise.resolve();
      },
    },
    adHocBlock: (id, when) => {
      log.push(`ad-hoc ${id}`);
      adHocAsked.push(when);
      return Promise.resolve(over.offer ?? null);
    },
    worklogDraft: (entityId, when) => {
      log.push(`draft ${entityId}`);
      asked.push(when);
      return Promise.resolve(over.draft === undefined ? DRAFT : over.draft);
    },
    onadhoc: () => log.push("ad-hoc dialog"),
    push: (toast) => {
      const count = toasts.push(toast);
      return over.ids ? count : undefined;
    },
    dismiss: (id) => void dismissed.push(id),
    undoable: (text, undo, spec = {}) => toasts.push({ ...spec, text, action: { label: "Undo", run: undo } }),
    complain: (error) => log.push(`complain ${String(error)}`),
    onday: () => log.push("open the day"),
  };
  return { flow: createDraftFlow(ports), log, asked, adHocAsked, toasts, dismissed, running: () => running };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
/**
 * A day's offset is the one at its own local midnight, the offset `log_work`
 * is sent (#1978). The suite runs in Europe/Berlin: 2026-10-25 starts on +120
 * and is on +60 by 03:00; 2026-03-29 starts on +60 and is on +120 by 03:00. A
 * stretch started at 20:00Z on either day carries the midnight offset, not the
 * one in force when it started.
 */
const CLOCK_CHANGES = [
  { day: "2026-10-25", midnight: 120 },
  { day: "2026-03-29", midnight: 60 },
];

test.each(CLOCK_CHANGES)("the draft for a stretch started on $day is asked with that day's midnight offset", async ({ day, midnight }) => {
  const { flow, asked } = rig({ since: `${day}T20:00:00Z` });
  flow.stop();
  await settle();
  expect(asked).toEqual([{ day, offsetMinutes: midnight }]);
});

test("Log on a draft shown without a stop that counts the running stretch stops the clock first, then starts it again", async () => {
  // The Day tab's *Log…* on the ticket being timed: `log_work` covers only
  // closed blocks, so a stretch the draft counted but left running would be
  // logged now and offered again at the next stop.
  const { flow, log, running } = rig();
  flow.show(DRAFT);
  expect(flow.open?.running, "no stop opened it").toBeNull();
  await flow.stopClock();
  expect(log).toEqual(["stop"]);
  flow.settle("logged");
  await settle();
  expect(log).toEqual(["stop", "start jira:PAY-231"]);
  expect(running()?.target).toEqual(PAY);
});

