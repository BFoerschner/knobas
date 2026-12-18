/**
 * The one place a duration, a clock reading or an entity key is spelled
 * (#1678).
 *
 * Before this module five functions each wrote a length their own way and two
 * wrote "when": two of them were both called `hm` and took different units
 * (seconds in one, minutes in the other), so a page importing the wrong one
 * was off by sixty and the type checker could not tell. The names here carry
 * the unit instead.
 *
 * Minutes, never decimal hours, and never days: the timesheet is
 * minute-granular with no rounding (CONTEXT.md, *Timesheet*), and how long a
 * working day is belongs to the source's settings.
 *
 * Every "when" is the reader's clock, or the zone's a view names (`zone`,
 * #3002; `zone.ts`), which its day turns by too.
 */
import { bothClocks, wallOf, type ViewZone, type Wall } from "./zone";

/**
 * The key half of an entity id, past its first colon only: `jira:PAY-231`
 * reads `PAY-231`, `confluence:ENG:SEPA design` reads `ENG:SEPA design`. The
 * one copy: `house-rules.test.ts` refuses the slice written in place (#1986).
 */
export function keyOf(entityId: string): string {
  return entityId.slice(entityId.indexOf(":") + 1);
}

/** A length given in **minutes**: `2h 10m`, `45m`, `3h`. */
export function minutesLabel(minutes: number): string {
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours === 0) return `${rest}m`;
  return rest === 0 ? `${hours}h` : `${hours}h ${rest}m`;
}

/**
 * A length given in **seconds**, as a run's: `38s`, `4m 12s`, `4m`, and from an hour {@link minutesLabel}'s `1h 2m`, where
 * the seconds stop mattering. One spelling with the timesheet's, so a run and a worklog read alike (design system, Words).
 */
export function secondsLabel(seconds: number): string {
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes >= 60) return minutesLabel(minutes);
  const rest = seconds % 60;
  return rest === 0 ? `${minutes}m` : `${minutes}m ${rest}s`;
}

const pad = (n: number) => String(n).padStart(2, "0");

/**
 * A run's length in its row (#2574, the mockup's `length`): {@link secondsLabel}'s words with the smaller unit always
 * said in two figures (`4m 05s`, `1h 02m`). Running, it ticks and keeps its width within a minute in tabular figures;
 * ended, the same words say what it took.
 */
export function runLengthLabel(seconds: number): string {
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes >= 60) return `${Math.floor(minutes / 60)}h ${pad(minutes % 60)}m`;
  return `${minutes}m ${pad(seconds % 60)}s`;
}
const clockOf = (at: Wall) => `${pad(at.hours)}:${pad(at.minutes)}`;

/** `today`, `yesterday` or `null` for an older (or later) day, in the calendar both are read in. */
function dayWord(at: Wall, now: Wall): "today" | "yesterday" | null {
  if (at.day === now.day) return "today";
  return at.day === now.day - 1 ? "yesterday" : null;
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** The one date form: `4 Nov`, and `4 Nov 2025` in another year than `now`'s. */
function dateWords(at: Wall, now: Wall): string {
  const date = `${at.date} ${MONTHS[at.month]}`;
  return at.year === now.year ? date : `${date} ${at.year}`;
}

/**
 * {@link dateWords} read in UTC, for a stamp that means the same on two machines: `ago` past a day, and the date a view's
 * meta carries. `now`'s year is UTC's too, so a stamp at a new year's midnight names its year the same way everywhere.
 */
export function utcDateWords(at: Date, now: Date): string {
  return dateWords(wallOf(at, "UTC"), wallOf(now, "UTC"));
}

const VIEW_DATE = /(^|\s)(\d{4}-\d{2}-\d{2})$/;

/**
 * A view row's meta in the one date form: `knobas_source::view::ago` writes an ISO date past a day, alone
 * (`2026-08-21`) or at the end of a line (`mara · 2026-08-21`), and the crate is a frozen surface, so the read says it
 * here. Anything else, *5 h ago* or a branch's name, stays as the source wrote it (F-049, F-221).
 */
export function viewDate(meta: string, now: Date = new Date()): string {
  return meta.replace(VIEW_DATE, (_, lead: string, iso: string) => {
    const at = new Date(`${iso}T00:00:00Z`);
    return Number.isNaN(at.getTime()) ? `${lead}${iso}` : `${lead}${utcDateWords(at, now)}`;
  });
}

const VIEW_STAMP = /^(\d{4}-\d{2}-\d{2}) (\d{2}:\d{2})(?: ([+-]\d{2}:\d{2}))?$/;

/**
 * A time a view writes to the minute (`2026-08-22 09:30 +02:00`, a pull request's conversation) on the ladder of
 * {@link stampLabel}. Anything else stays as the source wrote it (F-221).
 */
export function viewStamp(value: string, now: Date = new Date()): string {
  const found = VIEW_STAMP.exec(value);
  if (found === null) return value;
  return stampLabel(`${found[1]}T${found[2]}:00${found[3] ?? ""}`, now) || value;
}

/** Whether `at` fell in the six days before yesterday's end, so its weekday names one day only. */
function thisPastWeek(at: Wall, now: Wall): boolean {
  const days = now.day - at.day;
  return days > 0 && days < 7;
}

/**
 * An instant against `now`, on the one ladder a row's date climbs (F-049): the
 * time with its word, `today 11:48`, then `yesterday 16:05`, then the weekday
 * for the week past, `Wed 14:32`, then the date, `4 Nov`.
 * `never` for a source that never said; `""` for an instant that is not one.
 *
 * `bare` drops the word on today (`11:48`) for a column that is only ever
 * read as recent. Yesterday is worded the same either way, so two surfaces
 * showing one instant never disagree about which day it was. A row under a date
 * heading says neither: {@link timeLabel}. An age in a sentence stays an age:
 * {@link ageLabel}.
 */
export function clockLabel(iso: string | null, now: Date = new Date(), bare = false, zone: ViewZone = null): string {
  if (iso === null) return "never";
  const instant = new Date(iso);
  if (Number.isNaN(instant.getTime())) return "";
  const [at, today] = [wallOf(instant, zone), wallOf(now, zone)];
  const word = dayWord(at, today);
  if (word !== null) return bare && word === "today" ? clockOf(at) : `${word} ${clockOf(at)}`;
  return thisPastWeek(at, today) ? `${DAYS[at.weekday]} ${clockOf(at)}` : dateWords(at, today);
}

/**
 * {@link clockLabel} for a line that says when something was written or
 * taken (a comment, a backup, a sync run), where an older day keeps its
 * clock: `today 09:35`, `yesterday 17:41`, `Wed 14:32`, `12 Aug 09:14`. `bare`
 * drops the word on today as there. `""` for an instant that is not one (#1986).
 */
export function stampLabel(iso: string, now: Date = new Date(), bare = false, zone: ViewZone = null): string {
  const instant = new Date(iso);
  if (Number.isNaN(instant.getTime())) return "";
  const [at, today] = [wallOf(instant, zone), wallOf(now, zone)];
  return dayWord(at, today) === null && !thisPastWeek(at, today) ? `${dateWords(at, today)} ${clockOf(at)}` : clockLabel(iso, now, bare, zone);
}

/**
 * {@link stampLabel}'s ladder said to the second, for an adapter table's column whose `grain` is `second` (#2976), as a
 * server's log needs where five events share a minute: `11:30:12`, `yesterday 16:05:09`, `Wed 14:32:40`, `4 Nov
 * 14:32:40`. Never the millisecond: a record read that finely is a timeline. `""` for an instant that is not one.
 */
export function secondLabel(iso: string, now: Date = new Date(), bare = false, zone: ViewZone = null): string {
  const instant = new Date(iso);
  if (Number.isNaN(instant.getTime())) return "";
  const [at, today] = [wallOf(instant, zone), wallOf(now, zone)];
  const clock = `${clockOf(at)}:${pad(at.seconds)}`;
  const word = dayWord(at, today);
  if (word !== null) return bare && word === "today" ? clock : `${word} ${clock}`;
  return `${thisPastWeek(at, today) ? DAYS[at.weekday] : dateWords(at, today)} ${clock}`;
}

/**
 * Column track widths (px, including `.tf-vt-instant`'s 12 px horizontal padding at Inter 13 px tabular figures)
 * required to draw each instant form without clipping (#2936).
 */
const FIT_TODAY_SEC = 72;
const FIT_WEEK_MIN = 84;
const FIT_FULL_YEAR = 98;
const FIT_DATE_MIN = 102;
const FIT_WEEK_SEC = 104;
const FIT_YESTERDAY_MIN = 116;
const FIT_DATE_SEC = 122;
const FIT_YESTERDAY_SEC = 136;
const FIT_FULL_YEAR_SEC = 160;

/** An adapter table's instant cell: the fitted visible text and the full stamp for hover (`title`). */
export interface InstantLabel {
  label: string;
  title: string;
}

/**
 * An instant formatted to fit an adapter table column's capped track width `widthPx` (#2936), with the full stamp
 * (`stampLabel` or `secondLabel`) always returned in `title` for hover. When `widthPx` is `null` (a flexible track) or
 * wide enough, `label` matches `clockLabel(iso, now, true)` (or `secondLabel(iso, now, true)` when `second` is true).
 * Narrower fixed columns step down along the same vocabulary — e.g. `yesterday 20:15` becomes `Mon 20:15` in 84 px and
 * `14 Dec` in 64 px, and `28 Sep 2025` becomes `28 Sep '25` in 84 px and `28 Sep` in 64 px — so an older day's time
 * is never sliced off mid-character. In a view's `zone` (#3002) both are said there, and `title` has the reader's stamp too.
 */
export function instantLabel(iso: string, now: Date = new Date(), widthPx: number | null = null, second = false, zone: ViewZone = null): InstantLabel {
  const instant = new Date(iso);
  if (Number.isNaN(instant.getTime())) return { label: "", title: "" };
  const [at, today] = [wallOf(instant, zone), wallOf(now, zone)];
  const fits = (need: number) => widthPx === null || widthPx >= need;
  const clock = clockOf(at);
  const clockSec = `${clock}:${pad(at.seconds)}`;
  const shortDate = `${at.date} ${MONTHS[at.month]}`;
  const sameYear = at.year === today.year;
  const fullDate = sameYear ? shortDate : `${shortDate} ${at.year}`;
  const shortYear = `${shortDate} '${pad(Math.abs(at.year) % 100)}`;
  const word = dayWord(at, today);
  const stamp = (of: ViewZone) => (second ? secondLabel(iso, now, false, of) : stampLabel(iso, now, false, of));
  const title = zone === null ? stamp(null) : bothClocks(stamp(zone), zone, stamp(null));

  let label: string;
  if (word === "today") {
    label = second && fits(FIT_TODAY_SEC) ? clockSec : clock;
  } else if (word === "yesterday" && fits(second ? FIT_YESTERDAY_SEC : FIT_YESTERDAY_MIN)) {
    label = `yesterday ${second ? clockSec : clock}`;
  } else if (thisPastWeek(at, today)) {
    if (second && fits(FIT_WEEK_SEC)) label = `${DAYS[at.weekday]} ${clockSec}`;
    else if (fits(FIT_WEEK_MIN)) label = `${DAYS[at.weekday]} ${clock}`;
    else label = shortDate;
  } else if (sameYear) {
    if (second && fits(FIT_DATE_SEC)) label = `${shortDate} ${clockSec}`;
    else if (second && fits(FIT_DATE_MIN)) label = `${shortDate} ${clock}`;
    else label = shortDate;
  } else {
    if (second && fits(FIT_FULL_YEAR_SEC)) label = `${fullDate} ${clockSec}`;
    else if (fits(FIT_FULL_YEAR)) label = fullDate;
    else if (fits(FIT_WEEK_MIN)) label = shortYear;
    else label = shortDate;
  }

  return { label, title };
}

/** The time alone, for a row under a heading that already names its day (F-049). `""` for an instant that is not one. */
export function timeLabel(iso: string): string {
  const at = new Date(iso);
  return Number.isNaN(at.getTime()) ? "" : clockOf(wallOf(at));
}

/** A date heading over rows of one day: `Today`, `Yesterday`, else `Wed 4 Nov`. */
export function dayHeadingLabel(on: Date, now: Date = new Date()): string {
  const [at, today] = [wallOf(on), wallOf(now)];
  const word = dayWord(at, today);
  if (word === "today") return "Today";
  if (word === "yesterday") return "Yesterday";
  return `${DAYS[at.weekday]} ${dateWords(at, today)}`;
}

/**
 * How long ago an instant was, without the *ago*: `38 min`, `2 h`, `3 days`,
 * never under `1 min`. The stale line's *data is 38 min old* and the status
 * bar's *synced 4 min ago* (`shell/time.ts`, `ago`) both say it (#1986).
 *
 * An age, not a length: a timesheet length is {@link minutesLabel}'s `38m`.
 */
export function ageLabel(iso: string, now: Date = new Date()): string {
  const minutes = Math.max(1, Math.round((now.getTime() - new Date(iso).getTime()) / 60_000));
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `${hours} h`;
  return `${Math.round(hours / 24)} days`;
}
