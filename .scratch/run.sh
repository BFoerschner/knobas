#!/usr/bin/env bash
# The final branch (43 pull requests): the buffer pins of #3111, #3113, #3120 and #3124, which the gate leaves out, with #3123 in.
# They count buffers and no time, so a shared runner can answer them. One after another: they share a server.
set -uo pipefail
red=0; mkdir -p .scratch/out
echo "code under test: the parent of $(git rev-parse HEAD)"  # a shallow checkout has no HEAD^
names="a_word_with_an_author_reads_what_a_word_in_a_source_reads a_rare_author_reads_their_own_items a_date_that_moves_writes_no_index_of_the_copy a_word_with_a_key_is_matched_in_the_search_copy an_undeclared_key_opens_no_row the_match_set_is_not_joined_row_by_row the_saved_lists_are_read_and_not_counted"
want=$(echo $names | wc -w)
echo "== pins"
# shellcheck disable=SC2086
cargo test -p knobas-search --test perf -- --ignored --exact --nocapture --test-threads=1 $names > .scratch/out/pins.log 2>&1; code=$?
grep -E 'buffers|docs:|test result|panicked|allowed|^error' .scratch/out/pins.log | cut -c1-200
echo "exit $code"; [ "$code" = 0 ] || red=1
ran=$(sed -n 's/^test result: [a-zA-Z]*\. \([0-9]*\) passed; \([0-9]*\) failed.*/\1 \2/p' .scratch/out/pins.log | awk '{n+=$1+$2} END {print n+0}')
echo "== $ran of $want pins ran, red=$red"; [ "$ran" = "$want" ] || red=1
exit $red
