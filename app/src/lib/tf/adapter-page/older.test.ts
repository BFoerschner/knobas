/**
 * The rows of a page's table past the mirror (#2747): read a page at a time for the address drawn, joining in order,
 * until the source says its history starts; each read one of the source's four in flight.
 */
import { expect, test, vi } from "vitest";

import type { TableRow } from "../../ipc/entity";
import type { PageOlder } from "../../ipc/sources";
import { OlderRows } from "./older.svelte";
import { forgetWatch, heldInFlight } from "./watch.svelte";

const row = (key: string): TableRow => ({ key, cells: [], path: null });
const AT = JSON.stringify(["a", { page: "x:desk", path: "", state: {} }]);

test("older rows join in order for their address, stop at the start of the history, and another address starts again", async () => {
  const asked: string[] = [];
  const answers: ((older: PageOlder | null) => void)[] = [];
  const older = new OlderRows({
    pageOlder: (_source, _address, _table, before) => {
      asked.push(before);
      return new Promise((resolve) => answers.push(resolve));
    },
  });
  older.more(AT, "k3");
  older.more(AT, "k3");
  expect(asked, "one read out at a time").toEqual(["k3"]);
  expect(older.state(AT)).toBe("reading");
  answers.shift()!({ rows: [row("k4"), row("k5")], end: false });
  await vi.waitFor(() => expect(older.state(AT)).toBe("more"));
  older.more(AT, "k5");
  answers.shift()!({ rows: [row("k5"), row("k6")], end: true });
  await vi.waitFor(() => expect(older.state(AT)).toBe("end"));
  expect(older.rows(AT).map((one) => one.key), "a row read twice joins once").toEqual(["k4", "k5", "k6"]);
  older.more(AT, "k6");
  expect(asked, "nothing past the start").toEqual(["k3", "k5"]);
  expect(older.rows("other"), "another address has none").toEqual([]);
});

test("a read past the table is one of the source's four page reads in flight (#2744)", async () => {
  forgetWatch();
  const asked: string[] = [];
  const older = new OlderRows({
    pageOlder: (_source, _address, _table, before) => {
      asked.push(before);
      return Promise.resolve({ rows: [], end: true });
    },
  });
  const out: (() => void)[] = [];
  for (let n = 0; n < 4; n++) void heldInFlight("a", () => new Promise<void>((resolve) => out.push(resolve)));
  older.more(AT, "k1");
  await Promise.resolve();
  expect(asked, "a fifth waits").toEqual([]);
  out.shift()!();
  await vi.waitFor(() => expect(asked).toEqual(["k1"]));
  for (const done of out) done();
  forgetWatch();
});

test("an answer that brings no row past the last stops the reading, which would only ask the same again", async () => {
  const asked: string[] = [];
  const older = new OlderRows({
    pageOlder: (_source, _address, _table, before) => {
      asked.push(before);
      return Promise.resolve({ rows: [], end: false });
    },
  });
  older.more(AT, "k3");
  await vi.waitFor(() => expect(older.state(AT)).toBe("end"));
  older.more(AT, "k3");
  expect(asked).toEqual(["k3"]);
});

test("a table's read past the mirror names that table (#2773), and holds its own rows", async () => {
  const asked: [string, string][] = [];
  const ports = { pageOlder: (_source: string, _address: unknown, table: string, before: string) => (asked.push([table, before]), Promise.resolve({ rows: [row(`${table}-old`)], end: true })) };
  const main = new OlderRows(ports);
  const steps = new OlderRows(ports, "steps");
  main.more(AT, "k3");
  steps.more(AT, "s3");
  expect(asked).toEqual([["", "k3"], ["steps", "s3"]]);
  await vi.waitFor(() => expect(steps.state(AT)).toBe("end"));
  expect(steps.rows(AT).map((one) => one.key)).toEqual(["steps-old"]);
  expect(main.rows(AT).map((one) => one.key)).toEqual(["-old"]);
});
