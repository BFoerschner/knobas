# 2026-12-15: A source's label keeps its words, less a last ellipsis

**Asked (#2961):** spec #2879 (story 25) and ticket #2882 have a direct-only *Recover* read *Recovering…* while it is out. The design system's press rule (F-261) says the shell never inflects a source's words. *Recover* is the adapter's label, so *Recovering…* means adding `-ing` to it. The first cut did that with a regular-verb rule and read *Retryed*, *Stoped* and *Runed* for other labels. Björn ruled for the press rule (2026-12-15).

## The fork

1. Keep the press rule. The shell quotes the label as the adapter wrote it, in a fixed frame of its own: *Recover, sending…*, *Recover, done.*, *Recover refused: …*, *Could not send Recover: …*.
2. Let the adapter write each line itself, through a new field on the form's `save` in `knobas:adapter@1.16.0`, one per state.

**Taken: 1.** Option 2 adds five strings to every action on a frozen interface for one verb. Each adapter would then word its own chips, so two adapters' writes would read differently, which is what the fixed frame prevents. And the grammar F-261 took out of the shell would move into every adapter.

## The ellipsis

A *Save* with an `ask` asks first, so its label ends in `…` (design system, *Labels*). The adapter writes it, as row and block actions already do (*Retry…*, *Revert…*), since the shell adds nothing to a source's words. Where the shell quotes the label (a chip, a direct write's line, a dialog's primary), it drops that one last `…`: *Recover…* reads *Recover, sending…* and the dialog's primary reads *Recover*. The `…` marks the button that asks, not the act. It is punctuation, the same in every language, and `actionName` already drops it for row and block actions.

- **Only a last `…`** (or three dots) goes. An ellipsis inside a label stays.
- **Spec #2879's *Recovering…*** reads *Recover, sending…*. Nothing else in story 25 changes.
- **An adapter's own *Save*** reads *Save, sending…* like any other label. Slice 5's *Saving…* and *Saved.* stand only where the adapter gave no label and the button reads the shell's own *Save*.

## Reversing

Option 2 later is additive: a new optional field on `save`, the fixed frame its fallback. Dropping the ellipsis trim would bring back *Recover…, sending…* on every adapter that follows *Labels*.

## Checked by

`form-recover.test.ts` (the words quote *Recover…* without its last `…`, and keep one inside a label), `adapter-recover-with-changes.test.svelte.ts` (the fixture's *Recover…* button asks, its dialog's primary reads *Recover*, and the form says *Recover, sending…* and *Recover refused: …*).
