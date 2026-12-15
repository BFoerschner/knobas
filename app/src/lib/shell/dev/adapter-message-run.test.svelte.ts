/**
 * *Run…* on a message over the fake (spec #2838, #2851; ADR-0060 amended 2026-12-10): the menu in a message's viewer
 * lists only the commands that read the whole file on stdin and hold no placeholder, and the run asks the backend with a
 * target that names the message by its source and key, with the chain shown, never with its bytes. Its output opens in
 * the run dialog, and no place in it is a link. The fake runs no program: it plays back what the chain gave, as `cat`
 * would; the app's tests run real programs.
 */
import { flushSync } from "svelte";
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

/** The shown page's field or select whose label starts with `label`. */
function field(label: string): HTMLInputElement | HTMLSelectElement {
  const all = [...(shown()?.querySelectorAll<HTMLLabelElement>("label[for]") ?? [])];
  const found = all.find((one) => text(one).startsWith(label));
  const at = found === undefined ? null : shown()!.querySelector<HTMLInputElement | HTMLSelectElement>(`#${found.htmlFor}`);
  if (at === null) throw new Error(`no field "${label}" among ${JSON.stringify(all.map(text))}`);
  return at;
}
/** Types `value` into that field, or picks the option of those words, as a reader does. */
function set(label: string, value: string): void {
  const at = field(label);
  if (at instanceof HTMLSelectElement) {
    const option = [...at.options].find((one) => text(one) === value);
    if (option === undefined) throw new Error(`no option "${value}" in "${label}": ${JSON.stringify([...at.options].map(text))}`);
    at.value = option.value;
  } else at.value = value;
  at.dispatchEvent(new Event(at instanceof HTMLSelectElement ? "change" : "input", { bubbles: true }));
  flushSync();
}
const chosen = (label: string) => {
  const at = field(label);
  return at instanceof HTMLSelectElement ? text(at.selectedOptions[0]) : at.value;
};
const pressed = (words: string) => press([...shown()!.querySelectorAll("button, a")].find((one) => text(one) === words)!);
/** Settings › Commands' table: each command's name and what it is offered on. */
const listed = () => [...(shown()?.querySelectorAll(".tf-oo-tbl tbody tr") ?? [])].map((row) => [text(row.children[0]), text(row.children[2])]);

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

test("a command made in Settings to read the file on stdin is what Run… on the message then offers (#2892)", async () => {
  await openPage(picking(2));
  await until(() => drawnAs() !== "reading", "the EDIFACT message was never read");
  await openMenu();
  expect(menuRows()).toEqual([]);
  press([...document.querySelectorAll<HTMLElement>("[role=menu][aria-label=Run] [role=menuitem]")].find((row) => text(row) === "Add a command")!);
  await until(() => text(shown()?.querySelector("h1")) === "Add a command", "the menu never led to the form");
  set("Name", "EDIFACT check");
  set("Command", "edicheck --strict");
  // A command that reads nothing and names no file runs on the repository, never on a message.
  expect(chosen("It reads on stdin")).toBe("Nothing");
  expect(text(shown()!.querySelector(".tf-oo-offered"))).toBe("It is offered on The repository.");
  set("It reads on stdin", "The whole file");
  expect(text(shown()!.querySelector(".tf-oo-offered"))).toBe("It is offered on A file or a loose file.");
  pressed("Add command");
  // The form hands back to the message it was opened from.
  await until(() => location.hash === picking(2) && runButton() !== null, "the message never came back");
  await openMenu();
  expect(menuRows()).toEqual(["EDIFACT check"]);
  location.hash = "#/settings/commands";
  await until(() => listed().length === 1, "the command never reached the list");
  expect(listed()).toEqual([["EDIFACT check", "A file on stdin"]]);
});

test("a saved command's form shows what it reads on stdin, and saving it unchanged changes nothing (#2892)", async () => {
  const saves: OneOffDraft[][] = [];
  await openPage("#/settings/commands", (handlers) => {
    handlers["set_oneoff_commands"]!({ drafts: COMMANDS });
    const save = handlers["set_oneoff_commands"]!;
    return {
      ...handlers,
      set_oneoff_commands: (args) => {
        saves.push(args["drafts"] as OneOffDraft[]);
        return save(args);
      },
    };
  });
  await until(() => listed().length === COMMANDS.length, "the commands never drew");
  expect(listed().map(([, on]) => on)).toEqual([
    "A file on stdin: *.edi",
    "A file on stdin",
    "A file",
    "A file on stdin",
    "Selected lines on stdin",
    "A file on stdin",
  ]);
  const had = structuredClone(listed());
  for (const [name, reads] of [
    ["EDIFACT check", "The whole file"],
    ["ESLint", "Nothing"],
    ["Count the lines picked", "The selected lines, or the whole file"],
    ["Only in one repository", "The whole file"],
  ] as const) {
    press([...shown()!.querySelectorAll(".tf-oo-tbl tbody tr")].find((row) => text(row.children[0]) === name)!.querySelector("a")!);
    await until(() => text(shown()?.querySelector("h1")) === name, `${name}'s form never opened`);
    expect(chosen("It reads on stdin"), name).toBe(reads);
    pressed("Save command");
    await until(() => listed().length === COMMANDS.length, "the list never came back");
    expect(listed(), name).toEqual(had);
  }
  // Every save sent the list as it was first read back, each command's scope and globs with it.
  expect(saves).toHaveLength(4);
  for (const save of saves) expect(save).toEqual(saves[0]);
  expect(saves[0]!.map((one) => [one.name, one.command, one.stdin ?? "none", one.files ?? [], one.repos ?? []])).toEqual(
    COMMANDS.map((one) => [one.name, one.command, one.stdin ?? "none", one.files ?? [], one.repos ?? []]),
  );
});
