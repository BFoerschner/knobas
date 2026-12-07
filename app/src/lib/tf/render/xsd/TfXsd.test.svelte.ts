/**
 * The schema explorer (the XSD design, sections 5 to 13) on this thread's engine, on openTRANS's fixture: an import at
 * an address is offered and never fetched by itself; Download it keeps the file and the set reads it from there.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const kept = vi.hoisted(() => ({ pointed: [] as unknown[], downloaded: new Map<string, string>() }));
vi.mock("../../../ipc/api", async (original) => ({
  ...(await original<typeof import("../../../ipc/api")>()),
  xsdLocations: async () => structuredClone(kept),
  xsdSetLocations: async (list: { pointed: unknown[] }) => ((kept.pointed = structuredClone(list.pointed)), structuredClone(kept)),
  xsdFetch: async (address: string) => ({ url: address, sha256: "d".repeat(64), size: 1, at: "2026-11-24" }),
  xsdDownloaded: async (sha: string) => kept.downloaded.get(sha) ?? null,
}));

import TfXsd from "./TfXsd.svelte";
import { localXsdEngine } from "../../../render/xsd-port";
import { familyFiles } from "../../../render/xsd-fixture";
import { ns } from "../../../render/xml-names";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  kept.pointed = [];
  kept.downloaded.clear();
  target = document.createElement("div");
  document.body.appendChild(target);
  Element.prototype.scrollIntoView = function () {};
});
afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

const OT = familyFiles("opentrans-2.1", "schemas/opentrans/");
const ENTRY = "schemas/opentrans/opentrans_2_1.xsd";

function draw(files: Map<string, string> = OT, extra: Record<string, unknown> = {}) {
  const reads: string[] = [];
  const read = vi.fn((p: string) => {
    reads.push(p);
    return Promise.resolve(files.get(p) ?? null);
  });
  const paths = vi.fn(() => Promise.resolve([...files.keys()]));
  const onplace = vi.fn();
  view = mount(TfXsd, { target, props: { text: files.get(ENTRY)!, path: ENTRY, read, paths, engine: localXsdEngine(), onplace, ...extra } });
  flushSync();
  return { read, reads, paths, onplace };
}

/** Waits until the explorer has drawn (the first mount loads the engine's modules). */
async function drawn() {
  for (let i = 0; i < 200 && target.querySelector(".tf-oas-page") === null; i += 1) await new Promise((resolve) => setTimeout(resolve, 10));
  await settle();
}

async function settle(rounds = 12) {
  for (let round = 0; round < rounds; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const page = () => target.querySelector(".tf-oas-page")!;
const button = (label: string, within: ParentNode = target) => [...within.querySelectorAll<HTMLButtonElement>("button")].find((b) => text(b) === label);

/** openTRANS without its BMEcat: the import is answered by another synced repository, or two. */
const BME = "schemas/opentrans/bmecat_2005.xsd";
const BMECAT = ns("www.bmecat.org/bmecat/2005");
function withoutBmecat() {
  const files = new Map(OT);
  const bme = files.get(BME)!;
  files.delete(BME);
  return { files, bme };
}

test("an import at an address is offered, never fetched; Download it keeps the file and the set reads it from there", async () => {
  const { files, bme } = withoutBmecat();
  const address = ns("schemas.example/bmecat/bmecat_2005.xsd");
  files.set(ENTRY, files.get(ENTRY)!.replace(/schemaLocation="bmecat_2005\.xsd"/, `schemaLocation="${address}"`));
  kept.downloaded.set("d".repeat(64), bme);
  draw(files);
  await drawn();
  await settle(20);
  const lost = page().querySelector(".tf-xsd-nf")!;
  expect(text(lost)).toContain("It is an address. knobas fetches none by itself.");
  button("Download it", lost)!.click();
  await settle(30);
  expect(kept.pointed).toEqual([{ namespace: BMECAT, location: address, to: { url: address, sha256: "d".repeat(64), at: "2026-11-24" } }]);
  expect(page().querySelector(".tf-xsd-nf")).toBeNull();
  const row = [...page().querySelectorAll(".tf-xsd-frow")].find((r) => text(r).includes("bmecat_2005.xsd"))!;
  expect(text(row)).toContain("downloaded");
});
