<!--
  A value and a name of a *values by step* block, the same in each of its views (#2863): a file is the chip that opens it,
  a text its first characters in the code face, and one the adapter cut says so. The snippets alone, no component: a
  grid of 130 passes draws a thousand of them.

  - **A file's chip** says the adapter's words and, quieter after them, its `tag` where it hands one (#2973): *orderMessage
    412*, so two messages under one name read apart. Where the block's views open the value dialog (`onchip`), the chip
    is a button that opens it on the file; elsewhere it is the link to its address, as before.
  - **A list's entry** (`entry`) says its index and the file's tag, `[0000] 418`, and not the entry's name twice (#2976,
    fault 5); a file with no tag keeps its words.
  - **A text** can be marked with the pointer and copied where it stands: a press that marks nothing is the press of the
    row or the value it stands in (`rowPressed`).
-->
<script module lang="ts">
  import type { HeldValue, PageLink } from "../../ipc/entity";
  import { valueWords } from "./values-by-step";

  export { cut, entry, held, nameButton, wasHeld };

  /** A file held: the chip's value. */
  type HeldFile = Extract<HeldValue, { type: "file" }>;
</script>

<!-- `most`: how many characters of a text are drawn. `onchip`: where the value dialog opens, a press on a file's chip opens it on the file. -->
{#snippet held(value: HeldValue, hrefOf: (opens: PageLink) => string | null, most: number, onchip: ((file: HeldFile) => void) | null = null)}
  {#if value.type === "file"}
    {@render chip(value, hrefOf, onchip, false)}
  {:else}
    <span class={["tf-vbs-v", value.text === "" ? "tf-dim" : "tf-mono"]}>{valueWords(value, most)}</span>{@render cut(value)}
  {/if}
{/snippet}

<!-- A list's entry at its place: its index, then the value, a file by its tag alone where it has one. -->
{#snippet entry(at: string, value: HeldValue, hrefOf: (opens: PageLink) => string | null, most: number, onchip: ((file: HeldFile) => void) | null = null)}
  <span class="tf-mono tf-dim">[{at}]</span>{" "}{#if value.type === "file"}{@render chip(value, hrefOf, onchip, true)}{:else}{@render held(value, hrefOf, most, onchip)}{/if}
{/snippet}

<!-- `bare`: the tag alone, where the place says the name (a list's entry). -->
{#snippet chip(value: HeldFile, hrefOf: (opens: PageLink) => string | null, onchip: ((file: HeldFile) => void) | null, bare: boolean)}
  {#if onchip !== null}
    <button type="button" class="tf-chip tf-info tf-vbs-v" onclick={(event) => {
      event.stopPropagation();
      onchip(value);
    }}>{@render words(value, bare)}</button>
  {:else}
    {@const href = hrefOf(value.opens)}
    {#if href !== null}<a class="tf-chip tf-info tf-vbs-v" {href}>{@render words(value, bare)}</a>{:else}<span class="tf-chip tf-info tf-vbs-v">{@render words(value, bare)}</span>{/if}
  {/if}
{/snippet}

{#snippet words(value: HeldFile, bare: boolean)}{#if bare && value.tag !== undefined}{value.tag}{:else}{value.opens.label}{#if value.tag !== undefined}{" "}<span class="tf-vbs-tag">{value.tag}</span>{/if}{/if}{/snippet}

<!-- That the adapter cut a text, which its drawn end doesn't show. -->
{#snippet cut(value: HeldValue)}{#if value.type === "text" && value.cut === true}{" "}<span class="tf-vbs-x">cut</span>{/if}{/snippet}

<!-- The value a write took the place of, or let go: quieter, a file still the chip that opens it. -->
{#snippet wasHeld(value: HeldValue, hrefOf: (opens: PageLink) => string | null, most: number, onchip: ((file: HeldFile) => void) | null = null)}
  {#if value.type === "file"}{@render held(value, hrefOf, most, onchip)}{:else}<span class="tf-mono tf-vbs-was">{valueWords(value, most)}</span>{@render cut(value)}{/if}
{/snippet}

<!-- A name, the button that opens its writes in the value dialog, and the line of a local one. -->
{#snippet nameButton(name: string, local: string | undefined)}<button type="button" class="tf-vbs-name tf-mono" aria-haspopup="dialog">{name}</button>{#if local !== undefined}{" "}<span class="tf-dim">{local}</span>{/if}{/snippet}
