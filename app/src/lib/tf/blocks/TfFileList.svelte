<!--
  **A file list** (spec #2838, #2842; CONTEXT.md *file list*): the loose files a view names, in the adapter's order,
  each with the line under its name, and beside the picked one the Code page's viewer on it (`TfLooseDraw`).

  - **The pick is in the address**: the view-state key the block names holds the picked file's key, so a link, a chip
    and Back open one file. A row is a link to that address. With no pick the first file is picked, and that pick is
    not written to the address. A pick the list does not hold is said in the viewer's place.
  - **Read on the press.** The viewer reads the picked file's bytes when it opens and never again while it stays: a
    watch read lands the list over it, its rows keyed by their files, and asks the viewer nothing.
  - **The page's keys** (#2846): `[` and `]` move the pick to the file before and after and write it to the address,
    stopping at the ends. Where `J` or `K` brought the reader here and the address picks nothing, the list shows the last
    file whose path is the one picked on the address left, else its first, and writes nothing until the reader moves it.
  - **Short** (#2847), where the block names the view state its rows open (*Overview*'s list): no viewer and no pick,
    and a row opens that view state with the pick set to its file, the tab that draws the list whole.
  - **Written again** (story 5, #2869): a row whose file follows another of the list says so after its line, from
    `follows` alone: it is the one that offers *Compare with before*.
  - **Cut** (#2869): a list the source cut at a limit says under its rows that these are the first of how many, as a
    timeline does. A short one's line links the view state its rows open, which holds the whole list (#2892). One whose
    files come from a part of a longer whole, such as a trace, says there which entries they come from (#2861).
  - **Its keys said** (#2892): the list with its viewer ends in `[` `]` *file* where it has two, and `J` `K` *row* where they step.
  - On an item's detail, which has no view state and no page to read from, the list is drawn without a viewer.
  - With no viewer, short or on a detail, the list is one column as wide as the block it stands in (#3008).
-->
<script module lang="ts">
  import type { FileListEntry, LooseFile } from "../../ipc/entity";

  /** The file of `files` that `file` follows (#2848), where the list holds it; `null` where it follows none of them. */
  export function followed(files: readonly FileListEntry[], file: LooseFile): LooseFile | null {
    const follows = file.follows;
    return follows === undefined ? null : (files.find((entry) => entry.file.key === follows)?.file ?? null);
  }

  /**
   * `file`'s place from 1 among `files`, its view's, at its path (#2891): *Download* keeps the first one's name bare and
   * counts a later one's, `<stem>-2<ending>`. `follows` says nothing here: a step's own variable may share a path with
   * another's and be no rewrite of it.
   */
  export function placeAtPath(files: readonly FileListEntry[], file: LooseFile): number {
    const same = files.filter((entry) => entry.file.path === file.path);
    return Math.max(0, same.findIndex((entry) => entry.file.key === file.key)) + 1;
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";

  import type { ViewWindow } from "../../ipc/entity";
  import { sized } from "../../render/pipeline";
  import { thousands } from "../counted";
  import TfLooseDraw, { type LooseReads } from "../render/TfLooseDraw.svelte";
  import { zen } from "../zen.svelte";
  import type { FilesHost, ViewStateHost } from "./TfBlocks.svelte";
  import { windowWords } from "./values-by-step";

  let {
    files,
    pick,
    place,
    reads,
    keys = null,
    opens = null,
    total = null,
    part = null,
    panelled = false,
  }: {
    files: FileListEntry[];
    /** The view-state key that holds the picked file's key. */
    pick: string;
    /** The address's view state; `null` on a detail. */
    place: ViewStateHost | null;
    /** How the viewer reads a file; `null` where nothing is read (a detail). */
    reads: LooseReads | null;
    /** The page's keys (#2846); `null` where none reach the list. */
    keys?: FilesHost | null;
    /** The view state a row of a short list opens (#2847); `null` for the list with its viewer. */
    opens?: Record<string, string[]> | null;
    /** How many files the source holds where it cut the list at a limit (#2869); `null` for a list that is all of them. */
    total?: number | null;
    /** The entries of a longer whole the files come from (#2861); `null` for a list drawn from the whole. */
    part?: ViewWindow | null;
    /**
     * In a panel (#2972): a line a file, its name as the chip *Variables* draws a held file by, then its words and size,
     * quiet. The panel's foot says how many it shows, so the list says nothing under its files.
     */
    panelled?: boolean;
  } = $props();

  /** The key the address picks, if it picks one. */
  const named = $derived(place?.values(pick)[0] ?? null);
  /** The path `J` or `K` carried here (#2846), while the address picks nothing. */
  const carried = $derived(named === null ? (keys?.carried() ?? null) : null);
  /**
   * The file drawn: the one the address picks, else the last with the carried path, else the first; `null` for a pick
   * the list does not hold.
   */
  const shown = $derived(
    named !== null
      ? (files.find((entry) => entry.file.key === named) ?? null)
      : ((carried === null ? undefined : files.filter((entry) => entry.file.path === carried).at(-1)) ?? files[0] ?? null),
  );
  /** The loose file the shown one follows, where the list holds it (#2848): what *Compare with before* compares it with. */
  const before = $derived(shown === null ? null : followed(files, shown.file));
  const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);
  /** The shown file's place among the view's files at its path (#2891), which *Download* names it by. */
  const version = $derived(shown === null ? 1 : placeAtPath(keys?.named() ?? files, shown.file));
  /** Whether `entry` follows a file of this list (story 5, #2869): a version written again, which its row says. */
  const again = (entry: FileListEntry) => followed(files, entry.file) !== null;
  // Zen works on the viewer as on a file (#2842): the page is Zen's while the viewer stands.
  $effect(() => {
    if (reads === null) return;
    return untrack(() => zen.viewer());
  });
  /**
   * The keys `[` and `]` wrote to the address that it does not name yet, oldest first (#2846): a press moves on from the
   * last of them, so presses faster than the address lands each move one file.
   */
  let going: string[] = [];
  // The address landed: the keys up to the one it names are done, and one it names that no press wrote ends them all.
  $effect(() => {
    const now = named;
    untrack(() => {
      const at = now === null ? -1 : going.indexOf(now);
      going = at < 0 ? [] : going.slice(at + 1);
    });
  });
  // `[` and `]` reach the list while it draws its viewer (#2846): the page's keys, never the adapter's.
  $effect(() => {
    if (reads === null || keys === null || place === null) return;
    const [host, at] = [keys, place];
    return untrack(() =>
      host.join({
        path: () => shown?.file.path ?? null,
        step: (by) => {
          const last = going.at(-1);
          const from = last === undefined ? (shown === null ? -1 : files.indexOf(shown)) : files.findIndex((entry) => entry.file.key === last);
          const next = from < 0 ? undefined : files[from + by];
          if (next === undefined) return false;
          going.push(next.file.key);
          at.go(pick, [next.file.key]);
          return true;
        },
      }),
    );
  });
</script>

<div class={["tf-filelist", { "tf-filelist-panelled": panelled, "tf-filelist-alone": reads === null }]}>
  <nav class="tf-filelist-files" aria-label="Files">
    {#each files as entry (entry.file.key)}
      {@const current = opens === null && entry === shown}
      {#if place !== null}
        <a class="tf-filelist-file" href={opens === null ? place.href(pick, [entry.file.key]) : place.hrefAt({ ...opens, [pick]: [entry.file.key] })} aria-current={current ? "true" : undefined}>{@render row(entry)}</a>
      {:else}
        <span class="tf-filelist-file">{@render row(entry)}</span>
      {/if}
    {:else}
      <p class="tf-dim tf-filelist-none">No files.</p>
    {/each}
    {#if !panelled && ((total !== null && total > files.length) || part !== null)}
      <p class="tf-dim tf-filelist-cut">
        {#if total !== null && total > files.length}Showing the first {thousands(files.length)} of {thousands(total)} files.{#if opens !== null && place !== null}{" "}<a href={place.hrefAt(opens)}>All files</a>{/if}{/if}
        {#if part !== null}From {windowWords(part)}.{/if}
      </p>
    {/if}
    {#if reads !== null && keys !== null && (files.length > 1 || keys.walks())}
      <p class="tf-filelist-keys">
        {#if files.length > 1}<span title="The file before and the file after"><kbd>[</kbd><kbd>]</kbd> file</span>{/if}
        {#if keys.walks()}<span title="The next and the previous row of the table this was opened from"><kbd>J</kbd><kbd>K</kbd> row</span>{/if}
      </p>
    {/if}
  </nav>
  {#if reads !== null}
    <div class="tf-filelist-view">
      {#if shown !== null}
        <TfLooseDraw file={shown.file} {before} {version} {reads} />
      {:else if named !== null}
        <p class="tf-banner tf-info" role="status">This list holds no file “{named}”.</p>
      {/if}
    </div>
  {/if}
</div>

{#snippet row(entry: FileListEntry)}
  {@const said = [...(entry.line === undefined ? [] : [entry.line]), ...(again(entry) ? ["written again"] : [])].join(" · ")}
  <span class="tf-filelist-name">{#if panelled}<span class="tf-chip tf-info tf-filelist-chip">{nameOf(entry.file.path)}</span>{:else}<b class="tf-mono">{nameOf(entry.file.path)}</b>{/if}{#if said !== ""}<span class="tf-dim">{said}</span>{/if}</span>
  {#if entry.file.size !== undefined}<span class="tf-filelist-size tf-dim">{sized(entry.file.size)}</span>{/if}
{/snippet}
