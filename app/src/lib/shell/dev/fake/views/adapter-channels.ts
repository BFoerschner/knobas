/**
 * The fixture's channels as data (#2796, spec #2784): what the yard's *Channels* tab answers under `?fake-ipc`, shaped
 * as the real fixture's (`crates/knobas-wasm-fixture/src/channels.rs`). A channel is an item of the channel kind under
 * its lane: its state, its reference with its name, its type and direction, the steps that use it and its last error.
 * At the fake's one instant the scheduled channel, `REEFER_PLUG_OUT`, is stopped and `FEEDER_LASH_OUT` has failed a
 * call. A row offers *Start* on a stopped channel, *Stop…* (asks in the fixture's sentence) and *Reset* on a running
 * one; a write the fake's queue sends ({@link fakeChannelAction}) keeps what it did, so the next read shows it.
 */
import type { Size, TableColumn, TableRow, ViewAction, ViewBlock } from "../../../../ipc/entity";
import { keyOf } from "../../../../time/format";
import { keepSeed } from "../../fake-seed";

/** The value of the yard's key `tab` that opens its *Channels* tab. */
export const CHANNELS_TAB = "channels";

interface Channel {
  reference: string;
  name: string;
  /** Its lane's key (`reefer`), which the rail's `scope` names, and its name. */
  lane: string;
  laneName: string;
  kind: string;
  direction: string;
  steps: string[];
}

/** The yard's channels, by lane, as the fixture's `CHANNELS`. */
const CHANNELS: Channel[] = [
  { reference: "REEFER_GATE_IN", name: "Reefer gate events", lane: "reefer", laneName: "Reefer lane", kind: "AS2", direction: "inbound", steps: ["Berth"] },
  { reference: "REEFER_CRANE_OUT", name: "Reefer cranes", lane: "reefer", laneName: "Reefer lane", kind: "REST", direction: "outbound", steps: ["Lift"] },
  { reference: "REEFER_PLUG_OUT", name: "Reefer plugs", lane: "reefer", laneName: "Reefer lane", kind: "MQTT", direction: "outbound", steps: ["Stack"] },
  { reference: "FEEDER_MANIFEST_IN", name: "Feeder manifests", lane: "feeder", laneName: "Feeder lane", kind: "SFTP", direction: "inbound", steps: ["Pick"] },
  { reference: "FEEDER_LASH_OUT", name: "Lashing gangs", lane: "feeder", laneName: "Feeder lane", kind: "REST", direction: "outbound", steps: ["Unlash", "Lash"] },
  { reference: "RAIL_CRANE_OUT", name: "Rail cranes", lane: "rail", laneName: "Rail lane", kind: "REST", direction: "outbound", steps: ["Lift"] },
  { reference: "RAIL_SEAL_OUT", name: "Seal printers", lane: "rail", laneName: "Rail lane", kind: "JMS", direction: "outbound", steps: ["Seal", "Sail"] },
];

/**
 * The channel stopped at the fake's instant, and channels whose last call failed, with their error and instant.
 * A deliberate divergence from the Rust fixture (`channels.rs` carries only `FEEDER_LASH_OUT`): the extra rows span
 * today, yesterday and older days so the 84 px *Failed at* instant column exercises every ladder step under `?fake-page`
 * (#2936).
 */
const STOPS = "REEFER_PLUG_OUT";
const ERRS: Readonly<Record<string, { error: string; at: string }>> = {
  REEFER_CRANE_OUT: { error: "Crane 2 timed out on lift confirm.", at: "2026-12-02T11:45:00Z" },
  FEEDER_MANIFEST_IN: { error: "Manifest checksum did not match.", at: "2026-11-30T20:15:00Z" },
  FEEDER_LASH_OUT: { error: "Lashing gang 3 did not answer within 30 s.", at: "2026-12-01T11:52:00Z" },
  RAIL_CRANE_OUT: { error: "Spreader interlock refused release.", at: "2026-11-04T08:30:00Z" },
  RAIL_SEAL_OUT: { error: "Seal printer 1 out of stock.", at: "2025-09-28T16:40:00Z" },
};

/** What landed channel writes set, by reference: the fixture keeps them in its kept memory. */
const STATES = new Map<string, "running" | "stopped">();
const RESET = new Set<string>();
keepSeed(STATES, RESET);

function stateOf(c: Channel): "running" | "stopped" {
  return STATES.get(c.reference) ?? (c.reference === STOPS ? "stopped" : "running");
}

/** Whether channel `reference` is stopped at the fake's instant, with the writes that landed (#2802). */
export function channelStopped(reference: string): boolean {
  const channel = CHANNELS.find((c) => c.reference === reference);
  return channel !== undefined && stateOf(channel) === "stopped";
}

/** The channels in the fixture's order, by reference: the order a page's banners stand in (#2802). */
export const CHANNEL_ORDER: readonly string[] = CHANNELS.map((c) => c.reference);

/** The lane name and the steps of channel `reference` (#2802), as the fixture's `Channel`. */
export function channelOf(reference: string): { laneName: string; steps: readonly string[] } | undefined {
  return CHANNELS.find((c) => c.reference === reference);
}

function failureOf(c: Channel): { error: string; at: string } | null {
  return RESET.has(c.reference) ? null : (ERRS[c.reference] ?? null);
}

function action(label: string, id: string, fields: Partial<ViewAction> = {}): ViewAction {
  return { write_op: "source_action", label, fields: [], confirm: null, primary: false, danger: false, entity: null, values: { id }, disabled: null, with_settings: false, line_comments: "none", ...fields };
}

/** The writes a channel in its state allows: *Start* a stopped one; *Stop…* (asks, a danger) and *Reset* a running one. */
function actionsOf(c: Channel): ViewAction[] {
  if (stateOf(c) === "stopped") return [action("Start", "start_channel")];
  return [
    action("Stop…", "stop_channel", {
      danger: true,
      confirm: `Stop ${c.reference}? Nothing goes through it until it is started again: a transfer that reaches ${c.steps.join(" or ")} waits for it.`,
    }),
    action("Reset", "reset_channel"),
  ];
}

/**
 * The *Channels* tab's table, as the fixture's `channels::table`: a row per channel of `scope` (a lane's key) or of the
 * whole yard, with a *Lane* column only where the scope is wider than one lane.
 */
export function channelsTable(sourceId: string, scope: string | undefined): ViewBlock {
  const px = (n: number): Size => ({ type: "pixels", px: n });
  const column = (label: string, kind: TableColumn["kind"], width: Size): TableColumn => ({ label, kind, width });
  const wide = scope === undefined;
  const columns: TableColumn[] = [
    column("", "state", px(26)),
    column("Channel", "key", { type: "between", least: 170, most: 230 }),
    ...(wide ? [column("Lane", "text", px(110))] : []),
    column("Type", "text", px(64)),
    column("Direction", "text", px(84)),
    column("Steps", "text", px(120)),
    column("Last error", "text", { type: "fraction", fr: 1 }),
    column("Failed at", "instant", px(84)),
  ];
  const rows: TableRow[] = CHANNELS.filter((c) => wide || c.lane === scope).map((c) => {
    const state = stateOf(c);
    const failure = failureOf(c);
    return {
      key: c.reference,
      path: null,
      entity: `${sourceId}:channel-${c.reference}`,
      actions: actionsOf(c),
      cells: [
        { type: "state", word: state, tone: state === "running" ? "ok" : "err" },
        { type: "key", key: c.reference, second: c.name },
        ...(wide ? [{ type: "text" as const, text: c.laneName }] : []),
        { type: "text", text: c.kind },
        { type: "text", text: c.direction },
        { type: "text", text: c.steps.join(", ") },
        failure === null ? null : { type: "text", text: failure.error },
        failure === null ? null : { type: "instant", at: failure.at },
      ],
    };
  });
  return { type: "table", columns, rows, empty: "This lane has no channels.", no_match: null };
}

/** The channel writes, as the fixture's `channels::WRITES`: the state each is taken in. */
const WRITES: Record<string, "running" | "stopped"> = { start_channel: "stopped", stop_channel: "running", reset_channel: "running" };

/**
 * A `SourceAction` on one of the yard's channels (#2796): what landing it does, or why the fixture refuses it; `null`
 * for a write that is no channel's.
 */
export function fakeChannelAction(op: { entity?: string; id?: string } | undefined): { apply: () => void } | { refused: string } | null {
  const from = op?.id === undefined ? undefined : WRITES[op.id];
  if (op?.entity === undefined || from === undefined) return null;
  const reference = keyOf(op.entity).replace(/^channel-/, "");
  const channel = CHANNELS.find((c) => c.reference === reference);
  if (channel === undefined) return { refused: `the yard has no channel "${op.entity}"` };
  const state = stateOf(channel);
  if (state !== from) return { refused: `${op.id} takes a ${from} channel, and ${reference} is ${state}` };
  if (op.id === "reset_channel") return { apply: () => RESET.add(reference) };
  return { apply: () => STATES.set(reference, op.id === "start_channel" ? "running" : "stopped") };
}
