/**
 * The Tickets page's reads, with no mount (#1319, spec #1304): the typing
 * pause on a fake clock, the generations that drop an older answer, the cap
 * an expanded column raises, the total counted once per base, lanes paged by
 * ten, a scope change that starts fresh, and the preview's own generation.
 * Every port answers when the test says so.
 */
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { BoardPage, LanesAsked, MiniBoard, MiniBoardCard, MiniBoardColumn } from "../../ipc/entity";
import { createBoardReader, type BoardReaderPorts, type BoardView, type ViewSessions } from "./board-reader.svelte";
import { waitFor } from "../../shell/test-wait";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

/** Lets every settled promise's callbacks run. */
const flush = () => vi.advanceTimersByTimeAsync(0);

interface Read {
  perColumn: number | null;
  query: string | null;
  savedView: string | null | undefined;
  lanes: LanesAsked | null | undefined;
  role: string | undefined;
  page: BoardPage | null | undefined;
  answer: (board: MiniBoard) => void;
  fail: (error: Error) => void;
}

function card(key: string, assignee: string | null = null, status: string | null = null): MiniBoardCard {
  return {
    entity_id: `jira:${key}`,
    source_id: "jira",
    key,
    title: key,
    status,
    priority: null,
    issue_type: null,
    assignee,
    updated_at: null,
    path: null,
    parent_title: null,
    mine: false,
    labels: [],
    comment_count: null,
    signals: [],
  };
}

function board(...columns: MiniBoardColumn[]): MiniBoard {
  return { columns, sources: [], lanes: [], more_lanes: 0 };
}

function fakes() {
  const reads: Read[] = [];
  const ports: BoardReaderPorts = {
    board: (perColumn, query, savedView, lanes, role, page) =>
      new Promise((answer, fail) => reads.push({ perColumn, query, savedView, lanes, role, page, answer, fail })),
  };
  const sessions: ViewSessions = $state({ views: {} });
  const view: BoardView = $state({ columns: [], layout: "board", lanes: "none" });
  const reader = createBoardReader(ports, { typingPause: 40, sessions, view: () => view });
  /** What each read asked for, without its answer. */
  const asked = () => reads.map(({ perColumn, query, lanes }) => (lanes ? { perColumn, query, lanes } : { perColumn, query }));
  return { reader, reads, sessions, view, asked };
}

const ALL = { key: "", base: "", savedView: null };

const NO_WORDS = { query: "", words: false };

/** A column named `status`; its cards stand in `own`, the name's status unless a view's column gathers another. */
function column(status: string, total: number, drawn = total, own: string = status): MiniBoardColumn {
  return {
    status,
    cards: Array.from({ length: Math.min(total, drawn) }, (_, i) => card(`${status[0]}-${i + 1}`, null, own)),
    total,
  };
}

/** Twelve To Do (eight sent) and five Done (eight sent): the board an uncapped first read answers. */
const FIRST = board(column("To Do", 12, 8), column("Done", 5));

test("an older answer never lands: not one a later read overtook, nor one out when the next key was typed", async () => {
  // On the reader's own clock: the read for a typed key goes when its pause allows, and the test waits for it.
  vi.useRealTimers();
  /** A task later: every answer given so far has landed or been dropped. */
  const landed = () => new Promise((resolve) => setTimeout(resolve, 0));
  const { reader, reads } = fakes();
  reader.open(ALL, NO_WORDS);
  reader.refresh();
  // The second read answers first; the first answers late and is dropped.
  reads[1]!.answer(board(column("Done", 1)));
  reads[0]!.answer(FIRST);
  await landed();
  expect(reader.board?.columns.map((c) => c.status)).toEqual(["Done"]);

  reader.setFilter({ query: "x", words: true });
  await waitFor(() => expect(reads, "the read for the typed key").toHaveLength(3));
  // A key typed while the read for "x" is out: that answer never draws.
  reader.setFilter({ query: "xy", words: true });
  reads[2]!.answer(board(column("To Do", 7)));
  await landed();
  expect(reader.board?.columns.map((c) => c.status)).toEqual(["Done"]);
  reads[2]!.fail(new Error("too late"));
  await landed();
  expect(reader.failed).toBeNull();
  reader.close();
});

test("a ticket's sub-tasks read every card and leave the ticket out, so its count is theirs (the live run, 2026-11-09)", async () => {
  const { reader, reads, asked } = fakes();
  reader.open({ key: "", base: "under:PAY-219", savedView: null, without: "PAY-219" }, { query: "under:PAY-219", words: false });
  expect(asked()).toEqual([{ perColumn: null, query: "under:PAY-219" }]);
  reads[0]!.answer(board({ status: "To Do", cards: [card("PAY-266"), card("PAY-254")], total: 2 }, { status: "Done", cards: [card("PAY-219")], total: 1 }));
  await flush();
  expect(reader.board?.columns.map((c) => [c.status, c.total])).toEqual([["To Do", 2]]);
  expect(reader.total).toBe(2);
});
