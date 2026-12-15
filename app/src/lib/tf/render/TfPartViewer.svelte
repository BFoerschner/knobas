<!--
  **A part opened with a pipeline** (#2983): the value viewer on a part *Open with ›* names where no document view holds
  it, Source's selection or line and a whole file from its head, through a saved pipeline, a fixed step, or none. The
  viewer loads with the first part opened, as the XML and JSON view does.
-->
<script lang="ts">
  import type { PipeRun, PipeStep } from "../../ipc/entity";
  import { viewerStart, type OpenHow } from "../../render/open-with";
  import { commandSteps, namedPipelines } from "../../render/pipelines.svelte";
  import type { RenderPort } from "../../render/port";
  import type { LookedAt } from "./TfValueViewer.svelte";

  let {
    value,
    how,
    path,
    ports,
    render,
    onclose,
  }: {
    /** The part, as `Take` cuts it from the file. */
    value: LookedAt;
    how: OpenHow;
    /** The file's path: a kept chain's pattern offers its ending. */
    path: string;
    /** How the pipeline runs over the file, `Take` first, and *Download*. */
    ports: { run: (steps: PipeStep[]) => Promise<PipeRun>; save: ((steps: PipeStep[], name: string) => Promise<string>) | null };
    render: RenderPort;
    onclose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  const start = viewerStart(how);
</script>

{#await import("./TfValueViewer.svelte") then { default: TfValueViewer }}
  <TfValueViewer
    {value}
    {path}
    named={start.named}
    first={start.first}
    pipelines={namedPipelines.list}
    commands={commandSteps.list}
    run={ports.run}
    save={ports.save}
    keep={(list) => namedPipelines.save(list as never)}
    {render}
    {onclose}
  />
{/await}
