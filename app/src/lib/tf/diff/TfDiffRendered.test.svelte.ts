/**
 * Rendered diffs (#2279; ux26's stage) in the one diff component, mounted as its callers mount it. What is kept here is
 * the sanitizing of an SVG side before it is drawn: its script and its handlers never reach the page.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { DiffFile, DiffLine } from "../../ipc/entity";
import { installCommands } from "../../render/command";
import { createDiffLayout } from "./diff-layout.svelte";
import { imageMode } from "./image-mode.svelte";
import TfDiffView from "./TfDiffView.svelte";

const ctx = (old: number, nu: number, text: string): DiffLine => ({ kind: "context", old, new: nu, text });
const del = (old: number, text: string): DiffLine => ({ kind: "del", old, new: null, text });
const add = (nu: number, text: string): DiffLine => ({ kind: "add", old: null, new: nu, text });

const file = (path: string, over: Partial<DiffFile> = {}): DiffFile => ({
  path,
  old_path: null,
  change: "modified",
  additions: 1,
  deletions: 1,
  hunks: [{ header: "@@ -1,2 +1,2 @@", lines: [del(1, "# Payouts"), add(1, "# Payout service"), ctx(2, 2, "")] }],
  truncated: false,
  threads: [],
  ...over,
});

let target: HTMLElement;
let views: ReturnType<typeof mount>[] = [];

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
});

/** `URL.createObjectURL` held for each test: each URL handed out with its blob, and which were revoked. */
let blobs: { made: Map<string, Blob>; revoked: string[]; restore: () => void };
function holdBlobs() {
  const made = new Map<string, Blob>();
  const revoked: string[] = [];
  const [create, revoke] = [URL.createObjectURL, URL.revokeObjectURL];
  URL.createObjectURL = (blob: Blob) => {
    const url = `blob:test/${made.size}`;
    made.set(url, blob);
    return url;
  };
  URL.revokeObjectURL = (url: string) => void revoked.push(url);
  return { made, revoked, restore: () => ((URL.createObjectURL = create), (URL.revokeObjectURL = revoke)) };
}
beforeEach(() => (blobs = holdBlobs()));

afterEach(() => {
  views.forEach((view) => unmount(view));
  views = [];
  target.remove();
  installCommands([]);
  blobs.restore();
  imageMode.set("sides");
});

function draw(props: Record<string, unknown>) {
  views.push(mount(TfDiffView, { target, props: { layout: createDiffLayout(() => null), defaults: { list: [] }, ...props } as never }));
  flushSync();
}

const settle = async () => {
  for (let n = 0; n < 8; n += 1) await Promise.resolve();
  flushSync();
};

const enc = (text: string) => new TextEncoder().encode(text);

/**
 * Reads each side as its bytes, as every caller's reader does (the clone first), and its text whole for expanded
 * context; counts the reads of each.
 */
function reader(texts: Record<string, [old: string | null, now: string | null]>, raw: Record<string, [old: Uint8Array | null, now: Uint8Array | null]> = {}) {
  const asked: string[] = [];
  const bytesOf = (f: DiffFile, side: "old" | "new"): Uint8Array | null => {
    const at = side === "old" ? 0 : 1;
    if (raw[f.path]) return raw[f.path]![at];
    const text = texts[f.path]?.[at];
    return text === null || text === undefined ? null : enc(text);
  };
  return {
    asked,
    context: {
      text: (f: DiffFile, side: "old" | "new") => (asked.push(`${side}:${f.path}`), Promise.resolve(texts[f.path]?.[side === "old" ? 0 : 1] ?? null)),
      bytes: (f: DiffFile, side: "old" | "new") => (asked.push(`bytes ${side}:${f.path}`), Promise.resolve(bytesOf(f, side))),
    },
  };
}

test("an image's URLs are let go with the file, and an SVG side is sanitized", async () => {
  const svg = (word: string) => new TextEncoder().encode(`<svg onload="alert(1)"><script>alert(2)</script><text>${word}</text></svg>`);
  const SVG = file("assets/mark.svg", { change: "binary", additions: 0, deletions: 0, hunks: [] });
  const { context } = reader({}, { "assets/mark.svg": [svg("old"), svg("new")] });
  draw({ files: [SVG], context });
  await settle();
  const made = [...blobs.made.entries()];
  expect(made).toHaveLength(2);
  const texts = await Promise.all(made.map(([, blob]) => blob.text()));
  expect(made.map(([, blob]) => blob.type)).toEqual(["image/svg+xml", "image/svg+xml"]);
  expect(texts.some((text) => /script|onload/i.test(text))).toBe(false);
  expect(texts.map((text) => text.includes(">old<"))).toEqual([true, false]);

  views.forEach((view) => unmount(view));
  views = [];
  expect(blobs.revoked.sort()).toEqual(made.map(([url]) => url).sort());
});
