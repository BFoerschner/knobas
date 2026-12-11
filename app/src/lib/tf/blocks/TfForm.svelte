<!--
  A *form* block (spec #2870, #2872; CONTEXT.md *form*): an entry's fields, each drawn by its kind with its label, its
  hint beside it and its description under it, and one *Save*. A field the reader changed is marked *was → is*; one
  edited back to its value as read loses its mark. A number that doesn't parse says so under it and holds *Save* off
  with that reason. *Reset* puts every field back. *Save* is off while nothing changed, and its reason stands beside it
  in words, as the Controls section's enabled rule asks.

  *Save* is a source action pressed as any other is (`host.act`): queued on the form's item, or on the address it
  stands on where it names none, with the changed fields' new values by field id, and echoed beside it, *queued* then
  *sent*, as a page head's write is. A read that lands keeps each edit that still differs from the value read, so once a
  saved value is read back its mark goes.

  **Under the watch** (#2873, ADR-0067) a read lands field by field, while the reader types too: its fields hold their own
  words (`data-own-words`), so the page keeps no part of the form as drawn for them. A field the reader hasn't touched
  takes the value read; one holding an edit keeps it, and where the source's value under it changed since the edit
  began, says *Now <value> on the source* at the head of its mark's line, its mark's *was* the new value. Drawn from the mirror, the fields are read-only and *Save* is off with the
  reason (`from-sync.ts`). The page keys this component by the address it draws, so an edit never follows the reader to
  another lane.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import type { FormField, ViewAction } from "../../ipc/entity";
  import { holdLeaving } from "../leave-guard.svelte";
  import TfStateChip from "../TfStateChip.svelte";
  import type { ActOn, BlockHost } from "./TfBlocks.svelte";
  import { changedValues, fieldProblem, keptBegan, keptEdits, markOf, saveBlocked, shownValue, sourceChange, type FormBlock } from "./form";

  let { block, host }: { block: FormBlock; host: BlockHost } = $props();

  /** The reader's edits by field id: only those that differ from the value read. */
  let edits = $state(new Map<string, string>());
  /** The value each edit began from, as read when the reader first changed its field: what *Now … on the source* reads. */
  let began = $state.raw(new Map<string, string>());

  // A read that lands keeps only the edits that still differ from what it read.
  $effect.pre(() => {
    const fields = block.fields;
    const kept = keptEdits(fields, edits);
    if (kept.size !== edits.size) {
      edits = kept;
      began = keptBegan(fields, kept, began);
    }
  });

  const id = $props.id();
  const saveLabel = $derived(block.save.label ?? "Save");
  const blocked = $derived(saveBlocked(block, edits));
  const changed = $derived(changedValues(block.fields, edits));
  /** *Save* as the source action it queues, with the changed values; where it is pressed, for its echo. */
  const action = $derived<ViewAction>({
    write_op: "source_action",
    label: saveLabel,
    fields: [],
    confirm: null,
    primary: true,
    danger: false,
    entity: block.item ?? null,
    values: { ...Object.fromEntries(changed), id: block.save.id },
    disabled: blocked,
    with_settings: false,
    line_comments: "none",
  });
  const on = $derived<ActOn>({ entity: null, title: block.title ?? "", place: "form" });
  const echo = $derived(host.echo?.([action], on) ?? null);

  function edit(field: FormField, value: string): void {
    if (field.read_only === true) return;
    const next = new Map(edits);
    next.set(field.id, value);
    edits = keptEdits(block.fields, next);
    began = keptBegan(block.fields, edits, began);
  }

  function reset(): void {
    edits = new Map();
    began = new Map();
  }

  // While a field holds unsaved input, a change of address asks *Discard your changes?* first; *Discard* drops it here.
  onMount(() => holdLeaving({ unsaved: () => edits.size > 0, discard: reset }));

  function save(): void {
    if (blocked === null) host.act(action, on);
  }
</script>

<section class="tf-bform" aria-label={block.title ?? "Form"}>
  {#if block.title !== undefined}<h3 class="tf-cgroup-h">{block.title}</h3>{/if}
  <div class="tf-formgrid tf-bform-grid">
    {#each block.fields as field (field.id)}
      {@const kind = field.kind}
      {@const value = shownValue(field, edits)}
      {@const mark = markOf(field, edits)}
      {@const moved = sourceChange(field, edits, began)}
      {@const problem = fieldProblem(field, edits)}
      {@const fid = `${id}-${field.id}`}
      {@const readOnly = field.read_only === true}
      {@const wide = kind.type === "long_text" || kind.type === "on_off"}
      <!-- A wide field and a tick take the whole row (Controls, *Forms*): a long text under its label, and an on/off a
           tick with its label beside it, as a source action's dialog draws one. What stands under either does too. -->

      {#if kind.type === "on_off"}
        <label class="tf-ck" for={fid}
          ><input id={fid} type="checkbox" role="switch" disabled={readOnly} checked={value === "true"} onchange={(e) => edit(field, String(e.currentTarget.checked))} />
          {field.label}{#if field.hint !== undefined}<span class="tf-bform-hint">{field.hint}</span>{/if}</label
        >
      {:else}
      <label for={fid}>{field.label}</label>
      <div class="tf-bform-f" class:tf-fwide={wide} class:tf-bform-changed={mark !== null}>
        {#if kind.type === "long_text"}
          <textarea id={fid} rows="3" readonly={readOnly} {value} data-own-words oninput={(e) => edit(field, e.currentTarget.value)}></textarea>
        {:else if kind.type === "choice"}
          <select id={fid} disabled={readOnly} {value} onchange={(e) => edit(field, e.currentTarget.value)}>
            {#each kind.options as option (option.value)}<option value={option.value}>{option.label}</option>{/each}
          </select>
        {:else}
          <input
            id={fid}
            type="text"
            inputmode={kind.type === "number" ? "decimal" : undefined}
            readonly={readOnly}
            aria-invalid={problem !== null ? "true" : undefined}
            {value}
            data-own-words
            oninput={(e) => edit(field, e.currentTarget.value)}
          />
        {/if}
        {#if field.hint !== undefined}<span class="tf-bform-hint">{field.hint}</span>{/if}
      </div>
      {/if}
      {#if problem !== null}<span class="tf-bform-bad" class:tf-bform-wide={wide} role="status">{problem}</span>{/if}
      <!-- What changed on the source under the edit stands first in the mark's own line, so naming it moves nothing. -->
      {#if mark !== null}<span class="tf-chg tf-bform-mark" class:tf-bform-wide={wide} title={moved === null ? mark : `${moved} · ${mark}`}
          >{#if moved !== null}<span class="tf-bform-now" role="status">{moved}</span>{" · "}{/if}{mark}</span
        >{/if}
      {#if field.description !== undefined}<span class="tf-bform-desc" class:tf-bform-wide={wide}>{field.description}</span>{/if}
    {/each}
  </div>
  <div class="tf-bform-acts">
    {#if echo !== null}<TfStateChip text={echo} tone="info" class="tf-queued-mark" />{/if}
    {#if blocked !== null}<p class="tf-dwhy" role="status">{blocked}</p>{/if}
    <button
      type="button"
      class="tf-btn tf-sm"
      aria-disabled={edits.size === 0 ? "true" : undefined}
      title={edits.size === 0 ? "Nothing to reset." : undefined}
      onclick={() => {
        if (edits.size > 0) reset();
      }}>Reset</button
    >
    <button type="button" class="tf-btn tf-sm tf-primary" aria-disabled={blocked !== null ? "true" : undefined} title={blocked ?? undefined} onclick={save}>{saveLabel}</button>
  </div>
</section>
