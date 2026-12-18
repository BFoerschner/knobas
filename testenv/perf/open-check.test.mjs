// The open budget's check (`open-check.mjs`): a run's places against their lines, and the places a line lists as owed.
// `node --test testenv/perf/open-check.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { judge } from "./open-check.mjs";
// The perf estate the budgets load (#2763), run here too: the gate names its test files one by one, and this is one of them.
import "./perf-estate.test.mjs";

const open = (usefulMs, more = {}) => ({ usefulMs, drawnMs: usefulMs === null ? null : usefulMs + 8, settledMs: 900, moved: 0, ...more });
const LINES = { "1": { usefulMs: 100, moved: 0 }, "4": { usefulMs: 200, moved: 0 }, "6": { usefulMs: 300, drawnMs: 300, moved: 0 } };

test("a place over its line fails the run", () => {
  const r = judge([{ name: "orc-rail", throttle: 1, first: open(140), return: open(20) }], { "orc-rail": LINES });
  assert.equal(r.failed, 1);
  assert.deepEqual(r.lines, ["OVER 1x orc-rail first: useful 140 > 100 ms"]);
});

test("a place listed as owed that misses its line is named with its owner and fails nothing", () => {
  const r = judge([{ name: "orc-rail", throttle: 4, first: open(null) }], { "orc-rail": { ...LINES, owed: "BFoerschner/knobas-adapter-orchestra#222: the rail draws nothing past 1,000 items" } });
  assert.equal(r.failed, 0);
  assert.deepEqual(r.lines, ["OWED 4x orc-rail first: never useful (BFoerschner/knobas-adapter-orchestra#222: the rail draws nothing past 1,000 items)"]);
});

test("a place owed at one throttle still fails at another", () => {
  const budget = { "orc-trace": { ...LINES, "6": { ...LINES["6"], owed: "#3054" } } };
  const r = judge([
    { name: "orc-trace", throttle: 6, first: open(420) },
    { name: "orc-trace", throttle: 1, first: open(130) },
  ], budget);
  assert.equal(r.failed, 1);
  assert.deepEqual(r.lines, ["OWED 6x orc-trace first: drawn 428 ms (#3054)", "OVER 1x orc-trace first: useful 130 > 100 ms"]);
});

test("an owed place that met every line says so, and fails nothing", () => {
  const r = judge([{ name: "orc-health", throttle: 1, first: open(40), return: open(10) }], { "orc-health": { ...LINES, owed: "#3054" } });
  assert.equal(r.failed, 0);
  assert.deepEqual(r.lines, ["MET 1x orc-health: within its line on every round, still listed as owed (#3054)"]);
});

test("an owed place's error is owed, but a place the watchdog gave up on fails owed or not", () => {
  const budget = { "orc-j": { ...LINES, owed: "#3058" } };
  const r = judge([
    { name: "orc-j", throttle: 1, error: "nothing to press: .tf-row" },
    { name: "orc-j", throttle: 4, failedToRun: "Runtime.evaluate never answered" },
  ], budget);
  assert.equal(r.failed, 1);
  assert.equal(r.lines[0], "OWED 1x orc-j: nothing to press: .tf-row (#3058)");
  assert.match(r.lines[1], /^OVER /);
});

test("an owed entry that names its rounds owes those alone, and the others still fail", () => {
  const budget = { "orc-every": { ...LINES, owed: "#3054", owedRounds: ["first"] } };
  const r = judge([{ name: "orc-every", throttle: 1, first: open(209), return: open(130) }], budget);
  assert.equal(r.failed, 1);
  assert.deepEqual(r.lines, ["OWED 1x orc-every first: useful 209 > 100 ms (#3054)", "OVER 1x orc-every return: useful 130 > 100 ms"]);
});

test("a place with no line is not judged", () => {
  const r = judge([{ name: "elsewhere", throttle: 1, first: open(null) }], { "orc-rail": LINES });
  assert.deepEqual(r, { failed: 0, lines: [] });
});

test("where every place is lined, a place with no line at its throttle fails, however it did", () => {
  const r = judge([
    { name: "orc-new", throttle: 1, first: open(20) },
    { name: "orc-rail", throttle: 2, first: open(20) },
    { name: "orc-rail", throttle: 1, first: open(20) },
  ], { "orc-rail": LINES }, { lined: true });
  assert.equal(r.failed, 2);
  assert.deepEqual(r.lines, ["OVER 1x orc-new: no line at this throttle", "OVER 2x orc-rail: no line at this throttle"]);
});
