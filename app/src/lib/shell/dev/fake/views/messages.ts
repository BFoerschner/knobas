/**
 * `?fake-ipc`: a transfer's messages (spec #2838, #2842), the same five invented ones the fixture's 1.13.0 build names
 * (`crates/knobas-wasm-fixture/src/messages.rs`, whose files these bytes are, in base64): the loose files of a
 * transfer's *Messages* tab and what `loose_bytes` answers for each. The fake runs no real pipeline: `loose_piped`
 * answers the steps a message needs from what it holds (gunzip's JSON, the EDIFACT read as Windows-1252, the
 * invoice's attachment taken and base64-decoded), which checks
 * the viewer is wired up, not what a chain decodes. The real chain runs in the app's tests.
 *
 * A message's path is the flow and the variable, with no ending (#2891), so both versions of `statusIn` share one. The
 * invoice's content type and size are named only once its bytes were read, as the fixture's: a later view of the
 * transfer names them.
 *
 * A failed transfer wrote three more (#2843), as the fixture's: `manifestOut`, past the yard's own limit;
 * `statusOut`, which the yard no longer has and kept (the fake answers it as kept, at {@link KEPT_AT}, with no
 * mirror behind it); and `ackIn`, gone and never kept.
 *
 * At the frame budget's scale (`?fake-page-message=<n>`, #2853) the invoice holds n lines of goods after its
 * attachment, a message to scroll. Past the yard's own limit, 1 MiB as the fixture's `LIMIT`, a message is answered
 * *too large* with its size.
 *
 * **Written again by a recovery** (spec #2879, #2883), as the fixture's `messages::rewrite`: *Recover with changes…*
 * hands a message back as bytes, and where they differ from the version read the fake keeps them as a new version,
 * `<key>-r<n>`, which the variable holds from then on ({@link currentMessageFile}) and *Messages* lists after the flow's,
 * following the version before it.
 */
import { onFakeReset } from "../../fake-seed";
import type { FileListEntry, LooseFile, PageLink, PipeRun, PipeStep, TimelineChip, ViewBlock, ViewWindow } from "../../../../ipc/entity";
import { frameLoose } from "../../../../ipc/sources";
import { nameAfter } from "../../../../render/pipeline";
import { fakeXpath, nameAfterXpath } from "./xpath";

/** The view-state key of the *Messages* tab's pick, and the tab's value of `tab`. */
export const MESSAGE_PICK = "message";
export const MESSAGES_TAB = "messages";

interface Message {
  name: string;
  contentType: string;
  base64: string;
  /** What gunzip gives, for the gzip ones. */
  unwrapped?: string;
  /** The IDoc is marked as one that may change (#2844), as the fixture's. */
  changes?: boolean;
  /** Its content type and size are named only once its bytes were read (#2891). */
  late?: boolean;
  /** The place (from 1) of the message this one follows (#2848): the gzip one written again. */
  follows?: number;
}

const MESSAGES: readonly Message[] = [
  { name: "statusIn", contentType: "application/gzip", base64: "H4sIAAAAAAAA/3XNzarCMBAF4P19Cpl1CzPpn3SvCKII6uaKi3Az0oCmkkYRSt/d0WW4Wc45H3NGGDp7v7EL0I5gDbSwX+1yhaomhZQjlgoyGIIOj0FKw1f7ZM9Gwj/tvWUv6bb3ptMXdrMls5FIyt4Fbd233uzXx1nTFKiolIqfMifPTiNomYXPWE4qRzoQtRW2iL/fD4alXSDClP1PKaaUpCqmKkmLmBZJWsa0TNIqplWS1jGtk7SJaZOk85jOYTpn4PrwOV8vmKafNyyQrkIPAgAA", unwrapped: '{"shipment":{"id":"SHP-20261201-0042","status":"delivered","carrier":"Nordhafen Feeder","container":"MSKU 7730214","events":[{"at":"2026-12-01T11:50:00Z","code":"E00"},{"at":"2026-12-01T11:51:00Z","code":"E01"},{"at":"2026-12-01T11:52:00Z","code":"E02"},{"at":"2026-12-01T11:53:00Z","code":"E03"},{"at":"2026-12-01T11:54:00Z","code":"E04"},{"at":"2026-12-01T11:55:00Z","code":"E05"},{"at":"2026-12-01T11:56:00Z","code":"E06"},{"at":"2026-12-01T11:57:00Z","code":"E07"},{"at":"2026-12-01T11:58:00Z","code":"E08"}],"note":"xx"}}' },
  { name: "ordersOut", contentType: "application/edifact", base64: "VU5BOisuPyAnVU5CK1VOT0M6Mys0MDEyMzQ1MDAwMDA5OjE0KzQwOTg3NjUwMDAwMDQ6MTQrMjYxMjAxOjExNTkrNDInVU5IKzErT1JERVJTOkQ6OTZBOlVOJ0JHTSsyMjArUE8tMDA0Mis5J05BRCtCWSsrK038bGxlciBHbWJIK0hhZmVuc3RyYd9lIDEyK0JyZW1lbisrMjgxOTUrREUnVU5TK1MnVU5UKzYrMSdVTlorMSs0Mic=" },
  { name: "invoiceOut", contentType: "application/xml", late: true, base64: "PGludm9pY2UgbnVtYmVyPSJJTlYtMDA0MiIgY3VycmVuY3k9IkVVUiI+CiAgPGJ1eWVyPk5vcmRoYWZlbiBMb2dpc3RpazwvYnV5ZXI+CiAgPHRvdGFsPjE4NDAuMDA8L3RvdGFsPgogIDxhdHRhY2htZW50IG5hbWU9Imludm9pY2UtMDA0Mi5wZGYiIHR5cGU9ImFwcGxpY2F0aW9uL3BkZiI+SlZCRVJpMHhMalFLTVNBd0lHOWlhanc4TDFSNWNHVXZRMkYwWVd4dlp5OVFZV2RsY3lBeUlEQWdVajQrWlc1a2IySnFDaklnTUNCdlltbzhQQzlVZVhCbEwxQmhaMlZ6TDB0cFpITmJNeUF3SUZKZEwwTnZkVzUwSURFK1BtVnVaRzlpYWdveklEQWdiMkpxUER3dlZIbHdaUzlRWVdkbEwxQmhjbVZ1ZENBeUlEQWdVaTlOWldScFlVSnZlRnN3SURBZ01qQXdJREV3TUYwdlEyOXVkR1Z1ZEhNZ05DQXdJRkl2VW1WemIzVnlZMlZ6UER3dlJtOXVkRHc4TDBZeElEVWdNQ0JTUGo0K1BqNCtaVzVrYjJKcUNqUWdNQ0J2WW1vOFBDOU1aVzVuZEdnZ05EUStQbk4wY21WaGJRcENWQ0F2UmpFZ01UZ2dWR1lnTWpBZ05EQWdWR1FnS0VsdWRtOXBZMlVnTURBME1pa2dWR29nUlZRS1pXNWtjM1J5WldGdElHVnVaRzlpYWdvMUlEQWdiMkpxUER3dlZIbHdaUzlHYjI1MEwxTjFZblI1Y0dVdlZIbHdaVEV2UW1GelpVWnZiblF2U0dWc2RtVjBhV05oUGo1bGJtUnZZbW9LZEhKaGFXeGxjanc4TDFKdmIzUWdNU0F3SUZJK1Bnb2xKVVZQUmdvPTwvYXR0YWNobWVudD4KPC9pbnZvaWNlPgo=" },
  { name: "desadvOut", contentType: "text/plain", changes: true, base64: "RURJX0RDNDAgODAwIDAwMDAwMDAwMDA0MjAwNDIgMzAgREVTQURWIERFTFZSWTA3IFNBUE5ITCBMUyBOSExDTE5UODAwIEUxRURMMjAgMDA4MDAwNDIwMCBFMUVETDI0IDAwMDAxMCBNU0tVNzczMDIxNCAxIFNUCg==" },
  { name: "statusIn", contentType: "application/gzip", follows: 1, base64: "H4sIAAAAAAAC/3XNPwvCMBAF8N1PITe3cJf+k+6KIIpQXRSHYE7sYCpplELpd/d0DGa8937cG6G/t88HWw/1CK2BGpr1PlWoSlJIKWKuIIHea//qpXTsX86ykeyqnWvZSbjrnLnrG9v5itlIJGVnvW7tr942m+O8qjJUlEvFb1mTX+cRtKzCdysllSIdiOoCa8TT74NhaZeIMCX/KYWUolSFVEVpFtIsSvOQ5lFahLSI0jKkZZRWIa2idBHSBUyXBGznv+cwwDTNPsaZKOsOAgAA", unwrapped: '{"shipment":{"id":"SHP-20261201-0042","status":"returned","carrier":"Nordhafen Feeder","container":"MSKU 7730214","events":[{"at":"2026-12-01T11:50:00Z","code":"E00"},{"at":"2026-12-01T11:51:00Z","code":"E01"},{"at":"2026-12-01T11:52:00Z","code":"E02"},{"at":"2026-12-01T11:53:00Z","code":"E03"},{"at":"2026-12-01T11:54:00Z","code":"E04"},{"at":"2026-12-01T11:55:00Z","code":"E05"},{"at":"2026-12-01T11:56:00Z","code":"E06"},{"at":"2026-12-01T11:57:00Z","code":"E07"},{"at":"2026-12-01T11:58:00Z","code":"E08"}],"note":"xx"}}' },
];

/** The keys of the late messages whose bytes were read, in this fake's life: what the fixture keeps in its memory. */
const learned = new Set<string>();
onFakeReset(() => learned.clear());

/** The versions a recovery wrote of each message, by the key it was written under first (#2883). */
const rewritten = new Map<string, Uint8Array[]>();
onFakeReset(() => rewritten.clear());

/** The most a message the yard hands over may hold: 1 MiB, as the fixture's `LIMIT`. */
const LIMIT = 1024 * 1024;

/** The goods a long invoice's lines name, in turn. */
const GOODS = ["Lashing rod, galvanised", "Twistlock, semi-automatic", "Turnbuckle, 70 t", "Reefer plug cover", "Corner casting guard"];
/**
 * The long invoice at scale (`?fake-page-message=<n>`, #2853); `null` for the fixture's own. Made once: every read of a
 * transfer's address says its size, and making it there would land in the scroll the frame budget measures.
 */
let longInvoice: Uint8Array | null = null;
let longText: string | null = null;
onFakeReset(() => {
  longInvoice = longText = null;
});

/** The invoice holds `count` lines of goods (`?fake-page-message=<n>`): the frame budget's message to scroll (#2853). */
export function lengthenInvoices(count: number): void {
  const lines = Math.max(0, Math.trunc(count));
  const own = MESSAGES.find((message) => message.name === "invoiceOut");
  longInvoice = lines === 0 || own === undefined ? null : lengthened(decoded(own), lines);
  longText = longInvoice === null ? null : new TextDecoder().decode(longInvoice);
}

/** The long invoice as text, for the repository that holds the same file (`repos.ts`); `null` where none was asked for. */
export const longInvoiceText = (): string | null => longText;

/** The invoice's XML with `count` lines of goods after its attachment, before its end tag. */
function lengthened(bytes: Uint8Array, count: number): Uint8Array {
  const xml = new TextDecoder().decode(bytes);
  const end = xml.lastIndexOf("</invoice>");
  const lines = Array.from({ length: count }, (_, at) => {
    const no = at + 1;
    return `    <line no="${no}" sku="SKU-${String(no).padStart(5, "0")}" qty="${(no % 9) + 1}" unit="EA" price="${((no * 37) % 900 + 10).toFixed(2)}">${GOODS[at % GOODS.length]}</line>\n`;
  });
  return new TextEncoder().encode(`${xml.slice(0, end)}  <lines>\n${lines.join("")}  </lines>\n${xml.slice(end)}`);
}

const decoded = (message: Message) => Uint8Array.from(atob(message.base64), (c) => c.charCodeAt(0));
const bytesOf = (message: Message) => (message.name === "invoiceOut" && longInvoice !== null ? longInvoice : decoded(message));

/** The size of a failed transfer's message past the yard's own limit: 3 MiB, as the fixture's `BIG`. */
const BIG = 3 * 1024 * 1024;
/** When the fake's source kept a failed transfer's `statusOut`. */
export const KEPT_AT = "2026-12-01T11:58:20Z";
/** The bytes of transfer `transfer`'s kept message, as the fixture's `kept_bytes`. */
const keptBytes = (transfer: string) =>
  new TextEncoder().encode(`<?xml version="1.0" encoding="UTF-8"?>\n<status transfer="${transfer}">\n  <state>held at the quay</state>\n</status>\n`);

/** The loose file transfer `transfer` of flow `flow` wrote as its message at `place` (from 1), as the fixture's `messages::file`. */
export function messageFile(transfer: string, flow: string, place: number): LooseFile {
  const message = MESSAGES[place - 1]!;
  const key = `${transfer}-m${place}`;
  return {
    key,
    path: `${flow}/${message.name}`,
    ...(message.late === true && !learned.has(key) ? {} : { content_type: message.contentType, size: bytesOf(message).length }),
    unchanging: message.changes !== true,
    ...(message.follows === undefined ? {} : { follows: `${transfer}-m${message.follows}` }),
  };
}

/** The key of the `n`th version of transfer `transfer`'s message at `place`, the 0th as the flow wrote it (#2883). */
const versionKey = (transfer: string, place: number, n: number) => (n === 0 ? `${transfer}-m${place}` : `${transfer}-m${place}-r${n}`);

/** The `n`th version (from 1) a recovery wrote of transfer `transfer`'s message at `place`, following the one before it. */
function rewrittenFile(transfer: string, flow: string, place: number, n: number): LooseFile {
  const message = MESSAGES[place - 1]!;
  const bytes = rewritten.get(versionKey(transfer, place, 0))![n - 1]!;
  return { key: versionKey(transfer, place, n), path: `${flow}/${message.name}`, content_type: message.contentType, size: bytes.length, unchanging: true, follows: versionKey(transfer, place, n - 1) };
}

/** The loose file the variable of transfer `transfer` holds now for its message at `place` (#2883): its last version. */
export function currentMessageFile(transfer: string, flow: string, place: number): LooseFile {
  const n = rewritten.get(versionKey(transfer, place, 0))?.length ?? 0;
  return n === 0 ? messageFile(transfer, flow, place) : rewrittenFile(transfer, flow, place, n);
}

/**
 * A recovery's message (#2883), as the fixture's `messages::rewrite`: variable `name` of transfer `transfer` handed back
 * as `read`, the key the form was read with, and `edited`, its bytes. The fixture's reason where the variable holds
 * another version now; else, where the bytes differ from the version read, they are kept as a new one. `null` once done.
 * `write` false only checks.
 */
export function fakeRewrite(transfer: string, name: string, read: string, edited: Uint8Array | null, write: boolean): string | null {
  const place = [...MESSAGES.keys()].reverse().map((at) => at + 1).find((at) => MESSAGES[at - 1]!.name === name && read.startsWith(versionKey(transfer, at, 0)));
  if (place === undefined) return `${transfer} holds no message ${name} keyed ${read}.`;
  const versions = rewritten.get(versionKey(transfer, place, 0)) ?? [];
  const now = versionKey(transfer, place, versions.length);
  if (read !== now) return `${name} of ${transfer} is ${now} now, not ${read}: it was written again since the form was read.`;
  if (!write || edited === null) return null;
  const last = versions.length === 0 ? decoded(MESSAGES[place - 1]!) : versions[versions.length - 1]!;
  if (last.length === edited.length && last.every((byte, at) => byte === edited[at])) return null;
  rewritten.set(versionKey(transfer, place, 0), [...versions, edited]);
  return null;
}

/** A page address's view state. */
export type ViewState = Record<string, string[]>;

/** A window of a transfer's trace, as the fixture's `Shown` hands it to its messages (#2861). */
export interface TracePart {
  window: ViewWindow;
  /** The messages the window's entries wrote, by place. */
  places: readonly number[];
}

/**
 * Transfer `transfer`'s *Messages* tab of flow `flow`, whose steps are `steps`, as the fixture's `file_list`; a failed
 * one's three more after them (#2843). Over a window of a long trace (`part`, #2861), what its entries wrote alone.
 */
export function messagesOf(transfer: string, flow: string, steps: readonly string[], failed = false, part: TracePart | null = null): ViewBlock {
  const places = MESSAGES.map((_, at) => at + 1).filter((place) => part === null || part.places.includes(place));
  const files: FileListEntry[] = places.map((place) => ({
    file: messageFile(transfer, flow, place),
    line: `Written by ${steps[writerOf(flow, place).step - 1] ?? "Start"}`,
  }));
  // What a recovery wrote again (#2883), after the flow's, each following the version before it.
  if (part === null) {
    for (const place of MESSAGES.keys()) {
      const versions = rewritten.get(versionKey(transfer, place + 1, 0))?.length ?? 0;
      for (let n = 1; n <= versions; n += 1) files.push({ file: rewrittenFile(transfer, flow, place + 1, n), line: "Written by Recover with changes" });
    }
  }
  if (failed && (part === null || part.window.last + 1 === part.window.total)) {
    const line = `Written by ${steps.at(-1) ?? "Start"}`;
    files.push(
      { file: { key: `${transfer}-big`, path: `${flow}/manifestOut`, content_type: "application/xml", size: BIG, unchanging: true }, line },
      { file: { key: `${transfer}-kept`, path: `${flow}/statusOut`, content_type: "application/xml", size: keptBytes(transfer).length, unchanging: true, item: { kind: "message", key: `message-${transfer}` } }, line },
      { file: { key: `${transfer}-gone`, path: `${flow}/ackIn`, content_type: "application/json", unchanging: true }, line },
    );
  }
  // A message written again stands without the one it follows where the window begins between them.
  for (const { file } of files) if (!files.some((one) => one.file.key === file.follows)) delete file.follows;
  return { type: "file_list", files, pick: MESSAGE_PICK, ...(part === null ? {} : { window: part.window }) };
}

/**
 * The entry of `trace`, transfer `transfer`'s of flow `flow`, that wrote the message keyed `key`, as the fixture's
 * `messages::entry_of` (#2861): its step's heading, a failed transfer's three more at the trace's end.
 */
export function messageEntry(key: string, transfer: string, flow: string, trace: readonly { heading: boolean; step: number; pass: number | null }[]): number | undefined {
  const name = key.startsWith(`${transfer}-`) ? key.slice(transfer.length + 1) : "";
  if (["big", "kept", "gone"].includes(name)) return trace.length - 1;
  const at = trace.findIndex((entry) => entry.heading && messagesWrittenAt(flow, entry.step, entry.pass).some((place) => name === `m${place}`));
  return at < 0 ? undefined : at;
}

/** The most messages *Overview*'s short list names (#2869), as the fixture's `messages::SHORT`. */
const SHORT = 4;

/**
 * *Overview*'s short list of transfer `transfer`'s messages (#2847), as the fixture's `short_list`: the *Messages* tab's
 * list drawn short, each row opening that tab with its message picked, cut at the first {@link SHORT} with how many
 * there are (#2869).
 */
export function shortMessagesOf(transfer: string, flow: string, steps: readonly string[], stay: ViewState, failed = false, part: TracePart | null = null): ViewBlock {
  const list = messagesOf(transfer, flow, steps, failed, part) as Extract<ViewBlock, { type: "file_list" }>;
  const cut = list.files.length > SHORT ? { files: list.files.slice(0, SHORT), total: list.files.length } : {};
  return { ...list, opens: { ...stay, tab: [MESSAGES_TAB] }, ...cut };
}

/**
 * Where flow `flow` wrote the message at `place` (from 1), as the fixture's `messages::writer`: its steps write them in
 * turn, a loop's in its first pass (#2859), and the second `statusIn` of a flow with a loop in a later pass.
 */
function writerOf(flow: string, place: number): { step: number; pass: number | null } {
  if (flow === "Count" && place === 5) return { step: 3, pass: 2 };
  if (flow === "Tally" && place === 5) return { step: 4, pass: 129 };
  if ((flow === "Count" && place >= 2) || (flow === "Tally" && place >= 3)) return { step: place, pass: 1 };
  return { step: ((place - 1) % (FLOW_STEPS[flow] ?? 1)) + 1, pass: null };
}

/** How many steps each flow has. */
const FLOW_STEPS: Record<string, number> = { Discharge: 4, Load: 5, Restow: 3, Count: 5, Tally: 4 };

/** The places of the messages step `step` of flow `flow` wrote in pass `pass` (#2859), as the fixture's `written_at`. */
export function messagesWrittenAt(flow: string, step: number, pass: number | null): number[] {
  return MESSAGES.map((_, at) => at + 1).filter((place) => {
    const by = writerOf(flow, place);
    return by.step === step && by.pass === pass;
  });
}

/** The variable the message at `place` was written to. */
export const messageName = (place: number): string => MESSAGES[place - 1]!.name;

/**
 * The address of transfer `transfer`'s message `place` (from 1) on its *Messages* tab: its path and view state, which
 * carries `stay`, what the page's address keeps beside the message (as the fixture's `Shown::messages`).
 */
function opening(transfer: string, place: number, stay: ViewState): { path: string; state: ViewState } {
  return { path: `transfer/${transfer}`, state: { ...stay, [MESSAGE_PICK]: [`${transfer}-m${place}`], tab: [MESSAGES_TAB] } };
}

/**
 * The chips of a trace entry of transfer `transfer` that heads a step which wrote the messages at `places` (#2847), as
 * the fixture's `messages::chips`: one for each, one written again saying so.
 */
export function messageChips(transfer: string, places: readonly number[], stay: ViewState): TimelineChip[] {
  return places.map((place) => messageOpens(transfer, place, stay));
}

/** The chip that opens transfer `transfer`'s message `place` (from 1), one written again saying so. */
export function messageOpens(transfer: string, place: number, stay: ViewState): PageLink {
  const { name, follows } = MESSAGES[place - 1]!;
  return { label: follows === undefined ? name : `${name} · written again`, ...opening(transfer, place, stay) };
}

/**
 * The links of transfer `transfer`'s problem block where it stopped at step `step` (from 1) (#2847), as the fixture's
 * `messages::links`: the message the step read, the one the step before it wrote, and the answer it got, its own.
 */
export function messageLinks(transfer: string, step: number, stay: ViewState): PageLink[] {
  const link = (label: string, place: number): PageLink[] => {
    const message = MESSAGES[place - 1];
    return message === undefined || place < 1 ? [] : [{ label: `${label}: ${message.name}`, ...opening(transfer, place, stay) }];
  };
  return [...link("Message read", step - 1), ...link("Answer", step)];
}

/** The message keyed `key` of the transfer at `path` (`transfer/<key>`), or a refusal as the fixture's. */
function messageAt(path: string, key: string): Message {
  const transfer = path.startsWith("transfer/") ? path.slice("transfer/".length) : null;
  const place = transfer === null || !key.startsWith(`${transfer}-m`) ? NaN : Number(key.slice(transfer.length + 2));
  const message = MESSAGES[place - 1];
  if (message === undefined) throw { code: "internal", message: `wasm-fixture adapter: transfer ${transfer ?? path} wrote no message "${key}"`, source_id: null };
  return message;
}

/** The transfer whose address `path` is, and the outcome of its message keyed `key` that is no message of the five. */
function otherAt(path: string, key: string): Uint8Array | null {
  const transfer = path.startsWith("transfer/") ? path.slice("transfer/".length) : null;
  if (transfer === null) return null;
  if (key === `${transfer}-big`) return frameLoose({ outcome: "too_large", size: BIG, cap: null });
  if (key === `${transfer}-gone`) return frameLoose({ outcome: "gone" });
  if (key === `${transfer}-kept`) return frameLoose({ outcome: "kept", at: KEPT_AT }, keptBytes(transfer));
  return null;
}

/** `loose_bytes`: the message's outcome and bytes, framed as the backend answers them. */
export function fakeLooseBytes(path: string, file: LooseFile): Uint8Array {
  const other = otherAt(path, file.key);
  if (other !== null) return other;
  // A version a recovery wrote again (#2883).
  const again = /^(.*)-r(\d+)$/.exec(file.key);
  const versions = again === null ? undefined : rewritten.get(again[1]!);
  if (again !== null && versions !== undefined) {
    const bytes = versions[Number(again[2]) - 1];
    if (bytes !== undefined) return frameLoose({ outcome: "read" }, bytes);
  }
  const message = messageAt(path, file.key);
  if (message.late === true) learned.add(file.key);
  const bytes = bytesOf(message);
  // Past the yard's own limit, as the fixture's: too large, with its size, and nothing read.
  if (bytes.length > LIMIT) return frameLoose({ outcome: "too_large", size: bytes.length, cap: null });
  return frameLoose({ outcome: "read" }, bytes);
}

/**
 * The message a chain runs over (#2843): the kept one's bytes as the source kept them; one too large or gone is refused
 * with the backend's words, as it has no bytes to run over.
 */
function pipedAt(path: string, file: LooseFile): Message {
  const transfer = path.startsWith("transfer/") ? path.slice("transfer/".length) : null;
  const none = (why: string) => ({ code: "invalid", message: `${file.path} has no bytes to run a pipeline over: ${why}`, source_id: null });
  if (file.key === `${transfer}-big`) throw none("it is too large to read");
  if (file.key === `${transfer}-gone`) throw none("it is no longer there");
  if (file.key === `${transfer}-kept`) {
    let raw = "";
    for (const b of keptBytes(transfer!)) raw += String.fromCharCode(b);
    return { name: "statusOut", contentType: "application/xml", base64: btoa(raw) };
  }
  return messageAt(path, file.key);
}

/** `loose_piped`: the steps the fake knows on a message, as the backend would answer them. */
export function fakeLoosePiped(path: string, file: LooseFile, steps: readonly PipeStep[]): PipeRun {
  const message = pipedAt(path, file);
  let bytes = bytesOf(message);
  let named = file.path;
  for (const [index, step] of steps.entries()) {
    if (step.step === "gunzip" && message.unwrapped !== undefined) {
      bytes = new TextEncoder().encode(message.unwrapped);
      named = nameAfter(named, [step]);
    } else if (step.step === "take") {
      // The value's bytes as written: the fake's messages hold no reference or escape inside one.
      if (step.to > bytes.length || step.from > step.to) return { outcome: "failed", failure: { index, name: "take", why: "error", error: `bytes ${step.from} to ${step.to} are past the file's end`, input: { size: bytes.length, head: "", binary: false } } };
      bytes = bytes.slice(step.from, step.to);
    } else if (step.step === "base64_decode") {
      bytes = Uint8Array.from(atob(new TextDecoder().decode(bytes).replace(/\s+/g, "")), (c) => c.charCodeAt(0));
    } else if (step.step === "xpath") {
      // XPath (#2901): the query field's engine, as the backend's port answers.
      const got = fakeXpath(new TextDecoder().decode(bytes), step.expression);
      if ("error" in got) return { outcome: "failed", failure: { index, name: "XPath", why: "error", error: got.error, input: { size: bytes.length, head: new TextDecoder().decode(bytes.subarray(0, 4096)), binary: false } } };
      bytes = new TextEncoder().encode(got.text);
      named = nameAfterXpath(named, got.text);
    } else if (step.step === "charset") {
      let text = "";
      for (const b of bytes) text += String.fromCharCode(b);
      bytes = new TextEncoder().encode(text);
    } else {
      return { outcome: "failed", failure: { index, name: step.step, why: "error", error: `the dev fake does not run ${step.step} on a message`, input: { size: bytes.length, head: "", binary: false } } };
    }
  }
  // Text where the bytes are UTF-8, as the backend answers; else the bytes.
  try {
    return { outcome: "done", name: named, output: { kind: "text", text: new TextDecoder("utf-8", { fatal: true }).decode(bytes) } };
  } catch {
    let raw = "";
    for (const b of bytes) raw += String.fromCharCode(b);
    return { outcome: "done", name: named, output: { kind: "bytes", base64: btoa(raw), size: bytes.length } };
  }
}
