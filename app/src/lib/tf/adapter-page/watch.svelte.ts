/**
 * **The watch** (spec #2719, #2742–#2744, ADR-0067): a shown adapter page read again by itself, so the reader stops
 * pressing ⌘R. Not the sync: it reads the address in front, and what joins it (the rail's open sources), and never
 * starts a run.
 *
 * - **One pace after the last answer.** The next read is one pace after the last one landed, so two reads of the
 *   page are never out at once by the watch's own doing. A tick that comes while a read is still out (a press, the
 *   first read) is skipped; the read's landing sets the next.
 * - **Only while shown.** Nothing is read while the page is hidden (another page in front, the window hidden). On the
 *   return one read is made, if the last is older than the pace; else the count goes on where it was.
 * - **`R` reads now, `L` pauses** ({@link PageWatch.press}, {@link PageWatch.toggle}). A press reads even while paused.
 * - **After a write, 2 s for 20 s** ({@link PageWatch.follow}): a landed write from the page calls it (#2748), paused
 *   or not, as a press reads paused or not; then back to the pace, or to the pause. Those
 *   reads are a person's, not the watch's: they show the write took, which ADR-0042 (amended 2026-11-17) sends in front
 *   for 30 s after a person's write lands.
 * - **A silent source costs less each time.** A read that fails doubles the wait before the next, up to a minute;
 *   the first answer restores the pace.
 * - **Four in flight per source** ({@link heldInFlight}): where the page issues its reads, so the HTTP crate is
 *   unchanged. A fifth waits for one to land. The source's ticks share one of the four (#3057), so an opened page never
 *   waits behind a tick, and a read the page left is called off at the backend and frees its slot at once
 *   (`reads.svelte.ts`).
 *
 * The page owns one watch and tells it what it needs: the pace in force ({@link PageWatch.pace}), whether it is shown
 * ({@link PageWatch.show}), a new address ({@link PageWatch.start}). The watch tells the page nothing but when to read
 * and how: `first`, `press` and `follow` are a person's reads, a `tick` rides the background lane.
 */
import { SvelteMap } from "svelte/reactivity";

import type { Pace } from "../../ipc/entity";
import { secondsLabel } from "../../time/format";

/**
 * Why a read is made: the first of an address and a press are a person's; a tick is the watch's own; a `follow` is the
 * watch's after a write from the page (#2748), a person's still, since it shows the write took (ADR-0042, condition 2).
 */
export type ReadHow = "first" | "press" | "tick" | "follow";

/**
 * How a read ended: an answer landed, the source did not answer, or it no longer counts (the page moved on); or the
 * answer kept in memory was drawn, read from the source within its pace, and the source was asked nothing (#3058).
 */
export type Landed = "answered" | "remembered" | "failed" | "gone" | "put off";

/** The milliseconds between two reads at each pace; `null` reads only on a press. */
export const PACE_MS: Readonly<Record<Pace, number | null>> = { "2s": 2_000, "5s": 5_000, "15s": 15_000, "1m": 60_000, press: null };

/** The paces the reader picks from, fastest first. */
export const PACES: readonly Pace[] = ["2s", "5s", "15s", "1m", "press"];

/** Each pace as the *Live* menu and Settings name it (#2743). */
export const PACE_LABEL: Readonly<Record<Pace, string>> = { "2s": "Every 2 seconds", "5s": "Every 5 seconds", "15s": "Every 15 seconds", "1m": "Every minute", press: "Only when I press R" };

/** Each pace inside a sentence, as Settings says what it saved: *Harbour reads yard every 5 seconds while it is shown.* */
export const PACE_SAID: Readonly<Record<Pace, string>> = { "2s": "every 2 seconds", "5s": "every 5 seconds", "15s": "every 15 seconds", "1m": "every minute", press: "only when you press R" };

/** After a write from the page: read every 2 s, for 20 s (ADR-0067). */
export const FOLLOW_EVERY_MS = 2_000;
export const FOLLOW_FOR_MS = 20_000;

/** A silent source's wait doubles up to this. */
export const LONGEST_WAIT_MS = 60_000;

/** The wait between reads of a source whose last `fails` reads failed in a row, `every` its wait while it answers: half as often for each, up to a minute (user story 48). */
export function backedOff(every: number, fails: number): number {
  return fails === 0 ? every : Math.min(LONGEST_WAIT_MS, every * 2 ** fails);
}

export interface WatchPorts {
  /** Read the address in front; settles when the read has ended. */
  read: (how: ReadHow) => Promise<Landed>;
  /** When the source gave the answer a `remembered` read drew (`Date.now()`): the next read is one pace after it. */
  answeredAt?: () => number | null;
}

export class PageWatch {
  /** The pace in force: the view's own, else the reader's choice for the source, else the source's default. */
  pace = $state<Pace>("15s");
  /** `L`: nothing is read by itself until it is pressed again. */
  paused = $state(false);
  /** Whether the page is in front and the window visible. */
  shown = $state(false);
  /** How many reads in a row found no answer; 0 once one lands. */
  fails = $state(0);
  /** When the next read goes, as `Date.now()` counts; `null` while none is due by itself. */
  next = $state<number | null>(null);
  /** The clock the countdown draws from, moved each second while a read is due. */
  now = $state(Date.now());
  /** Until when the page is read at the write's pace. */
  followUntil = $state(0);
  /** When the last read landed, answered or not; `null` before the first. */
  last = $state<number | null>(null);

  readonly #ports: WatchPorts;
  /** Reads under way, of this address. */
  #out = 0;
  /** Each address's turn: a read of an earlier one lands nowhere. */
  #turn = 0;
  #timer: ReturnType<typeof setTimeout> | null = null;
  #clock: ReturnType<typeof setInterval> | null = null;
  /** Reads that go with each of the page's own: the rail's open sources (#2735). */
  readonly #beside = new Set<(how: ReadHow) => unknown>();

  constructor(ports: WatchPorts) {
    this.#ports = ports;
  }

  /** The milliseconds to the next read by itself, from the last one; `null` while none goes by itself. */
  wait(now: number = Date.now()): number | null {
    const base = this.every(now);
    if (base === null) return null;
    return backedOff(base, this.fails);
  }

  /**
   * The milliseconds between reads by themselves of a source that answers: the pace, or a follow's 2 s; `null` while
   * none goes by itself. A silent rail source doubles it on its own count (`PageRails.due`, #2770).
   */
  every(now: number = Date.now()): number | null {
    const following = now < this.followUntil;
    // A follow is the reader's own write showing it took, as a press is: it reads while paused too.
    if (this.paused && !following) return null;
    return following ? FOLLOW_EVERY_MS : PACE_MS[this.pace];
  }

  /** A new address: its first read, a person's, at once. What the last address learned of the source goes with it. */
  start(): void {
    this.#turn += 1;
    this.#out = 0;
    this.fails = 0;
    this.last = null;
    this.#read("first");
  }

  /** `R`, `⌘R`, *Read now*: read now, as a person, paused or not. */
  press(): void {
    this.#read("press");
  }

  /** `L`: pause, or go on. Going on reads at once when the last read is older than the pace. */
  toggle(): void {
    this.paused = !this.paused;
    this.#schedule();
  }

  /** The page's pace changed: the next read is one new pace after the last. */
  setPace(pace: Pace): void {
    if (pace === this.pace) return;
    this.pace = pace;
    this.#schedule();
  }

  /**
   * After a write from the page (#2748): read every 2 s for 20 s, then back to the pace. The next read is 2 s after
   * the last, or now when that is past.
   */
  follow(): void {
    this.followUntil = Date.now() + FOLLOW_FOR_MS;
    this.#schedule();
  }

  /**
   * The page came in front, or went away. Hidden, nothing is read; back, one read when the last is older than the
   * pace (the schedule finds it due), else the count goes on. Before the first read has landed there is nothing to
   * go on from: the page's {@link start} reads.
   */
  show(shown: boolean): void {
    if (shown === this.shown) return;
    this.shown = shown;
    this.#schedule();
  }

  /** A read that goes with each of the page's own (the rail's open sources); the answer takes it off. */
  join(read: (how: ReadHow) => unknown): () => void {
    this.#beside.add(read);
    return () => this.#beside.delete(read);
  }

  /** The page is gone: nothing more is read, and no read under way counts. */
  stop(): void {
    this.#turn += 1;
    this.#out = 0;
    this.shown = false;
    this.#clear();
  }

  /** Whether a read is out now. */
  get reading(): boolean {
    return this.#out > 0;
  }

  #read(how: ReadHow): void {
    const turn = this.#turn;
    this.#out += 1;
    this.#clearTimer();
    // The page's own read first: at a tick it takes the source's one tick slot (#3057), and the rail's waits behind it.
    void this.#ports.read(how).then(
      (landed) => this.#landed(turn, landed),
      () => this.#landed(turn, "failed"),
    );
    for (const read of this.#beside) read(how);
  }

  #landed(turn: number, landed: Landed): void {
    if (turn !== this.#turn) return;
    this.#out = Math.max(0, this.#out - 1);
    // A read a later one overtook (a tick behind a press that answered first) lands nowhere, but when it is the last
    // out, the next read is set from the one that did land, or the watch would stop.
    if (landed === "gone") {
      if (this.#out === 0) this.#schedule();
      return;
    }
    // A tick a person's read called off for its slot ({@link heldInFlight}): no answer and no failure, so the source's
    // count of failures stands, and the next tick is one pace on, not at once.
    if (landed === "put off") {
      this.last = Date.now();
      this.#schedule();
      return;
    }
    // An answer drawn from memory was read when the source gave it: the next read is one pace after that (#3058).
    this.last = landed === "remembered" ? (this.#ports.answeredAt?.() ?? Date.now()) : Date.now();
    this.fails = landed === "failed" ? this.fails + 1 : 0;
    this.#schedule();
  }

  /**
   * A tick. Armed only while the page is shown and no read is out ({@link #schedule}), and disarmed by every read, so a
   * tick never goes beside a read still out: that read's landing sets the next.
   */
  #tick(): void {
    this.#timer = null;
    this.#read(Date.now() < this.followUntil ? "follow" : "tick");
  }

  #schedule(): void {
    this.#clearTimer();
    const now = Date.now();
    this.now = now;
    const wait = this.wait(now);
    if (!this.shown || wait === null || this.last === null) {
      this.next = null;
      this.#stopClock();
      return;
    }
    this.next = this.last + wait;
    if (this.#out > 0) return;
    this.#timer = setTimeout(() => this.#tick(), Math.max(0, this.next - now));
    this.#startClock();
  }

  #startClock(): void {
    if (this.#clock !== null) return;
    this.#clock = setInterval(() => {
      this.now = Date.now();
      // A follow ran out: back to the pace, counted from the last read.
      if (this.followUntil !== 0 && this.now >= this.followUntil) {
        this.followUntil = 0;
        this.#schedule();
      }
    }, 1_000);
  }

  #stopClock(): void {
    if (this.#clock !== null) clearInterval(this.#clock);
    this.#clock = null;
  }

  #clearTimer(): void {
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
  }

  #clear(): void {
    this.#clearTimer();
    this.#stopClock();
    this.next = null;
  }
}

/** A pace in the words the control and its menu say, a length's one spelling: *2s*, *1m* (`secondsLabel`). */
export function paceWords(ms: number): string {
  return secondsLabel(Math.round(ms / 1_000));
}

/** What the *Live* control says: its word, its title, how much of the wait is left (1 just after a read), its tone. */
export interface LiveWords {
  word: string;
  title: string;
  left: number;
  tone: "on" | "off" | "bad";
}

/** What the *Live* control says of `watch` at `now`, reading `source`; `own` while the view's own pace is in force. */
export function liveWords(watch: PageWatch, source: string, now: number, own = false): LiveWords {
  const wait = watch.wait(now);
  const next = watch.next;
  const inSeconds = next === null ? null : Math.max(0, Math.ceil((next - now) / 1_000));
  const left = next === null || wait === null || wait === 0 ? 1 : Math.min(1, Math.max(0, (next - now) / wait));
  // `L` says *Paused* whatever the source did: the reader's own press is what the control answers first.
  if (watch.paused) {
    const silent = watch.fails > 0 ? `${source} did not answer the last read. ` : "";
    return { word: "Paused", title: `${silent}Not reading by itself. Press L to go on, R to read once.`, left: 0, tone: "off" };
  }
  if (watch.fails > 0) {
    const again = inSeconds === null ? "Press R to ask again." : `Asked again in ${secondsLabel(inSeconds)}.`;
    return { word: "No answer", title: `${source} did not answer. ${again}`, left, tone: "bad" };
  }
  if (wait === null) return { word: "On a press", title: own ? "This view is read only when you press R." : "Read only when you press R.", left: 0, tone: "off" };
  const following = now < watch.followUntil;
  const counting = inSeconds === null ? "" : ` Next read in ${secondsLabel(inSeconds)}.`;
  const why = following
    ? `Every ${paceWords(wait)} for a while after your write.`
    : own
      ? `This view is read every ${paceWords(wait)} of its own while it is shown.`
      : `Read again every ${paceWords(wait)} while this page is shown.`;
  return { word: `Live ${paceWords(wait)}`, title: `${why}${counting}`, left, tone: "on" };
}

/** The most reads of one source's pages out at once (ADR-0067): older servers fell over under bursts. */
export const IN_FLIGHT_MOST = 4;

/** How a read takes its slot ({@link heldInFlight}). */
export interface InFlightHow {
  /**
   * A watch's tick (#3057): a source's ticks share one of its four slots, so at most one is out, and a person's read that
   * waits goes before any tick that waits. A page opened while others tick is read at once.
   */
  tick?: boolean;
  /**
   * The call ends when the signal aborts while it is out, as a page read the backend calls off does (#3057): its slot is
   * freed at once and it rejects with the signal's reason, without waiting for the backend to answer.
   */
  endsOnAbort?: boolean;
}

/**
 * One source's reads: how many are out, how many of them ticks, who waits, a person's reads before the ticks, and how to
 * call off the tick that is out.
 */
interface Slots {
  going: number;
  ticking: number;
  people: (() => void)[];
  ticks: (() => void)[];
  putOff: (() => void) | null;
}

/**
 * Why a tick ended unanswered: a person's read found the source's four slots taken, one by this tick, and took its slot
 * (the Fable ruling for Björn on #3057, 2026-12-18). No failure: the tick reads again at its next pace.
 */
export class PutOff extends Error {
  constructor() {
    super("A person's read took this tick's slot.");
    this.name = "PutOff";
  }
}

const slots = new Map<string, Slots>();

function slotsOf(sourceId: string): Slots {
  let one = slots.get(sourceId);
  if (one === undefined) slots.set(sourceId, (one = { going: 0, ticking: 0, people: [], ticks: [], putOff: null }));
  return one;
}

/** Whether a read of this kind may go now. */
function free(one: Slots, tick: boolean): boolean {
  return one.going < IN_FLIGHT_MOST && (!tick || one.ticking === 0);
}

/** Start what waits while slots are free: a person's reads first, then a tick where no tick is out. */
function pump(sourceId: string): void {
  const one = slotsOf(sourceId);
  for (;;) {
    const next = one.going < IN_FLIGHT_MOST ? (one.people.shift() ?? (one.ticking === 0 ? one.ticks.shift() : undefined)) : undefined;
    if (next === undefined) return;
    next();
  }
}

/**
 * Run `call`, a read of `sourceId`'s page, once fewer than {@link IN_FLIGHT_MOST} of that source's are out: a fifth
 * waits for one to land, and goes in the order it was asked. One whose `signal` aborts while it waits is dropped, never
 * called, and rejects with the signal's reason (a form's direct call on *Discard*, spec #2870: a typed secret waits
 * nowhere); one already out runs on, unless `how` says it ends on the abort ({@link InFlightHow}). A tick waits for the
 * source's one tick slot (#3057). `call` runs when its turn comes, so what it checks first is checked then.
 *
 * **A tick gives way to a person** (the Fable ruling for Björn on #3057): a person's read that finds all four slots
 * taken while a tick is out calls that tick off and takes its slot at once. `call` is handed the signal to send its read
 * under: the caller's, and for a tick one that also aborts when it is put off, so the backend calls the read off. The
 * tick rejects with {@link PutOff}.
 */
export function heldInFlight<T>(
  sourceId: string,
  call: (signal?: AbortSignal) => Promise<T>,
  signal?: AbortSignal,
  how: InFlightHow = {},
): Promise<T> {
  const tick = how.tick === true;
  return new Promise<T>((resolve, reject) => {
    if (signal?.aborted === true) {
      reject(signal.reason);
      return;
    }
    const one = slotsOf(sourceId);
    const waiting = tick ? one.ticks : one.people;
    const drop = () => {
      const at = waiting.indexOf(go);
      if (at < 0) return;
      waiting.splice(at, 1);
      reject(signal?.reason);
    };
    const go = () => {
      signal?.removeEventListener("abort", drop);
      one.going += 1;
      if (tick) one.ticking += 1;
      let held = true;
      // A tick's read goes under a signal of its own, aborted with the caller's or when it is put off.
      const sent = tick ? new AbortController() : null;
      const follow = () => sent?.abort(signal?.reason);
      const release = () => {
        if (!held) return;
        held = false;
        one.going -= 1;
        if (tick) {
          one.ticking -= 1;
          if (one.putOff === putOff) one.putOff = null;
        }
        signal?.removeEventListener("abort", ended);
        signal?.removeEventListener("abort", follow);
        pump(sourceId);
      };
      // Called off while out: the slot is free now, and the late answer lands nowhere.
      const ended = () => {
        release();
        reject(signal?.reason);
      };
      const putOff = () => {
        sent?.abort(new PutOff());
        release();
        reject(new PutOff());
      };
      if (sent !== null) {
        one.putOff = putOff;
        if (signal?.aborted === true) follow();
        else signal?.addEventListener("abort", follow, { once: true });
      }
      if (how.endsOnAbort === true) signal?.addEventListener("abort", ended, { once: true });
      call(sent?.signal ?? signal)
        .then(resolve, reject)
        .finally(release);
    };
    // A tick goes behind any person's read that waits.
    if (free(one, tick) && (!tick || one.people.length === 0)) go();
    else {
      waiting.push(go);
      signal?.addEventListener("abort", drop, { once: true });
      // A person's read never waits behind a tick: the tick out gives its slot up.
      if (!tick) one.putOff?.();
    }
  });
}

/**
 * The sources a shown page found silent, by id, with their names: the status bar names each while its page keeps
 * the last answer under the held line (#2744).
 */
export const silentSources = new SvelteMap<string, string>();

/**
 * Why each source's latest rail read failed, in the backend's words, until it answers again (#2737): the source's
 * health line says it (`settings.ts`' `sourceState`), on whichever page the reader is, as knobas last found it. A read
 * stopped at the adapter's deadline or memory cap names the limit (ADR-0028).
 */
export const unanswered = new SvelteMap<string, string>();

/**
 * Where a component was stopped (ADR-0028), out of the host's wording ("... was stopped at its deadline of 600 s" / "its
 * memory cap of 64 MiB", `Exceeded` in knobas-wasm-host's limits.rs). Null for any other error.
 */
export function stoppedAt(error: string | null | undefined): string | null {
  const m = /was stopped at (its (?:deadline|memory cap) of \d+ (?:s|MiB))/.exec(error ?? "");
  return m ? m[1]! : null;
}

/**
 * That a source did not answer, and why, in the backend's words, or where it was stopped (#2737): the one wording of
 * `unanswered`, under the source's top row on its page's rail and on its health line in Settings (#2770).
 */
export function silentLine(why: string): string {
  const stopped = stoppedAt(why);
  return stopped ? `Did not answer, stopped at ${stopped}` : `Did not answer: ${why}`;
}

/** Tests only: forget the reads out and the silent sources. */
export function forgetWatch(): void {
  slots.clear();
  silentSources.clear();
  unanswered.clear();
}
