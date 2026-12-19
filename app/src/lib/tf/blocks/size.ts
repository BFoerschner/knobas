/**
 * **Typed sizes** (spec #2719, *Blocks*; #2732): an adapter gives a length as numbers, never as a style, and this is
 * the shell's one way of turning those numbers into a length. Each number is clamped to its bounds first, so a size out
 * of bounds draws at the nearest bound, and the result is a grid track, applied through the CSSOM by {@link tableTracks}
 * (CSP refuses an inline style in markup, `shell/house-rules.test.ts`). A table's columns take their widths here, and a
 * block that arranges others its tracks ({@link arranged}), which stack into one column on a narrow window.
 *
 * A wrap width means the same everywhere: a least the track keeps, and a share of the room left. An arrangement does not
 * wrap one column at a time; the whole of it stacks below the shell's width ({@link NARROW}), as the shell's sidebars do.
 */
import type { Attachment } from "svelte/attachments";

import type { Size, ViewBlock } from "../../ipc/entity";

/** The least and most pixels a length may take: a hair of a column, and a wide screen's width. */
export const PX_BOUNDS = [0, 3840] as const;
/** The least and most a fraction may weigh. */
export const FR_BOUNDS = [1, 100] as const;

const clamp = (n: number, [least, most]: readonly [number, number]) => Math.min(most, Math.max(least, Number.isFinite(n) ? Math.round(n) : least));
const px = (n: number) => `${clamp(n, PX_BOUNDS)}px`;

/** One size as a grid track; `null` (no size given) is one fraction of the room the fixed lengths leave. */
export function track(size: Size | null | undefined): string {
  if (size === null || size === undefined) return "minmax(0, 1fr)";
  switch (size.type) {
    case "pixels":
      return px(size.px);
    case "fraction":
      return `minmax(0, ${clamp(size.fr, FR_BOUNDS)}fr)`;
    case "between": {
      const least = clamp(size.least, PX_BOUNDS);
      return `minmax(${least}px, ${size.most === null ? "1fr" : `${Math.max(least, clamp(size.most, PX_BOUNDS))}px`})`;
    }
    case "wrap":
      return `minmax(${px(size.px)}, 1fr)`;
  }
}

/**
 * The widest a track of `size` can grow, in pixels (#2936): a fixed `pixels` length, or a `between`'s `most` where it
 * sets one (never below `least`, matching {@link track}). `null` for a track that grows freely (`fraction`, `wrap`, an
 * open `between`, or none).
 */
export function maxPx(size: Size | null | undefined): number | null {
  if (size === null || size === undefined) return null;
  switch (size.type) {
    case "pixels":
      return clamp(size.px, PX_BOUNDS);
    case "between":
      return size.most === null ? null : Math.max(clamp(size.least, PX_BOUNDS), clamp(size.most, PX_BOUNDS));
    case "fraction":
    case "wrap":
      return null;
  }
}

/** The least width the shell leaves a column that states none, a `fraction` or one with no width (#3015). */
export const COLUMN_LEAST = 96;

/**
 * The least a column of `size` reads at, in pixels (#3015): a `pixels` column its length, a `between` its `least`, a
 * `wrap` its width, and {@link COLUMN_LEAST} for one that states none. What a row's actions leave the other columns.
 */
export function leastPx(size: Size | null | undefined): number {
  switch (size?.type) {
    case "pixels":
    case "wrap":
      return clamp(size.px, PX_BOUNDS);
    case "between":
      return clamp(size.least, PX_BOUNDS);
    default:
      return COLUMN_LEAST;
  }
}

/**
 * One size as a track of a table (#2900): {@link track}, but a column that states no least keeps {@link COLUMN_LEAST}, so
 * a narrow table cuts its last columns where they would else shrink to nothing and stand under their neighbour's header.
 */
export function tableTrack(size: Size | null | undefined): string {
  if (size === null || size === undefined) return `minmax(${COLUMN_LEAST}px, 1fr)`;
  return size.type === "fraction" ? `minmax(${COLUMN_LEAST}px, ${clamp(size.fr, FR_BOUNDS)}fr)` : track(size);
}

/** The grid tracks of `sizes`, in order: the value of a grid's template. */
export function trackList(sizes: readonly (Size | null | undefined)[]): string {
  return sizes.map(track).join(" ");
}

/**
 * Puts a table's tracks on the element (#2900), which its header and every row take, so a column stands under its
 * header: the adapter's columns, `sizes`, as `--tf-tracks`, and the row's as `--tf-row-tracks`, where those columns
 * share what the shell's own leave them. `start` and `end` are the widths of the shell's columns before and after, in
 * pixels. The shell's never give way, so what doesn't fit is cut off the adapter's last columns.
 */
export function tableTracks(sizes: readonly (Size | null | undefined)[], start: readonly number[], end: readonly number[]): Attachment<HTMLElement> {
  const columns = sizes.map(tableTrack).join(" ");
  const row = [...start.map(px), "minmax(0, 1fr)", ...end.map(px)].join(" ");
  return (node) => {
    node.style.setProperty("--tf-tracks", columns);
    node.style.setProperty("--tf-row-tracks", row);
  };
}

/** The window under which every arrangement stacks in reading order: the width under which the shell's sidebars stack. */
export const NARROW = "(max-width: 900px)";

/** A side panel's track where the adapter gives none: the room of the shell's own narrow sidebars. */
export const PANEL: Size = { type: "between", least: 200, most: 280 };

/** The gap between a side panel and its main block (`.tf-bside`, `blocks.css`). */
export const SIDE_GAP = 18;

/**
 * The least width (px) a side panel's main block keeps beside the panel (#2914): below this, the panel stacks above the
 * main block in reading order instead of crowding what the reader works in.
 */
export const SIDE_MAIN_MIN = 500;

/**
 * The narrowest box (px) in which a `side_panel` with panel track `width` leaves its main block at least `mainMin` px
 * beside the panel (#2914).
 */
export function sidePanelMinWidth(width: Size | null | undefined, mainMin = SIDE_MAIN_MIN): number {
  const size = width ?? PANEL;
  switch (size.type) {
    case "pixels":
      return clamp(size.px, PX_BOUNDS) + SIDE_GAP + mainMin;
    case "fraction":
      return (clamp(size.fr, FR_BOUNDS) + 1) * mainMin + SIDE_GAP;
    case "between": {
      const least = clamp(size.least, PX_BOUNDS);
      if (size.most === null) return Math.max(least, mainMin) + SIDE_GAP + mainMin;
      return Math.max(least, clamp(size.most, PX_BOUNDS)) + SIDE_GAP + mainMin;
    }
    case "wrap":
      return Math.max(clamp(size.px, PX_BOUNDS), mainMin) + SIDE_GAP + mainMin;
  }
}

/** An arrangement's tracks: `sizes` in order on a wide window, one column on a narrow one. */
export function arrangedTracks(sizes: readonly (Size | null | undefined)[], narrow: boolean): string {
  return narrow ? track(null) : trackList(sizes);
}

/**
 * Puts an arrangement's tracks on the element as its `--tf-tracks` ({@link arrangedTracks}), and again whenever the
 * window crosses {@link NARROW}: columns and a side panel stack in reading order on a narrow window.
 */
export function arranged(sizes: readonly (Size | null | undefined)[]): Attachment<HTMLElement> {
  return (node) => {
    const query = typeof window.matchMedia === "function" ? window.matchMedia(NARROW) : null;
    const set = (narrow: boolean) => node.style.setProperty("--tf-tracks", arrangedTracks(sizes, narrow));
    set(query?.matches ?? false);
    // A stand-in query with no events (a test's) answers once.
    if (query === null || typeof query.addEventListener !== "function") return;
    const changed = (event: MediaQueryListEvent) => set(event.matches);
    query.addEventListener("change", changed);
    return () => query.removeEventListener("change", changed);
  };
}

/**
 * Puts a `side_panel`'s tracks on the element as its `--tf-tracks`, stacking it (`.tf-bside-stacked`) whenever the
 * window matches {@link NARROW} or the element's own box is narrower than {@link sidePanelMinWidth} (#2914).
 */
export function sidePanel(width: Size | null | undefined): Attachment<HTMLElement> {
  const sizes: readonly (Size | null | undefined)[] = [width ?? PANEL, null];
  const minWidth = sidePanelMinWidth(width);
  return (node) => {
    const query = typeof window.matchMedia === "function" ? window.matchMedia(NARROW) : null;
    let narrow = query?.matches ?? false;
    let measured = node.clientWidth;
    const apply = () => {
      const stacked = narrow || (measured > 0 && measured < minWidth);
      node.style.setProperty("--tf-tracks", arrangedTracks(sizes, stacked));
      node.classList.toggle("tf-bside-stacked", stacked);
    };
    apply();
    const cleanups: (() => void)[] = [];
    if (query !== null && typeof query.addEventListener === "function") {
      const changed = (event: MediaQueryListEvent) => {
        narrow = event.matches;
        apply();
      };
      query.addEventListener("change", changed);
      cleanups.push(() => query.removeEventListener("change", changed));
    }
    if (typeof ResizeObserver === "function") {
      const observer = new ResizeObserver((entries) => {
        const next = entries[0]?.contentBoxSize?.[0]?.inlineSize ?? node.clientWidth;
        if (next === measured) return;
        measured = next;
        apply();
      });
      observer.observe(node);
      cleanups.push(() => observer.disconnect());
    }
    return () => {
      for (const stop of cleanups) stop();
    };
  };
}

/**
 * A `side_panel` whose main block is a form and whose panel holds a table (directly or inside a `panel` block), folded
 * beneath the form under a collapsible bar (#3003) as the Orchestra Landscape mockup draws version history.
 */
export interface FoldedSidePanel {
  label: string;
  count: number;
  block: ViewBlock;
  /** Whether an outer `panel` wrapper was unwrapped so its heading sits on the `<summary>` alone. */
  unwrapped: boolean;
}

/**
 * Decides whether a `side_panel` folds its `panel` beneath `main` instead of splitting into two columns (#3003): `null`
 * for any side panel other than a table paired with a form.
 */
export function foldedSidePanel(panel: ViewBlock, main: ViewBlock): FoldedSidePanel | null {
  if (main.type !== "form") return null;
  if (panel.type === "table") {
    return { label: "History", count: panel.total ?? panel.rows.length, block: panel, unwrapped: false };
  }
  if (panel.type === "panel" && panel.block.type === "table") {
    return { label: panel.heading, count: panel.block.total ?? panel.block.rows.length, block: panel.block, unwrapped: true };
  }
  return null;
}
