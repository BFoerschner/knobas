/** An image's size from the head of its bytes (the ux21 README-image pass, 2026-11-19): every kind a README draws. */
import { expect, test } from "vitest";

import { dataUrlSize, imageSize } from "./image-size";

const bytes = (...parts: (number[] | string)[]) =>
  Uint8Array.from(parts.flatMap((part) => (typeof part === "string" ? [...part].map((c) => c.charCodeAt(0)) : part)));
const be32 = (n: number) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
const be16 = (n: number) => [(n >>> 8) & 255, n & 255];
const le16 = (n: number) => [n & 255, (n >>> 8) & 255];
const le32 = (n: number) => [n & 255, (n >>> 8) & 255, (n >>> 16) & 255, (n >>> 24) & 255];
const base64 = (b: Uint8Array) => btoa(String.fromCharCode(...b));

const png = (w: number, h: number) => bytes([0x89], "PNG\r\n\x1a\n", be32(13), "IHDR", be32(w), be32(h), [8, 6, 0, 0, 0]);

/** A JPEG: SOI, an EXIF block saying `orientation` (when given), a comment, and a baseline frame of `w` by `h`. */
function jpeg(w: number, h: number, orientation?: number, order: "II" | "MM" = "II") {
  const u16 = order === "II" ? le16 : be16;
  const u32 = order === "II" ? le32 : be32;
  const tiff = orientation === undefined ? [] : [...[...order].map((c) => c.charCodeAt(0)), ...u16(42), ...u32(8), ...u16(1), ...u16(0x0112), ...u16(3), ...u32(1), ...u16(orientation), 0, 0, ...u32(0)];
  const exif = orientation === undefined ? [] : [0xff, 0xe1, ...be16(2 + 6 + tiff.length), ...bytes("Exif\0\0"), ...tiff];
  const comment = [0xff, 0xfe, ...be16(5), ...bytes("abc")];
  return bytes([0xff, 0xd8], exif, comment, [0xff, 0xc0, ...be16(17), 8, ...be16(h), ...be16(w), 3]);
}

test("a PNG's size is its header's", () => {
  expect(imageSize(png(96, 32))).toEqual({ w: 96, h: 32 });
  expect(imageSize(png(0, 32)), "an empty side is no size").toBeNull();
  expect(imageSize(png(96, 32).subarray(0, 20)), "a head cut short").toBeNull();
});

test("bytes of no known kind, and nothing, have no size", () => {
  expect(imageSize(new Uint8Array())).toBeNull();
  expect(imageSize(bytes("not an image at all, just words"))).toBeNull();
  expect(imageSize(png(70_000, 10)), "a side past any real image is not believed").toBeNull();
});

test("a data URL's size is read from the head of its base64, of any image kind", () => {
  expect(dataUrlSize(`data:image/png;base64,${base64(png(96, 32))}`)).toEqual({ w: 96, h: 32 });
  expect(dataUrlSize(`data:image/jpeg;name=a.jpg;base64,${base64(jpeg(640, 480, 6))}`)).toEqual({ w: 480, h: 640 });
  expect(dataUrlSize(`data:image/svg+xml,${encodeURIComponent('<svg width="12" height="34"></svg>')}`)).toEqual({ w: 12, h: 34 });
  expect(dataUrlSize("data:text/plain;base64,aGVsbG8=")).toBeNull();
  expect(dataUrlSize("blob:x")).toBeNull();
  expect(dataUrlSize("data:image/png;base64,!!!")).toBeNull();
});
