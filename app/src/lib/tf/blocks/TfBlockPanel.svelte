<!--
  **A panel** (#2972): one block in a box, the mockup's panel. A header row on the table head's tint holds the heading, a
  quiet line beside it and a link at its right end; then the block; then a quiet foot on the same tint. The box is the
  block's frame, so a table or a list in it draws none of its own. What the box holds is the caller's to draw (`inner`).

  A quiet line too long to stand beside the heading goes under it and wraps (`.tf-bpanel-line`, #3014), the link keeping
  the right end of the heading's row: it stands there over a room of its own words, which the heading and the line flow
  around.

  **Larger.** A panel with no link of its own around the inline copy of the model's dialog opens that dialog, as `M` does.
  Any other whose block is cut, because it scrolls inside the box the shell holds it at (`cutIn`, by measure), shows the
  same block over the whole window (#3017) in the shell's dialog: the heading its title, the quiet line under it, the link
  beside *Smaller*. `Esc` goes back too. A call tree is the one block held so today.

  The block is drawn once, in the panel or in the dialog. What a call tree keeps is the page's (`TreeKeep`), so the rows
  open, the branches and the scroll are the same in both, and a read lands in whichever is drawn. The panel's box keeps its height
  meanwhile, so the page under the dialog stays as it was. The page says which panel is large, for each entry of history
  (`BlockHost.large`), so a press on a row goes where it goes inline and *Back* comes back to the large view. A detail,
  which stands on no page, offers none.
-->
<script lang="ts">
  import { setContext, tick, untrack, type Snippet } from "svelte";
  import type { ViewBlock } from "../../ipc/entity";
  import TfDialog from "../settings/TfDialog.svelte";
  import type { BlockHost } from "./TfBlocks.svelte";
  import { cutIn, mayBeHeld, modelCopy, PLACE_IN_PANEL, type PlaceInPanel } from "./panel";

  type Panel = Extract<ViewBlock, { type: "panel" }>;
  let { block, host, foot, inner }: { block: Panel; host: BlockHost; foot: string | null; inner: Snippet } = $props();

  const link = $derived.by(() => {
    if (block.link === undefined) return null;
    const href = host.hrefOfPath(block.link.path, block.link.state ?? {});
    return href === null ? null : { href, label: block.link.label };
  });
  const model = $derived(block.link === undefined && host.model !== undefined && modelCopy(block.block, host.model.key()));

  /** Whether the block is drawn over the window now, and how high the panel's box stood as it went; `null` while it is in the panel. */
  const large = $derived(model ? null : (host.large?.of(block) ?? null));
  /** Whether the block is cut in the panel, as last measured there: a large one was, and is measured again once it is back. */
  let cut = $state(untrack(() => large !== null));
  const offered = $derived(model || ((cut || large !== null) && host.large !== undefined));
  /**
   * The room of *Larger* in the heading's row. A block that may be held at a height has it from the start, so the button
   * comes and goes as rows are opened and folded and moves nothing.
   */
  const room = $derived(offered || (host.large !== undefined && mayBeHeld(block.block)));

  let box = $state<HTMLElement | null>(null);
  let button = $state<HTMLButtonElement | null>(null);

  // The box keeps its height while its block is away, through the CSSOM: CSP refuses an inline style in markup.
  $effect(() => {
    if (box !== null) box.style.height = large === null ? "" : `${large.height}px`;
  });

  /** The cut block's element in the panel, and how far under the box's top it stood as it went: a stack may hold another over it. */
  let cutBlock: HTMLElement | null = null;
  let under = 0;
  /** Where the block would stand in the panel, for what asks while it is drawn large: a press that leaves keeps the page there. */
  setContext<PlaceInPanel>(PLACE_IN_PANEL, () => {
    if (large === null || box === null) return null;
    const stands = box;
    return { box: stands, top: () => stands.getBoundingClientRect().top + under };
  });

  function measured(now: HTMLElement | null): void {
    const had = button !== null && document.activeElement === button;
    cutBlock = now;
    cut = now !== null;
    // The button goes with the last row that didn't fit: focus it held stays in the panel, on the row that holds the keys.
    if (!cut && had) void tick().then(() => box?.querySelector<HTMLElement>('[tabindex="0"]')?.focus({ preventScroll: true }));
  }

  function open(): void {
    if (model) return host.model?.open();
    if (box === null) return;
    under = cutBlock === null ? 0 : cutBlock.getBoundingClientRect().top - box.getBoundingClientRect().top;
    host.large?.open(block, box.offsetHeight);
  }
  function close(): void {
    host.large?.close();
    // The dialog gives focus back to what opened it. One that *Back* brought back was opened by nothing on this page.
    void tick().then(() => {
      if (document.activeElement === null || document.activeElement === document.body) button?.focus({ preventScroll: true });
    });
  }
</script>

{#snippet foots()}{#if foot !== null}<p class="tf-bpanel-foot">{foot}</p>{/if}{/snippet}

<section class="tf-bpanel" aria-label={block.heading}>
  <header>
    <!-- No space between the heading and its line: the heading's margin is the gap. -->
    <div class="tf-bpanel-line">
      {#if link !== null || room}
        <span class="tf-bpanel-ends tf-bpanel-room" aria-hidden="true"
          >{#if room}<span class="tf-open tf-wordroom" data-words="Larger"></span>{/if}{#if link !== null}<span class="tf-bpanel-link tf-wordroom" data-words={link.label}></span>{/if}</span
        >
      {/if}
      <h3>{block.heading}</h3>{#if block.sub !== undefined}<span class="tf-bpanel-sub">{block.sub}</span>{/if}
      {#if link !== null || offered}
        <span class="tf-bpanel-ends"
          >{#if offered}<button type="button" class="tf-open tf-bpanel-larger" aria-haspopup="dialog" aria-keyshortcuts={model ? "M" : undefined} title={model ? "Larger (M)" : "Over the whole window"} bind:this={button} onclick={open}
              >Larger</button
            >{/if}{#if link !== null}<a class="tf-bpanel-link" href={link.href}>{link.label}</a>{/if}</span
        >
      {/if}
    </div>
  </header>
  <div class="tf-bpanel-box" data-block="0" bind:this={box} {@attach cutIn(measured)}>
    {#if large === null}{@render inner()}{/if}
  </div>
  {@render foots()}
</section>

{#if large !== null}
  {#snippet actions()}
    {#if link !== null}<a class="tf-bpanel-link" href={link.href}>{link.label}</a>{/if}
    <button type="button" class="tf-btn" onclick={close}>Smaller</button>
  {/snippet}
  <TfDialog title={block.heading} subtitle={block.sub ?? null} onclose={close} className="tf-viewer tf-large" {actions} travels>
    {#snippet body()}
      <div class="tf-bpanel-box" data-own-scroll>{@render inner()}</div>
      {@render foots()}
    {/snippet}
  </TfDialog>
{/if}
