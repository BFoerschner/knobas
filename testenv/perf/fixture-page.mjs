// The fixture's page in the budgets' copy of the scale database (spec #2719, #2755): installs the fixture adapter through
// the running windowless backend's own install command, adds a source of it with its yard on, and syncs it once, so the
// open and keys budgets can open an adapter page over the real backend. The saved scale database holds no adapter: this
// is how a budget run gets one, into its own copy, with no other harness. Run again on the same copy it installs and adds
// nothing twice (a rebuilt fixture updates the install from the same manifest), and syncs again.
//
//   node testenv/perf/fixture-page.mjs --port <backend port> [--root <checkout>]
//
// The fixture must be built (`just wasm-fixture`); `testenv/fixture-sources.sh --stage` stages it as a release beside
// its manifest. The source is `perf-yard` ("Perf yard"), `{"lanes": true, "form_fields": 40, "form_message_lines": 10300}`
// with no pinned clock, so
// its yard moves with the wall clock, and it syncs only when asked (a ten-year interval, as the saved sources), so no
// run lands while the budgets measure. Its page's address is `#/wasm-fixture.survey-desk/perf-yard`. Its config's
// `"form_fields": 40` widens each lane's *Settings* form to 40 fields (#2878), which the keys budget types into; a copy
// whose source was added before has its config set again. Its `"form_message_lines": 10300` makes the invoice of a waiting
// transfer's *Recover with changes…* form 1,000,053 bytes (#2886), under the fixture's 1 MiB limit, which the keys budget
// types into; *Messages* keeps the invoice as written. Prints `fixture-page: ready` at the end.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const opt = (name, fallback = null) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
const port = Number(opt("--port"));
const root = opt("--root") ?? resolve(dirname(fileURLToPath(import.meta.url)), "../..");
if (!port) {
  console.error("usage: node testenv/perf/fixture-page.mjs --port <backend port> [--root <checkout>]");
  process.exit(2);
}
const SOURCE = "perf-yard";
const KIND = "wasm-fixture";
const ROLE = "wasm-fixture:survey-desk";
setTimeout(() => { console.error("fixture-page: gave up after 3 minutes"); process.exit(3); }, 180_000).unref();

async function invoke(cmd, payload) {
  const answer = await fetch(`http://127.0.0.1:${port}/invoke`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ cmd, args: payload }),
  }).then((r) => r.json());
  if ("err" in answer) throw new Error(`${cmd}: ${JSON.stringify(answer.err)}`);
  return answer.ok;
}

const manifest = execFileSync(resolve(root, "testenv/fixture-sources.sh"), ["--stage"], { encoding: "utf8" }).trim().split("\n").at(-1);
const installed = (await invoke("list_installed_adapters", {})).find((one) => one.adapter_kind === KIND);
const preview = await invoke("preview_install_adapter", { manifest }).catch((error) => (installed ? null : Promise.reject(error)));
if (!installed) {
  await invoke("install_adapter", { manifest, sha256: preview.confirm_sha256, declined: null });
  console.log(`fixture-page: installed ${KIND} from ${manifest}`);
} else if (installed.artifact_sha256 !== JSON.parse(readFileSync(manifest, "utf8")).artifact.sha256) {
  // A fixture rebuilt since the copy's install (an install refuses a kind installed): updated from the same manifest, its origin.
  const update = await invoke("preview_update_adapter", { kind: KIND });
  await invoke("update_adapter", { kind: KIND, sha256: update.release.confirm_sha256, declined: null });
  console.log(`fixture-page: updated ${KIND} from ${manifest}`);
} else console.log(`fixture-page: ${KIND} is installed already`);

const CONFIG = { lanes: true, form_fields: 40, form_message_lines: 10300 };
const sources = await invoke("list_sources", {});
const added = sources.find((one) => one.id === SOURCE);
if (added && JSON.stringify(added.config) !== JSON.stringify(CONFIG)) {
  await invoke("update_source", { id: SOURCE, patch: { config: CONFIG } });
  console.log(`fixture-page: set the source ${SOURCE}'s config to ${JSON.stringify(CONFIG)}`);
}
if (!added) {
  await invoke("add_source", {
    input: {
      id: SOURCE, adapter_kind: KIND, display_name: "Perf yard", base_url: "https://yard.example", auth_kind: "Pat",
      config: CONFIG, secret: { value: "the fixture reads no token" }, sync_interval_secs: 315_360_000, enabled: true,
    },
  });
  console.log(`fixture-page: added the source ${SOURCE}`);
}

const pages = await invoke("installed_pages", {});
if (!pages.some((page) => page.role === ROLE && page.sources.some((one) => one.id === SOURCE))) {
  throw new Error(`the backend lists no page ${ROLE} with the source ${SOURCE}: ${JSON.stringify(pages)}`);
}

// One run, so the page opens from the mirror's draw as a person's does after a sync (ADR-0067).
const running = async () => (await invoke("sync_status", {})).find((one) => one.source_id === SOURCE)?.running === true;
await invoke("sync_now", { sourceId: SOURCE });
for (let i = 0; i < 600 && (await running()); i++) await new Promise((r) => setTimeout(r, 100));
if (await running()) throw new Error(`the source ${SOURCE} is still syncing after a minute`);
console.log("fixture-page: ready");
