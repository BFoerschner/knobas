<!--
  **A chip in two parts** (spec #2939, #2941): what a step called, say. Its `context` comes first and quiet (a
  scenario) on a neutral tint, then a rule, then its `name` (a process) in the chip's weight, then its `count` where
  given, said `×10` in figures (#2976, as the mockup draws it). The parts are told apart by weight, the rule between
  them and the count's `×`, not by colour alone, so they read the same in both themes and in colour-blind mode. With
  no context there is no tint and no rule.

  With `href` it is a link to the address it opens, on the same page and source; `onopen` takes the press first, as a
  table row's link does, to open a row's own path as the row does. Without one it is drawn the same, opening nothing.

  **Gone**: the source no longer has what it names. It keeps its name, says *no longer on the server* in place of its
  context, slanted, with a dashed edge and a dashed rule on no tint, and leads nowhere, whatever `href` says.

  A table's chip cell draws it (`TfBlockTable.svelte`), and so may any block that names a call by a chip. In a list
  narrowed as the reader types (#2974), `marks` are the letters matched in its context and its name.
-->
<script lang="ts">
  import type { Chip } from "../../ipc/entity";
  import { thousands } from "../counted";
  import Marked from "../filter/Marked.svelte";

  let {
    chip,
    href = null,
    onopen,
    marks,
  }: {
    chip: Chip;
    /** The address it opens, as a link's `href`; `null` draws it unlinked. */
    href?: string | null;
    /** A press on its link, before the link's own way. */
    onopen?: (event: MouseEvent) => void;
    /** The letters matched in its context and its name, as pairs of start and end in each. */
    marks?: { context?: readonly number[] | undefined; name?: readonly number[] | undefined } | undefined;
  } = $props();

  /** What it says in place of its context when its target is gone. */
  const GONE = "no longer on the server";

  const count = $derived(chip.count === null || chip.count === undefined ? null : `×${thousands(chip.count)}`);
  const gone = $derived(chip.gone === true);
  /** All of it in a line: its title, read on hover. */
  const words = $derived([gone ? GONE : chip.context, chip.name, count].filter((part) => part !== null && part !== "").join(" · "));
</script>

{#snippet parts()}
  {#if gone || chip.context !== ""}<span class="tf-cchip-ctx tf-cut">{#if gone}{GONE}{:else}<Marked text={chip.context} pairs={marks?.context} />{/if}</span><span class="tf-sr"> › </span>{/if}<span class="tf-cchip-name tf-cut"
    ><Marked text={chip.name} pairs={marks?.name} /></span
  >{#if count !== null}<span class="tf-cchip-n">{count}</span>{/if}
{/snippet}

{#if href !== null && !gone}
  <a class="tf-cchip" {href} title={words} onclick={onopen}>{@render parts()}</a>
{:else}
  <span class="tf-cchip" class:tf-cchip-gone={gone} title={words}>{@render parts()}</span>
{/if}
