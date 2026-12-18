<!--
  **A call tree block** (#2982, `docs/adapters/pages.md` *Call tree*): items under the items that started them, one of
  them the item the page shows. Drawn as the page's rail is (`.tf-pl`): one-line rows indented by depth, the fold's
  chevron, the row `here` the rail's pill (`aria-current="page"`). A row says what it is as a chip in two parts
  (`TfChip`), its state as a table's state cell does and its quiet values after it, said as a table says them
  (`TfPlainValue`). A `line` row says what isn't known, slanted and muted.

  A press on a row's chip opens its address, a real link, so *Back* goes back row by row; a press anywhere else on the
  row (the chevron, the state, the quiet values, the empty room, or a chip that leads nowhere or is `here`) folds or
  unfolds it, and on a row with nothing under it only takes the keys. Alt+click anywhere on a row, its chip included,
  folds or unfolds it and every row under it (`expandLazy`, up to `TREE_EXPAND_CAP` rows and `LAZY_FETCH_CAP` branch
  reads, opening no address; #3038). A row with a `below` state draws the same marked state glyph as a table's state
  cell (#3039, #3041): for an `ok` row over a louder state, a tick in the mark's own yellow-green (`--below`, #3044); for
  a non-`ok` row, its own glyph with a corner dot in it; and a small dot in it where a row has `below` with no state of
  its own. The words say what went wrong under it; the colour is the same whatever it was.
  It opens on `here`, the way down to it open, and brings it into view inside the block once. Opening a row whose
  children were not sent reads them (`host.callTree.branch`): a quiet line while it reads, then the rows, or that they
  can't be read here, or the read's failure with *Try again*. The page keeps the folds, the branches and the scroll
  (`call-tree.svelte.ts`) so the tree stands as the reader jumps in it; a press that leaves keeps the block where it
  stood in the page. Drawn over the whole window from its panel (#3017, `TfBlockPanel.svelte`) it is the same tree by what
  the page keeps, and a press that leaves there keeps the page where the panel stands.

  A tree by keyboard (`role="tree"`): one row holds the keys; `↑` and `↓` walk the rows drawn, `←` folds or goes to
  the parent, `→` opens or goes to the first child, `Home` and `End`, `Enter` opens the row's address. Only while focus
  is in the tree, and every other key goes on to the page.
-->
<script lang="ts">
  import { getContext, tick, untrack } from "svelte";
  import type { CallRow, ViewBlock } from "../../ipc/entity";
  import type { BlockHost } from "./TfBlocks.svelte";
  import { lineKey, onKey, readsBranch, toRead, visible, type Line } from "./call-tree";
  import { TreeKeep, type BranchRead } from "./call-tree.svelte";
  import { chipHref } from "./chip-href";
  import { PLACE_IN_PANEL, type PlaceInPanel } from "./panel";
  import TfChip from "./TfChip.svelte";
  import { isPlain, plainValue } from "./TfPlainValue.svelte";
  import { thousands } from "../counted";
  import { isAltClick } from "../tree-alt";

  let { block, host }: { block: Extract<ViewBlock, { type: "call_tree" }>; host: BlockHost } = $props();

  /** A detail's tree keeps its own: it stands on no page. */
  const own = new TreeKeep();
  const keep = $derived(host.callTree?.keep() ?? own);
  /** A detail reads no branch: its unsent rows say they can't be read here. */
  const read = $derived<BranchRead | null>(host.callTree?.branch ?? null);

  // Each answer is placed over what is kept before it is drawn: the first opens on `here`, the watch's folds nothing.
  untrack(() => keep.place(block.rows));
  $effect.pre(() => {
    const [kept, rows] = [keep, block.rows];
    untrack(() => kept.place(rows));
  });

  const lines = $derived(visible(block.rows, keep.state));
  // A row open whose children were not sent, with nothing read of them yet, is read now.
  $effect(() => {
    const keys = toRead(block.rows, keep.state);
    untrack(() => {
      for (const key of keys) keep.read(key, read);
    });
  });

  /** The row that holds the keys: the one the reader stood on, else `here`, else the first. */
  const tabbable = $derived.by(() => {
    const keys = lines.map(lineKey);
    if (keep.active !== null && keys.includes(keep.active)) return keep.active;
    return keep.state.here !== null && keys.includes(keep.state.here) ? keep.state.here : (keys[0] ?? null);
  });

  let box = $state<HTMLElement | null>(null);
  const rowEl = (key: string) => box?.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`) ?? null;
  /** The page's scroller the block stands in. */
  const scroller = (of: HTMLElement | null = box) => of?.closest<HTMLElement>(".tf-main, .tf-scroller") ?? null;
  /** Where the block would stand in its panel while it is drawn over the window (#3017); `null` while it stands there. */
  const inPanel = getContext<PlaceInPanel | undefined>(PLACE_IN_PANEL) ?? (() => null);
  const large = $derived(inPanel() !== null);

  /** The scroll this block set itself, until the browser has told it: only the reader's is kept. */
  let put: number | null = null;
  /**
   * Stand at `top`. A box that holds more rows may not reach it and stands at its last screen (#3017): what is kept stays
   * what the reader chose, so the panel stands there again.
   */
  function scrollTo(top: number) {
    if (box === null) return;
    box.scrollTop = top;
    put = box.scrollTop;
  }

  /** Bring the row keyed `key` into view inside the block, scrolling the block alone: to a third of its height, or the least. */
  function bringIn(key: string | null, least: boolean) {
    const row = key === null ? null : rowEl(key);
    if (box === null || row === null) return;
    const [outer, inner] = [box.getBoundingClientRect(), row.getBoundingClientRect()];
    if (inner.top >= outer.top && inner.bottom <= outer.bottom) return;
    const at = box.scrollTop + inner.top - outer.top;
    box.scrollTop = least ? (inner.top < outer.top ? at : at - box.clientHeight + inner.height) : at - box.clientHeight / 3;
  }

  // Drawn for a tree first, `here` comes into view inside the block; drawn again, the block stands at the scroll kept.
  // Moved to another `here`, the block keeps its scroll and brings the new mark in only where it is out of view.
  let placedHere: string | null | undefined = undefined;
  $effect(() => {
    const here = keep.state.here;
    void lines;
    if (box === null) return;
    untrack(() => {
      if (keep.bring) {
        keep.bring = false;
        bringIn(here, false);
        keep.scroll = box!.scrollTop;
      } else if (placedHere === undefined) {
        scrollTo(keep.scroll);
      } else if (here !== placedHere) {
        bringIn(here, true);
        keep.scroll = box!.scrollTop;
      }
      placedHere = here;
    });
  });

  // A press that left keeps the block where it stood in the page across both the mirror draw and the source answer
  // (#3035): runs only when the drawn view changes (never on fold/unfold), and clears any anchor left for another address.
  $effect(() => {
    const drawn = host.drawn?.() ?? null;
    const synced = host.synced?.() ?? false;
    const here = host.drawn === undefined ? keep.state.here : null;
    void here;
    // Drawn large it stands in no page: the panel's own draw of it answers the anchor.
    if (box === null || untrack(() => large)) return;
    untrack(() => {
      const anchor = keep.anchor;
      const page = scroller();
      if (anchor === null || page === null || keep.state.here === null) return;
      if (host.drawn !== undefined && drawn === anchor.from) return;
      if (host.drawn !== undefined && drawn !== null && anchor.to !== null) {
        const [, address] = JSON.parse(drawn) as [string, { path?: string }];
        if (address.path !== anchor.to) {
          keep.anchor = null;
          return;
        }
      }
      if (host.drawn === undefined || !synced) keep.anchor = null;
      void tick().then(() => {
        if (box === null) return;
        const moved = box.getBoundingClientRect().top - page.getBoundingClientRect().top - anchor.top;
        if (moved !== 0) page.scrollTop += moved;
      });
    });
  });

  type RowLine = Extract<Line, { kind: "row" }>;

  /** Where a row leads, as its link's `href`: nowhere for the row `here`, a chip with no path or a gone one, a host with no page. */
  const hrefOf = (line: RowLine): string | null =>
    line.here || line.row.chip === undefined ? null : chipHref(line.row.chip, host.hrefOfPath);

  function toggle(line: RowLine, open = !line.open) {
    if (!line.expandable) return;
    keep.toggle(line.key, open, readsBranch(line.row), read);
  }

  /** A press that leaves by a row's link: the block's place in the page is noted, to stand there on the next address. */
  function leaving(line: RowLine) {
    const stands = inPanel();
    const page = scroller(stands?.box ?? box);
    if (box !== null && page !== null) {
      keep.anchor = { top: (stands?.top() ?? box.getBoundingClientRect().top) - page.getBoundingClientRect().top, from: host.drawn?.() ?? null, to: line.row.chip?.path ?? null };
    }
  }

  /**
   * A press on a row (#3026, #3038): Alt+click anywhere on the row (chip included) folds or unfolds it and every row
   * under it without opening an address (a row with nothing under it only takes the keys). Otherwise, a plain press on
   * its chip's link goes the link's own way, and anywhere else on the row folds or unfolds. Other modified presses (a
   * new window) keep the link's own way and fold nothing.
   */
  function press(line: RowLine, event: MouseEvent) {
    keep.active = line.key;
    if (isAltClick(event)) {
      event.preventDefault();
      if (line.expandable) void keep.toggleSubtree(line.key, !line.open, read);
      return;
    }
    if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    if ((event.target as Element).closest("a.tf-ctree-go") !== null) return leaving(line);
    toggle(line);
  }

  function focusOn(key: string) {
    keep.active = key;
    void tick().then(() => rowEl(key)?.focus());
  }

  function onTreeKey(event: KeyboardEvent) {
    if (event.metaKey || event.ctrlKey || event.altKey || event.defaultPrevented) return;
    const at = (event.target as Element).closest<HTMLElement>("[role=treeitem]")?.dataset["key"];
    if (at === undefined) return;
    const act = onKey(lines, at, event.key);
    if (act === null) return;
    event.preventDefault();
    if ("focus" in act) return focusOn(act.focus);
    const line = lines.find((one) => lineKey(one) === at)!;
    if ("fold" in act || "unfold" in act) return line.kind === "row" ? toggle(line, "unfold" in act) : undefined;
    // `Enter`: the row's address, else its fold; on a failed read, the read again.
    if (line.kind === "failed") return keep.read(line.parent, read);
    if (line.kind !== "row") return;
    const link = rowEl(at)?.querySelector<HTMLAnchorElement>("a.tf-ctree-go") ?? null;
    if (link !== null) link.click();
    else toggle(line);
  }

  /** What a row is called on its chevron: its chip's name and count, else its line. */
  const rowName = (row: CallRow) => (row.chip === undefined ? (row.line ?? row.key) : [row.chip.name || row.chip.context, row.chip.count ? `×${thousands(row.chip.count)}` : null].filter((part) => part !== null).join(" "));

  /** How many children, said: `130 children`, `a child`; `children` where unknown. */
  const children = (count: number | null) => (count === null ? "children" : count === 1 ? "child" : `${thousands(count)} children`);
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="tf-ctree tf-held"
  role="tree"
  aria-label="Call tree"
  tabindex="-1"
  bind:this={box}
  onscroll={() => {
    if (box === null) return;
    if (box.scrollTop !== put) keep.scroll = box.scrollTop;
    put = null;
  }}
  onkeydown={onTreeKey}
  onfocusin={(event) => {
    const key = (event.target as Element).closest<HTMLElement>("[role=treeitem]")?.dataset["key"];
    if (key !== undefined) keep.active = key;
  }}
>
  {#each lines as line (lineKey(line))}
    {@const key = lineKey(line)}
    {#if line.kind === "row"}
      {@const row = line.row}
      {@const href = hrefOf(line)}
      <!-- The row's keys are the tree's (`onTreeKey`); a press on the chip opens its link, and anywhere else folds it. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div
        class="tf-tr tf-pi tf-ctree-row tf-d{Math.min(line.depth, 8)}"
        role="treeitem"
        aria-level={line.depth + 1}
        aria-setsize={line.size}
        aria-posinset={line.pos}
        aria-expanded={line.expandable ? line.open : undefined}
        aria-selected={line.here}
        aria-current={line.here ? "page" : undefined}
        tabindex={key === tabbable ? 0 : -1}
        data-key={key}
        data-arrive={large && key === tabbable ? "" : undefined}
        onclick={(event) => press(line, event)}
      >
        <!-- The rail's chevron, out of the way of the keys: the row holds them, and `←` and `→` fold it. -->
        {#if line.expandable}<button type="button" class="tf-prl-fold" tabindex="-1" aria-label="{line.open ? 'Fold' : 'Unfold'} {rowName(row)}"></button>{:else}<span class="tf-prl-gap" aria-hidden="true"></span>{/if}
        {#if row.line !== undefined}
          <span class="tf-ctree-line tf-cut">{row.line}</span>
        {:else}
          {#if row.state !== undefined}{@render plainValue({ type: "state", ...row.state, ...(row.below !== undefined ? { below: row.below } : {}) }, null)}{:else if row.below !== undefined}<span class="tf-dot tf-below tf-ctree-below" role="img" title={row.below.word} aria-label={row.below.word}></span>{/if}
          {#if row.chip !== undefined}
            {#if href !== null}
              <a class="tf-ctree-go" {href} tabindex="-1"><TfChip chip={row.chip} /></a>
            {:else}
              <TfChip chip={row.chip} />
            {/if}
          {/if}
          {#if (row.quiet ?? []).length > 0}
            <span class="tf-pi-when tf-ctree-quiet">
              {#each (row.quiet ?? []).slice(0, 2) as value, q (q)}{#if isPlain(value)}{#if q > 0}{" "}{/if}<span>{@render plainValue(value, null, null, host.zone?.() ?? null)}</span>{/if}{/each}
            </span>
          {/if}
        {/if}
      </div>
    {:else}
      <!-- What stands in place of a row's children: being read, not to be read here, or the read's failure. -->
      <div class="tf-tr tf-ctree-note tf-d{Math.min(line.depth, 8)}" role="treeitem" aria-level={line.depth + 1} aria-setsize={1} aria-posinset={1} aria-selected={false} tabindex={key === tabbable ? 0 : -1} data-key={key}>
        <span class="tf-prl-gap" aria-hidden="true"></span>
        {#if line.kind === "reading"}
          <span class="tf-ctree-quietline">Reading its {children(line.count)}…</span>
        {:else if line.kind === "none"}
          <span class="tf-ctree-quietline">Its {children(line.count)} can't be read here.</span>
        {:else if line.kind === "empty"}
          <span class="tf-ctree-quietline">Nothing under it now.</span>
        {:else}
          <span class="tf-ctree-err tf-cut">Could not read them: {line.error}</span>
          <button type="button" class="tf-btn tf-sm tf-ghost" tabindex="-1" onclick={() => keep.read(line.parent, read)}>Try again</button>
        {/if}
      </div>
    {/if}
  {/each}
</div>
