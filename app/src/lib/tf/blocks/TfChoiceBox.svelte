<!--
  A form block's searchable `choice` field (#3018): drawn in place of a plain `<select>` once a field has
  `CHOICE_SEARCH_FROM` or more options. Focusing opens `TfChoiceList` in the float host (`inFloatHost`, `placeFloat`);
  typing narrows options anywhere in their label, keeping the adapter's order and marking matched words (`Marked`).
  Arrow keys move, `Enter` or a click takes an option, `Esc` puts back what was picked, and leaving with non-option text
  leaves the value unchanged. While open, a watch read that lands new option arrays changes neither what was typed nor
  the list's place.
-->
<script lang="ts">
  import { flushSync } from "svelte";

  import type { ChoiceOption } from "../../ipc/entity";
  import TfChoiceList from "./TfChoiceList.svelte";
  import {
    choiceLabel,
    exactChoiceOnBlur,
    filterChoiceOptions,
    resolveActiveIndex,
    stepActiveIndex,
    type ActiveChoice,
  } from "./choice-box";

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
  let listRef = $state<ReturnType<typeof TfChoiceList> | null>(null);
  let open = $state(false);
  /** Text currently in the box while open; ignored while closed so resets and reads reflect `value` directly. */
  let text = $state("");
  /** Whether the reader has typed since the list opened: until then every option is listed. */
  let typed = $state(false);
  /** Highlighted option by value + fallback index, preserved across watch reads that hand fresh option arrays. */
  let active = $state<ActiveChoice>({ value: null, fallback: 0 });

  let pointerDown = false;
  let selectOnMouseUp = false;

  const pickedLabel = $derived(choiceLabel(options, value));
  const shown = $derived(filterChoiceOptions(options, text, typed));
  const activeIndex = $derived(resolveActiveIndex(shown, active));
  const marking = $derived(typed ? text : "");

  // Close if the field turns read-only or saving starts while the list is open.
  $effect(() => {
    if (disabled && open) close();
  });

  function setActive(index: number): void {
    active = { value: index >= 0 ? (shown[index]?.value ?? null) : null, fallback: Math.max(index, 0) };
  }

  function openList(): void {
    if (disabled) return;
    text = pickedLabel;
    typed = false;
    const current = options.findIndex((option) => option.value === value);
    const start = current >= 0 ? current : 0;
    active = { value: options[start]?.value ?? null, fallback: start };
    open = true;
    flushSync();
    listRef?.reveal(activeIndex);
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
    text = event.currentTarget.value;
    typed = true;
    open = true;
    active = { value: shown[0]?.value ?? null, fallback: 0 };
    flushSync();
    listRef?.reveal(activeIndex, true);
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
    listRef?.reveal(next);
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
    <TfChoiceList
      bind:this={listRef}
      {listId}
      {label}
      anchor={inputEl}
      {shown}
      selectedValue={value}
      {activeIndex}
      {marking}
      query={text.trim()}
      onhover={setActive}
      onpick={pick}
      onclose={close}
    />
  {/if}
</span>
