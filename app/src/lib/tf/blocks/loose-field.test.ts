import { describe, expect, it } from "vitest";
import { frameLoose, unframeLoose } from "../../ipc/sources";
import { decoded, encoded, heldOf, notEditable, offersWindows1252, unholdable } from "./loose-field";

/** The fixture's EDIFACT line, its buyer `Müller` in ISO 8859-1 (`ü` is 0xfc). */
const EDIFACT = Uint8Array.from([..."NAD+BY+++M"].map((c) => c.charCodeAt(0)).concat([0xfc], [..."ller GmbH'"].map((c) => c.charCodeAt(0))));
const GZIP = Uint8Array.from([0x1f, 0x8b, 0x08, 0x00, 0x41, 0x42]);

describe("a loose-file field's read (#2883)", () => {
  it("reads text whose bytes are not UTF-8 and offers Windows-1252, never applying it", () => {
    const held = heldOf(unframeLoose(frameLoose({ outcome: "read" }, EDIFACT)));
    expect(held.kind).toBe("read");
    if (held.kind !== "read") return;
    expect(offersWindows1252(held)).toBe(true);
    expect(decoded(held, "utf-8")).toContain("M�ller");
    expect(decoded(held, "windows-1252")).toBe("NAD+BY+++Müller GmbH'");
    expect(notEditable(held, "Load/ordersOut")).toBeNull();
  });

  it("is not editable where its bytes are binary or a format known by its first bytes, in the Code page's words", () => {
    const gzip = heldOf({ read: { outcome: "read" }, bytes: GZIP });
    expect(notEditable(gzip, "Load/statusIn")).toBe("A binary file is not edited here");
    const nul = heldOf({ read: { outcome: "read" }, bytes: Uint8Array.from([0x41, 0x00, 0x42]) });
    expect(notEditable(nul, "x")).toBe("A binary file is not edited here");
  });

  it("is not editable where it was too large or is no longer there, and is editable where the mirror kept it", () => {
    expect(notEditable(heldOf({ read: { outcome: "too_large", size: 3 * 1024 * 1024, cap: null }, bytes: new Uint8Array() }), "Load/manifestOut")).toBe(
      "The file is longer than knobas shows, so it is not edited here",
    );
    expect(notEditable(heldOf({ read: { outcome: "gone" }, bytes: new Uint8Array() }), "Load/ackIn")).toBe("The file is no longer on the server, so it is not edited here");
    const kept = heldOf({ read: { outcome: "kept", at: "2026-12-01T11:58:20Z" }, bytes: new TextEncoder().encode("<status/>") });
    expect(kept.kind === "read" && kept.kept).toBe("2026-12-01T11:58:20Z");
    expect(notEditable(kept, "x")).toBeNull();
  });
});

describe("writing an edit back in the set picked (#2883)", () => {
  it("writes Windows-1252 back as one byte a character, so the bytes as read come back unchanged", () => {
    const text = decoded({ kind: "read", bytes: EDIFACT, kept: null, utf8: false }, "windows-1252");
    expect(encoded(text, "windows-1252")).toEqual({ bytes: EDIFACT });
    const euro = encoded("€ ‚ Ÿ", "windows-1252");
    expect(euro).toEqual({ bytes: Uint8Array.from([0x80, 0x20, 0x82, 0x20, 0x9f]) });
  });

  it("names a character the set can't hold, with its line", () => {
    expect(unholdable("UNA\nNAD+BY+++Müller\nNAD+DP+++Kőszeg'", "windows-1252")).toBe("Line 3 holds “ő”, which Windows-1252 can't hold.");
    expect(unholdable("NAD+BY+++Müller €", "windows-1252")).toBeNull();
    expect(unholdable("Kőszeg 🚢", "utf-8")).toBeNull();
  });

  it("writes UTF-8 as UTF-8", () => {
    expect(encoded("Kő", "utf-8")).toEqual({ bytes: new TextEncoder().encode("Kő") });
  });
});
