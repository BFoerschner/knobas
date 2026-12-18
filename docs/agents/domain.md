# Domain docs

This repo is single-context: one glossary, `CONTEXT.md` at the root, and one ADR directory, `docs/adr/`.

- Read `CONTEXT.md` before exploring, and the ADRs that touch the area you work in.
- Use the glossary's terms in issue titles, test names and proposals. Do not drift to synonyms it avoids. A concept the glossary lacks is either language the project does not use or a gap to note for `/domain-modeling`.
- A term carries its anchor on the line above it, so that `CONTEXT.md#external-adapter` lands on the term: `<a id="external-adapter"></a>`, then `**External adapter**:`. The id is the bold words in lower case, each run of other characters a hyphen. Where two terms share the bold words, the one with a qualifier adds it (`**Note** (on a card or a field):` is `note-on-a-card-or-a-field`). A second name the glossary itself gives gets an anchor of its own above that one. `just docs-check` fails on a term without its anchor, an anchor above no term, an id used twice, an id that is also a heading's elsewhere on the page, a line that starts in bold and is no term line, and a link to neither a term nor a heading (`scripts/doc-lists.py`, #2693).
- If your output contradicts an ADR, say so explicitly ("Contradicts ADR-0007 because ...") rather than silently overriding it.
