/**
 * The sections opened ahead of their press (the ux13-overs pass, 2026-11-15): once the window is ready and the reader
 * has been still a moment, the shell opens each section's page hidden, one at a time, as keep-alive holds a page the
 * reader left (`kept-pages.svelte.ts`), so the first press of its nav entry shows a page already built.
 *
 * A first open cost about twice a later one: at CPU 4x on the saved scale database Builds drew in 231 ms first and in
 * 107 when built again later, Tickets' board 191 and 94, Monitors 253 and 62, nearly all of it the engine running the
 * page's code and laying out its styles for the first time. Held, the press is a return: 45 to 75 ms.
 *
 * Each page goes into a free room of *Pages kept open* behind every page held, so it never drops a page the reader
 * left, and *Pages kept open* at 0 opens none. Each waits for a second with no key, press, pointer move, wheel or scroll and for the
 * window to be idle, so its build never lands in the reader's input. The page is hidden from its first frame: it
 * reads what it draws (the answer cache warmed most of it), pauses what it does while hidden (#2249) and takes no keys.
 */
import { holdAhead } from "./kept-pages.svelte";
import type { Section } from "./route";
import { aheadSections } from "./sections.svelte";

/**
 * The built-in sections opened ahead, most used first, as the list (`sections.svelte.ts`) gives them at the start:
 * each a page whose first open was over its line or near it. {@link openAhead} reads the list as it goes, so a section
 * added at run time and opened ahead is held too.
 */
export const AHEAD: readonly Section[] = aheadSections();

/** How long the reader must have been still before a page is opened, ms. */
export const AHEAD_QUIET_MS = 1000;

let lastInput = 0;
const heard = () => (lastInput = performance.now());
/**
 * The reader's input, which the waits below hear; a pointer on its way to a press counts too (Fable's ruling). So does a
 * field's `input`: a colour picker's drag happens in the system's own popup, and all the page hears of it is an `input` a
 * pick, so a page built ahead landed in the drag (knobas's WebView2 window, the Theme editor's picker, the ux30 end gate,
 * 2026-11-24).
 */
const INPUT = ["keydown", "pointerdown", "pointermove", "wheel", "scroll", "touchstart", "input"] as const;
let listening = false;
/** Hears the reader's input from now on, for the whole session: a page built ahead later waits on it too. */
function listenForInput(): void {
  if (listening || typeof addEventListener !== "function") return;
  listening = true;
  for (const event of INPUT) addEventListener(event, heard, { capture: true, passive: true });
  heard();
}

function idle(): Promise<void> {
  return new Promise((resolve) => {
    if (typeof requestIdleCallback === "function") requestIdleCallback(() => resolve(), { timeout: 2000 });
    else setTimeout(resolve, 50);
  });
}

/**
 * Once the reader has been still {@link AHEAD_QUIET_MS} and the window is idle: when something is built ahead of its
 * press, here a section's page, and a repository's Compare (`TfRepo.svelte`, the compare-first-open pass, 2026-11-20).
 */
export async function quietAndIdle(): Promise<void> {
  listenForInput();
  for (;;) {
    const since = performance.now() - lastInput;
    if (since < AHEAD_QUIET_MS) await new Promise((resolve) => setTimeout(resolve, AHEAD_QUIET_MS - since));
    await idle();
    if (performance.now() - lastInput >= AHEAD_QUIET_MS) return;
  }
}

/** Two frames, so the page before has drawn and its reads have gone out before the next is built. */
function twoFrames(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
}

let started = false;
let built: () => void = () => {};
/**
 * Settles once the sections opened ahead are built, or left (a shell taken down): what warms after them waits for it
 * (`doc-warm.ts`), so it never goes ahead of a section. Never where no section is opened ahead this session.
 */
export const aheadBuilt: Promise<void> = new Promise((resolve) => (built = resolve));

/**
 * Opens the sections opened ahead (`sections`, the list's by default) hidden, one at a time, each once the window is
 * `ready()` and `wait` has passed (the reader still and the window idle); never the section `current()` is in, and none
 * under jsdom unless a test hands its own `wait`. Once a session: a section added after the last one is built and
 * `added` has settled is not held ahead. Returns a stop for the shell's teardown.
 */
export function openAhead(
  ready: () => boolean,
  current: () => Section | null,
  /** Where the section's nav entry goes now: the page held is the one its press shows (Fable's ruling). */
  hrefOf: (section: Section) => string = (section) => `#/${section}`,
  wait: () => Promise<void> = quietAndIdle,
  /** The sections, or what reads them: the list as it stands before each, so one added while the others build is held too. */
  sections: readonly Section[] | (() => readonly Section[]) = aheadSections,
  /**
   * Settles once the sections added at run time are read (the installed adapter pages, #2729): the loop waits for it
   * before it ends, and reads the list once more, so a page whose read answered after the built-in ones were built is
   * held too. Settle it on a refused read as well, or nothing after the sections is warmed.
   */
  added: Promise<unknown> = Promise.resolve(),
): () => void {
  if (started || typeof document === "undefined") return () => {};
  if (wait === quietAndIdle && /jsdom/i.test(navigator.userAgent)) return () => {};
  started = true;
  let stopped = false;
  listenForInput();
  heard();
  void (async () => {
    const done = new Set<Section>();
    let addedRead = false;
    for (;;) {
      const section = (typeof sections === "function" ? sections() : sections).find((one) => !done.has(one));
      if (section === undefined) {
        if (addedRead) break;
        await added;
        addedRead = true;
        continue;
      }
      done.add(section);
      await wait();
      while (!stopped && !ready()) {
        await new Promise((resolve) => setTimeout(resolve, 250));
        await wait();
      }
      if (stopped) return built();
      if (current() === section) continue;
      holdAhead(hrefOf(section));
      if (wait === quietAndIdle) await twoFrames();
    }
    built();
  })();
  return () => {
    stopped = true;
    built();
  };
}

/** Tests only: a new session. */
export function forgetAhead(): void {
  started = false;
}
