/**
 * What a file list knows of one file among the others: the one it follows (#2848), which *Compare with before* and
 * *written again* read, and its place among the files at its path, which *Download* names it by (spec #2838, its comment
 * of 2026-12-10 10:56Z, #2891). The list as drawn is `shell/dev/adapter-messages.test.svelte.ts`'s.
 */
import { expect, test } from "vitest";

import type { FileListEntry } from "../../ipc/entity";
import { followed, placeAtPath } from "./TfFileList.svelte";

const entry = (key: string, path: string, follows?: string): FileListEntry => ({ file: { key, path, ...(follows === undefined ? {} : { follows }) } });
const file = (files: FileListEntry[], key: string) => files.find((one) => one.file.key === key)!.file;

test("a file's place is counted among the files at its path, whatever any of them follows", () => {
  const files = [
    entry("a", "Shipping/orderXml"),
    entry("b", "Shipping/statusIn"),
    entry("c", "Shipping/orderXml"),
    // It follows one at another path, and is the first at its own.
    entry("d", "Shipping/desadvIn", "b"),
    entry("e", "Billing/orderXml"),
    entry("f", "Shipping/orderXml", "c"),
  ];
  expect(files.map((one) => placeAtPath(files, one.file))).toEqual([1, 1, 2, 1, 1, 3]);
});

test("a file follows the one its list holds at the key it names, and none where the list holds none", () => {
  const files = [entry("m1", "Shipping/statusIn"), entry("m5", "Shipping/statusIn", "m1"), entry("m7", "Shipping/statusIn", "m6")];
  expect(files.map((one) => followed(files, file(files, one.file.key))?.key ?? null)).toEqual([null, "m1", null]);
});
