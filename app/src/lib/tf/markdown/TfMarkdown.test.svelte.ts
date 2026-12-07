/**
 * The Markdown component (#2255, spec #2234 step 5) mounted the way a page
 * mounts it: text in, a drawn and sanitized tree out, links that route inside
 * the app or go to the opener, and fences handed to the renderer registry.
 * The highlighter is a fake port; the sanitizer is the real DOMPurify on jsdom
 * (headless Chrome witnesses it again against the dev server).
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import { forgetDiagramSizes } from "../../render/diagram-sizes";
import type { HighlightHandlers, HighlightRequest, RenderPort } from "../../render/port";
import { installCommands } from "../../render/command";
import type { RenderContent } from "../../ipc/app";
import TfMarkdown from "./TfMarkdown.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  forgetDiagramSizes();
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

/** A highlighter that answers every request with each line as one keyword token. */
function keywordPort(asked: HighlightRequest[] = []): RenderPort {
  return {
    highlight(request: HighlightRequest, handlers: HighlightHandlers) {
      asked.push(request);
      let live = true;
      queueMicrotask(() => {
        if (!live) return;
        const lines = request.text.split("\n").map((line) => [[line, "kw"]] as [string, "kw"][]);
        handlers.onLines(0, lines);
        handlers.onDone?.();
      });
      return { focus() {}, cancel: () => (live = false) };
    },
  };
}

const opened: string[] = [];

function draw(text: string, extra: Record<string, unknown> = {}) {
  opened.length = 0;
  view = mount(TfMarkdown, {
    target,
    props: {
      text,
      base: "docs",
      fileLink: (path: string, line: number | null) => `#/repo/r/files/${path}${line === null ? "" : `@${line}`}`,
      openExternal: async (url: string) => void opened.push(url),
      render: keywordPort(),
      ...extra,
    },
  });
  flushSync();
}

async function settle() {
  for (let round = 0; round < 3; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const md = () => target.querySelector(".tf-md")!;
const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";

test("a relative link resolves against the file's directory, `..` and `/` included, and keeps a line anchor", () => {
  draw("[up](../README.md) [deep](img/../guide/a.md#L12) [root](/LICENSE) [here](./b.md)");
  expect([...md().querySelectorAll("a")].map((a) => a.getAttribute("href"))).toEqual([
    "#/repo/r/files/README.md",
    "#/repo/r/files/docs/guide/a.md@12",
    "#/repo/r/files/LICENSE",
    "#/repo/r/files/docs/b.md",
  ]);
});

test("an external link goes to the opener and does not navigate the app", () => {
  draw("[wiki](https://example.com/wiki)");
  const link = md().querySelector("a")!;
  const click = new MouseEvent("click", { bubbles: true, cancelable: true });
  link.dispatchEvent(click);
  expect(click.defaultPrevented).toBe(true);
  expect(opened).toEqual(["https://example.com/wiki"]);
});

test("raw HTML is sanitized: scripts, event handlers, javascript: links, styles and forms are gone", () => {
  draw(
    [
      "<script>window.pwned = 1</script>",
      '<img src="x.png" onerror="window.pwned = 2">',
      '<a href="javascript:window.pwned=3">click</a>',
      '<p style="color:red" class="tf-modal" onclick="window.pwned=4">styled</p>',
      '<form action="https://example.com"><input name="q"><button>go</button></form>',
      '<iframe src="https://example.com"></iframe>',
      '<svg><a href="https://example.com"><text>svg</text></a></svg><math><mi>math</mi></math>',
      '<video src="https://t.example/v.mp4" poster="https://t.example/p.png"><source src="https://t.example/s.mp4"></video>',
      '<table background="https://t.example/b.png"><tr><td>cell</td></tr></table>',
      '<map><area href="https://example.com/" shape="default"></map>',
      "",
      "[md link](javascript:alert(1))",
    ].join("\n"),
  );
  expect(md().querySelector("script, iframe, form, input, button, [onerror], [onclick], [style]")).toBeNull();
  const urls = [...md().querySelectorAll("*")].flatMap((el) => [...el.attributes].map((attr) => attr.value));
  expect(urls.filter((value) => /javascript:/i.test(value))).toEqual([]);
  expect(md().querySelector("p.tf-modal")).toBeNull();
  expect(md().querySelector("svg, math, [poster], [background], [href]:not(a), [src]:not(img)")).toBeNull();
  expect(text(md())).toContain("styled");
  expect((window as unknown as { pwned?: number }).pwned).toBeUndefined();
});

test("a fence in a saved command renderer's language is run by it and drawn in its sandboxed frame (#2262)", async () => {
  const ran: [string, RenderContent][] = [];
  installCommands(
    [{ id: "cat", name: "Cat", command: "cat", patterns: [], fences: ["cat"], input: "text", output: "html", timeout_secs: 10, diff: false }],
    {
      run: async (id, content) => {
        ran.push([id, content]);
        return { outcome: "drawn", output: "html", body: content.kind === "text" ? content.text : "" };
      },
    },
  );
  try {
    draw("Before\n\n```Cat\n<b>bold</b><script>alert(1)</script>\n```\n\n```rust\nfn main() {}\n```");
    await settle();

    expect(ran).toEqual([["cat", { kind: "text", text: "<b>bold</b><script>alert(1)</script>" }]]);
    const frames = md().querySelectorAll(".tf-fence iframe");
    expect(frames).toHaveLength(1);
    expect(frames[0]!.getAttribute("sandbox")).toBe("");
    expect(frames[0]!.getAttribute("srcdoc")).toContain("<b>bold</b>");
    expect(frames[0]!.getAttribute("srcdoc")).not.toMatch(/<script/i);
    expect(text(md().querySelectorAll(".tf-fence")[1])).toContain("fn main() {}");
  } finally {
    installCommands([]);
  }
});

/** `URL.createObjectURL` held for one test: each URL handed out, its blob, and which were revoked. */
function blobUrls() {
  const made = new Map<string, Blob>();
  const revoked: string[] = [];
  const create = URL.createObjectURL;
  const revoke = URL.revokeObjectURL;
  URL.createObjectURL = (blob: Blob) => {
    const url = `blob:test/${made.size}`;
    made.set(url, blob);
    return url;
  };
  URL.revokeObjectURL = (url: string) => void revoked.push(url);
  return { made, revoked, restore: () => ((URL.createObjectURL = create), (URL.revokeObjectURL = revoke)) };
}

test("an SVG image is sanitized before it is drawn: no script, no handler, its drawing kept (#2256)", async () => {
  const urls = blobUrls();
  const svg = [
    '<svg width="10" height="10" onload="window.pwned = 5">',
    "<script>window.pwned = 6</script>",
    '<circle cx="5" cy="5" r="4" fill="teal"/>',
    '<foreignObject><iframe src="https://t.example"></iframe></foreignObject>',
    "</svg>",
  ].join("");
  try {
    draw("![diagram](arch.svg)", { image: async () => new TextEncoder().encode(svg) });
    await settle();
    const blob = urls.made.get(md().querySelector("img")!.getAttribute("src")!)!;
    expect(blob.type).toBe("image/svg+xml");
    const drawn = await blob.text();
    expect(drawn).toContain("<circle");
    expect(drawn).toMatch(/^<svg[^>]* xmlns="[^"]+svg"/);
    expect(drawn).not.toMatch(/script|onload|foreignObject|iframe/i);
  } finally {
    urls.restore();
  }
});

test("an image whose name only looks like an SVG type is no SVG: the sanitizer cannot be stepped around (#2256)", async () => {
  const urls = blobUrls();
  try {
    draw("![x](x.svg+xml;charset=utf-8)", { image: async () => new TextEncoder().encode("<svg><script>1</script></svg>") });
    await settle();
    const blob = urls.made.get(md().querySelector("img")!.getAttribute("src")!)!;
    expect(blob.type).toBe("application/octet-stream");
  } finally {
    urls.restore();
  }
});

/** An attachment read over `files` (id to data URL): a missing id is refused, as an unreachable source refuses it. */
function attachmentRead(files: Record<string, string>, asked: string[] = []) {
  return {
    load: async (id: string) => {
      asked.push(id);
      const url = files[id];
      if (url === undefined) throw new Error("unreachable");
      return url;
    },
    missing: (name: string) => ({
      text: `${name}, not reachable in Tidewater Jira right now.`,
      link: { href: "https://jira.tidewater.example/browse/PAY-231", label: "Open in Tidewater Jira" },
    }),
  };
}

test("an attachment read answering anything but a data: image URL is the placeholder, and loads nothing (#2406)", async () => {
  draw("![a.png](attachment:1)", { attachments: attachmentRead({ "1": "https://jira.tidewater.example/a.png" }) });
  await settle();
  expect(md().querySelector("img")).toBeNull();
  expect(md().querySelector(".tf-md-noimg")).not.toBeNull();
});
