<!--
  **The value viewer** (the XML view's design, 2026-11-23, sections 15 to 19; ADR-0059): the file viewer's dialog
  opened on a value of a file (an element's text, an attribute), with the pipeline bar on top, `value → step → step →
  renderer`, and under it what came out, drawn by that renderer.

  - **A value pipeline is a file pipeline** whose first step, `Take`, cuts the value out of the file in the backend:
    the web view names a byte range, never the value. It runs where the steps run, under their caps, and is kept as
    they are, in memory.
  - **The chain is knobas's guess, a kept one, or the person's.** One line under the bar says what went in and what
    came out, in sizes, and why knobas guessed what it did. A change runs at once; the bar, the line and the stage each
    hold their room.
  - **The bytes decide** where the person names no renderer: a PNG is drawn as an image whatever was said beside it.
  - **Nothing decoded is trusted.** An image is an `<img>` from a blob, which runs no script, dropped when the dialog
    closes; a PDF is pdf.js with scripting off; text is lines. **Nothing is written** unless the person presses
    *Download*.
  - **Keep for this field…** keeps the chain as a named pipeline for every field whose names end the same way, in the
    files a pattern takes.
  - **Save pipeline…** (#2983) saves the chain and the renderer it ends in by a name alone. A chain opened with a saved
    pipeline and changed is saved over it or as a new one, and the form says first what else uses the old one.

  - **Level under level** (#2983): what came out is drawn by the JSON or XML view (`TfDocView`, its inline form) or by
    Source's lines, with their right-click, so a part of it opens one more viewer over this one. That one's steps run
    after this one's `Take` and chain (`nestedPorts`), so its `Take` cuts from this output, as the backend gave it: the
    view lays a one-line JSON out itself and keeps its values' places the text's. Its head says the way down, each
    level's part and chain, and a part pressed closes every viewer above that level; `Esc` closes the top one only.
    *Keep for this field…* and *Save pipeline…* keep a level's own steps, never a `Take`.

  It belongs to no renderer: the XML view opens it, and Source opens it on a selection.
-->
<script lang="ts" module>
  /** A value to look at: where it is, what it is called, and what is said of it. */
  export interface LookedAt {
    from: number;
    to: number;
    read: "bytes" | "xml_text" | "xml_attribute" | "json_string";
    /** Its name as the file writes it (`MIME_DATA`, `@href`), or what it is (*The selection*). */
    name: string;
    /** The names down to it, no positions; `null` where it is no field (a selection). */
    field: string | null;
    /** How long it is, in characters. */
    length: number;
    /** A name the document gives beside it, for *Download*. */
    fileName: string | null;
    /** Its line, for the title's line. */
    line: number | null;
    /** A JSON value's path in what it was cut from (`data[0].value`): the way down names it so (#2983). */
    jsonPath?: string;
  }
</script>

<script lang="ts">
  import "../css/xml.css";

  import TfDialog from "../settings/TfDialog.svelte";
  import TfValueKeep from "./TfValueKeep.svelte";
  import TfValueSave from "./TfValueSave.svelte";
  import TfFilePipeline from "./TfFilePipeline.svelte";
  import TfPdf from "./TfPdf.svelte";
  import TfLines, { type TextCut } from "../code/TfLines.svelte";
  import Self from "./TfValueViewer.svelte";
  import { docViewModule } from "./doc/doc-module";
  import { nestedPorts, textBytes, viewerStart, type OpenHow, type Opens, type WayLevel } from "../../render/open-with";
  import { layers as sharedLayers, type Layers } from "../layers.svelte";
  import { push } from "../../shell/toasts.svelte";
  import { ipcErrorMessage } from "../../ipc";
  import type { CommandStep, NamedPipeline } from "../../ipc/app";
  import type { PipeRun, PipeStep } from "../../ipc/entity";
  import { freeName, savedAs, sized, stepName, usesOf } from "../../render/pipeline";
  import { rendererDefaults } from "../../render/defaults.svelte";
  import type { RenderPort } from "../../render/port";
  import { END_WORDS, endFor, endOf, sizeWord, sniffBytes, type End, type Guess } from "../../render/value-guess";
  import { offeredField } from "../../render/value-kept";

  let {
    value,
    path,
    guess = null,
    kept = null,
    first = null,
    named = null,
    defaults = rendererDefaults.list,
    pipelines,
    commands = [],
    run,
    save,
    keep,
    render,
    layers = sharedLayers,
    way = [],
    onclose,
  }: {
    value: LookedAt;
    /** The file's path: the kept chain's pattern offers its ending. */
    path: string;
    /** What knobas took the value for, where it took it for something. */
    guess?: Guess | null;
    /** The chain kept for this field, where one is. */
    kept?: { pipeline: NamedPipeline; end: string } | null;
    /** A chain to start on that is neither: a right-click's *Open with ›* fixed step, or none (#2983). */
    first?: { steps: PipeStep[]; end: End | null } | null;
    /** A saved pipeline to start on: a right-click's *Open with › ⟨name⟩* (#2983). */
    named?: NamedPipeline | null;
    /** The defaults per file pattern: what else uses a saved pipeline, said before it is changed. */
    defaults?: readonly { pattern: string; pipeline: string | null }[];
    /** The named pipelines: *Keep* adds to them. */
    pipelines: readonly NamedPipeline[];
    commands?: readonly CommandStep[];
    /** Runs `steps` over the file: the value pipeline, `Take` first. */
    run: (steps: PipeStep[]) => Promise<PipeRun>;
    /** *Download*: the output saved to Downloads as `name`; answers the path. `null` where nothing saves it: no *Download*. */
    save: ((steps: PipeStep[], name: string) => Promise<string>) | null;
    /** Stores the named pipelines; answers them as stored. */
    keep: (list: ReturnType<typeof savedAs>) => Promise<unknown>;
    render: RenderPort;
    layers?: Layers;
    /** The levels under this one, the file's first (#2983): its head's way down. None: this is the first. */
    way?: readonly WayLevel[];
    onclose: () => void;
  } = $props();

  const RENDERERS = END_WORDS;

  // svelte-ignore state_referenced_locally
  const start: { steps: PipeStep[]; end: End | "auto" | null } =
    named !== null
      ? { steps: named.steps, end: endOf(named.end) }
      : kept !== null
        ? { steps: kept.pipeline.steps, end: kept.end as End }
        : first !== null
          ? first
          : guess !== null
            ? { steps: guess.steps, end: guess.end }
            : { steps: [] as PipeStep[], end: "text" as End };
  let steps = $state<PipeStep[]>([...start.steps]);
  /** The renderer the person picked, or the one the chain started with; `auto` lets the bytes decide. */
  let picked = $state<End | "auto">(start.end ?? "auto");
  /** Where the chain came from, as the bar says it. */
  // svelte-ignore state_referenced_locally
  let origin = $state<"named" | "kept" | "guess" | "given" | "edited" | "none">(named !== null ? "named" : kept !== null ? "kept" : first !== null ? "given" : guess !== null ? "guess" : "none");
  /** The name the chain is kept under: the field's kept chain, or the one kept from this dialog (the prop is as it opened). */
  // svelte-ignore state_referenced_locally
  let keptName = $state<string | null>(named?.name ?? kept?.pipeline.name ?? null);
  /** The saved pipeline the chain stands for, and what it holds as saved: a change to the chain is told by it (#2983). */
  // svelte-ignore state_referenced_locally
  let tied = $state<{ id: string; name: string; steps: PipeStep[]; end: End | "auto" } | null>(
    named !== null ? { id: named.id, name: named.name, steps: named.steps, end: endOf(named.end) } : kept !== null ? { id: kept.pipeline.id, name: kept.pipeline.name, steps: kept.pipeline.steps, end: kept.end as End } : null,
  );

  const take = $derived<PipeStep>({ step: "take", from: value.from, to: value.to, read: value.read });
  let ran = $state.raw<PipeRun | null>(null);
  let running = $state(false);
  let refused = $state<string | null>(null);
  $effect(() => {
    const chain = [take, ...steps];
    let live = true;
    running = true;
    refused = null;
    run(chain).then(
      (answer) => {
        if (!live) return;
        running = false;
        ran = answer;
      },
      (cause) => {
        if (!live) return;
        running = false;
        ran = null;
        refused = ipcErrorMessage(cause);
      },
    );
    return () => {
      live = false;
    };
  });

  /** What came out, as bytes and as text where it is text. */
  const out = $derived.by(() => {
    if (ran === null || ran.outcome !== "done") return null;
    if (ran.output.kind === "text") {
      const text = ran.output.text;
      return { text, bytes: new TextEncoder().encode(text), size: new TextEncoder().encode(text).length };
    }
    const raw = atob(ran.output.base64);
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i += 1) bytes[i] = raw.charCodeAt(i);
    return { text: null, bytes, size: ran.output.size };
  });
  const sniffed = $derived(out === null ? null : sniffBytes(out.bytes.subarray(0, 64)));
  /** The renderer drawing it: the one picked, else what the bytes are. */
  const end = $derived<End>(picked !== "auto" ? (picked === "image" && sniffed !== null && sniffed.kind !== "image" ? endFor(null, sniffed) : picked) : out === null ? "text" : sniffed !== null ? endFor(null, sniffed) : out.text !== null ? "text" : "hex");
  /** The bytes overrule a label: a value said to be an image that is not one is drawn as what it is. */
  const drawn = $derived<End>(end === "image" && sniffed?.kind !== "image" ? (out?.text !== null ? "text" : "hex") : end === "pdf" && sniffed?.kind !== "pdf" ? (out?.text !== null ? "text" : "hex") : end);

  // An image is a blob, dropped when the dialog closes or the output changes.
  let image = $state<string | null>(null);
  $effect(() => {
    const o = out;
    if (o === null || drawn !== "image") {
      image = null;
      return;
    }
    const url = URL.createObjectURL(new Blob([o.bytes as BlobPart], { type: sniffed?.mime ?? "application/octet-stream" }));
    image = url;
    return () => URL.revokeObjectURL(url);
  });

  /**
   * The text drawn by lines: what came out as the backend gave it, or a hex dump where it is bytes. JSON and XML are the
   * document view's, which lays a one-line document out itself: a part's bytes are the output's own (#2983).
   */
  const shownText = $derived.by(() => {
    const o = out;
    if (o === null) return "";
    if (drawn === "hex") return hexDump(o.bytes.subarray(0, 64 * 1024)) + (o.size > 64 * 1024 ? `\n… ${sizeWord(o.size - 64 * 1024)} more` : "");
    return o.text ?? new TextDecoder().decode(o.bytes);
  });

  function hexDump(bytes: Uint8Array): string {
    const lines: string[] = [];
    for (let at = 0; at < bytes.length; at += 16) {
      const row = bytes.subarray(at, at + 16);
      const hex = [...row].map((b, i) => (i === 8 ? " " : "") + b.toString(16).padStart(2, "0")).join(" ");
      const text = [...row].map((b) => (b >= 32 && b < 127 ? String.fromCharCode(b) : ".")).join("");
      lines.push(`${at.toString(16).padStart(8, "0")}  ${hex.padEnd(49)}  |${text}|`);
    }
    return lines.join("\n");
  }

  /** What went in and what came out, in sizes, and why the chain is what it is. */
  const flow = $derived.by(() => {
    const parts: string[] = [`${value.length.toLocaleString("en")} characters`];
    if (out !== null) parts[0] = `${parts[0]} → ${sizeWord(out.size)}.`;
    else parts[0] = `${parts[0]}.`;
    const said: string[] = [];
    if (sniffed !== null) said.push(`The result starts as ${/^[AEIOU]/.test(sniffed.word) ? "an" : "a"} ${sniffed.word}.`);
    if (origin === "guess" && guess !== null) said.push(`knobas takes the value for ${guess.why}.`);
    if (origin === "kept" && keptName !== null) said.push(`Kept as ${keptName}.`);
    return [...parts, ...said].join(" ");
  });

  const failure = $derived(ran !== null && ran.outcome === "failed" ? ran.failure : null);
  // The bar numbers steps after the value: the backend's index counts `Take` as step 1.
  const failedAt = $derived(failure === null ? null : failure.index - 1);

  /** Whether the chain or its renderer differs from the saved pipeline it stands for. */
  const changed = $derived(tied !== null && (picked !== tied.end || JSON.stringify(steps) !== JSON.stringify(tied.steps)));
  const status = $derived(
    origin === "named" && keptName !== null
      ? `Saved as ${keptName}`
      : origin === "kept" && keptName !== null
        ? `Kept as ${keptName}`
        : origin === "guess"
          ? "knobas's guess"
          : origin === "none"
            ? null
            : tied !== null && changed
              ? `Changed from ${tied.name}`
              : "Not kept",
  );

  // ---- Level under level (#2983) ----
  /** This level's chain as the way down says it: the saved pipeline's name while it stands as saved, else the steps. */
  const chainWords = $derived(tied !== null && !changed ? [tied.name] : steps.map((s) => stepName(s, commands)));
  /** How a level opened from what came out runs: after this one's `Take` and chain. */
  const inner = $derived(nestedPorts({ run, save }, [take, ...steps]));
  /** The way down to a level opened from here, given what closes it. */
  const wayOn = (back: () => void): WayLevel[] => [...way, { part: value.jsonPath ?? value.name, chain: chainWords, back }];
  /** The document view's ports: the next level's run, and its way down. */
  const docPorts = $derived({ ...inner, way: wayOn });
  /** A part of the text drawn, opened over this level; `null` while none is. */
  let nested = $state<{ value: LookedAt; how: OpenHow } | null>(null);
  let lines = $state<HTMLElement | null>(null);
  function closeNested() {
    nested = null;
    lines?.focus({ preventScroll: true });
  }
  /** The text's selection or line, as the output's bytes: what a level opened from here takes. */
  function textOpens(cut: TextCut): Opens[] {
    const text = out?.text ?? null;
    if (text === null || drawn !== "text") return [];
    const part: LookedAt = { ...textBytes(text, cut.from, cut.to), read: "bytes", name: cut.what, field: null, length: cut.to - cut.from, fileName: null, line: cut.line };
    return [{ what: cut.what, open: (how) => (nested = { value: part, how }) }];
  }

  function change(next: PipeStep[]) {
    steps = next;
    origin = "edited";
  }

  // ---- Keep for this field ----
  const ending = (() => {
    const name = path.slice(path.lastIndexOf("/") + 1);
    const dot = name.lastIndexOf(".");
    return dot > 0 ? `*${name.slice(dot).toLowerCase()}` : name;
  })();
  let keeping = $state<{ name: string; field: string; files: string } | null>(null);
  let storing = $state(false);
  function openKeep() {
    const field = value.field === null ? "" : offeredField(value.field);
    const word = RENDERERS.find((r) => r.id === drawn)?.label ?? "Text";
    keeping = { name: `${field.split("/").at(-1) ?? field} as ${word}`, field, files: ending };
  }
  async function doKeep() {
    const k = keeping;
    if (k === null || k.name.trim() === "" || k.field.trim() === "" || k.files.trim() === "") return;
    storing = true;
    try {
      const list = savedAs(pipelines, k.name, steps);
      const at = list.findIndex((p) => p.name.toLowerCase() === k.name.trim().toLowerCase());
      const mine = list[at]!;
      const fields = [...(mine.fields ?? []).filter((f) => !(f.field === k.field.trim() && f.files === k.files.trim())), { files: k.files.trim(), field: k.field.trim(), end: drawn }];
      list[at] = { ...mine, fields };
      await keep(list);
      push({ text: `Kept as ${k.name.trim()} for ${k.field.trim()} in ${k.files.trim()}.` });
      keeping = null;
      keptName = k.name.trim();
      origin = "kept";
    } catch (cause) {
      push({ text: `Could not keep it: ${ipcErrorMessage(cause)}`, tone: "err" });
    } finally {
      storing = false;
    }
  }

  // ---- Save pipeline (#2983) ----
  let naming = $state<string | null>(null);
  let savingNamed = $state(false);
  /** What else a saved pipeline is used for: the patterns whose default names it, the fields it is kept for. */
  const usesOfId = (id: string) => {
    const p = pipelines.find((one) => one.id === id);
    return p === undefined ? [] : usesOf(p, defaults);
  };
  const saveOver = $derived(tied === null ? null : { name: tied.name, uses: usesOfId(tied.id) });
  const nameTaken = $derived.by(() => {
    const typed = naming?.trim().toLowerCase() ?? "";
    const p = typed === "" ? undefined : pipelines.find((one) => one.name.toLowerCase() === typed);
    return p === undefined ? null : { name: p.name, uses: usesOf(p, defaults) };
  });
  const canSave = $derived(tied === null ? steps.length > 0 || picked !== "auto" : changed);
  function openSave() {
    naming = tied === null ? "" : freeName(pipelines, tied.name);
  }
  async function doSave(how: "over" | "new") {
    const name = how === "over" && tied !== null ? tied.name : (naming ?? "").trim();
    if (name === "") return;
    savingNamed = true;
    try {
      const stored = (await keep(savedAs(pipelines, name, steps, picked === "auto" ? null : picked))) as NamedPipeline[] | undefined;
      const mine = stored?.find((p) => p.name.toLowerCase() === name.toLowerCase());
      push({ text: `Saved as ${name}.` });
      naming = null;
      tied = { id: mine?.id ?? tied?.id ?? "", name, steps: [...steps], end: picked };
      keptName = name;
      origin = "named";
    } catch (cause) {
      push({ text: `Could not save it: ${ipcErrorMessage(cause)}`, tone: "err" });
    } finally {
      savingNamed = false;
    }
  }

  // ---- Download ----
  function downloadName(): string {
    if (value.fileName !== null && value.fileName !== "") return value.fileName;
    const file = path.slice(path.lastIndexOf("/") + 1).replace(/\.[^.]*$/, "");
    const ext = sniffed?.ext ?? (drawn === "json" ? "json" : drawn === "xml" ? "xml" : out?.text !== null ? "txt" : "bin");
    return `${value.name.replace(/^@/, "")}-${file}.${ext}`;
  }
  async function download() {
    if (save === null) return;
    try {
      const at = await save([take, ...steps], downloadName());
      push({ text: `Saved to ${at}.` });
    } catch (cause) {
      push({ text: `Could not save it: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }
</script>

{#snippet downloadButton()}
  <button type="button" class="tf-btn" disabled={out === null} title={out === null ? "Nothing came out yet" : `Save it to Downloads as ${downloadName()}`} onclick={() => void download()}>
    <svg class="tf-vglyph" viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2.5v7.5M4.75 6.75 8 10l3.25-3.25M3 13.5h10" /></svg>
    Download
  </button>
{/snippet}

{#snippet wayDown()}
  <nav class="tf-dway" aria-label="The way down">
    {#each way as level, i (i)}
      <button type="button" class="tf-dway-part" title="Back to {level.part}: closes what was opened over it" onclick={level.back}>{level.part}</button>
      {#each level.chain as word, k (k)}
        <span class="tf-dway-sep" aria-hidden="true">›</span>
        <span class="tf-dway-step">{word}</span>
      {/each}
      <span class="tf-dway-sep" aria-hidden="true">›</span>
    {/each}
    <span class="tf-dway-here" aria-current="location">{value.jsonPath ?? value.name}</span>
  </nav>
{/snippet}

<TfDialog
  title={value.name}
  subtitle={way.length > 0 ? wayDown : value.line === null ? path : `${path}, line ${value.line.toLocaleString("en")}`}
  {onclose}
  {layers}
  className="tf-viewer tf-xv-dialog"
  closeButton
  {...save === null ? {} : { actions: downloadButton }}
>
  {#snippet body()}
    <TfFilePipeline
      {steps}
      path={value.name}
      shownAs=""
      source="value"
      renderers={RENDERERS}
      renderer={picked}
      onrenderer={(id) => {
        picked = id as End | "auto";
        if (origin !== "kept") origin = "edited";
      }}
      {status}
      failedAt={failedAt}
      {running}
      onchange={change}
      onreset={() => {
        steps = [...start.steps];
        picked = start.end ?? "auto";
        origin = named !== null ? "named" : kept !== null ? "kept" : guess !== null ? "guess" : "none";
      }}
      edited={origin === "edited"}
      {commands}
      {layers}
    />
    <div class="tf-xv-flow" aria-live="polite">
      <span>{flow}</span>
      {#if canSave && naming === null && keeping === null}
        <button type="button" class="tf-btn tf-sm tf-ghost" onclick={openSave}>Save pipeline…</button>
      {/if}
      {#if value.field !== null && keeping === null && naming === null && origin !== "kept"}
        <button type="button" class="tf-btn tf-sm tf-ghost" onclick={openKeep}>Keep for this field…</button>
      {/if}
    </div>
    {#if keeping !== null}
      <TfValueKeep bind:keeping saving={storing} onkeep={() => void doKeep()} oncancel={() => (keeping = null)} />
    {/if}
    {#if naming !== null}
      <TfValueSave bind:name={naming} over={changed ? saveOver : null} taken={nameTaken} saving={savingNamed} onsave={(how) => void doSave(how)} oncancel={() => (naming = null)} />
    {/if}
    <div class="tf-vstage" data-shows={failure !== null || refused !== null ? "missing" : drawn}>
      {#if refused !== null}
        <div class="tf-vempty"><p>{refused}</p></div>
      {:else if failure !== null}
        <div class="tf-stepfail" role="alert">
          <b>Step {failure.index}, {failure.name}, could not read what it was given.</b>
          <div class="tf-sfcols">
            <div><b>What it said</b><pre>{failure.error}</pre></div>
            <div><b>Its input, {sized(failure.input.size)}</b><pre>{failure.input.head}</pre></div>
          </div>
        </div>
      {:else if out === null}
        <p class="tf-vempty tf-dim">{running ? `Running ${steps.map((s) => stepName(s, commands)).join(", ") || "the value"}…` : ""}</p>
      {:else if drawn === "image" && image !== null}
        <img src={image} alt={value.name} />
      {:else if drawn === "pdf"}
        {@const bytes = out.bytes}
        <TfPdf read={() => Promise.resolve(bytes)} size={out.size} {render} />
      {:else if (drawn === "json" || drawn === "xml") && out.text !== null}
        {@const text = out.text}
        {@const kind = drawn}
        <div class="tf-vdoc">
          {#await docViewModule() then { default: TfDocView }}
            {#key text}<TfDocView inline {text} {path} {kind} {render} values={docPorts} pipelines={{ list: pipelines, save: keep }} />{/key}
          {/await}
        </div>
      {:else}
        <div class="tf-xv-inline">
          <TfLines text={shownText} path={drawn === "xml" ? "value.xml" : drawn === "json" ? "value.json" : "value.txt"} {render} find="overlay" opens={drawn === "text" ? textOpens : null} bind:code={lines} />
        </div>
      {/if}
      {#if nested !== null}
        {@const start = viewerStart(nested.how)}
        {#key nested}
          <Self
            value={nested.value}
            {path}
            named={start.named}
            first={start.first}
            {defaults}
            {pipelines}
            {commands}
            run={inner.run}
            save={inner.save}
            {keep}
            {render}
            {layers}
            way={wayOn(closeNested)}
            onclose={closeNested}
          />
        {/key}
      {/if}
    </div>
  {/snippet}
</TfDialog>
