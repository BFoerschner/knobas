<!--
  A value and a name of a *values by step* block, the same in each of its views (#2863): a file is the chip that opens it,
  a text its first characters in the code face, and one the adapter cut says so. The snippets alone, no component: a grid of 130
  passes draws a thousand of them.
-->
<script module lang="ts">
  import type { HeldValue, PageLink } from "../../ipc/entity";
  import { valueWords } from "./values-by-step";

  export { cut, held, nameButton, wasHeld };
</script>

<!-- `most`: how many characters of a text are drawn. -->
{#snippet held(value: HeldValue, hrefOf: (opens: PageLink) => string | null, most: number)}
  {#if value.type === "file"}
    {@const href = hrefOf(value.opens)}
    {#if href !== null}<a class="tf-chip tf-info tf-vbs-v" {href}>{value.opens.label}</a>{:else}<span class="tf-chip tf-info tf-vbs-v">{value.opens.label}</span>{/if}
  {:else}
    <span class={["tf-vbs-v", value.text === "" ? "tf-dim" : "tf-mono"]}>{valueWords(value, most)}</span>{@render cut(value)}
  {/if}
{/snippet}

<!-- That the adapter cut a text, which its drawn end doesn't show. -->
{#snippet cut(value: HeldValue)}{#if value.type === "text" && value.cut === true}{" "}<span class="tf-vbs-x">cut</span>{/if}{/snippet}

<!-- The value a write took the place of, or let go: quieter, a file still the chip that opens it. -->
{#snippet wasHeld(value: HeldValue, hrefOf: (opens: PageLink) => string | null, most: number)}
  {#if value.type === "file"}{@render held(value, hrefOf, most)}{:else}<span class="tf-mono tf-vbs-was">{valueWords(value, most)}</span>{@render cut(value)}{/if}
{/snippet}

<!-- A name, the button of its history (`rowPressed` and the block's *Close* find it by its class), and the line of a local one. -->
{#snippet nameButton(name: string, local: string | undefined, open: boolean)}<button type="button" class="tf-vbs-name tf-mono" aria-expanded={open}>{name}</button>{#if local !== undefined}{" "}<span class="tf-dim">{local}</span>{/if}{/snippet}
