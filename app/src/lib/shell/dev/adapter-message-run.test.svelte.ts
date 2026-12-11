/**
 * *Run…* on a message over the fake (spec #2838, #2851; ADR-0060 amended 2026-12-10): the menu in a message's viewer
 * lists only the commands that read the whole file on stdin and hold no placeholder, and the run asks the backend with a
 * target that names the message by its source and key, with the chain shown, never with its bytes. Its output opens in
 * the run dialog, and no place in it is a link. The fake runs no program: it plays back what the chain gave, as `cat`
 * would; the app's tests run real programs.
 */
import { expect, test } from "vitest";

import type { OneOffDraft, OneOffTarget } from "../../ipc/oneoff";
import { openPage, press, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

const TRANSFER = "rail-89806311";
const AT = `${YARD}/transfer/${TRANSFER}`;
const picking = (n: number) => `${AT}?message=${TRANSFER}-m${n}&tab=messages`;

const draft = (name: string, command: string, more: Partial<OneOffDraft> = {}): OneOffDraft => ({ name, command, ...more }) as OneOffDraft;
/** The person's commands: two a message takes, and four it never can. */
const COMMANDS: OneOffDraft[] = [
  draft("EDIFACT check", "edicheck --strict", { stdin: "file", files: ["*.edi"] }),
  draft("Show it", "cat", { stdin: "file" }),
  draft("ESLint", "npx eslint {file}"),
  draft("Lint on stdin", "eslint --stdin --stdin-filename {file}", { stdin: "file" }),
  draft("Count the lines picked", "wc -l", { stdin: "selection" }),
  draft("Only in one repository", "cat", { stdin: "file", repos: ["gitea:tidewater/payout"] }),
];

/** `handlers` with the commands saved, every run's target written to `ran`, and each batch's lines given `place`. */
function withCommands(ran: OneOffTarget[], place = false): (handlers: Handlers) => Handlers {
  return (handlers) => {
    handlers["set_oneoff_commands"]!({ drafts: COMMANDS });
    const run = handlers["oneoff_run"]!;
    return {
      ...handlers,
      oneoff_run: (args) => {
        ran.push(args["target"] as OneOffTarget);
        if (!place) return run(args);
        // A program that names a file of its folder: the folder is empty and gone, so the place is text.
        const channel = args["channel"] as { onmessage: (batch: { lines: { text: string }[] }) => void };
        const placed = {
          onmessage: (batch: { lines: { text: string }[] }) =>
            channel.onmessage({ ...batch, lines: batch.lines.map((l) => ({ ...l, places: [{ from: 0, to: Math.min(3, l.text.length), path: "UNB", line: 1, col: null }] })) }),
        };
        return run({ ...args, channel: placed });
      },
    };
  };
}

const viewer = () => shown()?.querySelector<HTMLElement>(".tf-loose") ?? null;
const drawnAs = () => viewer()?.dataset["shows"] ?? null;
const runButton = () => viewer()?.querySelector<HTMLButtonElement>("button[aria-label='Run…']") ?? null;
const menuRows = () => [...document.querySelectorAll("[role=menu][aria-label=Run] [role=menuitem] b")].map(text);
const dialogLines = () => [...document.querySelectorAll(".tf-oo-win .tf-oo-l > span:nth-child(2)")].map(text);

async function openMenu() {
  await until(() => runButton() !== null, "the message's viewer drew no Run…");
  press(runButton()!);
  await until(() => document.querySelector("[role=menu][aria-label=Run]") !== null, "the Run… menu never opened");
}

test("Run… on a message lists only the commands that read the whole file on stdin, `*.edi` taking an EDIFACT message by its content type", async () => {
  await openPage(picking(2), withCommands([]));
  await until(() => drawnAs() !== "reading", "the EDIFACT message was never read");
  await openMenu();
  expect(menuRows()).toEqual(["EDIFACT check", "Show it"]);
  // Not greyed for want of a checkout: a run on a message needs none.
  expect(runButton()!.disabled).toBe(false);
});

test("a message its patterns do not take offers the rest, and a run's output opens in the dialog with no place a link", async () => {
  const ran: OneOffTarget[] = [];
  await openPage(picking(2), withCommands(ran, true));
  await until(() => drawnAs() !== "reading", "the EDIFACT message was never read");
  await openMenu();
  press([...document.querySelectorAll<HTMLElement>("[role=menu][aria-label=Run] [role=menuitem]")].find((row) => text(row.querySelector("b")) === "Show it")!);
  await until(() => dialogLines().length > 0, "the run's output never drew");
  // The target names the message by its source and key, with no chain: never its bytes.
  expect(ran).toHaveLength(1);
  const target = ran[0]!;
  expect(target.kind).toBe("loose");
  if (target.kind !== "loose") return;
  expect([target.source_id, target.file.key, target.steps]).toEqual(["a-yard", `${TRANSFER}-m2`, []]);
  expect(JSON.stringify(target)).not.toContain("UNB+");
  expect(dialogLines()[0]).toMatch(/^UNA:\+\.\? 'UNB\+UNOC/);
  expect(text(document.querySelector(".tf-oo-dialog .tf-dsub"))).toBe("Restow/ordersOut in Harbour yard, read for this run, on stdin, in an empty folder");
  expect(document.querySelectorAll(".tf-oo-win a, .tf-oo-link")).toHaveLength(0);
});

test("on a message under a chain the run is asked with the chain, and the backend reads it again by its key", async () => {
  const ran: OneOffTarget[] = [];
  await openPage(picking(1), withCommands(ran));
  await until(() => text(viewer()?.querySelector(".tf-suggest b")) !== "", "the gunzip offer never came");
  await openMenu();
  // `*.edi` does not take a message known as gzip.
  expect(menuRows()).toEqual(["Show it"]);
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Unwrap with gunzip")!);
  await until(() => drawnAs() === "json", "what gunzip gave was never drawn");
  if (menuRows().length === 0) await openMenu();
  // What gunzip gave is of no type anyone named, so no pattern hides a command from it (#2891).
  expect(menuRows()).toEqual(["EDIFACT check", "Show it"]);
  press([...document.querySelectorAll<HTMLElement>("[role=menu][aria-label=Run] [role=menuitem]")][1]!);
  await until(() => dialogLines().some((l) => l.includes('"status":"delivered"')), "what the chain gave never reached the run");
  const first = ran[0]!;
  expect(first.kind === "loose" ? [first.file.key, first.steps] : null).toEqual([`${TRANSFER}-m1`, [{ step: "gunzip" }]]);
  // *Run again*, once it ended: the same target, so the backend reads the message again by its key.
  const again = () => document.querySelector<HTMLButtonElement>(".tf-oo-dialog button[title^='Run it again']");
  await until(() => again() !== null, "the run never ended");
  press(again()!);
  await until(() => ran.length === 2, "Run again asked nothing");
  expect(ran[1]).toEqual(first);
});
