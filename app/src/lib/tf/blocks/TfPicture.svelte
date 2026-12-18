<!--
  **A picture** (spec #2857, #2866; CONTEXT.md *picture*): an image a view names as a loose file, with marks on it.

  - **Read when the tab that draws it is opened** (ADR-0069): once, when the block is first drawn on the shown page. A
    watch read lands over it and reads no byte, its marks moving on over the same image. The backend keeps the bytes for
    the session, so opening it again asks the source nothing.
  - **On a light plate in either theme**, since it is drawn for white paper; the marks take the light side's tones.
  - **Scaled to the block's width, never above its own size.** A mark is placed by its box's share of the picture, so it
    stays on its item at every width. One that names its item's shape (#2902) is drawn as it, in its tone: the corners of
    a box scale with the picture, the line keeps its width. One that names none is its box's outline. Its label and count
    stand on a badge where the shape begins, which keeps its size. Its tip, where the source gives one, is said on hover
    and is its name, as a step's is. One that shows a card (`carded`) has no title: the browser would draw its tooltip
    over the card (#3016). One that names a view state is a link to it, pressed anywhere in its box.
  - **In the model dialog** the dialog sets its size and place (`model-view.ts`, #2981): it fills its stage, which the
    dialog zooms and moves, and says its size once known (`onsize`). The marks are placed by their share as anywhere,
    and their badges keep their size at every zoom.
  - **Its size** is the view's where it names one, and its room is kept before the bytes come; else the image's own, and
    it is marked once that is known.
  - **No image**: too large, gone, refused or no image at all is a line in its place saying why, as the viewer's.
  - An SVG is drawn as an image, sanitized, never inline (`render/image.ts`).
  - **In the model dialog** (spec #2939, #2949, #2977; `TfModelDialog.svelte`) each mark is a button, the picked one
    pressed (the step the address is on until the keys pick): a press is the dialog's (`onpick`), and so is the pointer
    coming onto a mark and leaving it (`onhover`). The ring (`ringed`) stands on the marks of the step the address is on until the reader picks one with
    the keys, then on the picked step's; ringed marks are drawn last, on top.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import type { Attachment } from "svelte/attachments";

  import { ipcErrorMessage } from "../../ipc";
  import type { LooseFile, PictureMark } from "../../ipc/entity";
  import { typedImageBlob } from "../../render/image";
  import type { ViewState } from "../adapter-page/address";
  import { pageVisible } from "../kept-pages.svelte";
  import { unreadWhy } from "../render/loose-unread";
  import type { LooseReads } from "../render/TfLooseDraw.svelte";
  import { toneClass } from "../tone";

  let {
    file,
    width = null,
    height = null,
    marks,
    reads,
    hrefAt,
    onpick,
    picked = null,
    ringed = () => false,
    onhover,
    onsize,
    carded = false,
  }: {
    file: LooseFile;
    /** The picture's own size in pixels, where the source knows it. */
    width?: number | null;
    height?: number | null;
    marks: readonly PictureMark[];
    reads: Pick<LooseReads, "bytes">;
    /** The address with a mark's view state, as a link's `href`. */
    hrefAt: (state: ViewState) => string;
    /** In the model dialog (#2949): a press on mark `n` is the dialog's, and no mark is a link. */
    onpick?: ((n: number) => void) | undefined;
    /** In the model dialog (#2977): the pointer came onto mark `n`, or left it (`null`). */
    onhover?: ((n: number | null) => void) | undefined;
    /** In the model dialog (#2981): the picture's own size, once it is known. */
    onsize?: ((size: { width: number; height: number }) => void) | undefined;
    /** In the model dialog (#3016): a mark under the pointer shows a card that says its tip, so it has no title. */
    carded?: boolean;
    /** The mark picked in the dialog, by its place in `marks`. */
    picked?: number | null;
    /** Whether the ring stands on a mark: the dialog's, on the step the address is on, then on the one the reader picked. */
    ringed?: (mark: PictureMark) => boolean;
  } = $props();

  /** The marks in the order they are drawn, each with its place: the ringed ones last, on top (#2949). */
  const layered = $derived(marks.map((mark, n) => ({ mark, n, ring: ringed(mark) })).sort((a, b) => Number(a.ring) - Number(b.ring)));

  /** What it is called in a line: the reader opened one picture, and its path says nothing of it. */
  const NAMED = "the picture";
  type Got = { kind: "reading" } | { kind: "image"; src: string } | { kind: "line"; why: string } | { kind: "refused"; why: string };
  let got = $state.raw<Got>({ kind: "reading" });
  /** The image's own size, once it has loaded. */
  let own = $state.raw<{ width: number; height: number } | null>(null);
  /** Pressed *Read again*: the read runs anew. */
  let again = $state(0);

  // A page opened ahead of its first press, or kept hidden, reads nothing; shown once, the picture stays as read.
  const shown = pageVisible();
  let opened = $state(false);
  $effect(() => {
    if (shown()) opened = true;
  });

  // As strings: a watch read lands the block as a new object, and reads nothing again.
  const key = $derived(file.key);
  const type = $derived(file.content_type ?? "");
  $effect(() => {
    void key;
    void again;
    if (!opened) return;
    const kind = type;
    let live = true;
    let made: string | null = null;
    got = { kind: "reading" };
    own = null;
    const asked = untrack(() => file);
    // Untracked, the call too: it reads the address in front, which another tab's press changes before this is gone.
    untrack(() => reads.bytes(asked)).then(
      ({ read, bytes }) => {
        if (!live) return;
        if (read.outcome === "too_large") got = { kind: "line", why: unreadWhy({ kind: "large", size: read.size, cap: read.cap }, NAMED) };
        else if (read.outcome === "gone") got = { kind: "line", why: unreadWhy({ kind: "gone" }, NAMED, "The picture") };
        else {
          made = URL.createObjectURL(typedImageBlob(bytes, kind));
          got = { kind: "image", src: made };
        }
      },
      (cause: unknown) => live && (got = { kind: "refused", why: ipcErrorMessage(cause) }),
    );
    return () => {
      live = false;
      if (made !== null) URL.revokeObjectURL(made);
    };
  });

  const size = $derived(width !== null && height !== null && width > 0 && height > 0 ? { width, height } : own);
  $effect(() => {
    if (size !== null) onsize?.(size);
  });

  /** The picture's own size on its plate, which is as wide as it or as the block, and its room before the bytes come. */
  function sizedTo(to: { width: number; height: number } | null): Attachment<HTMLElement> {
    return (node) => {
      if (to === null) return;
      node.style.setProperty("--tf-picture-w", `${to.width}px`);
      node.style.setProperty("--tf-picture-ratio", `${to.width} / ${to.height}`);
      return () => {
        node.style.removeProperty("--tf-picture-w");
        node.style.removeProperty("--tf-picture-ratio");
      };
    };
  }
  /** `mark`'s box as its share of a picture of size `of`. Through the CSSOM: CSP refuses an inline style in markup. */
  function boxed(mark: PictureMark, of: { width: number; height: number }): Attachment<HTMLElement> {
    const share = (px: number, whole: number) => `${(px / whole) * 100}%`;
    const box = { left: share(mark.x, of.width), top: share(mark.y, of.height), width: share(mark.width, of.width), height: share(mark.height, of.height) };
    return (node) => void Object.assign(node.style, box);
  }
  /** A mark's class by its shape, which places its badge; with none, its box's frame is drawn too. */
  const SHAPED = { none: "tf-picture-frame", box: "tf-picture-box", ellipse: "tf-picture-ellipse", diamond: "tf-picture-diamond" };
  /** What a mark's native tooltip says: its tip, or nothing where a card says it (#3016). */
  const titled = (mark: PictureMark) => (carded ? undefined : mark.tip);
  /** What a mark is called: its tip, else its label, and how often where it says. */
  const called = (mark: PictureMark) => mark.tip ?? (mark.count === undefined ? mark.label : `${mark.label}, ${mark.count} ${mark.count === 1 ? "time" : "times"}`);
</script>

{#snippet drawing(mark: PictureMark)}
  {@const { width: w, height: h } = mark}
  {#if mark.shape !== undefined}
    <svg class="tf-picture-shape" viewBox="0 0 {w} {h}" preserveAspectRatio="none" aria-hidden="true">
      {#if mark.shape === "box"}<rect width={w} height={h} rx={mark.radius ?? 0} />
      {:else if mark.shape === "ellipse"}<ellipse cx={w / 2} cy={h / 2} rx={w / 2} ry={h / 2} />
      {:else}<polygon points="{w / 2},0 {w},{h / 2} {w / 2},{h} 0,{h / 2}" />{/if}
    </svg>
  {/if}
  <span class="tf-picture-badge">{mark.label}{#if mark.count !== undefined}<span class="tf-picture-count">×{mark.count}</span>{/if}</span>
{/snippet}

{#if got.kind === "refused"}
  <div class="tf-banner tf-err tf-bnote tf-picture-why" role="alert">
    <span class="tf-bnote-t">Could not read {NAMED}: {got.why}</span>
    <button type="button" class="tf-btn tf-sm" onclick={() => (again += 1)}>Read again</button>
  </div>
{:else if got.kind === "line"}
  <p class="tf-banner tf-info tf-bnote tf-picture-why" role="status">{got.why}</p>
{:else}
  <div class="tf-picture" {@attach sizedTo(size)}>
    <div class="tf-picture-room">
      {#if got.kind === "image"}
        <img
          src={got.src}
          alt={file.path}
          onload={(event) => {
            const { naturalWidth, naturalHeight } = event.currentTarget as HTMLImageElement;
            if (naturalWidth > 0 && naturalHeight > 0) own = { width: naturalWidth, height: naturalHeight };
          }}
          onerror={() => (got = { kind: "line", why: `Could not draw ${NAMED}: its bytes are no image knobas can draw.` })}
        />
        {#if size !== null}
          {#each layered as { mark, n, ring } (n)}
            {#if onpick !== undefined}
              <button
                type="button"
                class={["tf-picture-mark", toneClass(mark), SHAPED[mark.shape ?? "none"], { "tf-picture-ring": ring, "tf-picture-picked": n === picked }]}
                aria-pressed={n === picked}
                title={titled(mark)}
                aria-label={called(mark)}
                onclick={() => onpick(n)}
                onpointerenter={() => onhover?.(n)}
                onpointerleave={() => onhover?.(null)}
                {@attach boxed(mark, size)}>{@render drawing(mark)}</button
              >
            {:else if mark.state !== undefined}
              <a class={["tf-picture-mark", toneClass(mark), SHAPED[mark.shape ?? "none"]]} href={hrefAt(mark.state)} title={titled(mark)} aria-label={called(mark)} {@attach boxed(mark, size)}>{@render drawing(mark)}</a>
            {:else}
              <span class={["tf-picture-mark", toneClass(mark), SHAPED[mark.shape ?? "none"]]} role="img" title={titled(mark)} aria-label={called(mark)} {@attach boxed(mark, size)}>{@render drawing(mark)}</span>
            {/if}
          {/each}
        {/if}
      {:else}
        <p class="tf-picture-reading" role="status">Reading {NAMED}…</p>
      {/if}
    </div>
  </div>
{/if}
