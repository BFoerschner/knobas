<!--
  One page for a ticket and the job (#816, R-4.1, spec #2396): `#/ticket/<id>`,
  `#/job/<key or id>` and home's bare `#/job` (`page.ts` says which draws what).

  **Two moods, one page.** The card is on the yellow when the ticket is the
  chosen job (`chosen.svelte.ts`) and on a sheet while it is only read; the
  card's class is the only difference (`TfJobCard.svelte`). Reading never
  chooses: only a `#/job/<…>` address (`choose`), which then lands on the
  ticket's own address, and the card's foot (`footAction`) choose. *Start
  work* shows the stepper and chooses nothing until its steps run (F-130),
  *Resume work* chooses and starts the timer, *Work on this* chooses; pinned,
  the foot is the timer. A press that takes the choice from another ticket
  says so, with the way back (`chooseSaying`). The page's
  breadcrumb is *Tickets › KEY*; `Esc` takes the ticket page's rung (the
  opener, else Tickets) and does nothing at home.

  **The two columns** (`.tf-ws`): the card on the left, and the reading
  column (#2399) on the right: the title as the page's heading, whole; the
  *Start work* stepper while it runs and a blocked ticket's red banner
  (#818, R-4.8); the description through the Markdown component in a resting
  panel; and the whole conversation with its compose box. No tabs: an old
  `/map` or `/conversation` address draws the same page.

  Opening it reads the ticket, then **promotes its context** (`promote_context`,
  idempotent, so a ticket with a context keeps it and one without gets one)
  and reads what the ticket reaches (`job_reach`, and `list_entities` scoped
  by it) for the card's sections. The promotion happens once per ticket
  opened: re-reads after a write do not ask again.

  **The conversation (#819)** is read once per page opened: `visit_entity`
  records this visit and answers the last one, `entity_thread` the thread.
  A comment and a link are writes on any ticket, the chosen job or not. A
  link made, withdrawn or put back re-reads the ticket and its reach, so the
  card's sections count it at once (`rereadLinks`).

  **The Connections drawer (#820)** opens with `L` and from the card's *Link
  something to it* (#2401). **Link sets (#867)**:
  `job_link_sets` is read once per page opened, for the drawer's set and
  parent groups; *Hide here* and *Show again* re-read it with the reach and
  the sections, and never edit the set (R-7.5). *Apply a link set…* and *Save
  as a link set…* (the drawer) are #869's dialogs: both save through
  `save_link_set`, then re-read the same way.

  **What the credential cannot write (#2052).** Once per page opened,
  `refused_writes` is asked about the ticket's *Comment* and its move; a
  refused one is drawn disabled with the reason (Start work's move, the
  comment box's *Comment*) and queues nothing.

  **Refresh (#2134, #2107's pieces).** The page draws no *Refresh* button
  (#2401): ⌘R runs the ticket's *Refresh*, or *Sync now* where its adapter
  reads no one item, through `TfDetailRefresh` drawn with no button. Its
  failure line and the withdrawn and turned-off banners sit at the top of
  the reading column. A refresh reads the ticket,
  its thread and its reach again through the reader (`reread`), over what the
  page drew, and the echoes settle on those reads as on any other.
-->
<script lang="ts">
  import TfKey from "../TfKey.svelte";
  import TfNothingHere from "../TfNothingHere.svelte";
  import TfFindBar from "../TfFindBar.svelte";
  import TfScroller from "../TfScroller.svelte";
  import { onMount, tick, untrack } from "svelte";

  import type { LinkEntry, LinkSetDetail, LinkSetRow } from "../../ipc/entity";
  import { ipcErrorMessage } from "../../ipc";
  import { writeFollower, type WriteFollower } from "../../shell/follow-write";
  import { askInto, refusalOf, type RefusedWrite, type WriteAsk } from "../../shell/refused-writes";
  import { inTextField } from "../../shell/keys";
  import { toastQueued } from "../../shell/queued-toast";
  import type { Timer } from "../../shell/timer.svelte";
  import { push, undoable } from "../../shell/toasts.svelte";
  import type { Layers } from "../layers.svelte";
  import { alsoIn, hiddenOf, linkedOn, groupsOf, LINK_CAME_FROM, type GroupRow } from "./connections";
  import { blockerEntries, footAction, segmentKey, isMine, keyOf, offersStartWork, pipelineKindsOf, username, type FrameKinds } from "./job";
  import { bridgePorts, bridgeSetPorts, type JobPorts, type JobSetPorts } from "./ports";
  import { applyToast, savedToast, withHandRule, withoutHandRule } from "../sets/apply";
  import TfDialog from "../settings/TfDialog.svelte";
  import TfApplySet from "./TfApplySet.svelte";
  import TfSaveSet from "./TfSaveSet.svelte";
  import { createJobReader } from "./job-reader.svelte";
  import { kindRegistry } from "../../shell/kind-registry.svelte";
  import { currentJob } from "./current.svelte";
  import { chooseSaying, chosenJob, pageAsk } from "./chosen.svelte";
  import { askAgain, echoWrite, echoesOn, sameWords, settleEchoes, watchEchoes } from "../queued.svelte";
  import { entityAddress } from "../address";
  import { replaceAddress } from "../opener";
  import { holdStillPress } from "../still-press";
  import { sectionHash, ticketHash } from "../route";
  import TfCrumbs from "../TfCrumbs.svelte";
  import type { EscTarget } from "../escape";
  import TfConnections, { type DrawerPlace } from "./TfConnections.svelte";
  import TfConversation from "./TfConversation.svelte";
  import TfJobCard from "./TfJobCard.svelte";
  import TfStatusMove from "./TfStatusMove.svelte";
  import { askReach, asking as reachAsking, forgetReach, moveRefusal, reachOf, type ReachKey } from "../tickets/reach.svelte";
  import { dismissNote, MOVE_KEY, moveTicket, ticketNotes, undoLastMove, watchTicketNotes } from "../tickets/moves.svelte";
  import { sourceRoles } from "../roles.svelte";
  import { echoOn } from "../queued.svelte";
  import TfTitleEdit from "./TfTitleEdit.svelte";
  import { createFieldEdits } from "./field-edits.svelte";
  import TfJobAttachments from "./TfJobAttachments.svelte";
  import TfAttachmentPreview from "./TfAttachmentPreview.svelte";
  import { createAttachmentPreviews } from "./attachment-previews.svelte";
  import { cardSections } from "./card-sections";
  import { naturalWidth } from "./card-width.svelte";
  import TfSideEdge from "../TfSideEdge.svelte";
  import { sideWidth } from "../side-width.svelte";
  import TfMarkdown from "../markdown/TfMarkdown.svelte";
  import { ticketImages } from "./attachment-image";
  import { proseMarkdown } from "../../render/prose";
  import TfLinkTo from "./TfLinkTo.svelte";
  import TfStartWork from "./TfStartWork.svelte";
  import TfDetailBanners from "../TfDetailBanners.svelte";
  import TfDetailRefresh from "../TfDetailRefresh.svelte";
  import { createDetailRefresh } from "../refresh.svelte";
  import { pageVisible } from "../kept-pages.svelte";
  import { onShownAgain } from "../while-shown.svelte";

  let {
    segment,
    choose = false,
    home = false,
    back = null,
    timer,
    layers,
    ontimer,
    onstarttimer,
    ports = bridgePorts,
    today = () => new Date(),
    sets = bridgeSetPorts,
    registry = kindRegistry,
    follower = writeFollower(),
    toMention = false,
  }: {
    /** What the address names: a key (`PAY-231`) or an entity id. */
    segment: string;
    /** A `#/job/<…>` address: choose the ticket as the job once read, and land on its own address. */
    choose?: boolean;
    /** Home, the bare `#/job`: a chosen job knobas no longer holds is forgotten, and home is *All tickets* (`home.ts`). */
    home?: boolean;
    /** A `#/ticket/<id>/mention` address: bring the newest comment that mentions the reader into view. */
    toMention?: boolean;
    /** Where `Esc` goes, which the breadcrumb's hint names (#2228); `null` where it does nothing. */
    back?: EscTarget | null;
    timer: Pick<Timer, "current" | "elapsed">;
    layers: Layers;
    /** The timer verb: with a timer running, stop it into the worklog draft. */
    ontimer: (() => void) | undefined;
    /** Start the timer on this ticket, stopping another into its draft first. `quiet`: the press's own toast says it runs. */
    /** `name` is what its toast calls the ticket: its key, as the launcher's does. */
    onstarttimer: (entityId: string, name: string, quiet?: boolean) => void;
    ports?: JobPorts;
    today?: () => Date;
    /** *Apply a link set…* and *Save as a link set…* (#869). */
    sets?: JobSetPorts;
    /** The adapters' claims, for the CI role's run kinds a run is routed by (#1230, #1256). */
    registry?: FrameKinds;
    /** Follows each queued move and comment, so one held or refused drops its echo (#1424). */
    follower?: WriteFollower;
  } = $props();

  let drawer = $state(false);
  let linking = $state(false);
  /** *Apply a link set…* and *Save as a link set…* open (#869). */
  let applyingSet = $state(false);
  /** *Manage link sets* or *Edit set* left from the drawer: coming back to this page opens it again, where the reader was. */
  let drawerOnReturn = false;
  /** Where in the drawer *Edit set* was pressed, which it opens at again (F-557). */
  let drawerPlace = $state.raw<DrawerPlace | null>(null);
  let savingSet = $state(false);

  // ---- the job's reads are the reader's (#1320) ----
  // svelte-ignore state_referenced_locally
  // Built once per mount over the ports this page was given: the reader owns the token.
  const reader = createJobReader(ports, { registry: { load: () => registry.load() } });
  const detail = $derived(reader.detail);
  /**
   * The attachments' previews (#2405): one object per ticket and list, made
   * when the page has read its ticket and dropped when it reads another list
   * or closes, so nothing outlives the page. The panel and the description's
   * inline images both read it.
   */
  const previewsKey = $derived(
    detail == null ? "" : [detail.row.entity_id, ...(detail.attachments ?? []).map((file) => `${file.id} ${file.content_url} ${file.size ?? ""}`)].join("\n"),
  );
  const previews = $derived.by(() => {
    if (previewsKey === "") return null;
    return untrack(() =>
      detail == null ? null : createAttachmentPreviews({ entityId: detail.row.entity_id, files: detail.attachments ?? [], source: detail.source.display_name }),
    );
  });
  $effect(() => {
    const held = previews;
    return () => held?.drop();
  });
  const failure = $derived(reader.failure);
  const thread = $derived(reader.thread);
  const threadFailure = $derived(reader.threadFailure);
  const lastVisit = $derived(reader.lastVisit);
  const reached = $derived(reader.reached);
  const inherited = $derived(reader.inherited);
  const sources = $derived(reader.sources);
  const repos = $derived(reader.repos);
  /** The attachment whose preview is open (#2415), by id; `null` while none is. */
  let previewing = $state<string | null>(null);
  const previewed = $derived(previewing === null ? null : (previews?.files.find((file) => file.id === previewing) ?? null));
  /**
   * The description's and the comments' inline images (#2406): the ticket's
   * attachments, read through the page's previews (#2405), and opening their
   * preview when clicked (#2415). Made again on *Try again*, so the prose
   * draws again and a placeholder asks once more.
   */
  const inlineImages = $derived.by(() => {
    if (detail == null || previews === null) return null;
    void previews.attempt;
    return ticketImages(previews, detail.source.display_name, detail.web_url ?? null, (id) => (previewing = id));
  });
  /** Whether the description holds what stands under it unseen while an image's size is read (`TfMarkdown`'s `onheld`). */
  let descriptionHeld = $state(false);
  /** The ticket's *Refresh* or *Sync now* (#2134). */
  const refresh = createDetailRefresh(untrack(() => ports.refresh));

  /** The ticket's writes its source's credential cannot make (#2052), asked once per job opened. */
  let refused = $state<RefusedWrite[]>([]);
  /** As a string, so a re-read of the same ticket asks nothing again. */
  const asks = $derived.by(() => {
    const entity = detail?.row.entity_id;
    if (entity === undefined) return "[]";
    // A ticket's fields (ADR-0054): the edit as a whole, and its assignee, which has its own permission.
    const edits = [{ entity, op: "edit_ticket" }, { entity, op: "edit_ticket", field: "assignee" }];
    return JSON.stringify([...["comment", "transition"].map((op) => ({ entity, op })), ...edits]);
  });
  /**
   * Bumped by a refresh and by the page being shown again, so the ticket's
   * writes are asked about again: an ask the app could not read is answered
   * disabled and kept nowhere (#2306), and only a new ask clears it.
   */
  let writesAsked = $state(0);
  $effect(() => {
    void writesAsked;
    return askInto(JSON.parse(asks) as WriteAsk[], ports.refusedWrites, (answer) => (refused = answer));
  });
  const commentRefused = $derived(refusalOf(refused, detail?.row.entity_id ?? null, "comment"));
  const moveRefused = $derived(refusalOf(refused, detail?.row.entity_id ?? null, "transition"));

  // ---- the status, as a control (ADR-0054, ticket-edit decisions section 13) ----
  /** The ticket as a move and its reach name it. */
  const reachKey = $derived<ReachKey | null>(
    detail
      ? {
          entity_id: detail.row.entity_id,
          source_id: detail.row.source_id,
          key: keyOf(detail.row.entity_id),
          status: detail.status,
          issue_type: detail.issue_type ?? null,
          updated_at: detail.row.updated_at,
        }
      : null,
  );
  // Asked with the page's first reads, so the menu's items are there when it opens.
  $effect(() => {
    const key = reachKey;
    if (key !== null && pageShown()) untrack(() => void askReach(key, "open", ports.reachableTransitions, ports.refusedWrites));
  });
  const statusMoves = $derived.by(() => {
    if (!detail) return { can: false, why: null };
    const source = detail.source.display_name;
    if (!sourceRoles.writes(detail.row.source_id, "transition")) return { can: false, why: `${source} tickets cannot be moved from knobas: its adapter offers no moves.` };
    const refusedNow = moveRefused ?? moveRefusal(detail.row.entity_id) ?? null;
    return refusedNow === null ? { can: true, why: null } : { can: false, why: refusedNow };
  });
  let statusOpen = $state(false);
  $effect(() => untrack(() => watchTicketNotes()));
  function moveTo(status: string) {
    if (!detail || !statusMoves.can) return;
    const key = reachKey!;
    void moveTicket(key, status, { surface: JOB, ports: { submitWrite: ports.submitWrite, ...(ports.reachableTransitions ? { reachableTransitions: ports.reachableTransitions } : {}) } });
  }
  function retryReach() {
    const key = reachKey;
    if (key === null) return;
    forgetReach(key.entity_id);
    void askReach(key, "press", ports.reachableTransitions, ports.refusedWrites);
  }
  /** The card's field controls (ADR-0054): what the source lets a person change, and the edits queued here. */
  const fieldEdits = createFieldEdits({
    detail: () => detail,
    refused: () => refused,
    submitWrite: (payload) => ports.submitWrite(payload),
    ports: untrack(() => ports.fields),
    listen: untrack(() => ports.listen),
    follower: untrack(() => follower),
  });
  /** The assignee's picker stands open (`a`), and the summary is a field (`e`). */
  let assigning = $state(false);
  let retitling = $state(false);

  /** Whether keep-alive shows this job or holds it hidden (#2247). */
  const pageShown = pageVisible();
  /** The reading column, which ⌘F's bar finds in. */
  let reading = $state<HTMLElement | null>(null);
  onShownAgain(pageShown, () => (writesAsked += 1));
  /** A refresh's re-read (#2134): the ticket through the reader, and its writes asked about again. */
  function rereadJob() {
    writesAsked += 1;
    return reader.reread();
  }

  // The job on screen is what the timer chip and ⌘T start on (R-1.4); a job
  // keep-alive holds hidden (#2247) is not on screen.
  $effect(() => (pageShown() ? currentJob.set(detail?.row.entity_id ?? null) : undefined));
  // A job address resolved on screen makes its ticket the chosen job and
  // lands on the ticket's own address (spec #2396): a bookmark, history, a
  // link, the timer chip or the Tickets preview's button. A ticket address
  // and home choose nothing. By its id, so a re-read of the same ticket (a
  // timer start, a refresh) does not take the choice back from a ticket
  // chosen since.
  const resolvedId = $derived(detail?.row.entity_id ?? null);
  $effect(() => {
    if (!pageShown() || !drawerOnReturn) return;
    drawerOnReturn = false;
    // What the drawer gives focus back to: the row that opens it, as if pressed again.
    document.querySelector<HTMLElement>(".tf-kept:not([hidden]) .tf-tkacts button")?.focus({ preventScroll: true });
    drawer = true;
  });
  $effect(() => {
    if (!choose || !pageShown() || resolvedId === null) return;
    const id = resolvedId;
    untrack(() => {
      chooseSaying(id);
      replaceAddress(ticketHash(id));
    });
  });
  /** Whether the ticket is the chosen job: the card's yellow, else its sheet. */
  const pinned = $derived(resolvedId !== null && chosenJob.id === resolvedId);

  $effect(() => {
    const wanted = segment;
    drawer = false;
    linking = false;
    stepping = false;
    steppedTo = false;
    stepsHere = false;
    stepsStarted = false;
    // Only the address re-opens a job: what the reader reads before its first
    // await is not a reason to read again.
    untrack(() => {
      refresh.reset();
      reader.open(wanted);
    });
  });
  // Home's chosen job that knobas no longer holds (deleted at its source, its
  // source removed, another database): forgotten, and the shell puts *All
  // tickets* in home's place (`home.ts`, 2026-11-20). After the open above, so
  // a `null` is this segment's answer. A read that failed is not "gone": it
  // stays, saying why.
  $effect(() => {
    if (!home || !pageShown() || detail !== null) return;
    const gone = segment;
    untrack(() => chosenJob.forget(gone));
  });

  /** *Hide here* (R-7.5): one member off this ticket only, with *Undo*. The set is not touched. */
  async function hideHere(row: GroupRow) {
    if (!detail) return;
    const id = detail.row.entity_id;
    const key = keyOf(id);
    try {
      await ports.hideLinkSetMember(id, row.id, true);
      reader.rereadReach(id);
      push({
        text: `Hidden on ${key}. The link set stays as it is.`,
        action: { label: "Undo", run: () => void showAgain(row.id, id) },
      });
    } catch (cause) {
      push({ text: `Could not hide it: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  /**
   * *Show again*: the member back on the ticket it was hidden on. *Undo*
   * passes that ticket, since its toast outlives a move to another job.
   */
  async function showAgain(memberId: string, id = detail?.row.entity_id) {
    if (!id) return;
    try {
      await ports.hideLinkSetMember(id, memberId, false);
      reader.rereadReach(id);
    } catch (cause) {
      push({ text: `Could not show it again: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  /**
   * *Apply* (R-7.8): the set saved with a by-hand rule for this ticket, then
   * the job re-read. *Undo* saves what that save answered without the rule,
   * on the ticket it was applied to, since the toast outlives a move.
   */
  async function applySet(set: LinkSetRow) {
    if (!detail) return;
    const id = detail.row.entity_id;
    applyingSet = false;
    try {
      const stored = await sets.saveLinkSet(withHandRule(set, id));
      reader.rereadReach(id);
      push({
        text: applyToast(stored, keyOf(id)),
        action: {
          label: "Undo",
          run: () =>
            void sets
              .saveLinkSet(withoutHandRule(stored, id))
              .then(() => reader.rereadReach(id))
              .catch((cause: unknown) => push({ text: `Could not undo it: ${ipcErrorMessage(cause)}`, tone: "err" })),
        },
      });
    } catch (cause) {
      push({ text: `Could not apply ${set.name}: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  /**
   * *Save link set* (R-7.9): the dialog closes and the job re-reads. As with *Apply*, the drawer stays, so its new group and *Edit set* lead to the set
   * (F-544), and focus goes back to *Save as a link set…*. The toast takes it back (F-536), on the ticket it was saved from, since the toast outlives a move.
   */
  function savedSet(set: LinkSetDetail) {
    savingSet = false;
    const id = detail?.row.entity_id;
    if (id !== undefined) reader.rereadReach(id);
    undoable(savedToast(set), () => {
      holdStillPress();
      void sets
        .deleteLinkSet(set.id)
        .then(() => {
          if (id !== undefined) reader.rereadReach(id);
        })
        .catch((cause: unknown) => push({ text: `Could not undo it: ${ipcErrorMessage(cause)}`, tone: "err" }));
    });
  }

  /**
   * After a link is made or withdrawn: the ticket for the drawer's rows, and
   * the reach for the card's sections, which count what the link reaches.
   * Nothing when the job on screen is not `id`.
   */
  function rereadLinks(id = detail?.row.entity_id) {
    if (id === undefined) return;
    reader.rereadDetail(id);
    reader.rereadReach(id);
  }

  /** The link *Unlink…* is asking about: one knobas could not draw again as it was (the removal rule). */
  let unlinking = $state<LinkEntry | null>(null);

  /** A link drawn by hand goes at once with *Undo*. `create_link` would redraw any other as drawn by hand, so it asks first. */
  function unlinkEntry(entry: LinkEntry) {
    if (entry.link.origin === "manual") void withdrawLink(entry);
    else unlinking = entry;
  }

  async function confirmUnlink(entry: LinkEntry) {
    const id = detail?.row.entity_id;
    try {
      await ports.unlink(entry.link.id);
      unlinking = null;
      rereadLinks(id);
      push({ text: "Unlinked in knobas only." });
    } catch (cause) {
      unlinking = null;
      push({ text: `Could not unlink: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  async function withdrawLink(entry: LinkEntry) {
    const { link } = entry;
    // *Undo* re-reads the ticket it was unlinked on: its toast outlives a move to another job.
    const id = detail?.row.entity_id;
    try {
      await ports.unlink(link.id);
      rereadLinks(id);
      push({
        text: "Unlinked in knobas only.",
        action: {
          label: "Undo",
          run: () =>
            void ports
              .createLink(link.from_id, link.to_id, link.relation, link.note ?? undefined)
              .then(() => rereadLinks(id))
              .catch((cause: unknown) => push({ text: `Could not link it again: ${ipcErrorMessage(cause)}`, tone: "err" })),
        },
      });
    } catch (cause) {
      push({ text: `Could not unlink: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  // ---- what this job queued, drawn at once (#1424) ----
  /** The surface the job's echoes are tagged with, for `watchEchoes` (#2103). */
  const JOB = "job";
  /** The comments queued here, drawn at the end of the thread until the thread holds them. */
  const queuedComments = $derived(detail ? echoesOn(detail.row.entity_id, "comment") : []);

  // The refresh after one of the job's writes, or a run of its source's end,
  // reads the ticket and its thread again (#2103), so the echoes below settle
  // without the job being opened again.
  $effect(() =>
    untrack(() =>
      watchEchoes(
        JOB,
        () => {
          reader.rereadDetail();
          reader.rereadThread();
        },
        { listen: ports.listen },
      ),
    ),
  );

  // Each read of the ticket drops a move once its status moved from where the move left it.
  $effect(() => {
    if (!detail) return;
    const id = detail.row.entity_id;
    const status = detail.status;
    untrack(() => settleEchoes(id, (echo) => echo.kind === "status" && echo.base !== status));
  });

  // Each read of the thread drops a comment it holds.
  $effect(() => {
    if (!detail || thread === null) return;
    const id = detail.row.entity_id;
    const said = thread.comments;
    untrack(() => settleEchoes(id, (echo) => echo.kind === "comment" && said.some((c) => sameWords(c.body, echo.text))));
  });

  async function comment(body: string): Promise<boolean> {
    if (!detail || commentRefused !== null) return false;
    const id = detail.row.entity_id;
    const key = keyOf(id);
    const source = detail.source;
    try {
      const write = await ports.submitWrite({ Comment: { entity: id, body } });
      echoWrite(id, "comment", body, {
        write,
        many: true,
        surface: JOB,
        source: source.id,
        following: {
          name: `Comment on ${key}`,
          resend: () => {
            askAgain(id, "comment", body);
            location.hash = ticketHash(id);
          },
        },
        follower,
      });
      toastQueued(`comment on ${key}`, source, { write });
      return true;
    } catch (cause) {
      push({ text: `Could not queue the comment: ${ipcErrorMessage(cause)}`, tone: "err" });
      return false;
    }
  }

  const connected = $derived(detail ? linkedOn(detail) : []);
  const groups = $derived(groupsOf(inherited));

  onMount(() => {
    // `L` opens the drawer (R-4.3), outside a text field and with nothing open over the page.
    const onkey = (event: KeyboardEvent) => {
      // A page keep-alive holds hidden (#2247) takes no keys.
      if (!pageShown()) return;
      // `⌘Z` / `Ctrl+Z` undoes the last move while its toast stands (ADR-0054), outside a field and with nothing open.
      if (event.key.toLowerCase() === "z" && (event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey && !event.defaultPrevented) {
        if (layers.open.length > 0 || inTextField(document.activeElement)) return;
        if (undoLastMove()) event.preventDefault();
        return;
      }
      // The move key opens the status menu (ADR-0054, `MOVE_KEY`), as `L` opens the drawer.
      if (event.key === MOVE_KEY && !event.metaKey && !event.ctrlKey && !event.altKey && !event.defaultPrevented) {
        if (!detail || drawer || layers.open.length > 0 || inTextField(document.activeElement) || !statusMoves.can) return;
        event.preventDefault();
        statusOpen = true;
        return;
      }
      const pressed = event.key.toLowerCase();
      if (!["l", "a", "e"].includes(pressed) || event.metaKey || event.ctrlKey || event.altKey || event.defaultPrevented) return;
      if (!detail || drawer || layers.open.length > 0 || inTextField(document.activeElement)) return;
      // `a` assigns and `e` edits the summary (ADR-0054), where the source lets a person.
      if (pressed === "a" && !fieldEdits.control("assignee").can) return;
      if (pressed === "e" && !fieldEdits.control("title").can) return;
      event.preventDefault();
      if (pressed === "a") assigning = true;
      else if (pressed === "e") retitling = true;
      else drawer = true;
    };
    window.addEventListener("keydown", onkey);
    return () => {
      window.removeEventListener("keydown", onkey);
      reader.close();
    };
  });

  const mine = $derived(detail ? isMine(detail, sources) : false);
  /** The reader's username in the ticket's source: the card's reporter in full ink, and the reader's share of the logged time (#2403). */
  const me = $derived(detail ? username(sources.find((source) => source.id === detail.row.source_id)) : null);
  /**
   * The stepper shows on the chosen job, and on a ticket only read once
   * *Start work* is pressed, at the foot or in the Tickets preview (`pageAsk`).
   * Once shown it stays on this page while the ticket still offers it, so a
   * timer that chooses another ticket meanwhile does not take the steps away
   * mid-run. The foot steps aside until a step has run (`stepsStarted`), and
   * comes back with the timer (F-125).
   */
  let stepping = $state(false);
  /** A press brought the reader to the steps, so focus goes to them. */
  let steppedTo = $state(false);
  let stepsStarted = $state(false);
  /** *Start work* at the foot of this page opened the steps, so `Esc` closes them as *Cancel* does (F-139). From the Tickets preview, `Esc` still goes back to the list. */
  let stepsHere = $state(false);
  const offersSteps = $derived(detail ? offersStartWork(detail.status, mine) : false);
  $effect(() => {
    if (pinned && offersSteps) stepping = true;
  });
  const starting = $derived(stepping && offersSteps);
  // What the Tickets preview's button asked of this page, taken once it shows the ticket.
  $effect(() => {
    const wanted = pageAsk.current;
    if (wanted === null || wanted.id !== resolvedId || !pageShown() || !detail) return;
    const { row } = detail;
    untrack(() => {
      pageAsk.clear();
      if (wanted.does === "steps") {
        steppedTo = true;
        stepping = true;
      } else onstarttimer(row.entity_id, keyOf(row.entity_id));
    });
  });
  /** *Cancel* on the steps: as if *Start work* had not been pressed, with focus back on it. */
  function cancelSteps() {
    stepping = false;
    steppedTo = false;
    stepsHere = false;
    void tick().then(() => [...document.querySelectorAll<HTMLElement>(".tf-ticketcard .tf-go .tf-btn")].find((go) => !go.closest(".tf-kept[hidden]"))?.focus({ preventScroll: true }));
  }
  /** While nothing has run, the steps are a panel on the page, and `Esc` takes them first. */
  const stepsArePanel = $derived(stepsHere && starting && !stepsStarted && !pinned);
  $effect(() => {
    if (!stepsArePanel || !pageShown()) return;
    return untrack(() => layers.add({ kind: "panel", close: cancelSteps }));
  });
  const timerOnIt = $derived(
    detail !== null && detail !== undefined && timer.current?.target.kind === "entity" && timer.current.target.entity_id === detail.row.entity_id,
  );
  const action = $derived(detail ? footAction({ pinned, status: detail.status, mine, timerOnIt }) : null);

  /** The foot's button: choose the ticket, and what its label says beside. */
  function act() {
    if (!detail || action === null) return;
    const id = detail.row.entity_id;
    switch (action.does) {
      case "stop":
        ontimer?.();
        return;
      case "start-timer":
        onstarttimer(id, keyOf(id));
        return;
      case "resume":
        chooseSaying(id);
        onstarttimer(id, keyOf(id));
        return;
      case "start-work":
        steppedTo = true;
        stepping = true;
        stepsHere = true;
        return;
      case "choose":
        chooseSaying(id);
    }
  }
  const blocked = $derived(detail ? blockerEntries(detail) : []);
  /** The card's sections table (#2401), from what the reader has read so far. */
  const table = $derived(
    detail
      ? cardSections({
          entityId: detail.row.entity_id,
          subtasks: reader.subtasks,
          code: reader.code,
          unpushed: reader.unpushed,
          builds: reader.builds,
          pages: reader.pages,
          monitors: reader.monitors,
          assets: reader.assets,
        })
      : { rows: [], settled: false },
  );
  /** What *Start work* suggests: a repository the ticket already reaches. */
  const suggestedRepo = $derived(
    [...reached.values()].find((row) => row.kind === "repo")?.entity_id ?? null,
  );

  /** The card's fit (#2402): the width at which nothing on it wraps. */
  const fitCard = (grid: HTMLElement): number | null => {
    const card = grid.querySelector<HTMLElement>("article.tf-ticketcard");
    return card === null ? null : naturalWidth(card);
  };
</script>

{#if detail === undefined && failure === null}
  <div class="tf-full tf-ticketpage">
    <TfCrumbs parts={[{ name: "Tickets", href: sectionHash("tickets") }, { name: segmentKey(segment) }]} {back} />
    <div class="tf-empty tf-nohere"><p>Opening {segmentKey(segment)}…</p></div>
  </div>
{:else if detail === null || (detail === undefined && failure !== null)}
  <div class="tf-full tf-ticketpage">
    <TfCrumbs parts={[{ name: "Tickets", href: sectionHash("tickets") }, { name: "Ticket" }]} {back} />
    {#if failure !== null}
      <TfNothingHere message="This ticket could not be opened: {failure}" href="#/tickets" action="All tickets" />
    {:else}
      <TfNothingHere message="knobas does not hold this ticket. It may not have synced yet." href="#/tickets" action="All tickets" />
    {/if}
  </div>
{:else if detail}
  {@const key = keyOf(detail.row.entity_id)}
  <div class="tf-full tf-ticketpage">
  <!-- While the steps are a panel, `Esc` closes them and stays on this ticket, so the hint names the ticket, and a press closes them too (F-153). -->
  <TfCrumbs parts={[{ name: "Tickets", href: sectionHash("tickets") }, { name: key }]} back={stepsArePanel ? { name: key } : back} />
  <div class="tf-ws" {@attach sideWidth("ticket-card")}>
    <TfSideEdge side="ticket-card" onfit={fitCard} />
    <TfJobCard
      {detail}
      others={reader.others}
      parentTitle={reader.parentTitle}
      parentRead={reader.parentRead}
      {mine}
      {me}
      {pinned}
      action={starting && !(stepsStarted && pinned) ? null : action}
      onaction={act}
      {table}
      onlink={() => (drawer = true)}
      edits={fieldEdits}
      bind:assigning
      {layers}
    >
      {#snippet statusControl()}
        <TfStatusMove
          status={detail.status}
          ticketKey={key}
          source={detail.source.display_name}
          reach={reachKey === null ? null : reachOf(reachKey)}
          asking={reachKey !== null && reachAsking(reachKey)}
          moves={statusMoves}
          echo={echoOn(detail.row.entity_id, "status")}
          note={ticketNotes[detail.row.entity_id] ?? null}
          bind:open={statusOpen}
          onmove={moveTo}
          onretry={retryReach}
          ondismiss={() => void dismissNote(detail.row.entity_id)}
        />
      {/snippet}
    </TfJobCard>
    <TfScroller class="tf-work">
      <div class="tf-wbody">
        <div class="tf-tkread" bind:this={reading}>
          <TfFindBar root={() => reading} within="in this column" />
          <header class="tf-tkpagehead">
            <TfTitleEdit title={detail.row.title} edits={fieldEdits} bind:editing={retitling} {layers} />
            <TfDetailRefresh {detail} {refresh} reread={rereadJob} page button={false} looking />
          </header>
          <TfDetailBanners {detail} {refresh} reread={rereadJob} />
          {#if failure !== null}
            <p class="tf-dim">Could not read what this ticket reaches: {failure}</p>
          {/if}
          {#each blocked as blocker (blocker.entityId)}
            <div class="tf-blocked">
              <strong>Blocked by <TfKey value={blocker.key} /> {blocker.title}</strong>
              {#if blocker.note}<span>{blocker.note}</span>{/if}
              <a class="tf-btn tf-sm" href={entityAddress("ticket", blocker.entityId)}>Open <TfKey value={blocker.key} /></a>
            </div>
          {/each}
          {#if starting}
            <TfStartWork {detail} {repos} suggested={suggestedRepo} {timer} api={ports.startWork} {onstarttimer} {moveRefused} oncancel={pinned ? undefined : cancelSteps} arrive={steppedTo} bind:started={stepsStarted} />
          {/if}
          <section aria-label="Description">
            <div class="tf-panel tf-tkdesc">
              {#if detail.description !== null && detail.description.trim() !== ""}
                {@const markdown = proseMarkdown(detail.description, detail.markup, detail.attachments)}
                {#if markdown !== null}<TfMarkdown text={markdown} attachments={inlineImages} imagesOf={detail.row.entity_id} onheld={(held) => (descriptionHeld = held)} />{:else}<p class="tf-asks">{detail.description}</p>{/if}
              {:else}
                <p class="tf-dim">The ticket has no description.</p>
              {/if}
            </div>
          </section>
          {#if previews !== null && previews.files.length > 0}
            <TfJobAttachments {previews} onopen={(id) => (previewing = id)} held={descriptionHeld} />
          {/if}
          <section aria-labelledby="tf-tktalk" class:tf-heldbelow={descriptionHeld}>
            <header><h2 id="tf-tktalk">Conversation</h2></header>
            <TfConversation
              jobKey={key}
              entityId={detail.row.entity_id}
              queued={queuedComments}
              {thread}
              {lastVisit}
              failure={threadFailure}
              now={today()}
              refused={commentRefused}
              {toMention}
              oncomment={comment}
              attachments={detail.attachments ?? []}
              images={inlineImages}
              selfName={mine ? (detail.author_name ?? null) : detail.reporter === me ? (detail.reporter_name ?? null) : null}
            />
          </section>
        </div>
      </div>
    </TfScroller>
  </div>
  </div>
  {#if drawer}
    <TfConnections
      jobKey={key}
      links={connected}
      {groups}
      hidden={hiddenOf(inherited)}
      alsoIn={(entityId) => alsoIn(inherited, entityId)}
      {layers}
      place={drawerPlace}
      onclose={() => {
        drawer = false;
        if (!drawerOnReturn) drawerPlace = null;
      }}
      onunlink={unlinkEntry}
      onlinkto={() => {
        linking = true;
      }}
      onhide={(row) => void hideHere(row)}
      onshow={(memberId) => void showAgain(memberId)}
      onapplyset={() => (applyingSet = true)}
      onsaveset={() => (savingSet = true)}
      oneditset={(place) => {
        drawerOnReturn = true;
        drawerPlace = place;
      }}
    />
  {/if}
  {#if previewed !== null && previews !== null}
    <TfAttachmentPreview file={previewed} {previews} source={detail.source.display_name} {layers} onclose={() => (previewing = null)} />
  {/if}
  {#if applyingSet}
    <TfApplySet
      jobKey={key}
      applied={new Set((inherited?.sets ?? []).map((set) => set.id))}
      read={sets.linkSets}
      {layers}
      onapply={(set) => void applySet(set)}
      onmanage={() => {
        drawerOnReturn = true;
        drawerPlace = null;
      }}
      onclose={() => (applyingSet = false)}
    />
  {/if}
  {#if savingSet}
    <TfSaveSet
      ticket={detail.row}
      links={connected.map((entry) => entry.other)}
      pipelineKinds={pipelineKindsOf(registry)}
      ports={{ linkSets: sets.linkSets, saveLinkSet: sets.saveLinkSet, previewLinkSetRule: sets.previewLinkSetRule, getEntity: ports.getEntity }}
      {layers}
      onsaved={savedSet}
      onclose={() => (savingSet = false)}
    />
  {/if}
  {#if unlinking !== null}
    {@const link = unlinking}
    <TfDialog title="Unlink {link.other.title || link.other.entity_id}?" {layers} onclose={() => (unlinking = null)}>
      {#snippet body()}
        <p>It came from {LINK_CAME_FROM[link.link.origin]}. Linking it again would mark it as drawn by hand, so this can't be undone.</p>
      {/snippet}
      {#snippet footer()}
        <button type="button" class="tf-btn tf-ghost" onclick={() => (unlinking = null)}>Cancel</button>
        <button type="button" class="tf-btn tf-primary tf-danger" onclick={() => void confirmUnlink(link)}>Unlink</button>
      {/snippet}
    </TfDialog>
  {/if}
  {#if linking}
    <TfLinkTo
      jobKey={key}
      entityId={detail.row.entity_id}
      {ports}
      {layers}
      linked={connected.map((entry) => entry.other.entity_id)}
      onclose={() => (linking = false)}
      onlinked={() => {
        linking = false;
        push({ text: "Linked in knobas" });
        rereadLinks();
      }}
    />
  {/if}
{/if}
