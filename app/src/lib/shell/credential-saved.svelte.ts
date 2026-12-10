/**
 * **A credential was saved** (#2712): the one signal that what a source's
 * credential may write can have changed. Saving a credential drops the
 * backend's built source (`set_secret`), so a fresh `refused_writes` ask
 * answers for the new one, but a surface asks only when its asks change, and
 * an open page keeps the same asks. Every `askInto` reads {@link credentialSaves}
 * inside its `$effect`, so a save asks every mounted surface again.
 *
 * A credential is set only through the secret prompt, so the prompt's
 * success is the one place that calls {@link credentialSaved}; no IPC event
 * says so (triage's ruling on #2712).
 */
let saves = $state(0);

/** How many credentials were saved this session. Read in an `$effect` to ask again after each. */
export function credentialSaves(): number {
  return saves;
}

/** A credential was saved: every surface that asked what it may write asks again. */
export function credentialSaved(): void {
  saves += 1;
}
