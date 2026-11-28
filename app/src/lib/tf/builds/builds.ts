/**
 * The Builds list's rules (#848, R-9.1, R-9.4a): pure functions over the
 * rows `pipelines` answers, so every one is a test on plain data.
 *
 * Nothing here knows a source. A run is *failed* by its declared tone, *in
 * flight* by its declared instants (started and not finished, or neither),
 * and a pipeline is named by its declared name (ADR-0022).
 */
import type { BubbleCounts, JobPipeline, PipelineReason, PipelineRow, RailPipeline, RunRow } from "../../ipc/entity";
import { clockLabel } from "../../time/format";
import { counted } from "../counted";
import { originLabel } from "../job/job";
import { stateWord } from "../state-word";

/** The list's two chips, in prototype-6's words (R-9.1). */
export const CHIPS = ["Failing", "Running"] as const;
export type Chip = (typeof CHIPS)[number];

/**
 * When a run counts as made, for its place in a list: when it started, or, not started yet, the source's own time for
 * it, which for a queued run is when it was queued. `-Infinity` for a run with neither.
 */
export function runMade(run: RunRow): number {
  const at = run.started ?? run.updated_at;
  const ms = at === null ? Number.NaN : Date.parse(at);
  return Number.isNaN(ms) ? Number.NEGATIVE_INFINITY : ms;
}

/**
 * Runs newest first by {@link runMade}, the read's order kept between equals (PR #2479, the monitors-builds pass).
 * The mirror answers runs by the source's last word on each (a TeamCity build's finish), so a long build that finished
 * after a newer short one sorted above it: every list of runs is by when it started instead, which is what a person
 * looks for first.
 */
export function newestFirst(runs: readonly RunRow[]): RunRow[] {
  return runs
    .map((run, at) => ({ run, at, made: runMade(run) }))
    .sort((a, b) => (a.made === b.made ? a.at - b.at : a.made < b.made ? 1 : -1))
    .map(({ run }) => run);
}

/** A pipeline with its recent runs {@link newestFirst}: its strip, its latest run's time and its tone read them. */
export function recentNewestFirst<P extends Pick<PipelineRow, "recent">>(pipeline: P): P {
  return { ...pipeline, recent: newestFirst(pipeline.recent) };
}

/** How many of a pipeline's runs the rail's read looks at: the backend's `PIPELINE_RECENT`, the strip it no longer sends. */
export const RAIL_RUNS = 12;

/**
 * A pipeline's runs as the rail reads them (#2571), the backend's `RailPipeline::from` over the same runs: of the first
 * {@link RAIL_RUNS} (newest first as the mirror answers them), the latest by {@link runMade}, then every other one still in
 * flight; and the mirrored commits they built, each once, newest first. What the glyph, the time, *Failing*, *Running*
 * and *By repository* read, so a pipeline's runs read again lay into its row as the list's read laid it. Held to the
 * Rust by `rail-twin.json`.
 */
export function railRuns(runs: readonly RunRow[]): Pick<RailPipeline, "recent" | "commits"> {
  const [latest, ...rest] = newestFirst(runs.slice(0, RAIL_RUNS));
  const commits = [...new Set([latest, ...rest].flatMap((run) => (run?.commit_id == null ? [] : [run.commit_id])))];
  const recent = latest === undefined ? [] : [latest, ...rest.filter((run) => run.started !== null && run.finished === null)];
  return { recent, commits };
}

/**
 * A rail row with its pipeline's runs read again laid in (a run's refresh, #2571): its runs as {@link railRuns} lays them,
 * and `unread` holding the failures of the first {@link RAIL_RUNS} besides what the list named. A run that failed after
 * the list was read and is no longer the latest leaves `recent`, so the right-click's *Mark N runs as read* counts it
 * through `unread` until the list's next read, as it counted it through the strip before; {@link unreadRunsOf} keeps the
 * window's marks out of it.
 */
export function relaid<P extends RailPipeline>(pipeline: P, runs: readonly RunRow[]): P {
  const failed = runs.slice(0, RAIL_RUNS).filter(failedRun).map((run) => run.entity_id);
  return { ...pipeline, ...railRuns(runs), unread: [...new Set([...failed, ...pipeline.unread])] };
}

/** A whole list row as the rail's read answers it: the dev fake's `rail_pipelines`. */
export function railOf(row: PipelineRow): RailPipeline {
  return { ...row, ...railRuns(row.recent) };
}

/** Whether the pipeline's latest run failed: a fact, read or not (the *Failing* chip, the red glyph). */
export function isFailing(pipeline: PipelineRow): boolean {
  return pipeline.recent[0]?.state?.tone === "err";
}

/** Whether `run` finished failed, `runBubble`'s red: the only kind of run that can be unread (ux18). */
export function failedRun(run: Pick<RunRow, "finished" | "state">): boolean {
  return run.finished !== null && endBubble(run.state) === "red";
}

/** Whether `run` started and has not finished, `runBubble`'s blue whatever its marks. Queued is not running. */
export function runningRun(run: Pick<RunRow, "started" | "finished">): boolean {
  return run.started !== null && run.finished === null;
}

/**
 * Whether `m` and the row's *Mark as read* have anything to do on `run` (#2574): a finished failure (read or unread) or a
 * run running (in the blue or out of it), `runBubble`'s red and blue. A passed, cancelled or queued run has nothing to
 * mark.
 */
export function markableRun(run: Pick<RunRow, "started" | "finished" | "state">): boolean {
  const bubble = runBubble(run);
  return bubble === "red" || bubble === "blue";
}

/** The five bubbles a run can count in (ADR-0063, #2567's ruling), most critical first after blue. */
export type Bubble = "blue" | "green" | "yellow" | "red" | "grey";

/**
 * Which bubble `run` would count in, whatever its marks (ADR-0063): the backend's `run_bubble!`. Finished: `ok` green,
 * `warn` yellow, `err` red, any other tone or none grey. Started and not finished: blue. Neither (queued): none.
 */
export function runBubble(run: Pick<RunRow, "started" | "finished" | "state">): Bubble | null {
  if (run.finished !== null) return endBubble(run.state);
  return runningRun(run) ? "blue" : null;
}

/** A finished run's bubble by its state's tone: the one place a tone becomes a colour (ADR-0063). */
function endBubble(state: RunRow["state"]): Bubble {
  const tone = state?.tone;
  return tone === "ok" ? "green" : tone === "warn" ? "yellow" : tone === "err" ? "red" : "grey";
}

/** Each bubble's tone class, as the theme's tones name them (`.tf-count.tf-err`, chrome.css); grey is the plain count. */
export const BUBBLE_TONE: Readonly<Record<Bubble, string>> = { red: "tf-err", yellow: "tf-warn", green: "tf-ok", grey: "", blue: "tf-info" };

/**
 * Whose runs Builds' table lists (#2570), as its *Mark all as read* reads it: every pipeline, a folder's (`null` while
 * they are still read), or one pipeline.
 */
export type ReadAllScope =
  | { kind: "all" }
  | { kind: "folder"; name: string; pipelines: readonly string[] | null }
  | { kind: "pipeline"; id: string };

/** What the bar's *Mark all as read* sends (`runsRead.markAll`), `null` while it can't act, and the tip that says so. */
export interface ReadAll {
  mark: { everything: boolean; pipelines: string[]; runs: string[] } | null;
  said: string;
}

/**
 * The bar's one *Mark all as read* (#2575): what the table lists. With a filter on, the runs listed that are in a bubble,
 * each by id (a green one too: its own mark reads it). Without one, the scope: everything at *All pipelines*, which needs
 * no list from the page, or the folder's or the pipeline's pipelines, their listed red and blue drawn read at once. The
 * green, yellow and grey of a scope go by moving its instant, so they are not named (named, they would count twice).
 * A folder whose pipelines are not known yet can't act: it never falls back to every pipeline.
 */
export function readAllOf(scope: ReadAllScope, narrowed: boolean, listed: readonly { id: string; bubble: Bubble | null }[]): ReadAll {
  // A folder whose pipelines are still read lists nothing yet, and is never every pipeline (#2575, the review's must-fix 1).
  if (scope.kind === "folder" && scope.pipelines === null) return { mark: null, said: `Mark all as read: the pipelines in ${scope.name} are still being read` };
  if (narrowed) {
    const runs = listed.filter((one) => one.bubble !== null).map((one) => one.id);
    return { mark: { everything: false, pipelines: [], runs }, said: `Mark all as read: the ${counted(runs.length, "unread run", "unread runs")} listed` };
  }
  const runs = listed.filter((one) => one.bubble === "red" || one.bubble === "blue").map((one) => one.id);
  if (scope.kind === "all") return { mark: { everything: true, pipelines: [], runs }, said: "Mark all as read: every unread run of every pipeline" };
  return scope.kind === "folder"
    ? { mark: { everything: false, pipelines: [...(scope.pipelines ?? [])], runs }, said: `Mark all as read: every unread run of the pipelines in ${scope.name}` }
    : { mark: { everything: false, pipelines: [scope.id], runs }, said: "Mark all as read: every unread run of this pipeline" };
}

/**
 * Whether `run` asks for attention (ux18): finished failed and not among the runs marked read. Before the marks are
 * read (`read` `null`) every failure asks, as it did before there were marks.
 */
export function unreadRun(run: Pick<RunRow, "entity_id" | "finished" | "state">, read: ReadonlySet<string> | null): boolean {
  return failedRun(run) && !(read?.has(run.entity_id) ?? false);
}

/**
 * Whether the pipeline asks for attention (ux18): its latest run failed and is unread. Its name is then drawn in err
 * tone; read, the glyph stays red and the name is ink, since the pipeline still fails.
 */
export function asksAttention(pipeline: PipelineRow, read: ReadonlySet<string> | null): boolean {
  const latest = pipeline.recent[0];
  return latest !== undefined && isFailing(pipeline) && !(read?.has(latest.entity_id) ?? false);
}

/** Whether one of the pipeline's runs started and has not finished. */
export function isRunning(pipeline: PipelineRow): boolean {
  return pipeline.recent.some((run) => run.started !== null && run.finished === null);
}

/**
 * A run's block in the strip: finished, its declared tone; in flight,
 * running once it started and queued before.
 */
export { stateWord };

export function runTone(run: RunRow): "ok" | "err" | "warn" | "muted" | "run" | "q" {
  if (run.finished === null && run.started !== null) return "run";
  if (run.finished === null && run.started === null) return "q";
  const tone = run.state?.tone;
  return tone === "ok" || tone === "err" || tone === "warn" ? tone : "muted";
}

/** A rail row's glyph: its latest run's {@link runTone}, or `none` for a pipeline nothing ran. */
export type GlyphTone = ReturnType<typeof runTone> | "none";

/** What a glyph says where its run declares no state of its own. */
const UNSAID: Record<GlyphTone, string> = {
  ok: "Passed",
  err: "Failed",
  warn: "Warning",
  run: "Running",
  q: "Queued",
  muted: "Finished",
  none: "No runs",
};

/**
 * The glyph a rail row draws for its pipeline's latest run, and its word: the run's state as its chip says it
 * ({@link stateWord}, design system, Words), *Queued* as the run table's chip says a waiting one.
 */
export function railGlyph(pipeline: PipelineRow): { tone: GlyphTone; word: string } {
  return runGlyph(pipeline.recent[0]);
}

/** What a glyph of `tone` says where its run declares no state of its own, and what a branch's glyph says. */
export function toneWord(tone: GlyphTone): string {
  return UNSAID[tone];
}

/** One run's glyph and word, as {@link railGlyph} draws a pipeline's latest; `undefined` is a pipeline nothing ran. */
export function runGlyph(run: RunRow | undefined): { tone: GlyphTone; word: string } {
  const tone: GlyphTone = run === undefined ? "none" : runTone(run);
  const said = tone === "q" || tone === "none" ? "" : stateWord(run?.state?.text ?? "");
  return { tone, word: said || UNSAID[tone] };
}

/**
 * The instant a run is told by: a failure when it failed, that is when it finished; any other when it started, or,
 * not started, when the source last touched it. `null` where it has none.
 */
export function runAt(run: RunRow): string | null {
  const started = run.started ?? run.updated_at;
  return runTone(run) === "err" ? (run.finished ?? started) : started;
}

/**
 * When the latest run started, or was last touched if it has not started,
 * as prototype-6's row writes it: *11:45* today, *yesterday 16:20*, else the
 * date. Empty for a pipeline nothing ran.
 */
export function latestTime(pipeline: PipelineRow, now: Date = new Date()): string {
  const latest = pipeline.recent[0];
  const at = latest?.started ?? latest?.updated_at ?? null;
  return at === null ? "" : shortTime(at, now);
}

/**
 * The time a rail row shows, and its tone: only where it says something. A failed latest run says when it failed,
 * that is when it finished (err), a running one when it started (info), a queued one that it waits. A pass, a
 * warning, a cancelled run and a pipeline nothing ran show none: the row's title carries {@link latestTime}.
 */
export function railTime(
  pipeline: PipelineRow,
  now: Date = new Date(),
  read: ReadonlySet<string> | null = null,
): { text: string; tone: "err" | "info" | null } | null {
  const latest = pipeline.recent[0];
  if (latest === undefined) return null;
  const tone = runTone(latest);
  if (tone === "q") return { text: "queued", tone: null };
  if (tone === "run") return { text: latestTime(pipeline, now), tone: "info" };
  const failedAt = runAt(latest);
  // A failure read is still said, in the second ink: it no longer asks (ux18).
  if (tone === "err") return { text: failedAt === null ? "" : shortTime(failedAt, now), tone: asksAttention(pipeline, read) ? "err" : null };
  return null;
}

/**
 * A rail row's second title line: its latest run's word and the time the row shows ({@link railTime}), else its
 * latest run's time. So the time can give way at the rail's narrow width and the title still says it (#2573).
 */
export function railTitle(pipeline: PipelineRow, now: Date = new Date(), read: ReadonlySet<string> | null = null): string {
  const { tone, word } = railGlyph(pipeline);
  const time = railTime(pipeline, now, read);
  const at = time !== null && tone !== "q" ? time.text : latestTime(pipeline, now);
  return at === "" ? word : `${word} ${at}`;
}

/** An instant as a row writes it, on the one ladder: *11:45* today, *yesterday 16:20*, *Wed 14:32*, then *3 Nov*. */
export function shortTime(iso: string, now: Date = new Date()): string {
  return clockLabel(iso, now, true);
}

/** A run's address: its pipeline's entity id, then its own (#853 draws it). */
export function runHash(pipelineId: string, runId: string): string {
  return `#/build/${encodeURIComponent(pipelineId)}/${encodeURIComponent(runId)}`;
}

/**
 * The pipelines the chips keep, in the list's order. Words are the launcher's
 * `#b` now (#2425): the list has no search field of its own.
 */
export function keptPipelines(list: readonly PipelineRow[], chips: readonly string[]): PipelineRow[] {
  return list.filter(
    (pipeline) =>
      (!chips.includes("Failing") || isFailing(pipeline)) &&
      (!chips.includes("Running") || isRunning(pipeline)),
  );
}

/** A pipeline's address: the entity id, as every full-view address carries one. */
export function pipelineHash(entityId: string): string {
  return `#/builds/${encodeURIComponent(entityId)}`;
}

// ---------------------------------------------------------------------------
// The project tree and pins (#849, R-9.3) and *This job* (#850, R-9.1, R-9.2)
// ---------------------------------------------------------------------------

/**
 * The groups a pipeline sits in, outermost first: its declared chain, else
 * its one group, else none (it is drawn at the top of its source's tree).
 */
export function groupsOf(pipeline: Pick<PipelineRow, "path" | "group">): string[] {
  if (pipeline.path.length > 0) return pipeline.path;
  return pipeline.group !== null ? [pipeline.group] : [];
}

/** The pipeline list's scope (#850): the job's pipelines, or every one. */
export type Scope = "job" | "all";

/** One fold of the tree: a group, its own pipelines and the groups inside it. */
export interface Fold {
  /** What the summary says: one group, or a chain of single children joined by ` › `. */
  name: string;
  /** Unique in the tree, for remembering whether it is open. */
  key: string;
  /**
   * Its place, the folder's address (#2570, `runScopeHash`): its source's id and one segment a group down to its own,
   * whatever chain the tree joined; {@link REPO_FOLDER} and the repository's id by repository.
   */
  path: readonly string[];
  /** Its own pipelines, in the list's order, drawn before its subgroups. */
  pipelines: PipelineRow[];
  /** Its subgroups by name. */
  folds: Fold[];
  /** Every pipeline beneath it, at any depth. */
  count: number;
  /** How many of those ask for attention (ux18: their latest failure unread): a fold opening by itself. */
  asking: number;
}

/** One source's tree: the pipelines at its top and its top folds. */
export interface SourceTree {
  source: string;
  sourceId: string;
  pipelines: PipelineRow[];
  folds: Fold[];
}

/** A tree node while {@link treeOf} is still filling it. */
interface Draft {
  name: string;
  pipelines: PipelineRow[];
  kids: Map<string, Draft>;
}

/** Groups by name, ignoring case. */
function byName(a: { name: string }, b: { name: string }): number {
  return a.name.toLowerCase().localeCompare(b.name.toLowerCase());
}

function fold(node: Draft, parentKey: string, parentPath: readonly string[], read: ReadonlySet<string> | null): Fold {
  // A group holding nothing but one subgroup is drawn as one row with it
  // ("Payments › Payouts"), as deep as the chain of single children goes.
  let name = node.name;
  let at = node;
  const path = [...parentPath, node.name];
  while (at.pipelines.length === 0 && at.kids.size === 1) {
    at = [...at.kids.values()][0]!;
    name += ` › ${at.name}`;
    path.push(at.name);
  }
  const key = `${parentKey}/${name}`;
  const folds = [...at.kids.values()]
    .sort(byName)
    .map((kid) => fold(kid, key, path, read));
  return {
    name,
    key,
    path,
    pipelines: at.pipelines,
    folds,
    count: at.pipelines.length + folds.reduce((sum, f) => sum + f.count, 0),
    asking: at.pipelines.filter((p) => asksAttention(p, read)).length + folds.reduce((sum, f) => sum + f.asking, 0),
  };
}

/**
 * The pipelines as their sources' project trees, as deep as each goes (R-9.3):
 * one tree per source in the list's order, a pipeline under its
 * {@link groupsOf}, folds by name, and in each fold its own pipelines before
 * its subgroups.
 */
export function treeOf(list: readonly PipelineRow[], read: ReadonlySet<string> | null = null): SourceTree[] {
  const roots = new Map<string, { name: string; root: Draft }>();
  for (const pipeline of list) {
    let tree = roots.get(pipeline.source_id);
    if (tree === undefined) {
      tree = { name: pipeline.source_name, root: { name: "", pipelines: [], kids: new Map() } };
      roots.set(pipeline.source_id, tree);
    }
    let at = tree.root;
    for (const group of groupsOf(pipeline)) {
      let kid = at.kids.get(group);
      if (kid === undefined) {
        kid = { name: group, pipelines: [], kids: new Map() };
        at.kids.set(group, kid);
      }
      at = kid;
    }
    at.pipelines.push(pipeline);
  }
  return [...roots.entries()].map(([sourceId, { name, root }]) => ({
    source: name,
    sourceId,
    pipelines: root.pipelines,
    folds: [...root.kids.values()]
      .sort(byName)
      .map((kid) => fold(kid, sourceId, [sourceId], read)),
  }));
}

/** Every pipeline of the fold, at any depth: its own, then its subgroups'. */
export function foldPipelines(f: Fold): PipelineRow[] {
  return [...f.pipelines, ...f.folds.flatMap(foldPipelines)];
}

/**
 * The unread failed runs of `pipelines` over their whole history (#2543): what a right-click's *Mark N runs as read*
 * counts, and what its press, which marks by pipeline, draws read at once. Each pipeline's `unread` is what the backend
 * named as the list was read; `read`, the window's marks, keeps it fresh across every mark since, and a run the rail
 * reads (its latest, #2571) counts by its own row. A failure a run's refresh brought counts before the list is read
 * again: by its row while it is the latest, else through the `unread` that {@link relaid} adds it to. Newest first.
 */
export function unreadRunsOf(pipelines: readonly Pick<PipelineRow, "recent" | "unread">[], read: ReadonlySet<string> | null): string[] {
  return pipelines.flatMap((p) => {
    const ids = new Set(p.recent.filter((run) => unreadRun(run, read)).map((run) => run.entity_id));
    for (const id of p.unread) if (!(read?.has(id) ?? false)) ids.add(id);
    return [...ids];
  });
}

/**
 * Whether `pipelines` name every run in `ids`, among the runs the rail reads or their unread failures: a run marked unread that
 * none names was read when the list was read, so the list is read again to count it (#2543).
 */
export function namesEvery(pipelines: readonly Pick<PipelineRow, "recent" | "unread">[], ids: Iterable<string>): boolean {
  let known: Set<string> | null = null;
  for (const id of ids) {
    known ??= new Set(pipelines.flatMap((p) => [...p.unread, ...p.recent.map((run) => run.entity_id)]));
    if (!known.has(id)) return false;
  }
  return true;
}

/** Whether `id` is one of the fold's pipelines, at any depth. */
export function foldHolds(f: Fold, id: string | null): boolean {
  if (id === null) return false;
  return f.pipelines.some((p) => p.entity_id === id) || f.folds.some((kid) => foldHolds(kid, id));
}

/** The five counts, all zero. */
export function noCounts(): BubbleCounts {
  return { blue: 0, green: 0, yellow: 0, red: 0, grey: 0 };
}

/** `a` and `b` summed, bubble by bubble. */
export function plusCounts(a: BubbleCounts, b: BubbleCounts): BubbleCounts {
  return { blue: a.blue + b.blue, green: a.green + b.green, yellow: a.yellow + b.yellow, red: a.red + b.red, grey: a.grey + b.grey };
}

/**
 * Each fold's bubbles by its key (#2573): the sums of `countsOf` over every pipeline beneath it, at any depth, each fold
 * walked once. What a folder's columns in the rail draw.
 */
export function foldSums(trees: readonly SourceTree[], countsOf: (id: string) => BubbleCounts): Map<string, BubbleCounts> {
  const sums = new Map<string, BubbleCounts>();
  const walk = (f: Fold): BubbleCounts => {
    let sum = noCounts();
    for (const p of f.pipelines) sum = plusCounts(sum, countsOf(p.entity_id));
    for (const kid of f.folds) sum = plusCounts(sum, walk(kid));
    sums.set(f.key, sum);
    return sum;
  };
  for (const tree of trees) tree.folds.forEach(walk);
  return sums;
}

/**
 * The rail's bubble columns (#2573), in the top bar's order (Björn on #2568: the most critical first, blue last). Every
 * row draws all five, each in its own place, so a number that comes or goes moves nothing and the place says the
 * colour to someone who can't tell red from green.
 */
export const RAIL_COLUMNS: readonly Bubble[] = ["red", "yellow", "green", "grey", "blue"];

/** Each bubble's word, what a count is heard and titled with (the top bar's, #2568). */
export const BUBBLE_WORDS: Readonly<Record<Bubble, string>> = {
  red: "failed",
  yellow: "passed with warnings",
  green: "passed",
  grey: "cancelled",
  blue: "running",
};

/** One of a row's columns: its bubble, its count, and what the cell says (nothing at zero, two figures at most). */
export interface RailCell {
  bubble: Bubble;
  n: number;
  text: string;
}

/** A row's five cells from its counts, all saying nothing before the counts are read (`null`). */
export function railCells(counts: BubbleCounts | null): RailCell[] {
  return RAIL_COLUMNS.map((bubble) => {
    const n = counts?.[bubble] ?? 0;
    return { bubble, n, text: n <= 0 ? "" : String(Math.min(n, 99)) };
  });
}

/**
 * Whether a fold is open (R-9.3): as the reader last left it this session;
 * else open while something narrows the list (words, a chip, *This job*), or
 * when it holds a failure that asks for attention (ux18: unread) or the
 * selected pipeline; else closed.
 */
export function foldOpen(remembered: boolean | undefined, f: Fold, selected: string | null, narrowed: boolean): boolean {
  if (remembered !== undefined) return remembered;
  return narrowed || f.asking > 0 || foldHolds(f, selected);
}

/**
 * One row of the pipeline list as the windowed list draws it (#2211): a
 * heading, a pipeline at its depth, or a fold's summary. `key` is unique: a
 * pinned pipeline is also in its fold. A pipeline's `pre` is the
 * {@link sharedPrefix} of its fold's own pipelines, which the row draws dim.
 */
export type ListRow =
  | { kind: "head"; key: string; text: string }
  | { kind: "pipeline"; key: string; pipeline: PipelineRow; depth: number; pre: string; tag: string | null }
  | { kind: "fold"; key: string; fold: Fold; depth: number; open: boolean };

/**
 * The list flattened into the rows drawn, in order: *Pinned* and its
 * pipelines, then each tree under its source's name (`scope` *all*) or all
 * of them under one *By project* (*This job*), its own pipelines before its
 * folds, and under each fold's summary its rows only while `open` says so.
 */
export function listRows(
  pinned: readonly PipelineRow[],
  trees: readonly SourceTree[],
  scope: Scope,
  open: (f: Fold) => boolean,
): ListRow[] {
  const rows: ListRow[] = [];
  if (pinned.length > 0) {
    rows.push({ kind: "head", key: "head:pinned", text: "Pinned" });
    for (const pipeline of pinned) rows.push({ kind: "pipeline", key: `pin:${pipeline.entity_id}`, pipeline, depth: 0, pre: "", tag: null });
  }
  // A pipeline sits in one fold of a source's tree, but in each repository's it built: there every row is keyed by its
  // fold, so a row keeps its key whichever folds are open.
  const walk = (pipelines: readonly PipelineRow[], folds: readonly Fold[], depth: number, at: string, byFold: boolean) => {
    const pre = sharedPrefix(pipelines.map((pipeline) => pipeline.name));
    const tags = minorityTags(pipelines);
    for (const pipeline of pipelines) {
      const key = byFold ? `tree:${at}/${pipeline.entity_id}` : `tree:${pipeline.entity_id}`;
      rows.push({ kind: "pipeline", key, pipeline, depth, pre, tag: tags.get(pipeline.source_id) ?? null });
    }
    for (const f of folds) {
      const isOpen = open(f);
      rows.push({ kind: "fold", key: `fold:${f.key}`, fold: f, depth, open: isOpen });
      if (isOpen) walk(f.pipelines, f.folds, depth + 1, f.key, byFold);
    }
  };
  trees.forEach((tree, at) => {
    // The repositories' tree says so whatever the scope; a source's trees under *This job* share one heading.
    const text = tree.sourceId === REPOS || scope === "all" ? tree.source : at === 0 ? "By project" : null;
    if (text !== null) rows.push({ kind: "head", key: `head:${tree.sourceId}:${text}`, text });
    walk(tree.pipelines, tree.folds, 0, tree.sourceId, tree.sourceId === REPOS);
  });
  return rows;
}

/**
 * The prefix every one of a folder's own pipelines starts with, cut after its last separator (`_`, `.`, `-`, a space,
 * `:` or `/`): the rail draws it in the second ink, so `Payout_` of *Payout_Build*, *Payout_Lint* is read past and the
 * part that differs is read first. Nothing for a lone pipeline, and nothing that would leave a name empty.
 */
export function sharedPrefix(names: readonly string[]): string {
  if (names.length < 2) return "";
  let common = names[0]!;
  for (const name of names) while (!name.startsWith(common)) common = common.slice(0, -1);
  const cut = /^.*[_.\-\s:/]/.exec(common)?.[0] ?? "";
  return names.every((name) => name.length > cut.length) ? cut : "";
}

/**
 * Where two sources share a fold (*By repository*), the fewer's name by its id: what its rows say beside their name.
 * Nothing for a fold one source holds, as every fold of a source's own tree.
 */
function minorityTags(pipelines: readonly PipelineRow[]): Map<string, string> {
  const counts = new Map<string, { name: string; n: number }>();
  for (const p of pipelines) counts.set(p.source_id, { name: p.source_name, n: (counts.get(p.source_id)?.n ?? 0) + 1 });
  if (counts.size < 2) return new Map();
  const most = [...counts.entries()].sort((a, b) => b[1].n - a[1].n || a[0].localeCompare(b[0]))[0]![0];
  return new Map([...counts.entries()].filter(([id]) => id !== most).map(([id, { name }]) => [id, name]));
}

/** The id of {@link repoTreeOf}'s one tree, which no source carries. */
const REPOS = "repos";

/** The first segment of a *By repository* folder's place (#2570): a source's id is lowercase letters, digits and hyphens. */
export const REPO_FOLDER = "~repo";

/**
 * The pipelines by the repositories their runs built (*By repository*, the repo-builds pass): one tree, a fold for
 * each repository by its name, a pipeline under each it built (`reposOf`), then *No repository* for the pipelines that
 * built none mirrored: nightlies, deploys, infrastructure.
 */
export function repoTreeOf(
  list: readonly PipelineRow[],
  reposOf: (pipeline: PipelineRow) => readonly { id: string; title: string }[],
  read: ReadonlySet<string> | null = null,
): SourceTree[] {
  const byRepo = new Map<string, { title: string; pipelines: PipelineRow[] }>();
  const none: PipelineRow[] = [];
  for (const pipeline of list) {
    const repos = reposOf(pipeline);
    if (repos.length === 0) none.push(pipeline);
    for (const repo of repos) {
      if (!byRepo.has(repo.id)) byRepo.set(repo.id, { title: repo.title, pipelines: [] });
      byRepo.get(repo.id)!.pipelines.push(pipeline);
    }
  }
  const fold = (key: string, name: string, pipelines: PipelineRow[]): Fold => ({
    name,
    key: `repos/${key}`,
    path: key === "" ? [REPO_FOLDER] : [REPO_FOLDER, key],
    pipelines,
    folds: [],
    count: pipelines.length,
    asking: pipelines.filter((p) => asksAttention(p, read)).length,
  });
  const folds = [...byRepo.entries()]
    .sort((a, b) => a[1].title.toLowerCase().localeCompare(b[1].title.toLowerCase()))
    .map(([id, repo]) => fold(id, repo.title, repo.pipelines));
  if (none.length > 0) folds.push(fold("", "No repository", none));
  return [{ source: "By repository", sourceId: REPOS, pipelines: [], folds }];
}

/** The pinned pipelines among `list`, in its order. */
export function pinnedOf(list: readonly PipelineRow[]): PipelineRow[] {
  return list.filter((pipeline) => pipeline.pinned);
}

/**
 * What a reason says beside a pipeline on a job, in prototype-6's words:
 * *your branch*, *PR check*, *Parent PAY-230*, a link set's name, else
 * *linked to PAY-231*.
 */
export function reasonLabel(reason: PipelineReason, job: string): string {
  switch (reason.kind) {
    case "branch":
      return "your branch";
    case "pr_check":
      return "PR check";
    case "linked":
      // The parent's and a link set's labels are the job sections' (#866).
      return originLabel(reason) ?? `linked to ${job}`;
  }
}

/** A pipeline's reasons as one line, each label once, in the read's order. */
export function reasonsLine(reasons: readonly PipelineReason[], job: string): string {
  return [...new Set(reasons.map((reason) => reasonLabel(reason, job)))].join(", ");
}

/** The job's reasons by pipeline id. */
export function reasonsById(rows: readonly JobPipeline[]): Map<string, PipelineReason[]> {
  return new Map(rows.map((row) => [row.pipeline_id, row.reasons]));
}

/** A run's tests in the one form the app draws them (F-010): *1 failed, 41 passed*, with an empty count left out. */
export function testsWords(tests: { failed: number; passed: number; ignored: number }): string {
  const said = [
    ...(tests.failed > 0 ? [`${tests.failed} failed`] : []),
    ...(tests.passed > 0 ? [`${tests.passed} passed`] : []),
    ...(tests.ignored > 0 ? [`${tests.ignored} ignored`] : []),
  ];
  return said.join(", ") || "0 passed";
}

/**
 * TeamCity's status line for a failed build (*Tests failed: 3 (3 new), passed: 212*), which is all the Inbox holds of its tests,
 * read as counts and drawn as Builds draws them. Any other line is the source's own words, and stays as it wrote them.
 */
export function failedBuildLine(line: string): string {
  const counts = /^Tests failed: (\d+)(?: \(\d+ new\))?(?:, passed: (\d+))?(?:, ignored: (\d+))?$/.exec(line);
  return counts === null ? line : testsWords({ failed: Number(counts[1]), passed: Number(counts[2] ?? 0), ignored: Number(counts[3] ?? 0) });
}

/**
 * The folds from a tree's root down to the one standing at `path` (a folder's place, {@link Fold.path}), outermost
 * first, or `null` where no fold stands there: not read yet, narrowed out, or inside a joined chain (#2572). What the
 * rail opens to reveal a folder reached by its address.
 */
export function foldChain(trees: readonly { folds: readonly Fold[] }[], path: readonly string[]): Fold[] | null {
  const under = (fold: Fold) => fold.path.length <= path.length && fold.path.every((part, at) => part === path[at]);
  for (const tree of trees) {
    const chain: Fold[] = [];
    let folds = tree.folds;
    for (let fold = folds.find(under); fold !== undefined; fold = folds.find(under)) {
      chain.push(fold);
      if (fold.path.length === path.length) return chain;
      folds = fold.folds;
    }
  }
  return null;
}
