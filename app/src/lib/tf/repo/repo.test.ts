/**
 * The repository page's pure half (#838): what an address names, which
 * branches the dropdown offers, which paths the checkout changed, and what the
 * header and the lists say.
 */
import { expect, test } from "vitest";

import type { EntityRow } from "../../ipc/entity";
import { compareHash, knowsRepoTab, lineHash, readAllRows, readRepoRoute, renderedHash, repoOfRow } from "./repo";

const REPO = "gitea:tidewater/payout-service";

test("an address names the repository, its tab and what the tab has selected", () => {
  expect(readRepoRoute([REPO])).toEqual({ repoId: REPO, tab: "files", path: null, line: null, commit: null, branch: null, base: null, pipeline: null });
  expect(readRepoRoute([REPO, "files", "src", "sepa", "retry.rs"])).toMatchObject({ tab: "files", path: "src/sepa/retry.rs" });
  expect(readRepoRoute([REPO, "commits"])).toMatchObject({ tab: "commits", commit: null });
  expect(readRepoRoute([REPO, "commits", `${REPO}@c90d11`])).toMatchObject({ tab: "commits", commit: `${REPO}@c90d11` });
  expect(readRepoRoute([REPO, "compare", "feature", "x"])).toMatchObject({ tab: "compare", branch: "feature/x" });
  expect(readRepoRoute([REPO, "prs"]).tab).toBe("prs");
  expect(readRepoRoute([REPO, "edit", "README.md"])).toMatchObject({ tab: "edit", path: "README.md" });
  // A tab this page has no place for reads as Files rather than a blank page.
  expect(readRepoRoute([REPO, "wiki"]).tab).toBe("files");
  expect(readRepoRoute([]).repoId).toBeNull();
});

test("a link to a line of a file is the Files tab at that line (#2251)", () => {
  // The route hands segments decoded, as `parseHash` does.
  const segments = (hash: string) => hash.split("/").slice(2).map(decodeURIComponent);
  expect(lineHash(REPO, "src/a b.rs", 40_000)).toBe("#/repo/gitea%3Atidewater%2Fpayout-service/line/40000/src/a%20b.rs");
  expect(readRepoRoute(segments(lineHash(REPO, "src/a b.rs", 40_000)))).toEqual({
    repoId: REPO,
    tab: "files",
    path: "src/a b.rs",
    line: 40_000,
    commit: null,
    branch: null,
    base: null,
    pipeline: null,
  });
  expect(readRepoRoute([REPO, "files", "line", "7"])).toMatchObject({ path: "line/7", line: null });
  // No line number, or none worth one, is the file at its top.
  expect(readRepoRoute([REPO, "line", "x", "README.md"])).toMatchObject({ tab: "files", path: "README.md", line: null });
  expect(readRepoRoute([REPO, "line", "0", "README.md"])).toMatchObject({ path: "README.md", line: null });
});

const pr = (id: string, title: string, path: string, state: string, source_id = "gitea"): EntityRow => ({
  entity_id: id,
  kind: "pr",
  source_id,
  title,
  updated_at: null,
  synced_at: "2026-08-22T14:30:00Z",
  path,
  state: { text: state, tone: "info" },
});

test("a branch or commit is under the repository its declared parent names, in its source (#1440)", () => {
  const repos = [
    { ...pr(REPO, "tidewater/payout-service", "tidewater", "open"), kind: "repo" },
    { ...pr("other:tidewater/ledger", "tidewater/ledger", "tidewater", "open", "other"), kind: "repo" },
  ];
  const branch = { source_id: "gitea", path: "tidewater/payout-service" };
  expect(repoOfRow(branch, repos)?.entity_id).toBe(REPO);
  // The same name in another source is another repository.
  expect(repoOfRow({ source_id: "gitea", path: "tidewater/ledger" }, repos)).toBeNull();
  // No declared parent is the miss (ADR-0007), never a guess from the id.
  expect(repoOfRow({ source_id: "gitea", path: null }, repos)).toBeNull();
});

test("the compare address carries the base too, as git's `base...head`, read back whole (#2427)", () => {
  // The route hands segments decoded, as `parseHash` does.
  const segments = (hash: string) => hash.split("/").slice(2).map(decodeURIComponent);
  const hash = compareHash(REPO, "feature/x", "release/2.1");
  expect(hash).toBe("#/repo/gitea%3Atidewater%2Fpayout-service/compare/release%2F2.1...feature%2Fx");
  expect(readRepoRoute(segments(hash))).toMatchObject({ tab: "compare", branch: "feature/x", base: "release/2.1" });
  // Without a base, and the address typed with its slashes bare, the head alone, as before.
  expect(readRepoRoute(segments(compareHash(REPO, "feature/x")))).toMatchObject({ branch: "feature/x", base: null });
  expect(readRepoRoute([REPO, "compare", "release", "2.1...feature", "x"])).toMatchObject({ branch: "feature/x", base: "release/2.1" });
  // A ref name never holds `..` (git-check-ref-format), so a lone dot or two stay in the head.
  expect(readRepoRoute([REPO, "compare", "v1.2"])).toMatchObject({ branch: "v1.2", base: null });
});

test("a generated folder's addresses read back: its landing, a file, a line and a place (ADR-0046)", () => {
  const segments = (hash: string) => hash.split("/").slice(2).map(decodeURIComponent);
  const landing = renderedHash(REPO, "site", "apps/order-flow");
  expect(landing).toBe("#/repo/gitea%3Atidewater%2Fpayout-service/rendered/site/apps%2Forder-flow");
  expect(readRepoRoute(segments(landing))).toEqual({
    repoId: REPO,
    tab: "files",
    path: null,
    line: null,
    commit: null,
    branch: null,
    base: null,
    pipeline: null,
    rendered: { renderer: "site", folder: "apps/order-flow" },
  });
  // The top folder is `.`.
  expect(renderedHash(REPO, "site", "")).toMatch(/\/rendered\/site\/\.$/);
  expect(readRepoRoute(segments(renderedHash(REPO, "site", ""))).rendered).toEqual({ renderer: "site", folder: "" });
  // A file with a space and a `%`, nested: the folder stops where its segment ends.
  const file = renderedHash(REPO, "site", "apps/order-flow", "docs/a b%.md");
  expect(file).toBe("#/repo/gitea%3Atidewater%2Fpayout-service/rendered/site/apps%2Forder-flow/files/docs/a%20b%25.md");
  expect(readRepoRoute(segments(file))).toMatchObject({ tab: "files", path: "docs/a b%.md", rendered: { renderer: "site", folder: "apps/order-flow" } });
  const line = renderedHash(REPO, "site", "a/b", "c.md", { line: 12 });
  expect(readRepoRoute(segments(line))).toMatchObject({ path: "c.md", line: 12, rendered: { folder: "a/b" } });
  const place = renderedHash(REPO, "site", "a", "openapi.yaml", { place: "get /pets/{id}" });
  expect(readRepoRoute(segments(place))).toMatchObject({ path: "openapi.yaml", place: "get /pets/{id}", rendered: { folder: "a" } });
  // `rendered/x` with no folder is the Files landing; a rendering inside a rendering is the generated landing.
  expect(readRepoRoute([REPO, "rendered", "x"])).toMatchObject({ tab: "files", path: null });
  expect(readRepoRoute([REPO, "rendered", "x"]).rendered).toBeUndefined();
  expect(readRepoRoute([REPO, "rendered", "x", "a", "rendered", "y", "b", "files", "c.md"])).toMatchObject({ path: null, rendered: { renderer: "x", folder: "a" } });
  expect(readRepoRoute([REPO, "rendered", "x", "a", "render", "y", "b"])).toMatchObject({ path: null, rendered: { renderer: "x", folder: "a" } });
  expect(readRepoRoute([REPO, "rendered", "x", "a", "commits"])).toMatchObject({ tab: "files", path: null });
  expect(knowsRepoTab([REPO, "rendered", "x", "a"])).toBe(true);
});

// ---- readAllRows (#1825) ----

const filler = (from: number, count: number): EntityRow[] =>
  Array.from({ length: count }, (_, n) => ({ entity_id: `gitea:o/r${from + n}`, kind: "repo", source_id: "gitea", title: `o/r${from + n}` }) as EntityRow);

test("readAllRows reads on with offset until total, so rows past one read are kept (#1825)", async () => {
  const all = filler(0, 2300);
  const offsets: number[] = [];
  const rows = await readAllRows(async (offset) => {
    offsets.push(offset);
    return { rows: all.slice(offset, offset + 1000), total: all.length, tally: null, groups: null };
  });
  expect(rows.length).toBe(2300);
  expect(offsets).toEqual([0, 1000, 2000]);
});
