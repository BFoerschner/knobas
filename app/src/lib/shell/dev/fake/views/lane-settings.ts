/**
 * `?fake-ipc`: a lane's settings (spec #2870, #2872), as the fixture's 1.15.0 build draws a lane's *Settings* tab
 * (`crates/knobas-wasm-fixture/src/lane_settings.rs`): on a lane's own address (`scope=<lane>`), the head's third tab,
 * read at a minute's pace, a *form* block targeting the lane's item with its key (read-only), its name, a note, a speed
 * limit (a number, `km/h` beside it), a mode (a choice) and night shifts (on/off), saved by the source action
 * {@link SAVE_LANE}. A save the fake's queue sends ({@link fakeLaneSave}) keeps the new settings, so the next read
 * shows them, and refuses a speed limit that is no number (an empty one is none), a mode with no option, a blank name
 * and a field the form doesn't draw, as the fixture does. Its *Test* ({@link TEST_LANE}, #2874) is sent directly
 * ({@link fakeLaneTest}): it refuses a speed limit over 40 with the fixture's reason, takes anything else with its line,
 * and keeps nothing.
 */
import type { DirectAction, ViewBlock } from "../../../../ipc/entity";
import type { DirectReply } from "../../../../ipc/sources";
import { keyOf } from "../../../../time/format";
import { keepSeed } from "../../fake-seed";

/** The value of `tab` that opens a lane's *Settings* tab. */
export const SETTINGS_TAB = "settings";

/** The source action a lane's *Save* queues. */
export const SAVE_LANE = "save_lane_settings";

/** The source action a lane's *Test* sends directly, a check (#2874). */
export const TEST_LANE = "test_lane_settings";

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

/** What the fixture's kept memory holds of each lane's settings, once a save landed. */
const KEPT = new Map<string, Settings>();
keepSeed(KEPT);

const settingsOf = (lane: string): Settings | undefined => KEPT.get(lane) ?? FIRST[lane];

/** The *form* of lane `lane`'s settings on source `sourceId`; `null` for no lane of the yard. */
export function laneForm(sourceId: string, lane: string): ViewBlock | null {
  const settings = settingsOf(lane);
  if (settings === undefined) return null;
  return {
    type: "form",
    item: `${sourceId}:lane-${lane}`,
    title: "Lane settings",
    fields: [
      { id: "key", label: "Key", read_only: true, description: "What the yard calls the lane; it never changes.", kind: { type: "text", value: `lane-${lane}` } },
      { id: "name", label: "Name", kind: { type: "text", value: settings.name } },
      { id: "note", label: "Note", description: "Shown to whoever works the lane.", kind: { type: "long_text", value: settings.note } },
      { id: "speed", label: "Speed limit", hint: "km/h", kind: { type: "number", value: settings.speed } },
      { id: "mode", label: "Mode", kind: { type: "choice", value: settings.mode, options: MODES.map(([value, label]) => ({ value, label })) } },
      { id: "night", label: "Night shifts", description: "The lane runs between 22:00 and 06:00 too.", kind: { type: "on_off", value: settings.night } },
    ],
    save: { id: SAVE_LANE },
    test: { id: TEST_LANE },
  };
}

/** The fixture's reason for refusing `fields` over `settings`, or the settings they make. */
function saved(settings: Settings, fields: Record<string, string>): Settings | string {
  const next = { ...settings };
  for (const [id, value] of Object.entries(fields)) {
    if (id === "name") {
      if (value.trim() === "") return "a lane's name can't be blank";
      next.name = value;
    } else if (id === "note") next.note = value;
    else if (id === "speed") {
      // Empty is no limit, as a form's number holds none (clause 46).
      if (value.trim() !== "" && !Number.isFinite(Number(value.trim()))) return `the speed limit "${value}" is no number`;
      next.speed = value.trim();
    } else if (id === "mode") {
      if (!MODES.some(([mode]) => mode === value)) return `a lane has no mode "${value}"`;
      next.mode = value;
    } else if (id === "night") {
      if (value !== "true" && value !== "false") return `night shifts are "true" or "false", not "${value}"`;
      next.night = value === "true";
    } else return `a lane's settings have no field "${id}"`;
  }
  return next;
}

/** A lane's *Save* (#2872): what landing it keeps, or the fixture's reason; `null` for a write that is no lane's save. */
export function fakeLaneSave(op: { entity?: string; id?: string; fields?: Record<string, string> } | undefined): { apply: () => void } | { refused: string } | null {
  if (op?.id !== SAVE_LANE || op.entity === undefined) return null;
  const lane = keyOf(op.entity).replace(/^lane-/, "");
  const settings = settingsOf(lane);
  if (settings === undefined) return { refused: `the yard has no lane "${op.entity}"` };
  const next = saved(settings, op.fields ?? {});
  return typeof next === "string" ? { refused: next } : { apply: () => KEPT.set(lane, next) };
}

/**
 * A source action sent directly to the yard (#2874), as the fixture answers one: a lane's *Test* refuses a speed limit
 * over 40 km/h (or one that is no number) with its reason and takes anything else with its line, keeping nothing; any
 * other action is refused by name, nothing sent, as the backend refuses one the descriptor does not declare direct.
 */
export function fakeLaneTest(action: DirectAction): DirectReply {
  const source = action.entity.slice(0, action.entity.indexOf(":"));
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
