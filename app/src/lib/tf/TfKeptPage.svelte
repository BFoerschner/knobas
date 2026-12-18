<!--
  One page the page host (`TfPage.svelte`) draws, shown or kept hidden by
  keep-alive (#2247, `page-entry.ts`).

  It hands the page the shell's context with the page's own address, its
  `visible` flag and its *This job* (the chosen job, or the ticket a card's
  sections row narrowed the page's section to, #2401), so a hidden page keeps the props of the address it was left
  at, and tells the components inside it through `pageVisible()`. It draws the
  role frame (#2106) for a page that names a `role`: *Sync now* into its header
  as `sync`, and `syncRevision`, which moves when its *Sync now* ends and when
  a run of a source filling its role ends with something new, whoever started
  it. While the page is hidden it holds, so a page shown again re-reads only
  when such a run ended meanwhile: a return to what nothing changed reads
  nothing (Björn, 2026-11-10, on Code at his size). It
  keeps the page's scroll across a hide (`keepScroll`, #2248), for as long as it shows the address it was left at.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import { providePageVisible } from "./kept-pages.svelte";
  import { providePageName } from "./page-name.svelte";
  import { keepScroll } from "./while-shown.svelte";
  import type { RoleFrameProps, TfPageContext, TfPageEntry } from "./page-entry";
  import { sectionOf, type TfRoute } from "./route";
  import { scopedTicket } from "./job/scoped.svelte";
  import TfCrumbs, { shellCrumbs } from "./TfCrumbs.svelte";
  import TfSyncNow from "./TfSyncNow.svelte";

  let {
    entry,
    route,
    visible,
    ctx,
  }: {
    /** The page; fixed for this instance, since the host keys it with the entry. */
    entry: TfPageEntry;
    /** The address the page is at, or was left at while hidden. */
    route: TfRoute;
    visible: boolean;
    ctx: Omit<TfPageContext, "route" | "visible">;
  } = $props();

  providePageVisible(() => visible);
  // The name the page gives itself, which the shell stamps on the entry opened from it (spec #2227).
  providePageName(() => visible);
  // The shell's one scroller is every page's: each page shows again where it was left (#2248).
  let wrapper = $state<HTMLElement>();
  keepScroll(() => wrapper, () => visible, () => JSON.stringify(route));

  /**
   * The page's *This job*: the ticket a card's sections row narrowed this
   * page's section to (#2401, `job/scoped.svelte.ts`), else the chosen job
   * the shell hands every page. Per page, so a hidden page of another
   * section keeps the chosen job and reads nothing again.
   */
  const held = $derived(scopedTicket.viewJob(sectionOf(route)));
  const pageCtx = $derived<TfPageContext>(
    held === null ? { ...ctx, route, visible } : { ...ctx, route, visible, job: held.key, jobAt: held.entityId },
  );

  /**
   * The page's props, each its own signal (#1987). A spread of `entry.props(ctx)`
   * is one object, new on every change to `ctx`, and every prop read hangs on
   * it: a tab switch would re-run a page's read keyed on a prop that stayed,
   * as the job's `segment`. Here a prop tells its readers only when its own
   * value changed (`===`: an array such as `rest`, new per route, still tells
   * them). The keys are read once; `props` returns a fixed set.
   */
  function propSignals(read: () => Record<string, unknown>): Record<string, unknown> {
    const out: Record<string, unknown> = {};
    for (const key of Object.keys(untrack(read))) {
      const value = $derived(read()[key]);
      Object.defineProperty(out, key, { get: () => value, enumerable: true });
    }
    return out;
  }
  const page = untrack(() => entry);
  const pageProps = propSignals(() => page.props(pageCtx));

  /** The role this page is a view of, and its *Sync now* (#2106). */
  const roleSync = $derived(page.role === undefined ? null : ctx.roleSyncs.of(page.role));
  /**
   * When a role view reads again: each *Sync now* that ended, and each run of the role's sources that ended with
   * something new, whoever started it (the third smoothness pass of PR #2479: a scheduled sync that brought a ticket made
   * elsewhere onto the board reads it again, without leaving it). A hidden page holds the count it was hidden at, so it
   * reads nothing while hidden, once on its return if either moved, and nothing on a return to what no run changed
   * (Björn, 2026-11-10). A number, so it tells the page only when it moves.
   */
  const runsNow = () => (roleSync === null ? 0 : roleSync.revision + roleSync.ran);
  // A page mounted hidden (held ahead of its press, `ahead.ts`) holds the count it was mounted at: it read then.
  let atHide = untrack(runsNow);
  const revision = $derived.by(() => {
    const now = runsNow();
    if (visible) atHide = now;
    return atHide;
  });
  /**
   * The person's own *Sync now* alone (`syncAsked`, the ux30 end gate), held while hidden the same way: a page shown
   * again after one ended meanwhile sorts again on its return.
   */
  const askedNow = () => (roleSync === null ? 0 : roleSync.revision);
  let askedAtHide = untrack(askedNow);
  const asked = $derived.by(() => {
    const now = askedNow();
    if (visible) askedAtHide = now;
    return askedAtHide;
  });
  /**
   * What the frame hands a role view beside its own props: nothing for any other page. One object whose getters read
   * {@link revision}, never one rebuilt per change: a spread of a new object tells every prop it holds, and `ctx` is new
   * at every address, so a hidden Code page read its 4,400 pull requests and ran `git status` in 132 checkouts again
   * each time the reader left it (2026-11-10, at Björn's mirror's size).
   */
  const frameProps: RoleFrameProps =
    page.role === undefined
      ? {}
      : {
          get sync() {
            return syncNow;
          },
          get syncRevision() {
            return revision;
          },
          get syncAsked() {
            return asked;
          },
        };
  const Page = page.component;
</script>

{#snippet syncNow()}
  {#if roleSync !== null}<TfSyncNow sync={roleSync} />{/if}
{/snippet}

<div class="tf-kept" hidden={!visible} bind:this={wrapper}>
  <div class="tf-keptpage">
    {#if page.crumbs && route.view === "full"}
      <div class="tf-full" class:tf-tall={page.tall}>
        <TfCrumbs parts={shellCrumbs(route)} back={ctx.back} sectionTop />
        <Page {...pageProps} {...frameProps} />
      </div>
    {:else}
      <Page {...pageProps} {...frameProps} />
    {/if}
  </div>
</div>
