/**
 * The remote branch currently displayed on each repository page (`null` when the working tree on disk is selected).
 * Kept in a leaf module so context menus can read it without importing `TfRepo.svelte`.
 */
const shownBranch = new Map<string, string | null>();

export function setActiveRepoBranch(repoId: string, branch: string | null): void {
  shownBranch.set(repoId, branch);
}

export function activeRepoBranch(repoId: string): string | null {
  return shownBranch.get(repoId) ?? null;
}

export function clearActiveRepoBranches(): void {
  shownBranch.clear();
}
