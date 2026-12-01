import { expect, test } from "vitest";

import type { AuthState, CredentialHealth, SourceSyncStatus } from "../ipc/sources";
import { healthyRollup, queueLabel, queuedWords, sourceReadings, waitingWords, type ReadingTone, type SourceReading } from "./status";

const NOW = new Date("2026-08-22T14:32:00Z");

function health(id: string, state: AuthState, checked = "2026-08-22T13:54:00Z"): CredentialHealth {
  return { source_id: id, state, checked_at: checked, detail: null, secret_expires_at: null };
}

function synced(id: string, finished: string | null, outcome: SourceSyncStatus["last_outcome"] = "ok"): SourceSyncStatus {
  return {
    source_id: id,
    running: false,
    run_id: null,
    started_at: null,
    last_finished_at: finished,
    last_outcome: outcome,
    next_run_at: null,
    backoff_until: null,
    last_changed: null,
  };
}

const SOURCES = [
  { id: "jira", display_name: "Jira" },
  { id: "confluence", display_name: "Confluence" },
  { id: "teamcity", display_name: "TeamCity" },
];

test("reads like prototype-6's status bar: the first says synced, a 401 says so", () => {
  const readings = sourceReadings(
    SOURCES,
    [health("jira", "ok"), health("confluence", "ok"), health("teamcity", "unauthorized")],
    [
      synced("jira", "2026-08-22T14:28:00Z"),
      synced("confluence", "2026-08-22T14:28:00Z"),
      synced("teamcity", "2026-08-22T13:54:00Z", "unauthorized"),
    ],
    NOW,
  );
  expect(readings).toEqual([
    { id: "jira", text: "Jira synced 4 min ago", tone: "ok", syncedAt: "2026-08-22T14:28:00Z", fix: null },
    { id: "confluence", text: "Confluence 4 min ago", tone: "ok", syncedAt: "2026-08-22T14:28:00Z", fix: null },
    { id: "teamcity", text: "TeamCity: sign-in failed 38 min ago (401)", tone: "err", syncedAt: "2026-08-22T13:54:00Z", fix: "Re-enter password" },
  ]);
});

test("a missing credential needs the reader too, in the source's noun; an unreachable server does not", () => {
  const readings = sourceReadings(
    [
      { id: "gitea", display_name: "Gitea", auth_kind: "Pat" },
      { id: "kuma", display_name: "Uptime Kuma", auth_kind: "ApiToken" },
      { id: "confluence", display_name: "Confluence", auth_kind: "UserPassword" },
    ],
    [health("gitea", "unreachable"), health("kuma", "missing_secret"), health("confluence", "missing_secret")],
    [synced("gitea", "2026-08-22T14:00:00Z")],
    NOW,
  );
  expect(readings).toEqual([
    { id: "gitea", text: "Gitea unreachable, synced 32 min ago", tone: "warn", syncedAt: "2026-08-22T14:00:00Z", fix: null },
    { id: "kuma", text: "Uptime Kuma: no token stored", tone: "err", syncedAt: null, fix: "Enter token" },
    { id: "confluence", text: "Confluence: no password stored", tone: "err", syncedAt: null, fix: "Enter password" },
  ]);
});

test("a refused token source is told to re-enter its token (#1405)", () => {
  const [reading] = sourceReadings(
    [{ id: "gitea", display_name: "Gitea", auth_kind: "Pat" }],
    [health("gitea", "unauthorized")],
    [],
    NOW,
  );
  expect(reading).toEqual({ id: "gitea", text: "Gitea: sign-in failed 38 min ago (401)", tone: "err", syncedAt: null, fix: "Re-enter token" });
});

test("before the source list answers, the health store's ids are the names", () => {
  expect(sourceReadings(null, [health("jira", "ok")], [], NOW)).toEqual([
    { id: "jira", text: "jira not synced yet", tone: "muted", syncedAt: null, fix: null },
  ]);
});

function healthy(tone: ReadingTone, syncedAt: string | null = null): SourceReading {
  return { id: syncedAt ?? tone, text: "named", tone, syncedAt, fix: null };
}

test("two healthy sources are named; past that they are one line that keeps the oldest age", () => {
  const late = healthy("ok", "2026-08-22T14:28:00Z");
  const early = healthy("ok", "2026-08-22T13:32:00Z");
  expect(healthyRollup([late, early], NOW)).toBeNull();
  expect(healthyRollup([late, early, healthy("ok", "2026-08-22T14:00:00Z")], NOW)).toEqual({
    text: "3 synced",
    rest: "oldest 1 h ago",
    tone: "ok",
  });
});

test("the rollup says what is not synced, and its dot takes the worst of what it counts", () => {
  const synced = healthy("ok", "2026-08-22T14:28:00Z");
  expect(healthyRollup([synced, healthy("info"), healthy("muted")], NOW)).toEqual({
    text: "Syncing 1 source…",
    rest: "1 synced 4 min ago, 1 not synced yet",
    tone: "info",
  });
  expect(healthyRollup([healthy("info"), healthy("warn"), healthy("muted")], NOW)).toEqual({
    text: "Syncing 1 source…, 1 needs a look",
    rest: "1 not synced yet",
    tone: "warn",
  });
  expect(healthyRollup([healthy("muted"), healthy("muted"), healthy("muted")], NOW)).toEqual({
    text: "3 not synced yet",
    rest: null,
    tone: "muted",
  });
});

test("what wants the reader stays with the count; only the age may drop out of sight", () => {
  const synced = healthy("ok", "2026-08-22T14:28:00Z");
  expect(healthyRollup([synced, synced, healthy("warn", "2026-08-22T14:28:00Z")], NOW)).toEqual({
    text: "2 synced, 1 needs a look",
    rest: "oldest 4 min ago",
    tone: "warn",
  });
});

test("a sync that left part of the source out is amber, as on its Settings row (#2374)", () => {
  const partial: CredentialHealth = { ...health("jira", "ok"), detail: "boards unavailable" };
  const [reading] = sourceReadings([SOURCES[0]!], [partial], [synced("jira", "2026-08-22T14:28:00Z")], NOW);
  expect(reading).toEqual({
    id: "jira",
    text: "Jira synced 4 min ago, boards unavailable",
    tone: "warn",
    syncedAt: "2026-08-22T14:28:00Z",
    fix: null,
  });
});

test("the queue count in words", () => {
  expect(queuedWords(0)).toBe("No queued writes");
  expect(queuedWords(1)).toBe("1 queued write");
  expect(queuedWords(3)).toBe("3 queued writes");
});

/**
 * The bar's queue control (#1409): waiting writes and the ones that need a
 * decision, held plus refused. The decision part is absent at zero.
 */
test("the queue control counts the writes that need a decision too", () => {
  const read = (pending: number, decisions: number) => {
    const label = queueLabel(pending, decisions);
    return [label.queued, label.decide].filter((part) => part !== null).join(" · ");
  };
  expect(read(1, 3)).toBe("1 queued write · 3 need you");
  expect(read(0, 3)).toBe("0 queued writes · 3 need you");
  expect(read(2, 0)).toBe("2 queued writes");
  expect(queueLabel(2, 0).decide).toBeNull();
  expect(read(0, 0)).toBe("No queued writes");
});

test("a source by hand reads its last sync as a clock time, by hand (ADR-0056)", () => {
  const finished = "2026-08-22T10:22:00Z";
  const at = new Date(finished);
  const clock = `${String(at.getHours()).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`;
  const [first, second] = sourceReadings(
    [
      { id: "pw", display_name: "Team passwords", sync_by_hand: true },
      { id: "pw2", display_name: "Tidewater org", sync_by_hand: true },
    ],
    [health("pw", "ok"), health("pw2", "ok")],
    [synced("pw", finished), synced("pw2", finished)],
    NOW,
  );
  expect(first!.text).toBe(`Team passwords synced ${clock}, by hand`);
  expect(second!.text).toBe(`Tidewater org ${clock}, by hand`);
  expect(first!.tone).toBe("ok");
});

/**
 * A source synced by hand (ADR-0056) is as old as its last press, which says
 * nothing about whether the scheduler keeps up (#2527): the rollup's count and
 * *oldest* are the auto-synced sources'. Only when every source is by hand does
 * the rollup say so.
 */
test("the rollup leaves sources synced by hand out of its count and its oldest age (#2527)", () => {
  const [pw] = sourceReadings(
    [{ id: "pw", display_name: "Team passwords", sync_by_hand: true }],
    [health("pw", "ok")],
    [synced("pw", "2026-08-19T09:00:00Z")],
    NOW,
  );
  expect(pw!.byHand).toBe(true);
  const auto = (at: string) => ({ ...healthy("ok", at), id: `auto-${at}` });
  expect(healthyRollup([auto("2026-08-22T14:28:00Z"), auto("2026-08-22T14:00:00Z"), pw!], NOW)).toEqual({
    text: "2 synced",
    rest: "oldest 32 min ago",
    tone: "ok",
  });
  expect(healthyRollup([auto("2026-08-22T14:28:00Z"), pw!, { ...pw!, id: "pw2" }], NOW)).toEqual({
    text: "1 synced 4 min ago",
    rest: null,
    tone: "ok",
  });
});

test("the rollup says by hand only when every source it counts is synced by hand (#2527)", () => {
  const pw: SourceReading = { id: "pw", text: "named", tone: "ok", syncedAt: "2026-08-19T09:00:00Z", fix: null, byHand: true };
  expect(healthyRollup([pw, { ...pw, id: "pw2" }, { ...pw, id: "pw3" }], NOW)).toEqual({
    text: "3 synced by hand",
    rest: null,
    tone: "ok",
  });
  expect(healthyRollup([pw, { ...pw, id: "pw2" }, healthy("muted")], NOW)).toEqual({
    text: "1 not synced yet",
    rest: null,
    tone: "muted",
  });
});

test("a run held back for removing most of a kind says what it held, not a 401 (#2702)", () => {
  const hold = { kind: "page", plural: "pages", tombstones: 58, live: 64, accepted: false };
  const held = { ...health("confluence", "unauthorized"), hold };
  const run = [synced("confluence", "2026-08-22T13:54:00Z", "unauthorized")];
  expect(sourceReadings([{ id: "confluence", display_name: "Confluence" }], [held], run, NOW)).toEqual([
    { id: "confluence", text: "Confluence: sync held, would remove 58 of 64 pages", tone: "err", syncedAt: "2026-08-22T13:54:00Z", fix: "Re-enter password" },
  ]);
  const accepted = { ...held, hold: { ...hold, accepted: true } };
  expect(sourceReadings([{ id: "confluence", display_name: "Confluence" }], [accepted], run, NOW)[0]!.text).toBe(
    "Confluence: removal of 58 pages accepted",
  );
});

test("#2748: while a source does not answer, the queue control says how many writes wait for it", () => {
  const row = (source_id: string, state: "pending" | "held", wait_reason: "unreachable" | "unauthorized" | null) => ({ source_id, state, wait_reason });
  const names = (id: string) => ({ yard: "Harbour yard", quay: "Quay" })[id] ?? id;
  expect(waitingWords([], names)).toBeNull();
  expect(waitingWords([row("yard", "pending", null), row("yard", "held", null), row("yard", "pending", "unauthorized")], names), "only a source that does not answer").toBeNull();
  expect(waitingWords([row("yard", "pending", "unreachable")], names)).toBe("1 write waits for Harbour yard");
  expect(waitingWords([row("yard", "pending", "unreachable"), row("yard", "pending", "unreachable")], names)).toBe("2 writes wait for Harbour yard");
  expect(waitingWords([row("yard", "pending", "unreachable"), row("quay", "pending", "unreachable")], names)).toBe("2 writes wait for Harbour yard and Quay");
});
