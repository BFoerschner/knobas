// Lanes to the windowless backend (#3048): `count` loopback ports, each forwarding every request to the backend's
// port, for `?fake-real=<first>&fake-real-lanes=<count>` (`app/src/lib/shell/dev/fake-tauri.ts`). Headless Chrome opens
// at most six connections a port, where Tauri's IPC has no limit; with every read of a source held for seconds by a
// stand-in (`just open-budget --orchestra`), six held reads would hold each later call of the page behind them, and the
// page would be timed waiting on the rig.
//
//   node testenv/perf/ipc-lanes.mjs --to <backend port> --from <first port> [--count 16]
//
// Bytes and headers go on unchanged, both ways; nothing is written anywhere.
import http from "node:http";
import { pathToFileURL } from "node:url";

/** Starts the lanes: `count` ports from `from` (0: any free ones). Resolves with their `ports` and `close()`. */
export async function lanes({ to, from, count = 16 }) {
  const agent = new http.Agent({ keepAlive: true, maxSockets: Infinity });
  const servers = [];
  for (let i = 0; i < count; i++) {
    const server = http.createServer((req, res) => {
      const up = http.request({ host: "127.0.0.1", port: to, method: req.method, path: req.url, headers: req.headers, agent }, (answer) => {
        res.writeHead(answer.statusCode ?? 502, answer.headers);
        answer.pipe(res);
      });
      up.on("error", () => { res.destroy(); });
      req.pipe(up);
    });
    server.requestTimeout = 0;
    server.headersTimeout = 0;
    await new Promise((ready, fail) => { server.once("error", fail); server.listen(from === 0 ? 0 : from + i, "127.0.0.1", ready); });
    servers.push(server);
  }
  return {
    ports: servers.map((s) => s.address().port),
    close: () => Promise.all(servers.map((s) => new Promise((done) => { s.closeAllConnections(); s.close(() => done()); }))).then(() => agent.destroy()),
  };
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2);
  const opt = (name, fallback = null) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
  const to = Number(opt("--to")), from = Number(opt("--from")), count = Number(opt("--count", "16"));
  if (!to || !from) { console.log("ipc-lanes: --to <backend port> --from <first port> are required"); process.exit(2); }
  const l = await lanes({ to, from, count });
  console.log(`ipc-lanes: ${l.ports[0]}..${l.ports.at(-1)} to 127.0.0.1:${to}`);
  for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => void l.close().finally(() => process.exit(0)));
}
