/**
 * A file list's chain of `follows` (#2848, ruling S5, #2869): the file a row follows, and its place in the chain, which
 * *Download* names a version written again by. The list as drawn is `shell/dev/adapter-messages.test.svelte.ts`'s.
 */
import { describe, expect, test } from "vitest";

import type { FileListEntry } from "../../ipc/entity";
import { followed, versionIn } from "./TfFileList.svelte";

const entry = (key: string, follows?: string): FileListEntry => ({
  file: { key, path: "Shipping/statusIn.json.gz", ...(follows === undefined ? {} : { follows }) },
});
const file = (files: FileListEntry[], key: string) => files.find((one) => one.file.key === key)!.file;

describe("a file's place in its chain of follows", () => {
  test("the first version is 1, the second 2, the third 3", () => {
    const files = [entry("m1"), entry("m2"), entry("m5", "m1"), entry("m7", "m5")];
    expect(["m1", "m2", "m5", "m7"].map((key) => versionIn(files, file(files, key)))).toEqual([1, 1, 2, 3]);
    expect(followed(files, file(files, "m7"))?.key).toBe("m5");
    expect(followed(files, file(files, "m1"))).toBeNull();
  });

  test("a chain ends at a file the list does not hold", () => {
    const files = [entry("m5", "m1")];
    expect(followed(files, file(files, "m5"))).toBeNull();
    expect(versionIn(files, file(files, "m5"))).toBe(1);
  });

  test("a chain that loops counts each file once", () => {
    const itself = [entry("m5", "m5")];
    expect(versionIn(itself, file(itself, "m5"))).toBe(1);
    const pair = [entry("a", "b"), entry("b", "a")];
    expect(versionIn(pair, file(pair, "a"))).toBe(2);
    const tail = [entry("m1", "m7"), entry("m5", "m1"), entry("m7", "m5"), entry("m9", "m7")];
    expect(versionIn(tail, file(tail, "m9"))).toBe(4);
  });
});
