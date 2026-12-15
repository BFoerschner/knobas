<!--
  The steps bar (#1003, R-9.10; shared since #2791): one segment per step, placed in percent of the bar, toned by its
  state, its tip on hover. The bar measures its width and each name, so a short step is still as wide as its name where
  the bar has room for every name, and a name is whole or ends in an ellipsis, never cut mid-letter (`fitSteps`).

  The Builds run page draws it under its header; the *Steps* block draws it too. What a press on a segment does is the
  caller's (`link`): a segment it gives no link draws no press. A loop's passes (#2865) are ticks in a strip along the
  foot of its one segment, each pressed over its whole height (`passHref`); Builds draws none. A loop's ticks are one stop
  of `Tab`, the last pass' until the reader walks them with `←` `→` `Home` `End`. With no segments, the bar keeps its room
  as a quiet outline, saying `empty` once there is something to say. A bar drawn from a part of a longer whole says which
  (`part`, #2861) in a quiet line at its start, beside its segments, so it takes no height.

  **The open step** (#2976): where the caller says which segments are open (`current`, a *Steps* block's), a 2 px line in
  the ink stands under each, in room the bar keeps under its segments from its first frame, and the segment's link and
  an open pass's tick say `aria-current="step"`. Builds' bar marks none and keeps no such room.
-->
<script lang="ts" generics="T extends BarSegment">
  import { fitLabel } from "./time/day-view";
  import { fonts } from "./fonts.svelte";
  import { fitSteps, isCommand, type BarPass, type BarSegment } from "./steps-bar";

  let {
    segments,
    link,
    empty,
    held = false,
    part = null,
    passHref = () => null,
    current = null,
  }: {
    /** The steps in order, placed in percent of the bar; the bar fits them to its width. */
    segments: readonly T[];
    /** Where a press on a segment leads, and what it does on the way; `null` draws a segment no press reaches. */
    link: (segment: T) => { href: string; onclick?: () => void } | null;
    /** The words the bar's room says when there are no segments; `null` while that is not known yet (an empty track). */
    empty: string | null;
    /** Held under a header that has not drawn yet (`held-head.svelte.ts`). */
    held?: boolean;
    /** The part of a longer whole the steps are drawn from, in words; `null` for a bar of every step (Builds' run page). */
    part?: string | null;
    /** Where a press on the tick of pass `pass` (from 0) of a loop leads; `null` draws a tick no press reaches. */
    passHref?: (segment: T, pass: number) => string | null;
    /** Whether a segment is open, and which of its passes: `null` for a bar that marks none (Builds'). */
    current?: ((segment: T) => { open: boolean; passes: ReadonlySet<number> }) | null;
  } = $props();
  /** The height of the segments; a bar that marks its open step keeps 3 px under them for the line. */
  const SEGMENTS = 30;

  let barPx = $state(0);
  let pen: CanvasRenderingContext2D | null = null;
  function measureBar(bar: HTMLElement) {
    // Read now, before the bar first paints: the observer's first answer came a frame late, and the steps fitted to no width
    // drew once and then moved by a few pixels (the nothing-moves pass).
    barPx = bar.clientWidth;
    if (typeof ResizeObserver === "undefined") return;
    const seen = new ResizeObserver(() => (barPx = bar.clientWidth));
    seen.observe(bar);
    return () => seen.disconnect();
  }
  /**
   * A name's width as `.tf-stepsbar text` draws it: 12 px, or 11 px of code, times the role's size (Settings › Fonts,
   * read here so the bar is fitted again when a size or a face changes); 0 with no canvas to measure on. A step's name
   * is the interface's text, so its weight and letter spacing are the interface's too (2026-11-21): the tracking comes
   * after every character, as the browser draws it. A command keeps its face's own spacing.
   */
  function nameWidth(name: string, text = name): number {
    const command = isCommand(name);
    const role = command ? "code" : "ui";
    const px = ((command ? 11 : 12) * fonts.size(role)) / 100;
    void fonts.family(role);
    const weight = command ? 400 : fonts.knob("ui", "wt");
    const track = command ? 0 : (fonts.knob("ui", "ls") / 100) * px;
    pen ??= document.createElement("canvas").getContext("2d");
    if (pen === null) return 0;
    const face = command ? "--mono" : "--sans";
    pen.font = `${weight} ${px}px ${getComputedStyle(document.documentElement).getPropertyValue(face)}`;
    return pen.measureText(text).width + [...text].length * track;
  }
  /** What a label's inset takes from its segment: 10 px before it, 8 px after. */
  const STEP_INSET = 18;
  /** A px over its measure, so percentages rounding on the way back cannot cost a name its end. */
  const fitted = $derived(fitSteps(segments, barPx, (name) => nameWidth(name) + STEP_INSET + 1));
  /** Whether the ticks of `segment`'s `n` passes are wide enough to stand apart; narrower ones run together into a strip. */
  const apart = (segment: T, n: number) => barPx === 0 || ((segment.width / 100) * barPx) / n >= 4;
  /** A step's name at what its segment holds: whole, or ended with an ellipsis, never cut mid-letter. */
  function stepLabel(name: string, widthPct: number): string | null {
    if (barPx === 0) return name;
    return fitLabel(name, (widthPct / 100) * barPx - STEP_INSET, (text) => nameWidth(name, text));
  }
  /** The pass each loop's `Tab` stops at, by the loop's place in the bar: the one that had the focus last. */
  let stops = $state<Record<number, number>>({});
  /** Which of a loop's ticks takes `Tab`: the one walked to while it is there, else the last. `hrefs` is each pass' link. */
  function stopOf(loop: number, hrefs: readonly (string | null)[]): number {
    const at = stops[loop];
    return at !== undefined && typeof hrefs[at] === "string" ? at : hrefs.map((href) => href !== null).lastIndexOf(true);
  }
  /** Walks a loop's pressable ticks. A key with a modifier is another's: `⌘←` and `⌥←` go back. */
  function walk(event: KeyboardEvent & { currentTarget: Element }) {
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
    const ticks = [...(event.currentTarget.parentNode?.querySelectorAll<SVGAElement>(":scope > a") ?? [])];
    const at = ticks.findIndex((tick) => tick === event.currentTarget);
    const to = { ArrowLeft: at - 1, ArrowRight: at + 1, Home: 0, End: ticks.length - 1 }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    ticks[Math.min(ticks.length - 1, Math.max(0, to))]?.focus({ preventScroll: true });
  }
</script>

{#snippet face(segment: T, i: number)}
  <title>{segment.tip}</title>
  <svg x={`${segment.x}%`} width={`${segment.width}%`} height={SEGMENTS} aria-hidden="true">
    <rect class={`tf-sbseg tf-${segment.state}`} width="100%" height="100%" />
    {#if i > 0}<rect class="tf-sbgap" width="2" height="100%" />{/if}
    {#if stepLabel(segment.name, segment.width) !== null}<text class:tf-sbcmd={isCommand(segment.name)} x="10" y="19">{stepLabel(segment.name, segment.width)}</text>{/if}
  </svg>
{/snippet}

<!-- A loop's ticks, over its segment: what each draws is in the strip, what it takes a press on is its whole column,
     so the segment itself is pressed where a pass names no view state. Such a tick says its tip over its strip alone. -->
{#snippet ticks(segment: T, passes: readonly BarPass[], loop: number)}
  {@const each = 100 / passes.length}
  {@const gaps = apart(segment, passes.length)}
  {@const hrefs = passes.map((_, p) => passHref(segment, p))}
  {@const stop = stopOf(loop, hrefs)}
  {@const open = current?.(segment).passes ?? new Set<number>()}
  <svg role="group" aria-label={segment.name} x={`${segment.x}%`} width={`${segment.width}%`} height={SEGMENTS}>
    <rect class="tf-sbstrip" y="23" width="100%" height="7" />
    {#each passes as pass, p (p)}
      {@const href = hrefs[p] ?? null}
      {#snippet tick()}
        <title>{pass.tip}</title>
        <rect class="tf-sbhit" x={`${p * each}%`} width={`${each}%`} height="100%" />
        <rect class={`tf-sbtick tf-${pass.state}`} x={`${p * each}%`} y={pass.state === "ok" ? 27 : 24} width={`${each}%`} height={pass.state === "ok" ? 3 : 6} />
        {#if gaps && p > 0}<rect class="tf-sbstrip" x={`${p * each}%`} y="23" width="1" height="7" />{/if}
      {/snippet}
      {#if href !== null}<a {href} aria-label={pass.tip} aria-current={open.has(p) ? "step" : undefined} tabindex={p === stop ? 0 : -1} onkeydown={walk} onfocus={() => (stops[loop] = p)}>{@render tick()}</a>{:else}<g role="img" aria-label={pass.tip}>{@render tick()}</g>{/if}
    {/each}
  </svg>
{/snippet}

{#if part !== null}
  <div class="tf-sbrow"><span class="tf-sbpart">{part}</span>{@render bar()}</div>
{:else}
  {@render bar()}
{/if}

{#snippet bar()}
  {#if fitted.length > 0}
    <div class="tf-stepsbar" class:tf-heldbelow={held} class:tf-sbmarks={current !== null} {@attach measureBar}>
      <svg role="group" aria-label="Steps" width="100%" height={current === null ? SEGMENTS : SEGMENTS + 3}>
        {#each fitted as segment, i (i)}
          {@const to = link(segment)}
          {@const on = current?.(segment).open ?? false}
          {#if on}<rect class="tf-sbcur" x={`${segment.x}%`} y={SEGMENTS + 1} width={`${segment.width}%`} height="2" />{/if}
          {#if to !== null}
            <a href={to.href} aria-label={segment.tip} aria-current={on ? "step" : undefined} onclick={to.onclick}>{@render face(segment, i)}</a>
          {:else}
            <g role="img" aria-label={segment.tip}>{@render face(segment, i)}</g>
          {/if}
          {#if segment.passes !== undefined}{@render ticks(segment, segment.passes, i)}{/if}
        {/each}
      </svg>
    </div>
  {:else}
    <!-- The bar's room from the first frame (the nothing-moves pass, 2026-11-17): the run page's log is read live from the
         source, and the bar landing with it pushed the run's panels 29 px down. An empty track while it reads, then what it found. -->
    <div class="tf-stepsbar tf-sbnone" class:tf-heldbelow={held} class:tf-sbmarks={current !== null}>{#if empty !== null}<span>{empty}</span>{/if}</div>
  {/if}
{/snippet}
