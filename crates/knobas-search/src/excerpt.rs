//! Where the words appear in a hit's text (#2431, spec #2419, *The match's
//! place on the hit*).
//!
//! The statement hands back, for each hit on the page and only under
//! *Everything*, the text the row is indexed by: a page's or a ticket's
//! `body_text`, a note's body, a pipeline's stored latest run log with the
//! number of its first line. This module cuts it into the places a reader
//! finds again -- a page's sections and comments as the Docs search's marks
//! spell them (`knobas_source::docs::indexed`), a log's lines -- and keeps
//! each sentence or line that holds a typed word, the words flagged. A
//! section's heading and a comment's author are indexed too and sit only in
//! their marks, so a mark that holds a word is quoted as well (#2481). So is a
//! page link's line, once no other place shows the word (#2491): the usual
//! link draws its title, and the sentence around it has quoted it already.
//!
//! Words are matched as the Docs search marks them (`knobas_app::docs`'s
//! `stem`, prototype-6): lowercased, a word over four letters without one
//! `ing`, `es`, `ed` or `s` at its end, at the start of a word, the mark
//! running to the word's end. It is a reader's marking, not the index's
//! stemming: a row Postgres matched through a stem this rule misses has no
//! excerpt. So has a row matched by its title or its key, and the preview says
//! only that there is no passage to quote (#2481).

use knobas_source::docs::indexed::{self, Part};

use crate::types::{Excerpt, Segment};

/// The most excerpts one hit carries: what a preview pane shows without a
/// scroll, and a bound on what a log of matching lines sends.
pub const MAX: usize = 8;

/// The longest excerpt, in characters, before it is cut around its match.
const SPAN: usize = 180;

/// The places in `text` that hold one of `needles`, at most [`MAX`].
///
/// `first_line` is the number of `text`'s first line in a run log, and says
/// the text is one: every line is its own place, `Log line <n>`. Otherwise the
/// text is read for the Docs marks, and the title a source opens the text
/// with is not quoted (it is on screen). `lead` is the place the text before
/// the first section or comment is quoted under: `Description` for a ticket's
/// or a pull request's own text, none for a page's lead or a note (the
/// everything-search decisions, 2026-11-20, D10).
///
/// The excerpt that marks the most distinct typed words comes first, the
/// rest as they stand: the launcher's evidence line quotes the first.
#[must_use]
pub fn excerpts(
    title: &str,
    text: &str,
    first_line: Option<i64>,
    needles: &[String],
    lead: Option<&str>,
) -> Vec<Excerpt> {
    let mut out = read_excerpts(title, text, first_line, needles, lead);
    let stems: Vec<Vec<char>> = needles
        .iter()
        .map(|n| stem(n))
        .filter(|s| !s.is_empty())
        .collect();
    // Stable: a tie keeps the text's order.
    out.sort_by_key(|excerpt| {
        std::cmp::Reverse(stems.iter().filter(|stem| quotes(excerpt, stem)).count())
    });
    out
}

/// [`excerpts`] in the text's order.
fn read_excerpts(
    title: &str,
    text: &str,
    first_line: Option<i64>,
    needles: &[String],
    lead: Option<&str>,
) -> Vec<Excerpt> {
    let stems: Vec<Vec<char>> = needles
        .iter()
        .map(|n| stem(n))
        .filter(|s| !s.is_empty())
        .collect();
    if stems.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    // The marking is passed unmade, so a full list marks no more of the text.
    let keep = |place: Option<String>,
                segments: &dyn Fn() -> Option<Vec<Segment>>,
                out: &mut Vec<Excerpt>| {
        if out.len() >= MAX {
            return;
        }
        let Some(segments) = segments() else {
            return;
        };
        if out
            .iter()
            .any(|e: &Excerpt| e.place == place && e.segments == segments)
        {
            return;
        }
        out.push(Excerpt {
            place,
            segments,
            file: None,
        });
    };
    // **Nothing past the last excerpt is read** (the broad-keys pass,
    // 2026-11-13): `keep` takes no more once the list is full, so the rest of
    // the text can add nothing. One letter under *Everything* fills every
    // hit's list within its first lines, and the page's forty hits carried
    // 800 kB of text that was still cut into sentences to the end.
    if let Some(first) = first_line {
        for (offset, line) in text.lines().enumerate() {
            if out.len() >= MAX {
                break;
            }
            let number = first.saturating_add(i64::try_from(offset).unwrap_or(i64::MAX));
            keep(
                Some(format!("Log line {number}")),
                &|| marked(line.trim(), &stems),
                &mut out,
            );
        }
        return out;
    }
    let read = indexed::read(text);
    for run in read.runs {
        if out.len() >= MAX {
            break;
        }
        match &run.part {
            Part::Lead => {}
            Part::Section(heading) => {
                keep(
                    Some("Heading".to_owned()),
                    &|| marked(heading, &stems),
                    &mut out,
                );
            }
            // The line reads as its own place, so it names none.
            Part::Comment(by) => keep(None, &|| author_line(by, &stems), &mut out),
        }
        let place = match &run.part {
            Part::Lead => lead.map(str::to_owned),
            Part::Section(heading) => Some(heading.clone()),
            Part::Comment(by) if by.is_empty() => Some("Comment".to_owned()),
            Part::Comment(by) => Some(format!("Comment by {by}")),
        };
        let body = match run.part {
            Part::Lead => run
                .text
                .strip_prefix(title)
                .unwrap_or(&run.text)
                .trim()
                .to_owned(),
            _ => run.text,
        };
        for sentence in sentences(&body) {
            if out.len() >= MAX {
                break;
            }
            keep(place.clone(), &|| marked(&sentence, &stems), &mut out);
        }
    }
    if out.len() >= MAX {
        return out;
    }
    // Taken before the first link, so one link's line never silences another:
    // each names a different page.
    let unquoted: Vec<Vec<char>> = stems
        .iter()
        .filter(|stem| !out.iter().any(|excerpt| quotes(excerpt, stem)))
        .cloned()
        .collect();
    for (space, title) in &read.links {
        // The line reads as its own place, so it names none.
        keep(
            None,
            &|| link_line(space, title, &stems, &unquoted),
            &mut out,
        );
    }
    out
}

/// Whether `excerpt` marks a word `stem` starts.
fn quotes(excerpt: &Excerpt, stem: &[char]) -> bool {
    excerpt
        .segments
        .iter()
        .filter(|segment| segment.hit)
        .any(|segment| {
            segment
                .text
                .chars()
                .map(lower)
                .collect::<Vec<_>>()
                .starts_with(stem)
        })
}

/// `Links to <title> in <space>` with the words marked in the title and the
/// space alone; `None` when neither holds a word of `unquoted`. `in <space>`
/// is left out where the line names no space. The rest is this module's
/// wording, which no row is indexed by. Both come from the link line: what the
/// link draws on the page is in the sentence around it, and may differ.
fn link_line(
    space: &str,
    title: &str,
    stems: &[Vec<char>],
    unquoted: &[Vec<char>],
) -> Option<Vec<Segment>> {
    marked(title, unquoted).or_else(|| marked(space, unquoted))?;
    let plain = |text: &str| Segment {
        text: text.to_owned(),
        hit: false,
    };
    let mut segments = vec![plain("Links to ")];
    segments.extend(marked(title, stems).unwrap_or_else(|| vec![plain(title)]));
    if !space.is_empty() {
        segments.push(plain(" in "));
        segments.extend(marked(space, stems).unwrap_or_else(|| vec![plain(space)]));
    }
    Some(segments)
}

/// `Comment by <name>` with the words marked in the name alone; `None` when
/// the name holds none. The rest is this module's wording, which no row is
/// indexed by.
fn author_line(name: &str, stems: &[Vec<char>]) -> Option<Vec<Segment>> {
    let mut segments = marked(name, stems)?;
    segments.insert(
        0,
        Segment {
            text: "Comment by ".to_owned(),
            hit: false,
        },
    );
    Some(segments)
}

/// A needle as a reader matches it: lowercased, and a word longer than four
/// letters without one `ing`, `es`, `ed` or `s` at its end.
fn stem(needle: &str) -> Vec<char> {
    let lower: Vec<char> = needle.trim().chars().map(lower).collect();
    if lower.len() > 4 {
        for suffix in ["ing", "es", "ed", "s"] {
            let suffix: Vec<char> = suffix.chars().collect();
            if lower.ends_with(&suffix) {
                return lower[..lower.len() - suffix.len()].to_vec();
            }
        }
    }
    lower
}

/// One character lowercased to one character, so offsets survive.
fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// A run's sentences: split after `.`, `!` or `?` and at line ends.
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            current.push(c);
            if matches!(c, '.' | '!' | '?') && chars.peek().is_some_and(|n| n.is_whitespace()) {
                out.push(std::mem::take(&mut current).trim().to_owned());
            }
        }
        out.push(current.trim().to_owned());
    }
    out.retain(|s| !s.is_empty());
    out
}

/// `sentence` as segments with every needle that starts a word marked to
/// that word's end, cut to [`SPAN`] around its first mark; `None` when it
/// holds none.
fn marked(sentence: &str, stems: &[Vec<char>]) -> Option<Vec<Segment>> {
    let chars: Vec<char> = sentence.chars().collect();
    let lowered: Vec<char> = chars.iter().copied().map(lower).collect();
    let mut hit = vec![false; chars.len()];
    let mut any = false;
    for stem in stems {
        let mut i = 0;
        while i + stem.len() <= lowered.len() {
            let at_word = i == 0 || !lowered[i - 1].is_alphanumeric();
            if at_word && lowered[i..i + stem.len()] == **stem {
                let mut end = i + stem.len();
                while end < chars.len() && chars[end].is_alphanumeric() {
                    end += 1;
                }
                hit[i..end].iter_mut().for_each(|h| *h = true);
                any = true;
                i = end;
            } else {
                i += 1;
            }
        }
    }
    if !any {
        return None;
    }
    let first = hit.iter().position(|h| *h).unwrap_or(0);
    let (start, lead) = if chars.len() > SPAN && first > 60 {
        let from = chars[..first - 50]
            .iter()
            .rposition(|c| c.is_whitespace())
            .map_or(first - 50, |p| p + 1);
        (from, true)
    } else {
        (0, false)
    };
    let end = (start + SPAN).min(chars.len());
    let mut out: Vec<Segment> = Vec::new();
    if lead {
        out.push(Segment {
            text: "…".to_owned(),
            hit: false,
        });
    }
    for i in start..end {
        match out.last_mut() {
            Some(last) if last.hit == hit[i] => last.text.push(chars[i]),
            _ => out.push(Segment {
                text: chars[i].to_string(),
                hit: hit[i],
            }),
        }
    }
    if end < chars.len() {
        match out.last_mut() {
            Some(last) if !last.hit => last.text.push('…'),
            _ => out.push(Segment {
                text: "…".to_owned(),
                hit: false,
            }),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`super::excerpts`] for a text whose lead names no place.
    fn excerpts(
        title: &str,
        text: &str,
        first_line: Option<i64>,
        needles: &[String],
    ) -> Vec<Excerpt> {
        super::excerpts(title, text, first_line, needles, None)
    }

    fn flat(excerpts: &[Excerpt]) -> Vec<(Option<&str>, String)> {
        excerpts
            .iter()
            .map(|e| {
                (
                    e.place.as_deref(),
                    e.segments
                        .iter()
                        .map(|s| {
                            if s.hit {
                                format!("[{}]", s.text)
                            } else {
                                s.text.clone()
                            }
                        })
                        .collect(),
                )
            })
            .collect()
    }

    fn needles(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_owned()).collect()
    }

    #[test]
    fn a_stemmed_word_is_marked_to_its_end_and_only_at_a_word_start() {
        let out = excerpts(
            "T",
            "T\nThe payouts retried. Prepayout stays.",
            None,
            &needles(&["payout", "retries"]),
        );
        assert_eq!(
            flat(&out),
            vec![(None, "The [payouts] [retried].".to_owned())]
        );
    }

    /// #2481: `fts` indexes a comment's author line, so a row found by that
    /// name alone has to quote it, or the preview has nothing to say.
    #[test]
    fn a_comment_whose_author_holds_the_word_is_quoted_with_the_name_marked() {
        let out = excerpts(
            "T",
            "T\nThe payouts retried.\n\u{1f}Priya Nair\nLooks wrong.",
            None,
            &needles(&["priya"]),
        );
        assert_eq!(
            flat(&out),
            vec![(None, "Comment by [Priya] Nair".to_owned())]
        );
    }

    /// D10: the excerpt that marks the most distinct typed words is first,
    /// the rest in the text's order.
    #[test]
    fn the_excerpt_marking_the_most_words_comes_first_and_ties_keep_their_order() {
        let text = "T\nThe payout waits.\nA retry later.\nThe payout retry fails.\nOne more retry.";
        let out = excerpts("T", text, None, &needles(&["payout", "retry"]));
        assert_eq!(
            flat(&out),
            vec![
                (None, "The [payout] [retry] fails.".to_owned()),
                (None, "The [payout] waits.".to_owned()),
                (None, "A [retry] later.".to_owned()),
                (None, "One more [retry].".to_owned()),
            ]
        );
    }
}
