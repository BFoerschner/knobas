//! knobas analyzes the mirror a sync grew (#778): a table that moved by more
//! than a fifth since its last analyze is analyzed again, one that moved less
//! is left alone, and requests during a running pass are one more pass.

use std::sync::Arc;

use knobas_source::{
    Capability, ConnectionInfo, Cursor, KindInfo, Sink, Source, SourceDescriptor, SourceError,
    SyncItem, WriteOp,
};
use knobas_sync::analyze::Analyzer;
use knobas_sync::scheduler::RunConnections;
use sqlx::PgPool;

/// A source of `n` tickets, `G-0` to `G-{n-1}`: a later sync of a larger `n`
/// grows the mirror by the difference and changes nothing else.
struct Growing(usize);

#[async_trait::async_trait]
impl Source for Growing {
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Ok(None)
    }
    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor {
            id: "grow".into(),
            adapter_kind: "grow".into(),
            name: "Growing".into(),
            capabilities: Vec::<Capability>::new(),
            adapter_version: "0.1.0".into(),
            auth_methods: Vec::new(),
            accepts_account: false,
            min_sync_interval_secs: 60,
            roles: Vec::new(),
            source_actions: Vec::new(),
            clone_from: Vec::new(),
            url_forms: Vec::new(),
            mirror_listings: Vec::new(),
            web_sign_in: None,
            web_links: None,
            tree_shape: None,
            tree_sections: None,
            held_shape: None,
            direct_actions: Vec::new(),
            compares_read: Vec::new(),
            credential_spelling: None,
            undeclared_reasons: Default::default(),
            code_pages: None,
            by_hand_by_default: false,
            search_aliases: Vec::new(),
            passwords: None,
            write_ops: Vec::new(),
            entity_kinds: vec![KindInfo {
                id: "ticket".into(),
                label: "T".into(),
                plural: "T".into(),
                monogram: "GR".into(),
                full_sync_exhaustive: false,
                refreshes: true,
                title_stays_in_mirror: false,
                searchable: true,
            }],
            config_schema: serde_json::json!({ "type": "object", "properties": {} }),
            payload_paths: Vec::new(),
        }
    }
    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }
    async fn sync(
        &self,
        _c: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        for n in 0..self.0 {
            sink.item(SyncItem {
                entity: knobas_core::entity::EntityRef::new("grow", &format!("G-{n}")),
                kind: "ticket".into(),
                title: format!("ticket {n}"),
                body_text: String::new(),
                author: None,
                updated_at: None,
                payload: serde_json::json!({}),
                web_url: None,
                deleted: false,
            })
            .await?;
        }
        Ok("done".into())
    }
    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }
    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        Err(SourceError::protocol(format!("no workflow for {entity:?}")))
    }
}

struct Conns(knobas_db::embedded::Connector);

#[async_trait::async_trait]
impl RunConnections for Conns {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

/// A database of its own with autovacuum off on every table, so the only
/// analyze that happens is the one under test.
async fn fixture(label: &str) -> (PgPool, Analyzer) {
    let connector = knobas_db::test_util::scratch_database(label).await;
    fixture_on(&connector).await
}

async fn fixture_on(connector: &knobas_db::embedded::Connector) -> (PgPool, Analyzer) {
    let pool = connector.pool(3).await.unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "select format('%I.%I', n.nspname, c.relname) from pg_class c
           join pg_namespace n on n.oid = c.relnamespace
          where c.relkind = 'r' and n.nspname in ('knobas', 'sync')",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for table in tables {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "alter table {table} set (autovacuum_enabled = false)"
        )))
        .execute(&pool)
        .await
        .unwrap();
    }
    (pool, Analyzer::new(Arc::new(Conns(connector.clone()))))
}

/// How many times `table` has been analyzed by hand (`analyze`), which is
/// what a pass does.
async fn analyzed(pool: &PgPool, schema: &str, table: &str) -> i64 {
    sqlx::query_scalar(
        "select analyze_count from pg_stat_user_tables where schemaname = $1 and relname = $2",
    )
    .bind(schema)
    .bind(table)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn sync_then_pass(pool: &PgPool, analyzer: &Analyzer, items: usize) {
    knobas_sync::run_once(pool, &Growing(items), None)
        .await
        .unwrap();
    analyzer.request();
    analyzer.idle().await;
}

#[tokio::test]
async fn a_sync_that_grows_the_mirror_by_more_than_a_fifth_leaves_it_analyzed() {
    let (pool, analyzer) = fixture("analyze_grow").await;

    sync_then_pass(&pool, &analyzer, 1_000).await;
    assert_eq!(
        analyzed(&pool, "sync", "item").await,
        1,
        "a table never analyzed is analyzed after the first sync"
    );
    assert_eq!(analyzed(&pool, "knobas", "entity").await, 1);

    // 1,000 to 1,150: 15 %, under the fifth.
    sync_then_pass(&pool, &analyzer, 1_150).await;
    assert_eq!(
        analyzed(&pool, "sync", "item").await,
        1,
        "a sync that grew the table by 15 % leaves it alone"
    );
    assert_eq!(analyzed(&pool, "knobas", "entity").await, 1);

    // 1,000 (what the last analyze saw) to 1,250: 25 %.
    sync_then_pass(&pool, &analyzer, 1_250).await;
    assert_eq!(
        analyzed(&pool, "sync", "item").await,
        2,
        "a sync that grew the table by 25 % since its last analyze has it analyzed again"
    );
    assert_eq!(analyzed(&pool, "knobas", "entity").await, 2);
    assert_eq!(analyzer.passes(), 3);
}
