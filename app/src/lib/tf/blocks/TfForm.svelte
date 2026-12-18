<!--
  A *form* block (spec #2870, #2872; CONTEXT.md *form*): an entry's fields, each drawn by its kind with its label, its
  hint beside it and its description under it, and one *Save*. A field the reader changed is marked *was → is*; one
  edited back to its value as read loses its mark. A number that doesn't parse says so and holds *Save* off with that
  reason. *Reset* puts every field back. *Save* is off while nothing changed, and its reason stands in words just left
  of the buttons, as the Controls section's enabled rule asks of a form block.

  **Drawn as the mockup's landscape entry** (#2907): a panel, its title above it and a foot band under the fields, what
  the form says at the foot's start (*2 values changed. Nothing is sent until you save.*, or what *Test* or *Save*
  answered) and the buttons at its end. A field's mark, and why its value can't be saved, stand on the field's own row,
  in room held for them, so marking a field moves nothing below it (on a narrow form, on a line under the field held
  the same way). A number is short, its unit after it; a read-only field is a greyed box where the others stand.

  *Save* is a source action pressed as any other is (`host.act`): queued on the form's item, or on the address it
  stands on where it names none, with the changed fields' new values by field id and their values as read under
  `knobas:read` (#2935), so the adapter can refuse one that moved on the source since. Their labels go along for the held
  panel (#2967). It is echoed beside the form, *queued* then *sent*, as a page head's write is. A read that lands keeps
  each edit that still differs from the value read, so once a saved value is read back its mark goes.

  **Under the watch** (#2873, ADR-0067) a read lands field by field, while the reader types or picks too: the form holds its
  fields' words itself (`data-own-words` on its box, so every control it draws, #2913), and the page keeps no part of
  it as drawn for them. A field the reader hasn't touched takes the value read; one holding an edit keeps it, and where the source's value under it changed since the edit
  began, says *Now <value> on the source* at the head of its mark's line, its mark's *was* the new value. Drawn from the mirror, the fields are
  read-only and *Save* is off with the reason (`from-sync.ts`). The page keys this component by the address it draws, so an edit never follows the reader to
  another lane.

  *Test* (#2874), where the form has one and the host sends it (`host.direct`), stands first of the buttons, as the
  mockup draws it, and sends its action directly with every field as read and as edited: nothing is queued and nothing
  read after it. *Testing…*, then its answer, stand at the start of the buttons' row in its tone, until a field changes
  or *Test* is pressed again; an answer to values since edited is dropped.

  A **secret** field (#2875) is a short password box, empty until typed in, saying *set* or *not set* beside it, with
  *Show* while it holds what the reader typed; left empty it is unchanged. Typed, it is marked *changed*, never with a
  value, and *Save* goes **directly** (`host.direct`), never queued: *Saving…* stands where *Test*'s answer does, every
  field is held as typed until the answer, and no read prunes an edit meanwhile. Done says *Saved.* (or the source's
  line) and drops the typed secret; the page reads the view again, which takes the other marks away. A refusal keeps the
  input and says the source's reason; no answer says it may have been stored, and it is not sent again. What was typed
  lives in this component alone and goes with it: *Discard*, or the form gone, drops a *Save* or *Test* still waiting
  behind the source's four reads in flight, never sent, and frees the form at once; the answer of one already out lands
  nowhere.

  **Direct only, the ask and the address after** (spec #2879, #2882). A *Save* the page's adapter declares direct only
  (`host.directOnly`) is always sent directly, whatever changed, as a direct write: *Recover, sending…*, its button's
  words as the adapter wrote them, where *Saving…* stands, and its answer in them (*Recover refused: <reason>*), since
  the shell never inflects a source's words; it only drops a last *…*, which marks the button that asks first (#2961),
  so *Recover…* says *Recover, sending…* and its dialog's primary reads *Recover*. A *Save* that carries an ask asks once on
  the press, its sentence head completed with the changed fields by their labels (*Recover transfer 4711 with changes
  to status?*): in the page's dialog (`host.confirm`) where it goes directly, as the queued write's own sentence
  otherwise.
  Where the form names an address after, a direct write that is done drops the edit, which the source now holds, and
  the page opens that view state (`viewState.openAt`), its *Overview*; without one the form stays and is read again.

  A **loose-file** field (spec #2879, #2883; ADR-0069 *Edited and sent back*) holds a loose file: its path and size, and
  *Edit*. Its bytes are read once when the form is drawn (`host.loose.bytes`, which the backend keeps for the session
  where the file never changes); a watch read that lands the same key reads nothing again, and the bytes live in this
  component alone. *Reading …* stands while they are read. *Edit* opens the shared editor (`TfTextEditor`) on them
  decoded in UTF-8; where they aren't valid UTF-8 it offers *Read as Windows-1252*, never applied by itself, and the set
  picked holds for the field. Under an edit made in UTF-8 the offer stands, as the way out of *Save*'s reason, and asks
  before it drops that edit. A file that is binary, too large or no longer there says why in the Code page's words and
  *Edit* stays off; one the source kept says so in the viewer's line and is edited as any other. An edit is kept while
  it differs from the bytes as read in that set: marked *changed*, it makes *Save* a direct write, and a character the
  set can't hold is named with its line under the editor and holds *Save* off with that reason. *Save* hands it as its
  key and its bytes written in the set picked; an unedited one as its bytes as read (`loose-field.ts`). *Reset* puts it
  back.

  **Checking an edit** (spec #2879, #2884). Beside *Edit* stand *View* and, on a changed loose file alone, *Show changes*;
  each opens its panel in the editor's place, and pressed again closes it. *Show changes* draws the app's line diff of
  the text as read and as edited, in the set picked (`TfDiffView`, as *Commit change…* draws an edit). *View* runs the
  Code page's viewer (`TfLooseDraw`) on the text as edited, read-only, with *Render as* and the pipeline: its bytes are
  the text in UTF-8, the set the viewer reads, so a loose file read as Windows-1252 reads there as in the editor; its chain
  runs in the backend on that text (`text_piped`), is for looking and never reaches what *Save* sends; and it draws no
  *Download*, so nothing of the edit is saved from it. The editor stays mounted, hidden, while either stands, so *Edit*
  returns to it with its caret and its scroll where they were. **Zen** works while a panel is open, as on the Code page:
  it keeps the open field and its panel, and hides the page and the form around them (`zen.svelte.ts`).

  A **long `choice`** (#3018): a `choice` with `CHOICE_SEARCH_FROM` (9) or more options is drawn as `TfChoiceBox`
  instead of a plain `<select>`: focusing opens its list, typing narrows anywhere in the option's label, arrow keys move,
  `Enter` or a click takes an option, `Esc` puts back what was picked, non-option text leaves the value unchanged, and a
  read landing while the list is open keeps both what was typed and the list's place. Short lists stay a `<select>`.
-->
<script lang="ts">
  import { flushSync, onMount, untrack } from "svelte";
  import type { FormField, ViewAction } from "../../ipc/entity";
  import type { DirectReply } from "../../ipc/sources";
  import { ipcErrorMessage } from "../../ipc";
  import { textPiped } from "../../ipc/api";
  import { actionName } from "../../detail/view/actions";
  import TfDiffView from "../diff/TfDiffView.svelte";
  import { lineDiff } from "../diff/line-diff";
  import TfLooseDraw, { type LooseReads } from "../render/TfLooseDraw.svelte";
  import { zen } from "../zen.svelte";
  import { holdLeaving } from "../leave-guard.svelte";
  import TfStateChip from "../TfStateChip.svelte";
  import TfTextEditor from "../TfTextEditor.svelte";
  import TfChoiceBox from "./TfChoiceBox.svelte";
  import { isSearchableChoice } from "./choice-box";
  import { sized } from "../../render/pipeline";
  import { stampLabel } from "../../time/format";
  import { decoded, encoded, heldOf, notEditable, offersWindows1252, unholdable, type Charset, type LooseHeld } from "./loose-field";
  import type { ActOn, BlockHost, DirectCall } from "./TfBlocks.svelte";
  import { askOf, changedLine, DIRECT_FOLLOWS, directFields, directShape, directWordsOf, doingOf, fieldProblem, holdsNoValue, keptBegan, keptEdits, looseChanged, markOf, markSides, proposalLine, proposedEdits, queuedValues, readValue, SAVE_WORDS, saidOfFailure, saidOfReply, saveBlocked, SAVING, secretChanged, shownValue, sourceChange, TEST_WORDS, testBlocked, TESTING, unchangedSecretsLine, type DirectWords, type FormBlock, type Said } from "./form";

  let { block, host }: { block: FormBlock; host: BlockHost } = $props();

  /** The reader's edits by field id: only those that differ from the value read (seeded from `proposed`, #3019). */
  let edits = $state(new Map<string, string>());
  /** The initial proposed values seeded when the form opened (#3019): what `own` compares the reader's typing against. */
  let baseline = $state.raw(new Map<string, string>());
  /** Field ids the reader explicitly changed away from their initial value (proposed if any, else as read) (#3019). */
  let own = $state(new Set<string>());
  /** The value each edit began from, as read when the edit or proposal began: what *Now … on the source* reads. */
  let began = $state.raw(new Map<string, string>());
  /** Whether the proposal was dismissed locally (when `proposal.dismiss` is absent or no `viewState.openAt` stands). */
  let dismissed = $state(false);
  /** Whether a queued *Save* was submitted on this proposal, waiting for a read to confirm it before dismissing (#3019). */
  let queuedProposalSave = $state(false);

  /** Whether a *Save* that changes a secret is out (#2875): every field holds as typed until it answers. */
  let saving = $state(false);
  /** The secret fields whose typed value is shown, by id (#2875). */
  let shown = $state(new Set<string>());
  /** Whether this form instance has seeded its initial `proposed` values once on live fields (#3019). */
  let seeded = false;

  // Seed `proposed` values once on live fields, then keep only edits that still differ from each read that lands; none
  // is dropped while a direct save is out. A read that lands treats proposed values identically to reader-typed edits.
  $effect.pre(() => {
    const fields = block.fields;
    if (saving) return;
    if (!seeded && host.synced?.() !== true) {
      seeded = true;
      const initial = proposedEdits(fields);
      if (initial.size > 0) {
        edits = initial;
        baseline = new Map(initial);
        began = keptBegan(fields, initial, new Map());
      }
      return;
    }
    const kept = keptEdits(fields, edits);
    if (kept.size !== edits.size) {
      const nextOwn = new Set(own);
      for (const id of edits.keys()) if (!kept.has(id)) nextOwn.delete(id);
      own = nextOwn;
      edits = kept;
      began = keptBegan(fields, kept, began);
    }
  });

  // ---- loose-file fields (#2883): each loose file's bytes, read once, and the set it is edited in ----

  /** What each loose file's byte read came to, by its key: read once while the form stands. */
  let held = $state.raw(new Map<string, LooseHeld>());
  /** The character set each loose-file field is edited in, by field id: UTF-8 until *Read as Windows-1252*. */
  let charsets = $state.raw(new Map<string, Charset>());
  /** What each loose-file field's open panel draws, by id (#2884): its editor, *View* or *Show changes*. */
  type Panel = "edit" | "view" | "changes";
  let panels = $state.raw(new Map<string, Panel>());
  /** What *View* reads, by field id: the text it stands on and the reads made of it, held while it stands. */
  let views = $state.raw(new Map<string, { text: string; reads: LooseReads }>());
  /** Where the page stood in each field's editor when the reader left it for *View* or *Show changes*. */
  const left = new Map<string, number>();
  let formEl = $state<HTMLElement | null>(null);

  type LooseField = FormField & { kind: Extract<FormField["kind"], { type: "loose_file" }> };
  const isLoose = (field: FormField): field is LooseField => field.kind.type === "loose_file";
  /** The keys of the form's loose files, as one string: a watch read that lands the same ones reads nothing. */
  const looseKeys = $derived(block.fields.flatMap((field) => (isLoose(field) ? [field.kind.file.key] : [])).join("\n"));
  $effect(() => {
    void looseKeys;
    untrack(() => {
      for (const field of block.fields) {
        if (!isLoose(field) || held.has(field.kind.file.key)) continue;
        const file = field.kind.file;
        const reads = host.loose;
        const land = (one: LooseHeld) => (held = new Map(held).set(file.key, one));
        if (reads === undefined) {
          land({ kind: "refused", why: "a loose file is read on its page" });
          continue;
        }
        land({ kind: "reading" });
        reads.bytes(file).then(
          (got) => land(heldOf(got)),
          (error: unknown) => land({ kind: "refused", why: ipcErrorMessage(error) }),
        );
      }
    });
  });

  /** Why *Edit* is off on a loose-file field the source draws read-only, a draw from the mirror among them. */
  const READ_ONLY_FILE = "The source draws this field read-only, so it is not edited here";
  const heldFor = (field: LooseField): LooseHeld => held.get(field.kind.file.key) ?? { kind: "reading" };
  const charsetOf = (field: FormField): Charset => charsets.get(field.id) ?? "utf-8";
  /** The bytes as read, decoded in the field's set: what its editor opens on; empty until read. */
  function asRead(field: LooseField): string {
    const one = heldFor(field);
    return one.kind === "read" ? decoded(one, charsetOf(field)) : "";
  }

  /** The reader typed `text` into a loose file's editor: kept as an edit while it differs from the bytes as read. */
  function editLoose(field: LooseField, text: string): void {
    if (saving) return;
    const next = new Map(edits);
    const nextOwn = new Set(own);
    if (text === asRead(field)) {
      next.delete(field.id);
      nextOwn.delete(field.id);
    } else {
      next.set(field.id, text);
      nextOwn.add(field.id);
    }
    own = nextOwn;
    edits = keptEdits(block.fields, next);
    began = keptBegan(block.fields, edits, began);
    queuedProposalSave = false;
    forgetSaid();
  }

  /**
   * Read field `field`'s bytes in Windows-1252 (#2883), the set then held for it. Offered while the bytes aren't UTF-8 and
   * the set is, an edit too: one made on the bytes read in UTF-8 can't be written back, so it goes, and that asks first
   * (the removal rule) in the page's dialog.
   */
  async function readAsWindows1252(field: LooseField): Promise<void> {
    if (saving) return;
    if (edits.has(field.id)) {
      const yes = await (host.confirm?.({
        title: `Read ${field.label} as Windows-1252?`,
        body: "The edit you made to it in UTF-8 goes, and the editor opens again on its bytes as read.",
        primary: "Read as Windows-1252",
      }) ?? Promise.resolve(true));
      if (!yes || saving) return;
      const next = new Map(edits);
      next.delete(field.id);
      edits = next;
      const nextOwn = new Set(own);
      nextOwn.delete(field.id);
      own = nextOwn;
      began = keptBegan(block.fields, edits, began);
      forgetSaid();
    }
    charsets = new Map(charsets).set(field.id, "windows-1252");
  }

  /** Field `field`'s open panel; *Show changes* gives way to the editor once the edit is gone. */
  function panelOf(field: FormField): Panel | null {
    const one = panels.get(field.id) ?? null;
    return one === "changes" && !edits.has(field.id) ? "edit" : one;
  }

  /** The textarea of field `id`'s editor, while it is mounted. */
  const editorOf = (id: string): HTMLTextAreaElement | null => formEl?.querySelector<HTMLTextAreaElement>(`.tf-bform-loose[data-loose="${CSS.escape(id)}"] .tf-editor textarea`) ?? null;
  const scrollerOf = (el: Element): HTMLElement | null => el.closest<HTMLElement>(".tf-bmain, .tf-main");

  /** What *View* reads for `field` (#2884): the text as edited in UTF-8, and its chain run on that text, saved nowhere. */
  function viewReads(text: string): LooseReads | null {
    const loose = host.loose;
    if (loose === undefined) return null;
    const bytes = new TextEncoder().encode(text);
    return {
      id: `${loose.id}/edit`,
      page: loose.page,
      bytes: () => Promise.resolve({ read: { outcome: "read" }, bytes }),
      piped: (file, steps) => textPiped(text, file.path, steps),
    };
  }

  /** *View* of `field` on `text`. */
  function viewOn(field: LooseField, text: string): void {
    const reads = viewReads(text);
    if (reads !== null) views = new Map(untrack(() => views)).set(field.id, { text, reads });
  }

  // *Reset*, a done *Save* or a read that lands may change the text under a *View* that stands: it then draws the text
  // as it now stands, as *Show changes* does, and not the edit it was opened on.
  $effect.pre(() => {
    for (const field of block.fields) {
      if (!isLoose(field) || heldFor(field).kind !== "read" || panelOf(field) !== "view") continue;
      const text = edits.get(field.id) ?? asRead(field);
      const was = untrack(() => views.get(field.id));
      if (was !== undefined && was.text !== text) viewOn(field, text);
    }
  });

  /**
   * Open field `field`'s panel `panel`, or close it where it stands. Leaving the editor keeps where the page stood in
   * it; coming back puts the page and the caret there again.
   */
  function openPanel(field: LooseField, panel: Panel): void {
    const now = panelOf(field);
    const area = editorOf(field.id);
    if (now === "edit" && panel !== "edit" && area !== null) left.set(field.id, scrollerOf(area)?.scrollTop ?? 0);
    const next = new Map(panels);
    if (now === panel) next.delete(field.id);
    else next.set(field.id, panel);
    if (now !== panel && panel === "view") viewOn(field, edits.get(field.id) ?? asRead(field));
    panels = next;
    if (panel !== "edit" || now === "edit" || now === null) return;
    flushSync();
    const back = editorOf(field.id);
    const was = left.get(field.id);
    if (back === null || was === undefined) return;
    back.focus({ preventScroll: true });
    const scroller = scrollerOf(back);
    if (scroller !== null) scroller.scrollTop = was;
  }

  /** Zen works while a panel is open (#2884), as on a loose file's viewer: the page is Zen's while one stands. */
  const anyOpen = $derived(panels.size > 0);
  $effect(() => {
    if (!anyOpen) return;
    return untrack(() => zen.viewer());
  });

  /** Why loose file `field`'s edit can't be written back, under its editor; `null` for none. */
  function looseProblem(field: LooseField): string | null {
    const edit = edits.get(field.id);
    const one = heldFor(field);
    if (edit === undefined || one.kind !== "read") return null;
    const charset = charsetOf(field);
    if (charset === "utf-8" && !one.utf8) return "Its bytes are not UTF-8, so writing it back in UTF-8 would change bytes you didn't edit. Read it as Windows-1252.";
    return unholdable(edit, charset);
  }

  /** Why *Save* can't send a loose file's edit: the first field's reason, by its label. */
  const looseWhy = $derived.by(() => {
    for (const field of block.fields) {
      const why = isLoose(field) ? looseProblem(field) : null;
      if (why !== null) return `${field.label}: ${why}`;
    }
    return null;
  });

  /** A loose file's bytes as a direct action hands them: the edit in its set, else the bytes as read, else none. */
  function bytesOf(field: FormField): Uint8Array | null {
    if (!isLoose(field)) return null;
    const edit = edits.get(field.id);
    const one = heldFor(field);
    if (edit !== undefined) {
      const written = encoded(edit, charsetOf(field));
      return "bytes" in written ? written.bytes : null;
    }
    return one.kind === "read" || one.kind === "binary" ? one.bytes : null;
  }

  const id = $props.id();
  const saveLabel = $derived(block.save.label ?? "Save");
  /** *Save*'s label as the shell quotes it, a last *…* off (#2961): the dialog's primary, a reason that names it. */
  const saveName = $derived(actionName(saveLabel));
  /** The page's adapter declares *Save* direct only (#2882): it is always sent directly, never queued. */
  const directOnly = $derived(host.directOnly?.(block.save.id) ?? false);
  /** A secret is typed (#2875), a loose file edited (#2883), or *Save* is direct only (#2882): *Save* is a direct write. */
  const looseEdited = $derived(looseChanged(block.fields, edits));
  const writesDirect = $derived(directOnly || secretChanged(block.fields, edits) || looseEdited);
  const blocked = $derived(
    saveBlocked(block, edits, looseWhy) ??
      (writesDirect && host.direct === undefined
        ? directOnly
          ? `${saveName} is sent from its page.`
          : looseEdited
            ? "An edited file is saved from its page."
            : "A secret is saved from its page."
        : null),
  );
  /** What *Save* asks once on the press (#2882); `null` where it carries no ask. */
  const ask = $derived(askOf(block, edits));
  /** Whether the ask of a *Save* sent directly is open: a second press asks nothing more. */
  let asking = false;
  /** A direct write's words: the adapter's button's where it is direct only (#2882), else slice 5's *Save* (#2875). */
  const saveWords = $derived(directOnly ? directWordsOf(block.save.label) : SAVE_WORDS);
  /** What stands while a direct write is out: *Recover, sending…*, *Saving…*. */
  const doing = $derived(directOnly ? doingOf(block.save.label) : SAVING);
  /** How many values the reader changed, as the foot says it; a typed secret counts. */
  const countLine = $derived(changedLine(edits.size));
  /** *Save* as the source action it queues, with the changed values, their values as read (#2935) and their labels (#2967); where it is pressed, for its echo. */
  const action = $derived<ViewAction>({
    write_op: "source_action",
    label: saveLabel,
    fields: [],
    // A queued *Save* that asks (#2882) asks in the write's own dialog.
    confirm: ask,
    primary: true,
    danger: false,
    entity: block.item ?? null,
    values: { ...queuedValues(block.fields, edits), id: block.save.id },
    disabled: blocked,
    with_settings: false,
    line_comments: "none",
  });
  const on = $derived<ActOn>({ entity: null, title: block.title ?? "", place: "form" });
  const testLabel = $derived(block.test?.label ?? "Test");
  const testOff = $derived(testBlocked(block, edits));
  /** What *Test* or a direct *Save* answered, beside the buttons; `null` once a field changes. */
  let said = $state<Said | null>(null);
  /** Whose answer {@link said} is: *Test*'s goes when the values it sent change, a direct *Save*'s on the next edit. */
  let saidFor: "test" | "save" | null = null;
  /** Whether a *Test* is out. */
  let testing = $state(false);
  /** Each *Test* and each edit counts: an answer to an earlier one lands nowhere. */
  let asked = 0;
  const echo = $derived(host.echo?.([action], on) ?? null);

  /** A field changed: what *Test* said, or will say, is of other values. */
  function forgetTest(): void {
    asked += 1;
    testing = false;
    if (saidFor !== "save") said = null;
  }

  /** The reader edited or reset: what was said is of other values, a save's answer too. */
  function forgetSaid(): void {
    forgetTest();
    said = null;
    saidFor = null;
  }

  /** The values *Test* sends now, a secret's only as typed or not. A read that changes one, as an edit does, leaves its answer behind. */
  const testValues = $derived(directShape(block.fields, edits));
  let testedValues: string | undefined;
  $effect.pre(() => {
    const now = testValues;
    if (testedValues !== undefined && now !== testedValues) forgetTest();
    testedValues = now;
  });

  /** The proposal drawn over the form (#3019), while active and not locally dismissed. */
  const proposal = $derived(dismissed ? undefined : block.proposal);
  /** The sentence naming secrets that differed in the proposed version (#3019); `null` for none. */
  const secretNote = $derived(proposal === undefined ? null : unchangedSecretsLine(block.fields, proposal));

  // When a proposal arrives (e.g. *Preview* in the folded history under the form, #3019), bring the form into view once.
  let brought = false;
  $effect(() => {
    if (brought || proposal === undefined || formEl === null) return;
    brought = true;
    formEl.scrollIntoView?.({ block: "nearest" });
  });

  // Once a queued *Save* on a proposal has landed and every edit matched the read-back values, drop the proposal state
  // so the page returns to the plain form instead of staying on `?version=<tag>` (#3019).
  let sawEcho = false;
  $effect(() => {
    if (echo !== null) sawEcho = true;
    if (!queuedProposalSave || edits.size > 0 || saving) return;
    if (ask !== null && !sawEcho) return;
    const to = proposal?.dismiss;
    const openAt = host.viewState?.openAt;
    queuedProposalSave = false;
    if (to !== undefined && openAt !== undefined) openAt(to, true);
    else dismissed = true;
  });

  function edit(field: FormField, value: string): void {
    if (field.read_only === true || saving) return;
    const next = new Map(edits);
    next.set(field.id, value);
    edits = keptEdits(block.fields, next);
    began = keptBegan(block.fields, edits, began);
    const base = baseline.get(field.id) ?? readValue(field.kind);
    const nextOwn = new Set(own);
    if (value === base) nextOwn.delete(field.id);
    else nextOwn.add(field.id);
    own = nextOwn;
    queuedProposalSave = false;
    if (!edits.has(field.id) && shown.has(field.id)) shown = new Set([...shown].filter((one) => one !== field.id));
    forgetSaid();
  }

  function toggleShown(field: FormField): void {
    const next = new Set(shown);
    if (!next.delete(field.id)) next.add(field.id);
    shown = next;
  }

  /**
   * Send source action `id` directly with every field as it stands, through `direct`, as a write where `words` says so (a
   * *Save* that changes a secret); what the form says of its answer in `words`, and whether it was done.
   */
  async function callDirect(direct: (call: DirectCall) => Promise<DirectReply>, id: string, words: DirectWords): Promise<{ answer: Said; done: boolean }> {
    try {
      const reply = await direct({ id, item: block.item ?? null, fields: directFields(block.fields, edits, bytesOf), writes: words.writes, unsent: words.unsent, signal: waiting.signal });
      return { answer: saidOfReply(reply, words), done: reply.kind === "done" };
    } catch (error) {
      return { answer: saidOfFailure(error, words), done: false };
    }
  }

  async function test(): Promise<void> {
    const direct = host.direct;
    if (block.test === undefined || direct === undefined || testOff !== null || testing || saving) return;
    forgetSaid();
    const mine = asked;
    testing = true;
    said = TESTING;
    const { answer } = await callDirect(direct, block.test.id, TEST_WORDS);
    if (mine !== asked) return;
    said = answer;
    saidFor = "test";
    testing = false;
  }

  function reset(): void {
    if (saving) return;
    const to = proposal?.dismiss;
    const openAt = host.viewState?.openAt;
    discard();
    if (to !== undefined && openAt !== undefined) openAt(to, true);
    else dismissed = true;
  }

  /** *Dismiss* on the proposal banner (#3019): drops proposed and typed edits and returns to the plain form address. */
  function dismissProposal(): void {
    reset();
  }

  /** Each *Discard* counts: a direct *Save*'s answer that comes after one lands nowhere. */
  let discards = 0;
  /** Aborted on *Discard* and when the form goes: a direct call still waiting behind the source's four is never sent. */
  let waiting = new AbortController();

  /**
   * Every field back to its value as read, the typed secrets gone, also while a direct *Save* is out: *Discard* on the
   * way out keeps nothing of the edit, and the page may stay mounted for the way back. A direct call still waiting to go
   * is dropped with what was typed; one already out can't be called back, and its answer lands nowhere, so the form is
   * free at once rather than held until it comes.
   */
  function discard(): void {
    discards += 1;
    waiting.abort();
    waiting = new AbortController();
    saving = false;
    edits = new Map();
    baseline = new Map();
    own = new Set();
    began = new Map();
    shown = new Set();
    queuedProposalSave = false;
    sawEcho = false;
    forgetSaid();
  }

  // While a field holds unsaved input the reader typed themselves, a change of address asks *Discard your changes?*
  // first; proposed values alone ask nothing (#3019). *Discard* drops everything held here.
  onMount(() => holdLeaving({ unsaved: () => edits.size > 0 && own.size > 0, discard }));
  onMount(() => () => waiting.abort());

  function save(): void {
    if (blocked !== null || saving || asking) return;
    if (!writesDirect) {
      if (proposal !== undefined) {
        sawEcho = false;
        queuedProposalSave = true;
      }
      host.act(action, on);
    } else if (ask !== null) void askThenSave(ask);
    else void saveDirect();
  }

  /**
   * A *Save* sent directly that asks (#2882): asked once in the page's dialog, sent only once confirmed. The question is
   * its title, as a dialog's title says what it does to what, and the body says what follows without asking again
   * (design system, *Dialogs*).
   */
  async function askThenSave(question: string): Promise<void> {
    const confirm = host.confirm;
    if (confirm === undefined) return;
    asking = true;
    const yes = await confirm({ title: question, body: DIRECT_FOLLOWS, primary: saveName }).finally(() => (asking = false));
    if (yes) await saveDirect();
  }

  /**
   * *Save* while a secret is typed (#2875): sent directly with every field, as *Test* is, never queued. Done drops the
   * typed secrets, which the source now holds; the read that follows takes the other edits it brought to their value.
   */
  async function saveDirect(): Promise<void> {
    const direct = host.direct;
    if (direct === undefined) return;
    forgetSaid();
    const round = discards;
    saving = true;
    said = doing;
    saidFor = "save";
    const { answer, done } = await callDirect(direct, block.save.id, saveWords);
    // Discarded while it was out: nothing of the edit is left to keep or drop, the form was freed then, and nobody waits
    // for the answer.
    if (round !== discards) return;
    // Done, with an address after (#2882) or a proposal's dismiss (#3019): the source holds the edit now, so nothing of
    // it is kept, and the page opens that view state.
    const after = block.after ?? proposal?.dismiss;
    const replaceAfter = block.after === undefined;
    const openAt = host.viewState?.openAt;
    if (done && after !== undefined && openAt !== undefined) {
      edits = new Map();
      baseline = new Map();
      own = new Set();
      began = new Map();
      shown = new Set();
      dismissed = true;
      saving = false;
      said = answer;
      saidFor = "save";
      openAt(after, replaceAfter);
      return;
    }
    if (done) {
      // The source holds a typed secret and an edited loose file now (#2883): neither is kept.
      const sentApart = new Set(block.fields.filter((field) => holdsNoValue(field.kind)).map((field) => field.id));
      edits = new Map([...edits].filter(([field]) => !sentApart.has(field)));
      const nextOwn = new Set(own);
      for (const field of sentApart) nextOwn.delete(field);
      own = nextOwn;
      began = keptBegan(block.fields, edits, began);
      shown = new Set();
    }
    // What *Test* would send now, so dropping the secret doesn't take the save's answer with it.
    testedValues = directShape(block.fields, edits);
    saving = false;
    said = answer;
    saidFor = "save";
  }
</script>


<!-- What a field says of the reader's edit, on its own row (#2907): why its value can't be saved, and its mark, *Now … on
     the source* first. Its room is held while it says nothing, so marking a field moves nothing. -->
{#snippet fieldSaid(field: FormField, problem: string | null)}
  {@const mark = markOf(field, edits)}
  {@const sides = markSides(field, edits)}
  {@const moved = sourceChange(field, edits, began)}
  <span class="tf-bform-slot" class:tf-bform-fixed={field.read_only === true}
    >{#if problem !== null}<span class="tf-bform-bad" role="status">{problem}</span>{" "}{/if}{#if mark !== null}<span
        class="tf-chg tf-bform-mark"
        title={moved === null ? mark : `${moved} · ${mark}`}
        >{#if moved !== null}<span class="tf-bform-now" role="status">{moved}</span>{" · "}{/if}{#if sides !== null}<span class="tf-bform-was">{sides.was}</span>{" → "}{sides.is}{:else}{mark}{/if}</span
      >{/if}</span
  >
{/snippet}

<section class="tf-bform tf-panel" class:tf-headed={block.title !== undefined} aria-label={block.title ?? "Form"} data-own-words bind:this={formEl}>
  {#if block.title !== undefined}<header><h3>{block.title}</h3></header>{/if}
  {#if proposal !== undefined}
    <div class="tf-banner tf-info tf-bform-proposal" role="status">
      <div class="tf-bform-proposal-text">
        <span>{proposalLine(proposal)}</span>
        {#if secretNote !== null}<span class="tf-bform-proposal-secrets">{secretNote}</span>{/if}
      </div>
      <span class="tf-trail">
        <button type="button" class="tf-btn tf-sm tf-ghost" aria-disabled={saving ? "true" : undefined} onclick={dismissProposal}>Dismiss</button>
      </span>
    </div>
  {/if}
  <div class="tf-formgrid tf-bform-grid">
    {#each block.fields as field (field.id)}
      {@const kind = field.kind}
      {@const value = shownValue(field, edits)}
      {@const problem = fieldProblem(field, edits)}
      {@const fid = `${id}-${field.id}`}
      {@const readOnly = field.read_only === true}
      {@const wide = kind.type === "long_text" || kind.type === "on_off"}
      <!-- A wide field and a tick take the whole row (Controls, *Forms*): a long text under its label, and an on/off a
           tick with its label beside it, as a source action's dialog draws one. Each says what changed at the end of
           its label's row; what stands under either takes the whole row too. -->
      {#if kind.type === "on_off"}
        <div class="tf-bform-row">
          <label class="tf-ck" for={fid}
            ><input id={fid} type="checkbox" disabled={readOnly || saving} checked={value === "true"} onchange={(e) => edit(field, String(e.currentTarget.checked))} />
            {field.label}{#if field.hint !== undefined}<span class="tf-bform-hint">{field.hint}</span>{/if}</label
          >
          {@render fieldSaid(field, problem)}
        </div>
      {:else if kind.type === "loose_file" && isLoose(field)}
        {@const one = heldFor(field)}
        {@const path = kind.file.path}
        {@const why = notEditable(one, path)}
        {@const panel = one.kind === "read" ? panelOf(field) : null}
        {@const problem = looseProblem(field)}
        {@const off = one.kind !== "read" || readOnly}
        <!-- Why *Edit* (and *View*, before the bytes are read) is off. *View* is never off on a field the reader can't
             change: it only reads. Read off a page, the read is refused, so `why` says that too. -->
        {@const offWhy = why ?? (one.kind === "reading" ? `Reading ${path}…` : readOnly ? READ_ONLY_FILE : undefined)}
        {@const reads = views.get(field.id)?.reads}
        <!-- A loose file (#2883): its path, size, set, *Edit*, *View* and, changed, *Show changes* (#2884) where a field's
             control stands, what it says under them, and the open panel across the form. Each part names its field
             (`data-loose`); while a panel is open they are what Zen keeps (`tf-bform-open`). -->
        <span class="tf-bform-lbl" class:tf-bform-open={panel !== null} id={fid}>{field.label}</span>
        <div class="tf-bform-f" class:tf-bform-open={panel !== null} role="group" aria-labelledby={fid} data-loose={field.id}>
          <span class="tf-mono tf-bform-path" title={path}>{path}</span>
          {#if kind.file.size !== undefined}<span class="tf-bform-hint">{sized(kind.file.size)}</span>{/if}
          {#if charsetOf(field) === "windows-1252"}<span class="tf-bform-hint">read as Windows-1252</span>{/if}
          <button
            type="button"
            class="tf-btn tf-sm"
            aria-pressed={panel === "edit"}
            aria-disabled={off ? "true" : undefined}
            title={offWhy}
            onclick={() => {
              if (!off && isLoose(field)) openPanel(field, "edit");
            }}>Edit</button
          >
          <button
            type="button"
            class="tf-btn tf-sm"
            aria-pressed={panel === "view"}
            aria-disabled={one.kind !== "read" || host.loose === undefined ? "true" : undefined}
            title={one.kind !== "read" ? offWhy : undefined}
            onclick={() => {
              if (one.kind === "read" && host.loose !== undefined && isLoose(field)) openPanel(field, "view");
            }}>View</button
          >
          {#if one.kind === "read" && edits.has(field.id)}
            <button type="button" class="tf-btn tf-sm" aria-pressed={panel === "changes"} onclick={() => isLoose(field) && openPanel(field, "changes")}>Show changes</button>
          {/if}
          {@render fieldSaid(field, null)}
        </div>
        {#if one.kind === "reading"}<span class="tf-bform-desc" role="status" data-loose={field.id}>Reading {path}…</span>
        {:else if why !== null}<span class="tf-bform-desc" role="status" data-loose={field.id}>{why}</span>
        {:else if one.kind === "read" && one.kept !== null}
          <p class="tf-banner tf-info tf-loose-kept" class:tf-bform-open={panel !== null} role="status" data-loose={field.id}>The server no longer has {path}. This is the copy the source kept {stampLabel(one.kept)}.</p>
        {/if}
        {#if panel !== null && one.kind === "read"}
          <div class="tf-bform-loose tf-fwide tf-bform-open" data-loose={field.id}>
            <!-- The editor stays while *View* or *Show changes* stands, hidden, so *Edit* comes back to it where it was. -->
            <div class="tf-bform-edit" hidden={panel !== "edit"}>
              <!-- Offered while the set is UTF-8, an edit too, so the reason *Save* is off names a way out that stands; with
                   an edit it asks first, so its label ends in an ellipsis. -->
              {#if offersWindows1252(one) && charsetOf(field) === "utf-8"}
                <div class="tf-banner tf-info tf-bform-offer" role="status">
                  <span>These bytes are not UTF-8.</span>
                  <button type="button" class="tf-btn tf-sm" onclick={() => isLoose(field) && void readAsWindows1252(field)}>Read as Windows-1252{edits.has(field.id) ? "…" : ""}</button>
                </div>
              {/if}
              {#if problem !== null}<p class="tf-bform-bad" role="alert">{problem}</p>{/if}
              {#if !readOnly}<TfTextEditor text={edits.get(field.id) ?? asRead(field)} label="Edit {path}" onedit={(typed) => editLoose(field, typed)} />{/if}
            </div>
            {#if panel === "view" && reads !== undefined}
              <!-- A new text under it is a new file to the viewer, read again. -->
              {#key reads}<TfLooseDraw file={kind.file} {reads} />{/key}
            {:else if panel === "changes"}
              {@const changes = lineDiff(path, asRead(field), edits.get(field.id) ?? "")}
              {#if changes.hunks.length === 0}
                <p class="tf-empty tf-dim" role="status">The edit changes no line.</p>
              {:else}
                <TfDiffView files={[changes]} list={false} />
              {/if}
            {/if}
          </div>
        {/if}
      {:else if kind.type === "long_text"}
        <div class="tf-bform-row tf-bform-above"><label for={fid}>{field.label}</label>{@render fieldSaid(field, problem)}</div>
        <div class="tf-bform-f tf-fwide">
          <textarea id={fid} rows="3" readonly={readOnly || saving} {value} oninput={(e) => edit(field, e.currentTarget.value)}></textarea>
          {#if field.hint !== undefined}<span class="tf-bform-hint">{field.hint}</span>{/if}
        </div>
      {:else}
        <label for={fid} class:tf-bform-secret-lbl={kind.type === "secret"}>{field.label}</label>
        <div class="tf-bform-f" class:tf-bform-secret={kind.type === "secret"}>
          {#if kind.type === "secret"}
            {@const typed = edits.get(field.id) ?? ""}
            <!-- Empty until typed in: the source never hands its value. Left empty, it is unchanged. -->
            <input
              id={fid}
              type={shown.has(field.id) ? "text" : "password"}
              autocomplete="new-password"
              spellcheck="false"
              placeholder="Unchanged. Type a new one to replace it."
              readonly={readOnly || saving}
              value={typed}
              oninput={(e) => edit(field, e.currentTarget.value)}
            />
            <!-- Kept together so on a narrower form *set*, *Show* and the mark move under a full-width box (#2915). -->
            <span class="tf-bform-secret-tail">
              <span class="tf-bform-hint">{kind.set ? "set" : "not set"}</span>
              <!-- *Show* keeps its room while nothing is typed, so the box doesn't narrow under the first key. -->
              <button type="button" class="tf-btn tf-sm" class:tf-bform-unshown={typed === ""} aria-controls={fid} onclick={() => toggleShown(field)}
                >{shown.has(field.id) ? "Hide" : "Show"}</button
              >
              {#if field.hint !== undefined}<span class="tf-bform-hint">{field.hint}</span>{/if}
              {@render fieldSaid(field, problem)}
            </span>
          {:else if kind.type === "choice"}
            {#if isSearchableChoice(kind.options)}
              <TfChoiceBox id={fid} label={field.label} options={kind.options} {value} disabled={readOnly || saving} onpick={(picked) => edit(field, picked)} />
            {:else}
              <select id={fid} disabled={readOnly || saving} {value} onchange={(e) => edit(field, e.currentTarget.value)}>
                {#each kind.options as option (option.value)}<option value={option.value}>{option.label}</option>{/each}
              </select>
            {/if}
            {#if field.hint !== undefined}<span class="tf-bform-hint">{field.hint}</span>{/if}
            {@render fieldSaid(field, problem)}
          {:else}
            <!-- A number is short, its unit right after it (#2907). -->
            <input
              id={fid}
              type="text"
              class:tf-bform-num={kind.type === "number"}
              inputmode={kind.type === "number" ? "decimal" : undefined}
              readonly={readOnly || saving}
              aria-invalid={problem !== null ? "true" : undefined}
              {value}
              oninput={(e) => edit(field, e.currentTarget.value)}
            />
            {#if field.hint !== undefined}<span class="tf-bform-hint">{field.hint}</span>{/if}
            {@render fieldSaid(field, problem)}
          {/if}
        </div>
      {/if}
      {#if field.description !== undefined}<span class="tf-bform-desc" class:tf-bform-wide={wide}>{field.description}</span>{/if}
    {/each}
  </div>
  <!-- The foot (#2907), as the mockup's form draws it: what the form says at its start, the buttons at its end, and why
       *Save* is off just left of them, as a dialog's footer has it (Controls, *The enabled rule*). -->
  <div class="tf-bform-foot">
    <div class="tf-bform-say">
      {#if said !== null}<p class="tf-bform-said tf-{said.tone}" role="status">{said.text}</p>
      {:else if echo !== null}<TfStateChip text={echo} tone="info" class="tf-queued-mark" />
      {:else if countLine !== null && blocked === null}<p class="tf-bform-count" role="status">{countLine}</p>{/if}
    </div>
    {#if blocked !== null}<p class="tf-dwhy" role="status">{blocked}</p>{/if}
    <span class="tf-trail">
      {#if block.test !== undefined && host.direct !== undefined}
        <button
          type="button"
          class="tf-btn tf-sm"
          aria-disabled={testOff !== null || testing || saving ? "true" : undefined}
          title={testOff ?? undefined}
          onclick={() => void test()}>{testLabel}</button
        >
      {/if}
      <button
        type="button"
        class="tf-btn tf-sm tf-ghost"
        aria-disabled={(edits.size === 0 && proposal === undefined) || saving ? "true" : undefined}
        title={edits.size === 0 && proposal === undefined ? "Nothing to reset." : saving ? doing.text : undefined}
        onclick={() => {
          if (edits.size > 0 || proposal !== undefined) reset();
        }}>Reset</button
      >
      <button type="button" class="tf-btn tf-sm tf-primary" aria-disabled={blocked !== null || saving ? "true" : undefined} title={blocked ?? (saving ? doing.text : undefined)} onclick={save}>{saveLabel}</button>
    </span>
  </div>
</section>

