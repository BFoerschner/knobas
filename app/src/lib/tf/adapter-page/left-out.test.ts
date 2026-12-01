/**
 * The rows a read left out, read by their keys (#2766, ADR-0067): each key the source answers is drawn in its new
 * state, one it no longer knows is muted, and a source with no rows by key mutes them all; each read one of the
 * source's four in flight.
 */
import { expect, test, vi } from "vitest";

import type { TableRow } from "../../ipc/entity";
import { LEFT_OUT_MOST, LeftOut } from "./left-out.svelte";
import { forgetWatch, heldInFlight } from "./watch.svelte";

const row = (key: string, word = "done"): TableRow => ({ key, cells: [{ type: "text", text: word }], path: null });
const ADDRESS = { page: "x:desk", path: "", state: { state: ["running"] } };
const AT = JSON.stringify(["a", ADDRESS]);

function asking() {
  const asked: string[][] = [];
  const answers: { resolve: (rows: TableRow[] | null) => void; reject: (error: unknown) => void }[] = [];
  const left = new LeftOut({
    pageRows: (_source, address, _table, keys) => {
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

test("asked again, a key keeps its last answer until the next lands, and a failure leaves every row as drawn", async () => {
  const { asked, answers, left } = asking();
  left.ask(AT, ["k1"]);
  answers.shift()!.resolve([row("k1", "done")]);
  await vi.waitFor(() => expect(left.of(AT, "k1")).toEqual({ row: row("k1", "done"), muted: false }));
  left.ask(AT, ["k1", "k2"]);
  expect(left.of(AT, "k1"), "no flicker between two reads").toEqual({ row: row("k1", "done"), muted: false });
  expect(left.of(AT, "k2")).toBe("waiting");
  answers.shift()!.reject(new Error("unreachable"));
  // Muted only once the source says it no longer knows the key: a failure says nothing of it.
  await vi.waitFor(() => expect(left.of(AT, "k2"), "drawn as it was, asked again").toBeUndefined());
  expect(left.of(AT, "k1"), "its last answer stands").toEqual({ row: row("k1", "done"), muted: false });
  left.ask(AT, ["k1", "k2"]);
  expect(asked.at(-1), "the next read asks it again").toContain("k2");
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
    pageRows: (_source, _address, _table, keys) => {
      asked.push([...keys]);
      return Promise.resolve([]);
    },
  });
  const out: (() => void)[] = [];
  for (let n = 0; n < 4; n++) void heldInFlight("a", () => new Promise<void>((resolve) => out.push(resolve)));
  left.ask(AT, ["k1"]);
  await Promise.resolve();
  expect(asked, "a fifth waits").toEqual([]);
  out.shift()!();
  await vi.waitFor(() => expect(asked).toEqual([["k1"]]));
  for (const done of out) done();
  forgetWatch();
});

test("past the most a read asks, the keys asked least lately go first, so every row left out is read in turn", async () => {
  const { asked, answers, left } = asking();
  const keys = Array.from({ length: LEFT_OUT_MOST + 50 }, (_, n) => `k${n}`);
  left.ask(AT, keys);
  expect(asked[0], "the first in the table's order").toEqual(keys.slice(0, LEFT_OUT_MOST));
  answers.shift()!.resolve([]);
  await vi.waitFor(() => expect(left.of(AT, "k0")).toEqual({ row: null, muted: true }));
  left.ask(AT, keys);
  expect(asked[1]!.slice(0, 50), "the ones never asked first").toEqual(keys.slice(LEFT_OUT_MOST));
  expect(asked[1]).toHaveLength(LEFT_OUT_MOST);
});

test("one read by key out at a time: a read that lands while it is out asks once that one lands, and another address asks at once", async () => {
  const { asked, answers, left } = asking();
  left.ask(AT, ["k1"]);
  left.ask(AT, ["k1", "k2"]);
  left.ask(AT, ["k1", "k2", "k3"]);
  expect(asked, "the first is still out").toEqual([["k1"]]);
  expect(left.of(AT, "k2"), "not asked yet: drawn as it was").toBeUndefined();
  answers.shift()!.resolve([row("k1")]);
  // With no read after (the pace *press*), the keys of the last read that waited are asked the moment it lands.
  await vi.waitFor(() => expect(asked, "the last that waited, the keys never asked first").toEqual([["k1"], ["k2", "k3", "k1"]]));
  expect(left.of(AT, "k1")).toEqual({ row: row("k1"), muted: false });
  expect(left.of(AT, "k2")).toBe("waiting");
  const other = JSON.stringify(["a", { ...ADDRESS, state: { state: ["failed"] } }]);
  const both = new LeftOut({ pageRows: (_source, _address, _table, keys) => (asked.push([...keys]), new Promise(() => {})) });
  both.ask(AT, ["k3"]);
  both.ask(other, ["k4"]);
  expect(asked.slice(2), "a new address does not wait on the last one's").toEqual([["k3"], ["k4"]]);
});

test("no rows by key is remembered for the page and path that answered it, not the source's other places", async () => {
  const asked: string[][] = [];
  const left = new LeftOut({
    pageRows: (_source, address, _table, keys) => (asked.push([...keys]), Promise.resolve(address.path === "" ? [row(keys[0]!)] : null)),
  });
  const detail = JSON.stringify(["a", { ...ADDRESS, path: "transfer/k1", state: {} }]);
  left.ask(detail, ["s1"]);
  await vi.waitFor(() => expect(left.of(detail, "s1")).toEqual({ row: null, muted: true }));
  left.ask(AT, ["k1"]);
  expect(asked, "the yard is still asked").toEqual([["s1"], ["k1"]]);
  await vi.waitFor(() => expect(left.of(AT, "k1")).toEqual({ row: row("k1"), muted: false }));
});

test("each table's keys are asked naming that table (#2773): a view's tables are read apart", async () => {
  const asked: [string, string[]][] = [];
  const ports = { pageRows: (_source: string, _address: unknown, table: string, keys: readonly string[]) => (asked.push([table, [...keys]]), Promise.resolve([row(keys[0]!)])) };
  const main = new LeftOut(ports);
  const steps = new LeftOut(ports, "steps");
  main.ask(AT, ["k1"]);
  steps.ask(AT, ["s1"]);
  expect(asked).toEqual([["", ["k1"]], ["steps", ["s1"]]]);
  await vi.waitFor(() => expect(steps.of(AT, "s1")).toEqual({ row: row("s1"), muted: false }));
  expect(main.of(AT, "s1"), "an answer lands in the table that asked").toBeUndefined();
});
