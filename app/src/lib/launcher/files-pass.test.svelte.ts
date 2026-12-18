/** How far the files pass is, over every source (#3004). */
import { expect, test } from "vitest";

import { createFilesPass } from "./files-pass.svelte";

test("the pass goes while a repository is owed, summed over the sources, from when the first was", () => {
  let at = 10;
  const pass = createFilesPass(() => at);
  expect(pass.going()).toBeNull();

  pass.heard({ source_id: "gitea", done: 12, owed: 30 });
  at = 500;
  pass.heard({ source_id: "github", done: 3, owed: 5 });
  expect(pass.going()).toEqual({ done: 15, total: 50, since: 10 });

  pass.heard({ source_id: "gitea", done: 42, owed: 0 });
  expect(pass.going()).toEqual({ done: 45, total: 50, since: 10 });
  pass.heard({ source_id: "github", done: 8, owed: 0 });
  expect(pass.going()).toBeNull();

  // The next stretch is a wait of its own.
  at = 900;
  pass.heard({ source_id: "gitea", done: 41, owed: 1 });
  expect(pass.going()).toEqual({ done: 49, total: 50, since: 900 });
});

test("a source removed or switched off owes nothing any more", () => {
  const pass = createFilesPass(() => 0);
  pass.heard({ source_id: "gitea", done: 12, owed: 30 });
  pass.keep(["jira"]);
  expect(pass.going()).toBeNull();
});

test("a source whose pass says nothing over two run ends owes nothing any more", () => {
  const pass = createFilesPass(() => 0);
  pass.heard({ source_id: "gitea", done: 12, owed: 1 });
  // The run this word came after, or one whose pass is still on its way.
  pass.ended("gitea");
  expect(pass.going()).not.toBeNull();
  pass.heard({ source_id: "gitea", done: 12, owed: 1 });
  pass.ended("gitea");
  pass.ended("jira");
  expect(pass.going()).not.toBeNull();
  pass.ended("gitea");
  expect(pass.going()).toBeNull();
});

test("an answer over named sources counts theirs alone", () => {
  const pass = createFilesPass(() => 0);
  pass.heard({ source_id: "gitea", done: 12, owed: 30 });
  expect(pass.going(["gitea"])).toEqual({ done: 12, total: 42, since: 0 });
  expect(pass.going(["jira"])).toBeNull();
});
