/**
 * **An adapter page's addresses** (spec #2719, #2726, ADR-0066). An address is the page, the source, a path the
 * adapter owns and the view state. In the shell:
 *
 * - `#/<page>` is the page's first address: its first source, the empty path.
 * - `#/<page>/<source>` is that source's first address; `#/<page>/<source>/<path>` that path.
 *
 * `<page>` is the page's section id, its custom role with the colon a dot ({@link pageSectionId}). The path is the
 * adapter's own words: the shell never takes it apart, and keeps it in the address segment by segment, each encoded,
 * so it comes back exactly as the adapter wrote it. The view state is empty here; #2729 keeps it in the address.
 */

/**
 * The section id of the page a custom role brings: the role with its colon a dot (`wasm-fixture.survey-desk`). A
 * custom role is `<adapter kind>:<name>` in lowercase letters, digits and dashes, and no built-in section's id or
 * head has a dot, so the id is a plain first segment that cannot be one of the shell's.
 */
export function pageSectionId(role: string): string {
  return role.replace(":", ".");
}

/** Where an address on a page stands: its source, `null` for the page's first, and the adapter's path. */
export interface PagePlace {
  source: string | null;
  path: string;
}

/** The place an address names, from what follows the page in it (the route's decoded `rest`). */
export function readPagePlace(rest: readonly string[]): PagePlace {
  const [source, ...path] = rest;
  return { source: source === undefined || source === "" ? null : source, path: path.join("/") };
}

/** The address of `path` on `source`'s page `section`: the source's first address for an empty path. */
export function pageHash(section: string, source: string, path: string): string {
  const head = `#/${section}/${encodeURIComponent(source)}`;
  return path === "" ? head : `${head}/${path.split("/").map(encodeURIComponent).join("/")}`;
}
