<!--
  A row of the source's actions as buttons (#2723): a view's toolbar and an
  `actions` block draw the same ones. A press of one the source draws disabled
  asks nothing; its title says why (ADR-0007: the source decides, the shell
  never does).

  It draws its list whole: callers pass one view's or one block's actions, a
  handful by what they are (`SMALL` in `shell/each-cost.test.ts`). A longer
  list belongs in a windowed list, not here.
-->
<script lang="ts">
  import type { ViewAction } from "../../ipc/entity";
  import { actionName } from "../../detail/view/actions";

  let {
    actions,
    small,
    onpress,
  }: {
    actions: ViewAction[];
    /** In a page's body, not its header (Controls: three sizes, chosen by place). */
    small: boolean;
    onpress: (action: ViewAction) => void;
  } = $props();
</script>

{#each actions as action, n (n)}
  <button
    type="button"
    class="tf-btn"
    class:tf-sm={small}
    class:tf-primary={action.primary}
    aria-disabled={action.disabled !== null ? "true" : undefined}
    title={action.disabled ?? undefined}
    onclick={() => {
      if (action.disabled === null) onpress(action);
    }}>{actionName(action.label)}</button
  >
{/each}
