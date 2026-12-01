/**
 * The ticket page's pure half (#816): what the card and its sections say,
 * computed from what the reads answered, so the rules are testable as values.
 *
 * Nothing here reads a source's payload. The card's type, priority and
 * estimate arrive as `get_entity` fields the backend read through the
 * adapter's declarations (ADR-0007); the blocked chip reads the confirmed
 * links the detail already carries.
 */
import type { AssetStatus } from "../../ipc/assets";
import type { EntityBrief, EntityDetail, EntityRow, Reached, Tone } from "../../ipc/entity";
import type { SourceSummary } from "../../ipc/sources";
import { kindRegistry, type KindRegistry } from "../../shell/kind-registry.svelte";
import { protocolDayOf } from "../../standup/protocol";
import { keyOf, minutesLabel } from "../../time/format";
import { CI } from "../roles.svelte";
import { ENTRY_KIND, FOLDER_KIND } from "../passwords/kinds";
import { itemPageHash } from "../adapter-page/pages.svelte";

/** What the job reads of a `list_sources` row: the fields of the wire row it uses, all always sent. */
export type SourceFacts = Pick<SourceSummary, "id" | "display_name" | "config" | "roles" | "auth_kind">;

/** Whether an address segment is an entity id (`jira:PAY-231`) rather than a key. */
export function isEntityId(segment: string): boolean {
  return segment.includes(":");
}

export { keyOf };

/** The key an address segment names, whether it holds a key (`PAY-231`) or an entity id (`jira:PAY-231`). */
export function segmentKey(segment: string): string {
  return isEntityId(segment) ? keyOf(segment) : segment;
}

/** A ticket as the shell hands it around: its key to read, and its entity id to go by (#1525). */
export interface TicketRef {
  key: string;
  entityId: string;
}

/** The {@link TicketRef} of an entity id. */
export function ticketRef(entityId: string): TicketRef {
  return { key: keyOf(entityId), entityId };
}

/**
 * The ticket a job address names, given how to read one entity.
 *
 * `#/job/<key>` carries the key a person reads (prototype-6's address), and
 * an entity id is `<source>:<key>`, so a bare key is looked for under every
 * configured source, in the order the sources are listed, and the first
 * ticket wins. An address that already holds an id (`jira:PAY-231`) is read
 * as one: the address that tells two sources' PAY-231 apart (#1476). `null`
 * when nothing in the mirror answers to it. The job page reads
 * {@link resolveJob}, which also names the other sources holding the key.
 */
export async function resolveTicket(
  segment: string,
  sources: readonly { id: string }[],
  read: (entityId: string) => Promise<EntityDetail>,
  briefs?: Briefs,
): Promise<EntityDetail | null> {
  const candidates = isEntityId(segment) ? [segment] : sources.map((source) => `${source.id}:${segment}`);
  return (await ticketsOf(candidates, read, briefs))[0] ?? null;
}

/** What many ids are, in one read (`entity_briefs`): how a job address finds its ticket among the sources' candidates. */
export type Briefs = (entityIds: string[]) => Promise<readonly Pick<EntityBrief, "entity_id" | "kind">[]>;

/** What a job address opens (#1476): its ticket, and the other sources' tickets under the same key. */
export interface ResolvedJob {
  ticket: EntityDetail;
  /** Every other listed source's ticket of that key, in list order; empty when the key is one source's. */
  others: EntityDetail[];
}

/**
 * The ids a job address could name, in the order {@link resolveJob} asks them: every listed source's ticket under the
 * address's key, and the id itself first where the address names one no source's key gives.
 */
export function jobCandidates(segment: string, sources: readonly { id: string }[]): string[] {
  const key = segmentKey(segment);
  const candidates = sources.map((source) => `${source.id}:${key}`);
  if (isEntityId(segment) && !candidates.includes(segment)) candidates.unshift(segment);
  return candidates;
}

/**
 * The ticket a job address names, as {@link resolveTicket} reads it, with
 * every other listed source's ticket under the same key (#1476), so a key two
 * sources hold is never opened silently: a bare key opens the first listed,
 * an id opens itself, and the page names the rest. `null` when nothing
 * answers.
 */
export async function resolveJob(
  segment: string,
  sources: readonly { id: string }[],
  read: (entityId: string) => Promise<EntityDetail>,
  briefs?: Briefs,
): Promise<ResolvedJob | null> {
  const named = isEntityId(segment);
  const candidates = jobCandidates(segment, sources);
  const tickets = await ticketsOf(candidates, read, briefs);
  const ticket = named ? tickets.find((each) => each.row.entity_id === segment) : tickets[0];
  if (ticket === undefined) return null;
  return { ticket, others: tickets.filter((each) => each !== ticket) };
}

/**
 * Every candidate that answers as a ticket, in order. A source that does not
 * hold the key answers `not_found`, the ordinary miss; anything else (the
 * database down, the bridge gone) is a failure to say as one, never "not in
 * the mirror", when no candidate answered.
 *
 * With `briefs`, the candidates are asked what they are in one read first, and only the tickets among them are read
 * whole (the query audit, 2026-11-12: a job open read one detail a source, five of six for a miss). Where the briefs
 * name no ticket, or cannot be read, every candidate is read as before, so a miss or a failure says what it said.
 */
async function ticketsOf(candidates: string[], read: (entityId: string) => Promise<EntityDetail>, briefs?: Briefs): Promise<EntityDetail[]> {
  if (briefs !== undefined) {
    const known = await briefs(candidates).catch(() => null);
    const tickets = new Set(known?.filter((brief) => brief.kind === "ticket").map((brief) => brief.entity_id));
    const wanted = candidates.filter((id) => tickets.has(id));
    if (wanted.length > 0) {
      const whole = await Promise.allSettled(wanted.map((id) => read(id)));
      const found = whole.flatMap((answer) => (answer.status === "fulfilled" && answer.value.row.kind === "ticket" ? [answer.value] : []));
      if (found.length > 0) return found;
    }
  }
  const answers = await Promise.allSettled(candidates.map((id) => read(id)));
  const tickets = answers.flatMap((answer) =>
    answer.status === "fulfilled" && answer.value.row.kind === "ticket" ? [answer.value] : [],
  );
  if (tickets.length > 0) return tickets;
  const failed = answers.find(
    (answer): answer is PromiseRejectedResult =>
      answer.status === "rejected" && (answer.reason as { code?: unknown } | null)?.code !== "not_found",
  );
  if (failed) throw failed.reason;
  return [];
}

/**
 * The tickets blocking this one: the other end of every confirmed `blocks`
 * link this ticket is the **`to`** end of (the standup digest's reading of
 * the same word), withdrawn ones left out.
 */
export function blockers(detail: Pick<EntityDetail, "row" | "links">): string[] {
  return detail.links
    .filter(
      (entry) =>
        entry.link.relation === "blocks" &&
        entry.link.to_id === detail.row.entity_id &&
        entry.other.deleted_at === null,
    )
    .map((entry) => keyOf(entry.other.entity_id));
}

/** One ticket blocking this one, for the banner (R-4.8). */
export interface Blocker {
  entityId: string;
  key: string;
  title: string;
  /** The link's note, where somebody wrote why. */
  note: string | null;
}

/** {@link blockers}, with what the banner says about each. */
export function blockerEntries(detail: Pick<EntityDetail, "row" | "links">): Blocker[] {
  return detail.links
    .filter(
      (entry) =>
        entry.link.relation === "blocks" &&
        entry.link.to_id === detail.row.entity_id &&
        entry.other.deleted_at === null,
    )
    .map((entry) => ({
      entityId: entry.other.entity_id,
      key: keyOf(entry.other.entity_id),
      title: entry.other.title,
      note: entry.link.note ?? null,
    }));
}

/** The kinds the Code section draws, in the words of R-4.7. */
export const CODE_KINDS = ["pr", "branch", "commit", "repo"] as const;

/** How loud a row's state is: what asks for you first (R-4.6). */
const SETTLED = 3;
const RANK: Record<Tone, number> = { err: 0, warn: 1, info: 2, ok: SETTLED, muted: SETTLED };

/**
 * A section's rows, sorted by what asks for you, then newest first (R-4.6).
 * A row with no state, or a state with no tone, sorts with the settled ones;
 * a row the source never dated sorts last among its rank.
 */
export function byAttention(rows: readonly EntityRow[]): EntityRow[] {
  const rank = (row: EntityRow) => (row.state?.tone ? RANK[row.state.tone] : SETTLED);
  return [...rows].sort(
    (a, b) => rank(a) - rank(b) || (b.updated_at ?? "").localeCompare(a.updated_at ?? ""),
  );
}

/** The repositories a set of code rows belongs to, as the mirror names them. */
export function reposOf(rows: readonly EntityRow[]): string[] {
  const names = rows.map((row) => (row.kind === "repo" ? row.title : row.path)).filter((name): name is string => !!name);
  return [...new Set(names)];
}

/** How many open pull requests: a pull request whose state says *open*. */
export function openPrs(rows: readonly EntityRow[]): number {
  return rows.filter((row) => row.kind === "pr" && row.state?.text.toLowerCase() === "open").length;
}

/**
 * The id of the ticket view a Jira view projects to: the projection's own rule
 * (`knobas_sync::jira_views`), so `jira:board-21` is `jira-board-21` and
 * `#/tickets/<slug>` is stable (#1094).
 */
export function jiraViewSlug(entityId: string): string {
  return entityId
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

/**
 * The run kind a row is routed by while the adapters' claims are not known:
 * the built-in CI adapter's, so a registry that failed to read routes what it
 * routed before #1230. What Builds reads is the mirror's answer (#1295).
 */
const UNKNOWN_RUN_KINDS = ["build"] as const;

/** The pipeline kind while the adapters' claims are not known: the built-in CI adapter's. */
const UNKNOWN_PIPELINE_KINDS = ["build_config"] as const;

/** What routing a run needs of the adapters' claims: the kind registry's `run` frame (#1256). */
export type FrameKinds = Pick<KindRegistry, "frameKinds" | "load">;

/**
 * The CI role's run kinds as the claims stand, the built-in adapter's while
 * they are not known (#1230, #1256). For routing a run's address only: which
 * row opens Builds' run page ({@link itemHash}) and, from the same rule, which
 * section a linked run names (`connections.ts`), where a row arrives with its
 * kind and nothing else. No read and no count uses it: the mirror answers a
 * role's runs and the job's tally says which section counted each line (#1300,
 * ADR-0029 as amended). It goes once a row carries its frame (#1293, out of scope there).
 */
export function runKindsOf(registry: Pick<KindRegistry, "frameKinds">): readonly string[] {
  return registry.frameKinds(CI, "run") ?? UNKNOWN_RUN_KINDS;
}

/**
 * The kinds a link set's `pipeline` member may be, as the CI adapters' claims
 * stand: the kinds they frame `pipeline` (#2707), TeamCity's `build_config`
 * and whatever another CI adapter calls its pipeline. The built-in adapter's
 * while the claims are not known. *Save as a link set…* offers a linked item
 * as a pipeline only when its kind is one, so the save does not refuse it.
 */
export function pipelineKindsOf(registry: Pick<KindRegistry, "frameKinds">): readonly string[] {
  return registry.frameKinds(CI, "pipeline") ?? UNKNOWN_PIPELINE_KINDS;
}

/**
 * The full view a row opens (R-4.10): the item's own address in the new
 * shell, never a panel. The address carries the entity id, because a pull
 * request's number is unique only inside its repository and a ticket's key
 * only inside its source (#1977). A ticket opens its ticket page
 * (`#/ticket/<id>`, spec #2227), not its job: only the buttons that mean to
 * take a ticket on build the job's address (`jobHash`). A branch and a
 * commit keep addresses of their own, which send the reader on to the
 * repository page that draws them (#1440). A kind with no view
 * of its own opens the section that lists it: a Jira view or a saved view its
 * ticket view, a pipeline Builds at itself, a link set its page, a route the asset tree, a note its
 * own page (`#/note/<id>`, #1504, which sends the reader to Settings › Notes
 * while notes hide, D10) or, titled by the standup protocol rule, Time ›
 * Standup at its date, anything else its item page, `#/item/<id>`, which draws the source's block
 * view (a custom role's item, #1201, ADR-0029). Before all of these, an item whose kind its adapter's page
 * opens (spec #2719, #2740) opens on that page at its own address (`itemPageHash`). Never Code: a kind that is not code does
 * not belong there (#1094). Every surface opens a kind through this one rule
 * (#1101), and that includes a run of another kind than `build`: `runKinds`
 * (the CI role's `run` frame from the adapters' claims, #1256) defaults to the
 * shared registry's, so no caller can leave it unasked (#1278).
 */
export function itemHash(row: Pick<EntityRow, "entity_id" | "kind"> & { title?: string | undefined }, runKinds: readonly string[] = runKindsOf(kindRegistry)): string {
  // An item has one place (#2740): a kind whose adapter's page opens it opens there, from every surface.
  const onPage = itemPageHash(row.entity_id, row.kind);
  if (onPage !== null) return onPage;
  const id = encodeURIComponent(row.entity_id);
  if (runKinds.includes(row.kind)) return `#/build/${id}`;
  switch (row.kind) {
    case "pr":
      return `#/pr/${id}`;
    case "repo":
      return `#/repo/${id}`;
    case "branch":
      return `#/branch/${id}`;
    case "commit":
      return `#/commit/${id}`;
    // The ticket page (spec #2227), never the job: reading a ticket chooses no job.
    case "ticket":
      return `#/ticket/${id}`;
    case "build":
      return `#/build/${id}`;
    case "page":
      return `#/page/${id}`;
    case "asset":
      return `#/asset/${id}`;
    case "monitor":
      return `#/monitors/at/${id}`;
    // The Secrets page (ADR-0056, #2515), never `#/item`, whose page draws the payload.
    case ENTRY_KIND:
      return `#/secrets/entry/${id}`;
    case FOLDER_KIND:
      return `#/secrets/in/${id}`;
    case "jira_view":
      return `#/tickets/${jiraViewSlug(row.entity_id)}`;
    // A pipeline under the shell's word (#2422, the launcher's kind) or the
    // source's: Builds with the pipeline selected, `builds.ts`' `pipelineHash`.
    case "pipeline":
    case "build_config":
      return `#/builds/${id}`;
    // A saved ticket view opens its Tickets page, and a link set its own
    // page, by the slug each is addressed by (#2422).
    case "view":
      return `#/tickets/${id}`;
    case "set":
      return `#/sets/${id}`;
    case "route":
      return `#/route/${id}`;
    case "note": {
      // A protocol is a note its title names (#1504); the title is its whole identity.
      const day = row.title === undefined ? null : protocolDayOf(row.title);
      return day === null ? `#/note/${id}` : `#/time/standup/${day}`;
    }
    default:
      // A kind no surface draws, such as a custom role's (#1201, ADR-0029).
      return `#/item/${id}`;
  }
}

// ---------------------------------------------------------------------------
// The other four sections (#817, R-4.6, R-4.7) and the job header (#818).
// ---------------------------------------------------------------------------

/**
 * The label a row from the parent or a link set carries (R-4.6, R-7.3,
 * #866): "Parent PAY-231", or the set's name, "Payout stack". `null` for a
 * row the ticket reaches itself.
 */
export function originLabel(reached: Pick<Reached, "origin"> | undefined): string | null {
  if (reached?.origin.kind === "parent") return `Parent ${keyOf(reached.origin.ticket)}`;
  if (reached?.origin.kind === "link_set") return reached.origin.name;
  return null;
}

/** How many rows carry `tone`. */
function toned(rows: readonly { state: EntityRow["state"] }[], tone: Tone): number {
  return rows.filter((row) => row.state?.tone === tone).length;
}

/** One coloured count of a rollup: "1 failing" beside a dot of its tone. */
export interface Signal {
  tone: Tone;
  text: string;
}

/** A section's one-line rollup: the lead words and the counts beside it. */
export interface Rollup {
  lead: string;
  signals: Signal[];
}

/**
 * Builds' rollup, prototype-6's words: "7 configurations: 1 failing, 1
 * running, 5 passing". A row is a configuration's latest run, so the count
 * is of configurations. Failing is `err`, running `info`, passing `ok`.
 */
export function buildsRollup(rows: readonly EntityRow[]): Rollup {
  const signals: Signal[] = [];
  const add = (tone: Tone, word: string) => {
    const n = toned(rows, tone);
    if (n > 0) signals.push({ tone, text: `${n} ${word}` });
  };
  add("err", "failing");
  add("info", "running");
  add("ok", "passing");
  return { lead: `${rows.length} ${rows.length === 1 ? "configuration" : "configurations"}:`, signals };
}

/** Monitors' rollup: "4 watched: 1 down, 3 fine". */
export function monitorsRollup(rows: readonly EntityRow[]): Rollup {
  const signals: Signal[] = [];
  const add = (tone: Tone, word: string) => {
    const n = toned(rows, tone);
    if (n > 0) signals.push({ tone, text: `${n} ${word}` });
  };
  add("err", "down");
  add("warn", "warning");
  add("ok", "fine");
  return { lead: `${rows.length} watched:`, signals };
}

/**
 * The space a page sits in: the first part of its path line, which for a
 * Confluence page starts at the space (#284). `null` with no path.
 */
export function spaceOf(row: Pick<EntityRow, "path">): string | null {
  const first = row.path?.split(/ › | \/ /)[0]?.trim();
  return first ? first : null;
}

/** Pages' rollup: "3 pages in ENG, OPS", and how many ask something of you. */
export function pagesRollup(rows: readonly EntityRow[]): Rollup {
  const spaces = [...new Set(rows.map(spaceOf).filter((space): space is string => space !== null))];
  const noun = rows.length === 1 ? "page" : "pages";
  const asking = toned(rows, "warn");
  return {
    lead: spaces.length > 0 ? `${rows.length} ${noun} in ${spaces.join(", ")}` : `${rows.length} ${noun}`,
    signals: asking > 0 ? [{ tone: "warn", text: `${asking} ask something of you` }] : [],
  };
}

/** The tone an asset's health draws in; `none` draws none. */
export function assetTone(health: AssetStatus): Tone | null {
  switch (health) {
    case "down":
      return "err";
    case "warn":
      return "warn";
    case "up":
      return "ok";
    default:
      return null;
  }
}

/** One asset as the section draws it. */
export interface AssetLine {
  id: string;
  name: string;
  type: string;
  environment: string | null;
  /** What holds it, by name. */
  on: string | null;
  tone: Tone | null;
}

/** Assets' rollup: "5 assets in prod, stage", and how many have a problem. */
export function assetsRollup(lines: readonly AssetLine[]): Rollup {
  const envs = [...new Set(lines.map((line) => line.environment).filter((env): env is string => !!env))];
  const noun = lines.length === 1 ? "asset" : "assets";
  const bad = lines.filter((line) => line.tone === "err" || line.tone === "warn").length;
  return {
    lead: envs.length > 0 ? `${lines.length} ${noun} in ${envs.join(", ")}` : `${lines.length} ${noun}`,
    signals: bad > 0 ? [{ tone: "err", text: `${bad} with a problem` }] : [],
  };
}

/**
 * Code's rollup (#2401): "6 items", the branches with commits not pushed
 * (`warn`) before the open pull requests (`info`). `unpushed` holds the
 * entity ids of the branches whose checkout on this machine is ahead of its
 * upstream; an id that is not one of the rows' branches counts nothing.
 */
export function codeRollup(rows: readonly EntityRow[], unpushed: ReadonlySet<string>): Rollup {
  const signals: Signal[] = [];
  const notPushed = rows.filter((row) => row.kind === "branch" && unpushed.has(row.entity_id)).length;
  if (notPushed > 0) signals.push({ tone: "warn", text: `${notPushed} not pushed` });
  const open = openPrs(rows);
  if (open > 0) signals.push({ tone: "info", text: `${open} open ${open === 1 ? "PR" : "PRs"}` });
  return { lead: `${rows.length} ${rows.length === 1 ? "item" : "items"}`, signals };
}

/**
 * The one state a section's row on the card draws (#2401): the rollup's
 * worst signal, or `null` when every signal is settled (`ok`, `muted`).
 */
export function worstSignal(rollup: Rollup): Signal | null {
  const asking = rollup.signals.filter((signal) => RANK[signal.tone] < SETTLED);
  return asking.reduce<Signal | null>((worst, signal) => (worst === null || RANK[signal.tone] < RANK[worst.tone] ? signal : worst), null);
}

/** The username knobas knows the reader by in a source, or `null`. */
export function username(source: SourceFacts | undefined): string | null {
  const config = source?.config as Record<string, unknown> | null | undefined;
  const name = config?.["username"];
  return typeof name === "string" && name.trim() !== "" ? name.trim() : null;
}

/**
 * Whether the ticket is assigned to the reader: its assignee (a ticket's
 * `author`, as the Jira adapter maps it) is the username its source is
 * configured with -- the rule `mini_board`'s `mine` reads, on the same two
 * values.
 */
export function isMine(
  detail: Pick<EntityDetail, "author" | "row">,
  sources: readonly SourceFacts[],
): boolean {
  const me = username(sources.find((source) => source.id === detail.row.source_id));
  return me !== null && detail.author !== null && detail.author === me;
}

/** What the ticket page card's *Logged* row draws (#2403). */
export type LoggedRow = {
  /** *2h 10m of 6h*, or the time alone with no estimate. */
  text: string;
  /** *1h 40m yours*, only when somebody else has logged time too. */
  yours: string | null;
  /**
   * The meter under the line, `null` with no estimate: each segment's share
   * of the track in percent, mine first, then the others', both within the
   * estimate, then `past`, the time logged past the estimate (0 until spent
   * passes it), drawn in the error tint. `mine` is 0 unless `yours` is drawn:
   * the logged time is then one segment.
   */
  meter: { mine: number; others: number; past: number } | null;
};

/** Seconds as the card writes a length: whole minutes, `2h 10m`, `0m`. */
const spelled = (seconds: number) => minutesLabel(Math.floor(seconds / 60));

/**
 * The card's *Logged* row (spec #2396): the time spent against the estimate,
 * with a meter whose track is the estimate (or the time spent, once that is
 * longer); the time past the estimate is the track's last segment, in the
 * error tint. Mine is the sum of the worklog's
 * entries whose author is `me`, the source's username; it is told apart only
 * when somebody else has logged too. No estimate draws the time alone and no
 * meter, an estimate and nothing logged draws *0m of …* over an empty track,
 * and neither draws no row (`null`). A zero estimate is no track.
 */
export function loggedRow(
  detail: Pick<EntityDetail, "time_spent_seconds" | "estimate_seconds" | "logged_by">,
  me: string | null,
): LoggedRow | null {
  const estimate = detail.estimate_seconds !== null && detail.estimate_seconds > 0 ? detail.estimate_seconds : null;
  const spent = detail.time_spent_seconds ?? null;
  if (spent === null && estimate === null) return null;
  const logged = spent ?? 0;
  const mineSeconds = me === null ? 0 : (detail.logged_by ?? []).filter((entry) => entry.author === me).reduce((sum, entry) => sum + entry.seconds, 0);
  const mine = Math.min(mineSeconds, logged);
  const split = mine > 0 && logged - mine > 0;
  const yours = split ? `${spelled(mine)} yours` : null;
  if (estimate === null) return { text: spelled(logged), yours, meter: null };
  const track = Math.max(estimate, logged);
  const share = (seconds: number) => (seconds / track) * 100;
  // Within the estimate mine comes first, then the others'; past it is one segment.
  const within = Math.min(logged, estimate);
  const mineWithin = split ? Math.min(mine, within) : 0;
  return {
    text: `${spelled(logged)} of ${spelled(estimate)}`,
    yours,
    meter: { mine: share(mineWithin), others: share(within - mineWithin), past: share(logged - within) },
  };
}

/**
 * Whether the job offers *Start work* (R-4.9): a To Do ticket assigned to the
 * reader, the same test the Tickets preview's button makes.
 */
export function offersStartWork(status: string | null, mine: boolean): boolean {
  return mine && (status?.toLowerCase() ?? "") === "to do";
}

/** What the card's one button does (spec #2396). */
export type FootDoes = "start-work" | "resume" | "choose" | "stop" | "start-timer";

/**
 * The ticket page card's one button (spec #2396): while reading, the decision
 * that pins the ticket, *Start work* on a To Do ticket of mine, *Resume work*
 * on the rest of mine, *Work on this* on anyone else's, and none on a done
 * ticket; once pinned, the timer, *Stop and log* while it runs on the ticket,
 * else *Start timer*. Its label is all it says: no line goes under it.
 */
export function footAction(ticket: {
  pinned: boolean;
  status: string | null;
  mine: boolean;
  timerOnIt: boolean;
}): { label: string; does: FootDoes } | null {
  if (ticket.pinned) {
    return ticket.timerOnIt ? { label: "Stop and log…", does: "stop" } : { label: "Start timer", does: "start-timer" };
  }
  if ((ticket.status?.toLowerCase() ?? "") === "done") return null;
  if (offersStartWork(ticket.status, ticket.mine)) return { label: "Start work", does: "start-work" };
  return ticket.mine ? { label: "Resume work", does: "resume" } : { label: "Work on this", does: "choose" };
}

/** One row of a job section, whatever its kind. */
export interface SectionRow {
  id: string;
  /** The item's full view (R-4.10). */
  href: string;
  title: string;
  mono: boolean;
  /** Where it sits: a repository, a space path. Drawn mono before `sub`. */
  repo: string | null;
  sub: string;
  tone: Tone | null;
  chip: { text: string; tone: Tone } | null;
  /** The label of a row from the parent (or, from TF5, a link set). */
  from: string | null;
}
