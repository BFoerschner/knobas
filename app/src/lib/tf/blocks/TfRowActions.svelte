<!--
  A table row's actions at the row's end (#3015): the first ones as buttons, as many as `room` holds, and the rest
  behind a *…* that opens the shell's menu with them in the adapter's order. A row whose actions all fit has no *…*, and
  where not even the first fits beside it the menu holds them all.

  An entry of the menu does what its button does. One the row can't take now is drawn off with its reason, and one that
  destroys something is in the error tone; the press itself goes to the host, which asks through the action's dialog.
-->
<script lang="ts">
  import { onDestroy } from "svelte";

  import { actionName } from "../../detail/view/actions";
  import type { ViewAction } from "../../ipc/entity";
  import TfMenu from "../TfMenu.svelte";
  import TfMoreIcon from "../TfMoreIcon.svelte";
  import TfActionButtons from "./TfActionButtons.svelte";
  import { buttonPx, fitting, type Measure } from "./row-end";

  let {
    actions,
    room,
    measure,
    open = $bindable(false),
    onpress,
  }: {
    actions: ViewAction[];
    /** The width the row gives its buttons, in pixels. */
    room: number;
    measure: Measure;
    /** Whether the menu stands. */
    open?: boolean;
    onpress: (action: ViewAction) => void;
  } = $props();

  const drawn = $derived(fitting(actions.map((action) => buttonPx(action, measure)), room));
  const rest = $derived(actions.slice(drawn));
  const says = $derived(`${rest.length} ${drawn === 0 ? "" : "more "}${rest.length === 1 ? "action" : "actions"}`);
  let button = $state<HTMLButtonElement | null>(null);

  // A row that goes, or whose actions fit again, takes its menu with it.
  $effect(() => {
    if (rest.length === 0 && open) open = false;
  });
  onDestroy(() => {
    if (open) open = false;
  });
</script>

<TfActionButtons actions={actions.slice(0, drawn)} small {onpress} />
{#if rest.length > 0}
  <button type="button" class="tf-iconbtn tf-sm" title={says} aria-label={says} aria-haspopup="menu" aria-expanded={open} bind:this={button} onclick={() => (open = !open)}><TfMoreIcon /></button>
  <TfMenu bind:open opener={button} label={says} className="tf-vt-menu">
    {#each rest as action, n (n)}
      <button
        type="button"
        role="menuitem"
        class:tf-menu-danger={action.danger}
        aria-disabled={action.disabled !== null ? "true" : undefined}
        title={action.disabled ?? undefined}
        onclick={() => {
          if (action.disabled !== null) return;
          open = false;
          onpress(action);
        }}
        >{actionName(action.label)}{#if action.disabled !== null}<small>{action.disabled}</small>{/if}</button
      >
    {/each}
  </TfMenu>
{/if}
