/**
 * A branch's or a commit's address (#1440): `#/branch/<id>` and
 * `#/commit/<id>` send the reader to the repository the entity's declared
 * parent names. The bridge is injected; what `get_entity` and
 * `list_entities` answer is `crates/knobas-app/tests/it/entity.rs`'s.
 */
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { EntityDetail, EntityFilter, EntityRow } from "../../ipc/entity";
import TfCodeRow, { type CodeRowPorts } from "./TfCodeRow.svelte";

const REPO_ID = "gitea:tidewater/payout-service";
const BRANCH_ID = `${REPO_ID}@refs/heads/feat/PAY-231-idempotent-retry`;
const COMMIT_ID = "gitea:9f2c1ab";

function row(entity_id: string, kind: string, title: string, path: string | null, source_id = "gitea"): EntityRow {
  return { entity_id, kind, source_id, title, updated_at: null, synced_at: "2026-08-22T14:30:00Z", path, state: null };
}

const REPOS = [
  row("gitea:tidewater/ledger", "repo", "tidewater/ledger", "tidewater"),
  row(REPO_ID, "repo", "tidewater/payout-service", "tidewater"),
];

function detail(of: EntityRow): EntityDetail {
  return { row: of } as EntityDetail;
}

function ports(entity: EntityRow | Error | { code: string; message: string }, repos = REPOS) {
  const replace = vi.fn<(hash: string) => void>();
  const listEntities = vi.fn(async (filter: EntityFilter) => {
    const rows = repos.filter((r) => filter.sources?.includes(r.source_id) && filter.kinds?.includes(r.kind));
    return { rows, total: rows.length };
  });
  const answer: CodeRowPorts = {
    getEntity: async () => {
      if ("entity_id" in entity) return detail(entity);
      throw entity;
    },
    listEntities: listEntities as unknown as CodeRowPorts["listEntities"],
    replace,
  };
  return { answer, replace, listEntities };
}

let target: HTMLDivElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
});
afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

async function settle() {
  for (let round = 0; round < 6; round++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

function open(head: "branch" | "commit", id: string, with_: CodeRowPorts, ready = true) {
  view = mount(TfCodeRow, { target, props: { head, id, ready, ports: with_ } });
}

test("a branch lands on its repository's Branches tab, in place of its own address (R-8.1)", async () => {
  const { answer, replace } = ports(row(BRANCH_ID, "branch", "feat/PAY-231-idempotent-retry", "tidewater/payout-service"));
  open("branch", BRANCH_ID, answer);
  await settle();
  expect(replace).toHaveBeenCalledExactlyOnceWith("#/repo/gitea%3Atidewater%2Fpayout-service/branches");
});

test("an id the mirror does not hold says so, as every other entity page does", async () => {
  const { answer, replace } = ports({ code: "not_found", message: "gone" });
  open("branch", "gitea:nope", answer);
  await settle();
  expect(replace).not.toHaveBeenCalled();
  expect(target.textContent).toContain("knobas does not hold this.");
});

test("a failed read says so, with the address's id", async () => {
  const { answer, replace } = ports({ code: "internal", message: "database is down" });
  open("commit", COMMIT_ID, answer);
  await settle();
  expect(replace).not.toHaveBeenCalled();
  expect(target.textContent).toContain("This could not be read: database is down");
});
