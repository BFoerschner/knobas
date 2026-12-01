/**
 * The rows a read left out, read by their keys (#2766, ADR-0067): each key the source answers is drawn in its new
 * state, one it no longer knows is muted, and a source with no rows by key mutes them all; each read one of the
 * source's four in flight.
 */
import { expect, test, vi } from "vitest";

import type { TableRow } from "../../ipc/entity";
import { LeftOut } from "./left-out.svelte";
import { forgetWatch, heldToFour } from "./watch.svelte";

const row = (key: string, word = "done"): TableRow => ({ key, cells: [{ type: "text", text: word }], path: null });
const ADDRESS = { page: "x:desk", path: "", state: { state: ["running"] } };
const AT = JSON.stringify(["a", ADDRESS]);


function asking() {
  const asked: string[][] = [];
  const answers: { resolve: (rows: TableRow[] | null) => void; reject: (error: unknown) => void }[] = [];
  const left = new LeftOut({
    pageRows: (_source, address, keys) => {
      expect(address).toEqual(ADDRESS);
      asked.push([...keys]);
      return new Promise((resolve, reject) => answers.push({ resolve, reject }));
    },
  });
  return { asked, answers, left };
}

test("a key the source answers is its new row, one it no longer knows is unknown, and a key is waiting until then", async () => {
  const { asked, answers, left } = asking();
  expect(left.of(AT, "k1"), "never asked").toBeUndefined();
  left.ask(AT, ["k1", "k2"]);
  expect(asked).toEqual([["k1", "k2"]]);
  expect(left.of(AT, "k1"), "asked, not answered: drawn as it was").toBe("waiting");
  answers.shift()!.resolve([row("k1")]);
  await vi.waitFor(() => expect(left.of(AT, "k1")).toEqual({ row: row("k1"), muted: false }));
  expect(left.of(AT, "k2"), "left out of the answer: the source no longer knows it").toEqual({ row: null, muted: true });
  left.ask(AT, ["k1"]);
  answers.shift()!.resolve([]);
  await vi.waitFor(() => expect(left.of(AT, "k1"), "let go since: muted, as last answered").toEqual({ row: row("k1"), muted: true }));
  expect(left.of(JSON.stringify(["a", { ...ADDRESS, state: {} }]), "k1"), "another address has none").toBeUndefined();
});

test("asked again, a key keeps its last answer until the next lands, and a failure mutes only what was waiting", async () => {
  const { answers, left } = asking();
  left.ask(AT, ["k1"]);
  answers.shift()!.resolve([row("k1", "done")]);
  await vi.waitFor(() => expect(left.of(AT, "k1")).toEqual({ row: row("k1", "done"), muted: false }));
  left.ask(AT, ["k1", "k2"]);
  expect(left.of(AT, "k1"), "no flicker between two reads").toEqual({ row: row("k1", "done"), muted: false });
  expect(left.of(AT, "k2")).toBe("waiting");
  answers.shift()!.reject(new Error("unreachable"));
  await vi.waitFor(() => expect(left.of(AT, "k2")).toEqual({ row: null, muted: true }));
  expect(left.of(AT, "k1"), "its last answer stands").toEqual({ row: row("k1", "done"), muted: false });
});

test("a source with no rows by key mutes every row left out, and is not asked again", async () => {
  const { asked, answers, left } = asking();
  left.ask(AT, ["k1"]);
  answers.shift()!.resolve(null);
  await vi.waitFor(() => expect(left.of(AT, "k1")).toEqual({ row: null, muted: true }));
  left.ask(AT, ["k2"]);
  expect(asked, "asked once").toEqual([["k1"]]);
  expect(left.of(AT, "k2"), "muted at once, never waiting").toEqual({ row: null, muted: true });
});

test("an answer of an earlier ask lands nowhere once another address is asked, and nothing is asked with no key", async () => {
  const { asked, answers, left } = asking();
  left.ask(AT, ["k1"]);
  const other = JSON.stringify(["a", { ...ADDRESS, path: "", state: { state: ["failed"] } }]);
  left.ask(other, []);
  expect(asked, "no key, no read").toEqual([["k1"]]);
  answers.shift()!.resolve([row("k1")]);
  await Promise.resolve();
  await Promise.resolve();
  expect(left.of(AT, "k1")).toBeUndefined();
});

test("a read by key is one of the source's four page reads in flight (#2744)", async () => {
  forgetWatch();
  const asked: string[][] = [];
  const left = new LeftOut({
    pageRows: (_source, _address, keys) => {
      asked.push([...keys]);
      return Promise.resolve([]);
    },
  });
  const out: (() => void)[] = [];
  for (let n = 0; n < 4; n++) void heldToFour("a", () => new Promise<void>((resolve) => out.push(resolve)));
  left.ask(AT, ["k1"]);
  await Promise.resolve();
  expect(asked, "a fifth waits").toEqual([]);
  out.shift()!();
  await vi.waitFor(() => expect(asked).toEqual([["k1"]]));
  for (const done of out) done();
  forgetWatch();
});
