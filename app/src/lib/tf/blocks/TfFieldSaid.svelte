<!--
  What a form's field says of the reader's edit, on its own row (#2907, #3032): why its value can't be saved, then its
  mark, *was X*, the value it had. The new one is what the box holds, so it is said in the title and to a screen reader
  alone (*was X → is Y*); a secret's mark is *changed*, with neither. What changed on the source under the edit (#2873),
  *Now X on the source*, stands first, and the old value gives way to it, down to the title.

  The slot's room is held while it says nothing, and it is never taller than its lines (two, or one on a narrow form and
  at the end of a long text's and a tick's label), so nothing it says moves a field. A value too long for it is cut in its
  middle, by measure: the old one first, then the source's, whose words stay whole. A screen reader hears both whole.
-->
<script lang="ts">
  import type { Attachment } from "svelte/attachments";
  import type { FormField } from "../../ipc/entity";
  import { cutMiddle, type Cut } from "./cut-middle";
  import { markOf, markSides, sourceChange, sourceValue, type Edits } from "./form";

  let { field, edits, began, problem }: { field: FormField; edits: Edits; began: Edits; problem: string | null } = $props();

  const mark = $derived(markOf(field, edits));
  const was = $derived(markSides(field, edits)?.was ?? null);
  const moved = $derived(sourceChange(field, edits, began));
  const now = $derived(sourceValue(field, edits, began));

  /** The old value's cut and the source's, `null` where each is drawn whole. */
  let wasCut = $state.raw<Cut | null>(null);
  let nowCut = $state.raw<Cut | null>(null);
  /** The old value has no room beside what changed on the source: the title and a screen reader alone say it. */
  let wasGone = $state(false);

  /**
   * Cuts the old value `old` and the source's `source` to what the slot holds, when they change and whenever the slot's
   * size does. Measured on a copy of the slot beside it, so what is drawn is written once.
   */
  function fitted(old: string | null, source: string | null): Attachment<HTMLElement> {
    return (slot) => {
      const fit = () => {
        const copy = slot.cloneNode(true) as HTMLElement;
        copy.setAttribute("aria-hidden", "true");
        Object.assign(copy.style, { position: "absolute", visibility: "hidden", width: `${slot.getBoundingClientRect().width}px` });
        const before = copy.querySelector(".tf-bform-old");
        before?.classList.remove("tf-sr");
        /** Whether the slot holds its words with `part`'s value drawn as `text`. Under a line's height of rounding is none. */
        const drawn = (part: ".tf-bform-was" | ".tf-bform-value") => (text: string) => {
          copy.querySelector(part)!.textContent = text;
          return copy.scrollHeight - copy.clientHeight < 4;
        };
        slot.after(copy);
        let [cut, gone, sourceCut] = [null as Cut | null, false, null as Cut | null];
        let held = source === null || drawn(".tf-bform-value")(source);
        if (old !== null) {
          held = drawn(".tf-bform-was")(old);
          if (!held) cut = cutMiddle(old, drawn(".tf-bform-was"));
          if (!held && cut === null && source !== null) {
            gone = true;
            before?.remove();
            held = drawn(".tf-bform-value")(source);
          }
        }
        if (!held && cut === null && source !== null) sourceCut = cutMiddle(source, drawn(".tf-bform-value"));
        copy.remove();
        [wasCut, wasGone, nowCut] = [cut, gone, sourceCut];
      };
      fit();
      if (typeof ResizeObserver === "undefined") return;
      const seen = new ResizeObserver(fit);
      seen.observe(slot);
      return () => seen.disconnect();
    };
  }
</script>

<span class="tf-bform-slot" class:tf-bform-fixed={field.read_only === true} {@attach mark === null ? undefined : fitted(was, now)}
  >{#if problem !== null}<span class="tf-bform-bad" role="status">{problem}</span>{" "}{/if}{#if mark !== null}<span class="tf-chg tf-bform-mark" title={moved === null ? mark : `${moved} · ${mark}`}
      >{#if moved !== null}<span class="tf-bform-now" role="status"
          >{#if now !== null}Now <span class="tf-bform-value"
              >{#if nowCut !== null}{nowCut.head}<span class="tf-sr">{nowCut.middle}</span><span aria-hidden="true">…</span>{nowCut.tail}{:else}{now}{/if}</span
            > on the source{:else}{moved}{/if}</span
        >{/if}{#if was !== null}<span class="tf-bform-old" class:tf-sr={wasGone} role="img" aria-label={mark}
          >{moved === null ? "" : " · "}was <span class="tf-bform-was">{wasCut === null ? was : `${wasCut.head}…${wasCut.tail}`}</span></span
        >{:else}{moved === null ? "" : " · "}{mark}{/if}</span
    >{/if}</span
>
