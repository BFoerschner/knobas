/**
 * *Files changed*'s pure half (#842, R-8.17): the diff a pull request's
 * *Files* section answers, where each thread sits, where a new comment goes,
 * and the file filter.
 */
import { expect, test } from "vitest";

import type { DiffLine } from "../../ipc/entity";
import { targetOf } from "./files";

const ctx = (old: number, nu: number, text = ""): DiffLine => ({ kind: "context", old, new: nu, text });
const add = (nu: number, text = ""): DiffLine => ({ kind: "add", old: null, new: nu, text });
const del = (old: number, text = ""): DiffLine => ({ kind: "del", old, new: null, text });

test("a new comment goes on the old side of a removed line, by its old number, else the new side by its new one", () => {
  expect(targetOf(del(7))).toEqual({ side: "old", line: 7 });
  expect(targetOf(add(9))).toEqual({ side: "new", line: 9 });
  expect(targetOf(ctx(4, 5))).toEqual({ side: "new", line: 5 });
});
