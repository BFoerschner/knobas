/**
 * `?fake-ipc`: a transfer's messages (spec #2838, #2842), the same five invented ones the fixture's 1.13.0 build names
 * (`crates/knobas-wasm-fixture/src/messages.rs`, whose files these bytes are, in base64): the loose files of a
 * transfer's *Messages* tab and what `loose_bytes` answers for each. The fake runs no real pipeline: `loose_piped`
 * answers the steps a message needs from what it holds (gunzip's JSON, the EDIFACT read as Windows-1252, the
 * invoice's attachment taken and base64-decoded), which checks
 * the viewer is wired up, not what a chain decodes. The real chain runs in the app's tests.
 */
import type { FileListEntry, PageLink, PipeRun, PipeStep, TimelineChip, ViewBlock } from "../../../../ipc/entity";

/** The view-state key of the *Messages* tab's pick, and the tab's value of `tab`. */
export const MESSAGE_PICK = "message";
export const MESSAGES_TAB = "messages";

interface Message {
  name: string;
  contentType: string;
  base64: string;
  /** What gunzip gives, for the gzip ones. */
  unwrapped?: string;
  /** The place (from 1) of the message this one follows (#2848): the gzip one written again. */
  follows?: number;
}

const MESSAGES: readonly Message[] = [
  { name: "statusIn.json.gz", contentType: "application/gzip", base64: "H4sIAAAAAAAA/3XNzarCMBAF4P19Cpl1CzPpn3SvCKII6uaKi3Az0oCmkkYRSt/d0WW4Wc45H3NGGDp7v7EL0I5gDbSwX+1yhaomhZQjlgoyGIIOj0FKw1f7ZM9Gwj/tvWUv6bb3ptMXdrMls5FIyt4Fbd233uzXx1nTFKiolIqfMifPTiNomYXPWE4qRzoQtRW2iL/fD4alXSDClP1PKaaUpCqmKkmLmBZJWsa0TNIqplWS1jGtk7SJaZOk85jOYTpn4PrwOV8vmKafNyyQrkIPAgAA", unwrapped: '{"shipment":{"id":"SHP-20261201-0042","status":"delivered","carrier":"Nordhafen Feeder","container":"MSKU 7730214","events":[{"at":"2026-12-01T11:50:00Z","code":"E00"},{"at":"2026-12-01T11:51:00Z","code":"E01"},{"at":"2026-12-01T11:52:00Z","code":"E02"},{"at":"2026-12-01T11:53:00Z","code":"E03"},{"at":"2026-12-01T11:54:00Z","code":"E04"},{"at":"2026-12-01T11:55:00Z","code":"E05"},{"at":"2026-12-01T11:56:00Z","code":"E06"},{"at":"2026-12-01T11:57:00Z","code":"E07"},{"at":"2026-12-01T11:58:00Z","code":"E08"}],"note":"xx"}}' },
  { name: "ordersOut.edi", contentType: "application/edifact", base64: "VU5BOisuPyAnVU5CK1VOT0M6Mys0MDEyMzQ1MDAwMDA5OjE0KzQwOTg3NjUwMDAwMDQ6MTQrMjYxMjAxOjExNTkrNDInVU5IKzErT1JERVJTOkQ6OTZBOlVOJ0JHTSsyMjArUE8tMDA0Mis5J05BRCtCWSsrK038bGxlciBHbWJIK0hhZmVuc3RyYd9lIDEyK0JyZW1lbisrMjgxOTUrREUnVU5TK1MnVU5UKzYrMSdVTlorMSs0Mic=" },
  { name: "invoiceOut", contentType: "application/xml", base64: "PGludm9pY2UgbnVtYmVyPSJJTlYtMDA0MiIgY3VycmVuY3k9IkVVUiI+CiAgPGJ1eWVyPk5vcmRoYWZlbiBMb2dpc3RpazwvYnV5ZXI+CiAgPHRvdGFsPjE4NDAuMDA8L3RvdGFsPgogIDxhdHRhY2htZW50IG5hbWU9Imludm9pY2UtMDA0Mi5wZGYiIHR5cGU9ImFwcGxpY2F0aW9uL3BkZiI+SlZCRVJpMHhMalFLTVNBd0lHOWlhanc4TDFSNWNHVXZRMkYwWVd4dlp5OVFZV2RsY3lBeUlEQWdVajQrWlc1a2IySnFDaklnTUNCdlltbzhQQzlVZVhCbEwxQmhaMlZ6TDB0cFpITmJNeUF3SUZKZEwwTnZkVzUwSURFK1BtVnVaRzlpYWdveklEQWdiMkpxUER3dlZIbHdaUzlRWVdkbEwxQmhjbVZ1ZENBeUlEQWdVaTlOWldScFlVSnZlRnN3SURBZ01qQXdJREV3TUYwdlEyOXVkR1Z1ZEhNZ05DQXdJRkl2VW1WemIzVnlZMlZ6UER3dlJtOXVkRHc4TDBZeElEVWdNQ0JTUGo0K1BqNCtaVzVrYjJKcUNqUWdNQ0J2WW1vOFBDOU1aVzVuZEdnZ05EUStQbk4wY21WaGJRcENWQ0F2UmpFZ01UZ2dWR1lnTWpBZ05EQWdWR1FnS0VsdWRtOXBZMlVnTURBME1pa2dWR29nUlZRS1pXNWtjM1J5WldGdElHVnVaRzlpYWdvMUlEQWdiMkpxUER3dlZIbHdaUzlHYjI1MEwxTjFZblI1Y0dVdlZIbHdaVEV2UW1GelpVWnZiblF2U0dWc2RtVjBhV05oUGo1bGJtUnZZbW9LZEhKaGFXeGxjanc4TDFKdmIzUWdNU0F3SUZJK1Bnb2xKVVZQUmdvPTwvYXR0YWNobWVudD4KPC9pbnZvaWNlPgo=" },
  { name: "desadvOut.idoc", contentType: "text/plain", base64: "RURJX0RDNDAgODAwIDAwMDAwMDAwMDA0MjAwNDIgMzAgREVTQURWIERFTFZSWTA3IFNBUE5ITCBMUyBOSExDTE5UODAwIEUxRURMMjAgMDA4MDAwNDIwMCBFMUVETDI0IDAwMDAxMCBNU0tVNzczMDIxNCAxIFNUCg==" },
  { name: "statusIn.json.gz", contentType: "application/gzip", follows: 1, base64: "H4sIAAAAAAAC/3XNPwvCMBAF8N1PITe3cJf+k+6KIIpQXRSHYE7sYCpplELpd/d0DGa8937cG6G/t88HWw/1CK2BGpr1PlWoSlJIKWKuIIHea//qpXTsX86ykeyqnWvZSbjrnLnrG9v5itlIJGVnvW7tr942m+O8qjJUlEvFb1mTX+cRtKzCdysllSIdiOoCa8TT74NhaZeIMCX/KYWUolSFVEVpFtIsSvOQ5lFahLSI0jKkZZRWIa2idBHSBUyXBGznv+cwwDTNPsaZKOsOAgAA", unwrapped: '{"shipment":{"id":"SHP-20261201-0042","status":"returned","carrier":"Nordhafen Feeder","container":"MSKU 7730214","events":[{"at":"2026-12-01T11:50:00Z","code":"E00"},{"at":"2026-12-01T11:51:00Z","code":"E01"},{"at":"2026-12-01T11:52:00Z","code":"E02"},{"at":"2026-12-01T11:53:00Z","code":"E03"},{"at":"2026-12-01T11:54:00Z","code":"E04"},{"at":"2026-12-01T11:55:00Z","code":"E05"},{"at":"2026-12-01T11:56:00Z","code":"E06"},{"at":"2026-12-01T11:57:00Z","code":"E07"},{"at":"2026-12-01T11:58:00Z","code":"E08"}],"note":"xx"}}' },
];

const bytesOf = (message: Message) => Uint8Array.from(atob(message.base64), (c) => c.charCodeAt(0));

/** Transfer `transfer`'s *Messages* tab of flow `flow`, whose steps are `steps`, as the fixture's `file_list`. */
export function messagesOf(transfer: string, flow: string, steps: readonly string[]): ViewBlock {
  const files: FileListEntry[] = MESSAGES.map((message, at) => ({
    file: {
      key: `${transfer}-m${at + 1}`,
      path: `${flow}/${message.name}`,
      content_type: message.contentType,
      size: bytesOf(message).length,
      unchanging: true,
      ...(message.follows === undefined ? {} : { follows: `${transfer}-m${message.follows}` }),
    },
    line: `Written by ${steps[at % Math.max(1, steps.length)] ?? "Start"}`,
  }));
  return { type: "file_list", files, pick: MESSAGE_PICK };
}

/** The most messages *Overview*'s short list names (#2869), as the fixture's `messages::SHORT`. */
const SHORT = 4;

/**
 * *Overview*'s short list of transfer `transfer`'s messages (#2847), as the fixture's `short_list`: the *Messages* tab's
 * list drawn short, each row opening that tab with its message picked, cut at the first {@link SHORT} with how many
 * there are (#2869).
 */
export function shortMessagesOf(transfer: string, flow: string, steps: readonly string[]): ViewBlock {
  const list = messagesOf(transfer, flow, steps) as Extract<ViewBlock, { type: "file_list" }>;
  const cut = list.files.length > SHORT ? { files: list.files.slice(0, SHORT), total: list.files.length } : {};
  return { ...list, opens: { tab: [MESSAGES_TAB] }, ...cut };
}

/** The address of transfer `transfer`'s message `place` (from 1) on its *Messages* tab: its path and view state. */
function opening(transfer: string, place: number): { path: string; state: Record<string, string[]> } {
  return { path: `transfer/${transfer}`, state: { [MESSAGE_PICK]: [`${transfer}-m${place}`], tab: [MESSAGES_TAB] } };
}

/**
 * The chips of the trace entry heading step `step` (from 1) of transfer `transfer`, of a flow of `steps` steps (#2847),
 * as the fixture's `messages::chips`: one for each message the step wrote, the steps writing them in turn.
 */
export function messageChips(transfer: string, step: number, steps: number): TimelineChip[] {
  return MESSAGES.flatMap((message, at) => (at % Math.max(1, steps) + 1 === step ? [{ label: message.name, ...opening(transfer, at + 1) }] : []));
}

/**
 * The links of transfer `transfer`'s problem block where it stopped at step `step` (from 1) (#2847), as the fixture's
 * `messages::links`: the message the step read, the one the step before it wrote, and the answer it got, its own.
 */
export function messageLinks(transfer: string, step: number): PageLink[] {
  const link = (label: string, place: number): PageLink[] => {
    const message = MESSAGES[place - 1];
    return message === undefined || place < 1 ? [] : [{ label: `${label}: ${message.name}`, ...opening(transfer, place) }];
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

/** `loose_bytes`: the message's bytes. */
export function fakeLooseBytes(path: string, key: string): Uint8Array {
  return bytesOf(messageAt(path, key));
}

/** `loose_piped`: the steps the fake knows on a message, as the backend would answer them. */
export function fakeLoosePiped(path: string, key: string, name: string, steps: readonly PipeStep[]): PipeRun {
  const message = messageAt(path, key);
  let bytes = bytesOf(message);
  let named = name;
  for (const [index, step] of steps.entries()) {
    if (step.step === "gunzip" && message.unwrapped !== undefined) {
      bytes = new TextEncoder().encode(message.unwrapped);
      named = named.replace(/\.gz$/, "");
    } else if (step.step === "take") {
      // The value's bytes as written: the fake's messages hold no reference or escape inside one.
      if (step.to > bytes.length || step.from > step.to) return { outcome: "failed", failure: { index, name: "take", why: "error", error: `bytes ${step.from} to ${step.to} are past the file's end`, input: { size: bytes.length, head: "", binary: false } } };
      bytes = bytes.slice(step.from, step.to);
    } else if (step.step === "base64_decode") {
      bytes = Uint8Array.from(atob(new TextDecoder().decode(bytes).replace(/\s+/g, "")), (c) => c.charCodeAt(0));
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
