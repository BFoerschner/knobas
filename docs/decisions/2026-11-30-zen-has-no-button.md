# 2026-11-30: Zen has no button

**Asked (Björn):** "I want you to remove the zen button in code that appears at the same height as the pages. it doesn't belong there".

The top bar's *Zen* stood right after the section nav on Code's pages ([Z1, 2026-11-24](2026-11-24-zen-mode-is-one-switch-for-the-whole-of-code.md)). At that height it read as another section. It is gone.

- **`Z` is the way in and out**, on any Code page, outside a field, with no dialog open. Settings lists it under keys.
- **`Esc` still leaves Zen first**, and everything else in Z1 holds: what it hides, that it holds between Code's pages, that nothing moves but what it hides.
- **No button anywhere else.** Z1 already ruled out one in each page's band, and one in a header Zen hides would move under the pointer.

## Checked by

`TfTopBar.test.svelte.ts` (no Zen button in the bar), `TfShell.test.svelte.ts` (`Z` on Code's pages, none in the bar). `testenv/perf/zen.mjs` no longer measures a button; `testenv/ui-checks/long-paths.mjs` enters Zen on a file with `z`.
