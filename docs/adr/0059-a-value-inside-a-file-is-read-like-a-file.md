---
status: accepted
---

# A value inside a file is read like a file

Stands beside [ADR-0032](0032-the-app-keeps-live-reads-in-memory-keyed-by-what-they-stand-at.md) and [ADR-0033](0033-renderer-and-pipeline-commands-run-under-the-rules-of-open-in.md), and extends the file pipelines of spec #2234. Björn, on PR #2479, about a base64 attachment inside an XML file: "maybe add the ability to render fields per pipeline, like in general? … maybe as a rightclick context? or a button." A file pipeline stood between a whole file's bytes and its renderer. A document holds files of its own: an attachment in an order, a token, a document escaped inside another. Decided 2026-11-23 (Fable, xhigh, under Björn's standing instruction; `docs/decisions/2026-11-23-an-xml-file-is-read-as-a-document.md`): **a value of a file goes through the file pipelines and is drawn by any renderer; it gets there by a step that takes it out of the file, in the backend; and what it decodes to is kept in memory and nowhere else.**

- **One pipeline.** A value pipeline is a file pipeline whose first step, `Take`, cuts the value out of the file's bytes and reads XML's references or JSON's escapes. So it runs where the steps run, under their caps (200 MiB a step, 10 s), and is kept as they are, by (sha, path, steps). The web view sends a byte range, never the value, and never a program.
- **Any renderer, and no renderer's own.** The value viewer is the file viewer with the pipeline bar. A renderer that can name a byte range of its file can open it. What came out is drawn by the renderer picked, under that renderer's rules: the sanitizer, the frame that runs no script, pdf.js with scripting off.
- **A guess is said and can be changed.** knobas offers a first chain where the file or its schema says what a value is, or where the value's decoded start is something it knows. It never decodes a value nobody looked at, and never without showing the chain.
- **Kept for a field by a person.** A chain can be kept under a field's name (how its names end) and a file pattern, in the settings row the named pipelines live in. A backup carries it and a share export does not.
- **Nothing decoded rests.** What a chain gave is a live read in the app process, bounded and dropped at quit: in no table, no index, no log, no backup. It reaches the disk only where a person presses *Download*.

## Rejected

- **Decoding in the web view.** Megabytes of somebody else's bytes in the page's heap, a second set of steps to keep in step with the first, and no cap.
- **The value sent to the backend.** The file is already there.
- **A viewer of its own for each renderer.** The XML view's base64 dialog, then the JSON view's, then the API explorer's.
- **Decoding by itself**, a thumbnail of every attachment a file holds. Work and content nobody asked for.

## Consequences

- Eight more variants of `PipeStep`, and `encoding_rs` named directly (the lock holds it already). No migration, no SPI method, no `WriteOp`, no WIT change.
- One command, `entity_file_piped_save`: *Download* saves what a chain gave to the Downloads folder, the run read again where it is kept, so the decoded bytes never cross to the web view and back (the build, 2026-11-23).
- A named pipeline gains `fields`, the fields it is kept for; a pipeline kept for a field may have no step (an XML string is drawn by the XML view as it is). The row is the named pipelines' own, so a backup carries it and a share export, which holds no setting row, does not.
- `Take`'s places count from after a byte-order mark: the web view reads the file's text without one.
- A file pipeline can now be run on part of a file, by anything that can name the part.
- The witnesses are `file_pipeline`'s unit tests (each step, `Take`'s bounds), `tests/it/file_pipeline.rs` (kept the second time, nothing on disk after a decode), `value-guess.test.ts` (the look-alikes) and `TfValueViewer.test.svelte.ts`.

## Amended 2026-12-10: *Download* of a loose file (#2849, spec #2838, [ADR-0069](0069-a-loose-file-is-named-in-a-view-and-read-on-a-press.md))

A [loose file](../../CONTEXT.md#loose-file)'s viewer has *Download* in its header. It saves what the chain in the bar gave, or the bytes as read where the bar holds no step, to the Downloads folder. The name is the last part of the name the run gives its output: `Discharge/statusIn.json.gz` through gunzip is `statusIn.json`, and a name already taken gets a free one beside it. Where that name has no ending and the bar holds no step, or only steps that change the encoding, it takes the ending the content type names, where one is known: `Shipping/orderXml` of `application/xml` is `orderXml.xml` (#2891). Where the bar holds a step that changes more than the encoding and the name has no ending, it takes the ending the output's first bytes show for a PDF, an image, a zip, gzip or zstd, as the viewer names a chain's output: an attachment an XPath step and *base64 decode* took out of `Shipping/invoiceOut` is `invoiceOut.pdf` (#2901). Files that share a path are counted by their place among the view's files at that path: the first keeps the plain name, the second saves as `orderXml-2.xml`, the third as `-3`. (Corrected 2026-12-11, #2891: the count was the place in the chain of `follows`, ruling S5 on #2869, against spec #2838's comment of 2026-12-10, 10:56Z. A step's own variable may share a path and follow nothing.) The value viewer on a loose file saves the same way under the name it gives a value's output, as on a file. One command, `loose_piped_save`, runs the chain again where `loose_piped` runs it, so what it decoded never crosses to the web view and back, as `entity_file_piped_save` does for a file. A run that failed writes nothing and is refused with its step and what it said, and the button is off with that reason while the bar shows the failure. It is the one press that writes a loose file's content to disk.

## Amended 2026-12-10: defaults scoped to a page (#2850, spec #2838, [ADR-0069](0069-a-loose-file-is-named-in-a-view-and-read-on-a-press.md))

A default per file pattern gains an optional **scope**: the [adapter page](../../CONTEXT.md#adapter-page) it was saved on, by its custom role (`wasm-fixture:survey-desk`). A scoped default takes only the loose files of that page whose path its pattern takes, and never a repository's file. A default with no scope, which is every default saved before this, takes files and loose files alike, so `*.json` to the JSON view applies to a JSON message too, one known as JSON by its content type or its text included. That is for the renderer: a default's pipeline is found by the path alone, since it runs before the text is read. A loose file's path may have no ending, so there a pattern that ends in `.*` takes the name without one as well: `Shipping/desadvIn.*` takes `Shipping/desadvIn` (#2891), and of two kept for one page the default for `Shipping/desadvIn` itself decides. *Kept for a field* matches a loose file's path as it matches a file's, with no change.

On a loose file the pipeline bar offers two saves, each scoped to the page: *Save as default for `<name>` in `<folder>`…*, the pattern of the file's own folder and name (`Restow/desadvOut`), and *…in every folder…*, the pattern of any folder and that name (`*/desadvOut`). The words come from the path, since the shell knows nothing of what a folder means to the adapter. A path with no folder offers its name alone. *Make default* in *Render as* on a loose file is scoped to the page too, so a renderer picked on a message leaves a repository's files as they were. On its page, a scoped row decides before an unscoped row of the same pattern. The bar says which default ran, and *on this page* for a scoped one. Settings › Renderers lists a scoped default beside the others with *Only on <page>*, and removes it as any other. The same pattern may stand once with no scope and once for each page.

The scope is an optional field of the same `render.defaults` settings row, left out of a row with none, so a row stored before reads as unscoped and no migration is needed. A backup carries it and a share export does not. Any reader may save one.
