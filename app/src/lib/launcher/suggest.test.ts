/**
 * Which token of the box is being typed, and how picking a value rewrites it
 * (#601). The lists themselves, and what the launcher draws from them, are
 * pinned in `Launcher.test.svelte.ts`.
 */
import { expect, test } from "vitest";

import { activeToken, suggest } from "./suggest";

const LISTS = {
  kinds: [{ kind: "repo", label: "Repository" }],
  sources: [{ id: "jira-eu", display_name: "Jira EU" }],
  parents: [{ name: "Runbooks Overview", kind: "page" }],
  fields: [
    { key: "status", value: "In Review", detail: "" },
    { key: "status", value: "Done", detail: "" },
    { key: "project", value: "PAY", detail: "Payments" },
    { key: "assignee", value: "@me", detail: "you" },
  ],
};

test("only the last token is being typed, and a quoted run with a space in it is one token", () => {
  expect(activeToken("kind:repo sepa")).toBeNull();
  expect(activeToken("kind:repo ")).toBeNull();
  expect(activeToken(":repo")).toBeNull();
  const quoted = activeToken('sepa under:"Runbooks Ov')!;
  expect(quoted).toMatchObject({
    key: "under",
    start: 5,
    partial: "Runbooks Ov",
  });
  expect(suggest(quoted, LISTS).map((s) => s.value)).toEqual(["Runbooks Overview"]);
});

test("a value typed out in full closes the list, even when a longer value contains it", () => {
  const lists = {
    ...LISTS,
    parents: [
      { name: "vm-1", kind: "asset" },
      { name: "vm-10", kind: "asset" },
    ],
  };
  expect(suggest(activeToken("under:vm-")!, lists).map((s) => s.value)).toEqual([
    "vm-1",
    "vm-10",
  ]);
  expect(suggest(activeToken("under:VM-1")!, lists)).toEqual([]);
});
