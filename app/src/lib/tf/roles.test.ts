/**
 * What the shell still knows of the source list's role claims (ADR-0029 as
 * amended on 2026-10-19, #1300): which source answers an optional read of a
 * role, and nothing a page could drop a row by.
 */
import { expect, test } from "vitest";

import { createSourceRoles } from "./roles.svelte";

test("a source fills a role by its claims and misses; not knowing is no (PR #2479)", () => {
  const roles = createSourceRoles();
  expect(roles.filledBy("wiki", "wiki")).toBe(false);
  const miss = { role: "ci", kind: "build", field: "x", path: "x" };
  roles.take([
    { id: "wiki", display_name: "wiki", roles: [{ role: "wiki", reads: [] }], role_misses: [], enabled: true },
    { id: "ci", display_name: "ci", roles: [{ role: "ci", reads: [] }], role_misses: [miss], enabled: true },
  ]);
  expect(roles.filledBy("wiki", "wiki")).toBe(true);
  expect(roles.filledBy("ticket-system", "wiki")).toBe(false);
  expect(roles.knows("wiki")).toBe(true);
  expect(roles.knows("gone")).toBe(false);
  expect(roles.filledBy("ci", "ci")).toBe(false);
  expect(roles.filledBy("wiki", "gone")).toBe(false);
});

test("an optional read is answered only by a listed source whose claim names it (#1208)", () => {
  const roles = createSourceRoles();
  expect(roles.answers("ticket-system", "jira", "translate_query")).toBe(false);
  roles.take([
    { id: "jira", display_name: "jira", roles: [{ role: "ticket-system", reads: ["reachable_transitions", "translate_query"] }], role_misses: [] },
    { id: "gitea", display_name: "gitea", roles: [{ role: "ticket-system", reads: ["reachable_transitions"] }], role_misses: [] },
    {
      id: "missed",
      display_name: "missed",
      roles: [{ role: "ticket-system", reads: ["translate_query"] }],
      role_misses: [{ role: "ticket-system", kind: "ticket", field: "status", path: "fields.status.name" }],
    },
  ]);
  expect(roles.answers("ticket-system", "jira", "translate_query")).toBe(true);
  expect(roles.answers("ci", "jira", "translate_query")).toBe(false);
  expect(roles.answers("ticket-system", "gitea", "translate_query")).toBe(false);
  expect(roles.answers("ticket-system", "missed", "translate_query")).toBe(false);
  expect(roles.answers("ticket-system", "unlisted", "translate_query")).toBe(false);

  roles.forget();
  expect(roles.answers("ticket-system", "jira", "translate_query")).toBe(false);
});
