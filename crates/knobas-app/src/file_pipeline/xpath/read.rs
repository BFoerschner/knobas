//! The outline's reader (`readXml` in `app/src/lib/render/xml-outline.ts`),
//! line for line where it decides what is a row: the step must find what
//! the query field finds. Where the outline reads a broken file as far as
//! it holds, this one stops: the step hands nothing on from it.

use std::sync::atomic::{AtomicBool, Ordering};

use super::outline::{
    Attr, CDATA, COMMENT, DOC, EL, Interner, NONE, NotXml, Outline, PI, Row, Scope, TEXT, XML_NS,
    decode,
};

/// Why a file was not read: it is not XML, or the worker's stop flag was
/// set while it was read.
#[derive(Debug)]
pub(super) enum Unread {
    NotXml(NotXml),
    Stopped,
}

struct Reader<'t> {
    text: &'t str,
    /// The worker's stop flag: a name's namespace is looked up through every
    /// scope above it, so a file that declares one at each of many levels
    /// costs time that grows with its depth, and the deadline must end it.
    stop: &'t AtomicBool,
    rows: Vec<Row>,
    attrs: Vec<Attr>,
    names: Interner,
    uris: Interner,
    scopes: Vec<Scope>,
}

/// A place in the text as a row's column.
fn at(pos: usize) -> u32 {
    u32::try_from(pos).unwrap_or(NONE)
}

fn not_xml(text: &str, message: impl Into<String>, pos: usize) -> Unread {
    let pos = pos.min(text.len());
    Unread::NotXml(NotXml {
        message: message.into(),
        line: text.as_bytes()[..pos]
            .iter()
            .filter(|b| **b == b'\n')
            .count()
            + 1,
    })
}

fn find(text: &str, what: &str, from: usize) -> Option<usize> {
    text.get(from..)?.find(what).map(|i| i + from)
}

fn is_blank(b: u8) -> bool {
    matches!(b, b' ' | b'\n' | b'\t' | b'\r')
}

impl<'t> Reader<'t> {
    fn add(&mut self, kind: u8, start: usize, parent: u32) -> u32 {
        let id = at(self.rows.len());
        let scope = if parent == NONE {
            0
        } else {
            self.rows[parent as usize].scope
        };
        self.rows.push(Row {
            kind,
            start: at(start),
            open: 0,
            close: 0,
            end: 0,
            parent,
            next: NONE,
            first: NONE,
            last: NONE,
            sub: id,
            name: 0,
            local: 0,
            ns: 0,
            scope,
            a0: 0,
            an: 0,
        });
        if parent != NONE {
            let p = parent as usize;
            if self.rows[p].last == NONE {
                self.rows[p].first = id;
            } else {
                let last = self.rows[p].last as usize;
                self.rows[last].next = id;
            }
            self.rows[p].last = id;
        }
        id
    }

    /// A leaf of `kind` from `lt`, its content `open..close`, its markup
    /// ending at `end`.
    fn leaf(
        &mut self,
        kind: u8,
        lt: usize,
        cur: u32,
        open: usize,
        close: usize,
        end: usize,
    ) -> u32 {
        let t = self.add(kind, lt, cur);
        let row = &mut self.rows[t as usize];
        row.open = at(open);
        row.close = at(close);
        row.end = at(end);
        t
    }

    fn lookup(&self, scope: u32, prefix: &str) -> Option<&str> {
        let mut at = Some(scope as usize);
        while let Some(s) = at {
            if let Some((_, uri)) = self.scopes[s].own.iter().rev().find(|(p, _)| p == prefix) {
                return Some(uri);
            }
            at = self.scopes[s].parent;
        }
        None
    }

    #[allow(clippy::too_many_lines)]
    fn body(&mut self, cur: &mut u32) -> Result<(), Unread> {
        let text = self.text;
        let bytes = text.as_bytes();
        let len = text.len();
        let doc = 0;
        let first_thing = text.find(|c: char| !c.is_whitespace()).unwrap_or(len);
        let mut i = 0;
        while i < len {
            // Looked at once a node: between two looks it reads one tag, one name's lookup at most.
            if self.stop.load(Ordering::Relaxed) {
                return Err(Unread::Stopped);
            }
            let lt = find(text, "<", i);
            let stop = lt.unwrap_or(len);
            if stop > i && *cur != doc {
                // Blank text is a row only where libxml2 keeps it: alone in a leaf, or beside other text.
                let blank = bytes[i..stop].iter().all(|b| is_blank(*b));
                let c = &self.rows[*cur as usize];
                let keep = !blank
                    || if c.last == NONE {
                        bytes.get(stop + 1) == Some(&b'/')
                    } else {
                        self.rows[c.last as usize].kind == TEXT
                            || self.rows[c.first as usize].kind == TEXT
                    };
                if keep {
                    self.leaf(TEXT, i, *cur, i, stop, stop);
                }
            } else if stop > i && *cur == doc && !text[i..stop].trim().is_empty() {
                let said = if self.rows[0].first == NONE {
                    "Text stands before the first element."
                } else {
                    "Text stands after the root element."
                };
                let off = text[i..stop]
                    .find(|c: char| !c.is_whitespace())
                    .unwrap_or(0);
                return Err(not_xml(text, said, i + off));
            }
            let Some(lt) = lt else { break };
            match bytes.get(lt + 1) {
                Some(b'!') => {
                    if text[lt..].starts_with("<!--") {
                        let e = find(text, "-->", lt + 4)
                            .ok_or_else(|| not_xml(text, "A comment is not closed.", lt))?;
                        self.leaf(COMMENT, lt, *cur, lt + 4, e, e + 3);
                        i = e + 3;
                    } else if text[lt..].starts_with("<![CDATA[") {
                        if *cur == doc {
                            return Err(not_xml(
                                text,
                                "A CDATA section stands outside the root element.",
                                lt,
                            ));
                        }
                        let e = find(text, "]]>", lt + 9)
                            .ok_or_else(|| not_xml(text, "A CDATA section is not closed.", lt))?;
                        self.leaf(CDATA, lt, *cur, lt + 9, e, e + 3);
                        i = e + 3;
                    } else if text[lt..].starts_with("<!DOCTYPE") {
                        let (mut j, mut depth, mut quote) = (lt + 9, 0i64, 0u8);
                        while j < len {
                            let ch = bytes[j];
                            if quote != 0 {
                                if ch == quote {
                                    quote = 0;
                                }
                            } else if ch == b'"' || ch == b'\'' {
                                quote = ch;
                            } else if ch == b'[' {
                                depth += 1;
                            } else if ch == b']' {
                                depth -= 1;
                            } else if ch == b'>' && depth == 0 {
                                break;
                            }
                            j += 1;
                        }
                        if j >= len {
                            return Err(not_xml(text, "The DOCTYPE is not closed.", lt));
                        }
                        i = j + 1;
                    } else {
                        return Err(not_xml(text, "This is not XML knobas reads.", lt));
                    }
                }
                Some(b'?') => {
                    let e = find(text, "?>", lt + 2).ok_or_else(|| {
                        not_xml(text, "A processing instruction is not closed.", lt)
                    })?;
                    // The declaration is no node; an instruction is.
                    if !(text[lt..].starts_with("<?xml") && lt == first_thing) {
                        let mut k = lt + 2;
                        while k < e && bytes[k] > 32 {
                            k += 1;
                        }
                        let id = self.names.id(&text[lt + 2..k]);
                        let t = self.leaf(PI, lt, *cur, (k + 1).min(e), e, e + 2);
                        let row = &mut self.rows[t as usize];
                        row.name = id;
                        row.local = id;
                    }
                    i = e + 2;
                }
                Some(b'/') => {
                    let gt = find(text, ">", lt + 2)
                        .ok_or_else(|| not_xml(text, "A closing tag is not closed.", lt))?;
                    let mut e = gt;
                    while e > lt + 2 && bytes[e - 1] <= 32 {
                        e -= 1;
                    }
                    let q = &text[lt + 2..e];
                    if *cur == doc {
                        return Err(not_xml(
                            text,
                            format!("`</{q}>` closes nothing open here."),
                            lt,
                        ));
                    }
                    let open = &self.names.list[self.rows[*cur as usize].name as usize];
                    if open != q {
                        let said =
                            format!("`</{q}>` closes nothing open here: `<{open}>` is open.");
                        return Err(not_xml(text, said, lt));
                    }
                    let last = at(self.rows.len() - 1);
                    let row = &mut self.rows[*cur as usize];
                    row.close = at(lt);
                    row.end = at(gt + 1);
                    row.sub = last;
                    *cur = row.parent;
                    i = gt + 1;
                }
                _ => i = self.start_tag(lt, cur)?,
            }
        }
        if *cur != doc {
            let open = &self.names.list[self.rows[*cur as usize].name as usize];
            return Err(not_xml(
                text,
                format!("`<{open}>` is never closed."),
                len.saturating_sub(1),
            ));
        }
        Ok(())
    }
}

impl Reader<'_> {
    /// The start tag at `lt`: the element, its attributes and its scope.
    /// Where the next read starts.
    fn start_tag(&mut self, lt: usize, cur: &mut u32) -> Result<usize, Unread> {
        let text = self.text;
        let bytes = text.as_bytes();
        let len = text.len();
        let doc = 0;
        // A start tag ends at the first `>` outside a quoted value.
        let (mut j, mut quote) = (lt + 1, 0u8);
        while j < len {
            let ch = bytes[j];
            if quote != 0 {
                if ch == quote {
                    quote = 0;
                }
            } else if ch == b'"' || ch == b'\'' {
                quote = ch;
            } else if ch == b'>' {
                break;
            } else if ch == b'<' {
                return Err(not_xml(text, "A tag is not closed.", lt));
            }
            j += 1;
        }
        if j >= len {
            return Err(not_xml(text, "A tag is not closed.", lt));
        }
        let self_close = bytes[j - 1] == b'/';
        let mut k = lt + 1;
        while k < j && bytes[k] > 32 && bytes[k] != b'/' {
            k += 1;
        }
        if k == lt + 1 {
            return Err(not_xml(text, "A tag has no name.", lt));
        }
        if *cur == doc {
            let mut s = self.rows[0].first;
            while s != NONE {
                if self.rows[s as usize].kind == EL {
                    return Err(not_xml(
                        text,
                        "A second root element: a document has one.",
                        lt,
                    ));
                }
                s = self.rows[s as usize].next;
            }
        }
        let q = &text[lt + 1..k];
        let el = self.add(EL, lt, *cur);
        let name = self.names.id(q);
        let a0 = at(self.attrs.len());
        // Attributes: name="value" or name='value'. Namespace declarations make a scope of their own.
        let mut own: Option<Vec<(String, String)>> = None;
        let tag_end = if self_close { j - 1 } else { j };
        while k < tag_end {
            while k < tag_end && bytes[k] <= 32 {
                k += 1;
            }
            if k >= tag_end {
                break;
            }
            let n0 = k;
            while k < tag_end && bytes[k] != b'=' && bytes[k] > 32 {
                k += 1;
            }
            let aq = &text[n0..k];
            while k < tag_end && bytes[k] <= 32 {
                k += 1;
            }
            if bytes.get(k) != Some(&b'=') {
                return Err(not_xml(
                    text,
                    format!("The attribute `{aq}` has no value."),
                    n0,
                ));
            }
            k += 1;
            while k < tag_end && bytes[k] <= 32 {
                k += 1;
            }
            let qc = bytes.get(k).copied().unwrap_or(0);
            if qc != b'"' && qc != b'\'' {
                return Err(not_xml(
                    text,
                    format!("The value of `{aq}` is not quoted."),
                    k,
                ));
            }
            let v0 = k + 1;
            let v1 = find(text, if qc == b'"' { "\"" } else { "'" }, v0);
            let Some(v1) = v1.filter(|v1| *v1 <= tag_end) else {
                return Err(not_xml(
                    text,
                    format!("The value of `{aq}` is not closed."),
                    k,
                ));
            };
            k = v1 + 1;
            if aq == "xmlns" || aq.starts_with("xmlns:") {
                let prefix = if aq == "xmlns" { "" } else { &aq[6..] };
                let uri = decode(&text[v0..v1]).into_owned();
                let own = own.get_or_insert_with(Vec::new);
                match own.iter_mut().find(|(p, _)| p == prefix) {
                    Some(bound) => bound.1 = uri,
                    None => own.push((prefix.to_owned(), uri)),
                }
            }
            let name = self.names.id(aq);
            self.attrs.push(Attr {
                name,
                local: name,
                ns: 0,
                start: at(v0),
                end: at(v1),
                owner: el,
            });
        }
        let an = at(self.attrs.len()) - a0;
        if let Some(own) = own {
            let parent = self.rows[el as usize].scope as usize;
            self.scopes.push(Scope {
                parent: Some(parent),
                own,
            });
            self.rows[el as usize].scope = at(self.scopes.len() - 1);
        }
        let scope = self.rows[el as usize].scope;
        let (prefix, local) = q.split_once(':').map_or(("", None), |(p, l)| (p, Some(l)));
        let local = local.map_or(name, |l| self.names.id(l));
        let uri = self.lookup(scope, prefix).unwrap_or("").to_owned();
        let ns = self.uris.id(&uri);
        let row = &mut self.rows[el as usize];
        row.name = name;
        row.local = local;
        row.ns = ns;
        row.a0 = a0;
        row.an = an;
        row.open = at(j + 1);
        if self_close {
            row.close = at(j + 1);
            row.end = at(j + 1);
            row.sub = el;
        } else {
            *cur = el;
        }
        Ok(j + 1)
    }
}

/// Reads `text` into an outline, or says where and why it is not XML;
/// ends early when `stop` is set.
pub(super) fn read<'t>(text: &'t str, stop: &'t AtomicBool) -> Result<Outline<'t>, Unread> {
    let mut reader = Reader {
        text,
        stop,
        rows: Vec::new(),
        attrs: Vec::new(),
        names: Interner::default(),
        uris: Interner::default(),
        scopes: vec![Scope {
            parent: None,
            own: vec![("xml".to_owned(), XML_NS.to_owned())],
        }],
    };
    reader.uris.id(""); // 0: no namespace
    reader.add(DOC, 0, NONE);
    let mut cur = 0;
    reader.body(&mut cur)?;
    let len = at(text.len());
    let last = at(reader.rows.len() - 1);
    let doc = &mut reader.rows[0];
    doc.end = len;
    doc.close = len;
    doc.sub = last;
    // Attribute local names and namespaces, now every scope is known.
    for a in 0..reader.attrs.len() {
        if stop.load(Ordering::Relaxed) {
            return Err(Unread::Stopped);
        }
        let attr = reader.attrs[a];
        let aq = reader.names.list[attr.name as usize].clone();
        if let Some((prefix, local)) = aq.split_once(':') {
            let local = reader.names.id(local);
            let ns = if aq.starts_with("xmlns") {
                0
            } else {
                let scope = reader.rows[attr.owner as usize].scope;
                let uri = reader.lookup(scope, prefix).unwrap_or("").to_owned();
                reader.uris.id(&uri)
            };
            reader.attrs[a].local = local;
            reader.attrs[a].ns = ns;
        }
    }
    let mut root = reader.rows[0].first;
    while root != NONE && reader.rows[root as usize].kind != EL {
        root = reader.rows[root as usize].next;
    }
    if root == NONE {
        return Err(not_xml(text, "The file holds no element.", 0));
    }
    Ok(Outline {
        text,
        rows: reader.rows,
        attrs: reader.attrs,
        names: reader.names.list,
        uris: reader.uris.list,
        scopes: reader.scopes,
    })
}
