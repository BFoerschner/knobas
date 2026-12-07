/** After a visit (ADR-0050, decisions §15). */
import { expect, test } from "vitest";

import { createVisits } from "./visits";

function world(names: Record<string, string>, failing: string[] = []) {
  const refreshed: string[] = [];
  const asked: string[] = [];
  const visits = createVisits({
    resolve: (url) => {
      asked.push(url);
      const id = names[url];
      return Promise.resolve(id === undefined ? null : { entity_id: id, kind: "ticket" });
    },
    refresh: (id) => {
      refreshed.push(id);
      return failing.includes(id) ? Promise.reject(new Error("no")) : Promise.resolve();
    },
  });
  return { visits, refreshed, asked };
}

test("three addresses of which two resolve: leaving refreshes those two, in the order visited", async () => {
  const w = world({ "https://jira.example/1": "jira:A-1", "https://jira.example/3": "jira:A-3" });
  await w.visits.see("jira", "https://jira.example/1");
  await w.visits.see("jira", "https://jira.example/2");
  await w.visits.see("jira", "https://jira.example/3");
  await w.visits.leave("jira");
  expect(w.refreshed).toEqual(["jira:A-1", "jira:A-3"]);
  await w.visits.leave("jira");
  expect(w.refreshed).toHaveLength(2);
});

test("a refresh that rejects does not stop the next", async () => {
  const w = world({ "https://jira.example/1": "jira:A-1", "https://jira.example/2": "jira:A-2" }, ["jira:A-1"]);
  await w.visits.see("jira", "https://jira.example/1");
  await w.visits.see("jira", "https://jira.example/2");
  await w.visits.leave("jira");
  expect(w.refreshed).toEqual(["jira:A-1", "jira:A-2"]);
});
