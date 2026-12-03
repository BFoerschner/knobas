/**
 * **A switch of a source's adapter page, kept as the source's own setting row** (spec #2719): the pace (#2743) and
 * *Ask before every write* (#2750). One store per switch for the window, so the page and Settings say the same; each is
 * read of the backend once per source, and written with what the backend stored drawn after (#2770: one way, where
 * there were two copies of it).
 */
import { SvelteMap } from "svelte/reactivity";

export class SourceSetting<T> {
  /** Each source's value as read or written. A source not read yet has no entry. */
  readonly #held = new SvelteMap<string, T>();
  /** The reads under way, by source, so a source is asked once. */
  readonly #asking = new Map<string, Promise<unknown>>();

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
            if (!this.#held.has(sourceId)) this.#held.set(sourceId, value);
          },
          () => void this.#asking.delete(sourceId),
        ),
      );
    }
    return this.#held.get(sourceId);
  }

  /**
   * Set `sourceId`'s value: drawn at once, then what the backend stored, which it answers. A write that fails puts back
   * what was drawn before and rejects, so the caller says so and nothing claims it took (#2770).
   */
  async choose(sourceId: string, value: T, write: (sourceId: string, value: T) => Promise<T>): Promise<T> {
    const had = this.#held.has(sourceId);
    const was = this.#held.get(sourceId);
    this.#held.set(sourceId, value);
    try {
      const stored = await write(sourceId, value);
      this.#held.set(sourceId, stored);
      return stored;
    } catch (error) {
      if (had) this.#held.set(sourceId, was as T);
      else {
        this.#held.delete(sourceId);
        this.#asking.delete(sourceId);
      }
      throw error;
    }
  }

  /** Tests only: forget every source's value. */
  forget(): void {
    this.#held.clear();
    this.#asking.clear();
  }
}

/** A new switch's store: made at module level, so the test resets see it (`test-resets.test.ts`). */
export function createSourceSetting<T>(): SourceSetting<T> {
  return new SourceSetting<T>();
}
