<!--
  **A file, drawn** (#2581): the one dispatch from a file and the renderer chosen for it to the leaf that draws it, for
  the Code page's file view and Settings' *Try it on*, so what is tried is what the Code page draws. `routeOf`
  (`file-draw.ts`) picks the leaf; each route has its branch here.

  - **The file**: its path and text (a pipeline's output, where one ran), and the bytes as read where they stand beside
    it, for the leaves that read bytes (a PDF, a binary image).
  - **Where it came from** (`from`, #2840): what any bytes can do, the state the views keep by it, the JSON view's jq,
    the value viewer's run and *Download*, *Use as this file's pipeline*. The Code page fills it from the repository's
    file, a loose file from its source and key; *Try it on* leaves it out, and those stay off.
  - **The repository** (`repo`, the Code page's): what needs one, relative links and images, an explorer's place in
    the address, the XML view's schema check and its reads beside the file, the JAR view's archive reads. Without one
    (*Try it on*, a loose file) those stay off, and a JAR says it is drawn on the Code page.
  - **Source's parts** (#2983): where the file is drawn as read and a value pipeline runs on it, its selection, else the
    line pressed, opens with *Open with ›* in the value viewer, `Take` cutting its bytes.
  - **The page around it**: the frame a page draws in and the room it takes, the command port, and ⌘F's find bar over a
    rendered file's words (`find`, the Code page's; Settings keeps its own ⌘F).

  It adds no element of its own beside the value viewer's dialog, so the leaf sits where it sat in its caller.
-->
<script lang="ts">
  import type { CommandPort } from "../../render/command";
  import type { DiagramEngine } from "../../render/diagram";
  import type { RenderPort } from "../../render/port";
  import type { Renderer } from "../../render/registry";
  import TfLines, { type TextCut } from "../code/TfLines.svelte";
  import { textBytes, type OpenHow, type Opens } from "../../render/open-with";
  import TfPartViewer from "./TfPartViewer.svelte";
  import type { LookedAt } from "./TfValueViewer.svelte";
  import TfMarkdown from "../markdown/TfMarkdown.svelte";
  import TfFindBar from "../TfFindBar.svelte";
  import TfBytesImage from "./TfBytesImage.svelte";
  import TfCommandOutput from "./TfCommandOutput.svelte";
  import TfDiagram from "./TfDiagram.svelte";
  import TfHtmlPage from "./TfHtmlPage.svelte";
  import TfPdf from "./TfPdf.svelte";
  import { docViewModule } from "./doc/doc-module";
  import { docKindOf, routeOf, type FileDrawFrom, type FileDrawRepo } from "./file-draw";
  import { explorerModule } from "./oas-module";
  import type { SpecOpener } from "./oas-open.svelte";
  import { xsdModule } from "./xsd/xsd-module";

  let {
    drawn,
    renderer,
    bytes = null,
    render,
    commands,
    frame,
    room,
    find = false,
    from = null,
    repo = null,
    typed = $bindable(""),
    opener = $bindable(null),
    code = $bindable(null),
  }: {
    /** The file as drawn: the pipeline's output where one ran, else the file as read; `null` for none. */
    drawn: { path: string; text: string; binary: boolean } | null;
    /** What draws it: the one picked, else the default. */
    renderer: Renderer | null;
    /** The file's bytes as read and their size, where `drawn` is the file as read and they can be read. */
    bytes?: { read: () => Promise<Uint8Array>; size: number } | null;
    render: RenderPort;
    commands: CommandPort;
    /** Where a page (an HTML file) is drawn, and the element whose room it takes. */
    frame: (document: string) => Promise<string>;
    room: string;
    /** ⌘F's find bar over a rendered file's words. */
    find?: boolean;
    from?: FileDrawFrom | null;
    repo?: FileDrawRepo | null;
    /** What is typed into Source's *Find in file*: the Code page keeps it across files. */
    typed?: string;
    /** What *Open in…* opens in an API client while the API explorer draws the file. */
    opener?: SpecOpener | null;
    /** Source's `<pre class="tf-code">` when the file is drawn as Source (`route === "lines"`), else `null`. */
    code?: HTMLElement | null;
  } = $props();

  const route = $derived(routeOf(renderer, drawn, bytes !== null, repo === null ? "outside" : repo.jar === null ? "unread" : "read"));
  $effect(() => {
    if (route !== "lines") code = null;
  });
  /** A text file drawn as an image (an SVG): its bytes, for `TfBytesImage`, which sanitizes an SVG. */
  const image = $derived.by(() => {
    if (route !== "svg" || drawn === null) return null;
    const bytes = new TextEncoder().encode(drawn.text);
    return { bytes, read: () => Promise.resolve(bytes) };
  });
  /** A rendered file's words, for ⌘F's find bar. */
  let rendered = $state<HTMLElement | null>(null);

  /** Source's part opened in the value viewer, and the run it opened with. */
  let opened = $state<{ value: LookedAt; how: OpenHow; path: string; ports: NonNullable<ReturnType<NonNullable<FileDrawFrom["values"]>>> } | null>(null);

  /** Source's selection or line as the file's bytes (#2983): only where the file is drawn as read and a pipeline runs. */
  function sourceParts(cut: TextCut): Opens[] {
    const d = drawn;
    const f = from;
    if (d === null || f === null || f.values === null || !f.asRead(d)) return [];
    const ports = f.values(d.path);
    const value: LookedAt = { ...textBytes(d.text, cut.from, cut.to), read: "bytes", name: cut.what, field: null, length: cut.to - cut.from, fileName: null, line: cut.line };
    return [{ what: cut.what, open: (how) => (opened = { value, how, path: d.path, ports }) }];
  }

  const parentOf = (full: string) => (full.includes("/") ? full.slice(0, full.lastIndexOf("/")) : "");
  const leafOf = (full: string) => full.slice(full.lastIndexOf("/") + 1);
</script>

{#if route === "pdf"}
  <TfPdf read={bytes!.read} size={bytes!.size} {render} />
{:else if route === "image"}
  <TfBytesImage read={bytes!.read} path={drawn!.path} size={bytes!.size} />
{:else if route === "jar"}
  {@const r = repo!}
  <!-- A Java archive (ux19): its view loads with the first archive opened, never at start-up. -->
  {#await import("./TfJar.svelte") then { default: TfJar }}
    <TfJar path={r.file.path} ports={r.jar!} {render} />
  {/await}
{:else if route === "jar-elsewhere"}
  <div class="tf-empty"><p>A JAR is drawn from a repository’s file on the Code page; here it is not drawn.</p></div>
{:else if route === "binary" || drawn === null}
  <div class="tf-empty"><p>A binary file, not drawn.</p></div>
{:else if route === "svg"}
  <TfBytesImage read={image!.read} path={drawn.path} size={image!.bytes.length} />
{:else if route === "openapi"}
  <!-- An OpenAPI spec (ux18): its view and its worker load with the first spec opened, never at start-up. -->
  {@const spec = drawn}
  {@const r = repo}
  {#snippet oasProse(words: string)}
    <TfMarkdown text={words} base={parentOf(spec.path)} fileLink={r?.fileLink ?? null} {render} image={r?.images ?? null} imagesOf={r?.entity ?? ""} />
  {/snippet}
  {#await explorerModule() then { default: TfOpenApi }}
    <TfOpenApi
      text={spec.text}
      path={spec.path}
      read={r?.images ?? null}
      at={r !== null && r.path === spec.path ? r.place : null}
      line={r !== null && r.path === spec.path ? r.line : null}
      repo={from?.id ?? ""}
      bind:opener
      fileHref={r?.placeLink ?? (() => null)}
      oncopylink={r === null ? null : (at, label) => r.copyPlace(spec.path, at, label)}
      onsource={r === null ? null : () => r.source(spec.path)}
      onplace={r === null
        ? null
        : (to, how, label) => {
            const hash = to === "" ? r.hrefOf(spec.path) : r.placeHrefOf(spec.path, to);
            if (how === "push") r.go(hash, label);
            else r.replace(hash);
          }}
      onback={r === null ? null : () => history.back()}
      prose={r === null ? null : oasProse}
    />
  {/await}
{:else if route === "xsd"}
  <!-- An XML Schema (2026-11-23): the schema explorer; its view and its worker load with the first schema opened. -->
  {@const schema = drawn}
  {@const r = repo}
  {#await xsdModule() then { default: TfXsd }}
    <TfXsd
      text={schema.text}
      path={schema.path}
      repo={from?.id ?? ""}
      read={r === null ? () => Promise.resolve(null) : r.text}
      paths={r === null ? () => Promise.resolve([schema.path]) : r.paths}
      readOther={r?.readOther ?? null}
      elsewhere={r?.elsewhere ?? null}
      {render}
      at={r !== null && r.path === schema.path ? r.place : null}
      line={r !== null && r.path === schema.path ? r.line : null}
      oncopylink={r === null ? null : (at, label) => r.copyPlace(schema.path, at, label)}
      onsource={r === null
        ? null
        : (other, n) => {
            if (other.startsWith("@")) return;
            r.source(other);
            r.go(r.lineHrefOf(other, n), leafOf(other));
          }}
      onfile={r === null
        ? null
        : (other) => {
            if (!other.startsWith("@")) r.go(r.hrefOf(other), leafOf(other));
          }}
      onplace={r === null
        ? null
        : (to, how, label) => {
            const hash = to === "" ? r.hrefOf(schema.path) : r.placeHrefOf(schema.path, to);
            if (how === "push") r.go(hash, label);
            else r.replace(hash);
          }}
      onback={r === null ? null : () => history.back()}
    />
  {/await}
{:else if route === "doc"}
  <!-- An XML or JSON file (the XML view, 2026-11-23): its view and its worker load with the first document opened. -->
  {@const doc = drawn}
  {@const r = repo}
  {@const f = from}
  {@const json = renderer?.id === "json"}
  {#await docViewModule() then { default: TfDocView }}
    <TfDocView
      text={doc.text}
      path={doc.path}
      kind={docKindOf(renderer, doc.path, doc.text)}
      jq={!json || f === null ? null : { open: () => f.query(doc) }}
      onpipeline={f === null || !f.asRead(doc) ? null : (query) => f.pipeline(doc.path, json ? { step: "jq", filter: query } : { step: "xpath", expression: query })}
      repo={f?.id ?? ""}
      sha={f !== null && f.asRead(doc) ? f.sha : null}
      {render}
      line={r !== null && r.path === doc.path ? r.line : null}
      files={r?.files ?? null}
      schema={r?.schema ?? null}
      values={f === null || f.values === null || !f.asRead(doc) ? null : f.values(doc.path)}
    />
  {/await}
{:else if route === "markdown"}
  <div class="tf-rendered" bind:this={rendered}><TfMarkdown text={drawn.text} base={repo === null ? "" : parentOf(repo.file.path)} fileLink={repo?.fileLink ?? null} {render} image={repo?.images ?? null} imagesOf={repo?.entity ?? ""} /></div>
  {#if find}<TfFindBar root={() => rendered} within="in this file" />{/if}
{:else if route === "html"}
  <!-- A page (ADR-0046): sanitized, in the frame that runs no script and makes no request. -->
  <TfHtmlPage html={drawn.text} title="{leafOf(drawn.path)}, drawn as a page" {frame} {room} />
{:else if route === "diagram"}
  <TfDiagram engine={renderer!.id as DiagramEngine} code={drawn.text} {render} />
{:else if route === "command"}
  <div class="tf-rendered" bind:this={rendered}><TfCommandOutput renderer={renderer!} text={drawn.text} {commands} /></div>
  {#if find}<TfFindBar root={() => rendered} within="in this file" />{/if}
{:else if route === "lines"}
  <TfLines text={drawn.text} path={drawn.path} {render} line={repo?.line ?? null} bind:typed bind:code opens={sourceParts} />
{/if}
{#if opened !== null}
  {#key opened}
    <TfPartViewer value={opened.value} how={opened.how} path={opened.path} ports={opened.ports} {render} onclose={() => (opened = null)} />
  {/key}
{/if}
