<!--
  *Open in… ▾* and *Clone* (#844, #846; R-8.22, R-8.25), prototype-6's
  `openIn`: one component for every place a checkout is offered (the
  repository header, the file view, a Repositories row, the job's Code line,
  Local changes).

  - **Cloned here**: one button, "Open in… ▾", and the whole of it opens the
    menu: every application with its command filled in for this checkout, the
    default first, marked *(default)* and focused, so `Enter` runs it; then
    *Browser*, the repository's or the file's page at its source, handed to
    the browser (`openInBrowser`: never the app's window, Björn 2026-11-13);
    then *Add an application* and *Manage applications*, links to Settings ›
    Checkouts and Open in (the application page, PR #2479, 2026-11-13: the
    dialog drawn here was caught in a row's fading group, so on a Repositories
    row it stood beside the row and faded out). `TfMenu` draws it. At a file,
    an application's file command is used.
  - **Not on this machine**: *Clone*, its tooltip naming the folder; while it
    runs, "Cloning… 52 %" and *Stop*; a failure said in place with *Try
    again*. With no clones root set it first asks where clones go.
  - Nothing while the checkout has not been read.
-->
<script lang="ts">
  import { objectPage, setClonesRoot, type CheckoutApplication, type CheckoutView } from "../../ipc/entity";
  import { openInBrowser } from "../../shell/external-links"; // browser on purpose: the menu's *Browser*
  import { openExternal } from "../../shell/open-external"; // browser on purpose: the menu's *Browser*
  import { layers as sharedLayers, type Layers } from "../layers.svelte";
  import TfMenu from "../TfMenu.svelte";
  import TfCommand from "../TfCommand.svelte";
  import { apps as sharedApps, fileFolder, type Apps } from "./apps.svelte";
  import { clones as sharedClones, type Clones } from "./clones.svelte";
  import { appPageHash } from "./app-page";
  import { apiClients, BRUNO, cloneTip, commandFor, fill, joinInside, menuOrder, repoName } from "./openin";
  import { clientsFound, type SpecOpener } from "../render/oas-open.svelte";
  import TfCloneRoot from "./TfCloneRoot.svelte";

  let {
    entityId,
    title,
    checkout,
    file = null,
    line = null,
    branch = null,
    size = "sm",
    variant = "ghost",
    apps = sharedApps,
    clones = sharedClones,
    saveRoot = (path: string) => setClonesRoot(path),
    page = undefined,
    readPage = (id: string) => objectPage(id, { kind: "repository" }),
    browse = openExternal,
    layers = sharedLayers,
    api = null,
  }: {
    /** The repo or branch the checkout was read for: what opens. */
    entityId: string;
    /** The repository's `owner/name`. */
    title: string;
    /** `undefined` while `entity_checkout` has not answered. */
    checkout: CheckoutView | undefined;
    /** A file inside the checkout, relative to it. */
    file?: string | null;
    line?: number | null;
    /** Selected remote branch to open in a detached worktree; `null` opens the working tree on disk. */
    branch?: string | null;
    size?: "sm" | "md";
    /** Ghost by default: *Open in…* is always a ghost, in a header or a row (design system, Header). */
    variant?: "primary" | "ghost" | null;
    apps?: Apps | undefined;
    clones?: Clones | undefined;
    saveRoot?: (path: string) => Promise<void>;
    /** The page *Browser* opens: given by the file view, which knows the file's; read for the repository when the menu opens if not given. */
    page?: string | null | undefined;
    readPage?: (entityId: string) => Promise<string | null>;
    browse?: (url: string) => Promise<void>;
    layers?: Layers | undefined;
    /** A spec the file view draws as an API: its *As requests, in an API client* entries (ux31). */
    api?: SpecOpener | null;
  } = $props();

  let open = $state(false);
  /** The root *Set and clone* just saved: the `checkout` prop is re-read later (#1442). */
  let savedRoot = $state<string | null>(null);
  let dialog = $state<"root" | null>(null);
  /** The repository's page, read when the menu first opens; `undefined` until then. */
  let readUrl = $state<string | null | undefined>(undefined);
  let face = $state<HTMLButtonElement | null>(null);

  const cls = $derived(
    ["tf-btn", size === "sm" ? "tf-sm" : "", variant === "primary" ? "tf-primary" : variant === "ghost" ? "tf-ghost" : ""]
      .filter(Boolean)
      .join(" "),
  );
  const name = $derived(repoName(title));
  const repoId = $derived(checkout?.repo_entity_id ?? entityId);
  const root = $derived(checkout?.clones_root ?? savedRoot);
  const mark = $derived(clones.marks[repoId]);
  /** A clone that just ended names its folder before the page reads the checkout again (`cloned`). */
  const path = $derived(checkout?.path ?? (mark?.kind === "cloned" ? mark.path : null));
  const entries = $derived(apps.settings === null ? [] : menuOrder(apps.settings));
  const clients = $derived(api === null ? [] : apiClients(apps.settings, clientsFound.bruno));
  let apiOpen = $state(false);
  let apiFace = $state<HTMLButtonElement | null>(null);
  function openApi(app: CheckoutApplication) {
    open = false;
    apiOpen = false;
    void api?.open(app);
  }
  /** An API client's small line: what will be written, or the command it runs. */
  function apiLine(app: CheckoutApplication): string {
    if (api === null) return "";
    if (app.id === BRUNO) return `${api.requests.toLocaleString("en")} requests in ${api.folders.toLocaleString("en")} folders, written to a folder of knobas's`;
    return app.api_command ?? "";
  }
  const fileAt = $derived(path !== null && file !== null ? joinInside(path, file) : null);
  /** A file's page is only the one the file view gives: the repository's would be the wrong page. */
  const browserUrl = $derived(page !== undefined ? page : file !== null ? null : (readUrl ?? null));
  /** The application page, to try the new one on this repository and this file. */
  const addHash = $derived(appPageHash({ repo: repoId, kind: file !== null ? "file" : null, value: file }));

  $effect(() => {
    void apps.ensure();
  });

  $effect(() => {
    if (checkout?.path != null && mark?.kind === "cloned") clones.forget(repoId);
  });

  $effect(() => {
    if (!open || page !== undefined || file !== null || readUrl !== undefined) return;
    // Called through a promise: a test's mock of the bridge may not carry `object_page`.
    Promise.resolve(entityId).then(readPage).then(
      (url) => (readUrl = url),
      () => (readUrl = null),
    );
  });

  function toBrowser(url: string) {
    open = false;
    openInBrowser(url, browse);
  }

  function run(id: string, appName: string) {
    open = false;
    const app = apps.settings?.applications.find((one) => one.id === id);
    if (file !== null && app) void apps.runFile(entityId, app, file, line, branch);
    else void apps.run(entityId, appName, { application: id, file, line, ...(branch ? { branch } : {}) });
  }

  /** What an application's line says it runs: at a file, the file command, or the file's folder for one with none. */
  function willRun(app: CheckoutApplication, at: string): string {
    const folder = file === null ? null : fileFolder(app, file);
    if (folder === null) return fill(commandFor(app, file), { path: at, file: fileAt, line });
    const inside = folder === "" ? at : joinInside(at, folder);
    return fill(app.command, { path: inside, file: null, line });
  }

  function clone() {
    if (checkout === undefined) return;
    if (root === null) {
      dialog = "root";
      return;
    }
    void clones.start({ entityId: repoId, name, repoUrl: checkout.repo_url, root });
  }

  async function setRoot(path: string) {
    await saveRoot(path);
    savedRoot = path;
    void apps.reload();
  }
</script>

{#if checkout !== undefined}
  {#if path !== null}
    <span class="tf-openin">
      <button
        bind:this={face}
        type="button"
        class={cls}
        aria-haspopup="menu"
        aria-expanded={open}
        title={branch ? `Open ${path} (${branch}) in an application` : `Open ${path} in an application`}
        onclick={(event) => {
          event.stopPropagation();
          open = !open;
        }}>Open in…<svg class="tf-caret" width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M4 6l4 4 4-4" /></svg></button
      >
      <TfMenu bind:open opener={face} label="Open in" className="tf-appmenu" {layers}>
          {#each entries as entry (entry.app.id)}
            <button role="menuitem" onclick={() => run(entry.app.id, entry.app.name)}
              ><b>{entry.app.name}{#if entry.isDefault}{" "}<span class="tf-dim tf-plain">(default)</span>{/if}</b><TfCommand command={willRun(entry.app, path)} keepEnd /></button
            >
          {/each}
          {#if browserUrl !== null}
            {#if entries.length > 0}<hr />{/if}
            <button role="menuitem" onclick={() => toBrowser(browserUrl)}><b>Browser</b><span class="tf-mono" title={browserUrl}>{browserUrl}</span></button>
          {/if}
          {#if clients.length > 0}
            <hr />
            <span class="tf-menulab">As requests, in an API client</span>
            {#each clients as app (app.id)}
              <button role="menuitem" onclick={() => openApi(app)}><b>{app.name}</b><span class="tf-dim">{apiLine(app)}</span></button>
            {/each}
          {/if}
          {#if entries.length > 0 || browserUrl !== null || clients.length > 0}<hr />{/if}
          <a role="menuitem" href={addHash} onclick={() => (open = false)}>Add an application</a>
          <a role="menuitem" href="#/settings/checkouts" onclick={() => (open = false)}>Manage applications</a>
      </TfMenu>
    </span>
  {:else if mark?.kind === "running"}
    <span class="tf-openin">
      <button type="button" class={cls} disabled aria-live="polite">Cloning… {mark.percent} %</button>
      <button type="button" class="{cls} tf-ghost" aria-label="Stop cloning {name}" onclick={() => void clones.stop(repoId)}
        >Stop</button
      >
    </span>
  {:else if clients.length > 0 && mark?.kind !== "failed"}
    <!-- Not cloned, and a spec: an API client needs no checkout, so the menu stands with the clients and Clone. -->
    <span class="tf-openin">
      <button bind:this={apiFace} type="button" class={cls} aria-haspopup="menu" aria-expanded={apiOpen} title="Open the spec in an API client, or clone" onclick={(event) => { event.stopPropagation(); apiOpen = !apiOpen; }}
        >Open in…<svg class="tf-caret" width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M4 6l4 4 4-4" /></svg></button
      >
      <TfMenu bind:open={apiOpen} opener={apiFace} label="Open in" className="tf-appmenu" {layers}>
        <span class="tf-menulab">As requests, in an API client</span>
        {#each clients as app (app.id)}
          <button role="menuitem" onclick={() => openApi(app)}><b>{app.name}</b><span class="tf-dim">{apiLine(app)}</span></button>
        {/each}
        <hr />
        <button role="menuitem" title={cloneTip(root, name)} onclick={() => { apiOpen = false; clone(); }}><b>Clone</b></button>
      </TfMenu>
    </span>
  {:else}
    <span class="tf-openin">
      <button type="button" class={cls} title={cloneTip(root, name)} onclick={clone}
        >{mark?.kind === "failed" ? "Try again" : "Clone"}</button
      >
      {#if mark?.kind === "failed"}<span class="tf-clonefail" role="alert">{mark.text}</span>{/if}
    </span>
  {/if}
{/if}

{#if dialog === "root"}
  <TfCloneRoot
    save={setRoot}
    {layers}
    onclose={() => (dialog = null)}
    ondone={() => void clones.start({ entityId: repoId, name, repoUrl: checkout?.repo_url ?? null, root: savedRoot })}
  />
{/if}
