/** The run dialog (ADR-0060, section 13) and the store behind it. */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { OneOff, OneOffBatch, OneOffLine, OneOffRunRow, OneOffStarted, OneOffTarget } from "../../ipc/oneoff";
import { OneOffs, type OneOffPorts } from "../../render/oneoff.svelte";
import { toasts } from "../../shell/toasts.svelte";
import TfRunDialog from "./TfRunDialog.svelte";

const command: OneOff = { id: "eslint", name: "ESLint", command: "eslint {file}", stdin: "none", files: [], folders: [], has: [], repo_holds: [], repos: [], shows: "auto", start_in: "root", path: [], env: [], colours: true, timeout_secs: 120, wsl_paths: false };
const target: OneOffTarget = { kind: "file", path: "src/a.ts", lines: null, at: null };

/** Ports a test drives: each start hands back its batch sink, and `moved` its handler. */
function ports() {
  const sinks: ((b: OneOffBatch) => void)[] = [];
  let moved: (row: OneOffRunRow) => void = () => {};
  let next = 0;
  let answer: ((value: { started: OneOffStarted; stop: () => void }) => void) | null = null;
  const p: OneOffPorts & { sinks: typeof sinks; emit: (row: OneOffRunRow) => void; answer: () => void; kept: Map<string, OneOffLine[]> } = {
    sinks,
    kept: new Map(),
    emit: (row) => moved(row),
    answer: () => answer?.({ started: { run: `r${next}`, argv: ["eslint", "/c/p/src/a.ts"], cwd: "/c/p", branch: "main", head: null, started_at: Date.now(), already: false }, stop: () => {} }),
    commands: () => Promise.resolve([command]),
    run: vi.fn((_e: string, _c: string, _t: OneOffTarget, _m: string | null, onbatch: (b: OneOffBatch) => void) => {
      next += 1;
      sinks.push(onbatch);
      return new Promise<{ started: OneOffStarted; stop: () => void }>((resolve) => (answer = resolve));
    }),
    stop: vi.fn(() => Promise.resolve()),
    runs: () => Promise.resolve([]),
    lines: vi.fn((run: string, from: number, count: number) => {
      const lines = (p.kept.get(run) ?? []).slice(from, from + count);
      const kept: OneOffBatch = { run, lines, changed: [], total: p.kept.get(run)?.length ?? 0, dropped: 0, tail_from: 0, bytes: 10, findings: 0, elapsed_ms: 100, ended: { how: "exit", code: 0 } };
      return Promise.resolve(kept);
    }),
    watch: vi.fn(() => Promise.resolve({ known: true, stop: () => {} })),
    save: vi.fn(() => Promise.resolve("/Downloads/eslint-a.ts.txt")),
    result: vi.fn((_run: string, file: string | null) => Promise.resolve(new TextEncoder().encode(file === null ? '{"a": 1}' : `file ${file}`))),
    copy: vi.fn(() => Promise.resolve()),
    setCommands: vi.fn(() => Promise.resolve([command])),
    forget: vi.fn(() => Promise.resolve()),
    shell: vi.fn(() => Promise.resolve({ on: true, offered: true, read: null })),
    repoCommands: vi.fn(() => Promise.resolve({ file: null, offered: [], failed: null })),
    copyRepoCommands: vi.fn(() => Promise.resolve([command])),
    moved: (handler) => {
      moved = handler;
      return () => {};
    },
  };
  return p;
}

const batch = (run: string, lines: OneOffLine[], extra: Partial<OneOffBatch> = {}): OneOffBatch => ({ run, lines, changed: [], total: lines.length, dropped: 0, tail_from: lines.length, bytes: 40, findings: 0, elapsed_ms: 1200, ended: null, ...extra });
const words = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const segs = () => [...document.querySelectorAll(".tf-oo-bar .tf-seg button")].map((b) => words(b));
async function settle() {
  for (let i = 0; i < 4; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

let view: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  toasts.items = [];
});
afterEach(() => {
  if (view) unmount(view);
  view = null;
  document.body.innerHTML = "";
});

function draw(store: OneOffs, navigate = vi.fn()) {
  view = mount(TfRunDialog, { target: document.body, props: { run: store.open!, store, navigate } });
  flushSync();
  return navigate;
}

test("lines land, places are links, and the run ends red with its exit code as a figure", async () => {
  const p = ports();
  const store = new OneOffs(p);
  const run = store.openRun(command, "gitea:t/payout", "payout", target);
  const navigate = draw(store);
  p.answer();
  await settle();
  p.sinks[0]!(batch("r1", [
    { n: 0, stream: "out", text: "src/a.ts" , places: [{ from: 0, to: 8, path: "src/a.ts", line: null, col: null }] },
    { n: 1, stream: "out", text: "  3:7  error  no semi  semi", places: [{ from: 2, to: 5, path: "src/a.ts", line: 3, col: 7 }], finding: { severity: "error", said: "no semi", rule: "semi" }, runs: [{ from: 7, to: 12, style: { fg: "r" } }] },
  ], { findings: 1 }));
  p.sinks[0]!(batch("r1", [], { total: 2, findings: 1, ended: { how: "exit", code: 1 }, elapsed_ms: 2400 }));
  flushSync();
  expect(run.ended).toEqual({ how: "exit", code: 1 });
  expect(words(document.querySelector(".tf-oo-state"))).toBe("Exited with 1");
  expect(document.querySelector(".tf-oo-state")!.classList.contains("tf-err")).toBe(true);
  expect(document.querySelector(".tf-oo-code")!.textContent).toBe("1");
  expect(words(document.querySelector(".tf-oo-took"))).toBe("after 2.4s");
  expect(words(document.querySelector(".tf-oo-again > span:not(.tf-oo-unsaid)"))).toBe("Run again");
  expect(document.querySelector(".tf-oo-r")!.textContent).toBe("error");
  expect(segs()).toEqual(["Output", "Problems 1"]);
  const link = [...document.querySelectorAll<HTMLAnchorElement>(".tf-oo-link")].find((a) => a.textContent === "3:7")!;
  link.click();
  flushSync();
  expect(navigate).toHaveBeenCalledWith("#/repo/gitea%3At%2Fpayout/line/3/src/a.ts");
  expect(store.open).toBeNull();
  expect(toasts.items.at(-1)?.action?.label).toBe("Back to it");
});

test("a start the backend refuses says Did not start, with the sentence", async () => {
  const p = ports();
  p.run = vi.fn(() => Promise.reject({ code: "invalid", message: "four commands are running (A, B, C, D): stop one or wait for it to end" }));
  const store = new OneOffs(p);
  store.openRun(command, "gitea:t/payout", "payout", target);
  draw(store);
  await settle();
  expect(words(document.querySelector(".tf-oo-state"))).toBe("Did not start");
  expect(words(document.querySelector(".tf-oo-stage"))).toContain("four commands are running");
});
