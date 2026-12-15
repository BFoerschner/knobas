# 2026-12-15: A press on a rail row folds it too

**Asked (Björn, in rc9 with the Orchestra adapter, #2971):** "When i click on the name on the left sidebar on the tree,
on a source or group, i want it to toggle it aswell. I don't just want it to select. It's hard to click on the arrows."

## Before

In an adapter page's rail (`TfPageRail.svelte`) a row's name was a link that opened its address. Only the 12 px
chevron beside it folded the row, and on a source's row the chevron shut the source. Builds' rail selected a folder and
opened its fold on a press on its name, and never shut it there. A press beside the name folded the folder without
selecting it.

## Now

**The adapter page's rail.** A press on a row that has rows under it, or on a source's top row, opens the row's
address and toggles its fold. Every plain press toggles, whether the row was picked before or not. On a source's row
the toggle shuts or opens the source, and a shut source is read nothing of.

- The press counts anywhere on the row except the chevron and a count. A zero count draws an empty cell with no link,
  and a press there counts as a press on the row.
- The chevron folds and opens nothing.
- A count opens its own address and folds nothing. So does a row with nothing under it.
- With Ctrl, ⌘, ⇧ or ⌥ held a press folds nothing, and the middle button sends no click.
- `Enter` on a focused name does as a press, and the name carries `aria-expanded`.
- The fold is kept by `key`, as before. The page never unfolds the way to the picked row, so opening the address
  can't undo the toggle.

**Builds' rail.** A press on a folder's row, from the name's left edge on (the name, its pipeline count, its bubbles),
selects the folder and toggles its fold, picked or not. `Enter` on the row does the same. Left of the name, on the
chevron, a press folds the folder and selects nothing. Alt with a press still folds everything under it. With Ctrl, ⌘
or ⇧ held a press does nothing, since a folder is not a link and has nowhere else to open. The fold is set in the
press, never by the summary's own toggle. Selecting a folder by its own press doesn't run the reveal that opens the
folds above it, so the toggle stands.

## The other trees

Which tree follows which rule:

- **The adapter page's rail and Builds:** every plain press toggles, as above.
- **Docs and Settings' nav:** the 2026-11-21 rule (`2026-11-21-a-click-on-a-docs-row-opens-its-fold.md`). A press opens
  the page and its fold, a first press never shuts a fold, and a press on the open page's row toggles. Neither folds by
  a chevron alone, which is the case #2971 asked about, and "always expand" is Björn's own word there. Left as they are
  until he says they should take this rule too.
- **Secrets' folder tree:** a press selects only. #2531 asked for that.
- **The schema explorer's *Tree*:** a row with children folds by its caret alone. No ruling covers a schema outline,
  so it is left, and the question is Björn's.
- **Rows that only fold** (the API explorer's groups, Code's and a comparison's folders, Docs' space heads): a press
  already folds them. Monitors has no tree. Nothing changes.

## Tested

`TfPageRail.test.svelte.ts` covers a press on a group's and a source's row, the row's free end, the chevron, a count,
a leaf, each modifier on its own, `Enter`, the picked group staying picked, and a restart.
`TfBuilds.test.svelte.ts` covers the name, the count, the chevron, the modifiers and `Enter` on a folder.
