/**
 * **The reader's pace per source** (spec #2719, #2743, ADR-0067): what the *Live* control's menu chose for a source's
 * page, kept as a setting row keyed by the source (`page_pace`), which a backup carries and the source's page in
 * Settings shows. One store for the window, so the page and Settings say the same.
 *
 * The pace in force on a page is {@link paceInForce}: the view's own where its head names one, else the reader's
 * choice for the source, else the source's default (the descriptor's).
 */
import { SvelteMap } from "svelte/reactivity";

import type { Pace, SourceView } from "../../ipc/entity";
import { pagePace, setPagePace } from "../../ipc/sources";

export interface PacePorts {
  pagePace: (sourceId: string) => Promise<Pace | null>;
  setPagePace: (sourceId: string, pace: Pace | null) => Promise<Pace | null>;
}

const BRIDGE: PacePorts = { pagePace, setPagePace };

/** Each source's chosen pace as read or written: `null` for none chosen. A source not read yet has no entry. */
const chosen = new SvelteMap<string, Pace | null>();
/** The reads under way, by source, so a source is asked once. */
const asking = new Map<string, Promise<unknown>>();

/** The reader's pace for `sourceId`, `null` for none; asked of the backend the first time, `undefined` until it answers. */
export function chosenPace(sourceId: string, ports: PacePorts = BRIDGE): Pace | null | undefined {
  if (!chosen.has(sourceId) && !asking.has(sourceId)) {
    asking.set(
      sourceId,
      ports.pagePace(sourceId).then(
        (pace) => {
          if (!chosen.has(sourceId)) chosen.set(sourceId, pace);
        },
        // Not answered: asked again the next time it is wanted, rather than drawn as unknown for good.
        () => void asking.delete(sourceId),
      ),
    );
  }
  return chosen.get(sourceId);
}

/** Choose `pace` for `sourceId`, `null` for its default: drawn at once, then what the backend stored. */
export async function choosePace(sourceId: string, pace: Pace | null, ports: PacePorts = BRIDGE): Promise<void> {
  chosen.set(sourceId, pace);
  try {
    chosen.set(sourceId, await ports.setPagePace(sourceId, pace));
  } catch {
    // Kept for the window: the next start reads what the backend holds.
  }
}

/** The pace a page head names of its own (#2743), or `null`. */
export function viewPace(view: SourceView | null): Pace | null {
  const head = view?.sections[0]?.blocks[0];
  return head?.type === "page_head" ? (head.pace ?? null) : null;
}

/** The pace in force and whose it is: the view's own, else the reader's, else the source's default. */
export function paceInForce(own: Pace | null, choice: Pace | null | undefined, fallback: Pace): { pace: Pace; whose: "view" | "reader" | "source" } {
  if (own !== null) return { pace: own, whose: "view" };
  if (choice !== null && choice !== undefined) return { pace: choice, whose: "reader" };
  return { pace: fallback, whose: "source" };
}

/** Tests only: forget every choice. */
export function forgetPaces(): void {
  chosen.clear();
  asking.clear();
}
