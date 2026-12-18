/**
 * The write queue panel and the state behind it (issue #42).
 *
 * What is asserted is what a reader can see and do: a write that needs a
 * decision is somewhere different from one that needs patience, a held write
 * shows both versions, the three choices reach the three commands — and,
 * above all, **nothing moves a held write on its own**. The engine has that
 * pinned in Rust twice over; this is the half that stops a convenience
 * affordance putting it back.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { flushSync, mount, unmount } from "svelte";
import { beforeEach, expect, test, vi } from "vitest";

import type { QueueCounts, QueuedWrite } from "../ipc/sources";
import { waitFor } from "./test-wait";

const calls: { command: string; args: unknown }[] = [];
let rows: QueuedWrite[] = [];
let counts: QueueCounts = { pending: 0, held: 0, refused: 0 };
/** Set to make the next command reject, so the error path is reachable. */
let reject: unknown = null;
/** Set to make every flush a send that never answers (#775). */
let flushHold: Promise<void> | null = null;
/** Set to make every apply a call that never answers, so the store stays busy (#1671). */
let applyHold: Promise<void> | null = null;

function record<T>(command: string, args: unknown, value: T): Promise<T> {
  calls.push({ command, args });
  if (reject !== null) {
    const error = reject;
    reject = null;
    return Promise.reject(error);
  }
  return Promise.resolve(value);
}

vi.mock("../ipc/sources", () => ({
  pendingWrites: () => record("pending_writes", null, rows),
  writeQueueCounts: () => record("write_queue_counts", null, counts),
  flushWrites: (sourceId: string | null) =>
    flushHold ?? record("flush_writes", { sourceId }, undefined),
  applyHeldWrite: (id: number) => applyHold ?? record("apply_held_write", { id }, undefined),
  discardWrite: (id: number) =>
    // The fake queue actually forgets the row, so "the row is untouched" is
    // something a test reads off the panel rather than infers from the call
    // log. A rejected discard leaves the rows alone, which is the truth as
    // well: nothing settled.
    record("discard_write", { id }, undefined).then(() => {
      rows = rows.filter((row) => row.id !== id);
    }),
  amendWrite: (id: number, payload: unknown) => record("amend_write", { id, payload }, undefined),
}));

const { default: WriteQueuePanel } = await import("./WriteQueue.svelte");
const {
  blockers,
  createWriteQueue,
  editableBody,
  movedFile,
  movedValues,
  readSnapshot,
  withBody,
  withdrawnWorklog,
} = await import("./write-queue.svelte");
const { createLayers } = await import("../tf/layers.svelte");
const { toasts, reset: resetToasts } = await import("./toasts.svelte");

/**
 * ADR-0012's canonical sentence, **read out of the ADR at test time**.
 *
 * Not retyped here: a copy in the test is a second place for the wording to
 * drift from the decision record, and a test holding its own copy would go on
 * passing while the surface and the ADR disagreed. `commands/time.rs` does
 * the same for the worklog draft; this side can go further and check the
 * sentence in the *rendered* dialog rather than in the component's source.
 */
function adrSentence(): string {
  const adr = readFileSync(
    join(process.cwd(), "..", "docs/adr/0012-writes-are-at-least-once-no-idempotency-key.md"),
    "utf8",
  );
  const quoted = adr
    .split("\n")
    .find((line) => line.startsWith("> A write knobas was sending"));
  if (quoted === undefined) {
    throw new Error("ADR-0012 no longer states its canonical sentence as a block quote");
  }
  // Collapsed on both sides: the ADR is Prettier-formatted and the component
  // wraps its prose, so a literal comparison would fail on formatting.
  return quoted.replace(/^>\s*/, "").split(/\s+/).join(" ");
}

const NOW = new Date("2026-08-29T12:00:00Z");

function write(over: Partial<QueuedWrite> = {}): QueuedWrite {
  return {
    id: 1,
    source_id: "jira",
    entity_id: "jira:PAY-231",
    op: "comment",
    payload: { Comment: { entity: "jira:PAY-231", body: "on it" } },
    target_snapshot: { op: "comment", live: true, text: "a payout fails" },
    state: "pending",
    wait_reason: "unreachable",
    detail: "connection timed out",
    queued_at: "2026-08-29T11:57:00Z",
    attempted_at: "2026-08-29T11:58:00Z",
    attempts: 1,
    held_snapshot: null,
    settled_at: null,
    source_enabled: true,
    ...over,
  };
}

function held(over: Partial<QueuedWrite> = {}): QueuedWrite {
  return write({
    id: 2,
    state: "held",
    wait_reason: null,
    detail: null,
    held_snapshot: {
      op: "comment",
      live: true,
      text: "a payout fails\n\njonas: already on it",
    },
    ...over,
  });
}

/**
 * A queued worklog — the one op whose withdrawal can bill an hour twice
 * (#331).
 *
 * Its `started` is deliberately a **different day** from `queued_at`, and its
 * `seconds` a different number from every other quantity in this file, so a
 * dialog that named the wrong instant or the wrong length would fail rather
 * than coincidentally agree.
 */
function worklog(over: Partial<QueuedWrite> = {}): QueuedWrite {
  return write({
    id: 4,
    op: "log_work",
    payload: {
      LogWork: {
        entity: "jira:PAY-231",
        started: "2026-08-27T10:00:00Z",
        seconds: 8100,
        comment: "traced the payout retry",
      },
    },
    target_snapshot: { op: "log_work", live: true, text: null },
    ...over,
  });
}

/**
 * Let anything a click started run to the end, then re-render.
 *
 * A `setTimeout(0)` rather than a microtask flush, because the queue's own
 * `act` is three awaits deep — the command, its `.then`, and the re-read that
 * follows — and a macrotask runs after all of them. Without it a *negative*
 * assertion about the panel ("the row is still listed") reads the state as it
 * was before the click's work landed, and passes whatever the button did.
 */
async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

async function render(names: Record<string, string> = {}, onclose: () => void = () => {}) {
  const queue = createWriteQueue();
  await queue.refresh();
  const target = document.createElement("div");
  document.body.append(target);
  const layers = createLayers();
  const app = mount(WriteQueuePanel, {
    target,
    props: { queue, now: NOW, onclose, layers, nameOf: (id: string) => Promise.resolve(names[id] ?? null) },
  });
  flushSync();
  return {
    queue,
    layers,
    target,
    text: () => (target.textContent ?? "").replace(/\s+/g, " "),
    button: (label: string) =>
      [...target.querySelectorAll("button")].find((b) =>
        (b.textContent ?? "").trim().startsWith(label),
      ),
    /** Every open dialog, panel first — a confirmation stacks a second one. */
    dialogs: () => [...target.querySelectorAll<HTMLElement>('[role="dialog"]')],
    section: (heading: string) => {
      const h = [...target.querySelectorAll("h3")].find((node) =>
        (node.textContent ?? "").includes(heading),
      );
      return h?.closest("section") ?? null;
    },
    done: () => {
      unmount(app);
      target.remove();
    },
  };
}

beforeEach(() => {
  calls.length = 0;
  rows = [];
  counts = { pending: 0, held: 0, refused: 0 };
  reject = null;
});

// -- a write behind a stalled one (#1473) ------------------------------------

/**
 * One entity's writes go in order, and a held or refused head stops the ones
 * behind it (`knobas_core::write_queue::due`). The panel names that blocker
 * rather than promising the write goes on its own.
 */
test("a waiting write behind a held or refused write on the same item names it", () => {
  const pause = (over: Partial<QueuedWrite>) =>
    write({ entity_id: "kuma:8", op: "pause_monitor", payload: { PauseMonitor: { entity: "kuma:8" } }, ...over });
  const refused = pause({ id: 10, state: "refused" });
  const behind = pause({ id: 11 });
  const heldPage = write({ id: 20, entity_id: "jira:PAY-300", state: "held" });
  const behindHeld = write({ id: 21, entity_id: "jira:PAY-300" });
  const elsewhere = write({ id: 12, entity_id: "jira:PAY-231" });
  const ahead = pause({ id: 9 });
  const found = blockers([behindHeld, heldPage, behind, refused, elsewhere, ahead]);
  expect(found.get(11)?.id).toBe(10);
  expect(found.get(11)?.state).toBe("refused");
  expect(found.get(21)?.state).toBe("held");
  expect(found.has(12), "a write on another item").toBe(false);
  expect(found.has(9), "a write ahead of the refused one").toBe(false);
  expect(found.has(10), "the blocker itself is no waiting write").toBe(false);
});

test("of two stalled writes ahead, the oldest is the one that blocks", () => {
  const found = blockers([
    write({ id: 3 }),
    write({ id: 2, state: "held" }),
    write({ id: 1, state: "refused" }),
  ]);
  expect(found.get(3)?.id).toBe(1);
  expect(found.size).toBe(1);
});

/**
 * **A held page edit shows which version each side is** (#286).
 *
 * The one write whose two sides can read alike while differing in what
 * matters: a page reformatted, moved, or whose macro re-rendered strips to the
 * same text. The number is what says the mirror moved, and it is read only out
 * of an `update_page` snapshot — a `version` key means different things in
 * different sources, so guessing from a payload's shape is the guess ADR-0007
 * forbids.
 */
test("a held page edit says which version each side is, and no other op does", () => {
  const page = (number: unknown) => ({
    op: "update_page",
    live: true,
    text: "base 30 s.",
    payload: { version: { number } },
  });
  expect(readSnapshot(page(3)).version).toBe(3);
  expect(readSnapshot(page(4)).version).toBe(4);
  // The text still renders: the number is beside it, never instead of it.
  expect(readSnapshot(page(3)).text).toBe("base 30 s.");

  // Every shape that is not a version number is a miss, not a guess.
  for (const number of ["3", null, 1.5, undefined]) {
    expect(readSnapshot(page(number)).version, JSON.stringify(number)).toBeNull();
  }
  expect(readSnapshot({ op: "update_page", live: true, text: "x" }).version).toBeNull();
  // Another op carrying the same path is not read at all.
  expect(readSnapshot({ op: "transition", live: true, payload: { version: { number: 3 } } }).version)
    .toBeNull();
});

/** Story 13. */
test("send mine anyway releases exactly that write", async () => {
  rows = [held()];
  counts = { pending: 0, held: 1, refused: 0 };
  const screen = await render();
  calls.length = 0;

  screen.button("Send mine anyway")!.click();
  await waitFor(() =>
    expect(calls.some((c) => c.command === "apply_held_write")).toBe(true),
  );
  expect(calls.find((c) => c.command === "apply_held_write")!.args).toEqual({ id: 2 });
  screen.done();
});

/** Stories 7 and 14 — the same act on the same row, from either section. */
test("discard and cancel both withdraw the write", async () => {
  rows = [held(), write()];
  counts = { pending: 1, held: 1, refused: 0 };
  const screen = await render();
  calls.length = 0;

  screen.button("Discard")!.click();
  await waitFor(() => expect(calls.some((c) => c.command === "discard_write")).toBe(true));
  expect(calls.find((c) => c.command === "discard_write")!.args).toEqual({ id: 2 });

  // The panel refuses a second action while the first is in flight, so the
  // buttons are disabled until it settles. Waiting for that is not test
  // ceremony -- it *is* the guard against a double-fired discard.
  await waitFor(() => expect(screen.queue.busy).toBe(false));
  flushSync();

  calls.length = 0;
  screen.button("Cancel")!.click();
  await waitFor(() => expect(calls.some((c) => c.command === "discard_write")).toBe(true));
  expect(calls.find((c) => c.command === "discard_write")!.args).toEqual({ id: 1 });
  screen.done();
});

// -- withdrawing a worklog (issue #331) ---------------------------------------

/**
 * Which withdrawals need consent, as a decision rather than as markup.
 *
 * The op, and **only** the op. Scoping it to `pending` as well was the
 * obvious-looking narrowing and it is wrong twice over: Jira answers a
 * `Protocol` refusal for a worklog it *accepted but did not name*
 * (`knobas_source_jira::write::log_work`), and hold detection runs before the
 * send, so a write that arrived and lost its settle is held on the next
 * flush. `discard` releases the blocks of all three open states alike, so all
 * three are asked about.
 */
test("every open worklog's withdrawal needs consent, and no other op's", () => {
  const log = worklog();
  expect(withdrawnWorklog(log)).toEqual({
    entity: "jira:PAY-231",
    started: "2026-08-27T10:00:00Z",
    seconds: 8100,
    comment: "traced the payout retry",
  });

  // Every other op: today's behaviour, and the reasoning does not carry.
  expect(withdrawnWorklog(write())).toBeNull();
  const create = {
    CreateTicket: { entity: "jira:PAY", title: "a payout fails", body: "", ticket_type: "Bug" },
  } as const;
  expect(withdrawnWorklog(write({ op: "create_ticket", payload: create }))).toBeNull();

  // A refusal can be a worklog Jira took and did not name; a hold can be one
  // that arrived before its settle was lost. Neither state is evidence, and
  // neither is treated as any.
  expect(withdrawnWorklog(worklog({ state: "held" }))).not.toBeNull();
  expect(withdrawnWorklog(worklog({ state: "refused" }))).not.toBeNull();

  // An op named `log_work` whose payload this build cannot read is not a
  // worklog it can describe, and a dialog with blanks in it is worse than
  // none.
  const unreadable = { Comment: { entity: "jira:PAY-231", body: "on it" } } as const;
  expect(withdrawnWorklog(worklog({ payload: unreadable }))).toBeNull();

  // …and the *identifier* is what decides, never the payload's shape. `op` is
  // the stable name the backend and the panel already agree on (ADR-0006);
  // sniffing the payload instead would be a build confirming on an op it has
  // misread.
  expect(withdrawnWorklog(worklog({ op: "comment" }))).toBeNull();
});

/**
 * The consent moment #331 asks for, and the half of it that matters most:
 * **cancelling leaves the row exactly where it was.**
 *
 * Not "the command was not called" — the fake queue really does drop a
 * discarded row, so a panel still listing the write is the row surviving,
 * observed the way the reader observes it.
 */
test("discarding a queued worklog asks first, and cancelling leaves it queued", async () => {
  rows = [worklog()];
  counts = { pending: 1, held: 0, refused: 0 };
  const screen = await render();
  calls.length = 0;

  screen.button("Cancel")!.click();
  await settle();

  expect(calls.filter((c) => c.command === "discard_write")).toEqual([]);
  expect(screen.dialogs()).toHaveLength(2);

  // What is being withdrawn: the ticket, when the logged span began, and how
  // long it was — in minutes *and* in the seconds that cross the wire.
  const asking = screen.dialogs()[1]!.textContent!.replace(/\s+/g, " ");
  expect(asking).toContain("PAY-231");
  expect(asking).toContain("27 August 2026");
  expect(asking).toContain("2h 15m");
  expect(asking).toContain("8100 seconds");
  expect(asking).toContain("traced the payout retry");

  // The consequence in the user's words, and the guarantee in the ADR's.
  expect(asking).toContain("knobas cannot tell whether Jira already took it");
  expect(asking).toContain(adrSentence());

  screen.button("Keep it queued")!.click();
  await settle();

  expect(screen.dialogs()).toHaveLength(1);
  expect(calls.filter((c) => c.command === "discard_write")).toEqual([]);
  // The row itself: still in the queue the panel read, and still on screen.
  // Read after `settle`, so a *Keep it queued* that discarded would have
  // emptied both by now rather than being caught only by the call log.
  expect(screen.queue.rows.map((row) => row.id)).toEqual([4]);
  expect(screen.section("Waiting")!.textContent).toContain("worklog on PAY-231");
  screen.done();
});

/** …and consent given is the discard that was asked for, on that row. */
test("confirming the withdrawal discards the worklog", async () => {
  rows = [worklog()];
  counts = { pending: 1, held: 0, refused: 0 };
  const screen = await render();
  calls.length = 0;

  screen.button("Cancel")!.click();
  flushSync();
  screen.button("Discard the worklog")!.click();

  await waitFor(() => expect(calls.some((c) => c.command === "discard_write")).toBe(true));
  expect(calls.find((c) => c.command === "discard_write")!.args).toEqual({ id: 4 });
  await waitFor(() => expect(screen.queue.busy).toBe(false));
  flushSync();

  expect(screen.dialogs()).toHaveLength(1);
  expect(screen.text()).toContain("Nothing is queued");
  screen.done();
});

/** Story 15: the reader merges the two intentions themselves. */
test("editing a held write sends the words the reader typed", async () => {
  rows = [held()];
  counts = { pending: 0, held: 1, refused: 0 };
  const screen = await render();

  screen.button("Edit")!.click();
  flushSync();
  const box = document.querySelector("textarea")!;
  expect(box.value).toBe("on it");
  box.value = "thanks jonas — adding the trace";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();

  calls.length = 0;
  screen.button("Send this instead")!.click();
  await waitFor(() => expect(calls.some((c) => c.command === "amend_write")).toBe(true));
  expect(calls.find((c) => c.command === "amend_write")!.args).toEqual({
    id: 2,
    payload: { Comment: { entity: "jira:PAY-231", body: "thanks jonas — adding the trace" } },
  });
  screen.done();
});

/**
 * A write that reached its source and was never answered (#1125) is held
 * with both possibilities stated: it may have arrived, so the reader checks
 * the source by name, then sends it again or discards it. *Send again* is the
 * release the backend calls `apply_held_write`.
 */
test("a write the source never answered says to check the source, then send again", async () => {
  rows = [
    held({
      op: "create_ticket",
      payload: { CreateTicket: { entity: "jira:PAY", title: "t", body: "b", ticket_type: "Task" } } as never,
      held_snapshot: {
        op: "create_ticket",
        live: false,
        unconfirmed: { source: "Jira (Tidewater)", detail: "unconfirmed: operation timed out" },
      },
    }),
  ];
  counts = { pending: 0, held: 1, refused: 0 };
  const screen = await render();

  const text = screen.text();
  expect(text).toContain("Jira (Tidewater) did not answer, so it may have arrived");
  expect(text).toContain("Check Jira (Tidewater), then send it again or discard it");
  expect(text).toContain("unconfirmed: operation timed out");
  expect(text).not.toContain("The target changed");
  expect(screen.button("Send mine anyway")).toBeUndefined();
  expect(screen.button("Discard")).toBeDefined();

  calls.length = 0;
  screen.button("Send again")!.click();
  await waitFor(() => expect(calls.some((c) => c.command === "apply_held_write")).toBe(true));
  expect(calls.find((c) => c.command === "apply_held_write")!.args).toEqual({ id: 2 });
  screen.done();
});

// -- the rule with no exceptions ---------------------------------------------

/**
 * And the other way the rule could be broken: a bulk action. *Retry waiting writes* is
 * impatience, and it must reach the flush command and nothing else — the
 * backend will not offer a held write to its flush loop, and the panel must
 * not compensate for that on the reader's behalf.
 */
test("Retry waiting writes retries them and releases nothing", async () => {
  rows = [held(), write()];
  counts = { pending: 1, held: 1, refused: 0 };
  const screen = await render();
  calls.length = 0;

  screen.button("Retry waiting writes")!.click();
  await waitFor(() => expect(calls.some((c) => c.command === "flush_writes")).toBe(true));

  expect(calls.filter((c) => c.command === "apply_held_write")).toEqual([]);
  expect(calls.find((c) => c.command === "flush_writes")!.args).toEqual({ sourceId: null });
  // The footer says which rows it moves, so pressing it is never mistaken for
  // answering the conflict above it.
  expect(screen.text()).toContain("Held writes are untouched");
  screen.done();
});

/** #1671: a double click on *Retry waiting writes* is one send. */
test("double-clicking Retry waiting writes sends one flush_writes", async () => {
  rows = [write()];
  counts = { pending: 1, held: 0, refused: 0 };
  const screen = await render();
  calls.length = 0;
  resetToasts();
  const button = screen.button("Retry waiting writes")!;
  button.click();
  button.click();
  await settle();
  expect(calls.filter((c) => c.command === "flush_writes")).toHaveLength(1);
  expect(toasts.items.filter((toast) => /waiting/.test(toast.text)), "one press, one answer").toHaveLength(1);
  // …and the button is back once the send has answered.
  expect(screen.button("Retry waiting writes")!.disabled).toBe(false);
  button.click();
  await settle();
  expect(calls.filter((c) => c.command === "flush_writes")).toHaveLength(2);
  screen.done();
});

/**
 * #1671: an amend skipped because the store was busy keeps the editor and the
 * words typed in it. The Save button is disabled while busy, so the test lifts
 * that to reach the interleaving the button's state can lag behind.
 */
test("saving while the store is busy keeps the draft", async () => {
  rows = [held(), write({ id: 9 })];
  counts = { pending: 1, held: 1, refused: 0 };
  const screen = await render();
  screen.button("Edit")!.click();
  flushSync();
  const box = document.querySelector("textarea")!;
  box.value = "my careful words";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();

  applyHold = new Promise(() => {});
  try {
    void screen.queue.apply(9);
    expect(screen.queue.busy).toBe(true);
    calls.length = 0;
    const save = screen.button("Send this instead")!;
    save.disabled = false;
    save.click();
    await settle();
    expect(calls.some((c) => c.command === "amend_write")).toBe(false);
    expect(document.querySelector("textarea")!.value).toBe("my careful words");
  } finally {
    applyHold = null;
  }
  screen.done();
});

// -- a commit that lost a race (#845, on #822's hold) ---------------------------

const COMMIT = {
  CommitFile: {
    repo: "gitea:tidewater/payout-service",
    branch: "main",
    new_branch: null,
    path: "README.md",
    content: "# payout\nmine\n",
    message: "PAY-231: update README.md",
    base_sha: "blob-1",
  },
};

function movedCommit(): QueuedWrite {
  return held({
    id: 7,
    source_id: "gitea",
    entity_id: "gitea:tidewater/payout-service",
    op: "commit_file",
    payload: COMMIT,
    target_snapshot: { op: "commit_file", live: true },
    held_snapshot: { op: "commit_file", live: true, text: "# payout\ntheirs\n", base: "blob-2" },
  });
}

test("a held commit's text is its file, and its edit is made against the version the source holds now", () => {
  expect(editableBody(COMMIT)).toBe("# payout\nmine\n");
  expect(withBody(COMMIT, "# payout\nboth\n", { op: "commit_file", live: true, text: "x", base: "blob-2" })).toEqual({
    CommitFile: { ...COMMIT.CommitFile, content: "# payout\nboth\n", base_sha: "blob-2" },
  });
  // Held for another reason (no `base`): the base it was made against stays.
  expect(withBody(COMMIT, "y", { op: "commit_file", live: true })).toEqual({ CommitFile: { ...COMMIT.CommitFile, content: "y" } });
  expect(movedFile(movedCommit())).toEqual({ path: "README.md", mine: "# payout\nmine\n", theirs: "# payout\ntheirs\n" });
  expect(movedFile(held())).toBeNull();
});

test("a commit over a file that moved shows both versions of the file, and Edit sends against the new one", async () => {
  rows = [movedCommit()];
  counts = { pending: 0, held: 1, refused: 0 };
  const screen = await render();
  const sides = [...document.querySelectorAll(".tf-wq-sides > div")].map((side) => (side.textContent ?? "").replace(/\s+/g, " ").trim());
  expect(sides).toEqual(["Yours, README.md # payout mine", "On the source now # payout theirs"]);
  expect(screen.button("Send mine anyway")).toBeDefined();
  expect(screen.button("Discard")).toBeDefined();

  screen.button("Edit")!.click();
  flushSync();
  const box = document.querySelector("textarea")!;
  expect(box.value).toBe("# payout\nmine\n");
  box.value = "# payout\nmine and theirs\n";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  calls.length = 0;
  screen.button("Send this instead")!.click();
  await waitFor(() => expect(calls.some((c) => c.command === "amend_write")).toBe(true));
  expect(calls.find((c) => c.command === "amend_write")!.args).toEqual({
    id: 7,
    payload: { CommitFile: { ...COMMIT.CommitFile, content: "# payout\nmine and theirs\n", base_sha: "blob-2" } },
  });
  screen.done();
});

// -- a form's queued Save over a value that moved (#2935) ------------------------

const SAVE = {
  SourceAction: {
    entity: "yard:lane-feeder",
    id: "save_lane_settings",
    fields: {
      speed: "30",
      mode: "steady",
      "knobas:read": '{"speed":"40","mode":"rush"}',
      "knobas:labels": '{"speed":"Speed limit","mode":"Mode"}',
    },
  },
};

function movedSave(): QueuedWrite {
  return held({
    id: 11,
    source_id: "yard",
    entity_id: "yard:lane-feeder",
    op: "source_action",
    payload: SAVE,
    target_snapshot: { op: "source_action", live: true, text: "Feeder lane" },
    held_snapshot: { op: "source_action", live: true, text: "Feeder lane", base: '{"mode":"rush","speed":"35"}' },
  });
}

/** {@link SAVE}, its labels in place of the ones it carries; none at all, as a write queued before #2967 holds, for `undefined`. */
function labelled(labels: string | undefined): QueuedWrite {
  const { "knobas:labels": _, ...fields } = SAVE.SourceAction.fields;
  const payload = { SourceAction: { ...SAVE.SourceAction, fields: labels === undefined ? fields : { ...fields, "knobas:labels": labels } } };
  return { ...movedSave(), payload, held_snapshot: { op: "source_action", live: true, text: "Speed limit: 35", base: "{}" } };
}

test("a held save names a value by its field's id where it carries no label for it (#2967)", () => {
  expect(movedValues(labelled(undefined))?.mine, "queued before the labels were sent").toBe("speed: 40 → 30\nmode: rush → steady");
  expect(movedValues(labelled('{"speed":"Speed limit"}'))?.mine, "a label for one of the two").toBe("Speed limit: 40 → 30\nmode: rush → steady");
  expect(movedValues(labelled("Speed limit"))?.mine, "a key that holds no object").toBe("speed: 40 → 30\nmode: rush → steady");
  const odd = { SourceAction: { ...SAVE.SourceAction, fields: { constructor: "b", "knobas:read": '{"constructor":"a"}', "knobas:labels": "{}" } } };
  expect(movedValues({ ...labelled(undefined), payload: odd })?.mine, "an id every object inherits").toBe("constructor: a → b");
});

test("a form's save held over a value that moved reads as each changed value, by its label, beside the source's", () => {
  const moved = { ...movedSave(), held_snapshot: { op: "source_action", live: true, text: "Speed limit: 35", base: "{}" } };
  expect(movedValues(moved)).toEqual({ mine: "Speed limit: 40 → 30\nMode: rush → steady", theirs: "Speed limit: 35" });
  expect(movedValues(held()), "held by the mirror, no base").toBeNull();
  expect(movedValues(movedCommit()), "a commit is a file").toBeNull();
  const dialog = { ...moved, payload: { SourceAction: { ...SAVE.SourceAction, fields: { label: "bug" } } } };
  expect(movedValues(dialog), "no values as read").toBeNull();
});

test("a form's save over a value that moved shows the values you changed and the source's now", async () => {
  rows = [{ ...movedSave(), held_snapshot: { op: "source_action", live: true, text: "Speed limit: 35", base: '{"mode":"rush","speed":"35"}' } }];
  counts = { pending: 0, held: 1, refused: 0 };
  const screen = await render();
  expect(document.querySelector(".tf-wq-why")?.textContent).toBe("A value you changed also changed on the source after you queued this.");
  const sides = [...document.querySelectorAll(".tf-wq-sides > div")].map((side) => (side.textContent ?? "").replace(/\s+/g, " ").trim());
  expect(sides).toEqual(["Yours Speed limit: 40 → 30 Mode: rush → steady", "On the source now Speed limit: 35"]);
  expect(screen.button("Send mine anyway")).toBeDefined();
  expect(screen.button("Discard")).toBeDefined();
  screen.done();
});
