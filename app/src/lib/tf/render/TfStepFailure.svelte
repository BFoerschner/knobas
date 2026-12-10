<!--
  **A pipeline's failed step** (#2845, folding the copies of the Code page, Settings' *Try it on*, a loose file's
  viewer and an API answer's body): which step failed, what it said, and its input, the bytes read or the step before
  it. The value viewer says its own: its step 1 is `Take`, which the reader never sees.
-->
<script lang="ts">
  import type { CommandStep } from "../../ipc/app";
  import type { PipeFailure, PipeStep } from "../../ipc/entity";
  import { inputOf, sized } from "../../render/pipeline";

  let { failure, steps, commands }: { failure: PipeFailure; steps: readonly PipeStep[]; commands: readonly CommandStep[] } = $props();
</script>

<div class="tf-stepfail" role="alert">
  <b>Step {failure.index + 1}, {failure.name}, failed.</b>
  <div class="tf-sfcols">
    <div><b>What it said</b><pre>{failure.error}</pre></div>
    <div><b>Its input, {inputOf(steps, failure.index, commands)}, {sized(failure.input.size)}</b><pre>{failure.input.head}</pre></div>
  </div>
</div>
