<!--
  An adapter page's table (spec #2719, #2732): the columns the adapter names, each of a kind, and rows of typed values
  the shell says in its own words, the same words as on Builds: an instant as a run's time (to the second where its
  column's `grain` says `second`, #2976, fitted to the column's declared width with the full stamp on hover, #2936), a duration as a run's
  length, a size as an artifact's. A state is drawn by its tone as the Builds rail's glyph; steps are a mark each up to
  ten, then a bar that fills with *step n of m* beside it.

  Column widths are typed sizes (`size.ts`), one grid track each, which the header and every row take, so a column
  stands where its header does. Columns of numbers, instants, durations and sizes align right. Every row is one height,
  and a table with a key column is one height of two lines. Rows are windowed: with thousands only those near the view
  are drawn (`shell/windowed.svelte.ts`). A running duration counts on each second between reads (`runClock`). With no
  row the table draws the adapter's line: its no-match line where it gave one, else its empty line.

  A row that has an address opens it on a press and on `Enter` (#2733), and the rows that have one go with it as the
  list `J` and `K` step through (`../adapter-page/walk.svelte.ts`). `↑` and `↓` pick a row, which calls nobody.
  `Enter` in a filter's search opens the one row of its answer, or picks the first of several (#2734).

  A table that says so (`older`, #2747) on a page that reads them has its rows past what the mirror keeps read from the
  source as the reader nears its end (`../tickets/near-end.ts`), or presses the adapter's *more*: they join under its own
  rows, a page at a time, until the adapter's *start* line says its history begins there.

  On a watched page (`host.drawn`, #2745) a read lands without moving what the reader looks at, by the app's own rule
  for its lists (`../held-order.svelte.ts`) without its *Show N new*: a row drawn keeps its place, and is tinted once
  where the read changed it; new rows join where they sort at once while the reader is off the table (the pointer off
  it, and no row picked with the focus in it), and wait while they are on it, joining the moment they leave; a row the
  answer no longer holds stays where it was until the reader filters again (a new address drawn): the page reads it from
  the source by its key (#2766), and it is drawn as answered, in its new state, tinted where that changed it, or muted,
  as last answered, where the source no longer knows it. Scrolled down, rows joining above leave the rows in view where they are (`Windowed`'s anchor). On an item's detail, which is
  not watched, rows land as answered.

  **A row's end is the shell's** (#3015, #2900, `row-end.ts`): the links and the actions keep their place at the row's
  end, in view at every width. The adapter's columns share what is left, and where their least widths don't fit, the last
  of them are cut at the links' left edge, in the header as in the rows; a column of figures that would be cut is not
  painted, since `1m 55s` cut reads `1m`. While an address stays drawn none of the shell's
  columns goes and the actions never ask for less, and while the reader is on the table none comes and they ask for no
  more. What room the actions get still follows the table's width.

  A row's links (story 57, #2869) stand before its actions in a column of their own of a fixed width, drawn where any row
  has one: each opens an address on the page, and one on the row's own path opens it as the row does, with its view
  state, so `J` and `K` walk on from there (a transfer's *Messages* tab, one press from the yard). A press on a link is
  the link's, never the row's. On an item's detail, which stands on no page, none is drawn.

  A chip cell (spec #2939, #2941) is a chip in two parts (`TfChip.svelte`) that opens its address on the page, as a row's
  link does: a press on it is the chip's, never the row's, and one on the row's own path opens it as the row does. A gone
  chip leads nowhere, and a press on it does nothing. A span cell is a bar on the column's one scale (`span.ts`), from the
  earliest start to the latest end among the table's rows, a running span reaching to now and moving on each second, a
  loop's passes drawn as pieces in it.

  A row's actions (#2748) stand at its end, in a column as wide as the widest row's buttons or echo need, up to what the
  other columns' least widths leave (#3015). What doesn't fit is behind a *…* (`TfRowActions.svelte`). A write pressed
  there is drawn as its echo in the same place, *Pause queued* then *Pause sent*, until a read shows the state itself
  (`host.echo`). An echo is never cut: in a column too narrow for its words it is a mark that says them on hover and to a
  screen reader, a dashed ring while queued and a whole one once sent. A press or `Enter` on an action is the action's,
  never the row's.

  A table one of whose rows carries a bulk-able action (spec #2784, #2799) draws a box at the start of every row and one
  in its header (`picks.svelte.ts`). A box picks its row, the header's picks every drawn row, a shift-click picks the
  range from the box last pressed, and `x` picks the focused row. The picks are the table's, by row key, never in the
  address: `Esc` clears them before it does anything else, another address drawn (the reader's filter) clears them,
  and a read that lands keeps them. While a row is picked the reader is on the list, so new rows wait.

  While a row is picked, the bulk bar (#2800, `bulk.ts`) stands over the header's labels, so nothing under it moves. A
  table that draws boxes holds its header at the top while the list scrolls, picked or not, so a first pick never draws
  the bar over a row under the pointer. It says how many are picked and offers each bulk-able action they
  carry, each acting on the picked rows whose own action is enabled, in the table's order, and saying how many it leaves
  out. A press asks first (`host.bulk`); once the writes are queued the picks clear, on an adapter page and on an item's
  detail alike (#2811). A table whose host offers no bulk draws no boxes.

  A pairs cell (#2974) draws each pair as its name, quiet, and its value, strong, side by side, an empty value said
  *empty*; a pair never breaks between the two, and the cell is cut at its second line's end, whole in its title. A
  table with a pairs column is two lines high, as one with a key column.

  **Narrowed as the reader types** (#2974, `narrow.ts`): the table that names no `id`, with a column marked `searched`,
  ranks the rows it holds by the words in the filters' box (`host.words`) on each letter, with no read, through the
  app's ranking (`fuzzy_rank`, D12) over one text a row, its searched cells' parts joined by a line break. The best
  match comes first, the matched letters marked in the cells and a pairs cell's matched pairs first; between letters a
  read keeps the rows drawn in their order, and a row that joins is matched as the others are. Cleared, the rows return
  to their places. `J` and `K`, the picks and `Enter` go by the rows drawn: `Enter` opens the one match or picks the
  first once the ranking has answered. Its foot says how many of the rows held match, and what the server holds past
  them (`total`), then offers the older rows, which are read on a press only while words are typed, and the way to
  the server's own search (`search.ask`) with its field. Once asked, it says what was asked and how many of the
  answer match, and *Show the list again* unsets it.
-->
<script module lang="ts">
  import type { ColumnKind, Tone } from "../../ipc/entity";

  /** The most columns a table draws: an adapter's columns are a handful, and a row's cells are cut to them. */
  export const MAX_COLUMNS = 24;
  /** The most steps drawn as a mark each; past it a run of steps is one bar that fills. */
  export const MAX_STEP_MARKS = 10;

  /** Whether a column of `kind` aligns right by itself: figures, read down a column by their last digit. A text column does where its `align` says so (#3014). */
  export const alignsRight = (kind: ColumnKind) => kind === "number" || kind === "instant" || kind === "duration" || kind === "size" || kind === "length";

  /** The most chips of a chips cell drawn (#2972); the rest are said `+n`, and every chip is named in the cell's title. */
  export const CHIPS_DRAWN = 3;

  /** What mark `i` (from 0) of a run of steps at `step` is: passed, the one it is at in its tone, or to come. */
  export function stepMark(i: number, step: number, tone: Tone): string {
    return i < step - 1 ? "ok" : i === step - 1 ? tone : "todo";
  }
</script>

<script lang="ts">
  import { flushSync, tick, untrack } from "svelte";

  import type { TableRow, ViewBlock, ViewValue } from "../../ipc/entity";
  import { Windowed } from "../../shell/windowed.svelte";
  import { runClock } from "../builds/run-clock.svelte";
  import { thousands } from "../counted";
  import { toneClass } from "../tone";
  import { clockLabel } from "../../time/format";
  import TfStateChip from "../TfStateChip.svelte";
  import { stateWord } from "../state-word";
  import TfRowActions from "./TfRowActions.svelte";
  import TfSpanBar from "./TfSpanBar.svelte";
  import type { ActOn, BlockHost } from "./TfBlocks.svelte";
  import { maxPx, tableTracks } from "./size";
  import { actionsMost, actionsNeed, besidePx, CELL_PAD, cutColumn, echoPx, LINKS_PX, PICK_PX, settled, type Measure, type ShellColumns } from "./row-end";
  import { rowEndMeasure } from "./row-end-measure";
  import { echoSays } from "../queued.svelte";
  import { tableWindow } from "./table-window";
  import { nearEnd } from "../tickets/near-end";
  import { HeldOrder } from "../held-order.svelte";
  import { pageVisible } from "../kept-pages.svelte";
  import { menuThing, type Thing } from "../context/thing";
  import { layers } from "../layers.svelte";
  import { Picks, picking } from "./picks.svelte";
  import { bulkOffers, leftWords, offerDisabled, offerLabel, type BulkOffer } from "./bulk";
  import { chipHref } from "./chip-href";
  import { sinceWords } from "./step-by-step";
  import { entryClock, entryTitle } from "./timeline";
  import { bothClocks, type ViewZone } from "../../time/zone";
  import TfChip from "./TfChip.svelte";
  import { isPlain, plainValue } from "./TfPlainValue.svelte";
  import { spanBar, spanScale, type SpanScale } from "./span";
  import Marked from "../filter/Marked.svelte";
  import { enterWhenRanked, heldOrder } from "../filter/ranked.svelte";
  import { askedLine, heldRank, marksByPart, matchLine, narrowsAsTyped, pairsFirst, searchedParts, searchedText, serverLine } from "./narrow";

  let { block, host }: { block: Extract<ViewBlock, { type: "table" }>; host: BlockHost } = $props();

  const columns = $derived(block.columns.slice(0, MAX_COLUMNS));
  /** The zone the view says its times in (#3002), `null` for the reader's clock: its rows read by a later read too. */
  const zone = $derived(host.zone?.() ?? null);
  /** Which table of the view this is (#2773): what its page's reads of its rows name. */
  const table = $derived(block.id ?? "");
  /** Whether the table reads its rows past the mirror (#2747): it says so, and stands on a page that reads them. */
  const older = $derived(block.older !== undefined && host.older !== undefined ? host.older : null);
  /** A key given twice drawn once: a row is kept by its key, and the first wins. */
  const once = (list: readonly TableRow[]) => {
    const seen = new Set<string>();
    return list.filter((row) => !seen.has(row.key) && (seen.add(row.key), true));
  };
  /** The answer's own rows. */
  const answered = $derived(once(block.rows));
  /**
   * Where the rows stand on a watched page (#2745): under the address whose answer is drawn, so a read of it again keeps
   * them and the reader's filter (a new address) sorts them again. `null` on a detail, which lands rows as answered.
   */
  const hold = new HeldOrder<TableRow>((row) => row.key);
  const basis = $derived(host.drawn?.() ?? null);
  const placed = $derived(host.drawn === undefined ? null : hold.place(answered, basis ?? ""));
  /** The rows drawn that the answer no longer holds: stopped matching the filter, or gone from the source. */
  const gone = $derived.by(() => {
    if (placed === null || placed.left === undefined || placed.left === 0) return new Set<string>();
    const present = new Set(answered.map((row) => row.key));
    return new Set(placed.rows.filter((row) => !present.has(row.key)).map((row) => row.key));
  });
  // The page asks the source for the rows the answer left out, by their keys, after each read (#2766).
  $effect(() => host.leftOut?.join(table, () => [...gone]));
  /** What the page knows of a row the answer left out: asked, or as the source last answered it by its key. */
  const known = (key: string) => (gone.has(key) ? host.leftOut?.of(table, key) : undefined);
  /** The rows the answer left out as the source answered them by their keys: their new state. */
  const leftRows = $derived(
    new Map(
      [...gone].flatMap((key) => {
        const one = known(key);
        return typeof one === "object" && one.row !== null ? [[key, one.row] as const] : [];
      }),
    ),
  );
  /** Muted: a row the answer left out that the source no longer knows, or that no read by key could bring. */
  const muted = (key: string) => {
    const one = known(key);
    return gone.has(key) && (host.leftOut === undefined || (typeof one === "object" && one.muted));
  };
  /**
   * The rows in their places, a row the answer left out as the source answered it by its key, then those read past the
   * mirror (#2747), a key given twice drawn once: the answer's own row wins.
   */
  const held = $derived(once([...(placed?.rows ?? answered).map((row) => leftRows.get(row.key) ?? row), ...(older?.rows(table) ?? [])]));
  const olderState = $derived(older?.state(table) ?? "end");
  /** Read the rows before the last held, unless a read is out, the history started, or the last read failed. */
  function reach() {
    if (older === null || olderState !== "more") return;
    older.more(table, held.at(-1)?.key ?? "");
  }

  // ---- narrowed as the reader types (#2974) ----
  /** Whether the table is the list the filters' box narrows as the reader types. */
  const narrowing = $derived(host.words !== undefined && narrowsAsTyped(block) && host.words.narrows());
  /** The words it is narrowed by: none where it is not. */
  const typed = $derived(narrowing ? (host.words?.typed.trim() ?? "") : "");
  const ranking = heldOrder<TableRow>("page-table");
  const searchedOf = (row: TableRow) => searchedText(columns, row);
  const NONE: TableRow[] = [];
  $effect(() => {
    // No words: the ask only drops an answer still coming, so it needs no rows.
    ranking.ask(typed, typed === "" ? NONE : held, searchedOf);
  });
  /**
   * The derived's memory of its last answer (`rows` below), plain so they trigger nothing, as `FuzzyOrder.rows` keeps
   * what it drew: run again on the same inputs, it answers the same rows. The words whose answer ordered the rows
   * drawn, `null` until the ranking answered the words typed.
   */
  let orderFor: string | null = null;
  /** The keys of the rows last drawn, in their order. */
  let drawnKeys: string[] = [];
  /**
   * The rows drawn: those held, or those the words keep, best first. Between letters the order holds: a read whose
   * ranking is out keeps the rows drawn by key, and once it answers a row drawn keeps its place among them and a row
   * that joined stands where it ranks. While the reader is on the table a read moves no row: a row that newly matches
   * waits, one that no longer does stays, unmarked, until the reader leaves the table or types.
   */
  const rows = $derived.by(() => {
    const byKey = (keys: readonly string[]) => {
      const now = new Map(held.map((row) => [row.key, row]));
      return keys.flatMap((key) => now.get(key) ?? []);
    };
    let out: readonly TableRow[];
    if (typed === "") {
      orderFor = null;
      out = held;
    } else {
      const settled = ranking.settled(typed, held);
      const ranked = ranking.rows(typed, held, searchedOf);
      if (orderFor === typed) out = onList || !settled ? byKey(drawnKeys) : heldRank(ranked, (row) => row.key, drawnKeys);
      else if (settled) {
        orderFor = typed;
        out = ranked;
      } else out = byKey(drawnKeys);
    }
    drawnKeys = out.map((row) => row.key);
    return out;
  });
  /** The letters matched in row `row`'s cells, by column and part. */
  const marksOf = (row: TableRow) => {
    if (typed === "") return null;
    const pairs = ranking.marks(row);
    return pairs.length === 0 ? null : marksByPart(searchedParts(columns, row), pairs);
  };
  /** The search whose words narrow the table, and the way to the server's own (`ask`), where it offers one. */
  const search = $derived(narrowing ? (host.words?.search() ?? null) : null);
  const ask = $derived(search?.ask ?? null);
  /** The words the server was asked for, where they are set. */
  const asked = $derived(ask === null ? null : (host.viewState?.values(ask.key)[0] ?? null));
  /** The field the server's search reads, and the option chosen. */
  const field = $derived(search?.field ?? null);
  const fieldChosen = $derived(field === null ? "" : (host.viewState?.values(field.key)[0] ?? ""));
  /** Whether older rows than those held can be read, or are being read: the foot then counts *the newest*. */
  const newest = $derived(older !== null && olderState !== "end");
  /** Whether the foot says what the words narrowed: words typed, or the server asked. */
  const footed = $derived(narrowing && (typed !== "" || asked !== null));
  /** The words the foot says the server was asked for, *in* the field chosen where it offers one. */
  const askedWords = $derived.by(() => {
    if (asked === null) return "";
    const option = field?.options.find((one) => (one.value ?? "") === fieldChosen);
    return `The server was asked for "${asked}"${option === undefined ? "" : ` in ${option.label}`}.`;
  });
  /** `Enter` in the box: the one match opens, or of several the first is picked, once the ranking has answered. */
  const enterOnRank = enterWhenRanked(
    () => (typed === "" ? null : { typed, settled: ranking.settled(typed, held) }),
    () => void tick().then(enterOn),
  );
  function enterOn() {
    const [first, second] = rows;
    if (first === undefined) return;
    if (second === undefined && opens(first) !== null) open(first);
    else pick(0);
  }
  let enteredSeen = untrack(() => host.words?.entered ?? 0);
  $effect(() => {
    const now = host.words?.entered ?? 0;
    untrack(() => {
      if (now === enteredSeen) return;
      enteredSeen = now;
      if (narrowing) enterOnRank.press();
    });
  });

  /** Whether a row held has a link the table can open, on a page (#2869). */
  const linked = $derived(host.openRow !== null && held.some((row) => (row.links ?? []).length > 0));
  /** Whether a row's action is bulk-able (#2799) and the table stands where a bulk can be taken (#2800). */
  const bulkable = $derived(host.bulk !== undefined && picking(held));
  /** How wide a label and an echo draw, at the reader's fonts. */
  const measure = $derived(rowEndMeasure());
  /** The width the actions ask for, reckoned over every row held, drawn or not (#3015). */
  const actionsAsked = $derived(actionsNeed(held, measure));
  /**
   * The derived's memory of the shell's columns it last answered (`shell` below), plain as `drawnKeys` is: those that
   * stood, the address and the fonts they stood under, and whether a row was ever held there.
   */
  let stood: { columns: ShellColumns; at: string; measure: Measure; rows: boolean } | null = null;
  /**
   * The shell's columns the table draws (`settled`): the first draw of an address, or of its first rows, reckons them
   * anew. Other fonts measure the actions anew and take no column away.
   */
  const shell = $derived.by(() => {
    const at = basis ?? host.item ?? "";
    let before = stood !== null && stood.rows && stood.at === at ? stood.columns : null;
    if (before !== null && stood?.measure !== measure) before = { ...before, actions: actionsAsked || before.actions };
    const columns = settled(before, { picks: bulkable, links: linked, actions: actionsAsked }, onList);
    stood = { columns, at, measure, rows: held.length > 0 || before !== null };
    return columns;
  });
  /** Whether the table draws a column of its rows' links, before the actions. */
  const linking = $derived(shell.links);
  /** Whether the table keeps a column of pick boxes at its start. */
  const boxed = $derived(shell.picks);
  /** Whether that column holds boxes: while a row's action is bulk-able. */
  const bulking = $derived(boxed && bulkable);
  /** The table's width in pixels, 0 while nothing measured it; a page hidden keeps the last. */
  let tableWidth = $state(0);
  /** The table's own element. */
  let frame: HTMLElement | null = null;
  function measureTable(node: HTMLElement) {
    frame = node;
    // Read before the first paint, as the steps bar's is; the observer follows the window and the rail.
    const read = () => {
      if (node.clientWidth > 0) tableWidth = node.clientWidth;
    };
    read();
    if (typeof ResizeObserver === "undefined") return;
    const seen = new ResizeObserver(read);
    seen.observe(node);
    return () => seen.disconnect();
  }
  /** The actions' column in pixels, 0 for none: what they need, up to what the other columns' least widths leave. */
  const actionsPx = $derived(shell.actions === 0 || tableWidth === 0 ? shell.actions : Math.min(shell.actions, actionsMost(tableWidth, columns.map((column) => column.width), shell)));
  /** The column of figures that doesn't stand whole, by its place, which is not painted; `-1` for none. */
  const unpainted = $derived.by(() => {
    if (tableWidth === 0) return -1;
    const cut = cutColumn(
      columns.map((column) => column.width),
      tableWidth - besidePx(shell) - actionsPx,
    );
    return cut !== null && alignsRight(columns[cut]!.kind) ? cut : -1;
  });
  /** The key of the row whose *…* menu stands, if one does. */
  let menuOf = $state<string | null>(null);
  /** Where the pointer was last seen while it was off the table's own elements, in the window. */
  let pointerAt: { x: number; y: number } | null = null;
  $effect(() => {
    if (menuOf === null) return;
    const seen = (event: PointerEvent) => (pointerAt = { x: event.clientX, y: event.clientY });
    window.addEventListener("pointermove", seen, true);
    return () => window.removeEventListener("pointermove", seen, true);
  });
  /**
   * The menu of row `key` opened or closed. It floats over the table, so the table heard the pointer leave as it went
   * into the menu, and hears it come back only once it moves: closed under a pointer over the table, the reader is on the
   * table until the pointer is next seen off it.
   */
  function menuTurned(key: string, open: boolean) {
    if (open) menuOf = key;
    else if (menuOf === key) {
      const box = frame?.getBoundingClientRect();
      if (!pointerOn && pointerAt !== null && box !== undefined && pointerAt.x >= box.left && pointerAt.x < box.right && pointerAt.y >= box.top && pointerAt.y < box.bottom) {
        pointerOn = true;
        window.addEventListener("pointermove", (event) => (pointerOn = event.target instanceof Node && frame?.contains(event.target) === true), { once: true, capture: true });
      }
      menuOf = null;
    }
  }
  /** Where a row's action is pressed: its item, what it is called (its key), and its place, which its echo stands in. */
  const onRow = (row: TableRow): ActOn => ({ entity: row.entity ?? null, title: row.key, place: `row:${row.key}` });

  /**
   * Each span column's scale (spec #2939, #2941), by its place: the earliest start to the latest end among the rows, a
   * running span reaching to now, so the clock is read, each second, only while one runs.
   */
  const spanScales = $derived.by(() => {
    const scales = new Map<number, SpanScale | null>();
    columns.forEach((column, c) => {
      if (column.kind !== "span") return;
      const spans = held.flatMap((row) => {
        const cell = row.cells[c];
        return cell?.type === "span" ? [cell] : [];
      });
      const now = spans.some((span) => span.to === null) ? runClock.now : 0;
      scales.set(c, spanScale(spans, now));
    });
    return scales;
  });

  /** A span's words, read on hover: when it ran, or that it runs, on both clocks where the view names a zone (#3002), and in how many passes. */
  function spanWords(span: Extract<ViewValue, { type: "span" }>): string {
    const ran = (of: ViewZone) => [span.from, ...(span.to === null ? [] : [span.to])].map((at) => clockLabel(at, new Date(), true, of)).join(" to ");
    const when = zone === null ? ran(null) : bothClocks(ran(zone), zone, ran(null));
    const passes = (span.pieces ?? []).length;
    return `${when}${span.to !== null ? "" : zone === null ? " to now, running" : ", to now, running"}${passes > 0 ? `, ${thousands(passes)} ${passes === 1 ? "pass" : "passes"}` : ""}`;
  }

  /** One height for every row: two lines where a column holds a key and its second line, or pairs (#2974). */
  const twoLines = $derived(columns.some((column) => column.kind === "key" || column.kind === "pairs"));

  // svelte-ignore state_referenced_locally
  const win = new Windowed({ count: () => rows.length, key: (i) => rows[i]!.key, ...tableWindow(twoLines) });

  /** The address a row opens, where it has one and the table stands on a page; else the row is plain. */
  const opens = (row: TableRow) => (row.path !== null && host.openRow !== null && host.hrefOfPath(row.path) !== null ? row.path : null);

  /** What a right-click on `row` is where its item can be read (#3020): the item, with the mark that turns it. Any other row is what its links are. */
  function itemThing(row: TableRow, path: string | null): Thing | null {
    const stand = row.entity === undefined ? undefined : host.marks?.of(row.entity);
    if (row.entity === undefined || stand === undefined) return null;
    const id = row.entity;
    return { kind: "item", id, hash: (path === null ? null : host.hrefOfPath(path, row.state ?? {})) ?? host.hrefOf(id), marked: { read: stand === "read", toggle: () => host.marks?.toggle(id) } };
  }

  /** The items the rows drawn are, those a read left out and kept in view too: what they stand at is asked (#3020). */
  const items = $derived(host.marks === undefined ? "" : rows.flatMap((row) => row.entity ?? []).join("\n"));
  $effect(() => {
    if (items !== "") host.marks?.look(items.split("\n"));
  });
  /** The tone of an unread item's dot: its state's, as the row draws it. */
  const dotTone = (row: TableRow): Tone => row.cells.find((one) => one?.type === "state")?.tone ?? "err";

  /**
   * Whether a row opens the address its table stands on (#2972), by its path: it opens there with the view state pressed
   * as a tab or a step of the steps bar does, and starts no walk, so the keys there stay that tab's.
   */
  function inPlace(row: TableRow): boolean {
    const state = host.viewState;
    return state !== null && row.path !== null && host.hrefOfPath(row.path) === state.hrefAt({});
  }

  /** The first column of words, `text`, `mono` or `key` (#2972): what a row's `err` or `warn` tone draws in its tone. */
  const leadColumn = $derived(columns.findIndex((column) => column.kind === "text" || column.kind === "mono" || column.kind === "key"));
  /**
   * The column of names drawn strong (#2972, ruled 2026-12-15): in a table with a column said from a start (`since`), a
   * run's table, its first `text` column, as *Step by step* draws a step's name. `-1` in any other table.
   */
  const strongColumn = $derived(columns.some((column) => column.since !== undefined) ? columns.findIndex((column) => column.kind === "text") : -1);

  /**
   * The picked row's key (#2733): what the arrows move and `Enter` opens, drawn in the frame after the key. Picking calls
   * nobody. `null` until the reader picks, when the first row is the one `Tab` reaches.
   */
  let picked = $state<string | null>(null);

  /** Whether the pointer is on the table, and whether the focus is in it: with a pick, the reader is on the list. */
  let pointerOn = $state(false);
  let focusIn = $state(false);
  const shown = pageVisible();
  // A page hidden has no reader on its list. The browser sends no `focusout` when it hides the focused row, so a pick would
  // go on holding new rows after the reader left; a row focused on the way back sets it again.
  $effect(() => {
    if (shown()) return;
    pointerOn = false;
    focusIn = false;
  });
  /** The rows the reader picked to act on together (#2799), by key. */
  const picks = new Picks();
  /** The reader is on the list: new rows wait. A row picked keeps them on it, wherever the pointer and the focus are, and so does a row's menu that stands. */
  const onList = $derived(pointerOn || (picked !== null && focusIn) || picks.size > 0 || menuOf !== null);
  // Another address drawn, the reader's filter, clears the picks; a read of the same one keeps them.
  let pickedUnder: string | null | undefined;
  $effect(() => {
    const at = basis;
    untrack(() => {
      if (pickedUnder !== undefined && pickedUnder !== at) picks.clear();
      pickedUnder = at;
    });
  });
  // While a row is picked on the shown page, `Esc` clears the picks before it does anything else.
  const anyPicked = $derived(picks.size > 0);
  $effect(() => {
    if (!anyPicked || !shown()) return;
    return untrack(() => layers.add({ kind: "panel", close: () => picks.clear() }));
  });
  /** The drawn rows' keys in the table's order: what the header box picks and a shift-click's range runs over. */
  const order = $derived(rows.map((row) => row.key));
  // A pick of a row no longer drawn, or on a table that no longer draws boxes, goes: nobody can see it or act on it, and
  // it would hold new rows back with nothing picked on screen.
  $effect(() => {
    const drawn = bulking ? order : [];
    untrack(() => picks.keep(drawn));
  });
  /** The picked rows the table draws, in its order (#2800): what the bulk bar counts and a bulk acts on. */
  const pickedRows = $derived(bulking ? picks.of(rows) : []);
  /** What the bulk bar offers for them. */
  const offers = $derived(bulkOffers(pickedRows, host.item ?? null));
  /** A bulk action pressed: the host asks, and the picks clear once the writes are queued. */
  function bulkPress(offer: BulkOffer) {
    if (offer.taking.length === 0) return;
    host.bulk?.(
      offer.action,
      offer.taking.map(({ action, row }) => ({ action, on: onRow(row) })),
      pickedRows.length,
      () => picks.clear(),
    );
  }
  /** The header box's tick and dash: every drawn row picked, or only some. */
  const standing = $derived(bulking ? picks.standing(order) : { all: false, some: false });
  /** A row's box pressed: picks or unpicks it, or with shift picks the range from the box last pressed. */
  function pickBox(event: MouseEvent & { currentTarget: HTMLInputElement }, key: string) {
    if (event.shiftKey) picks.stretch(order, key);
    else picks.flip(key);
    // The box toggled itself; one whose pick did not change (a range over it) is set back to the pick.
    flushSync();
    event.currentTarget.checked = picks.has(key);
  }
  /** The header's box pressed: picks every drawn row, or clears the picks when each is picked. */
  function pickEvery(event: MouseEvent & { currentTarget: HTMLInputElement }) {
    picks.every(order);
    flushSync();
    event.currentTarget.checked = standing.all;
    event.currentTarget.indeterminate = standing.some;
  }
  // Off the list, the rows that waited join where they sort; the rows that left stay until the reader filters.
  $effect(() => {
    if (placed !== null && placed.waiting > 0 && !onList) untrack(() => hold.settle({ keepLeft: true }));
  });

  /**
   * The rows a read changed or brought since the read before, each tinted once (#2745): by key, the turn of the read
   * that did it, which alternates the tint's two names so a row changed again plays it again. Not on the first draw;
   * and over the mirror's draw (#2738), which keeps only some of the rows, a row the draw lacked is not new. A tint
   * still unplayed at the read after next (its row windowed out before it ended) is dropped, so it never plays late.
   */
  let lit = $state.raw<ReadonlyMap<string, number>>(new Map());
  let turn = 0;
  /** Each row as last seen, by key: a read lands an unchanged row as the drawn row's own object (`landOver`, #2771). */
  let seen: Map<string, TableRow> | null = null;
  let seenFor: string | null = null;
  let seenDraw = false;
  $effect(() => {
    if (placed === null) return;
    const answer = answered;
    const at = basis;
    const draw = host.synced?.() ?? false;
    untrack(() => {
      const overDraw = seenDraw;
      seenDraw = draw;
      if (seen === null || seenFor !== at || seen.size === 0) {
        [seen, seenFor] = [new Map(answer.map((row) => [row.key, row])), at];
        if (lit.size > 0) lit = new Map();
        return;
      }
      turn += 1;
      const next = new Map([...lit].filter(([, of]) => of === turn - 1));
      // A row kept as the drawn object is unchanged without saying it: only the rows the read changed or brought are said.
      for (const row of answer) {
        const before = seen.get(row.key);
        if (before === row) continue;
        if (before === undefined ? !overDraw : cellsSaid(before) !== cellsSaid(row)) next.set(row.key, turn);
        seen.set(row.key, row);
      }
      if (next.size !== lit.size || [...next].some(([key, of]) => lit.get(key) !== of)) lit = next;
    });
  });
  // A row the answer left out, answered by its key (#2766), is tinted where that changed it, with the read it followed,
  // so it lasts as long as that read's tints do.
  $effect(() => {
    const answers = leftRows;
    const at = basis;
    untrack(() => {
      if (seen === null || seenFor !== at) return;
      let next: Map<string, number> | null = null;
      for (const [key, row] of answers) {
        const before = seen.get(key);
        if (before === row) continue;
        seen.set(key, row);
        if (before !== undefined && cellsSaid(before) === cellsSaid(row)) continue;
        (next ??= new Map(lit)).set(key, turn);
      }
      if (next !== null) lit = next;
    });
  });
  /**
   * What a row says, to tell whether a read changed it: its cells, a duration still counting by when it started (its
   * seconds move with every read, and the clock draws them). Its actions follow its state, and over the mirror's draw
   * the shell holds them (#2738). Said only for a row the read did not land as the drawn object.
   */
  function cellsSaid(row: TableRow): string {
    return JSON.stringify(row.cells.map((cell) => (cell?.type === "duration" && cell.since !== null ? { ...cell, seconds: 0 } : cell)));
  }
  /** The tint played out: a row windowed out after it and drawn again is not tinted twice. */
  function played(event: AnimationEvent, key: string) {
    if (event.target !== event.currentTarget || !event.animationName.startsWith("tf-vt-lit") || !lit.has(key)) return;
    const next = new Map(lit);
    next.delete(key);
    lit = next;
  }

  const focusKey = $derived(picked !== null && rows.some((row) => row.key === picked) ? picked : (rows[0]?.key ?? null));
  let body = $state<HTMLElement | null>(null);

  /** Picks row `index` and gives it focus, drawing it first if the window had not. */
  function pick(index: number) {
    const row = rows[index];
    if (row === undefined) return;
    picked = row.key;
    win.reveal(index);
    flushSync();
    body?.querySelector<HTMLElement>(`[data-key="${CSS.escape(row.key)}"]`)?.focus();
  }

  /**
   * Opens `row`'s address, with `state` (a link's, #2869), with the rows that have one as the list `J` and `K` step
   * through.
   */
  function open(row: TableRow, state: Record<string, string[]> = row.state ?? {}) {
    if (opens(row) === null || host.openRow === null) return;
    // A row on the table's own address opens there with the state pressed, its own or its link's or chip's, as a tab
    // does, and starts no walk (#2972).
    const place = host.viewState;
    if (place !== null && inPlace(row)) {
      if (place.openAt !== undefined) place.openAt(state);
      else location.href = place.hrefAt(state);
      return;
    }
    // Each row that opens another address, with the view state it names (#2972), which a step to it opens as a press does.
    const walk = rows.flatMap((one) => {
      const path = opens(one);
      if (path === null || inPlace(one)) return [];
      return [one.state === undefined ? { key: one.key, path } : { key: one.key, path, state: one.state }];
    });
    host.openRow(
      walk,
      walk.findIndex((one) => one.key === row.key),
      table,
      state,
    );
  }

  function onkeydown(event: KeyboardEvent) {
    // A key on one of the row's actions is the action's. `x` on the row's box is the row's: a press on the box focuses it.
    const onBox = event.target instanceof Element && event.target.closest(".tf-vt-pick") !== null;
    if (event.target !== event.currentTarget && !(onBox && event.key === "x")) return;
    if (event.metaKey || event.ctrlKey || event.altKey || event.defaultPrevented) return;
    const at = rows.findIndex((row) => row.key === focusKey);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      pick(Math.min(rows.length - 1, Math.max(0, at + (event.key === "ArrowDown" ? 1 : -1))));
    } else if (event.key === "Enter" && at >= 0) {
      event.preventDefault();
      open(rows[at]!);
    } else if (event.key === "x" && !event.shiftKey && bulking && event.currentTarget instanceof HTMLElement) {
      // The row the key landed on: the focused row, or the row whose box has the focus.
      const key = event.currentTarget.dataset["key"];
      if (key === undefined) return;
      event.preventDefault();
      picks.flip(key);
    }
  }

  // Back on the list from a walk (`Esc`), the row last stood at is picked and holds focus, so the arrows go on from it.
  // Once, as the table draws: a later read of the same list leaves the reader's pick and focus where they are.
  let restored = false;
  $effect(() => {
    if (restored || body === null) return;
    const left = host.leftRow(table);
    const index = left === null ? -1 : rows.findIndex((row) => row.key === left);
    restored = true;
    if (index >= 0) void tick().then(() => pick(index));
  });

  // `Enter` in a filter's search (#2734), once the answer for its words is drawn: the one row that matches opens, and of
  // several the first is picked, so the arrows go on from it.
  $effect(() => {
    if (host.entered === undefined || !host.entered(table)) return;
    untrack(() => {
      const [first, second] = rows;
      if (first === undefined) return;
      void tick().then(() => (second === undefined && opens(first) !== null ? open(first) : pick(0)));
    });
  });
</script>

{#snippet cell(value: ViewValue | null | undefined, row: TableRow, c: number, marked: ReadonlyMap<string, number[]> | null)}
  {@const at = (part: number) => marked?.get(`${c}:${part}`)}
  {#if value === null || value === undefined}
    <!-- An empty cell. -->
  {:else if value.type === "text"}
    <span class="tf-cut"><Marked text={value.text} pairs={at(0)} /></span>
  {:else if value.type === "mono"}
    <span class="tf-cut tf-vt-mono"><Marked text={value.text} pairs={at(0)} /></span>
  {:else if value.type === "key"}
    <span class="tf-vt-key"
      ><span class="tf-cut tf-vt-mono"><Marked text={value.key} pairs={at(0)} /></span>{#if value.second !== null}<span class="tf-cut tf-vt-second"
          ><Marked text={value.second} pairs={at(1)} /></span
        >{/if}</span
    >
  {:else if value.type === "pairs"}
    <!-- Each pair its name quiet and its value strong, never broken between the two; the matched first while words are typed. -->
    <span class="tf-vt-plist" title={value.pairs.map((one) => `${one.name}: ${one.value === "" ? "empty" : one.value}`).join(", ")}
      >{#each pairsFirst(value.pairs, (part) => at(part) !== undefined) as { pair, at: part } (part)}<span class="tf-vt-pair"
          ><span class="tf-vt-pair-n">{pair.name}</span>{" "}{#if pair.value === ""}<span class="tf-vt-pair-none">empty</span>{:else}<span class="tf-vt-pair-v"
              ><Marked text={pair.value} pairs={at(part)} /></span
            >{/if}</span
        >{/each}</span
    >
  {:else if value.type === "instant" && columns[c]?.since !== undefined}
    <!-- Said from its column's start (#2972), as *Step by step* says a *Began*: `+40 ms`, the clock time in its title. -->
    {@const since = columns[c]?.since ?? value.at}
    {@const clock = entryClock(value.at)}
    <time datetime={value.at} title={entryTitle(value.at, zone) ?? `${clock.clock}${clock.ms}`}>{sinceWords(Date.parse(value.at), { from: Date.parse(since) })}</time>
  {:else if value.type === "chips"}
    <!-- Several chips (#2972): the first three, then how many more, every chip named in the cell's title. -->
    {@const more = value.chips.length - CHIPS_DRAWN}
    <span class="tf-vt-chips" title={value.chips.map((one) => [one.context, one.name].filter((part) => part !== "").join(" · ")).join(", ")}>
      {#each value.chips.slice(0, CHIPS_DRAWN) as one, n (n)}
        <TfChip
          chip={one}
          href={chipHref(one, host.hrefOfPath)}
          onopen={(event) => {
            if (one.path !== opens(row) || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
            event.preventDefault();
            picked = row.key;
            open(row, one.state ?? {});
          }}
        />
      {/each}{#if more > 0}<span class="tf-vt-more">+{more}</span>{/if}
    </span>
  {:else if isPlain(value)}
    <!-- A state, a figure, a time, a length or a size, said as a call tree's row says it too (#2982). -->
    {@render plainValue(value, columns[c]?.grain ?? null, maxPx(columns[c]?.width), zone)}
  {:else if value.type === "chip"}
    {@const href = chipHref(value, host.hrefOfPath)}
    <TfChip
      chip={value}
      {href}
      marks={{ context: at(0), name: at(1) }}
      onopen={(event) => {
        // A modified press keeps the link's own way; one on the row's own path opens it as the row does.
        if (value.path !== opens(row) || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        picked = row.key;
        open(row, value.state ?? {});
      }}
    />
  {:else if value.type === "span"}
    {@const scale = spanScales.get(c) ?? null}
    {@const bar = scale === null ? null : spanBar(value, scale, value.to === null ? runClock.now : scale.to)}
    {#if bar !== null}
      <!-- A running one in a row that says no tone is drawn as a step that runs is. -->
      <TfSpanBar pieces={bar.pieces.length > 0 ? bar.pieces : [bar]} tone={row.tone ?? (bar.running ? "info" : null)} words={spanWords(value)} />
    {/if}
  {:else if value.type === "steps"}
    {@const of = Math.max(0, Math.trunc(value.of))}
    {@const step = Math.min(of, Math.max(0, Math.trunc(value.step)))}
    {#if of <= MAX_STEP_MARKS}
      <span class="tf-vt-pips" role="img" aria-label="Step {step} of {of}" title="Step {step} of {of}"
        >{#each { length: of } as _, i (i)}<i class="tf-vt-pip-{stepMark(i, step, value.tone)}"></i>{/each}</span
      >
    {:else}
      <span class="tf-vt-steps"
        ><svg class="tf-vt-prog tf-vt-prog-{value.tone}" viewBox="0 0 100 7" preserveAspectRatio="none" aria-hidden="true"
          ><rect class="tf-vt-prog-t" width="100" height="7" /><rect class="tf-vt-prog-v" width={(100 * step) / of} height="7" /></svg
        ><span class="tf-vt-nth">step {step} of {of}</span></span
      >
    {/if}
  {/if}
{/snippet}

<!-- An echo where its words don't fit (#3015): the chip with a ring in their place, dashed while queued, whole once sent. -->
{#snippet echoMark(words: string, sent: boolean)}
  <span class="tf-chip tf-info tf-queued-mark tf-vt-echo" role="img" aria-label={words} title={words}
    ><svg class="tf-rg" viewBox="0 0 16 16" width="12" height="12" aria-hidden="true"><circle class={sent ? "tf-rg-line" : "tf-rg-dash"} cx="8" cy="8" r="5.6" stroke-width="1.6" stroke-dasharray={sent ? undefined : "2.4 2.2"} /></svg></span
  >
{/snippet}

{#snippet line(row: TableRow, index: number, attach: ReturnType<typeof win.row>)}
  {@const path = opens(row)}
  <!-- A row that has an address opens it on a press and on `Enter`; one that has none is plain. -->
  {@const tint = lit.get(row.key)}
  {@const marked = marksOf(row)}
  <div
    class={["tf-vt-row", tint !== undefined && `tf-vt-lit-${tint % 2}`, row.tone !== undefined && `tf-vt-tone-${row.tone}`]}
    class:tf-row={path !== null}
    class:tf-vt-gone={muted(row.key)}
    class:tf-vt-picked={row.key === picked}
    role="row"
    aria-rowindex={index + 2}
    tabindex={row.key === focusKey ? 0 : -1}
    aria-selected={row.key === picked}
    data-key={row.key}
    onclick={(event) => {
      if (event.target instanceof Element && event.target.closest(".tf-vt-acts, .tf-vt-pick, .tf-vt-links, .tf-cchip") !== null) return;
      picked = row.key;
      open(row);
    }}
    {onkeydown}
    onanimationend={(event) => played(event, row.key)}
    {@attach attach}
    {@attach menuThing(() => itemThing(row, path))}
  >
    <!-- An unread item's dot (#3020), hung in the row's gutter as Builds hangs a run's: marking it moves nothing. -->
    {#if row.entity !== undefined && host.marks?.of(row.entity) === "unread"}<span class="tf-vt-new {toneClass({ tone: dotTone(row) })}" title="New"><span class="tf-sr">New. </span></span>{/if}
    {#if boxed}
      <!-- A press on the box is the box's: it neither picks the row for the arrows nor opens it. -->
      <div class="tf-vt-cell tf-vt-pick" role="gridcell">
        {#if bulking}<input type="checkbox" tabindex={-1} checked={picks.has(row.key)} aria-label="Pick {row.key}" onclick={(event) => pickBox(event, row.key)} />{/if}
      </div>
    {/if}
    <div class="tf-vt-cols" role="presentation">
      {#each columns as column, c (c)}
        <!-- A row in the error's or the warning's tone says its word before its first words (#2972), as *Step by step*'s line does. -->
        <div class="tf-vt-cell tf-vt-{column.kind}" class:tf-vt-right={alignsRight(column.kind) || column.align === "end"} class:tf-vt-lead={c === leadColumn} class:tf-vt-strong={c === strongColumn} class:tf-vt-unpainted={c === unpainted} role="gridcell"
          >{#if c === leadColumn && (row.tone === "err" || row.tone === "warn")}<span class="tf-sr">{row.tone === "err" ? "Error: " : "Warning: "}</span>{/if}{@render cell(row.cells[c], row, c, marked)}</div
        >
      {/each}
    </div>
    {#if linking}
      <!-- A press on a link is the link's: one on the row's own path opens it as the row does, so `J` and `K` walk on. -->
      <div class="tf-vt-cell tf-vt-links" role="gridcell">
        {#each row.links ?? [] as link, l (l)}
          {@const href = host.hrefOfPath(link.path, link.state ?? {})}
          {#if href !== null}
            <a
              class="tf-btn tf-sm tf-ghost"
              {href}
              title={link.label}
              onclick={(event) => {
                // A modified press keeps the link's own way.
                if (link.path !== path || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
                event.preventDefault();
                picked = row.key;
                open(row, link.state ?? {});
              }}><span class="tf-cut">{link.label}</span></a
            >
          {/if}
        {/each}
      </div>
    {/if}
    {#if actionsPx > 0}
      {@const on = onRow(row)}
      {@const echo = host.echo?.(row.actions ?? [], on) ?? null}
      {@const room = actionsPx - CELL_PAD}
      <!-- A press on an action is the action's: it neither picks nor opens the row. -->
      <div class="tf-vt-cell tf-vt-acts" role="gridcell">
        {#if echo !== null && echoPx(echo.text, measure) > room}{@render echoMark(stateWord(echoSays(echo) ?? ""), echo.state === "sent")}
        {:else if echo !== null}<TfStateChip text={echoSays(echo)} tone="info" class="tf-queued-mark" />
        {:else if (row.actions ?? []).length > 0}<TfRowActions
            actions={row.actions ?? []}
            {room}
            {measure}
            bind:open={() => menuOf === row.key, (open) => menuTurned(row.key, open)}
            onpress={(action) => host.act(action, on)}
          />{/if}
      </div>
    {/if}
  </div>
{/snippet}

<!-- The pointer on the table holds the rows a read brings (#2745), as on Builds' runs: the rows are the controls. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="tf-vt"
  class:tf-vt-two={twoLines}
  {@attach tableTracks(columns.map((column) => column.width), boxed ? [PICK_PX] : [], [...(linking ? [LINKS_PX] : []), ...(actionsPx > 0 ? [actionsPx] : [])])}
  {@attach measureTable}
  onpointerenter={() => (pointerOn = true)}
  onpointerleave={(event) => {
    pointerOn = false;
    pointerAt = { x: event.clientX, y: event.clientY };
  }}
  onfocusin={() => (focusIn = true)}
  onfocusout={(event) => (focusIn = event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))}
>
  <div role="grid" aria-rowcount={rows.length + 1}>
    <!-- A table none of whose columns has a label draws no header row (#2972): it stays for the grid's count, out of sight. -->
    <div class="tf-vt-row tf-vt-head" class:tf-vt-picking={boxed} class:tf-vt-headless={!boxed && columns.every((column) => column.label === "")} role="row" aria-rowindex={1}>
      {#if boxed}
        <div class="tf-vt-cell tf-vt-pick" role="columnheader">
          {#if bulking}
            <input
              type="checkbox"
              tabindex={-1}
              checked={standing.all}
              aria-label="Pick every row"
              {@attach (box) => {
                box.indeterminate = standing.some;
              }}
              onclick={pickEvery}
            />
          {/if}
        </div>
      {/if}
      <div class="tf-vt-cols" role="presentation">
        {#each columns as column, c (c)}
          <div class="tf-vt-cell" class:tf-vt-right={alignsRight(column.kind) || column.align === "end"} class:tf-vt-unpainted={c === unpainted} role="columnheader">{column.label}</div>
        {/each}
      </div>
      {#if linking}<div class="tf-vt-cell" role="columnheader"><span class="tf-sr">Links</span></div>{/if}
      {#if actionsPx > 0}<div class="tf-vt-cell" role="columnheader"><span class="tf-sr">Actions</span></div>{/if}
      {#if pickedRows.length > 0}
        <!-- Over the header's labels, from the pick column on: drawn, it moves nothing. -->
        <div class="tf-vt-bulk" role="toolbar" aria-label="Picked rows">
          <b>{pickedRows.length} picked</b>
          {#each offers as offer (offer.key)}
            {@const why = offerDisabled(offer)}
            {@const left = leftWords(offer)}
            <span class="tf-vt-offer"
              ><button
                type="button"
                class="tf-btn tf-sm"
                class:tf-danger={offer.action.danger}
                aria-disabled={why !== null ? "true" : undefined}
                title={why ?? undefined}
                onclick={() => bulkPress(offer)}>{offerLabel(offer)}</button
              >{#if left !== null}{" "}<span class="tf-dim tf-cut" title={left}>{left}</span>{/if}</span
            >
          {/each}
          <span class="tf-trail"><button type="button" class="tf-btn tf-sm tf-ghost" onclick={() => picks.clear()}>Clear <kbd>Esc</kbd></button></span>
        </div>
      {/if}
    </div>
    {#if rows.length > 0}
      <div class="tf-vt-body" role="rowgroup" bind:this={body} {@attach win.list}>
        {#each win.slice(rows) as row, i (row.key)}
          {@render line(row, win.start + i, win.row(row.key))}
        {/each}
      </div>
    {/if}
  </div>
  <!-- With words typed the foot's line is the answer; an asked answer that holds no row says the adapter's own line. -->
  {#if rows.length === 0 && (!footed || held.length === 0)}<div class="tf-empty tf-vt-none"><p>{block.no_match ?? block.empty}</p></div>{/if}
  {#snippet olderWay(more: string, start: string)}
    {#if typeof olderState === "object"}
      <p class="tf-dim">Older rows could not be read: {olderState.failed}</p>
      <button type="button" class="tf-btn tf-sm" onclick={() => older?.more(table, held.at(-1)?.key ?? "")}>Try again</button>
    {:else if olderState === "reading"}
      <p class="tf-dim">Reading older rows…</p>
    {:else if olderState === "end"}
      <p class="tf-dim">{start}</p>
    {:else if olderState === "waiting"}
      <!-- Drawn from the mirror: nothing is read past it until the source's answer lands (#2738). -->
    {:else}
      <button type="button" class="tf-btn tf-sm tf-ghost" onclick={reach}>{more}</button>
    {/if}
  {/snippet}
  {#if footed}
    <!-- What the words narrowed (#2974): how many of the rows held match, what the server holds past them, and the ways on. -->
    {@const server = serverLine(block.total, held.length)}
    <!-- Older rows are read on a press only while words are typed; with the box cleared, as the reader nears the end. -->
    <div class="tf-older tf-vt-foot" {@attach nearEnd(() => typed === "" && reach(), () => (typed === "" && olderState === "more" ? held.length : -1))}>
      {#if asked !== null && ask !== null}
        <p>{askedWords}{#if typed !== "" && held.length > 0}{" "}{askedLine(rows.length, held.length, newest)}{/if}</p>
        {#if older !== null && block.older !== undefined}{@render olderWay(block.older.more, block.older.start)}{/if}
        <button type="button" class="tf-btn tf-sm tf-ghost" onclick={() => host.viewState?.go(ask.key, [])}>Show the list again</button>
      {:else}
        <!-- With nothing held the adapter's line is the answer, not a count of none. -->
        {#if held.length > 0}<p>{matchLine(rows.length, held.length, newest)}{#if server !== null}{" "}{server}{/if}</p>{/if}
        <!-- Older rows are read on a press only while words are typed. -->
        {#if older !== null && block.older !== undefined}{@render olderWay(block.older.more, block.older.start)}{/if}
        {#if ask !== null}
          {#if field !== null}
            <label class="tf-fsel">
              {field.label}
              <select
                aria-label={field.label}
                class:tf-set={fieldChosen !== ""}
                value={fieldChosen}
                onchange={(event) => host.viewState?.go(field.key, event.currentTarget.value === "" ? [] : [event.currentTarget.value])}
              >
                {#each field.options as option (option.value ?? "")}
                  <option value={option.value ?? ""}>{option.label}</option>
                {/each}
              </select>
            </label>
          {/if}
          <button type="button" class="tf-btn tf-sm" onclick={() => host.viewState?.go(ask.key, [typed])}>{ask.label}</button>
        {/if}
      {/if}
    </div>
  {:else if older !== null && block.older !== undefined}
    <!-- Watched from under the last row: nearing it reads the next rows past the mirror (#2747). -->
    <!-- Attached again as rows land and as the reading comes back to *more* (the source's answer over a draw), so a mark left in reach reads on. -->
    <div class="tf-older" {@attach nearEnd(reach, () => (olderState === "more" ? held.length : -1))}>
      {@render olderWay(block.older.more, block.older.start)}
    </div>
  {/if}
</div>
