//! An external source's kept memory (#2665, ADR-0065 *The kept memory*)
//! stays in memory: it reaches no table of the database and no backup.

use knobas_app::sources::Registry;
use knobas_db::backup;
use knobas_source::instance::SourceInstance;
use knobas_sync::scheduler::AdapterRegistry;

/// A value the fixture keeps for its source, through a source the app's
/// registry built, is read back by a later call; after a sync of that
/// source, no row of `knobas` or `sync` holds it, and neither does a backup
/// of the database.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_source_keeps_reaches_no_table_and_no_backup() {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let id = format!("kept-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let token = format!("zk{}", uuid::Uuid::new_v4().simple());
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, config)
         values ($1, 'wasm-fixture', 'Harbour kept', '', 'none', $2)",
    )
    .bind(&id)
    .bind(serde_json::json!({ "kept_script": true }))
    .execute(&pool)
    .await
    .unwrap();
    let registry = Registry::with_external(vec![knobas_wasm_host::load_fixture()]);
    let instance = SourceInstance {
        id: id.clone(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour kept".to_owned(),
        base_url: String::new(),
        auth: None,
        secret: None,
        account: None,
        config: serde_json::json!({ "kept_script": true }),
    };
    let source = registry.build(instance.clone()).unwrap();
    let kept = source
        .reachable_transitions(&format!("kept:set pass {token}"))
        .await
        .unwrap();
    assert_eq!(kept, ["ok"]);
    let mut conn = knobas_db::test_util::test_connector()
        .await
        .connect()
        .await
        .unwrap();
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    let later = registry.build(instance).unwrap();
    assert_eq!(
        later.reachable_transitions("kept:get pass").await.unwrap(),
        [token.as_str()],
        "kept between calls"
    );

    let tables: Vec<String> = sqlx::query_scalar(
        "select format('%I.%I', table_schema, table_name) from information_schema.tables
          where table_schema in ('knobas', 'sync') and table_type = 'BASE TABLE'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(tables.len() > 10, "{tables:?}");
    for table in &tables {
        let holds: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "select exists (select 1 from {table} t where t::text like $1)"
        )))
        .bind(format!("%{token}%"))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(!holds, "{table} holds what the source kept");
    }

    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("kept.knobas");
    backup::dump(&knobas_db::test_util::test_connector().await, &archive)
        .await
        .expect("take a backup");
    let sql = backup::archive_sql(&archive).await.unwrap();
    assert!(sql.contains(&id), "the backup holds the source's config");
    assert!(
        !sql.contains(&token),
        "the backup holds what the source kept"
    );
}
