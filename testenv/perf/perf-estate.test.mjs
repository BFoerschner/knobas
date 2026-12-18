// The perf estate (`perf-estate.mjs`) from its outside: the file it builds, and what it asks of a backend, here a stub
// that answers the two import commands as `commands/assets.rs` does. `node --test testenv/perf/perf-estate.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { execFile } from "node:child_process";
import { createServer } from "node:http";
import { fileURLToPath } from "node:url";
import { perfEstate } from "./perf-estate.mjs";

const SCRIPT = fileURLToPath(new URL("./perf-estate.mjs", import.meta.url));

/** A backend holding `held` ids; `refuse` is the error it answers an apply with. Keeps the calls it got. */
async function backend({ held = [], refuse = null, loses = false } = {}) {
  const ids = new Set(held), calls = [];
  const server = createServer((req, res) => {
    let body = "";
    req.on("data", (part) => (body += part));
    req.on("end", () => {
      const { cmd, args } = JSON.parse(body);
      calls.push({ cmd, producer: args.producer });
      const assets = JSON.parse(args.file).assets;
      const fresh = assets.filter((a) => !ids.has(a.id));
      let answer;
      if (cmd === "preview_estate_import") answer = { ok: { name: "perf estate", known: assets.filter((a) => ids.has(a.id)), new: fresh, changes: [], monitor_links: [], unresolved: [] } };
      else if (refuse) answer = { err: refuse };
      else {
        if (!loses) for (const a of fresh) ids.add(a.id);
        answer = { ok: { assets_created: fresh.length } };
      }
      res.end(JSON.stringify(answer));
    });
  });
  await new Promise((ready) => server.listen(0, "127.0.0.1", ready));
  return { ids, calls, port: server.address().port, close: () => server.close() };
}
const run = (...args) => new Promise((done) => execFile(process.execPath, [SCRIPT, ...args], (error, stdout, stderr) => done({ code: error?.code ?? 0, stdout, stderr })));
const applies = (b) => b.calls.filter((c) => c.cmd === "apply_estate_import");

test("the estate is the one the decision note's script wrote", () => {
  const estate = perfEstate();
  const types = {};
  for (const a of estate.assets) types[a.type] = (types[a.type] ?? 0) + 1;
  assert.deepEqual(types, { site: 1, hypervisor: 8, vm: 480, container: 2216 });
  // The sha256 of the nightly gate's perf-estate.json of 2026-11-25, parsed and written again by JSON.stringify.
  assert.equal(createHash("sha256").update(JSON.stringify(estate)).digest("hex"), "48f7cf912e40a5e3183a2682c05b6c1639469b054c9a681561df6fc9f24af31d");
});

test("a backend without the estate gets it in one import, as an estate file", async () => {
  const b = await backend();
  const r = await run("--port", String(b.port));
  b.close();
  assert.equal(r.code, 0, r.stderr);
  assert.equal(b.ids.size, 2705);
  assert.deepEqual(applies(b), [{ cmd: "apply_estate_import", producer: "estate_file" }]);
  assert.match(r.stdout, /imported 2705 assets/);
  assert.match(r.stdout, /^perf-estate: ready$/m);
});

test("a backend that holds the estate is asked to write nothing", async () => {
  const b = await backend({ held: perfEstate().assets.map((a) => a.id) });
  const r = await run("--port", String(b.port));
  b.close();
  assert.equal(r.code, 0, r.stderr);
  assert.deepEqual(applies(b), []);
  assert.match(r.stdout, /^perf-estate: ready$/m);
});

test("a refused import fails the run with the backend's words", async () => {
  const b = await backend({ refuse: { code: "not_ready", message: "the database is coming up" } });
  const r = await run("--port", String(b.port));
  b.close();
  assert.equal(r.code, 1);
  assert.match(r.stderr, /apply_estate_import.*the database is coming up/);
  assert.doesNotMatch(r.stdout, /ready/);
});

test("an import that leaves assets missing is not ready", async () => {
  const b = await backend({ loses: true });
  const r = await run("--port", String(b.port));
  b.close();
  assert.equal(r.code, 1);
  assert.match(r.stderr, /2705 of 2705 assets are still missing/);
});

test("no port is a usage error", async () => {
  const r = await run();
  assert.equal(r.code, 2);
  assert.match(r.stderr, /^usage: /);
});
