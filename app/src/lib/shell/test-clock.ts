/**
 * The instant every front test's `Date` starts at (`test-setup.ts`, #2921):
 * a time the suite supplies, never the machine's.
 */

/** A Wednesday afternoon in the pinned zone (Europe/Berlin): 2026-12-16 13:15, 12:15 UTC. */
export const SUITE_NOW = new Date(2026, 11, 16, 13, 15, 0).getTime();

/** The instant `Date` stands at when each test starts: {@link SUITE_NOW}, or what `KNOBAS_TEST_CLOCK` names. */
export function suiteClock(clock: string | undefined = process.env.KNOBAS_TEST_CLOCK): number {
  if (!clock) return SUITE_NOW;
  const time = /^(\d{2}):(\d{2})$/.exec(clock);
  if (time) {
    const at = new Date(SUITE_NOW);
    at.setHours(Number(time[1]), Number(time[2]), 0, 0);
    return at.getTime();
  }
  const whole = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/.exec(clock);
  if (whole) {
    const [year, month, day, hours, minutes] = whole.slice(1).map(Number);
    return new Date(year!, month! - 1, day!, hours!, minutes!, 0, 0).getTime();
  }
  throw new Error(`KNOBAS_TEST_CLOCK=${clock}: expected HH:MM or YYYY-MM-DDTHH:MM`);
}

/**
 * The machine's `Date`, standing at `at` now and advancing with real time from
 * there: "now" (`new Date()`, `Date()`, `Date.now()`) is shifted, and every
 * other call is the machine's own, its dates `instanceof` both.
 */
export function suiteDate(at: number, machine: DateConstructor = Date): DateConstructor {
  const offset = at - machine.now();
  const now = () => machine.now() + offset;
  function SuiteDate(this: unknown, ...args: unknown[]): unknown {
    if (!new.target) return new machine(now()).toString();
    return Reflect.construct(machine, args.length === 0 ? [now()] : args, new.target);
  }
  SuiteDate.prototype = machine.prototype;
  SuiteDate.now = now;
  SuiteDate.parse = machine.parse;
  SuiteDate.UTC = machine.UTC;
  return SuiteDate as unknown as DateConstructor;
}
