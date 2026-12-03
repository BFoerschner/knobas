/**
 * The reader's keep times (#2752, #2753, ADR-0068): the six choices and how
 * they are worded, shared by the source's page in Settings and the adapter
 * page's *Keep finished…* dialog.
 */
import type { Keep } from "../ipc/sources";

/** The six, shortest first. */
export const KEEPS: readonly Keep[] = ["none", "1d", "7d", "30d", "90d", "forever"];

const WORDS: Record<Keep, string> = {
  none: "Do not keep",
  "1d": "1 day",
  "7d": "7 days",
  "30d": "30 days",
  "90d": "90 days",
  forever: "Forever",
};

/** A keep time in words: *Do not keep*, *7 days*, *Forever*. */
export function keepWords(keep: Keep): string {
  return WORDS[keep];
}

/** A choice as its option says it, the adapter's suggestion marked: *1 day (suggested)*. */
export function keepChoice(keep: Keep, suggested: Keep): string {
  return keep === suggested ? `${WORDS[keep]} (suggested)` : WORDS[keep];
}

/** What a choice saves: the suggestion is stored as none, so the source follows the adapter. */
export function keepToSave(keep: Keep, suggested: Keep): Keep | null {
  return keep === suggested ? null : keep;
}

/** What a shorter and a longer keep time do, said once under the choices. */
export const KEEP_NOTE =
  "A shorter time takes effect at the next sync. A longer one brings nothing back by itself: what has left the mirror returns only when the source hands it again.";
