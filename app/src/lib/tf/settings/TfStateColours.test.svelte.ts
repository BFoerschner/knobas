/**
 * Settings › Appearance › State colours (#2466, spec #2463) against a ports
 * fake: what each chip sends is what the test reads, and where a chip sits
 * is what the stored answer says.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { KindStateColours, StateWordColour, ToneChoice } from "../../ipc/sources";
import { reset, toasts } from "../../shell/toasts.svelte";
import { stateWord } from "../state-word";
import { columnName } from "./state-colours";
import TfStateColours, { type StateColourPorts } from "./TfStateColours.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  reset();
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

async function settle() {
  for (let round = 0; round < 3; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    flushSync();
  }
}

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";

function word(over: Partial<StateWordColour> & { word: string }): StateWordColour {
  const tone = over.tone === undefined ? (over.declared_tone ?? null) : over.tone;
  return { declared: true, declared_tone: null, yours: null, origin: "adapter", ...over, category_tone: over.category_tone ?? null, tone };
}

/** A ticket kind as the read answers it, but with the seen words out of order. */
function tickets(): KindStateColours {
  return {
    kind: "ticket",
    has_category: true,
    words: [
      word({ word: "To Do", declared: false, origin: "category" }),
      word({ word: "Done", declared_tone: "ok" }),
      word({ word: "Blocked", declared: false, origin: "category" }),
      word({ word: "In Progress", declared_tone: "info" }),
      word({ word: "Closed", declared_tone: "muted", yours: "err", tone: "err", origin: "yours" }),
    ],
  };
}

/** The fake applies a set or a clear to its stored answer, as the command does. */
function fakePorts(start: KindStateColours[], over: Partial<StateColourPorts> = {}) {
  let stored = start;
  const apply = (kind: string, pick: (w: StateWordColour) => boolean, yours: ToneChoice | null) => {
    stored = stored.map((k) =>
      k.kind !== kind
        ? k
        : {
            ...k,
            words: k.words.map((w) =>
              !pick(w)
                ? w
                : {
                    ...w,
                    yours,
                    tone: yours === null ? (w.declared ? w.declared_tone : w.category_tone) : yours === "none" ? null : yours,
                    origin: yours === null ? (w.declared ? "adapter" : k.has_category ? "category" : "unset") : "yours",
                  },
            ),
          },
    );
    return Promise.resolve(stored);
  };
  const ports = {
    stateColours: vi.fn<StateColourPorts["stateColours"]>(() => Promise.resolve(stored)),
    setToneOverride: vi.fn<StateColourPorts["setToneOverride"]>((kind, w, tone) => apply(kind, (x) => x.word === w, tone)),
    clearToneOverrides: vi.fn<StateColourPorts["clearToneOverrides"]>((kind, w) => apply(kind, (x) => w === null || x.word === w, null)),
  };
  return Object.assign(ports, over) as typeof ports;
}

async function draw(ports: StateColourPorts) {
  view = mount(TfStateColours, { target, props: { ports } });
  await settle();
}

const section = (name: string) => target.querySelector<HTMLElement>(`section[aria-label="${name}"]`);
/** The words in a section's column, in the order drawn. */
const column = (name: string, tone: string) =>
  [...(section(name)?.querySelectorAll(`[role="group"][aria-label="${columnName(tone as ToneChoice)}"] .tf-sc-word`) ?? [])].map(text);
const grip = (word: string) => target.querySelector<HTMLButtonElement>(`button[aria-label="Colour of ${stateWord(word)}"]`);
const press = (word: string, key: string) => grip(word)!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));

test("a failing set raises a toast and leaves the chip where the stored answer puts it", async () => {
  const ports = fakePorts([tickets()], {
    setToneOverride: vi.fn(() => Promise.reject({ code: "not_ready", message: "the database is not up yet", source_id: null })),
  });
  await draw(ports);

  press("Done", "ArrowRight");
  flushSync();
  expect(column("Tickets", "warn")).toEqual(["Done"]);
  await settle();
  expect(column("Tickets", "ok")).toEqual(["Done"]);
  expect(column("Tickets", "warn")).toEqual([]);
  expect(toasts.items.map((t) => [t.text, t.tone])).toEqual([["Could not set the colour of Done: the database is not up yet", "err"]]);
});

test("a failing read raises a toast and draws no board", async () => {
  await draw(fakePorts([], { stateColours: vi.fn(() => Promise.reject(new Error("gone"))) }));

  expect(target.querySelector("section")).toBeNull();
  expect(toasts.items.map((t) => t.tone)).toEqual(["err"]);
});
