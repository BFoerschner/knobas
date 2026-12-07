/**
 * The boot state machine.
 *
 * Two channels on purpose: **the event makes it instant, the poll makes it
 * correct.** A dropped event, an emit that raced the listener, or a backend
 * that never reached its `emit` all end in the same place — a poll that keeps
 * asking until the answer is `ready` or `failed`.
 */
import { afterEach, beforeEach, expect, test, vi } from "vitest";

vi.mock("../ipc/app", () => ({
  appStatus: vi.fn(),
  frontendReady: vi.fn(async () => undefined),
  retryDatabase: vi.fn(async () => undefined),
  ping: vi.fn(),
}));

/** Registered listeners, so a test can deliver an event the way Tauri would. */
const delivered: Array<(event: { payload: unknown }) => void> = [];
const unlisten = vi.fn();

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (_event: string, handler: (event: { payload: unknown }) => void) => {
    delivered.push(handler);
    return unlisten;
  }),
}));

import { appStatus, type AppStatus, type DbState } from "../ipc/app";
import { createLifecycle } from "./lifecycle.svelte";
import { waitFor } from "./test-wait";

function status(db: DbState, extra: Partial<AppStatus> = {}): AppStatus {
  return {
    db,
    demo: true,
    source_count: 0,
    app_version: "0.1.0",
    secrets_in_memory: false,
    ...extra,
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  delivered.length = 0;
});

afterEach(() => {
  vi.useRealTimers();
});

test("a failed bring-up is surfaced, not swallowed, and stops the poll", async () => {
  vi.mocked(appStatus).mockResolvedValue(status({ state: "failed", message: "port 5432 in use" }));
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

  const life = createLifecycle({ pollMs: 1 });
  await life.start();

  await waitFor(() => expect(life.error, "the failure surfaced").toBe("port 5432 in use"), { timeout: 10_000 });
  expect(life.ready).toBe(false);

  // No timer is left for a next poll, as for `ready` above (#1927).
  expect(vi.getTimerCount(), "the poll goes on after the failure").toBe(0);

  life.stop();
});

/**
 * The bridge is not up the instant the page is: `invoke` rejects until Tauri
 * has injected its internals. That is not a failure to report, it is a reason
 * to ask again.
 */
test("a rejected poll is retried rather than reported as a failed database", async () => {
  vi.mocked(appStatus)
    .mockRejectedValueOnce(new Error("window.__TAURI_INTERNALS__ is undefined"))
    .mockResolvedValue(status({ state: "ready" }));

  const life = createLifecycle({ pollMs: 1 });
  await life.start();

  await waitFor(() => expect(life.ready, "ready after the retried poll").toBe(true), { timeout: 10_000 });
  expect(life.error).toBeNull();

  life.stop();
});

