<!--
  **A typed value said in the shell's own words** (#2982): a state by its tone as the Builds rail's glyph, a text, a
  monospaced id, a key and its second line, a number in figures, an instant as a run's time (to the second where its
  column's `grain` says `second`, #2976, fitted to the column's declared width with the full stamp on hover, #2936), a length as a run's, a running one counting on each second from `since`
  (`runClock`), or to the millisecond in *Step by step*'s words (#2972, #3014), a size as an artifact's. An instant is said
  in the zone the view names (#3002). A table's cell draws it (`TfBlockTable.svelte`), save a text, a monospaced id and a
  key, which the table draws itself to mark what the reader's words match (#2974); a call tree's row draws its state and
  quiet values by it (`TfCallTree.svelte`), so the two say a value alike. The snippet alone, no component: a
  table draws thousands.
-->
<script module lang="ts">
  import type { Tone, ViewValue } from "../../ipc/entity";
  import { elapsedSeconds, runClock } from "../builds/run-clock.svelte";
  import { sizeText } from "../builds/run-reads";
  import TfRunGlyph from "../builds/TfRunGlyph.svelte";
  import { thousands } from "../counted";
  import { stateWord } from "../state-word";
  import { instantLabel, runLengthLabel } from "../../time/format";
  import type { ViewZone } from "../../time/zone";
  import { lengthWords } from "./step-by-step";
  import type { GlyphTone } from "../builds/builds";

  /** A state's tone as the Builds glyph draws it: in motion is the running dot. */
  export const glyphOf = (tone: Tone): GlyphTone => (tone === "info" ? "run" : tone);

  /** Loudness order for comparing a state's own tone with what stands `below` it (#3041). */
  const LOUDNESS: Readonly<Record<Tone, number>> = { muted: 0, ok: 1, info: 2, warn: 3, err: 4 };

  /** The values {@link plainValue} says: every one but a chip, a span and steps, which their block draws itself. */
  export type PlainValue = Extract<ViewValue, { type: "state" | "text" | "mono" | "key" | "number" | "instant" | "duration" | "length" | "size" }>;

  const PLAIN: ReadonlySet<ViewValue["type"]> = new Set(["state", "text", "mono", "key", "number", "instant", "duration", "length", "size"]);

  /** Whether {@link plainValue} says `value`. */
  export const isPlain = (value: ViewValue): value is PlainValue => PLAIN.has(value.type);

  export { plainValue };
</script>

<!-- `grain`: an instant's, as its column says it (`second`: to the second); `null` for the minute.
     `widthPx`: a table column's capped width (`maxPx`, #2936); `null` where unbounded.
     `zone`: the zone the view says its times in, `null` for the reader's clock. -->
{#snippet plainValue(value: PlainValue, grain: string | null, widthPx: number | null = null, zone: ViewZone = null)}
  {#if value.type === "state"}
    {@const base = stateWord(value.word)}
    {@const label = value.below !== undefined ? (base !== "" ? `${base}, ${value.below.word}` : value.below.word) : base}
    {@const below = value.below !== undefined && LOUDNESS[value.below.tone] > LOUDNESS[value.tone]}
    <TfRunGlyph tone={glyphOf(value.tone)} {below} word={label} title={label} />
  {:else if value.type === "text"}
    <span class="tf-cut">{value.text}</span>
  {:else if value.type === "mono"}
    <span class="tf-cut tf-vt-mono">{value.text}</span>
  {:else if value.type === "key"}
    <span class="tf-vt-key"
      ><span class="tf-cut tf-vt-mono">{value.key}</span>{#if value.second !== null}<span class="tf-cut tf-vt-second">{value.second}</span>{/if}</span
    >
  {:else if value.type === "number"}
    {thousands(value.number)}
  {:else if value.type === "instant"}
    <!-- Fitted to the column's declared width (#2936), to the second where its column says so (#2976), with the full stamp on hover. -->
    {@const shown = instantLabel(value.at, new Date(), widthPx, grain === "second", zone)}
    <time datetime={value.at} title={shown.title || undefined}>{shown.label}</time>
  {:else if value.type === "duration"}
    {#if value.since !== null && value.since !== undefined}
      <span class="tf-vt-running">{runLengthLabel(elapsedSeconds(value.since, runClock.now))}</span>
    {:else}
      {runLengthLabel(value.seconds)}
    {/if}
  {:else if value.type === "length"}
    {#if value.since !== undefined}
      <span class="tf-vt-running">{lengthWords(Math.max(value.ms, runClock.now - Date.parse(value.since)), true)}</span>
    {:else}
      {lengthWords(value.ms)}
    {/if}
  {:else if value.type === "size"}
    {sizeText(value.bytes)}
  {/if}
{/snippet}
