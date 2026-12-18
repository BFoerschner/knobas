/**
 * The status bar's per-source readings (#809, R-1.5), in prototype-6's words:
 *
 *     Jira synced 4 min ago · Confluence 4 min ago ·
 *     TeamCity: sign-in failed 38 min ago (401) [Re-enter password]
 *
 * The first source that says *synced* carries the verb and the rest leave it
 * out, as the prototype does. That is the first such reading, not the first
 * source: after *Jira failed 3 min ago* a bare *Confluence 4 min ago* would
 * read as failed too (#2929). A source whose credential the reader has to fix
 * (rejected, or none stored) is drawn in err tone and carries *Re-enter password*, or
 * *Re-enter token* for a token source (#1405). An
 * unreachable server is said in plain words and nothing more: the scheduler
 * retries it on its own (P7), and there is nothing to re-enter.
 */
import type { AuthState, CredentialHealth, QueuedWrite, SourceSummary, SourceSyncStatus } from "../ipc/sources";
import { ago } from "../shell/time";
import { clockLabel } from "../time/format";

import { clipSaid, credentialFix, failedWords, holdWords, secretNoun } from "./settings/settings";

/** A reading's state, which draws its dot. */
export type ReadingTone = "ok" | "info" | "warn" | "err" | "muted";

export interface SourceReading {
  id: string;
  text: string;
  tone: ReadingTone;
  /** When the source last finished a sync; `null` before its first. */
  syncedAt: string | null;
  /**
   * The credential needs the reader: err tone and this link, *Re-enter
   * password* or *Re-enter token*. `null` for a source that needs nothing.
   */
  fix: string | null;
  /**
   * The source syncs only when pressed (ADR-0056), so its age says nothing
   * about the scheduler: the rollup leaves it out (#2527). Absent for the rest.
   */
  byHand?: true;
}

/** What a credential the reader has to fix is called, by state, in the source's noun. */
const FAILURE: Partial<Record<AuthState, (when: string, noun: string) => string>> = {
  unauthorized: (when) => `sign-in failed ${when} (401)`,
  missing_secret: (_, noun) => `no ${noun} stored`,
};

/** What a reading needs of a source: its name, what its credential is called, and its last run (#2929). */
type Named = Pick<SourceSummary, "id" | "display_name"> & Partial<Pick<SourceSummary, "auth_kind" | "sync_by_hand" | "last_run">>;

export function sourceReadings(
  sources: Named[] | null,
  health: CredentialHealth[],
  sync: SourceSyncStatus[],
  now: Date = new Date(),
): SourceReading[] {
  // The source list names them; until it answers, the health store's ids
  // are still every source there is, and an id is a true name.
  const named: Named[] =
    sources ?? health.map((row) => ({ id: row.source_id, display_name: row.source_id }));
  // Whether a reading has said *synced* yet: only the first one does.
  let verbSaid = false;
  return named.map((source) => {
    const reading = readingOf(source);
    return source.sync_by_hand ? { ...reading, byHand: true } : reading;
  });

  function readingOf(source: Named): SourceReading {
    const state = health.find((row) => row.source_id === source.id);
    const run = sync.find((row) => row.source_id === source.id);
    const name = source.display_name || source.id;
    const failure = state ? FAILURE[state.state] : undefined;
    // A run held back for removing most of a kind (#2702) failed no sign-in.
    if (state?.hold) {
      const text = `${name}: ${holdWords(state.hold)}`;
      return { id: source.id, text, tone: "err", syncedAt: run?.last_finished_at ?? null, fix: credentialFix(source.auth_kind, state.state) };
    }
    if (state && failure) {
      const failedAt =
        run?.last_outcome === "unauthorized" ? run.last_finished_at : state.checked_at;
      const text = `${name}: ${failure(ago(failedAt, now), secretNoun(source.auth_kind))}`;
      return { id: source.id, text, tone: "err", syncedAt: run?.last_finished_at ?? null, fix: credentialFix(source.auth_kind, state.state) };
    }
    const syncedAt = run?.last_finished_at ?? null;
    if (run?.running) return { id: source.id, text: `${name} syncing…`, tone: "info", syncedAt, fix: null };
    if (!run?.last_finished_at) {
      return { id: source.id, text: `${name} not synced yet`, tone: "muted", syncedAt, fix: null };
    }
    if (state?.state === "unreachable") {
      return { id: source.id, text: `${name} unreachable, synced ${ago(run.last_finished_at, now)}`, tone: "warn", syncedAt, fix: null };
    }
    // A run that failed (#2929) writes no health, so an `ok` one still holds the last good run's left-out line: the
    // run's outcome is read first, in its Settings row's words, so the two agree.
    if (run.last_outcome === "error") {
      return { id: source.id, text: `${name} ${failedWords(source.last_run, run, run.last_finished_at, now)}`, tone: "warn", syncedAt, fix: null };
    }
    const verb = verbSaid ? "" : " synced";
    verbSaid = true;
    // A source by hand says when it was last pressed, as a clock reading: *Team passwords 10:22, by hand* (ADR-0056).
    const synced = source.sync_by_hand
      ? `${name}${verb} ${clockLabel(run.last_finished_at, now, true)}, by hand`
      : `${name}${verb} ${ago(run.last_finished_at, now)}`;
    // A good credential that left part of the source out (#2374): amber here as on its Settings row, so the two agree.
    if (state?.state === "ok" && state.detail) return { id: source.id, text: `${synced}, ${clipSaid(state.detail)}`, tone: "warn", syncedAt, fix: null };
    return { id: source.id, text: synced, tone: "ok", syncedAt, fix: null };
  }
}

/**
 * The healthy readings as one line, past the two the bar has room to name:
 * *5 synced, oldest 4 min ago*. The oldest sync is the one age worth keeping,
 * because it says whether anything has gone stale. While a run goes it leads,
 * *Syncing 1 source…*, and *5 syncing* for more than one (F-645, #3004), since
 * what is happening now is what the bar is looked at for and the page's rows say
 * the same. Two that both sync are one line too, over their one bar. `text` is the part that has
 * to fit and `rest` what may drop out of sight. `null` for any other two or fewer,
 * which the bar names one by one.
 *
 * A source synced by hand counts in neither *N synced* nor *oldest*: its age
 * is when it was last pressed, and a week-old press would make the scheduled
 * sources look stale (#2527). Only when every reading is such a source does the
 * line say *N synced by hand*.
 */
export function healthyRollup(healthy: readonly SourceReading[], now: Date = new Date()): { text: string; rest: string | null; tone: ReadingTone } | null {
  const having = (tone: ReadingTone) => healthy.filter((reading) => reading.tone === tone);
  if (healthy.length <= 2 && having("info").length < 2) return null;
  const settled = having("ok");
  const synced = settled.filter((reading) => !reading.byHand);
  if (synced.length === 0 && settled.length === healthy.length) {
    return { text: `${settled.length} synced by hand`, rest: null, tone: "ok" };
  }
  const oldest = synced.map((reading) => reading.syncedAt).filter((at) => at !== null).sort()[0];
  const looks = having("warn").length;
  // What must stay: how many synced, and anything that wants the reader. The rest may drop out of sight.
  const going = having("info").length;
  const count = synced.length === 1 ? [`1 synced ${ago(oldest, now)}`] : synced.length > 1 ? [`${synced.length} synced`] : [];
  const first = [
    ...(going > 0 ? [going === 1 ? "Syncing 1 source…" : `${going} syncing`] : count),
    ...(looks > 0 ? [`${looks} need${looks === 1 ? "s" : ""} a look`] : []),
  ];
  const second = [
    ...(going > 0 ? count : []),
    ...(synced.length > 1 ? [`oldest ${ago(oldest, now)}`] : []),
    ...(having("muted").length > 0 ? [`${having("muted").length} not synced yet`] : []),
  ];
  const lines = first.length > 0 ? [first.join(", "), ...second] : second;
  const tone: ReadingTone = having("warn").length > 0 ? "warn" : having("info").length > 0 ? "info" : synced.length > 0 ? "ok" : "muted";
  return { text: lines[0]!, rest: lines.length > 1 ? lines.slice(1).join(", ") : null, tone };
}

/**
 * The queue control's words while writes wait for a source that does not answer (#2748, the mockup's *1 write waits
 * for prod-01*): how many, and for which sources by name. `null` when none waits so: a write waits for its source, not
 * for the reader, until the source answers again, so the reader learns why nothing lands.
 */
export function waitingWords(rows: readonly Pick<QueuedWrite, "source_id" | "state" | "wait_reason">[], nameOf: (sourceId: string) => string): string | null {
  const waiting = rows.filter((row) => row.state === "pending" && row.wait_reason === "unreachable");
  if (waiting.length === 0) return null;
  const sources = [...new Set(waiting.map((row) => row.source_id))].map(nameOf);
  const named = sources.length === 1 ? sources[0]! : `${sources.slice(0, -1).join(", ")} and ${sources.at(-1)!}`;
  return `${waiting.length} ${waiting.length === 1 ? "write waits" : "writes wait"} for ${named}`;
}

/** *3 queued writes*, *1 queued write*, *No queued writes*. */
export function queuedWords(pending: number): string {
  if (pending === 0) return "No queued writes";
  return `${pending} queued write${pending === 1 ? "" : "s"}`;
}

/**
 * The bar's queue control (#1409): *1 queued write · 3 need you*.
 *
 * `decisions` is held plus refused (`decisionsIn`): writes that never move on
 * their own, which the bar is where to ask about (CONTEXT.md, *Pending
 * write*). `decide` is `null` at zero, and with nothing waiting either the
 * control reads the idle *No queued writes*. With decisions and nothing
 * waiting the count says *0 queued writes*, so the label still names what the
 * control opens.
 */
export function queueLabel(pending: number, decisions: number): { queued: string; decide: string | null } {
  if (decisions === 0) return { queued: queuedWords(pending), decide: null };
  return { queued: pending === 0 ? "0 queued writes" : queuedWords(pending), decide: `${decisions} need you` };
}
