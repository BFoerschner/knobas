/**
 * Selected lines in the Source view reaching a command (#2894, ruled option A 2026-12-12):
 * - Right-clicking inside a selection of lines 10 to 14 and running *Blame the selected lines* sends `[10, 14]`, fills
 *   `{line}` 10 and `{endline}` 14, and passes `[10, 14]` to the backend (whose `stdin_of` cuts the file to those 5 lines).
 * - *Run…* in the file's header and `X` preview and send `[10, 14]` with that selection, and `lines: null` without one.
 * - Right-clicking line 20 outside a selection of 10 to 14 sends `[20, 20]`.
 * - Keyboard right-click (`Shift+F10`) inside the selection sends `[10, 14]`.
 * - A selection in Markdown view or outside the file's lines is ignored (`lines: null` on *Run…*).
 */
import { flushSync } from "svelte";
import { afterEach, expect, test } from "vitest";

import type { OneOffDraft, OneOffTarget } from "../../ipc/oneoff";
import { targetOf } from "../../render/oneoff.svelte";
import { openPage, press, shown, text, until, usePageHarness, type Handlers } from "../../shell/dev/page-harness";

usePageHarness();
afterEach(() => {
  getSelection()?.removeAllRanges();
  history.replaceState(null, "", location.pathname);
});

const REPO = "mock:tidewater/payout-service";
const RETRY = `#/repo/${encodeURIComponent(REPO)}/files/src/sepa/retry.rs`;
const README = `#/repo/${encodeURIComponent(REPO)}/files/README.md`;

const draft = (name: string, command: string, more: Partial<OneOffDraft> = {}): OneOffDraft => ({ name, command, ...more }) as OneOffDraft;
const COMMANDS: OneOffDraft[] = [
  draft("Blame the selected lines", "git blame -L {line},{endline} -- {relfile}"),
  draft("Count selected lines", "wc -l", { stdin: "selection" }),
];

/** Recorded `oneoff_run` calls against the fake backend. */
interface RecordedRun {
  command: string;
  target: OneOffTarget;
  argv: string[];
}

function withRecordedRuns(ran: RecordedRun[]): (handlers: Handlers) => Handlers {
  return (handlers) => {
    handlers["set_oneoff_commands"]!({ drafts: COMMANDS });
    const run = handlers["oneoff_run"]!;
    return {
      ...handlers,
      oneoff_run: (args) => {
        const started = run(args) as { argv: string[] };
        ran.push({ command: String(args["command"]), target: args["target"] as OneOffTarget, argv: started.argv });
        return started;
      },
    };
  };
}

const fileView = () => shown()?.querySelector<HTMLElement>(".tf-fileview") ?? null;
const lineRow = (n: number) => fileView()?.querySelector<HTMLElement>(`.tf-code .tf-l[data-n="${n}"]`) ?? null;
const runButton = () => fileView()?.querySelector<HTMLButtonElement>("header button[aria-label='Run…']") ?? null;
const runMenu = () => document.querySelector<HTMLElement>("[role=menu][aria-label=Run]");
const ctxMenu = () => document.querySelector<HTMLElement>("[role=menu][aria-label=Actions]");
const runPreview = (name: string) =>
  [...(runMenu()?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])].find((row) => text(row.querySelector("b")) === name);

/** Selects text from line `from` through line `to` (1-based, inclusive) in the drawn Source view. */
function selectLines(from: number, to: number) {
  const start = lineRow(from)!.lastElementChild!;
  const end = lineRow(to)!.lastElementChild!;
  const range = document.createRange();
  range.setStart(start, 0);
  range.setEnd(end, end.childNodes.length);
  const sel = getSelection()!;
  sel.removeAllRanges();
  sel.addRange(range);
}

function rightClick(node: Element) {
  node.dispatchEvent(new PointerEvent("pointerdown", { button: 2, bubbles: true, cancelable: true }));
  node.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 80, clientY: 80, button: 2 }));
  flushSync();
}

async function openRetry(ran: RecordedRun[]) {
  await openPage(RETRY, withRecordedRuns(ran));
  await until(() => lineRow(20) !== null && runButton() !== null && !runButton()!.disabled, "src/sepa/retry.rs never drew with Run… enabled", { timeout: 10_000 });
}

test("right-clicking inside a selection of lines 10 to 14 runs Blame with {line} 10 and {endline} 14, and stdin command gets [10, 14]", async () => {
  const ran: RecordedRun[] = [];
  await openRetry(ran);

  selectLines(10, 14);
  rightClick(lineRow(12)!.lastElementChild!);
  await until(() => ctxMenu() !== null, "the context menu never opened");

  const blame = ctxMenu()!.querySelector<HTMLButtonElement>('[data-item="run-first"]');
  expect(blame, "Run Blame the selected lines is the first command").not.toBeNull();
  expect(text(blame)).toBe("Run Blame the selected lines");
  press(blame!);
  await until(() => ran.length === 1, "Blame never ran");
  expect(ran[0]!.target).toEqual({ kind: "file", path: "src/sepa/retry.rs", lines: [10, 14], at: null });
  expect(ran[0]!.argv).toEqual(["git", "blame", "-L", "10,14", "--", "src/sepa/retry.rs"]);
  // The run dialog's command line shows the filled range.
  await until(() => text(document.querySelector(".tf-oo-dialog .tf-oo-line")).includes("git blame -L 10,14 -- src/sepa/retry.rs"), "dialog never showed filled range");

  // Close the dialog, keep lines 10 to 14 selected, and run the stdin: "selection" command from the submenu.
  document.querySelector<HTMLButtonElement>(".tf-oo-dialog .tf-dclose")?.click();
  flushSync();
  selectLines(10, 14);
  rightClick(lineRow(11)!.lastElementChild!);
  await until(() => ctxMenu() !== null, "context menu never reopened");
  press(ctxMenu()!.querySelector<HTMLButtonElement>('[data-item="run-in"]')!);
  await until(() => document.querySelectorAll("[role=menu]").length === 2, "Run… submenu never opened");
  const countRow = [...document.querySelectorAll<HTMLButtonElement>("[role=menu] [role=menuitem]")].find((row) => text(row.querySelector(".tf-ctx-l")) === "Count selected lines");
  expect(countRow).not.toBeNull();
  press(countRow!);
  await until(() => ran.length === 2, "Count selected lines never ran");
  expect(ran[1]!.target).toEqual({ kind: "file", path: "src/sepa/retry.rs", lines: [10, 14], at: null });
});

test("Run… in the header and X preview and send the selected range, and send lines: null without a selection", async () => {
  const ran: RecordedRun[] = [];
  await openRetry(ran);

  // With lines 10 to 14 selected: Run… previews 10,14 and sends [10, 14].
  selectLines(10, 14);
  runButton()!.dispatchEvent(new PointerEvent("pointerdown", { button: 0, bubbles: true, cancelable: true }));
  press(runButton()!);
  await until(() => runMenu() !== null, "Run… menu never opened");
  const blameRow = runPreview("Blame the selected lines");
  expect(blameRow).toBeDefined();
  expect(text(blameRow)).toContain("git blame -L 10,14 -- src/sepa/retry.rs");
  press(blameRow!);
  await until(() => ran.length === 1, "Run… never started Blame");
  expect(ran[0]!.target).toEqual({ kind: "file", path: "src/sepa/retry.rs", lines: [10, 14], at: null });

  // Close dialog, press X with the same selection: same preview and range.
  document.querySelector<HTMLButtonElement>(".tf-oo-dialog .tf-dclose")?.click();
  flushSync();
  selectLines(10, 14);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "x", bubbles: true, cancelable: true }));
  flushSync();
  await until(() => runMenu() !== null, "X never opened Run… menu");
  expect(text(runPreview("Blame the selected lines"))).toContain("git blame -L 10,14 -- src/sepa/retry.rs");
  press(runPreview("Blame the selected lines")!);
  await until(() => ran.length === 2, "X never started Blame");
  expect(ran[1]!.target).toEqual({ kind: "file", path: "src/sepa/retry.rs", lines: [10, 14], at: null });

  // Close dialog, clear selection: Run… and X send lines: null.
  document.querySelector<HTMLButtonElement>(".tf-oo-dialog .tf-dclose")?.click();
  flushSync();
  getSelection()!.removeAllRanges();
  press(runButton()!);
  await until(() => runMenu() !== null, "Run… menu never reopened");
  expect(text(runPreview("Blame the selected lines"))).toContain("git blame -L 1,1 -- src/sepa/retry.rs");
  press(runPreview("Blame the selected lines")!);
  await until(() => ran.length === 3, "Run… without selection never started Blame");
  expect(ran[2]!.target).toEqual({ kind: "file", path: "src/sepa/retry.rs", lines: null, at: null });

  document.querySelector<HTMLButtonElement>(".tf-oo-dialog .tf-dclose")?.click();
  flushSync();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "x", bubbles: true, cancelable: true }));
  flushSync();
  await until(() => runMenu() !== null, "X without selection never opened Run… menu");
  press(runPreview("Blame the selected lines")!);
  await until(() => ran.length === 4, "X without selection never started Blame");
  expect(ran[3]!.target).toEqual({ kind: "file", path: "src/sepa/retry.rs", lines: null, at: null });
});

test("right-clicking line 20 outside a selection of 10 to 14 sends 20 to 20", async () => {
  const ran: RecordedRun[] = [];
  await openRetry(ran);

  selectLines(10, 14);
  rightClick(lineRow(20)!.lastElementChild!);
  await until(() => ctxMenu() !== null, "context menu never opened on line 20");
  press(ctxMenu()!.querySelector<HTMLButtonElement>('[data-item="run-first"]')!);
  await until(() => ran.length === 1, "Blame on line 20 never ran");
  expect(ran[0]!.target).toEqual({ kind: "file", path: "src/sepa/retry.rs", lines: [20, 20], at: null });
  expect(ran[0]!.argv).toEqual(["git", "blame", "-L", "20,20", "--", "src/sepa/retry.rs"]);
});

test("Shift+F10 with lines 10 to 14 selected sends 10 to 14, and a selection outside the file lines sends null from Run…", async () => {
  const ran: RecordedRun[] = [];
  await openRetry(ran);

  // Keyboard context menu inside the selection.
  selectLines(10, 14);
  (document.activeElement as HTMLElement | null)?.blur?.();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "F10", shiftKey: true, bubbles: true, cancelable: true }));
  flushSync();
  await until(() => ctxMenu() !== null, "Shift+F10 never opened context menu");
  press(ctxMenu()!.querySelector<HTMLButtonElement>('[data-item="run-first"]')!);
  await until(() => ran.length === 1, "Shift+F10 Blame never ran");
  expect(ran[0]!.target).toEqual({ kind: "file", path: "src/sepa/retry.rs", lines: [10, 14], at: null });

  // Selection in the file header (outside the file's lines): Run… sends lines: null.
  document.querySelector<HTMLButtonElement>(".tf-oo-dialog .tf-dclose")?.click();
  flushSync();
  const headerPath = fileView()!.querySelector("header .tf-p")!;
  const out = document.createRange();
  out.selectNodeContents(headerPath);
  const sel = getSelection()!;
  sel.removeAllRanges();
  sel.addRange(out);
  press(runButton()!);
  await until(() => runMenu() !== null, "Run… never opened");
  press(runPreview("Blame the selected lines")!);
  await until(() => ran.length === 2, "Run… with header selection never ran");
  expect(ran[1]!.target).toEqual({ kind: "file", path: "src/sepa/retry.rs", lines: null, at: null });
});

test("Markdown view selection is out of scope: Run… sends lines: null", async () => {
  const ran: RecordedRun[] = [];
  await openPage(README, withRecordedRuns(ran));
  await until(() => fileView()?.querySelector(".tf-md") !== null && runButton() !== null && !runButton()!.disabled, "README.md never drew", { timeout: 10_000 });
  const md = fileView()!.querySelector(".tf-md")!;
  const range = document.createRange();
  range.selectNodeContents(md);
  const sel = getSelection()!;
  sel.removeAllRanges();
  sel.addRange(range);
  press(runButton()!);
  await until(() => runMenu() !== null, "Run… on README never opened");
  press(runPreview("Blame the selected lines")!);
  await until(() => ran.length === 1, "Blame on README never ran");
  expect(ran[0]!.target).toEqual({ kind: "file", path: "README.md", lines: null, at: null });
});

test("targetOf sends the selected range when present, and falls back to the clicked line or null", () => {
  expect(targetOf({ kind: "file", path: "a.rs", line: 12, lines: [10, 14] })).toEqual({ kind: "file", path: "a.rs", lines: [10, 14], at: null });
  expect(targetOf({ kind: "file", path: "a.rs", line: 20 })).toEqual({ kind: "file", path: "a.rs", lines: [20, 20], at: null });
  expect(targetOf({ kind: "file", path: "a.rs", line: null })).toEqual({ kind: "file", path: "a.rs", lines: null, at: null });
  expect(targetOf({ kind: "made", renderer: "site", folder: "docs", path: "out.html", dir: false, line: 12, lines: [10, 14] })).toEqual({
    kind: "made",
    renderer: "site",
    folder: "docs",
    path: "out.html",
    dir: false,
    lines: [10, 14],
  });
  expect(targetOf({ kind: "made", renderer: "site", folder: "docs", path: "out.html", dir: false, line: 20 })).toEqual({
    kind: "made",
    renderer: "site",
    folder: "docs",
    path: "out.html",
    dir: false,
    lines: [20, 20],
  });
});
