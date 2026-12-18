/**
 * How far the files pass is (#3004): the repositories whose files search can find, of those it owes a read, as the pass
 * tells the window at each repository's end (`code:files`).
 *
 * Heard once for the window by the shell, never asked: the launcher opens with no read of its own. So nothing is known
 * before the pass's first word after a start, and then nothing is drawn.
 */
import type { FilesProgress } from "../ipc";

export interface FilesPass {
  /** Repositories read and owed over every source, or `null` while none is owed. */
  readonly going: { done: number; total: number; since: number } | null;
  /** What the pass says at a repository's end. */
  heard(progress: Pick<FilesProgress, "source_id" | "done" | "owed">): void;
  /** The sources that are on: a source removed or switched off owes nothing any more. */
  keep(sourceIds: readonly string[]): void;
}

export function createFilesPass(now: () => number = () => performance.now()): FilesPass {
  let sources = $state.raw<Readonly<Record<string, { done: number; owed: number }>>>({});
  /** When a repository was first owed, of the stretch under way. */
  let since = 0;
  const owed = () => Object.values(sources).reduce((sum, one) => sum + one.owed, 0);
  const going = $derived.by(() => {
    const all = Object.values(sources);
    const left = all.reduce((sum, one) => sum + one.owed, 0);
    const done = all.reduce((sum, one) => sum + one.done, 0);
    return left === 0 ? null : { done, total: done + left, since };
  });
  return {
    get going() {
      return going;
    },
    heard({ source_id, done, owed: left }) {
      if (owed() === 0 && left > 0) since = now();
      sources = { ...sources, [source_id]: { done, owed: left } };
    },
    keep(sourceIds) {
      const kept = Object.entries(sources).filter(([id]) => sourceIds.includes(id));
      if (kept.length < Object.keys(sources).length) sources = Object.fromEntries(kept);
    },
  };
}

/** The window's. */
export const filesPass = createFilesPass();
