/**
 * The diff address's page (#2271): it reads the repository's compare between
 * the address's two ends and draws it.
 */
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { DiffFile, EntityDetail, RangeDiff, SourceView } from "../../ipc/entity";
import TfDiffPage, { type DiffPagePorts } from "./TfDiffPage.svelte";

const bridge = vi.hoisted(() => ({
  entityView: vi.fn<(id: string, section: string | null) => Promise<SourceView | null>>(),
  getEntity: vi.fn<(id: string) => Promise<EntityDetail>>(),
}));
vi.mock("../../ipc/entity", async (original) => ({
  ...(await original<typeof import("../../ipc/entity")>()),
  entityView: bridge.entityView,
  // The range read as the source answers it: the compare section's diff block.
  entityRangeDiff: (id: string, base: string, head: string) =>
    bridge.entityView(id, `compare:${base}...${head}`).then((v) => fromSource(v)),
  // The same, a file at a time (the compare pass): the list without lines, then each file whole in one page.
  entityRangeFiles: (id: string, base: string, head: string) =>
    bridge.entityView(id, `compare:${base}...${head}`).then((v) => {
      const diff = fromSource(v);
      return { ...diff, files: diff.files.map((f) => ({ ...f, hunks: [] })) };
    }),
  entityRangeFile: (id: string, base: string, head: string, path: string, _old: string | null, _ws: boolean, from: number) =>
    bridge.entityView(id, `compare:${base}...${head}`).then((v) => ({ file: fromSource(v).files.find((f) => f.path === path)!, from, continues: false, next: null })),
  cancelRead: async () => false,
  getEntity: bridge.getEntity,
}));

const REPO = "gitea:tidewater/payout-service";
const BASE = "97cb5a8667f8aac8e6cdaeff83ffec9574f56a4b";
const HEAD = "1262a5b610480702cfed4a1f3f76c87bf68fae55";

function file(path: string): DiffFile {
  return {
    path,
    old_path: null,
    change: "added",
    additions: 1,
    deletions: 0,
    hunks: [{ header: "@@ -0,0 +1 @@", lines: [{ kind: "add", old: null, new: 1, text: `in ${path}` }] }],
    truncated: false,
    threads: [],
  };
}

function diffView(paths: string[]): SourceView {
  return {
    sections: [
      {
        id: "x",
        title: "Diff",
        count: paths.length,
        deferred: false,
        blocks: [{ type: "diff", files: paths.map(file), truncated: false, commentable: null, gone: [] }],
      },
    ],
    actions: [],
  } as unknown as SourceView;
}

/** Each compare section answers the files named for it. */
const ANSWERS: Record<string, string[]> = {
  [`compare:${BASE}^...${HEAD}`]: ["docs/backoff.md", "src/sepa/retry.rs", "tests/sepa_retry.rs"],
  [`compare:main...${HEAD}`]: ["docs/backoff.md"],
};

function answer(id: string, section: string | null): Promise<SourceView | null> {
  if (id !== REPO || section === null || !(section in ANSWERS)) return Promise.reject(new Error(`no ${id} ${section}`));
  return Promise.resolve(diffView(ANSWERS[section]!));
}

/** A compare section's diff block as `entity_range_diff` answers it from the source. */
function fromSource(v: SourceView | null): RangeDiff {
  const block = v?.sections[0]?.blocks.find((b) => b.type === "diff");
  return block?.type === "diff"
    ? { files: block.files, truncated: block.truncated, range: block.range ?? null, read_at: "source" }
    : { files: [], truncated: false, range: null, read_at: "source" };
}

/** Ports whose range read is the source's compare through `entityView`. */
function viaSource(entityView: DiffPagePorts["entityView"]): DiffPagePorts {
  return {
    entityView,
    getEntity: async () => detail,
    rangeDiff: (id, base, head) => entityView(id, `compare:${base}...${head}`).then(fromSource),
  };
}

const detail = { row: { title: "tidewater/payout-service" } } as EntityDetail;

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  bridge.entityView.mockReset().mockImplementation(answer);
  bridge.getEntity.mockReset().mockResolvedValue(detail);
  target = document.createElement("div");
  document.body.append(target);
});
afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

async function settle() {
  for (let n = 0; n < 5; n++) await tick();
  flushSync();
}

const headers = (root: ParentNode) =>
  [...root.querySelectorAll(".tf-fh .tf-mono")].filter((h) => !h.closest("[hidden]")).map((h) => h.textContent!.split(" ")[0]);

test("the address reads the repository's compare between its two ends and draws that diff", async () => {
  const ports = viaSource(vi.fn(answer));
  view = mount(TfDiffPage, { target, props: { repoId: REPO, base: `${BASE}^`, head: HEAD, ports } });
  await settle();
  expect(ports.entityView).toHaveBeenCalledWith(REPO, `compare:${BASE}^...${HEAD}`);
  expect(headers(target)).toEqual(["docs/backoff.md", "src/sepa/retry.rs", "tests/sepa_retry.rs"]);
  expect(target.querySelector("[data-testid=diff-range]")!.textContent).toBe("97cb5a8667^ … 1262a5b610");
  // The page's gutter and canonical header, and the crumb names the repository in mono.
  expect(target.querySelector(".tf-fhead h1")!.textContent).toBe("97cb5a8667^ … 1262a5b610");
  expect(target.querySelector(".tf-cbody")).not.toBeNull();
  expect([...target.querySelectorAll(".tf-crumbs > a, .tf-crumbs strong")].map((crumb) => crumb.textContent)).toEqual(["Code", "tidewater/payout-service", "Diff"]);
  expect(target.querySelector(".tf-crumbs a.tf-mono")!.getAttribute("href")).toBe(`#/repo/${encodeURIComponent(REPO)}`);
});

test("a failed read says why instead of drawing no changes", async () => {
  const ports = viaSource(() => Promise.reject(new Error("gitea: 404")));
  view = mount(TfDiffPage, { target, props: { repoId: REPO, base: "nope", head: HEAD, ports } });
  await settle();
  expect(target.textContent).toContain("gitea: 404");
  expect(target.querySelector(".tf-empty")).toBeNull();
});
