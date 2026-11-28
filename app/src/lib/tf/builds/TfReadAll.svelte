<!--
  Builds' one *Mark all as read* (#2575): the filter bar's last control at every scope, *All pipelines*, a folder and a
  pipeline's Runs tab. It marks what the table lists (`readAllOf`): everything, the folder's pipelines, the pipeline, or
  with a filter on the runs listed. Its tip says which; its toast says how many, with *Undo* (`runsRead.markAll`). At a
  folder whose pipelines are still read it is held, its tip saying so, and never marks every pipeline. An
  icon at the bar's end, two ticks, its words its name and tip, so the bar keeps one line at every width.
-->
<script lang="ts">
  import type { RunRow } from "../../ipc/entity";
  import { readAllOf, type ReadAllScope } from "./builds";
  import { runsRead } from "./runs-read.svelte";

  let {
    scope,
    narrowed,
    listed,
  }: {
    /** Whose runs the table lists. */
    scope: ReadAllScope;
    /** Whether the bar narrows what is listed. */
    narrowed: boolean;
    /** The runs the table lists now, in its order. */
    listed: readonly RunRow[];
  } = $props();

  const readAll = $derived(readAllOf(scope, narrowed, listed.map((run) => ({ id: run.entity_id, bubble: runsRead.bubble(run) }))));
</script>

<!-- Held while it can't act (a folder's pipelines still read): `aria-disabled`, so focus stays on it and nothing moves. -->
<button
  type="button"
  class="tf-iconbtn tf-sm tf-readall"
  aria-label="Mark all as read"
  aria-disabled={readAll.mark === null ? "true" : undefined}
  title={readAll.said}
  onclick={() => {
    if (readAll.mark !== null) void runsRead.markAll(readAll.mark);
  }}
  ><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
    ><path d="M1.5 8.5l3 3 6-7M7.5 11.5l1 0.5 6-7.5" /></svg
  ></button
>
