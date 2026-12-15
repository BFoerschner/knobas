<!--
  The pipeline bar (#2264, spec #2234 step 5; `mockups/code-area/pipeline.html`, state *editing*): the steps
  between the open file's bytes and its renderer, edited in place.

  `bytes → step → step → renderer`. Each step has a grip (drag it by pointer, `pointer-drag.ts`, since HTML5 drag never
  drops on Windows; or focus it and press ← or →), its name, its
  arguments inline (a jq filter, an XPath expression, a decompressor, a format) and a remove button. *Add step* lists the built-in
  steps (`render/pipeline.ts`). A changed jq filter or XPath expression (#2901) is sent a moment after typing stops, or at once on `Enter`;
  every other change at once. *Reset* takes the steps away and leaves the bar open for new ones. *Close* puts the bar
  away, as `Esc` does: both give focus back to what opened it, and the steps come back if it is opened again.

  *Not saved* speaks once there is something to save: an empty bar has nothing to lose.

  #2265: *Add step* also lists the person's own command steps (*Your commands*, saved in Settings › Renderers).
  *Save as default for `*.json.gz`…* asks for a name and a pattern and hands them to `onsave`; a pipeline shown
  because it is a pattern's default says so where *Not saved* stands, in a sentence that gives way before the chain
  does (#2892): it is cut to what the steps leave, whole in its title. On a loose file (#2850) `saves` puts one such
  button per pattern in its place, each in its own words (*Save as default for desadvOut in Restow…*, *…in every
  folder…*), and the same form opens on the pattern pressed.

  On a value (the XML view's design, 2026-11-23, section 16; `source="value"`): `value → step → step → renderer`, the
  last box a select of the renderers that can take what the chain gives, and where the chain came from said in
  `status` (*knobas's guess*, *Kept as …*).
-->
<script lang="ts">
  import { untrack } from "svelte";

  import type { CommandStep } from "../../ipc/app";
  import type { PipeFormat, PipeStep } from "../../ipc/entity";
  import { CHARSETS, FORMATS, STEP_CHOICES, moveStep, nameAfter, stepName, withStep } from "../../render/pipeline";
  import type { Charset } from "../../ipc/entity";
  import { inlineEditor } from "../inline-editor";
  import { layers as sharedLayers, type Layers } from "../layers.svelte";
  import { programOf } from "../path";
  import { pointerDrag } from "../pointer-drag";
  import TfMenu from "../TfMenu.svelte";
  import TfPath from "../TfPath.svelte";

  let {
    steps,
    path,
    shownAs,
    failedAt = null,
    running = false,
    onchange,
    onreset,
    onclose = null,
    closeTo = () => null,
    edited = true,
    commands = [],
    saved = null,
    savePattern = "",
    saves = null,
    savedName = "",
    onsave,
    onsavename,
    onaddcommand,
    source = "bytes",
    renderers = null,
    renderer = "",
    onrenderer = () => {},
    status = null,
    layers = sharedLayers,
  }: {
    steps: PipeStep[];
    /** The open file's path: the menu's defaults read its extension. */
    path: string;
    /** The renderer the output is drawn by, as the bar's last box says it. */
    shownAs: string;
    /** The step that failed, from 0. */
    failedAt?: number | null;
    running?: boolean;
    onchange: (steps: PipeStep[]) => void;
    /** Takes the steps away, or an edit of a default back to the default. */
    onreset: () => void;
    /** Puts the bar away, where the reader opened it; `null` where it stands by itself (a default's bar) or the page is hidden. */
    onclose?: (() => void) | null;
    /** What takes focus when the bar goes: what opened it is gone by then. */
    closeTo?: () => HTMLElement | null;
    /** The steps are the reader's, not the default's as it stands: there is something to reset. */
    edited?: boolean;
    /** The person's command steps (#2265), offered under *Your commands*. */
    commands?: readonly CommandStep[];
    /** The named pipeline shown, and the pattern it is the default for, when the steps are that default's. */
    saved?: { name: string; pattern: string } | null;
    /** The pattern *Save as default* offers. */
    savePattern?: string;
    /** Several patterns to save as, each its own button in its own words, in place of {@link savePattern}'s one. */
    saves?: readonly { pattern: string; words: string }[] | null;
    /** The name *Save as default* offers (the default's, when these steps were edited from one). */
    savedName?: string;
    /** Saves the steps as `name`, the default for `pattern`; no button without it. */
    onsave?: ((name: string, pattern: string) => Promise<void>) | undefined;
    /** *Save pipeline…* (#2983): the steps saved by a name alone, with the renderer they end in; no button without it. */
    onsavename?: ((name: string) => Promise<void>) | undefined;
    /** Starts a new command step where the bar stands. Without it, *Add a command step…* goes to Settings › Renderers, where they are made. */
    onaddcommand?: (() => void) | undefined;
    /** What the chain starts from: a file's bytes, or a value taken out of a file. */
    source?: "bytes" | "value";
    /** The renderers the last box offers, a select; `null` where it is a label (a file's). */
    renderers?: readonly { id: string; label: string }[] | null;
    renderer?: string;
    onrenderer?: (id: string) => void;
    /** What the bar says of where its steps came from, in place of *Not saved*. */
    status?: string | null;
    layers?: Layers | undefined;
  } = $props();

  /** The steps are a default's as it stands, and the bar says whose: that sentence is cut to what the chain leaves it (#2892). */
  const whose = $derived(status === null && saved !== null ? `${saved.name}, the default for ${saved.pattern}` : null);

  /** How long typing in a jq filter or an XPath expression rests before it runs. */
  const SETTLE_MS = 350;

  let adding = $state(false);
  let face = $state<HTMLButtonElement | null>(null);
  let bar = $state<HTMLDivElement | null>(null);
  let typing: ReturnType<typeof setTimeout> | null = null;
  /** The step a dragged grip is over, for its highlight. */
  let over = $state<number | null>(null);
  /** The *Save as default* form, or with no pattern *Save pipeline…*'s (#2983), while it is open. */
  let saving = $state<{ name: string; pattern: string | null } | null>(null);
  /** The pattern field's width in characters, set as the form opens: a longer pattern shows its end, and typing moves nothing. */
  const patternSize = $derived(saving === null ? 20 : untrack(() => Math.min(60, Math.max(20, (saving?.pattern?.length ?? 0) + 1))));
  let storing = $state(false);
  let saveFace = $state<HTMLButtonElement | null>(null);
  /** What *Save* waits for, in words beside it (design system, the enabled rule). */
  const saveNeeds = $derived(
    saving === null ? null : saving.name.trim() === "" ? "Name it first." : saving.pattern !== null && saving.pattern.trim() === "" ? "Say which files it is the default for." : null,
  );

  async function save() {
    if (saving === null || saveNeeds !== null) return;
    const { name, pattern } = saving;
    const store = pattern === null ? (onsavename === undefined ? null : () => onsavename(name.trim())) : onsave === undefined ? null : () => onsave(name.trim(), pattern.trim());
    if (store === null) return;
    storing = true;
    try {
      await store();
      saving = null;
    } catch {
      // `onsave` said why; the form stays for another try.
    } finally {
      storing = false;
    }
  }

  $effect(() => () => {
    if (typing !== null) clearTimeout(typing);
  });

  function add(make: (name: string) => PipeStep) {
    adding = false;
    const step = make(nameAfter(path, steps));
    onchange([...steps, step]);
    // A jq filter or an XPath expression is what the step is for, so the caret goes there; the menu's own close lands first.
    if (step.step === "jq" || step.step === "xpath") setTimeout(() => [...(bar?.querySelectorAll<HTMLElement>(".tf-pfilter") ?? [])].at(-1)?.focus());
  }

  function reset() {
    onreset();
    // *Reset* goes with the steps it took away, so focus goes to what starts new ones.
    queueMicrotask(() => face?.focus());
  }

  function remove(index: number) {
    onchange(steps.filter((_, i) => i !== index));
  }

  function move(from: number, to: number) {
    if (to < 0 || to >= steps.length) return;
    onchange(moveStep(steps, from, to));
    queueMicrotask(() => bar?.querySelectorAll<HTMLElement>(".tf-pgrip")[to]?.focus());
  }

  function gripKeys(event: KeyboardEvent, index: number) {
    if (event.key === "ArrowLeft") {
      event.preventDefault();
      move(index, index - 1);
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      move(index, index + 1);
    }
  }

  function filterTyped(index: number, filter: string, now: boolean) {
    if (typing !== null) clearTimeout(typing);
    typing = null;
    const send = () => onchange(withStep(steps, index, steps[index]?.step === "xpath" ? { step: "xpath", expression: filter } : { step: "jq", filter }));
    if (now) send();
    else typing = setTimeout(send, SETTLE_MS);
  }

  function filterKeys(event: KeyboardEvent, index: number) {
    if (event.key === "Enter") {
      event.preventDefault();
      filterTyped(index, (event.currentTarget as HTMLInputElement).value, true);
    }
  }

  /** A grip's drag: its step follows the pointer, and a release on another step moves it there. */
  function stepDrag(index: number) {
    return pointerDrag<number>({
      lifted: (grip) => grip.closest<HTMLElement>(".tf-pstep") ?? grip,
      target: (at) => {
        const step = at.closest<HTMLElement>(".tf-pstep[data-index]");
        return step !== null && bar?.contains(step) ? Number(step.dataset.index) : null;
      },
      over: (to) => (over = to),
      drop: (to) => move(index, to),
    });
  }
</script>

<div class="tf-pipe" class:tf-pwhose={whose !== null} bind:this={bar} {@attach onclose !== null && inlineEditor(onclose, { back: closeTo, focus: ".tf-pfilter, [aria-haspopup=menu]", layers })}>
  <div class="tf-psteps">
    <span class="tf-plab">Pipeline</span><span class="tf-psrc">{source === "value" ? "value" : "bytes"}</span><span class="tf-parrow" aria-hidden="true">→</span>
    {#each steps as step, i (i)}
      {@const name = stepName(step, commands)}
      <span
        class="tf-pstep"
        class:tf-pbad={failedAt === i}
        class:tf-puser={step.step === "command"}
        role="group"
        class:tf-pover={over === i}
        aria-label="Step {i + 1}, {name}"
        data-index={i}
      >
        <button
          type="button"
          class="tf-pgrip"
          aria-label="Move {name}"
          title="Drag, or press ← or →"
          onkeydown={(event) => gripKeys(event, i)}
          {@attach stepDrag(i)}
          ><svg width="10" height="12" viewBox="0 0 10 12" fill="currentColor" aria-hidden="true"
            ><circle cx="3" cy="2" r="1" /><circle cx="7" cy="2" r="1" /><circle cx="3" cy="6" r="1" /><circle cx="7" cy="6" r="1" /><circle
              cx="3"
              cy="10"
              r="1"
            /><circle cx="7" cy="10" r="1" /></svg
          ></button
        >
        {#if step.step === "jq"}
          <span class="tf-pname">jq</span>
          <input
            class="tf-parg tf-pfilter"
            aria-label="jq filter"
            spellcheck="false"
            value={step.filter}
            oninput={(event) => filterTyped(i, (event.currentTarget as HTMLInputElement).value, false)}
            onkeydown={(event) => filterKeys(event, i)}
          />
        {:else if step.step === "xpath"}
          <span class="tf-pname">XPath</span>
          <input
            class="tf-parg tf-pfilter"
            aria-label="XPath expression"
            spellcheck="false"
            value={step.expression}
            oninput={(event) => filterTyped(i, (event.currentTarget as HTMLInputElement).value, false)}
            onkeydown={(event) => filterKeys(event, i)}
          />
        {:else if step.step === "pretty"}
          <span class="tf-pname">pretty-print</span>
          <select
            class="tf-parg"
            aria-label="Format"
            value={step.format}
            onchange={(event) => onchange(withStep(steps, i, { step: "pretty", format: (event.currentTarget as HTMLSelectElement).value as PipeFormat }))}
          >
            {#each FORMATS as f (f.format)}<option value={f.format}>{f.label}</option>{/each}
          </select>
        {:else if step.step === "convert"}
          {@const from = step.from}
          {@const to = step.to}
          <span class="tf-pname">convert</span>
          <select
            class="tf-parg"
            aria-label="From"
            value={from}
            onchange={(event) => onchange(withStep(steps, i, { step: "convert", from: (event.currentTarget as HTMLSelectElement).value as PipeFormat, to }))}
          >
            {#each FORMATS as f (f.format)}<option value={f.format}>{f.label}</option>{/each}
          </select>
          <select
            class="tf-parg"
            aria-label="To"
            value={to}
            onchange={(event) => onchange(withStep(steps, i, { step: "convert", from, to: (event.currentTarget as HTMLSelectElement).value as PipeFormat }))}
          >
            {#each FORMATS as f (f.format)}<option value={f.format}>{f.label}</option>{/each}
          </select>
        {:else if step.step === "charset"}
          <span class="tf-pname">read as</span>
          <select
            class="tf-parg"
            aria-label="Character set"
            value={step.charset}
            onchange={(event) => onchange(withStep(steps, i, { step: "charset", charset: (event.currentTarget as HTMLSelectElement).value as Charset }))}
          >
            {#each CHARSETS as c (c.charset)}<option value={c.charset}>{c.label}</option>{/each}
          </select>
        {:else}
          <span class="tf-pname">{name}</span>
        {/if}
        <button type="button" class="tf-px" aria-label="Remove {name}" title="Remove" onclick={() => remove(i)}
          ><svg width="10" height="10" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" /></svg
          ></button
        >
      </span><span class="tf-parrow" aria-hidden="true">→</span>
    {/each}
    {#if renderers !== null}
      <span class="tf-pstep tf-prenderer">
        <select aria-label="Drawn by" value={renderer} onchange={(event) => onrenderer((event.currentTarget as HTMLSelectElement).value)}>
          {#each renderers as r (r.id)}<option value={r.id}>{r.label}</option>{/each}
        </select>
      </span>
    {:else}
      <span class="tf-pstep tf-prenderer">{shownAs}</span>
    {/if}
    <span class="tf-pmenu">
      <button bind:this={face} type="button" class="tf-btn tf-sm tf-ghost" aria-haspopup="menu" aria-expanded={adding} onclick={() => (adding = !adding)}
        >Add step…</button
      >
      <TfMenu bind:open={adding} opener={face} label="Add step" className="tf-pmenu-m" align="start" {layers}>
          <div class="tf-rsw-mh">Built in</div>
          {#each STEP_CHOICES as choice (choice.id)}
            <button type="button" role="menuitem" onclick={() => add(choice.make)}
              ><span>{choice.label}</span><span class="tf-rsw-kb">{choice.io}</span></button
            >
          {/each}
          <hr />
          <div class="tf-rsw-mh">Your commands</div>
          {#each commands as command (command.id)}
            <button type="button" role="menuitem" title={`${command.name}\n${command.command}`} onclick={() => add(() => ({ step: "command", id: command.id }))}
              ><span class="tf-pmenu-nm">{command.name}</span><TfPath class="tf-rsw-kb" path={programOf(command.command)} title={command.command} /></button
            >
          {/each}
          {#if onaddcommand !== undefined}
            <button type="button" role="menuitem" onclick={() => ((adding = false), onaddcommand?.())}><span>Add a command step…</span></button>
          {:else}
            <a role="menuitem" href="#/settings/renderers" onclick={() => (adding = false)}
              ><span>Add a command step…</span><span class="tf-rsw-kb">Settings › Renderers</span></a
            >
          {/if}
      </TfMenu>
    </span>
  </div>
  <div class="tf-acts tf-trail">
    <span class="tf-dim tf-small" aria-live="polite" title={whose}
      >{running ? "Running…" : status !== null ? status : whose !== null ? whose : steps.length > 0 ? "Not saved" : ""}</span
    >
    {#if onsave !== undefined && saved === null && steps.length > 0 && saving === null}
      {#if saves !== null}
        {#each saves as offer (offer.pattern)}
          <button
            type="button"
            class="tf-btn tf-sm"
            onclick={(event) => {
              saveFace = event.currentTarget;
              saving = { name: savedName, pattern: offer.pattern };
            }}>{offer.words}</button
          >
        {/each}
      {:else}
        <button type="button" class="tf-btn tf-sm" bind:this={saveFace} onclick={() => (saving = { name: savedName, pattern: savePattern })}
          >Save as default for <span class="tf-pmono">{savePattern}</span>…</button
        >
      {/if}
    {/if}
    {#if onsavename !== undefined && saved === null && steps.length > 0 && saving === null}
      <button
        type="button"
        class="tf-btn tf-sm"
        onclick={(event) => {
          saveFace = event.currentTarget;
          saving = { name: savedName, pattern: null };
        }}>Save pipeline…</button
      >
    {/if}
    {#if edited && steps.length > 0}
      <button type="button" class="tf-btn tf-sm tf-ghost" onclick={reset}>Reset</button>
    {/if}
    {#if onclose !== null}
      <button type="button" class="tf-btn tf-sm tf-ghost" onclick={onclose}>Close</button>
    {/if}
  </div>
  {#if saving !== null}
    <form
      class="tf-psave"
      {@attach inlineEditor(() => (saving = null), { back: () => saveFace ?? face, layers })}
      onsubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <label>Name <input aria-label="Pipeline name" bind:value={saving.name} placeholder="Gzipped JSON" spellcheck="false" /></label>
      {#if saving.pattern !== null}
        <label>Default for <input class="tf-pmono" aria-label="File pattern" size={patternSize} bind:value={saving.pattern} spellcheck="false" /></label>
      {/if}
      {#if saveNeeds !== null}<p class="tf-dwhy" role="status">{saveNeeds}</p>{/if}
      <button type="submit" class="tf-btn tf-sm tf-primary" disabled={storing || saveNeeds !== null}>Save</button>
      <button type="button" class="tf-btn tf-sm tf-ghost" onclick={() => (saving = null)}>Cancel</button>
      <span class="tf-dim tf-small tf-psave-note">A pipeline of the same name is replaced, and every pattern that uses it follows.</span>
    </form>
  {/if}
</div>
