//! Names found as a picker finds them (the fuzzy-search decisions,
//! 2026-11-19; `docs/decisions/2026-11-19-names-are-found-as-a-picker-finds-them.md`).
//!
//! PostgreSQL matches a name by its words, and a word only from its start, so
//! `proxy` never found `ADProxy` (one word to the parser, `adproxi`) and
//! `mapping service` never found `abcMappingService`. This module holds every
//! name the mirror has in memory and reads typed text against them with
//! frizbee, the matcher LazyVim's completion (blink.cmp) is built on: the
//! names that hold what was typed in one piece (**solid**), then, from four
//! typed letters, the names that hold its letters in order as an abbreviation
//! does (**loose**), and one typo only where nothing else matched.
//!
//! It is the one place that names a frizbee type. The launcher
//! ([`crate::Searcher::with_picker`]), the Docs search and the page filters'
//! `fuzzy_rank` command all read through it, so there is one set of rules.
//!
//! Pure but for [`Picker::reload`], which reads the names (and, once they are
//! whole, the mirror's words) and swaps them in.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use frizbee::{Config, Matcher, Matching, Pattern, PatternConfig};

/// Loose (letters in order) only from this many typed letters, all words
/// together, and only for a word of this many letters and more.
pub const LOOSE_FROM: usize = 4;
/// A word takes one typo from this many letters, and two from
/// [`TWO_TYPOS_FROM`].
pub const TYPO_FROM: usize = 4;
/// A word takes two typos from this many letters.
pub const TWO_TYPOS_FROM: usize = 9;
/// The typo pass runs only when no row is solid and the loose pass kept fewer
/// rows than this, in all.
pub const TYPO_UNDER: usize = 5;
/// A loose row's score is at least this share of the best score its pass
/// gave, solid rows included.
pub const FLOOR: f64 = 0.85;
/// Solid candidates handed on a raw kind.
pub const SOLID_A_KIND: usize = 20;
/// Loose and typo rows a raw kind, the two passes together.
pub const LOOSE_A_KIND: usize = 10;
/// Loose candidates looked at, best first, before a pass stops.
pub const LOOSE_LOOKED_AT: usize = 3_000;

/// How one typed word is matched.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum How {
    /// A plain word: solid in one piece, loose as letters in order.
    Fuzzy,
    /// `'word`, `"a phrase"`, a left-out word, a key: in one piece only.
    Substring,
    /// `^word`: the name's start.
    Prefix,
    /// `word$`: the name's end.
    Suffix,
    /// `^word$`: the whole name.
    Exact,
}

#[derive(Clone, Debug)]
struct Atom {
    needle: String,
    /// The needle lower case: what a business key's value is compared with.
    lowered: String,
    how: How,
    negated: bool,
}

impl Atom {
    fn letters(&self) -> usize {
        self.needle.chars().count()
    }

    /// Whether this word finds `value`, a business key's value (lower
    /// case), as one word is found by its start (#3063): typed whole or
    /// begun, `^word$` whole, never by a piece inside it, loosely or by
    /// its end.
    fn starts_value(&self, value: &str) -> bool {
        match self.how {
            How::Exact => value == self.lowered,
            How::Suffix => false,
            How::Fuzzy | How::Substring | How::Prefix => value.starts_with(&self.lowered),
        }
    }

    /// Read loosely: a plain word of [`LOOSE_FROM`] letters and more.
    fn loose(&self) -> bool {
        self.how == How::Fuzzy && !self.negated && self.letters() >= LOOSE_FROM
    }
}

/// Typed text as the picker reads it (D4): every word on its own, in any
/// order, the grammar's keys already taken out (`ParsedQuery::text`).
#[derive(Clone, Debug)]
pub struct Typed {
    atoms: Vec<Atom>,
    /// The letters of the words not left out.
    letters: usize,
    /// Two words and more, none left out or marked, lower case and joined
    /// by a space: what a business key's value with a space in it begins
    /// (`customer: Smith, John`, #3063).
    joined: Option<String>,
}

/// A token shaped like a key: a ticket's (`PAY-231`), a `#` and digits, or
/// digits alone. Never read loosely (D4 rule 6): `sclpay-4988` found the
/// monitor `scale-payments-staging-49` by a typo.
fn key_shaped(token: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if digits(token) || token.strip_prefix('#').is_some_and(digits) {
        return true;
    }
    token.rsplit_once('-').is_some_and(|(project, number)| {
        digits(number)
            && project
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
            && project.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

impl Typed {
    /// `text` read as words, or `None` where the picker answers nothing: a
    /// text with the word `or` (PostgreSQL answers it, D4 rule 7), or one
    /// with no word to look for.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut atoms = Vec::new();
        for token in crate::query::tokenize(text) {
            if token.eq_ignore_ascii_case("or") {
                return None;
            }
            let mut rest = token.as_str();
            let negated = rest.starts_with('-') || rest.starts_with('!');
            if negated {
                rest = &rest[1..];
            }
            let (needle, how) = if rest.starts_with('"') {
                (rest.trim_matches('"').to_owned(), How::Substring)
            } else {
                let prefix = rest.starts_with('^');
                let piece = !prefix && rest.starts_with('\'');
                if prefix || piece {
                    rest = &rest[1..];
                }
                let suffix = rest.len() > 1 && rest.ends_with('$');
                if suffix {
                    rest = &rest[..rest.len() - 1];
                }
                let how = match (prefix, suffix, piece) {
                    (true, true, _) => How::Exact,
                    (true, false, _) => How::Prefix,
                    (false, true, _) => How::Suffix,
                    (false, false, true) => How::Substring,
                    // Fuzzing a negated word leaves out far more than a
                    // person expects: frizbee, fzf and nucleo read it whole.
                    _ if negated => How::Substring,
                    _ if key_shaped(rest) => How::Substring,
                    _ => How::Fuzzy,
                };
                (rest.to_owned(), how)
            };
            if !needle.is_empty() {
                atoms.push(Atom {
                    lowered: needle.to_lowercase(),
                    needle,
                    how,
                    negated,
                });
            }
        }
        let letters = atoms
            .iter()
            .filter(|atom| !atom.negated)
            .map(Atom::letters)
            .sum();
        let joined = (atoms.len() > 1
            && atoms
                .iter()
                .all(|atom| !atom.negated && matches!(atom.how, How::Fuzzy | How::Substring)))
        .then(|| {
            atoms
                .iter()
                .map(|atom| atom.lowered.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        });
        (letters > 0).then_some(Self {
            atoms,
            letters,
            joined,
        })
    }

    /// The letters typed, the words left out not counted.
    #[must_use]
    pub fn letters(&self) -> usize {
        self.letters
    }

    fn positive(&self) -> impl Iterator<Item = &Atom> {
        self.atoms.iter().filter(|atom| !atom.negated)
    }

    /// The patterns of one pass: each plain word as `fuzzy` says when it is
    /// read loosely and in one piece when not, the operator words as typed.
    fn patterns(&self, fuzzy: Option<Typos>) -> Vec<Pattern> {
        self.atoms.iter().map(|atom| pattern(atom, fuzzy)).collect()
    }

    /// Whether `title` holds every word in one piece (D5's solid), and for a
    /// text of two or three letters each word at a word's start somewhere in
    /// it, unless `anywhere`.
    fn solid_fit(&self, title: &str, anywhere: bool) -> bool {
        anywhere
            || self.letters >= LOOSE_FROM
            || self
                .positive()
                .all(|atom| starts_a_word(title, &atom.needle))
    }

    /// Whether the launcher counts `title` **named** by what was typed: the
    /// solid patterns match it (D6), at a word's start for two or three
    /// letters. Under two letters nothing is.
    #[must_use]
    pub fn names(&self, title: &str) -> bool {
        if self.letters < 2 {
            return false;
        }
        let mut matcher = Matcher::from_patterns(&self.patterns(None), &Config::default());
        let Some(keys) = crate::business_key::title_keys(title) else {
            return matcher.match_one(title, 0).is_some() && self.solid_fit(title, false);
        };
        (matcher.match_one(&keys.bare, 0).is_some()
            && self.solid_fit(&keys.bare, false)
            && !self.leaves_out(&keys.values))
            || self.value_fit(&keys.bare, &keys.values).is_some()
    }

    /// Whether a word left out begins one of `values` (#3063).
    fn leaves_out<V: AsRef<str>>(&self, values: &[V]) -> bool {
        self.atoms.iter().any(|atom| {
            atom.negated && values.iter().any(|value| atom.starts_value(value.as_ref()))
        })
    }

    /// A name found by a business key's value (#3063): at least one typed
    /// word begins one of `values`, every other word is in `bare` (the
    /// name with its values taken out) as the solid pass reads it, and no
    /// word left out is in either. Its score: each value's word scored
    /// against the value alone, and the other words against `bare`.
    fn value_fit<V: AsRef<str>>(&self, bare: &str, values: &[V]) -> Option<u16> {
        if values.is_empty() || self.leaves_out(values) {
            return None;
        }
        // The words typed together begin one value: a value with a space.
        if let Some(joined) = &self.joined
            && values
                .iter()
                .any(|value| value.as_ref().starts_with(joined.as_str()))
        {
            return Some(u16::try_from(16 * (self.letters + 1)).unwrap_or(u16::MAX));
        }
        let config = Config::default();
        let mut score: u16 = 0;
        let mut by_value = false;
        let mut rest: Vec<&Atom> = Vec::new();
        for atom in self.positive() {
            match values
                .iter()
                .map(AsRef::as_ref)
                .find(|value| atom.starts_value(value))
            {
                Some(value) => {
                    by_value = true;
                    let mut one = Matcher::from_patterns(&[pattern(atom, None)], &config);
                    let found = one.match_one(value, 0).map_or(0, |found| found.score);
                    score = score.saturating_add(found);
                }
                None => rest.push(atom),
            }
        }
        if !by_value {
            return None;
        }
        if !rest.is_empty() {
            let patterns: Vec<Pattern> = rest.iter().map(|atom| pattern(atom, None)).collect();
            let mut matcher = Matcher::from_patterns(&patterns, &config);
            let found = matcher.match_one(bare, 0)?;
            if self.letters < LOOSE_FROM
                && !rest.iter().all(|atom| starts_a_word(bare, &atom.needle))
            {
                return None;
            }
            score = score.saturating_add(found.score);
        }
        // A word left out is in `bare` nowhere.
        for atom in self.atoms.iter().filter(|atom| atom.negated) {
            let held = Atom {
                negated: false,
                ..atom.clone()
            };
            let mut matcher = Matcher::from_patterns(&[pattern(&held, None)], &config);
            if matcher.match_one(bare, 0).is_some() {
                return None;
            }
        }
        Some(score)
    }

    /// The matched letters of `title` as pairs of start and end in UTF-16
    /// code units, ascending and never overlapping (D9): for a solid row the
    /// solid patterns' places, for a `loose` row each word's letters as the
    /// loose rules placed them (no typo first, then the typos allowed). None
    /// where nothing fits.
    #[must_use]
    pub fn marks(&self, title: &str, loose: bool) -> Vec<u32> {
        let mut at: Vec<u32> = Vec::new();
        if loose {
            for typos in [Typos::None, Typos::Allowed] {
                at.clear();
                let placed = self.positive().all(|atom| {
                    let mut one =
                        Matcher::from_patterns(&[pattern(atom, Some(typos))], &Config::default());
                    one.match_one_indices(title, 0).is_some_and(|found| {
                        at.extend(found.indices);
                        true
                    })
                });
                if placed {
                    break;
                }
                at.clear();
            }
        } else if self.names(title) {
            let mut matcher = Matcher::from_patterns(&self.patterns(None), &Config::default());
            if let Some(found) = matcher.match_one_indices(title, 0) {
                at = found.indices;
            }
        }
        utf16_runs(title, &at)
    }
}

/// Whether a pass reads loose words with typos.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Typos {
    None,
    Allowed,
}

/// The typos a word of `letters` may have where typos are allowed (D5).
fn typos_of(letters: usize) -> u16 {
    if letters < TYPO_FROM {
        0
    } else if letters < TWO_TYPOS_FROM {
        1
    } else {
        2
    }
}

/// One word's pattern: in one piece unless `fuzzy` asks for the loose
/// reading of a word that has one ([`Atom::loose`]).
fn pattern(atom: &Atom, fuzzy: Option<Typos>) -> Pattern {
    let matching = match atom.how {
        How::Fuzzy if fuzzy.is_some() && atom.loose() => Matching::Fuzzy,
        How::Fuzzy | How::Substring => Matching::Substring,
        How::Prefix => Matching::Prefix,
        How::Suffix => Matching::Suffix,
        How::Exact => Matching::Exact,
    };
    let typos = match fuzzy {
        Some(Typos::Allowed) if matching == Matching::Fuzzy => typos_of(atom.letters()),
        _ => 0,
    };
    Pattern::new(
        &atom.needle,
        PatternConfig::default()
            .matching(Some(matching))
            .max_typos(Some(typos)),
    )
    .negated(atom.negated)
}

/// Whether a word starts at byte `at` of `text` (D5): at its first character,
/// after anything that is not a letter or digit, at a capital after a small
/// letter, where a digit meets a letter, and at the last capital of a run
/// before a small letter (`ADProxy`'s `P`).
fn word_start(text: &str, at: usize) -> bool {
    let Some(prev) = text[..at].chars().next_back() else {
        return true;
    };
    let mut after = text[at..].chars();
    let Some(cur) = after.next() else {
        return false;
    };
    if !prev.is_alphanumeric() {
        return true;
    }
    if prev.is_lowercase() && cur.is_uppercase() {
        return true;
    }
    if (prev.is_alphabetic() && cur.is_numeric()) || (prev.is_numeric() && cur.is_alphabetic()) {
        return true;
    }
    prev.is_uppercase() && cur.is_uppercase() && after.next().is_some_and(char::is_lowercase)
}

/// Whether `needle` sits in `text` at a word's start somewhere, ignoring case
/// unless it holds a capital (smart case). Every place it occurs is looked
/// at: frizbee reports the one it scored best.
fn starts_a_word(text: &str, needle: &str) -> bool {
    let exact = needle.chars().any(char::is_uppercase);
    // ASCII, the usual case, without a lower-cased copy of every name: `pr`
    // is solid in thousands of names, and each is looked at here.
    if text.is_ascii() && needle.is_ascii() {
        let (hay, pin) = (text.as_bytes(), needle.as_bytes());
        if pin.is_empty() || pin.len() > hay.len() {
            return false;
        }
        return (0..=hay.len() - pin.len()).any(|at| {
            let here = &hay[at..at + pin.len()];
            (if exact {
                here == pin
            } else {
                here.eq_ignore_ascii_case(pin)
            }) && word_start(text, at)
        });
    }
    let (hay, pin) = if exact {
        (text.to_owned(), needle.to_owned())
    } else {
        (text.to_lowercase(), needle.to_lowercase())
    };
    // A letter whose small form is longer would put the offsets off: such a
    // name is read as it stands.
    if hay.len() != text.len() {
        return text.contains(needle);
    }
    let mut from = 0;
    while let Some(at) = hay[from..].find(&pin) {
        if word_start(text, from + at) {
            return true;
        }
        from += at + hay[from + at..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// Whether the letters at `starts` (bytes of character starts, ascending)
/// sit in `text` as an abbreviation does (D5 rules 3 and 4): the first at a
/// word's start, and every stretch skipped either inside one word, or the
/// rest of a word and then only spaces and signs up to the next, and then
/// only where the word left behind gave two letters at least; never over a
/// line break, which parts the texts of one row (#2974).
fn shaped(text: &str, starts: &[usize]) -> bool {
    let Some(&first) = starts.first() else {
        return false;
    };
    if !word_start(text, first) {
        return false;
    }
    // The letters placed in the word being read, since the last step to
    // another word.
    let mut piece = 1;
    for pair in starts.windows(2) {
        let end = pair[0] + text[pair[0]..].chars().next().map_or(1, char::len_utf8);
        if end >= pair[1] {
            piece += 1;
            continue;
        }
        let skipped = &text[end..pair[1]];
        // A line break parts two texts a row is matched by, its cells
        // (#2974): no loose match steps over one.
        if skipped.contains('\n') {
            return false;
        }
        match skipped.find(char::is_whitespace) {
            None => piece += 1,
            Some(space) => {
                if piece < 2 || skipped[space..].chars().any(char::is_alphanumeric) {
                    return false;
                }
                piece = 1;
            }
        }
    }
    true
}

/// Frizbee's positions (bytes, any order, a multi-byte character's every
/// byte) as the character starts they hold, ascending.
fn char_starts(text: &str, indices: &[u32]) -> Vec<usize> {
    let mut starts: Vec<usize> = indices
        .iter()
        .map(|&at| at as usize)
        .filter(|&at| at < text.len() && text.is_char_boundary(at))
        .collect();
    starts.sort_unstable();
    starts.dedup();
    starts
}

/// Byte positions as runs of `[start, end)` in UTF-16 code units, flattened.
fn utf16_runs(text: &str, indices: &[u32]) -> Vec<u32> {
    let starts = char_starts(text, indices);
    let mut runs: Vec<u32> = Vec::new();
    let mut next = starts.iter().peekable();
    let mut unit: u32 = 0;
    for (at, ch) in text.char_indices() {
        let width = u32::try_from(ch.len_utf16()).unwrap_or(2);
        if next.peek().is_some_and(|&&s| s == at) {
            next.next();
            match runs.last_mut() {
                Some(end) if *end == unit => *end = unit + width,
                _ => {
                    runs.push(unit);
                    runs.push(unit + width);
                }
            }
        }
        unit += width;
    }
    runs
}

/// What a row is worth to the launcher's merge (D5): `score` over sixteen a
/// letter typed, one at most. A loose or typo row carries it less one, so
/// every solid row is above every loose one and the sign tells them apart:
/// below zero always, so a loose fit that reaches the cap (`paysched` scores
/// 136 over eight letters) is never read as a solid row of rank zero.
#[allow(clippy::cast_precision_loss)]
fn worth(score: u16, letters: usize, loose: bool) -> f32 {
    let rank = (f32::from(score) / (16.0 * letters.max(1) as f32)).min(1.0);
    if loose {
        (rank - 1.0).min(-LOOSE_BELOW)
    } else {
        rank
    }
}

/// How far under zero a loose row's worth is at its best.
const LOOSE_BELOW: f32 = 1.0 / 1024.0;

/// How [`pick_over`] keeps rows: the caps a kind, and whether a text of one
/// to three letters is kept anywhere in a name (a page's own list, D12) or
/// only at a word's start (the launcher, where ten rows a kind are all
/// there is).
struct Rules {
    solid_a_kind: usize,
    loose_a_kind: usize,
    anywhere: bool,
}

/// One row the rules kept: its index in the list read, its score, whether it
/// is loose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Kept {
    index: u32,
    score: u16,
    loose: bool,
}

/// D5 over `titles`: the solid rows, then the loose, then one typo, each kind
/// (`kind_of`) capped, the rows `keep` refuses left out before any cap.
/// `values` is empty, or beside `titles` each name's business keys' values
/// (#3063), which `titles` holds without: a row is solid too where a typed
/// word begins one of its values and the other words are in its title
/// ([`Typed::value_fit`]), and a value is read neither loosely nor with a
/// typo.
fn pick_over(
    typed: &Typed,
    titles: &[String],
    values: &[Box<[Box<str>]>],
    kind_of: &dyn Fn(usize) -> usize,
    keep: &dyn Fn(usize) -> bool,
    rules: &Rules,
) -> Vec<Kept> {
    let mut out: Vec<Kept> = Vec::new();
    if typed.letters < 2 && !rules.anywhere {
        return out;
    }
    let config = Config::default();
    let mut solid_of: HashMap<usize, usize> = HashMap::new();
    let mut is_solid = vec![false; titles.len()];
    let mut solid = 0_usize;

    let values_of = |index: usize| values.get(index).map_or(&[][..], |held| &held[..]);
    let mut matcher = Matcher::from_patterns(&typed.patterns(None), &config);
    let mut found_solid: Vec<(u32, u16)> = Vec::new();
    for found in matcher.match_list(titles) {
        let index = found.index as usize;
        if !keep(index)
            || !typed.solid_fit(&titles[index], rules.anywhere)
            || typed.leaves_out(values_of(index))
        {
            continue;
        }
        is_solid[index] = true;
        found_solid.push((found.index, found.score));
    }
    // The names a typed word finds by a business key's value, among the
    // frizbee's rows by score, the newest first among equal ones.
    let by_value = found_solid.len();
    for (index, held) in values.iter().enumerate() {
        if held.is_empty() || is_solid[index] || !keep(index) {
            continue;
        }
        if let Some(score) = typed.value_fit(&titles[index], held) {
            is_solid[index] = true;
            found_solid.push((u32::try_from(index).unwrap_or(u32::MAX), score));
        }
    }
    if found_solid.len() > by_value {
        found_solid.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    }
    for (index, score) in found_solid {
        solid += 1;
        let held = solid_of.entry(kind_of(index as usize)).or_default();
        if *held < rules.solid_a_kind {
            *held += 1;
            out.push(Kept {
                index,
                score,
                loose: false,
            });
        }
    }

    let fuzzy: Vec<&Atom> = typed.atoms.iter().filter(|atom| atom.loose()).collect();
    if typed.letters < LOOSE_FROM || fuzzy.is_empty() {
        return out;
    }
    let mut loose_of: HashMap<usize, usize> = HashMap::new();
    let mut taken = vec![false; titles.len()];
    let mut loose_kept = 0_usize;
    for typos in [Typos::None, Typos::Allowed] {
        if typos == Typos::Allowed && (solid > 0 || loose_kept >= TYPO_UNDER) {
            break;
        }
        let mut matcher = Matcher::from_patterns(&typed.patterns(Some(typos)), &config);
        let found = matcher.match_list(titles);
        let Some(best) = found.first().map(|m| f64::from(m.score)) else {
            continue;
        };
        let mut singles: Vec<(Matcher, usize)> = fuzzy
            .iter()
            .map(|atom| {
                let wanted = match typos {
                    Typos::None => atom.letters(),
                    Typos::Allowed => atom.letters() - usize::from(typos_of(atom.letters())),
                };
                (
                    Matcher::from_patterns(&[pattern(atom, Some(typos))], &config),
                    wanted,
                )
            })
            .collect();
        let mut looked = 0_usize;
        for m in found {
            let index = m.index as usize;
            // Sorted best first: past the floor, every row after is too.
            if f64::from(m.score) < best * FLOOR {
                break;
            }
            if is_solid[index] || taken[index] || !keep(index) || typed.leaves_out(values_of(index))
            {
                continue;
            }
            looked += 1;
            if looked > LOOSE_LOOKED_AT {
                break;
            }
            let title = &titles[index];
            // Every typed letter placed, less the typos allowed (frizbee
            // scores the best local alignment, which may leave letters out
            // even with no typo allowed: `adprx` scored 62 on "Harden auth
            // [pr]o[x]y"), and placed as an abbreviation is.
            let fits = singles.iter_mut().all(|(single, wanted)| {
                single
                    .match_one_indices(title.as_str(), 0)
                    .is_some_and(|placed| {
                        let starts = char_starts(title, &placed.indices);
                        starts.len() >= *wanted && shaped(title, &starts)
                    })
            });
            if !fits {
                continue;
            }
            let held = loose_of.entry(kind_of(index)).or_default();
            if *held < rules.loose_a_kind {
                *held += 1;
                taken[index] = true;
                if typos == Typos::None {
                    loose_kept += 1;
                }
                out.push(Kept {
                    index: m.index,
                    score: m.score,
                    loose: true,
                });
            }
        }
    }
    out
}

/// What the mirror's words make of a typed text (D10): the asks the launcher
/// and the Docs search make beside the text as typed, under *Everything*.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WordReading {
    /// The text with each word nobody wrote read as the nearest word somebody
    /// did, or as two written words side by side (`"auth proxy"`): asked only
    /// where the text as typed found nothing. `None` where no word changed.
    pub corrected: Option<String>,
    /// The second ask: for each written word of four letters and more, the
    /// longer words that hold it past their start, each in a branch of the
    /// typed words with it in place of every typed word it holds, the
    /// branches joined by `or`. `None` where there is none.
    pub parts: Option<String>,
}

/// Longer words a written word brings, at most.
pub const PARTS_A_WORD: usize = 3;
/// Branches a second ask holds, at most.
pub const PARTS_BRANCHES: usize = 4;

fn holds_word(words: &[String], word: &str) -> bool {
    words
        .binary_search_by(|held| held.as_str().cmp(word))
        .is_ok()
}

fn begins_a_word(words: &[String], start: &str) -> bool {
    let at = words.partition_point(|held| held.as_str() < start);
    words.get(at).is_some_and(|held| held.starts_with(start))
}

/// A token the word list reads: letters and digits only, no operator, not
/// quoted, not left out, not a key, four letters and more.
fn plain_word(token: &str) -> bool {
    token.chars().count() >= LOOSE_FROM
        && token.chars().all(char::is_alphanumeric)
        && !key_shaped(token)
}

/// The nearest written word to `typed` (D10): frizbee's fuzzy match over the
/// list with D5's typo budget, among words whose length is within that
/// budget of the typed word's, best score first.
fn nearest(words: &[String], typed: &str) -> Option<String> {
    let letters = typed.chars().count();
    let allowed = typos_of(letters);
    if allowed == 0 {
        return None;
    }
    let pattern = Pattern::new(
        typed,
        PatternConfig::default()
            .matching(Some(Matching::Fuzzy))
            .max_typos(Some(allowed)),
    );
    let mut matcher = Matcher::from_patterns(&[pattern], &Config::default());
    matcher
        .match_list(words)
        .into_iter()
        .map(|found| &words[found.index as usize])
        .find(|word| word.chars().count().abs_diff(letters) <= usize::from(allowed))
        .cloned()
}

/// `typed` split at the first place where both halves are written words of
/// three letters and more, as a phrase.
fn split(words: &[String], typed: &str) -> Option<String> {
    let starts: Vec<usize> = typed.char_indices().map(|(at, _)| at).collect();
    (3..starts.len().saturating_sub(2)).find_map(|cut| {
        let (left, right) = typed.split_at(starts[cut]);
        (holds_word(words, left) && holds_word(words, right)).then(|| format!("\"{left} {right}\""))
    })
}

/// The longer words that hold `word` past their start, best first by
/// frizbee's substring score, at most [`PARTS_A_WORD`].
fn longer(words: &[String], word: &str) -> Vec<String> {
    let pattern = Pattern::new(
        word,
        PatternConfig::default().matching(Some(Matching::Substring)),
    );
    let mut matcher = Matcher::from_patterns(&[pattern], &Config::default());
    matcher
        .match_list(words)
        .into_iter()
        .map(|found| &words[found.index as usize])
        .filter(|held| !held.starts_with(word))
        .take(PARTS_A_WORD)
        .cloned()
        .collect()
}

/// [`Picker::reading`] over a list handed in, for a test.
#[must_use]
pub fn read_words(words: &[String], text: &str, last_growing: bool) -> WordReading {
    if words.is_empty() {
        return WordReading::default();
    }
    let tokens = crate::query::tokenize(text);
    if tokens.is_empty() || tokens.iter().any(|token| token.eq_ignore_ascii_case("or")) {
        return WordReading::default();
    }
    let last = tokens.len() - 1;
    let lowered: Vec<Option<String>> = tokens
        .iter()
        .map(|token| plain_word(token).then(|| token.to_lowercase()))
        .collect();

    // A word nobody wrote.
    let mut changed = false;
    let corrected: Vec<String> = tokens
        .iter()
        .zip(&lowered)
        .enumerate()
        .map(|(at, (token, word))| {
            let Some(word) = word else {
                return token.clone();
            };
            if holds_word(words, word) || (at == last && last_growing && begins_a_word(words, word))
            {
                return token.clone();
            }
            match nearest(words, word).or_else(|| split(words, word)) {
                Some(read) => {
                    changed = true;
                    read
                }
                None => token.clone(),
            }
        })
        .collect();

    // A written word that is part of longer words.
    let mut branches: Vec<String> = Vec::new();
    'words: for word in lowered.iter().flatten() {
        if !holds_word(words, word) {
            continue;
        }
        for long in longer(words, word) {
            let mut branch: Vec<String> = Vec::new();
            for (token, typed) in tokens.iter().zip(&lowered) {
                let put = match typed {
                    Some(typed) if long.contains(typed.as_str()) => long.clone(),
                    _ => token.clone(),
                };
                if !branch.contains(&put) {
                    branch.push(put);
                }
            }
            let branch = branch.join(" ");
            if !branches.contains(&branch) {
                branches.push(branch);
            }
            if branches.len() == PARTS_BRANCHES {
                break 'words;
            }
        }
    }
    WordReading {
        corrected: changed.then(|| corrected.join(" ")),
        parts: (!branches.is_empty()).then(|| branches.join(" or ")),
    }
}

/// One name the picker chose for the launcher: its entity and what it is
/// worth to the merge (negative for a loose or typo row).
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub entity_id: String,
    pub rank: f32,
}

/// The names chosen for one typed text (D5): at most [`SOLID_A_KIND`] solid
/// and [`LOOSE_A_KIND`] loose rows of each raw kind, best first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picked {
    pub rows: Vec<Pick>,
}

impl Picked {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The ids, for the statement that reads the rows (D8).
    #[must_use]
    pub fn ids(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.entity_id.clone()).collect()
    }

    /// The ranks, beside [`Self::ids`].
    #[must_use]
    pub fn ranks(&self) -> Vec<f32> {
        self.rows.iter().map(|row| row.rank).collect()
    }
}

/// What a pick is narrowed by before any kind is cut: the sources a chip or
/// `source:` asked for, all where empty (D6).
#[derive(Clone, Debug, Default)]
pub struct Limits {
    pub sources: Vec<String>,
}

/// One row of a list ranked by [`rank`] (D12): its index in the list handed
/// in, whether it is loose, and its marks as [`Typed::marks`] gives them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranked {
    pub index: u32,
    pub loose: bool,
    pub marks: Vec<u32>,
}

/// D4 and D5 over a list a page holds (D12), best first: solid rows, then at
/// most [`LOOSE_A_KIND`] loose ones. Unlike the launcher's names, a text of
/// one to three letters keeps a row that holds it anywhere, as the page
/// filters always have. Nothing for a text the picker reads as nothing.
#[must_use]
pub fn rank(text: &str, haystacks: &[String]) -> Vec<Ranked> {
    let Some(typed) = Typed::read(text) else {
        return Vec::new();
    };
    let rules = Rules {
        solid_a_kind: usize::MAX,
        loose_a_kind: LOOSE_A_KIND,
        anywhere: true,
    };
    pick_over(&typed, haystacks, &[], &|_| 0, &|_| true, &rules)
        .into_iter()
        .map(|kept| Ranked {
            index: kept.index,
            loose: kept.loose,
            marks: typed.marks(&haystacks[kept.index as usize], kept.loose),
        })
        .collect()
}

/// Lists a page hands over once and ranks by what is typed afterwards (ux31,
/// the API explorer's filter, section 6): a key then sends only its text,
/// not the 400 kB of a 5,000-operation spec's texts that [`rank`] would be
/// sent each time. At most [`HeldLists::BOUND`] are held, the least lately
/// used dropped first; a dropped list answers `None` and the page holds it
/// again.
#[derive(Debug, Default)]
pub struct HeldLists {
    /// The lists, the least lately used first.
    lists: Vec<(String, Arc<Vec<String>>)>,
}

impl HeldLists {
    /// How many lists are held at once: enough for every mounted kept page to
    /// hold its own local filter without evicting another (#2520).
    pub const BOUND: usize = 32;

    /// Holds `haystacks` as list `id`, in place of any list of that id.
    pub fn hold(&mut self, id: String, haystacks: Vec<String>) {
        self.lists.retain(|(held, _)| *held != id);
        self.lists.push((id, Arc::new(haystacks)));
        while self.lists.len() > Self::BOUND {
            self.lists.remove(0);
        }
    }

    /// List `id`'s texts, now the most lately used; `None` where it is not
    /// held (never, or dropped past the bound).
    pub fn take(&mut self, id: &str) -> Option<Arc<Vec<String>>> {
        let at = self.lists.iter().position(|(held, _)| held == id)?;
        let entry = self.lists.remove(at);
        let texts = Arc::clone(&entry.1);
        self.lists.push(entry);
        Some(texts)
    }

    /// Drops list `id`.
    pub fn drop_list(&mut self, id: &str) {
        self.lists.retain(|(held, _)| held != id);
    }

    /// How many lists are held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lists.len()
    }

    /// Whether no list is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lists.is_empty()
    }
}

/// [`rank`] over list `id` of `held`: what [`rank`] answers for the same
/// texts, or `None` where the list is not held. The ranking runs outside any
/// lock the caller holds on `held`, over the list's own texts.
pub fn rank_held(held: &std::sync::Mutex<HeldLists>, id: &str, text: &str) -> Option<Vec<Ranked>> {
    let texts = held
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take(id)?;
    Some(rank(text, &texts))
}

/// The names held: parallel to `titles`, which frizbee reads, one record a
/// row, newest first (`item_updated_at` descending, nulls last, then the
/// id, [`newest_first`]), so frizbee's order among equal scores is the
/// newest first.
#[derive(Clone, Default)]
struct Names {
    /// Each row's title, a business key's values taken out ([`named`]).
    titles: Vec<String>,
    /// Each row's business keys' values, lower case: none for most rows
    /// (#3063).
    values: Vec<Box<[Box<str>]>>,
    ids: Vec<String>,
    /// Each row's kind, an index into `kinds`.
    kind: Vec<u16>,
    kinds: Vec<Arc<str>>,
    source: Vec<Arc<str>>,
    /// Each row's date, which places it in the order (#3053).
    dates: Vec<Option<chrono::DateTime<chrono::Utc>>>,
    /// The sources the rows are of, each once: what a row read again shares.
    sources: Vec<Arc<str>>,
}

impl Names {
    /// Where the row `(date, id)` is, or would be, in the order.
    fn place(&self, date: Option<chrono::DateTime<chrono::Utc>>, id: &str) -> usize {
        let (dates, ids) = (&self.dates, &self.ids);
        let mut low = 0;
        let mut high = ids.len();
        while low < high {
            let middle = low + (high - low) / 2;
            if newest_first((dates[middle], &ids[middle]), (date, id)) == std::cmp::Ordering::Less {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }

    /// The index of `kind`, numbered on where it is new.
    fn kind_index(&mut self, kind: &str) -> u16 {
        if let Some(index) = self.kinds.iter().position(|held| **held == *kind) {
            return u16::try_from(index).unwrap_or(u16::MAX);
        }
        self.kinds.push(Arc::from(kind));
        u16::try_from(self.kinds.len() - 1).unwrap_or(u16::MAX)
    }

    /// Hold `row` last, its business keys' values taken out of its title
    /// ([`named`]): rows pushed in the order of [`newest_first`].
    fn push(&mut self, row: NameRow) {
        let kind = self.kind_index(&row.kind);
        let source = self.source_of(&row.source_id);
        let (title, values) = named(row.title);
        self.ids.push(row.entity_id);
        self.kind.push(kind);
        self.source.push(source);
        self.titles.push(title);
        self.values.push(values);
        self.dates.push(row.item_updated_at);
    }

    /// `source`, shared with the rows already of it.
    fn source_of(&mut self, source: &str) -> Arc<str> {
        if let Some(held) = self.sources.iter().find(|held| ***held == *source) {
            return Arc::clone(held);
        }
        let source: Arc<str> = Arc::from(source);
        self.sources.push(Arc::clone(&source));
        source
    }
}

/// The names' order: the newest first, a row without a date after every
/// row with one, then the id.
fn newest_first(
    a: (Option<chrono::DateTime<chrono::Utc>>, &str),
    b: (Option<chrono::DateTime<chrono::Utc>>, &str),
) -> std::cmp::Ordering {
    match (a.0, b.0) {
        (Some(x), Some(y)) => y.cmp(&x).then_with(|| a.1.cmp(b.1)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.1.cmp(b.1),
    }
}

/// What a [`Picker`] holds between reloads.
#[derive(Clone, Default)]
struct Held {
    names: Names,
    /// The words the mirror holds, sorted (D10): empty until the words'
    /// fill has marked them whole.
    words: Vec<String>,
    /// The projects the tickets held are numbered under, read off their ids
    /// (`crate::typed_key`): what makes `pay 123` the key `PAY-123`.
    projects: crate::typed_key::Projects,
    /// The snapshot the names were read in (`pg_current_snapshot()`, as
    /// text): the next reload reads the items changed since (#3053).
    /// `None` until a read, and for a picker a test filled.
    seen: Option<String>,
    /// The word list's mark as `words` were read: which transaction marked
    /// it whole (`sync.word_whole`'s `xmin`, as text), `None` where it was
    /// not whole. A list emptied and read again (`0116`'s flip, `0118`) is
    /// marked anew, and a reload that finds another mark reads whole, so no
    /// word the list lost stays held.
    words_mark: Option<String>,
}

impl Held {
    fn new(
        names: Names,
        words: Vec<String>,
        seen: Option<String>,
        words_mark: Option<String>,
    ) -> Self {
        let projects = projects_of(&names);
        Self {
            names,
            words,
            projects,
            seen,
            words_mark,
        }
    }
}

/// The projects `names`' tickets are numbered under.
fn projects_of(names: &Names) -> crate::typed_key::Projects {
    crate::typed_key::Projects::of_ids(
        names
            .ids
            .iter()
            .zip(&names.kind)
            .filter(|(_, kind)| *names.kinds[usize::from(**kind)] == *"ticket")
            .map(|(id, _)| id.as_str()),
    )
}

/// What one reload read: logged as the fills log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// The names held after it.
    pub names: usize,
    /// The words held after it.
    pub words: usize,
    /// The items it read: every one where it read the mirror whole, else
    /// those changed since the reload before (#3053).
    pub read: usize,
    pub millis: u64,
}

/// Every name of the mirror, held in memory and read by frizbee (D2, D3).
///
/// A cheap clone: everything is behind one `Arc`. [`Self::default`] holds
/// nothing and answers nothing, which is what a searcher without one does
/// too. [`Self::reload`] builds the whole names aside and swaps them in, so
/// a search never waits on a whole read; the items a run changed it merges
/// in place, and a search waits for that merge, a few milliseconds.
#[derive(Clone, Default)]
pub struct Picker {
    held: Arc<RwLock<Arc<Held>>>,
    /// The projects read on their own, ahead of the names (ux26): `None`
    /// until [`Self::projects_read`] has read them. What [`Self::projects`]
    /// answers until the first reload lands.
    early: Arc<RwLock<Option<crate::typed_key::Projects>>>,
    /// A reload runs; a request meanwhile sets [`Self::again`].
    running: Arc<AtomicBool>,
    again: Arc<AtomicBool>,
}

impl std::fmt::Debug for Picker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let held = self.held();
        f.debug_struct("Picker")
            .field("names", &held.names.titles.len())
            .field("words", &held.words.len())
            .finish()
    }
}

/// Clears `running` when a reload ends, however it ends.
struct Running<'a>(&'a AtomicBool);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Picker {
    fn held(&self) -> Arc<Held> {
        match self.held.read() {
            Ok(held) => Arc::clone(&held),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    /// Whether any name is held: a picker that holds none answers as none.
    #[must_use]
    pub fn holds_names(&self) -> bool {
        !self.held().names.titles.is_empty()
    }

    /// Read every name of the mirror and its words, and swap them in (D3);
    /// once they are held, read only the items changed since the last read
    /// and merge them in (#3053, migration `0115`, ADR-0070), every name
    /// again where that is the cheaper or the only exact way (the words
    /// newly whole, more than 20,000 changed items, a changed item not where
    /// it was held). The changes read are then deleted: one picker reads a
    /// database's changes, the app's.
    ///
    /// A request while a reload runs is kept and runs once after it: this
    /// call then returns at once with `None`, and the running one reads
    /// again before it returns.
    ///
    /// # Errors
    ///
    /// [`sqlx::Error`] if a read fails; what was held stays.
    pub async fn reload(&self, pool: &sqlx::PgPool) -> Result<Option<Loaded>, sqlx::Error> {
        self.again.store(true, Ordering::SeqCst);
        if self
            .running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(None);
        }
        let _running = Running(&self.running);
        // The projects first, on their own (ux26): one short read, so a key
        // typed as `pay123` reads as `PAY-123` from the first search after a
        // start, not only once every name is read. Failing, the names' read
        // below brings them.
        let _ = self.projects_read(pool).await;
        let mut loaded = Loaded::default();
        while self.again.swap(false, Ordering::SeqCst) {
            let started = Instant::now();
            // The items changed since the last read where there was one
            // (#3053), the whole mirror where there was none or the changes
            // say to read it whole.
            let current = self.held();
            let changes = match &current.seen {
                Some(seen) => load_changed(pool, &current, seen).await?,
                None => None,
            };
            drop(current);
            let merged = changes.and_then(|changes| {
                let read = changes.read;
                self.merge(changes)
                    .map(|(names, words)| (names, words, read))
            });
            let (names, words, read, seen) = match merged {
                Some((names, words, read)) => (names, words, read, None),
                None => {
                    let held = load(pool).await?;
                    let read = held.names.titles.len();
                    let (names, words, seen) =
                        (held.names.titles.len(), held.words.len(), held.seen.clone());
                    self.swap_in(held);
                    (names, words, read, seen)
                }
            };
            let seen = seen.or_else(|| self.held().seen.clone());
            loaded = Loaded {
                names,
                words,
                read,
                millis: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            };
            // The changes read are kept no longer. Many of them, as a first
            // sync of a source writes, leave as many dead rows that every
            // reload would read past until autovacuum came: vacuumed now.
            if let Some(seen) = seen {
                let pruned = sqlx::query(PRUNE_SQL).bind(seen).execute(pool).await?;
                if pruned.rows_affected() > PRUNED_VACUUM {
                    sqlx::query("vacuum (analyze) sync.name_change")
                        .execute(pool)
                        .await?;
                }
            }
        }
        Ok(Some(loaded))
    }

    /// Put `held` in place of what is held.
    fn swap_in(&self, held: Held) {
        let held = Arc::new(held);
        let old = match self.held.write() {
            Ok(mut slot) => std::mem::replace(&mut *slot, held),
            Err(poisoned) => std::mem::replace(&mut *poisoned.into_inner(), held),
        };
        drop(old);
    }

    /// Merge `changes` into what is held, in place: the names and words held
    /// after it, or `None` where a changed item is not where it was held,
    /// and the mirror is to be read whole. Under the write lock, so a search
    /// waits for the merge (a pass over the names, moving each, about a
    /// millisecond on 300,000) rather than for a copy of every name; a
    /// search that holds the names meanwhile costs that copy.
    fn merge(&self, changes: Changes) -> Option<(usize, usize)> {
        let mut slot = match self.held.write() {
            Ok(slot) => slot,
            Err(poisoned) => poisoned.into_inner(),
        };
        let plan = planned(&slot, changes)?;
        let current =
            Arc::try_unwrap(std::mem::take(&mut *slot)).unwrap_or_else(|held| (*held).clone());
        let held = merged(current, plan);
        let counts = (held.names.titles.len(), held.words.len());
        *slot = Arc::new(held);
        Some(counts)
    }

    /// The names `text` picks (D5), narrowed by `limits` before each raw
    /// kind is cut. Nothing for a text under two letters, with an `or`, or
    /// of left-out words only, and nothing from a picker that holds none.
    #[must_use]
    pub fn pick(&self, text: &str, limits: &Limits) -> Picked {
        let held = self.held();
        let Some(typed) = Typed::read(text) else {
            return Picked::default();
        };
        let names = &held.names;
        let keep = |index: usize| {
            limits.sources.is_empty()
                || limits
                    .sources
                    .iter()
                    .any(|source| *source == *names.source[index])
        };
        let rules = Rules {
            solid_a_kind: SOLID_A_KIND,
            loose_a_kind: LOOSE_A_KIND,
            anywhere: false,
        };
        let kept = pick_over(
            &typed,
            &names.titles,
            &names.values,
            &|index| usize::from(names.kind[index]),
            &keep,
            &rules,
        );
        Picked {
            rows: kept
                .into_iter()
                .map(|kept| Pick {
                    entity_id: names.ids[kept.index as usize].clone(),
                    rank: worth(kept.score, typed.letters, kept.loose),
                })
                .collect(),
        }
    }

    /// What the mirror's words make of `text` (D10, [`read_words`]): the
    /// nearest written word for one nobody wrote, and the longer words a
    /// written one is part of. `last_growing` says the last word is still
    /// being typed. Nothing until the word list is whole.
    #[must_use]
    pub fn reading(&self, text: &str, last_growing: bool) -> WordReading {
        read_words(&self.held().words, text, last_growing)
    }

    /// The projects the held tickets are numbered under: as fresh as the
    /// names once a reload has read them, before that what
    /// [`Self::projects_read`] read on its own, else none.
    #[must_use]
    pub fn projects(&self) -> crate::typed_key::Projects {
        if self.holds_names() {
            return self.held().projects.clone();
        }
        self.early().unwrap_or_default()
    }

    fn early(&self) -> Option<crate::typed_key::Projects> {
        match self.early.read() {
            Ok(early) => early.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// [`Self::projects`], read from the mirror first where neither the names
    /// nor an earlier read hold them (ux26): the first reload asks it before
    /// the names, and a search that comes before even that asks it itself, so
    /// the first key typed after a start reads as the key. One statement
    /// over the ticket ids ([`PROJECTS_SQL`]); once read, it is not asked again.
    ///
    /// # Errors
    ///
    /// [`sqlx::Error`] if the read fails; nothing is kept then.
    pub async fn projects_read(
        &self,
        pool: &sqlx::PgPool,
    ) -> Result<crate::typed_key::Projects, sqlx::Error> {
        if self.holds_names() {
            return Ok(self.held().projects.clone());
        }
        if let Some(early) = self.early() {
            return Ok(early);
        }
        let mut tx = pool.begin().await?;
        sqlx::query(LOAD_PLANNING).execute(&mut *tx).await?;
        let keys: Vec<String> = sqlx::query_scalar(PROJECTS_SQL).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        let projects = crate::typed_key::Projects::of_keys(keys.iter().map(String::as_str));
        match self.early.write() {
            Ok(mut slot) => *slot = Some(projects.clone()),
            Err(poisoned) => *poisoned.into_inner() = Some(projects.clone()),
        }
        Ok(projects)
    }

    /// Whether the mirror's words are held (the list was whole at the last
    /// reload).
    #[must_use]
    pub fn holds_words(&self) -> bool {
        !self.held().words.is_empty()
    }

    /// [`Typed::marks`] of `text` on `title`, solid.
    #[must_use]
    pub fn marks(&self, text: &str, title: &str) -> Vec<u32> {
        Typed::read(text).map_or_else(Vec::new, |typed| typed.marks(title, false))
    }

    /// The kinds the held names fall into, for a test.
    #[cfg(any(test, feature = "test-util"))]
    #[must_use]
    pub fn kinds(&self) -> Vec<String> {
        self.held()
            .names
            .kinds
            .iter()
            .map(|kind| kind.to_string())
            .collect()
    }

    /// A picker holding `rows` (`(entity id, kind, source, title)`, newest
    /// first), for a test that reads no database.
    #[cfg(any(test, feature = "test-util"))]
    #[must_use]
    pub fn holding(rows: &[(&str, &str, &str, &str)]) -> Self {
        let picker = Self::default();
        let mut names = Names::default();
        for (id, kind, source, title) in rows {
            push_name(&mut names, id, kind, source, title);
        }
        *picker.held.write().expect("a new lock") =
            Arc::new(Held::new(names, Vec::new(), None, None));
        picker
    }
}

#[cfg(any(test, feature = "test-util"))]
fn push_name(names: &mut Names, id: &str, kind: &str, source: &str, title: &str) {
    names.push(NameRow {
        entity_id: id.to_owned(),
        kind: kind.to_owned(),
        source_id: source.to_owned(),
        title: title.to_owned(),
        item_updated_at: None,
    });
}

/// A name as the picker holds it (#3063): the title with its business keys'
/// values taken out, and the values, lower case. A title without keys is
/// held as it is.
fn named(title: String) -> (String, Box<[Box<str>]>) {
    match crate::business_key::title_keys(&title) {
        Some(keys) => (
            keys.bare,
            keys.values
                .into_iter()
                .map(String::into_boxed_str)
                .collect(),
        ),
        None => (title, Box::default()),
    }
}

/// The names' read (D3): every row of `sync.item`, its title, kind and
/// source, off `item_ticket_brief_idx` as an index-only scan, but a row of
/// a kind its source keeps out of search (#3050, `sync.unsearchable_kinds`,
/// migration `0116`), a hashed anti-join against a few rows. Liveness is
/// not read here: the statement that reads the chosen rows drops what is
/// withdrawn or switched off (D8).
pub const NAMES_SQL: &str = names_sql!();

macro_rules! names_sql {
    () => {
        "select i.entity_id, i.kind, i.source_id, i.title, i.item_updated_at
  from sync.item i
 where not exists (select from sync.unsearchable_kinds() u
                    where u.source_id = i.source_id and u.kind = i.kind)"
    };
}
use names_sql;

/// The projects' read on its own (ux26, [`Picker::projects_read`]): the key
/// part of each ticket id (`jira:PAY-231` → `PAY`), as
/// [`crate::typed_key::Projects::of_ids`] reads it, each once. Over the
/// columns the names' read scans, so it scans the same index.
pub const PROJECTS_SQL: &str = projects_sql!();

macro_rules! projects_sql {
    () => {
        "select distinct p from (
    select substring(i.entity_id from '^(?:[^:]*:)?([A-Za-z][A-Za-z0-9_]*)-[0-9]+$') as p
      from sync.item i
     where i.kind = 'ticket') k
  where p is not null"
    };
}
use projects_sql;

/// The words' read (D10): every word of `sync.word` in its key's order, and
/// none until `sync.word_whole` says every row's words were read.
pub const WORDS_SQL: &str = words_sql!();

macro_rules! words_sql {
    () => {
        "select w.word from sync.word w
  where exists (select from sync.word_whole)
  order by w.word"
    };
}
use words_sql;

/// [`WORDS_SQL`]'s plan, for the tests that hold it to the key's index and
/// no worker.
#[cfg(any(test, feature = "test-util"))]
pub const WORDS_PLAN_SQL: &str = concat!("explain (costs off) ", words_sql!());

/// [`NAMES_SQL`]'s plan, for the tests that hold it to an index-only scan
/// and no worker.
#[cfg(any(test, feature = "test-util"))]
pub const NAMES_PLAN_SQL: &str = concat!("explain (costs off) ", names_sql!());

/// What the names' read is planned under, for its transaction alone: no
/// parallel worker (D14). Nobody waits on the read, and on Windows a worker
/// is a process, 31 to 37 ms to start on Björn's PC.
pub const LOAD_PLANNING: &str = "select set_config('max_parallel_workers_per_gather', '0', true)";

/// The read's transaction: one snapshot for every statement of it, which
/// the next reload reads the changes since (#3053), and no write.
const READ_IN_ONE_SNAPSHOT: &str = "set transaction isolation level repeatable read, read only";

/// The snapshot a read is made in, as text.
const SNAPSHOT_SQL: &str = "select pg_current_snapshot()::text";

/// The items changed since the snapshot `$1` (migration `0115`): each once,
/// with whether the picker held it then and its date then (its first
/// change's), and its row now, none where it is gone or of a kind its
/// source keeps out of search (#3050), which the picker holds no name of. A
/// change is read when its transaction committed after `$1` was taken,
/// whatever its number. Each changed item is probed by its key (a lateral
/// read, `limit 1` so it is not joined back in): planned as a join, the
/// kept-out kinds' anti-join was estimated at one row and every changed item
/// was matched to every item by a filter, past fifteen minutes after a flip
/// on 300,000 Orchestra items (issue-3063). `$2` is one past
/// [`CHANGED_WHOLE`]: past it the names are read whole, so no more is read.
pub const CHANGED_SQL: &str = changed_sql!();

macro_rules! changed_sql {
    () => {
        "with kept_out as materialized (select u.source_id, u.kind from sync.unsearchable_kinds() u)
select f.entity_id, f.was, f.was_updated_at, i.kind, i.source_id, i.title, i.item_updated_at
  from (select distinct on (c.entity_id) c.entity_id, c.was, c.was_updated_at
          from sync.name_change c
         where not pg_visible_in_snapshot(c.xid, $1::pg_snapshot)
         order by c.entity_id, c.seq) f
  left join lateral (select x.kind, x.source_id, x.title, x.item_updated_at
                       from sync.item x
                      where x.entity_id = f.entity_id
                        and not exists (select from kept_out u
                                         where u.source_id = x.source_id and u.kind = x.kind)
                      limit 1) i on true
 limit $2"
    };
}
use changed_sql;

/// The words of the items `$1` (D10), as `sync.word`'s triggers read them:
/// what a run can have added to the list, which loses no word.
const CHANGED_WORDS_SQL: &str = "select distinct w.w
  from sync.item i
 cross join lateral sync.words_of(i.title, i.body_text) w (w)
 where i.entity_id = any($1)
 order by 1";

/// The snapshot a reload of the changes is made in, as text, and the word
/// list's mark ([`WORDS_MARK_SQL`]).
const SNAPSHOT_AND_WORDS_SQL: &str =
    "select pg_current_snapshot()::text, (select w.xmin::text from sync.word_whole w)";

/// The word list's mark (D10): the transaction that marked it whole, as
/// text, none while it is not. Read with its words, in their snapshot.
const WORDS_MARK_SQL: &str = "select w.xmin::text from sync.word_whole w";

/// The changes a read in the snapshot `$1` saw, kept no longer.
const PRUNE_SQL: &str =
    "delete from sync.name_change where pg_visible_in_snapshot(xid, $1::pg_snapshot)";

/// Past this many changes deleted, the table of changes is vacuumed.
const PRUNED_VACUUM: u64 = 10_000;

/// Past this many changed items a reload reads the mirror whole: merging
/// them one by one into the names held would cost more.
const CHANGED_WHOLE: usize = 20_000;

/// One row of the names as [`NAMES_SQL`] reads it, and as a reload reads a
/// changed item again.
#[derive(sqlx::FromRow)]
struct NameRow {
    entity_id: String,
    kind: String,
    source_id: String,
    title: String,
    item_updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

async fn load(pool: &sqlx::PgPool) -> Result<Held, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(READ_IN_ONE_SNAPSHOT).execute(&mut *tx).await?;
    sqlx::query(LOAD_PLANNING).execute(&mut *tx).await?;
    let seen: String = sqlx::query_scalar(SNAPSHOT_SQL).fetch_one(&mut *tx).await?;
    let mut rows: Vec<NameRow> = sqlx::query_as(NAMES_SQL).fetch_all(&mut *tx).await?;
    // The mirror's words (D10), once the list is whole: until then a word is
    // corrected against nothing.
    let words: Vec<String> = sqlx::query_scalar(WORDS_SQL).fetch_all(&mut *tx).await?;
    let words_mark: Option<String> = sqlx::query_scalar(WORDS_MARK_SQL)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;
    rows.sort_by(|a, b| {
        newest_first(
            (a.item_updated_at, &a.entity_id),
            (b.item_updated_at, &b.entity_id),
        )
    });
    let mut names = Names::default();
    names.titles.reserve(rows.len());
    names.values.reserve(rows.len());
    for row in rows {
        names.push(row);
    }
    Ok(Held::new(names, words, Some(seen), words_mark))
}

/// One item [`CHANGED_SQL`] read: its id, whether it was held and its date
/// then, and its kind, source, title and date now where it is still there.
#[derive(sqlx::FromRow)]
struct Changed {
    entity_id: String,
    was: bool,
    was_updated_at: Option<chrono::DateTime<chrono::Utc>>,
    kind: Option<String>,
    source_id: Option<String>,
    title: Option<String>,
    item_updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// What a reload read of the items changed since the last one (#3053).
struct Changes {
    changed: Vec<Changed>,
    /// The words of the changed items still there, sorted.
    words: Vec<String>,
    /// The snapshot they were read in.
    seen: String,
    /// How many items changed.
    read: usize,
}

/// The items changed since the snapshot `seen`, read in one snapshot of its
/// own, with their words: `None` where the mirror is to be read whole
/// instead, as it is past [`CHANGED_WHOLE`] changed items, and where the
/// word list's mark is not the one `current`'s words were read under: it
/// became whole, or was emptied, or was read again since.
async fn load_changed(
    pool: &sqlx::PgPool,
    current: &Held,
    seen: &str,
) -> Result<Option<Changes>, sqlx::Error> {
    // A read of tens of rows, in one snapshot of its own.
    let mut tx = pool.begin().await?;
    sqlx::query(READ_IN_ONE_SNAPSHOT).execute(&mut *tx).await?;
    let (now, words_mark): (String, Option<String>) = sqlx::query_as(SNAPSHOT_AND_WORDS_SQL)
        .fetch_one(&mut *tx)
        .await?;
    let changed: Vec<Changed> = sqlx::query_as(CHANGED_SQL)
        .bind(seen)
        .bind(i64::try_from(CHANGED_WHOLE + 1).unwrap_or(i64::MAX))
        .fetch_all(&mut *tx)
        .await?;
    if changed.len() > CHANGED_WHOLE || words_mark != current.words_mark {
        tx.commit().await?;
        return Ok(None);
    }
    let present: Vec<String> = changed
        .iter()
        .filter(|row| row.kind.is_some())
        .map(|row| row.entity_id.clone())
        .collect();
    let words: Vec<String> = if current.words.is_empty() || present.is_empty() {
        Vec::new()
    } else {
        sqlx::query_scalar(CHANGED_WORDS_SQL)
            .bind(&present)
            .fetch_all(&mut *tx)
            .await?
    };
    tx.commit().await?;
    Ok(Some(Changes {
        read: changed.len(),
        changed,
        words,
        seen: now,
    }))
}

/// A merge [`planned`]: where the held rows that go are, the rows that come
/// with the place of the held row each comes before, in their order, the
/// words, and whether a ticket is among them.
struct Plan {
    gone: Vec<usize>,
    fresh: Vec<(usize, NameRow)>,
    words: Vec<String>,
    tickets: bool,
    seen: String,
}

/// Where in `current` each changed item was, and its row now. `None` where a
/// changed item is not where `current` held it.
fn planned(current: &Held, changes: Changes) -> Option<Plan> {
    let old = &current.names;
    let mut gone: Vec<usize> = Vec::new();
    let mut fresh: Vec<NameRow> = Vec::new();
    let mut tickets = false;
    for row in changes.changed {
        let Changed {
            entity_id: id,
            was,
            was_updated_at,
            kind,
            source_id,
            title,
            item_updated_at,
        } = row;
        if was {
            let at = old.place(was_updated_at, &id);
            if old.ids.get(at) != Some(&id) || old.dates[at] != was_updated_at {
                return None;
            }
            tickets |= *old.kinds[usize::from(old.kind[at])] == *"ticket";
            gone.push(at);
        }
        if let (Some(kind), Some(source_id), Some(title)) = (kind, source_id, title) {
            tickets |= kind == "ticket";
            fresh.push(NameRow {
                entity_id: id,
                kind,
                source_id,
                title,
                item_updated_at,
            });
        }
    }
    gone.sort_unstable();
    gone.dedup();
    fresh.sort_by(|a, b| {
        newest_first(
            (a.item_updated_at, &a.entity_id),
            (b.item_updated_at, &b.entity_id),
        )
    });
    let fresh = fresh
        .into_iter()
        .map(|row| (old.place(row.item_updated_at, &row.entity_id), row))
        .collect();
    Some(Plan {
        gone,
        fresh,
        words: changes.words,
        tickets,
        seen: changes.seen,
    })
}

/// One step of a merge, at a place among the rows held: a row read again
/// put before the held row there, or the held row there taken out.
#[derive(Clone, Copy)]
enum Step {
    Put(usize),
    Take,
}

/// `old` with `steps` made, each at its place: the runs of held rows
/// between them moved as runs, `fresh` giving the row each [`Step::Put`]
/// puts.
fn spliced<T>(old: Vec<T>, steps: &[(usize, Step)], mut fresh: impl FnMut(usize) -> T) -> Vec<T> {
    let puts = steps
        .iter()
        .filter(|(_, step)| matches!(step, Step::Put(_)))
        .count();
    let takes = steps.len() - puts;
    let mut out = Vec::with_capacity(old.len() + puts - takes);
    let mut rows = old.into_iter();
    let mut at = 0;
    for (place, step) in steps {
        out.extend(rows.by_ref().take(place - at));
        at = *place;
        match step {
            Step::Put(index) => out.push(fresh(*index)),
            Step::Take => {
                rows.next();
                at += 1;
            }
        }
    }
    out.extend(rows);
    out
}

/// `current` with `plan`'s rows taken out and put in, each column moved a
/// run at a time, and its words added.
fn merged(current: Held, plan: Plan) -> Held {
    let Held {
        names: old,
        words: mut all,
        projects,
        words_mark,
        ..
    } = current;
    let mut names = Names {
        kinds: old.kinds,
        sources: old.sources,
        ..Names::default()
    };
    // The steps in the order of the rows held; at one place the rows put
    // come before the row taken.
    let mut steps: Vec<(usize, Step)> = plan
        .fresh
        .iter()
        .enumerate()
        .map(|(index, (place, _))| (*place, Step::Put(index)))
        .chain(plan.gone.iter().map(|place| (*place, Step::Take)))
        .collect();
    steps.sort_by_key(|(place, step)| (*place, matches!(step, Step::Take)));
    let mut kinds = Vec::with_capacity(plan.fresh.len());
    let mut sources = Vec::with_capacity(plan.fresh.len());
    let mut ids = Vec::with_capacity(plan.fresh.len());
    let mut titles = Vec::with_capacity(plan.fresh.len());
    let mut values = Vec::with_capacity(plan.fresh.len());
    let mut dates = Vec::with_capacity(plan.fresh.len());
    for (_, row) in plan.fresh {
        kinds.push(names.kind_index(&row.kind));
        sources.push(names.source_of(&row.source_id));
        ids.push(Some(row.entity_id));
        let (title, held) = named(row.title);
        titles.push(Some(title));
        values.push(Some(held));
        dates.push(row.item_updated_at);
    }
    names.titles = spliced(old.titles, &steps, |index| {
        titles[index].take().unwrap_or_default()
    });
    names.values = spliced(old.values, &steps, |index| {
        values[index].take().unwrap_or_default()
    });
    names.ids = spliced(old.ids, &steps, |index| {
        ids[index].take().unwrap_or_default()
    });
    names.kind = spliced(old.kind, &steps, |index| kinds[index]);
    names.source = spliced(old.source, &steps, |index| Arc::clone(&sources[index]));
    names.dates = spliced(old.dates, &steps, |index| dates[index]);
    // Most of a run's words are held already: only the new ones move the
    // list, each put in its place.
    if !all.is_empty() {
        for word in plan.words {
            if let Err(at) = all.binary_search(&word) {
                all.insert(at, word);
            }
        }
    }
    let projects = if plan.tickets {
        projects_of(&names)
    } else {
        projects
    };
    Held {
        names,
        words: all,
        projects,
        seen: Some(plan.seen),
        words_mark,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #2974: a row of an adapter's table is matched by its cells' texts
    /// joined by line breaks, and no loose match steps from one to the
    /// next, though it does from one word to the next of one text.
    #[test]
    fn a_loose_match_never_steps_over_a_line_break() {
        assert!(!rank("albr", &list(&["alpha bravo"])).is_empty());
        assert!(rank("albr", &list(&["alpha\nbravo"])).is_empty());
        assert!(
            !rank("bravo alpha", &list(&["alpha\nbravo"])).is_empty(),
            "each word in its own text"
        );
    }

    fn list(titles: &[&str]) -> Vec<String> {
        titles.iter().map(|title| (*title).to_owned()).collect()
    }

    /// The kept rows' titles, best first, as `(title, loose)`.
    fn kept(text: &str, titles: &[&str]) -> Vec<(String, bool)> {
        let titles = list(titles);
        let typed = Typed::read(text).expect("a text");
        let rules = Rules {
            solid_a_kind: SOLID_A_KIND,
            loose_a_kind: LOOSE_A_KIND,
            anywhere: false,
        };
        pick_over(&typed, &titles, &[], &|_| 0, &|_| true, &rules)
            .into_iter()
            .map(|kept| (titles[kept.index as usize].clone(), kept.loose))
            .collect()
    }

    fn found(text: &str, titles: &[&str]) -> Vec<String> {
        kept(text, titles)
            .into_iter()
            .map(|(title, _)| title)
            .collect()
    }

    /// **D4: how typed text is read**, a row a rule, each with a name that
    /// matches and one that does not.
    #[test]
    fn typed_text_is_read_as_decided() {
        let names = |text: &str, title: &str| Typed::read(text).expect("a text").names(title);
        // 1. Several words, each on its own, in any order.
        assert!(names("service mapping", "acme/abcMappingService"));
        assert!(!names("service routing", "acme/abcMappingService"));
        // 2. Smart case.
        assert!(names("Proxy", "acme/ADProxy"));
        assert!(!names("Proxy", "acme/auth-proxy"));
        assert!(!names("PROXY", "acme/ADProxy"));
        // 3. `'word`, `^word`, `word$`, `^word$`.
        assert!(names("'proxy", "acme/ADProxy"));
        assert!(!names("'prxy", "acme/ADProxy"));
        assert!(names("^acme", "acme/ADProxy"));
        assert!(!names("^proxy", "acme/ADProxy"));
        assert!(names("proxy$", "acme/ADProxy"));
        assert!(!names("acme$", "acme/ADProxy"));
        assert!(names("^acme/adproxy$", "acme/ADProxy"));
        assert!(!names("^acme/adprox$", "acme/ADProxy"));
        // 4. `!word` and `-word` leave a name out.
        assert!(!names("acme !proxy", "acme/ADProxy"));
        assert!(!names("acme -proxy", "acme/ADProxy"));
        assert!(names("acme -proxy", "acme/abcMappingService"));
        // 5. A phrase is one piece, spaces included.
        assert!(names("\"auth proxy\"", "Harden auth proxy"));
        assert!(!names("\"proxy auth\"", "Harden auth proxy"));
        // 6. A key is never fuzzed.
        assert_eq!(
            found("sclpay-4988", &["scale-payments-staging-49"]),
            Vec::<String>::new()
        );
        assert_eq!(
            found("sclpay-4988", &["SCLPAY-4988 retry"]),
            ["SCLPAY-4988 retry"]
        );
        assert_eq!(found("4988", &["scale 4 9 8 8"]), Vec::<String>::new());
        // 7. `or`: nothing.
        assert!(Typed::read("proxy or mapping").is_none());
        // 8. Under two letters, nothing.
        assert_eq!(found("p", &["proxy"]), Vec::<String>::new());
        assert!(!names("p", "proxy"));
        // Left-out words alone are nothing to look for.
        assert!(Typed::read("-proxy !auth").is_none());
        // 10. Accents: smart case folds case, not accents.
        assert!(names("größe", "Die Größe ändern"));
        // A capital makes the word exact (rule 2), so `Größe` does not find
        // `größe`: the list's rule 10 said it would, which rule 2 and
        // frizbee's smart case both refuse.
        assert!(!names("Größe", "die größe"));
        assert!(!names("Größe", "die grösse"));
        assert!(!names("grosse", "Die Größe ändern"));
        assert!(!names("andern", "Die Größe ändern"));
    }

    /// **A business key's value is one word, found by its start** (#3063):
    /// never by a piece inside it, loosely or with a typo, and a word left
    /// out that begins it leaves the name out. The title's other words are
    /// read as before, the keys' names among them.
    #[test]
    fn a_business_keys_value_is_found_by_its_start_alone() {
        let title = "itokeb frame · trace_id: 4eb1a580-253e-5727-8b6a-c890815b70e6, \
                     extOrderId: ORD_2024_0001";
        let names = |text: &str| Typed::read(text).expect("a text").names(title);
        for text in [
            "4e",
            "4eb1a580-25",
            "4EB1A580-253E-5727-8B6A-C890815B70E6",
            "ord_2",
            "^ord_2024_0001$",
            "itokeb 4eb1",
            "trace ord",
            "extorder",
        ] {
            assert!(names(text), "{text:?}");
        }
        for text in [
            "c890",
            "253e",
            "2024",
            "0001",
            "4eb1x580",
            "4eb5a580",
            "ord_2024_0001$",
            "itokeb c890",
            "itokeb -4eb1",
            "itokeb !ord",
        ] {
            assert!(!names(text), "{text:?}");
        }
        let picker = Picker::holding(&[
            ("x:1", "process", "x", title),
            ("x:2", "process", "x", "itokeb frame c890 in a title"),
        ]);
        let picked = |text: &str| picker.pick(text, &Limits::default()).ids();
        assert_eq!(picked("c890"), ["x:2"]);
        assert_eq!(picked("4eb1a580-2"), ["x:1"]);
        assert_eq!(picked("itokeb"), ["x:1", "x:2"]);
        assert_eq!(picked("itokeb ord_2024"), ["x:1"]);
        let held =
            Picker::holding(&[("y:1", "process", "y", "a · customer: Smith, John, ref: K-1")]);
        let picked = |text: &str| held.pick(text, &Limits::default()).ids();
        assert_eq!(picked("Smith, John"), ["y:1"]);
        assert_eq!(picked("smith, jo"), ["y:1"]);
        assert!(picked("john").is_empty(), "a piece inside a value");
        assert!(picked("4ebla580").is_empty(), "no typo in a value");
    }

    /// **The names the brief asks for**: camelCase, an acronym before a word,
    /// `snake_case`, `kebab-case`, digits, an accent, a typo within the
    /// budget, several words in any order.
    #[test]
    fn the_name_table() {
        let titles = [
            "acme/ADProxy",
            "acme/abcMappingService",
            "HTTPServer",
            "my_snake_case",
            "kebab-case-thing",
            "apiV2Client",
            "http2server",
            "Größe",
            "payout scheduler",
            "improve the docs",
        ];
        for (text, first) in [
            ("proxy", "acme/ADProxy"),
            ("mapping service", "acme/abcMappingService"),
            ("service mapping", "acme/abcMappingService"),
            ("mappingservice", "acme/abcMappingService"),
            ("mapsvc", "acme/abcMappingService"),
            ("snake", "my_snake_case"),
            ("case snake", "my_snake_case"),
            ("kebab", "kebab-case-thing"),
            ("v2", "apiV2Client"),
            ("client", "apiV2Client"),
            ("2server", "http2server"),
            ("größe", "Größe"),
            ("shceduler", "payout scheduler"),
            ("adprx", "acme/ADProxy"),
        ] {
            assert_eq!(
                found(text, &titles).first().map(String::as_str),
                Some(first),
                "{text}"
            );
        }
        // Both servers are solid; `http2server`'s `s` starts a part too.
        assert!(found("server", &titles).contains(&"HTTPServer".to_owned()));
        // Two or three letters only where a part of a name starts.
        assert_eq!(found("pro", &titles), ["acme/ADProxy"]);
        assert_eq!(found("adp", &titles), ["acme/ADProxy"]);
        // Three letters are never loose: `srv` is no piece of either server,
        // and `srvr`, four, finds them by their letters in order.
        assert!(found("srv", &titles).is_empty());
        assert!(found("srvr", &titles).contains(&"HTTPServer".to_owned()));
    }

    #[test]
    fn the_floor_drops_a_loose_row_far_below_the_best() {
        // The junk is shaped (every letter placed, inside one word, the
        // first at its start), so only the floor tells it from a fit: alone
        // it is kept, beside a row that holds the word it is dropped.
        let junk = "axxxxxxbxxxxxxcxxxxxxd";
        assert_eq!(found("abcd", &[junk]), [junk]);
        assert_eq!(found("abcd", &["abcd tool", junk]), ["abcd tool"]);
    }

    #[test]
    fn the_first_placed_letter_starts_a_word() {
        // Rule 3: `obs` inside `jobs` is no abbreviation of it.
        assert_eq!(
            found("obsstack", &["jobs stacked", "observability-stack"]),
            ["observability-stack"]
        );
    }

    #[test]
    fn a_skipped_stretch_crosses_a_word_only_from_two_letters() {
        // Rule 4: `mapsvc` scattered over a sentence is no fit, and the word
        // left behind must have given two letters at least.
        let prose = "automatic production service";
        assert_eq!(found("mapsvc", &[prose]), Vec::<String>::new());
        assert_eq!(found("apsvc", &[prose, "apps service"]), ["apps service"]);
        // `m` alone in `my`, then `apsvc`: one letter left behind.
        assert_eq!(found("mapsvc", &["my apps service"]), Vec::<String>::new());
        assert_eq!(
            found("mapsvc", &["acme/abcMappingService"]),
            ["acme/abcMappingService"]
        );
    }

    #[test]
    fn the_typo_pass_runs_only_where_nothing_else_answered() {
        // Two swapped letters: no order of letters finds them, a typo does.
        assert_eq!(
            kept("shceduler", &["payout scheduler"]),
            [("payout scheduler".to_owned(), true)]
        );
        // A solid row: no typo pass, so the typo's row stays out, though it
        // would score above the solid one (82 against a mid-word 74).
        assert_eq!(found("payuot", &["zzpayuotzz", "payout"]), ["zzpayuotzz"]);
        assert_eq!(found("payuot", &["payout"]), ["payout"]);
        // Fewer than five loose rows: the typo pass adds its row (`pyasched`
        // scores 114 with its typo, at the floor of the loose row's 134).
        assert_eq!(
            kept("paysched", &["payments scheduled", "pyasched"]),
            [
                ("payments scheduled".to_owned(), true),
                ("pyasched".to_owned(), true)
            ]
        );
        // Five loose rows: no typo pass, so the typo's row stays out.
        let five = [
            "payments scheduled one",
            "payments scheduled two",
            "payments scheduled three",
            "payments scheduled four",
            "payments scheduled five",
            "pyasched",
        ];
        let loose = found("paysched", &five);
        assert_eq!(loose.len(), 5, "{loose:?}");
        assert!(!loose.iter().any(|title| title == "pyasched"));
    }

    #[test]
    fn ranks_put_every_solid_row_above_every_loose_one() {
        assert!((worth(76, 5, false) - 0.95).abs() < 1e-6);
        assert!((worth(240, 5, false) - 1.0).abs() < 1e-6);
        assert!(worth(77, 6, true) < 0.0);
        assert!(worth(1, 5, false) > worth(u16::MAX, 5, true));
        // A loose fit at the cap is still below zero.
        assert!(worth(136, 8, true) < 0.0);
    }

    #[test]
    fn a_pick_narrows_by_source_before_a_kind_is_cut() {
        let picker = Picker::holding(&[
            ("gitea:1", "repo", "gitea", "acme/ADProxy"),
            ("forgejo:1", "repo", "forgejo", "tidewater/ADProxy"),
        ]);
        let all = picker.pick("proxy", &Limits::default());
        assert_eq!(all.ids(), ["gitea:1", "forgejo:1"]);
        let one = picker.pick(
            "proxy",
            &Limits {
                sources: vec!["forgejo".to_owned()],
            },
        );
        assert_eq!(one.ids(), ["forgejo:1"]);
        // A picker that holds nothing answers nothing.
        assert!(
            Picker::default()
                .pick("proxy", &Limits::default())
                .is_empty()
        );
        assert!(!Picker::default().holds_names());
    }

    fn words() -> Vec<String> {
        let mut words: Vec<String> = [
            "abcmappingservice",
            "adproxy",
            "auth",
            "bord",
            "config",
            "dash",
            "dashboard",
            "idempotency",
            "mapping",
            "microservice",
            "pagination",
            "payout",
            "proxy",
            "retrolaryngeal",
            "retry",
            "schedule",
            "scheduler",
            "service",
        ]
        .iter()
        .map(|w| (*w).to_owned())
        .collect();
        words.sort();
        words
    }

    /// **D10: a word nobody wrote** is read as the nearest written word of
    /// nearly its length, else as two written words; a written word, or a
    /// last word still being typed that begins one, is left as typed.
    #[test]
    fn a_word_nobody_wrote_is_read_as_the_nearest_one() {
        let words = words();
        let corrected = |text: &str| read_words(&words, text, false).corrected;
        for (typed, read) in [
            ("shceduler", "scheduler"),
            ("payuot", "payout"),
            ("retrry", "retry"),
            ("idempotncy", "idempotency"),
            ("pagintion", "pagination"),
            ("mappng", "mapping"),
            ("dashbord", "dashboard"),
            ("authproxy", "\"auth proxy\""),
            ("payuot retry", "payout retry"),
        ] {
            assert_eq!(corrected(typed).as_deref(), Some(read), "{typed}");
        }
        // Written words, short words, keys, operators: as typed.
        for typed in [
            "retry",
            "pay",
            "PAY-231",
            "'shceduler",
            "-shceduler",
            "\"shceduler\"",
        ] {
            assert_eq!(corrected(typed), None, "{typed}");
        }
        // The last word still being typed, where it begins a written word.
        assert_eq!(read_words(&words, "sched", true).corrected, None);
        // One that begins none is read, within its length window: `schedx`
        // is two letters short of every near word, `schedulx` is not.
        assert_eq!(read_words(&words, "schedx", true).corrected, None);
        assert!(read_words(&words, "schedulx", true).corrected.is_some());
        // An `or`, or no list: nothing.
        assert_eq!(
            read_words(&words, "shceduler or retry", false),
            WordReading::default()
        );
        assert_eq!(read_words(&[], "shceduler", false), WordReading::default());
    }

    /// **D10: a written word that is part of longer words** asks for them
    /// too, each branch the typed words with the long word in place of every
    /// typed word it holds.
    #[test]
    fn a_written_word_asks_for_the_longer_words_it_is_part_of() {
        let words = words();
        let parts = |text: &str| read_words(&words, text, true).parts;
        assert_eq!(parts("proxy").as_deref(), Some("adproxy"));
        assert_eq!(parts("proxy config").as_deref(), Some("adproxy config"));
        assert_eq!(
            parts("mapping service").as_deref(),
            Some("abcmappingservice or mapping microservice")
        );
        // Not at a word's start: `:*` already matches a prefix.
        assert_eq!(parts("schedule"), None);
        // A word the list does not hold whole gets none.
        assert_eq!(parts("sched"), None);
        assert_eq!(parts("roxy"), None);
    }
}
