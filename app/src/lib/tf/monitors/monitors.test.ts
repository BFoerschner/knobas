/**
 * Monitors' pure half (#864, R-11.3, R-11.4): the state chip's since-day, the
 * bar's segments, the filter's job scope, and the words ranked over a monitor.
 */
import { describe, expect, test } from "vitest";

import type { MonitorRow } from "../../ipc/assets";
import { jobIndex } from "../job/open-jobs";
import { stateChip, segments, visibleMonitors, monitorMarks, monitorText, type KeptMonitors } from "./monitors";

function row(over: Partial<MonitorRow>): MonitorRow {
  return {
    entity_id: "kuma:1",
    source_id: "kuma",
    name: "payouts /health",
    state: "up",
    monitor_type: "http",
    target: "https://payouts.example/health",
    response_time_ms: 140,
    checked_at: "2026-10-16T13:59:00Z",
    uptime: [
      { window: "1d", ratio: 1 },
      { window: "30d", ratio: 0.9998 },
    ],
    cert_days_remaining: null,
    web_url: null,
    tombstoned: false,
    hidden: false,
    assets: [{ id: "asset:r1", name: "payouts", path: "edge", type_label: "Service" }],
    actions: ["pause_monitor"],
    refreshes: true,
    samples: [],
    bar: "u".repeat(48),
    down_since: null,
    ...over,
  };
}

describe("the state chip", () => {
  test("keeps the day on a monitor down since before today (#1986)", () => {
    const at = (day: number) => new Date(2026, 9, day, 12, 40).toISOString();
    const now = new Date(2026, 9, 16, 9, 0);
    expect(stateChip(row({ state: "down", down_since: at(15) }), now).since).toBe("since yesterday 12:40");
    expect(stateChip(row({ state: "down", down_since: at(12) }), now).since).toBe("since Mon 12:40");
  });
});

describe("the bar", () => {
  test("is the backend's 48 half-hours, a letter each, oldest first; a short or strange one is a gap", () => {
    const bar = segments(row({ bar: `${"-".repeat(44)}umwd` }));
    expect(bar).toHaveLength(48);
    expect(bar.slice(44)).toEqual(["up", "paused", "warn", "down"]);
    expect(bar[0]).toBe("gap");
    // Fewer letters are the newest half-hours: what is missing is older, and a letter no state has is no reading.
    expect(segments(row({ bar: "dx" })).slice(45)).toEqual(["gap", "down", "gap"]);
    expect(segments(row({ bar: "p" }))[47]).toBe("paused");
  });
});

describe("the filter", () => {
  const rows = [
    row({ entity_id: "kuma:1", name: "flows-stage", monitor_type: "http", state: "down", assets: [{ id: "asset:a", name: "flows", path: null, type_label: "Route" }] }),
    row({ entity_id: "kuma:2", name: "pg", monitor_type: "port", assets: [{ id: "asset:db", name: "payments", path: null, type_label: "Database" }] }),
    row({ entity_id: "kuma:3", name: "vm ping", monitor_type: "ping", tombstoned: true, assets: [] }),
    row({ entity_id: "kuma:4", name: "noisy", monitor_type: "http", state: "down", hidden: true, assets: [] }),
  ];
  const index = jobIndex([
    { id: "jira:PAY-231", reached: [{ entity_id: "kuma:1" }] },
    { id: "jira:PAY-200", reached: [{ entity_id: "asset:db" }] },
  ]);
  const base = { scope: "all" as const, job: null, states: [] as string[], type: "" };
  const names = (kept: KeptMonitors) => kept.shown.map((r) => r.name);

  test("This job keeps what the job reaches, by the monitor or the asset it watches", () => {
    expect(names(visibleMonitors(rows, { ...base, scope: "job", job: "PAY-231" }, index))).toEqual(["flows-stage"]);
    expect(names(visibleMonitors(rows, { ...base, scope: "job", job: "PAY-200" }, index))).toEqual(["pg"]);
  });

  test("the words are ranked over the monitor's name and type and each asset's name and type, its marks cut onto the cells (#2535)", () => {
    const pg = row({ name: "pg", monitor_type: "port", assets: [
      { id: "asset:db", name: "payments", path: null, type_label: "Database" },
      { id: "asset:rep", name: "replica", path: null, type_label: "Database" },
    ] });
    expect(monitorText(pg)).toBe("pg TCP payments Database replica Database");
    // "p" of the name, "p" of the first asset, "rep" of the second; "TCP" and the types are read but not drawn here.
    expect(monitorMarks(pg, [0, 1, 7, 8, 25, 28])).toEqual({ name: [0, 1], assets: [[0, 1], [0, 3]] });
    expect(monitorMarks(pg, [3, 6])).toEqual({ name: [], assets: [[], []] });
  });
});
