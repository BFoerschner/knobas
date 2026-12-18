// The perf estate in the budgets' copy of the scale database (#2763): a site, 8 hypervisors, 60 VMs on each, 300
// containers on the first VM and 4 on every other, 2,705 assets, imported through the running windowless backend's own
// `apply_estate_import`. The saved scale database holds no asset, so without it the Assets places find nothing to press.
// The ids, types, names and parents are those of the script in docs/decisions/2026-11-19-assets-has-a-nav-entry-again.md
// (*Numbers*). `testenv/estate.json`, 20 assets, goes in before it, as it had for that note's numbers: with the perf
// estate alone the tree has one root, the app opens a lone root by itself, and the open budget's `asset` place would
// press a row that is open already and time nothing. It previews each file first: an estate the copy holds already is
// not applied again, so a second run writes nothing, not even the import's line in the activity log.
//
//   node testenv/perf/perf-estate.mjs --port <backend port>
//
// Run it only against a backend on a copy of the saved home, never the original. Prints `perf-estate: ready` at the end.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** The estate file, as an object. */
export function perfEstate() {
  const pad = (n, width) => String(n).padStart(width, "0");
  const assets = [{ id: "asset:perf-site", type: "site", name: "perf estate", environment: "prod", owner: "Perf" }];
  for (let h = 1; h <= 8; h++) {
    const hv = `asset:perf-hv${pad(h, 2)}`;
    assets.push({ id: hv, type: "hypervisor", name: `hv-${pad(h, 2)}`, parent: "asset:perf-site" });
    for (let v = 1; v <= 60; v++) {
      const vm = `${hv}-vm${pad(v, 3)}`;
      assets.push({ id: vm, type: "vm", name: `vm-${pad(h, 2)}-${pad(v, 3)}`, parent: hv });
      const containers = h === 1 && v === 1 ? 300 : 4;
      for (let c = 1; c <= containers; c++) {
        assets.push({ id: `${vm}-c${pad(c, 3)}`, type: "container", name: `svc-${pad(h, 2)}${pad(v, 3)}-${pad(c, 3)}`, parent: vm });
      }
    }
  }
  return { version: 1, name: "perf estate", description: "Timing the asset tree.", assets, routes: [] };
}

async function load(port) {
  const invoke = async (cmd, args) => {
    const answer = await fetch(`http://127.0.0.1:${port}/invoke`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ cmd, args }),
    }).then((r) => r.json());
    if ("err" in answer) throw new Error(`${cmd}: ${JSON.stringify(answer.err)}`);
    return answer.ok;
  };
  for (const file of [readFileSync(new URL("../estate.json", import.meta.url), "utf8"), JSON.stringify(perfEstate())]) {
    const args = { file, producer: "estate_file" };
    const { name, assets } = JSON.parse(file);
    if ((await invoke("preview_estate_import", args)).new.length === 0) {
      console.log(`perf-estate: ${name} is there already, ${assets.length} assets`);
      continue;
    }
    const { assets_created } = await invoke("apply_estate_import", args);
    console.log(`perf-estate: imported ${assets_created} assets of ${name}`);
    const missing = (await invoke("preview_estate_import", args)).new.length;
    if (missing) throw new Error(`${missing} entries of ${name} are still missing after the import`);
  }
  const roots = (await invoke("asset_tree", {})).length;
  if (roots < 2) throw new Error(`the tree has ${roots} asset at its top: the app opens a lone root by itself, and the budgets' \`asset\` place would press what is open already`);
  console.log("perf-estate: ready");
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const at = process.argv.indexOf("--port");
  const port = at >= 0 ? Number(process.argv[at + 1]) : 0;
  if (!port) {
    console.error("usage: node testenv/perf/perf-estate.mjs --port <backend port>");
    process.exit(2);
  }
  setTimeout(() => { console.error("perf-estate: gave up after 3 minutes"); process.exit(3); }, 180_000).unref();
  await load(port).catch((error) => { console.error(`perf-estate: ${error.message}`); process.exit(1); });
}
