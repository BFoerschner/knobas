//! The Docs reader's two reads (#859, ADR-0022) through their command bodies,
//! `docs_tree_inner` and `docs_page_inner`, over the embedded PostgreSQL with
//! Confluence pages stored the way the adapter stores them.
//!
//! This file's database is its own (#572). Every test configures a source id
//! nothing else holds, so the trees and pages it reads are its own. The page
//! read last is the newest visit in the whole database, so a test that asserts
//! it takes a database of its own ([`scratch`], #1907). The
//! identity `@me` resolves to includes `mara`, the username the Confluence
//! sources here are configured with.

use knobas_app::commands::entity::{
    create_link_inner, docs_create_page_payload, docs_edit_section_payload,
    docs_export_markdown_inner, docs_page_inner, docs_search_inner, docs_tree_inner,
    move_notes_payloads,
};
use knobas_app::docs::DocsScope;
use knobas_app::sources::Registry;
use knobas_source::docs::indexed::{comment_line, link_line, section_line};
use knobas_source::docs::{DocBlock, EmbedContent, Inline, ListItem, Unfilled};
use serde_json::{Value, json};

async fn pool() -> sqlx::PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    pool
}

/// A database of its own, for a test that asserts a read answering one
/// database-wide value (`last_read` is the newest visit to any live page):
/// on the shared database another test's visit decides it by scheduling (#1907).
async fn scratch(label: &str) -> sqlx::PgPool {
    let scratch = knobas_db::test_util::scratch_database(label).await;
    scratch
        .pool(2)
        .await
        .expect("a pool on the scratch database")
}

/// A Confluence source nothing else in this database uses.
async fn confluence(pool: &sqlx::PgPool) -> String {
    let id = format!("conf{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    crate::support::source_config(
        pool,
        &id,
        "confluence",
        "Confluence",
        &serde_json::json!({"username": "mara"}),
    )
    .await;
    id
}

async fn item(
    pool: &sqlx::PgPool,
    id: &str,
    source: &str,
    kind: &str,
    title: &str,
    payload: Value,
) {
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, $2, $3)")
        .bind(id)
        .bind(kind)
        .bind(title)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, author, payload, \
           item_updated_at, web_url)
         values ($1, $2, $3, $4, '', 'tomasz', $5, now(), 'http://x/pages/1')",
    )
    .bind(id)
    .bind(source)
    .bind(kind)
    .bind(title)
    .bind(payload)
    .execute(pool)
    .await
    .unwrap();
}

/// A Confluence page record in the shape `api::EXPAND` asks for: its space,
/// its ancestors (outermost first), its body.
fn page_payload(space: &str, ancestors: &[&str], storage: &str) -> Value {
    json!({
        "type": "page",
        "space": {"key": space, "name": format!("{space} space")},
        "ancestors": ancestors.iter().map(|t| json!({"id": "1", "title": t})).collect::<Vec<_>>(),
        "body": {"storage": {"value": storage}},
        "version": {"number": 7, "by": {"username": "tomasz", "userKey": "k-tw", "displayName": "Tomasz Wójcik"}},
        "metadata": {"labels": {"results": [{"name": "ops"}, {"name": "runbook"}]}},
        "children": {"comment": {"results": [{
            "body": {"storage": {"value": "<p>Thanks <ac:link><ri:user ri:username=\"mara\" /></ac:link></p>"}},
            "history": {"createdBy": {"username": "priya", "displayName": "Priya Nair", "userKey": "k-pn"},
                        "createdDate": "2026-08-19T10:00:00.000Z"}
        }]}}
    })
}

async fn page(
    pool: &sqlx::PgPool,
    source: &str,
    id: &str,
    title: &str,
    space: &str,
    ancestors: &[&str],
    storage: &str,
) -> String {
    let entity = format!("{source}:{id}");
    item(
        pool,
        &entity,
        source,
        "page",
        title,
        page_payload(space, ancestors, storage),
    )
    .await;
    entity
}

/// The tree is the declared parent chain: each page hangs under the innermost
/// name of its chain, a page whose parent the mirror does not hold sits at the
/// top, and each space is named from its pages.
#[tokio::test]
async fn the_tree_hangs_each_page_under_its_declared_parent() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let home = page(&pool, &src, "1", "Ops home", "OPS", &[], "<p>Home</p>").await;
    let runbooks = page(&pool, &src, "2", "Runbooks", "OPS", &["Ops home"], "").await;
    let restart = page(
        &pool,
        &src,
        "3",
        "Payout worker restart",
        "OPS",
        &["Ops home", "Runbooks"],
        "",
    )
    .await;
    let orphan = page(&pool, &src, "4", "Orphan", "OPS", &["Not synced"], "").await;
    let other = page(&pool, &src, "5", "Eng home", "ENG", &[], "").await;

    let tree = docs_tree_inner(&pool, &Registry::for_process())
        .await
        .unwrap();
    let mine: Vec<_> = tree.spaces.iter().filter(|s| s.source_id == src).collect();
    assert_eq!(
        mine.iter()
            .map(|s| (s.key.as_str(), s.name.as_deref()))
            .collect::<Vec<_>>(),
        vec![("ENG", Some("ENG space")), ("OPS", Some("OPS space"))]
    );
    assert_eq!(mine[0].pages.len(), 1);
    assert_eq!(mine[0].pages[0].entity_id, other);
    let parent_of = |id: &str| {
        mine[1]
            .pages
            .iter()
            .find(|p| p.entity_id == id)
            .unwrap_or_else(|| panic!("{id} is in the OPS tree"))
            .parent
            .clone()
    };
    assert_eq!(parent_of(&home), None);
    assert_eq!(parent_of(&runbooks), Some(home.clone()));
    assert_eq!(parent_of(&restart), Some(runbooks.clone()));
    assert_eq!(
        parent_of(&orphan),
        None,
        "a parent the mirror does not hold is no parent"
    );
    assert_eq!(
        mine[1]
            .pages
            .iter()
            .map(|p| p.title.as_str())
            .collect::<Vec<_>>(),
        vec!["Ops home", "Orphan", "Payout worker restart", "Runbooks"],
        "ordered by title"
    );
}

/// Each space carries its source's name (the live run on #2479): the live
/// Confluence's *Engineering* and the mock's read the same in Docs, and the
/// reader tells them apart by where they come from.
#[tokio::test]
async fn each_space_names_its_source() {
    let pool = pool().await;
    let live = confluence(&pool).await;
    let mock = confluence(&pool).await;
    sqlx::query("update knobas.source_config set display_name = $2 where id = $1")
        .bind(&live)
        .bind("Tidewater Confluence")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("update knobas.source_config set display_name = ' ' where id = $1")
        .bind(&mock)
        .execute(&pool)
        .await
        .unwrap();
    page(&pool, &live, "1", "Eng home", "ENG", &[], "").await;
    page(&pool, &mock, "1", "Eng home", "ENG", &[], "").await;

    let tree = docs_tree_inner(&pool, &Registry::for_process())
        .await
        .unwrap();
    let named = |source: &str| {
        tree.spaces
            .iter()
            .find(|s| s.source_id == source)
            .map(|s| s.source_name.clone())
    };
    assert_eq!(named(&live).as_deref(), Some("Tidewater Confluence"));
    assert_eq!(
        named(&mock),
        Some(mock.clone()),
        "a source with a blank name is called by its id"
    );
}

/// Only live pages are in the tree: not a withdrawn one, and none of a source
/// the user turned off (#981 reads the pages without `sync.live_item`).
#[tokio::test]
async fn the_tree_holds_only_live_pages() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let kept = page(&pool, &src, "1", "Kept", "OPS", &[], "").await;
    let withdrawn = page(&pool, &src, "2", "Withdrawn", "OPS", &[], "").await;
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&withdrawn)
        .execute(&pool)
        .await
        .unwrap();
    let off = confluence(&pool).await;
    page(&pool, &off, "1", "Turned off", "OPS", &[], "").await;
    sqlx::query("update knobas.source_config set enabled = false where id = $1")
        .bind(&off)
        .execute(&pool)
        .await
        .unwrap();

    let tree = docs_tree_inner(&pool, &Registry::for_process())
        .await
        .unwrap();
    let pages: Vec<&str> = tree
        .spaces
        .iter()
        .filter(|s| s.source_id == src || s.source_id == off)
        .flat_map(|s| s.pages.iter().map(|p| p.entity_id.as_str()))
        .collect();
    assert_eq!(pages, vec![kept.as_str()]);
}

/// #953: a parent's children are in the source's own order, the declared
/// `position`, lowest first; a child the source gives no position follows,
/// by title.
#[tokio::test]
async fn children_are_in_the_sources_order_and_by_title_where_it_has_none() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    page(&pool, &src, "1", "Ops home", "OPS", &[], "").await;
    for (id, title, position) in [
        ("2", "Alpha", Some(1)),
        ("3", "Mid", None),
        ("4", "Zeta", Some(0)),
        ("5", "Beta", None),
    ] {
        let mut payload = page_payload("OPS", &["Ops home"], "");
        if let Some(position) = position {
            payload["position"] = json!(position);
        }
        item(&pool, &format!("{src}:{id}"), &src, "page", title, payload).await;
    }
    let tree = docs_tree_inner(&pool, &Registry::for_process())
        .await
        .unwrap();
    let space = tree
        .spaces
        .iter()
        .find(|s| s.source_id == src)
        .expect("the OPS space");
    let children: Vec<&str> = space
        .pages
        .iter()
        .filter(|p| p.parent.is_some())
        .map(|p| p.title.as_str())
        .collect();
    assert_eq!(children, vec!["Zeta", "Alpha", "Beta", "Mid"]);
}

/// `#/docs` opens the page read last: the newest visit to a live page.
#[tokio::test]
async fn the_page_read_last_is_the_newest_visit() {
    let pool = scratch("docs_ipc_last_read").await;
    let src = confluence(&pool).await;
    let first = page(&pool, &src, "1", "First", "OPS", &[], "").await;
    let second = page(&pool, &src, "2", "Second", "OPS", &[], "").await;
    knobas_app::conversation::visit(&pool, &first)
        .await
        .unwrap();
    knobas_app::conversation::visit(&pool, &second)
        .await
        .unwrap();
    assert_eq!(
        docs_tree_inner(&pool, &Registry::for_process())
            .await
            .unwrap()
            .last_read,
        Some(second)
    );
    knobas_app::conversation::visit(&pool, &first)
        .await
        .unwrap();
    assert_eq!(
        docs_tree_inner(&pool, &Registry::for_process())
            .await
            .unwrap()
            .last_read,
        Some(first)
    );
}

/// A page reads as the header fields, the adapter's blocks, and what only the
/// mirror knows filled in: the ancestors' pages, the page link's page, the
/// ticket chip's summary and status now, and which mention is the reader's.
#[tokio::test]
async fn a_page_reads_as_blocks_with_the_mirror_filled_in() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    // A Jira ticket in the mirror, with its status where Jira keeps it.
    let jira = format!("jira{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    crate::support::source_config(&pool, &jira, "jira", "Jira", &serde_json::json!({})).await;
    let key = format!(
        "D{}-77",
        uuid::Uuid::new_v4().simple().to_string()[..4]
            .to_uppercase()
            .replace(|c: char| c.is_ascii_digit(), "Q")
    );
    let ticket = format!("{jira}:{key}");
    item(
        &pool,
        &ticket,
        &jira,
        "ticket",
        "On-call runbook outdated",
        json!({"key": key, "fields": {"status": {"name": "In Progress"}}}),
    )
    .await;

    let home = page(&pool, &src, "1", "Ops home", "OPS", &[], "").await;
    let runbook = page(
        &pool,
        &src,
        "2",
        "Ledger reconciliation runbook",
        "OPS",
        &["Ops home"],
        "",
    )
    .await;
    let storage = format!(
        r#"<h2>Ledger</h2><p>See <ac:link><ri:page ri:content-title="Ledger reconciliation runbook" /></ac:link> and <ac:structured-macro ac:name="jira"><ac:parameter ac:name="key">{key}</ac:parameter></ac:structured-macro>, ask <ac:link><ri:user ri:username="mara" /></ac:link> or <ac:link><ri:user ri:userkey="k-tw" /></ac:link>.</p><ac:structured-macro ac:name="roadmap" />"#
    );
    let handbook = page(
        &pool,
        &src,
        "3",
        "On-call handbook",
        "OPS",
        &["Ops home"],
        &storage,
    )
    .await;

    let doc = docs_page_inner(&pool, &Registry::for_process(), &handbook)
        .await
        .unwrap();
    assert_eq!(doc.title, "On-call handbook");
    assert_eq!(
        doc.source_name, "Confluence",
        "the configured name, for Open in …"
    );
    assert!(doc.me.contains(&"mara".to_owned()));
    assert_eq!(
        doc.space
            .as_ref()
            .map(|s| (s.key.as_str(), s.name.as_deref())),
        Some(("OPS", Some("OPS space")))
    );
    assert_eq!(doc.ancestors.len(), 1);
    assert_eq!(doc.ancestors[0].title, "Ops home");
    assert_eq!(doc.ancestors[0].entity_id.as_deref(), Some(home.as_str()));
    assert_eq!(doc.editor.as_deref(), Some("tomasz"));
    assert_eq!(doc.editor_name.as_deref(), Some("Tomasz Wójcik"));
    assert_eq!(doc.web_url.as_deref(), Some("http://x/pages/1"));
    assert!(doc.readable);
    assert_eq!(doc.version, Some(7));
    assert_eq!(doc.labels, vec!["ops", "runbook"]);

    let DocBlock::Paragraph { text } = &doc.blocks[1] else {
        panic!("the second block is the paragraph: {:?}", doc.blocks)
    };
    let link = text.iter().find_map(|i| match i {
        Inline::PageLink { entity_id, .. } => Some(entity_id.clone()),
        _ => None,
    });
    assert_eq!(
        link,
        Some(Some(runbook)),
        "the page link names the mirrored page"
    );
    let chip = text.iter().find_map(|i| match i {
        Inline::Issue {
            entity_id,
            title,
            status,
            ..
        } => Some((entity_id.clone(), title.clone(), status.clone())),
        _ => None,
    });
    assert_eq!(
        chip,
        Some((
            Some(ticket),
            Some("On-call runbook outdated".to_owned()),
            Some("In Progress".to_owned())
        )),
        "the chip carries the ticket's summary and status from the mirror"
    );
    let mentions: Vec<(Option<String>, bool)> = text
        .iter()
        .filter_map(|i| match i {
            Inline::Mention { user, me, .. } => Some((user.clone(), *me)),
            _ => None,
        })
        .collect();
    assert_eq!(
        mentions,
        vec![
            (Some("mara".to_owned()), true),
            (Some("tomasz".to_owned()), false)
        ],
        "only the reader's own mention is marked"
    );
    assert_eq!(
        doc.blocks[2],
        DocBlock::Placeholder {
            name: "roadmap".into()
        }
    );

    assert_eq!(doc.comments.len(), 1);
    assert_eq!(doc.comments[0].author.as_deref(), Some("priya"));
    let DocBlock::Paragraph { text } = &doc.comments[0].blocks[0] else {
        panic!("a comment is a paragraph")
    };
    assert!(
        text.iter()
            .any(|i| matches!(i, Inline::Mention { me: true, .. })),
        "a comment's mention of the reader is marked too"
    );
}

/// Spec #2432, story 23: a Confluence task list reads as a list whose items
/// carry their checked state, nested too, with the mirror filled in inside a
/// task's words.
#[tokio::test]
async fn a_task_list_reads_with_each_item_checked_or_not() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let task = |id: u32, status: &str, body: &str| {
        format!(
            "<ac:task><ac:task-id>{id}</ac:task-id><ac:task-status>{status}</ac:task-status><ac:task-body>{body}</ac:task-body></ac:task>"
        )
    };
    let storage = format!(
        "<ac:task-list>{}{}<ac:task-list>{}</ac:task-list></ac:task-list>",
        task(1, "complete", "Drain the queue"),
        task(
            2,
            "incomplete",
            r#"Ask <ac:link><ri:user ri:username="mara" /></ac:link>"#
        ),
        task(3, "complete", "eu-1"),
    );
    let checklist = page(&pool, &src, "1", "Release checklist", "OPS", &[], &storage).await;

    let doc = docs_page_inner(&pool, &Registry::for_process(), &checklist)
        .await
        .unwrap();
    let para = |text: Vec<Inline>| DocBlock::Paragraph { text };
    assert_eq!(
        doc.blocks,
        vec![DocBlock::List {
            ordered: false,
            items: vec![
                ListItem::task(true, vec![para(vec![Inline::text("Drain the queue")])]),
                ListItem::task(
                    false,
                    vec![
                        para(vec![
                            Inline::text("Ask "),
                            Inline::Mention {
                                user: Some("mara".into()),
                                name: None,
                                me: true,
                            },
                        ]),
                        DocBlock::List {
                            ordered: false,
                            items: vec![ListItem::task(
                                true,
                                vec![para(vec![Inline::text("eu-1")])]
                            )],
                        },
                    ],
                ),
            ],
        }]
    );
}

/// Spec #2432, stories 24, 26 and 34: an `expand` reads as a collapsible
/// titled as Confluence titles it, the list, table and panel inside it
/// drawn as they are anywhere, the mirror filled in inside it, and its
/// section refuses its edit with `macro`.
#[tokio::test]
async fn an_expand_reads_as_a_collapsible_and_its_section_refuses_as_a_macro() {
    use knobas_source::docs::{PanelKind, SectionRefusal, TableCell};
    let pool = pool().await;
    let src = confluence(&pool).await;
    let storage = "<h2>Rollout</h2>\
        <ac:structured-macro ac:name=\"expand\"><ac:parameter ac:name=\"title\">Rollback</ac:parameter><ac:rich-text-body>\
        <ul><li>Ask <ac:link><ri:user ri:username=\"mara\" /></ac:link></li></ul>\
        <table><tr><th>Region</th><td>eu-1</td></tr></table>\
        <ac:structured-macro ac:name=\"note\"><ac:rich-text-body><p>Slow.</p></ac:rich-text-body></ac:structured-macro>\
        </ac:rich-text-body></ac:structured-macro>\
        <h2>Later</h2><ac:structured-macro ac:name=\"expand\"><ac:rich-text-body><p>Hidden.</p></ac:rich-text-body></ac:structured-macro>";
    let id = page(&pool, &src, "1", "Deploy", "OPS", &[], storage).await;

    let doc = docs_page_inner(&pool, &Registry::for_process(), &id)
        .await
        .unwrap();
    let para = |text: Vec<Inline>| DocBlock::Paragraph { text };
    let heading = |words: &str| DocBlock::Heading {
        level: 2,
        text: vec![Inline::text(words)],
    };
    assert_eq!(
        doc.blocks,
        vec![
            heading("Rollout"),
            DocBlock::Collapsible {
                title: "Rollback".into(),
                blocks: vec![
                    DocBlock::List {
                        ordered: false,
                        items: vec![ListItem::new(vec![para(vec![
                            Inline::text("Ask "),
                            Inline::Mention {
                                user: Some("mara".into()),
                                name: None,
                                me: true,
                            },
                        ])])],
                    },
                    DocBlock::Table {
                        rows: vec![vec![
                            TableCell::new(true, vec![para(vec![Inline::text("Region")])]),
                            TableCell::new(false, vec![para(vec![Inline::text("eu-1")])]),
                        ]],
                    },
                    DocBlock::Panel {
                        kind: PanelKind::Note,
                        title: None,
                        blocks: vec![para(vec![Inline::text("Slow.")])],
                    },
                ],
            },
            heading("Later"),
            DocBlock::Collapsible {
                title: "Click here to expand...".into(),
                blocks: vec![para(vec![Inline::text("Hidden.")])],
            },
        ]
    );
    let refusals: Vec<_> = doc.sections.iter().map(|s| (s.number, s.refusal)).collect();
    assert_eq!(
        refusals,
        vec![
            (1, Some(SectionRefusal::Macro)),
            (2, Some(SectionRefusal::Macro))
        ]
    );
}

/// Spec #2432, story 33: a word only an expand holds is found, its snippet
/// in the section the expand sits in, though the reader draws it closed.
#[tokio::test]
async fn a_word_only_an_expand_holds_is_found_in_its_section() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let w = word();
    let storage = format!(
        "<p>Intro.</p><h2>Rollback</h2>\
         <ac:structured-macro ac:name=\"expand\"><ac:rich-text-body>\
         <ul><li>revert the {w} flag</li></ul></ac:rich-text-body></ac:structured-macro>"
    );
    let id = page(&pool, &src, "1", "Deploy steps", "ENG", &[], &storage).await;
    let content =
        knobas_source_confluence::doc_content("page", &page_payload("ENG", &[], &storage))
            .expect("a page projects");
    let body = knobas_source::docs::search_text("Deploy steps", "ENG", &content);
    indexed(&pool, &id, &[body], "tomasz", 1).await;

    let found = docs_search_inner(&pool, &Registry::for_process(), &w, None)
        .await
        .unwrap()
        .expect("a word is a query");
    assert_eq!(found.total, 1);
    let hit = &found.hits[0];
    assert_eq!(hit.entity_id, id);
    assert_eq!(hit.snippet.section.as_deref(), Some("Rollback"));
    let text: String = hit
        .snippet
        .segments
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(text.contains(&format!("revert the {w} flag")), "{text:?}");
}

/// A ticket chip for a ticket the mirror does not hold keeps its key and
/// nothing else; a page link to an unsynced page names no page.
#[tokio::test]
async fn what_the_mirror_does_not_hold_stays_unresolved() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let storage = r#"<p><ac:structured-macro ac:name="jira"><ac:parameter ac:name="key">NOPE-1</ac:parameter></ac:structured-macro> <ac:link><ri:page ri:content-title="Gone" /></ac:link></p>"#;
    let id = page(&pool, &src, "1", "Lonely", "OPS", &[], storage).await;
    let doc = docs_page_inner(&pool, &Registry::for_process(), &id)
        .await
        .unwrap();
    assert_eq!(
        doc.blocks,
        vec![DocBlock::Paragraph {
            text: vec![
                Inline::Issue {
                    key: "NOPE-1".into(),
                    entity_id: None,
                    title: None,
                    status: None
                },
                Inline::text(" "),
                Inline::PageLink {
                    text: "Gone".into(),
                    title: "Gone".into(),
                    space: None,
                    entity_id: None
                },
            ]
        }]
    );
}

/// An `include` or `excerpt-include` macro naming `title` (in `space`).
fn include_macro(name: &str, title: &str, space: Option<&str>) -> String {
    let space = space.map_or(String::new(), |s| format!(r#" ri:space-key="{s}""#));
    format!(
        r#"<ac:structured-macro ac:name="{name}"><ac:parameter ac:name=""><ac:link><ri:page ri:content-title="{title}"{space} /></ac:link></ac:parameter></ac:structured-macro>"#
    )
}

fn excerpt_macro(inner: &str) -> String {
    format!(
        r#"<ac:structured-macro ac:name="excerpt"><ac:rich-text-body>{inner}</ac:rich-text-body></ac:structured-macro>"#
    )
}

fn filled(
    title: &str,
    space: Option<&str>,
    excerpt: bool,
    target: &str,
    blocks: Vec<DocBlock>,
) -> DocBlock {
    DocBlock::Include {
        title: title.into(),
        space: space.map(str::to_owned),
        excerpt,
        entity_id: Some(target.to_owned()),
        blocks,
        unfilled: None,
    }
}

fn unfilled(title: &str, excerpt: bool, target: Option<&str>, why: Unfilled) -> DocBlock {
    DocBlock::Include {
        title: title.into(),
        space: None,
        excerpt,
        entity_id: target.map(str::to_owned),
        blocks: Vec::new(),
        unfilled: Some(why),
    }
}

fn words(text: &str) -> DocBlock {
    DocBlock::Paragraph {
        text: vec![Inline::text(text)],
    }
}

/// Spec #2432, stories 13, 14 and 17: an include draws the included page's
/// body and an excerpt include its excerpt, both from the mirror as it is now,
/// in another space too; a link inside them is to the included page's space.
#[tokio::test]
async fn an_include_and_an_excerpt_include_are_filled_from_the_mirror() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let ledger = page(&pool, &src, "1", "Ledger", "ENG", &[], "<p>L</p>").await;
    let budget_body = |version: &str| {
        format!(
            "<p>Intro {version}.</p>{}<p>See <ac:link><ri:page ri:content-title=\"Ledger\" /></ac:link></p>",
            excerpt_macro("<p>Thirty retries.</p>")
        )
    };
    let budget = page(
        &pool,
        &src,
        "2",
        "Retry budget",
        "ENG",
        &[],
        &budget_body("one"),
    )
    .await;
    let storage = format!(
        "<p>Ours.</p>{}{}",
        include_macro("include", "Retry budget", Some("ENG")),
        include_macro("excerpt-include", "Retry budget", Some("ENG")),
    );
    let reader = page(&pool, &src, "3", "Payout runbook", "OPS", &[], &storage).await;

    let body = |version: &str| {
        vec![
            words(&format!("Intro {version}.")),
            words("Thirty retries."),
            DocBlock::Paragraph {
                text: vec![
                    Inline::text("See "),
                    Inline::PageLink {
                        text: "Ledger".into(),
                        title: "Ledger".into(),
                        space: Some("ENG".into()),
                        entity_id: Some(ledger.clone()),
                    },
                ],
            },
        ]
    };
    let doc = docs_page_inner(&pool, &Registry::for_process(), &reader)
        .await
        .unwrap();
    assert_eq!(
        doc.blocks,
        vec![
            words("Ours."),
            filled("Retry budget", Some("ENG"), false, &budget, body("one")),
            filled(
                "Retry budget",
                Some("ENG"),
                true,
                &budget,
                vec![words("Thirty retries.")]
            ),
        ]
    );
    assert!(doc.work.is_empty());

    // The included page changes in the mirror; the page including it is not
    // synced again, and draws it as it is now.
    sqlx::query("update sync.item set payload = $2 where entity_id = $1")
        .bind(&budget)
        .bind(page_payload("ENG", &[], &budget_body("two")))
        .execute(&pool)
        .await
        .unwrap();
    let doc = docs_page_inner(&pool, &Registry::for_process(), &reader)
        .await
        .unwrap();
    assert_eq!(
        doc.blocks[1],
        filled("Retry budget", Some("ENG"), false, &budget, body("two"))
    );
}

/// Spec #2432, stories 19 to 21: an include knobas cannot fill says why, a
/// mirrored page's still names that page, and a cycle or a chain past three
/// stops rather than looping.
#[tokio::test]
async fn an_include_it_cannot_fill_says_why_and_never_loops() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let inc = |title: &str| include_macro("include", title, None);
    let plain = page(&pool, &src, "1", "Plain", "OPS", &[], "<p>No excerpt.</p>").await;
    let gaps = page(
        &pool,
        &src,
        "2",
        "Gaps",
        "OPS",
        &[],
        &format!(
            "{}{}{}",
            inc("Gone"),
            include_macro("excerpt-include", "Plain", None),
            inc("Gaps")
        ),
    )
    .await;
    let doc = docs_page_inner(&pool, &Registry::for_process(), &gaps)
        .await
        .unwrap();
    assert_eq!(
        doc.blocks,
        vec![
            unfilled("Gone", false, None, Unfilled::NotMirrored),
            unfilled("Plain", true, Some(&plain), Unfilled::NoExcerpt),
            unfilled("Gaps", false, Some(&gaps), Unfilled::Cycle),
        ]
    );

    // A includes B, B includes A: reading A, B's include of A is the cycle.
    let a = page(
        &pool,
        &src,
        "3",
        "Alpha",
        "OPS",
        &[],
        &format!("<p>a</p>{}", inc("Beta")),
    )
    .await;
    let b = page(
        &pool,
        &src,
        "4",
        "Beta",
        "OPS",
        &[],
        &format!("<p>b</p>{}", inc("Alpha")),
    )
    .await;
    let doc = docs_page_inner(&pool, &Registry::for_process(), &a)
        .await
        .unwrap();
    assert_eq!(
        doc.blocks,
        vec![
            words("a"),
            filled(
                "Beta",
                None,
                false,
                &b,
                vec![
                    words("b"),
                    unfilled("Alpha", false, Some(&a), Unfilled::Cycle)
                ]
            ),
        ]
    );

    // A chain one through five: read from one, the fourth level (four's
    // include of five) is too deep.
    let mut ids = Vec::new();
    for n in 1..=5 {
        let next = if n < 5 {
            inc(&format!("Level {}", n + 1))
        } else {
            String::new()
        };
        ids.push(
            page(
                &pool,
                &src,
                &format!("1{n}"),
                &format!("Level {n}"),
                "OPS",
                &[],
                &format!("<p>{n}</p>{next}"),
            )
            .await,
        );
    }
    let doc = docs_page_inner(&pool, &Registry::for_process(), &ids[0])
        .await
        .unwrap();
    let nested = |level: usize, inner: DocBlock| DocBlock::Include {
        title: format!("Level {level}"),
        space: None,
        excerpt: false,
        entity_id: Some(ids[level - 1].clone()),
        blocks: vec![words(&level.to_string()), inner],
        unfilled: None,
    };
    let five = unfilled("Level 5", false, Some(&ids[4]), Unfilled::TooDeep);
    assert_eq!(
        doc.blocks,
        vec![words("1"), nested(2, nested(3, nested(4, five)))]
    );
}

/// Spec #2432, story 22: a word only on the included page finds the included
/// page and not the page including it.
#[tokio::test]
async fn a_search_finds_included_words_on_their_own_page_only() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let w = word();
    let target_storage = format!("<p>The {w} budget.</p>");
    let target = page(&pool, &src, "1", "Budget", "OPS", &[], &target_storage).await;
    let reader_storage = format!("<p>Ours.</p>{}", include_macro("include", "Budget", None));
    let reader = page(&pool, &src, "2", "Runbook", "OPS", &[], &reader_storage).await;
    for (id, title, storage) in [
        (&target, "Budget", &target_storage),
        (&reader, "Runbook", &reader_storage),
    ] {
        let content =
            knobas_source_confluence::doc_content("page", &page_payload("OPS", &[], storage))
                .expect("a page projects");
        let body = knobas_source::docs::search_text(title, "OPS", &content);
        indexed(&pool, id, &[body], "tomasz", 1).await;
    }
    let found = docs_search_inner(&pool, &Registry::for_process(), &w, None)
        .await
        .unwrap()
        .expect("a word is a query");
    let hits: Vec<&str> = found.hits.iter().map(|h| h.entity_id.as_str()).collect();
    assert_eq!(hits, [target.as_str()]);
}

/// Queue a comment write on `page`; it stays pending.
async fn queued_comment(pool: &sqlx::PgPool, source: &str, page: &str, body: &str) -> i64 {
    let entity = knobas_core::entity::EntityRef::parse(page).unwrap();
    knobas_core::write_queue::queue(
        pool,
        source,
        &entity,
        "comment",
        json!({"Comment": {"entity": page, "body": body}}),
        json!({}),
    )
    .await
    .unwrap()
    .id
}

/// Queue a comment write on `page` and settle it as sent, stamped with
/// `remote_id` the way a source's receipt is (#2074).
async fn sent_comment(
    pool: &sqlx::PgPool,
    source: &str,
    page: &str,
    body: &str,
    remote_id: Option<&str>,
) -> i64 {
    let write = queued_comment(pool, source, page, body).await;
    knobas_core::write_queue::sent(pool, write, remote_id)
        .await
        .unwrap()
        .expect("a pending write settles");
    write
}

/// The page read names each comment by the source's id for it, and the
/// comment writes to this page the source named an id for, each with that id
/// (#2074): what Docs drops a queued comment by once its words changed in
/// Confluence. A write still on its way, one the source named nothing for and
/// one to another page are not among them.
#[tokio::test]
async fn a_page_read_names_its_comments_and_the_ids_its_sent_comments_were_given() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let mut payload = page_payload("OPS", &[], "<p>Body</p>");
    payload["children"]["comment"]["results"][0]["id"] = json!("360600");
    let id = format!("{src}:360548");
    item(&pool, &id, &src, "page", "Runbook", payload).await;
    let other = page(&pool, &src, "2", "Other", "OPS", &[], "").await;

    let named = sent_comment(&pool, &src, &id, "X", Some("360600")).await;
    sent_comment(&pool, &src, &id, "unnamed", None).await;
    sent_comment(&pool, &src, &other, "elsewhere", Some("360601")).await;
    let pending = queued_comment(&pool, &src, &id, "pending").await;

    let doc = docs_page_inner(&pool, &Registry::for_process(), &id)
        .await
        .unwrap();
    assert_eq!(doc.comments[0].id.as_deref(), Some("360600"));
    assert_eq!(
        doc.sent_comments,
        vec![knobas_app::docs::DocSentComment {
            write_id: named,
            comment_id: "360600".to_owned(),
        }],
        "only the sent write the source named; not write {pending}, still on its way"
    );
}

/// Only a page is a page: another kind is `not_found`, and so is an id the
/// mirror does not hold; a non-id is `invalid`.
#[tokio::test]
async fn only_a_mirrored_page_reads() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let ticket = format!("{src}:T-1");
    item(&pool, &ticket, &src, "ticket", "Not a page", json!({})).await;
    use knobas_app::IpcErrorCode::{Invalid, NotFound};
    assert_eq!(
        docs_page_inner(&pool, &Registry::for_process(), &ticket)
            .await
            .unwrap_err()
            .code,
        NotFound
    );
    assert_eq!(
        docs_page_inner(&pool, &Registry::for_process(), &format!("{src}:404"))
            .await
            .unwrap_err()
            .code,
        NotFound
    );
    assert_eq!(
        docs_page_inner(&pool, &Registry::for_process(), "no colon")
            .await
            .unwrap_err()
            .code,
        Invalid
    );
}

/// Two pages that name each other as parent (a title reused after a move)
/// would have no top; each is put at the top instead, so both are drawn and no
/// walk of the tree loops.
#[tokio::test]
async fn a_parent_loop_is_cut_and_both_pages_sit_at_the_top() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let a = page(&pool, &src, "1", "Alpha", "OPS", &["Beta"], "").await;
    let b = page(&pool, &src, "2", "Beta", "OPS", &["Alpha"], "").await;
    let tree = docs_tree_inner(&pool, &Registry::for_process())
        .await
        .unwrap();
    let space = tree.spaces.iter().find(|s| s.source_id == src).unwrap();
    for id in [&a, &b] {
        let node = space.pages.iter().find(|p| p.entity_id == *id).unwrap();
        assert_eq!(node.parent, None, "{id} is cut loose from the loop");
    }
}

/// A page under a loop is not on it: once the loop is cut, it still hangs
/// under the page it names, which now sits at the top.
#[tokio::test]
async fn a_page_under_a_parent_loop_keeps_its_parent() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let a = page(&pool, &src, "1", "Alpha", "OPS", &["Beta"], "").await;
    let b = page(&pool, &src, "2", "Beta", "OPS", &["Alpha"], "").await;
    let c = page(&pool, &src, "3", "Gamma", "OPS", &["Alpha"], "").await;
    let tree = docs_tree_inner(&pool, &Registry::for_process())
        .await
        .unwrap();
    let space = tree.spaces.iter().find(|s| s.source_id == src).unwrap();
    let parent_of = |id: &str| {
        space
            .pages
            .iter()
            .find(|p| p.entity_id == id)
            .unwrap()
            .parent
            .clone()
    };
    assert_eq!(parent_of(&a), None);
    assert_eq!(parent_of(&b), None);
    assert_eq!(parent_of(&c), Some(a.clone()), "Gamma hangs under Alpha");
}

// -- the Docs search (#860) --------------------------------------------------

/// Give a page the `body_text` its adapter writes (title, sections, comments,
/// links), its editor and its age in days.
async fn indexed(pool: &sqlx::PgPool, id: &str, lines: &[String], author: &str, days: i32) {
    sqlx::query(
        "update sync.item set body_text = $2, author = $3, \
           item_updated_at = now() - make_interval(days => $4) where entity_id = $1",
    )
    .bind(id)
    .bind(lines.join("\n"))
    .bind(author)
    .bind(days)
    .execute(pool)
    .await
    .unwrap();
}

/// Give a page the accounts its adapter says it mentions (#2683): the
/// Confluence map writes them at the payload's `mentions`, which the Inbox's
/// *mentioned* rule, and so *For you*, reads in place of the body's text.
async fn mentions(pool: &sqlx::PgPool, id: &str, names: &[&str]) {
    sqlx::query(
        "update sync.item set payload = payload || jsonb_build_object('mentions', $2::jsonb) \
           where entity_id = $1",
    )
    .bind(id)
    .bind(json!(names))
    .execute(pool)
    .await
    .unwrap();
}

fn word() -> String {
    // A word no other test's page holds, so the whole mirror can be searched.
    format!("zq{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
}

fn scope(source: &str, key: &str) -> DocsScope {
    DocsScope {
        source_id: source.to_owned(),
        key: key.to_owned(),
    }
}

/// An `html` macro reads as an embed of its markup byte for byte (#2440), and
/// the page says whether its source runs embeds: on until the reader turns
/// *Run embedded HTML* off for that source, off for it alone, and on again
/// for a source added again under the id of one deleted with it off.
#[tokio::test]
async fn an_html_macro_reads_as_an_embed_and_its_source_says_whether_it_runs() {
    let pool = pool().await;
    let (src, other) = (confluence(&pool).await, confluence(&pool).await);
    let html = "<div id=\"ui\"></div>\n<script>if (a < b && c) go(\"x&amp;y\");</script>";
    let storage = format!(
        "<h2>API</h2><ac:structured-macro ac:name=\"html\"><ac:plain-text-body><![CDATA[{html}]]>\
         </ac:plain-text-body></ac:structured-macro>"
    );
    let api = page(&pool, &src, "1", "API", "ENG", &[], &storage).await;
    let elsewhere = page(&pool, &other, "1", "API", "ENG", &[], &storage).await;
    let read = |id: String| {
        let pool = pool.clone();
        async move {
            docs_page_inner(&pool, &Registry::for_process(), &id)
                .await
                .unwrap()
        }
    };

    let doc = read(api.clone()).await;
    assert_eq!(
        doc.blocks[1],
        DocBlock::Embed {
            name: "html".into(),
            content: EmbedContent::Html { html: html.into() },
        }
    );
    assert!(doc.run_embeds, "embeds run until the reader says otherwise");

    assert!(
        !knobas_app::docs::set_run_embedded_html(&pool, &src, false)
            .await
            .unwrap()
    );
    assert!(
        !knobas_app::docs::run_embedded_html(&pool, &src)
            .await
            .unwrap()
    );
    let doc = read(api.clone()).await;
    assert!(!doc.run_embeds, "turned off for its source");
    assert_eq!(doc.blocks.len(), 2, "the embed is still there to say so");
    assert!(
        read(elsewhere).await.run_embeds,
        "another source still runs its embeds"
    );

    assert!(
        knobas_app::docs::set_run_embedded_html(&pool, &src, true)
            .await
            .unwrap()
    );
    assert!(read(api).await.run_embeds);

    knobas_app::docs::set_run_embedded_html(&pool, &other, false)
        .await
        .unwrap();
    knobas_app::docs::forget_run_embedded_html(&pool, &other)
        .await
        .unwrap();
    assert!(
        knobas_app::docs::run_embedded_html(&pool, &other)
            .await
            .unwrap(),
        "a source deleted with embeds off does not hand that to the next one under its id"
    );
}

/// An `iframe` macro and a widget connector read as embeds of their URL
/// (#2441), and one naming a `javascript:` URL as the macro's placeholder.
#[tokio::test]
async fn an_iframe_macro_and_a_widget_connector_read_as_url_embeds() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let word = word();
    let storage = format!(
        "<p>Board {word}.</p>\
         <ac:structured-macro ac:name=\"iframe\"><ac:parameter ac:name=\"src\">\
         <ri:url ri:value=\"https://grafana.example/d/{word}?a=1&amp;b=2\" /></ac:parameter></ac:structured-macro>\
         <ac:structured-macro ac:name=\"widget\"><ac:parameter ac:name=\"url\">\
         <ri:url ri:value=\"https://www.youtube.com/embed/xyz\" /></ac:parameter></ac:structured-macro>\
         <ac:structured-macro ac:name=\"iframe\"><ac:parameter ac:name=\"src\">\
         <ri:url ri:value=\"javascript:alert(1)\" /></ac:parameter></ac:structured-macro>"
    );
    let id = page(&pool, &src, "1", "Board", "ENG", &[], &storage).await;
    let doc = docs_page_inner(&pool, &Registry::for_process(), &id)
        .await
        .unwrap();
    assert_eq!(
        doc.blocks[1..],
        [
            DocBlock::Embed {
                name: "iframe".into(),
                content: EmbedContent::Url {
                    url: format!("https://grafana.example/d/{word}?a=1&b=2"),
                },
            },
            DocBlock::Embed {
                name: "widget".into(),
                content: EmbedContent::Url {
                    url: "https://www.youtube.com/embed/xyz".into(),
                },
            },
            DocBlock::Placeholder {
                name: "iframe".into()
            },
        ]
    );
    assert!(doc.run_embeds, "one switch runs every embed kind");
}

/// Every word must appear, the snippet is the best sentence and says its
/// section, and a hit carries its space, path, match count and editor.
#[tokio::test]
async fn a_search_finds_pages_with_every_word_and_says_where_the_snippet_is() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let w = word();
    let sepa = page(
        &pool,
        &src,
        "1",
        "SEPA payout retry design",
        "ENG",
        &["Payments"],
        "",
    )
    .await;
    indexed(
        &pool,
        &sepa,
        &[
            "SEPA payout retry design".into(),
            "Why we retry.".into(),
            section_line("Backoff policy"),
            format!("Retries stop after five {w} attempts. Then the batch is parked."),
            comment_line(Some("Priya Nair")),
            format!("Is {w} right?"),
        ],
        "tomasz",
        1,
    )
    .await;
    let other = page(&pool, &src, "2", "Unrelated", "ENG", &[], "").await;
    indexed(
        &pool,
        &other,
        &["Unrelated".into(), format!("Only {w} here.")],
        "priya",
        1,
    )
    .await;

    let found = docs_search_inner(
        &pool,
        &Registry::for_process(),
        &format!("{w} attempts"),
        None,
    )
    .await
    .unwrap()
    .expect("words are a query");
    assert_eq!(found.total, 1);
    assert_eq!(found.needles, [w.clone(), "attempts".to_owned()]);
    let hit = &found.hits[0];
    assert_eq!(hit.entity_id, sepa);
    assert_eq!(hit.space.as_ref().map(|s| s.key.as_str()), Some("ENG"));
    assert_eq!(hit.path.as_deref(), Some("Payments"));
    assert_eq!(hit.snippet.section.as_deref(), Some("Backoff policy"));
    let text: String = hit
        .snippet
        .segments
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(text, format!("Retries stop after five {w} attempts."));
    assert!(hit.snippet.segments.iter().any(|s| s.hit && s.text == w));
    assert_eq!(hit.matches, 3, "{w} twice, attempts once");
    assert_eq!(hit.editor.as_deref(), Some("tomasz"));
    assert_eq!(hit.editor_name.as_deref(), Some("Tomasz Wójcik"));

    // A comment's sentence is the snippet when it holds the most words.
    let found = docs_search_inner(&pool, &Registry::for_process(), &format!("{w} right"), None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        found.hits[0].snippet.comment_by.as_deref(),
        Some("Priya Nair")
    );
}

/// Search follows the drawing (#2435): a page's `body_text` is the shared
/// search text over its projection, as the Confluence adapter writes it, so a
/// word only a table cell holds is found and its snippet names its section,
/// while a macro parameter, which the reader does not draw, is not found at
/// all. An `html` macro is an embed (#2440): the words it shows are found, its
/// script's are not.
#[tokio::test]
async fn a_word_in_a_table_cell_is_found_in_its_section() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let (w, param, shown, script) = (word(), word(), word(), word());
    let storage = format!(
        "<p>Intro.</p><h2>Rate limits</h2><table><tbody>\
         <tr><th>Queue</th><th>Cap</th></tr>\
         <tr><td><p>payouts</p></td><td>forty {w} per minute</td></tr></tbody></table>\
         <ac:structured-macro ac:name=\"code\"><ac:parameter ac:name=\"title\">{param}</ac:parameter>\
         <ac:plain-text-body><![CDATA[select 1;]]></ac:plain-text-body></ac:structured-macro>\
         <ac:structured-macro ac:name=\"html\"><ac:plain-text-body><![CDATA[<b>{shown}</b>\
         <script>var {script} = 1;</script>]]>\
         </ac:plain-text-body></ac:structured-macro>"
    );
    let id = page(&pool, &src, "1", "Payout limits", "ENG", &[], &storage).await;
    let content =
        knobas_source_confluence::doc_content("page", &page_payload("ENG", &[], &storage))
            .expect("a page projects");
    let body = knobas_source::docs::search_text("Payout limits", "ENG", &content);
    indexed(&pool, &id, &[body], "tomasz", 1).await;

    let found = docs_search_inner(&pool, &Registry::for_process(), &w, None)
        .await
        .unwrap()
        .expect("a word is a query");
    assert_eq!(found.total, 1);
    let hit = &found.hits[0];
    assert_eq!(hit.entity_id, id);
    assert_eq!(hit.snippet.section.as_deref(), Some("Rate limits"));
    let text: String = hit
        .snippet
        .segments
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert!(text.contains(&format!("forty {w} per minute")), "{text:?}");

    let found = docs_search_inner(&pool, &Registry::for_process(), &shown, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.total, 1, "an html macro's shown words are found");
    assert_eq!(
        found.hits[0].snippet.section.as_deref(),
        Some("Rate limits")
    );
    for unseen in [param, script] {
        let found = docs_search_inner(&pool, &Registry::for_process(), &unseen, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found.total, 0, "{unseen} is not shown as text");
    }
}

/// The picker keeps the search to its space; a typed `space:` wins over it;
/// `space:` is `project:` by another name; `-word`, `by:` and `updated:`
/// filter; a phrase is a phrase; a query of nothing is the tree's.
#[tokio::test]
async fn the_space_the_grammar_and_the_empty_query() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let w = word();
    let eng = page(&pool, &src, "1", "Eng page", "ENG", &[], "").await;
    indexed(
        &pool,
        &eng,
        &["Eng page".into(), format!("{w} backoff policy here.")],
        "tomasz",
        2,
    )
    .await;
    let ops = page(&pool, &src, "2", "Ops page", "OPS", &[], "").await;
    indexed(
        &pool,
        &ops,
        &["Ops page".into(), format!("{w} policy of backoff, cron.")],
        "priya",
        60,
    )
    .await;

    let ids = |hits: Option<knobas_app::docs::DocsHits>| -> Vec<String> {
        let mut ids: Vec<String> = hits
            .unwrap()
            .hits
            .into_iter()
            .map(|h| h.entity_id)
            .collect();
        ids.sort();
        ids
    };
    let mut both = vec![eng.clone(), ops.clone()];
    both.sort();
    assert_eq!(
        ids(docs_search_inner(&pool, &Registry::for_process(), &w, None)
            .await
            .unwrap()),
        both
    );
    assert_eq!(
        ids(docs_search_inner(
            &pool,
            &Registry::for_process(),
            &w,
            Some(&scope(&src, "ENG"))
        )
        .await
        .unwrap()),
        [eng.as_str()]
    );
    assert_eq!(
        ids(docs_search_inner(
            &pool,
            &Registry::for_process(),
            &format!("{w} space:OPS"),
            Some(&scope(&src, "ENG"))
        )
        .await
        .unwrap()),
        [ops.as_str()],
        "the typed space wins over the picker"
    );
    assert_eq!(
        ids(docs_search_inner(
            &pool,
            &Registry::for_process(),
            &format!("{w} project:ops"),
            None
        )
        .await
        .unwrap()),
        [ops.as_str()]
    );
    assert_eq!(
        ids(
            docs_search_inner(&pool, &Registry::for_process(), &format!("{w} -cron"), None)
                .await
                .unwrap()
        ),
        [eng.as_str()]
    );
    assert_eq!(
        ids(docs_search_inner(
            &pool,
            &Registry::for_process(),
            &format!("{w} \"backoff policy\""),
            None
        )
        .await
        .unwrap()),
        [eng.as_str()]
    );
    assert_eq!(
        ids(docs_search_inner(
            &pool,
            &Registry::for_process(),
            &format!("{w} by:priya"),
            None
        )
        .await
        .unwrap()),
        [ops.as_str()]
    );
    assert_eq!(
        ids(docs_search_inner(
            &pool,
            &Registry::for_process(),
            &format!("{w} updated:30d"),
            None
        )
        .await
        .unwrap()),
        [eng.as_str()]
    );
    assert!(
        ids(docs_search_inner(
            &pool,
            &Registry::for_process(),
            &format!("{w} type:ticket"),
            None
        )
        .await
        .unwrap())
        .is_empty()
    );
    assert!(
        docs_search_inner(&pool, &Registry::for_process(), "   ", None)
            .await
            .unwrap()
            .is_none()
    );
}

// -- the page's context, the export and the writes (#861, #862) ---------------

/// A Jira source and a ticket in it with a status, for *Work it belongs to*.
async fn ticket(pool: &sqlx::PgPool, title: &str, status: &str) -> (String, String) {
    let jira = format!("jira{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    crate::support::source_config(pool, &jira, "jira", "Jira", &serde_json::json!({})).await;
    // A Jira key is letters, then a number. Every hex digit stays distinct
    // (0-9 become G-P, a-f stay A-F): collapsing digits to one letter left
    // about one key in a hundred shared by two tickets of one test, and a
    // chip resolves by key alone, so it then found the other ticket (#1060).
    let letters: String = uuid::Uuid::new_v4().simple().to_string()[..8]
        .chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => char::from(b'G' + d as u8),
            None => c.to_ascii_uppercase(),
        })
        .collect();
    let key = format!("W{letters}-1");
    let id = format!("{jira}:{key}");
    item(
        pool,
        &id,
        &jira,
        "ticket",
        title,
        json!({"key": key, "fields": {"status": {"name": status}}}),
    )
    .await;
    (id, key)
}

/// The page's context: its backlinks (from the link lines written at sync, in
/// the same source, never itself), the work it belongs to (chips and knobas
/// links, with status), the history and the sections; and the writes the
/// source takes.
#[tokio::test]
async fn a_page_reads_with_its_context_and_sections() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let (chip, chip_key) = ticket(&pool, "Retry failed payouts", "In Progress").await;
    let (linked, linked_key) = ticket(&pool, "Cap the budget", "Done").await;
    let storage = format!(
        "<h2>Text</h2><p>Plain.</p><h2>Refs</h2><p>See <ac:structured-macro ac:name=\"jira\">\
         <ac:parameter ac:name=\"key\">{chip_key}</ac:parameter></ac:structured-macro></p>"
    );
    let target = page(&pool, &src, "1", "Retry budget", "ENG", &[], &storage).await;
    create_link_inner(&pool, &target, &linked, Some("documents"), None)
        .await
        .unwrap();
    let from = page(&pool, &src, "2", "Payout design", "ENG", &[], "").await;
    indexed(
        &pool,
        &from,
        &[
            "Payout design".into(),
            "See Retry budget.".into(),
            link_line("ENG", "Retry budget"),
        ],
        "tomasz",
        1,
    )
    .await;
    // A link to a longer title that starts the same is not a link here.
    let near = page(&pool, &src, "3", "Near miss", "ENG", &[], "").await;
    indexed(
        &pool,
        &near,
        &[
            "Near miss".into(),
            "Retry budget v2.".into(),
            link_line("ENG", "Retry budget v2"),
        ],
        "tomasz",
        1,
    )
    .await;
    // The same title in another space is another page.
    let other = page(&pool, &src, "4", "Elsewhere", "OPS", &[], "").await;
    indexed(
        &pool,
        &other,
        &[
            "Elsewhere".into(),
            "Retry budget.".into(),
            link_line("OPS", "Retry budget"),
        ],
        "tomasz",
        1,
    )
    .await;

    let doc = docs_page_inner(&pool, &Registry::for_process(), &target)
        .await
        .unwrap();
    assert_eq!(
        doc.backlinks
            .iter()
            .map(|b| b.entity_id.as_str())
            .collect::<Vec<_>>(),
        [from.as_str()]
    );
    assert_eq!(doc.backlinks[0].title, "Payout design");
    let work: Vec<(&str, &str, Option<&str>, bool)> = doc
        .work
        .iter()
        .map(|w| {
            (
                w.entity_id.as_str(),
                w.key.as_str(),
                w.status.as_deref(),
                w.linked,
            )
        })
        .collect();
    assert_eq!(
        work,
        [
            (chip.as_str(), chip_key.as_str(), Some("In Progress"), false),
            (linked.as_str(), linked_key.as_str(), Some("Done"), true),
        ]
    );
    assert_eq!(
        doc.history.len(),
        1,
        "version 7 of a record that names no creator"
    );
    assert_eq!(doc.history[0].number, Some(7));
    assert_eq!(doc.history[0].by_name.as_deref(), Some("Tomasz Wójcik"));
    assert_eq!(doc.sections.len(), 2);
    assert_eq!(doc.sections[0].text.as_deref(), Some("Plain."));
    assert_eq!(
        doc.sections[1].refusal,
        Some(knobas_source::docs::SectionRefusal::Macro)
    );
    assert_eq!(doc.writes, ["comment", "update_page", "create_page"]);
}

/// *For you*: a page whose mention of the reader is in the inbox, with who
/// mentioned them; a page that does not mention them is not.
#[tokio::test]
async fn for_you_is_the_pages_that_mention_the_reader() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let w = word();
    let mentioning = page(
        &pool,
        &src,
        "1",
        &format!("Mentions {w}"),
        "ENG",
        &[],
        "<p>Body</p>",
    )
    .await;
    indexed(
        &pool,
        &mentioning,
        &[
            format!("Mentions {w}"),
            "Body".into(),
            comment_line(Some("Priya Nair")),
            "Thanks @mara ".into(),
        ],
        "tomasz",
        0,
    )
    .await;
    mentions(&pool, &mentioning, &["mara"]).await;
    let quiet = page(
        &pool,
        &src,
        "2",
        &format!("Quiet {w}"),
        "ENG",
        &[],
        "<p>Body</p>",
    )
    .await;
    indexed(
        &pool,
        &quiet,
        &[format!("Quiet {w}"), "Body".into()],
        "tomasz",
        0,
    )
    .await;

    let tree = docs_tree_inner(&pool, &Registry::for_process())
        .await
        .unwrap();
    let mine: Vec<_> = tree
        .for_you
        .iter()
        .filter(|f| f.entity_id == mentioning || f.entity_id == quiet)
        .collect();
    assert_eq!(mine.len(), 1, "{:?}", tree.for_you);
    assert_eq!(mine[0].entity_id, mentioning);
    assert_eq!(
        mine[0].by_name.as_deref(),
        Some("Priya Nair"),
        "the comment that mentions"
    );
    assert_eq!(mine[0].space_key.as_deref(), Some("ENG"));
}

/// *Export as Markdown* writes one file named for the page through the one
/// converter: the title, headings, chips as keys, macros as comments.
#[tokio::test]
async fn export_writes_the_page_as_markdown() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let id = page(
        &pool,
        &src,
        "1",
        "Retry budget",
        "ENG",
        &[],
        "<h2>Cap</h2><p>Five <strong>at most</strong>, see <ac:link><ri:page ri:content-title=\"Payout design\" /></ac:link>.</p>\
         <ac:structured-macro ac:name=\"roadmap\" />",
    )
    .await;
    let folder =
        std::env::temp_dir().join(format!("knobas-export-{}", uuid::Uuid::new_v4().simple()));
    let done = docs_export_markdown_inner(&pool, &Registry::for_process(), &id, &folder)
        .await
        .unwrap();
    assert_eq!(done.file, "retry-budget.md");
    let text = std::fs::read_to_string(folder.join(&done.file)).unwrap();
    std::fs::remove_dir_all(&folder).ok();
    assert!(text.starts_with("# Retry budget\n"), "{text}");
    assert!(text.contains("## Cap"), "{text}");
    assert!(text.contains("**at most**"), "{text}");
    assert!(text.contains("](payout-design.md)"), "{text}");
    assert!(text.contains("<!-- macro: roadmap -->"), "{text}");
}

/// A table with a merged cell, a header column and blocks in its cells reads
/// with them through the page read (spec #2432, #2436), the mirror's fill-in
/// reaching a mention inside a cell's list, and its Markdown export loses no
/// word of it.
#[tokio::test]
async fn a_table_reads_with_spans_header_column_and_block_cells_and_exports_every_word() {
    use knobas_source::docs::TableCell;

    let pool = pool().await;
    let src = confluence(&pool).await;
    let storage = concat!(
        r#"<table><tbody><tr><th colspan="2">Rota</th></tr>"#,
        r#"<tr><th rowspan="2">Mon</th><td><ul><li><ac:link><ri:user ri:username="mara" /></ac:link></li><li>Tomasz</li></ul></td></tr>"#,
        r#"<tr><td><p>Swap first.</p><p>Then page.</p><table><tbody><tr><td>inner</td></tr></tbody></table></td></tr>"#,
        r#"<tr><th>Tue</th><td><ac:structured-macro ac:name="roadmap" /></td></tr></tbody></table>"#,
    );
    let id = page(&pool, &src, "1", "On-call rota", "OPS", &[], storage).await;
    let read = docs_page_inner(&pool, &Registry::for_process(), &id)
        .await
        .unwrap();
    let [DocBlock::Table { rows }] = &read.blocks[..] else {
        panic!("one table: {:#?}", read.blocks)
    };
    assert_eq!((rows[0][0].colspan, rows[0][0].header), (2, true));
    assert_eq!((rows[1][0].rowspan, rows[1][0].header), (2, true));
    assert!(rows[3][0].header, "the header column's last cell");
    let [DocBlock::List { items, .. }] = &rows[1][1].blocks[..] else {
        panic!("a list in the cell: {:#?}", rows[1][1])
    };
    let DocBlock::Paragraph { text } = &items[0].blocks[0] else {
        panic!("{items:#?}")
    };
    assert!(
        matches!(&text[0], Inline::Mention { me: true, .. }),
        "the mention inside the cell is filled in as mine: {text:?}"
    );
    assert_eq!(rows[2][0].blocks.len(), 3, "two paragraphs and a table");
    assert_eq!(
        rows[3][1],
        TableCell::new(
            false,
            vec![DocBlock::Placeholder {
                name: "roadmap".into()
            }]
        ),
        "a macro in a cell is a placeholder block, not text"
    );

    let folder =
        std::env::temp_dir().join(format!("knobas-export-{}", uuid::Uuid::new_v4().simple()));
    let done = docs_export_markdown_inner(&pool, &Registry::for_process(), &id, &folder)
        .await
        .unwrap();
    let text = std::fs::read_to_string(folder.join(&done.file)).unwrap();
    std::fs::remove_dir_all(&folder).ok();
    for word in [
        "Rota",
        "Mon",
        "Tomasz",
        "Swap first.",
        "Then page.",
        "inner",
        "Tue",
    ] {
        assert!(text.contains(word), "{word} in {text}");
    }
    assert!(text.contains("<!-- macro: roadmap -->"), "{text}");
}

/// *Export as Markdown* never replaces a file already in the folder (#1454):
/// a taken name gets ` (1)`, then ` (2)`, as a download does, and the answer
/// names the file written. Two same-titled pages end up as two files.
#[tokio::test]
async fn export_numbers_a_taken_name_and_leaves_the_file_there() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let eng = page(
        &pool,
        &src,
        "1",
        "Notes",
        "ENG",
        &[],
        "<p>Engineering's notes.</p>",
    )
    .await;
    let ops = page(
        &pool,
        &src,
        "2",
        "Notes",
        "OPS",
        &[],
        "<p>Operations' notes.</p>",
    )
    .await;
    let folder =
        std::env::temp_dir().join(format!("knobas-export-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&folder).unwrap();
    let mine = b"my own notes, not knobas'\n";
    std::fs::write(folder.join("notes.md"), mine).unwrap();

    let first = docs_export_markdown_inner(&pool, &Registry::for_process(), &eng, &folder)
        .await
        .unwrap();
    let second = docs_export_markdown_inner(&pool, &Registry::for_process(), &ops, &folder)
        .await
        .unwrap();

    let read = |name: &str| std::fs::read(folder.join(name)).unwrap();
    let (kept, one, two) = (read("notes.md"), read(&first.file), read(&second.file));
    std::fs::remove_dir_all(&folder).ok();
    assert_eq!(kept, mine);
    assert_eq!(first.file, "notes (1).md");
    assert_eq!(second.file, "notes (2).md");
    assert!(
        String::from_utf8(one)
            .unwrap()
            .contains("Engineering's notes.")
    );
    assert!(
        String::from_utf8(two)
            .unwrap()
            .contains("Operations' notes.")
    );
}

/// *Edit section* queues the page's whole new body against the version read,
/// and refuses a section knobas does not edit and a page that moved on.
#[tokio::test]
async fn a_section_edit_is_the_whole_body_against_the_version_read() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let id = page(
        &pool,
        &src,
        "1",
        "Retry budget",
        "ENG",
        &[],
        "<h2>Cap</h2><p>Five.</p><h2>Table</h2><table><tr><td>x</td></tr></table>",
    )
    .await;
    let payload = docs_edit_section_payload(
        &pool,
        &Registry::for_process(),
        &id,
        1,
        Some(7),
        "Six.\n- one",
    )
    .await
    .unwrap();
    assert_eq!(
        payload,
        json!({"UpdatePage": {
            "entity": id,
            "base_version": 7,
            "body": "<h2>Cap</h2><p>Six.</p><ul><li>one</li></ul><h2>Table</h2><table><tr><td>x</td></tr></table>",
        }})
    );
    let refused = docs_edit_section_payload(&pool, &Registry::for_process(), &id, 2, Some(7), "x")
        .await
        .unwrap_err();
    assert!(refused.message.contains("table"), "{}", refused.message);
    let moved = docs_edit_section_payload(&pool, &Registry::for_process(), &id, 1, Some(6), "x")
        .await
        .unwrap_err();
    assert!(moved.message.contains("changed"), "{}", moved.message);
}

/// *New page* queues a `CreatePage` under the parent, in its space, with the
/// plain text in storage format; a blank title is refused.
#[tokio::test]
async fn a_new_page_goes_under_its_parent_in_storage_format() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let parent = page(&pool, &src, "1", "Payments", "ENG", &[], "").await;
    let new = knobas_app::docs::NewPage {
        parent: parent.clone(),
        title: " Retry runbook ".to_owned(),
        text: "Intro\n\n## Steps\n- restart".to_owned(),
    };
    let (payload, source) = docs_create_page_payload(&pool, &Registry::for_process(), &new)
        .await
        .unwrap();
    assert_eq!(source, src);
    assert_eq!(
        payload,
        json!({"CreatePage": {
            "parent": parent,
            "space": "ENG",
            "title": "Retry runbook",
            "body": "<p>Intro</p><h2>Steps</h2><ul><li>restart</li></ul>",
        }})
    );
    let blank = knobas_app::docs::NewPage {
        title: "  ".to_owned(),
        ..new
    };
    assert!(
        docs_create_page_payload(&pool, &Registry::for_process(), &blank)
            .await
            .is_err()
    );
}

/// *Move to Confluence…* (#941, D10): one `CreatePage` per note under the
/// picked page, oldest note first, its Markdown in storage format; two notes
/// of one title get pages of two titles, and the notes stay.
///
/// The only test in this file that writes notes, so `note::all` is these three.
#[tokio::test]
async fn moving_the_notes_queues_one_page_each_under_the_parent() {
    let pool = pool().await;
    let src = confluence(&pool).await;
    let parent = page(&pool, &src, "1", "Notes", "ENG", &[], "").await;
    for (title, body) in [
        (
            "Retry runbook",
            "Intro with [[PAY-1]]\n\n## Steps\n- restart",
        ),
        ("Untitled note", ""),
        ("untitled note", "a < b"),
    ] {
        knobas_core::note::create(&pool, title, body, &[], "user")
            .await
            .unwrap();
    }

    let payloads = move_notes_payloads(&pool, &Registry::for_process(), &parent)
        .await
        .unwrap();

    assert_eq!(
        payloads,
        [
            (
                json!({"CreatePage": {"parent": parent, "space": "ENG", "title": "Retry runbook",
                    "body": "<p>Intro with [[PAY-1]]</p><h2>Steps</h2><ul><li>restart</li></ul>"}}),
                src.clone(),
            ),
            (
                json!({"CreatePage": {"parent": parent, "space": "ENG", "title": "Untitled note",
                    "body": ""}}),
                src.clone(),
            ),
            (
                json!({"CreatePage": {"parent": parent, "space": "ENG", "title": "untitled note (2)",
                    "body": "<p>a &lt; b</p>"}}),
                src.clone(),
            ),
        ]
    );
    assert_eq!(knobas_core::note::all(&pool).await.unwrap().len(), 3);
    let elsewhere = move_notes_payloads(&pool, &Registry::for_process(), "conf-none:9")
        .await
        .unwrap_err();
    assert_eq!(elsewhere.code, knobas_app::IpcErrorCode::NotFound);
}

/// A source configured as `adapter`, its user `mara` as [`confluence`]'s.
async fn configured_as(pool: &sqlx::PgPool, adapter: &str) -> String {
    let id = format!("role{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    crate::support::source_config(
        pool,
        &id,
        adapter,
        adapter,
        &serde_json::json!({"username": "mara"}),
    )
    .await;
    id
}

/// The tree is the wiki role's read by definition, so it narrows itself to
/// the role's fillers (#1296, ADR-0029 as amended on 2026-10-19): a wiki
/// filler's space comes back with its tree, and a Confluence source with a
/// wiki miss, a source whose adapter claims no wiki, a removed source's
/// leftover pages and a source whose adapter is not installed contribute no
/// space, are never the page read last, are never *For you* and draw no
/// search hit. Every page here mentions the reader and holds the same word.
#[tokio::test]
async fn the_docs_reads_hold_only_the_wiki_fillers_pages() {
    let pool = scratch("docs_ipc_wiki_fillers").await;
    let w = word();
    let filler = confluence(&pool).await;
    let with_miss = confluence(&pool).await;
    crate::support::role_miss(&pool, &with_miss, "wiki", "page", "parent", "ancestors").await;
    let not_claiming = configured_as(&pool, "jira").await;
    let leftover = confluence(&pool).await;
    let uninstalled = configured_as(&pool, "role_nowhere").await;
    let ours = [&filler, &with_miss, &not_claiming, &leftover, &uninstalled];

    let mut pages = Vec::new();
    for source in ours {
        let home_title = format!("Home {w}");
        let home = page(&pool, source, "1", &home_title, "OPS", &[], "").await;
        let child = page(
            &pool,
            source,
            "2",
            &format!("Child {w}"),
            "OPS",
            &[&home_title],
            "",
        )
        .await;
        for id in [&home, &child] {
            indexed(
                &pool,
                id,
                &[
                    format!("Page {w}"),
                    comment_line(Some("Priya Nair")),
                    "Thanks @mara ".into(),
                ],
                "tomasz",
                0,
            )
            .await;
            mentions(&pool, id, &["mara"]).await;
        }
        pages.push((home, child));
    }
    sqlx::query("delete from knobas.source_config where id = $1")
        .bind(&leftover)
        .execute(&pool)
        .await
        .unwrap();
    // The filler's page is visited first, every other page after it.
    knobas_app::conversation::visit(&pool, &pages[0].0)
        .await
        .unwrap();
    for (home, _) in &pages[1..] {
        knobas_app::conversation::visit(&pool, home).await.unwrap();
    }

    let tree = docs_tree_inner(&pool, &Registry::for_process())
        .await
        .unwrap();
    type Node<'a> = (&'a str, Option<&'a str>);
    let spaces: Vec<(&str, Vec<Node>)> = tree
        .spaces
        .iter()
        .filter(|s| ours.contains(&&s.source_id))
        .map(|s| {
            let nodes = s.pages.iter();
            let nodes = nodes.map(|p| (p.entity_id.as_str(), p.parent.as_deref()));
            (s.source_id.as_str(), nodes.collect())
        })
        .collect();
    let (home, child) = (pages[0].0.as_str(), pages[0].1.as_str());
    assert_eq!(
        spaces,
        vec![(filler.as_str(), vec![(child, Some(home)), (home, None)])],
        "the filler's space alone, with its tree"
    );
    let all: Vec<&String> = pages.iter().flat_map(|(h, c)| [h, c]).collect();
    let outsiders = &all[2..];
    assert!(
        tree.last_read
            .as_ref()
            .is_none_or(|id| !outsiders.contains(&id)),
        "the page read last is a filler's: {:?}",
        tree.last_read
    );
    let mut mine: Vec<&str> = tree
        .for_you
        .iter()
        .filter(|f| all.contains(&&f.entity_id))
        .map(|f| f.entity_id.as_str())
        .collect();
    mine.sort_unstable();
    let mut wanted = vec![home, child];
    wanted.sort_unstable();
    assert_eq!(mine, wanted, "For you is the filler's pages alone");

    let found = docs_search_inner(&pool, &Registry::for_process(), &w, None)
        .await
        .unwrap()
        .unwrap();
    let mut hits: Vec<&str> = found.hits.iter().map(|h| h.entity_id.as_str()).collect();
    hits.sort_unstable();
    assert_eq!(hits, wanted, "the search hits the filler's pages alone");
    assert_eq!(found.total, 2, "and counts no other");
}

/// A space deep enough that the outline holds part of it: two top pages,
/// each with `wide` pages under it, each of those with three under it.
async fn deep_space(pool: &sqlx::PgPool, src: &str, wide: usize) -> Vec<String> {
    let mut ids = Vec::new();
    for (n, top) in ["Handbook", "Runbooks"].into_iter().enumerate() {
        ids.push(page(pool, src, &format!("t{n}"), top, "DEEP", &[], "").await);
        for i in 0..wide {
            let mid = format!("{top} {i:02}");
            ids.push(page(pool, src, &format!("m{n}-{i}"), &mid, "DEEP", &[top], "").await);
            for j in 0..3 {
                let leaf = format!("{mid} leaf {j}");
                ids.push(
                    page(
                        pool,
                        src,
                        &format!("l{n}-{i}-{j}"),
                        &leaf,
                        "DEEP",
                        &[top, &mid],
                        "",
                    )
                    .await,
                );
            }
        }
    }
    ids
}

/// The instant-open pass (2026-11-12): the Docs home's outline and the parts
/// `docs_nodes` reads are cuts of the tree `docs_tree` reads, in its order,
/// each holding every page above each page it holds, with the space's count
/// and each page's count of pages under it; a space read whole is the tree's.
#[tokio::test]
async fn the_outline_and_its_parts_are_cuts_of_the_tree() {
    use knobas_app::commands::entity::{docs_nodes_inner, docs_outline_inner};
    use knobas_app::docs::DocsNodesAsked;
    let pool = pool().await;
    let src = confluence(&pool).await;
    let ids = deep_space(&pool, &src, 20).await;
    let registry = Registry::for_process();
    let tree = docs_tree_inner(&pool, &registry).await.unwrap();
    let whole = tree
        .spaces
        .iter()
        .find(|s| s.source_id == src)
        .expect("the DEEP space")
        .clone();
    assert_eq!(whole.pages.len(), ids.len());
    let order = |id: &str| whole.pages.iter().position(|p| p.entity_id == id).unwrap();
    let under = |id: Option<&str>| {
        whole
            .pages
            .iter()
            .filter(|p| p.parent.as_deref() == id)
            .map(|p| p.entity_id.clone())
            .collect::<Vec<_>>()
    };
    // A cut of the tree: the tree's own pages in its order, every parent held,
    // and each page's count of pages under it the tree's.
    let is_cut = |part: &knobas_app::docs::DocSpace| {
        assert_eq!(
            part.page_count,
            Some(u32::try_from(whole.pages.len()).unwrap())
        );
        let held: Vec<&str> = part.pages.iter().map(|p| p.entity_id.as_str()).collect();
        let mut sorted = held.clone();
        sorted.sort_by_key(|id| order(id));
        assert_eq!(held, sorted, "in the tree's order");
        for page in &part.pages {
            let mine = &whole.pages[order(&page.entity_id)];
            assert_eq!((&page.title, &page.parent), (&mine.title, &mine.parent));
            assert_eq!(
                page.children,
                Some(u32::try_from(under(Some(&page.entity_id)).len()).unwrap())
            );
            assert_eq!(
                page.ord,
                Some(u32::try_from(order(&page.entity_id)).unwrap())
            );
            if let Some(parent) = &page.parent {
                assert!(
                    held.contains(&parent.as_str()),
                    "{parent} above {} is held",
                    page.entity_id
                );
            }
        }
        held.into_iter().map(str::to_owned).collect::<Vec<_>>()
    };

    let outline = docs_outline_inner(&pool, &registry, None).await.unwrap();
    let part = outline.spaces.iter().find(|s| s.source_id == src).unwrap();
    let held = is_cut(part);
    for top in under(None) {
        assert!(held.contains(&top), "the top is held whole");
    }
    assert!(
        held.len() < whole.pages.len(),
        "the outline is not the whole space: {} pages",
        held.len()
    );
    // The home's tile reads the space level by level: the outline holds the
    // tree's first pages in that order.
    let mut by_level = under(None);
    let mut level = by_level.clone();
    while !level.is_empty() {
        level = level.iter().flat_map(|id| under(Some(id))).collect();
        by_level.extend(level.clone());
    }
    let first: Vec<String> = by_level
        .iter()
        .take(knobas_app::docs::OUTLINE_LEVEL_PAGES)
        .cloned()
        .collect();
    for id in &first {
        assert!(
            held.contains(id),
            "{id} of the first pages by level is held"
        );
    }

    let fold = whole
        .pages
        .iter()
        .find(|p| p.title == "Runbooks 19")
        .unwrap()
        .entity_id
        .clone();
    let parts = docs_nodes_inner(
        &pool,
        &registry,
        &DocsNodesAsked {
            folds: vec![fold.clone()],
            ..Default::default()
        },
        None,
    )
    .await
    .unwrap();
    let held = is_cut(&parts[0]);
    for child in under(Some(&fold)) {
        assert!(held.contains(&child), "a fold's pages are read");
    }

    let leaf = whole
        .pages
        .iter()
        .find(|p| p.title == "Handbook 07 leaf 2")
        .unwrap()
        .entity_id
        .clone();
    let parts = docs_nodes_inner(
        &pool,
        &registry,
        &DocsNodesAsked {
            pages: vec![leaf.clone()],
            ..Default::default()
        },
        None,
    )
    .await
    .unwrap();
    let held = is_cut(&parts[0]);
    let mid = whole
        .pages
        .iter()
        .find(|p| p.title == "Handbook 07")
        .unwrap()
        .entity_id
        .clone();
    for sibling in under(Some(&mid))
        .into_iter()
        .chain(under(whole.pages[order(&mid)].parent.as_deref()))
        .chain(under(None))
    {
        assert!(
            held.contains(&sibling),
            "the way to a page is drawn open: {sibling}"
        );
    }

    let parts = docs_nodes_inner(
        &pool,
        &registry,
        &DocsNodesAsked {
            spaces: vec![format!("{src}/DEEP")],
            ..Default::default()
        },
        None,
    )
    .await
    .unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(
        is_cut(&parts[0]).len(),
        whole.pages.len(),
        "a space asked whole is read whole"
    );
}

/// The instant-open pass (2026-11-12): a kept tree answers what the mirror
/// holds. A page renamed, one withdrawn and one added are read on the next
/// read, and the kept tree reads as the tree read afresh.
#[tokio::test]
async fn a_kept_tree_is_read_again_when_a_page_moves() {
    use knobas_app::commands::entity::docs_tree_cached;
    let pool = pool().await;
    let src = confluence(&pool).await;
    let ids = deep_space(&pool, &src, 2).await;
    let registry = Registry::for_process();
    let cache = knobas_app::docs::TreeCache::default();
    let mine = |tree: &knobas_app::docs::DocsTree| {
        tree.spaces
            .iter()
            .filter(|s| s.source_id == src)
            .cloned()
            .collect::<Vec<_>>()
    };
    let kept = docs_tree_cached(&pool, &registry, Some(&cache))
        .await
        .unwrap();
    assert_eq!(
        mine(&kept),
        mine(&docs_tree_inner(&pool, &registry).await.unwrap())
    );
    assert_eq!(
        mine(
            &docs_tree_cached(&pool, &registry, Some(&cache))
                .await
                .unwrap()
        ),
        mine(&kept)
    );

    sqlx::query("update sync.item set title = 'Handbook, renamed' where entity_id = $1")
        .bind(&ids[0])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&ids[5])
        .execute(&pool)
        .await
        .unwrap();
    let added = page(&pool, &src, "new", "Added", "DEEP", &[], "").await;
    let again = docs_tree_cached(&pool, &registry, Some(&cache))
        .await
        .unwrap();
    assert_eq!(
        mine(&again),
        mine(&docs_tree_inner(&pool, &registry).await.unwrap())
    );
    let space = &mine(&again)[0];
    let held: Vec<&str> = space.pages.iter().map(|p| p.entity_id.as_str()).collect();
    assert!(held.contains(&added.as_str()));
    assert!(!held.contains(&ids[5].as_str()));
    assert!(space.pages.iter().any(|p| p.title == "Handbook, renamed"));
}

/// **One typed character is answered by the pages' names** (the workers
/// pass, 2026-11-16; Fable's ruling): the pages a name of which holds a word
/// beginning with it, those that begin with it first and the newest of them
/// first, then the others, as the launcher answers one character. All of
/// them are counted, past the page's fifty; a space keeps them to it; a page
/// whose body alone holds such a word is not one of them; and a character no
/// page's name holds is asked of the bodies, as every query was before. On a
/// database of its own: the total is every page's.
#[tokio::test]
async fn one_character_is_answered_by_the_pages_names_counted_and_in_the_space() {
    let pool = scratch("docs_one_character").await;
    let src = confluence(&pool).await;
    // Fifty-five pages named by a word beginning with `r`, in ENG, the
    // newest first: more than a search's page holds.
    let mut leading = Vec::new();
    for n in 0..55_i32 {
        let id = page(
            &pool,
            &src,
            &format!("r{n}"),
            &format!("Release note {n}"),
            "ENG",
            &[],
            "",
        )
        .await;
        indexed(
            &pool,
            &id,
            &[format!("Release note {n}"), "Shipped.".into()],
            "tomasz",
            n + 1,
        )
        .await;
        leading.push(id);
    }
    // A name that holds such a word after its first, the newest page of all,
    // in OPS; and a page whose body alone holds one, and `zebra`.
    let held = page(&pool, &src, "held", "Payout retries", "OPS", &[], "").await;
    indexed(
        &pool,
        &held,
        &["Payout retries".into(), "Backoff.".into()],
        "priya",
        0,
    )
    .await;
    let bodied = page(&pool, &src, "body", "Ops guide", "OPS", &[], "").await;
    indexed(
        &pool,
        &bodied,
        &[
            "Ops guide".into(),
            "The rollback steps, and a zebra.".into(),
        ],
        "priya",
        0,
    )
    .await;
    let ask = async |raw: &str, space: Option<&str>| {
        let scoped = space.map(|key| scope(&src, key));
        docs_search_inner(&pool, &Registry::for_process(), raw, scoped.as_ref())
            .await
            .unwrap()
            .expect("a character is a query")
    };
    let ids = |found: &knobas_app::docs::DocsHits| -> Vec<String> {
        found.hits.iter().map(|h| h.entity_id.clone()).collect()
    };

    let found = ask("r", None).await;
    assert_eq!(
        found.total, 56,
        "every page a name of which holds an r-word"
    );
    assert_eq!(
        ids(&found),
        leading[..50],
        "those that begin with it, newest first"
    );

    let found = ask("r", Some("OPS")).await;
    assert_eq!(
        (found.total, ids(&found)),
        (1, vec![held.clone()]),
        "in the space"
    );
    let found = ask("R", Some("ENG")).await;
    assert_eq!(found.total, 55);

    // No page's name holds a word beginning with `z`: the bodies answer.
    let found = ask("z", None).await;
    assert_eq!((found.total, ids(&found)), (1, vec![bodied.clone()]));
    let found = ask("z", Some("ENG")).await;
    assert_eq!(found.total, 0);
}

/// Where Docs opens and the spaces it hides (PR #2479, 2026-11-17): stored as
/// `knobas.setting` rows, read back as written, an id that names no space or
/// page refused, and a deleted source's rows gone with it. On a database of
/// its own: `docs.home` is one row for the whole database.
#[tokio::test]
async fn docs_choices_are_kept_and_go_with_their_source() {
    use knobas_app::docs::{DocsChoices, DocsHome, DocsHomeKind};
    let pool = scratch("docs_choices").await;
    knobas_db::migrate::run(&pool).await.unwrap();

    let none = knobas_app::docs::choices(&pool).await.unwrap();
    assert_eq!(
        none,
        DocsChoices::default(),
        "nothing chosen: Docs' own page, every space"
    );

    let home = DocsHome {
        kind: DocsHomeKind::Space,
        id: "conf/ENG".into(),
        title: "Engineering".into(),
    };
    let answer = knobas_app::docs::set_home(&pool, Some(home.clone()))
        .await
        .unwrap();
    assert_eq!(answer.home.as_ref(), Some(&home));
    knobas_app::docs::set_space_hidden(&pool, "conf/ARC", true)
        .await
        .unwrap();
    knobas_app::docs::set_space_hidden(&pool, "other/X", true)
        .await
        .unwrap();
    let read = knobas_app::docs::choices(&pool).await.unwrap();
    assert_eq!(
        read.home,
        Some(home),
        "read back as written, across a restart"
    );
    assert_eq!(
        read.hidden,
        vec!["conf/ARC".to_owned(), "other/X".to_owned()]
    );

    let shown = knobas_app::docs::set_space_hidden(&pool, "conf/ARC", false)
        .await
        .unwrap();
    assert_eq!(
        shown.hidden,
        vec!["other/X".to_owned()],
        "unhidden: its row is gone"
    );

    let page = DocsHome {
        kind: DocsHomeKind::Page,
        id: "conf:9".into(),
        title: "Eng home".into(),
    };
    knobas_app::docs::set_home(&pool, Some(page.clone()))
        .await
        .unwrap();
    assert_eq!(
        knobas_app::docs::choices(&pool).await.unwrap().home,
        Some(page)
    );

    for (kind, id) in [
        (DocsHomeKind::Space, "conf"),
        (DocsHomeKind::Space, "/ENG"),
        (DocsHomeKind::Page, "conf/ENG"),
        (DocsHomeKind::Page, ":9"),
    ] {
        let refused = knobas_app::docs::set_home(
            &pool,
            Some(DocsHome {
                kind,
                id: id.into(),
                title: String::new(),
            }),
        )
        .await;
        assert!(refused.is_err(), "{id} names no {kind:?}");
    }
    assert!(
        knobas_app::docs::set_space_hidden(&pool, "no-key", true)
            .await
            .is_err()
    );

    // Deleting `conf` takes its home and its hidden spaces, and leaves `other`'s.
    knobas_app::docs::set_space_hidden(&pool, "conf/ARC", true)
        .await
        .unwrap();
    knobas_app::docs::set_space_hidden(&pool, "conf_x/ARC", true)
        .await
        .unwrap();
    knobas_app::docs::forget_docs_choices(&pool, "conf")
        .await
        .unwrap();
    let left = knobas_app::docs::choices(&pool).await.unwrap();
    assert_eq!(left.home, None, "a home in the deleted source goes");
    assert_eq!(
        left.hidden,
        vec!["conf_x/ARC".to_owned(), "other/X".to_owned()],
        "`_` is no wildcard: conf_x stays"
    );

    // A source whose id holds `_` forgets its own home, not one whose id the `_` would match as a wildcard.
    let elsewhere = DocsHome {
        kind: DocsHomeKind::Page,
        id: "cxf:1".into(),
        title: "Elsewhere".into(),
    };
    knobas_app::docs::set_home(&pool, Some(elsewhere.clone()))
        .await
        .unwrap();
    knobas_app::docs::forget_docs_choices(&pool, "c_f")
        .await
        .unwrap();
    assert_eq!(
        knobas_app::docs::choices(&pool).await.unwrap().home,
        Some(elsewhere),
        "`_` in a source id is no wildcard"
    );

    let cleared = knobas_app::docs::set_home(&pool, None).await.unwrap();
    assert_eq!(cleared.home, None);
}
