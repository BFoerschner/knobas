<!--
  Builds' one *Mark all as read* (#2575): the filter bar's last control at every scope, *All pipelines*, a folder and a
  pipeline's Runs tab. It marks what the table lists (`readAllOf`): everything, the folder's pipelines, the pipeline, or
  with a filter on the runs listed. Its tip says which; its toast says how many, with *Undo* (`runsRead.markAll`). At a
  folder whose pipelines are still read it is held, its tip saying so, and never marks every pipeline.
-->
<script lang="ts">
  import type { RunRow } from "../../ipc/entity";
  import { readAllOf, type ReadAllScope } from "./builds";
  import TfReadAllButton from "../TfReadAllButton.svelte";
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

<!-- Held while it can't act: a folder's pipelines still read. -->
<TfReadAllButton mark={readAll.mark === null ? null : () => void runsRead.markAll(readAll.mark!)} said={readAll.said} />
