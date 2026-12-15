/** What knobas takes a value for (the XML view's design, 2026-11-23, section 17). */
import { expect, test } from "vitest";

import { answerDoc, type DocSessions, type ValueAt } from "./doc-model";
import { endOf, guess, sniffBytes } from "./value-guess";

/** Section 3's look-alikes: letters and digits nothing should offer to decode, and two that are real base64 of something. */
const NOT = [
  "TW2026A7781KQ40Z9XLMR3", "TW2026A7781KQ40Z9XLMR3AB", "da39a3ee5e6b4b0d3255bfef95601890afd80709", "DA39A3EE5E6B4B0D3255BFEF95601890AFD80709",
  "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "550e8400-e29b-41d4-a716-446655440000", "550e8400e29b41d4a716446655440000",
  "4019537441633", "WERKZEUG-AKKUSCHRAUBER-18V-SET-2026-A", "AKIAIOSFODNN7EXAMPLE", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
  "ghp_16C7e42F292c6912E7710c838347Ae178B4a", "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA", "Zm9v", "Zm9vYmFy", "SGVsbG8sIFdvcmxkIQ==",
  "QWxhZGRpbjpvcGVuIHNlc2FtZQ==", "LOT20260099466ABCDEFGH12", "Mime descr Mime descr Mime descr", "abcdefghijklmnopqrstuvwx",
  "ABCDEFGHIJKLMNOPQRSTUVWX", "0123456789012345678901234567", "xK9mPq2LvR8tYw3ZnB5cJh7dFg1sA4uE",
  "c2VjcmV0LXRva2VuLXZhbHVlLWZvci10aGUtYXBpLWdhdGV3YXktMjAyNi0xMS0yMw==", "9j4AAQSkZJRgABAQAAAQABAAD",
  "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8U",
];

test("of the 26 look-alikes two are offered, and both are base64 of something readable", () => {
  const offered = NOT.filter((v) => guess(v) !== null);
  expect(offered).toEqual(["c2VjcmV0LXRva2VuLXZhbHVlLWZvci10aGUtYXBpLWdhdGV3YXktMjAyNi0xMS0yMw==", "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8U"]);
  expect(guess(offered[0]!)?.sniffed?.kind).toBe("text");
  expect(guess(offered[1]!)?.sniffed?.word).toBe("JPEG");
});

test("the bytes overrule the label beside them: a PNG said to be image/jpeg is drawn as an image", () => {
  const png = "iVBORw0KGgoAAAANSUhEUgAAAIAAAACACAYAAADDPmHLAAAH3UlEQVR42u1d";
  const g = guess(png, { mime: "image/jpeg" })!;
  expect(g.sniffed?.mime).toBe("image/png");
  expect(g.end).toBe("image");
  expect(sniffBytes([0x89, 0x50, 0x4e, 0x47])?.kind).toBe("image");
  // A PNG said to be a PDF is drawn as an image too.
  expect(guess(png, { mime: "application/pdf" })!.end).toBe("image");
});

test("gzip in base64 is unwrapped, and drawn as text", () => {
  const g = guess("H4sIAAAAAAAAE1XKsQ3CMBAF0D5T/BIkgmwnAZQNEBQULOCIi3USvkP2kYnYhMUogVe/4MKu9b51")!;
  expect(g.steps).toEqual([{ step: "base64_decode" }, { step: "gunzip" }]);
  expect(g.end).toBe("text");
});

test("a base64 value's chip says the size its bytes have, whatever ends it and however the file writes it (#2892)", () => {
  const chip = (text: string, as: "xml" | "json", line: number) => {
    const sessions: DocSessions = new Map();
    answerDoc(sessions, 1, { kind: "open", text, as });
    const v = (answerDoc(sessions, 1, { kind: "values", lines: [line], all: false }) as Record<number, ValueAt[]>)[line]![0]!;
    return guess(v.head, v.said, v)!.chip.tail;
  };
  // Long enough to be more than the start of a value that a chip reads, and one of each ending: `=`, `==` and none.
  for (const size of [388, 389, 390, 9_001]) {
    const pdf = new Uint8Array(size).fill(0xff);
    pdf.set(new TextEncoder().encode("%PDF-1.4"));
    const b64 = btoa(String.fromCharCode(...pdf));
    const says = size === 9_001 ? "8.8 KB" : `${size} B`;
    expect(chip(`<a>\n<b encoding="base64">${b64}</b>\n</a>`, "xml", 2)).toBe(says);
    // A line's end as a reference, and for the long one as Java writes it, where the 4 KB a chip reads end inside `&#13;`.
    expect(chip(`<a>\n<b encoding="base64">${b64.replace(/.{76}/g, "$&&#xD;")}</b>\n</a>`, "xml", 2)).toBe(says);
    expect(chip(`<a>\n<b>${b64.replace(/.{76}/g, "$&&#13;\n")}</b>\n</a>`, "xml", 2)).toBe(says);
    expect(chip(`{\n"b": ${JSON.stringify(b64).replaceAll("/", "\\/")}\n}`, "json", 2)).toBe(says);
  }
});

test("a saved renderer as the viewer draws by it: Source's lines as Text, a renderer it has not as the bytes say (#2983)", () => {
  expect(endOf("json")).toBe("json");
  expect(endOf("source")).toBe("text");
  expect(endOf("markdown")).toBe("auto");
  expect(endOf(undefined)).toBe("auto");
});
