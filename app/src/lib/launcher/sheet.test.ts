/**
 * The Tab sheet's narrowing (#2426): the typed letters keep their order, and the
 * tightest match comes first.
 */
import { expect, test } from "vitest";

import { narrowActions, sheetActions, type SheetContext, type SheetSubject } from "./sheet";

const JOB = { entityId: "jira:PAY-999", label: "PAY-999" };
const CTX: SheetContext = {
  job: JOB,
  canTime: true,
  apps: [
    { id: "code", name: "VS Code" },
    { id: "idea", name: "IntelliJ" },
  ],
  favourites: new Set(),
};

const entity = (entityKind: string, entityId: string, title = "Title"): SheetSubject => ({
  kind: "entity",
  entityId,
  entityKind,
  title,
  sourceId: entityId.split(":")[0] ?? "",
  path: null,
});

test("the narrowing keeps every typed letter in order, the tightest match first", () => {
  const actions = sheetActions(entity("repo", "gitea:acme/svc"), CTX);
  expect(narrowActions(actions, "").map((a) => a.id)).toEqual(actions.map((a) => a.id));
  // "br" is tight in "Branches", looser in "Open in IntelliJ"'s neighbours or nowhere at all.
  expect(narrowActions(actions, "br")[0]?.id).toBe("branches");
  expect(narrowActions(actions, "cln")[0]?.id).toBe("clone");
  // The tightest span wins over the earliest start: "co" is one letter apart in "Copy", two in "Clone".
  expect(narrowActions(actions, "co").map((a) => a.id).slice(0, 2)).toEqual(["copy", "open-code"]);
  expect(narrowActions(actions, "zzz")).toEqual([]);
  expect(narrowActions(actions, "O I").map((a) => a.id)).toContain("open-idea");
});
