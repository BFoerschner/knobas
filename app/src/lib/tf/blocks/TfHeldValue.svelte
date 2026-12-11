<!--
  A value of a *values by step* block, the same in each of its views (#2863): a file is the chip that opens it, a text its
  first characters in the code face, and one the adapter cut says so. The snippet alone, no component: a grid of 130
  passes draws a thousand of them.
-->
<script module lang="ts">
  import type { HeldValue, PageLink } from "../../ipc/entity";
  import { valueWords } from "./values-by-step";

  export { held, wasHeld };
</script>

<!-- `most`: how many characters of a text are drawn. -->
{#snippet held(value: HeldValue, hrefOf: (opens: PageLink) => string | null, most: number)}
  {#if value.type === "file"}
    {@const href = hrefOf(value.opens)}
    {#if href !== null}<a class="tf-chip tf-info tf-vbs-v" {href}>{value.opens.label}</a>{:else}<span class="tf-chip tf-info tf-vbs-v">{value.opens.label}</span>{/if}
  {:else}
    <span class={["tf-vbs-v", value.text === "" ? "tf-dim" : "tf-mono"]}>{valueWords(value, most)}</span>{#if value.cut === true}{" "}<span class="tf-vbs-x">cut</span>{/if}
  {/if}
{/snippet}

<!-- The value a write took the place of, or let go: quieter, a file still the chip that opens it. -->
{#snippet wasHeld(value: HeldValue, hrefOf: (opens: PageLink) => string | null, most: number)}
  {#if value.type === "file"}{@render held(value, hrefOf, most)}{:else}<span class="tf-mono tf-vbs-was">{valueWords(value, most)}</span>{/if}
{/snippet}
