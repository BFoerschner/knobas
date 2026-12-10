/**
 * **A chain's run over a file, as a viewer holds it** (early review T2, #2843): Settings' *Try it on* and a loose
 * file's viewer each ran the same effect, with its own `ran`, `refused` and `running` and a guard against a late
 * answer. One rune now: call it while the component starts, with `ask`, which reads what the run stands on (the steps,
 * the file) and answers how to run it, or `null` for no chain. Each time what `ask` reads changes, the run is asked
 * anew and a late answer to the one before is dropped. `run` itself is read untracked, so what it reads never asks
 * again.
 */
import { untrack } from "svelte";

import type { PipeFailure, PipeRun } from "../ipc/entity";
import { ipcErrorMessage } from "../ipc";

/** What a run stands at: its answer, why it was refused, whether it runs, and the failed step where one failed. */
export interface PipeRunning {
  readonly ran: PipeRun | null;
  readonly refused: string | null;
  readonly running: boolean;
  readonly failure: PipeFailure | null;
}

export function pipeRun(ask: () => (() => Promise<PipeRun>) | null): PipeRunning {
  let ran = $state.raw<PipeRun | null>(null);
  let refused = $state<string | null>(null);
  let running = $state(false);
  $effect(() => {
    const run = ask();
    ran = null;
    refused = null;
    if (run === null) {
      running = false;
      return;
    }
    let live = true;
    running = true;
    untrack(run).then(
      (answer) => {
        if (!live) return;
        running = false;
        ran = answer;
      },
      (cause: unknown) => {
        if (!live) return;
        running = false;
        refused = ipcErrorMessage(cause);
      },
    );
    return () => {
      live = false;
    };
  });
  return {
    get ran() {
      return ran;
    },
    get refused() {
      return refused;
    },
    get running() {
      return running;
    },
    get failure() {
      return ran !== null && ran.outcome === "failed" ? ran.failure : null;
    },
  };
}
