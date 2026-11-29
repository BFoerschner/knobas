//! HTML as Markdown (#2687): for a ticket system that stores its prose as
//! HTML, so that its adapter declares [`Markup::Markdown`](crate::spi::Markup)
//! and knobas draws the text as it draws Gitea's, without the adapter's
//! author writing a converter. knobas's markups stay three (`text`,
//! `markdown`, `jira_wiki`); HTML is not a fourth.
//!
//! [`from_html`] reads the markup with the shared HTML reader's tolerant
//! tree ([`html::parse`](crate::html::parse)), so broken markup reads as the
//! text it holds and the call never fails, and writes CommonMark with
//! GitHub's tables and strikethrough:
//!
//! | HTML | Markdown |
//! |---|---|
//! | `h1` to `h6` | `#` to `######`, one line |
//! | `p`, loose text, text in `div` and the other block wrappers | a paragraph, a blank line between blocks |
//! | `strong`/`b`, `em`/`i`, `del`/`s`/`strike` | `**…**`, `*…*`, `~~…~~` |
//! | `code`/`kbd`/`samp`/`tt` | a code span, fenced longer than any backticks inside |
//! | `a href` | `[text](address)`, `<address>` when it has no text |
//! | `img src` | `![alt](address)` |
//! | `ul`, `ol` (with `start`), nested | `-` or `1.` items, an item's further blocks indented under its marker |
//! | a checkbox `input` | `[x]` or `[ ]`, a task item's mark |
//! | `pre` | a fence longer than any backtick run inside, the language from a `language-…` or `lang-…` class |
//! | `blockquote` | its blocks, each line opened by `>` |
//! | `table` with `tr`, `th`/`td` (through `thead`, `tbody`, `tfoot`) | a pipe table, its first row the header |
//! | `br` | a hard line break (a space in a heading or a link, `<br>` in a table cell) |
//! | `hr` | `---` |
//!
//! Text that would read as Markdown (`*`, `_`, a backtick, brackets, `<`,
//! `~`, a backslash, an entity, and `#`, `>`, `-`, `+`, `=`, `|` or `1.` at
//! a line's start) is escaped, so what the source wrote as text stays text.
//!
//! **What it drops.** Every attribute but a link's and an image's address,
//! an image's alt text, a `pre`'s language class, an `ol`'s `start` and a
//! checkbox's `checked`: so a link's title, classes, styles, colours and
//! fonts go. The marks Markdown has no spelling for (`u`, `sup`, `sub`,
//! `mark`, `small`, `span`'s styling) go and their text stays, as does the
//! text of any element not in the table above. `script`, `style`, `head`,
//! `title`, `template` and `noscript` go with their contents, as do
//! comments, form controls other than a checkbox, and an image with no
//! address. A table's cell alignment, `colspan` and `rowspan` go (a spanned
//! cell is one cell, and a short row is padded with empty ones); a cell's
//! blocks become lines joined by `<br>`; its caption becomes a paragraph
//! before it. Two line breaks in a row are one. A link to a `javascript:` or
//! `vbscript:` address is its text, and an image there goes, whitespace or
//! control characters inside the scheme or not.
//!
//! **Writing back.** The reader edits the Markdown knobas draws. Turning it
//! back into the source's HTML on a write is the adapter's work: knobas
//! sends the text the reader typed, and this module has no inverse.
//!
//! Pure, synchronous and `std` only, like the reader it sits beside: it
//! builds on the host target and inside a component.

use crate::html::{self, Node};

/// `markup`, HTML, as Markdown. Never fails: broken markup reads as the text
/// it holds. Blocks are separated by one blank line, and the result has no
/// trailing newline; markup with no words is the empty string.
#[must_use]
pub fn from_html(markup: &str) -> String {
    join(&blocks(&html::parse(markup)))
}

/// One finished block of Markdown, and whether it is a list (which follows
/// an item's first paragraph on the next line, not after a blank one).
struct Block {
    text: String,
    list: bool,
}

fn join(blocks: &[Block]) -> String {
    blocks
        .iter()
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn blocks(nodes: &[Node]) -> Vec<Block> {
    let mut flow = Flow::default();
    flow.flow(nodes);
    flow.end();
    flow.out
}

/// Elements whose contents are never words on the page.
fn is_silent(name: &str) -> bool {
    matches!(
        name,
        "script" | "style" | "head" | "title" | "template" | "noscript"
    )
}

/// The block walk, with a line collecting loose inline content.
#[derive(Default)]
struct Flow {
    out: Vec<Block>,
    line: Line,
}

impl Flow {
    fn push(&mut self, text: String, list: bool) {
        if !text.is_empty() {
            self.out.push(Block { text, list });
        }
    }

    /// End the loose paragraph, if there is one.
    fn end(&mut self) {
        let text = std::mem::take(&mut self.line).paragraph();
        self.push(text, false);
    }

    fn flow(&mut self, nodes: &[Node]) {
        for node in nodes {
            let Some(name) = node.name() else {
                self.line.node(node);
                continue;
            };
            match name {
                "p" => {
                    self.end();
                    self.push(Line::of(node.children()).paragraph(), false);
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    self.end();
                    let level = usize::from(name.as_bytes()[1] - b'0');
                    let text = Line::of(node.children()).one_line();
                    if !text.is_empty() {
                        self.push(format!("{} {text}", "#".repeat(level)), false);
                    }
                }
                "ul" | "ol" => {
                    self.end();
                    self.push(list(node, name == "ol"), true);
                }
                "pre" => {
                    self.end();
                    self.push(code_block(node), false);
                }
                "blockquote" => {
                    self.end();
                    self.push(quote(node), false);
                }
                "table" => {
                    self.end();
                    for text in table(node) {
                        self.push(text, false);
                    }
                }
                "hr" => {
                    self.end();
                    self.push("---".into(), false);
                }
                _ if name == "li" || html::is_block_wrapper(name) => {
                    self.end();
                    self.flow(node.children());
                    self.end();
                }
                _ => self.line.node(node),
            }
        }
    }
}

/// Inline Markdown being written: lines split by `\n` where a `br` stood,
/// whitespace runs as one space, none at either end.
#[derive(Default)]
struct Line {
    out: String,
    /// Whitespace was read and not yet written.
    space: bool,
    /// Whitespace was read before any content.
    lead: bool,
}

impl Line {
    fn of(nodes: &[Node]) -> Line {
        let mut line = Line::default();
        line.nodes(nodes);
        line
    }

    fn nodes(&mut self, nodes: &[Node]) {
        for node in nodes {
            self.node(node);
        }
    }

    fn gap(&mut self) {
        self.space = true;
        if self.out.is_empty() {
            self.lead = true;
        }
    }

    /// Markdown written as it is, after the space read before it.
    fn raw(&mut self, markdown: &str) {
        if markdown.is_empty() {
            return;
        }
        if self.space && !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push(' ');
        }
        self.space = false;
        self.out.push_str(markdown);
    }

    fn text(&mut self, text: &str) {
        for (at, ch) in text.char_indices() {
            if ch.is_whitespace() {
                self.gap();
                continue;
            }
            let escaped = matches!(ch, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '~')
                || (ch == '&' && entity_follows(&text[at + 1..]));
            let mut piece = String::with_capacity(2);
            if escaped {
                piece.push('\\');
            }
            piece.push(ch);
            self.raw(&piece);
        }
    }

    /// A line break; none at the start, and two in a row are one.
    fn line_break(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        self.space = false;
    }

    fn node(&mut self, node: &Node) {
        let (name, children) = match node {
            Node::Text(text) | Node::Cdata(text) => return self.text(text),
            Node::Element { name, children, .. } => (name.as_str(), children.as_slice()),
        };
        match name {
            "strong" | "b" => self.marked("**", children),
            "em" | "i" => self.marked("*", children),
            "del" | "s" | "strike" => self.marked("~~", children),
            "code" | "kbd" | "samp" | "tt" => {
                let mut text = String::new();
                pre_text(children, &mut text);
                self.code(&text);
            }
            "a" => self.link(node),
            "img" => self.image(node),
            "br" => self.line_break(),
            "input" => self.checkbox(node),
            _ if is_silent(name) => {}
            _ => self.nodes(children),
        }
    }

    /// Children between two marks, the whitespace at their edges moved out
    /// (`* a *` is no emphasis), and a break at their end after the close.
    fn marked(&mut self, mark: &str, children: &[Node]) {
        let inner = Line::of(children);
        if inner.lead {
            self.gap();
        }
        let body = inner.out.trim_end_matches('\n');
        if !body.is_empty() {
            self.raw(&format!("{mark}{body}{mark}"));
        }
        if inner.out.ends_with('\n') {
            self.line_break();
        } else if inner.space {
            self.gap();
        }
    }

    fn code(&mut self, text: &str) {
        if text.starts_with(char::is_whitespace) {
            self.gap();
        }
        let body = html::collapse(text);
        if !body.is_empty() {
            let fence = "`".repeat(longest_run(&body, '`') + 1);
            let pad = if body.starts_with('`') || body.ends_with('`') {
                " "
            } else {
                ""
            };
            self.raw(&format!("{fence}{pad}{body}{pad}{fence}"));
        }
        if text.ends_with(char::is_whitespace) {
            self.gap();
        }
    }

    fn link(&mut self, node: &Node) {
        let href = node
            .attr("href")
            .map(|h| html::decode_entities(h).trim().to_owned())
            .filter(|h| !h.is_empty() && !is_script(h));
        let Some(href) = href else {
            return self.nodes(node.children());
        };
        let inner = Line::of(node.children());
        if inner.lead {
            self.gap();
        }
        let trailing = inner.space;
        let text = inner.one_line();
        if text.is_empty() && is_absolute(&href) {
            self.raw(&format!("<{href}>"));
        } else if text.is_empty() {
            let mut shown = Line::default();
            shown.text(&href);
            self.raw(&format!("[{}]({})", shown.out, destination(&href)));
        } else {
            self.raw(&format!("[{text}]({})", destination(&href)));
        }
        if trailing {
            self.gap();
        }
    }

    fn image(&mut self, node: &Node) {
        let src = node
            .attr("src")
            .map(|s| html::decode_entities(s).trim().to_owned())
            .unwrap_or_default();
        if src.is_empty() || is_script(&src) {
            return;
        }
        let mut alt = Line::default();
        alt.text(
            &node
                .attr("alt")
                .map(html::decode_entities)
                .unwrap_or_default(),
        );
        self.raw(&format!("![{}]({})", alt.out, destination(&src)));
    }

    fn checkbox(&mut self, node: &Node) {
        let Node::Element { tag, .. } = node else {
            return;
        };
        let tag = tag.to_ascii_lowercase();
        if !tag.contains("checkbox") {
            return;
        }
        let checked = tag
            .split(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .any(|word| word == "checked");
        self.raw(if checked { "[x]" } else { "[ ]" });
        self.gap();
    }

    /// The lines, each escaped where its start would read as a block.
    fn lines(self) -> Vec<String> {
        let out = self.out.trim_end_matches('\n');
        if out.is_empty() {
            return Vec::new();
        }
        out.split('\n').map(escape_line_start).collect()
    }

    /// As a paragraph: a hard break (`\` at a line's end) between lines.
    fn paragraph(self) -> String {
        self.lines().join("\\\n")
    }

    /// As one line: a space between lines, for a heading or a link.
    fn one_line(self) -> String {
        self.lines().join(" ")
    }
}

/// `&` then a name or number and `;`, which Markdown reads as an entity.
fn entity_follows(rest: &str) -> bool {
    let name = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
        .unwrap_or(rest.len());
    name > 0 && rest[name..].starts_with(';')
}

/// A line whose start would open a heading, a quote, a list, a thematic
/// break, a setext underline or a table row, with that character escaped.
fn escape_line_start(line: &str) -> String {
    if line.starts_with(['#', '>', '-', '+', '=', '|']) {
        return format!("\\{line}");
    }
    let digits = line.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
    if digits > 0 && line[digits..].starts_with(['.', ')']) {
        return format!("{}\\{}", &line[..digits], &line[digits..]);
    }
    line.to_owned()
}

fn longest_run(text: &str, of: char) -> usize {
    let (mut longest, mut run) = (0, 0);
    for ch in text.chars() {
        run = if ch == of { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

/// A `javascript:` or `vbscript:` address, read as a browser reads it: with
/// the whitespace and control characters it strips taken out first, so
/// `java&#x09;script:` is one too.
fn is_script(address: &str) -> bool {
    let lower: String = address
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    lower.starts_with("javascript:") || lower.starts_with("vbscript:")
}

/// An address with a scheme and nothing an autolink cannot hold.
fn is_absolute(address: &str) -> bool {
    let scheme = address.find(':').unwrap_or(0);
    scheme > 1
        && address[..scheme]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        && !address.contains(|c: char| c.is_whitespace() || c.is_control() || c == '<' || c == '>')
}

/// An address as a link destination: the characters that would end it
/// percent-encoded, other whitespace and control characters dropped.
fn destination(address: &str) -> String {
    let mut out = String::with_capacity(address.len());
    for ch in address.chars() {
        match ch {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            c if c.is_whitespace() || c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The text of a `pre` or a code span, a `br` in it a newline, a script's or
/// a style's left out.
fn pre_text(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(text) | Node::Cdata(text) => out.push_str(text),
            Node::Element { name, children, .. } => {
                if name == "br" {
                    out.push('\n');
                } else if !is_silent(name) {
                    pre_text(children, out);
                }
            }
        }
    }
}

/// A `language-x` or `lang-x` class's language.
fn language(node: &Node) -> Option<String> {
    let class = html::decode_entities(node.attr("class")?);
    class
        .split_whitespace()
        .find_map(|c| {
            c.strip_prefix("language-")
                .or_else(|| c.strip_prefix("lang-"))
        })
        .filter(|l| {
            !l.is_empty()
                && l.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '_' | '#'))
        })
        .map(str::to_owned)
}

fn code_block(node: &Node) -> String {
    let mut text = String::new();
    pre_text(node.children(), &mut text);
    let text = text.replace("\r\n", "\n");
    let text = text.strip_prefix('\n').unwrap_or(&text).trim_end();
    if text.is_empty() {
        return String::new();
    }
    let lang = language(node)
        .or_else(|| node.child("code").and_then(language))
        .unwrap_or_default();
    let fence = "`".repeat((longest_run(text, '`') + 1).max(3));
    format!("{fence}{lang}\n{text}\n{fence}")
}

fn quote(node: &Node) -> String {
    join(&blocks(node.children()))
        .lines()
        .map(|line| {
            if line.is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The highest number a list marker holds: CommonMark reads at most nine
/// digits as one.
const LAST: u64 = 999_999_999;

fn list(node: &Node, ordered: bool) -> String {
    // Each item's nodes. Content outside an `li` (a nested list written
    // straight inside its parent list) joins the item before it.
    let mut groups: Vec<Vec<Node>> = Vec::new();
    for child in node.children() {
        if child.name() == Some("li") {
            groups.push(child.children().to_vec());
        } else if matches!(child, Node::Text(t) if t.trim().is_empty()) {
        } else if let Some(last) = groups.last_mut() {
            last.push(child.clone());
        } else {
            groups.push(vec![child.clone()]);
        }
    }
    let mut number = node
        .attr("start")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(1)
        .min(LAST);
    let mut items = Vec::with_capacity(groups.len());
    for group in &groups {
        let marker = if ordered {
            let marker = format!("{number}. ");
            number = (number + 1).min(LAST);
            marker
        } else {
            "- ".to_owned()
        };
        let mut body = String::new();
        for (at, block) in blocks(group).iter().enumerate() {
            if at > 0 {
                body.push_str(if block.list { "\n" } else { "\n\n" });
            }
            body.push_str(&block.text);
        }
        if body.is_empty() {
            items.push(marker.trim_end().to_owned());
            continue;
        }
        let indent = " ".repeat(marker.len());
        let mut item = String::new();
        for (at, line) in body.split('\n').enumerate() {
            if at == 0 {
                item.push_str(&marker);
            } else {
                item.push('\n');
                if !line.is_empty() {
                    item.push_str(&indent);
                }
            }
            item.push_str(line);
        }
        items.push(item);
    }
    items.join("\n")
}

/// A table as its caption's paragraph, if it has one, and a pipe table.
fn table(node: &Node) -> Vec<String> {
    fn rows(node: &Node, rows_out: &mut Vec<Vec<String>>, caption: &mut String) {
        for child in node.children() {
            match child.name() {
                Some("tr") => rows_out.push(
                    child
                        .children()
                        .iter()
                        .filter(|c| matches!(c.name(), Some("th" | "td")))
                        .map(cell)
                        .collect(),
                ),
                Some("thead" | "tbody" | "tfoot") => rows(child, rows_out, caption),
                Some("caption") => *caption = Line::of(child.children()).one_line(),
                _ => {}
            }
        }
    }
    fn cell(node: &Node) -> String {
        let text = join(&blocks(node.children()))
            .replace("\\\n", "<br>")
            .replace('\n', "<br>");
        // Every pipe not already escaped (a line's first, by
        // `escape_line_start`) escaped, so none ends the cell.
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars();
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => {
                    out.push(ch);
                    out.extend(chars.next());
                }
                '|' => out.push_str("\\|"),
                _ => out.push(ch),
            }
        }
        out
    }
    let mut found = Vec::new();
    let mut caption = String::new();
    rows(node, &mut found, &mut caption);
    let mut out = Vec::new();
    if !caption.is_empty() {
        out.push(caption);
    }
    let width = found.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return out;
    }
    let row = |cells: &[String]| {
        let mut padded = cells.to_vec();
        padded.resize(width, String::new());
        format!("| {} |", padded.join(" | "))
    };
    let mut lines = vec![row(&found[0]), row(&vec!["---".to_owned(); width])];
    lines.extend(found[1..].iter().map(|r| row(r)));
    out.push(lines.join("\n"));
    out
}

#[cfg(test)]
mod tests;
