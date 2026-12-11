/**
 * Pipeline defaults saved on a message (spec #2838, #2850, ADR-0059): the bar on a loose file offers *Save as default
 * for `<name>` in `<folder>`…* and *…in every folder…*, each scoped to the adapter page it was saved on. A scoped default
 * takes the loose files of that page whose path its pattern takes; a default with no scope takes them as it takes a
 * file. Over the fake, whose yard runs each lane's transfers through one flow, the flow its messages' folder: Rail lane
 * is *Restow*, Feeder lane is *Load*. The fake runs `charset` and `gunzip` and no other step.
 */
import { expect, test } from "vitest";

import type { NamedPipeline, RendererDefault } from "../../ipc/app";
import { openPage, press, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** `desadvOut`, the fourth message, of transfer `transfer`. */
const idoc = (transfer: string) => `${YARD}/transfer/${transfer}?message=${transfer}-m4&tab=messages`;
/** Two transfers of Rail lane (*Restow*) and one of Feeder lane (*Load*). */
const [RAIL, RAIL_TOO, FEEDER] = ["rail-89806311", "rail-89806314", "feeder-89806312"];

const viewer = () => shown()?.querySelector<HTMLElement>(".tf-loose") ?? null;
const viewed = () => text(viewer()?.querySelector("header .tf-p"));
const drawnAs = () => viewer()?.dataset["shows"] ?? null;
/** The steps on the open message's pipeline bar; `null` with no bar. */
const steps = () => {
  const bar = viewer()?.querySelector(".tf-pipe");
  return bar == null ? null : [...bar.querySelectorAll(".tf-pstep:not(.tf-prenderer)")].map((step) => text(step.querySelector(".tf-pname")));
};
/** What the bar says of where its steps came from. */
const said = () => text(viewer()?.querySelector(".tf-pipe [aria-live]"));
const button = (words: string) => [...(viewer()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b) === words);

/** The fake's settings, with what was saved kept for the test to read. */
function keeping(saved: { defaults: RendererDefault[]; pipelines: NamedPipeline[] }): (handlers: Handlers) => Handlers {
  return (handlers) => ({
    ...handlers,
    set_renderer_defaults: (args) => (saved.defaults = handlers["set_renderer_defaults"]!(args) as RendererDefault[]),
    set_named_pipelines: (args) => (saved.pipelines = handlers["set_named_pipelines"]!(args) as NamedPipeline[]),
  });
}

/** On the open message: a `charset` step on the bar, saved as `name` by the save button that says `words`. */
async function saveCharset(words: string, name: string): Promise<void> {
  await until(() => drawnAs() !== "reading" && button("Pipeline") !== undefined, "the message never opened");
  press(button("Pipeline")!);
  press(button("Add step…")!);
  press([...document.querySelectorAll<HTMLButtonElement>("[role=menuitem]")].find((b) => text(b).startsWith("Read as a character set"))!);
  await until(() => button(words) !== undefined, `no “${words}” on the bar: ${JSON.stringify([...(viewer()?.querySelectorAll("button") ?? [])].map(text))}`);
  press(button(words)!);
  const field = viewer()!.querySelector<HTMLInputElement>("input[aria-label='Pipeline name']")!;
  field.value = name;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  await until(() => button("Save")?.disabled === false, "Save never came on");
  press(button("Save")!);
}

/** Opens `hash` and waits for its message, at `path`, to be read. */
async function open(hash: string, path: string): Promise<void> {
  location.hash = hash;
  const picked = () => shown()?.querySelector(".tf-filelist-file[aria-current=true]")?.getAttribute("href");
  await until(() => picked() === hash && viewed() === path && drawnAs() !== "reading", `${hash} never opened`);
}

test("a default saved for a message in its folder applies there in another transfer of the lane, and not in another lane", async () => {
  const saved = { defaults: [] as RendererDefault[], pipelines: [] as NamedPipeline[] };
  await openPage(idoc(RAIL), keeping(saved));
  await saveCharset("Save as default for desadvOut in Restow…", "IDoc");
  await until(() => said() === "IDoc, the default for Restow/desadvOut on this page", `the bar never said the default: ${said()}`);
  expect(saved.defaults).toEqual([{ pattern: "Restow/desadvOut", renderer: "", pipeline: saved.pipelines[0]!.id, scope: "wasm-fixture:survey-desk" }]);

  await open(idoc(RAIL_TOO), "Restow/desadvOut");
  await until(() => steps() !== null, "the default was not applied in the lane's other transfer");
  expect([viewed(), steps(), said()]).toEqual(["Restow/desadvOut", ["read as"], "IDoc, the default for Restow/desadvOut on this page"]);

  await open(idoc(FEEDER), "Load/desadvOut");
  expect([viewed(), steps()]).toEqual(["Load/desadvOut", null]);
});

test("…in every folder applies across lanes", async () => {
  const saved = { defaults: [] as RendererDefault[], pipelines: [] as NamedPipeline[] };
  await openPage(idoc(RAIL), keeping(saved));
  await saveCharset("…in every folder…", "IDoc anywhere");
  await until(() => said() === "IDoc anywhere, the default for */desadvOut on this page", `the bar never said the default: ${said()}`);
  expect(saved.defaults.map((d) => [d.pattern, d.scope])).toEqual([["*/desadvOut", "wasm-fixture:survey-desk"]]);

  await open(idoc(FEEDER), "Load/desadvOut");
  await until(() => steps() !== null, "the default was not applied in another lane");
  expect([viewed(), steps()]).toEqual(["Load/desadvOut", ["read as"]]);
});

test("a default saved for a name with any ending, scoped to the page, takes the message whose path has none", async () => {
  const idocs: NamedPipeline = { id: "idoc", name: "IDoc", steps: [{ step: "charset", charset: "windows1252" }] };
  await openPage(idoc(RAIL), (handlers) => ({
    ...handlers,
    named_pipelines: () => [idocs],
    renderer_defaults: (): RendererDefault[] => [{ pattern: "Restow/desadvOut.*", renderer: "", pipeline: "idoc", scope: "wasm-fixture:survey-desk" }],
  }));
  await until(() => steps() !== null, "the default was not applied");
  expect([viewed(), steps(), said()]).toEqual(["Restow/desadvOut", ["read as"], "IDoc, the default for Restow/desadvOut.* on this page"]);
  await open(idoc(FEEDER), "Load/desadvOut");
  expect(steps(), "another folder's message").toBeNull();
});

// The message has no ending (#2891): `*.json` takes what gunzip gave because its text is JSON.
test("unscoped defaults apply to a message as to a file: its pipeline runs and its renderer draws what came out", async () => {
  const gz: NamedPipeline = { id: "gz", name: "Gzipped", steps: [{ step: "gunzip" }] };
  await openPage(`${YARD}/transfer/${RAIL}?tab=messages`, (handlers) => ({
    ...handlers,
    named_pipelines: () => [gz],
    renderer_defaults: (): RendererDefault[] => [
      { pattern: "statusIn.*", renderer: "", pipeline: "gz" },
      { pattern: "*.json", renderer: "source", pipeline: null },
    ],
  }));
  await until(() => drawnAs() === "source", `the JSON message was never drawn by the *.json default: ${drawnAs()}`);
  expect([viewed(), steps(), said()]).toEqual(["Restow/statusIn", ["gunzip"], "Gzipped, the default for statusIn.*"]);
});

// #2901: an integration server's envelope, its part inside it in base64. The XPath step takes the part out and base64
// decode gives the PDF, which opens as one: the chain's output, named by its first bytes, read by the PDF view.
test("a saved default with an XPath step opens a message's inner part: the invoice's attachment, a PDF", async () => {
  const pdf: NamedPipeline = { id: "pdf", name: "Invoice PDF", steps: [{ step: "xpath", expression: "//attachment/text()" }, { step: "base64_decode" }] };
  await openPage(`${YARD}/transfer/${RAIL}?message=${RAIL}-m3&tab=messages`, (handlers) => ({
    ...handlers,
    named_pipelines: () => [pdf],
    renderer_defaults: (): RendererDefault[] => [{ pattern: "Restow/invoiceOut", renderer: "", pipeline: "pdf", scope: "wasm-fixture:survey-desk" }],
  }));
  await until(() => drawnAs() === "pdf", `the attachment was never drawn as a PDF: ${drawnAs()}`);
  expect([viewed(), steps(), said()]).toEqual(["Restow/invoiceOut", ["XPath", "base64 decode"], "Invoice PDF, the default for Restow/invoiceOut on this page"]);
});

test("Settings › Renderers lists a scoped default beside the others, naming its page, and removes it", async () => {
  const saved = { defaults: [] as RendererDefault[], pipelines: [] as NamedPipeline[] };
  const scoped: RendererDefault = { pattern: "Restow/desadvOut", renderer: "", pipeline: "idoc", scope: "wasm-fixture:survey-desk" };
  const json: RendererDefault = { pattern: "*.json", renderer: "source", pipeline: null };
  await openPage("#/settings/renderers", (handlers) => {
    const kept = keeping(saved)(handlers);
    let list = [json, scoped];
    return {
      ...kept,
      named_pipelines: () => [{ id: "idoc", name: "IDoc", steps: [{ step: "charset", charset: "windows1252" }] }],
      renderer_defaults: () => list,
      set_renderer_defaults: (args) => (list = kept["set_renderer_defaults"]!(args) as RendererDefault[]),
    };
  });
  /** Each row's pattern, and the page it is kept for where it says one. */
  const rows = () =>
    [...document.querySelectorAll(".tf-rnd-defaults tbody tr td:first-child")].map((cell) =>
      [text(cell.firstElementChild), text(cell.querySelector(".tf-dim"))].filter((words) => words !== "").join(" · "),
    );
  await until(() => rows().length === 2, "the defaults never drew");
  expect(rows()).toEqual(["*.json", "Restow/desadvOut · Only on Survey desk"]);
  press(document.querySelector<HTMLButtonElement>("[aria-label='Remove the default for Restow/desadvOut on Survey desk']")!);
  await until(() => rows().length === 1, "the scoped default was never removed");
  expect([rows(), saved.defaults]).toEqual([["*.json"], [json]]);
});
