<!--
  Settings › Renderers, the pipelines half (#2265, spec #2234 step 5): the person's command steps and their named
  pipelines.

  A command step is a name, a command (an argument list under ADR-0033: no shell, the input on stdin, the output
  on stdout) and a timeout; a pipeline's *Add step* menu lists it under *Your commands*. A named pipeline is a name
  and its steps, edited with the file viewer's bar; the default renderers table above names it per file pattern,
  by id, so editing it here changes every pattern that uses it. Each list is saved whole, and the backend's answer
  is held in the app's copy (`render/pipelines.svelte.ts`) the file viewer reads. Each is added and edited in `TfDialog`
  (F-618), as a renderer is.
-->
<script lang="ts">
  import { ipcErrorMessage } from "../../ipc";
  import type { CommandStep, CommandStepDraft, NamedPipeline, NamedPipelineDraft } from "../../ipc/app";
  import type { PipeStep } from "../../ipc/entity";
  import { draftOf, stepName } from "../../render/pipeline";
  import { endWord } from "../../render/value-guess";
  import { PressHold } from "../press-hold.svelte";
  import type { RendererDefaults } from "../../render/defaults.svelte";
  import type { CommandSteps, NamedPipelines } from "../../render/pipelines.svelte";
  import { push } from "../../shell/toasts.svelte";
  import { secondsLabel } from "../../time/format";
  import { putBack, removalToast } from "./removed";
  import TfFilePipeline from "../render/TfFilePipeline.svelte";
  import TfDialog from "./TfDialog.svelte";
  import TfCommand from "../TfCommand.svelte";
  import TfWords from "../TfWords.svelte";
  import TfPath from "../TfPath.svelte";
  import { needsWords, secondsWhy } from "./form-words";
  import { imageHosts, setImageHosts, setXmlCheck, xmlCheck, xsdFetch, xsdForget, xsdLocations, xsdSetLocations, type PointedSchema } from "../../ipc/api";
  import { stillUsed, withDownload } from "../render/xsd/xsd-point";
  import { forgetKeptSets } from "../../render/xsd-port";

  let { pipelines, stepCommands, defaults }: { pipelines: NamedPipelines; stepCommands: CommandSteps; defaults: RendererDefaults } = $props();

  $effect(() => {
    void pipelines.load().catch((cause) => push({ text: `Could not read the pipelines: ${ipcErrorMessage(cause)}`, tone: "err" }));
    void stepCommands.load().catch((cause) => push({ text: `Could not read the command steps: ${ipcErrorMessage(cause)}`, tone: "err" }));
  });

  // The removal rule: gone at once, with *Undo* on one toast however many went.
  const stepRemoved = removalToast<CommandStepDraft>("command steps", (removed) => void storeSteps(putBack(stepCommands.list.map(stepDraft), removed)));
  const pipeRemoved = removalToast<NamedPipelineDraft>("pipelines", (removed) => void storePipes(putBack(pipelines.list.map(pipeDraft), removed)));

  async function removeStep(at: number) {
    const gone = stepCommands.list[at]!;
    if (await storeSteps(stepCommands.list.filter((_, i) => i !== at).map(stepDraft))) stepRemoved({ name: gone.name, at, item: stepDraft(gone) });
  }

  async function removePipe(at: number) {
    const gone = pipelines.list[at]!;
    if (await storePipes(pipelines.list.filter((_, i) => i !== at).map(pipeDraft))) pipeRemoved({ name: gone.name, at, item: pipeDraft(gone) });
  }

  // Kept for fields (the XML view, section 18): each field a pipeline is kept for, and forgetting one.
  const kept = $derived(pipelines.list.flatMap((pipeline) => (pipeline.fields ?? []).map((field) => ({ pipeline, field }))));
  async function forgetField(id: string, field: string, files: string) {
    const list = pipelines.list.map((p) => {
      const draft = pipeDraft(p);
      return p.id !== id ? draft : { ...draft, fields: (p.fields ?? []).filter((f) => !(f.field === field && f.files === files)) };
    });
    // A chain that was kept for its fields alone, with no step, goes with its last field.
    await storePipes(list.filter((d) => d.steps.length > 0 || (d.fields?.length ?? 0) > 0));
  }

  // Images load from (the XML view, section 14): the hosts kept, read once.
  let hosts = $state<string[]>([]);
  $effect(() => {
    void imageHosts().then((h) => (hosts = h.hosts), () => {});
  });
  async function forgetHost(host: string) {
    try {
      hosts = (await setImageHosts({ hosts: hosts.filter((h) => h !== host) })).hosts;
    } catch (cause) {
      push({ text: `Could not forget ${host}: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  // Schemas (the XML view's section 11, the XSD design's 17): whether XML files are checked, and the files pointed to.
  let checking = $state(true);
  let pointed = $state<PointedSchema[]>([]);
  $effect(() => {
    void xmlCheck().then((c) => (checking = c.on), () => {});
    void xsdLocations().then((l) => (pointed = l.pointed), () => {});
  });
  async function flipCheck() {
    const next = !checking;
    try {
      checking = (await setXmlCheck({ on: next })).on;
    } catch (cause) {
      push({ text: `Could not change it: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }
  async function forgetPointed(at: number) {
    const gone = pointed[at];
    try {
      pointed = (await xsdSetLocations({ pointed: pointed.filter((_, i) => i !== at) })).pointed;
      forgetKeptSets();
      // A downloaded file goes with the last entry it answers.
      if (gone !== undefined && "url" in gone.to && !stillUsed(pointed, gone.to.sha256, -1)) await xsdForget(gone.to.sha256);
    } catch (cause) {
      push({ text: `Could not forget it: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }
  /** The address being downloaded again, while its press waits. */
  let again = $state<number | null>(null);
  /** *Download again*: one request to the address, the file kept under its new SHA-256, the old one gone if unused. */
  async function downloadAgain(at: number) {
    const p = pointed[at];
    if (p === undefined || !("url" in p.to)) return;
    const before = p.to.sha256;
    again = at;
    try {
      const d = await xsdFetch(p.to.url);
      pointed = (await xsdSetLocations({ pointed: withDownload(pointed, p.namespace, p.location, d) })).pointed;
      forgetKeptSets();
      if (d.sha256 !== before && !stillUsed(pointed, before, -1)) await xsdForget(before);
      push({ text: d.sha256 === before ? `${p.to.url} is as it was.` : `${p.to.url} changed; the new file answers from now on.` });
    } catch (cause) {
      push({ text: `Could not download it: ${ipcErrorMessage(cause)}`, tone: "err" });
    } finally {
      again = null;
    }
  }
  /** What a pointed reference answers with, in words: a file and its repository's name, or an address and its day. */
  const answeredBy = (p: PointedSchema) => ("url" in p.to ? `${p.to.url}, downloaded ${p.to.at}` : `${p.to.name ?? p.to.repo}: ${p.to.path}`);
  /** The files pointed to that the table draws: a list a person builds by hand, at most the row's own bound. */
  const POINTED_SHOWN = 500;

  // Command steps.
  let editingStep = $state<number | "new" | null>(null);
  let stepForm = $state({ name: "", command: "", timeout: "10" });
  let stepRefusal = $state<string | null>(null);
  let savingStep = $state(false);
  const stepWhy = $derived(
    needsWords([...(stepForm.name.trim() === "" ? ["the step's name"] : []), ...(stepForm.command.trim() === "" ? ["the command"] : [])]) ?? secondsWhy(stepForm.timeout),
  );

  const stepDraft = (s: CommandStep): CommandStepDraft => ({ id: s.id, name: s.name, command: s.command, timeout_secs: s.timeout_secs });

  function editStep(at: number | "new") {
    const s = at === "new" ? null : stepCommands.list[at]!;
    stepForm = { name: s?.name ?? "", command: s?.command ?? "", timeout: String(s?.timeout_secs ?? 10) };
    stepRefusal = null;
    editingStep = at;
  }

  async function storeSteps(list: CommandStepDraft[]): Promise<boolean> {
    try {
      await stepCommands.save(list);
      stepRefusal = null;
      return true;
    } catch (cause) {
      stepRefusal = ipcErrorMessage(cause);
      return false;
    }
  }

  async function saveStep() {
    if (editingStep === null || stepWhy !== null || savingStep) return;
    const timeout = Number.parseInt(stepForm.timeout, 10);
    const draft: CommandStepDraft = {
      id: editingStep === "new" ? null : stepCommands.list[editingStep]!.id,
      name: stepForm.name,
      command: stepForm.command,
      timeout_secs: Number.isFinite(timeout) ? timeout : null,
    };
    const list = stepCommands.list.map(stepDraft);
    if (editingStep === "new") list.push(draft);
    else list[editingStep] = draft;
    savingStep = true;
    if (await storeSteps(list)) {
      push({ text: `${editingStep === "new" ? "Added" : "Saved"} ${stepForm.name.trim()}` });
      // Asked for from a pipeline's *Add step*: the step it was making goes into that pipeline.
      const made = stepCommands.list.at(-1);
      if (editingStep === "new" && editingPipe !== null && made !== undefined) pipeForm.steps = [...pipeForm.steps, { step: "command", id: made.id }];
      editingStep = null;
    }
    savingStep = false;
  }

  // Named pipelines.
  let editingPipe = $state<number | "new" | null>(null);
  let pipeForm = $state<{ name: string; steps: PipeStep[] }>({ name: "", steps: [] });
  let pipeRefusal = $state<string | null>(null);
  let savingPipe = $state(false);
  // A pipeline saved with its renderer may be no step at all (#2983): *JSON view* alone.
  const pipeEnd = $derived(editingPipe === null || editingPipe === "new" ? undefined : pipelines.list[editingPipe]?.end);
  const pipeWhy = $derived(needsWords([...(pipeForm.name.trim() === "" ? ["a name"] : []), ...(pipeForm.steps.length === 0 && pipeEnd === undefined ? ["a step"] : [])]));

  // A pipeline's kept fields and renderer go with it (the XML view, section 18; #2983): a save here must not lose them.
  const pipeDraft = (p: NamedPipeline): NamedPipelineDraft => draftOf(p);
  /** The patterns whose default names pipeline `id`. */
  const usedBy = (id: string) => defaults.list.filter((d) => d.pipeline === id).map((d) => d.pattern);

  function editPipe(at: number | "new") {
    const p = at === "new" ? null : pipelines.list[at]!;
    pipeForm = { name: p?.name ?? "", steps: p ? [...p.steps] : [] };
    pipeRefusal = null;
    editingPipe = at;
  }

  async function storePipes(list: NamedPipelineDraft[]): Promise<boolean> {
    try {
      await pipelines.save(list);
      pipeRefusal = null;
      return true;
    } catch (cause) {
      pipeRefusal = ipcErrorMessage(cause);
      return false;
    }
  }

  async function savePipe() {
    if (editingPipe === null || pipeWhy !== null || savingPipe) return;
    // An edit keeps what the form does not show: the fields it is kept for and its renderer (#2983).
    const before = editingPipe === "new" ? null : pipeDraft(pipelines.list[editingPipe]!);
    const draft: NamedPipelineDraft = {
      ...(before ?? { id: null }),
      name: pipeForm.name,
      steps: $state.snapshot(pipeForm.steps),
    };
    const list = pipelines.list.map(pipeDraft);
    if (editingPipe === "new") list.push(draft);
    else list[editingPipe] = draft;
    savingPipe = true;
    if (await storePipes(list)) {
      push({ text: `${editingPipe === "new" ? "Added" : "Saved"} ${pipeForm.name.trim()}` });
      editingPipe = null;
    }
    savingPipe = false;
  }

  /** ↑ pressed twice moves one pipeline one place (the press rule): the order *Open with ›* lists them in after the last used (#2983). */
  const upHold = new PressHold();
  async function movePipeUp(at: number) {
    const list = pipelines.list.map(pipeDraft);
    if (at < 1 || at >= list.length || upHold.held()) return;
    upHold.hold("", 1000);
    const [moved] = list.splice(at, 1);
    list.splice(at - 1, 0, moved!);
    if (!(await storePipes(list))) upHold.release();
  }

  /** A file name the bar's menu reads extensions from: the first pattern that uses the pipeline, as a name. */
  const sampleName = (at: number | "new") => {
    const id = at === "new" ? null : (pipelines.list[at]?.id ?? null);
    const pattern = id === null ? undefined : usedBy(id)[0];
    return (pattern ?? "file").replace(/[*?]/g, "file");
  };
</script>

<div class="tf-stg-sec">
  <h2>Command steps</h2>
  <p class="tf-stg-p">
    Your own programs as pipeline steps: the step's input goes to the command on stdin and its output comes back on stdout. The
    command is an argument list, never run through a shell.
  </p>
  {#if stepCommands.list.length === 0}
    <p class="tf-dim">No command steps yet.</p>
  {:else}
    <table class="tf-tbl tf-rnd-tbl tf-rnd-steps">
      <thead><tr><th>Step</th><th>Command</th><th>Timeout</th><th><span class="tf-sr">Actions</span></th></tr></thead>
      <tbody>
        {#each stepCommands.list as s, at (s.id)}
          <tr>
            <td><b class="tf-cut" title={s.name}>{s.name}</b></td>
            <td class="tf-small"><TfCommand command={s.command} /></td>
            <td class="tf-small tf-nowrap">{secondsLabel(s.timeout_secs)}</td>
            <td class="tf-right">
              <button class="tf-btn tf-sm tf-ghost" aria-label="Edit {s.name}…" onclick={() => editStep(at)}>Edit…</button>
              <button class="tf-btn tf-sm tf-ghost tf-danger" aria-label="Remove {s.name}" onclick={() => void removeStep(at)}
                >Remove</button
              >
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
  <div class="tf-stg-acts tf-stg-gap"><button class="tf-btn tf-sm" onclick={() => editStep("new")}>Add a command step…</button></div>
  {#if stepRefusal !== null && editingStep === null}<p class="tf-stg-errt" role="alert">{stepRefusal}</p>{/if}
</div>

<div class="tf-stg-sec">
  <h2>Pipelines</h2>
  <p class="tf-stg-p">
    Named pipelines, saved from the file viewer, the value viewer or here, each with the renderer it ends in. A default above opens a pattern's files through one; editing it here changes
    every pattern that uses it.
  </p>
  {#if pipelines.list.length === 0}
    <p class="tf-dim">No pipelines yet: open a file, add a pipeline and save it as a default.</p>
  {:else}
    <table class="tf-tbl tf-rnd-tbl tf-rnd-pipes">
      <thead><tr><th>Pipeline</th><th>Steps</th><th>Default for</th><th><span class="tf-sr">Actions</span></th></tr></thead>
      <tbody>
        {#each pipelines.list as p, at (p.id)}
          {@const steps = [...p.steps.map((s) => stepName(s, stepCommands.list)), ...(p.end === undefined ? [] : [endWord(p.end)])].join(" → ")}
          <tr>
            <td><b class="tf-cut" title={p.name}>{p.name}</b></td>
            <td class="tf-small"><span class="tf-cut" title={steps}>{steps}</span></td>
            <td class="tf-small"><TfWords words={usedBy(p.id)} /></td>
            <td class="tf-right">
              <button class="tf-btn tf-sm tf-ghost" disabled={at === 0} title={at === 0 ? "It is first" : `Move ${p.name} up`} aria-label="Move {p.name} up" onclick={() => void movePipeUp(at)}>↑</button>
              <button class="tf-btn tf-sm tf-ghost" aria-label="Edit {p.name}…" onclick={() => editPipe(at)}>Edit…</button>
              <button class="tf-btn tf-sm tf-ghost tf-danger" aria-label="Remove {p.name}" onclick={() => void removePipe(at)}
                >Remove</button
              >
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
  <div class="tf-stg-acts tf-stg-gap"><button class="tf-btn tf-sm" onclick={() => editPipe("new")}>Add a pipeline…</button></div>
  {#if pipeRefusal !== null && editingPipe === null}<p class="tf-stg-errt" role="alert">{pipeRefusal}</p>{/if}
</div>

<div class="tf-stg-sec">
  <h2>Kept for fields</h2>
  <p class="tf-stg-p">
    Chains kept from the value viewer: every value whose names end as the field says, in the files the pattern takes, opens on the chain when you
    press its chip. Nothing is decoded by itself.
  </p>
  {#if kept.length === 0}
    <p class="tf-dim">None yet: look at a value in an XML file and press <i>Keep for this field…</i>.</p>
  {:else}
    <table class="tf-tbl tf-rnd-tbl">
      <thead><tr><th>Name</th><th>Field</th><th>In</th><th>Steps</th><th><span class="tf-sr">Actions</span></th></tr></thead>
      <tbody>
        {#each kept as k (`${k.pipeline.id}\n${k.field.field}\n${k.field.files}`)}
          {@const steps = k.pipeline.steps.map((s) => stepName(s, stepCommands.list)).join(" → ") || "no step"}
          <tr>
            <td><b class="tf-cut" title={k.pipeline.name}>{k.pipeline.name}</b></td>
            <td class="tf-small"><code class="tf-mono">{k.field.field}</code></td>
            <td class="tf-small"><code class="tf-mono">{k.field.files}</code></td>
            <td class="tf-small"><span class="tf-cut" title={steps}>{steps}</span></td>
            <td class="tf-right"><button class="tf-btn tf-sm tf-ghost" aria-label="Forget {k.pipeline.name} for {k.field.field}" onclick={() => void forgetField(k.pipeline.id, k.field.field, k.field.files)}>Forget</button></td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</div>

<div class="tf-stg-sec">
  <h2>Images load from</h2>
  <p class="tf-stg-p">Hosts whose images load when you open them, without asking first. knobas still loads nothing until you open an image.</p>
  {#if hosts.length === 0}
    <p class="tf-dim">None: an image at an address is offered, and loads when you press <i>Load it</i>.</p>
  {:else}
    <table class="tf-tbl tf-rnd-tbl">
      <thead><tr><th>Host</th><th><span class="tf-sr">Actions</span></th></tr></thead>
      <tbody>
        {#each hosts as host (host)}
          <tr>
            <td><code class="tf-mono">{host}</code></td>
            <td class="tf-right"><button class="tf-btn tf-sm tf-ghost" aria-label="Forget {host}" onclick={() => void forgetHost(host)}>Forget</button></td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</div>

<div class="tf-stg-sec">
  <h2>Schemas</h2>
  <div class="tf-stg-row">
    <label class="tf-stg-l" for="tf-xml-check"
      >Check an XML file against its schema when one is found<small>The XML view says where a document departs from its schema, at the end of the line, and lists what it found.</small></label
    >
    <div class="tf-stg-c">
      <button id="tf-xml-check" type="button" class="tf-stg-sw" role="switch" aria-checked={checking} aria-label="Check an XML file against its schema when one is found" onclick={() => void flipCheck()}><i></i></button>
    </div>
  </div>
  <p class="tf-stg-p">Schema files you pointed to, for a namespace and a location a schema or a document names and nothing in its repository answers.</p>
  {#if pointed.length === 0}
    <p class="tf-dim">None: where a file is not found here, <i>Point to a file…</i> keeps the answer here.</p>
  {:else}
    <table class="tf-tbl tf-rnd-tbl tf-rnd-schemas">
      <thead><tr><th>Namespace</th><th>Location</th><th>Answered by</th><th><span class="tf-sr">Actions</span></th></tr></thead>
      <tbody>
        {#each pointed.slice(0, POINTED_SHOWN) as p, i (`${p.namespace}\n${p.location}`)}
          <tr>
            <td>{#if p.namespace}<TfPath path={p.namespace} />{:else}<span class="tf-dim">no namespace</span>{/if}</td>
            <td>{#if p.location}<TfPath path={p.location} />{:else}<span class="tf-dim">(none)</span>{/if}</td>
            <td class="tf-small"><TfPath path={answeredBy(p)} /></td>
            <td class="tf-right">
              {#if "url" in p.to}<button class="tf-btn tf-sm tf-ghost" aria-label="Download {p.to.url} again" disabled={again !== null} onclick={() => void downloadAgain(i)}>{again === i ? "Downloading…" : "Download again"}</button>{/if}
              <button class="tf-btn tf-sm tf-ghost" aria-label="Forget the file for {p.namespace || p.location}" onclick={() => void forgetPointed(i)}>Forget</button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</div>

{#if editingPipe !== null}
  {@const opened = editingPipe}
  <TfDialog className="tf-dwide" title={opened === "new" ? "Add a pipeline" : `Edit ${pipelines.list[opened]?.name ?? ""}`} why={pipeWhy} onclose={() => (editingPipe = null)}>
    {#snippet body()}
      <form
        class="tf-formgrid"
        id="tf-ppl-form"
        onsubmit={(event) => {
          event.preventDefault();
          void savePipe();
        }}
      >
        <label for="tf-ppl-name">Pipeline name <small class="tf-req">required</small></label>
        <input id="tf-ppl-name" aria-label="Pipeline name" autocomplete="off" required bind:value={pipeForm.name} placeholder="Gzipped JSON" />
      </form>
      <TfFilePipeline
        steps={pipeForm.steps}
        path={sampleName(opened)}
        shownAs="Renderer"
        commands={stepCommands.list}
        onaddcommand={() => editStep("new")}
        onchange={(next) => (pipeForm.steps = next)}
        onreset={() => editPipe(opened)}
      />
      {#if pipeRefusal !== null}<p class="tf-dlg-note tf-stg-errt" role="alert">{pipeRefusal}</p>{/if}
    {/snippet}
    {#snippet footer()}
      <button class="tf-btn tf-ghost" onclick={() => (editingPipe = null)}>Cancel</button>
      <button class="tf-btn tf-primary" type="submit" form="tf-ppl-form" disabled={pipeWhy !== null || savingPipe}>{opened === "new" ? "Add pipeline" : "Save pipeline"}</button>
    {/snippet}
  </TfDialog>
{/if}

<!-- After the pipeline's dialog, which *Add step*'s *Add a command step…* opens this one over. -->
{#if editingStep !== null}
  <TfDialog title={editingStep === "new" ? "Add a command step" : `Edit ${stepCommands.list[editingStep]?.name ?? ""}`} why={stepWhy} onclose={() => (editingStep = null)}>
    {#snippet body()}
      <form
        class="tf-formgrid tf-sf-grid"
        id="tf-pst-form"
        onsubmit={(event) => {
          event.preventDefault();
          void saveStep();
        }}
      >
        <label for="tf-pst-name">Step name <small class="tf-req">required</small></label>
        <input id="tf-pst-name" aria-label="Step name" autocomplete="off" required bind:value={stepForm.name} placeholder="Decode protobuf" />
        <label for="tf-pst-cmd">Step command <small class="tf-req">required</small></label>
        <div class="tf-sf-c">
          <input id="tf-pst-cmd" aria-label="Step command" class="tf-mono" autocomplete="off" spellcheck="false" required bind:value={stepForm.command} placeholder="protoc --decode_raw" />
          <small class="tf-sf-help">Quotes group words. No shell: <span class="tf-mono">|</span> and <span class="tf-mono">$VAR</span> are plain text.</small>
        </div>
        <label for="tf-pst-time">Step timeout</label>
        <div class="tf-sf-c">
          <div class="tf-rnd-secs"><input id="tf-pst-time" class="tf-rnd-secn" type="number" min="1" max="120" bind:value={stepForm.timeout} /><span>seconds</span></div>
          <small class="tf-sf-help">1 to 120; the command is stopped after it.</small>
        </div>
      </form>
      {#if stepRefusal !== null}<p class="tf-dlg-note tf-stg-errt" role="alert">{stepRefusal}</p>{/if}
    {/snippet}
    {#snippet footer()}
      <button class="tf-btn tf-ghost" onclick={() => (editingStep = null)}>Cancel</button>
      <button class="tf-btn tf-primary" type="submit" form="tf-pst-form" disabled={stepWhy !== null || savingStep}>{editingStep === "new" ? "Add step" : "Save step"}</button>
    {/snippet}
  </TfDialog>
{/if}
