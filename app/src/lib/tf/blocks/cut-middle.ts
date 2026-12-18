/** The fewest characters of a value worth drawing around its `…`: with room for fewer it is left to its title. */
export const KEPT_LEAST = 8;

/** A text drawn with its middle taken out: `head`, a `…`, `tail`. */
export interface Cut {
  head: string;
  middle: string;
  tail: string;
}

/**
 * `text` with its middle taken out (#3032), as much of its start and its end kept as `fits` has room for once drawn around
 * a `…`: two addresses differ at an end more often than between them. `null` where not even {@link KEPT_LEAST} characters
 * fit, or `text` is too short to lose any. For a text that does not fit whole.
 */
export function cutMiddle(text: string, fits: (drawn: string) => boolean): Cut | null {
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
  let [least, most] = [KEPT_LEAST, chars.length - 1];
  if (most < least || !held(least)) return null;
  while (least < most) {
    const kept = Math.ceil((least + most) / 2);
    if (held(kept)) least = kept;
    else most = kept - 1;
  }
  return keeping(least);
}
