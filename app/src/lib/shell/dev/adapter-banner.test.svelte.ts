/**
 * A stopped channel's banner over the fake (#2802, spec #2784): at the fake's instant `REEFER_PLUG_OUT` is stopped and
 * two of the reefer lane's transfers wait on it at *Stack*. Over the yard's table and the reefer lane's stands one note
 * naming the channel, with *Start REEFER_PLUG_OUT* and *Recover all 2…*; a lane where no transfer waits on a stopped
 * channel draws none. *Start* writes to the channel's item, and the banner goes once a read shows it running;
 * *Recover all 2…* asks with the count, and each transfer it names echoes its own write and walks on. A waiting
 * transfer's problem block names the channel and offers the same two writes. The shell adds nothing of its own: every
 * word is the fake fixture's.
 */
import { expect, test } from "vitest";

import { actions, advanceWatch, bulks, button, cells, dialog, dialogButton, drawnRows, fakeClock, notes, openPage, press, problem, rowOf, text, until, usePageHarness, writes, YARD } from "./page-harness";

usePageHarness();

/** The two reefer transfers that wait on the stopped channel at the fake's instant (`ON_CHANNEL` in the fake). */
const WAITING = ["reefer-89806310", "reefer-89806307"];
const recover = (key: string) => ({ SourceAction: { entity: `a-yard:${key}`, id: "recover_transfer", fields: {} } });
const BANNER = {
  words: "2 transfers of the Reefer lane wait at Stack: channel REEFER_PLUG_OUT is stopped, so each one that reaches Stack stops there too.",
  buttons: ["Start REEFER_PLUG_OUT", "Recover all 2"],
};

async function yard(hash = YARD) {
  fakeClock();
  await openPage(hash);
  await until(() => drawnRows().length > 0, "the yard's table never drew");
}

/** A row's state as its mark names it to a reader (`Waiting`, `Running`). */
const state = (key: string): string => cells(rowOf(key)!)[0]?.querySelector("[role=img]")?.getAttribute("aria-label") ?? "";
const noteButton = (words: string) => [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => text(b) === words && notes().some((n) => n.buttons.includes(words)))!;

test("one banner for the stopped channel stands over the yard and the reefer lane, and none over a lane where nothing waits on it", async () => {
  await yard();
  expect(notes()).toEqual([BANNER]);
  for (const key of WAITING) expect(state(key), key).toBe("Waiting");

  location.hash = `${YARD}?scope=reefer`;
  await until(() => drawnRows().every((row) => text(row).includes("Reefer lane")), "the reefer lane's table never drew");
  expect(notes()).toEqual([BANNER]);

  for (const lane of ["feeder", "rail"]) {
    location.hash = `${YARD}?scope=${lane}`;
    await until(() => drawnRows().length > 0 && drawnRows().every((row) => text(row).toLowerCase().includes(`${lane} lane`)), `the ${lane} lane's table never drew`);
    expect(notes(), `no transfer of the ${lane} lane waits on a stopped channel`).toEqual([]);
  }
});

test("Start REF writes to the channel's item, and the banner goes once a read shows it running", async () => {
  await yard();
  press(noteButton("Start REEFER_PLUG_OUT"));
  await advanceWatch(0);
  expect(dialog(), "Start asks nothing").toBeNull();
  expect(writes).toEqual([{ SourceAction: { entity: "a-yard:channel-REEFER_PLUG_OUT", id: "start_channel", fields: {} } }]);
  await advanceWatch(700);
  await advanceWatch(2_100);
  await until(() => notes().length === 0, "the banner never went once the channel ran");
  for (const key of WAITING) expect(state(key), `${key} still waits for a recovery`).toBe("Waiting");
});

test("Recover all 2… asks with the count; confirmed, each transfer it names echoes its own write and walks on", async () => {
  await yard();
  press(noteButton("Recover all 2"));
  expect(text(dialog())).toContain("Recover all 2 goes to Harbour yard as one write for each of the 2 items it names.");
  expect(text(dialog())).toContain("Each runs the step it waits at again and walks on from there.");
  expect(writes, "nothing goes before the reader confirms").toEqual([]);
  press(dialogButton("Recover all 2"));
  await advanceWatch(0);
  expect(bulks, "one command, a write to each item in the order named").toEqual([WAITING.map(recover)]);
  for (const key of WAITING) expect(text(actions(rowOf(key)!)), key).toBe("Recover all 2 queued");
  await advanceWatch(700);
  for (const key of WAITING) expect(text(actions(rowOf(key)!)), key).toBe("Recover all 2 sent");
  await advanceWatch(2_100);
  await until(() => WAITING.every((key) => state(key) === "Running"), "the recovered transfers never walked on");
  expect(notes(), "nothing waits on the channel any more").toEqual([]);
});

test("a waiting transfer's problem block names the stopped channel and offers the same two writes", async () => {
  fakeClock();
  await openPage(`${YARD}/transfer/${WAITING[0]}`);
  await until(() => problem() !== null, "the problem block never drew");
  expect(problem()!.words).toContain("Channel REEFER_PLUG_OUT is stopped: each transfer that reaches Stack waits there until it is recovered.");
  expect(problem()!.buttons).toEqual(["Start REEFER_PLUG_OUT", "Recover all 2"]);
  press(button("Recover all 2"));
  expect(text(dialog())).toContain("Recover all 2 goes to Harbour yard as one write for each of the 2 items it names.");
});
