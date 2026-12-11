// What the fake's transfers held as they went (#2859), as the fixture's `variables/tests.rs` holds its own.
import { expect, test } from "vitest";
import { COUNTED, LONG, STOPPED_COUNT, transferTrace, walkOn } from "./adapter-page";
import { heldBefore, spansOf, startOf, type Entry, type HeldValue } from "./variables";

/** A finished discharge, load and restow of the yard, and its running discharge. */
const [DISCHARGE, LOAD, RESTOW, RUNNING] = ["reefer-89806316", "feeder-89806315", "rail-89806308", "reefer-89806319"] as const;

const traced = (key: string) => transferTrace(key)!;
const words = (value: HeldValue | null) => (value === null ? "-" : "text" in value ? value.text : `m${value.message}`);
/** Every write of `name`: its entry, before and after. */
const writes = (trace: Entry[], name: string) =>
  trace.flatMap((entry, at) => entry.changes.filter((one) => one.name === name).map(({ before, after }) => [at, words(before), words(after)]));

test("each write says what its name held just before it, and a name is own or local throughout", () => {
  for (const key of [DISCHARGE, LOAD, RESTOW, RUNNING, COUNTED, STOPPED_COUNT, LONG]) {
    const { about, trace } = traced(key);
    const now = new Map((startOf(about) ?? []).map((one) => [one.name, one.value]));
    const scopes = new Map<string, string | null>();
    for (const { changes } of trace) {
      for (const { name, local, before, after } of changes) {
        expect([key, name, now.get(name) ?? null]).toEqual([key, name, before]);
        expect(after).not.toEqual(before);
        expect([key, name, scopes.get(name) ?? local]).toEqual([key, name, local]);
        scopes.set(name, local);
        if (after === null) now.delete(name);
        else now.set(name, after);
      }
    }
  }
});

test("a discharge's status walks with it, its crane goes when the next step begins, and its first step writes both versions of statusIn", () => {
  const { trace } = traced(DISCHARGE);
  expect(writes(trace, "status")).toEqual([[0, "-", "berthing"], [1, "berthing", "unlashing"], [2, "unlashing", "lifting"], [3, "lifting", "stacking"], [4, "stacking", "done"]]);
  expect(writes(trace, "crane")).toEqual([[2, "-", "STS-04"], [3, "STS-04", "-"]]);
  expect(trace[2]!.changes.find(({ name }) => name === "crane")?.local).toBe("Lift");
  expect(writes(trace, "statusIn")).toEqual([[0, "-", "m1"], [0, "m1", "m5"]]);
});

test("a load alone keeps what it started with", () => {
  expect(startOf(traced(LOAD).about)?.map(({ name }) => name)).toEqual(["carrier", "container", "instructions", "status"]);
  expect(writes(traced(LOAD).trace, "status")[0]).toEqual([0, "booked", "picking"]);
  for (const key of [DISCHARGE, RESTOW, COUNTED, LONG]) expect(startOf(traced(key).about)).toBeNull();
});

test("a count walks three steps in each of twelve bays, and one stops in its third pass", () => {
  const { trace } = traced(COUNTED);
  expect(trace).toHaveLength(39);
  const bays = Array.from({ length: 12 }, (_, n) => `B${String(n + 1).padStart(2, "0")}`);
  expect(spansOf(trace).map(({ label }) => label)).toEqual(["Open", ...bays, "Close"]);
  expect(trace.slice(7, 10).map(({ stepName, text }) => [stepName, text])).toEqual([["Locate", "Step 2 of 5, pass 3"], ["Scan", "Step 3 of 5, pass 3"], ["Compare", "Step 4 of 5, pass 3"]]);

  const stopped = traced(STOPPED_COUNT).trace;
  expect(spansOf(stopped).map(({ label, tone }) => [label, tone])).toEqual([["Open", "ok"], ["B01", "ok"], ["B02", "ok"], ["B03", "err"]]);
  expect(stopped.at(-1)).toMatchObject({ tone: "err", stepName: "Compare", pass: 3 });
  expect(writes(stopped, "packingList")[0]![2]).toHaveLength(70_000);
});

test("the long transfer's trace holds 527 entries over 130 passes, and its last 500 begin inside pass 6", () => {
  const { about, trace } = traced(LONG);
  expect(trace).toHaveLength(527);
  expect(spansOf(trace).filter(({ pass }) => pass !== null)).toHaveLength(130);
  const newest = spansOf(trace, 27, 526);
  expect([newest.length, newest[0], newest.at(-1)]).toMatchObject([125, { label: "6", first: 27, last: 27 }, { label: "130", last: 526, tone: "err" }]);
  expect(spansOf(trace, 0, 499).at(-1)?.last).toBe(499);
  const at = (entry: number, name: string) => words(heldBefore(about, trace, entry).find((one) => one.name === name)?.value ?? null);
  expect([at(27, "box"), at(27, "statusIn"), at(527, "statusIn"), at(527, "attempt"), at(527, "status")]).toEqual(["6", "m1", "m5", "3", "stopped"]);
});

test("a running transfer walks on: its trace grows at its end", () => {
  const before = traced(RUNNING).trace;
  expect(before).toHaveLength(1);
  walkOn(2);
  const after = traced(RUNNING).trace;
  expect(after.slice(0, 1)).toEqual(before);
  expect(after.map(({ stepName }) => stepName)).toEqual(["Berth", "Unlash", "Lift"]);
});
