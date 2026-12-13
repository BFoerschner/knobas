import { describe, expect, it } from "vitest";

import { spanBar, spanScale } from "./span";

const at = (secs: number) => new Date(Date.UTC(2026, 11, 1, 12, 0, secs)).toISOString().replace(/\.\d{3}Z$/, "Z");
const ms = (secs: number) => Date.UTC(2026, 11, 1, 12, 0, secs);

describe("a table's span column (spec #2939, #2941)", () => {
  it("is drawn on one scale, from the earliest start to the latest end among its rows", () => {
    const spans = [
      { from: at(10), to: at(20) },
      { from: at(0), to: at(5) },
      { from: at(30), to: at(40) },
    ];
    expect(spanScale(spans, ms(100))).toEqual({ from: ms(0), to: ms(40) });
    expect(spanBar(spans[0]!, spanScale(spans, ms(100))!, ms(100))).toEqual({ left: 25, width: 25, running: false, pieces: [] });
    expect(spanBar(spans[2]!, spanScale(spans, ms(100))!, ms(100))).toMatchObject({ left: 75, width: 25 });
  });

  it("reaches a running span to now, and the scale with it", () => {
    const spans = [
      { from: at(0), to: at(10) },
      { from: at(20), to: null },
    ];
    const scale = spanScale(spans, ms(40))!;
    expect(scale).toEqual({ from: ms(0), to: ms(40) });
    expect(spanBar(spans[1]!, scale, ms(40))).toEqual({ left: 50, width: 50, running: true, pieces: [] });
    // Ten seconds on, it has moved on, and the finished one is drawn smaller.
    const later = spanScale(spans, ms(50))!;
    expect(spanBar(spans[1]!, later, ms(50))).toMatchObject({ left: 40, width: 60 });
    expect(spanBar(spans[0]!, later, ms(50))).toMatchObject({ left: 0, width: 20 });
  });

  it("draws a loop's passes in pieces, each where it ran within the span", () => {
    const span = {
      from: at(0),
      to: at(40),
      pieces: [
        { from: at(10), to: at(20) },
        { from: at(20), to: at(30) },
      ],
    };
    expect(spanBar(span, spanScale([span], ms(99))!, ms(99)).pieces).toEqual([
      { left: 25, width: 25 },
      { left: 50, width: 25 },
    ]);
  });

  it("has no scale without a span it can read, and draws one of no length at its start", () => {
    expect(spanScale([], ms(0))).toBeNull();
    expect(spanScale([{ from: "noon", to: null }], ms(0))).toBeNull();
    const one = { from: at(10), to: at(10) };
    expect(spanBar(one, spanScale([one], ms(99))!, ms(99))).toEqual({ left: 0, width: 0, running: false, pieces: [] });
  });
});
