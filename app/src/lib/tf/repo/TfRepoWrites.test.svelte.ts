/**
 * The repository page's writes (#839, #840, #845), mounted over stand-in
 * reads and a recording `submit_write`: the Branches tab and its *New
 * branch…* and *Delete…* dialogs, the compare page and its *Create pull
 * request*, and a file's edit with its commit dialog. What the source's views
 * hold is `knobas-source-gitea`'s (its view tests and `gitea-live`); here it is
 * a stand-in shaped like it. What reaches the queue is asserted as the payload
 * `submit_write` was handed, which is the whole of what the shell decides.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

// The repository's writes are followed by the shell's follower; a test that says what the queue heard puts its own in.
const followed = vi.hoisted(() => ({ follower: null as import("../../shell/follow-write").WriteFollower | null }));
vi.mock("../../shell/follow-write", async (importOriginal) => {
  const real = await importOriginal<typeof import("../../shell/follow-write")>();
  return { ...real, writeFollower: () => followed.follower ?? real.writeFollower() };
});

import type { EntityDetail, EntityRow, SourceView, ViewAction, ViewBlock, ViewRow } from "../../ipc/entity";
import type { QueuedWrite, WriteOpPayload } from "../../ipc/sources";
import { health } from "../../shell/health.svelte";
import { toasts } from "../../shell/toasts.svelte";
import { echoEvents, echoFollower } from "../echo-events.fixture";
import { echoesOn, forgetEchoes } from "../queued.svelte";
import { DELETED } from "./repo";
import TfRepo, { type RepoPorts } from "./TfRepo.svelte";

const NOW = new Date(2026, 7, 22, 14, 32);
const REPO = "gitea:tidewater/payout-service";
const at = (name: string) => `${REPO}@refs/heads/${name}`;
const MAIN = at("main");
const FEATURE = at("feature/PAY-231-sepa-retry");
const SPIKE = at("spike/sepa-instant");
const CHORE = at("chore/bump-tokio");
const LOCKED = at("release/1.9");
const C1 = `${REPO}@c90d11e4a7b2`;

function row(entity_id: string, kind: string, title: string, extra: Partial<EntityRow> = {}): EntityRow {
  return {
    entity_id,
    kind,
    source_id: "gitea",
    title,
    updated_at: "2026-08-22T10:30:00Z",
    synced_at: "2026-08-22T14:30:00Z",
    path: null,
    state: null,
    ...extra,
  };
}

const vrow = (entity_id: string | null, title: string, chip: string | null = null, meta: string | null = null): ViewRow => ({
  entity_id,
  title,
  meta,
  tone: null,
  chip,
  url: null,
});

const one = (id: string, blocks: ViewBlock[], count: number | null = null): SourceView => ({
  sections: [{ id, title: id, count, deferred: false, blocks }],
  actions: [],
});

const action = (write_op: string, disabled: string | null = null): ViewAction =>
  ({ write_op, label: write_op, fields: [], confirm: null, primary: false, danger: false, disabled, with_settings: false, values: {}, entity: null }) as unknown as ViewAction;

/** A branch's whole view, as `view/branch.rs` draws it. */
function branchView(o: { ahead: number; behind: number; pr?: string; actions: ViewAction[] }): SourceView {
  return {
    sections: [
      {
        id: "overview",
        title: "Overview",
        count: null,
        deferred: false,
        blocks: [
          ...(o.pr
            ? [{ type: "entities" as const, title: "Pull request", rows: [{ ...vrow(o.pr, "SEPA retry", "open", "#142"), tone: "info" as const }] }]
            : []),
          {
            type: "facts",
            facts: [
              { label: "Base", value: "main", tone: null },
              { label: "Ahead", value: String(o.ahead), tone: null },
              { label: "Behind", value: String(o.behind), tone: null },
            ],
          },
        ],
      },
      {
        id: "commits",
        title: "Commits",
        count: 1,
        deferred: false,
        blocks: [{ type: "entities", title: null, rows: [vrow(C1, "PAY-231: jitter in backoff", "c90d11e4a7", "mara · 3 hours ago")] }],
      },
      { id: "diff", title: "Diff", count: 1, deferred: true, blocks: [] },
    ],
    actions: o.actions,
  };
}

/** A commit's whole view carries *New branch…* from it (#707), its whole sha the value. */
const NEW_BRANCH = {
  write_op: "create_branch",
  label: "New branch…",
  fields: [
    { name: "name", label: "Name", kind: { type: "text", suggestions: [] }, value: null, required: true, placeholder: null },
    { name: "from_ref", label: "From", kind: { type: "choice", options: [{ value: "c90d11e4a7b2", label: "c90d11e4a7" }] }, value: null, required: true, placeholder: null },
  ],
  confirm: null,
  primary: false,
  danger: false,
  disabled: null,
  with_settings: false,
  values: {},
  entity: REPO,
} as unknown as ViewAction;

const BRANCH_VIEWS: Record<string, SourceView> = {
  [FEATURE]: branchView({ ahead: 3, behind: 0, pr: `${REPO}#142`, actions: [action("create_branch"), action("delete_branch")] }),
  [SPIKE]: branchView({ ahead: 2, behind: 9, actions: [action("create_pull_request"), action("create_branch"), action("delete_branch")] }),
  [CHORE]: branchView({ ahead: 0, behind: 6, actions: [action("create_pull_request", "No commits ahead of main"), action("create_branch"), action("delete_branch")] }),
  [LOCKED]: branchView({
    ahead: 1,
    behind: 0,
    actions: [action("create_pull_request"), action("create_branch"), action("delete_branch", "Protected branch: lift its protection on Gitea to delete it")],
  }),
};

const DIFF: ViewBlock = {
  type: "diff",
  truncated: false,
  commentable: null,
  gone: [],
  files: [
    {
      path: "src/retry.rs",
      old_path: null,
      change: "modified",
      additions: 1,
      deletions: 1,
      truncated: false,
      threads: [],
      hunks: [{ header: "@@", lines: [{ kind: "del", old: 1, new: null, text: "3" }, { kind: "add", old: null, new: 1, text: "5" }] }],
    },
  ],
};

/** The change against a base other than main (#2271). */
const ELSEWHERE: ViewBlock = DIFF.type === "diff" ? { ...DIFF, files: [{ ...DIFF.files[0]!, path: "CHANGELOG.md" }] } : DIFF;

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
let writes: WriteOpPayload[];
/** Each write's `linkTo` (#984), `null` where none was asked for. */
let links: (string | null)[];
let reads: [string, string | null][];

beforeEach(() => {
  forgetEchoes();
  toasts.items = [];
  writes = [];
  links = [];
  reads = [];
  location.hash = "";
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  followed.follower = null;
  health.replace([]);
  if (view) unmount(view);
  view = null;
  target.remove();
  document.querySelectorAll(".tf-modal").forEach((node) => node.remove());
});

function ports(over: Partial<RepoPorts> = {}): RepoPorts {
  return {
    getEntity: async (id) => {
      if (id === REPO)
        return {
          row: row(REPO, "repo", "tidewater/payout-service"),
          source: { id: "gitea", display_name: "Gitea", enabled: true },
          author: null,
        } as unknown as EntityDetail;
      if (id === "gitea:PAY-231")
        return {
          row: row(id, "ticket", "Retry failed SEPA payouts"),
          // The search text is not the description (#2308): the proposal takes
          // the description, as Markdown.
          body_text: "Retry failed SEPA payouts\n\nThe nightly batch leaves *14* payouts unsettled.\n\nOn it.",
          description: "The nightly batch leaves *14* payouts unsettled.",
          markup: "jira_wiki",
        } as unknown as EntityDetail;
      if (id === C1) return { row: row(C1, "commit", "PAY-231: jitter in backoff"), author: "mara" } as unknown as EntityDetail;
      throw { code: "not_found", message: `${id} is not in the mirror` };
    },
    listEntities: async () => ({ rows: [], total: 0, tally: null, groups: null }),
    entityView: async (id, section) => {
      reads.push([id, section]);
      if (id === REPO && section === "branches")
        return one("branches", [
          {
            type: "entities",
            title: null,
            rows: [
              { ...vrow(MAIN, "main", "default", "5d77e1a2c3 · 1 day ago"), tone: "muted" },
              vrow(FEATURE, "feature/PAY-231-sepa-retry", null, "c90d11e4a7 · 3 hours ago"),
              vrow(SPIKE, "spike/sepa-instant", null, "9a1b2c3d4e · 9 days ago"),
              vrow(CHORE, "chore/bump-tokio", null, "77aa00bb11 · 5 days ago"),
              vrow(LOCKED, "release/1.9", null, "1111111111 · 20 days ago"),
              { ...vrow(null, "The first 5 branches; there may be more on Gitea."), tone: "muted" },
            ],
          },
        ]);
      if (section === null && BRANCH_VIEWS[id]) return BRANCH_VIEWS[id]!;
      if (section === "diff" && BRANCH_VIEWS[id]) return one("diff", [DIFF], 1);
      // Any base against any head (#2271): main's diff, and another file against any other base.
      if (id === REPO && section?.startsWith("compare:"))
        return one(section, [section.startsWith("compare:main...") ? DIFF : ELSEWHERE], 1);
      if (section === "files") return one("files", [{ type: "tree", trail: [], entries: [{ name: "README.md", kind: "file", size: 9, section: "file:README.md" }], truncated: false, url: null }]);
      if (section === "file:README.md")
        return one("file:README.md", [
          { type: "file", trail: [], path: "README.md", text: "# payout\nold line\n", language: null, size: 18, truncated: false, binary: false, url: null, sha: "blob-1", commit: null },
        ]);
      if (section === "commits") return one("commits", [{ type: "entities", title: null, rows: [] }]);
      if (id === C1 && section === null) return { ...one("diff", [DIFF], 1), actions: [NEW_BRANCH] };
      throw { code: "invalid", message: `no section ${section} of ${id}` };
    },
    entityCheckout: async () => ({
      repo_entity_id: REPO,
      repo_url: null,
      path: "/Users/mara/src/payout-service",
      found_by: "scan",
      clones_root: null,
      clone_command: null,
      tree: { status: "read", branch: "feature/PAY-231-sepa-retry", head: null, upstream: null, ahead: 0, behind: 0, changed: 0, untracked: 0, conflicted: 0 },
    }),
    entityCheckoutDiff: async () => {
      throw { code: "not_found", message: "clean" };
    },
    setCheckoutOverride: async () => {
      throw { code: "invalid", message: "no override in this suite" };
    },
    listContexts: async () => [],
    listSources: async () => [{ id: "gitea" }] as never,
    jobReach: async () => [],
    submitWrite: async (payload, linkTo) => {
      writes.push(payload);
      links.push(linkTo ?? null);
      return { id: writes.length } as unknown as QueuedWrite;
    },
    // Each branch tip's author (#986); release/1.9's is not declared.
    codeFacts: async (ids) =>
      (
        [
          [MAIN, "jonas"],
          [FEATURE, "mara"],
          [SPIKE, "mara"],
          [CHORE, "jonas"],
        ] as const
      )
        .filter(([id]) => ids.includes(id))
        .map(([entity_id, author]) => ({ entity_id, author, mine: author === "mara", language: null, teams: [] })),
    ...over,
  };
}

async function draw(rest: string[], job: string | null = null, stand: RepoPorts = ports()) {
  view = mount(TfRepo, { target, props: { ready: true, rest, job, ports: stand, now: NOW } });
  await settle();
}

async function settle() {
  for (let round = 0; round < 5; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const button = (label: string, root: ParentNode = document) =>
  [...root.querySelectorAll<HTMLButtonElement>("button, a")].find((b) => text(b) === label) as HTMLButtonElement | undefined;
const dialog = () => document.querySelector(".tf-dialog");
const rowOf = (name: string) =>
  [...target.querySelectorAll(".tf-rbranches tbody tr")].find((tr) => text(tr.querySelector("td")).startsWith(name))!;

function type(el: HTMLInputElement | HTMLTextAreaElement, value: string) {
  el.value = value;
  el.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

// ---------------------------------------------------------------- Branches (#839)

test("New branch… is prefilled from the job, offers every branch to start from, and queues CreateBranch in the repository", async () => {
  await draw([REPO, "branches"], "PAY-231");
  button("New branch…", target)!.click();
  flushSync();
  expect(text(dialog()!.querySelector("h2"))).toBe("New branch in tidewater/payout-service");
  const name = dialog()!.querySelector<HTMLInputElement>("input[type=text]")!;
  expect(name.value).toBe("feature/PAY-231-");
  const from = dialog()!.querySelector<HTMLSelectElement>("select")!;
  expect([...from.options].map((o) => o.value)).toEqual([
    "main",
    "feature/PAY-231-sepa-retry",
    "spike/sepa-instant",
    "chore/bump-tokio",
    "release/1.9",
  ]);
  type(name, "feature/PAY-231-backoff");
  button("Create branch", dialog()!)!.click();
  await settle();
  expect(writes).toEqual([{ CreateBranch: { entity: REPO, name: "feature/PAY-231-backoff", from_ref: "main" } }]);
  // Drawn queued at once, until the listing holds it.
  expect(text(rowOf("feature/PAY-231-backoff"))).toContain("Queued");
  expect(toasts.items.at(-1)!.text).toBe("Queued: create branch feature/PAY-231-backoff in tidewater/payout-service.");
});

// ---------------------------------------------------------------- Edit (#845)

const editor = () => target.querySelector<HTMLTextAreaElement>(".tf-editor textarea")!;

test("the commit dialog shows the diff and a message with the job key, and queues CommitFile onto the branch against the blob read", async () => {
  await draw([REPO, "edit", "README.md"], "PAY-231");
  type(editor(), "# payout\nnew line\n");
  button("Commit change…", target)!.click();
  flushSync();
  expect(text(dialog()!.querySelector("h2"))).toBe("Commit README.md");
  expect([...dialog()!.querySelectorAll(".tf-diff .tf-ln")].map(text)).toEqual(["11 # payout", "2− old line", "2+ new line", "33"]);
  const message = dialog()!.querySelector<HTMLInputElement>("#tf-cf-msg")!;
  expect(message.value).toBe("PAY-231: update README.md");
  const radios = [...dialog()!.querySelectorAll<HTMLInputElement>("input[type=radio]")];
  expect(radios.map((r) => [text(r.closest("label")), r.checked])).toEqual([
    ["Commit to main", true],
    ["Commit to a new branch and open a pull request", false],
  ]);
  expect(dialog()!.querySelector<HTMLInputElement>("#tf-cf-branch")!.value).toBe("fix/PAY-231-README");
  // The checkout is on another branch: no warning.
  expect(dialog()!.querySelector(".tf-banner.tf-warn")).toBeNull();

  button("Commit change", dialog()!)!.click();
  await settle();
  expect(writes).toEqual([
    {
      CommitFile: {
        repo: REPO,
        branch: "main",
        new_branch: null,
        path: "README.md",
        content: "# payout\nnew line\n",
        message: "PAY-231: update README.md",
        base_sha: "blob-1",
      },
    },
  ]);
  expect(location.hash).toBe("#/repo/gitea%3Atidewater%2Fpayout-service/files/README.md");
  expect(toasts.items.at(-1)!.text).toBe("Queued: commit README.md to main.");
  unmount(view!);
  view = null;

  // The file says its commit is queued while Gitea still holds the blob it was made against.
  await draw([REPO, "files", "README.md"]);
  expect(text(target.querySelector(".tf-fileview .tf-banner.tf-warn"))).toBe(
    "A commit of this file is queued: “PAY-231: update README.md”. It shows here once Gitea has it.",
  );
});

const README_EDIT = "#/repo/gitea%3Atidewater%2Fpayout-service/edit/README.md";
const menuItem = (label: string) =>
  [...document.querySelectorAll<HTMLElement>("[role=menuitem]")].find((item) => item.firstChild?.textContent?.trim() === label);

test("Edit pressed on a file draws its editor with line numbers, and Commit change… opens on the text typed and its diff (#2881)", async () => {
  // The shell keeps the page mounted and hands it the address *Edit* goes to.
  const props = $state({ ready: true, rest: [REPO, "files", "README.md"], job: null as string | null, ports: ports(), now: NOW });
  view = mount(TfRepo, { target, props });
  await settle();
  target.querySelector<HTMLButtonElement>(".tf-fmore button")!.click();
  flushSync();
  const edit = menuItem("Edit")!;
  expect(edit.getAttribute("href")).toBe(README_EDIT);
  edit.click();
  props.rest = [REPO, "edit", "README.md"];
  await settle();

  expect(text(target.querySelector(".tf-chip.tf-warn"))).toBe("Editing on main");
  expect(button("Cancel", target)!.getAttribute("href")).toBe("#/repo/gitea%3Atidewater%2Fpayout-service/files/README.md");
  const numbers = () => target.querySelector(".tf-editor .tf-nums")!.textContent;
  expect(numbers()).toBe("1\n2\n3");
  expect(editor().value).toBe("# payout\nold line\n");
  expect(editor().getAttribute("aria-label")).toBe("Edit README.md");
  expect(editor().rows).toBe(3);

  type(editor(), "# payout\nnew line\nmore\n");
  expect(numbers()).toBe("1\n2\n3\n4");
  expect(editor().rows).toBe(4);
  button("Commit change…", target)!.click();
  flushSync();
  expect(text(dialog()!.querySelector("h2"))).toBe("Commit README.md");
  expect([...dialog()!.querySelectorAll(".tf-diff .tf-ln")].map(text)).toEqual(["11 # payout", "2− old line", "2+ new line", "3+ more", "34"]);
  button("Commit change", dialog()!)!.click();
  await settle();
  expect(writes).toEqual([
    {
      CommitFile: {
        repo: REPO,
        branch: "main",
        new_branch: null,
        path: "README.md",
        content: "# payout\nnew line\nmore\n",
        message: "update README.md",
        base_sha: "blob-1",
      },
    },
  ]);
});

test("Commit change… with nothing typed says so and opens no dialog (#2881)", async () => {
  await draw([REPO, "edit", "README.md"]);
  button("Commit change…", target)!.click();
  flushSync();
  expect(dialog()).toBeNull();
  expect(toasts.items.at(-1)!.text).toBe("Nothing changed yet.");
});

test.each([
  ["binary", { binary: true }, "A binary file is not edited here"],
  ["cut", { truncated: true }, "The file is longer than knobas shows, so it is not edited here"],
])("a %s file refuses Edit, saying why, and its edit address draws no editor (#2881)", async (_, over, why) => {
  const base = ports();
  const stand = ports({
    entityView: async (id, section) => {
      const read = await base.entityView(id, section);
      if (section !== "file:README.md") return read;
      const block = read!.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "file" }>;
      return one("file:README.md", [{ ...block, ...over }]);
    },
  });
  await draw([REPO, "files", "README.md"], null, stand);
  target.querySelector<HTMLButtonElement>(".tf-fmore button")!.click();
  flushSync();
  const edit = menuItem("Edit")!;
  expect(edit.getAttribute("href")).toBeNull();
  expect(edit.getAttribute("aria-disabled")).toBe("true");
  expect(edit.getAttribute("title")).toBe(why);
  expect(text(edit.querySelector("small"))).toBe(why);
  unmount(view!);
  view = null;

  await draw([REPO, "edit", "README.md"], null, stand);
  expect(target.querySelector(".tf-editor")).toBeNull();
  expect(button("Commit change…", target)).toBeUndefined();
});

// ---------------------------------------------------------------- Writes queue: echoes and refusals (#2105)

/** Ports whose branch listing and README read are `listing()` and `readme()` as each read is asked, and whose events the test raises. */
function rereading(listing: () => ViewRow[] | null, readme: () => string | null) {
  const events = echoEvents(settle);
  const base = ports();
  const stand = ports({
    listen: events.listen,
    entityView: async (id, section) => {
      const read = await base.entityView(id, section);
      if (id === REPO && section === "branches" && listing() !== null) return one("branches", [{ type: "entities", title: null, rows: listing()! }]);
      if (section === "file:README.md" && readme() !== null) {
        const block = read!.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "file" }>;
        return one("file:README.md", [{ ...block, sha: readme() }]);
      }
      return read;
    },
  });
  return { events, stand };
}

const branchNames = () => [...target.querySelectorAll(".tf-rbranches tbody tr")].map((tr) => text(tr.querySelector("td")));

test("a branch deleted goes once the listing's re-read the refresh event asks no longer holds it (#2105)", async () => {
  let listing: ViewRow[] | null = null;
  const { events, stand } = rereading(() => listing, () => null);
  await draw([REPO, "branches"], null, stand);
  button("Delete…", rowOf("chore/"))!.click();
  flushSync();
  button("Delete branch", dialog()!)!.click();
  await settle();
  expect(text(rowOf("chore/").querySelector(".tf-chip.tf-info"))).toBe("Delete queued");
  // The refresh says it landed before the listing is read again.
  listing = [vrow(MAIN, "main", "default", "5d77e1a2c3 · 1 day ago"), vrow(FEATURE, "feature/PAY-231-sepa-retry", null, "c90d11e4a7 · 3 hours ago"), vrow(CHORE, "chore/bump-tokio", null, "77aa00bb11 · 5 days ago")];
  await events.refreshed(CHORE, 1);
  expect(text(rowOf("chore/").querySelector(".tf-chip.tf-info"))).toBe("Delete sent");
  listing = [vrow(MAIN, "main", "default", "5d77e1a2c3 · 1 day ago"), vrow(FEATURE, "feature/PAY-231-sepa-retry", null, "c90d11e4a7 · 3 hours ago")];
  await events.ended("gitea");
  expect(branchNames()).toEqual(["main Default", "feature/PAY-231-sepa-retry"]);
  // Gone, not only out of sight: a branch made again under the name draws no old delete.
  expect(echoesOn(REPO, DELETED)).toEqual([]);
});

test("a sent pull request the source refuses gives the form back, with what was typed (F-257)", async () => {
  const queue = echoFollower();
  followed.follower = queue.follower;
  let n = 0;
  const stand = ports({
    submitWrite: async (payload: WriteOpPayload) => {
      writes.push(payload);
      return { id: ++n, state: "pending" } as never;
    },
  });
  // The shell keeps the page mounted, and its tabs with it, and hands it each address.
  const props = $state({ ready: true, rest: COMPARE("spike/sepa-instant"), job: null as string | null, ports: stand, now: NOW });
  view = mount(TfRepo, { target, props });
  await settle();
  type(target.querySelector<HTMLInputElement>(".tf-compare input[type=text]")!, "My own words");
  button("Create pull request", target)!.click();
  await settle();
  props.rest = [REPO, "prs"];
  await settle();
  props.rest = COMPARE("spike/sepa-instant");
  await settle();
  expect(button("Create pull request", target)).toBeUndefined();
  expect(text(target.querySelector(".tf-compare .tf-cexists"))).toBe("A pull request from this branch is on its way: My own words.");
  queue.hear(1, { id: 1, state: "refused", detail: "403 Forbidden" });
  await settle();
  expect(button("Create pull request", target)).toBeDefined();
  expect(target.querySelector<HTMLInputElement>(".tf-compare input[type=text]")!.value).toBe("My own words");
});

test("two sent with one title are two rows, and the tab stays drawn (F-257)", async () => {
  let n = 40;
  const io = ports({
    submitWrite: async (payload: WriteOpPayload) => {
      writes.push(payload);
      return { id: ++n, state: "pending" } as never;
    },
  });
  for (const branch of ["spike/sepa-instant", "release/1.9"]) {
    view = mount(TfRepo, { target, props: { ready: true, rest: COMPARE(branch), job: null, ports: io } });
    await settle();
    type(target.querySelector<HTMLInputElement>(".tf-compare input[type=text]")!, "Same words");
    button("Create pull request", target)!.click();
    await settle();
    unmount(view);
    view = null;
  }
  view = mount(TfRepo, { target, props: { ready: true, rest: ["gitea:tidewater/payout-service", "prs"], job: null, ports: io } });
  await settle();
  expect([...target.querySelectorAll(".tf-rsent")].map(text)).toEqual(["Same wordsOpenQueued", "Same wordsOpenQueued"]);
  expect(target.querySelector(".tf-rprs")).not.toBeNull();
});

test("a branch made, a branch deleted and a file commit the queue refuses each drop their echo and say why (#2105)", async () => {
  const queue = echoFollower();
  followed.follower = queue.follower;
  await draw([REPO, "branches"]);
  button("New branch…", target)!.click();
  flushSync();
  type(dialog()!.querySelector<HTMLInputElement>("input[type=text]")!, "fix/refused");
  button("Create branch", dialog()!)!.click();
  await settle();
  button("Delete…", rowOf("chore/"))!.click();
  flushSync();
  button("Delete branch", dialog()!)!.click();
  await settle();
  expect(branchNames()).toContain("fix/refused Queued");
  expect(text(rowOf("chore/").querySelector(".tf-chip.tf-info"))).toBe("Delete queued");

  queue.hear(1, { id: 1, state: "refused", detail: "403 Forbidden" });
  queue.hear(2, { id: 2, state: "refused", detail: "403 Forbidden" });
  flushSync();
  expect(branchNames().some((name) => name.startsWith("fix/refused"))).toBe(false);
  expect(rowOf("chore/").querySelector(".tf-chip.tf-info")).toBeNull();
  expect(toasts.items.map((toast) => toast.text)).toContain("Branch fix/refused was refused: 403 Forbidden");
  expect(toasts.items.map((toast) => toast.text)).toContain("Delete of chore/bump-tokio was refused: 403 Forbidden");
  unmount(view!);
  view = null;

  await draw([REPO, "edit", "README.md"]);
  type(editor(), "# payout\nnew line\n");
  button("Commit change…", target)!.click();
  flushSync();
  button("Commit change", dialog()!)!.click();
  await settle();
  unmount(view!);
  await draw([REPO, "files", "README.md"]);
  const banner = () => text(target.querySelector(".tf-fileview .tf-banner.tf-warn"));
  expect(banner()).toContain("A commit of this file is queued");
  queue.hear(3, { id: 3, state: "refused", detail: "409 Conflict" });
  flushSync();
  expect(banner()).toBe("");
  expect(toasts.items.at(-1)!.text).toBe("Commit of README.md was refused: 409 Conflict");
});

// ---------------------------------------------------------------- Compare (#840), the one helper the kept tests use

const COMPARE = (branch: string) => [REPO, "compare", ...branch.split("/")];
