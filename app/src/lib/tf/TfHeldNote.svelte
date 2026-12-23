<script lang="ts">
  /**
   * The line over a view a page was answered from what knobas last read
   * (ADR-0042): when it was read, and that the source is being read behind
   * it, or why the source did not answer. Nothing for a read made now. An adapter page's draw from the mirror says it
   * is as of the last sync instead (#2738).
   *
   * Once drawn, its room stays when the fresh answer lands and the words go
   * (the inner-pages pass, 2026-11-12): the line sits above the list it
   * speaks for, and taking it away moved every row under it up a line.
   *
   * One line, cut with an ellipsis and whole in its title (`tf-held1`, the ux20 Windows pass, 2026-11-19): in a
   * repository's tree column the line wrapped to two, so the tree dropped a line as it came and rose as it went, the
   * room kept being one line.
   */
  import { heldLine, syncedLine } from "./repo/view-fresh.svelte";

  let {
    heldAt,
    source,
    failed = null,
    synced = false,
    reading = false,
    checking = true,
  }: {
    heldAt: string | null | undefined;
    source: string;
    failed?: string | null;
    /** What is drawn is an adapter page's draw from the mirror, as of the sync at `heldAt` (#2738). */
    synced?: boolean;
    /** Another address is being read from the source while the previous view stays drawn (#3035). */
    reading?: boolean;
    /** Whether the source is being read behind what is drawn; false when settled on-press from the mirror or held read. */
    checking?: boolean;
  } = $props();

  const line = $derived(
    reading && failed === null
      ? source === ""
        ? "Reading…"
        : `Reading ${source}…`
      : synced
        ? syncedLine(heldAt, source, failed, undefined, checking)
        : heldLine(heldAt, source, failed, undefined, checking),
  );
  /** Whether the line has been drawn here: its room is kept from then on. */
  let drawn = $state(false);
  $effect.pre(() => {
    if (line !== null) drawn = true;
  });
</script>

{#if line !== null}<p class="tf-heldnote tf-held1" role="status" title={line}>{line}</p>{:else if drawn}<p class="tf-heldnote tf-held1" aria-hidden="true">&nbsp;</p>{/if}
