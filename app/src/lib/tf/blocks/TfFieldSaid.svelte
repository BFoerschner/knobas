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
  import { fitSaid, type Fitted } from "./fit-said";
  import { markOf, markSides, sourceChange, sourceValue, type Edits } from "./form";

  let { field, edits, began, problem }: { field: FormField; edits: Edits; began: Edits; problem: string | null } = $props();

  const mark = $derived(markOf(field, edits));
  const was = $derived(markSides(field, edits)?.was ?? null);
  const moved = $derived(sourceChange(field, edits, began));
  const now = $derived(sourceValue(field, edits, began));

  /** How the two values are drawn: whole until measured. */
  let fitted = $state.raw<Fitted>({ was: null, wasGone: false, now: null });
  /** A value with no space in it, an address, fills its lines: it breaks anywhere, not at its hyphens alone. */
  const unbroken = (value: string) => !/\s/.test(value);

  /**
   * Fits the old value `old` and the source's `source` to the slot, when they change and whenever the slot's size does.
   * Measured on a copy of the slot beside it, so what is drawn is written once.
   */
  function fitting(old: string | null, source: string | null): Attachment<HTMLElement> {
    return (slot) => {
      const fit = () => {
        const copy = slot.cloneNode(true) as HTMLElement;
        copy.setAttribute("aria-hidden", "true");
        Object.assign(copy.style, { position: "absolute", visibility: "hidden", width: `${slot.getBoundingClientRect().width}px` });
        const oldPart = copy.querySelector<HTMLElement>(".tf-bform-old");
        oldPart?.classList.remove("tf-sr");
        slot.after(copy);
        try {
          fitted = fitSaid(old, source, (oldDrawn, sourceDrawn) => {
            if (oldPart !== null) oldPart.hidden = oldDrawn === null;
            if (oldDrawn !== null) copy.querySelector(".tf-bform-was")!.textContent = oldDrawn;
            if (sourceDrawn !== null) copy.querySelector(".tf-bform-value")!.textContent = sourceDrawn;
            // Less than a line over is rounding.
            return copy.scrollHeight - copy.clientHeight < 4;
          });
        } finally {
          copy.remove();
        }
      };
      fit();
      if (typeof ResizeObserver === "undefined") return;
      const seen = new ResizeObserver(fit);
      seen.observe(slot);
      return () => seen.disconnect();
    };
  }
</script>

<span class="tf-bform-slot" class:tf-bform-fixed={field.read_only === true} {@attach mark === null ? undefined : fitting(was, now)}
  >{#if problem !== null}<span class="tf-bform-bad" role="status">{problem}</span>{" "}{/if}{#if mark !== null}<span class="tf-chg tf-bform-mark" title={moved === null ? mark : `${moved} · ${mark}`}
      >{#if moved !== null}<span class="tf-bform-now" role="status"
          >{#if now !== null}Now <span class="tf-bform-value" class:tf-bform-unbroken={unbroken(now)}
              >{#if fitted.now !== null}{fitted.now.head}<span class="tf-sr">{fitted.now.middle}</span><span aria-hidden="true">…</span>{fitted.now.tail}{:else}{now}{/if}</span
            > on the source{:else}{moved}{/if}</span
        >{/if}{#if was !== null}<span class="tf-bform-old" class:tf-sr={fitted.wasGone} role="img" aria-label={mark}
          >{moved === null ? "" : " · "}was <span class="tf-bform-was" class:tf-bform-unbroken={unbroken(was)}
            >{fitted.was === null ? was : `${fitted.was.head}…${fitted.was.tail}`}</span
          ></span
        >{:else}{moved === null ? "" : " · "}{mark}{/if}</span
    >{/if}</span
>
