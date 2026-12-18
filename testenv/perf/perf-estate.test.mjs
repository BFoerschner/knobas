// The perf estate (`perf-estate.mjs`) from its outside: the file it builds, and what it asks of a backend, here a stub
// that answers the two import commands and `asset_tree` as `commands/assets.rs` does. `node --test testenv/perf/perf-estate.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { execFile } from "node:child_process";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { fileURLToPath } from "node:url";
import { perfEstate } from "./perf-estate.mjs";

const SCRIPT = fileURLToPath(new URL("./perf-estate.mjs", import.meta.url));

/** A backend holding the assets of `held`; `refuse` is the error it answers an apply with. Keeps the files applied. */
async function backend({ held = [], refuse = null, loses = false } = {}) {
  const assets = new Map(held.map((a) => [a.id, a])), applied = [];
  const server = createServer((req, res) => {
    let body = "";
    req.on("data", (part) => (body += part));
    req.on("end", () => {
      const { cmd, args } = JSON.parse(body);
      let answer;
      if (cmd === "asset_tree") answer = { ok: [...assets.values()].filter((a) => !a.parent) };
      else {
        const file = JSON.parse(args.file);
        const fresh = file.assets.filter((a) => !assets.has(a.id));
        if (cmd === "preview_estate_import") answer = { ok: { name: file.name, known: file.assets.filter((a) => assets.has(a.id)), new: fresh, changes: [], monitor_links: [], unresolved: [] } };
        else if (refuse) answer = { err: refuse };
        else {
          applied.push({ name: file.name, producer: args.producer });
          if (!loses) for (const a of fresh) assets.set(a.id, a);
          answer = { ok: { assets_created: fresh.length } };
        }
      }
      res.end(JSON.stringify(answer));
    });
  });
  await new Promise((ready) => server.listen(0, "127.0.0.1", ready));
  return { assets, applied, port: server.address().port, close: () => server.close() };
}
const run = (...args) => new Promise((done) => execFile(process.execPath, [SCRIPT, ...args], (error, stdout, stderr) => done({ code: error?.code ?? 0, stdout, stderr })));
/** A run of the script against `b`, which is closed after it. */
async function against(b) {
  const r = await run("--port", String(b.port));
  b.close();
  return r;
}

test("the estate is the one the decision note's script wrote", () => {
  const estate = perfEstate();
  const types = {};
  for (const a of estate.assets) types[a.type] = (types[a.type] ?? 0) + 1;
  assert.deepEqual(types, { site: 1, hypervisor: 8, vm: 480, container: 2216 });
  // That script's file (docs/decisions/2026-11-19-assets-has-a-nav-entry-again.md, *Numbers*), as the nightly gate kept
  // it on 2026-11-25: parsed, written again by JSON.stringify, its sha256.
  assert.equal(createHash("sha256").update(JSON.stringify(estate)).digest("hex"), "48f7cf912e40a5e3183a2682c05b6c1639469b054c9a681561df6fc9f24af31d");
});

test("a backend with no asset gets the test estate, then the perf estate, so the tree has two roots", async () => {
  const b = await backend();
  const r = await against(b);
  assert.equal(r.code, 0, r.stderr);
  assert.deepEqual(b.applied, [{ name: "knobas test estate", producer: "estate_file" }, { name: "perf estate", producer: "estate_file" }]);
  assert.equal([...b.assets.keys()].filter((id) => id.startsWith("asset:perf-")).length, 2705);
  assert.match(r.stdout, /imported 2705 assets of perf estate/);
  assert.match(r.stdout, /^perf-estate: ready$/m);
});

test("a backend that holds both estates is asked to write nothing", async () => {
  const test = JSON.parse(readFileSync(new URL("../estate.json", import.meta.url), "utf8"));
  const b = await backend({ held: [...test.assets, ...perfEstate().assets] });
  const r = await against(b);
  assert.equal(r.code, 0, r.stderr);
  assert.deepEqual(b.applied, []);
  assert.match(r.stdout, /^perf-estate: ready$/m);
});

test("a tree of one root fails the run: the app would open that root by itself, and the `asset` place press nothing new", async () => {
  // Both estates are there, but the test estate's root was moved into the perf site.
  const test = JSON.parse(readFileSync(new URL("../estate.json", import.meta.url), "utf8"));
  const b = await backend({ held: [...test.assets.map((a) => ({ parent: "asset:perf-site", ...a })), ...perfEstate().assets] });
  const r = await against(b);
  assert.equal(r.code, 1);
  assert.match(r.stderr, /1 asset at its top/);
});

test("a refused import fails the run with the backend's words", async () => {
  const r = await against(await backend({ refuse: { code: "not_ready", message: "the database is coming up" } }));
  assert.equal(r.code, 1);
  assert.match(r.stderr, /apply_estate_import.*the database is coming up/);
  assert.doesNotMatch(r.stdout, /ready/);
});

test("an import that leaves assets missing is not ready", async () => {
  const r = await against(await backend({ loses: true }));
  assert.equal(r.code, 1);
  assert.match(r.stderr, /still missing after the import/);
});

test("no port is a usage error", async () => {
  const r = await run();
  assert.equal(r.code, 2);
  assert.match(r.stderr, /^usage: /);
});
