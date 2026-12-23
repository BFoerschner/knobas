/**
 * **The reader's pace per source** (spec #2719, #2743, ADR-0067): what the *Live* control's menu chose for a source's
 * page, kept as a setting row keyed by the source (`page_pace`), which a backup carries and the source's page in
 * Settings shows. One store for the window, so the page and Settings say the same.
 *
 * The pace in force on a page is {@link paceInForce}: the view's own where its head names one, else the reader's
 * choice for the source, else the source's default (the descriptor's).
 */
import type { Pace, SourceView } from "../../ipc/entity";
import { pagePace, setPagePace } from "../../ipc/sources";
import { pageHead } from "./head";
import { createSourceSetting, type SourceSetting } from "./source-setting.svelte";

export interface PacePorts {
  pagePace: (sourceId: string) => Promise<Pace | null>;
  setPagePace: (sourceId: string, pace: Pace | null) => Promise<Pace | null>;
}

const BRIDGE: PacePorts = { pagePace, setPagePace };

/** Each source's chosen pace as read or written: `null` for none chosen. */
const chosen: SourceSetting<Pace | null> = createSourceSetting();

/** The reader's pace for `sourceId`, `null` for none; asked of the backend the first time, `undefined` until it answers. */
export function chosenPace(sourceId: string, ports: PacePorts = BRIDGE): Pace | null | undefined {
  return chosen.get(sourceId, ports.pagePace);
}

/** Whether `sourceId`'s chosen pace has settled (answered or failed), so a first read knows if `"press"` is in force. */
export function paceReady(sourceId: string, ports: PacePorts = BRIDGE): boolean {
  return chosen.get(sourceId, ports.pagePace) !== undefined || chosen.unanswered(sourceId);
}

/** Choose `pace` for `sourceId`, `null` for its default: drawn at once, then what the backend stored; a failed save rejects. */
export function choosePace(sourceId: string, pace: Pace | null, ports: PacePorts = BRIDGE): Promise<Pace | null> {
  return chosen.choose(sourceId, pace, ports.setPagePace);
}

/** The pace a page head names of its own (#2743), or `null`. */
export function viewPace(view: SourceView | null): Pace | null {
  return pageHead(view)?.pace ?? null;
}

/**
 * The pace in force and whose it is: the reader's explicit `"press"` (*Only when I press R*) always wins over view
 * paces so the page never polls or fires background reads behind a mirror draw; otherwise the view's own, else the
 * reader's, else the source's default.
 */
export function paceInForce(own: Pace | null, choice: Pace | null | undefined, fallback: Pace): { pace: Pace; whose: "view" | "reader" | "source" } {
  if (choice === "press") return { pace: "press", whose: "reader" };
  if (own !== null) return { pace: own, whose: "view" };
  if (choice !== null && choice !== undefined) return { pace: choice, whose: "reader" };
  return { pace: fallback, whose: "source" };
}

/** Tests only: forget every choice. */
export function forgetPaces(): void {
  chosen.forget();
}
