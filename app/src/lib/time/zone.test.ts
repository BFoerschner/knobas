/** The zone a view's times are said in (#3002). Tests run in Europe/Berlin (`vite.config.ts`). */
import { describe, expect, test } from "vitest";
import { entryClock, entryTitle } from "../tf/blocks/timeline";
import { whenWords } from "../tf/blocks/step-by-step";
import { clockLabel, instantLabel, secondLabel, stampLabel } from "./format";
import { sameZone, viewZone } from "./zone";

describe("viewZone", () => {
  test("is the zone a view names, by its name, where it is another than the reader's", () => {
    expect(viewZone("UTC")).toBe("UTC");
    expect(viewZone("Pacific/Auckland")).toBe("Pacific/Auckland");
    // Another name with the same clock today is another zone: a rule by offset would switch with the season.
    expect(viewZone("Europe/Paris")).toBe("Europe/Paris");
  });

  test("is none for the reader's own zone, a view that names none, and a name the web view can't resolve", () => {
    expect(viewZone("Europe/Berlin")).toBeNull();
    expect(viewZone(undefined)).toBeNull();
    for (const name of ["", " ", "Europe/Berln", "+02:00", "-0500"]) expect(viewZone(name), name).toBeNull();
  });
});

test("UTC's own names are one zone, as WebKit gives each back as written, and no other two names are", () => {
  for (const name of ["UTC", "Etc/UTC", "GMT", "Etc/GMT", "Etc/GMT0"]) expect(sameZone(name, "UTC"), name).toBe(true);
  for (const name of ["Etc/GMT+2", "Europe/London", "Africa/Abidjan"]) expect(sameZone(name, "UTC"), name).toBe(false);
  expect(sameZone("Europe/Berlin", "Europe/Paris")).toBe(false);
});

describe("a time said in a view's zone", () => {
  const at = "2026-12-01T14:19:58.330Z";
  const now = new Date("2026-12-01T16:00:00Z");

  test("is that zone's clock, and its title names both", () => {
    expect(entryClock(at, "UTC")).toEqual({ clock: "14:19:58", ms: ".330" });
    expect(entryTitle(at, "UTC")).toBe("14:19:58.330 UTC · 15:19:58.330 here");
    expect(entryClock(at)).toEqual({ clock: "15:19:58", ms: ".330" });
    expect(entryTitle(at, null), "no second clock in the reader's own zone").toBeUndefined();
    expect(entryTitle("noon", "UTC")).toBeUndefined();
    expect(whenWords(at, true, null, "UTC")).toEqual({ words: "14:19:58", ms: ".330", title: "14:19:58.330 UTC · 15:19:58.330 here" });
    expect(instantLabel(at, now, null, false, "UTC")).toEqual({ label: "14:19", title: "today 14:19 UTC · today 15:19 here" });
    expect(instantLabel(at, now, null, true, "UTC")).toEqual({ label: "14:19:58", title: "today 14:19:58 UTC · today 15:19:58 here" });
    expect(clockLabel(at, now, true, "UTC")).toBe("14:19");
  });

  test("turns its day at that zone's midnight, yesterday too", () => {
    // 00:15 on 2 December in Auckland; both instants fall on 1 December in Berlin.
    const read = new Date("2026-12-01T11:15:00Z");
    const before = "2026-12-01T10:45:00Z";
    expect(clockLabel(before, read, false, "Pacific/Auckland")).toBe("yesterday 23:45");
    expect(clockLabel(before, read)).toBe("today 11:45");
    expect(instantLabel(before, read, null, false, "Pacific/Auckland")).toEqual({
      label: "yesterday 23:45",
      title: "yesterday 23:45 Pacific/Auckland · today 11:45 here",
    });
    // A minute past midnight is today, at 00, never 24.
    expect(secondLabel("2026-12-01T11:00:05Z", read, false, "Pacific/Auckland")).toBe("today 00:00:05");
    // The weekday and the year are the zone's too.
    expect(stampLabel("2026-11-27T11:30:00Z", read, false, "Pacific/Auckland")).toBe("Sat 00:30");
    const newYear = new Date("2026-12-31T12:00:00Z");
    expect(clockLabel("2026-11-04T12:00:00Z", newYear, false, "Pacific/Auckland"), "it is 2027 there").toBe("5 Nov 2026");
  });

  test("keeps the zone's summer time, and counts days over a change of the clock", () => {
    const summer = "2026-07-01T12:00:00Z";
    expect(entryClock(summer, "America/New_York").clock).toBe("08:00:00");
    expect(entryClock(at, "America/New_York").clock).toBe("09:19:58");
    // New York's clock goes back on 1 November 2026: 05:30Z is 01:30 for the first time, 06:30Z for the second.
    expect(entryClock("2026-11-01T05:30:00Z", "America/New_York").clock).toBe("01:30:00");
    expect(entryClock("2026-11-01T06:30:00Z", "America/New_York").clock).toBe("01:30:00");
    const morning = new Date("2026-11-02T04:30:00Z");
    expect(clockLabel("2026-11-01T04:30:00Z", morning, false, "America/New_York"), "a day of 25 hours").toBe("today 00:30");
    expect(clockLabel("2026-11-01T03:30:00Z", morning, false, "America/New_York")).toBe("yesterday 23:30");
    // An hour Berlin skipped (02:30 on 29 March 2026) exists in UTC.
    expect(entryClock("2026-03-29T02:30:00Z", "UTC").clock).toBe("02:30:00");
  });
});
