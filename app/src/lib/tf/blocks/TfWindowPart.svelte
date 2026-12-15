<!--
  What a values by step block over part of a longer record says of it (spec #2857, #2861): *Showing entries 27 to 526 of
  527.*, then the block's ways to the window before and back to the newest (#2959), each a link to the same page and path
  with the link's view state in place of the address's own, as a timeline's `earlier` and `later` are. On a detail, which
  has no view state (`hrefAt` `null`), the words alone.
-->
<script lang="ts">
  import type { EarlierLink, ViewWindow } from "../../ipc/entity";
  import { windowLinks, windowWords } from "./values-by-step";

  let {
    part,
    earlier,
    later,
    hrefAt,
  }: {
    part: ViewWindow;
    earlier: EarlierLink | undefined;
    later: EarlierLink | undefined;
    /** The address with a link's view state in place of its own; `null` where the block stands on no page. */
    hrefAt: ((state: Record<string, string[]>) => string) | null;
  } = $props();

  const links = $derived(windowLinks({ earlier, later }, hrefAt));
</script>

<span class="tf-vbs-part">Showing {windowWords(part)}.{#each links as link, l (l)}{l === 0 ? " " : " · "}<a href={link.href}>{link.label}</a>{/each}</span>
