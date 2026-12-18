/**
 * `?fake-ipc`: a lane's settings (spec #2870, #2872), as the fixture's 1.15.0 build draws a lane's *Settings* tab
 * (`crates/knobas-wasm-fixture/src/lane_settings.rs`): on a lane's own address (`scope=<lane>`), the head's third tab,
 * read at a minute's pace, a *form* block targeting the lane's item with its key (read-only), its name, a note, a speed
 * limit (a number, `km/h` beside it), a mode (a choice), night shifts (on/off) and a gate code (a secret, #2875), saved
 * by the source action
 * {@link SAVE_LANE}. A save or a revert the fake's queue sends ({@link fakeLaneSave}) keeps the new settings, so the
 * next read shows them. A save refuses a speed limit that is no number (an empty one is none), a mode with no option, a
 * blank name and a field the form doesn't draw, as the fixture does. Its *Test* ({@link TEST_LANE}, #2874) is sent
 * directly ({@link fakeLaneDirect}): it refuses a speed limit over 40 with the fixture's reason, takes anything else with
 * its line, and keeps nothing. A *Save* that changes the gate code is sent directly too ({@link fakeLaneDirect}, #2875):
 * it refuses what a queued save refuses, and a blank code, with the fixture's reason; done, it keeps the code where
 * nothing is drawn from it, says only that one is set, and notes *Gate code changed* in the newest version.
 *
 * Beside the form, the lane's history (#2876, {@link laneSettings}): a table of its versions in a side panel, newest
 * first, the newest marked current, and *Revert…* ({@link REVERT_LANE}) on each earlier one, asking in the fixture's
 * sentence. A landed save or revert keeps its settings as a new version.
 *
 * **The settings change by the clock now and then** (#2873), so a test sees a field change under an edit: from each
 * hour's 40th minute to its 45th a lane is under inspection ({@link INSPECTION}), its note says so and its night shifts
 * are on, until a save or a revert lands in that time. A save keeps what the form drew with its changed fields set. The
 * inspection is drawn on the form only: it is no version of the lane's history.
 */
import type { DirectAction, DirectField, FormField, TableRow, ViewAction, ViewBlock } from "../../../../ipc/entity";
import type { DirectReply } from "../../../../ipc/sources";
import { LABELS_FIELD, READ_FIELD, valuesAsRead } from "../../../../tf/blocks/form";
import { keyOf } from "../../../../time/format";
import { keepSeed } from "../../fake-seed";

/** The value of `tab` that opens a lane's *Settings* tab. */
export const SETTINGS_TAB = "settings";

/** The view-state key that previews an earlier version in a lane's *Settings* form (#3019). */
export const VERSION_KEY = "version";

/** The source action a lane's *Save* queues. */
export const SAVE_LANE = "save_lane_settings";

/** The source action a lane's *Test* sends directly, a check (#2874). */
export const TEST_LANE = "test_lane_settings";

/** The source action a version's *Revert…* queues (#2876). */
export const REVERT_LANE = "revert_lane_settings";

/** The *Settings* tab, on a lane's own address only. */
export const SETTINGS_TAB_OF = { name: "Settings", key: "tab", value: SETTINGS_TAB };

interface Settings {
  name: string;
  note: string;
  speed: string;
  mode: string;
  night: boolean;
}

const MODES: [string, string][] = [
  ["steady", "Steady"],
  ["rush", "Rush hours"],
  ["quiet", "Quiet"],
];

/** Each lane's first settings, before any save, by its key. */
const FIRST: Readonly<Record<string, Settings>> = {
  reefer: { name: "Reefer lane", note: "", speed: "25", mode: "steady", night: false },
  feeder: { name: "Feeder lane", note: "", speed: "40", mode: "rush", night: false },
  rail: { name: "Rail lane", note: "", speed: "15", mode: "quiet", night: true },
};

/** The lanes whose gate code is set before any save (#2875). */
const GATED = new Set(["reefer"]);

/** Each lane's gate code a direct save kept, by its key: nothing the fake draws holds it (#2875). */
const GATES = new Map<string, string>();
keepSeed(GATES);

/** Whether lane `lane` has a gate code set. */
const gateSet = (lane: string): boolean => GATED.has(lane) || GATES.has(lane);

/** What the fixture's kept memory holds of each lane's settings, once a save landed. */
const KEPT = new Map<string, Settings>();

/** When each lane's last save landed, by its key. */
const SAVED = new Map<string, number>();
keepSeed(KEPT, SAVED);

/** The inspection's note, and the minutes of each hour it lasts, from and to. */
export const INSPECTION = { note: "Under inspection", from: 40, to: 45 } as const;

/** When the inspection under way at `now` began, or `null` while none is. */
function inspectionAt(now: number): number | null {
  const at = new Date(now);
  if (at.getMinutes() < INSPECTION.from || at.getMinutes() >= INSPECTION.to) return null;
  return new Date(at.getFullYear(), at.getMonth(), at.getDate(), at.getHours(), INSPECTION.from).getTime();
}

/** Lane `lane`'s settings as kept: its last save or revert, else its first ones. */
const storedOf = (lane: string): Settings | undefined => KEPT.get(lane) ?? FIRST[lane];

/** Lane `lane`'s settings as the form draws them at `now`: an inspection under way since no save or revert shows. */
function settingsOf(lane: string, now: number = Date.now()): Settings | undefined {
  const settings = storedOf(lane);
  const since = inspectionAt(now);
  if (settings === undefined || since === null || (SAVED.get(lane) ?? -Infinity) >= since) return settings;
  return { ...settings, note: INSPECTION.note, night: true };
}

/**
 * One version of a lane's settings (#2876): its number, when it was kept, the version it reverts to, its settings, and
 * whether its gate code changed in it (#2875), never the code.
 */
interface Version {
  number: number;
  at: string | null;
  from: number | null;
  settings: Settings;
  gate?: boolean;
}

/** The versions the fixture keeps of each lane, oldest first, once a save or a revert landed: every one. */
const VERSIONS = new Map<string, Version[]>();
keepSeed(VERSIONS);

const same = (one: Settings, other: Settings): boolean => JSON.stringify(one) === JSON.stringify(other);

/**
 * Lane `lane`'s versions, oldest first: those kept, else its first settings as version 1; and where its settings
 * changed on the source past them, those as the newest version, as the fixture's `History::of`.
 */
function historyOf(lane: string): Version[] | undefined {
  const settings = storedOf(lane);
  const first = FIRST[lane];
  if (settings === undefined || first === undefined) return undefined;
  const kept = VERSIONS.get(lane) ?? [{ number: 1, at: null, from: null, settings: first }];
  const newest = kept.at(-1)!;
  return same(newest.settings, settings) ? kept : [...kept, { number: newest.number + 1, at: null, from: null, settings }];
}

/**
 * Keeps `settings` as lane `lane`'s settings and its newest version, reverting to version `from` where one is named,
 * noting the gate code changed where `gate` says so.
 */
function keep(lane: string, settings: Settings, from: number | null, gate = false): void {
  const versions = historyOf(lane) ?? [];
  const number = (versions.at(-1)?.number ?? 0) + 1;
  KEPT.set(lane, settings);
  // An inspection under way draws over it no more (#2873).
  SAVED.set(lane, Date.now());
  VERSIONS.set(lane, [...versions, { number, at: new Date().toISOString(), from, settings, ...(gate ? { gate } : {}) }]);
}

/**
 * Setting by setting, in the form's order: its field id, its label, its value as the form holds it (on/off as `"true"` or
 * `"false"`), and its value in words, as the history says it, as the fixture's `SETTINGS`. The one place a label is
 * written: the form, the history and a moved save's refusal all read it here.
 */
const SETTINGS: [keyof Settings, string, (settings: Settings) => string, (settings: Settings) => string][] = [
  ["name", "Name", (one) => one.name, (one) => one.name],
  ["note", "Note", (one) => one.note, (one) => one.note],
  ["speed", "Speed limit", (one) => one.speed, (one) => one.speed],
  ["mode", "Mode", (one) => one.mode, (one) => modeOptions().find(([mode]) => mode === one.mode)?.[1] ?? one.mode],
  ["night", "Night shifts", (one) => String(one.night), (one) => (one.night ? "on" : "off")],
];

/** The gate code's label (#2875), which no {@link SETTINGS} row holds: it has no value to show. */
const GATE_LABEL = "Gate code";

/** Setting `id`'s label, from {@link SETTINGS}. */
const label = (id: keyof Settings): string => SETTINGS.find(([one]) => one === id)?.[1] ?? "";

/**
 * What changed from `before` to `after`, each changed field as *Label value*, the value it took, and *Gate code changed*
 * where `gate` says so, as the fixture's `changes`.
 */
function changes(before: Settings | undefined, after: Settings, gate = false): string {
  if (before === undefined) return "First settings";
  const said = SETTINGS.filter(([id]) => before[id] !== after[id]).map(([, label, , say]) => `${label} ${say(after) || "nothing"}`);
  if (gate) said.push(`${GATE_LABEL} changed`);
  return said.length === 0 ? "Nothing changed" : said.join("; ");
}

/** What stands under a version's name: `current` on the newest, and the version a revert went back to. */
function secondOf(current: boolean, from: number | null): string | null {
  const back = from === null ? null : `back to version ${from}`;
  return current ? (back === null ? "current" : `current, ${back}`) : back;
}

/** Whether the gate code changed in any version strictly after `number` (#3019). */
const gateChangedAfter = (versions: readonly Version[], number: number): boolean => versions.some((v) => v.number > number && v.gate === true);

/** The table of lane `lane`'s versions on `sourceId`, newest first, as the fixture's `history`. */
function historyTable(sourceId: string, lane: string, versions: Version[]): ViewBlock {
  const px = (px: number) => ({ type: "pixels" as const, px });
  const newest = versions.at(-1)!;
  const rows: TableRow[] = versions
    .map((version, n): TableRow => {
      const current = version === newest;
      const revert: ViewAction = {
        write_op: "source_action",
        label: "Revert…",
        fields: [],
        confirm: `Revert ${newest.settings.name} to version ${version.number}? Its settings are set as they were then and kept as version ${newest.number + 1}. Version ${newest.number} stays in the history.`,
        primary: false,
        danger: false,
        entity: null,
        values: { id: REVERT_LANE, version: String(version.number) },
        // A version the lane holds again (a revert went back to it) has nothing to put back.
        disabled: same(version.settings, newest.settings) ? "The lane holds these settings now." : null,
        with_settings: false,
        line_comments: "none",
      };
      const canPreview = !current && (!same(version.settings, newest.settings) || gateChangedAfter(versions, version.number));
      return {
        key: `Version ${version.number}`,
        // A version opens nothing: it is read beside the form.
        path: null,
        entity: `${sourceId}:lane-${lane}`,
        actions: current ? [] : [revert],
        ...(canPreview ? { links: [{ label: "Preview", path: "", state: { scope: [lane], tab: [SETTINGS_TAB], [VERSION_KEY]: [String(version.number)] } }] } : {}),
        cells: [
          { type: "key", key: `Version ${version.number}`, second: secondOf(current, version.from) },
          version.at === null ? null : { type: "instant", at: version.at },
          { type: "text", text: changes(versions[n - 1]?.settings, version.settings, version.gate === true) },
        ],
      };
    })
    .reverse();
  return {
    type: "table",
    columns: [
      { label: "Version", kind: "key", width: px(92) },
      { label: "Saved", kind: "instant", width: px(64) },
      { label: "Changed", kind: "text", width: { type: "wrap", px: 120 } },
    ],
    rows,
    empty: "No version kept.",
    no_match: null,
  } as ViewBlock;
}

/**
 * What lane `lane`'s *Settings* tab draws on `sourceId` after its head (#2876): its history in a side panel beside its
 * form, as the fixture's `lane_settings::tab`; `null` for no lane of the yard. When `preview` names an earlier version,
 * that version's values are proposed in the form (#3019).
 */
export function laneSettings(sourceId: string, lane: string, preview?: string): ViewBlock | null {
  const versions = historyOf(lane);
  if (versions === undefined) return null;
  const newest = versions.at(-1)!;
  const proposed = preview === undefined ? undefined : versions.find((v) => v.number !== newest.number && String(v.number) === preview);
  const form = laneForm(sourceId, lane, proposed === undefined ? undefined : { version: proposed, gateChanged: gateChangedAfter(versions, proposed.number) });
  if (form === null) return null;
  return { type: "side_panel", width: { type: "wrap", px: 440 }, panel: historyTable(sourceId, lane, versions), main: form } as ViewBlock;
}

/** How many options the lane's `mode` choice holds (`?fake-choices=<n>`, #3018); 0 for its own three. */
let formChoices = 0;

/**
 * `?fake-choices=<n>` (#3018): widens the lane form's `mode` choice to `count` options so screenshots and QA can
 * exercise a long choice list on the yard's Settings tab. 0 puts it back to its own three.
 */
export function widenLaneChoices(count: number): void {
  formChoices = count;
}

/** The `mode` choice's options: its own three, plus synthetic entries up to `formChoices` when widened. */
function modeOptions(): [string, string][] {
  if (formChoices <= MODES.length) return MODES;
  const kinds = ["SAP", "SFTP", "HTTPS", "Vault"];
  const extra: [string, string][] = Array.from({ length: formChoices - MODES.length }, (_, i) => {
    const n = String(i + MODES.length + 1).padStart(2, "0");
    return [`mode-${n}`, `Credential ${n} (${kinds[i % kinds.length]} prod)`];
  });
  return [...MODES, ...extra];
}

/** How many fields each lane's form is widened to (`?fake-form=<n>`, #2878); 0 for its own. */
let formFields = 0;

/**
 * `?fake-form=<n>` (#2878): each lane's form widened to `fields` fields for the frame budget, as the fixture's
 * `"form_fields"` (`lane_settings::widen`): after its own, a text field a bay naming the crane that works it, which moves
 * on every two seconds, so each read lands on every bay. The tab then reads at that pace ({@link laneSettingsPace}), so
 * reads land while the reader types; the fixture's tab keeps its minute, since the keys budget wants no read. 0 puts
 * the form back as it was.
 */
export function widenLaneForms(fields: number): void {
  formFields = fields;
}

/** The pace a lane's *Settings* tab names: a minute, or two seconds while its form is widened. */
export function laneSettingsPace(): "1m" | "2s" {
  return formFields > 0 ? "2s" : "1m";
}

/** The bays a form of `own` fields is widened by, from 1, with the crane each names at `now`. */
function bays(own: number, now: number): FormField[] {
  const turn = Math.floor(now / 2_000) % 12;
  return Array.from({ length: Math.max(0, formFields - own) }, (_, n) => ({
    id: `bay-${n + 1}`,
    label: `Bay ${n + 1}`,
    kind: { type: "text", value: `crane ${((n + 1 + turn) % 12) + 1}` },
  }));
}

/** The bays of the widened form, by id: a save takes their values and keeps nothing of them. */
function bayIds(): Set<string> {
  const own = laneFormOwn("", "reefer")?.fields.length ?? 0;
  return new Set(bays(own, 0).map((bay) => bay.id));
}

/** The *form* of lane `lane`'s settings on source `sourceId`; `null` for no lane of the yard. */
export function laneForm(sourceId: string, lane: string, preview?: { version: Version; gateChanged: boolean }): ViewBlock | null {
  const form = laneFormOwn(sourceId, lane, preview);
  return form === null ? null : { ...form, fields: [...form.fields, ...bays(form.fields.length, Date.now())] };
}

/** The *form* of lane `lane`'s settings with its own fields alone. */
function laneFormOwn(sourceId: string, lane: string, preview?: { version: Version; gateChanged: boolean }): Extract<ViewBlock, { type: "form" }> | null {
  const settings = settingsOf(lane);
  if (settings === undefined) return null;
  const target = preview?.version.settings;
  return {
    type: "form",
    item: `${sourceId}:lane-${lane}`,
    title: "Lane settings",
    ...(preview === undefined
      ? {}
      : {
          proposal: {
            from: `The values of version ${preview.version.number}.`,
            dismiss: { scope: [lane], tab: [SETTINGS_TAB] },
            ...(preview.gateChanged ? { unchanged_secrets: ["gate"] } : {}),
          },
        }),
    fields: [
      { id: "key", label: "Key", read_only: true, description: "What the yard calls the lane; it never changes.", kind: { type: "text", value: `lane-${lane}` } },
      { id: "name", label: label("name"), kind: { type: "text", value: settings.name, ...(target !== undefined && target.name !== settings.name ? { proposed: target.name } : {}) } },
      { id: "note", label: label("note"), description: "Shown to whoever works the lane.", kind: { type: "long_text", value: settings.note, ...(target !== undefined && target.note !== settings.note ? { proposed: target.note } : {}) } },
      { id: "speed", label: label("speed"), hint: "km/h", kind: { type: "number", value: settings.speed, ...(target !== undefined && target.speed !== settings.speed ? { proposed: target.speed } : {}) } },
      { id: "mode", label: label("mode"), kind: { type: "choice", value: settings.mode, options: modeOptions().map(([value, label]) => ({ value, label })), ...(target !== undefined && target.mode !== settings.mode ? { proposed: target.mode } : {}) } },
      { id: "night", label: label("night"), description: "The lane runs between 22:00 and 06:00 too.", kind: { type: "on_off", value: settings.night, ...(target !== undefined && target.night !== settings.night ? { proposed: target.night } : {}) } },
      { id: "gate", label: GATE_LABEL, description: "What opens the lane's gate. The yard never sends it back.", kind: { type: "secret", set: gateSet(lane) } },
    ],
    save: { id: SAVE_LANE },
    test: { id: TEST_LANE },
  };
}

/** The fixture's reason for refusing `fields` over `settings`, or the settings they make. */
function saved(settings: Settings, fields: Record<string, string>): Settings | string {
  const next = { ...settings };
  const widened = bayIds();
  for (const [id, value] of Object.entries(fields)) {
    // The yard moves its cranes itself (#2878); the values as read (#2935) and the labels (#2967) are knobas's. The app
    // drops the labels before an adapter's `write`; this fake has no host between, so it steps over them here.
    if (widened.has(id) || id === READ_FIELD || id === LABELS_FIELD) continue;
    if (id === "name") {
      if (value.trim() === "") return "a lane's name can't be blank";
      next.name = value;
    } else if (id === "note") next.note = value;
    else if (id === "speed") {
      // Empty is no limit, as a form's number holds none (clause 46).
      if (value.trim() !== "" && !Number.isFinite(Number(value.trim()))) return `the speed limit "${value}" is no number`;
      next.speed = value.trim();
    } else if (id === "mode") {
      if (!modeOptions().some(([mode]) => mode === value)) return `a lane has no mode "${value}"`;
      next.mode = value;
    } else if (id === "night") {
      if (value !== "true" && value !== "false") return `night shifts are "true" or "false", not "${value}"`;
      next.night = value === "true";
    } else return `a lane's settings have no field "${id}"`;
  }
  return next;
}

/** What a queued write's source answers where it moved under it (`SourceError::Moved`): held, with both. */
export interface Moved {
  moved: { base: string; current: string };
}

/** What the fake yard answers a queued source action: landing it, its refusal, or, for a moved save, both sides. */
export type YardAnswer = { apply: () => void } | { refused: string } | Moved;

/**
 * Where a queued *Save*'s changed field holds neither its value as read nor the one to store (#2935), as the fixture
 * refuses it through `WriteOp::moved_since_read`: `current` each such field as *Label: value now*, by id, and `base` every
 * changed field's value now under its id; `null` where none moved or the save carries no values as read.
 */
function movedSinceRead(settings: Settings, fields: Record<string, string>): Moved | null {
  const read = valuesAsRead(fields);
  if (read === null) return null;
  const lines: string[] = [];
  const now: Record<string, string> = {};
  for (const id of Object.keys(read).sort()) {
    const setting = SETTINGS.find(([one]) => one === id);
    now[id] = setting === undefined ? read[id]! : setting[2](settings);
    if (setting !== undefined && now[id] !== read[id] && now[id] !== fields[id]) lines.push(`${setting[1]}: ${now[id]}`);
  }
  return lines.length === 0 ? null : { moved: { base: JSON.stringify(now), current: lines.join("\n") } };
}

/**
 * A lane's *Save* (#2872) or a version's *Revert…* (#2876): what landing it keeps, the fixture's reason, or, for a save
 * made against a value the lane no longer holds (#2935), the lane's values now; `null` for a write that is neither.
 */
export function fakeLaneSave(op: { entity?: string; id?: string; fields?: Record<string, string> } | undefined): YardAnswer | null {
  if ((op?.id !== SAVE_LANE && op?.id !== REVERT_LANE) || op.entity === undefined) return null;
  const lane = keyOf(op.entity).replace(/^lane-/, "");
  const settings = settingsOf(lane);
  if (settings === undefined) return { refused: `the yard has no lane "${op.entity}"` };
  if (op.id === REVERT_LANE) return fakeRevert(lane, op.fields?.["version"] ?? "");
  const moved = movedSinceRead(settings, op.fields ?? {});
  if (moved !== null) return moved;
  const next = saved(settings, op.fields ?? {});
  return typeof next === "string" ? { refused: next } : { apply: () => keep(lane, next, null) };
}

/** A version's *Revert…* (#2876): its settings kept as the newest version, or the fixture's reason. */
function fakeRevert(lane: string, number: string): { apply: () => void } | { refused: string } {
  const versions = historyOf(lane) ?? [];
  const version = versions.find((one) => String(one.number) === number);
  if (version === undefined) return { refused: `lane ${lane} keeps no version "${number}"` };
  if (same(version.settings, storedOf(lane)!)) return { refused: `version ${number} is lane ${lane}'s settings already` };
  return { apply: () => keep(lane, version.settings, version.number) };
}

/**
 * A source action sent directly to the yard (#2874), as the fixture answers one: a lane's *Test* refuses a speed limit
 * over 40 km/h (or one that is no number) with its reason and takes anything else with its line, keeping nothing; its
 * *Save* where the gate code changed (#2875) keeps what a queued save would and the code, or refuses with the fixture's
 * reason; any other action is refused by name, nothing sent, as the backend refuses one the descriptor does not declare
 * direct.
 */
export function fakeLaneDirect(action: DirectAction): DirectReply {
  const source = action.entity.slice(0, action.entity.indexOf(":"));
  if (action.id === SAVE_LANE) return fakeDirectSave(source, action);
  if (action.id !== TEST_LANE) {
    throw { code: "internal", message: `source: source "${source}" does not declare the source action "${action.id}" as one sent directly, so nothing was sent`, source_id: source };
  }
  const lane = keyOf(action.entity).replace(/^lane-/, "");
  const settings = settingsOf(lane);
  if (settings === undefined) throw { code: "internal", message: `source: the yard has no lane "${keyOf(action.entity)}"`, source_id: source };
  const field = action.fields.find((one) => one.id === "speed");
  const speed = (field?.kind === "plain" ? field.edited : settings.speed).trim();
  if (speed !== "") {
    const limit = Number(speed);
    if (!Number.isFinite(limit)) return { kind: "refused", reason: `the speed limit "${speed}" is no number` };
    if (limit > 40) return { kind: "refused", reason: `${settings.name} can't be set faster than 40 km/h: ${speed} km/h is over it` };
  }
  return { kind: "done", line: { tone: "ok", text: "The yard would take these settings." } };
}

/**
 * Why a direct *Save* whose `fields` were read before `settings`, or the lane's gate code (`gate`: whether one is set
 * now), changed is refused, as the fixture's `moved` says it: the first field whose value as read is no longer the
 * lane's, a secret's being whether one is set (spec #2870: knobas compares nothing for it, the adapter checks inside the
 * action that its target hasn't moved). The key and the bays are not compared: neither is a setting a save writes, and
 * a bay moves on by the yard's own hand. `null` where none moved.
 */
function moved(settings: Settings, fields: readonly DirectField[], gate: boolean): string | null {
  const since = "changed on the yard since the form was read";
  for (const field of fields) {
    if (field.kind === "secret") {
      if (field.id === "gate" && field.set !== gate) return `${GATE_LABEL} ${since}: it is ${gate ? "set" : "not set"} now`;
      continue;
    }
    const setting = SETTINGS.find(([id]) => id === field.id);
    if (setting === undefined) continue;
    const [, label, valueOf] = setting;
    const now = valueOf(settings);
    if (field.read !== now) return `${label} ${since}: it is ${JSON.stringify(now)} now`;
  }
  return null;
}

/**
 * A lane's *Save* sent directly (#2875): refused where the lane moved since the form was read, else the changed fields
 * set as a queued save sets them, and the gate code kept.
 */
function fakeDirectSave(source: string, action: DirectAction): DirectReply {
  const lane = keyOf(action.entity).replace(/^lane-/, "");
  const settings = settingsOf(lane);
  if (settings === undefined) throw { code: "internal", message: `source: the yard has no lane "${keyOf(action.entity)}"`, source_id: source };
  const stale = moved(settings, action.fields, gateSet(lane));
  if (stale !== null) return { kind: "refused", reason: stale };
  const changed: Record<string, string> = {};
  let code: string | null = null;
  for (const field of action.fields) {
    if (field.kind === "secret") {
      if (field.id !== "gate") return { kind: "refused", reason: `a lane's settings have no secret "${field.id}"` };
      code = field.edited;
    } else if (field.kind === "bytes") return { kind: "refused", reason: `a lane's settings hold no loose file "${field.id}"` };
    else if (field.read !== field.edited) changed[field.id] = field.edited;
  }
  if (code !== null && code.trim() === "") return { kind: "refused", reason: "a gate code can't be blank" };
  const next = saved(settings, changed);
  if (typeof next === "string") return { kind: "refused", reason: next };
  if (code !== null) GATES.set(lane, code);
  keep(lane, next, null, code !== null);
  return { kind: "done", line: null };
}
