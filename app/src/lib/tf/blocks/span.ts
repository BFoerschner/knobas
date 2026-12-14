/**
 * A table's span column (spec #2939, #2941): each row's span drawn as a bar on one scale, from the earliest `from` to the
 * latest `to` among the table's rows, a running span (no `to`) reaching to now. The adapter hands no scale. A loop's
 * passes are drawn as pieces within the bar, each where it ran.
 *
 * Every place and length is a percentage of the scale, so the cell draws it as `left` and `width` whatever its width.
 */

/** What of a span cell the scale reads: its instants, RFC 3339. */
export interface SpanTimes {
  from: string;
  to: string | null;
  pieces?: { from: string; to: string }[];
}

/** The instants, in milliseconds, the column's bars are drawn between. */
export interface SpanScale {
  from: number;
  to: number;
}

/** A bar on the scale, in percent of it: where it starts and how long it is, whether it still runs, and its pieces. */
export interface SpanBar {
  left: number;
  width: number;
  running: boolean;
  pieces: { left: number; width: number }[];
}

const read = (at: string): number | null => {
  const ms = Date.parse(at);
  return Number.isNaN(ms) ? null : ms;
};

/**
 * The scale of a column holding `spans` at `now` (ms): the earliest start to the latest end, a running span ending now.
 * `null` where no span can be read.
 */
export function spanScale(spans: readonly SpanTimes[], now: number): SpanScale | null {
  let from = Infinity;
  let to = -Infinity;
  for (const span of spans) {
    const start = read(span.from);
    if (start === null) continue;
    const end = span.to === null ? now : (read(span.to) ?? start);
    from = Math.min(from, start);
    to = Math.max(to, end, start);
  }
  return from === Infinity ? null : { from, to };
}

/** `span`'s bar on `scale` at `now` (ms): a running one reaches to now. Clamped to the scale. */
export function spanBar(span: SpanTimes, scale: SpanScale, now: number): SpanBar {
  const length = scale.to - scale.from;
  const place = (ms: number) => (length <= 0 ? 0 : (100 * (Math.min(scale.to, Math.max(scale.from, ms)) - scale.from)) / length);
  const part = (from: number, to: number) => {
    const left = place(from);
    return { left, width: Math.max(0, place(to) - left) };
  };
  const start = read(span.from) ?? scale.from;
  const end = span.to === null ? now : (read(span.to) ?? start);
  const pieces = (span.pieces ?? []).flatMap((piece) => {
    const from = read(piece.from);
    const to = read(piece.to);
    return from === null || to === null ? [] : [part(from, to)];
  });
  return { ...part(start, end), running: span.to === null, pieces };
}
