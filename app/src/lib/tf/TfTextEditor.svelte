<!--
  The text editor (#2881): text with its line numbers beside it, as the Code
  page's *Edit* opens a file (#845). The Code page's *Edit* draws it, and a
  form field may (spec #2879). The host holds the text: it hands it in as
  `text` and takes each edit back through `onedit`, then hands that text in
  again. What surrounds it (a banner, *Cancel*, *Commit change…*) is the host's.

  The numbers count the lines of the text the host hands in, one more after a
  trailing line break, as the textarea draws it. The textarea is as tall as the
  text (`rows`), so the numbers and the lines scroll together with the page.
-->
<script lang="ts">
  let {
    text,
    label,
    onedit,
  }: {
    /** The text shown. */
    text: string;
    /** The textarea's accessible name, such as "Edit README.md". */
    label: string;
    /** Each edit's whole text, as typed. */
    onedit: (text: string) => void;
  } = $props();

  const lineCount = $derived(text.split("\n").length);
  const numbers = $derived(Array.from({ length: lineCount }, (_, n) => n + 1).join("\n"));
</script>

<div class="tf-editor">
  <div class="tf-nums" aria-hidden="true">{numbers}</div>
  <textarea
    spellcheck="false"
    rows={lineCount}
    aria-label={label}
    value={text}
    oninput={(event) => onedit((event.currentTarget as HTMLTextAreaElement).value)}
  ></textarea>
</div>
