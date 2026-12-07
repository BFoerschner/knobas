/**
 * The Files tab mounted on its own over a stand-in source whose answers the
 * test releases by hand, so the order the tab asks in and the order it draws
 * in are both visible (#2244, spec #2234 step 2), and over long files for the
 * windowed viewer (#2251, spec #2234 step 5). The stand-in is shaped like
 * `knobas-source-gitea`'s tree (`files`, `files:<dir>`, `file:<path>`), as the
 * dev fake's is.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { SourceView, TreeEntry, TreeSections } from "../../ipc/entity";
import TfRepoFiles from "./TfRepoFiles.svelte";
import type { RenderPort } from "../../render/port";
import { installCommands, type CommandPort } from "../../render/command";
import { createRendererDefaults, type RendererDefaults } from "../../render/defaults.svelte";
import type { RendererDefault } from "../../render/defaults";
import { fileHash, lineHash } from "./repo";
import { zen } from "../zen.svelte";

const REPO = "gitea:tidewater/payout-service";

/** A tree of files by path; the stand-in lists its directories from it. */
type Files = Record<string, string>;

function listing(files: Files, dir: string): TreeEntry[] {
  const prefix = dir === "" ? "" : `${dir}/`;
  const dirs = new Set<string>();
  const entries: TreeEntry[] = [];
  for (const [path, text] of Object.entries(files)) {
    if (!path.startsWith(prefix)) continue;
    const rest = path.slice(prefix.length);
    if (rest.includes("/")) dirs.add(rest.slice(0, rest.indexOf("/")));
    else entries.push({ name: rest, kind: "file", size: text.length, section: `file:${path}` });
  }
  return [...[...dirs].sort().map((name): TreeEntry => ({ name, kind: "dir", size: null, section: `files:${prefix}${name}` })), ...entries];
}

function answer(files: Files, section: string): SourceView {
  const one = (blocks: unknown[]) => ({ sections: [{ id: section, title: "Files", count: null, deferred: false, blocks }], actions: [] }) as unknown as SourceView;
  if (section === "files" || section.startsWith("files:")) {
    const dir = section === "files" ? "" : section.slice("files:".length);
    return one([{ type: "tree", trail: [], entries: listing(files, dir), truncated: false, url: null }]);
  }
  const path = section.slice("file:".length);
  const text = files[path];
  if (text === undefined) throw { code: "not_found", message: `gitea: no file ${path} at main` };
  return one([{ type: "file", trail: [], path, text, language: null, size: text.length, truncated: false, binary: false, url: null, sha: "b10b", commit: "c0mmit" }]);
}

/** A source that answers every read at once. */
function openSource(files: Files) {
  return { entityView: async (_at: string, section: string | null) => answer(files, section ?? "") };
}

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
/** The scheme the repository's detail declares for its tree (#2298): the stand-in's, Gitea's. */
const GITEA_TREE: TreeSections = { dir: "files:", file: "file:" };
let declared: TreeSections | null = GITEA_TREE;

beforeEach(() => {
  declared = GITEA_TREE;
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  zen.on = false;
  target.remove();
});

function draw(
  entityView: (at: string, section: string | null) => Promise<SourceView>,
  path: string | null,
  line: number | null = null,
  render?: RenderPort,
  commands?: CommandPort,
  defaults: RendererDefaults = createRendererDefaults(storedDefaults().port),
  fileBytes?: (entityId: string, path: string, commit: string | null) => Promise<Uint8Array>,
) {
  const ports = {
    entityView,
    ...(fileBytes ? { fileBytes } : {}),
    submitWrite: async () => {
      throw { code: "invalid", message: "no write in this suite" };
    },
  };
  view = mount(TfRepoFiles, {
    target,
    props: {
      ports,
      repoId: REPO,
      at: REPO,
      branch: "main",
      path,
      line,
      changed: new Set<string>(),
      treeSections: declared,
      defaults,
      ...(render ? { render } : {}),
      ...(commands ? { commands } : {}),
    },
  });
  flushSync();
}

async function settle() {
  for (let round = 0; round < 4; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const drawnLines = () => target.querySelectorAll(".tf-fileview .tf-code .tf-l");

test("an SVG file is drawn as an image, sanitized first (Standards 1)", async () => {
  const svg = '<svg width="4" height="4" onload="parent.x=1"><script>parent.x=2</script></svg>';
  const made: Blob[] = [];
  const create = URL.createObjectURL;
  URL.createObjectURL = (blob: Blob) => (made.push(blob), `blob:fake/${made.length}`);
  try {
    draw(openSource({ "docs/logo.svg": svg }).entityView, "docs/logo.svg");
    await settle();

    const img = target.querySelector<HTMLImageElement>(".tf-fileview img");
    expect(img?.getAttribute("src")).toBe("blob:fake/1");
    expect(made[0]!.type).toBe("image/svg+xml");
    const drawn = await made[0]!.text();
    expect(drawn).toContain('width="4"');
    expect(drawn).not.toMatch(/script|onload/i);
    expect(drawnLines()).toHaveLength(0);
  } finally {
    URL.createObjectURL = create;
  }
});

test("a file a saved command renderer accepts is run by its id and drawn in the sandboxed frame (#2262)", async () => {
  installCommands([{ id: "cat", name: "Cat", command: "cat", patterns: ["*.page"], fences: [], input: "text", output: "html", timeout_secs: 10, diff: false }]);
  const asked: string[] = [];
  const commands: CommandPort = {
    run: async (id, content) => {
      asked.push(id);
      return { outcome: "drawn", output: "html", body: content.kind === "text" ? content.text : "" };
    },
  };
  try {
    draw(openSource({ "docs/index.page": "<p>Hi</p><script>alert(1)</script>" }).entityView, "docs/index.page", null, undefined, commands);
    await settle();

    expect(asked).toEqual(["cat"]);
    const frame = target.querySelector(".tf-fileview iframe")!;
    expect(frame.getAttribute("sandbox")).toBe("");
    expect(frame.getAttribute("srcdoc")).toContain("<p>Hi</p>");
    expect(frame.getAttribute("srcdoc")).not.toMatch(/<script/i);
  } finally {
    installCommands([]);
  }
});

// -- Markdown (#2255) -----------------------------------------------------------

const MD_FILES: Files = {
  "README.md": [
    "# payout-service",
    "",
    "| Area | State |",
    "|---|---|",
    "| Card | live |",
    "",
    "- [x] Retry with backoff",
    "- [ ] Dead-letter queue",
    "",
    "```rust",
    "fn main() {}",
    "```",
    "",
    "See [the runbook](docs/runbook.md).",
  ].join("\n"),
  "docs/runbook.md": "# Runbook\n\n[Back](../README.md), [the retry](../src/retry.rs#L3).",
  "docs/logo.svg": '<svg width="4" height="4"/>',
  "src/retry.rs": "fn retry() {}\n\n\n",
};

const rendered = () => target.querySelector(".tf-fileview .tf-md");

/** A backend's `render.defaults` row: what was saved is what the next read answers, as after a restart. */
function storedDefaults(start: RendererDefault[] = []) {
  let row = start;
  const saves: RendererDefault[][] = [];
  const port = {
    read: async () => row,
    save: async (list: RendererDefault[]) => {
      saves.push(list);
      row = list;
      return list;
    },
  };
  return { port, saves };
}

test("a Markdown file's relative links open files in the Files tab, resolved against its own directory", async () => {
  draw(openSource(MD_FILES).entityView, "docs/runbook.md");
  await settle();

  expect([...rendered()!.querySelectorAll("a")].map((a) => a.getAttribute("href"))).toEqual([
    fileHash(REPO, "README.md"),
    lineHash(REPO, "src/retry.rs", 3),
  ]);
});
