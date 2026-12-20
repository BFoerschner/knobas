<!--
  The new shell's one create-ticket dialog (#1451): the project the ticket
  goes in, its type and, where the surface lets the reader word it
  (`words`), its title and body. Standup files an action item's own words
  (the words drawn as a note); a failed run's problem block files a title
  and body prefilled from the failing test, which the reader may change.
  The projects are `list_projects`', read by the surface.

  A project the source's credential cannot file in (`refused_writes`, #2052,
  asked about every project drawn) stays pickable, and picked draws *Create
  ticket* disabled with the reason above it: another project may take it.

  It arrives on what it waits on. A failed run fills the title in and asks only for a project, so it arrives on *Project*, and typing
  there is choosing one: nothing is filed until *Create ticket*, and the field shows what was chosen. With a project chosen or no title,
  it arrives on *Title* (F-453), so typing doesn't move the project, and shift-`Tab` reaches *Type* and *Project*.

  A surface that names a `draftKey` keeps what was changed through `Esc` and ×, as *New page* does (F-647). *Cancel* is the
  explicit discard, and a queued ticket ends the draft too.

  Like *New page*, it waits for the surface's answer (#3154): a queued ticket closes it, a refused one leaves it open with
  what was typed. *Create ticket* is off until then. A dialog opened again on the same draft waits for the same answer and
  closes on it, so one press files one ticket.
-->
<script lang="ts" module>
  import { SvelteSet } from "svelte/reactivity";

  /** The drafts whose ticket is on its way to the queue: a `draftKey`, or the dialog's own id where it has none. */
  const sending = new SvelteSet<string>();
  /** How to close the dialog drawn on a draft now, which may not be the one that sent it. */
  const drawn = new Map<string, () => void>();

  /** Tests only: no ticket is on its way. */
  export function forgetSending(): void {
    sending.clear();
    drawn.clear();
  }
</script>

<script lang="ts">
  import { onDestroy, untrack } from "svelte";

  import type { Project } from "../ipc/entity";
  import { askInto, refusalOf, refusedAttrs, type RefusedWrite, type RefusedWritesPort, type WriteAsk } from "../shell/refused-writes";
  import { canFile, projectEntity, type TicketDraft } from "./create-ticket";
  import { drafts } from "./drafts.svelte";
  import { layers as sharedLayers, type Layers } from "./layers.svelte";
  import TfDialog from "./settings/TfDialog.svelte";

  let {
    draft,
    projects,
    words = false,
    layers = sharedLayers,
    refusedWrites,
    draftKey,
    onclose,
    onfile,
  }: {
    /** Where what was typed outlives the dialog; with none, it goes with the dialog. */
    draftKey?: string | undefined;
    /** What the dialog opens with. */
    draft: TicketDraft;
    projects: readonly Project[];
    /** Draw the title and body as fields; otherwise the title is a note and the body is the surface's. */
    words?: boolean;
    layers?: Layers;
    /** What the projects' sources' credentials cannot write (#2052); the bridge's when left out. */
    refusedWrites?: RefusedWritesPort | undefined;
    onclose: () => void;
    /** Whether the ticket was queued: the dialog closes on `true`, and stays with what was typed on `false`. */
    onfile: (draft: TicketDraft & { project: string }) => Promise<boolean>;
  } = $props();

  const uid = $props.id();

  /** What this dialog's ticket is known by while it is on its way. */
  const ticket = untrack(() => draftKey) ?? uid;
  const close = () => onclose();
  drawn.set(ticket, close);
  onDestroy(() => {
    if (drawn.get(ticket) === close) drawn.delete(ticket);
  });

  let editing = $state<TicketDraft>(
    untrack(() => ({ ...draft, ...(draftKey !== undefined && drafts.has(draftKey) ? (JSON.parse(drafts.get(draftKey)) as TicketDraft) : {}) })),
  );
  /** Read once: choosing a project mustn't change where a field that went away would hand focus. */
  const arriveOnProject = untrack(() => editing.project === null && editing.title.trim() !== "");

  // Only what differs from what the dialog opened with is a draft, so one opened and left holds nothing back.
  $effect(() => {
    if (draftKey === undefined) return;
    const same = editing.project === draft.project && editing.type === draft.type && editing.title === draft.title && editing.body === draft.body;
    const words = same ? "" : JSON.stringify(editing);
    untrack(() => drafts.put(draftKey, words));
  });

  /** *Cancel*: the explicit discard. */
  function discard(): void {
    if (draftKey !== undefined) drafts.forget(draftKey);
    onclose();
  }

  let refused = $state<RefusedWrite[]>([]);
  /** As a string, so the same projects drawn again ask nothing again. */
  const asks = $derived(JSON.stringify(projects.map((project) => ({ entity: projectEntity(project), op: "create_ticket" }))));
  $effect(() => askInto(JSON.parse(asks) as WriteAsk[], refusedWrites, (answer) => (refused = answer)));
  const cannot = $derived(refusalOf(refused, editing.project, "create_ticket"));

  async function file() {
    const filed = { ...editing };
    if (sending.has(ticket) || cannot !== null || !canFile(filed)) return;
    sending.add(ticket);
    try {
      if (!(await onfile(filed))) return;
      drafts.forget(ticket);
      drawn.get(ticket)?.();
    } finally {
      sending.delete(ticket);
    }
  }
</script>

<TfDialog why={editing.project === null ? "Choose a project." : editing.type.trim() === "" ? "Say what type it is." : editing.title.trim() === "" ? "Give it a title." : null} title="Create a ticket" {layers} {onclose}>
  {#snippet body()}
    {#if !words}<p class="tf-dlg-note">{editing.title}</p>{/if}
    <div class="tf-formgrid">
      <label for="tf-ct-project-{uid}">Project <small class="tf-req">required</small></label>
      <select
        id="tf-ct-project-{uid}"
        aria-label="Project the ticket goes in"
        data-arrive={arriveOnProject ? "" : undefined}
        value={editing.project ?? ""}
        onchange={(event) => (editing.project = event.currentTarget.value || null)}
      >
        <option value="">Choose…</option>
        {#each projects as project (projectEntity(project))}
          <option value={projectEntity(project)}>{project.name ?? project.key}</option>
        {/each}
      </select>
      <label for="tf-ct-type-{uid}">Type <small class="tf-req">required</small></label>
      <input
        id="tf-ct-type-{uid}"
        type="text"
        aria-label="Ticket type"
        value={editing.type}
        oninput={(event) => (editing.type = event.currentTarget.value)}
      />
      {#if words}
        <label for="tf-ct-title-{uid}">Title <small class="tf-req">required</small></label>
        <input
          id="tf-ct-title-{uid}"
          type="text"
          aria-label="Ticket title"
          data-arrive
          value={editing.title}
          oninput={(event) => (editing.title = event.currentTarget.value)}
        />
      {/if}
      {#if words}
        <label for="tf-ct-body-{uid}">Description</label>
        <textarea
          id="tf-ct-body-{uid}"
          aria-label="Ticket description"
          rows="8"
          value={editing.body}
          oninput={(event) => (editing.body = event.currentTarget.value)}
        ></textarea>
      {/if}
    </div>
    {#if cannot !== null}<p class="tf-dlg-note tf-fail">{cannot}</p>{/if}
  {/snippet}
  {#snippet footer()}
    <button class="tf-btn tf-ghost" onclick={discard}>Cancel</button>
    <button
      class="tf-btn tf-primary"
      {...refusedAttrs(cannot)}
      disabled={!canFile(editing) || sending.has(ticket)}
      onclick={() => void file()}
    >
      Create ticket
    </button>
  {/snippet}
</TfDialog>
