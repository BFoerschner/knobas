# 2026-12-18: A word with an author is matched in the search copy, and a broad one is answered by its names

**Asked (#3110, found on #3062):** a launcher search with `@me` or `by:` read the mirror's own row for every row that holds the word. At 100,000 items `@me payout` read 48,374 buffers, where `in:jira payout` reads 11,182. Ruling 11 of `2026-11-16-a-word-many-rows-hold.md` had left such a query alone, because it "reads the mirror's own rows and usually holds few". The answer holds few. The read does not. Ruled by Fable.

## Decided

1. **The author is stored on the search copy**, `sync.item_search.author` (migration `0122`). `@me` holds a third of the seed's rows, so asking `item_author_idx` first would read the mirror's rows anyway. One narrow column, written where six already are, without an index.
2. **A query with an author that more than 2,000 rows hold after its filters is counted and answered names first**, by rulings 1 to 8 of 2026-11-16, as a query with `in:` is. Ruling 1 counts "after its filters", and ruling 11 left the author out because the copy could not answer it. With 2,000 rows or fewer the answer is the rows it was, in the order it was. **This amends ruling 11 for the author.**

3. **The authors' items are counted first, no further than one past 2,000** (2026-12-19, Fable). The copy has no index on the author, so a name nobody has read every row of the word: 16,410 buffers for `by:nobody ledger`, where the mirror's read took 2,234. None: the answer is empty, and no search is sent. Up to 2,000: the mirror's own rows answer as before, where the planner can start from the author's items. Such a query can't hold more than 2,000 rows, so ranking it whole is ruling 2 of 2026-11-16 already, and the answer is the same. More: the copy. 2,000 is the one limit that changes no answer. An index on the copy's author was not taken: it takes a migration, and every new item writes it.

Ruling 11 stands for a parent, a reach, a name glob and a ticket key, and for one to three typed letters with an author: the index of first letters holds no author, so those are ranked whole, matched as ruling 3 says.

## Reversing it

The column can stay unread: `matched_narrowly` and `asks_narrowly` decline an author again. For the second ruling alone, `Searcher::search` stops taking the bounded path for an author, which is then ranked whole, on the copy. For the third, `Searcher::read_for_authors` goes, and an author who wrote little reads the word's rows again.
