// Two ways to have the running app search, each enough: WebView2's debugging port, and the page's own script.
import http from "node:http";
import { readFileSync } from "node:fs";
const asks = JSON.parse(readFileSync(new URL("asks.json", import.meta.url), "utf8")).map(([cmd, raw]) => [cmd, args(cmd, raw)]);
function args(cmd, raw) {
  return cmd === "docs_search" ? { query: raw, space: null }
    : { query: { raw, limit: 20, filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] }, titles: false } };
}
if (process.argv[2] === "prepare") { // the page's script with the asks in it, on stdout
  process.stdout.write(readFileSync(new URL("evidence-ask.js", import.meta.url), "utf8").replace("ASKS", () => JSON.stringify(asks)));
  process.exit(0);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = Date.now() + 360_000;

const page = { answers: 0, ok: 0, done: false, ready: false };
const heard = new Set();
http.createServer((req, res) => {
  const q = new URL(req.url, "http://x").searchParams; res.end("ok");
  if (!q.has("t") || heard.has(q.get("n"))) return;
  heard.add(q.get("n")); const t = q.get("t"); console.log("PAGE", t.slice(0, 260));
  if (t.startsWith("status ")) page.ready = t.includes('"state":"ready"');
  if (t.startsWith("answer ")) { page.answers++; if (/^answer \w+ ok /.test(t)) page.ok++; }
  if (t === "done") page.done = true;
}).listen(9333, "127.0.0.1");

async function port() {
  let target;
  while (!target && Date.now() < until) {
    const list = await fetch("http://127.0.0.1:9222/json").then((r) => r.json()).catch(() => null);
    target = list?.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
    if (!target) { if (page.done) return "no page on the debugging port"; await sleep(1000); }
  }
  if (!target) return "no page on the debugging port";
  console.log("PORT page", target.url);
  const ws = new WebSocket(target.webSocketDebuggerUrl); let gone = false;
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no socket")); });
  let id = 0; const waiting = new Map();
  ws.onmessage = ({ data }) => { const m = JSON.parse(data); waiting.get(m.id)?.(m); waiting.delete(m.id); };
  ws.onclose = () => { gone = true; for (const w of waiting.values()) w({ result: "the page went away" }); };
  const call = async (cmd, a) => {
    if (gone) return "the page went away";
    const expression = `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(a)}).then((x) => "ok " + JSON.stringify(x), (e) => "refused " + JSON.stringify(e))`;
    const m = await new Promise((ok) => { const n = ++id; waiting.set(n, ok); ws.send(JSON.stringify({ id: n, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true } })); });
    return String(m.result?.result?.value ?? JSON.stringify(m.result ?? m));
  };
  let said = "";
  while (Date.now() < until && !gone) { said = await call("app_status", {}); if (/"state":"(ready|failed)"/.test(said)) break; await sleep(1000); }
  console.log("PORT status", said.slice(0, 260));
  if (!said.includes('"state":"ready"')) return "the database was not ready";
  let ok = 0;
  for (const [cmd, a] of asks) {
    console.log("PORT asking", cmd, JSON.stringify(a)); const answer = await call(cmd, a);
    console.log("PORT answer", cmd, answer.slice(0, 260)); if (answer.startsWith("ok ")) ok++;
  }
  ws.onclose = null; ws.close();
  return ok === asks.length ? "all" : `${ok} of ${asks.length}`;
}
const byPort = await port().catch((e) => String(e));
while (!page.done && Date.now() < until && byPort !== "all") await sleep(500);
if (byPort === "all") for (let i = 0; i < 120 && !page.done; i++) await sleep(500);
const all = page.ready && page.done && page.ok === asks.length;
console.log(`SEARCHES over the port: ${byPort}; by the page's own script: ${page.ok} of ${asks.length} answered, database ready ${page.ready}, done ${page.done}`);
process.exit(all || byPort === "all" ? 0 : 2);
