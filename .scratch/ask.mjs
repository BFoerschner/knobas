// Over WebView2's debugging port: wait for the database, then call the launcher's own `search` command.
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = Date.now() + 180_000;
let page;
while (!page && Date.now() < until) {
  const list = await fetch("http://127.0.0.1:9222/json").then((r) => r.json()).catch(() => []);
  page = list.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
  if (!page) await sleep(1000);
}
if (!page) { console.log("NOT DONE: no page on the debugging port"); process.exit(2); }
console.log("page", page.url);
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error("no socket")); });
let id = 0; const waiting = new Map();
ws.onmessage = ({ data }) => { const m = JSON.parse(data); waiting.get(m.id)?.(m); waiting.delete(m.id); };
ws.onclose = () => { console.log("the page went away"); process.exit(3); };
const ask = (expression) => new Promise((ok) => { const n = ++id; waiting.set(n, ok); ws.send(JSON.stringify({ id: n, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true } })); });
const call = async (cmd, args) => {
  const m = await ask(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then((a) => "ok " + JSON.stringify(a), (e) => "refused " + JSON.stringify(e))`);
  return String(m.result?.result?.value ?? JSON.stringify(m.result ?? m));
};
let said = "";
while (Date.now() < until) {
  said = await call("app_status", {});
  if (said.includes('"state":"ready"') || said.includes('"state":"failed"')) break;
  await sleep(1000);
}
console.log("app_status", said.slice(0, 300));
let bad = said.includes('"state":"ready"') ? 0 : 4;
for (const raw of ["p", "pull request"]) {
  const answer = await call("search", { query: { raw, limit: 20, filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] }, titles: false } });
  console.log(`search ${JSON.stringify(raw)}:`, answer.slice(0, 200));
  if (!answer.startsWith("ok ")) bad = 5;
}
process.exit(bad);
