//! One Confluence page → one [`SyncItem`], per contract §4.1
//! "Normalization".

use chrono::{DateTime, Utc};
use knobas_core::entity::EntityRef;
use knobas_source::SyncItem;

use crate::model::RawContent;

/// Map one page, in the namespace of the instance that fetched it.
///
/// `source_id` is `SourceInstance::id` and never the adapter kind (P10): two
/// Confluences are `confluence` and `confluence-eu`, and their items must not
/// collide.
///
/// `raw` is the record as the sync completed it, its mentions' users looked
/// up ([`crate::users`]): `body_text` is the shared search text over this
/// adapter's own projection of the payload stored beside it (#2435), so a
/// mention reads as the `@name` the inbox's mention rule reads exactly where
/// the reader can name it.
pub(crate) fn to_sync_item(source_id: &str, base_url: &str, raw: &RawContent) -> SyncItem {
    let content = &raw.content;
    let title = content.title.clone().unwrap_or_default();
    let payload = with_mentions(with_position(&raw.raw));
    let body_text = search_text(&title, &payload);
    SyncItem {
        // **The content id, never the title.** A page renamed in Confluence
        // keeps its id, so every link, note and worklog knobas drew to it
        // survives the rename -- which is the criterion, and which a
        // title-shaped or space-and-title-shaped key could not do.
        entity: EntityRef::new(source_id, &content.id),
        kind: crate::KIND_PAGE.to_owned(),
        title,
        body_text,
        // §4.1 "the source's username string". The person who made the
        // version this record *is* -- which is what `updated_at` is the time
        // of, so the two answer about the same event. A page nobody has edited
        // since it was created falls back to its creator rather than to
        // nothing.
        author: version_author(raw).or_else(|| created_by(raw)),
        // The source's own timestamp, never now() -- and the newest one this
        // record carries, page **and** discussion.
        //
        // The discussion half is not a flourish, it is what makes a Confluence
        // page answer the same question a Jira issue does. `body_text` has
        // always been the page plus its comments, so "when did this item last
        // change" has to mean the newest of the two; and a comment in
        // Confluence is separate content that does *not* move its page's
        // `version.when`. Dating the page by its own edit alone would leave a
        // page commented on this morning dated a year ago -- and every reader
        // that filters on recency, the inbox's mention window
        // (`knobas_core::inbox::WINDOW_DAYS`) first among them, would drop it.
        // Jira gets this for free: posting a comment moves `fields.updated`.
        //
        // **This is not the cursor's idea of changed, and must not become
        // it.** `crate::sync` walks and clamps on the page's own
        // `version.when`, because that is what CQL's `lastmodified` matches
        // for a page; the comment walk is how a comment is reached instead. A
        // record whose comments carry no `version` -- a server that would not
        // expand that deeply -- falls back to the page's stamp, which is the
        // miss direction and the behaviour before the expansion was asked for.
        updated_at: newest_change(raw),
        payload,
        // P5: the page Confluence itself names in `_links.webui`, on the base
        // URL the user typed -- which is the one reachable from the user's
        // machine, unlike `_links.base`, which is whatever the instance
        // believes it is called. `None` where the server said nothing rather
        // than a URL knobas composed: *Open in browser* is simply absent then.
        web_url: content
            .links
            .as_ref()
            .and_then(|l| l.webui.as_deref())
            .filter(|webui| !webui.trim().is_empty())
            .map(|webui| {
                format!(
                    "{}/{}",
                    base_url.trim_end_matches('/'),
                    webui.trim_start_matches('/')
                )
            }),
        // A CQL search cannot report deletions; the engine's full-sync sweep
        // tombstones what stopped coming back (contract §4.1).
        deleted: false,
    }
}

/// The key a page's payload keeps its place among its siblings at (#953),
/// which the descriptor declares as `position`.
pub(crate) const POSITION: &str = "position";

/// The key a page's payload keeps the accounts it mentions at (#2683),
/// which the descriptor declares as the page's `mentions`.
pub(crate) const MENTIONS: &str = "mentions";

/// The record with the accounts it mentions beside it at [`MENTIONS`]
/// (#2683): every user link of its body and of its comments that names an
/// account, by `ri:username` or by a key the record or the sync's lookup
/// resolves ([`crate::blocks`]' `People`), once each in the order the page
/// draws them. The Inbox's *mentioned* rule reads it, and no text: a page
/// has no declared thread, so its comments' mentions are the page's, dated
/// by the page's own date, which follows its discussion ([`newest_change`]).
/// **Always written**, an empty list where nothing is mentioned, so the data
/// check tells "nobody" from a misspelt path.
fn with_mentions(mut payload: serde_json::Value) -> serde_json::Value {
    let mut names: Vec<String> = Vec::new();
    if let Some(content) = crate::blocks::doc_content(crate::KIND_PAGE, &payload) {
        let drawn = serde_json::to_value(&content).unwrap_or_default();
        mentioned(&drawn, &mut names);
    }
    if let Some(record) = payload.as_object_mut() {
        record.insert(MENTIONS.to_owned(), serde_json::json!(names));
    }
    payload
}

/// Each account a drawn mention (`{"type": "mention", "user": …}`) names,
/// anywhere in `drawn`, appended to `names` once.
fn mentioned(drawn: &serde_json::Value, names: &mut Vec<String>) {
    match drawn {
        serde_json::Value::Object(node) => {
            if node.get("type").and_then(serde_json::Value::as_str) == Some("mention")
                && let Some(user) = node
                    .get("user")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                && !names.iter().any(|n| n == user)
            {
                names.push(user.to_owned());
            }
            node.values().for_each(|value| mentioned(value, names));
        }
        serde_json::Value::Array(items) => items.iter().for_each(|item| mentioned(item, names)),
        _ => {}
    }
}

/// The record, with Confluence's `extensions.position` beside it at
/// [`POSITION`] where that is a whole number (#953). Confluence answers
/// `"none"` for a page whose parent's children nobody reordered, which is
/// title order; the key is then absent and the Docs tree orders that page by
/// title.
fn with_position(raw: &serde_json::Value) -> serde_json::Value {
    let mut payload = raw.clone();
    if let (Some(position), Some(record)) = (position_of(raw), payload.as_object_mut()) {
        record.insert(POSITION.to_owned(), position.into());
    }
    payload
}

/// A record's `extensions.position` where it is a whole number, and `None`
/// for title order (`"none"`) or a record that carries none. The one reading
/// of it, shared by the payload and the positions sweep (#1138).
pub(crate) fn position_of(raw: &serde_json::Value) -> Option<i64> {
    raw.pointer("/extensions/position")
        .and_then(serde_json::Value::as_i64)
}

/// The newest `version.when` on the record: the page's own, or a comment's
/// where the discussion has moved on since. `None` for a record nothing dated.
fn newest_change(raw: &RawContent) -> Option<DateTime<Utc>> {
    let page = raw
        .content
        .version
        .as_ref()
        .and_then(|v| v.when.as_deref())
        .and_then(crate::time::parse_time);
    raw.content
        .children
        .as_ref()
        .and_then(|c| c.comment.as_ref())
        .map(|c| c.results.as_slice())
        .unwrap_or_default()
        .iter()
        .filter_map(|c| {
            c.content
                .version
                .as_ref()
                .and_then(|v| v.when.as_deref())
                .and_then(crate::time::parse_time)
        })
        .chain(page)
        .max()
}

fn version_author(raw: &RawContent) -> Option<String> {
    raw.content
        .version
        .as_ref()
        .and_then(|v| v.by.as_ref())
        .and_then(|u| u.username.clone())
}

fn created_by(raw: &RawContent) -> Option<String> {
    raw.content
        .history
        .as_ref()
        .and_then(|h| h.created_by.as_ref())
        .and_then(|u| u.username.clone())
}

/// `body_text` (#2435; `knobas_source::docs::search_text`): what the reader
/// draws of the page and its comments, with the Docs search's marks, a link
/// with no space in the page's own. A record the projection cannot read (no
/// storage body) is its title, so it is still found by it.
fn search_text(title: &str, payload: &serde_json::Value) -> String {
    let space = payload
        .pointer("/space/key")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    match crate::blocks::doc_content(crate::KIND_PAGE, payload) {
        Some(content) => knobas_source::docs::search_text(title, space, &content),
        None => title.trim().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The seeded page as the real server answers it, with the expansions
    /// [`crate::api::EXPAND`] asks for. Every path asserted below is one
    /// `tests/live_confluence_seeded.rs` re-asserts against Confluence itself
    /// -- this fixture is a convenience, never the witness (ADR-0013).
    fn a_page() -> RawContent {
        serde_json::from_value(json!({
            "id": "98307",
            "type": "page",
            "status": "current",
            "title": "SEPA payout retry design",
            "space": { "key": "ENG", "name": "Engineering", "type": "global" },
            "body": {
                "storage": {
                    "value": "<h2>Backoff policy</h2><p>base 30 s, factor 2, max 5 attempts.</p>",
                    "representation": "storage"
                }
            },
            "version": {
                "number": 3,
                "when": "2026-08-22T12:40:00.000+02:00",
                "by": { "username": "knobas", "displayName": "knobas" }
            },
            "history": { "createdBy": { "username": "mara.lindqvist" } },
            "ancestors": [
                { "id": "65537", "title": "Engineering", "type": "page" },
                { "id": "65540", "title": "Payments", "type": "page" }
            ],
            "children": {
                "comment": {
                    "results": [{
                        "id": "98320",
                        "type": "comment",
                        "body": { "storage": { "value": "<p>@Mara can you add the SLA?</p>" } }
                    }],
                    "size": 1,
                    "_links": {}
                }
            },
            "_links": { "webui": "/display/ENG/SEPA+payout+retry+design" }
        }))
        .expect("the golden page is a valid content record")
    }

    /// Contract §4.1 normalization, and the criterion's key form
    /// `confluence:<content id>`.
    #[test]
    fn maps_a_page_the_way_the_conventions_say() {
        let item = to_sync_item("confluence", "http://127.0.0.1:8090", &a_page());
        assert_eq!(item.entity.to_string(), "confluence:98307");
        assert_eq!(item.kind, crate::KIND_PAGE);
        assert_eq!(item.title, "SEPA payout retry design");
        // The person who made this version, in the source's own spelling.
        assert_eq!(item.author.as_deref(), Some("knobas"));
        assert_eq!(
            item.updated_at.map(|t| t.to_rfc3339()),
            Some("2026-08-22T10:40:00+00:00".to_owned())
        );
        // P5: the path Confluence itself named, on the URL the user typed.
        assert_eq!(
            item.web_url.as_deref(),
            Some("http://127.0.0.1:8090/display/ENG/SEPA+payout+retry+design")
        );
        assert!(!item.deleted, "a CQL search cannot report deletions");
    }

    /// #953: Confluence's `extensions.position` is kept at `position` where it
    /// is a whole number, and nowhere where it is `"none"` or absent.
    #[test]
    fn a_page_keeps_its_place_among_its_siblings_where_confluence_gives_one() {
        let position_of = |extensions: Option<serde_json::Value>| {
            let mut raw = a_page();
            if let Some(e) = extensions {
                raw.raw["extensions"] = e;
            }
            to_sync_item("confluence", "http://x", &raw).payload["position"].clone()
        };
        assert_eq!(position_of(Some(json!({"position": 3}))), json!(3));
        assert_eq!(position_of(Some(json!({"position": 0}))), json!(0));
        assert_eq!(position_of(Some(json!({"position": "none"}))), json!(null));
        assert_eq!(position_of(Some(json!({"position": 1.5}))), json!(null));
        assert_eq!(position_of(None), json!(null));
    }

    /// The identity criterion, made a test: **the id, not the title**. A page
    /// renamed in Confluence is the same entity, so every link drawn to it
    /// survives -- and a title in the key would have broken all of them.
    #[test]
    fn a_renamed_page_is_the_same_entity() {
        let before = to_sync_item("confluence", "http://x.example", &a_page());
        let mut renamed = a_page();
        renamed.raw["title"] = json!("SEPA payout retry design (v2)");
        renamed.content.title = Some("SEPA payout retry design (v2)".to_owned());
        let after = to_sync_item("confluence", "http://x.example", &renamed);
        assert_eq!(after.entity, before.entity);
        assert_ne!(after.title, before.title);
    }

    /// `body_text` = title + the storage format **stripped to text** + the
    /// comment texts, blank-line joined. No markup reaches it: that is the
    /// criterion, and it is roadmap §4 gotcha 7 at the same time. Since #860
    /// a heading's line carries the section mark and a comment opens under a
    /// line naming its author (here nobody), so a snippet can say where it is.
    #[test]
    fn body_text_is_the_stripped_body_and_the_discussion() {
        let item = to_sync_item("confluence", "http://x.example", &a_page());
        assert_eq!(
            item.body_text,
            "SEPA payout retry design\n\n\u{1e}Backoff policy\nbase 30 s, factor 2, max 5 \
             attempts.\n\n\u{1f}\n@Mara can you add the SLA?"
        );
        assert!(!item.body_text.contains('<'), "{}", item.body_text);
    }

    /// The section heading is kept beside the indexed text, a comment's
    /// author beside its words, and every page the body links to is a line
    /// of its own, in the page's space where the link names none (#860, #861).
    #[test]
    fn body_text_keeps_sections_commenters_and_page_links() {
        use knobas_source::docs::indexed::{Part, read};
        let mut raw = a_page();
        raw.raw["body"]["storage"]["value"] = json!(
            "<p>Why.</p><h2>Backoff policy</h2><p>See <ac:link><ri:page ri:content-title=\"Retry budget\" /></ac:link> \
             and <ac:link><ri:page ri:space-key=\"OPS\" ri:content-title=\"Payout &amp; worker\" /></ac:link>.</p>\
             <h3>Cap</h3><p>Five, see <ac:link><ri:page ri:content-title=\"Retry budget\" /></ac:link>.</p>"
        );
        raw.raw["children"]["comment"]["results"][0]["history"] =
            json!({"createdBy": {"username": "priya", "displayName": "Priya Nair"}});
        let raw: RawContent = serde_json::from_value(raw.raw).unwrap();
        let item = to_sync_item("confluence", "http://x.example", &raw);
        let read = read(&item.body_text);
        let parts: Vec<(Part, &str)> = read
            .runs
            .iter()
            .map(|r| (r.part.clone(), r.text.as_str()))
            .collect();
        assert_eq!(
            parts,
            vec![
                (Part::Lead, "SEPA payout retry design\n\nWhy."),
                (
                    Part::Section("Backoff policy".into()),
                    "See Retry budget and Payout & worker."
                ),
                (Part::Section("Cap".into()), "Five, see Retry budget."),
                (
                    Part::Comment("Priya Nair".into()),
                    "@Mara can you add the SLA?"
                ),
            ]
        );
        assert_eq!(
            read.links,
            vec![
                ("ENG".to_owned(), "Retry budget".to_owned()),
                ("OPS".to_owned(), "Payout & worker".to_owned()),
            ]
        );
    }

    /// **`updated_at` follows the discussion** -- the fix the inbox's mention
    /// window needs, and the thing Jira gives for free.
    ///
    /// A comment in Confluence is separate content and does not move its
    /// page's `version.when`, so a page commented on this morning would
    /// otherwise be dated by whatever edit it last had. Every reader that
    /// filters on recency would drop it, `knobas_core::inbox`'s
    /// `WINDOW_DAYS` first among them -- which is precisely the case the
    /// comment walk exists to reach.
    ///
    /// Three arms, because the direction matters in each: a newer comment
    /// wins, an older one does not drag the page backwards, and a comment
    /// whose `version` the server would not expand leaves the page's own stamp
    /// standing rather than nothing (the miss direction).
    #[test]
    fn updated_at_is_the_newest_of_the_page_and_its_discussion() {
        let stamped = |when: &str| {
            let mut page = a_page();
            page.raw["children"]["comment"]["results"][0]["version"] =
                json!({ "number": 1, "when": when });
            page.content
                .children
                .as_mut()
                .unwrap()
                .comment
                .as_mut()
                .unwrap()
                .results[0]
                .content
                .version = Some(
                serde_json::from_value(json!({ "number": 1, "when": when })).expect("a version"),
            );
            to_sync_item("confluence", "http://x.example", &page)
                .updated_at
                .map(|t| t.to_rfc3339())
        };
        // The page's own edit is 2026-08-22T10:40:00Z.
        assert_eq!(
            stamped("2026-09-03T09:00:00.000Z").as_deref(),
            Some("2026-09-03T09:00:00+00:00"),
            "a comment written after the last edit is when this item last changed"
        );
        assert_eq!(
            stamped("2026-07-01T09:00:00.000Z").as_deref(),
            Some("2026-08-22T10:40:00+00:00"),
            "an older comment must not drag the page's date backwards"
        );
        // The unexpanded case: the fixture's comment carries no `version`.
        assert_eq!(
            to_sync_item("confluence", "http://x.example", &a_page())
                .updated_at
                .map(|t| t.to_rfc3339())
                .as_deref(),
            Some("2026-08-22T10:40:00+00:00"),
            "a comment the server would not date leaves the page's own stamp standing"
        );
    }

    /// Spec §3a: `payload` is the raw record, so a later mapping can
    /// re-project it without re-syncing -- which is precisely what the next
    /// ticket's storage-format renderer does. The **verbatim** storage format
    /// is the half that matters, and it is the half `body_text` threw away.
    #[test]
    fn payload_keeps_the_storage_format_verbatim() {
        let item = to_sync_item("confluence", "http://x.example", &a_page());
        assert_eq!(
            item.payload["body"]["storage"]["value"],
            "<h2>Backoff policy</h2><p>base 30 s, factor 2, max 5 attempts.</p>"
        );
        assert_eq!(item.payload["body"]["storage"]["representation"], "storage");
        // ADR-0010: a space is Confluence's project, and this is where a
        // reader outside the adapter finds its key and its name.
        assert_eq!(item.payload["space"]["key"], "ENG");
        assert_eq!(item.payload["space"]["name"], "Engineering");
        // The ancestors, outermost first, which is the order a path is read in.
        assert_eq!(item.payload["ancestors"][0]["title"], "Engineering");
        assert_eq!(item.payload["ancestors"][1]["title"], "Payments");
        // The comments, at Confluence's own path.
        assert_eq!(
            item.payload["children"]["comment"]["results"][0]["id"],
            "98320"
        );
        assert_eq!(item.payload["version"]["number"], 3);
    }

    /// **A page sits under its ancestors, every one of them** (ADR-0018,
    /// #599). The descriptor declares the page's parent chain on the
    /// `ancestors` the mapped payload keeps, outermost first, each answering
    /// to its **title**; and a page's own record carries `title` at its root,
    /// which is how `under:` returns the ancestor itself when it is mirrored.
    /// Read through `knobas_core::payload`'s resolvers over the descriptor's
    /// own declaration and the payload `to_sync_item` stores, so a declaration
    /// and a mapping that drifted apart fail here.
    #[test]
    fn a_page_declares_its_ancestors_as_its_parent_chain_answered_to_by_title() {
        use knobas_core::payload::{ResolvedParent, resolve_names_as_parent, resolve_parents};
        let declarations = crate::descriptor_template().payload_paths;
        let declared = &declarations
            .iter()
            .find(|paths| paths.kind == crate::KIND_PAGE)
            .expect("a page declares its paths")
            .parent;

        let item = to_sync_item("confluence", "http://x.example", &a_page());
        assert_eq!(
            resolve_parents(&item.payload, declared),
            vec![
                ResolvedParent {
                    kind: "page".to_owned(),
                    names: vec!["Engineering".to_owned()],
                },
                ResolvedParent {
                    kind: "page".to_owned(),
                    names: vec!["Payments".to_owned()],
                },
            ],
            "the whole chain, outermost first, each by its title"
        );
        assert_eq!(
            resolve_names_as_parent(&item.payload, "page", &declarations),
            vec!["SEPA payout retry design".to_owned()],
            "a mirrored page answers to its own title as someone's ancestor"
        );

        // A top-level page names an empty chain: an answer, not a miss.
        let mut top = a_page();
        top.raw["ancestors"] = json!([]);
        let item = to_sync_item("confluence", "http://x.example", &top);
        assert!(resolve_parents(&item.payload, declared).is_empty());
    }

    /// A page nobody has edited since it was created -- four of the five
    /// fixture pages -- still has an author, and it is the creator.
    #[test]
    fn a_page_whose_version_names_nobody_falls_back_to_its_creator() {
        let mut page = a_page();
        page.content.version.as_mut().unwrap().by = None;
        assert_eq!(
            to_sync_item("confluence", "http://x.example", &page)
                .author
                .as_deref(),
            Some("mara.lindqvist")
        );
        // And a record naming nobody at all has no author rather than a guess.
        page.content.history = None;
        assert_eq!(
            to_sync_item("confluence", "http://x.example", &page).author,
            None
        );
    }

    /// An empty page is a page: the *Standup protocols* parent the fixture
    /// creates has no body and no comments, and it must still be findable by
    /// its title.
    #[test]
    fn an_empty_page_is_its_title_and_nothing_else() {
        let page: RawContent = serde_json::from_value(json!({
            "id": "98400",
            "title": "Standup protocols",
            "body": { "storage": { "value": "", "representation": "storage" } },
            "version": { "number": 1, "when": "2026-08-21T00:00:00.000+02:00" },
            "_links": { "webui": "/display/ENG/Standup+protocols" }
        }))
        .unwrap();
        let item = to_sync_item("confluence", "http://x.example", &page);
        assert_eq!(item.body_text, "Standup protocols");
        assert_eq!(item.author, None);
        assert_eq!(item.entity.to_string(), "confluence:98400");
    }

    /// P5: a source that names no page gets no *Open in browser* rather than a
    /// URL knobas invented. A blank `webui` is the same absence as a missing
    /// one -- it would otherwise compose to the instance's front page, which
    /// is a link that works and goes to the wrong place.
    #[test]
    fn a_page_with_no_web_link_has_no_web_url() {
        let mut page = a_page();
        page.content.links = None;
        assert_eq!(
            to_sync_item("confluence", "http://x.example", &page).web_url,
            None
        );

        let mut blank = a_page();
        blank.content.links.as_mut().unwrap().webui = Some("  ".to_owned());
        assert_eq!(
            to_sync_item("confluence", "http://x.example", &blank).web_url,
            None
        );
    }

    /// The instance id is the namespace (P10), so a second Confluence does not
    /// collide with the first -- and a base URL the user pasted with a
    /// trailing slash must not produce `…example//display/…`.
    #[test]
    fn the_namespace_is_the_instance_id_and_the_base_url_does_not_double() {
        let item = to_sync_item(
            "confluence-eu",
            "https://wiki.eu.example/confluence/",
            &a_page(),
        );
        assert_eq!(item.entity.namespace, "confluence-eu");
        assert_eq!(
            item.web_url.as_deref(),
            Some("https://wiki.eu.example/confluence/display/ENG/SEPA+payout+retry+design")
        );
    }

    /// Search follows the drawing (#2435): `body_text` is the shared
    /// function over the page's own projection, so a word only a table cell
    /// holds is found in its section, and what the reader does not draw as
    /// text -- a macro's parameters, an embed's script -- is not. An embed's
    /// shown words are (#2440).
    #[test]
    fn body_text_is_the_drawn_blocks_and_nothing_the_reader_does_not_draw() {
        use knobas_source::docs::indexed::{Part, read};
        let mut raw = a_page();
        raw.raw["body"]["storage"]["value"] = json!(
            "<h2>Limits</h2><table><tbody><tr><th>Queue</th><th>Cap</th></tr>\
             <tr><td><p>payouts</p></td><td>forty per minute</td></tr></tbody></table>\
             <ac:structured-macro ac:name=\"code\"><ac:parameter ac:name=\"title\">Flagged</ac:parameter>\
             <ac:plain-text-body><![CDATA[select 1;]]></ac:plain-text-body></ac:structured-macro>\
             <ac:structured-macro ac:name=\"html\"><ac:plain-text-body><![CDATA[<b>Swagger</b>\
             <script>var secret = 1;</script>]]></ac:plain-text-body></ac:structured-macro>"
        );
        let raw: RawContent = serde_json::from_value(raw.raw).unwrap();
        let item = to_sync_item("confluence", "http://x.example", &raw);
        let read = read(&item.body_text);
        let limits = read
            .runs
            .iter()
            .find(|r| r.part == Part::Section("Limits".into()))
            .expect("the Limits section");
        // An `html` macro is an embed (#2440): the words it shows are the
        // page's, its script's are not.
        assert_eq!(
            limits.text,
            "Queue\nCap\npayouts\nforty per minute\nselect 1;\nSwagger"
        );
        for absent in ["Flagged", "secret", "script", "html", "<"] {
            assert!(
                !item.body_text.contains(absent),
                "{absent:?} in {:?}",
                item.body_text
            );
        }
    }

    /// The shared function is the one writer: whatever the projection draws
    /// is what `body_text` holds, here for the seeded page with its mentions
    /// resolved through the users the sync looked up.
    #[test]
    fn body_text_is_the_shared_function_over_the_projection() {
        let mut raw = a_page();
        raw.raw["body"]["storage"]["value"] =
            json!("<p>Ask <ac:link><ri:user ri:userkey=\"k-ops\" /></ac:link>first.</p>");
        raw.raw["mentioned_users"] =
            json!([{"userKey": "k-ops", "username": "ops.lead", "displayName": "Ops Lead"}]);
        let raw: RawContent = serde_json::from_value(raw.raw).unwrap();
        let item = to_sync_item("confluence", "http://x.example", &raw);
        let content = crate::blocks::doc_content(crate::KIND_PAGE, &item.payload).unwrap();
        assert_eq!(
            item.body_text,
            knobas_source::docs::search_text(&item.title, "ENG", &content)
        );
        assert!(
            item.body_text.contains("@ops.lead first."),
            "{}",
            item.body_text
        );
    }

    /// **The adapter says who a page mentions** (#2683): the accounts its
    /// body's and its comments' user links name, by `ri:username` or by a
    /// key the record or the sync's lookup resolves, at the payload's
    /// `mentions`, once each. A key nobody resolves mentions nobody, and
    /// `@name` typed as text is no Confluence mention. Written on every page,
    /// an empty list where nothing is mentioned.
    #[test]
    fn a_page_declares_the_accounts_its_body_and_comments_mention() {
        let mut raw = a_page();
        raw.raw["body"]["storage"]["value"] = json!(
            "<p><ac:link><ri:user ri:userkey=\"k-ops\" /></ac:link> and \
             <ac:link><ri:user ri:userkey=\"k-nobody\" /></ac:link>, ask @jonas.</p>"
        );
        raw.raw["mentioned_users"] =
            json!([{"userKey": "k-ops", "username": "ops.lead", "displayName": "Ops Lead"}]);
        raw.raw["children"]["comment"]["results"] = json!([{
            "id": "1", "type": "comment", "title": "Re: page",
            "body": { "storage": { "value":
                "<p><ac:link><ri:user ri:username=\"mara.lindqvist\" /></ac:link> and \
                 <ac:link><ri:user ri:userkey=\"k-ops\" /></ac:link></p>",
                "representation": "storage" } },
        }]);
        let raw: RawContent = serde_json::from_value(raw.raw).unwrap();
        let item = to_sync_item("confluence", "http://x.example", &raw);
        assert_eq!(
            item.payload["mentions"],
            json!(["ops.lead", "mara.lindqvist"])
        );

        let quiet = to_sync_item("confluence", "http://x.example", &a_page());
        assert_eq!(quiet.payload["mentions"], json!([]));
    }
}
