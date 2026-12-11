//! An XML document read into rows, as the XML view's outline reads it
//! (`app/src/lib/render/xml-outline.ts`), so the step's XPath walks the
//! same nodes the query field walks: every element, text, comment and
//! instruction a row, in document order; an attribute a row of its own
//! columns, named `rows + its row` where one number must name either.
//!
//! - **Blank text between elements is no row**, as the outline reads it:
//!   blank text is a row only alone in a leaf or beside other text.
//! - **A CDATA section is a row of its own**, beside the text around it.
//! - **Only the five predefined entities and character references are
//!   read.** A declared entity stays as written, so nothing a DTD declares
//!   ever expands, and nothing outside the file is read.
//! - **A file that is not well formed** is refused with where and why, in
//!   the outline's words: the step hands nothing on from a broken file.

use std::collections::HashMap;

/// Row types: XML's node type numbers, as the outline's.
pub(super) const DOC: u8 = 9;
pub(super) const EL: u8 = 1;
pub(super) const TEXT: u8 = 3;
pub(super) const CDATA: u8 = 4;
pub(super) const PI: u8 = 7;
pub(super) const COMMENT: u8 = 8;

/// No row: a link that leads nowhere.
pub(super) const NONE: u32 = u32::MAX;

/// The `xml:` prefix's namespace, bound in every document.
pub(super) const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// One node: where it stands in the text, its links, its name.
#[derive(Clone, Copy, Debug)]
pub(super) struct Row {
    pub(super) kind: u8,
    /// Where its markup starts, its content opens and closes, and its markup ends.
    pub(super) start: u32,
    pub(super) open: u32,
    pub(super) close: u32,
    pub(super) end: u32,
    pub(super) parent: u32,
    pub(super) next: u32,
    pub(super) first: u32,
    pub(super) last: u32,
    /// The last row of its subtree (itself where it holds nothing).
    pub(super) sub: u32,
    /// Its name as written, its local name and its namespace: ids into
    /// `names` and `uris`.
    pub(super) name: u32,
    pub(super) local: u32,
    pub(super) ns: u32,
    /// Its scope: an index into `scopes`.
    pub(super) scope: u32,
    /// Its attributes: rows `a0` to `a0 + an` of `attrs`.
    pub(super) a0: u32,
    pub(super) an: u32,
}

/// One attribute: its names, its value's place (inside its quotes), its element.
#[derive(Clone, Copy, Debug)]
pub(super) struct Attr {
    pub(super) name: u32,
    pub(super) local: u32,
    pub(super) ns: u32,
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) owner: u32,
}

/// The prefixes one element declares, over those of the scope it stands in.
#[derive(Debug)]
pub(super) struct Scope {
    pub(super) parent: Option<usize>,
    /// `""` is the default namespace.
    pub(super) own: Vec<(String, String)>,
}

/// Where a file stops being XML, and why.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct NotXml {
    pub(super) message: String,
    /// The line (from 1).
    pub(super) line: usize,
}

/// A document read into rows.
pub(super) struct Outline<'t> {
    pub(super) text: &'t str,
    pub(super) rows: Vec<Row>,
    pub(super) attrs: Vec<Attr>,
    pub(super) names: Vec<String>,
    pub(super) uris: Vec<String>,
    pub(super) scopes: Vec<Scope>,
}

#[derive(Default)]
pub(super) struct Interner {
    pub(super) list: Vec<String>,
    ids: HashMap<String, u32>,
}

impl Interner {
    pub(super) fn id(&mut self, s: &str) -> u32 {
        if let Some(id) = self.ids.get(s) {
            return *id;
        }
        let id = u32::try_from(self.list.len()).unwrap_or(NONE);
        self.list.push(s.to_owned());
        self.ids.insert(s.to_owned(), id);
        id
    }
}

/// Character references and the five predefined entities, read. Anything
/// else stays as written.
pub(super) fn decode(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains('&') {
        return std::borrow::Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        match reference(after) {
            Some((read, used)) => {
                out.push_str(&read);
                rest = &after[used..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

/// The reference at the start of `after` (what follows a `&`): what it reads
/// as and how many bytes it takes with its `;`, or `None` where it stays as
/// written.
fn reference(after: &str) -> Option<(String, usize)> {
    let semi = after.find(';')?;
    let body = &after[..semi];
    let read = if let Some(hex) = body.strip_prefix("#x") {
        if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        char::from_u32(u32::from_str_radix(hex, 16).ok()?)
            .filter(|c| *c != '\0')?
            .to_string()
    } else if let Some(dec) = body.strip_prefix('#') {
        if dec.is_empty() || !dec.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        char::from_u32(dec.parse::<u32>().ok()?)
            .filter(|c| *c != '\0')?
            .to_string()
    } else {
        if body.is_empty() || !body.bytes().all(|b| b.is_ascii_alphabetic()) {
            return None;
        }
        match body {
            "lt" => "<",
            "gt" => ">",
            "amp" => "&",
            "quot" => "\"",
            "apos" => "'",
            _ => return None,
        }
        .to_owned()
    };
    Some((read, semi + 1))
}

impl Outline<'_> {
    /// How many node rows (the document included); an attribute is this
    /// plus its row.
    pub(super) fn n(&self) -> u32 {
        u32::try_from(self.rows.len()).unwrap_or(NONE)
    }

    /// The namespace `prefix` names in scope `scope`, where it names one.
    pub(super) fn lookup(&self, scope: u32, prefix: &str) -> Option<&str> {
        let mut at = Some(scope as usize);
        while let Some(s) = at {
            let scope = &self.scopes[s];
            if let Some((_, uri)) = scope.own.iter().rev().find(|(p, _)| p == prefix) {
                return Some(uri);
            }
            at = scope.parent;
        }
        None
    }

    /// Every prefix the document binds, the first binding of each, in the
    /// order the document first binds them.
    pub(super) fn prefixes(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for scope in &self.scopes {
            for (prefix, uri) in &scope.own {
                if !prefix.is_empty() && !out.iter().any(|(p, _)| p == prefix) {
                    out.push((prefix.clone(), uri.clone()));
                }
            }
        }
        out
    }

    /// A node's string value: an attribute's value and a text's, their
    /// references read; CDATA, a comment and an instruction as written; an
    /// element's text and CDATA under it, in order.
    pub(super) fn string_of(&self, id: u32) -> String {
        let n = self.n();
        if id >= n {
            let a = &self.attrs[(id - n) as usize];
            return decode(&self.text[a.start as usize..a.end as usize]).into_owned();
        }
        let row = &self.rows[id as usize];
        let content = |r: &Row| &self.text[r.open as usize..r.close as usize];
        match row.kind {
            TEXT => decode(content(row)).into_owned(),
            CDATA | COMMENT | PI => content(row).to_owned(),
            _ => {
                let mut out = String::new();
                for k in id + 1..=row.sub {
                    let r = &self.rows[k as usize];
                    match r.kind {
                        TEXT => out.push_str(&decode(content(r))),
                        CDATA => out.push_str(content(r)),
                        _ => {}
                    }
                }
                out
            }
        }
    }

    /// The name as the file writes it: `bmecat:PRICE`; an attribute's
    /// without its `@`; `""` for a node with none.
    pub(super) fn name_of(&self, id: u32) -> &str {
        let n = self.n();
        if id >= n {
            return &self.names[self.attrs[(id - n) as usize].name as usize];
        }
        let row = &self.rows[id as usize];
        match row.kind {
            EL | PI => &self.names[row.name as usize],
            _ => "",
        }
    }
}
