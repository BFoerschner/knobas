<!--
  **A loose file, drawn** (spec #2838, #2842, ADR-0069): the Code page's file drawing given a file in no repository, an
  integration server's message. Its bytes are read on the press that opened it (`reads.bytes`, a person's read), never
  before and never again while it stays open: a watch read that lands its list over it reads nothing here.

  - **The same drawing.** The leaf is the Code page's own dispatch (`TfFileDraw`), the path Settings' *Try it on* draws
    with, here with `from` filled (the JSON view's query, *Use as this file's pipeline*) and no repository: relative links
    and images, places in the address, the schema check and the JAR view stay off, and nothing on it opens a file.
  - **What it opens with** (`openLoose`): the default whose pattern takes its path best, as a file; else the renderer
    its content type names, and for a path with no ending the one its text shows (#2891); else what its path does. What
    the chain gave opens the same way, its content type kept where the chain changed the encoding alone. *Render as*
    switches as on the Code page. The content type is the one the list named when the file opened: one the source learns
    from the read and a watch read brings later redraws nothing under the reader.
  - **The pipeline bar** is the Code page's, and its failed step (`TfStepFailure`). A default that names a pipeline for its path runs it; *Pipeline* opens an
    empty one. The chain runs in the backend over the bytes it reads itself (`reads.piped`).
  - **Defaults kept for the page** (#2850, ADR-0059): the bar saves a chain as *Save as default for `<name>` in
    `<folder>`…* or *…in every folder…* (`looseSaves`), and *Render as*'s *Make default* saves a renderer, each scoped to
    the page (`reads.page`), so it takes that page's loose files and never a repository's file. Defaults with no scope take a loose file as they take a file. The bar
    says which default ran, and *on this page* for a scoped one.
  - ***Download*** (#2849, ADR-0059): what the chain gave, or the bytes as read where there is no chain, saved to the
    Downloads folder by the backend under the name the run gives, with the content type's ending where the chain gives
    none of its own and the type is known (`invoiceOut.xml`), and a count where an earlier file of the view has its path
    (`version`, #2891). The backend runs the chain again where it runs it here, so nothing decoded crosses back. Off while the
    chain runs and where it failed, saying why: the one press that writes a loose file's content to disk (ADR-0069).
    The value viewer's *Download* is the same save, under the name the value viewer gives. While *Compare with before*
    is drawn it still saves this version's output, not the comparison, and its title says so (#2869).
  - **The value viewer** (#2845): a value in the XML or JSON view opens in it as in a file, `Take` first, its chain run
    by `reads.piped` on the message's bytes. A chain kept for a field applies where its pattern takes the path.
  - ***Open with ›*** on the head (#2983): whatever the bar holds, the whole message opens in the value viewer
    through a saved pipeline, a fixed step or none, `Take` cutting all of its bytes.
  - ***Run…*** (#2851, ADR-0060 amended 2026-12-10), where the host says where its source is (`reads.runs`): the
    commands that read the whole file on stdin and hold no placeholder, run on what the chain gives, which the backend
    reads and runs itself, never on bytes this view holds.
  - **The offer** (`TfPipeOffer`): gunzip, unzstd, base64 or *Read as Windows-1252*, worked out from the bytes it holds
    before the file is drawn, so the line and the file land in one frame and nothing moves. Never applied without the
    press.
  - **The read's other outcomes** (#2843), each in its own words in the file's place: *too large*, with its size and
    whose limit (knobas' 50 MiB, or the source's own or its server's); *no longer there*; and *kept*, the file drawn as
    read under a line that says the server no longer has it and when the source kept it. A read that failed says why
    and offers *Read again*.
  - **The header keeps its room** (#2891): *Render as*, *Pipeline*, *Download* and *Run…* stay drawn and off while the
    next file is read, so stepping with `[` and `]` moves nothing. While a chain runs all but *Run…* are off: a command
    has the backend run the chain itself.
  - **Compare with before** (#2848): on a loose file that follows another (`before`), the header's *This version |
    Compare with before*. Pressed, the one before is read as this one is, through the same chain, and what the two gave
    is compared in the file's place (`TfLooseCompare`). Nothing is read for it before the press.
-->
<script lang="ts" module>
  import type { LooseAt, LooseFile, PipeRun, PipeStep } from "../../ipc/entity";
  import type { LooseGot } from "../../ipc/sources";

  /** What the viewer reads a loose file with: the page's source and the address its view answered for. */
  export interface LooseReads {
    /** What the views keep their state by for this source's loose files (`FileDrawFrom.id`). */
    readonly id: string;
    /** The adapter page it is read on, by its custom role: what a default saved here is kept for (#2850). */
    readonly page: string;
    bytes: (file: LooseFile) => Promise<LooseGot>;
    piped: (file: LooseFile, steps: PipeStep[]) => Promise<PipeRun>;
    /**
     * *Download* (#2849): what `steps` gave, saved to the Downloads folder by the backend under `name`, or the last
     * part of the name the run gives where there is none (the value viewer's names its own); answers the path. Absent,
     * no *Download* is drawn: a form's *View* of a message as edited (#2884) saves nothing of the edit.
     */
    save?: (file: LooseFile, steps: PipeStep[], name?: string, version?: number) => Promise<string>;
    /**
     * Where *Run…* runs a command on a loose file (#2851): its source's id and name, and the address the view answered
     * for (`null` while there is none). Absent, no *Run…* is drawn.
     */
    readonly runs?: { readonly source: string; readonly name: string; at: () => LooseAt | null } | undefined;
  }
</script>

<script lang="ts">
  import { onDestroy, untrack } from "svelte";

  import { jsonQueryOpen } from "../../ipc/api";
  import { folderRenderFrame } from "../../ipc/app";
  import { ipcErrorMessage } from "../../ipc";
  import { ipcCommands, type CommandPort } from "../../render/command";
  import { defaultPipeline, looseSaves, makeDefaultPattern, openLoose, typeAfter, withPipeline } from "../../render/defaults";
  import { rendererDefaults as appDefaults, saveAsDefault, type RendererDefaults } from "../../render/defaults.svelte";
  import { isBinary, pipedBytes, pipedFile, savedAs, sized, suggestion } from "../../render/pipeline";
  import { commandSteps as appCommandSteps, namedPipelines as appPipelines, type CommandSteps, type NamedPipelines } from "../../render/pipelines.svelte";
  import { allRenderers, type Renderer } from "../../render/registry";
  import { unreadWhy } from "./loose-unread";
  import { sideOfBytes, sideOfRun, unpiped, unread, type CompareSide } from "./loose-compare";
  import TfLooseCompare from "./TfLooseCompare.svelte";
  import { renderPort, type RenderPort } from "../../render/port";
  import type { OneOffTarget } from "../../ipc/oneoff";
  import TfRunMenu from "../oneoff/TfRunMenu.svelte";
  import { push } from "../../shell/toasts.svelte";
  import { stampLabel } from "../../time/format";
  import type { FileDrawFrom } from "./file-draw";
  import { opensArea } from "../context/thing";
  import { startsMarked, wholeFile, type OpenHow, type Opens } from "../../render/open-with";
  import TfPartViewer from "./TfPartViewer.svelte";
  import type { LookedAt } from "./TfValueViewer.svelte";
  import TfFileDraw from "./TfFileDraw.svelte";
  import TfFilePipeline from "./TfFilePipeline.svelte";
  import TfPipeOffer from "./TfPipeOffer.svelte";
  import TfRendererSwitch from "./TfRendererSwitch.svelte";
  import TfStepFailure from "./TfStepFailure.svelte";
  import TfPipeState from "./TfPipeState.svelte";
  import { pipeRun } from "../../render/pipe-run.svelte";

  let {
    file,
    before = null,
    version = 1,
    reads,
    copy = false,
    wrap = false,
    defaults = appDefaults,
    pipelines = appPipelines,
    stepCommands = appCommandSteps,
    commands = ipcCommands,
    frame = folderRenderFrame,
    render = renderPort(),
  }: {
    file: LooseFile;
    /** The loose file it follows (`file.follows`), where its list holds one: *Compare with before* compares the two. */
    before?: LooseFile | null;
    /** Its place from 1 among its view's files at its path (#2891): *Download* counts a later one's name. */
    version?: number;
    reads: LooseReads;
    /** Draw a *Copy* button in the header for non-binary text (#2973). */
    copy?: boolean;
    /** Draw a *Wrap* toggle in the header while Source's lines are drawn (#2973). */
    wrap?: boolean;
    defaults?: RendererDefaults;
    pipelines?: NamedPipelines;
    stepCommands?: CommandSteps;
    commands?: CommandPort;
    frame?: (document: string) => Promise<string>;
    render?: RenderPort;
  } = $props();

  let wrapped = $state(false);
  let copied = $state(false);
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(copiedTimer));
  async function copyText() {
    if (drawn === null || drawn.binary) return;
    try {
      await navigator.clipboard?.writeText(drawn.text);
      copied = true;
      clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => (copied = false), 2000);
    } catch (cause) {
      push({ text: `Could not copy it: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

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
  // As the list named it when the file opened (#2891): a source may learn it from this very read, and a watch read that
  // brought it would draw the open file anew.
  const contentType = $derived.by(() => {
    void key;
    return untrack(() => file.content_type ?? null);
  });
  /** What the byte read answered, as the viewer draws it. */
  function readOf({ read: got, bytes }: LooseGot): Read {
    if (got.outcome === "too_large") return { kind: "large", size: got.size, cap: got.cap };
    if (got.outcome === "gone") return { kind: "gone" };
    const binary = isBinary(bytes);
    return { kind: "read", bytes, binary, text: binary ? "" : new TextDecoder().decode(bytes), kept: got.outcome === "kept" ? got.at : null };
  }
  $effect(() => {
    void key;
    void again;
    read = { kind: "reading" };
    let live = true;
    // Untracked, the call too: it reads the address in front, so a press that leaves the tab would read the file again.
    untrack(() => reads.bytes(file)).then(
      (got) => live && (read = readOf(got)),
      (cause: unknown) => live && (read = { kind: "refused", why: ipcErrorMessage(cause) }),
    );
    return () => {
      live = false;
    };
  });

  // -- the pipeline ------------------------------------------------------------------------------------------------

  /** The default's pipeline for the file's path, where one names one. */
  const page = $derived(reads.page);
  const fromDefault = $derived(defaultPipeline(path, defaults.list, pipelines.list, page));
  /** The reader's steps for this file, `null` until they open or change the bar; the default's stand until then. */
  let edited = $state<PipeStep[] | null>(null);
  /** *Not now* pressed on this file's offer. */
  let notNow = $state(false);
  /** *Compare with before* pressed on this file. */
  let comparing = $state(false);
  $effect(() => {
    void key;
    edited = null;
    notNow = false;
    comparing = false;
  });
  const steps = $derived(edited ?? fromDefault?.pipeline.steps ?? null);
  const chain = $derived(steps !== null && steps.length > 0 ? steps : null);

  // Asked anew when the chain or the file's key changes, or on *Read again*, never when a watch landing brings the file
  // as a new object.
  const piped = pipeRun(() => {
    const now = chain;
    void key;
    void again;
    return now === null ? null : () => reads.piped(file, now);
  });
  const ran = $derived(piped.ran);
  const pipeRefused = $derived(piped.refused);
  const running = $derived(piped.running);
  const failure = $derived(piped.failure);

  // -- compare with before: the one it follows, read and run through the same chain on the press --------------------

  // As strings, for the reason `key` is: a watch read lands the list, and with it `before`, as new objects.
  const beforeKey = $derived(before?.key ?? null);
  const beforePath = $derived(before?.path ?? null);
  const beforeType = $derived.by(() => {
    void beforeKey;
    return untrack(() => before?.content_type ?? null);
  });
  /** Comparing, while the list still holds the one it follows: a watch read that drops it shows this version again. */
  const compared = $derived(comparing && beforeKey !== null);
  let earlier = $state.raw<CompareSide>({ kind: "reading" });
  /** A version's side with no chain over it: what its read gave, or why it gave none. */
  function sideOfRead(got: Read, named: string, type: string | null): CompareSide {
    if (got.kind === "reading") return { kind: "reading" };
    if (got.kind === "refused") return unread(got.why);
    return got.kind === "read" ? sideOfBytes(got.bytes, named, type) : unread(unreadWhy(got, named.slice(named.lastIndexOf("/") + 1)));
  }
  $effect(() => {
    if (!compared || beforeKey === null || beforePath === null) return;
    const [now, named, type] = [chain, beforePath, beforeType];
    earlier = { kind: "reading" };
    let live = true;
    const one = untrack(() => before);
    if (one === null) return;
    const asked: Promise<CompareSide> =
      now === null
        ? untrack(() => reads.bytes(one)).then(
            (got) => sideOfRead(readOf(got), named, type),
            (cause: unknown) => unread(ipcErrorMessage(cause)),
          )
        : untrack(() => reads.piped(one, now)).then((run) => sideOfRun(run, now, type), (cause: unknown) => unpiped(ipcErrorMessage(cause)));
    void asked.then((side) => live && (earlier = side));
    return () => {
      live = false;
    };
  });
  /** This file's side: what it read, or what its chain gave. */
  const later = $derived.by((): CompareSide => {
    if (chain === null || read.kind !== "read") return sideOfRead(read, path, contentType);
    if (pipeRefused !== null) return unpiped(pipeRefused);
    return ran === null ? { kind: "reading" } : sideOfRun(ran, chain, contentType);
  });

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
  const opened = $derived(drawn === null ? null : openLoose(drawn, typeAfter(chain ?? [], contentType), allRenderers(), defaults.list, page));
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
  /** The bytes drawn, for the leaves that read bytes (a PDF, an image): as read, or what the chain gave (#2901). */
  const drawnBytes = $derived.by(() => {
    if (drawn !== null && drawn !== asRead && ran !== null && ran.outcome === "done") {
      const done = ran;
      return { read: () => Promise.resolve(pipedBytes(done)), size: drawn.size };
    }
    if (drawn === null || drawn !== asRead || read.kind !== "read") return null;
    const bytes = read.bytes;
    return { read: () => Promise.resolve(bytes), size: bytes.length };
  });
  const switchPattern = $derived(opened === null || drawn === null ? "" : makeDefaultPattern(opened, drawn.path));

  // -- the header's room (#2891) -----------------------------------------------------------------------------------

  /** Nothing of the file is drawn yet: it is being read, or its chain runs. */
  const waiting = $derived(read.kind === "reading" || (read.kind === "read" && running));
  /** What the switch draws from, where a renderer takes the file, and whether *Pipeline* stands; `null` with no file read. */
  const head = $derived(
    waiting || read.kind !== "read"
      ? null
      : { picker: opened === null || shown === null ? null : { opened, shown, pattern: switchPattern }, pipeline: steps === null && offer === null },
  );
  /** The last file's, kept while the next one is read, off. */
  let lastHead = $state.raw<typeof head>(null);
  $effect(() => {
    if (head !== null) lastHead = head;
  });
  const heading = $derived(head ?? (waiting ? lastHead : null));

  async function makeDefault(chosen: Renderer) {
    // A default made on a loose file is kept for its page (story 38), as the bar's saves are: a repository's file is untouched.
    if (await saveAsDefault((list) => defaults.save(list), defaults.list, switchPattern, chosen, page)) switched = null;
  }

  /** The bar's steps saved as named pipeline `name`, the default for `pattern` on this page (#2850). */
  async function savePipeline(name: string, pattern: string) {
    const chain = $state.snapshot(edited ?? []);
    try {
      const stored = await pipelines.save(savedAs(pipelines.list, name, chain));
      const id = stored.find((p) => p.name.toLowerCase() === name.toLowerCase())?.id;
      if (id === undefined) throw new Error(`${name} was not stored`);
      await defaults.save(withPipeline(defaults.list, pattern, id, page));
      edited = null;
    } catch (cause) {
      push({ text: `Could not save the pipeline: ${ipcErrorMessage(cause)}`, tone: "err" });
      throw cause;
    }
  }

  /** *Save pipeline…* (#2983): the bar's steps saved by a name alone, with the renderer drawing their output. */
  async function savePipelineNamed(name: string) {
    const chain = $state.snapshot(edited ?? []);
    try {
      await pipelines.save(savedAs(pipelines.list, name, chain, shown?.id ?? null));
      push({ text: `Saved as ${name}.` });
    } catch (cause) {
      push({ text: `Could not save the pipeline: ${ipcErrorMessage(cause)}`, tone: "err" });
      throw cause;
    }
  }

  /** Why *Download* is off, or `null` where it can be pressed. */
  const notSaved = $derived.by((): string | null => {
    if (read.kind === "reading") return "The file is still being read";
    if (read.kind !== "read") return "Nothing was read: nothing to save";
    if (running) return "The pipeline is still running";
    if (failure !== null) return `Step ${failure.index + 1}, ${failure.name}, failed: nothing to save`;
    return pipeRefused === null ? null : "The pipeline could not read the file: nothing to save";
  });
  async function download() {
    const save = reads.save;
    if (save === undefined) return;
    try {
      const saved = await save(file, $state.snapshot(chain) ?? [], undefined, version);
      push({ text: `Saved ${saved.slice(Math.max(saved.lastIndexOf("/"), saved.lastIndexOf("\\")) + 1)} to Downloads` });
    } catch (cause) {
      push({ text: `Could not save it: ${ipcErrorMessage(cause)}`, tone: "err" });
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
    pipeline: (_path, step) => (edited = [...(steps ?? []), step]),
    // The value viewer (#2845, ADR-0059): `Take` first, run where the message's chain runs, on the bytes the backend
    // reads itself. Its *Download* (#2849) is the loose file's own save, under the name the value viewer gives it.
    get values() {
      // The key alone is read here: a watch landing brings the list as new objects (#2842).
      void key;
      const of = untrack(() => file);
      return (inFile: string) => {
        const named = { ...of, path: inFile };
        const save = reads.save;
        return { run: (chain: PipeStep[]) => reads.piped(named, chain), save: save === undefined ? null : (chain: PipeStep[], name: string) => save(named, chain, name) };
      };
    },
  };

  /** The whole message opened from its head (#2983), and the run it opened with. */
  let headOpened = $state<{ value: LookedAt; how: OpenHow; ports: NonNullable<ReturnType<NonNullable<FileDrawFrom["values"]>>> } | null>(null);
  /** The whole message as read: all of its bytes, whatever the bar holds, since its `Take` cuts the message. */
  function headParts(): Opens[] {
    const values = from.values;
    if (read.kind !== "read" || values === null) return [];
    const bytes = read.bytes;
    const ports = values(path);
    const value: LookedAt = { ...wholeFile(bytes.length, startsMarked(bytes)), read: "bytes", name, field: null, length: bytes.length, fileName: null, line: null };
    return [{ what: "the file", open: (how) => (headOpened = { value, how, ports }) }];
  }

  const cut = $derived(path.lastIndexOf("/") + 1);
  const name = $derived(path.slice(cut));

  /** The size the header says: the bytes read, else what the read or the view knows. */
  const size = $derived(read.kind === "read" ? read.bytes.length : read.kind === "large" && read.size !== null ? read.size : (file.size ?? null));

  /** The facts after its path: its size and its content type, each where it is known. */
  const facts = $derived([size === null ? null : sized(size), contentType].filter((fact) => fact !== null).join(" · "));

  /** What *Run…* runs on: the file by its source and key, through the chain shown, read by the backend itself. */
  const runTarget = $derived.by((): OneOffTarget | null => {
    const runs = reads.runs;
    const at = runs?.at() ?? null;
    if (runs === undefined || at === null) return null;
    return { kind: "loose", source_id: runs.source, at, file, steps: chain ?? [] };
  });
</script>

<article class={["tf-fileview tf-loose", { "tf-loose-wrap": wrap && wrapped }]} data-shows={shown?.id ?? read.kind}>
  <header {@attach opensArea(headParts)}>
    <span class="tf-p">{#if cut > 0}<span class="tf-pdir">{path.slice(0, cut)}</span>{/if}{path.slice(cut)}</span>
    <span class="tf-dim tf-small tf-fmeta" title={facts}>{facts}</span>
    <span class="tf-trail">
      {#if before !== null}
        <span class="tf-seg" role="group" aria-label="Show">
          <button type="button" aria-pressed={!comparing} onclick={() => (comparing = false)}>This version</button>
          <button type="button" aria-pressed={comparing} onclick={() => (comparing = true)}>Compare with before</button>
        </span>
      {/if}
      {#if heading !== null && heading.picker !== null}
        <TfRendererSwitch {...heading.picker} off={head === null} onpick={(r) => (switched = r.id)} onmakedefault={(r) => void makeDefault(r)} />
      {/if}
      {#if wrap && shown?.id === "source"}
        <button type="button" class="tf-btn tf-sm" aria-pressed={wrapped} disabled={head === null} onclick={() => (wrapped = !wrapped)}>Wrap</button>
      {/if}
      {#if heading !== null && heading.pipeline}
        <button type="button" class="tf-btn tf-sm" disabled={head === null} bind:this={pipeFace} onclick={() => (edited = [])}>Pipeline</button>
      {/if}
      {#if copy}
        <button type="button" class="tf-btn tf-sm" disabled={drawn === null || drawn.binary} onclick={() => void copyText()}>{copied ? "Copied" : "Copy"}</button>
      {/if}
      {#if reads.save !== undefined}
        <button type="button" class="tf-btn tf-sm" disabled={notSaved !== null} title={notSaved ?? (compared ? "Save this version's output to Downloads" : "Save what it shows to Downloads")} onclick={() => void download()}>Download</button>
      {/if}
      {#if runTarget !== null && reads.runs !== undefined}
        <TfRunMenu entityId={reads.runs.source} repo={reads.runs.name} target={runTarget} checkout={null} off={read.kind === "reading" ? "The file is still being read" : read.kind !== "read" ? "Nothing was read to run a command on" : null} />
      {/if}
    </span>
  </header>
  {#if read.kind === "read"}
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
        saved={edited === null && fromDefault !== null
          ? { name: fromDefault.pipeline.name, pattern: fromDefault.scope === null ? fromDefault.pattern : `${fromDefault.pattern} on this page` }
          : null}
        saves={looseSaves(path)}
        savedName={fromDefault?.pipeline.name ?? ""}
        onsave={savePipeline}
        onsavename={savePipelineNamed}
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
        <TfStepFailure {failure} {steps} commands={stepCommands.list} />
      {:else}
        <TfPipeState what="the file" refused={pipeRefused} />
      {/if}
    {/if}
  {/if}
  <!-- The comparison stands in the file's place whatever this version's read did, so a side refused is named there
       with its reason (#2848); the bar above stays put as it is toggled. -->
  {#if compared}
    <TfLooseCompare {path} before={earlier} after={later} />
  {:else if read.kind === "reading"}
    <p class="tf-empty tf-dim tf-fpad" role="status">Reading {name}…</p>
  {:else if read.kind === "refused"}
    <div class="tf-banner tf-err tf-loose-why" role="alert">
      <span>Could not read {name}: {read.why}</span>
      <button type="button" class="tf-btn tf-sm" onclick={() => (again += 1)}>Read again</button>
    </div>
  {:else if read.kind === "large" || read.kind === "gone"}
    <p class="tf-banner tf-info tf-loose-why" role="status">{unreadWhy(read, name)}</p>
  {:else if drawn === null && chain !== null && failure === null && pipeRefused === null}
    <TfPipeState what="the file" running={chain} commands={stepCommands.list} pad />
  {:else if drawn !== null}
    <TfFileDraw {drawn} renderer={shown} bytes={drawnBytes} {render} {commands} {frame} room=".tf-loose" {from} />
  {/if}
</article>
{#if headOpened !== null}
  {#key headOpened}
    <TfPartViewer value={headOpened.value} how={headOpened.how} {path} ports={headOpened.ports} {render} onclose={() => (headOpened = null)} />
  {/key}
{/if}
