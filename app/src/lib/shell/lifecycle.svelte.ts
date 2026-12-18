/**
 * The boot state machine: what the window knows about the database.
 *
 * **Two channels, deliberately.** The event (`db:state`) makes a transition
 * instant; the poll (`app_status`) makes it correct. An emit that raced the
 * listener, a dropped event, a backend that never reached its `emit` — all
 * three end in the same place, a poll that keeps asking until the answer is
 * `ready` or `failed`. Neither channel alone is both live and reliable.
 */
import { listen } from "@tauri-apps/api/event";

import { EVENTS } from "../ipc";
import {
  appStatus,
  frontendReady,
  retryDatabase,
  type AppStatus,
  type DbState,
} from "../ipc/app";

/** How often to ask, while the answer is still provisional. */
const DEFAULT_POLL_MS = 500;

export interface Lifecycle {
  readonly db: DbState;
  readonly status: AppStatus | null;
  readonly ready: boolean;
  /** The failure message, or `null` — never a code, never a guess. */
  readonly error: string | null;
  start(): Promise<void>;
  stop(): void;
  retry(): Promise<void>;
  /** Back to `starting` with no status, stopped; the module-level one outlives a test. */
  reset(): void;
}

/** Whether there is any point asking again. */
function settled(db: DbState): boolean {
  return db.state === "ready" || db.state === "failed";
}

/**
 * Whether `next` is the step the window already draws, less far on (#3004): `frontend_ready` replays the state it read
 * a moment ago, which can land after a newer event. A count never runs backwards within one start; a *Retry* counts
 * again from another state.
 */
function behind(next: DbState, now: DbState): boolean {
  if (now.state === "migrating" && next.state === "migrating" && now.progress && !next.progress) return true;
  if (next.state !== now.state || (next.state !== "starting" && next.state !== "migrating")) return false;
  const [to, from] = [next.progress, (now as typeof next).progress];
  return to !== undefined && from !== undefined && to.total === from.total && to.done < from.done;
}

export function createLifecycle(options: { pollMs?: number } = {}): Lifecycle {
  const pollMs = options.pollMs ?? DEFAULT_POLL_MS;
  const state = $state<{ db: DbState; status: AppStatus | null }>({
    db: { state: "starting", detail: null },
    status: null,
  });

  let timer: ReturnType<typeof setTimeout> | undefined;
  let unlisten: (() => void) | undefined;
  let stopped = false;
  /** How many events have come, so a poll knows whether one overtook its answer. */
  let heard = 0;

  /**
   * Assign `state.db` only when it says something new. Every payload is a
   * fresh object and Svelte compares proxies by identity, so an unconditional
   * write re-runs every effect that follows `ready` (the five boot seeds in
   * `App.svelte`) on each poll and event (#703).
   */
  function setDb(next: DbState): void {
    if (behind(next, state.db)) return;
    if (JSON.stringify(next) !== JSON.stringify(state.db)) state.db = next;
  }

  async function poll(): Promise<void> {
    if (stopped) return;
    const before = heard;
    try {
      const status = await appStatus();
      state.status = status;
      // An event that came while the poll was out says what is newer: the answer could be from before it, and would
      // take the screen a step back. The next poll asks again.
      if (heard === before) setDb(status.db);
    } catch {
      // Not a failed database: `invoke` rejects until Tauri has injected its
      // internals, and on the very first frames it has not. Reporting that as
      // a failure would flash an error screen on every cold start. The next
      // tick asks again.
    }
    if (!stopped && !settled(state.db)) {
      timer = setTimeout(() => void poll(), pollMs);
    }
  }

  return {
    get db() {
      return state.db;
    },
    get status() {
      return state.status;
    },
    get ready() {
      return state.db.state === "ready";
    },
    get error() {
      return state.db.state === "failed" ? state.db.message : null;
    },

    async start() {
      stopped = false;
      // Listener first, then `frontend_ready` — that ordering is the entire
      // reason the command exists (gotcha 9). Reversed, the replay lands
      // before anything is listening and the boot screen sits on "starting"
      // until its next poll.
      // Arming the live channel is best-effort **in its entirety**, and the
      // `try` deliberately spans both calls rather than each one separately.
      // `listen` is an `invoke` (`plugin:event|listen`) and `frontendReady` is
      // another; either can reject — the bridge not up yet, the event plugin
      // refused, the webview gone. Any of that must degrade to "no live
      // updates", never to "no updates at all", because the poll below is the
      // channel that is allowed to be slow but not the one that is allowed to
      // be missing. Guarding one call and not the other left the same bug in
      // place under a different name, so the scope of this block is the point:
      // a third call added here is covered without anyone remembering to.
      try {
        const off = await listen<DbState>(EVENTS.dbState, (event) => {
          heard += 1;
          setDb(event.payload);
          // `ready` also means the counts are now answerable, and they arrive
          // on `app_status`, not on the event.
          if (event.payload.state === "ready") void poll();
        });
        if (stopped) {
          // Unmounted inside the await. `listen` resolves its teardown
          // asynchronously, so without this the subscription outlives the
          // thing that made it — one leak per mount, for the life of the
          // process.
          off();
          return;
        }
        unlisten = off;
        await frontendReady();
      } catch {
        // Degraded to polling. Nothing to report: the poll is about to say
        // what the database is actually doing.
      }

      if (stopped) return;
      await poll();
    },

    stop() {
      stopped = true;
      clearTimeout(timer);
      unlisten?.();
      unlisten = undefined;
    },

    reset() {
      this.stop();
      state.db = { state: "starting", detail: null };
      state.status = null;
    },

    async retry() {
      stopped = false;
      // The backend has to start the database again. A retry that only
      // re-polled would redraw the same failure for ever, which is a button
      // that lies about what it does.
      await retryDatabase();
      // The backend's bring-up emits while that await is open. Write
      // `starting` only if nothing has moved the state on since: a rewind
      // would flash an earlier stage until the next poll repaired it.
      if (state.db.state === "failed") setDb({ state: "starting", detail: null });
      await poll();
    },
  };
}

/** The one the window uses. Tests build their own with `createLifecycle`. */
export const lifecycle = createLifecycle();
