/**
 * How far the files pass is (#3004): the repositories whose files search can find, of those it owes a read, as the pass
 * tells the window at each repository's end (`code:files`).
 *
 * Heard once for the window by the shell, never asked: the launcher opens with no read of its own. So nothing is known
 * before the pass's first word after a start, and then nothing is drawn.
 */
import type { FilesProgress } from "../ipc";

/** How far the pass is: the repositories read and those with them still owed, and since when some are. */
export interface FilesGoing {
  done: number;
  total: number;
  since: number;
}

export interface FilesPass {
  /** How far the pass is over `sources`, every source where none is named; `null` while they owe nothing. */
  going(sources?: readonly string[]): FilesGoing | null;
  /** What the pass says at a repository's end. */
  heard(progress: Pick<FilesProgress, "source_id" | "done" | "owed">): void;
  /**
   * A run of the source ended, after which its pass goes. The pass says nothing where it owes nothing, so a source whose
   * last owed repository was withdrawn never says so: two ends with no word between them say it.
   */
  ended(sourceId: string): void;
  /** The sources that are on: a source removed or paused owes nothing any more. */
  keep(sourceIds: readonly string[]): void;
}

export function createFilesPass(now: () => number = () => performance.now()): FilesPass {
  let sources = $state.raw<Readonly<Record<string, { done: number; owed: number }>>>({});
  /** When a repository was first owed, of the stretch under way. */
  let since = 0;
  /** The runs of a source that ended since its pass last spoke. */
  const quiet = new Map<string, number>();

  function keep(kept: (sourceId: string) => boolean) {
    const left = Object.entries(sources).filter(([id]) => kept(id));
    if (left.length < Object.keys(sources).length) sources = Object.fromEntries(left);
  }
  function going(named: readonly string[] = []): FilesGoing | null {
    let done = 0;
    let owed = 0;
    for (const [id, one] of Object.entries(sources)) {
      if (named.length > 0 && !named.includes(id)) continue;
      done += one.done;
      owed += one.owed;
    }
    return owed === 0 ? null : { done, total: done + owed, since };
  }
  return {
    going,
    heard({ source_id, done, owed }) {
      quiet.delete(source_id);
      if (going() === null) since = now();
      sources = { ...sources, [source_id]: { done, owed } };
    },
    ended(sourceId) {
      const runs = (quiet.get(sourceId) ?? 0) + 1;
      quiet.set(sourceId, runs);
      if (runs >= 2) keep((id) => id !== sourceId);
    },
    keep: (sourceIds) => keep((id) => sourceIds.includes(id)),
  };
}

/** The window's. */
export const filesPass = createFilesPass();
