<!--
  **A file list** (spec #2838, #2842; CONTEXT.md *file list*): the loose files a view names, in the adapter's order,
  each with the line under its name, and beside the picked one the Code page's viewer on it (`TfLooseDraw`).

  - **The pick is in the address**: the view-state key the block names holds the picked file's key, so a link, a chip
    and Back open one file. A row is a link to that address. With no pick the first file is picked, and that pick is
    not written to the address. A pick the list does not hold is said in the viewer's place.
  - **Read on the press.** The viewer reads the picked file's bytes when it opens and never again while it stays: a
    watch read lands the list over it, its rows keyed by their files, and asks the viewer nothing.
  - On an item's detail, which has no view state and no page to read from, the list is drawn without a viewer.
-->
<script lang="ts">
  import { untrack } from "svelte";

  import type { FileListEntry } from "../../ipc/entity";
  import { sized } from "../../render/pipeline";
  import TfLooseDraw, { type LooseReads } from "../render/TfLooseDraw.svelte";
  import { zen } from "../zen.svelte";
  import type { ViewStateHost } from "./TfBlocks.svelte";

  let {
    files,
    pick,
    place,
    reads,
  }: {
    files: FileListEntry[];
    /** The view-state key that holds the picked file's key. */
    pick: string;
    /** The address's view state; `null` on a detail. */
    place: ViewStateHost | null;
    /** How the viewer reads a file; `null` where nothing is read (a detail). */
    reads: LooseReads | null;
  } = $props();

  /** The key the address picks, if it picks one. */
  const named = $derived(place?.values(pick)[0] ?? null);
  /** The file drawn: the one the address picks, else the first; `null` for a pick the list does not hold. */
  const shown = $derived(named === null ? (files[0] ?? null) : (files.find((entry) => entry.file.key === named) ?? null));
  /** The loose file the shown one follows, where the list holds it (#2848): what *Compare with before* compares it with. */
  const before = $derived.by(() => {
    const follows = shown?.file.follows;
    return follows === undefined ? null : (files.find((entry) => entry.file.key === follows)?.file ?? null);
  });
  const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);
  // Zen works on the viewer as on a file (#2842): the page is Zen's while the viewer stands.
  $effect(() => {
    if (reads === null) return;
    return untrack(() => zen.viewer());
  });
</script>

<div class="tf-flist">
  <nav class="tf-flist-files" aria-label="Files">
    {#each files as entry (entry.file.key)}
      {@const current = entry === shown}
      {#if place !== null}
        <a class="tf-flist-file" href={place.href(pick, [entry.file.key])} aria-current={current ? "true" : undefined}>{@render row(entry)}</a>
      {:else}
        <span class="tf-flist-file">{@render row(entry)}</span>
      {/if}
    {:else}
      <p class="tf-dim tf-flist-none">No files.</p>
    {/each}
  </nav>
  {#if reads !== null}
    <div class="tf-flist-view">
      {#if shown !== null}
        <TfLooseDraw file={shown.file} {before} {reads} />
      {:else if named !== null}
        <p class="tf-banner tf-info" role="status">This list holds no file “{named}”.</p>
      {/if}
    </div>
  {/if}
</div>

{#snippet row(entry: FileListEntry)}
  <span class="tf-flist-name"><b class="tf-mono">{nameOf(entry.file.path)}</b>{#if entry.line !== undefined}<span class="tf-dim">{entry.line}</span>{/if}</span>
  {#if entry.file.size !== undefined}<span class="tf-flist-size tf-dim">{sized(entry.file.size)}</span>{/if}
{/snippet}
