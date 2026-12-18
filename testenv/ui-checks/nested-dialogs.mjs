// A dialog opened inside another one keeps its body, in headless Chrome with knobas' own stylesheets (#3022: a value's
// chip pressed in the value dialog opened the value viewer as an empty box, because the value dialog's rules for its own
// `.tf-body` reached the inner dialog's too, and `flex: 1 1 0` with `min-height: 0` made that body 0 px tall).
//
// Usage:
//   node testenv/ui-checks/nested-dialogs.mjs
//
// No app build and no server: it writes a page that links `app/src/lib/tf/tf.css` (with the XML view's sheets, which the
// view imports itself) and holds the dialogs' markup cut down to their frames, as `TfDialog`, `TfValueDialog` and
// `TfValueViewer` draw them. Exits 1 and names the frame that failed. A frame that no longer matches the components'
// markup is the thing to update here.
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { launch, sleep } from "./chrome.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const css = resolve(here, "../../app/src/lib/tf");
const sheets = ["tf.css", "css/openapi.css", "css/xml.css", "css/xsd.css"].map((s) => `<link rel="stylesheet" href="${pathToFileURL(join(css, s))}">`).join("");

const dialog = (cls, body, id) =>
  `<div class="tf-modal"><div class="tf-dialog ${cls}" role="dialog" id="${id}"><header class="tf-dhead"><div class="tf-dtitle"><h2>${id}</h2></div></header><div class="tf-body">${body}</div></div></div>`;
const lines = (n) => Array.from({ length: n }, (_, i) => `line ${i + 1}`).join("\n");
// The value viewer (`TfValueViewer`): the pipeline bar, the line under it, then the stage with the decoded value.
const viewer = (id, text, inner = "") =>
  dialog("tf-viewer tf-xv-dialog", `<div class="tf-pipe" style="height:32px">base64 decode</div><div class="tf-xv-flow"><span>4 KB in, 3 KB out</span></div><div class="tf-vstage" data-shows="text"><div class="tf-xv-inline"><pre>${text}</pre></div>${inner}</div>`, id);
// The value dialog (`TfValueDialog`) drawing a message in the XML view (`.tf-oas`, `TfDocView`), and what the view opened.
const valueDialog = (view, opened) =>
  dialog("tf-viewer tf-vd", `<div class="tf-vd-main"><div class="tf-vd-viewer"><div class="tf-loose">${view}${opened}</div></div></div>`, "outer");
// The view says how tall its document is (`--xv-tall`, #3005); its lines scroll in a box of their own.
const view = (n) => `<div class="tf-oas tf-xv tf-oas-2" data-head="line" style="--xv-tall: ${100 + n * 22}px"><div class="tf-oas-rail tf-xv-rail"><div class="tf-xv-head tf-xv-compact">No schema</div><div class="tf-oas-modes"></div><div class="tf-oas-list"></div><div class="tf-oas-keys" style="height: 48px"></div></div><div class="tf-oas-col tf-xv-doc"><div class="tf-xv-lines"><div class="tf-code tf-lscroll"><pre>${lines(n)}</pre></div></div></div></div>`;
const xmlView = view(400);
const schema = `<div class="tf-xsd-stage"><div class="tf-oas tf-xsd tf-oas-2"><div class="tf-oas-rail"></div><div class="tf-oas-col">${lines(3)}</div></div></div>`;
// A command renderer's page (`TfCommandOutput`) has no height to say.
const page = `<div class="tf-rendered"><iframe class="tf-rframe" sandbox=""></iframe></div>`;
const decodedXml = `<div class="tf-vdoc"><div class="tf-oas tf-xv tf-oas-1"><div class="tf-oas-col tf-xv-doc"><pre>${lines(6)}</pre></div></div></div>`;
const viewerXml = (id) =>
  dialog("tf-viewer tf-xv-dialog", `<div class="tf-pipe" style="height:32px">base64 decode</div><div class="tf-xv-flow"><span>4 KB in, 3 KB out</span></div><div class="tf-vstage" data-shows="xml">${decodedXml}</div>`, id);

const frames = [
  { name: "the value viewer over the view alone, as on Messages", html: viewer("inner", lines(3)), body: "inner" },
  { name: "the value viewer inside the value dialog's XML view", html: valueDialog(xmlView, viewer("inner", lines(3))), body: "inner", outerMax: true },
  { name: "the value viewer inside the value dialog's plain value", html: valueDialog(`<pre>${lines(3)}</pre>`, viewer("inner", lines(3))), body: "inner", outerMax: false },
  { name: "an XML value viewer inside a plain value dialog", html: valueDialog(`<pre>${lines(3)}</pre>`, viewerXml("inner")), body: "inner", outerMax: false },
  { name: "one more level from there (#2983)", html: valueDialog(xmlView, viewer("inner", lines(3), viewer("deeper", lines(3)))), body: "deeper", outerMax: true },
  { name: "a long decoded value inside the value dialog", html: valueDialog(xmlView, viewer("inner", lines(400))), body: "inner", scrolls: true, outerMax: true },
  { name: "a short XML value in the value dialog (#3005)", html: valueDialog(view(10), ""), body: "outer", outerMax: false, fills: ".tf-oas" },
  { name: "three lines of XML, at the rail's floor", html: valueDialog(view(3).replace("166px", "90px"), ""), body: "outer", outerMax: false, fills: ".tf-oas" },
  { name: "the schema explorer in the value dialog", html: valueDialog(schema, ""), body: "outer", outerMax: true, fills: ".tf-oas" },
  { name: "a long XML value in the value dialog", html: valueDialog(view(400), ""), body: "outer", scrolls: true, outerMax: true, fills: ".tf-oas" },
  { name: "a renderer's page in the value dialog", html: valueDialog(page, ""), body: "outer", outerMax: true, fills: ".tf-rframe" },
];

const out = mkdtempSync(join(tmpdir(), "knobas-nested-dialogs-"));
const chrome = await launch("knobas-nested-dialogs");
const failed = [];
try {
  for (const frame of frames) {
    const file = join(out, "page.html");
    writeFileSync(file, `<!doctype html><html><head><meta charset="utf-8">${sheets}</head><body>${frame.html}</body></html>`);
    await chrome.send("Page.navigate", { url: `${pathToFileURL(file)}?${encodeURIComponent(frame.name)}` });
    let seen = null;
    for (let i = 0; i < 100 && seen === null; i++) {
      await sleep(50);
      seen = await chrome.evaluate(`(() => {
        if (document.readyState !== "complete" || getComputedStyle(document.querySelector(".tf-modal")).position !== "fixed") return null;
        const box = (el) => el.getBoundingClientRect();
        const outer = document.getElementById("outer");
        const dialog = document.getElementById(${JSON.stringify(frame.body)});
        const body = dialog.querySelector(":scope > .tf-body");
        const scrollers = [body, ...body.querySelectorAll("*")].filter((el) => el.scrollHeight > el.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(el).overflowY));
        return {
          body: box(body).height,
          content: body.scrollHeight,
          dialogBottom: box(dialog).bottom,
          window: innerHeight,
          scrolls: scrollers.length > 0,
          under: ${JSON.stringify(frame.fills ?? null)} === null ? 0 : box(body).bottom - box(body.querySelector(${JSON.stringify(frame.fills ?? "*")})).bottom,
          railCut: [...body.querySelectorAll(".tf-xv-rail")].map((rail) => rail.scrollHeight - rail.clientHeight).find((cut) => cut > 1) ?? 0,
          outer: outer === null ? null : { dialog: box(outer).height, body: box(outer.querySelector(":scope > .tf-body")).height, max: parseFloat(getComputedStyle(outer).maxHeight) },
        };
      })()`);
    }
    if (seen === null) throw new Error(`${frame.name}: the stylesheets did not load`);
    const why = [];
    if (seen.body < 60) why.push(`its body is ${seen.body} px tall`);
    if (!frame.scrolls && seen.body + 1 < seen.content) why.push(`its body cuts what it holds (${seen.body} of ${seen.content} px)`);
    if (frame.scrolls && !seen.scrolls) why.push("nothing in it scrolls");
    if (seen.under < 0 || seen.under > 16) why.push(`what it draws ends ${seen.under} px above its foot`);
    if (seen.railCut > 0) why.push(`its rail is cut by ${seen.railCut} px`);
    if (seen.dialogBottom > seen.window) why.push(`it ends at ${seen.dialogBottom} px, below the window's ${seen.window}`);
    if (seen.outer !== null && frame.outerMax === true && Math.abs(seen.outer.dialog - seen.outer.max) > 1) why.push(`the value dialog is ${seen.outer.dialog} px tall, not the room's ${seen.outer.max}`);
    if (seen.outer !== null && frame.outerMax === false && seen.outer.dialog >= seen.outer.max - 50) why.push(`the plain value dialog stretched to ${seen.outer.dialog} px (room ${seen.outer.max})`);
    console.log(`${why.length === 0 ? "ok  " : "FAIL"} ${frame.name}: body ${Math.round(seen.body)} px${why.length === 0 ? "" : `: ${why.join("; ")}`}`);
    if (why.length > 0) failed.push(frame.name);
  }
} finally {
  chrome.stop();
  rmSync(out, { recursive: true, force: true });
}
if (failed.length > 0) {
  console.error(`nested-dialogs: ${failed.length} of ${frames.length} frames failed`);
  process.exit(1);
}
console.log(`nested-dialogs: ok, ${frames.length} frames`);
