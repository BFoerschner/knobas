/**
 * A *Problem* block over the fake (#2793): a stopped transfer's *Overview* opens with the shared problem block, then its
 * facts, which end with when it started and how long it took (story 10, #2817); a running one has no problem, and has
 * taken its time so far. The block's action queues through the write queue and echoes on the page head, and
 * over a draw from the mirror it is disabled.
 */
import { expect, test } from "vitest";

import { FROM_SYNC } from "../../tf/adapter-page/from-sync";
import { advanceWatch, dialogButton, fakeClock, head, lines, openPage, press, shown, text, until, usePageHarness, writes, YARD } from "./page-harness";

usePageHarness();

/** The yard's only failed transfer, a *Restow* that failed at *Lift*; two waiting ones of its lane stopped there too. */
const FAILED = "rail-89806311";
/** The yard's newest transfer, running. */
const RUNNING = "reefer-89806319";

/** The problem block: the box its heading stands in, the first `h3` of the shown page. */
const problem = (): HTMLElement | null => shown()?.querySelector(".tf-problem") ?? null;
/** The facts' labels, as drawn. */
/** The facts, in their panel (#2972). */
const factLabels = () => [...(shown()?.querySelectorAll(".tf-facts-flow dt") ?? [])].map(text);
/** The facts' values, as drawn, by label. */
const factValues = () => Object.fromEntries([...(shown()?.querySelectorAll(".tf-facts-flow dt") ?? [])].map((dt) => [text(dt), text(dt.nextElementSibling as HTMLElement)]));
/** When the fake's transfers started: an instant to the second. */
const INSTANT = /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/;
/** How long one took: seconds under a minute, else minutes and seconds (the fake's yard is under an hour old). */
const TOOK = /^(\d+ min )?\d+ s$/;
/** The problem block's button whose words are `words`. */
function problemButton(words: string): HTMLButtonElement {
  const found = [...(problem()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b) === words);
  if (!found) throw new Error(`no button "${words}" in the problem block: ${text(problem())}`);
  return found;
}

test("a stopped transfer's Overview opens with its problem, drawn as the run page draws one, then its facts", async () => {
  await openPage(`${YARD}/transfer/${FAILED}`);
  await until(() => problem() !== null, "the problem never drew");
  // The run page's order: the heading, the source's words, the actions, the quiet line.
  // Its links stand beside its action (#2847): the message *Lift* read and the answer it got.
  expect(lines(problem())).toEqual([
    "Lift",
    "The crane did not answer within 30 s.",
    "Retry",
    "Message read: statusIn",
    "Answer: ordersOut",
    "2 other transfers of the Rail lane wait at Lift.",
  ]);
  const facts = shown()!.querySelector(".tf-facts-flow")!;
  expect(problem()!.compareDocumentPosition(facts) & Node.DOCUMENT_POSITION_FOLLOWING, "the facts come after it").toBeTruthy();
  expect(factLabels()).toEqual(["Lane", "Flow", "Container", "Bay", "Started", "Took"]);
  expect(factValues()["Started"]).toMatch(INSTANT);
  expect(factValues()["Took"], "it has ended, so its time is over").toMatch(TOOK);
});

test("a running transfer's Overview has no problem block, only its facts, and has taken its time so far", async () => {
  await openPage(`${YARD}/transfer/${RUNNING}`);
  await until(() => factLabels().length > 0, "the facts never drew");
  expect(problem()).toBeNull();
  expect(shown()!.querySelector("pre")).toBeNull();
  expect(factLabels()).toEqual(["Lane", "Flow", "Container", "Bay", "Started", "Took"]);
  expect(factValues()["Started"]).toMatch(INSTANT);
  const took = factValues()["Took"]!;
  expect(took.endsWith(" so far"), took).toBe(true);
  expect(took.replace(/ so far$/, "")).toMatch(TOOK);
});

test("the problem's action asks in the adapter's sentence, queues through the write queue, and echoes on the page head", async () => {
  fakeClock();
  await openPage(`${YARD}/transfer/${FAILED}`);
  await until(() => problem() !== null, "the problem never drew");
  press(problemButton("Retry"));
  press(dialogButton("Retry"));
  await advanceWatch(0);
  expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${FAILED}`, id: "retry_transfer", fields: {} } }]);
  expect(text(head()?.querySelector("h1"))).toContain("Retry queued");
});

test("over a draw from the mirror the problem's action is disabled until the source answers", async () => {
  // The source never answers: what the page draws is the mirror's.
  await openPage(`${YARD}/transfer/${FAILED}`, (handlers) => ({ ...handlers, page_view: () => new Promise(() => {}) }));
  await until(() => problem() !== null, "the mirror's draw never came");
  const retry = problemButton("Retry");
  expect(retry.getAttribute("aria-disabled")).toBe("true");
  expect(retry.title).toBe(FROM_SYNC);
  press(retry);
  expect(writes, "a press queues nothing").toEqual([]);
});
