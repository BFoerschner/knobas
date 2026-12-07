/**
 * A command renderer's run drawn (#2262): the output in a sandboxed frame,
 * sanitized; a failure as the source and what the command said.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { RenderContent, RenderRun } from "../../ipc/app";
import type { CommandPort } from "../../render/command";
import type { Renderer } from "../../render/registry";
import TfCommandOutput from "./TfCommandOutput.svelte";

const CAT: Renderer = { id: "command:cat", name: "Cat", patterns: ["*.html"], fences: ["cat"], input: "text", output: "html", diff: false };

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

/** A port answering `run`, with what it was asked. */
function answering(run: RenderRun) {
  const asked: [string, RenderContent][] = [];
  const port: CommandPort = {
    run: (id, content) => {
      asked.push([id, content]);
      return Promise.resolve(run);
    },
  };
  return { asked, port };
}

async function draw(text: string, run: RenderRun, renderer = CAT) {
  const { asked, port } = answering(run);
  app = mount(TfCommandOutput, { target, props: { renderer, text, commands: port } });
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
  return asked;
}

test("a cat renderer's HTML is drawn in a sandboxed frame, and its script is gone", async () => {
  const html = `<h1>Title</h1><script>parent.document.title = "owned"</script>`;
  const asked = await draw(html, { outcome: "drawn", output: "html", body: html });

  expect(asked).toEqual([["cat", { kind: "text", text: html }]]);
  const frame = target.querySelector("iframe")!;
  expect(frame.getAttribute("sandbox")).toBe("");
  const doc = frame.getAttribute("srcdoc")!;
  expect(doc).toContain("<h1>Title</h1>");
  expect(doc).not.toMatch(/<script/i);
});

/** `URL.createObjectURL` recorded for the test's length: the blobs made, the URLs let go. */
async function withBlobs(run: (made: Blob[], revoked: string[]) => Promise<void>) {
  const made: Blob[] = [];
  const revoked: string[] = [];
  const create = URL.createObjectURL;
  const revoke = URL.revokeObjectURL;
  URL.createObjectURL = (blob: Blob) => (made.push(blob), `blob:fake/${made.length}`);
  URL.revokeObjectURL = (url: string) => void revoked.push(url);
  try {
    await run(made, revoked);
  } finally {
    URL.createObjectURL = create;
    URL.revokeObjectURL = revoke;
  }
}

test("an image renderer's SVG is sanitized before it is drawn (Standards 1, spec story 44)", async () => {
  const svg = `<svg onload="parent.x=1"><script>parent.x=2</script><rect width="4" height="4"/></svg>`;
  await withBlobs(async (made) => {
    await draw("x", { outcome: "drawn", output: "image", body: `data:image/svg+xml;base64,${btoa(svg)}` }, { ...CAT, output: "image" });
    await Promise.resolve();
    flushSync();

    expect(target.querySelector("img")?.getAttribute("src")).toBe("blob:fake/1");
    expect(made[0]!.type).toBe("image/svg+xml");
    const drawn = await made[0]!.text();
    expect(drawn).toContain("<rect");
    expect(drawn).not.toMatch(/script|onload/i);
  });
});
