<!--
  **The picture as a dialog** (spec #2939, #2949, #2977, #2981): a picture block with `dialog` (*Model*), opened by its
  button in the page head or `M` on any tab whose view holds one, and drawn nowhere else. A viewer: no footer, the scrim
  closes it. The drawing is what the reader came for, to move around in and see the model whole, so it gets the room.

  - **The drawing gets all the room** (`model-view.ts`): drawn whole and centred, a vector up to twice its own size, a
    PNG, JPEG or GIF at its own size at most. One too large to read whole opens at its own size, the step the address
    is on in the middle. The wheel zooms at the pointer, a drag moves it, `+` and `-` zoom, `0` shows it whole, and the
    three buttons in its corner do the same; `⌘` with the wheel and a pinch zoom it too, not the window. A badge keeps its size at every zoom. A drag that ends on a mark is no
    press on it.
  - **The ring** stands on each mark whose every key holds the address's value, a loop's while one of its passes is open
    (`model.ts`); those marks are drawn last, on top. `J` and `K` pick the marks in the order the adapter sent them, the
    ring moving to every mark of the picked step (`ringedPick`), and bring the picked one into view. A mark under the
    pointer moves no ring.
  - **A press on a mark goes there at once** (#2977): it closes the dialog and sets the mark's `state` over the address,
    keeping the tab and every other key, as `Enter` does for the picked one (the page's keys, which this dialog's win
    while it is open: `TfAdapterPage.svelte`). On a touch screen, where nothing hovers, a press goes too. A mark that
    opens nothing is picked. `Esc` closes it and changes nothing.
  - **The card** (#2981, in the place of #2977's pane) stands beside the mark under the pointer, else the one picked with
    the keys, inside the room and never on its mark: its `tip` under its badge, its first four facts, each value cut to
    a line and whole in its title where it is cut, and the chips of what it called, wrapped. The card says what a title
    would, so no mark has one (#3016). *Go to this step* stands in it for the mark the keys picked. The
    pointer can leave the mark for the card, which stays while it is in it, so its chips can be pressed. With nothing
    under the pointer and nothing picked with the keys there is no card.
  - **A chip** opens what the step called with the model still open (`oncarry`): the page opens that item's own once it
    is drawn, or the page alone where it has none. History steps under this dialog (`travels`), so *Back* comes up to
    the model it was opened from.
  - A legend says what a number, `×n` and the ring mean, and an error's tone where a mark has it (`TfMarkLegend`, #2972).
    **Its heading** is the block's `heading` where the adapter
    hands one (*The model, version 12*), else its button's words (#2976).
-->
<script lang="ts" module>
  /** The dialog as the page's keys reach it (#2949, #2981): `J`, `K`, `Enter`, `+`, `-` and `0`, which win over every other key of the page while it is open. */
  export interface ModelKeys {
    step: (by: 1 | -1) => void;
    go: () => void;
    /** `+` (1), `-` (-1), or the drawing whole (0). */
    zoom: (by: 1 | -1 | 0) => void;
  }
</script>

<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import type { Attachment } from "svelte/attachments";

  import type { PictureMark, ViewBlock } from "../../ipc/entity";
  import type { ViewState } from "../adapter-page/address";
  import type { LooseReads } from "../render/TfLooseDraw.svelte";
  import TfDialog from "../settings/TfDialog.svelte";
  import { goTo, ringed, ringedPick, walkMarks } from "./model";
  import { cardAt, held, movedBy, onRoom, opening, shownOn, whole, zoomedAt, type Box, type Size, type View } from "./model-view";
  import { chipHref } from "./chip-href";
  import TfChip from "./TfChip.svelte";
  import TfPicture from "./TfPicture.svelte";
  import TfMarkLegend from "./TfMarkLegend.svelte";

  let {
    block,
    at,
    reads,
    hrefAt,
    item = "item",
    join,
    onclose,
    ongo,
    oncarry,
  }: {
    block: Extract<ViewBlock, { type: "picture" }>;
    /** The view state of the address in front. */
    at: ViewState;
    reads: Pick<LooseReads, "bytes">;
    /** The address with a view state, as a link's `href`: where a chip the card draws leads. */
    hrefAt: (path: string, state: ViewState) => string | null;
    /** The word of the kind of the item the page shows, which the dialog's line names it by: `transfer`. */
    item?: string;
    /** The dialog joins the page's keys while it is open; answers its leave. */
    join: (keys: ModelKeys) => () => void;
    onclose: () => void;
    /** A press on a mark, `Enter` or *Go to this step*: the view state to open. */
    ongo: (state: ViewState) => void;
    /** A press on a chip, which goes on to `to`, the address it opens: the model stays open there (#2981). */
    oncarry: (to: string) => void;
  } = $props();

  /** How many facts the card says, so a mark with forty draws a card no larger than one with four. */
  const FACTS = 4;
  /** How long the card waits for the pointer to come into it, after it left its mark, in ms. */
  const GRACE = 300;
  /** How far a press moves before it is a drag, in pixels. */
  const DRAG = 4;
  /** How much `+` and `-` zoom. */
  const STEP = 1.25;

  const marks = $derived(block.marks ?? []);
  /** The mark the reader picked with the keys; `undefined` until they pick one. */
  let chosen = $state<number | null | undefined>(undefined);
  // Until then, the step the address is on: its first ringed mark, if any.
  const atRing = $derived(ringed(marks, at));
  const ringedFirst = $derived(marks.findIndex((mark) => atRing.has(mark)));
  const picked = $derived(chosen !== undefined ? chosen : ringedFirst < 0 ? null : ringedFirst);
  const mark = $derived<PictureMark | null>(picked === null ? null : (marks[picked] ?? null));
  // Once the reader picks, the ring moves with the pick (spec #2939: "the ring … move[s] to it").
  const ring = $derived(chosen === undefined ? atRing : mark === null ? new Set<PictureMark>() : ringedPick(marks, mark));

  /** The mark under the pointer, or the one it left for the card while it may still come into it. */
  let hovered = $state<number | null>(null);
  let leaving: ReturnType<typeof setTimeout> | undefined;
  function hover(n: number | null): void {
    clearTimeout(leaving);
    if (n !== null) hovered = n;
    else leaving = setTimeout(() => (hovered = null), GRACE);
  }
  onDestroy(() => clearTimeout(leaving));
  /** The mark the card is of: the one under the pointer, else the one picked with the keys. */
  const carded = $derived(hovered ?? (chosen !== undefined ? picked : null));
  const cardMark = $derived<PictureMark | null>(carded === null ? null : (marks[carded] ?? null));

  // ---- the drawing in its room (`model-view.ts`) ----
  /** The room's size and the picture's own, once each is known. */
  let room = $state.raw<Size | null>(null);
  let own = $state.raw<Size | null>(null);
  /** How the drawing stands; `null` until both sizes are known. */
  let view = $state.raw<View | null>(null);
  /** Whether the reader zoomed or moved it: a room that changes size then keeps what they did, in the room. */
  let touched = false;
  const grows = $derived(block.file.content_type === "image/svg+xml");
  const boxOf = (one: PictureMark): Box => ({ x: one.x, y: one.y, width: one.width, height: one.height });

  // Placed once both sizes are known, and again when the room changes size; a watch read's new marks move nothing.
  $effect(() => {
    if (room === null || own === null) return;
    const [r, s] = [room, own];
    untrack(() => {
      if (touched && view !== null) view = held(view, r, s);
      else view = opening(r, s, grows, ringedFirst < 0 ? null : boxOf(marks[ringedFirst]!));
    });
  });

  function zoom(by: 1 | -1 | 0): void {
    if (view === null || room === null || own === null) return;
    touched = true;
    view = by === 0 ? whole(room, own, grows) : zoomedAt(view, by === 1 ? STEP : 1 / STEP, { x: room.width / 2, y: room.height / 2 }, room, own, grows);
  }

  /** The room's size, as it is laid out and whenever it changes. */
  const measured: Attachment<HTMLElement> = (node) => {
    const read = () => {
      if (node.clientWidth > 0 && node.clientHeight > 0) room = { width: node.clientWidth, height: node.clientHeight };
    };
    read();
    if (typeof ResizeObserver === "undefined") return;
    const seen = new ResizeObserver(read);
    seen.observe(node);
    return () => seen.disconnect();
  };
  /**
   * The wheel zooms at the pointer: not passive, so the page behind never scrolls. ⌘ or Ctrl with the wheel, and a pinch,
   * step the drawing's zoom as `+` and `-` do, not the window's (`installZoomInput`'s `data-own-zoom`, as a PDF's).
   */
  const wheeled: Attachment<HTMLElement> = (node) => {
    const on = (event: WheelEvent) => {
      if (view === null || room === null || own === null) return;
      event.preventDefault();
      if (event.ctrlKey || event.metaKey) return;
      const lines = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? room.height : 1;
      const edge = node.getBoundingClientRect();
      touched = true;
      view = zoomedAt(view, Math.exp(-event.deltaY * lines * 0.002), { x: event.clientX - edge.left, y: event.clientY - edge.top }, room, own, grows);
    };
    const stepped = (event: Event) => {
      const steps = (event as CustomEvent<number>).detail;
      for (let n = 0; n < Math.abs(steps); n++) zoom(steps > 0 ? 1 : -1);
    };
    node.addEventListener("wheel", on, { passive: false });
    node.addEventListener("knobas-zoom", stepped);
    return () => {
      node.removeEventListener("wheel", on);
      node.removeEventListener("knobas-zoom", stepped);
    };
  };
  /** The drawing's size and place, through the CSSOM: CSP refuses an inline style in markup. */
  function placed(at: View | null, of: Size | null): Attachment<HTMLElement> {
    return (node) => {
      if (at === null || of === null) return;
      node.style.width = `${of.width * at.zoom}px`;
      node.style.height = `${of.height * at.zoom}px`;
      node.style.transform = `translate(${at.x}px, ${at.y}px)`;
    };
  }

  // ---- a drag moves it; one that ends on a mark is no press on it ----
  let drag: { x: number; y: number; from: View; moved: boolean } | null = null;
  let dragging = $state(false);
  /** The click that ends a drag, which presses nothing. */
  let swallow = false;
  function down(event: PointerEvent): void {
    swallow = false;
    if (event.button !== 0 || view === null) return;
    // The card and the zoom's buttons stand over the room, but a press in them moves nothing: its click is theirs.
    if (event.target instanceof Element && event.target.closest(".tf-model-card, .tf-model-zoom") !== null) return;
    drag = { x: event.clientX, y: event.clientY, from: view, moved: false };
  }
  function moved(event: PointerEvent): void {
    if (drag === null || room === null || own === null) return;
    const [dx, dy] = [event.clientX - drag.x, event.clientY - drag.y];
    if (!drag.moved && Math.hypot(dx, dy) < DRAG) return;
    if (!drag.moved) {
      drag.moved = dragging = true;
      // Only once it is a drag: a capture from the start would take a plain press's click from its mark.
      if (event.pointerId !== undefined) (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
    }
    touched = true;
    view = movedBy(drag.from, dx, dy, room, own);
  }
  function up(): void {
    // A browser sends a drag's click in the same task as its pointer's release, if it sends one at all.
    if (drag?.moved) {
      swallow = true;
      setTimeout(() => (swallow = false));
    }
    drag = null;
    dragging = false;
  }
  function clicked(event: MouseEvent): void {
    if (!swallow) return;
    swallow = false;
    event.preventDefault();
    event.stopPropagation();
  }

  // ---- the card beside its mark ----
  let cardSize = $state.raw<Size>({ width: 320, height: 160 });
  const cardSized: Attachment<HTMLElement> = (node) => {
    const read = () => {
      if (node.offsetWidth > 0 && node.offsetHeight > 0) cardSize = { width: node.offsetWidth, height: node.offsetHeight };
    };
    read();
    if (typeof ResizeObserver === "undefined") return;
    const seen = new ResizeObserver(read);
    seen.observe(node);
    return () => seen.disconnect();
  };
  const cardPlace = $derived(cardMark === null || view === null || room === null ? null : cardAt(onRoom(view, boxOf(cardMark)), cardSize, room));
  function cardPlaced(to: { x: number; y: number } | null): Attachment<HTMLElement> {
    return (node) => {
      if (to === null) return;
      node.style.left = `${to.x}px`;
      node.style.top = `${to.y}px`;
    };
  }

  /**
   * A fact's whole value as its title where its line cuts it, and no title where the reader sees it whole (#3016).
   * Measured for the mark the card is of (`_mark`): the next one's labels may leave the same value less room.
   */
  function cutTitle(value: string, _mark: PictureMark): Attachment<HTMLElement> {
    return (node) => {
      if (node.scrollWidth <= node.clientWidth) return;
      node.title = value;
      return () => node.removeAttribute("title");
    };
  }

  // ---- going ----
  function go(): void {
    if (mark === null || mark.state === undefined) return;
    ongo(goTo(at, mark));
  }
  /** A press on mark `n`: there at once, where it opens something; else it is picked. */
  function pressed(n: number): void {
    const one = marks[n];
    if (one === undefined) return;
    if (one.state !== undefined) ongo(goTo(at, one));
    else chosen = n;
  }
  /** A plain press on a chip: the model stays open where it leads. ⌘ and the like stay the link's own. */
  function chipped(event: MouseEvent): void {
    const to = (event.currentTarget as HTMLAnchorElement).getAttribute("href");
    if (to !== null && event.button === 0 && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey) oncarry(to);
  }

  onMount(() =>
    join({
      step: (by) => {
        clearTimeout(leaving);
        hovered = null;
        chosen = walkMarks(picked, by, marks.length);
        const one = chosen === null ? undefined : marks[chosen];
        if (one === undefined || view === null || room === null || own === null) return;
        touched = true;
        view = shownOn(view, boxOf(one), room, own);
      },
      go,
      zoom,
    }),
  );
</script>

{#snippet hint()}<span class="tf-model-keys" title="Pick the next and the previous mark"><kbd>J</kbd> <kbd>K</kbd> step</span>{/snippet}

{#snippet glyph(d: string)}<svg class="tf-vglyph" viewBox="0 0 16 16" aria-hidden="true"><path {d} /></svg>{/snippet}

<TfDialog title={block.heading ?? block.dialog ?? ""} subtitle="A numbered mark is a step this {item} reached. Press one to go to it." {onclose} className="tf-viewer tf-model" actions={hint} travels>
  {#snippet body()}
    <!-- Focus arrives on the drawing, not on ×, so `Enter` straight after `M` goes to the step (spec #2939). -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex: the drawing takes focus so its keys are the dialog's (arrival focus, design system Dialogs) -->
    <div
      class={["tf-model-view", { "tf-model-dragging": dragging }]}
      tabindex="0"
      data-arrive
      role="region"
      aria-label="The picture"
      data-own-zoom
      {@attach measured}
      {@attach wheeled}
      onpointerdown={down}
      onpointermove={moved}
      onpointerup={up}
      onpointercancel={up}
      onclickcapture={clicked}
    >
      <div class="tf-model-stage" {@attach placed(view, own)}>
        <TfPicture
          file={block.file}
          width={block.width ?? null}
          height={block.height ?? null}
          {marks}
          {reads}
          hrefAt={(to) => hrefAt("", to) ?? ""}
          {picked}
          onpick={pressed}
          onhover={hover}
          onsize={(size) => (own = size)}
          ringed={(one) => ring.has(one)}
          carded
        />
      </div>
      {#if cardMark !== null}
        {@const { facts = [], called = [] } = cardMark.detail ?? {}}
        <aside class="tf-model-card" aria-label="The step" {@attach cardSized} {@attach cardPlaced(cardPlace)} onpointerenter={() => clearTimeout(leaving)} onpointerleave={() => hover(null)}>
          <h3><span class="tf-picture-badge">{cardMark.label}{#if cardMark.count !== undefined}<span class="tf-picture-count">×{cardMark.count}</span>{/if}</span> {cardMark.tip ?? cardMark.label}</h3>
          {#if facts.length > 0}
            <dl class="tf-item-facts">
              {#each facts.slice(0, FACTS) as fact, f (f)}
                <dt>{fact.label}</dt>
                <dd class={["tf-cut", { "tf-err": fact.tone === "err", "tf-warn": fact.tone === "warn", "tf-ok": fact.tone === "ok" }]} {@attach cutTitle(fact.value, cardMark)}>{fact.value}</dd>
              {/each}
            </dl>
            {#if facts.length > FACTS}<p class="tf-model-more">and {facts.length - FACTS} more</p>{/if}
          {/if}
          {#if called.length > 0}
            <p class="tf-model-called">It called</p>
            <ul class="tf-model-chips">
              {#each called as chip, c (c)}
                <li><TfChip {chip} href={chipHref(chip, hrefAt)} onopen={chipped} /></li>
              {/each}
            </ul>
          {/if}
          {#if chosen !== undefined && carded === picked && cardMark.state !== undefined}
            <button type="button" class="tf-btn tf-sm tf-model-go" onclick={go}>Go to this step <kbd>Enter</kbd></button>
          {/if}
        </aside>
      {/if}
      <div class="tf-model-zoom">
        <button type="button" class="tf-iconbtn tf-sm" aria-label="Zoom in" title="Zoom in (+)" onclick={() => zoom(1)}>{@render glyph("M8 3v10M3 8h10")}</button>
        <button type="button" class="tf-iconbtn tf-sm" aria-label="Zoom out" title="Zoom out (-)" onclick={() => zoom(-1)}>{@render glyph("M3 8h10")}</button>
        <button type="button" class="tf-iconbtn tf-sm" aria-label="Whole" title="The whole model (0)" onclick={() => zoom(0)}>{@render glyph("M2 6V2h4M10 2h4v4M14 10v4h-4M6 14H2v-4")}</button>
      </div>
    </div>
    <TfMarkLegend {marks} dialog />
  {/snippet}
</TfDialog>
