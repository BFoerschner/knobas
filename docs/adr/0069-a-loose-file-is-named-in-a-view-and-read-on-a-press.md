---
status: accepted
---

# A loose file is named in a view and read on a press

Stands beside [ADR-0059](0059-a-value-inside-a-file-is-read-like-a-file.md) and [ADR-0060](0060-a-command-runs-in-the-checkout-on-a-press-and-knobas-reads-what-it-prints.md), for [adapter pages](../../CONTEXT.md#adapter-page) ([ADR-0066](0066-a-custom-role-may-have-a-page-which-its-adapter-composes-from-blocks.md)) and any other [source view](../../CONTEXT.md#source-view). Spec #2838, origin #2759, slice 3 of the page in `mockups/orchestra/`, the grilling of 2026-12-10. Accepted with #2839 (2026-12-10).

## Why

An integration server's message is a file in all but one way: it is in no repository. The mockup opens it in the Code page's file viewer, with *Render as*, the pipeline, the XML view, the value viewer and *Run…*. Each of those reads a file by its repository: the bytes by an entity, a path and a commit, the pipeline's kept runs by the same, a command in the checkout. A message has none of the three. And a page's answer is held on disk (`sync.held_read`, ADR-0042) and read again by the watch every few seconds (ADR-0067), so a message carried in a view would be read over and over and rest on disk.

## Decided

**A view names a [loose file](../../CONTEXT.md#loose-file) by a key its adapter owns, and knobas reads its bytes from the adapter only when a person presses to open it.**

- **What a view carries.** The key, a path the adapter composes (for a message: its scenario and its variable, with no ending, so it is the same on every read and in every process), the content type and the size where known, whether it ever changes, the item it is where the mirror holds one, and the loose file it follows where there is one. Never a byte of its content. So a held read keeps the name and the size and nothing else.
- **The read.** One new byte read of the interface, by the item or page address the view answered for and the key, into the host's byte sink, under a cap. Where the loose file names an item, knobas hands that item's payload to the read, as `view-with-payload` does (#2808). The adapter answers from its server while the server has the file and from the payload after, and says which. knobas never reads the payload's bytes itself (ADR-0007).
- **Whole or not at all.** A loose file is read up to the pipeline's input cap and the adapter's own limit. Over either, the viewer says its size and why it was not read. Nothing is read in part.
- **Kept for the session where it never changes.** A loose file the view marks as unchanging has its bytes and each chain's result kept in the read cache (ADR-0032), by the source and its key, for the session. Any other is read again on each press. Neither goes to `sync.held_read` or anywhere else on disk.
- **A command reads stdin and nothing else.** *Run…* on a loose file offers only the commands whose stdin is the file, hands them what the pipeline gave, and runs them in an empty throwaway folder removed when the run ends. A command that holds any placeholder is not offered, since there is no checkout for one to name. A place in its output links nowhere.
- **Nothing decoded rests,** as ADR-0059 says of a value. The one press that writes a loose file's content to disk is *Download*.

## Rejected

- **The bytes inline in the view.** The watch would read them again at its pace, and the held read would keep them on disk.
- **A loose file only as an item of the mirror.** A source that keeps no messages, which is the Orchestra adapter's default, would have nothing to open.
- **Bytes written to a throwaway file for a command,** as *Try it on* does with pasted text, so that `{file}` could name it. Every *Run…* would write the content to disk.
- **Reading a part of a large file.** The one source in view refuses a message over its limit whole, so there is no part to read.

## Consequences

- One new byte read and the fields above in a new minor version of the interface, after the version before it is frozen in the SDK. A component built against an older version keeps loading and names no loose file.
- The pipeline's kept runs gain a second key beside (entity, path, commit, steps): (source, key, steps).
- ADR-0059 is amended for loose files: a default may be scoped to the page it was saved on and match a loose file's path, and an unscoped default matches one too. ADR-0060 is amended for a command with no checkout. ADR-0020 is amended for the file list, the block that lists loose files beside the viewer. Each with a dated note, by the ticket that changes it.

## Edited and sent back

Added from the grilling of #2836 (2026-12-10), slice 6 of the page, *Recover with changes…*. Built after slice 5, which brings the form block and the direct write outside the passwords role.

- **A loose file is edited in a form field.** The adapter answers an address of its page with a form block, and one of the form's fields holds a loose file. For Orchestra: the variables of a stopped process's token are the fields, and the message the waiting step reads is one more. The *Problem* block's link opens that address.
- **The raw bytes, as text.** The field edits the loose file's own bytes, read in a character set the reader picks (UTF-8 or Windows-1252) and written back in the same one. A pipeline can't run backwards, so what a chain gave is never edited. A loose file that isn't text, or that wasn't read whole, can't be edited, and the field says why in the Code page's words. The Code page's editor draws it.
- **Sent by a direct write.** Sent once on the press, never queued, answered before the form closes (ADR-0056). knobas hands the adapter each field's value as read and as edited, and for the loose file its key and the new bytes. The press asks once, with a count of what changed.
- **The adapter checks that nothing moved.** knobas compares nothing. The adapter reads the target first, inside the write, and refuses where it moved on. A refusal or a silent server keeps the edit on screen with the reason.
- **Rests nowhere.** No queue row, no draft, no browser storage. Leaving a form that holds unsaved input asks first, which is the form block's rule.

Rejected:

- **Queued, as `CommitFile` is.** A queued write keeps its payload in `knobas.write_queue`, whose rows are never deleted and which every backup carries. An edited order would rest there for good.
- **The viewer turned editable on the *Messages* tab.** The variables that go with the message would have no place.
- **A dialog of knobas' own for a recovery.** knobas would have to know what a recovery is. A form field that holds a loose file is all it needs to know.

**Built 2026-12-15** (#2883, spec #2879). The field is the form block's **loose-file** kind (`FormKind::LooseFile`, `{"type": "loose_file", "file": …}`), and the editor is the Code page's editor lifted into one shared component (`TfTextEditor`, #2881). The form reads each loose file's bytes once, through `loose_bytes`, when it is drawn, and the backend keeps them for the session where the file never changes. *Edit* opens them in UTF-8, and offers *Read as Windows-1252* where they aren't valid UTF-8, never applied by itself. The edit is written back in the set picked, and a character the set can't hold is named with its line and keeps *Recover* off. A file that is binary, too large or no longer there says *A binary file is not edited here*, *The file is longer than knobas shows, so it is not edited here*, or *The file is no longer on the server, so it is not edited here*, all three in the Code page's words. One kept by the source is edited under the viewer's line that says so. The direct action hands each loose-file field as a bytes value (`DirectField::Bytes`): its key as read and its bytes as edited, base64 on the wire, the bytes as read where it is unchanged, and none where they were never read whole. The host drops the component's log lines while the action runs, and takes out of every word it answers each run of at least eight bytes that the loose file holds, read as UTF-8 or, where it isn't, as Windows-1252, so a quoted segment of a one-line EDIFACT interchange is taken out too; a shorter quote, or one the component escaped first, gets through. A bytes value past 50 MiB is refused with nothing sent. A component built before 1.16.0 has the field dropped from its forms and is handed no bytes. The press asks once with the changed fields' labels (#2882), not a count. The fixture keeps a changed message as a new version, which *Messages* lists as written again with *Compare with before*, and it refuses a form read at an older version.

## Corrected 2026-12-11: a path has no ending (#2891, spec #2838)

This ADR first had a message's path end in what its content type names (`Shipping/desadvIn.xml`). A server names the type of some messages only once their bytes are read, so such a path would change after the first read, and `J` and `K` and a saved default would lose the variable in the next process (spec #2838, its comment of 2026-12-10, 11:26Z). The path stays the same on every read. It has an ending only where the adapter knows one for every such file before it reads a byte.

The viewer makes up for the missing ending. The content type names the renderer where it is known, and where it is not, a text that is XML or JSON is opened as that, after a pipeline too. A default saved for `Shipping/desadvIn.*` takes `Shipping/desadvIn` on its page. The type the source learns from the first read redraws nothing in the file that is open.

## Added 2026-12-11: a picture is read when its tab is opened (#2866, spec #2857)

A **picture** block names its image as a loose file. There is no list to pick from and no viewer, so the press that opens the file is the one that opens the tab drawing the block. knobas reads the bytes then, for the address in front, and draws the image in the block. A page knobas opens ahead of that press, or keeps hidden, reads nothing until it is shown.

The file is marked as never changing, which battery clause 45 holds, so *Kept for the session where it never changes* applies: opened again, the picture asks the source nothing. A watch read never asks for it. The read cache keeps the bytes by the source and the file's key alone, without the address, so one key has to name one picture wherever the source names it. The fixture's key is its flow's, and every transfer of that flow shares it.

Rejected: the bytes inline in the view. A picture of 36 KB would cross every 2 s watch read of a running process and rest in the held read on disk.
