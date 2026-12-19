/**
 * The zone a view's times are said in (#3002): an adapter's view may name the zone its source's server writes into its
 * logs (`SourceView.zone`), and every clock time and day the shell words from an instant of that view is then said in
 * it. `format.ts` and `timeline.ts` read every instant through {@link wallOf}, so the day, the clock and *yesterday*
 * turn together, at that zone's midnight and by its summer time.
 */

/** The zone a view's times are said in, by the name the view gives it; `null` for the reader's own clock. */
export type ViewZone = string | null;

/** What a clock on the wall says at an instant. `day` counts whole days, so two instants' days compare and subtract. */
export interface Wall {
  year: number;
  /** From 0, as `Date`'s. */
  month: number;
  date: number;
  /** From 0, Sunday. */
  weekday: number;
  hours: number;
  minutes: number;
  seconds: number;
  ms: number;
  day: number;
}

const DAY_MS = 86_400_000;

/** The reader of each zone, `null` for a name the web view can't resolve: made once, since making one costs more than a read. */
const readers = new Map<string, Intl.DateTimeFormat | null>();

function readerOf(zone: string): Intl.DateTimeFormat | null {
  const made = readers.get(zone);
  if (made !== undefined) return made;
  let reader: Intl.DateTimeFormat | null = null;
  // An offset is no zone, though some web views take one: it knows no summer time.
  if (!/^\s*([+-]|$)/.test(zone)) {
    try {
      const numeric = "numeric";
      reader = new Intl.DateTimeFormat("en-US", {
        timeZone: zone, calendar: "gregory", numberingSystem: "latn", hourCycle: "h23",
        year: numeric, month: numeric, day: numeric, hour: numeric, minute: numeric, second: numeric,
      });
    } catch {
      // A name nobody knows reads as none.
    }
  }
  readers.set(zone, reader);
  return reader;
}

/**
 * The zone a view that names `name` says its times in: `null`, the reader's own clock, for a view that names none, for a
 * name the web view can't resolve, and for the reader's own zone. The two zones are compared by the name `Intl` gives
 * each, never by their offset, which would switch with the season.
 */
export function viewZone(name: string | null | undefined): ViewZone {
  if (name === null || name === undefined) return null;
  const zone = readerOf(name)?.resolvedOptions().timeZone;
  return zone === undefined || sameZone(zone, new Intl.DateTimeFormat().resolvedOptions().timeZone) ? null : name;
}

/** UTC's own names: WebKit gives each back as it was written (`Etc/UTC`, `GMT`), where Chromium says `UTC` for all. */
const UTC_NAMES = /^(Etc\/)?(UTC|UCT|GMT|GMT[+-]?0|Greenwich|Universal|Zulu)$/i;

/** Whether two names `Intl` gave back are one zone: the same name, or both a name of UTC. */
export const sameZone = (a: string, b: string): boolean => a === b || (UTC_NAMES.test(a) && UTC_NAMES.test(b));

/** What the clock says at `at` in `zone`, or on the reader's own clock for `null` and for a name nobody knows. */
export function wallOf(at: Date, zone: ViewZone = null): Wall {
  const reader = zone === null ? null : readerOf(zone);
  if (reader === null) {
    return wall(at.getFullYear(), at.getMonth(), at.getDate(), at.getHours(), at.getMinutes(), at.getSeconds(), at.getMilliseconds());
  }
  const part: Record<string, number> = {};
  for (const { type, value } of reader.formatToParts(at)) part[type] = Number(value);
  return wall(part["year"]!, part["month"]! - 1, part["day"]!, part["hour"]!, part["minute"]!, part["second"]!, at.getMilliseconds());
}

function wall(year: number, month: number, date: number, hours: number, minutes: number, seconds: number, ms: number): Wall {
  const day = Date.UTC(year, month, date) / DAY_MS;
  return { year, month, date, weekday: new Date(day * DAY_MS).getUTCDay(), hours, minutes, seconds, ms, day };
}

/** A time's title where its view names another zone than the reader's: the zone's clock by its name, then the reader's. */
export const bothClocks = (there: string, zone: string, here: string): string => `${there} ${zone} · ${here} here`;
