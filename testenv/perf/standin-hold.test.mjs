// The stand-in that holds every request (`standin-hold.mjs`), from its outside: what a source's client sees, and what its
// record says. `node --test testenv/perf/standin-hold.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";
import http from "node:http";
import { holdAll } from "./standin-hold.mjs";

/** One request to the stand-in: resolves with how it ended, an answer or the connection closed with none. */
function ask(port, { method = "POST", path = "/orc/soap", body = "<x/>" } = {}) {
  return new Promise((done) => {
    const req = http.request({ host: "127.0.0.1", port, method, path, headers: { "content-type": "text/xml" } }, (res) => {
      res.resume();
      res.on("end", () => done({ answered: res.statusCode }));
    });
    req.on("error", (e) => done({ closed: e.code }));
    req.end(body);
  });
}

const until = async (what, ms = 2000) => {
  for (let i = 0; i < ms / 10; i++) { if (await what()) return; await new Promise((r) => setTimeout(r, 10)); }
  throw new Error("never");
};

test("a request is recorded as it arrives and left unanswered while it is held", async () => {
  const s = await holdAll({ port: 0, holdMs: 60000 });
  try {
    let ended = null;
    void ask(s.port, { path: "/orc/process?id=1" }).then((r) => { ended = r; });
    await until(() => s.requests().length === 1);
    const [r] = s.requests();
    assert.equal(r.method, "POST");
    assert.equal(r.path, "/orc/process?id=1");
    assert.equal(typeof r.at, "number");
    await new Promise((res) => setTimeout(res, 200));
    assert.equal(ended, null, "the request was ended while it was held");
  } finally {
    await s.close();
  }
});

test("a held request is let go after the hold with no answer, and the record says so", async () => {
  const s = await holdAll({ port: 0, holdMs: 100 });
  try {
    const ended = await ask(s.port);
    assert.equal(ended.answered, undefined, "the stand-in answered");
    assert.ok(ended.closed, "the connection did not close");
    assert.equal(s.requests()[0].released, true);
    assert.equal(s.answered(), 0);
  } finally {
    await s.close();
  }
});

test("its own record is read over HTTP and is not itself recorded", async () => {
  const s = await holdAll({ port: 0, holdMs: 60000 });
  try {
    void ask(s.port, { method: "GET", path: "/one" });
    void ask(s.port, { method: "GET", path: "/two" });
    await until(() => s.requests().length === 2);
    const record = await fetch(`http://127.0.0.1:${s.port}/__standin/requests`).then((r) => r.json());
    assert.deepEqual(record.requests.map((r) => r.path).sort(), ["/one", "/two"]);
    assert.equal(record.answered, 0);
    assert.equal(s.requests().length, 2);
  } finally {
    await s.close();
  }
});
