/**
 * What a form's field says of the reader's edit (#3032): *was X*, the value it had and not the one the box holds, whole
 * where its slot has the room, else cut in its middle; *Now X on the source* (#2873) first, and the old value giving way
 * to it. jsdom lays nothing out, so the slot here holds {@link LINE} characters a line, as many lines as `room` says.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { FormField } from "../../ipc/entity";
import TfFieldSaid from "./TfFieldSaid.svelte";

const LINE = 33;
let room = 2;
const sides = ["scrollHeight", "clientHeight"] as const;
const laidOut = sides.map((side) => Object.getOwnPropertyDescriptor(Element.prototype, side)!);
/** What the slot draws: its words without those hidden, or kept for a screen reader alone. */
function drawnWords(slot: Element): string {
  const copy = slot.cloneNode(true) as Element;
  for (const heard of copy.querySelectorAll(".tf-sr, [hidden]")) heard.remove();
  return copy.textContent!.replace(/\s+/g, " ").trim();
}

let drawn: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  room = 2;
  for (const side of sides) {
    Object.defineProperty(Element.prototype, side, {
      configurable: true,
      get(this: Element) {
        if (!this.classList.contains("tf-bform-slot")) return 0;
        const lines = Math.ceil(drawnWords(this).length / LINE);
        return (side === "scrollHeight" ? lines : Math.min(lines, room)) * 14;
      },
    });
  }
});
afterEach(() => {
  if (drawn !== null) void unmount(drawn);
  drawn = null;
  document.body.innerHTML = "";
  sides.forEach((side, n) => Object.defineProperty(Element.prototype, side, laidOut[n]!));
});

const host = (value: string): FormField => ({ id: "host", label: "Host", kind: { type: "text", value } });

/** Draws what `field` says with the reader's `edit` in it, begun from `began`. */
function say(field: FormField, edit: string, { began, problem = null }: { began?: string; problem?: string | null } = {}) {
  drawn = mount(TfFieldSaid, {
    target: document.body,
    props: { field, edits: new Map([[field.id, edit]]), began: new Map(began === undefined ? [] : [[field.id, began]]), problem },
  });
  flushSync();
  const slot = document.querySelector(".tf-bform-slot")!;
  const mark = slot.querySelector(".tf-bform-mark")!;
  return { words: drawnWords(slot), title: mark.getAttribute("title"), heard: mark.querySelector("[role=img]")?.getAttribute("aria-label") ?? null, now: mark.querySelector("[role=status]"), mark };
}

const ADDRESS = "warehouse-db-eu-west-1a.radwerk.example1";
const LONG = `start-${"0123456789".repeat(11)}-end`;

test("an old address of 40 characters is said whole, with no word of the new one but in the title and to a screen reader", () => {
  expect(ADDRESS).toHaveLength(40);
  const { words, title, heard, mark } = say(host(ADDRESS), "warehouse-db-eu-west-2b.radwerk.example2");
  expect(words).toBe(`was ${ADDRESS}`);
  expect(mark.textContent).not.toContain("→");
  expect(title).toBe(`was ${ADDRESS} → is warehouse-db-eu-west-2b.radwerk.example2`);
  expect(heard).toBe(title);
});

test("a short change says what it was in the words the reader knows it by", () => {
  expect(say({ id: "nights", label: "Nights", kind: { type: "on_off", value: true } }, "false").words).toBe("was on");
});

test("an old value of 120 characters keeps its first and its last with … between, fills its lines, and is whole in the title", () => {
  expect(LONG).toHaveLength(120);
  const { words, title } = say(host(LONG), "x");
  expect(words).toMatch(/^was start-[0-9]+…[0-9]+-end$/);
  expect(words.length, "as much of it as two lines hold").toBe(2 * LINE);
  expect(title).toBe(`was ${LONG} → is x`);
});

test("on one line a value is cut in its middle too", () => {
  room = 1;
  const { words } = say(host(LONG), "x");
  expect(words).toMatch(/^was start-[0-9]+…[0-9]+-end$/);
  expect(words.length).toBe(LINE);
});

test("what changed on the source stands first and whole, and the old value takes what room is left", () => {
  const { words, title } = say(host(ADDRESS), "x", { began: "old" });
  expect(words.startsWith(`Now ${ADDRESS} on the source`)).toBe(true);
  expect(words, "no room for enough of it: down to the title").toBe(`Now ${ADDRESS} on the source`);
  expect(title).toBe(`Now ${ADDRESS} on the source · was ${ADDRESS} → is x`);
});

test("beside a short change on the source the old value is drawn after it", () => {
  expect(say(host("db-2"), "x", { began: "db-1" }).words).toBe("Now db-2 on the source · was db-2");
});

test("a source value longer than the slot is cut in its middle, its words whole, and a screen reader hears all of it", () => {
  const { words, now } = say(host(LONG), "x", { began: "old" });
  expect(words).toMatch(/^Now start-[0-9]+…[0-9]+-end on the source$/);
  // The middle stands in the text, undrawn; the … is for the eye alone.
  now!.querySelector("[aria-hidden]")!.remove();
  expect(now!.textContent).toBe(`Now ${LONG} on the source`);
});

test("why a value can't be saved stands before what it was", () => {
  expect(say({ id: "speed", label: "Speed", kind: { type: "number", value: "25" } }, "fast", { problem: "Not a number." }).words).toBe("Not a number. was 25");
});

test("a secret's mark is changed, with no value", () => {
  const { words, title } = say({ id: "gate", label: "Gate code", kind: { type: "secret", set: true } }, "typed");
  expect([words, title]).toEqual(["changed", "changed"]);
});
