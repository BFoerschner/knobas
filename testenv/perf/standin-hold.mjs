// A server that holds every request (spec #3047, #3048): the source of `just open-budget --orchestra` points at it, so
// no read of the source lands while a place is measured, and the page is useful only from what the mirror holds. It
// accepts each request, records it, and holds it `--hold` ms (30 s by default), then closes the connection with no
// answer. It never answers a request of the source.
//
//   node testenv/perf/standin-hold.mjs --port 3911 [--hold 30000] [--log <file.jsonl>]
//
// `GET /__standin/requests` answers its record, `{ requests: [{ at, method, path, released }], answered: 0 }`, where
// `at` is when the request arrived (ms since the epoch, the machine's clock, as the page's `performance.timeOrigin` is),
// so `open.mjs --standin` can count the requests a place made between its press and its useful frame. That path is the
// stand-in's own, and is neither held nor recorded. `--log` appends each request to a file as a JSON line as it arrives.
// Speaks plain HTTP: a source's `base_url` of `http://127.0.0.1:<port>` is a loopback literal, which a component's
// `{base_url}` host allows.
import http from "node:http";
import { appendFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/**
 * Starts the stand-in on loopback `port` (0: any free one). Resolves with its `port`, `requests()` (the record, oldest
 * first), `answered()` (always 0: it is the count the transcript states) and `close()`.
 */
export function holdAll({ port, holdMs = 30000, log = null }) {
  const record = [];
  const held = new Set();
  const server = http.createServer((req, res) => {
    if (req.url.startsWith("/__standin/")) {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({ requests: record, answered: 0 }));
      return;
    }
    const entry = { at: Date.now(), method: req.method, path: req.url, released: false };
    record.push(entry);
    if (log) appendFileSync(log, `${JSON.stringify(entry)}\n`);
    req.resume();
    const timer = setTimeout(() => {
      held.delete(timer);
      entry.released = true;
      req.socket.destroy();
    }, holdMs);
    held.add(timer);
  });
  // A held request is never timed out by the server itself: the hold is the only clock.
  server.requestTimeout = 0;
  server.headersTimeout = 0;
  server.keepAliveTimeout = 0;
  return new Promise((ready, fail) => {
    server.once("error", fail);
    server.listen(port, "127.0.0.1", () => {
      ready({
        port: server.address().port,
        requests: () => record,
        answered: () => 0,
        close: () =>
          new Promise((done) => {
            for (const t of held) clearTimeout(t);
            server.closeAllConnections();
            server.close(() => done());
          }),
      });
    });
  });
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2);
  const opt = (name, fallback = null) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
  const port = Number(opt("--port"));
  if (!port) { console.log("standin-hold: --port <port> is required"); process.exit(2); }
  const s = await holdAll({ port, holdMs: Number(opt("--hold", "30000")), log: opt("--log") });
  console.log(`standin-hold: holding every request on 127.0.0.1:${s.port} for ${opt("--hold", "30000")} ms`);
  for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => void s.close().finally(() => process.exit(0)));
}
