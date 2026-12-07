/**
 * A note's read-only page (#1504): `#/note/<id>` while notes are shown. The
 * bridge is injected; what `get_note` and `delete_note` do with a note is
 * `crates/knobas-app/tests/it/entity.rs`'s.
 */
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { LinkEnd, LinkEntry, NoteDetail } from "../../ipc/entity";
import { toasts } from "../../shell/toasts.svelte";
import { createLayers } from "../layers.svelte";
import TfNote, { type NotePorts } from "./TfNote.svelte";

const ID = "note:7a1";
const BODY = "Retries need a jittered backoff, see [[mock:PAY-231]].\n\n  Ask [[mock:NOPE-1]] and [[mock:PAY-219]] too.";

function end(entity_id: string, kind: string, title: string, deleted_at: string | null = null): LinkEnd {
  return { entity_id, kind, title, deleted_at };
}

function link(to: LinkEnd, relation: string, fromHere = true): LinkEntry {
  return {
    link: {
      id: `link:${to.entity_id}`,
      from_id: fromHere ? ID : to.entity_id,
      to_id: fromHere ? to.entity_id : ID,
      relation,
      origin: "manual",
      note: null,
      created_by: "user",
      created_at: "",
      confirmed_at: "",
      rule: null,
      rule_class: null,
      reason: null,
    },
    other: to,
  };
}

const PAY_231 = end("mock:PAY-231", "ticket", "Retry failed SEPA payouts");

function detail(over: Partial<NoteDetail["note"]> = {}): NoteDetail {
  return {
    note: { id: ID, title: "Retry backoff, thinking aloud", body_md: BODY, created_at: "", updated_at: "", ...over },
    refs: [
      { target_id: "mock:PAY-231", target: PAY_231 },
      { target_id: "mock:NOPE-1", target: null },
      { target_id: "mock:PAY-219", target: end("mock:PAY-219", "ticket", "Rotate PSP credentials", "2026-08-20T10:00:00Z") },
    ],
    links: [
      link(end("ctx:sepa", "ctx", "SEPA retries"), "captured-in"),
      link(PAY_231, "captured-from"),
      link(end("note:9b2", "note", "Ledger drift notes"), "related", false),
    ],
  };
}

let target: HTMLDivElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  toasts.items = [];
});
afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
  toasts.items = [];
});

async function settle() {
  for (let round = 0; round < 6; round++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

function open(over: { shown?: boolean; note?: NoteDetail | "missing"; history?: boolean } = {}) {
  const calls = { deleted: [] as string[], replaced: [] as string[], back: 0 };
  const ports: NotePorts = {
    getNote: async () => {
      if (over.note === "missing") throw { code: "not_found", message: `there is no note ${ID}`, source_id: null };
      return over.note ?? detail();
    },
    deleteNote: async (id) => {
      calls.deleted.push(id);
      return true;
    },
    notesShown: async () => over.shown ?? true,
    replace: (hash) => calls.replaced.push(hash),
    canGoBack: () => over.history ?? true,
    back: () => calls.back++,
  };
  view = mount(TfNote, { target, props: { id: ID, ready: true, job: null, ports, layers: createLayers() } });
  return calls;
}

const text = () => target.textContent?.replace(/\s+/g, " ") ?? "";
const button = (name: string, within: ParentNode = document) =>
  [...within.querySelectorAll("button")].find((found) => found.textContent?.trim() === name) as HTMLButtonElement | undefined;

test("a note that is not there says so, and leads away", async () => {
  open({ note: "missing" });
  await settle();
  expect(text()).toContain("knobas does not hold this note.");
  expect(target.querySelector("h1")).toBeNull();
});

test("a confirmed Delete deletes the note, goes back, and says so with no undo", async () => {
  const calls = open();
  await settle();
  button("Delete", target)!.click();
  await settle();
  button("Delete", document.querySelector(".tf-dialog")!)!.click();
  await settle();
  expect(calls.deleted).toEqual([ID]);
  expect(calls.back).toBe(1);
  expect(calls.replaced).toEqual([]);
  expect(toasts.items.map((toast) => toast.text)).toEqual(["Deleted Retry backoff, thinking aloud"]);
  expect(toasts.items[0]!.action).toBeUndefined();
});
