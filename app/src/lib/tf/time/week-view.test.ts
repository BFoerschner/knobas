/**
 * The Week tab as arithmetic (#828, R-13.4): what each cell says, the four
 * figures, the running timer's share of today, and the held worklogs' notes.
 *
 * Instants are local, for `day.test.ts`'s reason.
 */
import { expect, test } from "vitest";

import type { RunningTimer, Week, WeekCell } from "../../ipc/time";
import { weekView } from "./week-view";

const DAYS = ["2026-08-17", "2026-08-18", "2026-08-19", "2026-08-20", "2026-08-21", "2026-08-22", "2026-08-23"];

/** A cell from minutes: tracked, logged, held. */
function cell(tracked: number, logged = 0, held = 0): WeekCell {
  return {
    tracked_seconds: tracked * 60,
    offered_seconds: 0,
    logged_seconds: logged * 60,
    held_seconds: held * 60,
    unlogged_seconds: Math.max(0, tracked - logged - held) * 60,
  };
}

const EMPTY = Array.from({ length: 7 }, () => cell(0));

function week(): Week {
  return {
    days: DAYS,
    rows: [
      {
        target: { kind: "entity", entity_id: "jira:PAY-228" },
        title: "Fix ledger drift on partial refunds",
        cells: [cell(120, 120), cell(60, 60), cell(90, 90), cell(160, 100, 60), cell(35, 35), cell(0), cell(0)],
      },
      {
        target: { kind: "entity", entity_id: "jira:PAY-231" },
        title: "Retry failed SEPA payouts",
        cells: [cell(0), cell(90, 90), cell(180, 180), cell(270, 180), cell(164), cell(0), cell(0)],
      },
      {
        target: null,
        title: null,
        cells: [cell(18), cell(12), cell(36), cell(6), cell(35), cell(0), cell(0)],
      },
    ],
    past_horizon: DAYS.map(() => false),
  };
}

const FRIDAY_NOON = new Date(2026, 7, 21, 12, 0);

test("the figures: tracked counts the no-target row, to log does not", () => {
  const view = weekView(week(), null, FRIDAY_NOON);
  // 465 + 704 + 107 tracked; 405 + 450 logged; 60 held; 0 + 254 to log.
  expect(view.figures).toEqual({ tracked: 1276, logged: 855, held: 60, toLog: 254 });
  expect(view.rows.map((row) => row.total)).toEqual([465, 704, 107]);
  expect(view.dayTotals).toEqual([138, 162, 306, 436, 234, 0, 0]);
});

test("minutes are floored per cell, never rounded up, and the totals add what is drawn", () => {
  const odd: Week = {
    days: DAYS,
    rows: [
      {
        target: { kind: "label", label: "Standup and planning" },
        title: null,
        cells: [
          { tracked_seconds: 119, offered_seconds: 0, logged_seconds: 0, held_seconds: 0, unlogged_seconds: 119 },
          { tracked_seconds: 119, offered_seconds: 0, logged_seconds: 0, held_seconds: 0, unlogged_seconds: 119 },
          ...EMPTY.slice(2),
        ],
      },
    ],
    past_horizon: DAYS.map(() => false),
  };
  const view = weekView(odd, null, FRIDAY_NOON);
  expect(view.rows[0]!.cells[0]!.tracked).toBe(1);
  expect(view.rows[0]!.total).toBe(2);
  expect(view.figures.tracked).toBe(2);
});

test("the running timer counts into today's cell on its target, as tracked and to log", () => {
  const running: RunningTimer = {
    target: { kind: "entity", entity_id: "jira:PAY-231" },
    started_at: new Date(2026, 7, 21, 11, 26).toISOString(),
    last_heartbeat: FRIDAY_NOON.toISOString(),
  };
  const view = weekView(week(), running, FRIDAY_NOON);
  expect(view.rows[1]!.cells[4]).toMatchObject({ tracked: 198, toLog: 198, note: "3h 18m to log" });
  expect(view.figures.toLog).toBe(288);
});

test("a timer that started yesterday counts from today's midnight only", () => {
  const running: RunningTimer = {
    target: { kind: "entity", entity_id: "jira:PAY-231" },
    started_at: new Date(2026, 7, 20, 23, 0).toISOString(),
    last_heartbeat: FRIDAY_NOON.toISOString(),
  };
  const view = weekView(week(), running, FRIDAY_NOON);
  expect(view.rows[1]!.cells[3]!.tracked).toBe(270);
  expect(view.rows[1]!.cells[4]!.tracked).toBe(164 + 12 * 60);
});

