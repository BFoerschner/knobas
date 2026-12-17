// The Orchestra sample multiplied to a real server's counts (`orchestra-mirror.mjs`), from its outside: the files it
// writes, read back as knobas would read them. `node --test testenv/perf/orchestra-mirror.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, writeFileSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { multiply } from "./orchestra-mirror.mjs";

const SCENARIO = "038fdd1f-8b32-552b-9c88-06ba51923d99";
const line = (entity, kind, title, updated_at, payload) => JSON.stringify({ entity, kind, title, body_text: title, author: null, updated_at, payload, web_url: null });
/** A sample of one scenario, two processes (one of each id form), the trace of the first, and two messages of it. */
function sample() {
  const dir = mkdtempSync(join(tmpdir(), "orc-sample-"));
  const p1 = "P:000000000000001020/0345", p2 = "V:ORC_953663435059604_000000000747550";
  const m1 = "memory:ORC118013756372636/0886052", m2 = "persistent:ORC127552793487235/0525745";
  const t1 = "4eb1a580-253e-5727-8b6a-c890815b70e6", t2 = "9a39d72f-72b8-4bf3-00d9-f7b144786c4d";
  const proc = (id, trace, msgs) => ({ processID: { node: "ORC", processIdentifier: id }, scenarioID: { scenario: SCENARIO }, businessKey: `trace_id: ${trace}`, startTime: "2026-12-11T23:56:33.805", knobas: { scenario: { key: SCENARIO, name: "BOLT" }, messages: msgs, started_at: "2026-12-11T23:56:33.805Z" } });
  writeFileSync(join(dir, "scenario.jsonl"), line(SCENARIO, "scenario", "BOLT", "2026-12-11T12:37:57.000+01:00", { scenarioID: SCENARIO }) + "\n");
  writeFileSync(join(dir, "process.jsonl"), [
    line(`ORC:${p1}`, "process", `one · trace_id: ${t1}`, "2026-12-12T00:56:33.873+01:00", proc(p1, t1, [m1, m2])),
    line(`ORC:${p2}`, "process", `two · trace_id: ${t2}`, "2026-12-12T02:09:03.070+01:00", proc(p2, t2, [])),
  ].join("\n") + "\n");
  writeFileSync(join(dir, "trace.jsonl"), line(`trace:ORC:${p1}`, "trace", `Trace · one · trace_id: ${t1}`, "2026-12-12T00:56:33.873+01:00", { entries: [{ info: `started process: [${p2}]` }], knobas: { process: { key: `ORC:${p1}`, processID: { node: "ORC", processIdentifier: p1 } } } }) + "\n");
  writeFileSync(join(dir, "message.jsonl"), [m1, m2].map((m) => line(`message:${m}`, "message", `body · trace_id: ${t1}`, "2026-12-12T02:09:03.070+01:00", { messageID: m, knobas: { process: { key: `ORC:${p1}` }, written_at: "2026-12-12T01:09:03.070Z" } })).join("\n") + "\n");
  writeFileSync(join(dir, "counts.json"), JSON.stringify({ items: { scenario: 1, process: 7, trace: 3, message: 8 } }));
  writeFileSync(join(dir, "README.md"), "not an item");
  return dir;
}
const read = (dir, kind) => readFileSync(join(dir, `${kind}.jsonl`), "utf8").trim().split("\n").map((l) => JSON.parse(l));

test("each kind is written to the server's count, and a kind the sample holds whole is written as it is", () => {
  const out = mkdtempSync(join(tmpdir(), "orc-out-"));
  const counts = multiply(sample(), out);
  assert.deepEqual(counts, { message: 8, process: 7, scenario: 1, trace: 3 });
  assert.equal(read(out, "process").length, 7);
  assert.equal(read(out, "trace").length, 3);
  assert.equal(read(out, "message").length, 8);
  assert.deepEqual(read(out, "scenario"), read(sample(), "scenario"));
  assert.deepEqual(readdirSync(out).sort(), ["message.jsonl", "process.jsonl", "scenario.jsonl", "trace.jsonl"]);
});

test("every copy has an id of its own, of the same form as the original's", () => {
  const out = mkdtempSync(join(tmpdir(), "orc-out-"));
  multiply(sample(), out);
  for (const kind of ["process", "trace", "message"]) {
    const ids = read(out, kind).map((i) => i.entity);
    assert.equal(new Set(ids).size, ids.length, `${kind} ids repeat`);
  }
  const shapes = new Set(read(out, "process").map((i) => i.entity.replace(/\d/g, "9")));
  assert.deepEqual([...shapes].sort(), ["ORC:P:999999999999999999/9999", "ORC:V:ORC_999999999999999_999999999999999"]);
  for (const m of read(out, "message")) assert.match(m.entity, /^message:(memory|persistent):ORC\d{15}\/\d{7}$/);
});

test("a copy's trace, messages and the processes its trace names are the copy's own, and its scenario the same one", () => {
  const out = mkdtempSync(join(tmpdir(), "orc-out-"));
  multiply(sample(), out);
  const procs = new Map(read(out, "process").map((p) => [p.entity, p]));
  const messages = new Set(read(out, "message").map((m) => m.entity.slice("message:".length)));
  for (const t of read(out, "trace")) {
    const p = procs.get(t.payload.knobas.process.key);
    assert.ok(p, `trace ${t.entity} names no process written`);
    assert.equal(t.entity, `trace:${p.entity}`);
    assert.equal(t.payload.knobas.process.processID.processIdentifier, p.payload.processID.processIdentifier);
    // Its trace id is its process's, and the second process it started is that copy's second process.
    assert.equal(t.title.split("trace_id: ")[1], p.title.split("trace_id: ")[1]);
    const started = t.payload.entries[0].info.match(/\[(.*)\]/)[1];
    assert.ok(procs.has(`ORC:${started}`), `${started} is no process written`);
  }
  for (const p of procs.values()) {
    assert.equal(p.payload.knobas.scenario.key, SCENARIO);
    assert.equal(p.payload.scenarioID.scenario, SCENARIO);
    for (const m of p.payload.knobas.messages) assert.ok(messages.has(m), `${p.entity}'s message ${m} is not written`);
  }
  for (const m of read(out, "message")) assert.ok(procs.has(m.payload.knobas.process.key), `${m.entity} names no process written`);
  const traceIds = read(out, "process").map((p) => p.title.split("trace_id: ")[1]);
  assert.equal(new Set(traceIds).size, traceIds.length, "copies share a trace id");
});

test("a copy is older than its original, every time in it moved back alike and written in the same form", () => {
  const out = mkdtempSync(join(tmpdir(), "orc-out-"));
  multiply(sample(), out, { stepHours: 6 });
  const [first, , copy] = read(out, "process");
  assert.equal(first.updated_at, "2026-12-12T00:56:33.873+01:00");
  assert.equal(copy.updated_at, "2026-12-11T18:56:33.873+01:00");
  assert.equal(copy.payload.startTime, "2026-12-11T17:56:33.805");
  assert.equal(copy.payload.knobas.started_at, "2026-12-11T17:56:33.805Z");
});
