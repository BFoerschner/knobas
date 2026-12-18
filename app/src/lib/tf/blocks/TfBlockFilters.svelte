<!--
  An adapter page's filters (spec #2719, #2734): pills with counts, a search field, a choice of range and a note, each
  bound to a key of the address's view state. The page's filter bar, as every list's is (`filter.css`).

  Every press changes the address with that key changed, and the page reads it again, so the adapter answers the
  narrowed table and Back, a reload and a copied address bring the screen back. A pill adds its value to its key's or
  takes it away, so several can be on. The search sets its key after a short pause or on `Enter`; the words typed in one
  go are one step back, not one a letter. `/` outside a field goes to the search. `Enter` in it asks the table to open
  the one row that matches, or to pick the first of several, once the answer for those words is drawn (`entered`).

  A search may offer the field it reads (#2824, interface 1.12.0): a choice drawn inside the search's box, before the
  glass, bound to its own key. A choice changes the address and the page reads it again; the words typed stay. Being a
  native select, it keeps its longest option's width, so a choice moves nothing beside it.

  Beside a list narrowed as the reader types (#2974, a table column marked `searched`), the box narrows the rows the
  table holds on each letter, with no read (`ListWords`): the address still takes the words after the pause or on
  `Enter`, and the page reads nothing for them. `Enter` opens the one match or picks the first once the ranking has
  answered. The field's choice is not in the box then: the table's foot draws it beside the way to the server's own
  search (`search.ask`).

  On a page whose items can be read (#3020, ADR-0073) the bar ends in *Mark all as read*, Builds' control, over the scope
  the page stands on. Before it stands the *New* pill while the list is narrowed to its unread items, with how many
  they are; a press takes it off. Its room is kept while it is off, so neither moves anything.
-->
<script module lang="ts">
  /** How long the search waits after the last key before it changes the address. */
  export const SEARCH_PAUSE_MS = 350;
</script>

<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";

  import type { FilterPill, ViewBlock } from "../../ipc/entity";
  import { inTextField } from "../../shell/keys";
  import { thousands } from "../counted";
  import { toneClass } from "../tone";
  import { filterKeys } from "../filter-keys";
  import { pageVisible } from "../kept-pages.svelte";
  import { layers } from "../layers.svelte";
  import type { ReadsHost, ViewStateHost } from "./TfBlocks.svelte";
  import type { ListWords } from "./list-words.svelte";

  let { block, place, words, marks }: { block: Extract<ViewBlock, { type: "filters" }>; place: ViewStateHost; words?: ListWords | undefined; marks?: ReadsHost | undefined } = $props();

  /** The pills by key, in the order the adapter gave them: one group a key. */
  const groups = $derived.by(() => {
    const out: { key: string; pills: FilterPill[] }[] = [];
    for (const pill of block.pills) {
      const group = out.find((one) => one.key === pill.key);
      if (group === undefined) out.push({ key: pill.key, pills: [pill] });
      else if (!group.pills.some((one) => one.value === pill.value)) group.pills.push(pill);
    }
    return out;
  });

  function toggle(pill: FilterPill) {
    const now = place.values(pill.key);
    place.go(pill.key, now.includes(pill.value) ? now.filter((value) => value !== pill.value) : [...now, pill.value]);
  }

  // ---- the search ----
  const search = $derived(block.search);
  /** The words the address holds. */
  const asked = $derived(search === null ? "" : (place.values(search.key)[0] ?? ""));
  let text = $state(untrack(() => asked));
  let field = $state<HTMLInputElement | null>(null);
  /** The words this field last put in the address: their arrival changes nothing typed since. */
  let sent: string | null = null;
  // The field follows the address when another hand changes it: Back, a reload, a count's press.
  $effect(() => {
    const now = asked;
    untrack(() => {
      if (now !== sent) text = now;
      sent = null;
    });
  });
  /** Whether the box narrows the list the view holds as the reader types (#2974): its search is the one the list is ranked by. */
  const local = $derived(search !== null && words !== undefined && words.narrows() && words.search()?.key === search.key);
  // Each letter narrows the list at once.
  $effect(() => {
    const now = text;
    if (local) untrack(() => (words!.typed = now));
  });
  let pause: ReturnType<typeof setTimeout> | null = null;
  /** Words typed in one go are one step back: the first change of a burst is a new entry, the rest replace it. */
  let burst = false;

  function hold() {
    if (pause !== null) clearTimeout(pause);
    pause = null;
  }

  function send(enter: boolean) {
    hold();
    if (search === null) return;
    const said = text.trim();
    const values = said === "" ? [] : [said];
    if (said !== asked) sent = said;
    if (enter && local) {
      // Nothing is read for the words: the table acts once its ranking has answered.
      if (said !== asked) place.go(search.key, values, burst);
      words?.enter();
    } else if (enter) place.enter(search.key, values, burst);
    else if (said !== asked) place.go(search.key, values, burst);
    if (said !== asked) burst = true;
  }

  function typed(event: Event) {
    text = (event.currentTarget as HTMLInputElement).value;
    hold();
    pause = setTimeout(() => send(false), SEARCH_PAUSE_MS);
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key !== "Enter" || event.isComposing || event.metaKey || event.ctrlKey || event.altKey) return;
    event.preventDefault();
    send(true);
  }

  // ---- the search's field (#2824) ----
  const choice = $derived(search?.field ?? null);
  const chosen = $derived(choice === null ? "" : (place.values(choice.key)[0] ?? ""));

  // ---- the range ----
  const range = $derived(block.range);
  const ranged = $derived(range === null ? "" : (place.values(range.key)[0] ?? ""));

  // `/` outside a field goes to the search, ahead of the shell's own `/` (the launcher), on the page that is shown.
  const shown = pageVisible();
  onMount(() => {
    const onkey = (event: KeyboardEvent) => {
      if (event.key !== "/" || event.metaKey || event.ctrlKey || event.altKey || event.defaultPrevented) return;
      if (field === null || !field.isConnected || !shown()) return;
      if (layers.open.some((layer) => layer.kind === "dialog")) return;
      const at = document.activeElement;
      if (at instanceof HTMLElement && (inTextField(at) || at.closest(".tf-dialog, select, [role='menu']") !== null)) return;
      event.preventDefault();
      field.focus();
      field.select();
    };
    window.addEventListener("keydown", onkey, true);
    return () => window.removeEventListener("keydown", onkey, true);
  });
  onDestroy(hold);
</script>

<div class="tf-fbar tf-vf">
  <!-- The glass and the field, alone in the search's box or after its choice of field. -->
  {#snippet query(label: string)}
    <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"
      ><circle cx="7" cy="7" r="5" /><path d="M11 11l3.5 3.5" /></svg
    >
    <input
      bind:this={field}
      {@attach filterKeys()}
      value={text}
      oninput={typed}
      {onkeydown}
      onblur={() => (burst = false)}
      placeholder={label}
      aria-label={label}
      autocomplete="off"
      spellcheck="false"
    />
  {/snippet}
  {#if search !== null && choice !== null && !local}
    <div class="tf-fsearch tf-fsearch-in" class:tf-has={text !== ""}>
      <select
        class="tf-ffield"
        aria-label={choice.label}
        class:tf-set={chosen !== ""}
        value={chosen}
        onchange={(event) => place.go(choice.key, event.currentTarget.value === "" ? [] : [event.currentTarget.value])}
      >
        {#each choice.options as option (option.value ?? "")}
          <option value={option.value ?? ""}>{option.label}</option>
        {/each}
      </select>
      <label class="tf-fsearch-q">{@render query(search.label)}</label>
    </div>
  {:else if search !== null}
    <label class="tf-fsearch" class:tf-has={text !== ""}>{@render query(search.label)}</label>
  {/if}
  {#each groups as group (group.key)}
    {@const on = place.values(group.key)}
    <div class="tf-fchips" role="group" aria-label="Show only">
      {#each group.pills as pill (pill.value)}
        <button type="button" aria-pressed={on.includes(pill.value)} onclick={() => toggle(pill)}
          >{pill.label}{#if pill.count !== null}{" "}<span class="tf-vf-n {toneClass(pill)}"
              >{thousands(pill.count)}</span
            >{/if}</button
        >
      {/each}
    </div>
  {/each}
  {#if range !== null || block.note !== null || marks !== undefined}
    <div class="tf-ftail">
      {#if range !== null}
        <label class="tf-fsel">
          {range.label}
          <select
            aria-label={range.label}
            class:tf-set={ranged !== ""}
            value={ranged}
            onchange={(event) => place.go(range.key, event.currentTarget.value === "" ? [] : [event.currentTarget.value])}
          >
            {#each range.options as option (option.value ?? "")}
              <option value={option.value ?? ""}>{option.label}</option>
            {/each}
          </select>
        </label>
      {/if}
      {#if block.note !== null}<span class="tf-vf-note">{block.note}</span>{/if}
      {#if marks !== undefined}
        {@const fresh = marks.fresh()}
        {@const all = marks.all()}
        <div class="tf-fchips tf-vf-new" class:tf-unseen={fresh === null} role="group" aria-label="Show only" aria-hidden={fresh === null ? "true" : undefined}>
          <button type="button" aria-pressed="true" tabindex={fresh === null ? -1 : undefined} title="Show every item, read ones too" onclick={() => marks.whole()}
            >New {" "}<span class="tf-vf-n {fresh === null ? '' : toneClass(fresh)}">{fresh === null || fresh.count === 0 ? "" : fresh.count > 999 ? "999+" : fresh.count}</span></button
          >
        </div>
        <button
          type="button"
          class="tf-iconbtn tf-sm tf-readall"
          aria-label="Mark all as read"
          aria-disabled={all.mark === null ? "true" : undefined}
          title={all.said}
          onclick={() => all.mark?.()}
          ><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
            ><path d="M1.5 8.5l3 3 6-7M7.5 11.5l1 0.5 6-7.5" /></svg
          ></button
        >
      {/if}
    </div>
  {/if}
</div>
