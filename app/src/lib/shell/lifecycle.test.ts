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


/** Deliver `db` the way an event does. */
const say = (db: DbState) => delivered.at(-1)!({ payload: db });
const migrating = (done: number, total = 7): DbState => ({ state: "migrating", progress: { done, total }, name: "init" });

test("a poll an event overtook does not take the count back", async () => {
  let answer!: (status: AppStatus) => void;
  vi.mocked(appStatus).mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
  vi.mocked(appStatus).mockResolvedValue(status({ state: "ready" }));
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

  const life = createLifecycle({ pollMs: 500 });
  const started = life.start();
  await waitFor(() => expect(appStatus).toHaveBeenCalledTimes(1), { timeout: 10_000 });
  say(migrating(6));
  say({ state: "starting", detail: "closing any timer left running" });
  answer(status(migrating(3)));
  await started;
  expect(life.db, "the answer is from before the events").toEqual({ state: "starting", detail: "closing any timer left running" });
  expect(life.status?.app_version, "what else it says still counts").toBe("0.1.0");

  await vi.advanceTimersByTimeAsync(500);
  expect(life.ready, "and the next poll is heard").toBe(true);
  life.stop();
});

test("a replayed state behind the one drawn is not drawn; a retry counts again", async () => {
  vi.mocked(appStatus).mockRejectedValue(new Error("not yet"));
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const life = createLifecycle({ pollMs: 500 });
  await life.start();

  say(migrating(4));
  say(migrating(3));
  expect(life.db).toEqual(migrating(4));
  say({ state: "migrating" });
  expect(life.db).toEqual(migrating(4));
  say(migrating(5));
  expect(life.db).toEqual(migrating(5));

  say({ state: "failed", message: "while executing migration 115" });
  expect(life.error).toBe("while executing migration 115");
  say({ state: "migrating" });
  say(migrating(0, 2));
  expect(life.db).toEqual(migrating(0, 2));
  life.stop();
});
