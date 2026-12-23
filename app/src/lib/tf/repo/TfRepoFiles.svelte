<!--
  The repository page's *Files* tab (#838, R-8.5): the tree on the left, the
  file on the right, as prototype-6's `.repo`.

  The tree is the source's, a directory at a time (`entity_view` with the
  section a listing names, #711): the top directory first, then each directory
  opened, and every directory above the file the address names. A file the
  local checkout changed is marked `M`; open, it warns above its text. The
  file is drawn with its line numbers; *History* goes to Commits. *Open in…*
  (#844) opens the file in the checkout, with an application's file command.

  *Edit* (#845, R-8.6) is the file's address under `edit/`: the file turns
  into the shared editor (`TfTextEditor`, #2881) under the banner that the
  commit goes to the source and the checkout is never written, and *Commit
  change…* opens `TfCommitFile`. Only a file the source gave a blob sha for (#883) can be
  edited, since that is what the commit is checked against; a binary or cut
  file cannot either, and *Edit* says why. A commit queued this session is a
  banner on the file, its echo (`tf/queued.svelte.ts`, #2105): *queued*, then
  *sent*, until the source holds a newer blob, the file read again on the
  refresh event and a run's end.

  With no file in the address the top directory's README opens, under the
  branch's last commit (`TfRepoLastCommit`, #2257): the landing is the tree,
  the last commit and the README, with no second listing of the top.

  **Read from the checkout first** (ADR-0041, the smoothness pass of PR
  #2479): where the repository has a checkout that holds the commit the
  mirror names for the branch, the whole tree is read there at once
  (`entity_local_tree`) and drawn before the source answers, its files read
  there too (`entity_local_file`), under section ids the tab makes itself
  (`LOCAL`), never the source's. The source's top is still read behind it:
  where it stands at the same commit nothing moves and the tree says it was
  checked; where the branch moved since the last sync the source's tree
  replaces the checkout's in place, the open directories and the file kept,
  and a file whose text changed says so. A checkout that lacks the commit is
  fetched into behind the read (`checkout:fetched`), so the next open is
  local.

  **Read at a commit** (#2241): the source reads the tree at the branch's tip
  and the sections its listings name stand at that commit, so a file opened
  from them costs the source its own two reads, and the app keeps it. Whether
  a commit straight onto the branch is taken is the page's `refused_writes`
  answer (`refusal`), not part of the file's read. A refresh, a commit's echo
  and the app's `view:fresh` for the top directory (#2242) read the top again;
  where the tip moved its sections are new, and the tree and the file are read
  at the new commit, the file drawn kept, dimmed, meanwhile.

  A file over 300 lines is a windowed list (#2251, `shell/windowed.svelte.ts`):
  only the lines near the viewport are drawn, the rest are room above and
  below. A line link (`line/<n>/<path>`) draws its line, marks it and scrolls
  it to the middle. Copying a selection across lines copies their text from
  the file, not from the drawn nodes, so the lines between need not be drawn.

  The file is drawn by the first renderer that accepts it (`render/registry.ts`,
  #2254): *Source* draws the lines plain at once and colours them as the
  highlighting worker answers, the lines in view first; *Image* draws an SVG;
  a command renderer (#2262) runs on the backend and draws in a sandboxed
  frame (`../render/TfCommandOutput.svelte`).
  A Markdown file is drawn by the Markdown component (#2255): its relative
  links open files here, external ones go to the browser. Which renderer a
  file opens with is the default per file pattern (#2263, `render/defaults.ts`);
  the header's *Render as ▾* (`../render/TfRendererSwitch.svelte`) switches
  this file to any other renderer that takes it, for as long as the tab lives,
  and makes one the default for the file's pattern.
  *Find in file* (#2299) marks every hit, "N of M"; `Enter` and `Shift+Enter`
  step through them, drawing a hit's line first where the window left it out.

  **Go to file and the keys** (#2311): the tree's head is *Go to file*, which
  `T` focuses; typed into, it lists the paths holding every word among every
  file at the commit -- the source's whole tree, read once the field is
  first used and kept by its sha -- and `Enter` opens the first. A tree the
  source cut is searched as far as it was read, and says so; a source with
  no whole tree is searched among the directories read so far. In the tree,
  `↑`/`↓` move between the rows, `←`/`→` fold and unfold, `Enter` opens; no
  key is taken while a field has focus, while the page is held hidden, nor
  while a dialog or the launcher is open over it.
  The file's header says its size, its lines or kind and the commit it is
  read at; *More* (⋯) holds *Edit*, *History* and its page on the source.
-->
<script lang="ts">
  import TfSideEdge from "../TfSideEdge.svelte";
  import { sideWidth } from "../side-width.svelte";
  import { filterKeys } from "../filter-keys";
  import Marked from "../filter/Marked.svelte";
  import { heldOrder, MOST_RANKED } from "../filter/ranked.svelte";
  import { goAcross, replaceAddress } from "../opener";
  import type { SpecOpener } from "../render/oas-open.svelte";
  import { exampleFileName, exampleOfPlace, heldOptions, shown as exampleShown } from "../render/xsd/example-held.svelte";
  import { contentOf } from "../../render/content-key";
  import { xsdSaveExample } from "../../ipc/api";
  import { flushSync, onMount, tick, untrack } from "svelte";
  import { folderPicks } from "../../render/folder-picks.svelte";
  import { heldWrite } from "../../shell/held-write";
  import TfFolderPickMenu from "../render/TfFolderPickMenu.svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";

  import { windowListen } from "../../ipc/shared-listen";
  import { EVENTS, ipcErrorMessage } from "../../ipc";
  import { openLink } from "../../shell/external-links";
  import type { CheckoutView, Fetched, LocalDir, TreeEntry, TreeSections, ViewBlock, ViewFresh, ViewSection } from "../../ipc/entity";
  import type { WriteSource } from "../../shell/queued-toast";
  import { push } from "../../shell/toasts.svelte";
  import { Windowed } from "../../shell/windowed.svelte";
  import { renderPort, type RenderPort } from "../../render/port";
  import { allRenderers, BYTES_CAP, type Renderer } from "../../render/registry";
  import { defaultPipeline, MADE_DEFAULTS, makeDefaultPattern, openWith, withPipeline } from "../../render/defaults";
  import { rendererDefaults as appDefaults, saveAsDefault, type RendererDefaults } from "../../render/defaults.svelte";
  import TfRendererSwitch from "../render/TfRendererSwitch.svelte";
  import { echoOn, settleEchoes, watchEchoes } from "../queued.svelte";
  import TfOpenIn from "../openin/TfOpenIn.svelte";
  import TfRunMenu from "../oneoff/TfRunMenu.svelte";
  import TfCommitFile from "./TfCommitFile.svelte";
  import TfFilePipeline from "../render/TfFilePipeline.svelte";
  import TfPipeOffer from "../render/TfPipeOffer.svelte";
  import TfStepFailure from "../render/TfStepFailure.svelte";
  import TfPipeState from "../render/TfPipeState.svelte";
  import type { PipeRun, PipeStep } from "../../ipc/entity";
  import { entityFilePipedSave } from "../../ipc/entity";
  import { filesDeclaring, jsonQueryOpen, xmlCheck, xsdLocations } from "../../ipc/api";
  import type { Elsewhere } from "../../render/xsd-locate";
  import { elsewhereOf } from "../render/xsd/xsd-point";
  import { isBinary, pipedBytes, pipedFile, pipelinePattern, savedAs, suggestion } from "../../render/pipeline";
  import {
    commandSteps as appCommandSteps,
    namedPipelines as appPipelines,
    type CommandSteps,
    type NamedPipelines,
  } from "../../render/pipelines.svelte";
  import { ipcCommands, type CommandPort } from "../../render/command";
  import type { RepoPorts } from "./TfRepo.svelte";
  import type { JarPorts } from "../render/TfJar.svelte";
  import TfFileDraw from "../render/TfFileDraw.svelte";
  import TfPartViewer from "../render/TfPartViewer.svelte";
  import type { LookedAt } from "../render/TfValueViewer.svelte";
  import { opensArea } from "../context/thing";
  import { selectedLines } from "../code/selected-lines";
  import { wholeText, type OpenHow, type Opens } from "../../render/open-with";
  import type { FileDrawFrom, FileDrawRepo } from "../render/file-draw";
  import { onRefreshed } from "./refreshed.svelte";
  import { ago } from "../../shell/time";
  import TfRepoLastCommit from "./TfRepoLastCommit.svelte";
  import { drawnFile, forgetDrawnFiles, hasDrawnFile, keepDrawnFile } from "./drawn-files";
  import {
    REPO_FILES,
    ancestors,
    commitKind,
    editHash,
    fileHash,
    countLines,
    lineHash,
    placeHash,
    likelySections,
    pickDefaultFile,
    repoHash,
    sourceName,
  } from "./repo";
  import { LANDING_README, landingGuess } from "./hover-reads";
  import TfWaiting from "../TfWaiting.svelte";
  import TfHeldNote from "../TfHeldNote.svelte";
  import TfNothingHere from "../TfNothingHere.svelte";
  import { pageVisible } from "../kept-pages.svelte";
  import { onFocusWhileShown } from "../while-shown.svelte";
  import { waitPhase } from "../waiting";
  import { inTextField } from "../../shell/keys";
  import { flipZen, zen } from "../zen.svelte";
  import { layers } from "../layers.svelte";
  import { expandLazy, isAltClick, LAZY_FETCH_CAP, LOCAL_FETCH_CAP, prefixDescendants, TREE_EXPAND_CAP } from "../tree-alt";
  import {
    BAND,
    bandFolder,
    checkoutListing,
    diskListings,
    fileMeta,
    GO_TO_FILE_SHOWN,
    goToFile,
    graftedListings,
    graftedPaths,
    madeIndex,
    treeKey,
    treeRows,
    underFolder,
    type MadeIndex,
  } from "./file-tree";
  import TfFileMore from "./TfFileMore.svelte";
  import TfTextEditor from "../TfTextEditor.svelte";
  import TfFolderRender, { ipcFolderRenderPorts, type FolderRenderPorts } from "../render/TfFolderRender.svelte";
  import TfMadeBar from "../render/TfMadeBar.svelte";
  import TfMadeOpenIn from "../openin/TfMadeOpenIn.svelte";
  import { folderRenderers as appFolderRenderers, noteMarks, type FolderRenderers } from "../../render/folders.svelte";
  import { failureLines, markSets, rendererFor, renderersFor } from "../../render/folder";
  import type { FolderRenderer } from "../../ipc/app";
  import { folderRenderMarks, type FolderMarks, type MadeTree } from "../../ipc/app";
  import { ipcMadePorts, type MadePorts } from "../../render/made-ports";
  import { folderRenderHash, pickMadeDefault, renderedHash, type FolderRenderAt } from "./repo";
  import { FolderRun } from "../../render/folder-run.svelte";
  import { bytesKey, changedUnder, fileReadAt, renderFrom } from "../../render/read-at";
  import { thousands } from "../counted";
  import { WORKING_TREE } from "../diff/address";
  import type { WorkingMark } from "./repo";
  import { oneoffs } from "../../render/oneoff.svelte";
  import { menuThing, type Thing } from "../context/thing";
  import TfRepoText from "./TfRepoText.svelte";
  import { ipcTextPort, takeAsked, TextSearch, type TextPort } from "./text-search.svelte";
  import { keyHint } from "../../shell/platform";

  type FileBlock = Extract<ViewBlock, { type: "file" }>;

  let {
    ports,
    source = null,
    repoId,
    at,
    branch,
    path: addressPath,
    line = null,
    place = null,
    changed,
    editing = false,
    job = null,
    checkoutBranch = null,
    checkout = undefined,
    checkoutRead = true,
    title = "",
    refreshed = 0,
    refusal = null,
    render = renderPort(),
    commands = ipcCommands,
    defaults = appDefaults,
    pipelines = appPipelines,
    stepCommands = appCommandSteps,
    treeSections = null,
    ondrew,
    folderRender = null,
    rendered: renderedAt = null,
    folders = appFolderRenderers,
    folderMarks = folderRenderMarks,
    folderPorts = ipcFolderRenderPorts,
    madePorts = ipcMadePorts,
    disk = null,
    textPort = ipcTextPort,
  }: {
    ports: Pick<RepoPorts, "entityView" | "submitWrite" | "listen" | "fileBytes" | "archive" | "piped" | "localDir" | "localPaths" | "localFile">;
    /** The repository's source: where the write goes, named in its toast when its sign-in fails. */
    source?: WriteSource | null;
    repoId: string;
    /** The entity the tree is read at: the repository, or the branch picked. */
    at: string;
    /** The branch's name, for *on <branch>*. */
    branch: string | null;
    /** The file the address names, or `null`. */
    path: string | null;
    /** The line a line link marks, from 1; `null` for none. */
    line?: number | null;
    /** A place inside a rendered file the address names (an OpenAPI spec's operation or schema, ux18); `null` for none. */
    place?: string | null;
    /** The paths the local checkout changed. */
    changed: ReadonlySet<string>;
    /** The address is the file's edit (`edit/<path>`). */
    editing?: boolean;
    /** The job's key, for the commit's message. */
    job?: string | null;
    /** The branch the local checkout is on, `null` without one. */
    checkoutBranch?: string | null;
    /** The repository's checkout, for *Open in…*; `undefined` while it is read. */
    checkout?: CheckoutView | undefined;
    /**
     * Whether the checkout's read has answered, or failed: until then the file's actions wait unseen in their room, so
     * *Clone* or *Open in…* landing beside *Render as* and *Pipeline* pushes neither (the ux21 pass: 59 px at 4x).
     */
    checkoutRead?: boolean;
    /** The repository's `owner/name`. */
    title?: string;
    /** The page's refreshes (#2135): each reads the open directories and the file again over what the tab drew. */
    refreshed?: number;
    /** Why the source refuses a commit straight onto the branch (#985, #2241), `null` where it takes one. */
    refusal?: string | null;
    /** The engines renderers draw with (#2254): the app's workers, a fake in tests. */
    render?: RenderPort;
    /** Runs a command renderer (#2262): the IPC, a fake in tests. */
    commands?: CommandPort;
    /** The default renderer per file pattern (#2263): the app's copy, a fresh one in tests. */
    defaults?: RendererDefaults;
    /** The named pipelines (#2265): the app's copy, a fresh one in tests. */
    pipelines?: NamedPipelines;
    /** The person's command steps (#2265): the app's copy, a fresh one in tests. */
    stepCommands?: CommandSteps;
    /** How the source names the tree's sections by path (#2298, the repository's `EntityDetail.tree`); `null` asks a deep link's sections only once its listings name them. */
    treeSections?: TreeSections | null;
    /** Told once the tree has drawn, or could not be: the header holds its first look until then (the inner-pages pass). */
    ondrew?: () => void;
    /** A folder drawn by a folder renderer in the file's place (`render/<id>/<folder>`, ADR-0044); `null` for none. */
    folderRender?: FolderRenderAt | null;
    /**
     * Inside a folder's generated folder (`rendered/<id>/<folder>/…`, ADR-0046); `null` for none. With it, `path` is the
     * generated file's, from the generated folder's top.
     */
    rendered?: FolderRenderAt | null;
    /** The folder renderers (ADR-0044): the app's copy, a fresh one in tests. */
    folders?: FolderRenderers;
    /** Which folders the renderers holding a file glob take: the IPC, a fake in tests. */
    folderMarks?: (entityId: string, commit: string | null, paths: string | null) => Promise<FolderMarks[]>;
    /** What the folder's pane reaches the backend through: the IPC, a fake in tests. */
    folderPorts?: FolderRenderPorts;
    /** A generated folder's tree and files by its token (ADR-0046): the IPC, a fake in tests. */
    madePorts?: MadePorts;
    /**
     * The working tree chosen in the branch box (2026-11-21, `docs/decisions/2026-11-21-the-working-tree-is-a-choice-in-the-branch-box.md`):
     * the checkout's tree at `head`, read from the checkout and never from the source, with `marks` (git's uncommitted
     * list, ADR-0026) laid over it; a changed or added file read as it is on disk (ADR-0049). `stamp` is the list's,
     * so a file read from disk is read again when it moves. `null` on a branch.
     */
    disk?: { head: string; marks: ReadonlyMap<string, WorkingMark>; stamp: string; branch: string | null; standing: string | null } | null;
    /** *Text search*'s reads (ADR-0062): the IPC, a fake in tests. */
    textPort?: TextPort;
  } = $props();

  /** The real file the address names; `null` inside a generated folder, whose path is its own (ADR-0046). */
  const path = $derived(renderedAt === null ? addressPath : null);

  $effect(() => {
    if (listings[""] !== undefined || treeFailed !== null) untrack(() => ondrew?.());
  });

  /**
   * Each directory read so far at `at`, by its path (`""` the top). Replaced whole, never written into: a clone's tree
   * is every directory at once, and a deep proxy over ten thousand entries cost a folder's press more than its rows
   * (the big-folder pass, 2026-11-13).
   */
  let listings = $state.raw<Record<string, TreeEntry[]>>({});
  /**
   * The checkout's tree at the mirror's tip (ADR-0041), while the listings are its: the commit it was read at, each
   * folder read when it opens (the big-folder pass, 2026-11-13); `checked` once the source's top stood at the same commit.
   */
  let local = $state<{ commit: string; checked: boolean; asOf: string | null } | null>(null);
  /** A folder the source listed past the whole tree it reads at once, one at a time (`read_alone`): the tree says so. */
  let readAlone = $state(false);
  /**
   * When knobas read the top the tree draws, where that was earlier than now (`held_at`: the sync's stored tree, or a
   * read held from before), and why the read behind it failed: the held line over the tree (the stored-trees pass,
   * 2026-11-14).
   */
  let topHeld = $state<string | null>(null);
  let topFailed = $state<string | null>(null);
  /** The branch's tree is past what knobas keeps (`tree_unkept`): how many entries it holds. */
  let unkept = $state<number | null>(null);
  /** Folders the source cut at its cap, by path: how many entries it shows, and its page there. */
  let cutDirs = $state.raw<Record<string, { shown: number; url: string | null }>>({});
  /** The branch moved past the checkout's copy, and the file the reader had open changed with it. */
  let movedNote = $state<string | null>(null);
  /** The file drawn from the checkout when the source's newer tree replaced it: its path and blob. */
  let movedFrom: { path: string; sha: string | null } | null = null;
  let treeFailed = $state<string | null>(null);
  /** The section the top listing names for every file at its commit (#2311), `null` where the source has none. */
  let pathsSection = $state<string | null>(null);
  const open = new SvelteSet<string>();
  let file = $state<FileBlock | null>(null);
  let fileFailed = $state<string | null>(null);
  /** The file shown is being read: the one drawn before stays, dimmed, until it answers (#2246). */
  let fileReading = $state(false);
  /** The commit the source's top directory named when it answered, at the current `at`; `null` before, or where it named none. */
  let sourceTop: string | null = null;
  /** When knobas read that top, where it was what knobas held (`held_at`, ADR-0042); `null` for a read made now. */
  let sourceTopHeld: string | null = null;
  /**
   * The file drawn stands at a commit before the tree's, and its read at the tree's commit is on its way (the forge-waits
   * pass, 2026-11-13: after a sync moved the branch, the file waited 2.1 s on Gitea, dimmed): drawn undimmed meanwhile,
   * its header saying from when it is, and replaced in place when the clone or the source answers. `failed` where the
   * source did not.
   */
  let fileBehind = $state<{ heldAt: string; failed: string | null } | null>(null);
  /** When knobas read each answer of the source's this tab drew: `held_at` where it was held, else when it came. */
  const readAtOf = new WeakMap<ViewSection, string>();
  /** Directory reads asked and not answered, at the current `at`. */
  let asked = new Set<string>();
  /** In-flight directory reads by path, so recursive Alt+click can await them without double-fetching. */
  let dirReads = new Map<string, Promise<readonly TreeEntry[] | null>>();
  // Each file the tab drew is kept by the listing's section that opens it (`drawn-files.ts`, the inner-pages pass).
  /** The read the file drawn came from, which a listing's section can stand for once it names it. */
  let drawnRead: ViewSection | undefined;
  /**
   * Keeps the file `read` drew under `section`, where the section names where the file stands: a listing's, at a commit.
   * A file read by its path alone may have changed by the next look, so that is read again, as before.
   */
  function keepFile(section: string, read: ViewSection | undefined, path: string) {
    // A generated file never changes under its token (ADR-0046).
    if (section.startsWith(MADE)) return void keepDrawnFile(at, section, read);
    if (section === GUESSED || section.startsWith(LOCAL) || section === MISSING) return;
    // Where the source declares no scheme there is no telling a listing's section from a read by path: none is kept.
    if (treeSections == null || section === `${treeSections.file}${path}`) return;
    keepDrawnFile(at, section, read);
  }
  /**
   * Reads a deep link asked before a listing named their section (#2244), by
   * section, at the current `at`: the listing that names one takes it.
   */
  let early = new Map<string, Promise<ViewSection | undefined>>();
  let generation = 0;

  /** A tree of more rows than this draws only the rows near the view (the big-folder pass, 2026-11-13). */
  const TREE_WINDOW_FROM = 120;

  const join = (dir: string, name: string) => (dir === "" ? name : `${dir}/${name}`);
  const parentOf = (full: string) => (full.includes("/") ? full.slice(0, full.lastIndexOf("/")) : "");
  const nameOf = (full: string) => full.slice(full.lastIndexOf("/") + 1);

  /** A deep link's early read of its file has failed, or there is none: nothing but the listings can draw it now. */
  let guessGone = $state(false);

  /** The entry `full` names in its parent's listing, once that is read. */
  function entryOf(full: string): TreeEntry | undefined {
    return treeListings[parentOf(full)]?.find((entry) => entry.name === nameOf(full));
  }

  /** The section `section` names, read at `where`: a directory's listing or a file and its actions. */
  async function readSection(section: string, where = at): Promise<ViewSection | undefined> {
    if (section.startsWith(LOCAL)) return readLocalSection(section, where);
    if (section.startsWith(MADE)) return readMadeSection(section);
    const view = await ports.entityView(where, section);
    const read = view?.sections[0];
    if (read !== undefined) {
      const held = view !== null && "held_at" in view && typeof view.held_at === "string" ? view.held_at : null;
      readAtOf.set(read, held ?? new Date().toISOString());
      if (held !== null) heldReads.add(read);
    }
    if (where === at && view !== null && "tree_unkept" in view && typeof view.tree_unkept === "number") unkept = view.tree_unkept;
    return read;
  }

  /** Whether `read` was answered from what knobas held, not read now: the backend said when (`held_at`). */
  const heldReads = new WeakSet<ViewSection>();
  const heldBefore = (read: ViewSection) => heldReads.has(read);

  /** The source's top was what knobas held from before the sync the clone's tree stands at: the clone's is newer. */
  function olderThanClone(heldAt: string | null, asOf: string | null): boolean {
    return heldAt !== null && asOf !== null && Date.parse(heldAt) < Date.parse(asOf);
  }

  // ---- The checkout's copy (ADR-0041) ----

  /** What begins every section id the tab makes for the checkout's tree: a control character, which no source's id holds. */
  const LOCAL = "\u0001local\u0000";
  const localId = (commit: string, kind: "dir" | "file" | "paths", full: string) => `${LOCAL}${commit}\u0000${kind}\u0000${full}`;
  function parseLocal(section: string): { commit: string; kind: string; full: string } | null {
    // A file read from disk (`diskId`) carries the uncommitted list's stamp after its path.
    const [commit, kind, full] = section.slice(LOCAL.length).split("\u0000");
    return commit === undefined || kind === undefined || full === undefined ? null : { commit, kind, full };
  }

  /** A file of the working tree read from disk (2026-11-21): its own kind, so its read never stands for `HEAD`'s blob. */
  const diskId = (commit: string, full: string, stamp: string) => `${localId(commit, "disk" as "file", full)}\u0000${stamp}`;
  /** The bytes knobas reads of a working file (ADR-0049) as the file block the tab draws: text where it is UTF-8, else binary. */
  function diskBlock(full: string, bytes: Uint8Array): FileBlock {
    let text = "";
    let binary = isBinary(bytes);
    if (!binary) {
      try {
        text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
      } catch {
        binary = true;
      }
    }
    return { type: "file", trail: [], path: full, text, language: null, size: bytes.length, truncated: bytes.length >= BYTES_CAP, binary, url: null, sha: null, commit: null } as FileBlock;
  }

  /** One folder of the checkout's tree as the listing the tab draws, its entries opened by sections the tab makes. */
  const localListing = (commit: string, entries: LocalDir["entries"]) => checkoutListing(entries, (kind, full) => localId(commit, kind, full));

  /**
   * A section the tab made for the checkout's tree: a folder or every path, read from the tree the backend keeps (the
   * big-folder pass, 2026-11-13: the page holds what it draws, not the whole tree), or a file read at the checkout. A
   * folder the checkout's read could not hold whole (a tree past two million entries) is the source's listing.
   */
  async function readLocalSection(section: string, where: string): Promise<ViewSection | undefined> {
    const named = parseLocal(section);
    if (named === null) return undefined;
    const wrap = (block: ViewBlock): ViewSection => ({ id: section, title: "Files", count: null, deferred: false, blocks: [block] });
    if (named.kind === "disk") {
      const read = ports.fileBytes;
      if (read === undefined) throw new Error(`Your checkout could not read ${named.full}.`);
      return wrap(diskBlock(named.full, await read(repoId, named.full, WORKING_TREE)));
    }
    if (named.kind === "file") {
      const read = ports.localFile;
      const block = read === undefined ? null : await read(where, named.commit, named.full);
      if (block === null) throw new Error(`Your checkout could not read ${named.full}.`);
      return wrap(block);
    }
    if (named.kind === "paths") {
      const read = ports.localPaths;
      const answer = read === undefined ? null : await read(where, named.commit);
      if (answer === null) throw new Error("Your checkout could not list its files.");
      const entries = answer.entries.map((entry) => ({ name: entry.path, kind: entry.kind, size: entry.size, section: localId(named.commit, "file", entry.path) }));
      return wrap({ type: "tree", trail: [], entries, truncated: answer.truncated, url: null });
    }
    const read = ports.localDir;
    // A folder only the working tree has (its files untracked or added): `HEAD` lists nothing there, and the changes laid
    // over the listings name its files.
    const answer = read === undefined ? null : await read(where, named.commit, named.full).catch((error: unknown) => (disk !== null && named.full !== "" ? null : Promise.reject(error)));
    if (answer === null && disk !== null && named.full !== "") return wrap({ type: "tree", trail: [], entries: [], truncated: false, url: null });
    if (answer === null) throw new Error(`Your checkout could not read ${named.full || "its top folder"}.`);
    if (!answer.complete) {
      // Past what the checkout's read holds: the source's listing of the folder, by the scheme it declares.
      if (treeSections == null) throw new Error(`${named.full} is past what knobas reads of your checkout at once.`);
      return readSection(`${treeSections.dir}${named.full}`, where);
    }
    return wrap({ type: "tree", trail: [], entries: localListing(named.commit, answer.entries), truncated: false, url: null });
  }

  /**
   * The checkout's tree at `where` (its top, at the mirror's tip), drawn where the source has not answered yet, or
   * taking over from the source's where it stands at the same commit.
   */
  function readLocal(where: string, mine: number) {
    const read = ports.localDir;
    if (read === undefined || disk !== null) return;
    read(where, null, "").then(
      (top) => (top === null ? false : land(top, where, mine)),
      // No checkout's copy: the source's reads draw the tree, as before.
      () => false,
    );
  }

  /**
   * The checkout's top `top`, at the mirror's tip, drawn as the tree: at once where nothing is drawn yet, or taking over
   * from the source's tree drawn first. `true` where it was taken.
   */
  function land(top: LocalDir, where: string, mine: number, synced = false): Promise<boolean> {
    // The clone's own read and the source's top both say a branch moved, a moment apart: the second joins the first's
    // takeover at that commit (the hover-lag pass, 2026-11-16: each read every folder at the new commit, twice over).
    const under = landing;
    if (under !== null && under.commit === top.commit && under.where === where && under.mine === mine && (under.synced || !synced)) return under.done;
    const done = landNow(top, where, mine, synced);
    const mineNow = { commit: top.commit, where, mine, synced, done };
    landing = mineNow;
    void done.finally(() => {
      if (landing === mineNow) landing = null;
    });
    return done;
  }
  /** The takeover under way (`land`), for a second ask at the same commit to join. */
  let landing: { commit: string; where: string; mine: number; synced: boolean; done: Promise<boolean> } | null = null;

  async function landNow(top: LocalDir, where: string, mine: number, synced: boolean): Promise<boolean> {
    const read = ports.localDir;
    if (read === undefined || !top.complete || mine !== generation || where !== at) return false;
    // The source's top answered first (the app keeps it, so on a later open it beats `git ls-tree`): where it stands
    // at the clone's commit, the clone draws the tree after all, and its files are read there, not on the forge (the
    // inner-pages pass, 2026-11-12). At another commit the branch moved since the sync, and the source's tree stands;
    // unless the source's answer was what knobas held from before the sync the clone stands at (the forge-waits pass,
    // 2026-11-13: after a sync the page drew the old commit's tree, and read the old commit's files, until Gitea answered).
    const first = listings[""] !== undefined;
    // `synced`: a sync since moved the mirror's tip past the clone's tree drawn, so the clone's is the newer.
    const newer = synced || olderThanClone(sourceTopHeld, top.as_of);
    if (first && sourceTop !== top.commit && !newer) return false;
    const drawn: Record<string, TreeEntry[]> = { "": localListing(top.commit, top.entries) };
    if (first) {
      // Every folder the source's tree has drawn is read from the clone first and swapped in with the top, so no row
      // moves (the big-folder pass); one the clone cannot answer whole leaves the source's tree standing.
      const dirs = Object.keys(listings).filter((dir) => dir !== "");
      const more = await Promise.all(dirs.map((dir) => read(where, top.commit, dir).catch(() => null)));
      if (mine !== generation || where !== at || (sourceTop !== top.commit && !newer)) return false;
      for (const [i, dir] of dirs.entries()) {
        const answer = more[i];
        // A folder the newer commit no longer holds is left out; any other the clone cannot answer leaves the source's tree.
        if (answer === null && newer) continue;
        if (answer == null || !answer.complete) return false;
        drawn[dir] = localListing(top.commit, answer.entries);
      }
      // Taking over from the source's tree: its directory reads still under way would write the source's sections
      // over the clone's.
      generation += 1;
      asked = new Set(Object.keys(drawn));
      dirReads = new Map();
      early = new Map();
    }
    local = { commit: top.commit, checked: first && sourceTop === top.commit, asOf: top.as_of };
    listings = drawn;
    pathsSection = localId(top.commit, "paths", "");
    // The checkout's copy draws the landing's README: the source's guess at it goes unread, and goes.
    early.delete(fileKey(LANDING_GUESS));
    return true;
  }

  /**
   * The clone at the mirror's tip again, where its tree is drawn (the forge-waits pass, 2026-11-13): on a return or a
   * refresh, and when a fetch behind lands. A sync that moved the branch moved the mirror's tip with it, and where the
   * clone holds the new commit its tree takes over in place at once, the file read there, before the source's read
   * behind says the branch moved (3 s on a forge that takes 1 s a request, and the file read from the forge after it).
   * Where the clone lacks it, the read fetches it behind (ADR-0041), and `checkout:fetched` asks again.
   */
  function rereadLocal(): Promise<unknown> {
    const held = local;
    const read = ports.localDir;
    const [where, mine] = [at, generation];
    if (held === null || read === undefined || disk !== null) return Promise.resolve();
    return read(where, null, "").then(
      (top) => {
        if (top === null || top.commit === held.commit || local?.commit !== held.commit || mine !== generation) return;
        // A tip the mirror stored after the one drawn: the clone's tree is newer than what the tab shows.
        if (held.asOf === null || top.as_of === null || Date.parse(top.as_of) <= Date.parse(held.asOf)) return;
        void land(top, where, mine, true);
      },
      () => {},
    );
  }

  /**
   * The source's top, read behind the checkout's copy: at the same commit it checks it and nothing moves; at another
   * the branch moved since the last sync, and the source's tree replaces the copy, the open directories and the file
   * read again through its sections. `true` where it was taken.
   */
  function settleLocal(block: Extract<ViewBlock, { type: "tree" }>): boolean {
    const held = local;
    if (held === null) return false;
    if (block.commit === undefined || block.commit === held.commit) {
      local = { ...held, checked: block.commit !== undefined };
      return true;
    }
    // What knobas held from before the sync the clone's tree stands at: older than the clone's, and read again behind.
    if (olderThanClone(sourceTopHeld, held.asOf)) return true;
    // The branch moved past the clone's tree. A sync since moves the mirror's tip with it (the forge-waits pass,
    // 2026-11-13: the tab went to the source's tree here and read every file on the forge, 2.1 s for a large one): the
    // clone is asked at the mirror's tip first, and where it stands at the source's commit it takes over in place. Where
    // it lacks that tip the read fetches it behind (ADR-0041), and `checkout:fetched` hands the tree back to it.
    const mine = generation;
    const toSource = () => {
      if (mine !== generation || local !== held) return;
      local = null;
      movedFrom = file === null ? null : { path: file.path, sha: file.sha ?? null };
      generation += 1;
      asked = new Set([""]);
      dirReads = new Map();
      early = new Map();
      listings = { "": block.entries };
      pathsSection = block.paths ?? null;
    };
    const read = ports.localDir;
    if (read === undefined) {
      toSource();
      return true;
    }
    const where = at;
    read(where, null, "").then(
      async (top) => {
        if (top !== null && top.commit === block.commit && (await land(top, where, mine))) return;
        toSource();
      },
      toSource,
    );
    return true;
  }

  /**
   * What an early read is held by: the place, not the section, since a guess
   * names no commit and the listing's section does (#2241).
   */
  const dirKey = (dir: string) => `dir\u0000${dir}`;
  const fileKey = (full: string) => `file\u0000${full}`;
  /** A read of the checkout's asked early, apart from the source's guesses at the same place. */
  const localKey = (place: string) => `local\u0000${place}`;

  /** The read of `place` asked early, once, else -- or where that guess was refused -- a new one of `section`. */
  function take(section: string, place: string, where = at): Promise<ViewSection | undefined> {
    // A deep link's early guess at the source would only be slower than the checkout; the checkout's own read of a folder
    // the pointer rested on is taken (the big-folder pass).
    if (section.startsWith(LOCAL)) place = localKey(place);
    const read = early.get(place);
    if (read === undefined) return readSection(section, where);
    early.delete(place);
    return read.catch(() => readSection(section, where));
  }

  /**
   * The pointer resting on a row of the tree reads what a press on it opens, so the source's round trip runs while the
   * hand is on its way to the press (the inner-pages pass, 2026-11-12): a file or a directory a press would read from
   * the source, asked once, after the pointer has stood on it a moment, so one swept across the tree asks nothing. The
   * press takes the read under way (`take`). A folder of the checkout's copy is read early too (the big-folder pass:
   * the tab reads a folder when it opens, not the whole tree at once); its files need none.
   */
  const REST_MS = 80;
  let resting: ReturnType<typeof setTimeout> | null = null;
  function restOn(full: string, section: string | null, kind: "file" | "dir") {
    unrest();
    if (section === null || (section.startsWith(LOCAL) && kind === "file") || section.startsWith(MADE)) return;
    const place = section.startsWith(LOCAL) ? localKey(dirKey(full)) : kind === "file" ? fileKey(full) : dirKey(full);
    if (early.has(place) || (kind === "dir" ? asked.has(full) || listings[full] !== undefined : hasDrawnFile(at, section) || full === shown)) return;
    resting = setTimeout(() => {
      resting = null;
      if (!early.has(place)) askEarly(section, place);
    }, REST_MS);
  }
  function unrest() {
    if (resting !== null) clearTimeout(resting);
    resting = null;
  }
  $effect(() => unrest);

  /** Asks for `section` now, for the listing that names `place` later. */
  function askEarly(section: string, place: string): Promise<ViewSection | undefined> {
    const read = readSection(section);
    // A wrong guess fails unheard; the listing's own section is read instead.
    read.catch(() => {});
    early.set(place, read);
    return read;
  }

  function readDir(dir: string, section: string): Promise<readonly TreeEntry[] | null> {
    if (listings[dir] !== undefined) return Promise.resolve(listings[dir]!);
    const pending = dirReads.get(dir);
    if (pending !== undefined) return pending;
    if (asked.has(dir)) return Promise.resolve(null);
    asked.add(dir);
    const mine = generation;
    const read = take(section, dirKey(dir))
      .then(
        (got) => {
          if (mine !== generation) return null;
          const block = got?.blocks[0];
          if (dir === "" && block?.type === "tree") {
            sourceTop = block.commit ?? null;
            sourceTopHeld = got === undefined || !heldBefore(got) ? null : (readAtOf.get(got) ?? null);
            topHeld = sourceTopHeld;
            topFailed = null;
          }
          if (dir === "" && block?.type === "tree" && settleLocal(block)) return listings[dir] ?? null;
          const entries = block?.type === "tree" ? block.entries : [];
          listings = { ...listings, [dir]: entries };
          if (block?.type === "tree" && block.read_alone) readAlone = true;
          if (block?.type === "tree" && block.truncated) cutDirs = { ...cutDirs, [dir]: { shown: block.entries.length, url: block.url } };
          if (dir === "") pathsSection = disk !== null ? localId(disk.head, "paths", "") : block?.type === "tree" ? (block.paths ?? null) : null;
          return entries;
        },
        (error) => {
          // The checkout's copy stands where the source cannot answer.
          if (mine === generation && !(dir === "" && local !== null)) treeFailed = ipcErrorMessage(error);
          return null;
        },
      )
      .finally(() => {
        if (dirReads.get(dir) === read) dirReads.delete(dir);
      });
    dirReads.set(dir, read);
    return read;
  }

  // A new branch is a new tree, and so is the working tree at another `HEAD`.
  const diskHead = $derived(disk?.head ?? null);
  $effect(() => {
    void at;
    void diskHead;
    generation += 1;
    sourceTop = null;
    sourceTopHeld = null;
    topHeld = null;
    topFailed = null;
    unkept = null;
    fileBehind = null;
    asked = new Set();
    dirReads = new Map();
    early = new Map();
    listings = {};
    treeFailed = null;
    pathsSection = null;
    local = null;
    readAlone = false;
    cutDirs = {};
    movedNote = null;
    movedFrom = null;
    untrack(() => {
      // Rule 3 (ADR-0046): a new branch clears every graft; the address's comes back by rule 1.
      grafts.clear();
      if (disk !== null) {
        readDir("", localId(disk.head, "dir", ""));
        return;
      }
      readLocal(at, generation);
      readDir("", "files");
    });
  });

  // A fetch behind the checkout's read landed (ADR-0041): the checkout can draw the tree now, and where the source drew it
  // first at the same commit, it takes over, so the next folder opens from the clone and not from the forge (the
  // big-folder pass, 2026-11-13: a page opened while the clone was behind kept reading every folder from the forge).
  $effect(() => {
    const where = at;
    const listen = untrack(() => ports.listen) ?? ((event, handler) => windowListen(event, handler));
    let live = true;
    let stop: (() => void) | null = null;
    void listen(EVENTS.checkoutFetched, ({ payload }) => {
      const fetched = payload as Fetched;
      if (!live || fetched.entity_id !== where) return;
      const held = untrack(() => local);
      if (held === null) readLocal(where, generation);
      else if (held.commit !== fetched.commit) void rereadLocal();
    }).then(
      (unlisten) => {
        if (live) stop = unlisten;
        else unlisten();
      },
      () => {},
    );
    return () => {
      live = false;
      stop?.();
    };
  });

  // The directories above the file the address names open.
  $effect(() => {
    if (path !== null) for (const dir of ancestors(path)) open.add(dir);
  });

  // Folder renderers (ADR-0044): the saved list, once, and which folders of this tree those holding a file glob take.
  /** The saved list has answered: a renderer it does not name is gone, not unread. */
  let foldersRead = $state(false);
  $effect(() => {
    void folders.ensure().then(
      () => (foldersRead = true),
      () => {},
    );
  });
  /** The section the source lists every path in, where it is the source's (a clone's tree reads at the clone). */
  const sourcePaths = $derived(pathsSection !== null && !pathsSection.startsWith(LOCAL) ? pathsSection : null);
  let marks = $state.raw<ReadonlyMap<string, ReadonlySet<string>>>(new Map());
  /**
   * Where every render of this tree reads (ux29, `render/read-at.ts`): the working tree on disk where it is chosen, else
   * the clone's commit. The folder renders, *Run again*, the marks, and (`fileReadAt`) every file's renderer read it.
   */
  const readFrom = $derived(renderFrom(at, repoId, disk, local?.commit ?? null, sourcePaths));
  $effect(() => {
    const [from, holders] = [readFrom, folders.list.some((r) => r.holds.length > 0)];
    if (!holders || (from.commit === null && from.paths === null)) return;
    let live = true;
    folderMarks(from.entityId, from.commit, from.paths).then(
      (found) => {
        if (!live) return;
        marks = markSets(found);
        noteMarks(repoId, marks);
      },
      () => {},
    );
    return () => {
      live = false;
    };
  });
  /**
   * The renderer the folder at `full` gets (ux26): its pick, else the first that takes it; the tree row's link. None inside
   * a generated folder (ADR-0046).
   */
  const folderRendererOf = (full: string) => (inGraft(full) ? undefined : rendererFor(full, folders.list, marks, folderPicks.of(repoId, full)));
  /** Several renderers take the folder and none was picked: its glyph opens a menu to pick one (ux26, ruling 10). */
  const folderAsks = (full: string) => folderPicks.of(repoId, full) === null && renderersFor(full, folders.list, marks).length > 1;
  /** The glyph's menu, open for one folder. */
  let pickFor = $state<{ folder: string; opener: HTMLElement } | null>(null);
  let pickOpen = $state(false);
  /** Choosing in the glyph's menu: the pick is kept for this folder, and the folder opens drawn by it. */
  function pickRenderer(folder: string, by: FolderRenderer) {
    pickOpen = false;
    void folderPicks.set(repoId, repoId, folder, by.id).catch(() => {});
    location.hash = renderLink(by, folder);
  }
  onMount(() => void folderPicks.ensure().catch(() => {}));
  const savedRenderer = (id: string) => folders.list.find((r) => r.id === id) ?? null;
  /** A folder's glyph and *Render with*: the generated folder's address for a folder kind, the drawing's for the rest. */
  const renderLink = (by: { id: string; output: string }, folder: string) =>
    by.output === "folder" ? renderedHash(repoId, by.id, folder) : folderRenderHash(repoId, by.id, folder);

  // ---- Generated folders in the tree: a graft (ADR-0046) ----

  /**
   * The address's generated folder, normalised (no redirect, no history entry): a `render/` address whose renderer
   * makes a folder of files is its `rendered` landing, and a `rendered/` one whose renderer does not is the drawing's.
   * A renderer not read yet is taken as the address says; one the saved list no longer names is the drawing's, which
   * says so.
   */
  const renderedNow = $derived.by((): FolderRenderAt | null => {
    if (renderedAt !== null) {
      const by = savedRenderer(renderedAt.renderer);
      if (by !== null ? by.output !== "folder" : foldersRead) return null;
      return renderedAt;
    }
    if (folderRender !== null) return savedRenderer(folderRender.renderer)?.output === "folder" ? folderRender : null;
    return null;
  });
  /** The folder drawn in the file's place by a single-output renderer (ADR-0044), as before. */
  const singleNow = $derived(renderedNow !== null ? null : (folderRender ?? renderedAt));
  const renderedBy = $derived(singleNow === null ? null : savedRenderer(singleNow.renderer));
  /** The renderers the folder drawn offers to switch to: those that take it, and the one drawing it. */
  const folderChoices = $derived.by(() => {
    if (singleNow === null || renderedBy === null) return [];
    const taking = renderersFor(singleNow.folder, folders.list, marks);
    return taking.some((r) => r.id === renderedBy.id) ? taking : [renderedBy, ...taking];
  });
  // The folder drawn opens in the tree, with the folders above it.
  $effect(() => {
    if (singleNow === null || singleNow.folder === "") return;
    for (const dir of ancestors(singleNow.folder)) open.add(dir);
    open.add(singleNow.folder);
  });

  /** A real folder shown with a generated folder's rows in place of its own: tab state, by folder. */
  interface Graft {
    folder: string;
    renderer: string;
    token: string | null;
    index: MadeIndex | null;
    state: "made" | "running" | "none" | "failed";
  }
  const grafts = new SvelteMap<string, Graft>();
  /** The generated folders this tab has read, by token (the last four), and the last token of each renderer and folder. */
  const madeKept = new Map<string, MadeIndex>();
  const lastMade = new Map<string, string>();
  const graftKey = (renderer: string, folder: string) => `${renderer}\u0000${folder}`;
  function keepMade(index: MadeIndex) {
    madeKept.delete(index.token);
    madeKept.set(index.token, index);
    while (madeKept.size > 4) madeKept.delete(madeKept.keys().next().value!);
  }
  /** Whether `full` is inside a graft's generated rows (the grafted folder's own row is not). */
  const inGraft = (full: string) => grafts.size > 0 && [...grafts.keys()].some((folder) => full !== folder && underFolder(full, folder));
  /** The graft holding `full` and its path there, where its generated folder holds that file. */
  function madeAt(full: string): { graft: Graft; rel: string } | null {
    for (const graft of grafts.values()) {
      if (graft.index === null || !underFolder(full, graft.folder) || full === graft.folder) continue;
      const rel = graft.folder === "" ? full : full.slice(graft.folder.length + 1);
      if (graft.index.has(rel)) return { graft, rel };
    }
    return null;
  }
  /** A generated folder's folder row as a right-click reads it (ADR-0060 amended 2026-11-25): a folder of the kept folder. */
  function madeDirThing(full: string): Thing | null {
    for (const graft of grafts.values()) {
      if (graft.index === null || full === graft.folder || !underFolder(full, graft.folder)) continue;
      const rel = graft.folder === "" ? full : full.slice(graft.folder.length + 1);
      return { kind: "made", repoId, renderer: graft.renderer, folder: graft.folder, rel, dir: true, line: null };
    }
    return null;
  }
  /** A file's address: the generated one where a graft holds it, else the repository's. */
  const hrefOf = (full: string) => {
    const made = grafts.size === 0 ? null : madeAt(full);
    return made === null ? fileHash(repoId, full) : renderedHash(repoId, made.graft.renderer, made.graft.folder, made.rel);
  };
  const lineHrefOf = (full: string, n: number) => {
    const made = grafts.size === 0 ? null : madeAt(full);
    return made === null ? lineHash(repoId, full, n) : renderedHash(repoId, made.graft.renderer, made.graft.folder, made.rel, { line: n });
  };
  const placeHrefOf = (full: string, at: string) => {
    const made = grafts.size === 0 ? null : madeAt(full);
    return made === null ? placeHash(repoId, full, at) : renderedHash(repoId, made.graft.renderer, made.graft.folder, made.rel, { place: at });
  };

  // Rule 1: the address's generated folder turns its graft on, and opens it and the folders above it. Rule 3: a new
  // branch clears every graft first (`at` is read here, after the new-branch effect). A graft never sits under another.
  $effect(() => {
    void at;
    const now = renderedNow;
    if (now === null) return;
    untrack(() => {
      for (const folder of [...grafts.keys()]) {
        if (folder !== now.folder && (underFolder(folder, now.folder) || underFolder(now.folder, folder))) grafts.delete(folder);
      }
      const had = grafts.get(now.folder);
      if (had === undefined || had.renderer !== now.renderer) {
        const token = lastMade.get(graftKey(now.renderer, now.folder)) ?? null;
        const index = token === null ? null : (madeKept.get(token) ?? null);
        grafts.set(now.folder, { folder: now.folder, renderer: now.renderer, token, index, state: index === null ? "running" : "made" });
      }
      for (const dir of ancestors(now.folder)) open.add(dir);
      if (now.folder !== "") open.add(now.folder);
    });
  });
  // Rule 2: an address inside a grafted folder's real tree turns that graft off: a real file under it, or a rendering
  // of a real folder under it.
  $effect(() => {
    const real = path;
    const drawnFolder = singleNow?.folder ?? null;
    untrack(() => {
      for (const folder of [...grafts.keys()]) {
        if ((real !== null && underFolder(real, folder)) || (drawnFolder !== null && underFolder(drawnFolder, folder))) grafts.delete(folder);
      }
    });
  });
  // A generated file's folders open, as a real file's do.
  $effect(() => {
    if (madePath !== null) for (const dir of ancestors(madePath)) open.add(dir);
  });

  /** The address's run (ADR-0046): asked while shown, as `TfFolderRender` asks for a drawing. */
  const madeRun = new FolderRun(
    () =>
      renderedNow === null
        ? null
        : { ...readFrom, renderer: renderedNow.renderer, command: "", folder: renderedNow.folder, start: shownPage() },
    untrack(() => folderPorts),
  );
  // The generated folders this tab keeps, for a command run on one (ADR-0060 amended 2026-11-25): *Run…*, *Run again*
  // and the right-click menu's rows take the token from here. Left as known when the tab goes, without its `look`: the
  // backend says when it no longer holds one.
  $effect(() => {
    const kept = [...grafts.values()].flatMap((g) => (g.index === null ? [] : [{ renderer: g.renderer, folder: g.folder, token: g.index.token, dir: g.index.dir }]));
    for (const k of kept) oneoffs.keepMade(repoId, k.renderer, k.folder, { token: k.token, dir: k.dir, look: () => (renderedNow?.folder === k.folder && renderedNow.renderer === k.renderer ? lookOnce() : Promise.resolve()) });
    return () => {
      for (const k of kept) oneoffs.keepMade(repoId, k.renderer, k.folder, { token: k.token, dir: k.dir });
    };
  });

  /** The address's run asked again with `look`, once: a token the backend no longer held is read back from its store. */
  async function lookOnce(): Promise<void> {
    const now = renderedNow;
    if (now === null) return;
    const from = readFrom;
    await folderPorts
      .render({ entityId: from.entityId, renderer: now.renderer, folder: now.folder, commit: from.commit, paths: from.paths, ask: "look", ...(from.lane ? { lane: from.lane } : {}) })
      .catch(() => {});
  }
  const notHeld = (cause: unknown) => typeof cause === "object" && cause !== null && (cause as { code?: unknown }).code === "not_found";

  /** A generated folder's tree as the tab's index: kept by token, read once, and once more after a `look`. */
  async function readMade(token: string): Promise<MadeIndex> {
    const kept = madeKept.get(token);
    if (kept !== undefined) return kept;
    let tree: MadeTree;
    try {
      tree = await madePorts.tree(token);
    } catch (cause) {
      if (!notHeld(cause)) throw cause;
      await lookOnce();
      tree = await madePorts.tree(token);
    }
    const index = madeIndex(tree, token, (kind, rel) => madeId(token, kind, rel));
    keepMade(index);
    return index;
  }

  // The run answered: the graft takes its state, and a new generated folder's rows (read first, then swapped in one
  // write with the scroll held on a row that stays, ADR-0046's re-run).
  $effect(() => {
    const view = madeRun.view;
    const now = renderedNow;
    if (now === null || view === null) return;
    untrack(() => {
      const graft = grafts.get(now.folder);
      if (graft === undefined || graft.renderer !== now.renderer) return;
      const drawn = view.drawn !== null && view.drawn.kind.kind === "folder" ? view.drawn : null;
      const state: Graft["state"] = view.running !== null ? "running" : view.failure !== null && view.failure.why !== "stopped" ? "failed" : drawn !== null ? "made" : "none";
      if (drawn === null) {
        // Nothing kept any more (evicted, cleared): the rows go once no run is going.
        const gone = view.running === null;
        grafts.set(now.folder, { ...graft, state, ...(gone ? { token: null, index: null } : {}) });
        return;
      }
      if (graft.token === drawn.token && graft.index !== null) {
        if (graft.state !== state) grafts.set(now.folder, { ...graft, state });
        return;
      }
      const folder = now.folder;
      readMade(drawn.token).then(
        (index) => {
          const held = grafts.get(folder);
          if (held === undefined || held.renderer !== now.renderer) return;
          lastMade.set(graftKey(now.renderer, folder), index.token);
          swapIn(folder, { ...held, token: index.token, index, state });
        },
        () => {
          const held = grafts.get(folder);
          if (held !== undefined && held.index === null) grafts.set(folder, { ...held, state: "none" });
        },
      );
    });
  });

  /**
   * Put `next` in the tree in one write. The first row in view outside the graft (else the first inside it the new tree
   * holds, else the band) keeps its place, on a first landing as on a re-run (Fable, 2026-11-20: rows above the band
   * never move, and with the band scrolled above the view nothing in view does): rows are keyed by path, so a file both
   * runs made keeps its node, and the scroll is set so the anchor's top is where it was.
   */
  function swapIn(folder: string, next: Graft) {
    const box = tree;
    if (box === null || !box.isConnected) {
      grafts.set(folder, next);
      return;
    }
    const inside = (p: string) => p !== folder && underFolder(p, folder);
    const relOf = (p: string) => (folder === "" ? p : p.slice(folder.length + 1));
    const rowsNow = () => [...box.querySelectorAll<HTMLElement>("[data-path]")];
    heldWrite(() => grafts.set(folder, next), {
      rows: rowsNow,
      top: () => box.getBoundingClientRect().top,
      choose: (drawnRows) =>
        drawnRows.find((el) => !inside(el.dataset["path"]!)) ??
        drawnRows.find((el) => {
          const p = el.dataset["path"]!;
          return !p.endsWith(BAND) && (next.index!.has(relOf(p)) || next.index!.listingOf(relOf(p)) !== undefined);
        }) ??
        drawnRows.find((el) => el.dataset["path"] === `${folder}${BAND}`),
      idOf: (row) => row.dataset["path"]!,
      same: (path) => {
        const find = () => rowsNow().find((el) => el.dataset["path"] === path);
        const row = find();
        if (row !== undefined) return row;
        treeWin.reveal(rows.findIndex((r) => r.path === path));
        flushSync();
        return find();
      },
      scrollBy: (_row, px) => (box.scrollTop += px),
    });
  }

  /** *Real files*: the graft goes; at its own address, the folder's README or the repository's landing opens. */
  function realFiles(folder: string) {
    grafts.delete(folder);
    const now = renderedNow;
    if (now !== null && now.folder === folder) {
      const readme = pickDefaultFile(listings[folder] ?? []);
      location.hash = readme === null ? repoHash(repoId) : fileHash(repoId, join(folder, readme));
    }
    flushSync();
    if (folder !== "") [...(tree?.querySelectorAll<HTMLElement>("[data-path]") ?? [])].find((el) => el.dataset["path"] === folder)?.focus();
  }

  /** A generated row's classes: the rail down the rows at its grafted folder's icon (`tf-mrtop` for the top folder). */
  const madeClass = (made: number | undefined) => (made === undefined ? "" : `tf-made tf-mr${made < 0 ? "top" : Math.min(made, 8)}`);

  /** The grafts as the tree reads them: a graft whose run has made nothing yet holds no rows, its band alone. */
  const grafted = $derived(
    [...grafts.values()].map((graft) => ({
      folder: graft.folder,
      dirs: graft.index?.dirs ?? [""],
      listingOf: (dir: string) => (graft.index === null ? (dir === "" ? [] : undefined) : graft.index.listingOf(dir)),
      files: graft.index?.files ?? [],
    })),
  );
  /** The working tree's changes laid over `HEAD`'s listings (`diskListings`): a new list re-lays them, nothing read again. */
  const realListings = $derived(
    disk === null ? listings : diskListings(listings, disk.marks, (full) => diskId(disk.head, full, disk.stamp), (full) => localId(disk.head, "dir", full)),
  );
  /**
   * The listings the tree draws: the real ones, with each graft's rows in its folder's place. The graft goes over the
   * working tree's changes, never under them (ux29): a changed file of a grafted folder is no row among its generated
   * ones, which pushed every row under it down when the run's files landed.
   */
  const treeListings = $derived(grafts.size === 0 ? realListings : graftedListings(realListings, grafted));
  /** How a path stands in the working tree, or `M` for a file the checkout changed while a branch is shown. */
  const markOf = (full: string): WorkingMark | undefined => (disk !== null ? disk.marks.get(full) : changed.has(full) ? "M" : undefined);
  const MARK_WORDS: Record<WorkingMark, string> = { M: "Changed in your checkout", A: "Added in your working tree", D: "Deleted in your working tree" };
  const bands = $derived(grafts.size === 0 ? undefined : new Set(grafts.keys()));

  // ---- A generated file (ADR-0046) ----

  /** What begins every section id the tab makes for a generated folder: as `LOCAL`, a control character. */
  const MADE = "\u0001made\u0000";
  const madeId = (token: string, kind: "dir" | "file", rel: string) => `${MADE}${token}\u0000${kind}\u0000${rel}`;
  function parseMade(section: string): { token: string; kind: string; rel: string } | null {
    const [token, kind, rel] = section.slice(MADE.length).split("\u0000");
    return token === undefined || kind === undefined || rel === undefined ? null : { token, kind, rel };
  }
  /** The generated file a section names, read by its token; its path in the block is the tree's, so its links resolve there. */
  async function readMadeSection(section: string): Promise<ViewSection | undefined> {
    const named = parseMade(section);
    if (named === null || named.kind !== "file") return undefined;
    const graft = [...grafts.values()].find((g) => g.token === named.token);
    const full = graft === undefined ? named.rel : join(graft.folder, named.rel);
    let block: ViewBlock;
    try {
      block = await madePorts.file(named.token, named.rel);
    } catch (cause) {
      if (!notHeld(cause)) throw cause;
      await lookOnce();
      block = await madePorts.file(named.token, named.rel);
    }
    const placed = block.type === "file" ? { ...block, path: full } : block;
    return { id: section, title: "Files", count: null, deferred: false, blocks: [placed] };
  }
  /** The generated file drawn: its token, its graft's folder and its path there; `null` for a repository's file. */
  let fileMade = $state<{ token: string; folder: string; rel: string } | null>(null);
  const madePath = $derived(renderedNow !== null && addressPath !== null ? join(renderedNow.folder, addressPath) : null);
  /** The address's generated folder in the made bar: its maker's name, the renderers that take the folder. */
  const madeName = $derived(renderedNow === null ? "" : (savedRenderer(renderedNow.renderer)?.name ?? renderedNow.renderer));
  const madeChoices = $derived.by(() => {
    if (renderedNow === null) return [];
    const by = savedRenderer(renderedNow.renderer);
    const taking = renderersFor(renderedNow.folder, folders.list, marks);
    return by === null || taking.some((r) => r.id === by.id) ? taking : [by, ...taking];
  });
  const madeShown = $derived(renderedNow === null ? null : (grafts.get(renderedNow.folder)?.index ?? null));
  /** The address's run goes, or the generated folder it answered is not in the tree yet. */
  const madeBusy = $derived.by(() => {
    const view = madeRun.view;
    if (renderedNow === null || view === null || view.running !== null) return renderedNow !== null;
    const drawn = view.drawn?.kind.kind === "folder" ? view.drawn : null;
    return drawn !== null && grafts.get(renderedNow.folder)?.token !== drawn.token;
  });
  /** The landing's file: a README, an index page, the only file (`pickMadeDefault`). */
  const madeDefault = $derived.by(() => {
    if (renderedNow === null) return null;
    const top = grafts.get(renderedNow.folder)?.index?.listingOf("");
    const pick = top === undefined ? null : pickMadeDefault(top);
    return pick === null ? null : join(renderedNow.folder, pick);
  });

  // Every open directory is read once its parent is.
  $effect(() => {
    for (const dir of open) {
      // A generated folder's listings are in its index: nothing is read (ADR-0046).
      if (inGraft(dir)) continue;
      const entry = entryOf(dir);
      if (entry?.kind === "dir" && entry.section !== null) readDir(dir, entry.section);
    }
  });

  // A link to a file below directories not read yet asks for each of them
  // and the file at once (#2244), by the scheme its source declares (#2298);
  // the file draws as soon as it answers, and the tree fills in as its
  // listings arrive.
  $effect(() => {
    const where = at;
    const target = path;
    const declared = treeSections;
    if (target === null) return;
    return untrack(() => {
      if (listings[parentOf(target)] !== undefined) return;
      guessGone = false;
      const likely = likelySections(target, declared);
      if (likely === null) {
        guessGone = true;
        return;
      }
      for (const [dir, section] of Object.entries(likely.dirs))
        if (!asked.has(dir) && listings[dir] === undefined && !early.has(dirKey(dir))) askEarly(section, dirKey(dir));
      let live = true;
      const asking = askEarly(likely.file, fileKey(target));
      // Answered, it is spent: a later open of the file reads it again.
      const spent = () => {
        if (early.get(fileKey(target)) === asking) early.delete(fileKey(target));
      };
      asking.then(
        (read) => {
          spent();
          if (!live || where !== at || shown !== target) return;
          if (file !== null && file.path === target) return;
          drawFile(read, fileSection ?? GUESSED);
        },
        // Its directory's listing says whether there is such a file; one no listing holds has no directory to say so.
        () => {
          spent();
          if (live && where === at && shown === target) guessGone = true;
        },
      );
      return () => {
        live = false;
      };
    });
  });

  // The landing names no file: its README is asked of the source beside the top listing and the checkout's read, as a
  // deep link's file is (the inner-6x pass, 2026-11-15: asked once the listing had named it, it was a second round of the
  // forge, 130 ms of a landing's 330 at 6x; the ux14 Windows pass, 2026-11-16: asked once the checkout had said it holds
  // no copy, a second round of IPC, about 90 ms of a landing's 372 at 6x on the PC). Where the checkout holds a copy, the
  // copy draws the README and the guess goes unread: one read of the store, and the read behind it, spent for the round.
  // A Markdown README is the default `pickDefaultFile` takes first; where the listing names another file, or none, the
  // guess goes unread and the listing's own section is read.
  // A press on the repository's link asked the same guess before the page was built (`readLandingAhead`, the ux16 overs
  // pass): taken where the listing came first and names it, so the README draws with the listing, not a round after it.
  const LANDING_GUESS = LANDING_README;
  $effect(() => {
    const declared = treeSections;
    if (path !== null || renderedNow !== null) return;
    if (listings[""] !== undefined) {
      // The listing names its own default: a guess it did not take goes, so no later open of that file takes a read from now.
      untrack(() => {
        if (shown !== LANDING_GUESS) early.delete(fileKey(LANDING_GUESS));
        else if (!early.has(fileKey(LANDING_GUESS))) {
          const pressed = landingGuess(at);
          if (pressed !== null && !hasDrawnFile(at, pressed)) askEarly(pressed, fileKey(LANDING_GUESS));
        }
      });
      return;
    }
    untrack(() => {
      const likely = likelySections(LANDING_GUESS, declared);
      if (likely !== null && !early.has(fileKey(LANDING_GUESS)) && !hasDrawnFile(at, likely.file)) askEarly(likely.file, fileKey(LANDING_GUESS));
    });
  });

  const shown = $derived(renderedNow !== null ? (madePath ?? madeDefault) : (path ?? pickDefaultFile(listings[""] ?? [])));

  const MISSING = "\u0000missing";

  /**
   * The section that opens the file shown, once its directory is read;
   * `missing` where the directory holds no such file.
   */
  const fileSection = $derived.by((): string | null => {
    if (shown === null) return null;
    // A directory on the way that its parent's listing does not hold: the file cannot be there, and its own listing never comes.
    for (const dir of ancestors(shown)) {
      if (dir !== "" && guessGone && treeListings[dir] === undefined && treeListings[parentOf(dir)] !== undefined && entryOf(dir) === undefined) return MISSING;
    }
    if (treeListings[parentOf(shown)] === undefined) return null;
    const entry = entryOf(shown);
    return entry === undefined || entry.section === null || entry.kind === "dir" ? MISSING : entry.section;
  });
  /** The section the file drawn was read through; the file drawn stays, dimmed, while the next one is read. */
  let drawnSection: string | null = null;
  /** `drawnSection` of a file a deep link's guess drew before its listing named its section. */
  const GUESSED = "\u0000guessed";

  function drawFile(read: ViewSection | undefined, section: string) {
    const block = read?.blocks[0];
    file = block?.type === "file" ? block : null;
    const was = movedFrom;
    movedFrom = null;
    movedNote =
      was !== null && file !== null && file.path === was.path && was.sha !== null && file.sha !== was.sha
        ? `${branch ?? "This branch"} moved on ${sourceName(source)} since the last sync, and this file changed with it: the newest is shown.`
        : null;
    drawnSection = section;
    drawnRead = read;
    const made = section.startsWith(MADE) ? parseMade(section) : null;
    const madeIn = made === null ? undefined : [...grafts.values()].find((g) => g.token === made.token);
    fileMade = made === null || madeIn === undefined ? null : { token: made.token, folder: madeIn.folder, rel: made.rel };
    if (file !== null) keepFile(section, read, file.path);
    fileReading = false;
    fileBehind = null;
    fileFailed = null;
    draft = null;
    settleCommit(file);
  }

  // The file, once its directory has said which section opens it; a deep
  // link's early read that drew it already stands.
  $effect(() => {
    const section = fileSection;
    const where = at;
    // Drawn already, by a deep link's early read or before a step away and back; or the checkout's tree took over from
    // the source's at the commit the file was read at, so it is the same file (the big-folder pass, 2026-11-13).
    const named = section?.startsWith(LOCAL) ? parseLocal(section) : null;
    const held = untrack(() => file);
    if (named !== null && named.kind === "file" && held !== null && held.path === named.full && held.commit === named.commit) {
      drawnSection = section;
      fileReading = false;
      fileFailed = null;
      return;
    }
    if (section !== null && section === untrack(() => drawnSection) && untrack(() => file) !== null) {
      fileReading = false;
      fileFailed = null;
      return;
    }
    // A deep link's guess drew this file before its listing named the section: it stands for it, where it stands at the
    // tree's commit. A guess read at the commit before a sync does not stand for the clone's tree at the commit after it
    // (the forge-waits pass, 2026-11-13: a page opened after a sync kept the file before it).
    const guessed = untrack(() => file);
    const guessAt = untrack(() => local?.commit ?? null) ?? sourceTop;
    if (
      section !== null &&
      section !== MISSING &&
      drawnSection === GUESSED &&
      guessed?.path === untrack(() => shown) &&
      !(typeof guessed?.commit === "string" && guessAt !== null && guessed.commit !== guessAt)
    ) {
      drawnSection = section;
      keepFile(section, drawnRead, untrack(() => shown) ?? "");
      fileReading = false;
      fileFailed = null;
      return;
    }
    fileFailed = null;
    // Waiting for the directory that says which section opens the file; with no file to show, nothing is drawn.
    const showing = untrack(() => shown) !== null;
    // The file drawn is this one at a commit before the tree's (a sync or a push moved the branch): it stays drawn,
    // undimmed, saying from when it is, until the read at the new commit replaces it (the forge-waits pass, 2026-11-13).
    const before = untrack(() => file);
    const treeAt = untrack(() => local?.commit ?? null) ?? sourceTop;
    const behind =
      section !== null &&
      section !== MISSING &&
      before !== null &&
      before.path === untrack(() => shown) &&
      typeof before.commit === "string" &&
      treeAt !== null &&
      before.commit !== treeAt;
    // A re-run's new generated folder (ADR-0046): the file drawn stays, undimmed, until its new read replaces it in place.
    const madeAgain = section !== null && section.startsWith(MADE) && (untrack(() => drawnSection)?.startsWith(MADE) ?? false) && before?.path === untrack(() => shown);
    fileReading = showing && !behind && !madeAgain;
    // The clone answers in a few milliseconds: only a read of the source is said to be waited on.
    fileBehind = behind && !section.startsWith(LOCAL) ? { heldAt: (drawnRead && readAtOf.get(drawnRead)) ?? new Date().toISOString(), failed: null } : null;
    if (!showing) {
      file = null;
      drawnSection = null;
    }
    if (section === null) return;
    if (section === MISSING) {
      fileReading = false;
      file = null;
      drawnSection = null;
      fileFailed = `There is no file ${untrack(() => shown)} on ${untrack(() => branch) ?? "this branch"}.`;
      return;
    }
    let live = true;
    const drawnBefore = drawnFile(where, section);
    if (drawnBefore !== undefined) {
      drawFile(drawnBefore, section);
      return;
    }
    take(section, fileKey(untrack(() => shown) ?? ""), where).then(
      (read) => {
        if (live && !(file !== null && drawnSection === section)) drawFile(read, section);
      },
      (error) => {
        if (!live) return;
        fileReading = false;
        // The file knobas drew stays, saying the source did not answer; nothing is read again until the next look.
        if (fileBehind !== null) {
          fileBehind = { ...fileBehind, failed: ipcErrorMessage(error) };
          return;
        }
        file = null;
        drawnSection = null;
        fileFailed = ipcErrorMessage(error);
      },
    );
    return () => {
      live = false;
    };
  });

  /** What the header says of a file drawn from a commit before the tree's: from when it is, and what is being read. */
  function behindLine(behind: { heldAt: string; failed: string | null }, commit: string | null): string {
    const when = ago(behind.heldAt, new Date());
    const read = `As knobas read it ${when === "just now" ? "a moment ago" : when}${commit === null ? "" : `, at ${commit.slice(0, 7)}`}.`;
    return behind.failed === null ? `${read} Checking ${sourceName(source)}…` : `${read} ${sourceName(source)} did not answer: ${behind.failed}`;
  }

  /**
   * A directory read failed before the file's section was known: no answer is
   * coming, so the file pane neither waits on skeletons nor stays dimmed; the
   * tree draws the error.
   */
  const fileStranded = $derived(treeFailed !== null && fileSection === null);

  /**
   * **Pipelines** (#2264): each file's steps by path, for as long as the tab lives; none while editing. A pipeline
   * runs in the backend over the file's bytes at its commit; what it finished as is drawn in the file's place, by
   * the renderer its name takes (`events.json.gz` through gunzip is `events.json`). Until it answers, and when a
   * step fails, the file is drawn as read.
   */
  const pipes = new SvelteMap<string, PipeStep[]>();
  /**
   * The named pipeline the file's pattern opens it through (#2265, `defaultPipeline`), read from the app's copy
   * each time: an edit in Settings changes what runs. Edited in the bar, the edit (in `pipes`) stands instead.
   */
  const fromDefault = $derived(file === null || editing || fileMade !== null ? null : defaultPipeline(file.path, defaults.list, pipelines.list));
  const steps = $derived(file === null || editing ? null : (pipes.get(file.path) ?? fromDefault?.pipeline.steps ?? null));
  /** What a closed bar held, by path: *Pipeline* brings the steps back, as the reader built them. */
  const closedPipes = new SvelteMap<string, PipeStep[]>();
  /** The panel the reader opened on this file, which *Close* or `Esc` puts away before `Esc` leaves the page. */
  const pipeOpened = $derived(file !== null && !editing && pipes.has(file.path) ? file.path : null);
  let pipeFace = $state<HTMLButtonElement | null>(null);
  let suggestFace = $state<HTMLButtonElement | null>(null);

  function closePipe(at: string) {
    const held = pipes.get(at);
    if (held !== undefined && held.length > 0) closedPipes.set(at, held);
    pipes.delete(at);
  }
  const shownDefault = $derived(
    file !== null && fromDefault !== null && !pipes.has(file.path) ? { name: fromDefault.pipeline.name, pattern: fromDefault.pattern } : null,
  );

  async function savePipeline(path: string, name: string, pattern: string) {
    const chain = $state.snapshot(pipes.get(path) ?? []);
    try {
      const stored = await pipelines.save(savedAs(pipelines.list, name, chain));
      const id = stored.find((p) => p.name.toLowerCase() === name.toLowerCase())?.id;
      if (id === undefined) throw new Error(`${name} was not stored`);
      await defaults.save(withPipeline(defaults.list, pattern, id));
      pipes.delete(path);
    } catch (cause) {
      push({ text: `Could not save the pipeline: ${ipcErrorMessage(cause)}`, tone: "err" });
      throw cause;
    }
  }

  /** *Save pipeline…* (#2983): the bar's steps saved by a name alone, with the renderer drawing their output. */
  async function savePipelineNamed(path: string, name: string) {
    const chain = $state.snapshot(pipes.get(path) ?? []);
    try {
      await pipelines.save(savedAs(pipelines.list, name, chain, renderer?.id ?? null));
      push({ text: `Saved as ${name}.` });
    } catch (cause) {
      push({ text: `Could not save the pipeline: ${ipcErrorMessage(cause)}`, tone: "err" });
      throw cause;
    }
  }

  /**
   * **Suggestion chips** (#2265): with no pipeline on the file (none added, none a default), bytes that look gzip,
   * zstd or base64 offer their unwrap step, and text whose bytes are not UTF-8 offers Windows-1252 (#2841); it is
   * never applied until clicked. *Not now* puts it away for the tab. A binary file's head is read through the byte
   * read (kept by sha) only where no renderer reads its bytes; a text file's whole bytes only where its text shows
   * U+FFFD, a byte UTF-8 did not read. Such a text file waits for that read before its first draw (`offerReading`), so
   * the line comes with the file and never pushes it down (`just moves`' `offer-charset`); a read that fails offers
   * nothing. The same file read again at a new commit stays drawn while its bytes are read.
   */
  const notNow = new SvelteSet<string>();
  let sniffed = $state.raw<{ key: string; file: string; bytes: Uint8Array | null } | null>(null);
  $effect(() => {
    const read = sniffRead;
    const key = sniffAt;
    // A file nothing else draws from its bytes: a PDF or an image reads its own (and a PDF past its cap none).
    if (read === null || key === null || steps !== null || renderer?.input === "bytes") return;
    if (untrack(() => sniffed?.key) === key) return;
    let live = true;
    // A binary file's head is enough for its magic bytes; a text file's offer weighs all of them.
    const keepAll = untrack(() => file !== null && !file.binary);
    const which = untrack(() => sniffedFile);
    read().then(
      (bytes) => {
        if (live) sniffed = { key, file: which, bytes: keepAll ? bytes : bytes.slice(0, 8) };
      },
      () => {
        if (live) sniffed = { key, file: which, bytes: null };
      },
    );
    return () => {
      live = false;
    };
  });
  /** Whether the file could show an offer at all: no pipeline on it, not edited, not made, not put away. */
  const offerable = $derived(file !== null && !editing && fileMade === null && steps === null && ports.piped !== undefined && !notNow.has(file.path));
  const suggested = $derived.by(() => {
    if (file === null || !offerable) return null;
    const read = sniffed !== null && sniffed.key === sniffAt ? sniffed.bytes : null;
    return suggestion(file, read);
  });
  let piped = $state<{ path: string; run: PipeRun } | null>(null);
  let piping = $state(false);
  let pipeRefused = $state<string | null>(null);
  $effect(() => {
    const read = file;
    const chain = steps;
    const run = ports.piped;
    if (read === null || chain === null || chain.length === 0 || run === undefined) {
      piped = null;
      piping = false;
      pipeRefused = null;
      return;
    }
    if (untrack(() => piped?.path) !== read.path) piped = null;
    let live = true;
    piping = true;
    run(at, read.path, fileReadAt(untrack(() => disk), read.path, read.commit ?? null), $state.snapshot(chain)).then(
      (answer) => {
        if (!live) return;
        piped = { path: read.path, run: answer };
        piping = false;
        pipeRefused = null;
      },
      (cause: unknown) => {
        if (!live) return;
        piped = null;
        piping = false;
        pipeRefused = ipcErrorMessage(cause);
      },
    );
    return () => {
      live = false;
    };
  });
  /** The run that answered for the file open now; another file's, until the effect above clears it, is not. */
  const ran = $derived(piped !== null && file !== null && piped.path === file.path ? piped.run : null);
  const pipeFailure = $derived(ran !== null && ran.outcome === "failed" ? ran.failure : null);
  /**
   * What a byte read of the file open now is keyed by: where it was read (the entity, the path, the commit it was read
   * at or the checkout), or a generated file's token. Each read below (the whole text, the bytes, the offer's, the
   * JAR's) takes it where it reads at all, so two reads of one file share a key.
   */
  const readKey = $derived(
    file === null
      ? null
      : fileMade !== null
        ? JSON.stringify(["made", fileMade.token, fileMade.rel])
        : bytesKey(at, file.path, fileReadAt(disk, file.path, file.commit ?? null), disk),
  );
  /**
   * **A text file past the source's cut** (spec #2234 story 16): Gitea's file view stops at 10,000 lines or 1 MB, so
   * such a file is read whole through the byte read (#2256, up to `BYTES_CAP`) at the commit it was read at, and the
   * windowed viewer draws all of it. Until the bytes answer, or where they cannot be read, the cut stands and says so.
   */
  const wholeAt = $derived(
    file === null || file.binary || !file.truncated || file.size > BYTES_CAP || (ports.fileBytes === undefined && fileMade === null)
      ? null
      : readKey,
  );
  let whole = $state<{ key: string; text: string } | null>(null);
  $effect(() => {
    const key = wholeAt;
    const read = ports.fileBytes;
    if (key === null || untrack(() => whole?.key) === key) return;
    const [entityId, path, commit] = JSON.parse(key) as [string, string, string | null];
    const reading = entityId === "made" ? madePorts.fileBytes(path, commit ?? "") : read === undefined ? null : read(entityId, path, commit);
    if (reading === null) return;
    let live = true;
    reading.then(
      (bytes) => {
        if (live) whole = { key, text: new TextDecoder().decode(bytes) };
      },
      () => {},
    );
    return () => {
      live = false;
    };
  });
  /** The file as read, whole where the byte read answered for a cut one. */
  const shownFile = $derived(file !== null && whole !== null && whole.key === wholeAt ? { ...file, text: whole.text, truncated: false } : file);

  /** The file as it is drawn: the pipeline's output where it finished, else the file as read. */
  const drawn = $derived.by((): FileBlock | null => {
    if (shownFile === null) return null;
    if (steps === null || steps.length === 0 || ran === null || ran.outcome !== "done") return shownFile;
    return { ...shownFile, ...pipedFile(ran) };
  });

  /** How many lines the header says: counted, not split, so a file drawn rendered never splits its text (the ux30 end gate). */
  const linesSaid = $derived(drawn === null || drawn.binary ? 0 : countLines(drawn.text));


  /** What takes the file and what it opens with (#2254, #2263): the default for its pattern, else the registry's first. */
  const opened = $derived.by(() => {
    if (drawn === null) return null;
    if (fileMade === null) return openWith(drawn, allRenderers(), defaults.list);
    // A generated file (ADR-0046): a page opens as one after the person's own defaults. A JAR opens in the JAR view,
    // its archive read from the generated folder (`folder_render_archive_open`); with no archive reads it stays binary.
    return openWith(drawn, allRenderers(), [...defaults.list, ...MADE_DEFAULTS]);
  });
  /** What *Open in…* opens in an API client while the file is drawn by the API explorer (ux31). */
  let specOpener = $state<SpecOpener | null>(null);
  /** The renderer picked in the switcher per file, for as long as the tab lives (#2263). */
  const picks = new SvelteMap<string, string>();
  /** What draws the file now: the one picked, else the default. */
  const renderer = $derived.by((): Renderer | null => {
    if (opened === null || drawn === null) return null;
    const picked = picks.get(drawn.path);
    return opened.offered.find((r) => r.id === picked) ?? opened.renderer;
  });
  const drawAs = $derived(renderer?.id ?? null);
  /** The pattern *Make default* writes: the one that chose the default, unless broader than the file's extension. */
  const switchPattern = $derived(drawn === null || opened === null ? "" : makeDefaultPattern(opened, drawn.path));

  async function makeDefault(path: string, chosen: Renderer) {
    if (await saveAsDefault((list) => defaults.save(list), defaults.list, switchPattern, chosen)) picks.delete(path);
  }

  /** What is typed into *Find in file*: it stays as the reader moves between files (#2299). */
  let typed = $state("");

  /**
   * Another file opens at its top. The shell's one scroller (`.tf-main`) is shared by every file, so without this a
   * file opened from the tree started at the depth the last one was read to: a PDF below its first page, a short file
   * at its end. A re-read of the same file, and a link to a line (the effect below), leave the scroll be.
   */
  const shownPage = pageVisible();
  // A generated folder's files are the person's to open (*Open in…*), and an editor outside knobas may save one
  // (#2513): back in the window, or the page shown again, its run looks again (a look starts nothing), so the backend
  // holds them to what it kept and the made bar says they changed.
  onFocusWhileShown(shownPage, () => {
    if (madeRun.view?.drawn?.kind.kind === "folder") madeRun.look();
  });
  let fileview = $state<HTMLElement | null>(null);
  /** Source's `<pre class="tf-code">` when the file is drawn as Source (`TfFileDraw`), else `null` (#2894). */
  let sourceCode = $state<HTMLElement | null>(null);
  let openedPath: string | null = null;
  $effect(() => {
    const opening = file?.path ?? null;
    if (opening === null || opening === openedPath) return;
    openedPath = opening;
    const view = untrack(() => fileview);
    const main = view?.closest(".tf-main");
    if (!view || !main || untrack(() => line) !== null || !shownPage()) return;
    const toTop = () => {
      // The tree's sticky top (`code.css`, `.tf-ftreebox`): the file's top comes to rest beside the tree's.
      const above = view.getBoundingClientRect().top - main.getBoundingClientRect().top - 12;
      if (above < 0) main.scrollTop += above;
    };
    if (typeof ResizeObserver === "undefined") return void toTop();
    // After the frame's layout, before its paint (an observer's first call): read in the task that builds the file, it laid
    // the page out half built, and the rest of the build laid it all out again (the inner-6x pass, 2026-11-15).
    // It ends itself: a cleanup on the effect's next run (the same file read again) would drop the scroll it is owed.
    const once = new ResizeObserver(() => {
      once.disconnect();
      if (view.isConnected && shownPage()) toTop();
    });
    once.observe(view);
  });


  /** Why the file shown cannot be edited, `null` where it can. */
  const notEditable = $derived(
    file === null
      ? null
      : disk !== null
        ? `Edit commits to ${sourceName(source)}. Open the file in your editor to change it here`
      : file.binary
        ? "A binary file is not edited here"
        : file.truncated
          ? "The file is longer than knobas shows, so it is not edited here"
          : file.sha === null
            ? "The source did not say which version of the file this is, so a commit could not be checked against it"
            : null,
  );
  const editable = $derived(file !== null && notEditable === null);

  /** The editor's text, `null` until the reader types: the file as read. */
  let draft = $state<string | null>(null);
  const text = $derived(draft ?? file?.text ?? "");
  let committing = $state(false);

  // Leaving the edit drops what was typed, as *Cancel* does.
  $effect(() => {
    if (!editing) draft = null;
  });

  function openCommit() {
    if (file === null || text === file.text) {
      push({ text: "Nothing changed yet." });
      return;
    }
    committing = true;
  }

  /** The file's commit echo, while the file read is still the blob it was made against. */
  const queued = $derived.by(() => {
    if (file === null || branch === null || fileMade !== null) return null;
    const echo = echoOn(repoId, commitKind(branch, file.path));
    return echo !== null && echo.base === file.sha ? echo : null;
  });

  /** A read of `read` drops the file's commit echo once the source holds a newer blob. */
  function settleCommit(read: FileBlock | null) {
    const on = untrack(() => branch);
    if (read === null || on === null) return;
    settleEchoes(repoId, (echo) => echo.kind === commitKind(on, read.path) && echo.base !== read.sha);
  }

  // The refresh after the commit, or a run of its source's end, reads the
  // file again (#2105); what the reader typed stays.
  $effect(() => untrack(() => watchEchoes(REPO_FILES, () => void rereadFile(), { listen: ports.listen })));

  /** `top`: read the top too; `false` where the tree's own read of it is on its way (a refresh reads it once, not twice). */
  function rereadFile(top = true): Promise<unknown> {
    const section = fileSection;
    const where = at;
    if (section === null || section === MISSING) return Promise.resolve();
    // The file a commit made is at the branch's new tip: the top says which.
    if (top) void rereadTop();
    // A file kept under the section that names its commit (`keepFile`) cannot have changed: a branch that moved names
    // another section in the top read again, and the file is read there. Reading it again here asked the source on every
    // run's end, and a page opened meanwhile waited on it (the WSL block, 2026-11-14: 0.2 to 2.2 s on Gitea).
    if (hasDrawnFile(where, section)) return Promise.resolve();
    // Nor can the clone's file at its commit (the hover-lag pass, 2026-11-16): read again on every run's end and every
    // return, it was drawn again whole, its lines coloured again and a README's every image read again. Nor a generated one.
    if (section.startsWith(LOCAL) || section.startsWith(MADE)) return Promise.resolve();
    forgetDrawnFiles(where);
    return readSection(section, where).then(
      (read) => {
        if (section !== fileSection || where !== at) return;
        const block = read?.blocks[0];
        if (block?.type !== "file") return;
        keepFile(section, read, block.path);
        file = block;
        settleCommit(block);
      },
      // The file keeps what it drew; the next read tries again.
      () => {},
    );
  }

  // A refresh of the page reads every directory drawn and the file again,
  // over what the tab drew; what the reader typed stays.
  onRefreshed(
    () => refreshed,
    () => Promise.all([rereadTree(), rereadFile(false)]),
  );

  /**
   * The top directory again (#2241, #2242): where its sections name a new
   * commit, the branch moved, and the tree is read again at it -- the open
   * directories by the sections the new top names, the file by its new
   * section once its directory answers, drawn over what the tab shows.
   */
  function rereadTop(): Promise<unknown> {
    const mine = generation;
    // The working tree is the checkout's `HEAD` and git's list over it: no source's top to read; a new list re-lays it.
    if (disk !== null) return Promise.resolve();
    return readSection("files").then(
      (read) => {
        const block = read?.blocks[0];
        if (mine !== generation || block?.type !== "tree") return;
        // The commit the source's tree stands at now, which a clone's tree must stand at to take over (the big-folder
        // pass, 2026-11-13: the first answer can be the app's kept read at the commit before a push).
        const was = sourceTop;
        sourceTop = block.commit ?? null;
        sourceTopHeld = read === undefined || !heldBefore(read) ? null : (readAtOf.get(read) ?? null);
        topHeld = sourceTopHeld;
        topFailed = null;
        if (settleLocal(block)) return;
        const before = (listings[""] ?? []).map((entry) => entry.section).join("\u0000");
        if (block.entries.map((entry) => entry.section).join("\u0000") !== before) {
          generation += 1;
          asked = new Set([""]);
          early = new Map();
          listings = { "": block.entries };
          pathsSection = block.paths ?? null;
        }
        // The clone may hold the new commit already (a fetch behind an earlier read): its tree takes over if so.
        if (sourceTop !== was) readLocal(at, generation);
      },
      // The tree keeps what it drew.
      () => {},
    );
  }

  // The app read the top directory again behind its answer, and it moved (#2242).
  $effect(() => {
    const where = at;
    const listen = untrack(() => ports.listen) ?? ((event, handler) => windowListen(event, handler));
    let live = true;
    let stop: (() => void) | null = null;
    void listen(EVENTS.viewFresh, ({ payload }) => {
      const fresh = payload as ViewFresh;
      if (!live || fresh.entity_id !== where || fresh.section !== "files") return;
      if (fresh.failed) topFailed = fresh.failed;
      else void rereadTop();
    }).then(
      (unlisten) => {
        if (live) stop = unlisten;
        else unlisten();
      },
      // No bridge to hear it on (a test without `listen`): nothing is told.
      () => {},
    );
    return () => {
      live = false;
      stop?.();
    };
  });

  /**
   * Whether `section` names where the folder `dir` stands: the clone's at a commit, or a listing's of the source at
   * one. A folder read through it cannot have changed, as a file kept by such a section cannot (`keepFile`); one read
   * by its path alone may have.
   */
  function standsAt(section: string, dir: string): boolean {
    if (section.startsWith(LOCAL)) return true;
    return treeSections != null && section !== `${treeSections.dir}${dir}`;
  }

  const sameEntries = (a: readonly TreeEntry[], b: readonly TreeEntry[]) =>
    a.length === b.length && a.every((entry, i) => entry.name === b[i]!.name && entry.kind === b[i]!.kind && entry.section === b[i]!.section && entry.size === b[i]!.size);

  /**
   * A refresh's read of the tree: its top, which is where a branch that moved shows (`rereadLocal`, `rereadTop`), and
   * nothing under it that stands at a commit (the hover-lag pass, 2026-11-16). Every folder read so far was read
   * again, one read each, and each answer drew the whole tree again, on every run's end of the repository's source
   * and every return to the page: with 300 folders opened over an hour that was 301 reads and 301 walks of 4,000
   * rows, 2.3 s of a sixth-speed main thread, and a pointer on the tree waited 1.5 s for its hover (9.8 s at 600
   * folders). A folder read by its path alone (a source that names no commit) is still read again, and the answers
   * are drawn once, together, and only where one differs from what is drawn.
   */
  function rereadTree(): Promise<unknown> {
    const mine = generation;
    if (disk !== null) return Promise.resolve();
    const reads: Promise<unknown>[] = [rereadLocal(), rereadTop()];
    const byPath: Promise<readonly [string, TreeEntry[]] | null>[] = [];
    for (const dir of Object.keys(listings)) {
      if (dir === "" || inGraft(dir)) continue;
      const section = entryOf(dir)?.section;
      if (section == null || standsAt(section, dir)) continue;
      byPath.push(
        readSection(section).then(
          (read) => {
            const block = read?.blocks[0];
            return block?.type === "tree" ? ([dir, block.entries] as const) : null;
          },
          // The directory keeps what it drew.
          () => null,
        ),
      );
    }
    if (byPath.length > 0)
      reads.push(
        Promise.all(byPath).then((answers) => {
          if (mine !== generation) return;
          const moved = answers.filter((answer) => answer !== null && !sameEntries(listings[answer[0]] ?? [], answer[1]));
          if (moved.length > 0) listings = { ...listings, ...Object.fromEntries(moved as (readonly [string, TreeEntry[]])[]) };
        }),
      );
    return Promise.all(reads);
  }

  /** A Markdown file's relative images, read at the commit the file was (#2256); one function per file and `at`. */
  const imageRead = $derived.by(() => {
    const read = ports.fileBytes;
    const entityId = at;
    const fileAt = file?.commit ?? null;
    // On the working tree a changed or added image is read from disk (ux29).
    const onDisk = disk;
    const commitOf = (path: string) => fileReadAt(onDisk, path, fileAt);
    // A generated file's images: its siblings' bytes by the token, else the repository's (ADR-0046).
    if (fileMade !== null) {
      return (path: string) => {
        const made = madeAt(path);
        if (made !== null && made.graft.token !== null) return madePorts.fileBytes(made.graft.token, made.rel);
        return read === undefined ? Promise.reject(new Error(`${path} cannot be read`)) : read(entityId, path, commitOf(path));
      };
    }
    return read === undefined ? null : (path: string) => read(entityId, path, commitOf(path));
  });
  /**
   * A file's bytes, at the commit it was read at (#2256), for the renderer that reads bytes (an image, a PDF,
   * #2260): every binary file, and a file the source read as text that such a renderer draws (an ASCII-only PDF has
   * no NUL in its head, so the source calls it text). Keyed by what it reads, so a re-read of the same file hands the
   * renderer the same function and it reads nothing again.
   */
  const bytesAt = $derived(file === null || !(file.binary || renderer?.input === "bytes") ? null : readKey);
  const bytesRead = $derived(bytesReader(bytesAt));
  /** The byte read for a key `bytesAt` or `sniffAt` made. */
  function bytesReader(key: string | null): (() => Promise<Uint8Array>) | null {
    const read = ports.fileBytes;
    if (key !== null && fileMade !== null) {
      const [, token, rel] = JSON.parse(key) as [string, string, string];
      return () => madePorts.fileBytes(token, rel);
    }
    if (key === null || read === undefined) return null;
    const [entityId, path, commit] = JSON.parse(key) as [string, string, string | null];
    return () => read(entityId, path, commit);
  }
  /**
   * What the viewer's offer reads (#2265, #2841): a binary file's bytes where they are read anyway, else a text file's
   * where its text shows U+FFFD, a byte UTF-8 did not read; `null` for any other file, which reads nothing more. A
   * generated file is offered nothing, so its text is never read again for it.
   */
  const sniffAt = $derived(bytesAt ?? (file === null || file.binary || fileMade !== null || !file.text.includes("\uFFFD") ? null : readKey));
  const sniffRead = $derived(sniffAt === bytesAt ? bytesRead : bytesReader(sniffAt));
  /** Which file a read for the offer is of, whatever commit: the repository's entity and the path. */
  const sniffedFile = $derived(file === null ? "" : JSON.stringify([at, file.path]));
  /** A text file's own byte read for the offer (#2841) has not answered yet, on its first draw: the file waits for it. */
  const offerReading = $derived(
    offerable && sniffAt !== null && sniffAt !== bytesAt && sniffRead !== null && sniffed?.key !== sniffAt && sniffed?.file !== sniffedFile,
  );
  /**
   * The JAR view's reads for the archive shown (ux19), bound to where it was read: keyed by what they read, so a
   * re-read of the same file hands the view the same reads and it reads nothing again.
   */
  const jarAt = $derived(file === null || drawAs !== "jar" ? null : readKey);
  const jarPorts = $derived.by((): JarPorts | null => {
    const reads = ports.archive;
    if (jarAt === null || reads === undefined) return null;
    if (fileMade !== null) {
      // A generated archive (ADR-0046): listed from the generated folder, then read by its handle as any archive.
      const [, token, rel] = JSON.parse(jarAt) as [string, string, string];
      const list = madePorts.archive;
      return list === undefined ? null : { ...reads, open: () => list(token, rel) };
    }
    const [entityId, path, commit] = JSON.parse(jarAt) as [string, string, string | null];
    return { ...reads, open: () => reads.open(entityId, path, commit) };
  });
  /** A relative link in a Markdown file: the file here, at its line where it names one. */
  const fileLink = (to: string, at: number | null) => (at === null ? hrefOf(to) : lineHrefOf(to, at));
  /** A file of the repository at a place inside it (ux18): where an OpenAPI spec's ref into another file opens. */
  const placeLink = (to: string, at: string | null) => (at === null ? hrefOf(to) : placeHrefOf(to, at));
  /** *Copy link* on an operation of a spec (ux18): the address that opens the file at it. */
  async function copyPlace(path: string, at: string, label: string) {
    try {
      await navigator.clipboard.writeText(placeHrefOf(path, at));
      push({ text: `Copied link to ${label}`, subject: "copy-place" });
    } catch (cause) {
      push({ text: `Could not copy: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  function toggle(dir: string, all = false) {
    if (!all) {
      if (open.has(dir)) open.delete(dir);
      else open.add(dir);
      return;
    }
    if (open.has(dir)) {
      for (const k of prefixDescendants(open, dir)) open.delete(k);
      return;
    }
    const mine = generation;
    const isLocal = disk !== null || local !== null;
    const dirChildren = (d: string): string[] | undefined => {
      const list = treeListings[d];
      return list === undefined ? undefined : list.filter((e) => e.kind === "dir").map((e) => join(d, e.name));
    };
    open.add(dir);
    void expandLazy(dir, {
      nodeCap: TREE_EXPAND_CAP,
      fetchCap: isLocal ? LOCAL_FETCH_CAP : LAZY_FETCH_CAP,
      alive: () => mine === generation && open.has(dir),
      cached: dirChildren,
      fetch: async (d) => {
        if (inGraft(d) || grafts.has(d)) return dirChildren(d) ?? [];
        const entry = entryOf(d);
        if (entry?.kind !== "dir" || entry.section === null) return [];
        await readDir(d, entry.section);
        return dirChildren(d);
      },
      open: (d) => {
        open.add(d);
      },
    });
  }

  // ---- Go to file and the tree's keys (#2311) ----

  /** What is typed into *Go to file*. */
  let goTyped = $state("");
  let goField = $state<HTMLInputElement | null>(null);
  let tree = $state<HTMLElement | null>(null);
  /** Every file at the commit, as the source's whole tree answered, by the section it was read through. */
  let every = $state<{ section: string; paths: string[]; truncated: boolean } | null>(null);
  let everyReading = $state(false);
  let everyFailed = $state<string | null>(null);

  /** The whole tree, once: read when *Go to file* is first used at this commit, kept by the app by its sha. */
  function readEvery() {
    const section = pathsSection;
    const where = at;
    if (section === null || every?.section === section || everyReading) return;
    everyReading = true;
    everyFailed = null;
    readSection(section, where).then(
      (read) => {
        everyReading = false;
        if (where !== at || section !== pathsSection) return;
        const block = read?.blocks[0];
        every = block?.type === "tree" ? { section, paths: block.entries.map((entry) => entry.name), truncated: block.truncated } : { section, paths: [], truncated: false };
      },
      (error) => {
        everyReading = false;
        if (where === at) everyFailed = ipcErrorMessage(error);
      },
    );
  }

  // The commit moved (another branch, a push): the next use reads its whole tree.
  $effect(() => {
    void pathsSection;
    if (untrack(() => goTyped.trim()) !== "") untrack(readEvery);
  });

  /** The files the directories read so far hold: what is searched without a whole tree. */
  const known = $derived(
    Object.entries(listings).flatMap(([dir, entries]) => entries.filter((entry) => entry.kind !== "dir" && entry.section !== null).map((entry) => join(dir, entry.name))),
  );
  const searched = $derived(every !== null && every.section === pathsSection ? every : null);
  const going = $derived(goTyped.trim() !== "");
  /** Every path Go to file looks through: the whole tree once read, the directories read so far meanwhile. */
  const goPaths = $derived.by(() => {
    const paths = searched?.paths ?? known;
    return grafts.size === 0 ? paths : graftedPaths(paths, grafted);
  });
  /**
   * Go to file ranks the paths through the app's ranking (#2532), best first, the first {@link GO_TO_FILE_SHOWN}
   * drawn. A tree past what the app ranks (`MOST_RANKED`) keeps Go to file's own word ranking (`goToFile`).
   */
  const samePath = (path: string) => path;
  const NO_PATHS: string[] = [];
  const goOrder = heldOrder<string>("repo-go-to-file");
  const goRanked = $derived(going && goPaths.length <= MOST_RANKED);
  $effect(() => {
    if (!goRanked) return void goOrder.ask("", NO_PATHS, samePath);
    goOrder.ask(goTyped, goPaths, samePath);
  });
  const goFound = $derived(!going ? NO_PATHS : goRanked ? goOrder.rows(goTyped, goPaths, samePath).slice(0, GO_TO_FILE_SHOWN) : goToFile(goPaths, goTyped));
  const goMarking = $derived(goRanked ? goOrder.typed(goTyped, goPaths) : goTyped);

  /** The repository's paths at the commit, as a set: what a path in an XML file is tried against (the XML view, section 13). */
  const pathSet = $derived(searched === null ? null : new Set(searched.paths));
  /** What the XML view reads of the repository's files. */
  const docFiles = $derived.by(() => {
    const set = pathSet;
    const read = imageRead;
    return {
      has: (p: string) => (set === null ? null : p === "" ? true : set.has(p)),
      ask: () => readEvery(),
      open: (p: string) => goAcross(hrefOf(p), p.slice(p.lastIndexOf("/") + 1)),
      bytes: (p: string) => (read === null ? Promise.reject(new Error(`${p} cannot be read`)) : read(p)),
    };
  });

  /**
   * Every path at the commit, as a promise: what the schema explorer's index reads (its design, section 15), only when
   * a reference is not found beside its file. The same read *Go to file* makes, kept the same way.
   */
  function allPaths(): Promise<readonly string[]> {
    if (searched !== null) return Promise.resolve(searched.paths);
    const section = pathsSection;
    const where = at;
    if (section === null) return Promise.resolve(known);
    return readSection(section, where).then((read) => {
      const block = read?.blocks[0];
      const paths = block?.type === "tree" ? block.entries.map((entry) => entry.name) : [];
      if (where === at && section === pathsSection && every?.section !== section) every = { section, paths, truncated: block?.type === "tree" ? block.truncated : false };
      return paths;
    });
  }
  /** Another synced repository's file as text, at its branch's tip: a schema found or pointed to there. */
  function otherText(other: string, p: string): Promise<string | null> {
    const read = ports.fileBytes;
    if (read === undefined) return Promise.resolve(null);
    return read(other, p, null).then((bytes) => new TextDecoder().decode(bytes), () => null);
  }
  /** The other synced repositories' `.xsd` files that declare a namespace (the XSD design, section 16, step 6). */
  function declaringElsewhere(namespace: string): Promise<Elsewhere[]> {
    return filesDeclaring(namespace).then((list) => elsewhereOf(repoId, list), () => []);
  }
  /**
   * What `textRead` stands on, where it does not move: the commit the file was read at, or on the working tree its head
   * and git's list's stamp. The XML view's check keeps its schema's set whole by it (`xsd-kept.ts`); `null` where the
   * reads move (no commit) or are a generated file's.
   */
  const schemaKeep = $derived.by(() => {
    const commit = file?.commit ?? null;
    const onDisk = disk;
    if (fileMade !== null || (commit === null && onDisk === null)) return null;
    return { scope: JSON.stringify([repoId, at, onDisk === null ? null : "disk"]), at: JSON.stringify([commit, onDisk?.head ?? null, onDisk?.stamp ?? null]) };
  });
  /** A file of the repository as text, at the commit shown: a schema's other files. */
  const textRead = $derived.by(() => {
    const read = imageRead;
    const utf8 = new TextDecoder();
    return (p: string): Promise<string | null> => (read === null ? Promise.resolve(null) : read(p).then((bytes) => utf8.decode(bytes), () => null));
  });
  /** The XML view's schema check: the repository's files as text, what was pointed to, and what opens a schema. */
  const docSchema = $derived<FileDrawRepo["schema"]>({
    read: textRead,
    paths: allPaths,
    pointed: () => xsdLocations().then((l) => l.pointed, () => []),
    on: () => xmlCheck().then((c) => c.on, () => true),
    readOther: otherText,
    elsewhere: declaringElsewhere,
    keep: schemaKeep,
    open: (file, at) => goAcross(at === null ? hrefOf(file) : placeHrefOf(file, at), file.slice(file.lastIndexOf("/") + 1)),
  });
  /**
   * The bytes drawn, for the leaf that reads bytes (a PDF, an image): the file's as read, or what its pipeline gave
   * (#2901: a PDF an XPath step and base64 decode took out of a message opens as one).
   * A rendered file's words (a README, a diagram, a command's output) are ⌘F's (Round 17): `TfFileDraw` mounts the bar.
   */
  const drawnBytes = $derived.by(() => {
    if (drawn !== null && drawn !== shownFile && ran !== null && ran.outcome === "done") {
      const done = ran;
      return { read: () => Promise.resolve(pipedBytes(done)), size: drawn.size };
    }
    return file !== null && drawn === shownFile && bytesRead !== null ? { read: bytesRead, size: file.size } : null;
  });
  /** What the file's bytes can do (#2840): the half of `TfFileDraw` that a loose file fills too. */
  const fileFrom: FileDrawFrom = {
    get id() {
      return repoId;
    },
    get sha() {
      return file?.sha ?? null;
    },
    asRead: (drawnNow) => drawnNow === shownFile,
    // The file as the backend reads it where the view draws the file; else what the view draws (a pipeline's answer).
    query: (doc) =>
      doc === shownFile ? jsonQueryOpen({ entityId: at, path: doc.path, commit: fileReadAt(disk, doc.path, file?.commit ?? null) }) : jsonQueryOpen({ text: doc.text }),
    pipeline: (inFile, step) => pipes.set(inFile, [...(steps ?? []), step]),
    get values() {
      const piped = ports.piped;
      if (piped === undefined) return null;
      return (inFile: string) => {
        const entity = at;
        const readAt = fileReadAt(disk, inFile, file?.commit ?? null);
        return { run: (chain: PipeStep[]) => piped(entity, inFile, readAt, chain), save: (chain: PipeStep[], name: string) => entityFilePipedSave(entity, inFile, readAt, chain, name) };
      };
    },
  };
  /** The whole file opened from its head (#2983), and the run it opened with. */
  let headOpened = $state<{ value: LookedAt; how: OpenHow; path: string; ports: NonNullable<ReturnType<NonNullable<FileDrawFrom["values"]>>> } | null>(null);
  /**
   * The whole file as read, from its head, where a pipeline runs: all of its bytes, whatever the bar holds, since its
   * `Take` cuts the file and not what the bar made of it.
   */
  function headParts(): Opens[] {
    const values = fileFrom.values;
    const shown = file;
    if (shown === null || values === null || fileMade !== null) return [];
    const ports = values(shown.path);
    const name = shown.path.slice(shown.path.lastIndexOf("/") + 1);
    const value: LookedAt = { ...wholeText(shown.size, shown.text, !shown.truncated), read: "bytes", name, field: null, length: shown.size, fileName: null, line: null };
    return [{ what: "the file", open: (how) => (headOpened = { value, how, path: shown.path, ports }) }];
  }
  /** The repository as the file's leaves read and move in it (#2581): what needs one, the Code page's own half. */
  const fileRepo: FileDrawRepo = {
    get entity() {
      return at;
    },
    get file() {
      return { path: file?.path ?? "" };
    },
    get path() {
      return path;
    },
    get place() {
      return place;
    },
    get line() {
      return line;
    },
    get images() {
      return imageRead;
    },
    get text() {
      return textRead;
    },
    paths: allPaths,
    readOther: otherText,
    elsewhere: declaringElsewhere,
    get jar() {
      return jarPorts;
    },
    fileLink,
    placeLink,
    hrefOf,
    lineHrefOf,
    placeHrefOf,
    go: (hash, label) => goAcross(hash, label),
    replace: (hash) => replaceAddress(hash),
    copyPlace: (inFile, to, label) => void copyPlace(inFile, to, label),
    source: (inFile) => picks.set(inFile, "source"),
    get files() {
      return docFiles;
    },
    get schema() {
      return docSchema;
    },
  };

  // ---- Text search (ADR-0062) ----

  /** What the tree's search box searches: the files' names (*Go to file*), or their text. */
  let mode = $state<"files" | "text">("files");
  let textField = $state<HTMLInputElement | null>(null);
  /** The tree the tab shows, as *Text search* reads it: the working tree, the clone's commit, or the branch's tip. */
  const textSearch = new TextSearch(
    (...asked) => textPort(...asked),
    () => ({ at, commit: disk !== null ? null : (local?.commit ?? null), working: disk !== null, branch }),
  );
  const texting = $derived(mode === "text");
  /** The tree's own rows and notes are drawn: neither *Go to file*'s answer nor *Text search*'s is in their place. */
  const treeShown = $derived(!texting && !going);

  /** The box searches `next`; its field takes focus. In Zen mode the tree is hidden: it is left first (Z1). */
  function searchBy(next: "files" | "text") {
    if (next === "files" && mode === "text") textSearch.stop();
    mode = next;
    if (zen.shown) flipZen(document.querySelector<HTMLElement>("main.tf-main"), flushSync);
    flushSync();
    (next === "text" ? textField : goField)?.focus();
    if (next === "text") textField?.select();
  }

  // The tree shown moved (another branch, the working tree, a push): what is typed is searched again there.
  $effect(() => {
    void at;
    void disk?.head;
    void disk?.stamp;
    void local?.commit;
    untrack(() => {
      if (mode === "text" && textSearch.asking) textSearch.ask(true);
    });
  });

  // *Search in repository* on a selection (ADR-0062): its words, searched as typed text, file names too.
  $effect(() => {
    const words = takeAsked(repoId);
    if (words === null) return;
    untrack(() => {
      textSearch.typed = words;
      textSearch.caseSensitive = false;
      textSearch.regex = false;
      textSearch.names = true;
      textSearch.ask(true);
      mode = "text";
      // Focus once drawn, outside the effect: `searchBy` flushes, which an effect may not.
      if (shownPage()) void tick().then(() => searchBy("text"));
    });
  });

  $effect(() => () => textSearch.stop());

  function textKeys(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      textSearch.ask(true);
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      tree?.querySelector<HTMLElement>("a")?.focus();
    }
  }

  /** A switch beside the words: flipped, the words are searched again. */
  function flip(which: "caseSensitive" | "regex") {
    textSearch[which] = !textSearch[which];
    textSearch.ask(true);
  }

  function openPath(full: string) {
    goTyped = "";
    location.hash = hrefOf(full);
  }

  function goKeys(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      const first = goFound[0];
      if (first !== undefined) openPath(first);
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      tree?.querySelector<HTMLElement>(going ? "a.tf-gotof" : "[data-path]")?.focus();
    }
  }

  /** The tree's own keys: only while focus is on one of its rows, so a field keeps every key. */
  function treeKeys(event: KeyboardEvent) {
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey || inTextField(event.target)) return;
    if (going || texting) {
      if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
      event.preventDefault();
      const links = [...(tree?.querySelectorAll<HTMLElement>(texting ? "a" : "a.tf-gotof") ?? [])];
      const here = links.indexOf(event.target as HTMLElement);
      if (event.key === "ArrowUp" && here <= 0) (texting ? textField : goField)?.focus();
      else links[event.key === "ArrowDown" ? Math.min(links.length - 1, here + 1) : here - 1]?.focus();
      return;
    }
    // On the tree itself: the row that had focus left the window, and the keys go on from it.
    const from =
      event.target === tree ? focusedPath : event.target instanceof HTMLElement ? (event.target.closest<HTMLElement>("[data-path]")?.dataset["path"] ?? null) : null;
    const move = treeKey(rows, from, event.key);
    if (move === null) return;
    event.preventDefault();
    if ("fold" in move) open.delete(move.fold);
    else if ("unfold" in move) open.add(move.unfold);
    else {
      // A row past the window is drawn first.
      treeWin.reveal(rows.findIndex((row) => row.path === move.focus));
      flushSync();
      const row = [...(tree?.querySelectorAll<HTMLElement>("[data-path]") ?? [])].find((el) => el.dataset["path"] === move.focus);
      row?.focus();
      row?.scrollIntoView?.({ block: "nearest" });
    }
  }

  /**
   * The tree's rows, flat (every listing read, an open directory's entries after it), drawn through a windowed list
   * (the big-folder pass, 2026-11-13): the rows in view and a screenful each side, the rest room above and below, so
   * a folder of ten thousand entries opens in a frame. A row is 24 px (`code.css`, `.tf-ftree a`).
   */
  const rows = $derived(treeRows(treeListings, open, bands));
  /**
   * While a link to a file is still reading the folders on its path, the tree draws down to the first open folder
   * whose listing has not landed, and holds the rows after it: drawn whole as each landed, the root's files came first
   * and the folders above the file opened above them a read later, pushing them down (the final suite's `just moves`,
   * 2026-11-22: 96 px, `older-cascadia-file`). So it still fills in as its folders arrive, but only below what is
   * drawn. Once the path is read (or a folder on it is missing), the tree draws as it reads: an unfold is the reader's.
   */
  let pathDone = false;
  const pathRead = $derived(path === null || fileSection === MISSING || ancestors(path).every((dir) => treeListings[dir] !== undefined));
  const drawnRows = $derived.by(() => {
    if (pathDone || pathRead) {
      pathDone = true;
      return rows;
    }
    const pending = rows.findIndex((row) => row.kind === "dir" && row.open && treeListings[row.path] === undefined);
    return pending < 0 ? rows : rows.slice(0, pending + 1);
  });
  const treeWin = new Windowed<string>({ count: () => (going ? 0 : drawnRows.length), key: (i) => drawnRows[i]!.path, estimate: 24, from: TREE_WINDOW_FROM });
  /** The row that last had focus, while focus is in the tree. */
  let focusedPath: string | null = null;
  function treeFocus(event: FocusEvent) {
    focusedPath = event.target instanceof HTMLElement ? (event.target.closest<HTMLElement>("[data-path]")?.dataset["path"] ?? focusedPath) : focusedPath;
  }
  function treeBlur(event: FocusEvent) {
    // Focus left the tree; a row the window took out of the DOM keeps it (`treeRow`). Chrome tells a focused row's removal
    // as a `focusout` while it is still connected, so whether it went is asked once this task's DOM work is over.
    const to = event.relatedTarget;
    const from = event.target;
    if (to instanceof Node && tree?.contains(to)) return;
    queueMicrotask(() => {
      if (from instanceof Node && from.isConnected && !(document.activeElement !== null && tree?.contains(document.activeElement))) focusedPath = null;
    });
  }
  /** On each drawn row: measured by the window, and where it held focus when the window took it, the tree keeps focus. */
  const treeRow = (path: string) => (node: HTMLElement) => {
    const measured = treeWin.row(path)(node);
    return () => {
      measured();
      // The DOM goes before the teardown. Chrome fixes focus up only at its next rendering update, so the row may still
      // be the active element here; jsdom has dropped it to the body already.
      const active = document.activeElement;
      if (focusedPath === path && (active === node || active === document.body) && tree?.isConnected) tree.focus({ preventScroll: true });
    };
  };

  // ---- An example opened in the XML view (E1): a place of its schema, its own name in the header ----
  /** The element whose example the schema explorer shows as the XML view, from the address; `null` otherwise. */
  const exampleHere = $derived(drawAs === "xsd" && drawn !== null && path === drawn.path ? exampleOfPlace(place) : null);
  /** The header's name and meta: the explorer's, once it has the example; before, the name its held seed makes. */
  const exampleHead = $derived.by(() => {
    if (exampleHere === null || drawn === null) return null;
    const said = exampleShown.head;
    if (said !== null && said.place === place) return said;
    const seed = heldOptions(`${repoId}\n${drawn.path}\n${contentOf(drawn.text, null)}`)?.seed ?? 4711;
    return { place, name: exampleFileName(exampleHere, seed), meta: "Example made by knobas. Not saved.", xml: null };
  });
  async function copyExample(xml: string) {
    try {
      await navigator.clipboard.writeText(xml);
      push({ text: "Copied the example", subject: "copy-example" });
    } catch (cause) {
      push({ text: `Could not copy it: ${cause instanceof Error ? cause.message : String(cause)}`, tone: "err" });
    }
  }
  async function saveExample(name: string, xml: string) {
    try {
      const saved = await xsdSaveExample(name, xml);
      push({ text: `Saved ${saved.slice(saved.lastIndexOf("/") + 1)} to Downloads` });
    } catch (cause) {
      push({ text: `Could not save it: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  // `T` focuses *Go to file* from anywhere on the tab, as the mockup's hint says, never while typing; `Mod+Shift+F` focuses
  // *Text search*.
  $effect(() => {
    const onkey = (event: KeyboardEvent) => {
      // A page or tab keep-alive holds hidden (#2247) takes no keys.
      if (!shownPage()) return;
      if (event.defaultPrevented) return;
      // A dialog or the launcher over the page keeps its keys and its focus.
      const covered = layers.open.some((layer) => layer.kind !== "panel");
      // `Mod+Shift+F` is *Text search*, from a field too: a chord types nothing (ADR-0062).
      if ((event.metaKey || event.ctrlKey) && event.shiftKey && !event.altKey && event.key.toLowerCase() === "f") {
        if (covered) return;
        event.preventDefault();
        searchBy("text");
        return;
      }
      if (event.key !== "t" && event.key !== "T") return;
      if (event.metaKey || event.ctrlKey || event.altKey) return;
      if (inTextField(event.target) || inTextField(document.activeElement)) return;
      if (covered) return;
      event.preventDefault();
      // In Zen mode the tree is hidden: `T` leaves it first, so the key never goes dead (Z1).
      searchBy("files");
    };
    window.addEventListener("keydown", onkey);
    return () => window.removeEventListener("keydown", onkey);
  });
</script>

{#snippet icon(kind: "dir" | "open" | "file")}
  <svg class="tf-ficon" viewBox="0 0 16 16" aria-hidden="true"
    >{#if kind === "dir"}<path d="M2.5 4.5h4l1.5 1.5h5.5v6.5h-11z" />{:else if kind === "open"}<path
        d="M2.5 4.5h4l1.5 1.5h5.5v1.5M2.5 4.5v8h10l1.5-5h-10l-1.5 5"
      />{:else}<path d="M4 2h5l3 3v9H4z M9 2v3h3" />{/if}</svg
  >
{/snippet}

{#snippet listing()}
  <div class="tf-ftrows" {@attach treeWin.list}>
    {#each treeWin.slice(drawnRows) as row (row.path)}
      {@const full = row.path}
      {#if row.kind === "dir"}
        <button
          type="button"
          class="tf-fdir tf-d{Math.min(row.depth, 8)} {madeClass(row.made)}"
          data-path={full}
          data-made={row.made === undefined ? undefined : ""}
          aria-expanded={row.open}
          onpointerenter={() => restOn(full, row.section, "dir")}
          onpointerleave={unrest}
          class:tf-frmarked={folderRendererOf(full) !== undefined}
          aria-current={(singleNow ?? renderedNow)?.folder === full ? "true" : undefined}
          onclick={(event) => toggle(full, isAltClick(event))}
          {@attach row.made === undefined ? undefined : menuThing(() => madeDirThing(full))}
          {@attach treeRow(full)}>{@render icon(row.open ? "open" : "dir")}{row.name}</button
        >
        {#each [folderRendererOf(full)].filter((one) => one !== undefined) as by (by.id)}
          <!-- A folder a folder renderer takes (ADR-0044): its drawing, or its generated folder (ADR-0046), a link of its own beside the row.
               Several renderers take it and none was picked (ux26): a button that opens the menu to pick one. -->
          <span class="tf-frmark"
            >{#if folderAsks(full)}<button
                type="button"
                title="Render {row.name} with…"
                aria-label="Render {row.name} with…"
                aria-haspopup="menu"
                aria-expanded={pickOpen && pickFor?.folder === full}
                onclick={(event) => {
                  pickFor = { folder: full, opener: event.currentTarget };
                  pickOpen = true;
                }}
                ><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.5 3.5h11v9h-11z M2.5 10l3-3 2.5 2.5 2-2 3.5 3.5" /><circle cx="10.5" cy="6" r="1" /></svg></button
              >{:else}<a
              href={renderLink(by, full)}
              title="Render with {by.name}"
              aria-label="Render {row.name} with {by.name}"
              class:tf-on={by.output === "folder" && grafts.get(full)?.renderer === by.id}
              ><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.5 3.5h11v9h-11z M2.5 10l3-3 2.5 2.5 2-2 3.5 3.5" /><circle cx="10.5" cy="6" r="1" /></svg></a
            >{/if}</span
          >
        {/each}
      {:else if row.kind === "file"}
        <a
          href={row.made === undefined ? fileHash(repoId, full) : hrefOf(full)}
          data-path={full}
          data-made={row.made === undefined ? undefined : ""}
          class="tf-d{Math.min(row.depth, 8)} {madeClass(row.made)}"
          class:tf-changed={row.made === undefined && markOf(full) === "M"}
          class:tf-added={row.made === undefined && markOf(full) === "A"}
          class:tf-deleted={row.made === undefined && markOf(full) === "D"}
          aria-current={full === shown && singleNow === null ? "true" : undefined}
          onpointerenter={() => restOn(full, row.section, "file")}
          onpointerleave={unrest}
          title={row.made === undefined && markOf(full) !== undefined ? MARK_WORDS[markOf(full)!] : undefined}
          {@attach treeRow(full)}>{@render icon("file")}{row.name}</a
        >
      {:else if row.kind === "band"}
        {@const folder = bandFolder(full)}
        {@const graft = grafts.get(folder)}
        {@const by = graft === undefined ? null : savedRenderer(graft.renderer)}
        {@const name = by?.name ?? graft?.renderer ?? ""}
        <!-- A generated folder's band (ADR-0046): who made the rows below, and the way back to the real ones. One button. -->
        <button
          type="button"
          class="tf-fband"
          data-path={full}
          title="Show the real files of {folder || title || 'the top folder'}"
          onclick={() => realFiles(folder)}
          {@attach treeRow(full)}
          ><span title={name}
            >{#if graft?.index != null}Made by {name}{:else if graft?.state === "running"}{name} is running…{:else}{name} made nothing{/if}</span
          ><span>Real files</span></button
        >
      {:else}
        <span class="tf-fsub tf-d{Math.min(row.depth, 8)} {madeClass(row.made)}" data-path={full} tabindex="-1" {@attach treeRow(full)}>{@render icon("file")}{row.name}</span>
      {/if}
    {/each}
  </div>
{/snippet}

<div class="tf-repo" {@attach sideWidth("repo-tree")}>
  <TfSideEdge side="repo-tree" />
  <!-- The tree stays beside every file (#2257, the mockup of #2252): its head folds it, its rows scroll inside it. -->
  <aside class="tf-ftreebox">
    <header>
      <!-- What the box searches (ADR-0062): the files' names, `T`, or their text, `Mod+Shift+F`. -->
      <div class="tf-seg" role="group" aria-label="Search by">
        <button type="button" aria-pressed={!texting} title="Go to a file by its name ({keyHint('T')})" onclick={() => searchBy("files")}>Files</button>
        <button
          type="button"
          aria-pressed={texting}
          title="Search the text of every file ({keyHint('⌘⇧F')})"
          onclick={() => {
            searchBy("text");
            if (textSearch.asking && textSearch.found === null) textSearch.ask(true);
          }}>Text</button
        >
      </div>
      <button type="button" class="tf-iconbtn tf-sm" title="Collapse all" disabled={texting || open.size === 0} onclick={() => open.clear()}
        ><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4-3 4 3M4 10l4 3 4-3" /></svg></button
      >
      <div class="tf-ftsearch">
        {#if texting}
          <label class="tf-minif tf-gotofile">
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><circle cx="7" cy="7" r="4.5" /><path d="m10.5 10.5 3 3" /></svg>
            <input
              placeholder="Search text"
              aria-label="Search text"
              title={'Words in the order typed, on one line: xy room finds xy_room and xyRoom. "In quotes" matches as typed.'}
              bind:this={textField}
              value={textSearch.typed}
              oninput={(event) => {
                textSearch.typed = event.currentTarget.value;
                // Typed by hand, the words are text: names were asked for a selection's hand-off alone.
                textSearch.names = false;
                textSearch.ask();
              }}
              onkeydown={textKeys}
              {@attach filterKeys({ aside: true })}
            />
            {#if !textSearch.asking}<kbd>{keyHint("⌘⇧F")}</kbd>{/if}
          </label>
          <span class="tf-fchips">
            <button type="button" aria-pressed={textSearch.caseSensitive} title="Match case (off: an upper-case letter typed matches its case)" aria-label="Match case" onclick={() => flip("caseSensitive")}>Aa</button>
            <button type="button" aria-pressed={textSearch.regex} title="Regular expression" aria-label="Regular expression" onclick={() => flip("regex")}>.*</button>
          </span>
        {:else}
          <label class="tf-minif tf-gotofile">
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><circle cx="7" cy="7" r="4.5" /><path d="m10.5 10.5 3 3" /></svg>
            <input
              placeholder="Go to file"
              aria-label="Go to file"
              bind:this={goField}
              value={goTyped}
              oninput={(event) => {
                goTyped = event.currentTarget.value;
                readEvery();
              }}
              onfocus={readEvery}
              onkeydown={goKeys}
              {@attach filterKeys({ aside: true })}
            />
            {#if !going}<kbd>T</kbd>{/if}
          </label>
        {/if}
      </div>
    </header>
    <!-- A tree drawn from what knobas holds (the sync's stored tree, a read held from before) says from when (ADR-0042). -->
    {#if local === null && treeShown}<TfHeldNote heldAt={topHeld} source={sourceName(source)} failed={topFailed} />{/if}
    <!-- The rows are the links and buttons; the arrow keys move between them (#2311). -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <nav class="tf-ftree" aria-label="Files" tabindex="-1" bind:this={tree} onkeydown={treeKeys} onfocusin={treeFocus} onfocusout={treeBlur}>
      {#if texting && textSearch.asking}
        <TfRepoText search={textSearch} {hrefOf} {lineHrefOf} current={path} />
      {:else if texting}
        <p class="tf-gonote">Search the text of every file {disk !== null ? "in the working tree" : local !== null ? "in your clone's copy of this branch" : "on this branch"}. Words match in the order typed on one line, anything between them: <code>xy room</code> finds <code>xy_room</code> and <code>xyRoom</code>. "in quotes" matches as typed. A word typed in lower case matches every case.</p>
      {:else if going}
        <!-- Go to file's answer in the rows' place (#2311): every path at the commit that holds what is typed. -->
        {#each goFound as found (found)}
          {@const cut = found.lastIndexOf("/") + 1}
          <a class="tf-gotof" href={hrefOf(found)} aria-current={found === shown ? "true" : undefined} onclick={() => (goTyped = "")}
            >{@render icon("file")}<span
              >{#if cut > 0}<span class="tf-pdir"><Marked text={found.slice(0, cut)} typed={goMarking} pairs={goOrder.marks(found, 0, cut)} /></span>{/if}<Marked
                text={found.slice(cut)}
                typed={goMarking}
                pairs={goOrder.marks(found, cut)}
              /></span
            ></a
          >
        {/each}
        {#if everyFailed !== null}
          <p class="tf-gonote">Could not read every path ({everyFailed}); searched the directories opened so far.</p>
        {:else if everyReading && searched === null}
          <p class="tf-gonote">Reading every path… meanwhile the directories opened so far.</p>
        {:else if pathsSection === null}
          <p class="tf-gonote">The source lists no whole tree: searched the directories opened so far.</p>
        {/if}
        {#if goFound.length === 0 && !everyReading}
          <p class="tf-gonote">No file matches “{goTyped.trim()}”. <button type="button" class="tf-linkish" onclick={() => (goTyped = "")}>Clear</button></p>
        {/if}
        {#if searched?.truncated}
          <p class="tf-gonote">The tree is larger than knobas reads at once: searched its first {thousands(searched.paths.length)} files.</p>
        {/if}
      {:else}
        {#if treeFailed !== null}
          <p class="tf-cfail">{treeFailed}</p>
        {/if}
        <TfWaiting phase={waitPhase({ drawn: listings[""] !== undefined || treeFailed !== null, reading: false, failed: false })} columns={1} count={8}>
          {@render listing()}
        </TfWaiting>
      {/if}
    </nav>
    {#if local !== null && treeShown}
      <p class="tf-gonote">
        From your clone at <span class="tf-mono">{local.commit.slice(0, 7)}</span>{local.checked ? `, the same as on ${sourceName(source)}` : ", as of the last sync"}.
      </p>
    {/if}
    <!-- What the source could not list at once says so under the tree, never among its rows (the big-folder pass, 2026-11-13). -->
    {#if unkept !== null && local === null && treeShown}
      <p class="tf-gonote">This branch holds {thousands(unkept)} entries, more than knobas keeps: its folders are read from {sourceName(source)} as they open.</p>
    {/if}
    {#if readAlone && local === null && treeShown}
      <p class="tf-gonote">Folders past this repository's first 20,000 entries are read one at a time.</p>
    {/if}
    {#if treeShown}
      {#each Object.entries(cutDirs).filter(([dir]) => dir === "" || open.has(dir)) as [dir, cut] (dir)}
        <p class="tf-gonote">
          <span class="tf-mono">{dir || title || "The top folder"}</span> shows its first {thousands(cut.shown)} entries; the rest are
          {#if cut.url}<a href={cut.url} onclick={openLink}>on {sourceName(source)}</a>{:else}on {sourceName(source)}{/if}.
        </p>
      {/each}
    {/if}
    {#if listings[""] !== undefined}
      <footer class="tf-ftree-keys"><span><kbd>T</kbd> go to file</span><span><kbd>{keyHint("⌘⇧F")}</kbd> text</span><span><kbd>↑</kbd><kbd>↓</kbd> move</span><span><kbd>←</kbd><kbd>→</kbd> fold</span></footer>
    {/if}
  </aside>
  <div class="tf-fcol">
  {#if path === null && singleNow === null && renderedNow === null && disk !== null}
    <!-- The working tree's line in the last commit's room (2026-11-21): the source's last commit may not be `HEAD`'s. -->
    <div class="tf-lastc tf-wtline">
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M1.75 3.75h4.5l1.5 1.5h6.5v7h-12.5z" /></svg>
      <span class="tf-wtwords">Working tree{#if disk.branch !== null}{" "}on <code class="tf-mono">{disk.branch}</code>{/if}{" "}at <code class="tf-mono">{disk.head.slice(0, 7)}</code>{#if disk.standing}, {disk.standing}{/if}</span>
      <a class="tf-btn tf-sm tf-ghost tf-lastc-all" href={repoHash(repoId, "local")}>Local changes</a>
    </div>
  {:else if path === null && singleNow === null && renderedNow === null}<TfRepoLastCommit {ports} {repoId} {at} {refreshed} />{/if}
  {#if singleNow !== null}
    {#if renderedBy !== null}
      <TfFolderRender
        entityId={readFrom.entityId}
        renderer={renderedBy}
        renderers={folderChoices}
        folder={singleNow.folder}
        onpick={(id) => void folderPicks.set(repoId, repoId, singleNow!.folder, id).catch(() => {})}
        commit={readFrom.commit}
        paths={readFrom.paths}
        lane={readFrom.lane}
        stamp={readFrom.stamp}
        start={shownPage()}
        changedInside={disk === null && [...changed].some((p) => singleNow.folder === "" || p.startsWith(`${singleNow.folder}/`))}
        working={disk === null ? null : changedUnder(disk.marks, singleNow.folder)}
        switchTo={(id) => renderLink(savedRenderer(id) ?? { id, output: "text" }, singleNow.folder)}
        {fileLink}
        {title}
        ports={folderPorts}
        {render}
      />
    {:else if folders.list.length > 0 || listings[""] !== undefined}
      <TfNothingHere message="There is no folder renderer named “{singleNow.renderer}”." href={repoHash(repoId)} action="All files" />
    {/if}
  {:else}
  <div class="tf-fileview" class:tf-fv-oas={drawAs === "openapi" || drawAs === "xsd"} class:tf-fv-doc={drawAs === "xml" || drawAs === "json"} class:tf-fv-jar={drawAs === "jar" && jarPorts !== null} bind:this={fileview}>
    {#if renderedNow !== null}
      {@const graftFolder = renderedNow.folder}
      <TfMadeBar
        folder={graftFolder}
        onpick={(id) => void folderPicks.set(repoId, repoId, graftFolder, id).catch(() => {})}
        {title}
        renderer={renderedNow.renderer}
        name={madeName}
        renderers={madeChoices}
        switchTo={(id) => renderLink(savedRenderer(id) ?? { id, output: "folder" }, graftFolder)}
        view={madeRun.view}
        refused={madeRun.refused}
        elapsed={madeRun.elapsed}
        made={madeShown === null ? null : { files: madeShown.files.length, bytes: madeShown.bytes, leftOut: madeShown.leftOut, leftOutTotal: madeShown.leftOutTotal }}
        changedInside={disk === null && [...changed].some((p) => underFolder(p, graftFolder))}
        working={disk === null ? null : changedUnder(disk.marks, graftFolder)}
        busy={madeBusy}
        onpress={() => madeRun.press()}
        onreal={() => realFiles(graftFolder)}
      >
        {#snippet openIn()}
          <!-- The generated folder's commands run on the folder knobas kept, never on the real one (Fable, 2026-11-25). -->
          <TfRunMenu
            entityId={repoId}
            repo={title || repoId}
            target={{ kind: "made", renderer: renderedNow.renderer, folder: graftFolder, path: "", dir: true, lines: null }}
            {checkout}
            made={{
              renderer: renderedNow.renderer,
              folder: graftFolder,
              dir: madeShown?.dir ?? null,
              files: madeShown?.files.map((f) => f.path) ?? [],
              shown: fileMade !== null && fileMade.token === madeShown?.token ? fileMade.rel : null,
            }}
            lines={() => (fileMade !== null && fileMade.token === madeShown?.token ? selectedLines(sourceCode, getSelection()) : null)}
            priority={2}
          />
          <TfMadeOpenIn
            token={madeShown?.token ?? null}
            dir={madeShown?.dir ?? null}
            file={fileMade !== null && fileMade.token === madeShown?.token ? fileMade.rel : null}
            line={fileMade !== null ? line : null}
          />
        {/snippet}
      </TfMadeBar>
    {/if}
    {#if renderedNow !== null && madeShown === null}
      {@const view = madeRun.view}
      {@const fault = view?.failure ?? null}
      <!-- No generated folder to show yet (ADR-0046): the run's wait, its failure, or a way to start it. -->
      {#if view === null || view.running !== null}
        <div class="tf-empty"><p>Its files show here and in the tree when it ends.</p></div>
      {:else if fault !== null && fault.why !== "stopped"}
        {@const said = failureLines(fault)}
        <div class="tf-fpad">
          <div class="tf-stepfail" role="alert">
            <b>{madeName} could not make this folder.</b>
            <span>{said.line}</span>
            {#if said.stderr !== ""}<pre>{said.stderr}</pre>{/if}
          </div>
        </div>
      {:else}
        <div class="tf-empty">
          <p>{fault?.why === "stopped" ? `${madeName} was stopped.` : `${madeName} has not made this folder yet.`}</p>
          <button type="button" class="tf-btn tf-sm tf-primary" onclick={() => madeRun.press()}>Run {madeName}</button>
        </div>
      {/if}
    {:else if file !== null && editing && editable && branch !== null && !fileReading}
      <header>
        <span class="tf-p">{file.path}</span>
        <span class="tf-chip tf-warn">Editing on <span class="tf-mono">{branch}</span></span>
        <span class="tf-trail">
          <a class="tf-btn tf-sm tf-ghost" href={fileHash(repoId, file.path)}>Cancel</a>
          <button type="button" class="tf-btn tf-sm tf-primary" onclick={openCommit}>Commit change…</button>
        </span>
      </header>
      <div class="tf-banner tf-info">
        <span>The edit is committed to <span class="tf-mono">{branch}</span> on {sourceName(source)}. Your local checkout is never written to.</span>
      </div>
      <TfTextEditor {text} label="Edit {file.path}" onedit={(typed) => (draft = typed)} />
    {:else if shown === null && listings[""] !== undefined}
      <div class="tf-empty"><p>Pick a file in the tree.</p></div>
    {:else if fileSection === MISSING && renderedNow !== null}
      <TfNothingHere
        message="{savedRenderer(renderedNow.renderer)?.name ?? renderedNow.renderer} made no file at this path."
        href={renderedHash(repoId, renderedNow.renderer, renderedNow.folder)}
        action="The folder"
      />
    {:else if fileSection === MISSING}
      <TfNothingHere message="{branch ?? 'This branch'} has no file at this path." href={repoHash(repoId)} action="All files" />
    {:else}
      <TfWaiting phase={waitPhase({ drawn: (file !== null && !offerReading) || fileStranded, reading: fileReading && !fileStranded, failed: fileFailed !== null })} error={fileFailed} failClass="tf-fpad" shape="lines">
      {#if file !== null}
      {@const cut = file.path.lastIndexOf("/") + 1}
      {#if exampleHead !== null}
      {@const ex = exampleHead}
      <!-- An example opened in the XML view (E1): its own name after the schema's path, and the file actions an unsaved
           document has. Nothing of the schema's file (Render as, Pipeline, Open in, Edit) stands for it. -->
      <header class="tf-exhead">
        <span class="tf-p"><span class="tf-pdir">{file.path}{" › "}</span>{ex.name}</span>
        <span class="tf-dim tf-small tf-fmeta" title={ex.meta}>{ex.meta}</span>
        <span class="tf-trail">
          <button type="button" class="tf-btn tf-sm" disabled={ex.xml === null} onclick={() => ex.xml !== null && void copyExample(ex.xml)}>Copy</button>
          <button type="button" class="tf-btn tf-sm" disabled={ex.xml === null} onclick={() => ex.xml !== null && void saveExample(ex.name, ex.xml)}>Save to Downloads</button>
        </span>
      </header>
      {:else}
      <header {@attach opensArea(headParts)}>
        <span class="tf-p">{#if cut > 0}<span class="tf-pdir">{file.path.slice(0, cut)}</span>{/if}{file.path.slice(cut)}</span>
        {#if fileBehind !== null}
          <!-- The held line (ADR-0042) in the meta's own place, so nothing under the header moves when it comes or goes. -->
          <span class="tf-dim tf-small tf-fmeta" role="status">{behindLine(fileBehind, file.commit ?? null)}</span>
        {:else}
          <span class="tf-dim tf-small tf-fmeta">{fileMeta(file, linesSaid)}</span>
        {/if}
        <span class="tf-trail" class:tf-heldbelow={!checkoutRead}>
          {#if opened !== null && renderer !== null}
            {@const at = drawn?.path ?? file.path}
            <TfRendererSwitch
              {opened}
              shown={renderer}
              pattern={switchPattern}
              onpick={(r) => picks.set(at, r.id)}
              onmakedefault={(r) => void makeDefault(at, r)}
            />
          {/if}
          {#if steps === null && ports.piped !== undefined && suggested === null && fileMade === null}
            {@const at = file.path}
            <button type="button" class="tf-btn tf-sm" bind:this={pipeFace} onclick={() => pipes.set(at, closedPipes.get(at) ?? [])}>Pipeline</button>
          {/if}
          {#if fileMade === null}
            <TfRunMenu entityId={repoId} repo={title || repoId} target={{ kind: "file", path: file.path, lines: null, at: null }} {checkout} lines={() => selectedLines(sourceCode, getSelection())} priority={3} />
            <TfOpenIn entityId={repoId} {title} {checkout} file={file.path} branch={disk === null ? branch : null} page={file.url} api={drawAs === "openapi" ? specOpener : null} />
            <TfFileMore edit={editHash(repoId, file.path)} {notEditable} history={repoHash(repoId, "commits")} />
          {/if}
        </span>
      </header>
      {/if}
      {#if queued !== null}
        <div class="tf-banner tf-warn">
          A commit of this file {queued.state === "sent" ? "was sent" : "is queued"}: “{queued.text}”. It shows here once {sourceName(source)} has it.
        </div>
      {/if}
      {#if movedNote !== null}
        <div class="tf-banner tf-info" role="status">{movedNote}</div>
      {/if}
      {#if fileMade === null && disk !== null && markOf(file.path) !== undefined}
        <div class="tf-banner tf-info">
          {#if markOf(file.path) === "D"}Deleted in your working tree. This is the file at {disk.head.slice(0, 7)}.{:else}Shown as it is on disk, with your uncommitted change.{/if}
          <span class="tf-trail"><a class="tf-btn tf-sm" href={repoHash(repoId, "local")}>See local changes</a></span>
        </div>
      {:else if fileMade === null && disk === null && changed.has(file.path)}
        <div class="tf-banner tf-warn">
          Your checkout has an uncommitted change to this file.
          <span class="tf-trail"><a class="tf-btn tf-sm" href={repoHash(repoId, "local")}>See local changes</a></span>
        </div>
      {/if}
      {#if shownFile?.truncated}
        <div class="tf-banner tf-info">
          The file is longer than knobas shows.
          {#if file.url}<span class="tf-trail"><a class="tf-btn tf-sm" href={file.url} onclick={openLink}>The rest on the source</a></span>{/if}
        </div>
      {/if}
      {#if suggested !== null}
        {@const at = file.path}
        {@const chip = suggested}
        <TfPipeOffer
          offer={chip}
          bind:face={suggestFace}
          onapply={() => pipes.set(at, [chip.step])}
          onnotnow={() => {
            notNow.add(at);
            // The line goes with the press, and *Pipeline* takes its place.
            void tick().then(() => pipeFace?.focus());
          }}
        />
      {/if}
      {#if steps !== null}
        {@const at = file.path}
        <TfFilePipeline
          {steps}
          commands={stepCommands.list}
          saved={shownDefault}
          savePattern={pipelinePattern(file.path)}
          savedName={fromDefault?.pipeline.name ?? ""}
          onsave={(name, pattern) => savePipeline(at, name, pattern)}
          onsavename={(name) => savePipelineNamed(at, name)}
          path={file.path}
          shownAs={drawn !== null && drawn !== file ? `${renderer?.name ?? "Source"} · ${drawn.path.slice(drawn.path.lastIndexOf("/") + 1)}` : (renderer?.name ?? "Source")}
          failedAt={pipeFailure?.index ?? null}
          running={piping}
          onchange={(next) => pipes.set(at, next)}
          onreset={() => {
            closedPipes.delete(at);
            // Back to the default where there is one, else an empty bar for new steps.
            if (fromDefault !== null) pipes.delete(at);
            else pipes.set(at, []);
          }}
          onclose={pipeOpened !== null && fromDefault === null && shownPage() ? () => closePipe(at) : null}
          closeTo={() => pipeFace ?? suggestFace}
          edited={pipes.has(at)}
        />
        {#if pipeFailure !== null}
          <TfStepFailure failure={pipeFailure} {steps} commands={stepCommands.list} />
        {:else}
          <TfPipeState what="the file" refused={pipeRefused} />
        {/if}
      {/if}
      <!-- The leaf that draws the file, shared with Settings' *Try it on* (#2581). -->
      <TfFileDraw
        {drawn}
        {renderer}
        bytes={drawnBytes}
        {render}
        {commands}
        frame={(doc) => folderPorts.frame(doc)}
        find
        from={fileFrom}
        repo={fileRepo}
        bind:typed
        bind:opener={specOpener}
        bind:code={sourceCode}
      />
      {/if}
      </TfWaiting>
    {/if}
  </div>
  {/if}
  </div>
</div>

{#if pickFor !== null}
  {@const at = pickFor.folder}
  {@const taking = renderersFor(at, folders.list, marks)}
  <!-- The glyph's menu (ux26): the renderers that take the folder, a name over its program; the choice is kept for it. -->
  <TfFolderPickMenu bind:open={pickOpen} opener={pickFor.opener} folder={at} {taking} onpick={(r) => pickRenderer(at, r)} />
{/if}

{#if headOpened !== null}
  {#key headOpened}
    <TfPartViewer value={headOpened.value} how={headOpened.how} path={headOpened.path} ports={headOpened.ports} {render} onclose={() => (headOpened = null)} />
  {/key}
{/if}

{#if committing && file !== null && file.sha !== null && branch !== null}
  <TfCommitFile
    {repoId}
    {branch}
    path={file.path}
    before={file.text}
    after={text}
    baseSha={file.sha}
    {refusal}
    {job}
    {checkoutBranch}
    {ports}
    {source}
    onclose={() => (committing = false)}
  />
{/if}
