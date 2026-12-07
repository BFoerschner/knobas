//! Confluence **storage format**: the scanning helpers the projection
//! ([`crate::blocks`]) and the mention lookup ([`crate::users`]) read it
//! with, and plain text into storage format for the writes.
//!
//! What `body_text` holds is not read here. Since #2435 it is the shared
//! search text over the page's projection (`knobas_source::docs::search_text`,
//! [`crate::map`]): search follows the drawing, so a macro's parameters and
//! the CDATA of a macro the reader does not draw as text are not searched.
//!
//! # Why a hand-rolled scanner and not an HTML parser
//!
//! Storage format is not HTML: it is XML-shaped, it carries namespaced
//! elements no HTML parser models, and its CDATA sections hold the bodies of
//! code macros. A scanner that never fails is worth more than a parser that
//! sometimes does, because the failure mode of a body that would not parse is
//! a page that is neither drawn nor searchable.
//!
//! # Order matters, and it is the security-relevant half
//!
//! Tags are split off **before** entities are decoded. `&lt;script&gt;` in
//! the storage format is the *text* `<script>`, and it must come out as that
//! text; decoding first would manufacture a tag out of prose and then strip
//! it, silently deleting what the author wrote.

// The tag and entity reads are the shared HTML reader's (spec #2432), so a
// tag splits and an entity decodes the same way in the projection and the
// mention lookup.
pub(crate) use knobas_source::docs::html::{attr, split_tag, tag_name};

/// Plain text in, **storage format** out -- the other direction, and the only
/// one a write takes (issue #286).
///
/// `WriteOp::Comment` carries what the reader typed, because it is the same op
/// Jira and Gitea take and their comment fields are plain text. Confluence's
/// is not: a body posted as `representation: "storage"` is XHTML, so a `<` in
/// somebody's prose would either be dropped by the wiki's own sanitizer or
/// stored as the start of an element they did not write. Translating here is
/// this adapter's job.
///
/// The rules, and they are deliberately few:
///
/// * `&`, `<` and `>` are escaped, `&` **first** -- the mirror image of
///   the projection's "split tags before decoding". Escaping `<` first would then
///   escape the `&` of the `&lt;` it just wrote and produce `&amp;lt;`.
/// * A blank line starts a new `<p>`; a single newline inside a paragraph
///   becomes `<br/>`. That is what the Confluence editor does with the same
///   keystrokes, so a comment reads back the way it was typed.
/// * Text that is only whitespace produces the empty string rather than an
///   empty `<p>`. Confluence refuses an empty comment with a 400 carrying its
///   own sentence, which is a better message than one knobas would invent.
///
/// No attribute is ever composed here, so `"` and `'` are left alone: they are
/// legal character data and escaping them would put `&quot;` in the reader's
/// prose.
#[must_use]
pub(crate) fn from_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for paragraph in text.replace("\r\n", "\n").split("\n\n") {
        let lines: Vec<&str> = paragraph
            .split('\n')
            .map(str::trim_end)
            .skip_while(|line| line.trim().is_empty())
            .collect();
        // `skip_while` cannot reach a trailing blank run, so trim the tail too.
        let mut lines = lines.as_slice();
        while lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines = &lines[..lines.len() - 1];
        }
        if lines.is_empty() {
            continue;
        }
        out.push_str("<p>");
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                out.push_str("<br/>");
            }
            out.push_str(&escape(line));
        }
        out.push_str("</p>");
    }
    out
}

/// The Docs editor's plain text in, storage format out (#862): what a section
/// edit and a new page are written in (R-10.13, R-10.16).
///
/// `## ` (one to six `#`) starts a heading, `- ` or `* ` a list item, a blank
/// line a new paragraph, and a single newline inside one is a `<br/>`.
/// Everything else is text, escaped as [`from_text`] escapes it: no other
/// markup is read, so what a reader typed arrives as typed.
#[must_use]
pub(crate) fn from_plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut paragraph: Vec<&str> = Vec::new();
    let mut items: Vec<&str> = Vec::new();
    let flush = |out: &mut String, paragraph: &mut Vec<&str>, items: &mut Vec<&str>| {
        if !paragraph.is_empty() {
            out.push_str("<p>");
            out.push_str(
                &paragraph
                    .iter()
                    .map(|l| escape(l))
                    .collect::<Vec<_>>()
                    .join("<br/>"),
            );
            out.push_str("</p>");
            paragraph.clear();
        }
        if !items.is_empty() {
            out.push_str("<ul>");
            for item in items.iter() {
                out.push_str("<li>");
                out.push_str(&escape(item));
                out.push_str("</li>");
            }
            out.push_str("</ul>");
            items.clear();
        }
    };
    let text = text.replace("\r\n", "\n");
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut out, &mut paragraph, &mut items);
            continue;
        }
        let hashes = trimmed.len() - trimmed.trim_start_matches('#').len();
        if (1..=6).contains(&hashes)
            && let Some(heading) = trimmed[hashes..].strip_prefix(' ')
        {
            flush(&mut out, &mut paragraph, &mut items);
            out.push_str(&format!(
                "<h{hashes}>{}</h{hashes}>",
                escape(heading.trim())
            ));
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            if !paragraph.is_empty() {
                let mut none = Vec::new();
                flush(&mut out, &mut paragraph, &mut none);
            }
            items.push(item.trim());
            continue;
        }
        if !items.is_empty() {
            let mut none = Vec::new();
            flush(&mut out, &mut none, &mut items);
        }
        paragraph.push(trimmed);
    }
    flush(&mut out, &mut paragraph, &mut items);
    out
}

/// A panel macro (`info`, `note`, `warning`, `tip`) around `body`, which is
/// already storage format, with a `title` parameter when `title` is not empty
/// (*Edit section*, #975).
#[must_use]
pub(crate) fn panel(name: &str, title: &str, body: &str) -> String {
    let title = if title.is_empty() {
        String::new()
    } else {
        format!(
            "<ac:parameter ac:name=\"title\">{}</ac:parameter>",
            escape(title)
        )
    };
    format!(
        "<ac:structured-macro ac:name=\"{name}\" ac:schema-version=\"1\">{title}\
         <ac:rich-text-body>{body}</ac:rich-text-body></ac:structured-macro>"
    )
}

/// The three characters that are markup in character data, escaped in the one
/// order that is not self-defeating.
fn escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `body_text` a page with this body and no title gets
    /// (`knobas_source::docs::search_text` over the projection, #2435), the
    /// sync having looked up the credential's own key -- what
    /// [`crate::users::Directory`] always knows -- when `me` is set. A body
    /// with no `ri:user` in it reads the same either way.
    fn body_text(storage: &str, me: bool) -> String {
        let mut people = crate::blocks::People::new();
        if me {
            people.insert(
                "ff8080818f2a1b4c018f2a1c9d0e0001".to_owned(),
                crate::blocks::Person {
                    username: Some("knobas".to_owned()),
                    display_name: Some("knobas".to_owned()),
                },
            );
        }
        let content = knobas_source::docs::DocContent {
            version: None,
            editor_name: None,
            labels: Vec::new(),
            blocks: crate::blocks::to_blocks(storage, &people),
            comments: Vec::new(),
            sections: Vec::new(),
            history: Vec::new(),
            excerpt: None,
        };
        knobas_source::docs::search_text("", "", &content)
    }

    fn to_text(storage: &str) -> String {
        body_text(storage, false)
    }

    // -- plain text out to the wiki (issue #286) ---------------------------

    /// The whole point of the direction: what a reader types is **character
    /// data**, and a wiki that received it as markup would either eat it or
    /// store an element nobody wrote. `&` is escaped first, so the escapes
    /// this function writes are not escaped again.
    #[test]
    fn a_comment_is_escaped_before_it_becomes_markup() {
        assert_eq!(
            from_text("use <script> & the a > b case"),
            "<p>use &lt;script&gt; &amp; the a &gt; b case</p>"
        );
        // Not `&amp;lt;`: the order is what keeps this from doubling.
        assert!(!from_text("<b>").contains("&amp;lt;"));
    }

    /// gotcha 7, and the reason the order is what it is: escaped markup in the
    /// storage format is prose, and must come out as the prose it is rather
    /// than be decoded into a tag and then deleted.
    #[test]
    fn escaped_markup_is_text_and_survives_as_text() {
        assert_eq!(
            to_text("<p>write &lt;script&gt;alert(1)&lt;/script&gt; here</p>"),
            "write <script>alert(1)</script> here"
        );
        assert_eq!(to_text("<p>a &amp;lt; b</p>"), "a &lt; b");
    }

    /// **The detection rule, stated as a test.** A Confluence mention is
    /// `<ac:link><ri:user …/></ac:link>`, and what reaches the mirror's
    /// `body_text` is the `@name` a person typed to make it -- which is what
    /// `knobas_core::inbox`'s mention rule reads.
    ///
    /// Both spellings, because a Data Center editor writes the key and the
    /// REST API accepts the name: `ri:username` names the account outright,
    /// `ri:userkey` is resolved against the one key this adapter knows.
    #[test]
    fn a_user_link_renders_as_the_at_name_the_mention_rule_reads() {
        assert_eq!(
            body_text(
                "<p><ac:link><ri:user ri:username=\"knobas\" /></ac:link> can you add the \
                 SLA?</p>",
                true
            ),
            "@knobas can you add the SLA?"
        );
        assert_eq!(
            body_text(
                "<p><ac:link><ri:user ri:userkey=\"ff8080818f2a1b4c018f2a1c9d0e0001\" \
                 /></ac:link> can you add the SLA?</p>",
                true
            ),
            "@knobas can you add the SLA?"
        );
    }

    /// **The negative control, and the one that matters.** A link naming
    /// somebody *else* renders as somebody else -- a renderer that resolved
    /// every key to the configured account would put every colleague's
    /// mentions in my inbox, which is the failure this pins.
    ///
    /// An unresolvable key renders as **nothing**: ADR-0007's miss direction,
    /// and the cost is a mention of somebody knobas is not configured as.
    #[test]
    fn a_link_that_is_not_mine_never_renders_as_me() {
        assert_eq!(
            body_text(
                "<p><ac:link><ri:user ri:username=\"mara.lindqvist\" /></ac:link> ping</p>",
                true
            ),
            "@mara.lindqvist ping"
        );
        assert_eq!(
            body_text(
                "<p><ac:link><ri:user ri:userkey=\"2c9080f0-somebody-else\" /></ac:link> \
                 ping</p>",
                true
            ),
            "ping",
            "an unresolvable key is a miss, not a guess"
        );
        // And with no account at all -- a source whose `username` was never
        // filled in -- a key resolves to nothing while a name still renders.
        assert_eq!(
            body_text(
                "<p><ac:link><ri:user ri:userkey=\"ff8080818f2a1b4c018f2a1c9d0e0001\" \
                 /></ac:link> ping</p>",
                false
            ),
            "ping"
        );
    }

    /// A malformed or empty user link contributes nothing and takes nothing
    /// down with it: an element with no attribute at all, an attribute with no
    /// value, an unquoted value, an empty value, and the `ri:username`
    /// substring hazard -- `attr` must not read `ri:username`'s value when it
    /// was asked for `ri:userkey`, nor find `ri:userkey` inside a longer
    /// attribute name.
    #[test]
    fn a_malformed_user_link_is_a_miss_and_the_body_still_reads() {
        for tag in [
            "<ri:user/>",
            "<ri:user ri:userkey/>",
            "<ri:user ri:userkey=/>",
            "<ri:user ri:userkey=ff8080818f2a1b4c018f2a1c9d0e0001/>",
            "<ri:user ri:userkey=\"\"/>",
            "<ri:user ri:username=\"\"/>",
            "<ri:user data-ri:userkey=\"ff8080818f2a1b4c018f2a1c9d0e0001\"/>",
        ] {
            assert_eq!(
                body_text(&format!("<p>before{tag}after</p>"), true),
                "beforeafter",
                "{tag} must render as nothing"
            );
        }
        // A `<` that never closes is the text it was and nothing is
        // rendered from it -- the module's own rule, unchanged by mentions,
        // and the reason a truncated body is searchable rather than empty.
        assert_eq!(
            body_text("<p>before<ri:user ri:username=\"knobas\"", true),
            "before<ri:user ri:username=\"knobas\""
        );
    }
}
