/**
 * *Step by step*'s panel and switches over the fake (spec #2939, #2944): the transfer's own values as the open step left
 * them, *at the end* with none open, its keys tagged and a value not set yet until the step that sets it; and the
 * toolbar's *Clock times*, *Every step open* and the panel, kept for the page across a reload and another transfer.
 */
import { afterEach, expect, test, vi } from "vitest";

import { pageSwitches } from "../../tf/adapter-page/page-switches.svelte";
import { changes, key, openStepByStep, shown, stepByStep, stepPanel, stepSwitches, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();
afterEach(() => vi.restoreAllMocks());

/** A done *Load*: it starts with its carrier, container, instructions and status, five steps; and a done *Discharge*. */
const [LOAD, DISCHARGE] = ["feeder-89806315", "reefer-89806316"] as const;
/** The panel's values by name. */
const valueOf = (name: string): string[] | undefined => stepPanel()?.values.find(([said]) => said!.split(" ")[0] === name);

test("the panel says the transfer's own values as the step knobas opened left them, at the end with nothing open, and follows the open step", async () => {
  await openStepByStep(LOAD);
  // knobas opened the first step by itself (#2978): the panel lists the values as it left them, not as at the end.
  expect(stepPanel()?.heading).toBe("Values of the transfer as step 1, Pick, left them");
  expect(valueOf("status")?.[1]).toBe("set here");
  await stepByStep.press("1");
  expect(stepByStep.open(), "folded by the reader").toBeNull();
  expect(stepPanel()?.heading).toBe("Values of the transfer at the end");
  const names = stepPanel()!.values.map(([name]) => name!.split(" ")[0]);
  expect(names).toEqual([...names].sort((a, b) => a!.localeCompare(b!)));
  for (const parameter of ["unit", "pass", "outcome"]) expect(names, "no parameter stands in it").not.toContain(parameter);
  expect(valueOf("carrier")?.slice(1, 3)).toEqual(["since start", "Nordhafen Feeder"]);
  expect(valueOf("status")?.[1]).toBe("since 5 Sail");

  await stepByStep.press("1");
  expect(stepPanel()?.heading).toBe("Values of the transfer as step 1, Pick, left them");
  expect(valueOf("status")?.[1]).toBe("set here");
  expect(valueOf("status")?.[3], "with what it was before").toBe("was booked");
  expect(valueOf("carrier")?.[1]).toBe("since start");
  await stepByStep.press("2");
  expect(stepPanel()?.heading).toBe("Values of the transfer as step 2, Lift, left them");
  expect(valueOf("status")?.[1]).toBe("set here");
  expect(valueOf("status")?.[3]).toMatch(/^was /);
  expect(stepPanel()!.values.every(([name]) => !["unit", "pass", "outcome"].includes(name!.split(" ")[0]!))).toBe(true);
});

test("a key carries its tag, and the value not set yet says so until the step that sets it", async () => {
  await openStepByStep(LOAD);
  expect(valueOf("carrier")?.[0]).toBe("carrier key");
  expect(valueOf("container")?.[0]).toBe("container key");
  expect(valueOf("status")?.[0], "a name that is no key has no tag").toBe("status");

  expect(stepByStep.open(), "the first, which knobas opened").toBe("1");
  expect(valueOf("bay"), "Lift sets the bay: before it, not set yet").toEqual(["bay", "not set yet"]);
  await stepByStep.press("2");
  expect(valueOf("bay")?.slice(0, 3)).toEqual(["bay", "set here", expect.stringMatching(/^B\d\d$/)]);
  await stepByStep.press("5");
  expect(valueOf("bay")?.[1], "from there it shows its value").toBe("since 2 Lift");
});

test("Clock times, Every step open and the panel do what they say, and are kept for the page across a reload and another transfer", async () => {
  const kept = new Map<string, string>();
  const storage = { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => void kept.set(key, value), removeItem: (key: string) => void kept.delete(key) };
  const withStorage = () => Object.defineProperty(window, "localStorage", { value: storage, configurable: true, writable: true });
  withStorage();
  await openStepByStep(LOAD);
  expect(stepSwitches()).toEqual(["Clock times", "Only problems", "Every step open", "Values of the transfer*"]);
  const since = stepByStep().map(([, , began]) => began);
  expect(since[0]).toBe("+0 ms");

  stepSwitches.press("Clock times");
  await until(() => stepByStep()[0]![2] !== "+0 ms", "Began never turned to the clock");
  expect(stepByStep().map(([, , began]) => began).every((said) => /^\d\d:\d\d:\d\d\.\d{3}$/.test(said!))).toBe(true);

  stepSwitches.press("Values of the transfer");
  await until(() => stepPanel() === null, "the panel never hid");

  stepSwitches.press("Every step open");
  await until(() => stepByStep.unfolded().length >= 5, "every step never opened");
  const open = () => stepByStep.unfolded().length;
  const all = open();
  stepByStep.row("2").querySelector<HTMLElement>(".tf-sbs-t")!.click();
  await until(() => open() === all - 1, "a press never closed one");
  key("j");
  await until(() => stepByStep.open() === "1", "J never moved");
  expect(open(), "J closes nothing").toBe(all - 1);
  key("j");
  await until(() => stepByStep.open() === "2", "J never moved on");
  expect(open(), "the row J stands on opens again").toBe(all);
  key("k");
  await until(() => stepByStep.open() === "1", "K never moved back");
  expect(open(), "K closes nothing").toBe(all);

  // Another transfer of the page.
  location.hash = `${YARD}/transfer/${DISCHARGE}?tab=variables`;
  await until(() => stepByStep.element() !== null && stepByStep().length > 0 && !stepByStep().some(([, name]) => name!.startsWith("Pick")), "the other transfer never drew");
  expect(stepSwitches()).toEqual(["Clock times*", "Only problems", "Every step open*", "Values of the transfer"]);
  expect(stepByStep()[0]![2]).toMatch(/^\d\d:\d\d:\d\d\.\d{3}$/);
  expect(stepPanel()).toBeNull();
  // A reload: what the window read is gone, and the page reads what the window keeps.
  pageSwitches.forget();
  expect(kept.size).toBe(1);
  location.hash = `${YARD}/transfer/${LOAD}?tab=variables`;
  await until(() => stepByStep().some(([, name]) => name!.startsWith("Pick")), "the transfer never drew again");
  expect(stepSwitches()).toEqual(["Clock times*", "Only problems", "Every step open*", "Values of the transfer"]);
  expect(stepByStep.unfolded().length).toBeGreaterThanOrEqual(5);
});

test("a block that names its values in its own word says it in the panel, its switch and Changes' choice; a step's groups keep the kind's (#2976)", async () => {
  const worded = (handlers: Handlers): Handlers => {
    const word = (view: unknown) => {
      for (const block of (view as { sections?: { blocks: { type: string; values?: string }[] }[] } | null)?.sections?.flatMap((section) => section.blocks) ?? []) {
        if (block.type === "values_by_step") block.values = "Transfer variables";
      }
      return view;
    };
    return { ...handlers, page_view: async (args: Record<string, unknown>) => word(await handlers["page_view"]!(args)), page_held: async (args: Record<string, unknown>) => word(await handlers["page_held"]!(args)) };
  };
  await openStepByStep(LOAD, "", worded);
  expect(stepSwitches()).toEqual(["Clock times", "Only problems", "Every step open", "Transfer variables*"]);
  const pill = [...(stepByStep.element()?.querySelectorAll<HTMLElement>(".tf-sbs-bar .tf-fchips button") ?? [])].at(-1)!;
  expect(pill.title).toBe("Show the transfer variables beside the steps");
  expect(stepPanel()?.heading).toBe("Transfer variables as step 1, Pick, left them");
  expect(stepByStep.element()?.querySelector("aside.tf-sbs-panel")?.getAttribute("aria-label")).toBe("Transfer variables");
  expect(stepByStep.groups().map(({ heading }) => heading)).toContain("= Set in the transfer 2");

  location.hash = `${YARD}/transfer/${LOAD}?tab=changes`;
  await until(() => changes().length > 0, "the changes never drew");
  expect([...(shown()?.querySelectorAll<HTMLElement>(".tf-chg-bar .tf-seg button") ?? [])].map(text)).toEqual(["Everything", "Transfer variables"]);
});
