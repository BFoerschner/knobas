/**
 * **A switch of a source's adapter page, kept as the source's own setting row** (spec #2719): the pace (#2743) and
 * *Ask before every write* (#2750). One store per switch for the window, so the page and Settings say the same; each is
 * read of the backend once per source, and written with what the backend stored drawn after (#2770: one way, where
 * there were two copies of it). A page's own switch, the view of a *values by step* block picked on it (#2863), is kept
 * the same way, by the page's role.
 */
import { SvelteMap, SvelteSet } from "svelte/reactivity";

export class SourceSetting<T> {
  /** Each source's value as read or written. A source not read yet has no entry. */
  readonly #held = new SvelteMap<string, T>();
  /** The reads under way, by source, so a source is asked once. */
  readonly #asking = new Map<string, Promise<unknown>>();
  /** The sources whose last read failed, until one answers. */
  readonly #unanswered = new SvelteSet<string>();
  /** What the backend last said it holds, by source: what a write that failed puts back. */
  readonly #stored = new Map<string, T>();
  /** The write of each source's last choice, whose answer alone is drawn: the next choice waits for it. */
  readonly #last = new Map<string, Promise<unknown>>();

  /**
   * `sourceId`'s value, asked of the backend with `read` the first time, `undefined` until it answers. A read that was
   * not answered is asked again the next time it is wanted, never left unknown for good.
   */
  get(sourceId: string, read: (sourceId: string) => Promise<T>): T | undefined {
    if (!this.#held.has(sourceId) && !this.#asking.has(sourceId)) {
      this.#asking.set(
        sourceId,
        read(sourceId).then(
          (value) => {
            this.#unanswered.delete(sourceId);
            if (!this.#stored.has(sourceId)) this.#stored.set(sourceId, value);
            if (!this.#held.has(sourceId)) this.#held.set(sourceId, value);
          },
          () => {
            this.#asking.delete(sourceId);
            this.#unanswered.add(sourceId);
          },
        ),
      );
    }
    return this.#held.get(sourceId);
  }

  /**
   * Whether the last read of `sourceId` failed, for a switch that draws something until {@link get} knows. Reading it
   * where `get` is read asks once more as the first read fails, then again whenever the two are read anew.
   */
  unanswered(sourceId: string): boolean {
    return this.#unanswered.has(sourceId);
  }

  /**
   * Set `sourceId`'s value: drawn at once, then what the backend stored, which it answers. A write that fails puts back
   * what the backend holds and rejects, so the caller says so and nothing claims it took (#2770). A value chosen before
   * the last one is stored is written after it, and only its own answer is drawn: the earlier one's would take the
   * reader's choice back for a moment, or for good where the two writes met in the other order (#2863).
   */
  async choose(sourceId: string, value: T, write: (sourceId: string, value: T) => Promise<T>): Promise<T> {
    this.#held.set(sourceId, value);
    const before = this.#last.get(sourceId);
    // `async`, so a write that throws before it answers is one that failed.
    const asked = async () => write(sourceId, value);
    const writing = before === undefined ? asked() : before.then(asked);
    const done = writing.catch(() => {});
    this.#last.set(sourceId, done);
    const last = () => this.#last.get(sourceId) === done;
    try {
      const stored = await writing;
      this.#stored.set(sourceId, stored);
      if (last()) this.#held.set(sourceId, stored);
      return stored;
    } catch (error) {
      if (last()) {
        if (this.#stored.has(sourceId)) this.#held.set(sourceId, this.#stored.get(sourceId) as T);
        else {
          this.#held.delete(sourceId);
          this.#asking.delete(sourceId);
        }
      }
      throw error;
    } finally {
      if (last()) this.#last.delete(sourceId);
    }
  }

  /** Tests only: forget every source's value. */
  forget(): void {
    this.#held.clear();
    this.#asking.clear();
    this.#unanswered.clear();
    this.#stored.clear();
    this.#last.clear();
  }
}

/** A new switch's store: made at module level, so the test resets see it (`test-resets.test.ts`). */
export function createSourceSetting<T>(): SourceSetting<T> {
  return new SourceSetting<T>();
}
