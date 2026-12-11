//! The **XPath** step (#2901): an expression takes a part out of an XML
//! file, and the next step reads what it gave, as jq does for JSON.
//!
//! The engine is a port of knobas' own, the one the XML view's query field
//! runs in the document worker (`app/src/lib/render/xml-outline.ts` and
//! `xml-xpath.ts`): the step finds what the field finds, a name matching as
//! the document writes it under any default namespace, a prefix the
//! document's own. One table of documents and expressions holds both to the
//! same answers (`fixtures/doc/xpath-table.json`).
//!
//! # What it hands on
//!
//! - **Several results** one after the other, a line each.
//! - **An element** as its XML, as the document writes it, with the
//!   namespace declarations from above it that its names need, so it parses
//!   on its own. The document node is the whole document.
//! - **Text, an attribute, a number or a yes/no** as plain text, with
//!   nothing added, so a base64 value goes straight on.
//! - **Nothing** fails the step, and says so: no empty file is handed on.
//!
//! # Limits
//!
//! The file is not trusted (ADR-0058). Entities are read as the outline
//! reads them: the five predefined ones and character references, so a
//! declared entity stays as written, never expands, and nothing outside the
//! file is read. The query looks at no more nodes than the field lets one
//! query look at ([`budget`]), and it checks the worker's stop flag as it
//! looks, so the step's deadline ends it.

mod compile;
mod eval;
mod outline;
mod read;
#[cfg(test)]
mod tests;

use std::io::Write as _;
use std::sync::atomic::AtomicBool;

use super::steps::{Capped, Failure, io_failure};
use eval::{Halt, Value};
use outline::{CDATA, COMMENT, DOC, EL, NONE, Outline, PI, TEXT};

/// How many nodes one query may look at: the field's own rule, 50 a row
/// of the document and never fewer than 4,000,000 (`doc-model.ts`).
fn budget(o: &Outline<'_>) -> i64 {
    let rows = i64::try_from(o.rows.len() + o.attrs.len()).unwrap_or(i64::MAX);
    rows.saturating_mul(50).max(4_000_000)
}

/// The XPath step: `expression` over `input`, what it found written to `out`.
pub(super) fn run(
    expression: &str,
    input: &[u8],
    out: &mut Capped<'_>,
    stop: &AtomicBool,
) -> Result<(), Failure> {
    let expr = compile::compile(expression).map_err(|error| {
        Failure::Error(format!(
            "the expression does not read as XPath 1.0, at character {}: {}",
            error.at + 1,
            error.message
        ))
    })?;
    let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
    let text = std::str::from_utf8(input).map_err(|_| {
        Failure::Error(
            "the input is not XML: it is not UTF-8 text (a *read as* step before this one reads another character set)"
                .to_owned(),
        )
    })?;
    let o = read::read(text).map_err(|not| {
        Failure::Error(format!(
            "the input is not XML: {} (line {})",
            not.message, not.line
        ))
    })?;
    let found = eval::answer(&o, &expr, budget(&o), stop).map_err(|halt| match halt {
        Halt::Stopped => Failure::Stopped,
        Halt::Said(error) if error.budget => Failure::Error(error.message),
        Halt::Said(error) => Failure::Error(format!(
            "the expression cannot be answered on this document: {}",
            error.message
        )),
    })?;
    let parts: Vec<String> = match found {
        Value::Nodes(ids) if ids.is_empty() => {
            return Err(Failure::Error(format!(
                "nothing in the document answers {expression}, so there is nothing to hand on"
            )));
        }
        Value::Nodes(ids) => ids.iter().map(|id| written(&o, *id)).collect(),
        Value::Str(s) => vec![s],
        Value::Num(x) => vec![eval::num_str(x)],
        Value::Bool(b) => vec![b.to_string()],
    };
    let whole = parts.join("\n");
    if whole.is_empty() {
        return Err(Failure::Error(format!(
            "what {expression} answers is empty, so there is nothing to hand on"
        )));
    }
    out.write_all(whole.as_bytes()).map_err(|e| io_failure(&e))
}

/// A found node as the step hands it on: an element as its XML, the
/// document whole, anything else as its text.
fn written(o: &Outline<'_>, id: u32) -> String {
    if id >= o.n() {
        return o.string_of(id);
    }
    let row = &o.rows[id as usize];
    match row.kind {
        DOC => o.text.to_owned(),
        EL => element(o, id),
        TEXT | CDATA | COMMENT | PI => o.string_of(id),
        _ => String::new(),
    }
}

/// The prefix a name is written with: `""` for none.
fn prefix_of(name: &str) -> &str {
    name.split_once(':').map_or("", |(p, _)| p)
}

/// Element `id` as the document writes it, its start tag given the
/// declarations its names need from above it: each prefix its subtree
/// writes, and the default namespace where an unprefixed element in it
/// stands under one, that the element does not declare itself.
fn element(o: &Outline<'_>, id: u32) -> String {
    let row = &o.rows[id as usize];
    let n = o.n();
    let declares = |prefix: &str| {
        (row.a0..row.a0 + row.an).any(|a| {
            let name = &o.names[o.attrs[a as usize].name as usize];
            if prefix.is_empty() {
                name == "xmlns"
            } else {
                name.strip_prefix("xmlns:") == Some(prefix)
            }
        })
    };
    let mut used: Vec<&str> = Vec::new();
    for k in id..=row.sub {
        let r = &o.rows[k as usize];
        if r.kind != EL {
            continue;
        }
        let mut names = vec![o.name_of(k)];
        names.extend((r.a0..r.a0 + r.an).map(|a| o.name_of(n + a)));
        for (i, name) in names.into_iter().enumerate() {
            let prefix = prefix_of(name);
            // An attribute with no prefix is in no namespace; `xmlns` and `xml:` need no declaration.
            if (i > 0 && prefix.is_empty())
                || prefix == "xmlns"
                || name == "xmlns"
                || prefix == "xml"
            {
                continue;
            }
            if !used.contains(&prefix) {
                used.push(prefix);
            }
        }
    }
    let outer = if row.parent == NONE {
        0
    } else {
        o.rows[row.parent as usize].scope
    };
    let mut declarations = String::new();
    for prefix in used {
        if declares(prefix) {
            continue;
        }
        let Some(uri) = o
            .lookup(outer, prefix)
            .filter(|uri| !uri.is_empty() || !prefix.is_empty())
        else {
            continue;
        };
        if prefix.is_empty() && uri.is_empty() {
            continue;
        }
        let uri = uri
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('"', "&quot;");
        if prefix.is_empty() {
            declarations.push_str(&format!(" xmlns=\"{uri}\""));
        } else {
            declarations.push_str(&format!(" xmlns:{prefix}=\"{uri}\""));
        }
    }
    let (start, end) = (row.start as usize, row.end as usize);
    let name_end = start + 1 + o.name_of(id).len();
    format!(
        "{}{declarations}{}",
        &o.text[start..name_end],
        &o.text[name_end..end]
    )
}
