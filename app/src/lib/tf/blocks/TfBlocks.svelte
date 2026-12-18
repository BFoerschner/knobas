<!--
  The one renderer of a source view's blocks (#2723, spec #2719): an item's
  detail draws its sections' blocks with it, and an adapter page does too. It
  is handed the blocks and what a block may ask of where it stands, and knows
  nothing of the page it stands on.

  It draws the vocabulary and never learns which adapter drew it: facts, text
  and entity lists, a log as text, an `actions` block as small buttons, an
  adapter page's head with its crumbs, title, state chip, facts, toolbar and tabs,
  its table of typed columns (`TfBlockTable.svelte`) and its filters (`TfBlockFilters.svelte`), a note,
  a file list with the viewer beside its picked loose file (#2842), what an item held by step (#2862), a picture with its marks (#2866), a form with its *Save* (#2872), a call tree that
  the reader jumps up and down in (#2982), and the blocks that arrange others (#2731): columns on typed tracks, a stack, and a side panel that
  stays in view. An arrangement draws what it holds with this same renderer and the same host, each
  block in a box marked with its place (`data-block`), and stacks in reading order on a narrow window
  (`size.ts`, `arranged`). A block of a type it has no drawing for is named, not drawn. Every string of a
  block is interpolated, never markup; a text block the source marks Markdown
  goes through the Markdown component, which builds no markup from a string.
-->
<script module lang="ts">
  import type { Snippet } from "svelte";
  import type { FileListEntry, TableRow, ViewAction } from "../../ipc/entity";
  import type { ViewState } from "../adapter-page/address";
  import type { EscTarget } from "../escape";
  import type { ViewZone } from "../../time/zone";
  import type { OlderState } from "../adapter-page/older.svelte";
  import type { LeftOutRow } from "../adapter-page/left-out.svelte";
  import type { Crumb } from "../TfCrumbs.svelte";
  import type { WalkRow } from "../adapter-page/walk.svelte";
  import type { PageSwitches } from "../adapter-page/page-switches.svelte";
  import type { LooseReads } from "../render/TfLooseDraw.svelte";
  import type { DirectReply, ValuesView } from "../../ipc/sources";
  import type { DirectField } from "../../ipc/entity";
  import type { ValuesPlace } from "./values-views";
  import type { ListWords } from "./list-words.svelte";
  import type { BranchRead, TreeKeep } from "./call-tree.svelte";
  import type { EchoSaid } from "../queued.svelte";

  /**
   * The view state of the address a view stands on (#2729, #2734): a key's values, the address with a key holding other
   * values as a link's `href` (none: the key unset), and going there, a new entry or in place of this one (`replace`).
   * `enter` goes there too, and says `Enter` was pressed for it: the table then opens the one row of the answer for that
   * address, or picks the first of several, once it is drawn (`BlockHost.entered`).
   */
  export interface ViewStateHost {
    values: (key: string) => readonly string[];
    href: (key: string, values: readonly string[]) => string;
    go: (key: string, values: readonly string[], replace?: boolean) => void;
    enter: (key: string, values: readonly string[], replace?: boolean) => void;
    /** The address with view state `state` in place of its own, as a link's `href`: a *Steps* block's step (#2792). */
    hrefAt: (state: ViewState) => string;
    /** Go to the address with view state `state` in place of its own: a form's address after (#2882) or proposal dismiss (#3019). */
    openAt?: (state: ViewState, replace?: boolean) => void;
  }

  /**
   * Where an action was pressed (#2748): the item the place is, if it is one (a table row's `entity`; `null` for a page
   * head or an actions block, whose target is the item the action names, else the address it stands on, #2749), what the
   * dialog and the toast call it, and the place on the view the echo stands in: `head` for a page head and an actions
   * block, `row:<key>` for a table row.
   */
  export interface ActOn {
    entity: string | null;
    title: string;
    place: string;
  }

  /**
   * A form's *Test* as the form hands it to the page (#2874): the source action's id, the item it targets (`null`: the
   * address the form stands on), and every field as read and as edited. `writes` is a *Save* that changes a secret
   * (#2875), a direct write: the page reads its view again once it is done. `signal` aborted drops a call still waiting
   * behind the source's four in flight, never sent (spec #2870: a typed secret waits nowhere once the edit is gone).
   */
  export interface DirectCall {
    id: string;
    item: string | null;
    fields: DirectField[];
    writes?: boolean;
    /** What the page says was not sent while the source is silent, after *so*; absent, *nothing was saved* (or *tested*). */
    unsent?: string | undefined;
    signal?: AbortSignal;
  }

  /** One item of a bulk (#2800): the row's own action, and where it was pressed. */
  export interface BulkItem {
    action: ViewAction;
    on: ActOn;
  }

  /** What a block may ask of where it stands. */
  export interface BlockHost {
    /** The address an entity row opens, as its link's `href`. */
    hrefOf: (entityId: string) => string;
    /**
     * The zone the drawn view says its times in (#3002, `viewZone`): every clock time and day a block words from an
     * instant is said in it, the reader's own clock in the time's title. Absent or `null`, the reader's clock.
     */
    zone?: () => ViewZone;
    /**
     * The address of a path on the adapter page the view stands on (spec #2719, #2726), with view state `state` (none:
     * nothing set), as its link's `href`: a page head's crumb, a timeline's chip (#2794). `null` where the view stands on no page, an item's detail, which draws the place unlinked.
     */
    hrefOfPath: (path: string, state?: ViewState) => string | null;
    /**
     * Where the view stands, which a page head's crumbs follow: the page's name and the source's on an adapter page,
     * and where `Esc` goes, which the breadcrumb's hint names. `null` on a detail, which draws its own breadcrumb.
     */
    place: { lead: readonly Crumb[]; back: EscTarget | null } | null;
    /**
     * The view state of the address the view stands on (#2729): a key's values, and the address with a key holding other
     * values, as a link's `href` (none: the key unset). A page head's tabs read it, and later a filter's pills. `null` on
     * a detail, which has no view state: its head's tabs are not drawn.
     */
    viewState: ViewStateHost | null;
    /**
     * Start one of the source's actions, pressed in an `actions` block, a page head's toolbar or a table's row (#2748),
     * and where it was pressed. Never called for a disabled one.
     */
    act: (action: ViewAction, on: ActOn) => void;
    /**
     * The echo of a write the page queued from `on` (#2748, CONTEXT.md *echo*): what the write is called and
     * where it is, *Pause queued* then *Pause sent*, until a read shows the state itself; `null` for none. An item's detail draws its own too (#2812).
     */
    echo?: (actions: readonly ViewAction[], on: ActOn) => EchoSaid | null;
    /**
     * A bulk action pressed on a table's bulk bar (spec #2784, #2800): `action` as the bar draws it, and the picked rows
     * it acts on, each with its own action and where it stands, in the table's order, out of `picked` rows picked. It
     * always asks; `queued` is called once the writes are queued, and not when the reader cancels. An item's detail
     * offers it too (#2811); a host without it draws its tables with no pick boxes.
     */
    bulk?: (action: ViewAction, items: readonly BulkItem[], picked: number, queued: () => void) => void;
    /**
     * The item the view is of, which a row's action that names no item targets, alone and in a bulk (ADR-0020 rule 4):
     * an item's detail's (#2814). Omitted on an adapter page, whose view is of an address.
     */
    item?: string;
    /**
     * A table's row opened (spec #2719, #2733): the rows of its table that have an address, in the order the table drew
     * them, which of them was pressed, and the table's `id` (#2773). The page goes to that row's address, where `J` and
     * `K` step through the rest. `null` where a row opens nothing: an item's detail, which stands on no page, draws every
     * row plain.
     */
    openRow: ((rows: readonly WalkRow[], at: number, table: string, state?: ViewState) => void) | null;
    /**
     * The key of the row table `table` picks as it draws: the one the reader left when `Esc` brought them back from a walk
     * that table started (#2773).
     */
    leftRow: (table: string) => string | null;
    /**
     * Whether `Enter` was pressed in a filter's search for the answer now drawn (#2734), asked once by table `table`:
     * `true` hands it to the view's table that names no `id` (#2773), the list the filters narrow, which opens the one row
     * or picks the first. Absent where no filter stands.
     */
    entered?: (table: string) => boolean;
    /**
     * The words the view's list is narrowed by as the reader types (#2974): the filters' box writes them, and the table
     * that names no `id` ranks the rows it holds by them, with no read, where a column of it is `searched`. Absent where
     * no filter stands.
     */
    words?: ListWords | undefined;
    /**
     * The shell's *Live* control (#2742, ADR-0067), drawn last in a page head's toolbar, where a page's *Refresh*
     * stands. Absent on a detail, which is not watched.
     */
    live?: Snippet | undefined;
    /**
     * A table's rows past what the mirror keeps (#2747), read from the source as the reader reaches its end: the rows
     * read so far for the address drawn, where the reading stands, and the read of the next before the row keyed
     * `before` (empty: a table with no row). Absent on a detail, whose tables read nothing more.
     */
    older?: OlderHost | undefined;
    /**
     * The address whose answer is drawn, on a page that is watched (#2745, ADR-0067): a table holds its rows' places
     * while it stays the same, and sorts them again when another address's answer is drawn, the reader's filter. Absent
     * on a detail, which is not watched: its tables land rows as answered.
     */
    drawn?: () => string | null;
    /** Whether what is drawn is the mirror's draw (#2738), as of the last sync: it keeps only some of the rows. */
    synced?: () => boolean;
    /**
     * The rows a read left out that a watched table still holds (#2766, ADR-0067), read from the source by their keys.
     * Absent on a detail, which holds no such row.
     */
    leftOut?: LeftOutHost | undefined;
    /**
     * How a file list's viewer reads the loose file picked (spec #2838, #2842): its bytes and a pipeline over them, from
     * the source, for the address the view answered for; and how a picture block reads its image (#2866). Absent on a
     * detail, whose file list draws no viewer.
     */
    loose?: LooseReads | undefined;
    /**
     * The page's keys on a file list with a viewer (spec #2838, #2846): `[` and `]` move its pick, and `J` and `K` carry
     * its picked path to the next address. Absent on a detail, which has neither.
     */
    files?: FilesHost | undefined;
    /** The view a *values by step* block opens in (#2863). Absent on a detail, which keeps none. */
    valuesView?: ValuesViewHost | undefined;
    /** The page's keys on *Step by step* (#2943): `J`, `K`, `↑` and `↓` walk its steps. Absent on a detail, which has none. */
    steps?: StepsHost | undefined;
    /** The picture the view draws as a dialog (#2949), which a page head's button opens. Absent on a detail, which draws none. */
    model?: ModelHost | undefined;
    /**
     * Send a form's *Test*, or its *Save* where a secret changed (#2875), directly to the source the page stands on
     * (#2874): at once, never queued, one of the source's four in flight, and refused at once, saying why, while the
     * source is silent. Absent on a detail, which draws no *Test* and saves no secret.
     */
    direct?: ((call: DirectCall) => Promise<DirectReply>) | undefined;
    /**
     * Whether the page's adapter declares source action `id` **direct only** (spec #2879, #2882): never queued, so a
     * form whose *Save* it is sends it directly whatever changed. Absent on a detail, which sends nothing directly.
     */
    directOnly?: ((id: string) => boolean) | undefined;
    /**
     * Ask the reader once, in a dialog of the page's (#2882): the question as its `title` over `body`, what follows,
     * then *Cancel* and `primary`. Answers
     * whether they confirmed. A form's *Save* sent directly asks so where it carries an ask; a dialog drawn inside a
     * block would be held to the block's box. Absent on a detail, which sends nothing directly.
     */
    confirm?: ((ask: { title: string; body: string; primary: string }) => Promise<boolean>) | undefined;
    /**
     * A call tree's (#2982): what the page keeps of it while the reader jumps from row to row, and the read of a row's
     * children on the address drawn. Absent on a detail, whose tree keeps its own folds and reads no branch.
     */
    callTree?: CallTreeHost | undefined;
  }

  /** What a call tree asks of its page (#2982). */
  export interface CallTreeHost {
    /** What the page keeps of the tree for the source it stands on: one, whatever address of the source draws it. */
    keep: () => TreeKeep;
    /** Read the children of a row on the address drawn, one of the source's four in flight. */
    branch: BranchRead;
  }

  /** What the page keeps of a *values by step* block: the view the reader picked (#2863), for every item of it, and where they stood, per address. */
  export interface ValuesViewHost {
    /** The picked view, `null` for none, `undefined` until the backend has said. */
    picked: () => ValuesView | null | undefined;
    pick: (view: ValuesView) => void;
    /** The address drawn, in one string: the block of another one is made anew, though its place in the view is the same. */
    address: () => string | null;
    /** The word of the kind of the item the address shows, which *Step by step* names it by (#2942): `transfer`. */
    item: () => string;
    /** Where the reader stood in the block on the address drawn; `undefined` for nowhere yet. */
    place: () => ValuesPlace | undefined;
    keep: (place: ValuesPlace) => void;
    /** The switches of the block's views, kept for the page (#2944): *Step by step*'s, *Changes*'. */
    switches: () => PageSwitches;
  }

  /** *Step by step* as the page's keys reach it (spec #2939, #2943). */
  export interface StepKeys {
    /** Opens the step `by` rows on, closing the open one, stopping at the ends: writes it to the address, and answers whether it moved. */
    step: (by: 1 | -1) => boolean;
  }

  /** The picture as a dialog (spec #2939, #2949), as a page head's button reaches it. */
  export interface ModelHost {
    /** The words of its button, *Model*: `null` where the view holds no picture drawn as a dialog. */
    words: () => string | null;
    /**
     * The file `key` of the picture the view holds as a dialog (#2972): an inline picture of the same key is its copy,
     * which draws the model's legend, and a panel holding it with no link of its own offers *Larger*. `null` for none.
     */
    key: () => string | null;
    open: () => void;
  }

  /** What *Step by step* asks of its page (#2943). */
  export interface StepsHost {
    /** Whether `⇧J` and `⇧K` walk items here: the address was opened from a table. */
    walks: () => boolean;
    /** The words of the button of the picture the view holds as a dialog (#2949), which `M` opens: the keys strip says it (#2976). `null` for none. */
    model: () => string | null;
    /** It joins the page's keys while it is drawn, taking `J`, `K`, `↑` and `↓` from the items; answers its leave. */
    join: (steps: StepKeys) => () => void;
    /** Whether the item failed (#2978): the page head's state is drawn in `err` or `warn`. *Step by step* then opens the step that failed. */
    failed: () => boolean;
    /**
     * Whether the reader folded every step on the item the page shows (#2978): *Step by step* opens none by itself again
     * while they are on it, through a read of the watch and a change of tabs. `fold` says they did.
     */
    folded: () => boolean;
    fold: () => void;
    /**
     * *Step by step* opened the row keyed `value` by itself, under its block's `pick` `key` (#2978): the model's ring
     * stands on it as on a step the address names. Answers its leave, as the row closes or the block goes.
     */
    opened: (key: string, value: string) => () => void;
    /**
     * The values view state key `key` holds where the reader stands: the address's, and where it names no step, the one
     * *Step by step* opened by itself. The model's ring and a *Steps* bar's mark (#3006) both read it.
     */
    at: (key: string) => readonly string[];
  }

  /** A file list's viewer as the page's keys reach it (#2846). */
  export interface FileListKeys {
    /** The path of the file the list shows, or `null` where it shows none. */
    path: () => string | null;
    /** Moves the pick `by` files, stopping at the ends: writes it to the address, and answers whether it moved. */
    step: (by: 1 | -1) => boolean;
  }

  /** What a file list with a viewer asks of its page (#2846). */
  export interface FilesHost {
    /**
     * The path picked on the address `J` or `K` left, where this address was reached by that step: the list that has no
     * pick in the address shows the last file with it, else its first. `null` on any other address.
     */
    carried: () => string | null;
    /** Whether `J` and `K` step here: the address was opened from a table, and the list says the two keys (#2892). */
    walks: () => boolean;
    /** The list joins the page's keys while it draws its viewer; answers its leave. */
    join: (list: FileListKeys) => () => void;
    /** Every loose file the view drawn names, over all its file lists in order (#2891): what *Download* counts among. */
    named: () => readonly FileListEntry[];
  }

  /**
   * What a watched table asks of its page for the rows a read left out (#2766), each table by its `id` (#2773): its keys
   * are asked of the source naming it, and the answers are its alone.
   */
  export interface LeftOutHost {
    /** Table `table` joins with the keys of its rows the answer drawn left out, asked after each read; answers its leave. */
    join: (table: string, keys: () => readonly string[]) => () => void;
    /** What the page knows of the row keyed `key` of table `table` that the answer drawn left out. */
    of: (table: string, key: string) => LeftOutRow | undefined;
  }

  /** What a table that reads its older rows asks of its page (#2747), each table by its `id` (#2773). */
  export interface OlderHost {
    rows: (table: string) => readonly TableRow[];
    state: (table: string) => OlderState;
    more: (table: string, before: string) => void;
  }

  /** A toolbar runs its primary first, then the others in the source's order (Controls: header order, #2288). */
  export function inHeaderOrder(actions: readonly ViewAction[]): ViewAction[] {
    return [...actions.filter((action) => action.primary), ...actions.filter((action) => !action.primary)];
  }
</script>

<script lang="ts">
  import type { Fact, ViewBlock } from "../../ipc/entity";
  import TfStepsBar from "../TfStepsBar.svelte";
  import TfProblem from "../TfProblem.svelte";
  import { blockSegments, openSteps, stateKeys } from "../steps-bar";
  import TfStateChip from "../TfStateChip.svelte";
  import { toneClass } from "../tone";
  import TfMarkdown from "../markdown/TfMarkdown.svelte";
  import TfActionButtons from "./TfActionButtons.svelte";
  import TfBlockFilters from "./TfBlockFilters.svelte";
  import TfBlockTable from "./TfBlockTable.svelte";
  import TfTimeline from "./TfTimeline.svelte";
  import TfFileList from "./TfFileList.svelte";
  import TfValuesByStep from "./TfValuesByStep.svelte";
  import TfPicture from "./TfPicture.svelte";
  import TfMarkLegend from "./TfMarkLegend.svelte";
  import TfChip from "./TfChip.svelte";
  import { modelCopy } from "./panel";
  import TfForm from "./TfForm.svelte";
  import TfCallTree from "./TfCallTree.svelte";
  import TfCrumbs from "../TfCrumbs.svelte";
  import { headHoldsSteps, pageCrumbs, tabOpen } from "./page-head";
  import { arranged, foldedSidePanel, sidePanel } from "./size";
  import { windowLinks, windowTitle, windowWords } from "./values-by-step";
  import { shownLine } from "./timeline";
  import { thousands } from "../counted";
  import { echoSays } from "../queued.svelte";
  import TfBlocks from "./TfBlocks.svelte";

  let { blocks, host }: { blocks: ViewBlock[]; host: BlockHost } = $props();

  /**
   * What a timeline or a file list in a panel says under it (#2972), as its count line would; a stack, what each of its
   * blocks would (#3014). `null` for nothing.
   */
  function footOf(block: ViewBlock): string | null {
    if (block.type === "stack") return block.blocks.flatMap((inner) => (inner.type === "stack" ? [] : (footOf(inner) ?? []))).join(" ") || null;
    if (block.type === "timeline") return shownLine(block.entries.length, block.entries.length, block.total, block.start);
    if (block.type !== "file_list") return null;
    const said = [
      ...(block.total !== undefined && block.total !== null && block.total > block.files.length ? [`The first ${thousands(block.files.length)} of ${thousands(block.total)} files.`] : []),
      ...(block.window === undefined || block.window === null ? [] : [`From ${windowWords(block.window)}.`]),
    ];
    return said.length === 0 ? null : said.join(" ");
  }
</script>

<!-- Label and value pairs, as a facts block and a page head draw them; a state's tone colours its value. -->
{#snippet factList(facts: Fact[])}
  <dl class="tf-item-facts">
    {#each facts as fact, f (f)}
      <dt>{fact.label}</dt>
      <dd class:tf-err={fact.tone === "err"} class:tf-warn={fact.tone === "warn"} class:tf-ok={fact.tone === "ok"}>{fact.value}</dd>
    {/each}
  </dl>
{/snippet}

<!-- A panel's facts (#2972) flow into columns by width on a wide page, each fact whole: its label over its value. -->
{#snippet factColumns(facts: Fact[])}
  <dl class="tf-facts-flow">
    {#each facts as fact, f (f)}
      <div class="tf-fact">
        <dt>{fact.label}</dt>
        <dd class:tf-err={fact.tone === "err"} class:tf-warn={fact.tone === "warn"} class:tf-ok={fact.tone === "ok"}>{fact.value}</dd>
      </div>
    {/each}
  </dl>
{/snippet}

<!-- A *Steps* block (#2792): the shared steps bar, a segment per step. A step that names a view state is a link to the
     address with that state; one that names none, or one on a detail, which has no view state, draws no press. A bar drawn
     from a part of a longer whole says which at its start (#2861). A loop's passes are pressed as a step is (#2865). The
     step the address stands on is marked under its segment (#2976): every key its state names holds the address's value, or the
     step *Step by step* opened by itself where the address names none (#3006), as the model's ring does. -->
{#snippet stepsBar({ steps, window: part }: Extract<ViewBlock, { type: "steps" }>)}
  {@const state = host.viewState}
  <!-- The steps and passes the address stands on (#2976), reckoned once for the bar. -->
  {@const at = host.steps?.at ?? state?.values}
  {@const open = at === undefined ? null : openSteps(steps, Object.fromEntries(stateKeys(steps).map((key) => [key, [...at(key)]])))}
  <TfStepsBar
    segments={blockSegments(steps, part !== undefined)}
    link={(segment) => (segment.step.state === undefined || state === null ? null : { href: state.hrefAt(segment.step.state) })}
    passHref={(segment, pass) => {
      const at = segment.step.passes?.[pass]?.state;
      return at === undefined || state === null ? null : state.hrefAt(at);
    }}
    empty="No steps yet."
    part={part === undefined ? null : windowTitle(part)}
    current={open === null
      ? null
      : (segment) => {
          const passes = new Set((segment.step.passes ?? []).flatMap((pass, n) => (open.has(pass) ? [n] : [])));
          return { open: open.has(segment.step) || passes.size > 0, passes };
        }}
  />
{/snippet}

<!-- A timeline (#2794), and in a panel (#2972) its compact form, whose count line the panel's foot says. -->
{#snippet timeline(block: Extract<ViewBlock, { type: "timeline" }>, panelled: boolean)}
  {@const others = windowLinks(block, host.viewState?.hrefAt ?? null)}
  {@const ends = block.later === undefined && (block.start ?? 0) + block.entries.length >= (block.total ?? 0)}
  <TfTimeline entries={block.entries} total={block.total} focus={block.focus} start={block.start} {others} {ends} item={host.valuesView?.item() ?? "item"} loose={host.viewState === null ? null : (host.loose ?? null)} hrefOf={(chip) => host.hrefOfPath(chip.path, chip.state ?? {})} zone={host.zone?.() ?? null} {panelled} />
{/snippet}

<!-- A file list (#2842), and in a panel (#2972) a line a file, whose count line the panel's foot says. -->
{#snippet fileList(block: Extract<ViewBlock, { type: "file_list" }>, panelled: boolean)}
  <TfFileList files={block.files} pick={block.pick} place={host.viewState} reads={host.viewState === null || block.opens !== undefined ? null : (host.loose ?? null)} keys={host.files ?? null} opens={block.opens ?? null} total={block.total ?? null} part={block.window ?? null} {panelled} />
{/snippet}

<!-- A block as a panel draws it (#2972): facts in columns, a timeline and a file list compact, any other as it is, its box
     the panel's. -->
{#snippet inPanel(block: ViewBlock)}
  {#if block.type === "facts"}{@render factColumns(block.facts)}
  {:else if block.type === "timeline"}{@render timeline(block, true)}
  {:else if block.type === "file_list"}{@render fileList(block, true)}
  {:else}<TfBlocks blocks={[block]} {host} />{/if}
{/snippet}

{#each blocks as block, n (n)}
  {#if block.type === "facts"}
    {@render factList(block.facts)}
  {:else if block.type === "text"}
    <!-- A text block the source marks Markdown is drawn by the Markdown component (#2261); any other text as written. -->
    <div class="tf-panel tf-item-textp">
      {#if block.markdown}<TfMarkdown text={block.text} />{:else}<p class="tf-item-text">{block.text}</p>{/if}
    </div>
  {:else if block.type === "entities"}
    {#if block.title !== null}<h3 class="tf-cgroup-h">{block.title}</h3>{/if}
    <ul class="tf-item-rows">
      {#each block.rows as row, r (r)}
        <li>
          {#if row.entity_id !== null}
            <a href={host.hrefOf(row.entity_id)}>{row.title}</a>
          {:else}
            {row.title}
          {/if}
          {#if row.chip !== null}<TfStateChip text={row.chip} tone={row.tone ?? "muted"} />{/if}
          {#if row.meta !== null}<span class="tf-item-meta">{row.meta}</span>{/if}
        </li>
      {/each}
    </ul>
  {:else if block.type === "log"}
    <pre class="tf-item-log">{block.text}</pre>
  {:else if block.type === "page_head"}
    <!-- An adapter page's head (#2726): its crumbs after the page's and the source's, then the header a page draws. -->
    {@const parts = pageCrumbs(host.place?.lead ?? [], block.crumbs, host.hrefOfPath)}
    {@const echo = echoSays(host.echo?.(block.actions, { entity: null, title: block.title, place: "head" }))}
    {@const model = host.model?.words() ?? null}
    {#if parts.length > 0}<TfCrumbs {parts} back={host.place?.back ?? null} />{/if}
    <!-- Builds' run header, as the mockup's page head is: the title and its chip, the toolbar right, the sub line under. -->
    <header class="tf-fhead tf-bhead">
      <div>
        <!-- The echo of a write pressed here stands after the chip (#2748), as the mockup's does: no line of its own, so nothing moves. -->
        <h1>{block.title}{#if block.chip !== null}{" "}<TfStateChip text={block.chip} tone={block.tone} class="tf-run-chip" />{/if}{#if echo !== null}{" "}<TfStateChip text={echo} tone="info" class="tf-queued-mark" />{/if}</h1>
        {#if block.keys !== undefined && block.keys.length > 0}
          <!-- The item's keys (#2972): a chip each, its name quiet and its value strong, in one row that wraps. -->
          <ul class="tf-hkeys" aria-label="Keys">
            {#each block.keys as pair, k (k)}
              <!-- An empty value is said *empty*, quiet, so it is never read as a value that is the word. -->
              <li>
                {#if pair.value === ""}<span class="tf-cchip" title="{pair.name} · empty"><span class="tf-cchip-ctx tf-cut">{pair.name}</span><span class="tf-sr"> › </span><span class="tf-cchip-name tf-vt-pair-none">empty</span></span>
                {:else}<TfChip chip={{ context: pair.name, name: pair.value, count: null, path: null }} />{/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if block.sub !== null}<div class="tf-sub">{block.sub}</div>{/if}
      </div>
      {#if block.actions.length > 0 || host.live !== undefined || model !== null}
        <div class="tf-acts">
          <!-- The picture as a dialog (#2949): its button first, as the mockup's *Model* stands before the actions. -->
          {#if model !== null}<button type="button" class="tf-btn tf-model-open" aria-keyshortcuts="M" title="{model} (M)" onclick={() => host.model?.open()}>{model}</button>{/if}
          <TfActionButtons actions={inHeaderOrder(block.actions)} small={false} onpress={(action) => host.act(action, { entity: null, title: block.title, place: "head" })} />{@render host.live?.()}
        </div>
      {/if}
    </header>
    {#if block.facts.length > 0}{@render factColumns(block.facts)}{/if}
    <!-- A *Steps* block right after the head is the head's (#2792), drawn above its tabs as the run page's bar is. -->
    {@const next = blocks[n + 1]}
    {#if next?.type === "steps"}{@render stepsBar(next)}{/if}
    {#if block.tabs !== undefined && block.tabs.length > 0 && host.viewState !== null}
      <!-- Its tabs are addresses (#2729): each sets one key of the view state, and the one the address holds is open. -->
      {@const state = host.viewState}
      <nav class="tf-tabs" aria-label={block.title}>
        {#each block.tabs as tab, t (t)}
          <a href={state.href(tab.key, tab.value === null ? [] : [tab.value])} aria-current={tabOpen(tab, state.values(tab.key)) ? "page" : undefined}
            >{tab.name}</a
          >
        {/each}
      </nav>
    {:else if block.tabs !== undefined && block.tabs.length > 0}
      <!-- A detail has no view state to keep a tab in: it says so, as a filters block there does (#2770). -->
      <p class="tf-item-meta">Its tabs are drawn on an adapter's page, not here.</p>
    {/if}
  {:else if block.type === "table"}
    <TfBlockTable {block} {host} />
  {:else if block.type === "filters"}
    <!-- Its pills, search and range are keys of the address's view state (#2734): a detail, which has none, says so (#2770). -->
    {#if host.viewState !== null}<TfBlockFilters {block} place={host.viewState} words={host.words} />{:else}<p class="tf-item-meta">A filters block is drawn on an adapter's page, not here.</p>{/if}
  {:else if block.type === "note"}
    <!-- A line with a tone and the writes that answer it (#2731), as the app's banners are; its actions press as an actions block's do. -->
    <div class={["tf-banner tf-bnote", toneClass(block)]}>
      <span class="tf-bnote-t">{block.text}</span>
      {#if block.actions.length > 0}<span class="tf-trail"><TfActionButtons actions={block.actions} small onpress={(action) => host.act(action, { entity: null, title: "", place: "head" })} /></span>{/if}
    </div>
  {:else if block.type === "timeline"}
    <!-- An item's history entry by entry (#2794): its filter is its own; a chip opens an address on the page. -->
    {@render timeline(block, false)}
  {:else if block.type === "columns"}
    <!-- Side by side on the adapter's typed tracks; one column, in reading order, on a narrow window. -->
    <div class="tf-bcols" {@attach arranged(block.columns.map((column) => column.width))}>
      {#each block.columns as column, c (c)}
        <div class="tf-bcol" data-block={c}><TfBlocks blocks={[column.block]} {host} /></div>
      {/each}
    </div>
  {:else if block.type === "stack"}
    <div class="tf-bstack">
      {#each block.blocks as inner, i (i)}
        <div class="tf-blk" data-block={i}><TfBlocks blocks={[inner]} {host} /></div>
      {/each}
    </div>
  {:else if block.type === "side_panel"}
    <!-- A table beside a form folds under the form under a collapsible bar (#3003), matching the mockup; any other side
         panel stays in view beside its main block, stacking on a narrow window or where the main block would be crowded (#2914). -->
    {@const folded = foldedSidePanel(block.panel, block.main)}
    {#if folded !== null}
      <div class="tf-bside-folded">
        <div class="tf-bside-main" data-block="1"><TfBlocks blocks={[block.main]} {host} /></div>
        <details class="tf-collapse tf-bside-fold">
          <summary>{folded.label} <span class="tf-count">{folded.count}</span></summary>
          <div class="tf-bside-panel" data-block="0">
            {#if folded.unwrapped}<div data-block="0"><TfBlocks blocks={[folded.block]} {host} /></div>{:else}<TfBlocks blocks={[folded.block]} {host} />{/if}
          </div>
        </details>
      </div>
    {:else}
      <div class="tf-bside" {@attach sidePanel(block.width)}>
        <div class="tf-bside-panel" data-block="0"><TfBlocks blocks={[block.panel]} {host} /></div>
        <div class="tf-bside-main" data-block="1"><TfBlocks blocks={[block.main]} {host} /></div>
      </div>
    {/if}
  {:else if block.type === "steps"}
    <!-- Right after a page head it is drawn in that head, above the tabs; anywhere else, where it stands. -->
    {#if !headHoldsSteps(blocks, n - 1)}{@render stepsBar(block)}{/if}
  {:else if block.type === "problem"}
    <!-- Builds' problem block (#2793), the shared one: the heading, the source's words, its actions, the quiet line. Its
         actions press as an actions block's do, so a write to the item echoes on the page head. Its links (#2847) stand
         beside them: each opens an address on the page and is no write, so a draw from the mirror leaves it a link. On a
         detail, which stands on no page, a link leads nowhere and is not drawn. -->
    {@const links = (block.links ?? []).flatMap((link) => {
      const href = host.hrefOfPath(link.path, link.state ?? {});
      return href === null ? [] : [{ label: link.label, href }];
    })}
    {#snippet acts()}
      {#if block.actions.length > 0}<TfActionButtons actions={block.actions} small onpress={(action) => host.act(action, { entity: null, title: "", place: "head" })} />{/if}
      {#each links as link, l (l)}<a class="tf-btn tf-sm tf-ghost" href={link.href}>{link.label}</a>{/each}
    {/snippet}
    <TfProblem heading={block.heading} detail={block.detail} context={block.context} actions={block.actions.length > 0 || links.length > 0 ? acts : undefined} />
  {:else if block.type === "file_list"}
    <!-- Loose files and the viewer beside the picked one (#2842): the pick is a key of the address's view state. -->
    {@render fileList(block, false)}
  {:else if block.type === "values_by_step"}
    <!-- What an item held by step (#2862, #2863): its views are built from the block alone; a chip and a column's name open an address. -->
    {#key host.valuesView?.address()}
      <TfValuesByStep {block} kept={host.valuesView ?? null} place={host.viewState} keys={host.steps ?? null} item={host.valuesView?.item() ?? "item"} loose={host.viewState === null ? null : (host.loose ?? null)} hrefOf={(opens) => host.hrefOfPath(opens.path, opens.state ?? {})} hrefAt={host.viewState?.hrefAt ?? null} zone={host.zone?.() ?? null} />
    {/key}
  {:else if block.type === "picture"}
    <!-- An image with marks on it (#2866), its bytes read from the page's source; a detail has no page to read from. One
         drawn as a dialog (#2949) is drawn there alone, opened from the page head. -->
    {@const [state, reads] = [host.viewState, host.loose]}
    {#if block.dialog !== undefined}
      <!-- Drawn only as the dialog. -->
    {:else if state !== null && reads !== undefined}
      <TfPicture file={block.file} width={block.width ?? null} height={block.height ?? null} marks={block.marks ?? []} {reads} hrefAt={(to) => state.hrefAt(to)} />
      <!-- The inline copy of the model's dialog (one file `key`, #2972) says what its marks mean, as the dialog does. -->
      {#if host.model?.key() === block.file.key}<TfMarkLegend marks={block.marks ?? []} />{/if}
    {:else}
      <p class="tf-item-meta">A picture block is drawn on an adapter's page, not here.</p>
    {/if}
  {:else if block.type === "form"}
    <!-- An entry's fields and one *Save* (#2872): the reader's edit lives in the form, made anew for another address or item. -->
    {#key `${host.drawn?.() ?? ""}\u0000${block.item ?? ""}`}
      <TfForm {block} {host} />
    {/key}
  {:else if block.type === "call_tree"}
    <!-- Items under the items that started them (#2982): the page keeps its folds and branches as the reader jumps in it. -->
    <TfCallTree {block} {host} />
  {:else if block.type === "panel"}
    <!-- One block in a box (#2972), the mockup's panel: a header row on the table head's tint (the heading, a quiet line
         beside it, a link at its right end), the block, and a quiet foot on the same tint. The box is the block's frame, so
         a table or a list in it draws none of its own. A stack that is the panel's block is its content (#3014): each of
         its blocks stands in the box as it would alone, a rule between two. A quiet line too long to stand beside the
         heading goes under it and wraps (`.tf-bpanel-line`), the link keeping the right end of the heading's row: it
         stands there over a room of its own words, which the heading and the line flow around. A panel with no link of its own around the inline copy of the
         model's dialog offers *Larger*, which opens the dialog as `M` does. -->
    {@const link = block.link === undefined ? null : host.hrefOfPath(block.link.path, block.link.state ?? {})}
    {@const larger = block.link === undefined && host.model !== undefined && modelCopy(block.block, host.model.key())}
    <!-- A timeline's and a file list's count line is the panel's foot, where the panel names none of its own. -->
    {@const foot = block.foot ?? footOf(block.block)}
    <section class="tf-bpanel" aria-label={block.heading}>
      <header>
        <!-- No space between the heading and its line: the heading's margin is the gap. -->
        <div class="tf-bpanel-line">
          {#if link !== null && block.link !== undefined}<span class="tf-bpanel-ends tf-bpanel-room" aria-hidden="true"><span class="tf-bpanel-link tf-wordroom" data-words={block.link.label}></span></span>
          {:else if larger}<span class="tf-bpanel-ends tf-bpanel-room" aria-hidden="true"><span class="tf-open tf-wordroom" data-words="Larger"></span></span>{/if}
          <h3>{block.heading}</h3>{#if block.sub !== undefined}<span class="tf-bpanel-sub">{block.sub}</span>{/if}
          {#if link !== null && block.link !== undefined}<span class="tf-bpanel-ends"><a class="tf-bpanel-link" href={link}>{block.link.label}</a></span>
          {:else if larger}<span class="tf-bpanel-ends"><button type="button" class="tf-open tf-bpanel-larger" aria-keyshortcuts="M" title="Larger (M)" onclick={() => host.model?.open()}>Larger</button></span>{/if}
        </div>
      </header>
      <div class="tf-bpanel-box" data-block="0">
        {#if block.block.type === "stack"}{#each block.block.blocks as inner, i (i)}<div class="tf-bpanel-box tf-bpanel-part" data-block={i}>{@render inPanel(inner)}</div>{/each}
        {:else}{@render inPanel(block.block)}{/if}
      </div>
      {#if foot !== null}<p class="tf-bpanel-foot">{foot}</p>{/if}
    </section>
  {:else if block.type === "lead"}
    <!-- The sentence the page opens with (#2972): plain words, larger than body text and in no box, as the mockup's. -->
    <p class="tf-blead">{block.text}</p>
  {:else if block.type === "links"}
    <!-- The ways in (#2972): each opens an address on the page, the first as the primary. A detail, which stands on no
         page, draws none. -->
    {@const ways = block.links.flatMap((link) => {
      const href = host.hrefOfPath(link.path, link.state ?? {});
      return href === null ? [] : [{ label: link.label, href }];
    })}
    {#if ways.length > 0}
      <nav class="tf-blinks" aria-label="Ways in">
        {#each ways as way, w (w)}<a class={["tf-btn", w === 0 && "tf-primary"]} href={way.href}>{way.label}</a>{/each}
      </nav>
    {/if}
  {:else if block.type === "actions"}
    <div class="tf-item-acts"><TfActionButtons actions={block.actions} small onpress={(action) => host.act(action, { entity: null, title: "", place: "head" })} /></div>
  {:else}
    <p class="tf-item-meta">A {block.type} block is drawn on its role's page, not here.</p>
  {/if}
{/each}
