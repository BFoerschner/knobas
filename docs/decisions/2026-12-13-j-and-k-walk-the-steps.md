# 2026-12-13: J and K walk the steps of Step by step

**Asked (Björn, grilling of #2938, round 3):** in *Step by step* (spec #2939), `J` and `K` open the next and the previous step, and walk into an open loop's passes before going on.

**Proposed instead (Claude):** keep `J` and `K` for items on every tab, as ADR-0066 has them, and give the steps other keys. Then `J` means the same on every adapter page.

**Ruled:** `J` and `K` walk the steps on a tab whose view draws *Step by step*. `↓` and `↑` do the same. `⇧J` and `⇧K` take over walking items there: the next and the previous row of the list the page was opened from, keeping the tab, with *Discard your changes?* where a form holds unsaved input, as `J` and `K` do (#2733, #2873). Every other tab keeps `J` and `K` for items, unchanged.

## Why

On *Step by step* the reader works down one item's run, step after step. That is the walk they make most there, so it gets the keys under the fingers. Moving to the next item is rarer on that tab, and `⇧J` keeps it one key away in the same place. The keys strip above the table says which keys walk what: `J K step`, and `⇧J ⇧K row` where the page was opened from a list.

## What stays

- No block carries a key. These are the shell's keys (ADR-0066's dated note of 2026-12-13). The block's `pick` names only the view-state key the open step is written to.
- A step opened by a key is written to the address as a press writes it, and the source is asked nothing.

## Reversing it

Small: the page's key handler routes `J`, `K` and the arrows to the drawn *Step by step* (`TfAdapterPage.svelte`), and `stepKeys` in `TfStepRow.svelte` says the keys in the strip that *Step by step* and *Changes* both draw. Giving `J` and `K` back to items means dropping that route and picking other keys for the steps. This is a ruling, not an ADR: it fixes no shape the code keeps.

## Checked by

`adapter-step-keys.test.svelte.ts` (the keys over the fake), and `knobas-app`'s `step_by_step::opening_a_step_and_walking_ten_with_j_ask_the_fixture_nothing`.
