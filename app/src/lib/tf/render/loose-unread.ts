/**
 * What a read of a loose file that gave no bytes says in the file's place (spec #2838, #2843): in the viewer, and in a
 * picture block's (#2866).
 */
import { sized } from "../../render/pipeline";

/**
 * The words for the file called `named`, too large (with its size and whose limit, knobas's own `cap` or the source's)
 * or gone. `first` is `named` where it opens the sentence.
 */
export function unreadWhy(got: { kind: "large"; size: number | null; cap: number | null } | { kind: "gone" }, named: string, first: string = named): string {
  if (got.kind === "gone") return `${first} is no longer on the server, and nothing kept it.`;
  const over = got.cap !== null ? `more than knobas reads of a loose file (${sized(got.cap)})` : "more than the source hands over (its own limit or its server's)";
  return `Not read: ${named} is ${got.size !== null ? `${sized(got.size)}, ` : ""}${over}.`;
}
