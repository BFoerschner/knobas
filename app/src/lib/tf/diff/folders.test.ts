import { expect, test } from "vitest";

import type { FolderRenderer } from "../../ipc/app";
import { takenFolder, takenFolders } from "./folders";

const renderer = (id: string, more: Partial<FolderRenderer> = {}): FolderRenderer => ({
  id,
  name: id,
  command: `${id} {path} --out {outdir}`,
  holds: [],
  folders: [],
  output: "folder",
  timeout_secs: 30,
  ...more,
});
const noPick = () => null;

test("the outermost taken folder wins", () => {
  const taken = new Map([
    ["flows", 1],
    ["flows/sepa", 2],
  ]);
  expect(takenFolder("flows/sepa/index.md", taken)).toBe("flows");
  expect(takenFolder("docs/x.md", taken)).toBeNull();
});

test("a renderer holding a file glob takes the folders its marks name, on either side", () => {
  const lc = renderer("lc", { holds: ["*.lcproj"] });
  const marks = new Map([["lc", new Set(["flows/sepa"])]]);
  const taken = takenFolders(["flows/sepa/index.md", "flows/other/x.md"], [lc], marks, noPick);
  expect([...taken.keys()]).toEqual(["flows/sepa"]);
});

