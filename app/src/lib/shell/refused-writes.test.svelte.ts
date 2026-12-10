/** The refused-writes asker over a saved credential (#2712): one save asks every mounted surface again. */
import { flushSync } from "svelte";
import { expect, test, vi } from "vitest";

import { credentialSaved } from "./credential-saved.svelte";
import { askInto, type RefusedWrite, type WriteAsk } from "./refused-writes";

/** Lets every answer that has resolved reach `land`. */
async function answered(): Promise<void> {
  for (let i = 0; i < 3; i++) await Promise.resolve();
  flushSync();
}

/** A surface's `$effect` over its asks, as `TfDocs` draws one; `stop` is its component going. */
function surface(entity: string, read: (asks: WriteAsk[]) => Promise<RefusedWrite[]>) {
  const landed: RefusedWrite[][] = [];
  const stop = $effect.root(() => {
    $effect(() => askInto([{ entity, op: "comment" }], read, (answer) => landed.push(answer)));
  });
  flushSync();
  return { landed, stop };
}

test("one saved credential asks every mounted surface again and lands nothing on one that went (#2712)", async () => {
  const refused = (asks: WriteAsk[]) => asks.map((ask) => ({ ...ask, reason: "No account" }));
  let answer: (asks: WriteAsk[]) => RefusedWrite[] = refused;
  const read = vi.fn(async (asks: WriteAsk[]) => answer(asks));
  const docs = surface("confluence:2", read);
  const job = surface("jira:OPS-1", read);
  const gone = surface("jira:OPS-2", read);
  await answered();
  expect(read).toHaveBeenCalledTimes(3);
  gone.stop();

  answer = () => [];
  credentialSaved();
  flushSync();
  await answered();

  expect(read.mock.calls.slice(3).map(([asks]) => asks[0]!.entity)).toEqual(["confluence:2", "jira:OPS-1"]);
  expect(docs.landed).toEqual([refused([{ entity: "confluence:2", op: "comment" }]), []]);
  expect(job.landed).toEqual([refused([{ entity: "jira:OPS-1", op: "comment" }]), []]);
  expect(gone.landed).toHaveLength(1);
  docs.stop();
  job.stop();
});

test("a surface that goes while its asking again is on its way lands nothing (#2712)", async () => {
  let release: (answer: RefusedWrite[]) => void = () => {};
  const read = vi.fn(
    (asks: WriteAsk[]) =>
      read.mock.calls.length === 1 ? Promise.resolve(asks.map((ask) => ({ ...ask, reason: "No account" }))) : new Promise<RefusedWrite[]>((done) => (release = done)),
  );
  const docs = surface("confluence:2", read);
  await answered();
  credentialSaved();
  flushSync();
  expect(read).toHaveBeenCalledTimes(2);
  docs.stop();
  release([]);
  await answered();
  expect(docs.landed).toHaveLength(1);
});
