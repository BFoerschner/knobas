<!--
  **Where a pipeline over a file stands, in words** (early review T2, #2843): the banner of a run the backend refused
  (*The pipeline could not read …*), or the line while it runs (*Running gunzip → jq…*). One part for the Code page,
  Settings' *Try it on* and a loose file's viewer, which each drew their own copy. A failed step is `TfStepFailure`'s.
-->
<script lang="ts">
  import type { CommandStep } from "../../ipc/app";
  import type { PipeStep } from "../../ipc/entity";
  import { stepName } from "../../render/pipeline";

  let {
    what,
    refused = null,
    running = null,
    commands = [],
    pad = false,
  }: {
    /** What the pipeline reads, as the banner names it: `the file`, or the example's name. */
    what: string;
    /** Why the backend refused the run, which draws the banner. */
    refused?: string | null;
    /** The steps running, which draws the line, where nothing was refused. */
    running?: readonly PipeStep[] | null;
    commands?: readonly CommandStep[];
    /** The line takes the file view's padding (`tf-fpad`). */
    pad?: boolean;
  } = $props();
</script>

{#if refused !== null}
  <div class="tf-banner tf-err" role="alert">The pipeline could not read {what}: {refused}</div>
{:else if running !== null}
  <p class={["tf-empty tf-dim", pad && "tf-fpad"]} role="status">Running {running.map((s) => stepName(s, commands)).join(" → ")}…</p>
{/if}
