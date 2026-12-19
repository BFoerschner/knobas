/**
 * The syncs under way, read once for the whole window (#3004): the status bar's bar, the source's row in an adapter page's
 * rail, that page during its first sync, and the source's settings page all draw from here.
 *
 * `sync:state` says a run started and ended, which the shell hands on ({@link SyncRuns.heard}); what a run counts comes on
 * the channel `watch_sync` attaches (#1384), joined once per run and let go at its end. Events never carry a count.
 */
import { Channel } from "@tauri-apps/api/core";

import { watchSync, type SourceSyncStatus, type SyncProgress } from "../ipc/sources";
import { walkAfter, walkMax, type Walk } from "../sources/walk";
import { runProgressWords } from "./settings/settings";

/** Joins the run in flight of a source: `onmessage` hears it until `stop` aborts. Its id, or `null` where none runs. */
export type JoinRun = (sourceId: string, onmessage: (message: SyncProgress) => void, stop: AbortSignal) => Promise<number | null>;

/** One source's sync under way. */
export interface SyncRun {
  readonly source: string;
  /** Its `sync_run.id`; `null` until one is known. */
  readonly run: number | null;
  /** The source has never finished a run, a failed one included: known to be long, so its bar draws at once. */
  readonly first: boolean;
  /** When the window heard it start (`performance.now()`). */
  readonly since: number;
  /** Its latest count, clock and walk; `null` before its first message. */
  readonly said: { items: number; elapsedMs: number; walk: Walk | null } | null;
}

export interface SyncRuns {
  /** The source's sync under way, or `undefined`. */
  of(sourceId: string): SyncRun | undefined;
  /** A source's run started or ended, as `sync:state` or the first listing says. */
  heard(row: Pick<SourceSyncStatus, "source_id" | "running" | "run_id" | "last_finished_at">): void;
  /** Lets every run go. */
  forget(): void;
}

/** The bridge's join. The channel is dropped on `stop`: Tauri keeps a channel's callback for as long as the window lives. */
const bridgeJoin: JoinRun = (sourceId, onmessage, stop) => {
  const channel = new Channel<SyncProgress>();
  channel.onmessage = onmessage;
  stop.addEventListener("abort", () => (channel.onmessage = () => {}), { once: true });
  return watchSync(sourceId, channel);
};

export function createSyncRuns(join: JoinRun = bridgeJoin, now: () => number = () => performance.now()): SyncRuns {
  let runs = $state.raw<Readonly<Record<string, SyncRun>>>({});
  /** The channel of each run held. */
  const channels = new Map<string, AbortController>();

  function drop(sourceId: string) {
    channels.get(sourceId)?.abort();
    channels.delete(sourceId);
    const { [sourceId]: _ended, ...rest } = runs;
    runs = rest;
  }

  function start(source: string, run: number | null, first: boolean) {
    channels.get(source)?.abort();
    const stop = new AbortController();
    channels.set(source, stop);
    runs = { ...runs, [source]: { source, run, first, since: now(), said: null } };
    const hear = (message: SyncProgress) => {
      const held = runs[source];
      if (stop.signal.aborted || held === undefined) return;
      if (message.phase === "finished" || message.phase === "failed") return drop(source);
      runs = { ...runs, [source]: { ...held, said: { items: message.items, elapsedMs: message.elapsed_ms, walk: walkAfter(held.said?.walk ?? null, message) } } };
    };
    // Nothing to join: the run ended before the ask. One it could not join is drawn all the same, as one with no count:
    // `sync:state` still says when it ends.
    void join(source, hear, stop.signal).then((joined) => {
      if (joined === null && !stop.signal.aborted) drop(source);
    }, () => {});
  }

  return {
    of: (sourceId) => runs[sourceId],
    heard(row) {
      const held = runs[row.source_id];
      if (row.running) {
        if (held !== undefined && (row.run_id === null || row.run_id === held.run)) return;
        start(row.source_id, row.run_id, row.last_finished_at === null);
        return;
      }
      // An older run's end says nothing of the one under way (#304).
      if (held === undefined || (row.run_id !== null && held.run !== null && row.run_id < held.run)) return;
      drop(row.source_id);
    },
    forget() {
      for (const source of Object.keys(runs)) drop(source);
    },
  };
}

/** The window's. */
export const syncRuns = createSyncRuns();

/** How far `runs` are together, for the one bar of them all: the sum of their walks, with no total while one has none. */
export function walkOfAll(runs: readonly SyncRun[]): { done: number | null; total: number | null } {
  let done = 0;
  let total = 0;
  for (const { said } of runs) {
    const of = walkMax(said?.walk ?? null);
    if (of === undefined) return { done: null, total: null };
    done += Math.min(said!.walk!.walked, of);
    total += of;
  }
  return runs.length === 0 ? { done: null, total: null } : { done, total };
}

/** A run's line, *120 of 300 repositories · 1,240 items · 1m 23s*; `null` before it says anything. */
export function runWords(run: SyncRun): string | null {
  return run.said === null ? null : runProgressWords(run.said.items, run.said.elapsedMs, run.said.walk);
}
