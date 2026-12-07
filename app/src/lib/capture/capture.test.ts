/**
 * The capture window's state (issue #503, criterion 2).
 *
 * The seam is `createCapture`'s ports: a keystroke in, IPC calls out. What the
 * backend then stores is `crates/knobas-app/tests/it/capture_ipc.rs`'s, and which
 * links a note is *allowed* to be born with is #502's; what is asserted here is
 * the window's own five decisions — when a note is created, when it is not, what
 * its title is, what each exit does, and which two links the recorded pair
 * becomes.
 */
import { expect, test } from "vitest";

import { createCapture, split, type CapturePorts } from "./capture.svelte";
import type { CaptureContext, NoteDetail } from "../ipc/entity";

const NOTE_ID = "note:0f2c1a";

/** A `NoteDetail` with the id under test; nothing here reads the rest of it. */
function detail(id = NOTE_ID): NoteDetail {
  return {
    note: {
      id,
      title: "",
      body_md: "",
      created_at: "2026-09-08T09:00:00Z",
      updated_at: "2026-09-08T09:00:00Z",
    },
    refs: [],
    links: [],
  };
}

/**
 * A capture over a bridge that records every call.
 *
 * `close` is recorded rather than stubbed away, because *whether the window
 * shut* is half of what every exit test asserts — a `finish` that saved and
 * left the window up is the failure a test that only looked at the save would
 * pass.
 */
function harness(
  recorded: CaptureContext = { context: "ctx:sepa", foreground: "mock:PAY-231" },
  overrides: Partial<CapturePorts> = {},
) {
  const calls: string[] = [];
  const created: { title: string | undefined; body: string | undefined; links: unknown }[] = [];
  const saved: { noteId: string; title: string; body: string }[] = [];
  const revealed: string[] = [];

  const ports: CapturePorts = {
    captureContext: async () => {
      calls.push("captureContext");
      return recorded;
    },
    createNote: async (title, bodyMd, links) => {
      calls.push("createNote");
      created.push({ title, body: bodyMd, links });
      return detail();
    },
    saveNote: async (noteId, title, bodyMd) => {
      calls.push("saveNote");
      saved.push({ noteId, title, body: bodyMd });
      return detail(noteId);
    },
    revealNote: async (noteId) => {
      calls.push("revealNote");
      revealed.push(noteId);
    },
    close: async () => {
      calls.push("close");
    },
    ...overrides,
  };

  return { capture: createCapture(ports), calls, created, saved, revealed };
}

// --- the title, on its own ---------------------------------------------------

test("the title is the first non-blank line and the body is what follows it", () => {
  expect(split("Retry storm\nthe queue backs up at 09:00\nand again at 10:00")).toEqual({
    title: "Retry storm",
    body: "the queue backs up at 09:00\nand again at 10:00",
  });
});

// --- the exits ---------------------------------------------------------------

/**
 * A close that arrives while the first keystroke's `create_note` is still going.
 *
 * A fast typist and a slow database, not an edge case — and the failure it
 * guards is the one a `busy` flag that *dropped* would cause: Escape ignored,
 * with the window still up.
 */
test("Escape during the first write still saves into the note that write made", async () => {
  let release: (value: NoteDetail) => void = () => {};
  const slow = new Promise<NoteDetail>((resolve) => {
    release = resolve;
  });
  // Built by hand rather than through `harness`, so that the one slow port is
  // still a *recording* one: an override that replaced the recorder would make
  // the call order this test is about unobservable.
  const calls: string[] = [];
  const saved: { noteId: string; title: string; body: string }[] = [];
  const capture = createCapture({
    captureContext: async () => {
      calls.push("captureContext");
      return { context: null, foreground: null };
    },
    createNote: () => {
      calls.push("createNote");
      return slow;
    },
    saveNote: async (noteId, title, bodyMd) => {
      calls.push("saveNote");
      saved.push({ noteId, title, body: bodyMd });
      return detail(noteId);
    },
    revealNote: async () => {},
    close: async () => {
      calls.push("close");
    },
  });

  const typing = capture.typed("Retry storm");
  const closing = capture.finish();
  release(detail());
  await typing;
  await closing;

  expect(saved).toEqual([{ noteId: NOTE_ID, title: "Retry storm", body: "" }]);
  expect(calls).toEqual(["captureContext", "createNote", "saveNote", "close"]);
});

/**
 * *Open in knobas* is disabled on `busy`. Two queued works must keep it true
 * until the second settles, or a second click lands on a window already closing.
 */
test("busy stays true until the last queued write settles", async () => {
  let releaseCreate: (value: NoteDetail) => void = () => {};
  const slowCreate = new Promise<NoteDetail>((resolve) => {
    releaseCreate = resolve;
  });
  let releaseSave: (value: NoteDetail) => void = () => {};
  const slowSave = new Promise<NoteDetail>((resolve) => {
    releaseSave = resolve;
  });
  const capture = createCapture({
    captureContext: async () => ({ context: null, foreground: null }),
    createNote: () => slowCreate,
    saveNote: () => slowSave,
    revealNote: async () => {},
    close: async () => {},
  });

  expect(capture.busy).toBe(false);
  const typing = capture.typed("Retry storm");
  const closing = capture.finish();
  expect(capture.busy).toBe(true);

  releaseCreate(detail());
  await typing;
  expect(capture.busy).toBe(true);

  releaseSave(detail());
  await closing;
  expect(capture.busy).toBe(false);
});

// --- the exits after a failed first write (issue #1465) ----------------------

const NOT_READY = { code: "not_ready", message: "the database is still starting" };

test("Escape after a failed first write retries the create once and then closes", async () => {
  let attempts = 0;
  const made: { title: string | undefined; body: string | undefined }[] = [];
  const { capture, calls, saved } = harness(
    { context: null, foreground: null },
    {
      createNote: async (title, body) => {
        attempts += 1;
        if (attempts === 1) throw NOT_READY;
        made.push({ title, body });
        return detail();
      },
    },
  );
  await capture.typed("Idea");
  await capture.finish();

  expect(made).toEqual([{ title: "Idea", body: "" }]);
  expect(saved).toEqual([{ noteId: NOTE_ID, title: "Idea", body: "" }]);
  expect(calls.filter((c) => c === "close")).toHaveLength(1);
  expect(capture.failure).toBeNull();
});
