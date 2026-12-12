//! An adapter page's held answers are bounded per page (#2730,
//! `held_read::bound_entity`). In a file of its own, so its rows share a
//! database with no test that fills the store's whole bound
//! (`held_store.rs`).

use std::sync::Arc;

use knobas_app::sources::{self, NewSource, Registry, SecretInput};
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::AuthMethod;
use knobas_sync::held_read;
use serde_json::json;

/// One entity's rows under one ask's prefix are bounded by count and by
/// bytes, the oldest out first, and no other entity's or ask's row goes
/// (#2730: a page's held answers, `held_read::bound_entity`).
#[tokio::test]
async fn one_entity_s_rows_are_bounded_by_count_and_bytes_oldest_first() {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let id = format!("hb{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    sources::crud::add(
        &pool,
        &secrets,
        &Registry::for_process(),
        NewSource {
            id: id.clone(),
            adapter_kind: "gitea".to_owned(),
            display_name: "Tidewater Git".to_owned(),
            base_url: "https://gitea.example".to_owned(),
            auth_kind: AuthMethod::Pat,
            config: json!({}),
            secret: SecretInput::of("pat"),
            sync_interval_secs: 300,
            enabled: true,
            sync_by_hand: None,
        },
    )
    .await
    .unwrap();
    let recipe = json!({ "test": true });
    let start: chrono::DateTime<chrono::Utc> = "2026-12-01T00:00:00Z".parse().unwrap();
    // Five rows of about a kilobyte, a minute apart, then one of another ask and one of another entity.
    for n in 0..5 {
        held_read::put(
            &pool,
            &id,
            "x:desk",
            &format!("page:{n}"),
            &recipe,
            start + chrono::TimeDelta::minutes(n),
            &json!({ "pad": "x".repeat(1000) }),
        )
        .await;
    }
    held_read::put(&pool, &id, "x:desk", "view:", &recipe, start, &json!({})).await;
    held_read::put(&pool, &id, "x:other", "page:0", &recipe, start, &json!({})).await;
    let held = |entity: &'static str, ask: String| {
        let (pool, id, recipe) = (pool.clone(), id.clone(), recipe.clone());
        async move {
            held_read::get(&pool, &id, entity, &ask, &recipe)
                .await
                .is_some()
        }
    };

    held_read::bound_entity(&pool, &id, "x:desk", "page:", 4, 1 << 20).await;
    assert!(
        !held("x:desk", "page:0".into()).await,
        "past the count, the oldest goes"
    );
    assert!(held("x:desk", "page:1".into()).await);

    held_read::bound_entity(&pool, &id, "x:desk", "page:", 10, 2500).await;
    let mut kept = Vec::new();
    for n in 0..5 {
        kept.push(held("x:desk", format!("page:{n}")).await);
    }
    assert_eq!(
        kept,
        [false, false, false, true, true],
        "past the bytes, the oldest go"
    );
    assert!(held("x:desk", "view:".into()).await, "another ask stays");
    assert!(
        held("x:other", "page:0".into()).await,
        "another entity stays"
    );
}
