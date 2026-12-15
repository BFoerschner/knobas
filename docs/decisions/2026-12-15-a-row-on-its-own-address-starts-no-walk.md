# 2026-12-15: a row on its own address starts no walk

**Asked (#2972):** a table row opens an address with view state on a press anywhere, and `J` and `K` walk such rows. The run of an item's *Overview* is a table a row a step, each opening the item's own *Trace* at that step.

**Proposed (implementer):** every such row goes into the walk, with its view state, as any row that opens an address does.

**Ruled (a Fable agent at high effort):** a row whose address is the one its table stands on, the same page, source and path, opens there with its view state as a tab or a step of the steps bar does, and is no walk row. Rows that open other addresses go into the walk with their view state, and a step of the walk opens the next row as a press on it would. Among rows of one path, the row at an address is the one the walk stands at, else the one whose state the address holds whole, else the first.

## Why

Under the proposal, a press on a step's row would replace the walk the reader came by, the one from the transfers list, so `⇧J` on *Step by step* would walk the steps as `J` does. *Step by step*'s own `J` would be an arrival the walk did not make and would end it. A tab press on a row whose state names `tab` would end it too, against #2846. The steps bar and the picture's marks already lead to the same addresses without a walk. With this ruling `J` and `K` mean what ADR-0066 and the ruling of 2026-12-13 (`2026-12-13-j-and-k-walk-the-steps.md`) say on every tab, and need no amendment.

## Reversing it

Small, and the shell's alone: `inPlace` in `TfBlockTable.svelte` decides a row is on its own address, and `rowAt` in `walk.svelte.ts` finds a row by path then state. The row's `state` field is frozen once tagged; how a press on it walks is not.

## Checked by

`adapter-way-in.test.svelte.ts`: a press on a step's row opens *Trace* at that step in place, and a press on a row of the lane's table opens its transfer's *Trace*, where `J` and `K` walk the lane's rows.
