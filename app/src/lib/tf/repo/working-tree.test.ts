/** The working tree in the branch box (2026-11-21): what changed against `HEAD`, and Files' listings with it laid over. */
import { expect, test } from "vitest";

import type { DiffFile, DiffRead } from "../../ipc/entity";
import { workingChanges } from "./repo";

const file = (path: string, change: DiffFile["change"], old_path: string | null = null): DiffFile =>
  ({ path, old_path, change, additions: 0, deletions: 0, hunks: [], truncated: false, threads: [] }) as unknown as DiffFile;
const read = (staged: DiffFile[], unstaged: DiffFile[], untracked: string[] = []): DiffRead =>
  ({ status: "read", staged: { files: staged }, unstaged: { files: unstaged }, untracked }) as unknown as DiffRead;

test("a file staged as added stays added when it changes on disk, and goes when it is deleted on disk", () => {
  expect(workingChanges(read([file("a.rs", "added")], [file("a.rs", "modified")])).get("a.rs")).toBe("A");
  expect(workingChanges(read([file("a.rs", "added")], [file("a.rs", "deleted")])).has("a.rs")).toBe(false);
});

test("a rename is its old path deleted and its new one added", () => {
  const marks = workingChanges(read([file("src/new.rs", "renamed", "src/old.rs")], []));
  expect(marks.get("src/old.rs")).toBe("D");
  expect(marks.get("src/new.rs")).toBe("A");
});
