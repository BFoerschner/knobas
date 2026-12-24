//! **A view is handed the payload the mirror holds** (#2808, spec #2784
//! story 24): the fixture's yard, its clock moved past what its log
//! reaches, keeps no trace of a transfer the mirror still holds. Through the
//! app's commands, the transfer's view and its address on the page are asked
//! with the mirror's payload and draw what it kept, not only that the yard
//! no longer has it; the reads behind a drawn view are asked the same way;
//! and once the mirror lets the item go, they are asked as before.

use knobas_app::sources::SourcesState;
use knobas_source::page::PageAddress;
use knobas_source::view::SourceView;
use serde_json::Value;

use crate::page_writes::{PAGE, ahead, mirrored, movable, read, rows, state_of};

fn json_of(view: &SourceView) -> Value {
    serde_json::to_value(view).expect("a view serializes")
}

/// The first block of `view`'s first section.
fn first(view: &SourceView) -> Value {
    json_of(view)["sections"][0]["blocks"][0].clone()
}

/// The value of the fact `label` among `blocks`' facts.
fn fact(blocks: &Value, label: &str) -> Option<String> {
    blocks.as_array()?.iter().find_map(|block| {
        block["facts"]
            .as_array()?
            .iter()
            .find(|f| f["label"] == label)
            .and_then(|f| f["value"].as_str())
            .map(str::to_owned)
    })
}

/// The texts of the trace's entries on a transfer's *Trace* tab, oldest
/// first: its *Timeline* (#2794).
fn trace(view: &SourceView) -> Vec<String> {
    let blocks = json_of(view)["sections"][0]["blocks"].clone();
    blocks
        .as_array()
        .and_then(|blocks| blocks.iter().find(|block| block["type"] == "timeline"))
        .unwrap_or_else(|| panic!("a timeline on the Trace tab: {blocks}"))["entries"]
        .as_array()
        .expect("its entries")
        .iter()
        .map(|entry| entry["text"].as_str().unwrap().to_owned())
        .collect()
}

/// The entity view as the detail asks it, read now.
async fn entity_view(state: &SourcesState, entity: &str) -> SourceView {
    knobas_app::sources::crud::view(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        entity,
        None,
    )
    .await
    .expect("the view answers")
    .expect("a view of what the mirror kept")
}

/// The entity view as a page draws it: from what knobas holds, read behind.
async fn shown(state: &SourcesState, entity: &str) -> SourceView {
    knobas_app::sources::crud::shown(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        entity,
        None,
    )
    .await
    .expect("the view answers")
    .expect("a view of what the mirror kept")
    .view
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_the_yard_no_longer_has_draws_what_the_mirror_kept() {
    let state = movable("view_payload_kept").await;
    // The store the views read the mirror's payload from, as the app holds
    // it from bring-up. Opt into background re-checks so this test exercises
    // the read_behind path over a held view.
    state.live.hold_in(state.pool.clone());
    knobas_app::sources::pace::set_page_pace(
        &state.pool,
        "yard",
        Some(knobas_source::page::Pace::FifteenSeconds),
    )
    .await
    .unwrap();
    state
        .scheduler
        .sync_after_write("yard")
        .await
        .expect("the first run");
    let running = rows(&read(&state, &PageAddress::new(PAGE, "")).await)
        .into_iter()
        .find(|r| state_of(r) == "running")
        .expect("a running transfer now");
    let entity = running.entity.clone().expect("a row names its item");
    assert_eq!(mirrored(&state, &entity).await.as_deref(), Some("running"));
    let key = entity.split_once(':').expect("an entity id").1;
    // On its *Trace* tab (#2794), where the trace stands.
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec!["trace".into()]);

    // Three hours on, past the two its log reaches.
    ahead(&state, 3 * 3600).await;

    // The view: the mirror's running transfer, said to be no longer there.
    let view = entity_view(&state, &entity).await;
    let blocks = json_of(&view)["sections"][0]["blocks"].clone();
    assert!(
        blocks[0]["text"]
            .as_str()
            .is_some_and(|t| t.contains("no longer has")),
        "{blocks}"
    );
    assert_eq!(fact(&blocks, "State").as_deref(), Some("running"));
    // A page draws it too, and holds that read (ADR-0042).
    let held = shown(&state, &entity).await;
    let blocks = json_of(&held)["sections"][0]["blocks"].clone();
    assert_eq!(fact(&blocks, "State").as_deref(), Some("running"));
    state.live.settled().await;

    // The address: its head from the payload, and the trace it draws.
    let page = read(&state, &address).await;
    let head = first(&page);
    assert_eq!(head["chip"], "running");
    assert!(
        head["sub"]
            .as_str()
            .is_some_and(|t| t.contains("no longer has")),
        "{head}"
    );
    let entries = trace(&page);
    assert!(entries[0].starts_with("Step 1 of"), "{entries:?}");

    // A refresh finds it let go and keeps it, removed: the next reads draw
    // that, the address's trace ending in it, and the read behind the view
    // a page holds is asked with the payload too and lands over the draw.
    knobas_app::sources::refresh::refresh(
        &state.scheduler,
        &entity,
        None,
        knobas_sync::refresh::Lock::Wait,
    )
    .await
    .expect("the refresh answers");
    assert_eq!(mirrored(&state, &entity).await.as_deref(), Some("removed"));
    let page = read(&state, &address).await;
    assert_eq!(first(&page)["chip"], "removed");
    let entries = trace(&page);
    assert!(
        entries
            .last()
            .is_some_and(|t| t.starts_with("Let go by the yard")),
        "{entries:?}"
    );
    let drawn = shown(&state, &entity).await;
    let blocks = json_of(&drawn)["sections"][0]["blocks"].clone();
    assert_eq!(
        fact(&blocks, "State").as_deref(),
        Some("running"),
        "the held read is drawn first"
    );
    state.live.settled().await;
    let drawn = shown(&state, &entity).await;
    let blocks = json_of(&drawn)["sections"][0]["blocks"].clone();
    assert_eq!(fact(&blocks, "State").as_deref(), Some("removed"));

    // Tombstoned, the mirror holds nothing live of it: asked as before.
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&entity)
        .execute(&state.pool)
        .await
        .unwrap();
    assert_eq!(
        first(&read(&state, &address).await)["title"],
        "No such transfer"
    );
    state.scheduler.shutdown().await;
}
