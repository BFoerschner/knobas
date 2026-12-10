<!--
  **A loose file, drawn** (spec #2838, #2842, ADR-0069): the Code page's file drawing given a file in no repository, an
  integration server's message. Its bytes are read on the press that opened it (`reads.bytes`, a person's read), never
  before and never again while it stays open: a watch read that lands its list over it reads nothing here.

  - **The same drawing.** The leaf is the Code page's own dispatch (`TfFileDraw`), the path Settings' *Try it on* draws
    with, here with `from` filled (the JSON view's query, *Use as this file's pipeline*) and no repository: relative links
    and images, places in the address, the schema check and the JAR view stay off, and nothing on it opens a file.
  - **What it opens with** (`openLoose`): the default whose pattern takes its path best, as a file; else the renderer
    its content type names; else what its path does. *Render as* switches as on the Code page.
  - **The pipeline bar** is the Code page's. A default that names a pipeline for its path runs it; *Pipeline* opens an
    empty one. The chain runs in the backend over the bytes it reads itself (`reads.piped`).
  - **The offer** (`TfPipeOffer`): gunzip, unzstd, base64 or *Read as Windows-1252*, worked out from the bytes it holds
    before the file is drawn, so the line and the file land in one frame and nothing moves. Never applied without the
    press.
  - **The read's other outcomes** (#2843), each in its own words in the file's place: *too large*, with its size and
    whose limit (knobas' 50 MiB, or the source's own or its server's); *no longer there*; and *kept*, the file drawn as
    read under a line that says the server no longer has it and when the source kept it. A read that failed says why
    and offers *Read again*.
-->
<script lang="ts" module>
  import type { LooseFile, PipeRun, PipeStep } from "../../ipc/entity";
  import type { LooseGot } from "../../ipc/sources";

  /** What the viewer reads a loose file with: the page's source and the address its view answered for. */
  export interface LooseReads {
    /** What the views keep their state by for this source's loose files (`FileDrawFrom.id`). */
    readonly id: string;
    bytes: (file: LooseFile) => Promise<LooseGot>;
    piped: (file: LooseFile, steps: PipeStep[]) => Promise<PipeRun>;
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";

  import { jsonQueryOpen } from "../../ipc/api";
  import { folderRenderFrame } from "../../ipc/app";
  import { ipcErrorMessage } from "../../ipc";
  import { ipcCommands, type CommandPort } from "../../render/command";
  import { defaultPipeline, makeDefaultPattern, openLoose, openWith, withDefault } from "../../render/defaults";
  import { rendererDefaults as appDefaults, type RendererDefaults } from "../../render/defaults.svelte";
  import { inputOf, pipedFile, sized, stepName, suggestion } from "../../render/pipeline";
  import { commandSteps as appCommandSteps, namedPipelines as appPipelines, type CommandSteps, type NamedPipelines } from "../../render/pipelines.svelte";
  import { allRenderers, type Renderer } from "../../render/registry";
  import { renderPort, type RenderPort } from "../../render/port";
  import { push } from "../../shell/toasts.svelte";
  import { stampLabel } from "../../time/format";
  import type { FileDrawFrom } from "./file-draw";
  import TfFileDraw from "./TfFileDraw.svelte";
  import TfFilePipeline from "./TfFilePipeline.svelte";
  import TfPipeOffer from "./TfPipeOffer.svelte";
  import TfRendererSwitch from "./TfRendererSwitch.svelte";

  let {
    file,
    reads,
    defaults = appDefaults,
    pipelines = appPipelines,
    stepCommands = appCommandSteps,
    commands = ipcCommands,
    frame = folderRenderFrame,
    render = renderPort(),
  }: {
    file: LooseFile;
    reads: LooseReads;
    defaults?: RendererDefaults;
    pipelines?: NamedPipelines;
    stepCommands?: CommandSteps;
    commands?: CommandPort;
    frame?: (document: string) => Promise<string>;
    render?: RenderPort;
  } = $props();

  // -- the read: once per file opened -----------------------------------------------------------------------------

  type Read =
    | { kind: "reading" }
    | { kind: "read"; bytes: Uint8Array; text: string; binary: boolean; kept: string | null }
    | { kind: "large"; size: number | null; cap: number | null }
    | { kind: "gone" }
    | { kind: "refused"; why: string };
  let read = $state.raw<Read>({ kind: "reading" });
  /** Pressed *Read again*: the read runs anew. */
  let again = $state(0);
  // The key and the path as strings: a watch read lands its list as new objects, and an effect that read `file` itself
  // would run again on every landing, its pipeline reading the bytes from the source again.
  const key = $derived(file.key);
  const path = $derived(file.path);
  const contentType = $derived(file.content_type ?? null);
  $effect(() => {
    void key;
    void again;
    read = { kind: "reading" };
    let live = true;
    untrack(() => reads)
      .bytes(untrack(() => file))
      .then(
        ({ read: got, bytes }) => {
          if (!live) return;
          if (got.outcome === "too_large") read = { kind: "large", size: got.size, cap: got.cap };
          else if (got.outcome === "gone") read = { kind: "gone" };
          else {
            // A NUL byte is what makes a file binary, as the backend tells one (`file_text::is_binary`).
            const binary = bytes.includes(0);
            read = { kind: "read", bytes, binary, text: binary ? "" : new TextDecoder().decode(bytes), kept: got.outcome === "kept" ? got.at : null };
          }
        },
        (cause: unknown) => live && (read = { kind: "refused", why: ipcErrorMessage(cause) }),
      );
    return () => {
      live = false;
    };
  });

  // -- the pipeline ------------------------------------------------------------------------------------------------

  /** The default's pipeline for the file's path, where one names one. */
  const fromDefault = $derived(defaultPipeline(path, defaults.list, pipelines.list));
  /** The reader's steps for this file, `null` until they open or change the bar; the default's stand until then. */
  let edited = $state<PipeStep[] | null>(null);
  /** *Not now* pressed on this file's offer. */
  let notNow = $state(false);
  $effect(() => {
    void key;
    edited = null;
    notNow = false;
  });
  const steps = $derived(edited ?? fromDefault?.pipeline.steps ?? null);
  const chain = $derived(steps !== null && steps.length > 0 ? steps : null);

  let ran = $state.raw<PipeRun | null>(null);
  let pipeRefused = $state<string | null>(null);
  $effect(() => {
    const now = chain;
    void key;
    ran = null;
    pipeRefused = null;
    if (now === null) return;
    let live = true;
    untrack(() => reads)
      .piped(
        untrack(() => file),
        now,
      )
      .then(
        (answer) => live && (ran = answer),
        (cause: unknown) => live && (pipeRefused = ipcErrorMessage(cause)),
      );
    return () => {
      live = false;
    };
  });
  const running = $derived(chain !== null && ran === null && pipeRefused === null);
  const failure = $derived(ran !== null && ran.outcome === "failed" ? ran.failure : null);

  // -- the offer, from the bytes in hand, before the file is drawn --------------------------------------------------

  const offer = $derived(read.kind === "read" && steps === null && !notNow ? suggestion(read, read.bytes) : null);
  let offerFace = $state<HTMLButtonElement | null>(null);
  let pipeFace = $state<HTMLButtonElement | null>(null);

  // -- what is drawn -------------------------------------------------------------------------------------------------

  /** The file as read, one object for as long as its bytes stand: what `from.asRead` knows it by. */
  const asRead = $derived(read.kind === "read" ? { path, text: read.text, binary: read.binary, size: read.bytes.length } : null);
  const drawn = $derived.by(() => {
    if (chain === null) return asRead;
    return ran !== null && ran.outcome === "done" ? pipedFile(ran) : null;
  });
  const opened = $derived(
    drawn === null ? null : drawn === asRead ? openLoose(drawn, contentType, allRenderers(), defaults.list) : openWith(drawn, allRenderers(), defaults.list),
  );
  /** The renderer picked in the header's switch, for this file. */
  let switched = $state<string | null>(null);
  $effect(() => {
    void key;
    switched = null;
  });
  const shown = $derived.by((): Renderer | null => {
    if (opened === null) return null;
    return opened.offered.find((r) => r.id === switched) ?? opened.renderer;
  });
  /** The bytes as read, for the leaves that read bytes (a PDF, an image): never under a pipeline's output. */
  const drawnBytes = $derived.by(() => {
    if (drawn === null || drawn !== asRead || read.kind !== "read") return null;
    const bytes = read.bytes;
    return { read: () => Promise.resolve(bytes), size: bytes.length };
  });
  const switchPattern = $derived(opened === null || drawn === null ? "" : makeDefaultPattern(opened, drawn.path));

  async function makeDefault(chosen: Renderer) {
    try {
      await defaults.save(withDefault(defaults.list, switchPattern, chosen.id));
      switched = null;
    } catch (cause) {
      push({ text: `Could not make ${chosen.name} the default: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  /** Where it came from (#2840): its source and key. No repository, so nothing here opens a file. */
  const from: FileDrawFrom = {
    get id() {
      return `${reads.id}/${key}`;
    },
    sha: null,
    asRead: (now) => now === asRead,
    query: (doc) => jsonQueryOpen({ text: doc.text }),
    pipeline: (_path, filter) => (edited = [...(steps ?? []), { step: "jq", filter }]),
    values: null,
  };

  const cut = $derived(path.lastIndexOf("/") + 1);
  const name = $derived(path.slice(cut));
  /** The size the header says: the bytes read, else what the read or the view knows. */
  const size = $derived(read.kind === "read" ? read.bytes.length : read.kind === "large" && read.size !== null ? read.size : (file.size ?? null));
</script>

<article class="tf-fileview tf-loose" data-shows={shown?.id ?? read.kind}>
  <header>
    <span class="tf-p">{#if cut > 0}<span class="tf-pdir">{path.slice(0, cut)}</span>{/if}{path.slice(cut)}</span>
    <span class="tf-dim tf-small tf-fmeta">{size !== null ? sized(size) : ""}{file.content_type !== undefined ? ` · ${file.content_type}` : ""}</span>
    <span class="tf-trail">
      {#if opened !== null && shown !== null}
        <TfRendererSwitch {opened} {shown} pattern={switchPattern} onpick={(r) => (switched = r.id)} onmakedefault={(r) => void makeDefault(r)} />
      {/if}
      {#if steps === null && offer === null && read.kind === "read"}
        <button type="button" class="tf-btn tf-sm" bind:this={pipeFace} onclick={() => (edited = [])}>Pipeline</button>
      {/if}
    </span>
  </header>
  {#if read.kind === "reading"}
    <p class="tf-empty tf-dim tf-fpad" role="status">Reading {name}…</p>
  {:else if read.kind === "refused"}
    <div class="tf-banner tf-err tf-loose-why" role="alert">
      <span>Could not read {name}: {read.why}</span>
      <button type="button" class="tf-btn tf-sm" onclick={() => (again += 1)}>Read again</button>
    </div>
  {:else if read.kind === "large"}
    {@const over = read.cap !== null ? `more than knobas reads of a loose file (${sized(read.cap)})` : "more than the source hands over (its own limit or its server's)"}
    <p class="tf-banner tf-info tf-loose-why" role="status">Not read: {name} is {read.size !== null ? `${sized(read.size)}, ` : ""}{over}.</p>
  {:else if read.kind === "gone"}
    <p class="tf-banner tf-info tf-loose-why" role="status">{name} is no longer on the server, and nothing kept it.</p>
  {:else}
    {#if read.kept !== null}
      <p class="tf-banner tf-info tf-loose-kept" role="status">The server no longer has {name}. This is the copy the source kept {stampLabel(read.kept)}.</p>
    {/if}
    {#if offer !== null}
      {@const step = offer.step}
      <TfPipeOffer
        {offer}
        bind:face={offerFace}
        onapply={() => (edited = [step])}
        onnotnow={() => {
          notNow = true;
        }}
      />
    {/if}
    {#if steps !== null}
      <TfFilePipeline
        {steps}
        commands={stepCommands.list}
        saved={edited === null && fromDefault !== null ? { name: fromDefault.pipeline.name, pattern: fromDefault.pattern } : null}
        {path}
        shownAs={shown?.name ?? "Source"}
        failedAt={failure?.index ?? null}
        {running}
        onchange={(next) => (edited = next)}
        onreset={() => (edited = fromDefault === null ? [] : null)}
        onclose={fromDefault === null ? () => (edited = null) : null}
        closeTo={() => pipeFace ?? offerFace}
        edited={edited !== null}
      />
      {#if failure !== null}
        <div class="tf-stepfail" role="alert">
          <b>Step {failure.index + 1}, {failure.name}, failed.</b>
          <div class="tf-sfcols">
            <div><b>What it said</b><pre>{failure.error}</pre></div>
            <div><b>Its input, {inputOf(steps, failure.index, stepCommands.list)}, {sized(failure.input.size)}</b><pre>{failure.input.head}</pre></div>
          </div>
        </div>
      {:else if pipeRefused !== null}
        <div class="tf-banner tf-err" role="alert">The pipeline could not read the file: {pipeRefused}</div>
      {/if}
    {/if}
    {#if drawn === null && chain !== null && failure === null && pipeRefused === null}
      <p class="tf-empty tf-dim tf-fpad" role="status">Running {chain.map((s) => stepName(s, stepCommands.list)).join(" → ")}…</p>
    {:else if drawn !== null}
      <TfFileDraw {drawn} renderer={shown} bytes={drawnBytes} {render} {commands} {frame} room=".tf-loose" {from} />
    {/if}
  {/if}
</article>
