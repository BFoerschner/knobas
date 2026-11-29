<!--
  Where a saved view comes from (#879, R-3.22, R-3.23), under the board head,
  in prototype-6's words (`vwSrcLine`): board or filter, its type, the active
  sprint and its end, its query and a Kanban board's sub-filter (each only when it has one), when the
  last sync read it, and *Open in ⟨source⟩*, naming the source the view comes from as Settings › Sources names it
  (the build-header pass, 2026-11-20: two Jira sources are not both "Jira"), else its ticket system (`system`,
  #2032). Then, per project the source does not
  sync that holds tickets on it, a warn line with *Sync <project> too*, which
  opens the source's page with the project added, unsaved.
-->
<script lang="ts">
  import type { SavedViewSource } from "../../ipc/search";
  import { ago } from "../../shell/time";
  import { sourceRoles } from "../roles.svelte";
  import { sourceHash } from "../settings/settings";
  import { savedViewKindWords, savedViewQueries, sprintEnds } from "./views";

  let {
    savedViewSource,
    name,
    sourceId,
    openExternal,
  }: {
    savedViewSource: SavedViewSource;
    /** The view's name, which is the board's or the filter's. */
    name: string;
    /** The source the view comes from. */
    sourceId: string;
    openExternal: (url: string) => Promise<void>;
  } = $props();

  /**
   * *Sync WEB too*: the source's page with the project added, unsaved, to the
   * config list its adapter declares as the projects it syncs (#2686).
   */
  function syncToo(field: string, project: string) {
    location.hash = sourceHash(sourceId, { field, value: project });
  }

  /** Who *Open in* names: the view's source by its display name, else its ticket system. */
  const where = $derived(sourceRoles.displayName(sourceId) ?? savedViewSource.system);

  /** What the view's query and sub-query say, each only when its record carries one (#2050). */
  const queries = $derived(savedViewQueries(savedViewSource));

  function open(event: MouseEvent) {
    event.preventDefault();
    if (savedViewSource.web_url) void openExternal(savedViewSource.web_url).catch(() => {});
  }
</script>

<p class="tf-vw-srcline">
  {savedViewSource.system} decides which tickets, from the {savedViewKindWords(savedViewSource)} <b>{name}</b>{#if savedViewSource.sprint}, active sprint {savedViewSource.sprint
      .name}{#if savedViewSource.sprint.end_date}{" "}(ends {sprintEnds(savedViewSource.sprint.end_date)}){/if}{/if}{#each queries as query, n (n)}{n === 0
      ? ": "
      : " and "}<code>{query}</code>{/each}. Read again at every sync, last
  {ago(savedViewSource.last_read)}.
  {#if savedViewSource.web_url}<a href={savedViewSource.web_url} onclick={open}>Open in {where}</a>{/if}
</p>
{#if savedViewSource.projects_key}
  {@const field = savedViewSource.projects_key}
  {#each savedViewSource.unsynced as { project, count } (project)}
    <p class="tf-vw-srcline tf-vw-warn">
      {count}
      {count === 1 ? "ticket on it is" : "tickets on it are"} in {project}, which the {savedViewSource.system} source does not sync, so
      {count === 1 ? "it is" : "they are"} missing here.
      <button type="button" class="tf-btn tf-sm" onclick={() => syncToo(field, project)}>Sync {project} too</button>
    </p>
  {/each}
{/if}
