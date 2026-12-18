---
status: accepted
---

# A business key's value is one word of the text and the picker

Björn ruled on 2026-12-18 (#3063, joining spec #3047) that a business key's value is one word in the full-text column (`sync.item.fts` and `sync.item_search`) and in the picker, as ADR-0070 made it one value of the first-letter index. Typing a piece inside a value finds nothing, whatever the parser would cut it into. Under *Titles* and *Everything* a value is found pasted, typed whole or by its start. This is a deliberate exception to ADR-0045 and to the full-text configuration of ADR-0030, for business keys alone. Built by the implementer of #3063 on Opus.

A business key is what `sync.title_keys` reads (ADR-0070): the `name: value` pairs after a title's last ` · `. Since this change a comma ends a value only where what follows it starts a pair, `name:` and a space or the end. So `customer: Smith, John, ref: K-1` holds `smith, john` and `k-1`. Before, a value holding a comma made the whole part no keys, and whether a value was one word hung on its shape, which the ruling of 2026-12-17 forbids (the spec's early review).

- **The vector.** `sync.item_vector` is what `fts` holds. For a title without keys it is `0072`'s expression, unchanged. For one with keys it is that expression over the title with its values taken out, and each value one lexeme at weight A, lower case. A body that says one of the title's values, with no letter or digit beside it, has that place taken out of its text and the value as one lexeme at weight B. A value only the body says stays text.
- **`fts` is a plain column now**, written by two triggers before an insert and before an update that changed the title, kind, id, key cell or body (migration `0117`). `alter column ... set expression` would rewrite `sync.item` and rebuild its index before the window opens, tens of seconds on 300,000 Orchestra items, and the first start after an upgrade writes no row (`docs/decisions/2026-11-16-a-word-many-rows-hold.md`, part two). `drop expression` changes the catalogue alone. The vectors written before are rewritten behind the app by `knobas_core::item_search::fill`, each update writing the search copy through its trigger. Until an item is rewritten a piece of its value still finds it.
- **The typed text.** `sync.typed_query` reads each token as `websearch_to_tsquery` does, or as the token itself, one lexeme, where the parser reads it as anything else. So `4eb1a580-25` asks for `'4eb1a580' <-> '-25'` or `'4eb1a580-25'`, the last token's both a prefix while it is typed, and every start of a value finds it. A text of two tokens and more is also asked whole as one lexeme, for a value with a space in it. A text the parser reads as its own tokens, or one with a quote or `or`, is `websearch_to_tsquery` of it whole, as before.
- **The picker** holds a name with its values taken out, and each value apart, lower case. A typed word finds a value only from its start: whole, begun, `^word$` whole, never loosely, by a typo or by its end. The other words are read against the rest of the name as ADR-0045 reads them. Words typed together that begin a value find it too. A word left out that begins a value leaves the name out.

## Rejected

- **`set expression` in the migration**: a rewrite of every row and the GIN index before the window opens.
- **A second vector in `sync.item_search` beside `fts`**: every reader of the words, the walks of ADR-0070 and *Titles* would choose between two, and `sync.item.fts` would still find a piece.
- **The values left as the parser cuts them, the query side alone changed**: a start would find its value, and `c890` would still find it.
- **The body left as text**: an Orchestra process's body says its trace id, so under *Everything* every piece would still find the process.
- **A comma never inside a value**: whether `Smith, John` is one value would hang on its shape.

## Consequences

- The typed text's reading reaches past business keys, and only adds. A token the parser stems or cuts also asks for itself as one lexeme, the last one as a prefix while it is typed. So a start that ends inside a lexeme the `english` parser made of any row's text now finds it: `self-cont` finds `self-contained`, `time-o` finds `time-out`, `john.doe@exa` finds the address, `pay-12` finds the ticket key `PAY-123`, and `ADProxy` finds `ADProxyServer`'s stem `adproxyserv`. Before, none of these matched. Where such a lexeme is in a row that matched anyway, `ts_rank_cd` counts it, so that row ranks higher (`ADProxy` over a row titled `ADProxyServer`: 0.4 before, 1.4 after). A token the parser reads as itself, and a text of words the parser leaves whole, asks what it asked before, at the same rank. Measured over 83 typed texts and 10 rows without keys, the merger's review of #3063: no row lost, nine matches gained, all of the kind above, and two ranks raised. Restoring ADR-0030's answers exactly outside keys would take a mark on every value's lexeme that only the typed token's own reading asks for, and every reader that shows a lexeme (the evidence of similar items) would have to strip it. Not built.
- A write of an item whose title holds keys splits the title's last part and reads its body once for each value. Numbers are in the PR of #3063.
- The word list (`sync.word`, `0100`) still holds the pieces the `simple` parser makes of a value. A typo correction may ask for one, and nothing holds it.
- `ts_headline` marks no value in a body: the parser does not make the value's lexeme of the body's text. The launcher's marks come from its own needles.
- The witnesses: `tests/it/business_key.rs` (every start of a trace id at every length, the pieces, a value with a comma, with the picker and without, and the rewrite of the vectors), `picker.rs`'s and `business_key.rs`'s unit tests, and the Orchestra case's timings before and after the rewrite.
