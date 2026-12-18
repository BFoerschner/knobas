<!--
  **The value dialog** (#2973): one dialog over an adapter's page, opened by a press on a value, a name or a message's
  chip of a *values by step* block, in any of its views, or by a link from outside the block (its `open` key). A viewer:
  no footer, the scrim and `Esc` close it, and the page is as it was.

  - **Its writes on the left** (`value-dialog.ts`), where there is more than one: *Every write* of one of the item's own
    names, *At each pass of `<loop>`* for a parameter of a loop's pass, *Where it stands* for a message, every name that
    holds the same file. The write the press came from is picked; `↑` and `↓` and a press pick another, and the pick
    holds through a read of the watch, by its key. With one write the viewer has the whole width.
  - **The file viewer on the right** (`TfLooseDraw`), on the picked write's value. A message is the loose file the chip
    names, read from the page's source, with *Open in Messages* on the title line. A text is a loose file of its own,
    read from the view and never from the adapter: its bytes are the text, and its chain runs in the backend over the
    text the page hands (`text_piped`, ADR-0059 amended 2026-12-15, ruled on a Fable consult), as a schema's example's
    does. So *Render as*, the pipeline, *Open with ›*, *Download*, *Wrap* and *Copy* are the file viewer's own.
  - **The foot**: *Assigned from* and the expression, *Before this write it was …*, *Written at*, each where it is known.
-->
<script lang="ts">
  import { untrack } from "svelte";

  import { textPiped, textPipedSave } from "../../ipc/api";
  import type { LooseFile, PageLink } from "../../ipc/entity";
  import TfLooseDraw, { type LooseReads } from "../render/TfLooseDraw.svelte";
  import TfDialog from "../settings/TfDialog.svelte";
  import type { ViewZone } from "../../time/zone";
  import { entryClock, entryTitle } from "./timeline";
  import { buildValueDialog, followedInBlock, type DialogAsk, type DialogEntry } from "./value-dialog";
  import { tipWords, valueWords, type ValuesBlock } from "./values-by-step";

  let {
    block,
    ask,
    item = "item",
    loose = null,
    hrefOf,
    zone = null,
    onclose,
  }: {
    /** The block as the adapter nests it, so a loop keeps its passes. */
    block: ValuesBlock;
    /** What was pressed. */
    ask: DialogAsk;
    /** The word of the item's kind: *Set in the transfer*. */
    item?: string;
    /** How the page reads its loose files; `null` on a detail, where a message can't be read. */
    loose?: LooseReads | null;
    hrefOf: (opens: PageLink) => string | null;
    /** The zone the view says its times in (#3002), `null` for the reader's clock. */
    zone?: ViewZone;
    onclose: () => void;
  } = $props();

  const model = $derived(buildValueDialog(block, ask, item));
  /**
   * The write picked, by its key: the one the press came from, until the reader picks another. A key and not a place, so
   * a read of the watch that brings a write before it keeps the same one picked.
   */
  let chosen = $state<string | null>(untrack(() => model.entries[model.picked]?.key ?? null));
  const pickedAt = $derived.by(() => {
    const at = chosen === null ? -1 : model.entries.findIndex((entry) => entry.key === chosen);
    return at >= 0 ? at : model.picked;
  });
  const entry = $derived<DialogEntry | null>(model.entries[pickedAt] ?? null);
  const split = $derived(model.entries.length > 1);

  const messages = $derived(entry?.value?.type === "file" ? hrefOf(entry.value.opens) : null);

  /** A text value as a loose file of its own: its bytes the text in UTF-8, its chain run in the backend on the text. */
  const asFile = $derived.by((): { file: LooseFile; reads: LooseReads } | null => {
    if (entry === null || entry.value?.type !== "text") return null;
    const { text } = entry.value;
    const bytes = new TextEncoder().encode(text);
    const file: LooseFile = { key: `value:${entry.key}`, path: entry.name, size: bytes.length };
    return {
      file,
      reads: {
        id: `${loose?.id ?? "values"}/value`,
        page: loose?.page ?? "",
        bytes: () => Promise.resolve({ read: { outcome: "read" }, bytes }),
        piped: (on, steps) => textPiped(text, on.path, steps),
        save: (on, steps, name) => textPipedSave(text, on.path, steps, name ?? on.path),
      },
    };
  });

  let list = $state<HTMLOListElement>();
  function walk(event: KeyboardEvent, at: number) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const next = at + (event.key === "ArrowDown" ? 1 : -1);
    const to = model.entries[next];
    if (to === undefined) return;
    event.preventDefault();
    chosen = to.key;
    list?.querySelectorAll<HTMLButtonElement>(".tf-vd-row")[next]?.focus();
  }
</script>

{#snippet toMessages()}
  {#if messages !== null}<a class="tf-btn" href={messages} onclick={onclose}>Open in Messages</a>{/if}
{/snippet}

<TfDialog title={model.tag === undefined ? model.title : `${model.title} ${model.tag}`} subtitle={model.subtitle} {onclose} className="tf-viewer tf-vd" {...messages !== null ? { actions: toMessages } : {}}>
  {#snippet body()}
    <div class={["tf-vd-main", { "tf-vd-split": split }]}>
      {#if split}
        <nav class="tf-vd-list" aria-label={model.listHeading}>
          <h3>{model.listHeading}</h3>
          <ol bind:this={list}>
            {#each model.entries as one, at (one.key)}
              <li>
                <button type="button" class="tf-vd-row" aria-current={at === pickedAt ? "true" : undefined} tabindex={at === pickedAt ? 0 : -1} onclick={() => (chosen = one.key)} onkeydown={(event) => walk(event, at)}>
                  <span class="tf-vd-top">
                    <span class="tf-vd-step">{one.step}</span>
                    {#if one.at !== undefined}{@const t = entryClock(one.at, zone)}<time class="tf-vd-at" datetime={one.at} title={entryTitle(one.at, zone)}>{t.clock}<span class="tf-tl-ms">{t.ms}</span></time>{/if}
                  </span>
                  {#if one.role !== null}<span class="tf-vd-said">{one.role}</span>
                  {:else if one.value !== undefined}<span class="tf-vd-said tf-mono">{valueWords(one.value, 60)}</span>
                  {:else}<span class="tf-vd-said tf-dim">gone</span>{/if}
                </button>
              </li>
            {/each}
          </ol>
        </nav>
      {/if}
      <div class="tf-vd-viewer">
        {#if entry === null}
          <p class="tf-vd-none tf-dim">The window drawn no longer holds it.</p>
        {:else if entry.value === undefined}
          <p class="tf-vd-none tf-dim">This write let it go.</p>
        {:else if entry.value.type === "file"}
          {#if loose !== null}
            {#key entry.value.file.key}<TfLooseDraw file={entry.value.file} before={followedInBlock(block, entry.value.file)} reads={loose} copy wrap />{/key}
          {:else}
            <p class="tf-vd-none tf-dim">Open the {item} on its page to read {entry.value.opens.label}.</p>
          {/if}
        {:else if asFile !== null}
          {#if entry.value.cut === true}<p class="tf-vnote">The source cut this value at its limit: what is drawn is its start.</p>{/if}
          {#key entry.key}<TfLooseDraw file={asFile.file} reads={asFile.reads} copy wrap />{/key}
        {/if}
      </div>
    </div>
    {#if entry !== null && (entry.expression !== undefined || entry.before !== undefined || entry.at !== undefined)}
      <dl class="tf-vd-foot">
        {#if entry.expression !== undefined}<div><dt>Assigned from</dt><dd class="tf-mono" title={entry.expression}>{entry.expression}</dd></div>{/if}
        {#if entry.before !== undefined}<div><dt>Before this write it was</dt><dd class="tf-mono" title={tipWords(entry.before)}>{valueWords(entry.before, 160)}</dd></div>{/if}
        {#if entry.at !== undefined}{@const t = entryClock(entry.at, zone)}<div><dt>Written at</dt><dd><time datetime={entry.at} title={entryTitle(entry.at, zone)}>{t.clock}<span class="tf-tl-ms">{t.ms}</span></time></dd></div>{/if}
      </dl>
    {/if}
  {/snippet}
</TfDialog>
