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

## Corrected 2026-12-11: a path has no ending (#2891, spec #2838)

This ADR first had a message's path end in what its content type names (`Shipping/desadvIn.xml`). A server names the type of some messages only once their bytes are read, so such a path would change after the first read, and `J` and `K` and a saved default would lose the variable in the next process (spec #2838, its comment of 2026-12-10, 11:26Z). The path stays the same on every read. It has an ending only where the adapter knows one for every such file before it reads a byte.

The viewer makes up for the missing ending. The content type names the renderer where it is known, and where it is not, a text that is XML or JSON is opened as that, after a pipeline too. A default saved for `Shipping/desadvIn.*` takes `Shipping/desadvIn` on its page. The type the source learns from the first read redraws nothing in the file that is open.
