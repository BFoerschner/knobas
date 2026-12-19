/**
 * How what a form's field says is cut to its slot (#3032, `TfFieldSaid.svelte`): the value it had gives up its middle
 * first, then its place, then the value the source holds now gives up its middle. Pure: `fits` measures.
 */

/** The fewest characters of the old value worth drawing beside what changed on the source: with room for fewer it goes. */
export const KEPT_LEAST = 8;
/** The fewest of a value that stands alone: its first and its last. */
const KEPT_ENDS = 2;

/** A text drawn with its middle taken out: `head`, a `…`, `tail`. */
export interface Cut {
  head: string;
  middle: string;
  tail: string;
}

/** How a field's two values are drawn: each cut, or whole (`null`), and whether the old one has no room at all. */
export interface Fitted {
  was: Cut | null;
  wasGone: boolean;
  now: Cut | null;
}

/**
 * `text` with its middle taken out, as much of its start and its end kept, and no fewer than `least` characters, as
 * `fits` has room for once drawn around a `…`: two addresses differ at an end more often than between them. `null` where
 * that doesn't fit, or `text` is too short to lose any. For a text that does not fit whole.
 */
export function cutToFit(text: string, fits: (drawn: string) => boolean, least: number = KEPT_LEAST): Cut | null {
  // By character, so none outside the BMP is split.
  const chars = [...text];
  const keeping = (kept: number): Cut => {
    const [from, to] = [Math.ceil(kept / 2), chars.length - Math.floor(kept / 2)];
    return { head: chars.slice(0, from).join(""), middle: chars.slice(from, to).join(""), tail: chars.slice(to).join("") };
  };
  const held = (kept: number) => {
    const { head, tail } = keeping(kept);
    return fits(`${head}…${tail}`);
  };
  let most = chars.length - 1;
  if (most < least || !held(least)) return null;
  while (least < most) {
    const kept = Math.ceil((least + most) / 2);
    if (held(kept)) least = kept;
    else most = kept - 1;
  }
  return keeping(least);
}

/** The old value `was` and the source's `now`, either `null` where it isn't said, as `fits` has room for the two drawn. */
export function fitSaid(was: string | null, now: string | null, fits: (was: string | null, now: string | null) => boolean): Fitted {
  const whole: Fitted = { was: null, wasGone: false, now: null };
  if (fits(was, now)) return whole;
  if (was !== null) {
    const cut = cutToFit(was, (drawn) => fits(drawn, now), now === null ? KEPT_ENDS : KEPT_LEAST);
    if (cut !== null || now === null) return { ...whole, was: cut };
    if (fits(null, now)) return { ...whole, wasGone: true };
  }
  return { was: null, wasGone: was !== null, now: now === null ? null : cutToFit(now, (drawn) => fits(null, drawn), KEPT_ENDS) };
}
