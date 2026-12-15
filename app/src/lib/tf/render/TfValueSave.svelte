<!--
  *Save pipeline…* in the value viewer (#2983): the chain and the renderer it ends in, saved by a name alone. Its own
  component, as *Keep for this field* is, so the missing line stands beside the button (design system, the enabled rule).

  - **A chain that came from a saved pipeline** and was changed is saved over it (*Change ⟨name⟩*) or kept as a new one
    beside it (*Keep as new*, under a free name). Where a pattern's default or a kept field uses the old one too, the
    form says so first, before either button.
  - **A chain from nowhere** asks for a name; one already taken says it is replaced, and what else uses it.
-->
<script lang="ts">
  let {
    name = $bindable(),
    over,
    taken,
    saving,
    onsave,
    oncancel,
  }: {
    /** The name a new pipeline is saved under. */
    name: string;
    /** The saved pipeline the chain came from, and what else uses it; `null` for a chain from nowhere. */
    over: { name: string; uses: readonly string[] } | null;
    /** The pipeline already called `name`, and what else uses it; `null` where the name is free. */
    taken: { name: string; uses: readonly string[] } | null;
    /** A save in flight. */
    saving: boolean;
    /** `over`: change the saved one; `new`: save under `name`. */
    onsave: (how: "over" | "new") => void;
    oncancel: () => void;
  } = $props();

  const needs = $derived(name.trim() === "" ? "Name it first." : null);
  const usesWords = (uses: readonly string[]) => uses.join(", ");
</script>

<form
  class="tf-psave tf-xv-keep"
  aria-label="Save pipeline"
  onsubmit={(event) => {
    event.preventDefault();
    if (needs === null) onsave("new");
  }}
>
  {#if over !== null && over.uses.length > 0}
    <p class="tf-dim tf-small tf-psave-note" role="note">{over.name} is also used for {usesWords(over.uses)}: changing it changes those too.</p>
  {/if}
  {#if over !== null}
    <button type="button" class="tf-btn tf-sm" disabled={saving} onclick={() => onsave("over")}>Change {over.name}</button>
  {/if}
  <label>{over === null ? "Name" : "or keep as"} <input aria-label="Pipeline name" bind:value={name} placeholder="Decode payload" spellcheck="false" /></label>
  {#if needs !== null}<p class="tf-dwhy" role="status">{needs}</p>{/if}
  <button type="submit" class={["tf-btn", "tf-sm", over === null && "tf-primary"]} disabled={saving || needs !== null}>{over === null ? "Save" : "Keep as new"}</button>
  <button type="button" class="tf-btn tf-sm tf-ghost" onclick={oncancel}>Cancel</button>
  {#if taken !== null}
    <span class="tf-dim tf-small tf-psave-note"
      >There is a pipeline called {taken.name}: Save replaces it{taken.uses.length > 0 ? `, and ${usesWords(taken.uses)} follow` : ""}.</span
    >
  {/if}
</form>
