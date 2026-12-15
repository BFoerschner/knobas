# 2026-12-15: an item's way in, drawn as the mockup

**Asked (#2972, Björn of the first draw):** "far off the real mock … and looks bad". The mockup's *Overview* screens (the Orchestra adapter's branch `process-page-mockup-pictures`: `08-overview.png`, `09-failed-overview.png`, `03-loop-overview.png`) box every panel with its heading inside, offer the ways in as normal buttons, open a failed run with its problem, set a side column beside the run, and show facts, messages and the server's log as compact rows.

**Ruled (a Fable agent at high effort, measured against the mockup's pixels):**

1. **A panel is one box, its heading in it.** `.tf-bpanel` draws an adapter page's `panel` block: a 1 px `--rule` box, 6 px radius, a 35 px header band on `--sheet-2` with `--rule-2` under it (heading `--t-sm` 600, a quiet `sub`, the link underlined at its right end), the block, and a foot on the same tint. A block inside gives up its border, radius and fill; a table's head row stands on `--sheet`. Builds' panels keep the heading above their box. The design system's *Heading steps* names it.
2. **The ways in are the default buttons**, the first the primary (`.tf-blinks`), not small ones: *Three sizes, chosen by place* names them.
3. **A lead has no tone.** `Lead { text }`: the `tone` it had in review is dropped before 1.17.0 is tagged, since a field that draws nothing is worse than none and the head's chip and steps bar already say the state. A stopped item hands no lead: its problem opens the tab.
4. **A file list in a panel** is a line a file, its name as a held file's chip; its count line is the panel's foot.
5. **A panel's facts** are a grid of pairs filled across, the label beside its value, about 340 px a pair. An instant in a fact is the adapter's words with its zone, not RFC 3339; no `Fact` field is added.
6. **The server's log** is a `timeline` block in a panel: no bar, a rule between entries, each entry's label at the row's end, the count line as the foot. No new grain word: a record read to the millisecond is a timeline (#2976).
7. **The model is upright.** The fixture draws each flow's model a second time, steps one under the other, 300 px wide, under its own key, so it reads unscaled in the 380 px side column; *Diagram* keeps the wide picture.
8. **The layout is the fixture's**: a main column (the run, the log) beside a 380 px side column (the model, the lane), then the variables beside the messages (4 : 3), then the facts. *Superseded by Björn, 2026-12-15, on the design-pass shots: the Overview keeps its most important parts. The facts, the messages and the variables are dropped, and the call tree (#2982) moves into the main column, between the run and the log, in a panel headed "What started it and what it started" with no sub and no link (wording ruled by a Fable agent at high effort). Nothing stands under the two columns.*
9. **The run's table** has no state column. In a table with a column said from a start (`since`), the first `text` column is drawn strong, as *Step by step* draws a step's name.
10. **Drawing changes to existing surfaces**, announced in the contract's ledger: a table none of whose columns has a label, and which picks no rows, draws no header row; a row in the `err` or `warn` tone says *Error:* or *Warning:* to a screen reader before its first words; lives in a panel set each value's step after it, on one line.

Not built: the mockup's *This scenario / Every scenario* segment, a message's number in its chip, the problem box's narrower width, and a 32 px table row (every adapter table's row is 36 px).

## Why

Each answer is the mockup's where knobas already had the part, and shell-only where it could be, so 1.17.0 gains no field for it and loses one (`Lead.tone`). The bold names key on `since` because `since` is new in 1.17.0: no shipped table changes.

## Reversing it

The drawing is the shell's and two-way: `TfBlocks.svelte`, `TfBlockTable.svelte`, `TfTimeline.svelte`, `TfFileList.svelte` and the way-in section of `blocks.css`. `Lead.tone` freezes absent with the 1.17.0 tag; a later minor could add it back.

## Checked by

`adapter-way-in.test.svelte.ts`, `adapter-problem.test.svelte.ts`, `adapter-message-ways.test.svelte.ts`, the host's `pages::a_transfer_s_overview_is_its_way_in`, the `#/controls` specimen (`TfControls.test.svelte.ts`) and the style gate's rule (c).
