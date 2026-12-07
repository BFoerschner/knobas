// The answer cache (the instant-open pass, 2026-11-12): what it keeps, what drops it, and that a kept answer is the
// answer the backend gave.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { cacheEvents, disableAnswerCache, enableAnswerCache } from "./answer-cache";
import { invoke } from "./invoke";

type Bridge = { invoke: (cmd: string, args?: unknown) => Promise<unknown> };
let calls: { cmd: string; args: unknown }[];
let answers: Record<string, () => unknown>;
let bridge: Bridge;

/** A read as the app makes it: through `ipc/invoke.ts`, never the bridge itself. */
function ask(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
  return invoke(cmd, args);
}

/**
 * Install `window.__TAURI_INTERNALS__` the way Tauri 2.11's `scripts/core.js` does: `invoke` by `defineProperty` with
 * `value` only, so it can't be assigned. v3.2.9-ux7's cache assigned to it, which threw in the packaged app and left
 * the window on *Starting the local database*. The read-only `invoke` hands each call to `bridge`, which a test swaps.
 */
function installBridge(): void {
  const internals = {};
  Object.defineProperty(internals, "invoke", { value: (cmd: string, args?: unknown) => bridge.invoke(cmd, args) });
  Object.defineProperty(window, "__TAURI_INTERNALS__", { value: internals, configurable: true });
}

beforeEach(() => {
  calls = [];
  answers = {
    list_entities: () => ({ rows: [{ id: "a" }, { id: "b" }] }),
    docs_outline: () => ({ spaces: [{ key: "ENG", pages: [] }] }),
    monitor_roster: () => [{ id: "m1" }],
    list_sources: () => [
      { id: "kuma", roles: [{ role: "monitoring" }] },
      { id: "conf", roles: [{ role: "wiki" }] },
    ],
  };
  bridge = {
    invoke: vi.fn(async (cmd: string, args?: unknown) => {
      calls.push({ cmd, args });
      return answers[cmd]?.() ?? null;
    }),
  };
  installBridge();
  enableAnswerCache();
});

afterEach(() => {
  disableAnswerCache();
  delete (window as unknown as { __TAURI_INTERNALS__?: Bridge }).__TAURI_INTERNALS__;
});

const asked = (cmd: string) => calls.filter((c) => c.cmd === cmd).length;

describe("the answer cache", () => {
  it("answers a read again from memory, with an answer the caller may change", async () => {
    const first = (await ask("list_entities", { filter: { kinds: ["pr"] } })) as { rows: unknown[] };
    first.rows.reverse();
    first.rows.push({ id: "mine" });
    const second = await ask("list_entities", { filter: { kinds: ["pr"] } });
    expect(asked("list_entities")).toBe(1);
    expect(second).toEqual({ rows: [{ id: "a" }, { id: "b" }] });
    // Other arguments are another read.
    await ask("list_entities", { filter: { kinds: ["ticket"] } });
    expect(asked("list_entities")).toBe(2);
  });

  it("drops every answer on a write, and none on a quiet command", async () => {
    await ask("docs_outline");
    await ask("sync_status");
    await ask("record_capture_context", { context: null });
    await ask("plugin:event|listen", { event: "x" });
    await ask("docs_outline");
    expect(asked("docs_outline")).toBe(1);
    await ask("submit_write", { write: {} });
    await ask("docs_outline");
    expect(asked("docs_outline")).toBe(2);
  });

  it("keeps no read answered while a promotion that made its context was out", async () => {
    let answer = (_: unknown) => {};
    bridge.invoke = vi.fn((cmd: string, args?: unknown) => {
      calls.push({ cmd, args });
      if (cmd === "promote_context") return new Promise((resolve) => (answer = resolve));
      return Promise.resolve(answers[cmd]?.() ?? null);
    });
    const promoting = ask("promote_context", { entityId: "jira:E" });
    await ask("job_reach", { entityId: "jira:E" });
    answer({ id: "ctx:3", kind: "epic", anchor_id: "jira:E", created_at: new Date().toISOString() });
    await promoting;
    await ask("job_reach", { entityId: "jira:E" });
    expect(asked("job_reach")).toBe(2);
  });

  it("keeps no answer that was on its way when the mirror moved", async () => {
    let release: (value: unknown) => void = () => {};
    bridge.invoke = vi.fn((cmd: string, args?: unknown) => {
      calls.push({ cmd, args });
      return cmd === "docs_outline" && asked("docs_outline") === 1 ? new Promise((resolve) => (release = resolve)) : Promise.resolve(answers[cmd]?.() ?? null);
    });
    disableAnswerCache();
    enableAnswerCache();
    const pending = ask("docs_outline");
    cacheEvents.moved();
    release({ spaces: "old" });
    expect(await pending).toEqual({ spaces: "old" });
    expect(await ask("docs_outline")).toEqual({ spaces: [{ key: "ENG", pages: [] }] });
    expect(asked("docs_outline")).toBe(2);
  });
});
