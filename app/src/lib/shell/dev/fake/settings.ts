/**
 * `?fake-ipc`: The Settings pages that read a stored preference (#831): Time (passive
 * attribution), Monitoring and Backup and export's status.
 *
 * Answers `user_renderers`, `set_user_renderers`, `run_renderer` (#2262: one saved
 * renderer, `cat`, which the fake runs by echoing its input; any other command
 * fails with that said on stderr), `renderer_defaults`, `set_renderer_defaults` (#2263, none until
 * one is made), `diff_pipelines`, `set_diff_pipelines` (#2270, on until set), `command_steps`, `set_command_steps`, `named_pipelines`, `set_named_pipelines` (#2265: one
 * command step, Upper, which `repoFilePiped` runs; no pipeline until one is saved, but under
 * `?fake-diff-pipeline` *Base64 JSON*, the default for `*.json.b64`), `pages_kept_open`, `set_pages_kept_open` (#2247), `passive_attribution`, `set_passive_attribution`,
 * `monitoring_settings`, `set_monitoring_settings`, `state_colours`, `set_tone_override`,
 * `clear_tone_overrides` (#2465: the adapters' declared words, two seen Jira statuses with their category tone (#2468), no
 * override until one is set), `backup_status`,
 * `backup_now`, `set_backup_schedule` and `open_backup_folder` (which opens
 * nothing: a browser has no file manager to show the folder in).
 * Notifications are `inbox.ts`'s and Standup's publish target is
 * `standup.ts`'s, each beside the data it names.
 *
 * **Values are prototype-6's `STGV` pages**: passive blocks on; slow above
 * 2000 ms and samples kept 30 days; the last backup "today 02:00, 48 MB",
 * every day at 02:00, keep 14.
 *
 * **Where this diverges from prototype-6:**
 *
 * - `share_export` and `restore_backup` stay unanswered, with the census's
 *   reason (the deputy's ruling of 2026-09-08 on #507: a fake would certify
 *   nothing about an archive). Prototype-6's *Export...* and *Restore from a
 *   file...* buttons therefore reject under `?fake-ipc`.
 * - Prototype-6 draws the schedule as "Every day at 02:00 / Every week /
 *   Never"; `BackupSchedule` is `{enabled, hour, minute, keep}`, so a weekly
 *   choice has no field (listed in the PR, not invented here).
 * - Prototype-6's "Back up" label is the nightly export; `backup_now` answers
 *   a record and adds an archive to the list, nothing more.
 */
import type { BackupRecord, BackupSchedule, BackupStatus } from "../../../ipc/backup";
import type { MonitoringSettings } from "../../../ipc/assets";
import type { CommandStep, CommandStepDraft, NamedPipeline, NamedPipelineDraft, RenderContent, RendererDefault, UserRenderer, UserRendererDraft } from "../../../ipc/app";
import type { KindStateColours, ToneChoice } from "../../../ipc/sources";
import type { Tone } from "../../../ipc/generated/entity";
import type { Handlers } from "../fake-tauri";

const DIRECTORY = "~/Library/Application Support/knobas/backups";
/** `?fake-long-paths`' backup folder (#2518): a Windows profile's, deep under folders with spaces. */
const LONG_DIRECTORY = String.raw`C:\Users\someone with a long name\AppData\Roaming\knobas\folders with spaces in them\and a profile with a long name\backups`;

/** Today at `hour:minute` by the browser's clock, so "today 02:00" stays today. */
function todayAt(hour: number, minute: number): Date {
  const at = new Date();
  at.setHours(hour, minute, 0, 0);
  return at;
}

function archiveName(at: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `knobas-${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}-${pad(at.getHours())}${pad(at.getMinutes())}.knobas`;
}

/** An archive taken at `at` in `dir`: the Mac's folder, or `?fake-long-paths`' Windows one. */
function record(at: Date, bytes: number, dir = DIRECTORY): BackupRecord {
  return { taken_at: at.toISOString(), file: `${dir}${dir === DIRECTORY ? "/" : "\\"}${archiveName(at)}`, bytes };
}

/** The fake's declared state words per kind, in declared order, and the Jira statuses it has seen. */
const DECLARED_STATES: [string, [string, Tone | null][]][] = [
  ["build", [["running", "info"], ["queued", "info"], ["SUCCESS", "ok"], ["FAILURE", "err"], ["UNKNOWN", "muted"]]],
  ["monitor", [["up", "ok"], ["down", "err"], ["pending", "info"], ["maintenance", "muted"]]],
  ["pr", [["merged", "ok"], ["open", "info"], ["closed", "muted"]]],
  ["ticket", [["Done", "ok"], ["Resolved", "ok"], ["In Progress", "info"], ["In Review", "info"], ["Closed", "muted"]]],
];
/** Each seen status with its tickets' Jira category tone (#2468): Blocked is in progress, To Do is to do. */
const SEEN_STATES: Record<string, [string, Tone | null][]> = { ticket: [["Blocked", "info"], ["To Do", null]] };

/** `state_colours` over the fake's overrides, as `sources::state_colours::read` answers. */
function stateColours(overrides: Map<string, ToneChoice>): KindStateColours[] {
  return DECLARED_STATES.map(([kind, declared]) => {
    const yours = (word: string) => overrides.get(`${kind}\u0000${word}`) ?? null;
    const category = (word: string) => SEEN_STATES[kind]?.find(([w]) => w === word)?.[1] ?? null;
    const undeclared = [...(SEEN_STATES[kind] ?? []).map(([w]) => w), ...[...overrides.keys()].filter((key) => key.startsWith(`${kind}\u0000`)).map((key) => key.slice(kind.length + 1))]
      .filter((word, i, all) => kind in SEEN_STATES && all.indexOf(word) === i && !declared.some(([w]) => w === word))
      .sort();
    const words = [
      ...declared.map(([word, tone]) => ({ word, declared: true, declared_tone: tone, category_tone: null })),
      ...undeclared.map((word) => ({ word, declared: false, declared_tone: null, category_tone: category(word) })),
    ].map(({ word, declared, declared_tone, category_tone }) => {
      const mine = yours(word);
      const fallback = declared ? declared_tone : category_tone;
      const tone: Tone | null = mine === null ? fallback : mine === "none" ? null : mine;
      // Jira's ticket reads on to its status category, so every seen status's default is the category's, none too.
      const origin = mine !== null ? "yours" : declared ? "adapter" : kind === "ticket" ? "category" : "unset";
      return { word, declared, declared_tone, category_tone, yours: mine, tone, origin } as const;
    });
    // Jira's ticket reads on to its status category; no other kind does.
    return { kind, words, has_category: kind === "ticket" };
  });
}

/** `?fake-long-paths`' renderers: long names, and programs deep under folders with spaces, quoted as a person writes them. */
export const LONG_RENDERERS: UserRenderer[] = [
  {
    id: "orchestra",
    name: "Orchestra score renderer for the payments team's sequence diagrams",
    command: String.raw`"C:\Program Files\Some Vendor\Orchestra Renderer 2026\bin\orchestra-render.exe" --profile "C:\Users\someone with a long name\AppData\Roaming\Orchestra Renderer\profiles\payments team default.json" --format svg --width 1600 --height 900 --theme "payments team dark" --font "C:\Windows\Fonts\Cascadia Code.ttf"`,
    // Ten patterns and five fences (the renderers-columns pass, 2026-11-20): Settings › Renderers holds each list to one line.
    patterns: ["*.rs", "*.orchestra", "*.orc", "*.orc.json", "*.score.yaml", "docs/sequence/*.seq", "docs/architecture/payments team/*.puml", "*.mscgen", "*.msc", "flows/**/*.flow"],
    fences: ["orchestra", "orchestra-score", "sequence-diagram", "payments-sequence", "msc"],
    input: "text",
    output: "svg",
    timeout_secs: 10,
    diff: false,
  },
  {
    id: "orchestra-mac",
    name: "Orchestra on the Mac",
    command: `"/Users/someone with a long name/Library/Application Support/Orchestra Renderer/2026/bin/orchestra-render" --theme "/Users/someone with a long name/Library/Application Support/Orchestra Renderer/themes/a long theme name.json"`,
    patterns: ["*.rs"],
    fences: [],
    input: "text",
    output: "svg",
    timeout_secs: 10,
    diff: false,
  },
];

const LONG_STEP: CommandStep = {
  id: "orchestra-decode",
  name: "Orchestra decode",
  command: String.raw`"C:\Program Files\Some Vendor\Orchestra Renderer 2026\bin\orchestra-decode.exe" --profile "C:\Users\someone with a long name\AppData\Roaming\Orchestra Renderer\profiles\payments team default.json"`,
  timeout_secs: 10,
};

/**
 * `?fake-long-paths`' defaults and pipeline (the renderers-columns pass, 2026-11-20): a pattern that is a deep path with
 * spaces, through a pipeline with a long name and five steps, the default for eight patterns, none of them a file in the
 * fixture, so no file opens differently.
 */
const LONG_PIPELINE: NamedPipeline = {
  id: "orchestra-scores",
  name: "Decode, unpack and prettify the payments team's orchestra scores",
  steps: [{ step: "base64_decode" }, { step: "gunzip" }, { step: "command", id: "orchestra-decode" }, { step: "pretty", format: "json" }, { step: "command", id: "upper" }],
};
const LONG_DEFAULTS: RendererDefault[] = [
  { pattern: "docs/architecture/sequence diagrams/payments team/**/*.orchestra.json", renderer: "command:orchestra", pipeline: "orchestra-scores" },
  ...["*.orc.b64", "*.orc.gz", "*.score.b64", "scores/**/*.b64", "flows/**/*.orc.gz", "docs/scores/*.gz", "archive/2025/**/*.orc.b64"].map((pattern) => ({
    pattern,
    renderer: "",
    pipeline: "orchestra-scores",
  })),
];

/** This feature's commands. */
export function handlers(params: URLSearchParams = new URLSearchParams()): Handlers {
  let passive = true;
  const toneOverrides = new Map<string, ToneChoice>();
  // `?fake-tone-override` (#2469): one word is already yours, so the share export draws *State colours*.
  if (params.has("fake-tone-override")) toneOverrides.set("ticket\u0000Blocked", "warn");
  // `?fake-pages-kept-open=<n>` starts *Pages kept open* at n (the keep-alive budget, #2250).
  const keptAsked = new URLSearchParams(globalThis.location?.search).get("fake-pages-kept-open");
  /** *Smooth scrolling on 120 Hz displays*: offered here as on the Mac, on until set. */
  let smooth = true;
  let keptOpen = keptAsked === null ? 5 : Math.min(15, Math.max(0, Math.round(Number(keptAsked)) || 0));
  let monitoring: MonitoringSettings = { sample_retention_days: 30, response_time_warn_ms: 2000 };
  let schedule: BackupSchedule = { enabled: true, hour: 2, minute: 0, keep: 14 };
  const taken = todayAt(2, 0);
  const MB = 1024 * 1024;
  /** Where this run's archives are. */
  const backupDir = params.has("fake-long-paths") ? LONG_DIRECTORY : DIRECTORY;
  const archives: (BackupRecord & { share?: boolean })[] = [record(taken, 48 * MB, backupDir)];
  for (const back of [1, 2, 3]) {
    const earlier = new Date(taken.getTime() - back * 86_400_000);
    archives.push(record(earlier, 47 * MB - back * 200_000, backupDir));
  }
  // `?fake-long-paths` (#2518): a backup and a share export named at length, so the restore and import dialogs hold them.
  if (params.has("fake-long-paths")) {
    archives.push({ ...record(new Date(taken.getTime() - 9 * 86_400_000), 46 * MB), file: `${LONG_DIRECTORY}\\knobas-backup-of-the-payments-team-laptop-before-the-move-2026-11-17-0200.knobas` });
    archives.push({ ...record(taken, 3 * MB), file: `${LONG_DIRECTORY}\\knobas-share-export-for-the-new-colleagues-in-payments-2026-11-26.knobas`, share: true });
  }

  const status = (): BackupStatus => {
    const next = todayAt(schedule.hour, schedule.minute);
    if (next.getTime() <= Date.now()) next.setDate(next.getDate() + 1);
    return {
      schedule,
      directory: backupDir,
      last: archives[0] ?? null,
      next_due_at: schedule.enabled ? next.toISOString() : null,
      archives: archives.slice(0, Math.max(1, schedule.keep)).map((made) => ({
        file: made.file,
        bytes: made.bytes,
        share: made.share === true,
      })),
    };
  };

  let renderers: UserRenderer[] = [
    { id: "cat", name: "Cat", command: "cat", patterns: ["*.cat.html"], fences: ["cat"], input: "text", output: "html", timeout_secs: 10, diff: false },
  ];

  // `?fake-long-paths` (the render-as pass, 2026-11-19): two renderers of `*.rs` whose names and programs are long, one on
  // Windows and one on a Mac, with spaces, so a layout check holds *Render as*, the file view and Settings › Renderers to
  // their boxes. The fake runs neither, so each fails with its command line on stderr.
  if (params.has("fake-long-paths")) renderers.push(...LONG_RENDERERS);

  // The default renderer per file pattern (#2263): none until one is made.
  let defaults: RendererDefault[] = [];

  // #2265: one command step, `tr a-z A-Z`, and no named pipeline until one is saved.
  let steps: CommandStep[] = [{ id: "upper", name: "Upper", command: "tr a-z A-Z", timeout_secs: 10 }];
  if (params.has("fake-long-paths")) steps.push(LONG_STEP);
  let pipelines: NamedPipeline[] = [];
  // *Run pipelines on diffs* (#2270): on until set.
  let diffPipelinesOn = true;
  // `?fake-diff-pipeline` (#2270): `*.json.b64` opens, and diffs, through a saved pipeline.
  if (params.has("fake-diff-pipeline")) {
    pipelines = [{ id: "base64-json", name: "Base64 JSON", steps: [{ step: "base64_decode" }, { step: "pretty", format: "json" }] }];
    defaults = [{ pattern: "*.json.b64", renderer: "", pipeline: "base64-json" }];
  }
  // `?fake-open-with` (#2983): *Decode payload*, base64 then the JSON view, saved by its name alone.
  if (params.has("fake-open-with")) pipelines = [...pipelines, { id: "decode-payload", name: "Decode payload", steps: [{ step: "base64_decode" }], end: "json" }];
  if (params.has("fake-long-paths")) {
    pipelines = [...pipelines, LONG_PIPELINE];
    defaults = [...defaults, ...LONG_DEFAULTS];
  }
  const idOf = (name: string, i: number, kind: string) => name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || `${kind}-${i + 1}`;

  return {
    command_steps: () => steps,
    set_command_steps: (args) => {
      steps = (args["steps"] as CommandStepDraft[]).map((d, i) => ({
        id: d.id ?? idOf(d.name, i, "step"),
        name: d.name.trim(),
        command: d.command.trim(),
        timeout_secs: d.timeout_secs ?? 10,
      }));
      return steps;
    },
    named_pipelines: () => pipelines,
    set_named_pipelines: (args) => {
      pipelines = (args["pipelines"] as NamedPipelineDraft[]).map((d, i) => ({
        id: d.id ?? idOf(d.name, i, "pipeline"),
        name: d.name.trim(),
        steps: d.steps,
        ...(d.fields != null && d.fields.length > 0 ? { fields: d.fields } : {}),
        // The renderer it ends in (#2983), as the backend keeps it: trimmed, none where empty.
        ...(d.end != null && d.end.trim() !== "" ? { end: d.end.trim() } : {}),
      }));
      return pipelines;
    },
    diff_pipelines: () => diffPipelinesOn,
    set_diff_pipelines: (args) => (diffPipelinesOn = args["on"] as boolean),
    renderer_defaults: () => defaults,
    set_renderer_defaults: (args) => {
      defaults = (args["defaults"] as RendererDefault[]).map((d) => ({ pattern: d.pattern.trim(), renderer: d.renderer.trim(), pipeline: d.pipeline?.trim() || null, ...(d.scope?.trim() ? { scope: d.scope.trim() } : {}) }));
      return defaults;
    },
    user_renderers: () => renderers,
    set_user_renderers: (args) => {
      const drafts = args["renderers"] as UserRendererDraft[];
      renderers = drafts.map((d, i) => ({
        id: d.id ?? (d.name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || `renderer-${i + 1}`),
        name: d.name.trim(),
        command: d.command.trim(),
        patterns: d.patterns,
        fences: d.fences.map((f) => f.toLowerCase()),
        input: d.input,
        output: d.output,
        timeout_secs: Math.min(120, Math.max(1, d.timeout_secs ?? 10)),
        diff: d.diff,
      }));
      return renderers;
    },
    run_renderer: (args) => {
      const saved = renderers.find((r) => r.id === args["id"]);
      if (!saved) throw { code: "invalid", message: `'${String(args["id"])}' is not one of your renderers: see Settings › Renderers` };
      const content = args["content"] as RenderContent;
      if (saved.command !== "cat") return { outcome: "failed", status: 127, stderr: `the dev fake runs only cat, not ${saved.command}\n` };
      const body = content.kind === "text" ? content.text : atob(content.base64);
      return saved.output === "image" ? { outcome: "drawn", output: "image", body: `data:image/svg+xml;base64,${btoa(body)}` } : { outcome: "drawn", output: saved.output, body };
    },
    pages_kept_open: () => keptOpen,
    set_pages_kept_open: (args) => {
      keptOpen = Math.min(15, Math.max(0, Math.round(Number(args["count"]))));
      return keptOpen;
    },
    smooth_scrolling: () => smooth,
    // A machine's families: the monospace ones first, as the backend sorts them, among them an installed Cascadia Mono
    // that is not the bundled one (2026-11-21: listed as "Cascadia Mono (installed)" with its version).
    installed_fonts: () => [
      { family: "Cascadia Mono", monospace: true, serif: false, narrows: false, x_height: 0.518, version: "2407.024" },
      { family: "Fira Code", monospace: true, serif: false, narrows: false, x_height: 0.537, version: "6.002" },
      { family: "Menlo", monospace: true, serif: false, narrows: false, x_height: 0.547, version: "6.0d1e1" },
      { family: "Arial", monospace: false, serif: false, narrows: false, x_height: 0.519, version: null },
      { family: "Georgia", monospace: false, serif: true, narrows: false, x_height: 0.481, version: null },
      { family: "Skia", monospace: false, serif: false, narrows: true, x_height: 0.531, version: null },
    ],
    set_smooth_scrolling: (args) => {
      smooth = args["on"] === true;
      return smooth;
    },
    passive_attribution: () => passive,
    set_passive_attribution: (args) => {
      passive = args["enabled"] === true;
      return passive;
    },
    state_colours: () => stateColours(toneOverrides),
    set_tone_override: (args) => {
      toneOverrides.set(`${String(args["kind"])}\u0000${String(args["word"]).trim()}`, args["tone"] as ToneChoice);
      return stateColours(toneOverrides);
    },
    clear_tone_overrides: (args) => {
      const kind = String(args["kind"]);
      const word = args["word"];
      for (const key of [...toneOverrides.keys()]) {
        if (key === `${kind}\u0000${String(word)}` || (word === null && key.startsWith(`${kind}\u0000`))) toneOverrides.delete(key);
      }
      return stateColours(toneOverrides);
    },
    monitoring_settings: () => monitoring,
    set_monitoring_settings: (args) => {
      const next = args["settings"] as MonitoringSettings;
      if (!(next.sample_retention_days >= 1) || !(next.response_time_warn_ms >= 0)) {
        throw { code: "invalid", message: "retention must be at least 1 day", source_id: null };
      }
      monitoring = next;
      return monitoring;
    },
    backup_status: () => status(),
    backup_now: () => {
      const made = record(new Date(), 48 * MB + 100_000, backupDir);
      archives.unshift(made);
      return made;
    },
    set_backup_schedule: (args) => {
      schedule = args["schedule"] as BackupSchedule;
      return status();
    },
    open_backup_folder: () => null,
  };
}
