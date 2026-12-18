<!--
  A span of time as a bar on its scale (#3008), one drawing for a table's `span` cell and *Step by step*'s *Of the run*:
  a 6 px rounded track, and on it the bar in the row's tone, a loop's in a piece a pass. A span that ran at all is at
  least 3 px wide, also at the track's end. A running span is a bar that reaches to now, in its row's tone.
-->
<script module lang="ts">
  /** A bar's place on its scale, in percent of it. */
  export interface SpanPiece {
    left: number;
    width: number;
  }
</script>

<script lang="ts">
  import type { Tone } from "../../ipc/entity";

  let {
    pieces,
    tone = null,
    words = null,
  }: {
    pieces: readonly SpanPiece[];
    /** The row's tone; `null` draws the bar in the quiet ink, as `ok` and `muted` do. */
    tone?: Tone | null;
    /** What the bar says, on hover and to a screen reader; `null` where the row says it beside the bar. */
    words?: string | null;
  } = $props();

  /** Puts a piece at its place through the CSSOM: the CSP refuses an inline `style`. */
  const at =
    ({ left, width }: SpanPiece) =>
    (node: HTMLElement) => {
      node.style.setProperty("--tf-span-left", `${left}%`);
      node.style.setProperty("--tf-span-width", `${width}%`);
    };
</script>

<span class={["tf-span", tone !== null && `tf-span-${tone}`]} role={words === null ? undefined : "img"} aria-label={words ?? undefined} title={words ?? undefined}
  >{#each pieces as piece, p (p)}<i {@attach at(piece)}></i>{/each}</span
>
