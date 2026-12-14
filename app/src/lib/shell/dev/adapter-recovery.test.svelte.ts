/**
 * A transfer's recovery writes over the fake (#2795, spec #2784): its toolbar holds the writes its state allows and
 * leaves the others out, one it allows but cannot take now drawn disabled with the fixture's reason; *Skip the step…*,
 * *Abort…*, *Restart…* (#2813) and *Delete…* ask in the fixture's sentence; each goes through the write queue and echoes
 * on the page head.
 */
import { expect, test } from "vitest";

import { advanceWatch, dialog, dialogButton, drawnRows, fakeClock, head, openPage, press, rowOf, text, title, until, usePageHarness, writes, YARD } from "./page-harness";

usePageHarness();

/** One transfer of the fake's yard in each state (`fateOf` in `fake/views/adapter-page.ts`). */
const RUNNING = "reefer-89806319";
const DONE = "reefer-89806316";
const WAITING = "rail-89806314";
const FAILED = "rail-89806311";
const PAUSED = "rail-89806305";

/** The head's buttons that write, by their words: every one but the pace's (*Live 2s*) and the one opening the model (#2949). */
const writeButtons = (): HTMLButtonElement[] => [...(head()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].filter((el) => !text(el).startsWith("Live ") && !el.classList.contains("tf-model-open"));

/** The head's write buttons as a reader meets them: their words, and why one is disabled. */
function toolbar(): string[] {
  return writeButtons().map((el) => (el.getAttribute("aria-disabled") === "true" ? `${text(el)} (${el.title})` : text(el)));
}

/** The head's write button with exactly these words. */
const headButton = (words: string): HTMLButtonElement => writeButtons().find((el) => text(el) === words)!;

async function transfer(key: string) {
  fakeClock();
  await openPage(`${YARD}/transfer/${key}`);
  await until(() => title() !== "" && toolbar().length > 0, "the transfer's head never drew");
}

test.each([
  [RUNNING, ["Pause", "Abort", "Delete"]],
  [PAUSED, ["Resume", "Abort", "Delete"]],
  [WAITING, ["Pause (A waiting transfer can be paused once the yard lets it go.)", "Recover", "Skip the step", "Abort", "Delete"]],
  [FAILED, ["Retry", "Skip the step", "Abort", "Delete"]],
  [DONE, ["Restart", "Delete"]],
])("%s's toolbar offers exactly the writes its state allows", async (key, wanted) => {
  await transfer(key);
  expect(toolbar()).toEqual(wanted);
});

test("each asking write's dialog says the fixture's sentence, and nothing goes before the reader confirms", async () => {
  await transfer(FAILED);
  const sentences: Record<string, string> = {
    "Skip the step": `Skip Lift of ${FAILED}? It goes on at Lash as if Lift had worked. What Lift would have done does not happen.`,
    "Abort": `Abort ${FAILED}? It ends where it stands, at Lift. No step after it happens, and it can't be recovered afterwards, only restarted from its first step.`,
    "Delete": `Delete ${FAILED}? The yard aborts it if it still runs and deletes it with its trace. It can't be undone: nothing finds it afterwards, in the yard or in knobas.`,
  };
  for (const [label, sentence] of Object.entries(sentences)) {
    press(headButton(label));
    expect(text(dialog()), label).toContain(sentence);
    press(dialogButton("Cancel"));
    await until(() => dialog() === null, "the dialog never closed");
  }
  expect(writes).toEqual([]);
});

test("a Delete that lands echoes on the page head, and the yard no longer holds the transfer", async () => {
  await transfer(DONE);
  press(headButton("Delete"));
  press(dialogButton("Delete"));
  await advanceWatch(0);
  expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${DONE}`, id: "delete_transfer", fields: {} } }]);
  expect(text(head()?.querySelector("h1"))).toContain("Delete queued");
  await advanceWatch(700);
  expect(text(head()?.querySelector("h1"))).toContain("Delete sent");
  await advanceWatch(2_100);
  await until(() => title() === "No such transfer", "the transfer's address never said the yard holds none");

  location.hash = YARD;
  await until(() => drawnRows().length > 0, "the yard never drew");
  expect(rowOf(DONE), "its row is gone").toBeUndefined();
});

test("an Abort that lands leaves the transfer aborted, with Delete alone", async () => {
  await transfer(RUNNING);
  press(headButton("Abort"));
  press(dialogButton("Abort"));
  await advanceWatch(0);
  expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${RUNNING}`, id: "abort_transfer", fields: {} } }]);
  await advanceWatch(2_800);
  await until(() => toolbar().join() === "Restart,Delete", "the aborted transfer's toolbar never drew Restart and Delete");
});

test("an aborted transfer's Restart asks in the fixture's sentence, lands, echoes and runs it again", async () => {
  await transfer(RUNNING);
  press(headButton("Abort"));
  press(dialogButton("Abort"));
  await advanceWatch(2_800);
  await until(() => toolbar().join() === "Restart,Delete", "the aborted transfer's toolbar never drew Restart and Delete");

  press(headButton("Restart"));
  expect(text(dialog())).toContain(`Restart ${RUNNING}? It runs again from its first step, Berth, and each step it already ran runs once more. Nothing it did before is undone.`);
  press(dialogButton("Restart"));
  await advanceWatch(0);
  expect(writes.at(-1)).toEqual({ SourceAction: { entity: `a-yard:${RUNNING}`, id: "restart_transfer", fields: {} } });
  expect(text(head()?.querySelector("h1"))).toContain("Restart queued");
  await advanceWatch(2_800);
  await until(() => toolbar().join() === "Pause,Abort,Delete", "the restarted transfer never ran again");
});

test("a transfer the yard let go opens from its log with every write disabled and its reason", async () => {
  // Past the fake's held transfers: a failed one only its log still opens (`fateOf`).
  const LET_GO = "rail-89806269";
  await transfer(LET_GO);
  const why = `The yard let ${LET_GO} go: it takes no writes.`;
  expect(toolbar()).toEqual(["Retry", "Skip the step", "Abort", "Delete"].map((label) => `${label} (${why})`));
});
