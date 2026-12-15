/**
 * A *Problem* block over the fake (#2793): a stopped transfer's *Overview* opens with the shared problem block. On the
 * way in (#2972) a failed one's problem is headed by the step that failed and hands no action: *Retry* stands in the
 * head's toolbar, queues through the write queue and echoes on the page head; the way in holds no facts. Over a draw
 * from the mirror, which reads no trace, the problem keeps its action, disabled, and the facts follow it, ending with
 * when it started and how long it took (story 10, #2817); a running one has no problem, and has taken its time so far.
 */
import { expect, test } from "vitest";

import { FROM_SYNC } from "../../tf/adapter-page/from-sync";
import { advanceWatch, dialogButton, fakeClock, type Handlers, head, lines, openPage, press, shown, text, until, usePageHarness, writes, YARD } from "./page-harness";

usePageHarness();

/** The yard's only failed transfer, a *Restow* that failed at *Lift*; two waiting ones of its lane stopped there too. */
const FAILED = "rail-89806311";
/** The yard's newest transfer, running. */
const RUNNING = "reefer-89806319";

/** The problem block: the box its heading stands in, the first `h3` of the shown page. */
const problem = (): HTMLElement | null => shown()?.querySelector(".tf-problem") ?? null;
/** The facts' labels, as drawn. */
const factLabels = () => [...(shown()?.querySelectorAll("dt") ?? [])].map(text);
/** The facts' values, as drawn, by label. */
const factValues = () => Object.fromEntries([...(shown()?.querySelectorAll("dt") ?? [])].map((dt) => [text(dt), text(dt.nextElementSibling as HTMLElement)]));
/** When the fake's transfers started: an instant to the second. */
const INSTANT = /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/;
/** A source that never answers: what the page draws is the mirror's. */
const unanswered = (handlers: Handlers): Handlers => ({ ...handlers, page_view: () => new Promise(() => {}) });
/** How long one took: seconds under a minute, else minutes and seconds (the fake's yard is under an hour old). */
const TOOK = /^(\d+ min )?\d+ s$/;
/** The problem block's button whose words are `words`. */
function problemButton(words: string): HTMLButtonElement {
  const found = [...(problem()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b) === words);
  if (!found) throw new Error(`no button "${words}" in the problem block: ${text(problem())}`);
  return found;
}

test("a stopped transfer's Overview opens with its problem, drawn as the run page draws one, and holds no facts", async () => {
  await openPage(`${YARD}/transfer/${FAILED}`);
  await until(() => shown()?.querySelector(".tf-bpanel") != null, "the way in never drew");
  // The run page's order: the heading, the source's words, the quiet line. On the way in (#2972) its heading names the
  // step that failed and how long it ran; its action stands in the head's toolbar, its links among the ways in.
  expect(lines(problem())).toEqual([expect.stringMatching(/^Step 2, Lift, failed after \d/), "The crane did not answer within 30 s.", "2 other transfers of the Rail lane wait at Lift."]);
  expect(problem()!.querySelectorAll("button, a")).toHaveLength(0);
  // Its lane, flow, container and bay stand in the head; the rest the way in says (#2972).
  expect(factLabels()).toEqual([]);
});

test("over a draw from the mirror a stopped transfer's problem is followed by its facts, which say when it started and how long it took", async () => {
  await openPage(`${YARD}/transfer/${FAILED}`, unanswered);
  await until(() => problem() !== null && factLabels().length > 0, "the mirror's draw never came");
  const facts = shown()!.querySelector("dl")!;
  expect(problem()!.compareDocumentPosition(facts) & Node.DOCUMENT_POSITION_FOLLOWING, "the facts come after it").toBeTruthy();
  expect(factLabels()).toEqual(["Lane", "Flow", "Container", "Bay", "Started", "Took"]);
  expect(factValues()["Started"]).toMatch(INSTANT);
  expect(factValues()["Took"], "it has ended, so its time is over").toMatch(TOOK);
});

test("over a draw from the mirror a running transfer's Overview has no problem block, only its facts, and has taken its time so far", async () => {
  await openPage(`${YARD}/transfer/${RUNNING}`, unanswered);
  await until(() => factLabels().length > 0, "the facts never drew");
  expect(problem()).toBeNull();
  expect(shown()!.querySelector("pre")).toBeNull();
  expect(factLabels()).toEqual(["Lane", "Flow", "Container", "Bay", "Started", "Took"]);
  expect(factValues()["Started"]).toMatch(INSTANT);
  const took = factValues()["Took"]!;
  expect(took.endsWith(" so far"), took).toBe(true);
  expect(took.replace(/ so far$/, "")).toMatch(TOOK);
});

test("a failed transfer's Retry stands in the head, asks in the adapter's sentence, queues through the write queue, and echoes there", async () => {
  fakeClock();
  await openPage(`${YARD}/transfer/${FAILED}`);
  await until(() => problem() !== null, "the problem never drew");
  press([...head()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => text(b) === "Retry")!);
  press(dialogButton("Retry"));
  await advanceWatch(0);
  expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${FAILED}`, id: "retry_transfer", fields: {} } }]);
  expect(text(head()?.querySelector("h1"))).toContain("Retry queued");
});

test("over a draw from the mirror the problem's action is disabled until the source answers", async () => {
  // The source never answers: what the page draws is the mirror's.
  await openPage(`${YARD}/transfer/${FAILED}`, unanswered);
  await until(() => problem() !== null, "the mirror's draw never came");
  const retry = problemButton("Retry");
  expect(retry.getAttribute("aria-disabled")).toBe("true");
  expect(retry.title).toBe(FROM_SYNC);
  press(retry);
  expect(writes, "a press queues nothing").toEqual([]);
});
