<!--
  **The picture as a dialog** (spec #2939, #2949): a picture block with `dialog` (*Model*), opened by its button in the
  page head or `M` on any tab whose view holds one, and drawn nowhere else. A viewer: no footer, the scrim closes it.

  - **The ring** stands on each mark whose every key holds the address's value, a loop's while one of its passes is open
    (`model.ts`); those marks are drawn last, on top. The dialog opens on the first of them picked.
  - **A press on a mark picks it**: the ring and the pane move to it, the dialog open. The ring stands on every mark of
    the step the picked one names (`ringedPick`), as `J` and `K` pick too.
  - **The pane** is the picked mark's `tip` as its heading, then its `detail`: facts as a facts block's, and the chips of
    what it called. A mark with no `detail` draws no pane, and *Go to this step* stands under the picture.
  - ***Go to this step***, or `Enter`, closes it and sets the picked mark's keys over the address, keeping the tab and
    every other key. `J` and `K` walk the marks in the order the adapter sent them (the page's keys, which this dialog's
    win while it is open: `TfAdapterPage.svelte`). `Esc` closes it and changes nothing.
  - A legend says what a number, `×n` and the ring mean.
  - **Its heading** is the block's `heading` where the adapter hands one (*The model, version 12*), else its button's
    words (#2976). An SVG is drawn as large as the room allows (`TfPicture`'s `grow`).
-->
<script lang="ts" module>
  /** The dialog as the page's keys reach it (#2949): `J`, `K` and `Enter`, which win over every other key of the page while it is open. */
  export interface ModelKeys {
    step: (by: 1 | -1) => void;
    go: () => void;
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";

  import type { PictureMark, ViewBlock } from "../../ipc/entity";
  import type { ViewState } from "../adapter-page/address";
  import type { LooseReads } from "../render/TfLooseDraw.svelte";
  import TfDialog from "../settings/TfDialog.svelte";
  import { goTo, ringed, ringedPick, walkMarks } from "./model";
  import { chipHref } from "./chip-href";
  import TfChip from "./TfChip.svelte";
  import TfPicture from "./TfPicture.svelte";

  let {
    block,
    at,
    reads,
    hrefAt,
    item = "item",
    join,
    onclose,
    ongo,
  }: {
    block: Extract<ViewBlock, { type: "picture" }>;
    /** The view state of the address in front. */
    at: ViewState;
    reads: Pick<LooseReads, "bytes">;
    /** The address with a view state, as a link's `href`: where a chip the pane draws leads. */
    hrefAt: (path: string, state: ViewState) => string | null;
    /** The word of the kind of the item the page shows, which the dialog's line names it by: `transfer`. */
    item?: string;
    /** The dialog joins the page's keys while it is open; answers its leave. */
    join: (keys: ModelKeys) => () => void;
    onclose: () => void;
    /** *Go to this step*: the view state to open. */
    ongo: (state: ViewState) => void;
  } = $props();

  const marks = $derived(block.marks ?? []);
  /** The mark the reader picked, by a press or a key; `undefined` until they pick one. */
  let chosen = $state<number | null | undefined>(undefined);
  // Until then, the step the address is on: its first ringed mark, if any.
  const atRing = $derived(ringed(marks, at));
  const ringedFirst = $derived(marks.findIndex((mark) => atRing.has(mark)));
  const picked = $derived(chosen !== undefined ? chosen : ringedFirst < 0 ? null : ringedFirst);
  const mark = $derived<PictureMark | null>(picked === null ? null : (marks[picked] ?? null));
  // Once the reader picks, the ring moves with the pick (spec #2939: "the ring and the pane move to it").
  const ring = $derived(chosen === undefined ? atRing : mark === null ? new Set<PictureMark>() : ringedPick(marks, mark));

  function go(): void {
    if (mark === null || mark.state === undefined) return;
    ongo(goTo(at, mark));
  }

  onMount(() =>
    join({
      step: (by) => (chosen = walkMarks(picked, by, marks.length)),
      go,
    }),
  );
</script>

{#snippet hint()}<span class="tf-model-keys" title="Pick the next and the previous mark"><kbd>J</kbd> <kbd>K</kbd> step</span>{/snippet}

{#snippet goes()}
  {#if mark?.state !== undefined}
    <button type="button" class="tf-btn tf-sm tf-model-go" onclick={go}>Go to this step <kbd>Enter</kbd></button>
  {/if}
{/snippet}

<TfDialog title={block.heading ?? block.dialog ?? ""} subtitle="A numbered mark is a step this {item} reached. Press one to pick it." {onclose} className="tf-viewer tf-model" actions={hint}>
  {#snippet body()}
    <div class="tf-model-body">
      <!-- Focus arrives on the picture, not on ×, so `Enter` straight after `M` goes to the step (spec #2939). -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex: a scroller takes focus so the arrows scroll it (arrival focus, design system Dialogs) -->
      <div class="tf-model-picture" tabindex="0" data-arrive role="region" aria-label="The picture">
        <TfPicture file={block.file} width={block.width ?? null} height={block.height ?? null} {marks} {reads} hrefAt={(to) => hrefAt("", to) ?? ""} {picked} onpick={(n) => (chosen = n)} ringed={(one) => ring.has(one)} grow />
        {#if mark?.detail === undefined}{@render goes()}{/if}
      </div>
      {#if mark !== null && mark.detail !== undefined}
        {@const { facts = [], called = [] } = mark.detail}
        <aside class="tf-model-pane" aria-label="The picked step">
          <h3><span class="tf-picture-badge">{mark.label}{#if mark.count !== undefined}<span class="tf-picture-count">×{mark.count}</span>{/if}</span> {mark.tip ?? mark.label}</h3>
          {#if facts.length > 0}
            <dl class="tf-item-facts">
              {#each facts as fact, f (f)}
                <dt>{fact.label}</dt>
                <dd class:tf-err={fact.tone === "err"} class:tf-warn={fact.tone === "warn"} class:tf-ok={fact.tone === "ok"}>{fact.value}</dd>
              {/each}
            </dl>
          {/if}
          {#if called.length > 0}
            <p class="tf-model-called">It called</p>
            <ul class="tf-model-chips">
              {#each called as chip, c (c)}
                <li><TfChip {chip} href={chipHref(chip, hrefAt)} onopen={onclose} /></li>
              {/each}
            </ul>
          {/if}
          {@render goes()}
        </aside>
      {/if}
    </div>
    <ul class="tf-model-legend" aria-label="What the marks say">
      <li><span class="tf-picture-badge">3</span> a step it reached, by its number</li>
      <li><span class="tf-picture-count">×n</span> ran n times</li>
      <li><span class="tf-model-ringed" aria-hidden="true"></span> the step you are on, then the one you pick</li>
    </ul>
  {/snippet}
</TfDialog>
