// The windowless backend's lanes (`ipc-lanes.mjs`), from outside: what a page's fetch to each lane gets back.
// `node --test testenv/perf/ipc-lanes.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";
import http from "node:http";
import { lanes } from "./ipc-lanes.mjs";

test("each lane answers what the backend answers, headers and body, and a held call holds no other lane", async () => {
  const seen = [];
  let release;
  const backend = http.createServer((req, res) => {
    let body = "";
    req.on("data", (c) => { body += c; });
    req.on("end", () => {
      seen.push(`${req.method} ${req.url} ${body}`);
      const answer = () => { res.writeHead(200, { "content-type": "application/json", "access-control-allow-origin": "*" }); res.end(JSON.stringify({ ok: body })); };
      if (body === "held") release = answer;
      else answer();
    });
  });
  await new Promise((r) => backend.listen(0, "127.0.0.1", r));
  const l = await lanes({ to: backend.address().port, from: 0, count: 3 });
  try {
    assert.equal(l.ports.length, 3);
    const held = fetch(`http://127.0.0.1:${l.ports[0]}/invoke`, { method: "POST", body: "held" }).then((r) => r.json());
    for (const [i, port] of l.ports.entries()) {
      const res = await fetch(`http://127.0.0.1:${port}/invoke`, { method: "POST", body: `call ${i}` });
      assert.equal(res.headers.get("access-control-allow-origin"), "*");
      assert.deepEqual(await res.json(), { ok: `call ${i}` });
    }
    release();
    assert.deepEqual(await held, { ok: "held" });
    assert.deepEqual(seen.sort(), ["POST /invoke call 0", "POST /invoke call 1", "POST /invoke call 2", "POST /invoke held"]);
  } finally {
    await l.close();
    backend.close();
  }
});
