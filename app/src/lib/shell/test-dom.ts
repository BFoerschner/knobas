/**
 * DOM readers more than one test file needs and that load nothing of the app, so a component's own test can import
 * them without the page harness (`dev/page-harness.ts`), whose `App` import costs a test file about 3 s (#2817).
 */

/** The open dialog, wherever the app put it. */
export const dialog = (): HTMLElement | null => document.querySelector<HTMLElement>("[role=dialog]");
