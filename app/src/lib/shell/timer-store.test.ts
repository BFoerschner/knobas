/**
 * The timer store: **⌘T's three behaviours**, the heartbeat's one condition,
 * and what the strip reads (issue #278).
 *
 * The seam is the store rather than `keys.ts`, because that is where the rule
 * lives: `keys.ts` says *the key was pressed* and `press()` says what it means
 * (its own documentation records why the line is drawn there). `keys.test`
 * covers the binding; this covers the meaning.
 *
 * Every port is a fake, so nothing here needs `window.__TAURI_INTERNALS__`,
 * and the clock and the focus are dictated rather than waited for.
 */
import { expect, test } from "vitest";

import type { Block, RunningTimer, TimerTarget } from "../ipc/time";
import { createTimer, type TimerPorts } from "./timer.svelte";

const TICKET: TimerTarget = { kind: "entity", entity_id: "jira:PAY-231" };
const LABEL: TimerTarget = { kind: "label", label: "DB config for the migration" };
const STARTED = "2026-09-03T09:00:00Z";

function running(target: TimerTarget = TICKET, started = STARTED): RunningTimer {
  return { target, started_at: started, last_heartbeat: started };
}

function block(): Block {
  return {
    id: 1,
    started_at: STARTED,
    ended_at: "2026-09-03T09:45:00Z",
    target: TICKET,
    kind: "manual",
    ended_by_relaunch: false,
    worklog_id: null,
  };
}

/**
 * A bench with every port recorded, no bridge behind any of them, and a clock
 * and a focus the test dictates.
 */
function bench(overrides: Partial<TimerPorts> = {}) {
  const calls = {
    started: [] as TimerTarget[],
    rooms: [] as (string | null)[],
    stopped: 0,
    beats: [] as (TimerTarget | null)[],
    reads: 0,
  };
  let focused = true;
  let now = new Date(STARTED);
  let announce: (() => void) | undefined;

  const ports: Partial<TimerPorts> = {
    currentTimer: () => {
      calls.reads += 1;
      return Promise.resolve(null);
    },
    startTimer: (target, inRoom) => {
      calls.started.push(target);
      calls.rooms.push(inRoom);
      return Promise.resolve(running(target));
    },
    stopTimer: () => {
      calls.stopped += 1;
      return Promise.resolve(block());
    },
    timerHeartbeat: (foreground) => {
      calls.beats.push(foreground);
      return Promise.resolve(null);
    },
    // The activity signal, modelled as a callback the test fires.
    listen: ((_name: string, handler: () => void) => {
      announce = handler;
      return Promise.resolve(() => {
        announce = undefined;
      });
    }) as unknown as TimerPorts["listen"],
    focused: () => focused,
    now: () => now,
    ...overrides,
  };

  return {
    timer: createTimer(ports),
    calls,
    blur: () => {
      focused = false;
    },
    focus: () => {
      focused = true;
    },
    tickTo: (iso: string) => {
      now = new Date(iso);
    },
    announce: () => announce?.(),
    listening: () => announce !== undefined,
  };
}

/**
 * Story 11: *Start timer* on another entity **stops the running one first**,
 * so the block the reader was in is closed rather than lost.
 *
 * The assertion is the **order**, read off one call log rather than off two
 * counters: "stop happened" and "start happened" are both true whichever way
 * round they ran, and the wrong way round is exactly the bug — a start over a
 * running timer is refused by the backend with `conflict`, so the switch would
 * fail outright and the reader would be left on the old target.
 */
test("switching targets stops before it starts, and answers with the block that closed", async () => {
  const order: string[] = [];
  const belt = bench({
    stopTimer: () => {
      order.push("stop");
      return Promise.resolve(block());
    },
    startTimer: (target) => {
      order.push("start");
      return Promise.resolve(running(target));
    },
  });
  await belt.timer.start(TICKET);
  order.length = 0;

  const closed = await belt.timer.switchTo(LABEL);

  expect(order).toEqual(["stop", "start"]);
  expect(belt.timer.current?.target).toEqual(LABEL);
  // What #280's worklog draft opens on.
  expect(closed?.target).toEqual(TICKET);
});
