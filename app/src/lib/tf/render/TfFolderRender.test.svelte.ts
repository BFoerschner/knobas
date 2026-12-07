/**
 * A folder drawn by a folder renderer (ADR-0044): what it asks and when, each
 * kind of drawing, the sandbox an HTML page is drawn in, a failure and its
 * stderr, *Run again*, *Stop*, the run's events and the leave.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { FolderAsk, FolderRenderer, FolderRenderView } from "../../ipc/app";
import { PAGE_SCROLLS, type FrameBridge } from "../../render/frame";
import TfFolderRender, { type FolderRenderPorts } from "./TfFolderRender.svelte";

const LISTER: FolderRenderer = { id: "lister", name: "Lister", command: "tree {path}", holds: [], folders: [], output: "detect", timeout_secs: 30 };
const SHA = "a".repeat(40);
const NOW = new Date("2026-11-16T12:00:00Z");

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

const view = (over: Partial<FolderRenderView> = {}): FolderRenderView => ({
  renderer: "lister",
  folder: "flows/app",
  drawn: null,
  current: false,
  running: null,
  failure: null,
  from: "clone",
  commit: SHA,
  ...over,
});

const drawnAs = (kind: NonNullable<FolderRenderView["drawn"]>["kind"], token = "t1") => ({
  token,
  kind,
  size: 12,
  commit: SHA,
  from: "clone" as const,
  took_ms: 1234,
  drawn_at: "2026-11-16T11:00:00Z",
});

/** Ports answering `answers` in turn (the last again), recording what was asked. */
function fake(answers: FolderRenderView[], output: Uint8Array = new TextEncoder().encode("line one\nline two")) {
  const asked: FolderAsk[] = [];
  const stopped: string[] = [];
  const left: string[] = [];
  const frames: string[] = [];
  let heard: ((event: { payload: unknown }) => void) | null = null;
  const ports: FolderRenderPorts = {
    render: (at) => {
      asked.push(at);
      return Promise.resolve(answers[Math.min(asked.length - 1, answers.length - 1)]!);
    },
    stop: (_e, r, f) => (stopped.push(`${r}:${f}`), Promise.resolve()),
    leave: (_e, r, f) => (left.push(`${r}:${f}`), Promise.resolve()),
    output: () => Promise.resolve(output),
    frame: (doc) => (frames.push(doc), Promise.resolve("frame-token")),
    listen: (_event, handler) => {
      heard = handler;
      return Promise.resolve(() => (heard = null));
    },
  };
  return { ports, asked, stopped, left, frames, tell: (payload: unknown) => heard?.({ payload }) };
}

const NO_TAURI: FrameBridge = { isTauri: () => false, convertFileSrc: (p, s) => `${s}://localhost/${p}` };
const TAURI: FrameBridge = { isTauri: () => true, convertFileSrc: (p, s) => `${s}://localhost/${p}` };

async function settle() {
  for (let i = 0; i < 6; i++) await Promise.resolve();
  flushSync();
}

async function draw(ports: FolderRenderPorts, props: Record<string, unknown> = {}) {
  app = mount(TfFolderRender, { target, props: { entityId: "gitea:repo:o/r", renderer: LISTER, folder: "flows/app", commit: SHA, ports, bridge: NO_TAURI, now: () => NOW, ...props } });
  await settle();
}

/**
 * The sandbox: an HTML page that tries to reach the app has its script taken out, and is drawn in a frame that runs
 * none (`sandbox=""`, no `allow-scripts`, no `allow-same-origin`), served in the app from the render scheme by a token
 * under a policy with no script, never from the app's own origin.
 */
test("an HTML page that tries to reach the app is drawn sanitized in a frame that runs no script", async () => {
  const page = `<h1>Flows</h1><script>parent.__TAURI_INTERNALS__.invoke("delete_source", {id: "x"})</script><img src=x onerror="top.location='https://evil.example'"><a href="javascript:alert(1)">go</a>`;
  const f = fake([view({ drawn: drawnAs({ kind: "html" }), current: true })], new TextEncoder().encode(page));
  await draw(f.ports, { bridge: TAURI });
  await settle();
  const frame = target.querySelector("iframe")!;
  expect(frame.getAttribute("sandbox")).toBe("");
  expect(frame.getAttribute("src")).toBe("knobas-render://localhost/folder.frame-token");
  expect(frame.hasAttribute("srcdoc")).toBe(false);
  expect(f.frames).toHaveLength(1);
  const doc = f.frames[0]!;
  expect(doc).toContain("<h1>Flows</h1>");
  expect(doc).not.toMatch(/<script|onerror|javascript:|__TAURI/i);
  // It scrolls (2026-11-17): the page's root scrolls whatever it says, and the frame takes its room in the pane.
  expect(doc).toContain(PAGE_SCROLLS);
  expect(frame.style.getPropertyValue("--tf-room")).toMatch(/^\d+px$/);

  // Without the app's bridge (dev, tests) the sanitized page is the frame's own document, still sandboxed.
  unmount(app!);
  const dev = fake([view({ drawn: drawnAs({ kind: "html" }), current: true })], new TextEncoder().encode(page));
  await draw(dev.ports);
  const local = target.querySelector("iframe")!;
  expect(local.getAttribute("sandbox")).toBe("");
  expect(local.getAttribute("srcdoc")).not.toMatch(/<script|onerror/i);
});

