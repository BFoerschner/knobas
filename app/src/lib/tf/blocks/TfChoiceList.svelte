<!--
  The floating listbox of `TfChoiceBox` (#3018): a component of one root node so `inFloatHost` (`floats.ts`) moves it
  into `.tf-floats` cleanly and removes it on unmount, and closes on `hashchange` when a kept page hides behind another
  address (design system, *Layers*).
-->
<script lang="ts">
  import { flushSync, untrack } from "svelte";

  import type { ChoiceOption } from "../../ipc/entity";
  import { Windowed } from "../../shell/windowed.svelte";
  import Marked from "../filter/Marked.svelte";
  import { inFloatHost, placeFloat } from "../floats";

  /** Tallest the dropdown grows before scrolling, in CSS pixels. */
  const MAX_LIST_HEIGHT = 240;

  let {
    listId,
    label,
    anchor,
    shown,
    selectedValue,
    activeIndex,
    marking,
    query,
    onhover,
    onpick,
    onclose,
  }: {
    listId: string;
    label: string;
    anchor: HTMLElement | null;
    shown: readonly ChoiceOption[];
    selectedValue: string;
    activeIndex: number;
    marking: string;
    query: string;
    onhover: (index: number) => void;
    onpick: (option: ChoiceOption) => void;
    onclose: () => void;
  } = $props();

  const optionId = (index: number) => `${listId}-${index}`;
  let listNode: HTMLElement | null = null;

  const win = new Windowed({
    count: () => shown.length,
    key: (i) => shown[i]!.value,
    estimate: 28,
    scrolls: true,
  });

  /** Bring row `index` into view; when `resetTop` is true (after typing narrowed the list), jump to the top first. */
  export function reveal(index: number, resetTop = false): void {
    if (resetTop && listNode !== null) listNode.scrollTop = 0;
    if (index < 0) return;
    win.reveal(index);
    flushSync();
    document.getElementById(optionId(index))?.scrollIntoView?.({ block: "nearest" });
  }

  function place(node: HTMLElement) {
    return untrack(() => {
      listNode = node;
      const unhost = inFloatHost(node);
      const spot = () => {
        if (anchor === null) return;
        const rect = anchor.getBoundingClientRect();
        const width = rect.width > 0 ? rect.width : node.offsetWidth;
        if (rect.width > 0) node.style.width = `${rect.width}px`;
        const edges = node.offsetHeight - node.clientHeight;
        const height = Math.min((node.scrollHeight || node.offsetHeight) + edges, MAX_LIST_HEIGHT);
        const view = { width: window.innerWidth, height: window.innerHeight };
        const spotted = placeFloat(rect, { width, height }, view, "start");
        node.style.left = `${spotted.left}px`;
        node.style.top = `${spotted.top}px`;
        node.style.maxHeight = `${Math.min(MAX_LIST_HEIGHT, spotted.maxHeight)}px`;
      };
      spot();
      const scrolled = (event: Event) => {
        if (event.target instanceof Node && node.contains(event.target)) return;
        spot();
      };
      const moved = () => onclose();
      const sized = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(spot);
      sized?.observe(node);
      window.addEventListener("resize", spot);
      window.addEventListener("scroll", scrolled, true);
      window.addEventListener("hashchange", moved);
      return () => {
        if (listNode === node) listNode = null;
        unhost();
        sized?.disconnect();
        window.removeEventListener("resize", spot);
        window.removeEventListener("scroll", scrolled, true);
        window.removeEventListener("hashchange", moved);
      };
    });
  }
</script>

<div
  class="tf-bform-choice-opts"
  id={listId}
  role="listbox"
  tabindex="-1"
  aria-label={label}
  {@attach place}
  {@attach win.list}
  onmousedown={(event) => event.preventDefault()}
>
  {#if win.before > 0}<div class="tf-wgap" aria-hidden="true" {@attach win.room("before")}></div>{/if}
  {#each win.slice(shown) as option, i (option.value)}
    {@const at = win.start + i}
    <div
      id={optionId(at)}
      role="option"
      tabindex="-1"
      class="tf-bform-choice-opt"
      class:tf-act={at === activeIndex}
      aria-selected={option.value === selectedValue}
      {@attach win.row(option.value)}
      onpointermove={() => onhover(at)}
      onmousedown={(event) => {
        event.preventDefault();
        onpick(option);
      }}
    >
      <span class="tf-bform-choice-lbl"><Marked text={option.label} typed={marking} /></span>
    </div>
  {/each}
  {#if win.after > 0}<div class="tf-wgap" aria-hidden="true" {@attach win.room("after")}></div>{/if}
  {#if shown.length === 0}
    <p class="tf-bform-choice-none">No match for {query}.</p>
  {/if}
</div>
