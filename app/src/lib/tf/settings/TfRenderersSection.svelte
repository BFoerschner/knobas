<!--
  Settings › Renderers (#2262, spec #2234 step 5, ADR-0033): the command
  renderers, over `user_renderers` and `set_user_renderers`, and *Try it on*
  over `run_renderer`, `try_bytes` and `try_piped`.

  A renderer is a name, a command (an argument list: quotes group words, no
  shell runs it), the file patterns and Markdown fence languages it accepts,
  whether it reads text or bytes, whether it writes SVG, HTML or an image,
  and a timeout. Every save writes the whole list and installs what the
  backend stored in the registry (`render/command.ts`), so the file viewer
  and Markdown use it at once.

  *Run pipelines on diffs* (#2270, `diff/diff-pipelines.svelte.ts`) is on
  by default; each diff's own toggle overrides it.

  *Default renderers* (#2263) is the global list from file pattern to the
  renderer a file opens with (`render/defaults.ts`), Source included: added
  here or from the file viewer's *Render as ▾*, changed or removed here. A
  row naming a renderer that is gone says the built-in default applies.

  #2850: a default saved on a loose file is kept for its adapter page (`scope`): its row names the page, *Only on
  Survey desk*, and is removed as any other. The same pattern may stand once unscoped and once for each page.

  #2265: a default may also name a pipeline (a named pipeline's id), so a pattern's files open through it; a row
  may name only a pipeline, and its output then picks the renderer by its own name. The command steps and the named
  pipelines are `TfPipelinesSettings`.

  A renderer is added and edited in `TfDialog`, as a source is (F-618): focus goes to its first field, `Esc` closes it,
  and focus comes back to what opened it. `Esc` and × keep what was typed, per renderer, and *Cancel* and a save end it, as
  *New page* does (F-647). The test pane's sample is kept across a leave too.

  *Try it on* (#2562, `TfTryOn`, the panel every renderer's page has) draws pasted text or a file chosen anywhere on
  this disk as the Code page draws a file (`TfTryDraw`): any renderer, built in or a command, and any pipeline. A
  command renderer runs *saved*: the webview never sends a program (ADR-0016), so a renderer is saved before it is
  tried, as *Try it* does for *Open in…* (#1643).
-->
<script lang="ts" module>
  import { runRenderer, setUserRenderers, userRenderers, type UserRenderer, type UserRendererDraft } from "../../ipc/app";
  import type { CommandPort } from "../../render/command";

  export interface RendererPorts {
    userRenderers: () => Promise<UserRenderer[]>;
    setUserRenderers: (renderers: UserRendererDraft[]) => Promise<UserRenderer[]>;
    commands: CommandPort;
  }

  export const realRendererPorts: RendererPorts = {
    userRenderers: () => userRenderers(),
    setUserRenderers: (renderers) => setUserRenderers(renderers),
    commands: { run: (id, content) => runRenderer(id, content) },
  };
</script>

<script lang="ts">
  import { untrack } from "svelte";

  import { drafts } from "../drafts.svelte";
  import { ipcErrorMessage } from "../../ipc";
  import { secondsLabel } from "../../time/format";
  import type { CommandOutput, RendererDefault, RendererInput } from "../../ipc/app";
  import { COMMAND_PREFIX, installCommands } from "../../render/command";
  import { allRenderers } from "../../render/registry";
  import { withDefault } from "../../render/defaults";
  import { heldPages } from "../adapter-page/pages.svelte";
  import { rendererDefaults, type RendererDefaults } from "../../render/defaults.svelte";
  import { commandSteps, namedPipelines, type CommandSteps, type NamedPipelines } from "../../render/pipelines.svelte";
  import TfDialog from "./TfDialog.svelte";
  import TfCommand from "../TfCommand.svelte";
  import TfPath from "../TfPath.svelte";
  import TfWords from "../TfWords.svelte";
  import { needsWords, secondsWhy } from "./form-words";
  import TfPipelinesSettings from "./TfPipelinesSettings.svelte";
  import TfFolderRenderersTable from "./TfFolderRenderersTable.svelte";
  import TfMadeStoreRow from "./TfMadeStoreRow.svelte";
  import { folderRenderStore, type MadeStore } from "../../ipc/app";
  import { folderRenderers, type FolderRenderers } from "../../render/folders.svelte";
  import { putBack, removalToast } from "./removed";
  import { push } from "../../shell/toasts.svelte";
  import TfTryDraw, { type TryDrawPorts } from "../render/TfTryDraw.svelte";
  import TfTryOn from "./TfTryOn.svelte";
  import { tryDraft, type TryDraft } from "./try-on";
  import { folderRenderFrame, tryBytes, tryPiped, type TryOn } from "../../ipc/app";
  import TfDecompilerSetting, { realDecompilerPorts, type DecompilerPorts } from "./TfDecompilerSetting.svelte";
  import { diffPipelines, type DiffPipelinesSetting } from "../diff/diff-pipelines.svelte";

  let {
    ports = realRendererPorts,
    defaults = rendererDefaults,
    pipelines = namedPipelines,
    stepCommands = commandSteps,
    piping = diffPipelines,
    folders = folderRenderers,
    decompiler = realDecompilerPorts,
    madeStore = () => folderRenderStore(),
    tryPorts = { bytes: tryBytes, piped: tryPiped, frame: folderRenderFrame },
  }: {
    ports?: RendererPorts;
    defaults?: RendererDefaults;
    pipelines?: NamedPipelines;
    stepCommands?: CommandSteps;
    piping?: DiffPipelinesSetting;
    /** *Decompiler*'s reads (ux19): the bridge's, a fake in tests. */
    decompiler?: DecompilerPorts;
    /** The folder renderers' list: the app's unless a test hands its own. */
    folders?: FolderRenderers;
    /** Where generated folders are kept (ADR-0046): the bridge's read, a fake in tests. */
    madeStore?: () => Promise<MadeStore>;
    /** *Try it on*'s reads (#2562): the bridge's, a fake in tests. */
    tryPorts?: Omit<TryDrawPorts, "commands">;
  } = $props();

  /** `null` until the read answers. */
  let saved = $state<UserRenderer[] | null>(null);
  /**
   * Whether the folder renderers' read has answered, held or not. The sections draw once it and `saved` have (the
   * nothing-moves pass): the folder renderers' table landing alone pushed *Default renderers* 30 px down. This is the
   * page's one read of them; their table takes its answer and reads nothing itself (#2519).
   */
  let foldersRead = $state(false);
  /** Why that read failed, said in the folder renderers' section. */
  let foldersUnread = $state<string | null>(null);
  $effect(() => {
    folders.load().then(
      () => (foldersRead = true),
      (cause: unknown) => {
        foldersUnread = ipcErrorMessage(cause);
        foldersRead = true;
      },
    );
  });
  /**
   * Where generated folders are kept (ADR-0046). Not waited for (#2519): counting them walks the store on disk the
   * first time, so its row keeps its room unseen until it answers and nothing else waits on it.
   */
  let madePlace = $state.raw<MadeStore | null>(null);
  $effect(() => {
    madeStore().then(
      (read) => (madePlace = read),
      () => {},
    );
  });
  /** The renderer being edited: an index into `saved`, `"new"`, or none. */
  let editing = $state<number | "new" | null>(null);
  let form = $state({ name: "", command: "", patterns: "", fences: "", input: "text" as RendererInput, output: "svg" as CommandOutput, timeout: "10", diff: false });
  let refusal = $state<string | null>(null);
  let saving = $state(false);
  /** What the form's primary waits for, in words (Controls, the enabled rule). */
  const formWhy = $derived(
    needsWords([...(form.name.trim() === "" ? ["the name"] : []), ...(form.command.trim() === "" ? ["the command"] : [])]) ?? secondsWhy(form.timeout),
  );

  /**
   * *Try it on* (#2562): which renderer draws (`auto`: what the Code page opens the file with), which pipeline it goes
   * through (`auto`: the default's for its name), what the panel holds, and the try pressed. The pasted text is kept
   * across a leave, as the test pane's sample was.
   */
  let testId = $state("auto");
  let testPipe = $state("auto");
  const SAMPLE_DRAFT = "renderer-sample";
  const SAMPLE_NAME = "renderer-sample-name";
  const tryOn = $state<TryDraft>({ ...tryDraft("text"), name: untrack(() => drafts.get(SAMPLE_NAME)) || "example.md", text: untrack(() => drafts.get(SAMPLE_DRAFT)) });
  $effect(() => {
    const words = tryOn.text;
    const name = tryOn.name;
    untrack(() => {
      drafts.put(SAMPLE_DRAFT, words);
      drafts.put(SAMPLE_NAME, name);
    });
  });
  let trying = $state<{ on: TryOn; renderer: string; pipeline: string; at: number } | null>(null);

  /** Counts installs, so the renderers a default can name are read again after one. */
  let installs = $state(0);
  const choices = $derived((void installs, allRenderers()));
  const nameOf = (id: string) => choices.find((r) => r.id === id)?.name ?? null;
  /** The default being added. */
  let adding = $state({ pattern: "", renderer: "source", pipeline: "" });
  let defaultsRefusal = $state<string | null>(null);

  $effect(() => {
    void defaults.load().catch((cause) => push({ text: `Could not read the default renderers: ${ipcErrorMessage(cause)}`, tone: "err" }));
  });

  async function storeDefaults(list: RendererDefault[]): Promise<boolean> {
    try {
      await defaults.save(list);
      defaultsRefusal = null;
      return true;
    } catch (cause) {
      defaultsRefusal = ipcErrorMessage(cause);
      return false;
    }
  }

  async function addDefault() {
    const pattern = adding.pattern.trim();
    const pipeline = adding.pipeline === "" ? null : adding.pipeline;
    const list = withDefault(defaults.list, pattern, adding.renderer).map((d) => (d.scope == null && d.pattern.toLowerCase() === pattern.toLowerCase() ? { ...d, pipeline } : d));
    if (await storeDefaults(list)) adding = { pattern: "", renderer: "source", pipeline: "" };
  }

  $effect(() => {
    void ports
      .userRenderers()
      .then((read) => {
        saved = read;
        installCommands(read);
        installs += 1;
      })
      .catch((cause) => push({ text: `Could not read the renderers: ${ipcErrorMessage(cause)}`, tone: "err" }));
  });

  const words = (text: string) => text.split(/[\s,]+/).filter((word) => word !== "");
  const draftOf = (r: UserRenderer): UserRendererDraft => ({
    id: r.id,
    name: r.name,
    command: r.command,
    patterns: r.patterns,
    fences: r.fences,
    input: r.input,
    output: r.output,
    timeout_secs: r.timeout_secs,
    diff: r.diff,
  });

  type RendererForm = typeof form;

  /** The form as it opens with nothing typed: the renderer's own values, or a new one's. */
  function freshForm(at: number | "new"): RendererForm {
    const r = at === "new" ? null : saved![at]!;
    return {
      name: r?.name ?? "",
      command: r?.command ?? "",
      patterns: r?.patterns.join(" ") ?? "",
      fences: r?.fences.join(" ") ?? "",
      input: r?.input ?? "text",
      output: r?.output ?? "svg",
      timeout: String(r?.timeout_secs ?? 10),
      diff: r?.diff ?? false,
    };
  }

  const draftKey = (at: number | "new") => `renderer:${at === "new" ? "new" : saved![at]!.id}`;

  function edit(at: number | "new") {
    const key = draftKey(at);
    form = drafts.has(key) ? (JSON.parse(drafts.get(key)) as RendererForm) : freshForm(at);
    refusal = null;
    editing = at;
  }

  // What `Esc` or × left comes back when this renderer's dialog opens again. A form as it opened is no draft.
  $effect(() => {
    if (editing === null) return;
    const words = JSON.stringify(form);
    const at = editing;
    untrack(() => drafts.put(draftKey(at), words === JSON.stringify(freshForm(at)) ? "" : words));
  });

  /** *Cancel*: the explicit discard. */
  function discardForm() {
    if (editing !== null) drafts.forget(draftKey(editing));
    editing = null;
  }

  async function store(list: UserRendererDraft[]): Promise<boolean> {
    try {
      const stored = await ports.setUserRenderers(list);
      saved = stored;
      installCommands(stored);
      installs += 1;
      if (testId.startsWith(COMMAND_PREFIX) && !stored.some((r) => `${COMMAND_PREFIX}${r.id}` === testId)) testId = "auto";
      return true;
    } catch (cause) {
      refusal = ipcErrorMessage(cause);
      return false;
    }
  }

  async function saveForm() {
    if (saved === null || editing === null || formWhy !== null || saving) return;
    const timeout = Number.parseInt(form.timeout, 10);
    const draft: UserRendererDraft = {
      id: editing === "new" ? null : saved[editing]!.id,
      name: form.name,
      command: form.command,
      patterns: words(form.patterns),
      fences: words(form.fences),
      input: form.input,
      output: form.output,
      timeout_secs: Number.isFinite(timeout) ? timeout : null,
      diff: form.diff,
    };
    const list = saved.map(draftOf);
    if (editing === "new") list.push(draft);
    else list[editing] = draft;
    saving = true;
    if (await store(list)) {
      // The renderer just saved is the one *Try it on* draws with (#2562).
      const kept = editing === "new" ? saved.at(-1) : saved[editing];
      if (kept !== undefined) testId = `${COMMAND_PREFIX}${kept.id}`;
      // The press rule: an edit changes nothing else on the page that says it landed.
      push({ text: `${editing === "new" ? "Added" : "Saved"} ${form.name.trim()}` });
      drafts.forget(draftKey(editing));
      editing = null;
    }
    saving = false;
  }

  /** The removal rule: gone at once, with *Undo* on one toast however many went. */
  const rendererRemoved = removalToast<UserRendererDraft>("renderers", (removed) => {
    if (saved !== null) void store(putBack(saved.map(draftOf), removed));
  });
  const defaultRemoved = removalToast<RendererDefault>("defaults", (removed) => void storeDefaults(putBack(defaults.list, removed)));

  async function remove(at: number) {
    if (saved === null) return;
    const gone = saved[at]!;
    if (!(await store(saved.filter((_, i) => i !== at).map(draftOf)))) return;
    drafts.forget(`renderer:${gone.id}`);
    refusal = null;
    rendererRemoved({ name: gone.name, at, item: draftOf(gone) });
  }

  /** The words a row kept for an adapter page adds to its pattern (#2850): the page by its name while it is installed. */
  function onPage(d: RendererDefault): string {
    if (d.scope === undefined || d.scope === null) return "";
    const scope = d.scope;
    return ` on ${[...heldPages().values()].find((page) => page.role === scope)?.name ?? scope}`;
  }

  async function removeDefault(at: number) {
    const gone = defaults.list[at]!;
    if (await storeDefaults(defaults.list.filter((_, i) => i !== at))) defaultRemoved({ name: gone.pattern, at, item: gone });
  }

  /** *Try it*: the example drawn as the Code page draws a file, with the renderer and pipeline picked. */
  function runTry(on: TryOn) {
    trying = { on, renderer: testId, pipeline: testPipe, at: (trying?.at ?? 0) + 1 };
  }

  /** Stores *Run pipelines on diffs*; a refusal says so and the box goes back to what is stored. */
  function togglePiping() {
    piping.set(!piping.on).catch((cause: unknown) => {
      push({ text: `Could not save Run pipelines on diffs: ${ipcErrorMessage(cause)}`, tone: "err" });
    });
  }
</script>

<header class="tf-stg-h">
  <h1>Renderers</h1>
  <p>Your own programs that draw a file or a Markdown fence: SVG, HTML or an image from its text or bytes.</p>
</header>
<div class="tf-stg-row">
  <label class="tf-stg-l" for="tf-rnd-pipes"
    >Run pipelines on diffs<small
      >A diff runs a file's default pipeline on both sides and diffs the outputs, so two base64 blobs diff as decoded JSON. Each
      diff's own toggle overrides this.</small
    ></label
  >
  <div class="tf-stg-c tf-stg-inl">
    <button id="tf-rnd-pipes" type="button" class="tf-stg-sw" role="switch" aria-checked={piping.on} aria-label="Run pipelines on diffs" onclick={togglePiping}><i></i></button>
  </div>
</div>
<TfDecompilerSetting ports={decompiler} />
{#if saved !== null && foldersRead}
  <div class="tf-stg-sec">
    <h2>Command renderers</h2>
    <p class="tf-stg-p">
      The content goes to the command on stdin and the drawing comes back on stdout. The command is an argument list, never run
      through a shell; its output is sanitized and drawn in a frame that can't reach knobas.
    </p>
    {#if saved.length === 0}
      <p class="tf-dim">No command renderers yet.</p>
    {:else}
      <table class="tf-tbl tf-rnd-tbl tf-rnd-own">
        <thead><tr><th>Renderer</th><th>Command</th><th>Files</th><th>Fences</th><th>Reads → writes</th><th><span class="tf-sr">Actions</span></th></tr></thead>
        <tbody>
          {#each saved as r, at (r.id)}
            <tr>
              <td><b class="tf-cut" title={r.name}>{r.name}</b></td>
              <td class="tf-small"><TfCommand command={r.command} /></td>
              <td class="tf-small"><TfWords words={r.patterns} /></td>
              <td class="tf-small"><TfWords words={r.fences} /></td>
              <td class="tf-small tf-nowrap">{r.input} → {r.output.toUpperCase()}, {secondsLabel(r.timeout_secs)}</td>
              <td class="tf-right">
                <button class="tf-btn tf-sm tf-ghost" aria-label="Edit {r.name}…" onclick={() => edit(at)}>Edit…</button>
                <button class="tf-btn tf-sm tf-ghost tf-danger" aria-label="Remove {r.name}" onclick={() => void remove(at)}>Remove</button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
    <div class="tf-stg-acts tf-stg-gap"><button class="tf-btn tf-sm" onclick={() => edit("new")}>Add a renderer…</button></div>
    <!-- A removal or its Undo the backend refused, with no form open to say it in. -->
    {#if refusal !== null && editing === null}<p class="tf-stg-errt" role="alert">{refusal}</p>{/if}
  </div>

  <TfFolderRenderersTable {folders} answered={foldersRead} unread={foldersUnread} />
  <TfMadeStoreRow store={madePlace} onstore={(next) => (madePlace = next)} />

  {#if editing !== null}
    <TfDialog title={editing === "new" ? "Add a renderer" : `Edit ${saved[editing]?.name ?? ""}`} why={formWhy} onclose={() => (editing = null)}>
      {#snippet body()}
        <form
          class="tf-formgrid tf-sf-grid"
          id="tf-rnd-form"
          onsubmit={(event) => {
            event.preventDefault();
            void saveForm();
          }}
        >
          <label for="tf-rnd-name">Name <small class="tf-req">required</small></label>
          <input id="tf-rnd-name" aria-label="Name" autocomplete="off" required bind:value={form.name} placeholder="PlantUML" />
          <label for="tf-rnd-cmd">Command <small class="tf-req">required</small></label>
          <div class="tf-sf-c">
            <input id="tf-rnd-cmd" aria-label="Command" class="tf-mono" autocomplete="off" spellcheck="false" required bind:value={form.command} placeholder="plantuml -tsvg -pipe" />
            <small class="tf-sf-help">Quotes group words. No shell: <span class="tf-mono">|</span>, <span class="tf-mono">;</span> and <span class="tf-mono">$VAR</span> are plain text.</small>
          </div>
          <label for="tf-rnd-pat">File patterns</label>
          <div class="tf-sf-c">
            <input id="tf-rnd-pat" class="tf-mono" autocomplete="off" spellcheck="false" bind:value={form.patterns} placeholder="*.puml docs/*.uml" />
            <small class="tf-sf-help">Separated by spaces.</small>
          </div>
          <label for="tf-rnd-fence">Markdown fence languages</label>
          <div class="tf-sf-c">
            <input id="tf-rnd-fence" class="tf-mono" autocomplete="off" spellcheck="false" bind:value={form.fences} placeholder="plantuml puml" />
            <small class="tf-sf-help">A fenced block in one of these draws with this renderer.</small>
          </div>
          <label for="tf-rnd-in">Reads</label>
          <select id="tf-rnd-in" bind:value={form.input}><option value="text">Text</option><option value="bytes">Bytes</option></select>
          <label for="tf-rnd-out">Writes</label>
          <select id="tf-rnd-out" bind:value={form.output}><option value="svg">SVG</option><option value="html">HTML</option><option value="image">An image</option></select>
          <label for="tf-rnd-time">Timeout</label>
          <div class="tf-sf-c">
            <div class="tf-rnd-secs"><input id="tf-rnd-time" class="tf-rnd-secn" type="number" min="1" max="120" bind:value={form.timeout} /><span>seconds</span></div>
            <small class="tf-sf-help">1 to 120; the command is stopped after it.</small>
          </div>
          <label for="tf-rnd-diff">Diffs</label>
          <div class="tf-sf-c">
            <label class="tf-ck"><input id="tf-rnd-diff" type="checkbox" bind:checked={form.diff} /> Draws diffs</label>
            <small class="tf-sf-help">A diff of a file it draws offers <i>Rendered</i>: before and after, each drawn by this command.</small>
          </div>
        </form>
        {#if refusal !== null}<p class="tf-dlg-note tf-stg-errt" role="alert" {@attach (node) => node.scrollIntoView?.({ block: "nearest" })}>{refusal}</p>{/if}
      {/snippet}
      {#snippet footer()}
        <button class="tf-btn tf-ghost" onclick={discardForm}>Cancel</button>
        <button class="tf-btn tf-primary" type="submit" form="tf-rnd-form" disabled={formWhy !== null || saving}>{editing === "new" ? "Add renderer" : "Save renderer"}</button>
      {/snippet}
    </TfDialog>
  {/if}

  <div class="tf-stg-sec">
    <h2>Default renderers</h2>
    <p class="tf-stg-p">
      Which renderer a file opens with, by file pattern. Where two patterns take a file, the more specific one decides; a file no
      pattern takes opens with the first renderer that accepts it.
    </p>
    {#if defaults.list.length === 0}
      <p class="tf-dim">No defaults yet: every file opens with the first renderer that accepts it.</p>
    {:else}
      <table class="tf-tbl tf-rnd-tbl tf-rnd-defaults">
        <thead><tr><th>Files</th><th>Through</th><th>Open with</th><th><span class="tf-sr">Actions</span></th></tr></thead>
        <tbody>
          {#each defaults.list as d, at (`${d.scope ?? ""}\n${d.pattern}`)}
            {@const where = onPage(d)}
            <tr>
              <td><TfPath path={d.pattern} />{#if where !== ""}<div class="tf-small tf-dim">Only{where}</div>{/if}</td>
              <td>
                <select
                  class="tf-select"
                  aria-label="Open {d.pattern}{where} through"
                  title={d.pipeline === null ? "No pipeline" : (pipelines.list.find((p) => p.id === d.pipeline)?.name ?? d.pipeline)}
                  value={d.pipeline ?? ""}
                  onchange={(event) =>
                    void storeDefaults(
                      defaults.list.map((row, i) => (i === at ? { ...row, pipeline: event.currentTarget.value === "" ? null : event.currentTarget.value } : row)),
                    )}
                >
                  <option value="">No pipeline</option>
                  {#each pipelines.list as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
                  {#if d.pipeline !== null && !pipelines.list.some((p) => p.id === d.pipeline)}<option value={d.pipeline}>{d.pipeline}</option>{/if}
                </select>
              </td>
              <td>
                <select
                  class="tf-select"
                  aria-label="Open {d.pattern}{where} with"
                  title={d.renderer === "" ? "The output's own" : (nameOf(d.renderer) ?? d.renderer)}
                  value={d.renderer}
                  onchange={(event) => void storeDefaults(defaults.list.map((row, i) => (i === at ? { ...row, renderer: event.currentTarget.value } : row)))}
                >
                  {#if d.renderer === ""}<option value="">The output's own</option>{/if}
                  {#each choices as r (r.id)}<option value={r.id}>{r.name}</option>{/each}
                  {#if d.renderer !== "" && nameOf(d.renderer) === null}<option value={d.renderer}>{d.renderer}</option>{/if}
                </select>
                {#if d.renderer !== "" && nameOf(d.renderer) === null}<span class="tf-small tf-dim tf-cut" title="Not installed: the built-in default applies.">Not installed: the built-in default applies.</span>{/if}
              </td>
              <td class="tf-right">
                <button class="tf-btn tf-sm tf-ghost tf-danger" aria-label="Remove the default for {d.pattern}{where}" onclick={() => void removeDefault(at)}>Remove</button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
    <div class="tf-stg-row tf-rnd-addrow">
      <label class="tf-stg-l" for="tf-rnd-dpat">Add a default<small>A file pattern, such as <span class="tf-mono">*.md</span> or <span class="tf-mono">docs/*.mmd</span>.</small></label>
      <div class="tf-rnd-addcols">
        <input id="tf-rnd-dpat" class="tf-stg-in tf-mono" bind:value={adding.pattern} placeholder="*.md" />
        <select
          class="tf-select"
          aria-label="Through"
          title={adding.pipeline === "" ? "No pipeline" : (pipelines.list.find((p) => p.id === adding.pipeline)?.name ?? adding.pipeline)}
          bind:value={adding.pipeline}
        >
          <option value="">No pipeline</option>
          {#each pipelines.list as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        </select>
        <select class="tf-select" aria-label="Open with" title={nameOf(adding.renderer) ?? adding.renderer} bind:value={adding.renderer}>
          {#each choices as r (r.id)}<option value={r.id}>{r.name}</option>{/each}
        </select>
        <button class="tf-btn tf-sm" disabled={adding.pattern.trim() === ""} onclick={() => void addDefault()}>Add</button>
      </div>
    </div>
    {#if defaultsRefusal !== null}<p class="tf-stg-errt" role="alert">{defaultsRefusal}</p>{/if}
  </div>

  <TfPipelinesSettings {pipelines} {stepCommands} {defaults} />

  <!-- *Try it on* (#2562): any renderer and any pipeline, on pasted text or a file chosen anywhere, drawn as the Code page draws a file. -->
  <TfTryOn
    id="tf-rnd-try"
    sources={["text", "file"]}
    draft={tryOn}
    intro="Draw an example of your own as the Code page would: pasted text under a file name, or a file anywhere on this computer. Nothing is kept."
    title="Draws it as the Code page would"
    ontry={runTry}
  >
    {#snippet extra()}
      <div class="tf-stg-row">
        <label class="tf-stg-l" for="tf-rnd-test">Drawn by</label>
        <div class="tf-stg-c">
          <select id="tf-rnd-test" class="tf-select" bind:value={testId}>
            <option value="auto">As the Code page opens it</option>
            {#each choices as r (r.id)}<option value={r.id}>{r.name}</option>{/each}
          </select>
        </div>
      </div>
      <div class="tf-stg-row">
        <label class="tf-stg-l" for="tf-rnd-pipe">Through</label>
        <div class="tf-stg-c">
          <select id="tf-rnd-pipe" class="tf-select" bind:value={testPipe}>
            <option value="auto">The default pipeline for its name, if any</option>
            <option value="none">No pipeline</option>
            {#each pipelines.list as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
          </select>
        </div>
      </div>
    {/snippet}
    {#snippet result()}
      {#if trying !== null}
        {#key trying.at}
          <TfTryDraw
            on={trying.on}
            renderer={trying.renderer}
            pipeline={trying.pipeline}
            defaults={defaults.list}
            pipelines={pipelines.list}
            commandSteps={stepCommands.list}
            savedefaults={(list) => defaults.save(list)}
            ports={{ ...tryPorts, commands: ports.commands }}
          />
        {/key}
      {/if}
    {/snippet}
  </TfTryOn>
{/if}
