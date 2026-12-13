<!--
  **A chip in two parts** (spec #2939, #2941): what a step called, say. Its `context` comes first and quiet (a
  scenario), then a mark, then its `name` (a process) in the chip's weight, then its `count` where given, said `×10` in
  figures. The parts are told apart by weight, the mark between them and the face of the count, not by colour alone,
  so they read the same in both themes and in colour-blind mode.

  With `href` it is a link to the address it opens, on the same page and source; `onopen` takes the press first, as a
  table row's link does, to open a row's own path as the row does. Without one it is drawn the same, opening nothing.

  **Gone**: the source no longer has what it names. It keeps its name, says *no longer on the server* in place of its
  context, slanted, with a dashed edge, and leads nowhere, whatever `href` says.

  A table's chip cell draws it (`TfBlockTable.svelte`), and so may any block that names a call by a chip.
-->
<script lang="ts">
  import type { Chip } from "../../ipc/entity";
  import { thousands } from "../counted";

  let {
    chip,
    href = null,
    onopen,
  }: {
    chip: Chip;
    /** The address it opens, as a link's `href`; `null` draws it unlinked. */
    href?: string | null;
    /** A press on its link, before the link's own way. */
    onopen?: (event: MouseEvent) => void;
  } = $props();

  /** What it says in place of its context when its target is gone. */
  const GONE = "no longer on the server";

  const count = $derived(chip.count === null || chip.count === undefined ? null : `×${thousands(chip.count)}`);
  const gone = $derived(chip.gone === true);
  /** All of it in a line: its title, read on hover. */
  const words = $derived([gone ? GONE : chip.context, chip.name, count].filter((part) => part !== null && part !== "").join(" · "));
</script>

{#snippet parts()}
  <span class="tf-cchip-ctx tf-cut">{gone ? GONE : chip.context}</span><span class="tf-cchip-mark" aria-hidden="true">›</span><span
    class="tf-cchip-name tf-cut">{chip.name}</span
  >{#if count !== null}<span class="tf-cchip-n">{count}</span>{/if}
{/snippet}

{#if href !== null && !gone}
  <a class="tf-cchip" {href} title={words} onclick={onopen}>{@render parts()}</a>
{:else}
  <span class="tf-cchip" class:tf-cchip-gone={gone} title={words}>{@render parts()}</span>
{/if}
