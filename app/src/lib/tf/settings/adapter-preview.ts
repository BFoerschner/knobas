/**
 * What an external adapter's install and update say before the reader
 * confirms (#2031, spec #1192 story 21): the roles it claims, the pages its
 * custom roles add to the nav (#2725, ADR-0066), every host it may reach,
 * the limits and the permissions (#2659, ADR-0065) it asks for, and what an
 * update changes in them. A page is no permission.
 *
 * Pure: the dialogs hand in what `preview_install_adapter` and
 * `preview_update_adapter` answered, and draw the strings that come back.
 */
import type { AdapterLimits, AdapterPermission, AdapterPreview, RoleClaim } from "../../ipc/sources";
import { secondsLabel } from "../../time/format";
import { roleWord } from "./settings";

/** One manifest host in words: a fixed host as written, a template by the setting it is read from. */
function hostWord(host: string): string {
  const key = /^\{(.+)\}$/.exec(host)?.[1];
  if (key === undefined) return host;
  return key === "base_url" ? "this source's address" : `the host in its ${key} setting`;
}

/** `a`, `a and b`, `a, b and c`. */
function listed(words: string[]): string {
  return words.length <= 1 ? (words[0] ?? "") : `${words.slice(0, -1).join(", ")} and ${words.at(-1)}`;
}

/** The manifest's hosts as a sentence: what the adapter may reach, and only that. */
export function reach(hosts: string[]): string {
  if (hosts.length === 0) return "It may reach no host.";
  return `It may reach ${listed(hosts.map(hostWord))}, and no other host.`;
}

/** The roles a descriptor claims, in the shell's words; a custom role by its name. */
export function rolesLine(roles: RoleClaim[]): string {
  return roles.length === 0 ? "None" : roles.map((claim) => roleWord(claim.role)).join(", ");
}

/** Each page `roles` declare, by its role, in claim order. */
function pagesOf(roles: RoleClaim[]): { role: string; name: string }[] {
  return roles.flatMap((claim) => (claim.page ? [{ role: claim.role, name: claim.page.name }] : []));
}

/** A page's name as the adapter wrote it, quoted as theirs. */
function quoted(name: string): string {
  return `\u201c${name}\u201d`;
}

/** The pages a descriptor's custom roles add to the nav (#2725), by name; "None" when it adds none. */
export function pagesLine(roles: RoleClaim[]): string {
  return pageNamesLine(pagesOf(roles).map((page) => page.name));
}

/** The same from the pages' names, as Settings' row of an installed adapter has them. */
export function pageNamesLine(names: string[]): string {
  if (names.length === 0) return "None";
  return `It adds the ${names.length === 1 ? "page" : "pages"} ${listed(names.map(quoted))} to the nav.`;
}

/** A page's switch in *Installed adapters* (#2727), named by what it does: "Show Survey desk in the navigation". */
export function pageSwitchName(name: string): string {
  return `Show ${name} in the navigation`;
}

/** What the switch beside it says: where the page stands, and that its addresses open either way. */
export function pageSwitchLine(name: string, hidden: boolean): string {
  return hidden
    ? `\u201c${name}\u201d has no entry in the nav. Its addresses still open from the launcher and from links.`
    : `\u201c${name}\u201d has an entry in the nav.`;
}

/**
 * The limits every call is held to, each said as asked for or the default. The
 * deadline counts the adapter's own running time, not its waits on requests or
 * on the mirror (#2656), so it is said as running time.
 */
export function limitsLine(limits: AdapterLimits): string {
  const deadline = `${secondsLabel(limits.deadline_secs)} of running time per call (${limits.deadline_asked ? "asked for" : "the default"})`;
  const memory = `${limits.memory_mib} MiB of memory (${limits.memory_asked ? "asked for" : "the default"})`;
  const kept = `${kibLabel(limits.kept_kib)} kept per source between calls (${limits.kept_asked ? "asked for" : "the default"})`;
  return `${deadline}, ${memory}, ${kept}`;
}

/** A size in KiB as the manifest gives it: whole MiB as MiB, else KiB. */
function kibLabel(kib: number): string {
  return kib % 1024 === 0 ? `${kib / 1024} MiB` : `${kib} KiB`;
}

/** What a permission lets the adapter do, in knobas' words, after "It may" or "asks to"; an id the shell does not know by its id. */
function permissionDoes(id: string): string {
  switch (id) {
    case "credential":
      return "see the password or token you give each of its sources, and the account beside it, so it can sign in by itself";
    case "passwords":
      return "read passwords from the hosts it names";
    default:
      return `hold the permission ${id}`;
  }
}

/** The same as a statement: "It sees ...". */
function permissionStatement(id: string): string {
  switch (id) {
    case "credential":
      return "It sees the password or token you give each of its sources, and the account beside it, so it can sign in by itself.";
    case "passwords":
      // ADR-0056 as amended (#2668): what it reads and what knobas cannot check.
      return "It reads passwords from the hosts above, and knobas cannot check what it does with them.";
    default:
      return `It holds the permission ${id}.`;
  }
}

/**
 * One permission the manifest asks for: what it lets the adapter do as a plain
 * statement, whether it is required, and the author's sentence on what stops
 * working without it, quoted as theirs. `held` is the reader's choice of an
 * optional one where it is made already (Settings, an update that keeps it,
 * #2661); a required one is held for as long as the adapter is installed.
 */
export function permissionLine(permission: AdapterPermission, held?: boolean): string {
  const need = permission.required ? "Required." : held === undefined ? "Optional." : held ? "Optional, held." : "Optional, not held.";
  return `${permissionStatement(permission.id)} ${need} Without it: \u201c${permission.without}\u201d`;
}

/** An optional permission's switch, named by what it lets `who` do: "Let it read passwords from the hosts it names". */
export function permissionSwitchName(id: string, who = "it"): string {
  return `Let ${who} ${permissionDoes(id)}`;
}

/** Said under the permissions: the sentences are the author's claim, and what knobas does is enforce the denial. */
export const PERMISSIONS_NOTE = "The quoted sentences are the author's. knobas enforces only a denial: what the adapter does not hold, it cannot use.";

/**
 * What an update changes in what the adapter may do: the hosts it newly
 * reaches or no longer reaches, the roles it newly claims or drops, a page
 * it newly adds, renames or drops (#2725), a limit that moves, and a
 * permission it newly asks for or drops. Empty when the release asks for
 * what is installed, and otherwise the dialog asks before the update.
 */
export function updateChanges(installed: AdapterPreview, release: AdapterPreview): string[] {
  const lines: string[] = [];
  const gained = (now: string[], next: string[]) => next.filter((entry) => !now.includes(entry));
  const hostsIn = gained(installed.hosts, release.hosts);
  const hostsOut = gained(release.hosts, installed.hosts);
  if (hostsIn.length > 0) lines.push(`It may newly reach ${listed(hostsIn.map(hostWord))}.`);
  if (hostsOut.length > 0) lines.push(`It no longer reaches ${listed(hostsOut.map(hostWord))}.`);
  const roles = (claims: RoleClaim[]) => claims.map((claim) => claim.role);
  const rolesIn = gained(roles(installed.roles), roles(release.roles));
  const rolesOut = gained(roles(release.roles), roles(installed.roles));
  if (rolesIn.length > 0) lines.push(`It newly claims ${listed(rolesIn.map(roleWord))}.`);
  if (rolesOut.length > 0) lines.push(`It no longer claims ${listed(rolesOut.map(roleWord))}.`);
  const pagesNow = pagesOf(installed.roles);
  const pagesNext = pagesOf(release.roles);
  for (const page of pagesNext) {
    const was = pagesNow.find((old) => old.role === page.role);
    if (was === undefined) lines.push(`It newly adds the page ${quoted(page.name)}.`);
    else if (was.name !== page.name) lines.push(`Its page ${quoted(was.name)} is now called ${quoted(page.name)}.`);
  }
  for (const page of pagesNow) {
    if (!pagesNext.some((next) => next.role === page.role)) lines.push(`It no longer adds the page ${quoted(page.name)}.`);
  }
  const was = installed.limits;
  const next = release.limits;
  if (was.deadline_secs !== next.deadline_secs) {
    lines.push(`Each call may run for ${secondsLabel(next.deadline_secs)}, was ${secondsLabel(was.deadline_secs)}.`);
  }
  if (was.memory_mib !== next.memory_mib) {
    lines.push(`Each call may use ${next.memory_mib} MiB of memory, was ${was.memory_mib} MiB.`);
  }
  if (was.kept_kib !== next.kept_kib) {
    lines.push(`Each source may keep ${kibLabel(next.kept_kib)} between calls, was ${kibLabel(was.kept_kib)}.`);
  }
  const ids = (asks: AdapterPermission[]) => asks.map((ask) => ask.id);
  for (const id of gained(ids(installed.permissions), ids(release.permissions))) lines.push(`It newly asks to ${permissionDoes(id)}.`);
  for (const id of gained(ids(release.permissions), ids(installed.permissions))) lines.push(`It no longer asks to ${permissionDoes(id)}.`);
  // An optional permission the release makes required: the update holds it
  // whatever the reader chose before, so the dialog must open for it.
  for (const ask of release.permissions) {
    const was = installed.permissions.find((old) => old.id === ask.id);
    if (ask.required && was !== undefined && !was.required) lines.push(`It now needs to ${permissionDoes(ask.id)}, which was optional.`);
  }
  return lines;
}
