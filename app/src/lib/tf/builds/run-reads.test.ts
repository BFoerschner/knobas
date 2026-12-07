import { expect, test } from "vitest";

import type { LogLine, RunLog, RunTest } from "../../ipc/entity";
import { failedFirst, keptTests, logBlocks, modulesOf, stepSegments } from "./run-reads";

const line = (number: number, step: number | null, text: string, tone: LogLine["tone"] = null): LogLine => ({
  number,
  time: "10:06:00",
  text,
  tone,
  step,
});

/** A preamble line, a passing step, a failing one, and a closing line. */
const LOG: RunLog = {
  total: 7,
  steps: [
    { name: "Checkout", first: 2, last: 3, seconds: 12, tone: null },
    { name: "cargo test", first: 4, last: 6, seconds: 82, tone: "err" },
  ],
  lines: [
    line(1, null, "TeamCity server version is 2026.1.3"),
    line(2, 0, "Step 1/2: Checkout"),
    line(3, 0, "Updating sources"),
    line(4, 1, "Step 2/2: cargo test"),
    line(5, 1, "warning: unused variable", "warn"),
    line(6, 1, "test sepa::retry::gives_up ... FAILED", "err"),
    line(7, null, "Build finished"),
  ],
};

test("the log is its steps' folds with the lines outside them loose, in order", () => {
  const blocks = logBlocks(LOG);
  expect(blocks.map((b) => (b.kind === "step" ? `step ${b.step.name} ${b.lines.length}` : `loose ${b.lines.length}`))).toEqual([
    "loose 1",
    "step Checkout 2",
    "step cargo test 3",
    "loose 1",
  ]);
});

test("the settings' steps are drawn only for a run in flight whose log heads its steps by the same names", () => {
  const running: RunLog = { ...LOG, steps: [LOG.steps[0]!, { ...LOG.steps[1]!, tone: null, seconds: null }] };
  const names = (log: RunLog | null, inFlight: boolean, steps: string[]) => stepSegments(log, inFlight, steps).map((s) => s.name);
  // A finished run's log has every step it ran.
  expect(names(LOG, false, ["Checkout", "cargo test", "Publish"])).toEqual(["Checkout", "cargo test"]);
  // The pipeline changed since the run started: its log is not a head of the settings.
  expect(names(running, true, ["Checkout", "Lint", "cargo test"])).toEqual(["Checkout", "cargo test"]);
  expect(names(running, true, ["Checkout"])).toEqual(["Checkout", "cargo test"]);
  // A source that names no steps ahead of time.
  expect(names(running, true, [])).toEqual(["Checkout", "cargo test"]);
  // A run in flight whose log has reached no step yet.
  expect(names({ ...LOG, steps: [] }, true, ["Checkout", "cargo test"])).toEqual(["Checkout", "cargo test"]);
  expect(stepSegments({ ...LOG, steps: [] }, true, ["Checkout"])[0]!.state).toBe("wait");
  // No log read is no bar.
  expect(names(null, true, ["Checkout"])).toEqual([]);
});

const t = (name: string, status: RunTest["status"], module: string | null = null, muted = false): RunTest => ({
  id: null,
  name,
  module,
  status,
  muted,
  new_failure: false,
  duration_ms: 40,
  details: null,
});

test("tests are failed first and filter by result, module and words", () => {
  const tests = [
    t("sepa::retry::backs_off", "passed", "sepa::retry"),
    t("ledger::books", "failed", "ledger", true),
    t("sepa::retry::gives_up", "failed", "sepa::retry"),
    t("smoke", "ignored"),
  ];
  expect(keptTests(tests, [], null).map((x) => x.name)).toEqual(["sepa::retry::gives_up", "sepa::retry::backs_off", "ledger::books", "smoke"]);
  expect(keptTests(tests, ["failed"], null).map((x) => x.name)).toEqual(["sepa::retry::gives_up", "ledger::books"]);
  expect(keptTests(tests, [], "sepa::retry").map((x) => x.name)).toEqual(["sepa::retry::gives_up", "sepa::retry::backs_off"]);
  // A ranking's order holds inside each part (#2535): the failures that are not muted first, then the rest, each best first.
  expect(failedFirst([tests[3]!, tests[2]!, tests[1]!, tests[0]!]).map((x) => x.name)).toEqual(["sepa::retry::gives_up", "smoke", "ledger::books", "sepa::retry::backs_off"]);
  expect(modulesOf(tests)).toEqual(["sepa::retry", "ledger"]);
});
