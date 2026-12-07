import { expect, test } from "vitest";

import type { DiffFile, PipeRun } from "../../ipc/entity";
import { pipedDiff } from "./piped";

const RAW: DiffFile = {
  path: "fixtures/webhooks.json.b64",
  old_path: null,
  change: "modified",
  additions: 1,
  deletions: 1,
  hunks: [{ header: "@@ -1 +1 @@", lines: [{ kind: "del", old: 1, new: null, text: "eyJhIjogMX0=" }, { kind: "add", old: null, new: 1, text: "eyJhIjogMn0=" }] }],
  truncated: false,
  threads: [],
};

const done = (text: string): PipeRun => ({ outcome: "done", name: "webhooks.json", output: { kind: "text", text } });

test("both sides' outputs diff line by line, under the file's own path", () => {
  const got = pipedDiff(RAW, done('{\n  "a": 1,\n  "b": 2\n}\n'), done('{\n  "a": 1,\n  "b": 3\n}\n'));
  expect(got.kind).toBe("diff");
  if (got.kind !== "diff") return;
  expect(got.file.path).toBe("fixtures/webhooks.json.b64");
  expect(got.name).toBe("webhooks.json");
  expect(got.file.change).toBe("modified");
  expect(got.file.hunks.flatMap((h) => h.lines.map((l) => `${l.kind} ${l.text}`))).toEqual([
    'context {',
    'context   "a": 1,',
    'del   "b": 2',
    'add   "b": 3',
    "context }",
  ]);
});

test("a failed step on one side names that side, the step and its error", () => {
  const failed: PipeRun = {
    outcome: "failed",
    failure: { index: 0, name: "base64 decode", why: "error", error: "invalid symbol 33", input: { size: 4, head: "!!!!", binary: false } },
  };
  expect(pipedDiff(RAW, failed, done("{}"))).toEqual({ kind: "failed", side: "old", why: "at step 1 (base64 decode): invalid symbol 33" });
});

