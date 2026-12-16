<!--
  A form block's searchable `choice` field (#3018): drawn in place of a plain `<select>` once a field has
  `CHOICE_SEARCH_FROM` or more options. Focusing opens the list in the float host (`inFloatHost`, `placeFloat`); typing
  narrows options anywhere in their label, keeping the adapter's order and marking matched words (`Marked`). Arrow keys
  move, `Enter` or a click takes an option, `Esc` puts back what was picked, and leaving with non-option text leaves the
  value unchanged. While open, a watch read that lands new option arrays changes neither what was typed nor the list's
  place.
-->
<script lang="ts">
  import { flushSync, untrack } from "svelte";

  import type { ChoiceOption } from "../../ipc/entity";
  import { Windowed } from "../../shell/windowed.svelte";
  import Marked from "../filter/Marked.svelte";
  import { inFloatHost, placeFloat } from "../floats";
  import {
    choiceLabel,
    exactChoiceOnBlur,
    filterChoiceOptions,
    resolveActiveIndex,
    stepActiveIndex,
  } from "./choice-box";

  /** Tallest the dropdown grows before scrolling, in CSS pixels. */
  const MAX_LIST_HEIGHT = 240;

  let {
    id,
    label,
    options,
    value,
    disabled = false,
    onpick,
  }: {
    id: string;
    label: string;
    options: readonly ChoiceOption[];
    value: string;
    disabled?: boolean;
    onpick: (value: string) => void;
  } = $props();

  const uid = $props.id();
  const listId = `tf-bform-choice-${uid}-opts`;
  const optionId = (index: number) => `${listId}-${index}`;

  let inputEl = $state<HTMLInputElement | null>(null);
  let open = $state(false);
  /** Text currently in the box while open; ignored while closed so resets and reads reflect `value` directly. */
  let text = $state("");
  /** Whether the reader has typed since the list opened: until then every option is listed. */
  let typed = $state(false);
  /** The highlighted option's value, preserved across watch reads that hand fresh option arrays. */
  let activeValue = $state<string | null>(null);
  /** Fallback index when `activeValue` is no longer in `shown`. */
  let activeFallback = $state(0);

  let pointerDown = false;
  let selectOnMouseUp = false;

  const pickedLabel = $derived(choiceLabel(options, value));
  const shown = $derived(filterChoiceOptions(options, text, typed));
  const activeIndex = $derived(resolveActiveIndex(shown, activeValue, activeFallback));
  const marking = $derived(typed ? text : "");

  const win = new Windowed({
    count: () => shown.length,
    key: (i) => shown[i]!.value,
    estimate: 28,
    scrolls: true,
  });

  // Close if the field turns read-only or saving starts while the list is open.
  $effect(() => {
    if (disabled && open) close();
  });

  function setActive(index: number): void {
    activeFallback = Math.max(index, 0);
    activeValue = index >= 0 ? (shown[index]?.value ?? null) : null;
  }

  function revealActive(): void {
    const at = activeIndex;
    if (at < 0) return;
    win.reveal(at);
    flushSync();
    document.getElementById(optionId(at))?.scrollIntoView?.({ block: "nearest" });
  }

  function openList(): void {
    if (disabled) return;
    text = pickedLabel;
    typed = false;
    const current = options.findIndex((option) => option.value === value);
    const start = current >= 0 ? current : 0;
    activeFallback = start;
    activeValue = options[start]?.value ?? null;
    open = true;
    flushSync();
    revealActive();
  }

  function close(): void {
    open = false;
    typed = false;
  }

  function pick(option: ChoiceOption): void {
    close();
    if (option.value !== value) onpick(option.value);
  }

  function onFocus(): void {
    if (disabled) return;
    if (!open) openList();
    selectOnMouseUp = pointerDown;
    inputEl?.select?.();
  }

  function onMouseDown(): void {
    pointerDown = true;
  }

  function onMouseUp(event: MouseEvent): void {
    pointerDown = false;
    if (selectOnMouseUp) {
      selectOnMouseUp = false;
      event.preventDefault();
    }
  }

  function onClick(): void {
    if (disabled || open) return;
    openList();
    inputEl?.select?.();
  }

  function onInput(event: Event & { currentTarget: HTMLInputElement }): void {
    if (disabled) return;
    const next = event.currentTarget.value;
    text = next;
    typed = true;
    open = true;
    const matches = filterChoiceOptions(options, next, true);
    activeFallback = 0;
    activeValue = matches[0]?.value ?? null;
  }

  function onBlur(): void {
    pointerDown = false;
    selectOnMouseUp = false;
    if (!open) return;
    const matched = exactChoiceOnBlur(options, text, typed);
    close();
    if (matched !== null && matched.value !== value) onpick(matched.value);
  }

  function move(delta: 1 | -1): void {
    if (!open) {
      openList();
      return;
    }
    const next = stepActiveIndex(shown, activeIndex, delta);
    if (next < 0) return;
    setActive(next);
    revealActive();
  }

  function onKeyDown(event: KeyboardEvent): void {
    if (disabled) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      move(1);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      move(-1);
    } else if (event.key === "Enter" && open) {
      event.preventDefault();
      const chosen = activeIndex >= 0 ? shown[activeIndex] : undefined;
      if (chosen !== undefined) pick(chosen);
    } else if (event.key === "Escape" && open) {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  }

  function place(node: HTMLElement) {
    return untrack(() => {
      const unhost = inFloatHost(node);
      const spot = () => {
        if (inputEl === null) return;
        const rect = inputEl.getBoundingClientRect();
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
      const sized = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(spot);
      sized?.observe(node);
      window.addEventListener("resize", spot);
      window.addEventListener("scroll", scrolled, true);
      return () => {
        unhost();
        sized?.disconnect();
        window.removeEventListener("resize", spot);
        window.removeEventListener("scroll", scrolled, true);
      };
    });
  }
</script>

<span class="tf-bform-choice">
  <input
    bind:this={inputEl}
    {id}
    type="text"
    role="combobox"
    autocomplete="off"
    spellcheck="false"
    readonly={disabled}
    aria-autocomplete="list"
    aria-expanded={open ? "true" : "false"}
    aria-controls={listId}
    aria-activedescendant={open && activeIndex >= 0 ? optionId(activeIndex) : undefined}
    value={open ? text : pickedLabel}
    onmousedown={onMouseDown}
    onmouseup={onMouseUp}
    onfocus={onFocus}
    onclick={onClick}
    oninput={onInput}
    onblur={onBlur}
    onkeydown={onKeyDown}
  />
  <svg class="tf-caret" width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"
    ><path d="M4 6l4 4 4-4" /></svg
  >
  {#if open}
    <div class="tf-bform-choice-opts" id={listId} role="listbox" aria-label={label} {@attach place} {@attach win.list}>
      {#if win.before > 0}<div class="tf-wgap" aria-hidden="true" {@attach win.room("before")}></div>{/if}
      {#each win.slice(shown) as option, i (option.value)}
        {@const at = win.start + i}
        <div
          id={optionId(at)}
          role="option"
          tabindex="-1"
          class="tf-bform-choice-opt"
          class:tf-act={at === activeIndex}
          aria-selected={option.value === value}
          {@attach win.row(option.value)}
          onpointermove={() => setActive(at)}
          onmousedown={(event) => {
            event.preventDefault();
            pick(option);
          }}
        >
          <span class="tf-bform-choice-lbl"><Marked text={option.label} typed={marking} /></span>
        </div>
      {/each}
      {#if win.after > 0}<div class="tf-wgap" aria-hidden="true" {@attach win.room("after")}></div>{/if}
      {#if shown.length === 0}
        <p class="tf-bform-choice-none">No match for {text.trim()}.</p>
      {/if}
    </div>
  {/if}
</span>
