import { expect, test } from "vitest";

import type { Held, PwRow } from "../../ipc/passwords";
import { expiry, model, panels, scopedEntries } from "./model";

const offers = { one_time_codes: true, expiry: true, usage_comments: true, audit_log: true, history: null, attachments: false, access_requests: false, marks_protected_fields: false, writes: [], otp_formats: [] };

function source(id: string, name: string) {
  return { id, name, account: "mara", by_hand: true, synced_at: null, down_at: null, never_synced: false, offers, skipped_root: null, adapter_name: "Pleasant", web: { entry: false, folder: false } };
}

function row(id: string, folder: string | null, title: string, user: string | null = null, src = 0): PwRow {
  return [id, src, folder, title, user, null, null, 0, null, []];
}

/** Payments ▸ Prod ▸ Databases (comment-required at Prod), Platform; eight entries in Databases. */
function held(): Held {
  return {
    sources: [source("pw", "Team passwords")],
    folders: [
      { id: "pw:pay", source: 0, parent: null, name: "Payments", comment_read: false, can_add: true },
      { id: "pw:prod", source: 0, parent: "pw:pay", name: "Prod", comment_read: true, can_add: true },
      { id: "pw:db", source: 0, parent: "pw:prod", name: "Databases", comment_read: false, can_add: true },
      { id: "pw:plat", source: 0, parent: null, name: "Platform", comment_read: false, can_add: true },
    ],
    entries: [
      row("pw:root1", null, "loose entry"),
      row("pw:p1", "pw:pay", "payments admin", "pay_admin"),
      ...Array.from({ length: 8 }, (_, i) => row(`pw:d${i}`, "pw:db", `db user ${8 - i}`, `user_${i}`)),
      row("pw:pl1", "pw:plat", "Grafana", "grafana"),
    ],
    recent: ["pw:pl1", "pw:gone"],
  };
}

test("the filter needs every word somewhere in title, username, address or path, any case", () => {
  const m = model(held());
  expect(panels(m, m.root, "DB prod")[0]!.rows).toHaveLength(8);
  expect(panels(m, m.root, "grafana platform")[0]!.rows.map((e) => e.id)).toEqual(["pw:pl1"]);
  expect(panels(m, m.root, "user_3")[0]!.rows.map((e) => e.id)).toEqual(["pw:d3"]);
  expect(panels(m, m.root, "nothing here")[0]!.rows).toEqual([]);
});

test("the app's ranking is held to the folder's scope and keeps its order, best first (#2535)", () => {
  const scoped = held();
  scoped.entries.push(["pw:shared", 0, "pw:plat", "shared admin", null, null, null, 0, null, ["pw:db"]]);
  const m = model(scoped);
  const e = (id: string) => m.entries.get(id)!;
  // As the app ranked every entry: the ranking's order, whatever the titles' order.
  const ranked = [e("pw:pl1"), e("pw:shared"), e("pw:p1"), e("pw:d3")];
  expect(panels(m, m.root, "x", ranked)[0]!.rows.map((r) => r.id)).toEqual(["pw:pl1", "pw:shared", "pw:p1", "pw:d3"]);
  // Payments holds its own entry and, through Prod ▸ Databases, the one also listed there and the database's own.
  expect(panels(m, m.nodes.get("pw:pay")!, "x", ranked)[0]!.rows.map((r) => r.id)).toEqual(["pw:shared", "pw:p1", "pw:d3"]);
  expect(panels(m, m.nodes.get("pw:plat")!, "x", ranked)[0]!.rows.map((r) => r.id)).toEqual(["pw:pl1", "pw:shared"]);
  expect(panels(m, m.nodes.get("pw:plat")!, "x", ranked)[0]!.count).toBe(2);
  // What the app holds at a folder: the entries of its scope, by title; every entry at All entries.
  expect(scopedEntries(m, m.nodes.get("pw:plat")!).map((r) => r.id)).toEqual(["pw:pl1", "pw:shared"]);
  expect(scopedEntries(m, m.root)).toHaveLength(m.entries.size);
});

test("with two sources a source's top scopes the filter to that source, entries outside its folders included (#2531)", () => {
  const two = held();
  two.sources.push(source("org", "Tidewater org"));
  two.folders.push({ id: "org:f", source: 1, parent: null, name: "Shared", comment_read: false, can_add: false });
  two.entries.push(row("org:e", "org:f", "shared admin", null, 1), row("org:loose", null, "loose admin", null, 1));
  const m = model(two);
  expect(panels(m, m.root, "admin")[0]!.rows.map((e) => e.id).sort()).toEqual(["org:e", "org:loose", "pw:p1"]);
});

test("an expiry turns warn within two weeks and err within three days", () => {
  const now = new Date(2026, 10, 22);
  expect(expiry("2026-11-25", now)).toMatchObject({ days: 3, tone: "err", text: "Expires in 3 days" });
  expect(expiry("2026-12-01", now)).toMatchObject({ tone: "warn" });
  expect(expiry("2027-03-01", now)).toMatchObject({ tone: "" });
  expect(expiry("2026-11-21", now)).toMatchObject({ text: "Expired" });
  expect(expiry(null, now)).toBeNull();
});
