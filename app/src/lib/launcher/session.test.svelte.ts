/**
 * The three rules a launcher box gets wrong, pinned one at a time.
 *
 * Debounce, sequencing and selection reset are all invisible when they work
 * and all indistinguishable from "the app is slow" or "the app is flaky" when
 * they do not. None of them is observable from a screenshot, so none of them
 * can be QA'd by driving the app — which is exactly why they live in a module
 * with no DOM in it.
 */
import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { LauncherHome, SearchQuery, SearchResponse } from "../ipc";
import { askedAs, Session } from "./session.svelte";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

/** A response carrying one hit per title, so a test can tell answers apart. */
function answer(raw: string, titles: string[] = ["one"]): SearchResponse {
  return {
    interpreted: {
      text: raw,
      prefix: null,
      filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] },
      unknown_tokens: [],
      left_out_tokens: [],
    },
    groups: [
      {
        kind: "ticket",
        label: "Ticket",
        plural: "Tickets",
        monogram: "TK",
        total: titles.length,
        hits: titles.map((title, i) => ({
          entity_id: `jira:${title}-${i}`,
          kind: "ticket",
          source_id: "jira",
          updated_at: null,
          synced_at: "2026-08-25T12:00:00Z",
          path: null,
          state: null,
          title,
          rank: 1,
          snippet: [],
          excerpts: [],
        })),
      },
    ],
    total: titles.length,
    took_ms: 1,
    coverage: [],
    order: "whole",
  };
}

const EMPTY_HOME: LauncherHome = {
  recent: [],
  favourites: [],
  sources: [],
  pending_writes: 0,
  notes_shown: true,
};

function ports(search: (q: SearchQuery) => Promise<SearchResponse>) {
  return { search, launcherHome: async () => EMPTY_HOME };
}

/**
 * The bug this exists for: a broad query is slow, the next keystroke narrows
 * it, the narrow answer paints — and then the broad one lands and replaces it.
 * The rows under the cursor become an answer to a question nobody is asking,
 * and it only happens on a corpus big enough for two queries to overtake.
 */
test("an answer overtaken by a newer one is dropped", async () => {
  const gates: (() => void)[] = [];
  const search = vi.fn(
    (q: SearchQuery) =>
      new Promise<SearchResponse>((resolve) => {
        gates.push(() => resolve(answer(q.raw, [q.raw])));
      }),
  );
  const session = new Session(ports(search));

  session.set("slow");
  session.set("fast");
  expect(search).toHaveBeenCalledTimes(2);

  // The *newer* request answers first…
  gates[1]?.();
  await vi.advanceTimersByTimeAsync(0);
  expect(session.response?.interpreted.text).toBe("fast");

  // …and the older one lands afterwards and must change nothing.
  gates[0]?.();
  await vi.advanceTimersByTimeAsync(0);
  expect(
    session.response?.interpreted.text,
    "a stale answer overwrote a newer one — the box will read as jumping",
  ).toBe("fast");
});

test("a real failure is reported, with the code's message", async () => {
  const session = new Session(
    ports(async () => {
      throw { code: "invalid", message: "query is 600 characters", source_id: null };
    }),
  );
  session.set("x");
  await vi.advanceTimersByTimeAsync(0);
  expect(session.error).toBe("query is 600 characters");
  expect(session.response).toBeNull();
});

/**
 * The clear outranks whatever is still in flight (#1668, FE-4). Without that,
 * the answer to the text that was just cleared is still the newest request
 * when it lands, so it is written back under an empty box -- and the next
 * keystroke draws its rows for one round trip before its own answer arrives.
 */
test("clearing the box before an answer lands drops that answer", async () => {
  const gates: (() => void)[] = [];
  const search = vi.fn(
    (q: SearchQuery) =>
      new Promise<SearchResponse>((resolve) => {
        gates.push(() => resolve(answer(q.raw, [q.raw])));
      }),
  );
  const session = new Session(ports(search));

  session.set("payouts");
  expect(session.pending).toBe(true);
  session.set("");
  expect(session.pending).toBe(false);

  gates[0]?.();
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  expect(session.response, "the answer to the cleared text was applied").toBeNull();
  expect(session.pending).toBe(false);

  // The next keystroke, before its own answer: nothing of `payouts` is drawn.
  session.type("p");
  flushSync();
  expect(session.rows.some((row) => row.kind === "hit")).toBe(false);
});

/**
 * The panel is chosen from the *backend's* interpretation, never from the raw
 * text (ruling P2). A frontend that read the leading `?` itself would be a
 * second grammar, and the `?` card is the one surface where a second grammar
 * is guaranteed to be noticed last.
 */
test("the panel follows the backend's prefix, not the typed characters", async () => {
  const session = new Session(
    ports(async (q) => {
      const response = answer(q.raw, []);
      response.groups = [];
      response.interpreted.prefix = q.raw.startsWith("?") ? "help" : null;
      return response;
    }),
  );

  session.raw = "?";
  expect(session.mode, "no answer yet, so nothing has been interpreted: the list is what it was").toBe("board");

  session.set("?");
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  expect(session.mode).toBe("help");
  expect(session.rows.length).toBeGreaterThan(8);
});

// -- a pasted link (#496) ----------------------------------------------------

/**
 * The link the session goes to instead of the search engine.
 *
 * Two rules live here and neither is visible on screen: which of the two
 * backend reads a keystroke reaches, and whether the resolver's answers are
 * sequenced the way the search's are. Both are exactly what this module
 * exists to hold.
 */
const PASTED = "https://jira.example/browse/PAY-231";
const FOUND = { entity_id: "jira:PAY-231", kind: "ticket" };
/**
 * The other direction of the same rule, and the one that does damage.
 *
 * Ordering the answers is not enough on its own: the launcher **navigates** on
 * a resolved paste, so an answer that arrives after the reader has gone back
 * to typing a query would open an entity nobody is asking about and close the
 * box over it. The counters cannot see that — a search issued after the paste
 * bumps `#issued` but does not *apply* until its own answer lands, so the
 * stale resolve passes the "is this older than what has been applied" guard.
 * What closes it is the box itself: the answer is only good if the box still
 * holds the URL it was asked about.
 */
test("an answer to a paste the reader has typed over is dropped", async () => {
  let settle: ((match: typeof FOUND) => void) | undefined;
  const session = new Session({
    // The query is still in flight when the older paste answers, which is the
    // whole point: a search that had already applied would have moved
    // `#applied` past the paste and the counters alone would have caught it.
    search: () => new Promise(() => {}),
    launcherHome: async () => EMPTY_HOME,
    resolveUrl: () => new Promise((resolve) => (settle = resolve)),
  });

  session.set(PASTED);
  // The reader keeps typing, and what is in the box is a query again.
  session.set("sepa");
  await vi.advanceTimersByTimeAsync(0);
  settle!(FOUND);
  await vi.advanceTimersByTimeAsync(0);

  expect(session.urlAnswer, "nothing to navigate on").toBeNull();
  expect(session.url).toBeNull();
  // The search is still out, so the list is what it was.
  expect(session.mode).toBe("board");
  expect(session.owed).toBe(true);
});

test("a pull request written as a developer writes it is asked as one, and anything else goes as typed (F-066)", () => {
  for (const raw of ["PR 142", "pr 142", "PR #142", "PR#142", " pull request 142 "]) expect(askedAs(raw), raw).toBe("#p 142");
  for (const raw of ["142", "#142", "PR-142", "pr142", "PR 142 retry", "#t PR 142", "prose 142"]) expect(askedAs(raw), raw).toBe(raw);
});
