<!--
  The one renderer of a source view's blocks (#2723, spec #2719): an item's
  detail draws its sections' blocks with it, and an adapter page will too. It
  is handed the blocks and what a block may ask of where it stands, and knows
  nothing of the page it stands on.

  It draws the vocabulary and never learns which adapter drew it: facts, text
  and entity lists, a log as text, and an `actions` block as small buttons. A
  block of a type it has no drawing for is named, not drawn. Every string of a
  block is interpolated, never markup; a text block the source marks Markdown
  goes through the Markdown component, which builds no markup from a string.
-->
<script module lang="ts">
  import type { ViewAction } from "../../ipc/entity";

  /** What a block may ask of where it stands. */
  export interface BlockHost {
    /** The address an entity row opens, as its link's `href`. */
    hrefOf: (entityId: string) => string;
    /** Start one of the source's actions, pressed in an `actions` block. Never called for a disabled one. */
    act: (action: ViewAction) => void;
  }
</script>

<script lang="ts">
  import type { ViewBlock } from "../../ipc/entity";
  import TfStateChip from "../TfStateChip.svelte";
  import TfMarkdown from "../markdown/TfMarkdown.svelte";
  import TfActionButtons from "./TfActionButtons.svelte";

  let { blocks, host }: { blocks: ViewBlock[]; host: BlockHost } = $props();
</script>

{#each blocks as block, n (n)}
  {#if block.type === "facts"}
    <dl class="tf-item-facts">
      {#each block.facts as fact, f (f)}
        <dt>{fact.label}</dt>
        <dd class:tf-err={fact.tone === "err"} class:tf-warn={fact.tone === "warn"} class:tf-ok={fact.tone === "ok"}>{fact.value}</dd>
      {/each}
    </dl>
  {:else if block.type === "text"}
    <!-- A text block the source marks Markdown is drawn by the Markdown component (#2261); any other text as written. -->
    <div class="tf-panel tf-item-textp">
      {#if block.markdown}<TfMarkdown text={block.text} />{:else}<p class="tf-item-text">{block.text}</p>{/if}
    </div>
  {:else if block.type === "entities"}
    {#if block.title !== null}<h3 class="tf-cgroup-h">{block.title}</h3>{/if}
    <ul class="tf-item-rows">
      {#each block.rows as row, r (r)}
        <li>
          {#if row.entity_id !== null}
            <a href={host.hrefOf(row.entity_id)}>{row.title}</a>
          {:else}
            {row.title}
          {/if}
          {#if row.chip !== null}<TfStateChip text={row.chip} tone={row.tone ?? "muted"} />{/if}
          {#if row.meta !== null}<span class="tf-item-meta">{row.meta}</span>{/if}
        </li>
      {/each}
    </ul>
  {:else if block.type === "log"}
    <pre class="tf-item-log">{block.text}</pre>
  {:else if block.type === "actions"}
    <div class="tf-item-acts"><TfActionButtons actions={block.actions} small onpress={host.act} /></div>
  {:else}
    <p class="tf-item-meta">A {block.type} block is drawn on its role's page, not here.</p>
  {/if}
{/each}
