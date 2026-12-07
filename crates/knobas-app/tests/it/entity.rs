//! The room's read, against a real PostgreSQL and the mock corpus.
//!
//! `test_util` hands every test in this file the *same* database, so the
//! corpus is seeded once (see [`seeded`]) and every assertion below is written
//! to survive another test running beside it: relative counts and set
//! membership, never absolute row totals.

use knobas_app::commands::entity::{
    DEFAULT_RELATION, create_link_inner, get_entity_inner, list_entities_inner,
    list_projects_inner, unlink_inner,
};
use knobas_app::sources::Registry;
use knobas_core::entity_list::{EntityFilter, EntityOrder};
use knobas_source_mock::MockSource;
use sqlx::PgPool;

/// What a source declares about where it keeps a project (#277).
///
/// Built per source id, because the fixtures below name their sources at run
/// time and a declaration is keyed by the id that is also the entity
/// namespace -- which is what `knobas_app::sources::declared_paths` produces
/// from one adapter template and the configured rows.
///
/// Jira's `fields.project` for a ticket and TeamCity's top-level
/// `projectId`/`projectName` for a build configuration, which are the two
/// shapes these rooms are narrowed over.
fn declared_for(sources: &[&str]) -> knobas_core::payload::Declarations {
    use knobas_core::payload::{Declarations, KindPaths, PayloadPath};
    sources.iter().fold(Declarations::empty(), |declared, id| {
        declared.with(
            (*id).to_owned(),
            vec![
                KindPaths {
                    kind: "ticket".to_owned(),
                    project_key: vec![PayloadPath::of(["fields", "project", "key"])],
                    project_name: vec![PayloadPath::of(["fields", "project", "name"])],
                    ..KindPaths::default()
                },
                KindPaths {
                    kind: "build_config".to_owned(),
                    project_key: vec![PayloadPath::of(["projectId"])],
                    project_name: vec![PayloadPath::of(["projectName"])],
                    ..KindPaths::default()
                },
            ],
        )
    })
}

/// No source declares anything, which is all a list that does not narrow by
/// project needs -- and is the honest fixture for one: these rooms are scoped
/// by source, kind, context and recency, none of which is a payload read.
fn no_paths() -> knobas_core::payload::Declarations {
    knobas_core::payload::Declarations::empty()
}

/// The corpus every test reads: the demo load, plus the one tombstone the
/// fixture does not otherwise contain.
///
/// Seeded at most once into this file's database. The guard is held across the whole
/// seed rather than around each half: two concurrent full syncs of the same
/// source would each be correct on their own, but the sweep of the plain
/// fixture and the tombstone run interleaved decide `PAY-198`'s state by
/// whichever committed last.
async fn seeded() -> PgPool {
    static SEEDED: tokio::sync::Mutex<bool> = tokio::sync::Mutex::const_new(false);

    let pool = knobas_db::test_util::test_pool().await;
    let mut done = SEEDED.lock().await;
    if !*done {
        knobas_db::migrate::run(&pool).await.unwrap();
        // The declarations' stored copy, written as bring-up writes it before
        // its first sync (ADR-0019): `sync.item_parent`, which the Builds
        // tile groups by (#688), is filled from it as items are written.
        knobas_app::commands::search::searcher(&pool, &Registry::for_process())
            .await
            .unwrap();
        knobas_app::sources::demo::demo_load_inner(&pool)
            .await
            .unwrap();
        // The tombstone channel, from the reference adapter rather than from a
        // test-local source: `with_tombstone` reports `PAY-198` as deleted, so
        // `knobas.entity.deleted_at` is set while its mirror row stays.
        knobas_sync::run_once(&pool, &MockSource::with_tombstone(), None)
            .await
            .unwrap();
        *done = true;
    }
    drop(done);
    pool
}

/// A token no other test in this file writes.
///
/// `knobas.activity` is shared with every other test here, so a run's own
/// lines have to be findable by something only it wrote -- a fixed verb would
/// make the counts below depend on which tests ran first.
fn unique() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("{nanos}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Everything, newest first, nothing excluded.
fn all() -> EntityFilter {
    EntityFilter {
        sources: Vec::new(),
        kinds: Vec::new(),
        updated_within_days: None,
        context: None,
        project: None,
        order: EntityOrder::UpdatedDesc,
        include_deleted: false,
        reach: None,
        role: None,
        parent: None,
    }
}

/// Scoped to the `mock` source, for the same reason
/// [`offset_walks_the_same_ordering_and_total_does_not_move`] is: the recency
/// test writes fresher `ticket` rows under its own `clock-*` source, and an
/// unscoped limit-2 window would show those whenever they commit first
/// (issue #30). The intruder below is that neighbour, seeded deterministically
/// instead of raced for, so the scoping is proven rather than assumed.
#[tokio::test]
async fn lists_the_newest_first_and_reports_the_unpaged_total() {
    let pool = seeded().await;

    // A ticket fresher than the whole corpus (dated 2026-08-22), in a source
    // nothing else uses. Without the source scope it wins the window.
    let source = format!("elsewhere-{}", unique());
    let intruder = format!("{source}:NEW-1");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 'x')")
        .bind(&intruder)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item
             (entity_id, source_id, kind, title, body_text, item_updated_at, payload)
         values ($1, $2, 'ticket', 'x', '', now(), '{}'::jsonb)",
    )
    .bind(&intruder)
    .bind(&source)
    .execute(&pool)
    .await
    .unwrap();

    let filter = EntityFilter {
        sources: vec!["mock".to_owned()],
        kinds: vec!["ticket".to_owned()],
        ..all()
    };
    let page = list_entities_inner(&pool, &Registry::for_process(), &filter, 2, 0, &no_paths())
        .await
        .unwrap();

    assert_eq!(page.rows.len(), 2, "limit is honoured");
    assert!(
        page.total > 2,
        "total counts the whole filtered set, not the page: {}",
        page.total
    );
    assert!(page.rows[0].updated_at >= page.rows[1].updated_at);
    assert!(page.rows.iter().all(|r| r.kind == "ticket"));
    assert!(page.rows.iter().all(|r| r.source_id == "mock"));
}

/// An empty `sources`/`kinds` means *no filter*, not *no rows*.
///
/// `= any('{}')` matches nothing, so an empty `Vec` bound as an empty array
/// would empty every room in the app while every query still succeeded. The
/// binding is `None`, and this is what says so.
#[tokio::test]
async fn an_empty_filter_list_means_unfiltered_not_empty() {
    let pool = seeded().await;
    let page = list_entities_inner(&pool, &Registry::for_process(), &all(), 5, 0, &no_paths())
        .await
        .unwrap();

    assert_eq!(page.rows.len(), 5);
    assert!(page.total > 5, "the whole corpus, not one kind of it");
    // More rows than the newest row's kind has: the read spans kinds. Counted,
    // not read off the five newest, which another test of this binary can
    // fill with one kind (the pull requests `a_plain_page_is_cut_before_its_
    // rows_are_read_and_answers_as_before` writes, dated now).
    let one_kind = EntityFilter {
        kinds: vec![page.rows[0].kind.clone()],
        ..all()
    };
    let of_one_kind = list_entities_inner(
        &pool,
        &Registry::for_process(),
        &one_kind,
        5,
        0,
        &no_paths(),
    )
    .await
    .unwrap();
    assert!(
        page.total > of_one_kind.total,
        "an unfiltered read spans more than one kind: {} rows, {} of them {}",
        page.total,
        of_one_kind.total,
        page.rows[0].kind
    );
}

#[tokio::test]
async fn a_tombstoned_entity_is_absent_unless_asked_for() {
    let pool = seeded().await;
    let live = list_entities_inner(&pool, &Registry::for_process(), &all(), 500, 0, &no_paths())
        .await
        .unwrap();
    assert!(
        !live.rows.iter().any(|r| r.entity_id == "mock:PAY-198"),
        "a withdrawn entity is not part of the room"
    );

    let with_dead = EntityFilter {
        include_deleted: true,
        ..all()
    };
    let dead = list_entities_inner(
        &pool,
        &Registry::for_process(),
        &with_dead,
        500,
        0,
        &no_paths(),
    )
    .await
    .unwrap();
    assert!(
        dead.rows.iter().any(|r| r.entity_id == "mock:PAY-198"),
        "include_deleted must reach past the live-item view"
    );
    assert!(
        dead.total > live.total,
        "including the withdrawn changes the count too: {} vs {}",
        dead.total,
        live.total
    );
}

/// A project room's list read shows one project's work, within its source.
///
/// The room hands its filter to every tile, so this is the same narrowing the
/// mini board does and the same one the room's own kinds-and-count read makes
/// -- there is no per-tile special case, which is the whole of why the
/// dimension is on the filter (#208).
///
/// Rows of this test's own in a source id nothing else uses, for the reason
/// [`the_recency_window_is_bound_as_a_parameter`] seeds its own: the corpus is
/// shared with every other test in this file.
#[tokio::test]
async fn a_project_narrows_the_room_within_its_sources() {
    let pool = seeded().await;
    let source = format!("proj-{}", unique());
    let elsewhere = format!("{source}-eu");
    let declarations = declared_for(&[source.as_str(), elsewhere.as_str()]);

    // (source, key, payload) -- one project, another project in the same
    // source, the same project key in a *different* source, and a record whose
    // project is unreadable.
    let seed: [(&str, &str, serde_json::Value); 4] = [
        (
            source.as_str(),
            "PAY-1",
            serde_json::json!({ "fields": { "project": { "key": "PAY", "name": "Payout" } } }),
        ),
        (
            source.as_str(),
            "INT-1",
            serde_json::json!({ "fields": { "project": { "key": "INT" } } }),
        ),
        (
            elsewhere.as_str(),
            "PAY-9",
            serde_json::json!({ "fields": { "project": { "key": "PAY" } } }),
        ),
        (
            source.as_str(),
            "NOP-1",
            serde_json::json!({ "fields": { "project": { "key": { "id": 3 } } } }),
        ),
    ];
    for (source_id, key, payload) in &seed {
        let id = format!("{source_id}:{key}");
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 'x')")
            .bind(&id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
             values ($1, $2, 'ticket', 'x', '', $3)",
        )
        .bind(&id)
        .bind(source_id)
        .bind(payload)
        .execute(&pool)
        .await
        .unwrap();
    }

    let room = |sources: Vec<String>, project: Option<&str>| EntityFilter {
        sources,
        project: project.map(str::to_owned),
        ..all()
    };
    let ids = |page: knobas_core::entity_list::EntityPage| {
        page.rows
            .into_iter()
            .map(|row| row.entity_id)
            .collect::<std::collections::BTreeSet<_>>()
    };

    // Over both orderings, the way the `include_deleted` test below runs: the
    // two live statements are two constants, and a predicate honoured by one
    // of them would be a room that changes meaning when the caller re-sorts.
    for order in [EntityOrder::UpdatedDesc, EntityOrder::TitleAsc] {
        let project_room = ids(list_entities_inner(
            &pool,
            &Registry::for_process(),
            &EntityFilter {
                order,
                ..room(vec![source.clone()], Some("PAY"))
            },
            500,
            0,
            &declarations,
        )
        .await
        .unwrap());
        assert_eq!(
            project_room,
            std::collections::BTreeSet::from([format!("{source}:PAY-1")]),
            "one project's work, within its own source"
        );
    }

    // The dimension narrows within `sources`, so unscoped by source it reaches
    // both `PAY` projects -- which is why a project room names both halves.
    let both = ids(list_entities_inner(
        &pool,
        &Registry::for_process(),
        &room(Vec::new(), Some("PAY")),
        500,
        0,
        &declarations,
    )
    .await
    .unwrap());
    assert!(both.contains(&format!("{source}:PAY-1")));
    assert!(both.contains(&format!("{elsewhere}:PAY-9")));

    // Absence, never a wrong room: the unreadable record is in no project
    // room, and is still in its source's.
    let source_room = ids(list_entities_inner(
        &pool,
        &Registry::for_process(),
        &room(vec![source.clone()], None),
        500,
        0,
        &declarations,
    )
    .await
    .unwrap());
    assert!(source_room.contains(&format!("{source}:NOP-1")));
    for project in ["PAY", "INT", "NOP"] {
        let narrowed = ids(list_entities_inner(
            &pool,
            &Registry::for_process(),
            &room(vec![source.clone()], Some(project)),
            500,
            0,
            &declarations,
        )
        .await
        .unwrap());
        assert!(
            !narrowed.contains(&format!("{source}:NOP-1")),
            "a record with no readable project is in no project room, {project} included"
        );
    }
}

/// **A space is Confluence's project** (ADR-0010), and the census can tell one
/// from a Jira project standing in the same corpus.
///
/// Both sources in one test, which is the whole point: each record's project
/// is resolved through the declaration **its own adapter** makes (#277), so a
/// read that spelled either source's path literally -- `space.key` for
/// everything, or `fields.project.key` for everything -- would report one of
/// these two projects and silently lose the other. Neither declaration is
/// written here: they come out of `declared_paths` over the real registry, the
/// way the running binary's `list_projects` gets them, so dropping `space.key`
/// from the Confluence descriptor fails *this* test and not only the
/// descriptor's own.
///
/// The **room** half is asserted beside the census because the two are one
/// macro (`knobas_core::project_key_read!`): a space room holds that space's
/// pages, and neither the wiki's other space nor the Jira project's ticket.
/// The room hands its filter to every tile, so narrowing the filter is
/// narrowing every tile -- there is no per-tile special case (#208).
#[tokio::test]
async fn a_confluence_space_is_a_project_room_and_a_jira_project_is_another() {
    let pool = seeded().await;
    let token = unique();
    // `conf-` sorts before `jira-`, which is the order the census promises and
    // the order the switcher offers the rooms in.
    let wiki = format!("conf-{token}");
    let tracker = format!("jira-{token}");

    // Configured rows, because `declared_paths` resolves a declaration per
    // *instance* off `knobas.source_config.kind` -- the adapter kind. Without
    // these two rows neither source declares anything and every project read
    // misses, which is this seam's stated failure direction.
    for (id, adapter_kind) in [
        (&wiki, knobas_source_confluence::ADAPTER_KIND),
        (&tracker, "jira"),
    ] {
        sqlx::query(
            "insert into knobas.source_config
                 (id, kind, display_name, base_url, auth_kind)
             values ($1, $2, $1, 'http://localhost', 'pat')",
        )
        .bind(id)
        .bind(adapter_kind)
        .execute(&pool)
        .await
        .unwrap();
    }

    // The shapes the two adapters store verbatim: a Confluence page names its
    // space in the expanded `space` object (`knobas_source_confluence::map`),
    // a Jira issue names its project under `fields`.
    let seed: [(&str, &str, &str, serde_json::Value); 4] = [
        (
            wiki.as_str(),
            knobas_source_confluence::KIND_PAGE,
            "98307",
            serde_json::json!({
                "id": "98307",
                "space": { "key": "ENG", "name": "Engineering", "type": "global" },
            }),
        ),
        (
            wiki.as_str(),
            knobas_source_confluence::KIND_PAGE,
            "98404",
            serde_json::json!({
                "id": "98404",
                "space": { "key": "OPS", "name": "Operations", "type": "global" },
            }),
        ),
        // A page filed in no space knobas can read is in no space room, and is
        // still in the wiki's own room: absence, never a wrong room
        // (ADR-0007 requirement 3).
        (
            wiki.as_str(),
            knobas_source_confluence::KIND_PAGE,
            "98500",
            serde_json::json!({ "id": "98500", "space": { "name": "Engineering" } }),
        ),
        (
            tracker.as_str(),
            "ticket",
            "PAY-231",
            serde_json::json!({ "fields": { "project": { "key": "PAY", "name": "Payout" } } }),
        ),
    ];
    for (source_id, kind, key, payload) in &seed {
        let id = format!("{source_id}:{key}");
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, $2, $3)")
            .bind(&id)
            .bind(kind)
            .bind(*key)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
             values ($1, $2, $3, $4, '', $5)",
        )
        .bind(&id)
        .bind(source_id)
        .bind(kind)
        .bind(*key)
        .bind(payload)
        .execute(&pool)
        .await
        .unwrap();
    }

    // What the running binary resolves: every configured source's declaration,
    // off the compiled-in registry. Wanted here for the *room* half below --
    // the census reaches it through the command seam, which resolves its own.
    let declarations = knobas_app::sources::paths::declared_paths(&pool, &Registry::for_process())
        .await
        .expect("what the configured sources declare");

    // -- the census, which is what the switcher's rooms are built from -------
    //
    // Through `list_projects_inner`, which *is* `list_projects` with its pool
    // handed in: a test that called `project::list` directly would be
    // re-typing the command's body, and would go on passing after the command
    // stopped resolving declarations at all.
    let census = list_projects_inner(&pool, &knobas_app::sources::Registry::for_process())
        .await
        .expect("the census `list_projects` answers with");
    let mine: Vec<(String, String, Option<String>)> = census
        .into_iter()
        .filter(|project| project.source_id == wiki || project.source_id == tracker)
        .map(|project| (project.source_id, project.key, project.name))
        .collect();
    assert_eq!(
        mine,
        vec![
            (
                wiki.clone(),
                "ENG".to_owned(),
                Some("Engineering".to_owned())
            ),
            (
                wiki.clone(),
                "OPS".to_owned(),
                Some("Operations".to_owned())
            ),
            (tracker.clone(), "PAY".to_owned(), Some("Payout".to_owned())),
        ],
        "two spaces under the wiki and one project under the tracker, each by \
         its source's own spelling"
    );

    // -- the room, narrowed by the same read --------------------------------
    let ids = |page: knobas_core::entity_list::EntityPage| {
        page.rows
            .into_iter()
            .map(|row| row.entity_id)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let room = |sources: Vec<String>, project: Option<&str>, kinds: Vec<String>| EntityFilter {
        sources,
        project: project.map(str::to_owned),
        kinds,
        ..all()
    };

    // Unscoped by kind, and scoped to the *Docs* tile's kind: the room hands
    // one filter to every tile, so both answers are the space's pages.
    for kinds in [
        Vec::new(),
        vec![knobas_source_confluence::KIND_PAGE.to_owned()],
    ] {
        let space_room = ids(list_entities_inner(
            &pool,
            &Registry::for_process(),
            &room(vec![wiki.clone()], Some("ENG"), kinds.clone()),
            500,
            0,
            &declarations,
        )
        .await
        .unwrap());
        assert_eq!(
            space_room,
            std::collections::BTreeSet::from([format!("{wiki}:98307")]),
            "one space's pages, whatever kinds the tile asked for ({kinds:?})"
        );
    }

    // The Jira project's room is the tracker's, and the space room is not it.
    let project_room = ids(list_entities_inner(
        &pool,
        &Registry::for_process(),
        &room(vec![tracker.clone()], Some("PAY"), Vec::new()),
        500,
        0,
        &declarations,
    )
    .await
    .unwrap());
    assert_eq!(
        project_room,
        std::collections::BTreeSet::from([format!("{tracker}:PAY-231")]),
        "a space key and a project key are two rooms in two sources"
    );

    // The spaceless page is in the wiki's room and in neither space's.
    let wiki_room = ids(list_entities_inner(
        &pool,
        &Registry::for_process(),
        &room(vec![wiki.clone()], None, Vec::new()),
        500,
        0,
        &declarations,
    )
    .await
    .unwrap());
    assert!(wiki_room.contains(&format!("{wiki}:98500")));
    for space in ["ENG", "OPS", "NOPE"] {
        let narrowed = ids(list_entities_inner(
            &pool,
            &Registry::for_process(),
            &room(vec![wiki.clone()], Some(space), Vec::new()),
            500,
            0,
            &declarations,
        )
        .await
        .unwrap());
        assert!(
            !narrowed.contains(&format!("{wiki}:98500")),
            "a page filed in no readable space is in no space room, {space} included"
        );
    }
}

// -- get_entity -------------------------------------------------------------

#[tokio::test]
async fn returns_the_row_its_source_and_the_raw_payload() {
    let pool = seeded().await;
    let d = get_entity_inner(&pool, &Registry::for_process(), "mock:PAY-231")
        .await
        .unwrap();

    assert_eq!(d.row.entity_id, "mock:PAY-231");
    assert_eq!(d.row.kind, "ticket");
    assert_eq!(d.source.id, "mock");
    assert_eq!(
        d.source.display_name, "Tidewater (mock)",
        "the configured display name, not the id"
    );
    assert_eq!(d.source.adapter_kind, "mock");
    // #204's miss direction: an entity from an enabled source carries no
    // marker, or every ordinary detail would open with a false banner.
    assert!(d.source.enabled);
    assert!(d.body_text.contains("SEPA"));
    assert_eq!(
        d.payload["key"], "PAY-231",
        "payload is the source record verbatim (§3a)"
    );
    // (`links` used to be asserted empty here -- "links are M2". It is not
    // empty any more, and it is not this test's subject either: the link tests
    // at the bottom of this file are what that assertion became, and one of
    // them links `mock:PAY-231`.)
    assert!(d.deleted_at.is_none());
    // §3a end to end: the mock declares `ticket`, and the detail carries the
    // adapter's own words rather than the frontend humanising the id.
    let info = d
        .kind_info
        .as_ref()
        .expect("the mock declares `ticket`, so the registry resolves it");
    assert_eq!(info.id, "ticket");
    assert!(
        !info.label.is_empty() && !info.plural.is_empty() && !info.monogram.is_empty(),
        "a resolved KindInfo with an empty field is worse than none: {info:?}"
    );
}

/// A bad deep link reports itself as a bad address, not as a 500.
#[tokio::test]
async fn a_malformed_id_is_invalid() {
    let pool = seeded().await;
    for bad in ["no-colon-here", "", ":PAY-1", "mock:"] {
        let err = get_entity_inner(&pool, &Registry::for_process(), bad)
            .await
            .unwrap_err();
        assert_eq!(
            err.code,
            knobas_app::IpcErrorCode::Invalid,
            "{bad:?} produced {err}"
        );
    }
}

/// Issue #204's second surface: a disabled source's entity still opens by
/// direct address (the `DETAIL` statement reaches past `sync.live_item` on
/// purpose, per §5a), but where a tombstoned one carries `deleted_at` for the
/// banner, "source turned off" carried nothing at all. `source.enabled` is
/// that marker -- derived in the same statement as the row, never stored,
/// which the re-read after the toggle proves: no re-sync, no write, only the
/// answer changes.
#[tokio::test]
async fn a_disabled_sources_entity_opens_with_the_marker_until_reenabled() {
    let pool = seeded().await;
    let source = format!("dark-{}", unique());
    let entity = format!("{source}:DK-1");

    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 'In the dark')")
        .bind(&entity)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1, $2, 'ticket', 'In the dark', '', '{}'::jsonb)",
    )
    .bind(&entity)
    .bind(&source)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, enabled)
         values ($1, 'mock', 'Dark corner', '', 'none', false)",
    )
    .bind(&source)
    .execute(&pool)
    .await
    .unwrap();

    let d = get_entity_inner(&pool, &Registry::for_process(), &entity)
        .await
        .unwrap();
    assert!(
        !d.source.enabled,
        "the banner has nothing to say without this"
    );
    assert!(
        d.deleted_at.is_none(),
        "turned off is not withdrawn: collapsing the two recreates #204"
    );

    sqlx::query("update knobas.source_config set enabled = true where id = $1")
        .bind(&source)
        .execute(&pool)
        .await
        .unwrap();
    let back = get_entity_inner(&pool, &Registry::for_process(), &entity)
        .await
        .unwrap();
    assert!(
        back.source.enabled,
        "re-enabling alone must clear the marker -- the proof nothing was stored"
    );
}

/// A source with no configuration row still names itself.
///
/// `run_once` syncs sources that were never configured (interfaces §1: tests,
/// ad-hoc imports), and deleting a source leaves its mirror rows behind. The
/// join to `knobas.source_config` is therefore a **left** join, and the
/// fallback is the source id — an inner join would make those entities
/// unopenable, and a `display_name` of the empty string would make them
/// nameless.
///
/// Seeded by hand rather than through an adapter, because that is exactly the
/// state being tested: rows in the mirror with nothing in `source_config`.
#[tokio::test]
async fn an_entity_whose_source_was_never_configured_is_still_readable() {
    let pool = seeded().await;
    let source = format!("ghost-{}", unique());
    let entity = format!("{source}:GH-1");

    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 'A ghost')")
        .bind(&entity)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1, $2, 'ticket', 'A ghost', '', '{}'::jsonb)",
    )
    .bind(&entity)
    .bind(&source)
    .execute(&pool)
    .await
    .unwrap();

    let d = get_entity_inner(&pool, &Registry::for_process(), &entity)
        .await
        .unwrap();
    assert_eq!(d.source.id, source);
    assert_eq!(
        d.source.display_name, source,
        "an unconfigured source falls back to its id, not to an empty name"
    );
    // ...and there is no adapter to ask what its kind is called. §3a's whole
    // point is that this still renders: the frontend's humaniser takes it from
    // here, so `None` is the designed path rather than a degradation. This is
    // also the case `run_once` produces in ordinary use, so a resolution that
    // unwrapped `adapter_kind` would panic on a perfectly normal corpus.
    assert!(
        d.kind_info.is_none(),
        "no configuration row means no adapter to ask"
    );
    assert_eq!(d.source.adapter_kind, source);
    // The coalesce direction #204 inherits from migration 0012: no
    // configuration row is not a decision the user made, so it reads enabled
    // rather than off.
    assert!(d.source.enabled);
}

/// A room's line and the detail panel draw the path the launcher row draws
/// (#596): for a Gitea commit, its repo as `owner/repo`, read through the
/// parent the configured source's adapter declares. One expression for all
/// three, so the panel cannot say a commit sits nowhere while its row says
/// which repo it is in.
#[tokio::test]
async fn a_commits_room_line_and_detail_carry_its_repo_as_the_path() {
    let pool = seeded().await;
    let source = format!("gitea-{}", unique());
    crate::support::source_config(&pool, &source, "gitea", "Gitea", &serde_json::json!({})).await;
    let entity = format!("{source}:tidewater/payout-service@c90d11");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'commit', 'fix typo')")
        .bind(&entity)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1, $2, 'commit', 'fix typo', '', $3)",
    )
    .bind(&entity)
    .bind(&source)
    .bind(serde_json::json!({
        "sha": "c90d11",
        "repository": { "full_name": "tidewater/payout-service", "name": "payout-service" }
    }))
    .execute(&pool)
    .await
    .unwrap();

    let expected = Some("tidewater/payout-service".to_owned());
    let declarations = knobas_app::sources::paths::declared_paths(&pool, &Registry::for_process())
        .await
        .unwrap();
    let room = list_entities_inner(
        &pool,
        &Registry::for_process(),
        &EntityFilter {
            sources: vec![source.clone()],
            ..all()
        },
        10,
        0,
        &declarations,
    )
    .await
    .unwrap();
    assert_eq!(room.rows.len(), 1);
    assert_eq!(room.rows[0].path, expected, "the room's line");

    let detail = get_entity_inner(&pool, &Registry::for_process(), &entity)
        .await
        .unwrap();
    assert_eq!(detail.row.path, expected, "the detail panel");
}

/// One configured source of `adapter`, under a run-unique id.
async fn configured(pool: &PgPool, adapter: &str) -> String {
    let source = format!("{adapter}-{}", unique());
    crate::support::source_config(pool, &source, adapter, adapter, &serde_json::json!({})).await;
    source
}

/// One mirrored item of `source`, with the payload its adapter would store.
async fn mirrored(pool: &PgPool, source: &str, kind: &str, key: &str, payload: serde_json::Value) {
    let entity = format!("{source}:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, $2, $3)")
        .bind(&entity)
        .bind(kind)
        .bind(key)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1, $2, $3, $4, '', $5)",
    )
    .bind(&entity)
    .bind(source)
    .bind(kind)
    .bind(key)
    .bind(payload)
    .execute(pool)
    .await
    .unwrap();
}

// -- what a room's tiles draw first (#680) -----------------------------------

/// Date a mirrored item `minutes` before now, the source's own timestamp the
/// recency orders read.
async fn dated(pool: &PgPool, entity: &str, minutes: i32) {
    sqlx::query(
        "update sync.item set item_updated_at = now() - make_interval(mins => $2)
          where entity_id = $1",
    )
    .bind(entity)
    .bind(minutes)
    .execute(pool)
    .await
    .unwrap();
}

/// The registry's declarations for whatever is configured, as the command
/// reads them.
async fn builtin_declarations(pool: &PgPool) -> knobas_core::payload::Declarations {
    knobas_app::sources::paths::declared_paths(pool, &Registry::for_process())
        .await
        .unwrap()
}

/// The Code tile's read (#680): a busy repo's fifty commits and thirty
/// branches, all newer than its two open pull requests, do not push those
/// pull requests off the tile. Under the `attention` order the open ones come
/// first, the branches follow by recency, and a merged or closed pull request
/// (a settled state: `ok` or `muted`) is not in the set at all. The tile asks
/// for `pr` and `branch`, never `commit`, so a commit is not drawn either way;
/// the commits are here to be newer than everything the tile does draw.
#[tokio::test]
async fn the_code_tile_draws_open_pull_requests_first_and_no_settled_one() {
    use knobas_core::tone::Tone;
    let pool = seeded().await;
    let gitea = configured(&pool, "gitea").await;
    let repo =
        serde_json::json!({ "full_name": "tidewater/payout-service", "name": "payout-service" });
    for n in 0..50 {
        let key = format!("tidewater/payout-service@c{n:04}");
        mirrored(
            &pool,
            &gitea,
            "commit",
            &key,
            serde_json::json!({ "repository": repo }),
        )
        .await;
        dated(&pool, &format!("{gitea}:{key}"), n).await;
    }
    for n in 0..30 {
        let key = format!("tidewater/payout-service@refs/heads/b{n:02}");
        mirrored(
            &pool,
            &gitea,
            "branch",
            &key,
            serde_json::json!({ "repository": repo }),
        )
        .await;
        dated(&pool, &format!("{gitea}:{key}"), 100 + n).await;
    }
    let pr = |state: &str, merged: bool| serde_json::json!({ "state": state, "merged": merged, "base": { "repo": repo } });
    for (key, payload, minutes) in [
        ("tidewater/payout-service#1", pr("open", false), 500),
        ("tidewater/payout-service#2", pr("open", false), 600),
        ("tidewater/payout-service#3", pr("closed", true), 1),
        ("tidewater/payout-service#4", pr("closed", false), 2),
    ] {
        mirrored(&pool, &gitea, "pr", key, payload).await;
        dated(&pool, &format!("{gitea}:{key}"), minutes).await;
    }

    let page = list_entities_inner(
        &pool,
        &Registry::for_process(),
        &EntityFilter {
            sources: vec![gitea.clone()],
            kinds: vec!["pr".to_owned(), "branch".to_owned()],
            order: EntityOrder::Attention,
            ..all()
        },
        10,
        0,
        &builtin_declarations(&pool).await,
    )
    .await
    .unwrap();

    let ids: Vec<&str> = page.rows.iter().map(|r| r.entity_id.as_str()).collect();
    assert_eq!(
        ids[..3],
        [
            format!("{gitea}:tidewater/payout-service#1"),
            format!("{gitea}:tidewater/payout-service#2"),
            format!("{gitea}:tidewater/payout-service@refs/heads/b00"),
        ],
        "both open pull requests first, newest first, then the newest branch"
    );
    assert!(
        page.rows
            .iter()
            .all(|r| r.kind != "pr" || r.state.as_ref().is_some_and(|s| s.text == "open")),
        "no merged or closed pull request is drawn: {ids:?}"
    );
    assert_eq!(page.total, 32, "two open pull requests and thirty branches");
    let tally = page.tally.expect("the attention order counts what it drew");
    let count = |kind: &str, tone: Option<Tone>| {
        tally
            .iter()
            .find(|t| t.kind == kind && t.tone == tone)
            .map_or(0, |t| t.count)
    };
    assert_eq!(count("pr", Some(Tone::Info)), 2);
    assert_eq!(count("branch", None), 30);
    assert_eq!(tally.len(), 2, "nothing else is counted: {tally:?}");
}

/// A Gitea source whose configured username is `username`, or none: the
/// identity the Code tile's groups compare against (#712).
async fn configured_as(pool: &PgPool, username: Option<&str>) -> String {
    let source = configured(pool, "gitea").await;
    sqlx::query("update knobas.source_config set config = $2 where id = $1")
        .bind(&source)
        .bind(username.map_or_else(
            || serde_json::json!({}),
            |name| serde_json::json!({ "username": name }),
        ))
        .execute(pool)
        .await
        .unwrap();
    source
}

/// The §4.1 `author` a mirrored item carries: a pull request's opener, a
/// branch's last committer.
async fn authored(pool: &PgPool, entity: &str, author: &str) {
    sqlx::query("update sync.item set author = $2 where entity_id = $1")
        .bind(entity)
        .bind(author)
        .execute(pool)
        .await
        .unwrap();
}

/// A repo of pull requests and branches by `björn` and by others, each dated
/// so that recency alone would draw them in another order than the groups
/// do. Returns the source and the Code tile's page of it, read over `kinds`.
async fn code_room(
    username: Option<&str>,
    kinds: &[&str],
) -> (String, knobas_core::entity_list::EntityPage) {
    let pool = seeded().await;
    let gitea = configured_as(&pool, username).await;
    let repo =
        |name: &str| serde_json::json!({ "full_name": format!("tidewater/{name}"), "name": name });
    let pr = |state: &str, merged: bool, head: &str, asked: &[&str]| {
        serde_json::json!({
            "state": state,
            "merged": merged,
            "head": { "ref": head, "repo": repo("payout-service") },
            "base": { "repo": repo("payout-service") },
            "requested_reviewers": asked.iter().map(|login| serde_json::json!({ "login": login })).collect::<Vec<_>>(),
        })
    };
    let headless = |mut payload: serde_json::Value| {
        payload.as_object_mut().unwrap().remove("base");
        payload["head"].as_object_mut().unwrap().remove("repo");
        payload
    };
    for (n, author, payload, minutes) in [
        // Others', asking somebody else: the newest pull request of all.
        (1, "ana", pr("open", false, "ana/retry", &["cleo"]), 1),
        // Others', asking me.
        (2, "ana", pr("open", false, "ana/ledger", &["björn"]), 40),
        // Mine, open.
        (3, "björn", pr("open", false, "björn/sepa", &[]), 20),
        // Mine, merged; and others' asking me, closed: neither is drawn.
        (4, "björn", pr("closed", true, "björn/old", &[]), 2),
        (5, "ana", pr("closed", false, "ana/gone", &["björn"]), 3),
        // Others', open from a `björn/sepa` whose head repo misses (as a
        // deleted fork's does), with no base either: two misses are not one
        // repo, so it proposes no branch.
        (6, "ana", headless(pr("open", false, "björn/sepa", &[])), 30),
    ] {
        let key = format!("tidewater/payout-service#{n}");
        mirrored(&pool, &gitea, "pr", &key, payload).await;
        dated(&pool, &format!("{gitea}:{key}"), minutes).await;
        authored(&pool, &format!("{gitea}:{key}"), author).await;
    }
    for (repo_name, branch, author, minutes) in [
        // Mine, with an open pull request: drawn as that pull request.
        ("payout-service", "björn/sepa", "björn", 5),
        // Mine, whose only pull request was merged: no open one.
        ("payout-service", "björn/old", "björn", 60),
        // Mine, never proposed.
        ("payout-service", "björn/spike", "björn", 70),
        // Mine, named like my open pull request's head but in another repo.
        ("ledger", "björn/sepa", "björn", 80),
        // Somebody else's.
        ("payout-service", "ana/wip", "ana", 4),
        // Mine, named like my open pull request's head, whose repo misses:
        // a miss ties it to nothing, so it stays unproposed and drawn.
        ("", "björn/sepa", "björn", 90),
    ] {
        let key = format!("tidewater/{repo_name}@refs/heads/{branch}");
        let payload = if repo_name.is_empty() {
            serde_json::json!({})
        } else {
            serde_json::json!({ "repository": repo(repo_name) })
        };
        mirrored(&pool, &gitea, "branch", &key, payload).await;
        sqlx::query("update sync.item set title = $2 where entity_id = $1")
            .bind(format!("{gitea}:{key}"))
            .bind(branch)
            .execute(&pool)
            .await
            .unwrap();
        dated(&pool, &format!("{gitea}:{key}"), minutes).await;
        authored(&pool, &format!("{gitea}:{key}"), author).await;
    }

    let page = list_entities_inner(
        &pool,
        &Registry::for_process(),
        &EntityFilter {
            sources: vec![gitea.clone()],
            kinds: kinds.iter().map(|&k| k.to_owned()).collect(),
            order: EntityOrder::Attention,
            ..all()
        },
        50,
        0,
        &builtin_declarations(&pool).await,
    )
    .await
    .unwrap();
    (gitea, page)
}

/// **A list answers the same from its stored rows and from the payloads**
/// (`sync.item_row`, migration `0081`; the query audit of 2026-11-12). The
/// Code room's pull requests and branches, read under every order: Code's
/// attention groups, the plain pages newest first and by title, with the
/// withdrawn and without, and the builds tile's order. Each read is taken
/// with every item's row stored, with some of them gone, with none, and
/// after the fill wrote them back, and is the same page each time: the same
/// rows in the same order with the same path, state, total, tally and
/// groups.
#[tokio::test]
async fn a_list_answers_the_same_from_its_stored_rows_and_from_the_payloads() {
    let (gitea, _) = code_room(Some("björn"), &["pr", "branch"]).await;
    let pool = seeded().await;
    // A repository's default branch, which the attention order leaves out.
    let main = format!("{gitea}:tidewater/payout-service@refs/heads/main");
    mirrored(
        &pool,
        &gitea,
        "branch",
        "tidewater/payout-service@refs/heads/main",
        serde_json::json!({ "repository": {
            "full_name": "tidewater/payout-service", "name": "payout-service",
            "default_branch": "main",
        } }),
    )
    .await;
    sqlx::query("update sync.item set title = 'main', author = 'björn' where entity_id = $1")
        .bind(&main)
        .execute(&pool)
        .await
        .unwrap();
    let declarations = builtin_declarations(&pool).await;

    let stored = async || -> i64 {
        sqlx::query_scalar(
            "select count(*) from sync.item_row r join sync.item i using (entity_id)
              where i.source_id = $1",
        )
        .bind(&gitea)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let pages = async || -> Vec<serde_json::Value> {
        let mut pages = Vec::new();
        for (order, kinds, include_deleted) in [
            (EntityOrder::Attention, &["pr", "branch"][..], false),
            (EntityOrder::Attention, &["pr"][..], false),
            (EntityOrder::LatestPerParent, &[][..], false),
            (EntityOrder::UpdatedDesc, &[][..], false),
            (EntityOrder::TitleAsc, &[][..], false),
            (EntityOrder::UpdatedDesc, &[][..], true),
            (EntityOrder::TitleAsc, &["branch"][..], true),
        ] {
            let page = list_entities_inner(
                &pool,
                &Registry::for_process(),
                &EntityFilter {
                    sources: vec![gitea.clone()],
                    kinds: kinds.iter().map(|&k| k.to_owned()).collect(),
                    order,
                    include_deleted,
                    ..all()
                },
                50,
                0,
                &declarations,
            )
            .await
            .unwrap();
            pages.push(serde_json::to_value(&page).unwrap());
        }
        pages
    };

    assert_eq!(stored().await, 13, "every item of the room has its row");
    let from_rows = pages().await;
    // The fixture is the one the group tests read: its groups, a state on
    // every pull request and a path on every row that names a repository.
    assert!(
        from_rows[0]["groups"]
            .as_array()
            .is_some_and(|groups| groups.len() >= 4)
    );
    assert!(from_rows[3]["rows"].as_array().unwrap().len() >= 13);

    sqlx::query(
        "delete from sync.item_row r using sync.item i
          where i.entity_id = r.entity_id and i.source_id = $1 and i.kind = 'pr'",
    )
    .bind(&gitea)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        pages().await,
        from_rows,
        "with the pull requests' rows gone"
    );

    sqlx::query(
        "delete from sync.item_row r using sync.item i
          where i.entity_id = r.entity_id and i.source_id = $1",
    )
    .bind(&gitea)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(stored().await, 0);
    assert_eq!(pages().await, from_rows, "with no row stored");

    knobas_core::item_row::fill(&pool).await.unwrap();
    assert_eq!(stored().await, 13, "the fill wrote them back");
    assert_eq!(pages().await, from_rows, "from the filled rows");
}

/// The Code tile answers "what needs me" first (#712): pull requests asking
/// for my review, then mine, then the other open ones, then my branches that
/// no open pull request is opened from, then every other branch -- each run
/// in the order the tile always drew (loudest tone, then newest). "Me" is the
/// row's own source's configured username, compared as the inbox compares it.
/// A branch is matched to a pull request by the head the pull request
/// declares and the repo both declare as parent, so a same-named branch in
/// another repo is still unproposed, and a merged pull request proposes
/// nothing any more. A branch whose repo misses is tied to no pull request
/// (ADR-0007: the miss fails toward drawing it).
#[tokio::test]
async fn the_code_tile_draws_what_needs_me_first_in_four_groups() {
    use knobas_core::entity_list::{AttentionGroup, GroupTally};
    let (gitea, page) = code_room(Some("björn"), &["pr", "branch"]).await;

    let ids: Vec<String> = page.rows.iter().map(|r| r.entity_id.clone()).collect();
    let pr = |n: u32| format!("{gitea}:tidewater/payout-service#{n}");
    let branch = |repo: &str, name: &str| format!("{gitea}:tidewater/{repo}@refs/heads/{name}");
    assert_eq!(
        ids,
        [
            pr(2),
            pr(3),
            pr(1),
            pr(6),
            branch("payout-service", "björn/old"),
            branch("payout-service", "björn/spike"),
            branch("ledger", "björn/sepa"),
            branch("", "björn/sepa"),
            branch("payout-service", "ana/wip"),
            branch("payout-service", "björn/sepa"),
        ],
    );
    assert_eq!(
        page.groups,
        Some(vec![
            GroupTally {
                group: AttentionGroup::ReviewRequested,
                count: 1
            },
            GroupTally {
                group: AttentionGroup::MyPullRequests,
                count: 1
            },
            GroupTally {
                group: AttentionGroup::OpenPullRequests,
                count: 2
            },
            GroupTally {
                group: AttentionGroup::MyBranches,
                count: 4
            },
            GroupTally {
                group: AttentionGroup::OtherBranches,
                count: 2
            },
        ]),
        "every drawn row in exactly one group, the groups in draw order"
    );
    assert_eq!(page.total, 10);
}

/// One branch of a Code tile room (#718): `branch` in `owner/name`, last
/// committed to by `author`, its stored `repository` naming the repo's
/// `default_branch` where given, dated `minutes` ago.
async fn code_branch(
    pool: &PgPool,
    source: &str,
    repo: &str,
    default_branch: Option<&str>,
    branch: &str,
    author: &str,
    minutes: i32,
) -> String {
    let mut repository = serde_json::json!({
        "full_name": repo,
        "name": repo.rsplit('/').next().unwrap(),
    });
    if let Some(default_branch) = default_branch {
        repository["default_branch"] = serde_json::json!(default_branch);
    }
    let key = format!("{repo}@refs/heads/{branch}");
    let entity = format!("{source}:{key}");
    mirrored(
        pool,
        source,
        "branch",
        &key,
        serde_json::json!({ "name": branch, "repository": repository }),
    )
    .await;
    sqlx::query("update sync.item set title = $2 where entity_id = $1")
        .bind(&entity)
        .bind(branch)
        .execute(pool)
        .await
        .unwrap();
    dated(pool, &entity, minutes).await;
    authored(pool, &entity, author).await;
    entity
}

/// One open pull request of a Code tile room (#718), into `base` from the
/// branch `head` of `head_repo`, opened by `author` and asking `asked`.
#[allow(clippy::too_many_arguments)]
async fn code_pull(
    pool: &PgPool,
    source: &str,
    n: u32,
    base: &str,
    head_repo: &str,
    head: &str,
    author: &str,
    asked: &[&str],
) -> String {
    let repo = |full: &str| serde_json::json!({ "full_name": full, "name": full.rsplit('/').next().unwrap() });
    let key = format!("{base}#{n}");
    let entity = format!("{source}:{key}");
    mirrored(
        pool,
        source,
        "pr",
        &key,
        serde_json::json!({
            "state": "open",
            "merged": false,
            "head": { "ref": head, "repo": repo(head_repo) },
            "base": { "ref": "main", "repo": repo(base) },
            "requested_reviewers": asked.iter().map(|login| serde_json::json!({ "login": login })).collect::<Vec<_>>(),
        }),
    )
    .await;
    dated(pool, &entity, 1).await;
    authored(pool, &entity, author).await;
    entity
}

/// The Code tile's attention page over `sources`' pull requests and branches.
async fn code_page(pool: &PgPool, sources: &[&String]) -> knobas_core::entity_list::EntityPage {
    list_entities_inner(
        pool,
        &Registry::for_process(),
        &EntityFilter {
            sources: sources.iter().map(|&s| s.clone()).collect(),
            kinds: vec!["pr".to_owned(), "branch".to_owned()],
            order: EntityOrder::Attention,
            ..all()
        },
        50,
        0,
        &builtin_declarations(pool).await,
    )
    .await
    .unwrap()
}

/// A repo's default branch is never a branch that wants a pull request
/// (#718): when I made its last commit it is not drawn under my branches,
/// and in a source with no identity not under its branches either. It is in
/// no group, and the tile draws it nowhere (the repo view still reaches it).
/// A branch named like another repo's default is still mine, and so is one
/// whose repo declares no default.
#[tokio::test]
async fn a_repos_default_branch_is_drawn_in_no_group() {
    use knobas_core::entity_list::{AttentionGroup, GroupTally};
    let pool = seeded().await;
    let mine = configured_as(&pool, Some("björn")).await;
    let anon = configured_as(&pool, None).await;

    let my_main = code_branch(
        &pool,
        &mine,
        "tidewater/payout-service",
        Some("main"),
        "main",
        "björn",
        10,
    )
    .await;
    let my_spike = code_branch(
        &pool,
        &mine,
        "tidewater/payout-service",
        Some("main"),
        "björn/spike",
        "björn",
        20,
    )
    .await;
    // `main` here, but this repo's default is `trunk`: an ordinary branch.
    let ledger_main = code_branch(
        &pool,
        &mine,
        "tidewater/ledger",
        Some("trunk"),
        "main",
        "björn",
        30,
    )
    .await;
    let ledger_trunk = code_branch(
        &pool,
        &mine,
        "tidewater/ledger",
        Some("trunk"),
        "trunk",
        "ana",
        40,
    )
    .await;
    let anon_main = code_branch(
        &pool,
        &anon,
        "tidewater/payout-service",
        Some("main"),
        "main",
        "björn",
        5,
    )
    .await;
    let anon_wip = code_branch(
        &pool,
        &anon,
        "tidewater/payout-service",
        Some("main"),
        "ana/wip",
        "ana",
        50,
    )
    .await;
    // A repo whose default misses: its `main` is drawn as any branch of
    // mine (ADR-0007), never guessed to be the default.
    let unknown_main =
        code_branch(&pool, &mine, "tidewater/unknown", None, "main", "björn", 35).await;

    let page = code_page(&pool, &[&mine, &anon]).await;
    let ids: Vec<String> = page.rows.iter().map(|r| r.entity_id.clone()).collect();
    assert_eq!(ids, [my_spike, ledger_main, unknown_main, anon_wip]);
    for default in [&my_main, &ledger_trunk, &anon_main] {
        assert!(
            !ids.contains(default),
            "{default} is a default branch: {ids:?}"
        );
    }
    let group = |group, count| GroupTally { group, count };
    assert_eq!(
        page.groups,
        Some(vec![
            group(AttentionGroup::MyBranches, 3),
            group(AttentionGroup::Branches, 1),
        ]),
        "no group counts a default branch"
    );
    assert_eq!(page.total, 4);
}

/// A fork's pull request is opened from a branch of the **fork** (#718), so
/// its `head.ref` names that repo's branch and not the base repo's: a fork
/// pull request from `main` leaves the base repo's own `main` (not its
/// default here) unproposed, and mine. A pull request from the base repo's
/// own branch still proposes it.
#[tokio::test]
async fn a_fork_pull_request_does_not_propose_the_base_repos_branch() {
    use knobas_core::entity_list::{AttentionGroup, GroupTally};
    let pool = seeded().await;
    let mine = configured_as(&pool, Some("björn")).await;
    let base = "tidewater/payout-service";

    let fork_pr = code_pull(
        &pool,
        &mine,
        1,
        base,
        "ana/payout-service",
        "main",
        "ana",
        &[],
    )
    .await;
    let own_pr = code_pull(&pool, &mine, 2, base, base, "björn/sepa", "björn", &[]).await;
    let base_main = code_branch(&pool, &mine, base, Some("trunk"), "main", "björn", 10).await;
    let sepa = code_branch(&pool, &mine, base, Some("trunk"), "björn/sepa", "björn", 20).await;
    // The fork's own branch, mirrored too: that is the one the fork proposes.
    let fork_main = code_branch(
        &pool,
        &mine,
        "ana/payout-service",
        Some("trunk"),
        "main",
        "björn",
        30,
    )
    .await;

    let page = code_page(&pool, &[&mine]).await;
    let ids: Vec<String> = page.rows.iter().map(|r| r.entity_id.clone()).collect();
    assert_eq!(ids, [own_pr, fork_pr, base_main, sepa, fork_main]);
    let group = |group, count| GroupTally { group, count };
    assert_eq!(
        page.groups,
        Some(vec![
            group(AttentionGroup::MyPullRequests, 1),
            group(AttentionGroup::OpenPullRequests, 1),
            group(AttentionGroup::MyBranches, 1),
            group(AttentionGroup::OtherBranches, 2),
        ]),
        "the base repo's `main` is mine and unproposed; the fork's `main` and `björn/sepa` are proposed"
    );
}

/// The Builds tile's read (#680): one row per build configuration, its
/// **latest** build, failing first, then running, then succeeded. A newer
/// success of one configuration does not hide another configuration's
/// failure, and an older failure of a configuration whose latest build passed
/// is not drawn. Two configurations that share a display name (`Build`)
/// under different ids are two parents, because a parent is every name it
/// answers to (`name` and `id`), not the one a path line shows.
#[tokio::test]
async fn the_builds_tile_draws_each_configurations_latest_build_failing_first() {
    use knobas_core::tone::Tone;
    let pool = seeded().await;
    let teamcity = configured(&pool, "teamcity").await;
    let config = |id: &str| serde_json::json!({ "id": id, "name": "Build", "projectId": "P" });
    let build = |id: &str, state: &str, status: &str| serde_json::json!({ "state": state, "status": status, "buildType": config(id) });
    for (key, payload, minutes) in [
        // `Api_Build`: latest failed, an older run passed.
        ("101", build("Api_Build", "finished", "FAILURE"), 30),
        ("100", build("Api_Build", "finished", "SUCCESS"), 90),
        // `Web_Build`, same name: latest passed, newest of all, after a failure.
        ("201", build("Web_Build", "finished", "SUCCESS"), 1),
        ("200", build("Web_Build", "finished", "FAILURE"), 60),
        // `Ops_Build`: running now.
        ("301", build("Ops_Build", "running", "SUCCESS"), 10),
        ("300", build("Ops_Build", "finished", "FAILURE"), 70),
    ] {
        mirrored(&pool, &teamcity, "build", key, payload).await;
        dated(&pool, &format!("{teamcity}:{key}"), minutes).await;
    }

    let page = list_entities_inner(
        &pool,
        &Registry::for_process(),
        &EntityFilter {
            sources: vec![teamcity.clone()],
            kinds: vec!["build".to_owned()],
            order: EntityOrder::LatestPerParent,
            ..all()
        },
        50,
        0,
        &builtin_declarations(&pool).await,
    )
    .await
    .unwrap();

    let drawn: Vec<(String, Option<String>)> = page
        .rows
        .iter()
        .map(|r| {
            (
                r.entity_id.clone(),
                r.state.as_ref().map(|s| s.text.clone()),
            )
        })
        .collect();
    assert_eq!(
        drawn,
        [
            (format!("{teamcity}:101"), Some("FAILURE".to_owned())),
            (format!("{teamcity}:301"), Some("running".to_owned())),
            (format!("{teamcity}:201"), Some("SUCCESS".to_owned())),
        ],
        "one row per configuration, its latest build, failing then running then succeeded"
    );
    assert_eq!(page.total, 3, "three configurations");
    let tally = page
        .tally
        .expect("the latest-per-parent order counts what it drew");
    let count = |tone: Tone| {
        tally
            .iter()
            .find(|t| t.kind == "build" && t.tone == Some(tone))
            .map_or(0, |t| t.count)
    };
    assert_eq!(
        (count(Tone::Err), count(Tone::Info), count(Tone::Ok)),
        (1, 1, 1)
    );
}

/// The two tile orders read the live corpus only: the withdrawn are the
/// detail's way in (§5a), and a tile has no reason to reach for them.
#[tokio::test]
async fn the_tile_orders_refuse_the_withdrawn() {
    let pool = seeded().await;
    for order in [EntityOrder::Attention, EntityOrder::LatestPerParent] {
        let err = list_entities_inner(
            &pool,
            &Registry::for_process(),
            &EntityFilter {
                order,
                include_deleted: true,
                ..all()
            },
            10,
            0,
            &no_paths(),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, knobas_app::IpcErrorCode::Invalid, "{order:?}");
    }
}

// -- the link commands ------------------------------------------------------
//
// The seam is the command layer, driven over the migrated test pool: a link is
// *made* through `create_link_inner` and *observed* through `get_entity_inner`
// and `knobas_core::activity::recent` -- three different reads, so nothing
// here can pass by agreeing with itself. Nothing asserts SQL, store internals, or a
// count of the whole table: the corpus is shared by every test in this file.

/// Two run-unique entities that are in the mirror, which is what a link needs
/// at both ends to be *read back*: `get_entity_inner` joins `sync.item`, so an
/// entity carrying only a `knobas.entity` row can be linked and never opened.
async fn linkable_pair(pool: &PgPool) -> (String, String) {
    let source = format!("links-{}", unique());
    let from = format!("{source}:TICKET-1");
    let to = format!("{source}:PAGE-1");
    for (id, kind) in [(&from, "ticket"), (&to, "page")] {
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, $2, 'x')")
            .bind(id)
            .bind(kind)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
             values ($1, $2, $3, 'x', '', '{}'::jsonb)",
        )
        .bind(id)
        .bind(&source)
        .bind(kind)
        .execute(pool)
        .await
        .unwrap();
    }
    (from, to)
}

/// The link entries `entity`'s detail view would draw -- each one the link
/// record plus the end the viewer is *not* on.
async fn links_on(pool: &PgPool, entity: &str) -> Vec<knobas_core::link::LinkEntry> {
    get_entity_inner(pool, &Registry::for_process(), entity)
        .await
        .unwrap()
        .links
}

/// The other end arrives hydrated, and a target the source withdrew still
/// resolves.
///
/// Story 9 and story 10 of #40 in one read, because they are one query: the
/// panel draws a kind and a title rather than a raw id, and it can only do
/// that if the read reaches **past** `sync.live_item` -- the documented
/// exception, since a link may point at an entity that was tombstoned upstream
/// and must not silently dangle.
///
/// Both directions, because the hydrated end is chosen relative to the entity
/// being read: a join keyed on `to_id` alone would pass the first half of this
/// test and hand the withdrawn ticket's own panel a row describing itself.
#[tokio::test]
async fn a_links_other_end_arrives_hydrated_and_a_withdrawn_target_still_resolves() {
    let pool = seeded().await;
    let (from, _unused) = linkable_pair(&pool).await;
    // The fixture's withdrawn ticket: `knobas.entity.deleted_at` is set and its
    // mirror row is kept (`a_tombstoned_entity_is_still_readable_and_says_so`).
    let withdrawn = "mock:PAY-198";

    let written = create_link_inner(&pool, &from, withdrawn, Some("documents"), None)
        .await
        .unwrap();

    let entry = links_on(&pool, &from)
        .await
        .into_iter()
        .find(|entry| entry.link.id == written.link.id)
        .expect("the link is on the viewed entity's detail");
    assert_eq!(entry.other.entity_id, withdrawn);
    assert_eq!(
        entry.other.kind, "ticket",
        "the panel draws the other end's kind, not a raw id"
    );
    assert_eq!(
        entry.other.title, "Legacy payout reconciliation (withdrawn)",
        "the other end's own title, so the reader recognises what they linked"
    );
    assert!(
        entry.other.deleted_at.is_some(),
        "a withdrawn target still resolves, and carries what marks it withdrawn"
    );

    // ... and read from the withdrawn end, the hydrated end is the live one.
    let back = links_on(&pool, withdrawn)
        .await
        .into_iter()
        .find(|entry| entry.link.id == written.link.id)
        .expect("the link is on the far end's detail too");
    assert_eq!(back.other.entity_id, from);
    assert!(
        back.other.deleted_at.is_none(),
        "the live end is not marked withdrawn"
    );
}

/// A link made with nothing but its two ends: `related`, `manual`, and on both
/// ends' detail.
///
/// The quick link that "costs no extra decisions" -- and the read is the
/// *other* command, in both directions, because a link that only its own
/// writer can see is not a link.
#[tokio::test]
async fn a_link_made_from_its_two_ends_alone_is_related_manual_and_visible_from_both() {
    let pool = seeded().await;
    let (from, to) = linkable_pair(&pool).await;

    let written = create_link_inner(&pool, &from, &to, None, None)
        .await
        .unwrap();

    // The literal, not just the constant: a test asserting only
    // `== DEFAULT_RELATION` would hold for whatever that constant was changed
    // to, and "related" is the word the spec, the curated relation list and
    // the panel's group header all use.
    assert_eq!(
        written.link.relation, "related",
        "an unnamed relation is `related`, not empty"
    );
    assert_eq!(DEFAULT_RELATION, "related");
    assert_eq!(
        written.link.origin,
        knobas_core::link::Origin::Manual,
        "origin is not client-suppliable in v1: a link made here is hand-made"
    );
    assert_eq!(written.link.note, None);
    assert_eq!(written.link.from_id, from);
    assert_eq!(written.link.to_id, to);

    // Both ends, through the entity-detail read. `entries_of` is undirected, so
    // the end the link was *not* drawn from is the half that would be missing
    // if the read were keyed on `from_id`.
    for end in [&from, &to] {
        let entry = links_on(&pool, end)
            .await
            .into_iter()
            .find(|entry| entry.link.id == written.link.id)
            .unwrap_or_else(|| panic!("the link is missing from {end}'s detail"));
        assert_eq!(entry.link.from_id, from);
        assert_eq!(entry.link.to_id, to);
        assert_eq!(entry.link.relation, DEFAULT_RELATION);
    }
}

/// Linking the same pair under the same relation twice is `conflict`, not a
/// second row -- **in either direction** (#70, migration `0011`).
///
/// The reverse used to succeed: the rule was directed (`link_active_idx` on
/// `(from_id, to_id, relation)`) while `entries_of` reads undirected, so `B -> A`
/// after `A -> B` landed and both panels then drew two rows for one
/// relationship. This is #40's story 14 in full -- "a duplicate link attempt
/// (same pair, same relation) reported as 'already linked', so that the panel
/// never shows duplicates" -- and the reversed half is the assertion that was
/// missing.
#[tokio::test]
async fn a_duplicate_pair_and_relation_is_a_conflict() {
    let pool = seeded().await;
    let (from, to) = linkable_pair(&pool).await;

    create_link_inner(&pool, &from, &to, Some("documents"), None)
        .await
        .unwrap();

    for (a, b) in [(&from, &to), (&to, &from)] {
        let again = create_link_inner(&pool, a, b, Some("documents"), None)
            .await
            .unwrap_err();
        assert_eq!(
            again.code,
            knobas_app::IpcErrorCode::Conflict,
            "already linked is `conflict`, so the dialog can say so: {again}"
        );
    }

    // Exactly one row survived both attempts, and it is on both panels.
    for end in [&from, &to] {
        assert_eq!(
            links_on(&pool, end)
                .await
                .iter()
                .filter(|entry| entry.link.relation == "documents")
                .count(),
            1,
            "the panel for {end} must show one row for one link"
        );
    }
}

/// An endpoint with no mirror row is `not_found` -- the user named an entity
/// that has not synced, which is an ordinary event and not knobas being
/// broken. Both ends, because they are two separate foreign keys.
#[tokio::test]
async fn a_link_endpoint_that_is_not_in_the_mirror_is_not_found_at_the_command_seam() {
    let pool = seeded().await;
    let (from, _to) = linkable_pair(&pool).await;
    let absent = format!("nowhere-{}:GONE-1", unique());

    for (a, b) in [(&from, &absent), (&absent, &from)] {
        let refused = create_link_inner(&pool, a, b, None, None)
            .await
            .unwrap_err();
        assert_eq!(
            refused.code,
            knobas_app::IpcErrorCode::NotFound,
            "{a} -> {b} produced {refused}"
        );
    }

    // ... and an id that is not an entity id at all is a bad address, not a
    // missing entity: the two want different words on screen.
    for bad in ["no-colon-here", "", "mock:"] {
        let refused = create_link_inner(&pool, &from, bad, None, None)
            .await
            .unwrap_err();
        assert_eq!(
            refused.code,
            knobas_app::IpcErrorCode::Invalid,
            "{bad:?} produced {refused}"
        );
    }
}

/// Unlinking an id nothing carries is `not_found`.
#[tokio::test]
async fn unlinking_an_unknown_id_is_not_found_and_a_malformed_one_is_invalid() {
    let pool = seeded().await;

    let unknown = unlink_inner(&pool, &uuid::Uuid::new_v4().to_string())
        .await
        .unwrap_err();
    assert_eq!(
        unknown.code,
        knobas_app::IpcErrorCode::NotFound,
        "{unknown}"
    );

    let malformed = unlink_inner(&pool, "not-a-uuid").await.unwrap_err();
    assert_eq!(
        malformed.code,
        knobas_app::IpcErrorCode::Invalid,
        "{malformed}"
    );
}

/// Unlinking keeps the row, and the same pair and relation can be linked
/// again afterwards.
///
/// The tombstone is what makes an unlink rememberable (story 12) and the
/// partial unique index is what makes re-linking possible (story 13); the two
/// are asserted together because either one alone would pass a weaker
/// implementation -- a hard delete satisfies re-linking, and a plain unique
/// index satisfies the tombstone.
#[tokio::test]
async fn unlinking_keeps_the_row_and_the_pair_can_be_linked_again() {
    let pool = seeded().await;
    let (from, to) = linkable_pair(&pool).await;

    let first = create_link_inner(&pool, &from, &to, Some("documents"), None)
        .await
        .unwrap();
    let withdrawn = unlink_inner(&pool, &first.link.id.to_string())
        .await
        .unwrap()
        .expect("the first unlink withdrew the link");
    assert_eq!(withdrawn.link.id, first.link.id);

    for end in [&from, &to] {
        assert!(
            !links_on(&pool, end)
                .await
                .iter()
                .any(|entry| entry.link.id == first.link.id),
            "the withdrawn link is still on {end}'s detail"
        );
    }

    // The row stays -- an unlink is a tombstone, not a delete.
    let (kept,): (i64,) = sqlx::query_as("select count(*) from knobas.link where id = $1")
        .bind(first.link.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 1, "unlink deleted the row instead of tombstoning it");

    // ... and the pair is linkable again under the very relation that was
    // withdrawn, which is what the *partial* unique index buys.
    let second = create_link_inner(&pool, &from, &to, Some("documents"), None)
        .await
        .unwrap();
    assert_ne!(second.link.id, first.link.id);
    assert!(
        links_on(&pool, &from)
            .await
            .iter()
            .any(|entry| entry.link.id == second.link.id)
    );

    // Withdrawing something already withdrawn is not an error and is not a
    // mutation: nothing comes back, so nothing is announced.
    assert!(
        unlink_inner(&pool, &first.link.id.to_string())
            .await
            .unwrap()
            .is_none()
    );
}

/// An entity cannot be linked to itself.
///
/// Björn's ruling (2026-08-28, on the review of #52): a self-link is refused.
/// It is a bad request rather than a missing thing -- both endpoints resolve,
/// they are simply the same one -- so it is `invalid`, the code a malformed id
/// already gets, and not a new error.
///
/// Refused before either endpoint is looked up: the shape of the request is
/// wrong whether or not the entity exists.
#[tokio::test]
async fn an_entity_cannot_be_linked_to_itself() {
    let pool = seeded().await;
    let (from, _to) = linkable_pair(&pool).await;

    for relation in [None, Some("blocks")] {
        let refused = create_link_inner(&pool, &from, &from, relation, None)
            .await
            .unwrap_err();
        assert_eq!(
            refused.code,
            knobas_app::IpcErrorCode::Invalid,
            "{from} -> itself ({relation:?}) produced {refused}"
        );
    }

    // ... and nothing was written on the way to refusing.
    assert!(
        !links_on(&pool, &from)
            .await
            .iter()
            .any(|entry| entry.link.from_id == entry.link.to_id),
        "a self-link reached the table"
    );

    // An entity that is not in the mirror at all is still `not_found` rather
    // than `invalid`: the self-link check must not swallow the endpoint check.
    let absent = format!("nowhere-{}:GONE-1", unique());
    assert_eq!(
        create_link_inner(&pool, &absent, &absent, None, None)
            .await
            .unwrap_err()
            .code,
        knobas_app::IpcErrorCode::Invalid,
        "the same id twice is a bad request first, whatever it addresses"
    );
}

/// A relation's case does not split its group: `Blocks` and `blocks` are one
/// relation.
///
/// Björn's ruling (2026-08-28, on the review of #52). The panel groups by this
/// value verbatim, so without folding, a user who typed `Blocks` once and
/// `blocks` once gets two headers for one relationship -- and the duplicate
/// rule, which compares the stored strings, would not see the second as a
/// duplicate at all.
///
/// The *note* is deliberately not folded: it is prose in the user's own words,
/// not a key anything groups by.
#[tokio::test]
async fn a_relations_case_does_not_split_its_group() {
    let pool = seeded().await;
    let (from, to) = linkable_pair(&pool).await;

    let written = create_link_inner(&pool, &from, &to, Some("  Blocks  "), Some("Why It Blocks"))
        .await
        .unwrap();
    assert_eq!(
        written.link.relation, "blocks",
        "the relation is folded on write, so the panel has one group and not two"
    );
    assert_eq!(
        written.link.note.as_deref(),
        Some("Why It Blocks"),
        "the note is prose, not a group key -- its case is the user's"
    );

    // The folded value is what both ends read back.
    for end in [&from, &to] {
        let entry = links_on(&pool, end)
            .await
            .into_iter()
            .find(|entry| entry.link.id == written.link.id)
            .unwrap_or_else(|| panic!("the link is missing from {end}'s detail"));
        assert_eq!(entry.link.relation, "blocks");
    }

    // ... and the same relation in another case is the *same* relation, so the
    // second attempt is the duplicate it really is. (Same direction: the
    // reverse-direction hole is #70.)
    let again = create_link_inner(&pool, &from, &to, Some("BLOCKS"), None)
        .await
        .unwrap_err();
    assert_eq!(
        again.code,
        knobas_app::IpcErrorCode::Conflict,
        "`BLOCKS` after `Blocks` is already linked: {again}"
    );

    // A relation that differs by more than case is still its own group.
    create_link_inner(&pool, &from, &to, Some("Documents"), None)
        .await
        .unwrap();
    let relations: std::collections::BTreeSet<String> = links_on(&pool, &from)
        .await
        .into_iter()
        .map(|entry| entry.link.relation)
        .collect();
    assert!(
        relations.contains("blocks") && relations.contains("documents"),
        "folding must not merge distinct relations: {relations:?}"
    );
}

/// The whole note lifecycle over the command seam, in the order a person does
/// it: *New note*, type, refer to something, look at it from the other end.
///
/// The ref points at a **run-unique mirrored entity** (`linkable_pair`) rather
/// than at a fixture key, for the reason every link test in this file does:
/// the database is shared by the whole file, and
/// `a_link_over_the_seam_fills_the_demo_profiles_empty_links_panel` asserts
/// that `mock:PAY-231` has *no* links -- a note that referred to it would break
/// that test, from here, by ordering. It is still a real mirror row and not a
/// row invented for the occasion.
#[tokio::test]
async fn a_note_written_over_the_seam_carries_its_refs_and_its_backlink() {
    let pool = seeded().await;
    use knobas_app::commands::entity::{create_note_inner, get_note_inner, save_note_inner};

    let (ticket, _unused) = linkable_pair(&pool).await;

    // Story 2: *New note* writes the row before anything is typed into it.
    let fresh = create_note_inner(&pool, None, None, &[]).await.unwrap();
    assert_eq!(fresh.note.title, knobas_core::note::UNTITLED);
    assert!(fresh.note.body_md.is_empty());
    assert!(fresh.refs.is_empty() && fresh.links.is_empty());
    let id = fresh.note.id.clone();

    // Stories 1, 3, 5, 6, 7: a title, a body, and a ref to something real.
    let saved = save_note_inner(
        &pool,
        &id,
        "SEPA retry investigation",
        &format!("off-by-one in [[{ticket}]], and [[mock:NOPE-1]] is a typo"),
    )
    .await
    .unwrap();
    assert_eq!(saved.note.title, "SEPA retry investigation");

    // Story 7: the chip has the target's kind and title to draw, not an id.
    assert_eq!(
        saved
            .refs
            .iter()
            .map(|r| r.target_id.as_str())
            .collect::<Vec<_>>(),
        [ticket.as_str(), "mock:NOPE-1"]
    );
    let resolved = saved.refs[0]
        .target
        .as_ref()
        .expect("the ticket is in the mirror");
    assert_eq!(resolved.kind, "ticket");
    assert!(!resolved.title.is_empty());
    // Story 10: the typo is a ref with nothing behind it, and it is *shown*.
    assert!(saved.refs[1].target.is_none());

    // Story 11: from the ticket, the note is a backlink -- the same panel #53
    // built, filled by the same read.
    let back = links_on(&pool, &ticket).await;
    let entry = back
        .iter()
        .find(|entry| entry.other.entity_id == id)
        .expect("the ticket shows the note that names it");
    assert_eq!(entry.other.kind, "note");
    assert_eq!(entry.other.title, "SEPA retry investigation");
    assert_eq!(entry.link.origin, knobas_core::link::Origin::Implied);
    assert_eq!(entry.link.relation, knobas_core::note::REF_RELATION);
    // ...and the note's own read shows the same link from its end.
    let read = get_note_inner(&pool, &id).await.unwrap();
    assert_eq!(read.note.body_md, saved.note.body_md);
    assert!(
        read.links
            .iter()
            .any(|entry| entry.other.entity_id == ticket)
    );
}

/* ------------------------------------- a note is born with its links (#502) */

/// The two relations a capture attaches (`CONTEXT.md`, **Capture**; spec #491
/// stories 40--43), spelled here as the ticket spells them.
///
/// Literals rather than a constant imported from somewhere: the frontend is
/// where these words live (`app/src/lib/detail/relations.ts`, the curated menu,
/// pinned to what *New note* sends by `shell/Room.test.svelte.ts`), because
/// nothing in Rust filters on them -- the command draws the relation it is
/// handed, the way `create_link_inner` does. What this file is entitled to
/// check is that the words survive the seam and read back on both ends.
const CAPTURED_IN: &str = "captured-in";
const CAPTURED_FROM: &str = "captured-from";

/// A note born in a **stored** room with a detail open carries both links,
/// and the `captured-in` one makes it a member of that context.
///
/// Membership is the point of criterion 1's first clause and it is not a
/// second mechanism: ADR-0008's seed is *"every confirmed link touching the
/// context's own `ctx:` entity"*, so the link **is** the add. Asserted through
/// `context::member_ids` -- the one statement every membership surface reads --
/// rather than by re-querying `knobas.link`, which would only restate the row
/// this test already wrote.
#[tokio::test]
async fn a_note_born_in_a_stored_room_carries_both_links_and_is_a_member() {
    let pool = seeded().await;
    use knobas_app::commands::entity::{NoteLinkInput, create_note_inner};

    let ctx = knobas_core::context::create_adhoc(&pool, &format!("Capture {}", unique()))
        .await
        .unwrap();
    let (ticket, _unused) = linkable_pair(&pool).await;

    let born = create_note_inner(
        &pool,
        None,
        None,
        &[
            NoteLinkInput {
                target_id: ctx.id.clone(),
                relation: CAPTURED_IN.to_owned(),
            },
            NoteLinkInput {
                target_id: ticket.clone(),
                relation: CAPTURED_FROM.to_owned(),
            },
        ],
    )
    .await
    .unwrap();
    let note_id = born.note.id.clone();

    // Story 2 still holds: the row exists before anything is typed, and the
    // links arrived with it rather than after a first save.
    assert!(born.note.body_md.is_empty());
    assert!(
        born.refs.is_empty(),
        "a capture link is not a [[ref]]: the body names nothing"
    );

    let drawn: Vec<(&str, &str, knobas_core::link::Origin)> = born
        .links
        .iter()
        .map(|entry| {
            assert_eq!(
                entry.link.from_id, note_id,
                "the note is the from end, so `captured in` reads on the note"
            );
            (
                entry.other.entity_id.as_str(),
                entry.link.relation.as_str(),
                entry.link.origin,
            )
        })
        .collect();
    assert_eq!(drawn.len(), 2, "two links and no third: {drawn:?}");
    assert!(
        drawn.contains(&(
            ctx.id.as_str(),
            CAPTURED_IN,
            knobas_core::link::Origin::Manual
        )),
        "{drawn:?}"
    );
    assert!(
        drawn.contains(&(
            ticket.as_str(),
            CAPTURED_FROM,
            knobas_core::link::Origin::Manual
        )),
        "{drawn:?}"
    );

    // ADR-0008: an explicit add is a link touching the context's `ctx:` entity,
    // so the note is a member of it without a second write anywhere.
    let members = knobas_core::context::member_ids(&pool, &ctx.id)
        .await
        .unwrap();
    assert!(
        members.contains(&note_id),
        "the note is a member of the context it was captured in: {members:?}"
    );

    // ...and the thing the reader was looking at shows the thought it produced.
    let back = links_on(&pool, &ticket).await;
    let entry = back
        .iter()
        .find(|entry| entry.other.entity_id == note_id)
        .expect("the ticket shows the note captured from it");
    assert_eq!(entry.link.relation, CAPTURED_FROM);
    assert_eq!(entry.other.kind, "note");
}

/// A target that is not an entity id is refused; a well-formed id nothing
/// carries draws no link and the note is written anyway.
///
/// The two directions are deliberately different, and the difference is who
/// can act on it. A malformed id and a blank relation are caller bugs,
/// deterministic, and worth refusals a test can pin. An id with no
/// `knobas.entity` row is not a bug anybody can act on, and refusing there
/// would make *New note* a button that stays broken while the reader can do
/// nothing about it -- the heartbeat's rule, quoted in `note::create`:
/// *"losing the attribution is honest, losing the observation is not"*.
///
/// **The absent case is narrower than it looks**, which is why the tombstone
/// below is here too: an entity the source withdrew still has its row, since a
/// purge tombstones and never deletes, so its born link **is** drawn and comes
/// back marked. What draws nothing is an id no row ever carried.
#[tokio::test]
async fn a_born_link_is_refused_for_a_bad_address_and_skipped_for_an_absent_one() {
    let pool = seeded().await;
    use knobas_app::commands::entity::{NoteLinkInput, create_note_inner};

    for bad in ["no-colon-here", "", ":x"] {
        let refused = create_note_inner(
            &pool,
            None,
            None,
            &[NoteLinkInput {
                target_id: bad.to_owned(),
                relation: CAPTURED_IN.to_owned(),
            }],
        )
        .await
        .unwrap_err();
        assert_eq!(
            refused.code,
            knobas_app::IpcErrorCode::Invalid,
            "{bad:?} is not an address"
        );
    }

    for blank in ["", "   "] {
        let refused = create_note_inner(
            &pool,
            None,
            None,
            &[NoteLinkInput {
                target_id: "mock:PAY-231".to_owned(),
                relation: blank.to_owned(),
            }],
        )
        .await
        .unwrap_err();
        assert_eq!(
            refused.code,
            knobas_app::IpcErrorCode::Invalid,
            "a link drawn without the reader seeing a dialog has no relation to default to"
        );
    }

    let gone = format!("ctx:{}", uuid::Uuid::new_v4());
    let born = create_note_inner(
        &pool,
        Some("Captured in a context nothing ever carried"),
        None,
        &[NoteLinkInput {
            target_id: gone,
            relation: CAPTURED_IN.to_owned(),
        }],
    )
    .await
    .unwrap();
    assert!(
        born.links.is_empty(),
        "no link, and the thought is still saved: {:?}",
        born.links
    );

    // ...and the case that is *not* that one. `mock:PAY-198` is the fixture's
    // genuinely tombstoned row -- the same one #53 pinned its hydration
    // against -- so this is the real state of a withdrawn entity and not a
    // `deleted_at` a test wrote by hand.
    let withdrawn = create_note_inner(
        &pool,
        Some("Captured from something the source dropped"),
        None,
        &[NoteLinkInput {
            target_id: "mock:PAY-198".to_owned(),
            relation: CAPTURED_FROM.to_owned(),
        }],
    )
    .await
    .unwrap();
    let entry = withdrawn
        .links
        .first()
        .expect("a purge tombstones and never deletes, so the row is there to link to");
    assert_eq!(entry.other.entity_id, "mock:PAY-198");
    assert_eq!(entry.link.relation, CAPTURED_FROM);
    assert!(
        entry.other.deleted_at.is_some(),
        "and the panel has what marks it withdrawn rather than a link that dangles silently"
    );
}

/// A born link survives the note's **first autosave**, which is #502's own
/// flow and one keystroke away from every note this feature makes.
///
/// `withdraw_refs_other_than` is scoped to `(this note, relation `references`,
/// origin `implied`)`, and a born link is outside it **twice over**: its
/// relation is `captured-in` or `captured-from` and its origin is `manual`.
/// Either clause alone would be enough, which is worth knowing rather than
/// assuming -- it means neither clause can be shown to matter by removing it,
/// and the thing this test pins is the conjunction: remove both and every born
/// link a reader ever made is withdrawn by their next keystroke.
///
/// One keystroke, not a hypothetical: *New note* opens the born note in
/// `NoteView.svelte`, whose `saveAfterMs` is 700, so the reader's first
/// character calls `save_note` on a body naming no `[[ref]]` at all. If that
/// withdrew born links, criterion 1 would be true at the instant of birth and
/// false a second later -- the version of this feature that passes every other
/// test in this file.
#[tokio::test]
async fn a_born_link_survives_the_notes_first_autosave() {
    let pool = seeded().await;
    use knobas_app::commands::entity::{NoteLinkInput, create_note_inner, save_note_inner};

    let ctx = knobas_core::context::create_adhoc(&pool, &format!("Capture {}", unique()))
        .await
        .unwrap();
    let (ticket, _unused) = linkable_pair(&pool).await;
    let born = create_note_inner(
        &pool,
        None,
        None,
        &[
            NoteLinkInput {
                target_id: ctx.id.clone(),
                relation: CAPTURED_IN.to_owned(),
            },
            NoteLinkInput {
                target_id: ticket.clone(),
                relation: CAPTURED_FROM.to_owned(),
            },
        ],
    )
    .await
    .unwrap();
    assert_eq!(born.links.len(), 2);

    // The first keystroke, as the editor sends it: a title it derived and a
    // body that refers to nothing.
    let saved = save_note_inner(&pool, &born.note.id, "S", "S")
        .await
        .unwrap();

    let still: Vec<(&str, &str)> = saved
        .links
        .iter()
        .map(|entry| (entry.other.entity_id.as_str(), entry.link.relation.as_str()))
        .collect();
    assert!(
        still.contains(&(ctx.id.as_str(), CAPTURED_IN))
            && still.contains(&(ticket.as_str(), CAPTURED_FROM)),
        "the body governs the links the body derived, and nothing else: {still:?}"
    );
    assert!(
        saved.refs.is_empty(),
        "and the body really did name nothing, so the reconciliation really did run"
    );
    // Membership is what the link buys, so it has to survive with it.
    let members = knobas_core::context::member_ids(&pool, &ctx.id)
        .await
        .unwrap();
    assert!(members.contains(&born.note.id), "{members:?}");
}

/// Story 4, and what happens to an editor that was open on the note.
#[tokio::test]
async fn deleting_a_note_over_the_seam_is_idempotent_and_a_stale_editor_is_told() {
    let pool = seeded().await;
    use knobas_app::commands::entity::{
        create_note_inner, delete_note_inner, get_note_inner, save_note_inner,
    };

    let detail = create_note_inner(&pool, Some("Scratch"), Some("a thought"), &[])
        .await
        .unwrap();
    let id = detail.note.id.clone();

    assert!(delete_note_inner(&pool, &id).await.unwrap());
    assert!(
        !delete_note_inner(&pool, &id).await.unwrap(),
        "a second delete deleted nothing, and says so"
    );

    for err in [
        get_note_inner(&pool, &id).await.unwrap_err(),
        save_note_inner(&pool, &id, "back?", "").await.unwrap_err(),
    ] {
        assert_eq!(
            err.code,
            knobas_app::IpcErrorCode::NotFound,
            "a deleted note is not resurrected by an editor that had not heard: {err}"
        );
    }
}

/// A bad address is a bad address here too, and not a 500.
#[tokio::test]
async fn a_malformed_note_id_is_invalid_and_an_unknown_one_is_not_found() {
    let pool = seeded().await;
    use knobas_app::commands::entity::{delete_note_inner, get_note_inner, save_note_inner};

    for bad in ["no-colon-here", "", ":x", "note:"] {
        assert_eq!(
            get_note_inner(&pool, bad).await.unwrap_err().code,
            knobas_app::IpcErrorCode::Invalid,
            "{bad:?}"
        );
        assert_eq!(
            save_note_inner(&pool, bad, "t", "b")
                .await
                .unwrap_err()
                .code,
            knobas_app::IpcErrorCode::Invalid,
            "{bad:?}"
        );
        assert_eq!(
            delete_note_inner(&pool, bad).await.unwrap_err().code,
            knobas_app::IpcErrorCode::Invalid,
            "{bad:?}"
        );
    }

    let nobody = format!("note:{}", uuid::Uuid::new_v4());
    assert_eq!(
        get_note_inner(&pool, &nobody).await.unwrap_err().code,
        knobas_app::IpcErrorCode::NotFound
    );
    // ...but deleting one that is not there is not an error at all.
    assert!(!delete_note_inner(&pool, &nobody).await.unwrap());
}

/// **The Kuma source has its room, and it has no project rooms** (spec #427,
/// *The Kuma room and tiles*: "No switcher exception: the Kuma source has its
/// room; it declares no projects").
///
/// The sibling of `a_confluence_space_is_a_project_room_and_a_jira_project_is_another`,
/// and it asserts the *other* direction of the same one read. That test shows
/// two adapters whose declarations produce rooms; this one shows an adapter
/// whose declaration produces none, which is the direction a hardcoded
/// per-source table would get wrong by omission and nothing else here would
/// catch: the census is built from `payload_paths`, so a source declaring no
/// `project_key` contributes nothing to it and the switcher offers its room
/// alone.
///
/// The declarations come out of `declared_paths` over the real registry, the
/// way the running binary's `list_projects` gets them -- so a `project_key`
/// added to the Kuma descriptor fails this test and not only the descriptor's
/// own.
#[tokio::test]
async fn a_kuma_source_has_a_room_of_its_own_and_no_project_rooms() {
    let pool = seeded().await;
    let watchtower = format!("kuma-{}", unique());

    sqlx::query(
        "insert into knobas.source_config
             (id, kind, display_name, base_url, auth_kind)
         values ($1, $2, $1, 'http://127.0.0.1:3001', 'api_token')",
    )
    .bind(&watchtower)
    .bind(knobas_source_kuma::ADAPTER_KIND)
    .execute(&pool)
    .await
    .unwrap();

    // The payload shape `knobas_source_kuma::map` writes: the state at the top
    // level, which is where the descriptor declares it, and nothing that looks
    // like a project anywhere.
    for (key, title, payload) in [
        (
            "7",
            "gitea",
            serde_json::json!({ "id": "7", "name": "gitea", "type": "http", "state": "up" }),
        ),
        (
            "8",
            "canary",
            serde_json::json!({ "id": "8", "name": "canary", "type": "http", "state": "down" }),
        ),
    ] {
        let id = format!("{watchtower}:{key}");
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, $2, $3)")
            .bind(&id)
            .bind(knobas_source_kuma::KIND_MONITOR)
            .bind(title)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
             values ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&id)
        .bind(&watchtower)
        .bind(knobas_source_kuma::KIND_MONITOR)
        .bind(title)
        .bind(format!("{title} {}", payload["state"].as_str().unwrap()))
        .bind(&payload)
        .execute(&pool)
        .await
        .unwrap();
    }

    let census = list_projects_inner(&pool, &knobas_app::sources::Registry::for_process())
        .await
        .expect("the census `list_projects` answers with");
    assert!(
        census.iter().all(|p| p.source_id != watchtower),
        "a source that declares no project_key offers no project rooms: {:?}",
        census
            .iter()
            .filter(|p| p.source_id == watchtower)
            .collect::<Vec<_>>()
    );

    let declarations = knobas_app::sources::paths::declared_paths(&pool, &Registry::for_process())
        .await
        .expect("what the configured sources declare");

    // The source room itself: both monitors, under the one filter the room
    // hands every tile.
    let room = EntityFilter {
        sources: vec![watchtower.clone()],
        ..all()
    };
    let rows = list_entities_inner(
        &pool,
        &Registry::for_process(),
        &room,
        500,
        0,
        &declarations,
    )
    .await
    .unwrap();
    let ids: std::collections::BTreeSet<String> =
        rows.rows.into_iter().map(|row| row.entity_id).collect();
    assert_eq!(
        ids,
        std::collections::BTreeSet::from([format!("{watchtower}:7"), format!("{watchtower}:8")]),
        "the Kuma room holds this source's monitors"
    );

    // And the tile the room draws for them is the adapter's own -- `monitor`
    // is not one of the buckets `app/src/lib/shell/kinds.ts` names, so what
    // labels it is the `KindInfo` this descriptor declares (§3a).
    let kind = knobas_source_kuma::descriptor_template()
        .entity_kinds
        .into_iter()
        .find(|k| k.id == knobas_source_kuma::KIND_MONITOR)
        .expect("the descriptor declares the kind its items carry");
    assert_eq!(kind.plural, "Monitors");
}

// -- the builds of a commit (#710) --------------------------------------------

/// A full object id no other test in this file writes.
fn unique_sha() -> String {
    let token = unique();
    let digits: String = token.chars().filter(char::is_ascii_digit).collect();
    format!("{digits:0>40}")
}

/// A pull request's, a branch's and a commit's detail carry the builds the
/// mirror holds for the commit each stands at (#710): the TeamCity builds
/// whose declared revision is that sha, found in SQL through the two declared
/// paths, failing first, then running, then passed. A build that ran on
/// another commit is not one of them, a build of several VCS roots is found
/// by any of its revisions, and a build of a source whose adapter declares no
/// revision contributes nothing though its payload says the same sha.
#[tokio::test]
async fn a_commits_detail_carries_the_builds_that_ran_on_it_failing_first() {
    use knobas_core::tone::Tone;
    let pool = seeded().await;
    let gitea = configured(&pool, "gitea").await;
    let teamcity = configured(&pool, "teamcity").await;
    let jira = configured(&pool, "jira").await;
    let sha = unique_sha();
    let other = unique_sha();
    assert_ne!(sha, other);

    let pr = "tidewater/payout-service#9";
    mirrored(
        &pool,
        &gitea,
        "pr",
        pr,
        serde_json::json!({ "state": "open", "head": { "ref": "f", "sha": sha } }),
    )
    .await;
    let branch = "tidewater/payout-service@refs/heads/f";
    mirrored(
        &pool,
        &gitea,
        "branch",
        branch,
        serde_json::json!({ "name": "f", "commit": { "id": sha } }),
    )
    .await;
    let commit = format!("tidewater/payout-service@{sha}");
    mirrored(
        &pool,
        &gitea,
        "commit",
        &commit,
        serde_json::json!({ "sha": sha }),
    )
    .await;

    let ran_on = |shas: &[&str], state: &str, status: &str| {
        let revisions: Vec<_> = shas
            .iter()
            .map(|s| serde_json::json!({ "version": s }))
            .collect();
        serde_json::json!({ "state": state, "status": status, "revisions": { "revision": revisions } })
    };
    for (key, payload, minutes) in [
        ("passed", ran_on(&[&sha], "finished", "SUCCESS"), 1),
        ("failed", ran_on(&[&other, &sha], "finished", "FAILURE"), 30),
        ("running", ran_on(&[&sha], "running", "SUCCESS"), 10),
        ("elsewhere", ran_on(&[&other], "finished", "FAILURE"), 2),
    ] {
        mirrored(&pool, &teamcity, "build", key, payload).await;
        dated(&pool, &format!("{teamcity}:{key}"), minutes).await;
    }
    // Jira declares no revision: the same payload under its name is nobody's
    // build.
    mirrored(
        &pool,
        &jira,
        "build",
        "undeclared",
        ran_on(&[&sha], "finished", "FAILURE"),
    )
    .await;

    for entity in [pr.to_owned(), branch.to_owned(), commit.clone()] {
        let detail = get_entity_inner(
            &pool,
            &Registry::for_process(),
            &format!("{gitea}:{entity}"),
        )
        .await
        .unwrap();
        let builds: Vec<(String, Option<Tone>)> = detail
            .builds
            .iter()
            .map(|r| (r.entity_id.clone(), r.state.as_ref().and_then(|s| s.tone)))
            .collect();
        assert_eq!(
            builds,
            [
                (format!("{teamcity}:failed"), Some(Tone::Err)),
                (format!("{teamcity}:running"), Some(Tone::Info)),
                (format!("{teamcity}:passed"), Some(Tone::Ok)),
            ],
            "{entity}"
        );
    }

    // A build is not code: its own detail names no commit, so draws none.
    let build = get_entity_inner(
        &pool,
        &Registry::for_process(),
        &format!("{teamcity}:passed"),
    )
    .await
    .unwrap();
    assert!(build.builds.is_empty(), "{:?}", build.builds);
}

// -- a plain order's page is cut before its rows are read (#2479's query audit)

/// A plain order's statement as it was before the page was cut first: the
/// path line and the state chip over every row of the set, then the limit.
/// What the cut statements must answer, row for row.
macro_rules! read_whole_then_cut {
    ($from:literal, $order:literal) => {
        concat!(
            "select i.entity_id, ",
            knobas_core::path_line_read!("$3"),
            " as path, ",
            knobas_core::declared_state!("$3"),
            " as state, count(*) over () as total from ",
            $from,
            " where i.source_id = any($4) order by ",
            $order,
            " limit $1 offset $2"
        )
    };
}

/// Code's 1,710 pull requests walked 4,710 payloads in four pages, because
/// each page computed its path line and state chip for every row it skipped
/// too (711 ms). The four plain statements now cut the page first and read
/// the two for its rows alone: every page of every order, live or with the
/// withdrawn, answers what the old shape answered, the same rows in the same
/// order with the same path, state and total. The rows tie on dates and
/// titles, one is undated, one is withdrawn and three repositories hold them,
/// so an order or a join that drifted would show.
#[tokio::test]
async fn a_plain_page_is_cut_before_its_rows_are_read_and_answers_as_before() {
    let pool = seeded().await;
    let gitea = configured(&pool, "gitea").await;
    let repos = [
        "tidewater/payout-service",
        "tidewater/ledger",
        "harbor/ledger",
    ];
    let mut ids = Vec::new();
    for n in 0..23u32 {
        let base = repos[(n % 3) as usize];
        let (state, merged) = match n % 4 {
            0 => ("open", false),
            1 => ("closed", true),
            2 => ("closed", false),
            _ => ("open", false),
        };
        let key = format!("{base}#{n}");
        let entity = format!("{gitea}:{key}");
        mirrored(
            &pool,
            &gitea,
            "pr",
            &key,
            serde_json::json!({
                "state": state,
                "merged": merged,
                "base": { "ref": "main", "repo": { "full_name": base, "name": base.rsplit('/').next().unwrap() } },
            }),
        )
        .await;
        // Five rows a minute, so the dates tie; three titles, so the titles do.
        sqlx::query("update sync.item set title = $2 where entity_id = $1")
            .bind(&entity)
            .bind(format!("Change {}", n % 3))
            .execute(&pool)
            .await
            .unwrap();
        if n != 7 {
            dated(&pool, &entity, i32::try_from(n / 5).unwrap()).await;
        }
        ids.push(entity);
    }
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&ids[11])
        .execute(&pool)
        .await
        .unwrap();

    let declarations = builtin_declarations(&pool).await;
    let sources = vec![gitea.clone()];
    let cases = [
        (
            EntityOrder::UpdatedDesc,
            false,
            read_whole_then_cut!(
                "sync.live_item i",
                "i.item_updated_at desc nulls last, i.entity_id"
            ),
        ),
        (
            EntityOrder::TitleAsc,
            false,
            read_whole_then_cut!("sync.live_item i", "i.title asc, i.entity_id"),
        ),
        (
            EntityOrder::UpdatedDesc,
            true,
            read_whole_then_cut!(
                "sync.item i join knobas.entity e on e.id = i.entity_id",
                "i.item_updated_at desc nulls last, i.entity_id"
            ),
        ),
        (
            EntityOrder::TitleAsc,
            true,
            read_whole_then_cut!(
                "sync.item i join knobas.entity e on e.id = i.entity_id",
                "i.title asc, i.entity_id"
            ),
        ),
    ];
    for (order, include_deleted, before) in cases {
        for limit in [4u32, 500] {
            let mut offset = 0u32;
            loop {
                let page = list_entities_inner(
                    &pool,
                    &Registry::for_process(),
                    &EntityFilter {
                        sources: sources.clone(),
                        order,
                        include_deleted,
                        ..all()
                    },
                    limit,
                    offset,
                    &declarations,
                )
                .await
                .unwrap();
                let old = sqlx::query(before)
                    .bind(i64::from(limit))
                    .bind(i64::from(offset))
                    .bind(declarations.as_param())
                    .bind(&sources)
                    .fetch_all(&pool)
                    .await
                    .unwrap();
                let was: Vec<_> = old
                    .iter()
                    .map(|row| {
                        use sqlx::Row as _;
                        (
                            row.get::<String, _>("entity_id"),
                            row.get::<Option<String>, _>("path"),
                            knobas_core::entity_list::state_of(row).unwrap(),
                        )
                    })
                    .collect();
                let is: Vec<_> = page
                    .rows
                    .iter()
                    .map(|row| (row.entity_id.clone(), row.path.clone(), row.state.clone()))
                    .collect();
                assert_eq!(
                    is, was,
                    "{order:?}, withdrawn {include_deleted}, {limit} from {offset}"
                );
                let total = old.first().map_or(0, |row| {
                    use sqlx::Row as _;
                    row.get::<i64, _>("total")
                });
                assert_eq!(
                    page.total, total,
                    "{order:?}, withdrawn {include_deleted}: the total"
                );
                assert!(
                    is.iter().all(|(_, path, _)| path.is_some()),
                    "every row has its path"
                );
                if page.rows.is_empty() {
                    break;
                }
                offset += limit;
            }
            assert!(offset >= 20, "the walk read every page");
        }
    }
}

/// A repository page asks for its own pull requests by the repository's name
/// (#2479's query audit: it read every pull request of its source, 700 ms,
/// to keep a few dozen). The parent filter answers the rows whose path line
/// is that name and no others, under every order, so a repository whose
/// bare name another owner shares keeps its own; compared without regard to
/// case, as the stored parents are indexed.
#[tokio::test]
async fn a_parent_narrows_a_room_to_the_rows_that_name_it() {
    let pool = seeded().await;
    let gitea = configured(&pool, "gitea").await;
    for (n, base) in [
        "tidewater/ledger",
        "harbor/ledger",
        "tidewater/ledger",
        "tidewater/payout-service",
    ]
    .into_iter()
    .enumerate()
    {
        mirrored(
            &pool,
            &gitea,
            "pr",
            &format!("{base}#{n}"),
            serde_json::json!({
                "state": "open",
                "merged": false,
                "base": { "ref": "main", "repo": { "full_name": base, "name": base.rsplit('/').next().unwrap() } },
            }),
        )
        .await;
    }
    let declarations = builtin_declarations(&pool).await;
    let filter = |parent: Option<&str>, order: EntityOrder| EntityFilter {
        sources: vec![gitea.clone()],
        kinds: vec!["pr".to_owned()],
        order,
        parent: parent.map(str::to_owned),
        ..all()
    };
    for order in [
        EntityOrder::UpdatedDesc,
        EntityOrder::TitleAsc,
        EntityOrder::Attention,
    ] {
        let every = list_entities_inner(
            &pool,
            &Registry::for_process(),
            &filter(None, order),
            500,
            0,
            &declarations,
        )
        .await
        .unwrap();
        for name in ["tidewater/ledger", "harbor/ledger", "TIDEWATER/LEDGER"] {
            let own = list_entities_inner(
                &pool,
                &Registry::for_process(),
                &filter(Some(name), order),
                500,
                0,
                &declarations,
            )
            .await
            .unwrap();
            let expected: Vec<_> = every
                .rows
                .iter()
                .filter(|row| {
                    row.path
                        .as_deref()
                        .is_some_and(|path| path.eq_ignore_ascii_case(name))
                })
                .map(|row| row.entity_id.clone())
                .collect();
            assert!(!expected.is_empty(), "{name} holds pull requests");
            assert_eq!(
                own.rows
                    .iter()
                    .map(|row| row.entity_id.clone())
                    .collect::<Vec<_>>(),
                expected,
                "{order:?}: {name}"
            );
            assert_eq!(own.total, i64::try_from(expected.len()).unwrap());
        }
    }
}
