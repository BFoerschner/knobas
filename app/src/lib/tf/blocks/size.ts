/**
 * **Typed sizes** (spec #2719, *Blocks*; #2732): an adapter gives a length as numbers, never as a style, and this is
 * the shell's one way of turning those numbers into a length. Each number is clamped to its bounds first, so a size out
 * of bounds draws at the nearest bound, and the result is a grid track, applied through the CSSOM by {@link tracks}
 * (CSP refuses an inline style in markup, `shell/house-rules.test.ts`). A table's columns take their widths here, and a
 * block that arranges others its tracks.
 */
import type { Attachment } from "svelte/attachments";

import type { Size } from "../../ipc/entity";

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

/** The grid tracks of `sizes`, in order: the value of a grid's template. */
export function trackList(sizes: readonly (Size | null | undefined)[]): string {
  return sizes.map(track).join(" ");
}

/**
 * Puts `sizes` on the element as its `--tf-tracks`, which its CSS gives to `grid-template-columns` (a table's rows and
 * header each take it, so every row's columns stand where the header's do).
 */
export function tracks(sizes: readonly (Size | null | undefined)[]): Attachment<HTMLElement> {
  const value = trackList(sizes);
  return (node) => {
    node.style.setProperty("--tf-tracks", value);
  };
}
