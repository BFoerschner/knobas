/**
 * *Apply a link set…* and *Save as a link set…* (#869, R-7.8, R-7.9), pure:
 * the drafts they save, what the save dialog offers, and their words.
 */
import { describe, expect, test } from "vitest";

import type { LinkEnd } from "../../ipc/entity";
import { epicAbove, offered } from "./apply";

const end = (entity_id: string, kind: string, title: string): LinkEnd => ({ entity_id, kind, title, deleted_at: null });

describe("what Save as a link set offers", () => {
  test("the ticket's repos, pipelines, pages, monitors and assets; a PR, branch or commit offers its repository", () => {
    expect(
      offered([
        end("gitea:tidewater/payout-service#142", "pr", "Idempotent retry window"),
        end("gitea:tidewater/ledger@refs/heads/feat/x", "branch", "feat/x"),
        end("gitea:tidewater/payout-service@abc123", "commit", "Fix retry"),
        end("teamcity:Payout_Build", "build_config", "Payout_Build"),
        end("teamcity:run:77", "build", "#77"),
        end("confluence:ENG-SEPA", "page", "SEPA design"),
        end("asset:db", "asset", "db"),
        end("kuma:5", "monitor", "payout health"),
        end("jira:PAY-228", "ticket", "Another ticket"),
      ], ["build_config"]),
    ).toEqual([
      { kind: "repo", entity_id: "gitea:tidewater/payout-service", title: "tidewater/payout-service" },
      { kind: "repo", entity_id: "gitea:tidewater/ledger", title: "tidewater/ledger" },
      { kind: "pipeline", entity_id: "teamcity:Payout_Build", title: "Payout_Build" },
      { kind: "page", entity_id: "confluence:ENG-SEPA", title: "SEPA design" },
      { kind: "monitor", entity_id: "kuma:5", title: "payout health" },
      { kind: "asset", entity_id: "asset:db", title: "db" },
    ]);
  });
});

describe("where a saved set applies", () => {
  /** A stand-in `get_entity` over `key → path line`, recording what it read. */
  function chain(paths: Record<string, string | null>, read: string[] = []) {
    return (id: string) => {
      read.push(id);
      const key = id.slice(id.indexOf(":") + 1);
      if (!(key in paths)) return Promise.reject({ code: "not_found", message: "", source_id: null });
      return Promise.resolve({ row: { entity_id: id, source_id: "jira", title: `${key} title`, path: paths[key] ?? null } });
    };
  }

  test("an unreadable ancestor or a loop stops the walk where it is", async () => {
    expect(await epicAbove({ entity_id: "jira:PAY-232", source_id: "jira", path: "PAY-231" }, chain({}))).toEqual({
      entity_id: "jira:PAY-231",
      title: null,
    });
    const loop = chain({ "PAY-1": "PAY-2", "PAY-2": "PAY-1" });
    expect(await epicAbove({ entity_id: "jira:PAY-3", source_id: "jira", path: "PAY-1" }, loop)).toEqual({
      entity_id: "jira:PAY-2",
      title: "PAY-2 title",
    });
  });
});
