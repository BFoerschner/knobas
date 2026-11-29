//! **An external code host on the Code surface** (#2671, spec #2638): the
//! fixture installed from its manifest (install's role check), a source of it
//! added with `"code": true` and synced (the first sync's data check), and
//! Code's list read for the role, as `TfCode` asks it, answering the
//! fixture's repository, its two branches and its pull request.

use knobas_app::commands::entity::list_entities_inner;
use knobas_app::sources::Registry;
use knobas_core::entity_list::{EntityFilter, EntityOrder};
use knobas_source::role::CODE_HOST;
use knobas_sync::role_check::Judged;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

/// Code's read: the rows of `kind` among the code host's fillers.
fn code(kind: &str) -> EntityFilter {
    EntityFilter {
        sources: Vec::new(),
        kinds: vec![kind.to_owned()],
        updated_within_days: None,
        context: None,
        project: None,
        order: EntityOrder::TitleAsc,
        include_deleted: false,
        reach: None,
        role: Some(CODE_HOST.to_owned()),
        parent: None,
    }
}

#[tokio::test]
async fn code_lists_the_installed_fixture_s_repository_branches_and_pull_request() {
    let (pool, connector) = scratch("code-host").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;

    let source = add_source(
        &pool,
        &registry,
        "quay",
        serde_json::json!({ "code": true }),
    )
    .await;
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    let judged = knobas_sync::role_check::load(&mut conn, "quay")
        .await
        .unwrap();
    assert_eq!(
        judged.get(CODE_HOST),
        Some(&Judged::Filled),
        "the first sync's data check filled the role: {judged:?}"
    );

    let declarations = knobas_app::sources::paths::declared_paths(&pool, &registry)
        .await
        .unwrap();
    let mut listed = Vec::new();
    for kind in ["repo", "branch", "pr"] {
        let page = list_entities_inner(&pool, &registry, &code(kind), 50, 0, &declarations)
            .await
            .unwrap();
        listed.extend(page.rows.into_iter().map(|r| (r.kind, r.entity_id)));
    }
    assert_eq!(
        listed,
        [
            ("repo".to_owned(), "quay:harbour/quay-ops".to_owned()),
            (
                "branch".to_owned(),
                "quay:harbour/quay-ops@refs/heads/crane-telemetry".to_owned()
            ),
            (
                "branch".to_owned(),
                "quay:harbour/quay-ops@refs/heads/main".to_owned()
            ),
            ("pr".to_owned(), "quay:harbour/quay-ops#1".to_owned()),
        ]
    );
}
