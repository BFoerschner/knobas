//! The estate at the seam the nine commands are shims over, and at the seam
//! Tauri dispatches through (issues #428, #429, #431, #434 and #435).
//!
//! Two halves, the same split `tests/it/backup_ipc.rs` and `tests/it/time_ipc.rs`
//! make:
//!
//! * the *behaviour* -- create a three-level tree, read it column by column,
//!   read one asset with its held-by path, edit, move, refuse a cycle, delete
//!   -- driven through `knobas_app::assets`, which is what each
//!   `#[tauri::command]` calls;
//! * the *wiring* -- every command registered under the name the TypeScript
//!   mirror invokes, and its argument shape decoding -- driven through the
//!   `tauri::test` mock runtime.
//!
//! Every behavioural test gets a **database of its own**
//! (`knobas_db::test_util::scratch_database`), not the file's shared one.
//! The estate is a tree with one top level, and the reads this file makes
//! hardest use of -- "what does the top of the estate hold" and "what does
//! this asset's history say" -- are answers about a *whole* database. Two
//! tests sharing one would be each other's fixture, and the assertion that a
//! deleted leaf leaves a column of two would be an assertion about whichever
//! test ran first.

use knobas_app::assets::{
    self, AssetEdit, AssetRow, AssetStatus, ESTATE_FILE_PRODUCER, Environment, HCLOUD_PRODUCER,
    PropertyValue,
};
use knobas_app::sources::Registry;
use knobas_app::{IpcError, IpcErrorCode};
use sqlx::{PgPool, Row};
use tauri::ipc::CallbackFn;
use tauri::test::MockRuntime;

#[cfg(windows)]
const LOCAL_ORIGIN: &str = "http://tauri.localhost";
#[cfg(not(windows))]
const LOCAL_ORIGIN: &str = "tauri://localhost";

/// A migrated database of this test's own -- `scratch_database` creates it and
/// runs the migrations before it hands the connector back.
async fn pool(label: &str) -> PgPool {
    knobas_db::test_util::scratch_database(label)
        .await
        .pool(2)
        .await
        .expect("a pool on the scratch database")
}

fn text(value: &str) -> PropertyValue {
    PropertyValue::Text {
        value: value.to_owned(),
    }
}

fn code(error: &IpcError) -> IpcErrorCode {
    error.code
}

/// Create an asset and hand back its id, failing loudly rather than returning
/// a `Result` no test would look at.
async fn make(
    pool: &PgPool,
    parent: Option<&str>,
    type_id: &str,
    name: &str,
    properties: &[(String, PropertyValue)],
) -> AssetRow {
    assets::create(pool, parent, type_id, name, properties)
        .await
        .unwrap_or_else(|error| panic!("create {name}: {}", error.message))
        .value
}

/// The estate this file works over: **site → VM → container**, three levels,
/// which is the shape the acceptance criterion asks for and the shallowest one
/// in which "the path to a container" is a sentence with a middle.
async fn three_levels(pool: &PgPool) -> (AssetRow, AssetRow, AssetRow) {
    let site = make(pool, None, "site", "hel1", &[]).await;
    let vm = make(
        pool,
        Some(&site.id),
        "vm",
        "vm-db-01",
        &[
            ("ip".to_owned(), text("10.0.0.4")),
            ("os".to_owned(), text("Debian 13")),
        ],
    )
    .await;
    let container = make(
        pool,
        Some(&vm.id),
        "container",
        "postgres",
        &[("image".to_owned(), text("postgres:18"))],
    )
    .await;
    (site, vm, container)
}

/// The `detail` of every line the asset's history holds, newest first.
async fn history(pool: &PgPool, id: &str) -> Vec<(String, serde_json::Value)> {
    assets::get(pool, id)
        .await
        .expect("the asset")
        .history
        .into_iter()
        .map(|line| (line.verb, line.detail))
        .collect()
}

// ---------------------------------------------------------------------------
// The tree, read column by column
// ---------------------------------------------------------------------------

/// Three levels created through the commands, and read back the way the Tree
/// reads them: one call per column, each answering with what one parent holds.
///
/// The top-level read is what makes the `None` parent a *level* rather than a
/// missing filter: the VM and the container exist and neither is in the first
/// column.
#[tokio::test]
async fn a_three_level_tree_reads_back_one_column_per_level() {
    let pool = pool("assets-tree").await;
    let (site, vm, container) = three_levels(&pool).await;

    let top = assets::tree(&pool, None).await.expect("the top level");
    assert_eq!(
        top.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        [site.id.as_str()],
        "the top of the estate is the roots, not every asset"
    );
    assert!(top[0].has_children, "the site holds the VM");
    assert_eq!(top[0].monogram, "SI", "the chip is the *type*'s");

    let under_site = assets::tree(&pool, Some(&site.id)).await.expect("column 2");
    assert_eq!(
        under_site.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        [vm.id.as_str()]
    );
    assert_eq!(under_site[0].monogram, "VM");
    assert!(under_site[0].has_children);

    let under_vm = assets::tree(&pool, Some(&vm.id)).await.expect("column 3");
    assert_eq!(
        under_vm.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        [container.id.as_str()]
    );
    assert_eq!(under_vm[0].monogram, "CT");
    assert!(
        !under_vm[0].has_children,
        "nothing sits under the container, so the Tree draws no fourth column"
    );

    assert!(
        assets::tree(&pool, Some(&container.id))
            .await
            .expect("a leaf's column")
            .is_empty()
    );
}

// ---------------------------------------------------------------------------
// One asset, as the pane draws it
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Editing, and what the history says about it
// ---------------------------------------------------------------------------

/// Story 11: a property edit is a line with the **old and the new** value.
///
/// Both halves are asserted, and the old one is the half that matters: "who
/// changed the IP" is only answerable if what it changed *from* was written
/// down at the moment it stopped being true.
#[tokio::test]
async fn editing_a_property_writes_the_old_to_new_line() {
    let pool = pool("assets-edit").await;
    let (_, vm, _) = three_levels(&pool).await;

    assets::edit(
        &pool,
        &vm.id,
        &[AssetEdit::Property {
            key: "ip".to_owned(),
            value: Some(text("10.0.0.9")),
        }],
    )
    .await
    .expect("the edit");

    let lines = history(&pool, &vm.id).await;
    let (verb, detail) = lines.first().expect("a line for the edit");
    assert_eq!(verb, "edited");
    assert_eq!(detail["field"], "property");
    assert_eq!(detail["key"], "ip");
    assert_eq!(detail["from"]["value"], "10.0.0.4");
    assert_eq!(detail["to"]["value"], "10.0.0.9");

    // And the value really moved, not just the line.
    let listed = assets::get(&pool, &vm.id)
        .await
        .expect("the pane")
        .properties;
    assert_eq!(listed[1].value, Some(text("10.0.0.9")));
}

/// The two refusals a pane can provoke: a value that does not fit the type's
/// declared kind, and a name that is only whitespace.
#[tokio::test]
async fn an_edit_that_does_not_fit_the_schema_is_refused_by_name() {
    let pool = pool("assets-refuse").await;
    let site = make(&pool, None, "site", "hel1", &[]).await;
    let service = make(&pool, Some(&site.id), "service", "kuma", &[]).await;

    let wrong = assets::edit(
        &pool,
        &service.id,
        &[AssetEdit::Property {
            key: "port".to_owned(),
            value: Some(text("3001")),
        }],
    )
    .await
    .unwrap_err();
    assert_eq!(code(&wrong), IpcErrorCode::Invalid);
    assert!(wrong.message.contains("port"), "{}", wrong.message);

    let blank = assets::edit(
        &pool,
        &service.id,
        &[AssetEdit::Name {
            value: "   ".to_owned(),
        }],
    )
    .await
    .unwrap_err();
    assert_eq!(code(&blank), IpcErrorCode::Invalid);

    // Nothing was written: the refusal came before the transaction committed.
    assert_eq!(
        assets::get(&pool, &service.id).await.unwrap().asset.name,
        "kuma"
    );
    assert!(
        history(&pool, &service.id).await.len() == 1,
        "only `created`"
    );

    let unknown = assets::create(&pool, None, "tape-library", "lto-8", &[])
        .await
        .unwrap_err();
    assert_eq!(code(&unknown), IpcErrorCode::Invalid);
    assert!(
        unknown.message.contains("tape-library"),
        "{}",
        unknown.message
    );
}

/// **A row whose type the table no longer carries is kept, drawn with the
/// `??` chip, and edits like a custom asset; the create dialog does not offer
/// the type.**
///
/// Spec #491 dropped `scenario`, `step` and `connector`, and
/// `knobas.asset.type_id` is open text rather than a `check` constraint -- so
/// a database written before this build still holds rows naming them and
/// nothing was migrated. That is the case #439's rule was built for, and the
/// deputy's ruling of 2026-09-07 on issue #493 is that it stays as it is: the
/// row is not relabelled `custom`, because "an asset somebody typed as Custom"
/// and "an asset whose type this build does not know" are two different facts
/// and only the second one can be fixed by retyping it.
///
/// What *is* true of `custom` is true here, and it is the property half: a
/// type `find` does not know declares nothing, so every stored key comes back
/// custom and no schema is in force over an edit.
///
/// The row has to be made the way an older database made it, because the one
/// door that mints assets refuses the type by name -- which is the same fact
/// as the create dialog not offering it, the dialog drawing what
/// `asset_types` answers.
#[tokio::test]
async fn a_row_whose_type_the_table_dropped_reads_back_and_edits_like_a_custom_asset() {
    let pool = pool("assets-dropped-type").await;

    let refused = assets::create(&pool, None, "scenario", "nightly refresh", &[])
        .await
        .unwrap_err();
    assert_eq!(code(&refused), IpcErrorCode::Invalid);
    assert!(refused.message.contains("scenario"), "{}", refused.message);

    // `path` and `last_run` are the two keys `scenario` used to declare, so
    // this is the row a pre-v1.5 database holds and not an invented one.
    let made = make(
        &pool,
        None,
        "custom",
        "nightly refresh",
        &[
            ("path".to_owned(), text("flows/nightly")),
            (
                "last_run".to_owned(),
                PropertyValue::Date {
                    value: "2026-09-06".to_owned(),
                },
            ),
        ],
    )
    .await;
    sqlx::query("update knobas.asset set type_id = 'scenario' where id = $1")
        .bind(&made.id)
        .execute(&pool)
        .await
        .expect("the type id is open text, which is the whole point");

    // The asset read: the row comes back, saying which type it names and that
    // this build has no chip for it.
    let detail = assets::get(&pool, &made.id).await.expect("the row is kept");
    assert_eq!(detail.asset.type_id, "scenario");
    assert_eq!(detail.asset.type_label, "scenario");
    assert_eq!(detail.asset.monogram, "??");

    // Every stored key is a custom one, and there is no declared property to
    // be unfilled: a type nobody declares declares nothing.
    assert_eq!(
        detail
            .properties
            .iter()
            .map(|property| (property.key.as_str(), property.custom))
            .collect::<Vec<_>>(),
        [("last_run", true), ("path", true)],
        "{:?}",
        detail.properties
    );

    // The Tree: the same row through the column read the Miller walk makes.
    let top = assets::tree(&pool, None).await.expect("the top level");
    assert_eq!(
        top.iter()
            .map(|row| (
                row.id.as_str(),
                row.type_label.as_str(),
                row.monogram.as_str()
            ))
            .collect::<Vec<_>>(),
        [(made.id.as_str(), "scenario", "??")]
    );

    // And it edits like a custom asset. `port` as *text* is the sharp case:
    // `service` declares `port` a number and `assets::edit` would refuse this
    // pair there, so accepting it here is the assertion that no schema is in
    // force -- not that this particular key happens to be free.
    let edited = assets::edit(
        &pool,
        &made.id,
        &[
            AssetEdit::Name {
                value: "nightly refresh (retired)".to_owned(),
            },
            AssetEdit::Property {
                key: "path".to_owned(),
                value: Some(text("flows/nightly-2")),
            },
            AssetEdit::Property {
                key: "port".to_owned(),
                value: Some(text("8080")),
            },
        ],
    )
    .await
    .expect("nothing is refused on the type's account");
    assert_eq!(edited.value.name, "nightly refresh (retired)");
    assert_eq!(edited.value.monogram, "??");

    let after = assets::get(&pool, &made.id).await.expect("read back");
    assert_eq!(
        after
            .properties
            .iter()
            .map(|property| (property.key.as_str(), property.custom))
            .collect::<Vec<_>>(),
        [("last_run", true), ("path", true), ("port", true)],
        "{:?}",
        after.properties
    );
    assert_eq!(
        after
            .properties
            .iter()
            .find(|property| property.key == "path")
            .and_then(|property| property.value.clone()),
        Some(text("flows/nightly-2"))
    );
}

// ---------------------------------------------------------------------------
// Moving, and the cycle it must refuse
// ---------------------------------------------------------------------------

/// A move that would make a cycle is refused, **by name**, and nothing moves.
///
/// Three levels is the shallowest fixture in which the refusal is not the
/// one-step case `asset_no_self_parent_chk` already closes: moving the *site*
/// under the *container* it (transitively) holds is a two-hop loop, which no
/// check constraint can see.
#[tokio::test]
async fn a_move_that_would_make_a_cycle_is_refused_by_name() {
    let pool = pool("assets-cycle").await;
    let (site, vm, container) = three_levels(&pool).await;

    let refused = assets::move_to(&pool, &site.id, Some(&container.id))
        .await
        .unwrap_err();
    assert_eq!(code(&refused), IpcErrorCode::Invalid);
    assert!(
        refused.message.contains("hel1") && refused.message.contains("postgres"),
        "the refusal must name both ends: {}",
        refused.message
    );
    // And the asset that **closes** the loop, which is the one step below the
    // moved asset on the walk: `hel1` already holds `vm-db-01` on the way down
    // to `postgres`. Asserted separately because it is the only name in the
    // sentence no other argument supplies -- a guard answering with the moved
    // asset's own name would render "hel1 is already held by hel1", pass the
    // two assertions above, and say nothing.
    assert!(
        refused.message.contains("vm-db-01"),
        "the refusal must name the asset that closes the loop: {}",
        refused.message
    );

    // The one-hop case, which the schema also forbids, refused here first so
    // the reader gets a sentence rather than a constraint violation.
    let itself = assets::move_to(&pool, &vm.id, Some(&vm.id))
        .await
        .unwrap_err();
    assert_eq!(code(&itself), IpcErrorCode::Invalid);
    assert!(itself.message.contains("vm-db-01"), "{}", itself.message);

    // Nothing moved, and no line was written.
    assert_eq!(
        assets::get(&pool, &site.id).await.unwrap().asset.parent_id,
        None
    );
    assert_eq!(
        history(&pool, &site.id)
            .await
            .iter()
            .map(|(verb, _)| verb.as_str())
            .collect::<Vec<_>>(),
        ["created"]
    );

    let nowhere = assets::move_to(&pool, &vm.id, Some("asset:nobody"))
        .await
        .unwrap_err();
    assert_eq!(code(&nowhere), IpcErrorCode::NotFound);
}

/// A move rewrites `path_text` for the whole subtree, which is what the
/// launcher matches ancestor names against.
///
/// The **container** is what is asserted, not the VM that moved: a subtree
/// update that only fixed the asset it was handed would leave the container
/// still claiming to live under a site it has left, and nothing else in this
/// file would notice.
#[tokio::test]
async fn a_move_rewrites_the_ancestor_path_of_everything_underneath() {
    let pool = pool("assets-paths").await;
    let (_, vm, container) = three_levels(&pool).await;
    let elsewhere = make(&pool, None, "site", "nbg1", &[]).await;

    let path = |id: String| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, String>("select path_text from knobas.asset where id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("the row")
        }
    };

    assert_eq!(path(container.id.clone()).await, "hel1 / vm-db-01");

    assets::move_to(&pool, &vm.id, Some(&elsewhere.id))
        .await
        .expect("the move");
    assert_eq!(path(vm.id.clone()).await, "nbg1");
    assert_eq!(
        path(container.id.clone()).await,
        "nbg1 / vm-db-01",
        "the subtree moved with it"
    );

    // A rename walks the same subtree, for the same reason.
    assets::edit(
        &pool,
        &vm.id,
        &[AssetEdit::Name {
            value: "vm-db-99".to_owned(),
        }],
    )
    .await
    .expect("the rename");
    assert_eq!(path(container.id.clone()).await, "nbg1 / vm-db-99");
}

// ---------------------------------------------------------------------------
// Deleting
// ---------------------------------------------------------------------------

/// A leaf goes; the column it was in loses it; the entity row is **tombstoned
/// rather than removed**, so a link drawn to it stays visible and marked.
#[tokio::test]
async fn a_leaf_is_deleted_and_its_entity_row_is_tombstoned() {
    let pool = pool("assets-delete").await;
    let (_, vm, container) = three_levels(&pool).await;

    assets::delete(&pool, &container.id)
        .await
        .expect("the delete");

    assert!(assets::tree(&pool, Some(&vm.id)).await.unwrap().is_empty());
    assert_eq!(
        code(&assets::get(&pool, &container.id).await.unwrap_err()),
        IpcErrorCode::NotFound
    );
    let tombstoned: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("select deleted_at from knobas.entity where id = $1")
            .bind(&container.id)
            .fetch_one(&pool)
            .await
            .expect("the entity row survives");
    assert!(tombstoned.is_some(), "the address is kept and marked");

    // The parent stops claiming a child, which is what the chevron reads.
    assert!(!assets::get(&pool, &vm.id).await.unwrap().asset.has_children);

    // The delete is a line in the stream too, and it is the one mutation whose
    // line `get` can never read back -- the asset is gone. Read from
    // `knobas.activity` directly, so that dropping the `record_with` call does
    // not leave this file green.
    let (verb, detail): (String, serde_json::Value) = sqlx::query_as(
        "select verb, detail from knobas.activity
          where entity_id = $1 order by id desc limit 1",
    )
    .bind(&container.id)
    .fetch_one(&pool)
    .await
    .expect("the delete's own line");
    assert_eq!(verb, "deleted");
    assert_eq!(detail["asset"]["name"], serde_json::json!("postgres"));
    assert_eq!(detail["asset"]["type"], serde_json::json!("container"));
}

// ---------------------------------------------------------------------------
// What is inherited, and what rolls up (#431)
// ---------------------------------------------------------------------------

/// The estate the three #431 rules are read over, and the shape their
/// **negatives** need: a site holding two VMs, each holding containers.
///
/// `three_levels` above cannot witness any of this. It is a single chain, so
/// "a sibling subtree is unaffected" has no sibling to be unaffected, and
/// "the nearest ancestor" and "any ancestor" name the same row for every asset
/// in it. This one branches at the VM and again below it:
///
/// ```text
/// hel1                       site, environment prod, owner Björn
///   vm-db-01                 vm
///     postgres               container
///     redis                  container
///   vm-app-02                vm
///     nginx                  container
/// ```
struct Estate {
    site: AssetRow,
    db: AssetRow,
    postgres: AssetRow,
    redis: AssetRow,
    app: AssetRow,
    nginx: AssetRow,
}

async fn two_branches(pool: &PgPool) -> Estate {
    let site = make(pool, None, "site", "hel1", &[]).await;
    let db = make(pool, Some(&site.id), "vm", "vm-db-01", &[]).await;
    let postgres = make(pool, Some(&db.id), "container", "postgres", &[]).await;
    let redis = make(pool, Some(&db.id), "container", "redis", &[]).await;
    let app = make(pool, Some(&site.id), "vm", "vm-app-02", &[]).await;
    let nginx = make(pool, Some(&app.id), "container", "nginx", &[]).await;
    Estate {
        site,
        db,
        postgres,
        redis,
        app,
        nginx,
    }
}

/// Apply one edit, failing loudly.
async fn edit_one(pool: &PgPool, id: &str, edit: AssetEdit) {
    assets::edit(pool, id, &[edit])
        .await
        .unwrap_or_else(|error| panic!("edit {id}: {}", error.message));
}

/// The environment in force on `id`, and the name of the asset that sets it.
async fn env_of(pool: &PgPool, id: &str) -> Option<(Environment, String)> {
    assets::get(pool, id)
        .await
        .expect("the pane")
        .effective_environment
        .map(|from| (from.value, from.source_name))
}

/// Stories 8, 9 and 10: the value in force is the nearest one at or above, and
/// the read says **which asset** set it.
///
/// The negative is the second VM's subtree, which is checked after every
/// override: an implementation that read the environment off the whole estate
/// -- or off the outermost setter -- would pass the positive half of each
/// step and fail here.
#[tokio::test]
async fn environment_and_owner_come_from_the_nearest_asset_at_or_above() {
    let pool = pool("assets-inherit").await;
    let estate = two_branches(&pool).await;

    edit_one(
        &pool,
        &estate.site.id,
        AssetEdit::Environment {
            value: Some(Environment::Prod),
        },
    )
    .await;
    edit_one(
        &pool,
        &estate.site.id,
        AssetEdit::Owner {
            value: Some("Björn".to_owned()),
        },
    )
    .await;

    // Two levels down, with nothing set in between: the site is the source,
    // and the read names it so the pane can link to it.
    let deep = assets::get(&pool, &estate.postgres.id).await.expect("pane");
    let from = deep.effective_environment.expect("the site's environment");
    assert_eq!(from.value, Environment::Prod);
    assert_eq!(from.source_id, estate.site.id);
    assert_eq!(from.source_name, "hel1");
    assert!(
        deep.asset.environment.is_none(),
        "nothing is set *on* the container -- the stored field and the \
         effective one are different facts"
    );
    let owner = deep.effective_owner.expect("the site's owner");
    assert_eq!(owner.value, "Björn");
    assert_eq!(owner.source_id, estate.site.id);

    // The middle VM overrides it. Everything under that VM takes the new
    // value; the other VM's subtree does not hear about it.
    edit_one(
        &pool,
        &estate.db.id,
        AssetEdit::Environment {
            value: Some(Environment::Dev),
        },
    )
    .await;
    assert_eq!(
        env_of(&pool, &estate.postgres.id).await,
        Some((Environment::Dev, "vm-db-01".to_owned())),
        "the nearest setter wins, and it is the VM now"
    );
    assert_eq!(
        env_of(&pool, &estate.redis.id).await,
        Some((Environment::Dev, "vm-db-01".to_owned())),
        "the override is for the whole subtree, not one child"
    );
    assert_eq!(
        env_of(&pool, &estate.nginx.id).await,
        Some((Environment::Prod, "hel1".to_owned())),
        "the sibling subtree is unaffected"
    );

    // Set on the asset itself: the source is the asset, which is how the pane
    // tells "set here" from "inherited from".
    edit_one(
        &pool,
        &estate.postgres.id,
        AssetEdit::Environment {
            value: Some(Environment::Stage),
        },
    )
    .await;
    let own = assets::get(&pool, &estate.postgres.id).await.expect("pane");
    let from = own.effective_environment.expect("its own environment");
    assert_eq!(from.value, Environment::Stage);
    assert_eq!(from.source_id, estate.postgres.id, "set here");
    assert_eq!(
        env_of(&pool, &estate.redis.id).await,
        Some((Environment::Dev, "vm-db-01".to_owned())),
        "a sibling *asset* is unaffected too, not only a sibling subtree"
    );

    // Owner walks the same field, and overriding one does not move the other:
    // the two are read independently or the pane would show a team that never
    // owned the thing.
    edit_one(
        &pool,
        &estate.db.id,
        AssetEdit::Owner {
            value: Some("Platform".to_owned()),
        },
    )
    .await;
    let deep = assets::get(&pool, &estate.postgres.id).await.expect("pane");
    assert_eq!(
        deep.effective_owner.expect("the VM's owner").value,
        "Platform"
    );
    assert_eq!(
        deep.effective_environment.expect("still its own").source_id,
        estate.postgres.id,
        "the owner override left the environment where it was"
    );
    assert_eq!(
        assets::get(&pool, &estate.nginx.id)
            .await
            .expect("pane")
            .effective_owner
            .expect("the site's owner")
            .source_name,
        "hel1",
        "the sibling subtree still has the site's owner"
    );
}

/// A **move** changes what an asset inherits and what rolls up, without any
/// edit to either.
///
/// The negative for the two tests above, which prove "for that subtree"
/// against *writes* only: both answers are read-time walks over `parent_id`,
/// so re-parenting has to move them, and an implementation that cached either
/// on the row would pass every other test in this file and fail here.
#[tokio::test]
async fn a_move_carries_the_inherited_value_and_the_rollup_with_it() {
    let pool = pool("assets-move-rollup").await;
    let estate = two_branches(&pool).await;

    edit_one(
        &pool,
        &estate.db.id,
        AssetEdit::Environment {
            value: Some(Environment::Dev),
        },
    )
    .await;
    edit_one(
        &pool,
        &estate.app.id,
        AssetEdit::Environment {
            value: Some(Environment::Prod),
        },
    )
    .await;
    edit_one(
        &pool,
        &estate.postgres.id,
        AssetEdit::Status {
            value: AssetStatus::Down,
        },
    )
    .await;

    assert_eq!(
        env_of(&pool, &estate.postgres.id).await,
        Some((Environment::Dev, "vm-db-01".to_owned()))
    );

    assets::move_to(&pool, &estate.postgres.id, Some(&estate.app.id))
        .await
        .expect("the move");

    assert_eq!(
        env_of(&pool, &estate.postgres.id).await,
        Some((Environment::Prod, "vm-app-02".to_owned())),
        "the container inherits from where it is now, not from where it was"
    );

    let vms = assets::tree(&pool, Some(&estate.site.id))
        .await
        .expect("the VMs");
    let moved_to = vms.iter().find(|row| row.name == "vm-app-02").expect("app");
    let moved_from = vms.iter().find(|row| row.name == "vm-db-01").expect("db");
    assert_eq!(moved_to.problems_inside, 1, "the problem moved in");
    assert_eq!(moved_to.health, AssetStatus::Down);
    assert_eq!(moved_from.problems_inside, 0, "and out");
    assert_eq!(moved_from.health, AssetStatus::None);
}

/// Story 37 and story 32: effective health is the worst of an asset and
/// everything under it, and `problems_inside` counts the descendants carrying
/// one.
///
/// Read through `assets::tree`, which is the read a **column** makes -- the
/// badge is drawn on a column row, so a rollup that only worked in the pane
/// would be a rollup nobody sees.
#[tokio::test]
async fn a_column_row_reports_its_effective_health_and_what_is_wrong_inside() {
    let pool = pool("assets-rollup").await;
    let estate = two_branches(&pool).await;

    /// One column row by name, or a panic naming what the column held.
    fn find<'c>(column: &'c [AssetRow], name: &str) -> &'c AssetRow {
        column
            .iter()
            .find(|row| row.name == name)
            .unwrap_or_else(|| {
                panic!(
                    "{name} is not in the column: {:?}",
                    column.iter().map(|row| &row.name).collect::<Vec<_>>()
                )
            })
    }

    // Nothing rated: no badge anywhere, and health is `none` rather than `up`
    // -- "nobody has said" is not "it is fine".
    let top = assets::tree(&pool, None).await.expect("the top");
    assert_eq!(find(&top, "hel1").problems_inside, 0);
    assert_eq!(find(&top, "hel1").health, AssetStatus::None);
    assert_eq!(find(&top, "hel1").inside, AssetStatus::None);

    // One container down, two levels below the site.
    edit_one(
        &pool,
        &estate.postgres.id,
        AssetEdit::Status {
            value: AssetStatus::Down,
        },
    )
    .await;

    let top = assets::tree(&pool, None).await.expect("the top");
    let site = find(&top, "hel1");
    assert_eq!(site.problems_inside, 1, "a red badge of 1");
    assert_eq!(site.inside, AssetStatus::Down, "and it is red, not amber");
    assert_eq!(
        site.health,
        AssetStatus::Down,
        "the problem rolls all the way up"
    );
    assert_eq!(
        site.status,
        AssetStatus::None,
        "nobody rated the site itself -- the rollup is not a write"
    );

    let vms = assets::tree(&pool, Some(&estate.site.id))
        .await
        .expect("the VMs");
    assert_eq!(find(&vms, "vm-db-01").problems_inside, 1);
    assert_eq!(find(&vms, "vm-db-01").health, AssetStatus::Down);
    assert_eq!(
        find(&vms, "vm-app-02").problems_inside,
        0,
        "the sibling subtree holds nothing wrong"
    );
    assert_eq!(find(&vms, "vm-app-02").health, AssetStatus::None);
    assert_eq!(find(&vms, "vm-app-02").inside, AssetStatus::None);

    // The container itself: it *is* the problem, and an asset is never a
    // problem inside itself.
    let containers = assets::tree(&pool, Some(&estate.db.id))
        .await
        .expect("the containers");
    assert_eq!(find(&containers, "postgres").health, AssetStatus::Down);
    assert_eq!(find(&containers, "postgres").problems_inside, 0);
    assert_eq!(find(&containers, "postgres").inside, AssetStatus::None);
    assert_eq!(find(&containers, "redis").health, AssetStatus::None);

    // A warn in the other branch: an amber badge of 1 there, and the site's
    // count grows to two while staying red -- the worst wins, the count adds.
    edit_one(
        &pool,
        &estate.nginx.id,
        AssetEdit::Status {
            value: AssetStatus::Warn,
        },
    )
    .await;
    let vms = assets::tree(&pool, Some(&estate.site.id))
        .await
        .expect("the VMs");
    assert_eq!(
        find(&vms, "vm-app-02").problems_inside,
        1,
        "an amber badge of 1"
    );
    assert_eq!(find(&vms, "vm-app-02").inside, AssetStatus::Warn);
    assert_eq!(find(&vms, "vm-app-02").health, AssetStatus::Warn);

    let top = assets::tree(&pool, None).await.expect("the top");
    assert_eq!(find(&top, "hel1").problems_inside, 2);
    assert_eq!(
        find(&top, "hel1").inside,
        AssetStatus::Down,
        "two problems, the worse of them red"
    );

    // The case that makes `inside` a field of its own: an asset worse than
    // what it holds. The VM goes down while its one container is only
    // warning, so the row is `down` and the badge is **amber** -- the badge is
    // about what is inside.
    edit_one(
        &pool,
        &estate.app.id,
        AssetEdit::Status {
            value: AssetStatus::Down,
        },
    )
    .await;
    let vms = assets::tree(&pool, Some(&estate.site.id))
        .await
        .expect("the VMs");
    let app = find(&vms, "vm-app-02");
    assert_eq!(app.health, AssetStatus::Down);
    assert_eq!(app.problems_inside, 1);
    assert_eq!(
        app.inside,
        AssetStatus::Warn,
        "the VM's own trouble is not a problem *inside* it"
    );

    // Story 37 orders `up` **above** `none`, so an asset nobody has rated
    // reads `up` when the only thing under it is up. A fresh branch of its
    // own, because every asset in the estate above is now rated or holds
    // something that is: a leaf whose own status is `up` reads `up` under any
    // ordering, and would witness nothing.
    let spare = make(&pool, None, "site", "spare", &[]).await;
    let lone = make(&pool, Some(&spare.id), "vm", "vm-spare-01", &[]).await;
    edit_one(
        &pool,
        &lone.id,
        AssetEdit::Status {
            value: AssetStatus::Up,
        },
    )
    .await;
    let top = assets::tree(&pool, None).await.expect("the top");
    let unrated = find(&top, "spare");
    assert_eq!(unrated.status, AssetStatus::None, "nobody rated the site");
    assert_eq!(
        unrated.health,
        AssetStatus::Up,
        "and `up` is worse than nobody-has-said, so the rollup reports it"
    );
    assert_eq!(unrated.inside, AssetStatus::Up);
    assert_eq!(unrated.problems_inside, 0, "`up` is not a problem");

    // And the pane's own row carries the same numbers as the column's, so the
    // reader is never told two different things about one asset.
    // Three by now, not two: the VM that went down is itself a problem inside
    // the site, on top of the two containers.
    let pane = assets::get(&pool, &estate.site.id).await.expect("pane");
    assert_eq!(pane.asset.problems_inside, 3);
    assert_eq!(pane.asset.health, AssetStatus::Down);
    assert_eq!(
        pane.holds
            .iter()
            .map(|row| (row.name.as_str(), row.problems_inside))
            .collect::<Vec<_>>(),
        [("vm-app-02", 1), ("vm-db-01", 1)],
        "what it holds carries its own counts"
    );
    let deep = assets::get(&pool, &estate.nginx.id).await.expect("pane");
    assert_eq!(
        deep.held_by
            .iter()
            .map(|row| (row.name.as_str(), row.problems_inside))
            .collect::<Vec<_>>(),
        [("hel1", 3), ("vm-app-02", 1)],
        "and so does every ancestor on the path"
    );
}

// ---------------------------------------------------------------------------
// A mirrored ticket, for the link tests below
// ---------------------------------------------------------------------------

/// A mirrored ticket: the entity row a link needs and the `sync.item` row that
/// makes it a live one.
async fn ticket(pool: &PgPool, key: &str) -> String {
    let id = format!("jira:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,'ticket',$2)")
        .bind(&id)
        .bind(key)
        .execute(pool)
        .await
        .expect("the entity row");
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1,'jira','ticket',$2,'','{}'::jsonb)",
    )
    .bind(&id)
    .bind(key)
    .execute(pool)
    .await
    .expect("the mirror row");
    id
}

// ---------------------------------------------------------------------------
// Routes, read from both ends (#432)
// ---------------------------------------------------------------------------

/// The estate the route tests work over: [`three_levels`] plus the thing that
/// exposes routes.
///
/// **site hel1 → VM vm-db-01 → { container postgres, reverse proxy traefik }**.
/// The proxy is a sibling of the container rather than a level of its own,
/// which is where the real estate keeps one, and it is what makes "exposed by
/// one asset, landing on another" a sentence this fixture can say.
async fn with_a_proxy(pool: &PgPool) -> (AssetRow, AssetRow, AssetRow, AssetRow) {
    let (site, vm, container) = three_levels(pool).await;
    let proxy = make(pool, Some(&vm.id), "reverse_proxy", "traefik", &[]).await;
    (site, vm, container, proxy)
}

/// One route as the reader would type it: exposed by the proxy, landing on the
/// container.
async fn expose(
    pool: &PgPool,
    asset: &AssetRow,
    name: &str,
    url: &str,
    target: Option<&AssetRow>,
) -> assets::RouteRow {
    assets::create_route(
        pool,
        &asset.id,
        name,
        url,
        target.map(|row| row.id.as_str()),
        assets::Visibility::Internal,
        &[],
    )
    .await
    .unwrap_or_else(|error| panic!("expose {name}: {}", error.message))
    .value
}

/// What one asset's pane says under *Exposes* and under *Reachable via*.
async fn both_ends(pool: &PgPool, id: &str) -> (Vec<String>, Vec<(String, String)>) {
    let detail = assets::get(pool, id).await.expect("the pane");
    (
        detail.exposes.into_iter().map(|route| route.name).collect(),
        detail
            .reachable_via
            .into_iter()
            .map(|route| (route.name, route.target_name.unwrap_or_default()))
            .collect(),
    )
}

/// The acceptance criterion, end to end: a route on a reverse proxy landing on
/// a container is read by the proxy that exposes it, by the container it lands
/// on, **and by every other asset on the container's containment path** --
/// the VM that holds it and the site above that.
///
/// The last of those is the reading `assets::ROUTES_REACHABLE` argues for and
/// this ticket's criterion asks for in as many words. It is what the real
/// estate needs: every route in `testenv/estate.json` lands on a
/// container, so under the narrower reading no server in it would read one.
///
/// The proxy is the **negative control** in the same fixture: it exposes the
/// route and is not on the container's path, so its *Reachable via* is empty.
/// Without it, a read that answered with every route in the database would
/// pass every other assertion here.
#[tokio::test]
async fn a_route_reads_from_both_ends_and_from_every_asset_on_the_path() {
    let pool = pool("routes-both-ends").await;
    let (site, vm, container, proxy) = with_a_proxy(&pool).await;
    let route = expose(
        &pool,
        &proxy,
        "Postgres UI",
        "https://pg.hel1.internal/",
        Some(&container),
    )
    .await;

    assert!(route.id.starts_with("route:"), "{}", route.id);
    assert_eq!(route.asset_name, "traefik", "the end that exposes it");
    assert_eq!(route.target_name.as_deref(), Some("postgres"));
    assert_eq!(route.visibility, assets::Visibility::Internal);

    // The exposing end.
    let (exposes, reachable) = both_ends(&pool, &proxy.id).await;
    assert_eq!(exposes, ["Postgres UI"], "the proxy exposes it");
    assert!(
        reachable.is_empty(),
        "and is not reached by it: {reachable:?}"
    );

    // The landing end, and everything that holds it.
    for (asset, who) in [
        (&container, "the asset it lands on"),
        (&vm, "the VM that holds the container"),
        (&site, "and the site above that"),
    ] {
        let (exposes, reachable) = both_ends(&pool, &asset.id).await;
        assert!(exposes.is_empty(), "{who} exposes nothing: {exposes:?}");
        assert_eq!(
            reachable,
            [("Postgres UI".to_owned(), "postgres".to_owned())],
            "{who} reads it under reachable via, with the asset it lands on named"
        );
    }

    // Which end a row is on is read off `target_id` and nothing else: on the
    // container it is the asset's own id, and on the VM it is not -- which is
    // how the pane says "lands here" against "through postgres" and how story
    // 31's wire knows to be dashed.
    let here = assets::get(&pool, &container.id)
        .await
        .expect("the container");
    assert_eq!(
        here.reachable_via[0].target_id.as_deref(),
        Some(container.id.as_str())
    );
    let above = assets::get(&pool, &vm.id).await.expect("the VM");
    assert_ne!(
        above.reachable_via[0].target_id.as_deref(),
        Some(vm.id.as_str())
    );
}

/// The two ways an asset and a route meet at a delete, and they are
/// deliberately different.
///
/// An asset that still **exposes** routes is refused by name and by count: a
/// route with nothing answering it is not a row this model can hold. An asset
/// a route only **lands on** is deleted, and the route survives as an endpoint
/// that lands on nothing knobas knows -- with a line of its own saying the
/// target went, because a `set null` performed by a constraint is a change
/// nobody wrote down.
#[tokio::test]
async fn deleting_an_asset_refuses_the_routes_it_exposes_and_clears_the_ones_it_answers() {
    let pool = pool("routes-asset-delete").await;
    let (_, _, container, proxy) = with_a_proxy(&pool).await;
    let route = expose(
        &pool,
        &proxy,
        "Postgres UI",
        "https://pg.hel1.internal/",
        Some(&container),
    )
    .await;

    let refused = assets::delete(&pool, &proxy.id).await.unwrap_err();
    assert_eq!(code(&refused), IpcErrorCode::Conflict);
    assert!(refused.message.contains("traefik"), "{}", refused.message);
    assert!(refused.message.contains('1'), "{}", refused.message);
    assets::get(&pool, &proxy.id)
        .await
        .expect("nothing was removed by the attempt");

    // The other end: the container goes, and the route stays.
    assets::delete(&pool, &container.id)
        .await
        .expect("an asset a route lands on is still a leaf");
    let orphaned = assets::get_route(&pool, &route.id)
        .await
        .expect("the route");
    assert_eq!(orphaned.route.target_id, None, "it lands on nothing now");
    assert_eq!(
        orphaned
            .history
            .first()
            .map(|line| (line.verb.as_str(), line.detail["field"].clone())),
        Some(("edited", serde_json::json!("target"))),
        "and the route says so in its own history"
    );
    assert_eq!(
        orphaned.history[0].detail["from"],
        serde_json::json!(container.id)
    );

    // Which leaves the proxy deletable, once its route goes.
    assets::delete_route(&pool, &route.id)
        .await
        .expect("the route");
    assets::delete(&pool, &proxy.id).await.expect("now a leaf");
}

/// What a route refuses, each for its own reason and each by name.
#[tokio::test]
async fn a_route_that_could_not_be_read_back_is_refused() {
    let pool = pool("routes-refusals").await;
    let (_, _, container, proxy) = with_a_proxy(&pool).await;

    let blank = assets::create_route(
        &pool,
        &proxy.id,
        "   ",
        "https://pg.hel1.internal/",
        None,
        assets::Visibility::Internal,
        &[],
    )
    .await
    .unwrap_err();
    assert_eq!(code(&blank), IpcErrorCode::Invalid);
    assert!(blank.message.contains("a route"), "{}", blank.message);

    let bare = assets::create_route(
        &pool,
        &proxy.id,
        "Postgres UI",
        "pg.hel1.internal",
        None,
        assets::Visibility::Internal,
        &[],
    )
    .await
    .unwrap_err();
    assert_eq!(code(&bare), IpcErrorCode::Invalid);
    assert!(bare.message.contains("scheme"), "{}", bare.message);

    // Neither end may be an asset that is not there, and the refusal says
    // which end it was wanted for.
    let no_asset = assets::create_route(
        &pool,
        "asset:nobody",
        "Postgres UI",
        "https://pg.hel1.internal/",
        None,
        assets::Visibility::Internal,
        &[],
    )
    .await
    .unwrap_err();
    assert_eq!(code(&no_asset), IpcErrorCode::NotFound);
    assert!(no_asset.message.contains("expose"), "{}", no_asset.message);

    let no_target = assets::create_route(
        &pool,
        &proxy.id,
        "Postgres UI",
        "https://pg.hel1.internal/",
        Some("asset:nobody"),
        assets::Visibility::Internal,
        &[],
    )
    .await
    .unwrap_err();
    assert_eq!(code(&no_target), IpcErrorCode::NotFound);
    assert!(
        no_target.message.contains("land on"),
        "{}",
        no_target.message
    );

    // Nothing was written by any of the four.
    let (exposes, _) = both_ends(&pool, &proxy.id).await;
    assert!(exposes.is_empty(), "{exposes:?}");

    // And an edit refuses the same way, against a route that does exist.
    let route = expose(
        &pool,
        &proxy,
        "Postgres UI",
        "https://pg.hel1.internal/",
        Some(&container),
    )
    .await;
    for (edit, expected) in [
        (
            assets::RouteEdit::Url {
                value: "pg.hel1.internal".to_owned(),
            },
            IpcErrorCode::Invalid,
        ),
        (
            assets::RouteEdit::Target {
                value: Some("asset:nobody".to_owned()),
            },
            IpcErrorCode::NotFound,
        ),
    ] {
        let refused = assets::edit_route(&pool, &route.id, &[edit])
            .await
            .unwrap_err();
        assert_eq!(code(&refused), expected);
    }
    assert_eq!(
        assets::get_route(&pool, &route.id).await.unwrap().route.url,
        "https://pg.hel1.internal/",
        "a refused edit leaves the route as it was"
    );
    assert_eq!(
        code(&assets::get_route(&pool, "route:nobody").await.unwrap_err()),
        IpcErrorCode::NotFound
    );
}

// ---------------------------------------------------------------------------
// Links from an asset (#435)
// ---------------------------------------------------------------------------

/// A confirmed link carrying the relation the case is about.
async fn link_as(pool: &PgPool, from: &str, to: &str, relation: &str) -> uuid::Uuid {
    knobas_core::link::create(
        pool,
        &knobas_core::entity::EntityRef::parse(from).expect("a ref"),
        &knobas_core::entity::EntityRef::parse(to).expect("a ref"),
        relation,
        knobas_core::link::Origin::Manual,
        None,
        "user",
    )
    .await
    .expect("the link")
    .id
}

/// A mirrored **monitor**: what M4.1's Kuma adapter will write, written here
/// by hand because no adapter emits the kind yet.
///
/// The row is what a source room's tile reads through, so seeding it is what
/// makes "empty until M4.1" a statement about the *mirror* rather than about
/// the read -- a read that always answered with nothing would pass this
/// file's negatives and fail nothing.
async fn monitor(pool: &PgPool, source: &str, key: &str) -> String {
    monitor_reading(pool, source, key, None, None).await
}

/// The same monitor, with the two facts the pane's monitoring section draws:
/// the state word Kuma last published and the page it sits on in Kuma.
///
/// `web_url` is `sync.item`'s own column -- the one *Open in browser* renders
/// from everywhere else in this app -- so the deep link the pane offers is the
/// adapter's, not a URL this module builds out of parts.
async fn monitor_reading(
    pool: &PgPool,
    source: &str,
    key: &str,
    state: Option<&str>,
    web_url: Option<&str>,
) -> String {
    // Where Uptime Kuma declares a monitor's status, stored as bring-up
    // stores it: what the pane reads the state through (#2364).
    declare_monitor(pool, source, serde_json::json!([["state"]])).await;
    let id = format!("{source}:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,'monitor',$2)")
        .bind(&id)
        .bind(key)
        .execute(pool)
        .await
        .expect("the entity row");
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload, web_url)
         values ($1,$2,'monitor',$3,'',jsonb_build_object('state',$4::text),$5)",
    )
    .bind(&id)
    .bind(source)
    .bind(key)
    .bind(state)
    .bind(web_url)
    .execute(pool)
    .await
    .expect("the mirror row");
    id
}

/// The source `source`, configured with an adapter of the same name, and
/// that adapter's stored monitor declaration naming `status_name` at
/// `paths` (#2364): what the pane reads a monitor's state through. Writing it
/// twice is harmless, so every fixture monitor can ask for it.
async fn declare_monitor(pool: &PgPool, source: &str, paths: serde_json::Value) {
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ($1, $1, $1, 'http://127.0.0.1:1', 'pat')
         on conflict (id) do nothing",
    )
    .bind(source)
    .execute(pool)
    .await
    .expect("the source");
    sqlx::query(
        "insert into sync.parent_declaration (adapter_kind, payload_paths) values ($1, $2)
         on conflict (adapter_kind) do nothing",
    )
    .bind(source)
    .bind(serde_json::json!([{ "kind": "monitor", "status_name": paths }]))
    .execute(pool)
    .await
    .expect("the stored declaration");
}

/// How one asset's pane reads its links: `(relation, the other end, its kind)`.
async fn links_of(pool: &PgPool, id: &str) -> Vec<(String, String, String)> {
    assets::get(pool, id)
        .await
        .expect("the pane")
        .links
        .into_iter()
        .map(|entry| (entry.link.relation, entry.other.entity_id, entry.other.kind))
        .collect()
}

/// An unconfirmed proposal: a `knobas.link` row with no `confirmed_at`, which
/// is what `knobas.proposed_link` holds and `knobas.confirmed_link` cannot.
///
/// The relation is the caller's because #505's walk filters on two words of
/// its own: a proposal spelled `related` would be kept out of the *Depends on
/// this* panel by the relation as well as by the state, and would witness
/// neither.
async fn propose(pool: &PgPool, from: &str, to: &str, relation: &str) {
    sqlx::query(
        "insert into knobas.link
             (from_id, to_id, relation, origin, created_by,
              confirmed_at, rule, rule_class, reason)
         values ($1,$2,$3,'suggested','knobas',
              null,'exact_key','exact_key','the branch name carries the key')",
    )
    .bind(from)
    .bind(to)
    .bind(relation)
    .execute(pool)
    .await
    .expect("the proposal");
}

/// **The pane's monitoring section: the monitors attached to an asset, each
/// with its state and its page in Kuma** (issue #445, spec #427 story 33's
/// *monitoring* row of the pane).
///
/// Read out of the `monitored-by` links this asset already takes part in, so
/// the section and the *Linked* panel below it can never disagree about what
/// is attached. Three negatives make that claim mean something, and each of
/// them is a way a looser read would go wrong:
///
/// * a `related` link to a monitor is **not** monitoring -- a read filtering
///   only on the other end's kind would list it;
/// * a `monitored-by` link to a **ticket** is not a monitor -- a read
///   filtering only on the relation would list it;
/// * a monitor attached to a **different** asset is not attached to this one.
///
/// The state and the deep link come from the mirror row, which is why the
/// second monitor here reads `down` and the first `up`: a section that showed
/// the same word on every row would pass a fixture of one.
#[tokio::test]
async fn the_pane_lists_the_monitors_watching_an_asset_with_their_state_and_a_link_to_kuma() {
    let pool = pool("assets-pane-monitoring").await;
    let vm = make(&pool, None, "vm", "vm-db-01", &[]).await;
    let other = make(&pool, None, "vm", "vm-web-01", &[]).await;

    let up = monitor_reading(
        &pool,
        "kuma",
        "gitea",
        Some("up"),
        Some("http://127.0.0.1:3001/dashboard/7"),
    )
    .await;
    let down = monitor_reading(
        &pool,
        "kuma",
        "confluence (tunnel)",
        Some("down"),
        Some("http://127.0.0.1:3001/dashboard/6"),
    )
    .await;
    let merely_related = monitor_reading(&pool, "kuma", "canary", Some("up"), None).await;
    let elsewhere = monitor_reading(&pool, "kuma", "jira (tunnel)", Some("up"), None).await;
    let not_a_monitor = ticket(&pool, "PAY-9").await;

    link_as(&pool, &vm.id, &up, "monitored-by").await;
    link_as(&pool, &vm.id, &down, "monitored-by").await;
    link_as(&pool, &vm.id, &merely_related, "related").await;
    link_as(&pool, &vm.id, &not_a_monitor, "monitored-by").await;
    link_as(&pool, &other.id, &elsewhere, "monitored-by").await;

    let pane = assets::get(&pool, &vm.id).await.expect("the pane");
    assert_eq!(
        pane.monitoring
            .iter()
            .map(|watch| {
                (
                    watch.entity_id.as_str(),
                    watch.name.as_str(),
                    watch.state.as_deref(),
                    watch.web_url.as_deref(),
                    watch.tombstoned,
                )
            })
            .collect::<Vec<_>>(),
        [
            (
                "kuma:confluence (tunnel)",
                "confluence (tunnel)",
                Some("down"),
                Some("http://127.0.0.1:3001/dashboard/6"),
                false,
            ),
            (
                "kuma:gitea",
                "gitea",
                Some("up"),
                Some("http://127.0.0.1:3001/dashboard/7"),
                false,
            ),
        ],
        "the two monitors watching this asset, by name, each with its state \
         and its own page in Kuma"
    );

    assert_eq!(
        assets::get(&pool, &other.id)
            .await
            .expect("the other pane")
            .monitoring
            .len(),
        1,
        "a monitor watches the asset it was attached to and no other"
    );
}

// ---------------------------------------------------------------------------
// Health takes the monitors, and the estate shows the alerts (#444)
// ---------------------------------------------------------------------------

/// One open alert on one monitor, written by hand for the read's sake.
async fn opened(pool: &PgPool, monitor_id: &str, state: &str) -> i64 {
    sqlx::query_scalar(
        "insert into knobas.monitor_alert (entity_id, state) values ($1, $2) returning id",
    )
    .bind(monitor_id)
    .bind(state)
    .fetch_one(pool)
    .await
    .expect("the alert")
}

/// The other criterion: **the open-alert read and the count off it.**
///
/// One alert per broken monitor, newest first, each carrying the monitor it is
/// about and the assets that monitor watches with their path. The count the
/// top strip draws is this list's length, which is why there is no second
/// statement to test.
#[tokio::test]
async fn the_open_alert_read_names_the_monitor_and_every_asset_it_watches() {
    let pool = pool("assets-open-alerts").await;
    let estate = two_branches(&pool).await;
    let older = monitor_reading(&pool, "kuma", "postgres (tunnel)", Some("down"), None).await;
    let newer = monitor_reading(&pool, "kuma", "canary", Some("up"), None).await;
    let well = monitor_reading(&pool, "kuma", "gitea", Some("up"), None).await;

    // The first monitor watches two assets, which one `monitored-by` link
    // each is: a VM and the container on it can honestly both be watched by
    // one monitor on the product.
    link_as(&pool, &estate.postgres.id, &older, "monitored-by").await;
    link_as(&pool, &estate.db.id, &older, "monitored-by").await;
    link_as(&pool, &estate.nginx.id, &newer, "monitored-by").await;
    link_as(&pool, &estate.redis.id, &well, "monitored-by").await;

    assert!(
        assets::open_alerts(&pool)
            .await
            .expect("the read")
            .is_empty(),
        "an estate with nothing wrong in it answers with an empty list"
    );

    opened(&pool, &older, "down").await;
    opened(&pool, &newer, "warn").await;
    // A closed alert is history and is not news.
    let healed = opened(&pool, &well, "down").await;
    sqlx::query("update knobas.monitor_alert set closed_at = now() where id = $1")
        .bind(healed)
        .execute(&pool)
        .await
        .expect("the recovery");

    let open = assets::open_alerts(&pool).await.expect("the read");
    assert_eq!(
        open.iter()
            .map(|alert| (
                alert.monitor_name.as_str(),
                alert.state,
                alert.acked_at.is_some(),
                alert
                    .assets
                    .iter()
                    .map(|asset| (asset.name.as_str(), asset.path.as_deref()))
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>(),
        vec![
            (
                "canary",
                assets::AlertState::Warn,
                false,
                vec![("nginx", Some("hel1 / vm-app-02"))]
            ),
            (
                "postgres (tunnel)",
                assets::AlertState::Down,
                false,
                vec![
                    ("postgres", Some("hel1 / vm-db-01")),
                    ("vm-db-01", Some("hel1"))
                ]
            ),
        ],
        "the newest first, each with the monitor it is about and every asset it watches"
    );
}

// ---------------------------------------------------------------------------
// The Import (#439)
// ---------------------------------------------------------------------------

/// The real estate file, embedded.
///
/// The only asset fixture there is: spec #427 rules out anything
/// Tidewater-shaped for assets, because a made-up estate proves that the
/// import parses and not that a real estate fits the model (ADR-0013).
/// Embedded rather than read at run time, so this suite and the file's own
/// checker (`knobas-core`'s `tests/it/estate_file.rs`) fail together the day it
/// stops being true.
const ESTATE_FILE: &str = include_str!("../../../../testenv/estate.json");

/// The three Hetzner servers the hcloud recording was taken from, as the estate
/// file described them until #634 decommissioned them.
///
/// **Not the estate**, and not a made-up one either: it is the recording's
/// counterpart (`support/hcloud-servers.json` is what `GET /v1/servers` answered
/// for exactly these three on 2026-09-08), so the origin-key battery below has
/// servers in the tree to match a produced file against. What it can certify is
/// the rule and the shape; whether the real API still answers that way is
/// `just estate-live`'s question (`tests/estate_live.rs`).
const RECORDED_SERVERS: &str = include_str!("support/hcloud-estate.json");

/// The checked-in estate, and the recorded servers hung off its root.
async fn with_recorded_servers(pool: &PgPool) {
    assets::apply_import(pool, ESTATE_FILE, ESTATE_FILE_PRODUCER)
        .await
        .expect("the checked-in estate");
    assets::apply_import(pool, RECORDED_SERVERS, ESTATE_FILE_PRODUCER)
        .await
        .expect("the recorded servers");
}

/// One count.
async fn rows(pool: &PgPool, statement: &'static str) -> i64 {
    sqlx::query(statement)
        .fetch_one(pool)
        .await
        .expect("a count")
        .try_get("n")
        .expect("a count")
}

/// How many assets, routes, activity lines and links there are.
///
/// The four tables an import can write, counted together, so that "wrote
/// nothing" is a claim about all of them rather than about the one a reader
/// thought to check.
async fn tables(pool: &PgPool) -> (i64, i64, i64, i64) {
    (
        rows(pool, "select count(*) as n from knobas.asset").await,
        rows(pool, "select count(*) as n from knobas.route").await,
        rows(pool, "select count(*) as n from knobas.activity").await,
        rows(pool, "select count(*) as n from knobas.link").await,
    )
}

/// The estate file with one asset's properties changed -- what a file that has
/// moved on since the last import looks like.
fn estate_with(id: &str, properties: &[(&str, serde_json::Value)]) -> String {
    let mut file: serde_json::Value = serde_json::from_str(ESTATE_FILE).expect("the estate file");
    let asset = file["assets"]
        .as_array_mut()
        .expect("the assets")
        .iter_mut()
        .find(|asset| asset["id"] == id)
        .unwrap_or_else(|| panic!("{id} is in the estate file"));
    for (key, value) in properties {
        asset["properties"][*key] = value.clone();
    }
    file.to_string()
}

/// One asset's property, as the pane reads it.
async fn property(pool: &PgPool, id: &str, key: &str) -> Option<PropertyValue> {
    assets::get(pool, id)
        .await
        .unwrap_or_else(|error| panic!("{id}: {}", error.message))
        .properties
        .into_iter()
        .find(|property| property.key == key)
        .and_then(|property| property.value)
}

/// **The preview writes nothing at all** -- the first acceptance criterion,
/// and the one a reader cannot check by looking at a dialog.
///
/// Over the *real* file and over a database that already holds it, so the
/// preview has every reason to write: a property to set and a plan to record.
/// All four tables are counted, because a preview that wrote one activity line
/// would still leave the asset count right.
#[tokio::test]
async fn a_preview_writes_nothing_at_all() {
    let pool = pool("assets-import-preview-writes-nothing").await;
    assets::apply_import(&pool, ESTATE_FILE, ESTATE_FILE_PRODUCER)
        .await
        .expect("the first import");
    let moved_on = estate_with("asset:notebook", &[("os", serde_json::json!("macOS 27.0"))]);

    let before = tables(&pool).await;
    let preview = assets::preview_import(&pool, &moved_on, ESTATE_FILE_PRODUCER)
        .await
        .expect("the preview");
    assert_eq!(
        preview.changes.len(),
        1,
        "this preview has something to report, so it has a reason to write"
    );
    assert_eq!(
        tables(&pool).await,
        before,
        "the preview wrote something: assets, routes, activity lines, links"
    );
}

/// **A hand-edited property survives the next import, and the preview said it
/// would** -- while an untouched property the file changed is updated.
///
/// Two properties of one asset, changed by the file in the same breath, told
/// apart by nothing but who last wrote one of them. That is spec #427's rule
/// -- *"a hand edit is any activity line by the user on that property"* -- and
/// it is why the two are asserted side by side: a merge that kept everything,
/// or set everything, would satisfy half of this test.
#[tokio::test]
async fn a_hand_edited_property_survives_the_next_import_and_the_preview_said_it_would() {
    let pool = pool("assets-import-hand-edit").await;
    assets::apply_import(&pool, ESTATE_FILE, ESTATE_FILE_PRODUCER)
        .await
        .expect("the first import");

    // The reader corrects the role by hand. Nobody touches the OS.
    assets::edit(
        &pool,
        "asset:notebook",
        &[AssetEdit::Property {
            key: "role".to_owned(),
            value: Some(text("development notebook, and the gate's")),
        }],
    )
    .await
    .expect("the hand edit");

    // The file moves on, and changes both.
    let moved_on = estate_with(
        "asset:notebook",
        &[
            ("role", serde_json::json!("notebook")),
            ("os", serde_json::json!("macOS 27.0")),
        ],
    );

    let preview = assets::preview_import(&pool, &moved_on, ESTATE_FILE_PRODUCER)
        .await
        .expect("the preview");
    assert_eq!(
        preview.changes.len(),
        1,
        "one asset has something to change"
    );
    let change = &preview.changes[0];
    assert_eq!(change.id, "asset:notebook");
    assert_eq!(
        change
            .properties
            .iter()
            .map(|property| (property.key.as_str(), property.plan))
            .collect::<Vec<_>>(),
        [
            ("os", assets::PropertyPlan::Set),
            ("role", assets::PropertyPlan::Kept),
        ],
        "the preview says, per property, which value wins"
    );
    // And it says what it would be replacing, which is the sentence the dialog
    // draws: *the file says `notebook` and it stays `development notebook,
    // and the gate's`, because you typed that*.
    let role = &change.properties[1];
    assert_eq!(
        role.from,
        Some(text("development notebook, and the gate's")),
        "the preview carries the value that is staying"
    );
    assert_eq!(role.to, text("notebook"));
    assert_eq!(role.label, "role", "a custom key is labelled by itself");

    let outcome = assets::apply_import(&pool, &moved_on, ESTATE_FILE_PRODUCER)
        .await
        .expect("the second import")
        .value;
    assert_eq!(outcome.properties_set, 1);
    assert_eq!(outcome.properties_kept, 1);
    assert_eq!(outcome.assets_created, 0);

    assert_eq!(
        property(&pool, "asset:notebook", "role").await,
        Some(text("development notebook, and the gate's")),
        "the file undid a hand edit"
    );
    assert_eq!(
        property(&pool, "asset:notebook", "os").await,
        Some(text("macOS 27.0")),
        "an untouched property the file changed was not updated"
    );
    // The import's own line is not the reader's, which is what makes the rule
    // above decidable at all: the OS it has just set is still the file's to
    // change next time.
    let history = history(&pool, "asset:notebook").await;
    assert!(
        history
            .iter()
            .any(|(verb, detail)| verb == "edited" && detail["key"] == serde_json::json!("os")),
        "the property the import set has a line of its own: {history:?}"
    );
}

/// **A monitor the mirror holds becomes a link; one it does not stays a
/// name.**
///
/// Spec #427's import sentence in both halves. The mirror is seeded by hand
/// because no adapter emits the `monitor` kind until M4.1 -- the arrangement
/// `a_source_rooms_tile_lists_the_assets_its_own_monitors_watch` uses, and for
/// its reason: the statement is the real one, and a read that answered nothing
/// whatever the mirror held would pass every other test in this file.
///
/// The negative is the other four names, which resolve to nothing and are still
/// on their assets afterwards. Without it this would pass against an import
/// that drew a link and threw the name away.
#[tokio::test]
async fn a_monitor_the_mirror_holds_becomes_a_link_and_one_it_does_not_stays_a_name() {
    let pool = pool("assets-import-monitors").await;
    monitor(&pool, "kuma", "gitea").await;

    let preview = assets::preview_import(&pool, ESTATE_FILE, ESTATE_FILE_PRODUCER)
        .await
        .expect("the preview");
    assert_eq!(
        preview
            .monitor_links
            .iter()
            .map(|link| (link.asset_id.as_str(), link.monitor_name.as_str()))
            .collect::<Vec<_>>(),
        [("asset:knobas-gitea", "gitea")],
        "the one name the mirror holds is the one link the preview offers"
    );

    let outcome = assets::apply_import(&pool, ESTATE_FILE, ESTATE_FILE_PRODUCER)
        .await
        .expect("the import")
        .value;
    assert_eq!(outcome.monitors_linked, 1);
    assert_eq!(
        outcome.monitors_kept, 5,
        "every name is kept, linked or not"
    );
    assert_eq!(
        links_of(&pool, "asset:knobas-gitea").await,
        [(
            "monitored-by".to_owned(),
            "kuma:gitea".to_owned(),
            "monitor".to_owned(),
        )],
        "the resolved name is a monitored-by link"
    );
    assert_eq!(
        assets::get(&pool, "asset:knobas-jira")
            .await
            .expect("Jira's container")
            .monitors,
        ["jira"],
        "a name the mirror does not hold is kept, for the next import"
    );

    // Run it again: the link is already there and is not drawn twice, which is
    // what `knobas.link`'s unordered uniqueness would otherwise refuse in the
    // middle of a transaction that had already done its work.
    let again = assets::apply_import(&pool, ESTATE_FILE, ESTATE_FILE_PRODUCER)
        .await
        .expect("the second import")
        .value;
    assert_eq!(again.monitors_linked, 0);
    assert_eq!(links_of(&pool, "asset:knobas-gitea").await.len(), 1);
}

/// A file may hang a new subtree under an asset **a person made by hand**, and
/// an asset the reader deleted comes back when a file still names it.
///
/// Two failures with one shape: the plan asks whether an id is already in the
/// estate, and both of these are ids the file's own `assets` list never
/// mentions or no longer answers for.
///
/// * The **parent** case is what `REFERENCED_ASSETS` exists for. An import
///   whose ordering only knew the file's own ids would leave such an asset
///   waiting for a parent that is never placed and refuse a legal file as a
///   cycle it does not have -- and the real estate file could not catch that,
///   because every parent in it is internal.
/// * The **deleted** case is `assets::delete`'s tombstone: it removes the
///   `knobas.asset` row and leaves the `knobas.entity` one marked, so an
///   import keeping the file's id meets its own tombstone. Reviving it is the
///   answer, and the assertion that it *is* revived rather than merely
///   re-inserted is `deleted_at` reading null -- a link drawn to it stops
///   being marked withdrawn and the launcher finds it again.
#[tokio::test]
async fn a_file_reaches_an_asset_made_by_hand_and_brings_a_deleted_one_back() {
    let pool = pool("assets-import-outside-ids").await;
    let by_hand = make(&pool, None, "site", "made by hand", &[]).await;

    let under_it = format!(
        r#"{{"name":"a wing","assets":[
             {{"id":"asset:wing","type":"vm","name":"wing","parent":"{}"}},
             {{"id":"asset:wing-docker","type":"container_engine","name":"docker",
               "parent":"asset:wing"}}],"routes":[]}}"#,
        by_hand.id
    );

    let preview = assets::preview_import(&pool, &under_it, ESTATE_FILE_PRODUCER)
        .await
        .expect("a subtree under an asset the estate already holds");
    assert_eq!(
        preview
            .new
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        ["asset:wing", "asset:wing-docker"],
        "the parent-first order reaches through an id the file does not describe"
    );
    assets::apply_import(&pool, &under_it, ESTATE_FILE_PRODUCER)
        .await
        .expect("the subtree writes");
    assert_eq!(
        assets::get(&pool, "asset:wing")
            .await
            .expect("the new asset")
            .held_by
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["made by hand"],
        "the file hung its subtree under the asset a person made"
    );

    // Now the reader deletes a leaf the import created, and imports again.
    assets::delete(&pool, "asset:wing-docker")
        .await
        .expect("a leaf deletes");
    let tombstoned = rows(
        &pool,
        "select count(*) as n from knobas.entity
          where id = 'asset:wing-docker' and deleted_at is not null",
    )
    .await;
    assert_eq!(tombstoned, 1, "delete leaves the entity row marked");

    let outcome = assets::apply_import(&pool, &under_it, ESTATE_FILE_PRODUCER)
        .await
        .expect("a file that still names a deleted asset brings it back")
        .value;
    assert_eq!(
        outcome.assets_created, 1,
        "only the deleted one is new again"
    );
    assert_eq!(
        rows(
            &pool,
            "select count(*) as n from knobas.entity
              where id = 'asset:wing-docker' and deleted_at is null",
        )
        .await,
        1,
        "the entity row is revived, not left marked withdrawn beside a live asset"
    );
}

/// **A file whose assets hold each other is refused before a row is written**,
/// and named.
///
/// The reason this is a test and not a comment: the recursive CTEs behind
/// `recompute_paths` and the health rollup carry no depth cap, and they hold
/// today because `create` mints a fresh id and `move_to` walks the ancestors
/// first. An import writing `parent_id` out of a file is the third writer, and
/// a cycle reaching the table would make the path rewrite run forever -- a
/// failure no gate can wait out and no timeout here would catch. So it is
/// refused where it can still be a sentence.
///
/// Asserted on **both** commands, because a preview that ordered the file
/// happily would put an *Apply* button over a file that cannot be written.
#[tokio::test]
async fn a_file_whose_assets_hold_each_other_is_refused_before_a_row_is_written() {
    let pool = pool("assets-import-cycle").await;
    let looping = r#"{"name":"a loop","assets":[
        {"id":"asset:a","type":"site","name":"a","parent":"asset:b"},
        {"id":"asset:b","type":"site","name":"b","parent":"asset:a"}],"routes":[]}"#;

    let before = tables(&pool).await;
    let refusals = [
        assets::preview_import(&pool, looping, ESTATE_FILE_PRODUCER)
            .await
            .expect_err("a cycle has no order"),
        assets::apply_import(&pool, looping, ESTATE_FILE_PRODUCER)
            .await
            .expect_err("a cycle has no order"),
    ];
    for refusal in &refusals {
        assert_eq!(code(refusal), IpcErrorCode::Invalid);
        assert!(
            refusal.message.contains("asset:a") && refusal.message.contains("asset:b"),
            "the refusal names the assets that hold each other: {}",
            refusal.message
        );
    }
    assert_eq!(tables(&pool).await, before, "the refusal wrote something");
}

/// Every other way a file can be wrong, refused **by name and before a
/// write**.
///
/// One test rather than seven, because each is one line of the same rule: the
/// file is read whole and refused whole. The real file is the control at the
/// end -- without it, a preview that refused everything would pass all seven
/// cases and fail nothing.
#[tokio::test]
async fn a_file_that_is_not_an_estate_file_is_refused_and_says_why() {
    let pool = pool("assets-import-refusals").await;
    let before = tables(&pool).await;

    for (why, file, named) in [
        (
            "not JSON at all",
            "{ this is not json",
            "not an estate file",
        ),
        (
            "a misspelled key",
            r#"{"assets":[{"id":"asset:a","type":"site","name":"a","parnet":"asset:b"}]}"#,
            "parnet",
        ),
        (
            "a type nobody declares",
            r#"{"assets":[{"id":"asset:a","type":"kubernetes","name":"a"}]}"#,
            "kubernetes",
        ),
        (
            "a parent that is nowhere",
            r#"{"assets":[{"id":"asset:a","type":"site","name":"a","parent":"asset:gone"}]}"#,
            "asset:gone",
        ),
        (
            "a route landing on nothing",
            r#"{"assets":[{"id":"asset:a","type":"site","name":"a"}],
                "routes":[{"id":"route:r","asset":"asset:a","target":"asset:gone",
                           "name":"r","url":"https://r/"}]}"#,
            "asset:gone",
        ),
        (
            "an id in the wrong namespace",
            r#"{"assets":[{"id":"route:a","type":"site","name":"a"}]}"#,
            "namespace",
        ),
        (
            "one id on two entries",
            r#"{"assets":[{"id":"asset:a","type":"site","name":"a"},
                          {"id":"asset:a","type":"site","name":"b"}]}"#,
            "two entries",
        ),
    ] {
        let refusal = match assets::preview_import(&pool, file, ESTATE_FILE_PRODUCER).await {
            Ok(preview) => panic!("{why} was accepted: {preview:?}"),
            Err(refusal) => refusal,
        };
        assert_eq!(code(&refusal), IpcErrorCode::Invalid, "{why}");
        assert!(
            refusal.message.contains(named),
            "{why}: the refusal does not name {named:?}: {}",
            refusal.message
        );
    }

    assert!(
        assets::preview_import(&pool, ESTATE_FILE, ESTATE_FILE_PRODUCER)
            .await
            .is_ok(),
        "the real estate file is not one of the seven"
    );
    assert_eq!(tables(&pool).await, before, "a refused preview wrote a row");
}

// ---------------------------------------------------------------------------
// The origin key: the Import's second matching rule (#508)
// ---------------------------------------------------------------------------

/// A produced file's shape (spec #491, story 63): an id of the producer's own
/// invention, and the `hcloud_id` that is its **origin key**.
///
/// `hcloud_id` is optional so that the *same* file can be asked for with the
/// key and without it, everything else identical -- which is what makes a test
/// about the key a test about the key. The engine hung off the entry, the route
/// exposed by the entry and the route that *lands* on it are not things hcloud
/// reads; they are here because the rename has to reach every mention of an id
/// -- an entry's own, another entry's `parent`, a route's `asset` and a route's
/// `target` -- and only another entry can witness one of them. There are four
/// mentions in this file because there are four fields in the format that carry
/// an asset id, and a rename that missed any one of them would leave an id
/// naming nothing.
///
/// The server's name is deliberately **not** the one the tree carries. The
/// import never renames, so the preview reports the file's name for the entry
/// and the tree's for the change, and two names are what tell those apart.
fn produced(entry_id: &str, hcloud_id: Option<&str>) -> String {
    let key = match hcloud_id {
        Some(id) => format!(r#""hcloud_id":"{id}","#),
        None => String::new(),
    };
    format!(
        r#"{{"name":"Hetzner Cloud","assets":[
             {{"id":"{entry_id}","type":"vm","name":"renamed in hcloud",
               "parent":"asset:hetzner-nbg1",
               "properties":{{{key}"server_type":"cx33"}}}},
             {{"id":"asset:hcloud-engine","type":"container_engine",
               "name":"Docker engine (read from hcloud)","parent":"{entry_id}"}}],
           "routes":[
             {{"id":"route:hcloud-ssh","asset":"{entry_id}","name":"SSH",
               "url":"ssh://knobas-teamcity"}},
             {{"id":"route:hcloud-agent","asset":"asset:hcloud-engine",
               "target":"{entry_id}","name":"Build agent",
               "url":"http://knobas-teamcity:9090"}}]}}"#
    )
}

/// **The second matching rule** (`CONTEXT.md`, **Origin key**; ADR-0015): an
/// entry whose id the tree does not hold, whose origin key names an asset it
/// does, *is* that asset.
///
/// The file is the shape `assets::hcloud` emits (#509) -- hcloud's own id for
/// the server, which knobas has never seen -- against the checked-in estate
/// with the recorded servers hung off it ([`RECORDED_SERVERS`]), which carry
/// their `hcloud_id`. What is asserted is every
/// consequence the rule has, because the rename it makes is upstream of all of
/// them:
///
/// * the entry previews as **already in the tree, under the tree's id**, and
///   nothing in the file is new but the two entries that really are;
/// * the change it would make is drawn against the *stored* asset, by the name
///   the tree calls it and not the name the file does;
/// * the apply is an **update**: no asset is created for the entry, the row
///   count under `asset:hetzner-nbg1` does not move, and the file's own id
///   names nothing afterwards;
/// * and **every mention** of the file's id is rewritten, not just the entry's
///   own -- the child hung off it lands under the tree's asset, the route
///   exposed by it is exposed by the tree's asset, and the route that lands on
///   it lands on the tree's asset. Those are the four fields in the format that
///   carry an asset id (`FileAsset::id`, `FileAsset::parent`, `FileRoute::asset`
///   and `FileRoute::target`) and there is an assertion for each, because a
///   rename that reaches three of them passes every other test here. An id left
///   behind in any of them would have been refused as a dangling reference,
///   which is the failure this file is shaped to catch.
#[tokio::test]
async fn an_entry_whose_origin_key_is_in_the_tree_is_that_asset_and_not_a_second_one() {
    let pool = pool("assets-import-origin-key").await;
    with_recorded_servers(&pool).await;
    let file = produced("asset:hcloud-164750187", Some("164750187"));

    let preview = assets::preview_import(&pool, &file, HCLOUD_PRODUCER)
        .await
        .expect("a produced file previews");
    assert_eq!(
        preview
            .known
            .iter()
            .map(|entry| (entry.id.as_str(), entry.name.as_str()))
            .collect::<Vec<_>>(),
        [("asset:hetzner-teamcity", "renamed in hcloud")],
        "the entry previews as already in the tree, under the tree's id and \
         under its own name -- an entry is a line about the file"
    );
    assert_eq!(
        preview
            .new
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        [
            "asset:hcloud-engine",
            "route:hcloud-ssh",
            "route:hcloud-agent"
        ],
        "and only what the tree really has never seen is new"
    );
    assert_eq!(
        preview
            .changes
            .iter()
            .map(|change| (change.id.as_str(), change.name.as_str()))
            .collect::<Vec<_>>(),
        [("asset:hetzner-teamcity", "knobas-teamcity")],
        "what would change is the stored asset, under the name the tree calls \
         it: the import does not rename, and the file calls it something else"
    );
    assert_eq!(
        preview.changes[0]
            .properties
            .iter()
            .map(|property| (property.key.as_str(), property.plan))
            .collect::<Vec<_>>(),
        [("server_type", assets::PropertyPlan::Set)],
        "the one property whose file value differs -- `hcloud_id` is already \
         the value the file gives it, so it is not a change"
    );

    let servers = rows(
        &pool,
        "select count(*) as n from knobas.asset where parent_id = 'asset:hetzner-nbg1'",
    )
    .await;
    let outcome = assets::apply_import(&pool, &file, HCLOUD_PRODUCER)
        .await
        .expect("the produced file applies")
        .value;
    assert_eq!(
        outcome.assets_created, 1,
        "the engine is new; the server is an update and not a second server"
    );
    assert_eq!(outcome.routes_created, 2);
    assert_eq!(outcome.properties_set, 1, "the one property that differed");
    assert_eq!(
        rows(
            &pool,
            "select count(*) as n from knobas.asset where parent_id = 'asset:hetzner-nbg1'",
        )
        .await,
        servers,
        "a duplicate server would be a fourth row under the site"
    );
    assert!(
        assets::get(&pool, "asset:hcloud-164750187").await.is_err(),
        "the id the producer invented names nothing: the tree's id won"
    );
    assert_eq!(
        property(&pool, "asset:hetzner-teamcity", "server_type").await,
        Some(text("cx33")),
        "the file's value was written to the asset the origin key found"
    );
    assert_eq!(
        assets::get(&pool, "asset:hetzner-teamcity")
            .await
            .expect("the matched asset")
            .asset
            .name,
        "knobas-teamcity",
        "and its name is untouched: a matched entry is an update of properties, \
         not a rename"
    );

    // Every mention, not just the entry's own.
    assert_eq!(
        assets::get(&pool, "asset:hcloud-engine")
            .await
            .expect("the child the produced file hung off its own id")
            .held_by
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        [
            "knobas test estate",
            "Hetzner Cloud nbg1",
            "knobas-teamcity"
        ],
        "the child follows its parent's rename into the tree"
    );
    assert_eq!(
        rows(
            &pool,
            "select count(*) as n from knobas.route
              where id = 'route:hcloud-ssh' and asset_id = 'asset:hetzner-teamcity'",
        )
        .await,
        1,
        "and the route is exposed by the asset the origin key found"
    );
    assert_eq!(
        rows(
            &pool,
            "select count(*) as n from knobas.route
              where id = 'route:hcloud-agent' and target_id = 'asset:hetzner-teamcity'",
        )
        .await,
        1,
        "and the route that lands on it lands on that asset too -- `target` is \
         the fourth field in the format that carries an asset id, and the \
         rename that misses it is the one the other three assertions cannot see"
    );
}

/// An origin key **two** assets carry is refused, by name.
///
/// An origin key names one thing (`CONTEXT.md`), so a tree holding two assets
/// under one is a tree the rule has no answer over -- and picking either would
/// be an import that silently updated whichever row came back first. The
/// refusal names both, because the reader's next move is to go and look at
/// them.
///
/// Refused only when a file **asks**: the pair below is created before the file
/// mentions it, and the assertion beneath is that an import naming neither of
/// them still goes through. An import stopped by a duplicate it never touches
/// would report the estate's problem against whichever file happened to be
/// next.
#[tokio::test]
async fn an_origin_key_two_assets_carry_is_refused_by_name() {
    let pool = pool("assets-import-origin-key-twice").await;
    let site = make(&pool, None, "site", "hel1", &[]).await;
    for name in ["the first copy", "the second copy"] {
        make(
            &pool,
            Some(&site.id),
            "vm",
            name,
            &[("hcloud_id".to_owned(), text("164750187"))],
        )
        .await;
    }

    let refusal = assets::preview_import(
        &pool,
        &produced("asset:hcloud-164750187", Some("164750187")),
        HCLOUD_PRODUCER,
    )
    .await
    .expect_err("two assets under one origin key");
    for named in ["the first copy", "the second copy", "hcloud_id"] {
        assert!(
            refusal.message.contains(named),
            "the refusal does not name {named:?}: {}",
            refusal.message
        );
    }

    let elsewhere = format!(
        r#"{{"name":"Hetzner Cloud","assets":[
             {{"id":"asset:hcloud-999","type":"vm","name":"another server",
               "parent":"{}","properties":{{"hcloud_id":"164750999"}}}}],
           "routes":[]}}"#,
        site.id
    );
    let preview = assets::preview_import(&pool, &elsewhere, HCLOUD_PRODUCER)
        .await
        .expect("a file asking about another key is not stopped by a pair it never names");
    assert_eq!(
        preview
            .new
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        ["asset:hcloud-999"],
        "and it is planned as the new server it is"
    );
}

// ---------------------------------------------------------------------------
// The wiring: registered, named, and decoding.
// ---------------------------------------------------------------------------

/// A file that names one asset **twice** -- once by the tree's id and once by
/// an id whose origin key finds the same asset -- is refused by name.
///
/// The ids were vetted as unique at the top of the plan; the rename can make
/// two of them one again, and an import that let it through would create the
/// entry and then update it with the other in the same transaction, leaving
/// whichever came second. Both entries are named, because the answer is to
/// decide which of the two the file meant.
#[tokio::test]
async fn a_file_naming_one_asset_by_id_and_by_origin_key_is_refused_by_name() {
    let pool = pool("assets-import-origin-key-collapses").await;
    with_recorded_servers(&pool).await;

    let twice = r#"{"name":"Hetzner Cloud","assets":[
        {"id":"asset:hetzner-teamcity","type":"vm","name":"knobas-teamcity",
         "parent":"asset:hetzner-nbg1","properties":{"server_type":"cx33"}},
        {"id":"asset:hcloud-164750187","type":"vm","name":"knobas-teamcity",
         "parent":"asset:hetzner-nbg1",
         "properties":{"hcloud_id":"164750187","server_type":"cx43"}}],
      "routes":[]}"#;

    let refusal = assets::preview_import(&pool, twice, HCLOUD_PRODUCER)
        .await
        .expect_err("one asset named twice");
    for named in ["asset:hetzner-teamcity", "asset:hcloud-164750187"] {
        assert!(
            refusal.message.contains(named),
            "the refusal does not name {named:?}: {}",
            refusal.message
        );
    }
    assert_eq!(
        property(&pool, "asset:hetzner-teamcity", "server_type").await,
        Some(text("cx23")),
        "and neither of the two was written"
    );
}

/// A producer this build does not know is refused, and not read as the estate
/// file's.
///
/// The quiet failure this closes: a caller asking for a matching rule that is
/// not here would otherwise get the rule that matches on nothing, and its
/// import would create a second copy of every asset it meant to update.
#[tokio::test]
async fn a_producer_this_build_does_not_know_is_refused_by_name() {
    let pool = pool("assets-import-unknown-producer").await;
    let before = tables(&pool).await;
    let refusal = assets::preview_import(&pool, ESTATE_FILE, "proxmox")
        .await
        .expect_err("a producer nothing declares");
    assert!(
        refusal.message.contains("proxmox") && refusal.message.contains(ESTATE_FILE_PRODUCER),
        "the refusal names neither the ask nor what is on offer: {}",
        refusal.message
    );
    assert_eq!(tables(&pool).await, before, "a refused preview wrote a row");
}

/// Invoke `cmd` on a mock app that manages a `Lifecycle` with no pool.
///
/// Every asset command *that reads or writes* asks `lifecycle.pool()?` first,
/// so a call with nothing ready reaches the *body* and answers `not_ready`.
/// That is the marker for "registered and dispatched", as distinct from "no
/// such command" -- and it is only reachable because none of them declares the
/// state as an argument (carry-over §10.6(a)). `asset_types` is the one that
/// needs no pool and therefore **answers**, which is why the success value is
/// the response body rather than a placeholder.
fn invoke(cmd: &str, body: serde_json::Value) -> Result<serde_json::Value, String> {
    invoke_over(cmd, body, knobas_app::Lifecycle::new())
}

/// The same, with a lifecycle the caller chose.
///
/// One test needs a lifecycle that is *past* bring-up, because the thing it
/// asks about happens after `lifecycle.pool()?` and would otherwise be masked
/// by `not_ready`.
fn invoke_over(
    cmd: &str,
    body: serde_json::Value,
    lifecycle: knobas_app::Lifecycle,
) -> Result<serde_json::Value, String> {
    let app = tauri::test::mock_builder()
        .invoke_handler(tauri::generate_handler![
            knobas_app::commands::assets::asset_tree,
            knobas_app::commands::assets::get_asset,
            knobas_app::commands::assets::create_asset,
            knobas_app::commands::assets::edit_asset,
            knobas_app::commands::assets::move_asset,
            knobas_app::commands::assets::delete_asset,
            knobas_app::commands::assets::asset_types,
            knobas_app::commands::assets::get_route,
            knobas_app::commands::assets::create_route,
            knobas_app::commands::assets::edit_route,
            knobas_app::commands::assets::delete_route,
            knobas_app::commands::assets::preview_estate_import,
            knobas_app::commands::assets::apply_estate_import,
            knobas_app::commands::assets::monitoring_settings,
            knobas_app::commands::assets::set_monitoring_settings,
            knobas_app::commands::assets::monitor_roster,
            knobas_app::commands::assets::open_alerts,
            knobas_app::commands::assets::ack_alert,
            knobas_app::commands::assets::unmonitored_assets,
            knobas_app::commands::assets::depends_on_this,
            knobas_app::commands::assets::produce_estate_file,
            knobas_app::commands::assets::dependencies,
            knobas_app::commands::assets::create_dep_layer,
            knobas_app::commands::assets::rename_dep_layer,
            knobas_app::commands::assets::delete_dep_layer,
            knobas_app::commands::assets::order_dep_layers,
            knobas_app::commands::assets::place_dep_kind,
            knobas_app::commands::assets::dep_views,
            knobas_app::commands::assets::save_dep_view,
            knobas_app::commands::assets::delete_dep_view,
            knobas_app::commands::assets::set_dep_view_defaults,
        ])
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    app.manage(lifecycle);
    let webview: tauri::WebviewWindow<MockRuntime> =
        tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
            .build()
            .expect("mock webview");

    let outcome = tauri::test::get_ipc_response(
        &webview,
        tauri::webview::InvokeRequest {
            cmd: cmd.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: LOCAL_ORIGIN.parse().expect("url"),
            body: body.into(),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_string(),
        },
    )
    .map_err(|error| format!("{error:?}"));

    if let Err(rejection) = &outcome {
        assert!(
            !rejection.contains("not allowed"),
            "the permission check refused {cmd} before its arguments were decoded, \
             so this proves nothing about decoding: {rejection}"
        );
    }
    outcome.and_then(|answered| {
        answered
            .deserialize::<serde_json::Value>()
            .map_err(|error| format!("the answer is not JSON: {error}"))
    })
}

use tauri::Manager;

/// Every asset command is registered under the name the mirror invokes, and
/// its argument list decodes.
///
/// The mistake this catches is the one an append-only handler list invites:
/// adding a command and forgetting the list, which is a frontend failing at
/// run time with "command not found" against a Rust side that compiles.
///
/// Each command appears **twice** where it has an optional argument -- with it
/// and without it -- because an `Option` declared as a plain `String` would be
/// refused by name in the second call and by nothing in the first.
#[test]
fn every_asset_command_is_registered_and_its_arguments_decode() {
    for (cmd, args) in [
        ("dependencies", serde_json::json!({})),
        ("dep_views", serde_json::json!({})),
        ("create_dep_layer", serde_json::json!({ "name": "Mesh" })),
        (
            "rename_dep_layer",
            serde_json::json!({ "layerId": "work", "name": "Work" }),
        ),
        ("delete_dep_layer", serde_json::json!({ "layerId": "work" })),
        (
            "order_dep_layers",
            serde_json::json!({ "layerIds": ["work"] }),
        ),
        ("place_dep_kind", serde_json::json!({ "kind": "vm" })),
        (
            "place_dep_kind",
            serde_json::json!({ "kind": "vm", "layerId": "machines" }),
        ),
        (
            "save_dep_view",
            serde_json::json!({ "name": "Mine", "settings": {
                "layers": { "work": { "hidden": true, "folded": false, "group": "status" } },
                "environments": ["prod"], "problems": false, "tiles": "auto", "fold_at": 24 } }),
        ),
        (
            "save_dep_view",
            serde_json::json!({ "viewId": "everything", "name": "Mine", "settings": {
                "layers": {}, "environments": [], "problems": true, "tiles": "compact", "fold_at": 9 } }),
        ),
        ("delete_dep_view", serde_json::json!({ "viewId": "x" })),
        (
            "set_dep_view_defaults",
            serde_json::json!({ "fromTicket": "a", "fromTop": "b" }),
        ),
        ("asset_tree", serde_json::json!({})),
        (
            "asset_tree",
            serde_json::json!({ "parentId": "asset:hel1" }),
        ),
        ("asset_tree", serde_json::json!({ "parentId": null })),
        ("get_asset", serde_json::json!({ "assetId": "asset:7f2c" })),
        (
            "create_asset",
            serde_json::json!({ "typeId": "vm", "name": "vm-db-01" }),
        ),
        (
            "create_asset",
            serde_json::json!({
                "parentId": "asset:hel1", "typeId": "vm", "name": "vm-db-01",
                "properties": [["ip", { "kind": "text", "value": "10.0.0.4" }]],
            }),
        ),
        (
            "edit_asset",
            serde_json::json!({
                "assetId": "asset:7f2c",
                "edits": [
                    { "field": "name", "value": "vm-db-02" },
                    { "field": "status", "value": "warn" },
                    { "field": "environment", "value": null },
                    { "field": "owner", "value": "Björn" },
                    { "field": "property", "key": "ip",
                      "value": { "kind": "text", "value": "10.0.0.9" } },
                    { "field": "property", "key": "os", "value": null },
                ],
            }),
        ),
        (
            "move_asset",
            serde_json::json!({ "assetId": "asset:7f2c", "newParentId": "asset:hel1" }),
        ),
        (
            "move_asset",
            serde_json::json!({ "assetId": "asset:7f2c", "newParentId": null }),
        ),
        (
            "delete_asset",
            serde_json::json!({ "assetId": "asset:7f2c" }),
        ),
        ("get_route", serde_json::json!({ "routeId": "route:9a1b" })),
        (
            "create_route",
            serde_json::json!({
                "assetId": "asset:traefik", "name": "Gitea",
                "url": "https://gitea.local/",
            }),
        ),
        (
            "create_route",
            serde_json::json!({
                "assetId": "asset:traefik", "name": "Gitea",
                "url": "https://gitea.local/", "targetId": "asset:7f2c",
                "visibility": "public",
                "properties": [["cert_expires", { "kind": "date", "value": "2026-12-01" }]],
            }),
        ),
        (
            "create_route",
            serde_json::json!({
                "assetId": "asset:traefik", "name": "Gitea",
                "url": "https://gitea.local/", "targetId": null, "visibility": null,
            }),
        ),
        (
            "edit_route",
            serde_json::json!({
                "routeId": "route:9a1b",
                "edits": [
                    { "field": "name", "value": "Gitea (tunnel)" },
                    { "field": "url", "value": "https://gitea.local/" },
                    { "field": "target", "value": null },
                    { "field": "visibility", "value": "internal" },
                    { "field": "property", "key": "cert_expires",
                      "value": { "kind": "date", "value": "2026-12-01" } },
                ],
            }),
        ),
        (
            "delete_route",
            serde_json::json!({ "routeId": "route:9a1b" }),
        ),
        (
            "preview_estate_import",
            serde_json::json!({ "file": ESTATE_FILE, "producer": ESTATE_FILE_PRODUCER }),
        ),
        (
            "apply_estate_import",
            serde_json::json!({ "file": ESTATE_FILE, "producer": ESTATE_FILE_PRODUCER }),
        ),
        // #509's produce, and **all three spellings of its landing**, because
        // that argument is where the second ruling of 2026-09-08 found a
        // collision: the argument absent is *nothing said yet*, `{parent:null}`
        // is *the top of the estate*, and `{parent:"asset:…"}` is *under this
        // asset*. Two of the three decoding to one value is the defect, and a
        // decode test is where the wire shape is held.
        (
            "produce_estate_file",
            serde_json::json!({ "producer": HCLOUD_PRODUCER }),
        ),
        (
            "produce_estate_file",
            serde_json::json!({
                "producer": HCLOUD_PRODUCER, "token": null, "landUnder": null,
            }),
        ),
        (
            "produce_estate_file",
            serde_json::json!({
                "producer": HCLOUD_PRODUCER,
                "token": "a-hetzner-token",
                "landUnder": { "parent": null },
            }),
        ),
        (
            "produce_estate_file",
            serde_json::json!({
                "producer": HCLOUD_PRODUCER,
                "landUnder": { "parent": "asset:hetzner-nbg1" },
            }),
        ),
        // #510's producer, over the same command. It takes neither of the two
        // optional arguments, so it appears with them absent -- which is the
        // shape the dialog sends -- and the arm that refuses a token sent to it
        // is `the_docker_importer_takes_no_credential_and_says_so` below,
        // where a lifecycle past bring-up lets the refusal be reached.
        (
            "produce_estate_file",
            serde_json::json!({ "producer": assets::DOCKER_PRODUCER }),
        ),
        ("monitoring_settings", serde_json::json!({})),
        (
            "set_monitoring_settings",
            serde_json::json!({
                "settings": { "sample_retention_days": 90, "response_time_warn_ms": 1500 },
            }),
        ),
        // #448's roster. No arguments at all: the tab is a destination of its
        // own and the estate is not scoped by the room the reader came from,
        // so there is nothing here for the second call an optional argument
        // would need.
        ("monitor_roster", serde_json::json!({})),
        // #444: an argument-free read, like `monitoring_settings` -- the whole
        // estate's open alerts, and the top strip's count is their number.
        ("open_alerts", serde_json::json!({})),
        // #446: the ack takes the monitor, not the alert row's id -- one
        // monitor has at most one open alert, and it is what the inbox item's
        // subject already is.
        ("ack_alert", serde_json::json!({ "monitorId": "kuma:7" })),
        ("unmonitored_assets", serde_json::json!({})),
        // #505's panel. One required argument and no optional one, so it
        // appears once: what breaks is a question about a named asset, and a
        // call without one is a question with no subject.
        (
            "depends_on_this",
            serde_json::json!({ "assetId": "asset:7f2c" }),
        ),
    ] {
        let rejection = invoke(cmd, args.clone()).expect_err("there is no pool yet");
        assert!(
            rejection.contains("not_ready"),
            "{cmd} did not reach its own body -- it is missing from the handler \
             list, or {args} does not decode: {rejection}"
        );
        assert!(
            !rejection.contains("state not managed"),
            "{cmd} declares managed state as an argument -- carry-over §10.6(a): \
             {rejection}"
        );
    }
}

/// The control for the loop above: without it, that loop would pass just as
/// happily against a harness that answered `not_ready` to anything at all.
///
/// A required argument left out is refused **by name**, before any body runs,
/// and an edit whose tag the union does not carry is refused too -- which is
/// the assertion that `field` really is the discriminator and not decoration.
#[test]
fn an_argument_the_mirror_spells_differently_never_arrives() {
    let missing = invoke("get_asset", serde_json::json!({})).expect_err("`assetId` is required");
    assert!(
        missing.contains("assetId") || missing.contains("asset_id"),
        "the refusal must name the missing argument: {missing}"
    );
    assert!(
        !missing.contains("not_ready"),
        "the body ran despite an incomplete argument list: {missing}"
    );

    let wrong_key = invoke(
        "move_asset",
        serde_json::json!({ "asset": "asset:7f2c", "newParentId": null }),
    )
    .expect_err("`asset` is not the argument's name");
    assert!(!wrong_key.contains("not_ready"), "{wrong_key}");

    let unknown_edit = invoke(
        "edit_asset",
        serde_json::json!({
            "assetId": "asset:7f2c",
            "edits": [{ "field": "monogram", "value": "VM" }],
        }),
    )
    .expect_err("`monogram` is not a field an edit can carry");
    assert!(!unknown_edit.contains("not_ready"), "{unknown_edit}");

    let unknown_kind = invoke(
        "edit_asset",
        serde_json::json!({
            "assetId": "asset:7f2c",
            "edits": [{ "field": "property", "key": "ip",
                        "value": { "kind": "secret", "value": "hunter2" } }],
        }),
    )
    .expect_err("`secret` is a property kind knobas deliberately does not carry");
    assert!(!unknown_kind.contains("not_ready"), "{unknown_kind}");
}

// ---------------------------------------------------------------------------
// The Monitors tab's roster (#448, spec #427 story 68)
// ---------------------------------------------------------------------------

/// A mirrored monitor carrying the payload #442's adapter actually writes.
///
/// The keys are `knobas_source_kuma::map::payload`'s, copied here rather than
/// imported because what these tests pin is that *this module* reads the shape
/// the adapter emits — an import would make the two agree by construction and
/// prove nothing about the read.
async fn kuma_monitor(
    pool: &PgPool,
    source: &str,
    key: &str,
    payload: serde_json::Value,
    web_url: Option<&str>,
) -> String {
    monitor_of(pool, source, key, payload, web_url, Some("kuma")).await
}

/// [`kuma_monitor`], of a source configured as `adapter_kind` -- whose
/// declarations say where a monitor keeps its reading (#1224) -- or of no
/// configured source at all.
async fn monitor_of(
    pool: &PgPool,
    source: &str,
    key: &str,
    payload: serde_json::Value,
    web_url: Option<&str>,
    adapter_kind: Option<&str>,
) -> String {
    if let Some(kind) = adapter_kind {
        sqlx::query(
            "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
             values ($1, $2, $1, 'http://localhost', 'pat')
             on conflict (id) do nothing",
        )
        .bind(source)
        .bind(kind)
        .execute(pool)
        .await
        .expect("the source row");
    }
    let id = format!("{source}:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,'monitor',$2)")
        .bind(&id)
        .bind(key)
        .execute(pool)
        .await
        .expect("the entity row");
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload, web_url)
         values ($1,$2,'monitor',$3,'',$4,$5)",
    )
    .bind(&id)
    .bind(source)
    .bind(key)
    .bind(&payload)
    .bind(web_url)
    .execute(pool)
    .await
    .expect("the mirror row");
    id
}

/// The roster by name, which is the order the tab draws it in.
fn names(roster: &[assets::MonitorRow]) -> Vec<&str> {
    roster.iter().map(|row| row.name.as_str()).collect()
}

fn row<'a>(roster: &'a [assets::MonitorRow], name: &str) -> &'a assets::MonitorRow {
    roster
        .iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("{name} is not on the roster: {:?}", names(roster)))
}

/// **A payload that says nothing reads as absence** (ADR-0007's interim
/// discipline, requirement 3: the failure direction is absence).
///
/// Every key drifted, of the wrong type, or blank. Nothing here may be
/// coerced: a `type` that is a number is not the string `"7"`, a `uptime` that
/// is an array carries no ratios, and a blank hostname is *nothing here*
/// rather than a target called the empty string.
#[tokio::test]
async fn a_drifted_payload_reads_as_absence_and_never_as_a_guess() {
    let pool = pool("monitors-roster-absence").await;
    kuma_monitor(
        &pool,
        "kuma",
        "drifted",
        serde_json::json!({
            "type": 7, "url": "", "hostname": "   ", "port": "8111", "address": "  ",
            "response_time_ms": "13", "uptime": ["1d", 1.0],
            "cert_days_remaining": "nine",
        }),
        None,
    )
    .await;

    let roster = assets::monitor_roster(&pool, &Registry::for_process(), true)
        .await
        .expect("the roster");
    let drifted = row(&roster, "drifted");
    assert_eq!(drifted.monitor_type, None, "a number is not a type");
    assert_eq!(drifted.target, None, "a blank address is nothing here");
    assert_eq!(drifted.response_time_ms, None, "a string is not a reading");
    assert!(drifted.uptime.is_empty(), "an array carries no windows");
    assert_eq!(drifted.cert_days_remaining, None);
    assert_eq!(drifted.state, None, "and no state was invented either");
}

/// The process registry with Uptime Kuma's monitor declared at other keys:
/// its status at `health` and its check type at `check` (#2364).
struct KumaSpelledElsewhere(Registry);

impl knobas_sync::scheduler::AdapterRegistry for KumaSpelledElsewhere {
    fn descriptors(&self) -> Vec<knobas_source::SourceDescriptor> {
        let mut templates = knobas_sync::scheduler::AdapterRegistry::descriptors(&self.0);
        for template in &mut templates {
            if template.adapter_kind == "kuma" {
                for paths in &mut template.payload_paths {
                    paths.status_name = vec![knobas_source::PayloadPath::of(["health"])];
                    paths.monitor_type = vec![knobas_source::PayloadPath::of(["check"])];
                }
            }
        }
        templates
    }

    fn build(
        &self,
        instance: knobas_source::instance::SourceInstance,
    ) -> Result<Box<dyn knobas_source::Source>, knobas_source::SourceError> {
        knobas_sync::scheduler::AdapterRegistry::build(&self.0, instance)
    }
}

/// **A roster row's state and type are read where the monitor kind declares
/// them** (#2364): with no sample to take the state from, the row shows the
/// declared status, and its type is the declared `monitor_type`, not Kuma's
/// `state` and `type` keys, which say the opposite here.
#[tokio::test]
async fn a_roster_row_reads_its_state_and_type_where_its_kind_declares_them() {
    let pool = pool("monitors-roster-declared").await;
    kuma_monitor(
        &pool,
        "kuma",
        "gitea",
        serde_json::json!({ "health": "down", "state": "up", "check": "ping", "type": "http" }),
        None,
    )
    .await;

    let roster =
        assets::monitor_roster(&pool, &KumaSpelledElsewhere(Registry::for_process()), true)
            .await
            .expect("the roster");
    let gitea = row(&roster, "gitea");
    assert_eq!(
        (gitea.state.as_deref(), gitea.monitor_type.as_deref()),
        (Some("down"), Some("ping"))
    );
}

/// The third op's spelling, and **what it addresses** (issue #453).
///
/// The same pin as the two above, plus the half they have no equivalent of: a
/// pause names a monitor the mirror already holds, and a create names a
/// container that is nowhere in the mirror at all. So the target is composed
/// rather than read, and both halves fail quietly if they drift -- an
/// identifier nothing draws, and a write `submit_write` would route at a source
/// that is not configured.
#[test]
fn the_pane_offers_the_create_the_spi_names_at_the_target_the_spi_spells() {
    assert_eq!(
        assets::CREATE_MONITOR,
        knobas_source::WriteOp::CreateMonitor {
            entity: knobas_source::monitor_target("kuma"),
            name: "gitea".to_owned(),
            url: "http://gitea:3000/api/healthz".to_owned(),
            kind: knobas_source::MonitorKind::Http,
        }
        .identifier()
    );
    assert_eq!(
        knobas_source::monitor_target("kuma-eu"),
        "kuma-eu:monitors",
        "a second source addresses its own, or a create reaches the wrong Kuma"
    );
}

// ---------------------------------------------------------------------------
// Depends on this (#505)
// ---------------------------------------------------------------------------

/// The real estate file, imported, and the panel's answer for one asset in it.
///
/// **The file plus drawn links**, which is the ticket's own witness: the estate
/// file is a tree and its routes and carries no `knobas.link` row at all, so
/// every relation these tests read is drawn here by hand. What comes from the
/// file is the shape the panel walks -- six levels from the estate root down
/// to a database inside a container, and six routes landing on containers --
/// and that is the half a made-up fixture could not supply (ADR-0013).
async fn imported(label: &str) -> PgPool {
    let pool = pool(label).await;
    assets::apply_import(&pool, ESTATE_FILE, ESTATE_FILE_PRODUCER)
        .await
        .expect("the estate file imports");
    pool
}

/// The panel's answer, as a reader sees it: `(id, relation)` per line, in
/// order.
///
/// The relation is carried through rather than dropped, because the two facts
/// this list is checked for -- *who* is on it and *why* -- are the two the
/// pane draws, and a test that read only the ids would pass on a walk that
/// labelled every line with the wrong word.
async fn breaks_with(pool: &PgPool, id: &str) -> Vec<(String, Option<String>)> {
    assets::depends_on_this(pool, id)
        .await
        .expect("the panel")
        .assets
        .into_iter()
        .map(|row| (row.asset.id, row.relation))
        .collect()
}

/// Held inside is broken with: the descendants, nearest first, each labelled
/// with no relation at all.
///
/// `CONTEXT.md`, **Depends on this**: *"its descendants, since they run inside
/// it"*. The subject is the WSL VM, which holds the deepest branch the real
/// file has -- Docker engine, twelve containers, and a database inside three of
/// them -- so "nearest first" is a claim with three levels under it rather than
/// one, and "by name within a step" is a claim over twelve siblings. (Until #634
/// the subject was the Hetzner TeamCity machine, decommissioned since; until
/// 2026-11-01, OrbStack's VM on the notebook.)
///
/// The relation is `null` on every line because the tree is a `parent_id`
/// field and not a link (ADR-0014); the panel reads that null as *inside*.
#[tokio::test]
async fn what_breaks_below_an_asset_is_everything_it_holds_nearest_first() {
    let pool = imported("depends-on-descendants").await;

    assert_eq!(
        breaks_with(&pool, "asset:wsl").await,
        vec![
            ("asset:wsl-docker".to_owned(), None),
            ("asset:knobas-confluence".to_owned(), None),
            ("asset:knobas-confluence-db".to_owned(), None),
            ("asset:knobas-docker-proxy".to_owned(), None),
            ("asset:knobas-docs-assets".to_owned(), None),
            ("asset:knobas-forgejo".to_owned(), None),
            ("asset:knobas-gitea".to_owned(), None),
            ("asset:knobas-https-front".to_owned(), None),
            ("asset:knobas-jira".to_owned(), None),
            ("asset:knobas-jira-db".to_owned(), None),
            ("asset:knobas-teamcity".to_owned(), None),
            ("asset:knobas-teamcity-agent".to_owned(), None),
            ("asset:knobas-uptime-kuma".to_owned(), None),
            ("asset:db-confluence".to_owned(), None),
            ("asset:db-jira".to_owned(), None),
            ("asset:db-teamcity".to_owned(), None),
        ]
    );

    let answer = assets::depends_on_this(&pool, "asset:wsl")
        .await
        .expect("the panel");
    // Story 54's other half: where each one sits, so a reader can tell two
    // containers of the same name apart. Outermost first, and excluding the
    // asset itself, which is `knobas.asset.path_text`'s own rule.
    assert_eq!(
        answer
            .assets
            .iter()
            .find(|row| row.asset.id == "asset:db-teamcity")
            .expect("the database inside the container")
            .path
            .as_deref(),
        Some(
            "knobas test estate / TEST-PC / Ubuntu 26.04 (WSL 2) / \
             Docker engine (WSL) / knobas-teamcity"
        )
    );
    // Nothing in the file lands on the VM itself -- every route in it lands on
    // a container -- and every one of those containers is on the list above,
    // so every route breaks with the VM (#1553). Listed beneath and not
    // counted: thirteen assets, six routes.
    let mut routes: Vec<&str> = answer.routes.iter().map(|r| r.id.as_str()).collect();
    routes.sort_unstable();
    assert_eq!(
        routes,
        vec![
            "route:compose-gitea",
            "route:notebook-confluence",
            "route:notebook-gitea",
            "route:notebook-jira",
            "route:notebook-kuma",
            "route:notebook-teamcity",
        ]
    );
    // In `ROUTES_TO`'s order, by name, which both readers render as they get
    // it. The expected order is asked of the same database rather than
    // written here: the names mix cases, and a cluster made before #2013
    // sorts them by its libc locale, which orders case differently on macOS
    // and Linux. The file lists them in another order, so a lost `order by`
    // shows here.
    let names: Vec<String> = answer.routes.iter().map(|r| r.name.clone()).collect();
    let by_name: Vec<String> =
        sqlx::query_scalar("select n from unnest($1::text[]) as n order by n")
            .bind(&names)
            .fetch_all(&pool)
            .await
            .expect("the names in the database's order");
    assert_eq!(names, by_name);
    assert_eq!(answer.assets.len(), 16);
}

/// A cycle in hand-drawn links is walked once and the read comes back.
///
/// Story 53. Three databases in a ring -- Jira's depends on TeamCity's,
/// Confluence's on Jira's, TeamCity's on Confluence's -- which nobody would
/// draw on purpose and which the model does nothing to prevent: `depends-on`
/// is an ordinary link and there is no acyclicity check on one.
///
/// Two claims, and the second is the one that matters: the walk **terminates**
/// (a test that hangs fails the gate by timing out), and the subject is not on
/// its own list, because the lap that comes back round finds it already
/// visited. A visited set that only stopped the *second* visit to a
/// non-subject asset would hang here.
#[tokio::test]
async fn a_cycle_is_walked_once_and_never_lists_the_asset_it_started_from() {
    let pool = imported("depends-on-cycle").await;
    link_as(&pool, "asset:db-jira", "asset:db-teamcity", "depends-on").await;
    link_as(&pool, "asset:db-confluence", "asset:db-jira", "depends-on").await;
    link_as(
        &pool,
        "asset:db-teamcity",
        "asset:db-confluence",
        "depends-on",
    )
    .await;

    assert_eq!(
        breaks_with(&pool, "asset:db-teamcity").await,
        vec![
            ("asset:db-jira".to_owned(), Some("depends-on".to_owned())),
            (
                "asset:db-confluence".to_owned(),
                Some("depends-on".to_owned())
            ),
        ]
    );
}

/// Four links at one asset that the panel is right to leave off it.
///
/// Each is a different way to be adjacent without breaking, and each would be
/// counted by a walk missing one clause of [`assets::depends_on_this`]:
///
/// * **the other direction** -- Gitea depends on the Docker proxy, so the
///   proxy going down breaks Gitea and not the other way about;
/// * **another relation** -- `blocks` is work's word and says nothing about
///   what runs where;
/// * **a proposal** -- nobody has confirmed it, and a blast radius drawn from
///   a guess is a guess;
/// * **an entity that is not an asset** -- a Jira ticket linked with the word
///   is still a ticket, and the pane's *Linked* panel is where it belongs.
///
/// The routes are asserted in the same breath, so that "the panel is empty" is
/// a claim about the walk rather than about a read that answered nothing at
/// all.
#[tokio::test]
async fn a_link_the_panel_does_not_walk_leaves_the_list_empty() {
    let pool = imported("depends-on-negatives").await;
    link_as(
        &pool,
        "asset:knobas-gitea",
        "asset:knobas-docker-proxy",
        "depends-on",
    )
    .await;
    link_as(&pool, "asset:wsl", "asset:knobas-gitea", "blocks").await;
    propose(
        &pool,
        "asset:knobas-uptime-kuma",
        "asset:knobas-gitea",
        "depends-on",
    )
    .await;
    sqlx::query(
        "insert into knobas.entity (id, kind, title) values ('jira:PAY-1','ticket','PAY-1')",
    )
    .execute(&pool)
    .await
    .expect("a mirrored ticket");
    link_as(&pool, "jira:PAY-1", "asset:knobas-gitea", "depends-on").await;

    let answer = assets::depends_on_this(&pool, "asset:knobas-gitea")
        .await
        .expect("the panel");
    assert!(
        answer.assets.is_empty(),
        "{:?}",
        answer
            .assets
            .iter()
            .map(|row| (&row.asset.id, &row.relation))
            .collect::<Vec<_>>()
    );
    // Exactly Gitea's two: the walk going the other way down the
    // `depends-on` link would bring the proxy, and with it anything landing
    // on the proxy, which is nothing -- so the asset list above is the half
    // of this that tells the directions apart.
    assert_eq!(answer.routes.len(), 2, "the two routes still land on Gitea");
}

// ---------------------------------------------------------------------------
// The hcloud importer (#509), at the seam its command is a shim over.
//
// WHAT THESE WITNESS AND WHAT THEY DO NOT. The Hetzner Cloud API is replaced
// here by a **recording** -- what `GET /v1/servers` really answered on
// 2026-09-08, trimmed to the fields the producer reads plus several it does not
// -- served in process by wiremock. That certifies **shape**: that the decode
// reads the JSON hcloud sends, that a field it has never heard of does not
// refuse the run, that the produced file validates as an estate file, that a
// server already in the tree matches by origin key, and that a new one lands
// under the chosen asset with its location as a property.
//
// It certifies nothing at all about the *live* system: a recording cannot go
// red when Hetzner changes its JSON. `just estate-live` is what witnesses that
// (ADR-0013; `crates/knobas-app/tests/estate_live.rs`), with a round trip over
// whatever the real project holds, and this comment says so rather than
// leaving a green suite to imply otherwise. The servers these tests match
// against are the recording's own three ([`RECORDED_SERVERS`]): since #634 the
// checked-in estate holds no server at all.
// ---------------------------------------------------------------------------

/// `GET /v1/servers`, as the real API answered on 2026-09-08.
///
/// Kept whole enough to be a recording rather than a hand-made shape: the three
/// servers carry `status`, `created`, `locked`, `primary_disk_size`, `ipv6` and
/// a `firewalls` list that this producer reads none of, which is what makes
/// [`a_field_this_build_has_never_heard_of_does_not_refuse_the_run`] a test of
/// the decode rather than of a fixture written to pass it.
const HCLOUD_SERVERS: &str = include_str!("support/hcloud-servers.json");

/// The token the fake below accepts, and nothing this build could reach a real
/// Hetzner with.
const HCLOUD_TOKEN: &str = "recorded-for-the-shape-battery";

/// An hcloud answering the recording, in process.
///
/// The **whole** URL shape is matched -- the path and the bearer token -- so a
/// producer that asked the wrong path or forgot the credential gets a 404 from
/// wiremock rather than the answer it wanted.
async fn spawn_mock_hcloud(body: &str) -> wiremock::MockServer {
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, ResponseTemplate};

    let server = wiremock::MockServer::builder().start().await;
    Mock::given(method("GET"))
        .and(path("/v1/servers"))
        .and(header("authorization", format!("Bearer {HCLOUD_TOKEN}")))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body.to_owned(), "application/json"))
        .mount(&server)
        .await;
    server
}

/// A client pointed at `server` -- **the command's own constructor**, with the
/// one thing a test may move: where it points.
///
/// `assets::hcloud::client` is that constructor and the base URL is its only
/// argument beside the token, so this suite drives the client
/// `produce_estate_file` drives, under the timeouts, the limiter, the retry
/// budget and the fault mapping it drives it under. A `HttpConfig` built here
/// would be a suite certifying a client nothing ships (#509, part 4c of the
/// deputy's ruling of 2026-09-08).
fn hcloud_client(server: &wiremock::MockServer) -> knobas_http::HttpClient {
    assets::hcloud::client(&format!("{}/v1", server.uri()), HCLOUD_TOKEN)
        .expect("a client onto the fake hcloud")
}

/// **Every server the token sees is already in the tree, and nothing changes.**
///
/// The recorded half of `just estate-live`'s third criterion, and the strongest
/// thing this suite can say without a network: the produced file's ids are
/// `asset:hcloud-<id>` and none of them is in the estate, so every entry is
/// matched by its **origin key** (#508) and previews under the tree's own id.
///
/// *No changes* is the part that pins the property **spellings**: the producer
/// writes `hcloud_id`, `server_type`, `os`, `location`, `ip` and one property
/// per label, and every one of them has to be the key the recorded servers
/// carry, with the value they carry -- the keys `estate.json` gave them until
/// #634. A producer that wrote `image` where the estate wrote `os`, or a number
/// where it wrote text, would land in *Would change* -- so this is the
/// assertion the two vocabularies are held together by. (Live, the same
/// question is the round trip in `just estate-live`: the importer has to read
/// back what it wrote.)
#[tokio::test]
async fn every_recorded_server_is_already_in_the_tree_and_nothing_would_change() {
    let hcloud = spawn_mock_hcloud(HCLOUD_SERVERS).await;
    let pool = pool("hcloud-known").await;
    with_recorded_servers(&pool).await;

    let produced = assets::hcloud::produce(&pool, &hcloud_client(&hcloud), None)
        .await
        .expect("the producer runs");
    let assets::Produced::Ready {
        file,
        new_servers,
        skipped,
    } = produced
    else {
        panic!("every recorded server is in the estate, so nothing is owed: {produced:?}");
    };
    assert!(
        new_servers.is_empty(),
        "these three are the recorded servers: {new_servers:?}"
    );
    assert!(
        skipped.is_empty(),
        "hcloud skips nothing: one token either sees a server or does not know \
         it exists, so there is never anything it knew of and could not read"
    );

    let preview = assets::preview_import(&pool, &file, HCLOUD_PRODUCER)
        .await
        .expect("the produced file previews");
    assert_eq!(preview.new, Vec::new(), "nothing in it is new");
    assert_eq!(
        preview
            .changes
            .iter()
            .map(|change| (
                change.id.clone(),
                change
                    .properties
                    .iter()
                    .map(|property| property.key.clone())
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>(),
        Vec::new(),
        "nothing already in the tree would change"
    );
    assert_eq!(
        preview.known.len(),
        3,
        "the three servers, under the tree's ids"
    );
    let mut known: Vec<&str> = preview
        .known
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    known.sort_unstable();
    assert_eq!(
        known,
        [
            "asset:hetzner-confluence",
            "asset:hetzner-jira",
            "asset:hetzner-teamcity"
        ],
        "each entry previews under the id the estate holds it by, not its own"
    );
}

/// **A field this build has never heard of does not refuse the run.**
///
/// hcloud grows fields on its own schedule and knobas is not its reviewer. The
/// estate file knobas *writes* is `deny_unknown_fields`, and this is the other
/// side of that rule stated where it belongs: a closed vocabulary is right for
/// a file somebody types by hand and wrong for a foreign API's answer.
#[tokio::test]
async fn a_field_this_build_has_never_heard_of_does_not_refuse_the_run() {
    let mut recorded: serde_json::Value = serde_json::from_str(HCLOUD_SERVERS).unwrap();
    recorded["servers"][0]["quantum_placement_zone"] = serde_json::json!({ "name": "nbg1-q" });
    recorded["meta"]["pagination"]["a_field_from_the_future"] = serde_json::json!(7);
    let hcloud = spawn_mock_hcloud(&recorded.to_string()).await;
    let pool = pool("hcloud-unknown-field").await;
    with_recorded_servers(&pool).await;

    let produced = assets::hcloud::produce(&pool, &hcloud_client(&hcloud), None)
        .await
        .expect("a field nobody declared is not a refusal");
    let assets::Produced::Ready { file, .. } = produced else {
        panic!("the estate holds all three servers");
    };
    assert!(
        !file.contains("quantum_placement_zone"),
        "and it is dropped rather than carried into the estate file"
    );
}

/// **A token the far end refuses is `unauthorized`, and no file comes back.**
///
/// The one fault a person can act on (ADR-0004), and it has to arrive as
/// itself: an importer's refusal read as `internal` is a reader told to file a
/// bug about a token they can re-enter.
#[tokio::test]
async fn a_refused_token_is_unauthorized_and_not_an_internal_fault() {
    let hcloud = wiremock::MockServer::builder().start().await;
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .respond_with(wiremock::ResponseTemplate::new(401).set_body_string(
            r#"{"error":{"code":"unauthorized","message":"unable to authenticate"}}"#,
        ))
        .mount(&hcloud)
        .await;
    let pool = pool("hcloud-refused").await;
    with_recorded_servers(&pool).await;

    let refused = assets::hcloud::produce(&pool, &hcloud_client(&hcloud), None)
        .await
        .expect_err("a 401 is a refusal");
    assert_eq!(code(&refused), IpcErrorCode::Unauthorized);
    assert!(
        refused.source_id.is_none(),
        "an importer is not a source, so there is no source for the shell to \
         send anybody to (ADR-0015): {refused:?}"
    );
}

// ---------------------------------------------------------------------------
// The Docker host importer (#510), at the seam its command is a shim over.
//
// WHAT THESE WITNESS AND WHAT THEY DO NOT. The docker CLI is replaced here by a
// **stub executable** the test writes: a shell script that records the argument
// vector it was given, one argument per line, and answers with a recorded
// `docker ps --format json` for the context it was asked about. That certifies
// the parse, the argument rule, the type filter, the landing and the refusals,
// and it can never go red when docker changes its output or when a context
// stops resolving.
//
// It certifies nothing at all about the four real engines: that they answer in
// this shape, and that the `docker_context` and `container_name` values in
// `testenv/estate.json` are the ones those engines really hold, is
// witnessed by `just estate-live` and by nothing here (ADR-0013;
// `crates/knobas-app/tests/estate_live.rs`).
//
// **They are `#[cfg(unix)]`**, `tests/it/checkout_ipc.rs`' stub's arrangement and
// for its reason: the stub is a `#!/bin/sh` script made executable through
// `PermissionsExt`, which does not compile on Windows. On Windows this
// criterion is unwitnessed, and this comment says so rather than a green run
// implying otherwise.
// ---------------------------------------------------------------------------

/// One `docker ps --format json` answer, as the CLI on this machine wrote it.
///
/// Kept whole rather than trimmed to `Names`: the two containers carry `ID`,
/// `Image`, `State`, `Status`, `Ports` and the compose labels, none of which
/// this producer reads, which is what makes
/// [`a_column_this_build_has_never_read_does_not_refuse_the_run`] a test of the
/// decode rather than of a fixture written to pass it. The `Image` values are
/// the measured ones and they disagree on purpose: a reference on the local
/// engine, an image **id** on the ssh one, which is why `image` is not a
/// property this producer writes.
const DOCKER_PS_ORBSTACK: &str = concat!(
    r#"{"Command":"\"/usr/bin/entrypoint…\"","CreatedAt":"2026-09-06 10:53:29 +0200 CEST","#,
    r#""ID":"3cb4f18ace38","Image":"gitea/gitea","#,
    r#""Labels":"com.docker.compose.service=gitea,com.docker.compose.project=knobas-testenv","#,
    r#""LocalVolumes":"1","Names":"knobas-gitea","Networks":"knobas-testenv_default","#,
    r#""Ports":"22/tcp, 127.0.0.1:3000->3000/tcp","RunningFor":"46 hours ago","#,
    r#""Size":"0B","State":"running","Status":"Up 19 hours (healthy)"}"#,
    "\n",
    r#"{"ID":"215ec0488ae7","Image":"louislam/uptime-kuma","Names":"knobas-uptime-kuma","#,
    r#""State":"running","Status":"Up 19 hours (healthy)"}"#,
    "\n",
);

/// The same for the TeamCity server's context as it was recorded on 2026-09-08,
/// on the Hetzner server's ssh context: an image **id** where the local engine
/// had a reference. Since 2026-11-01 those two containers run on the WSL box's
/// engine and the stub serves these lines under `wsl`; the producer reads
/// the name and nothing else, so where a line was recorded changes nothing
/// it writes.
const DOCKER_PS_TEAMCITY: &str = concat!(
    r#"{"ID":"e34446c9dbf8","Image":"e34446c9dbf8","Names":"knobas-teamcity-agent","State":"running"}"#,
    "\n",
    r#"{"ID":"30267c7f633a","Image":"30267c7f633a","Names":"knobas-teamcity","#,
    r#""Ports":"127.0.0.1:8111->8111/tcp","State":"running"}"#,
    "\n",
);

/// A docker that answers the recordings, and writes down what it was asked.
///
/// One file per context, named after it, so the stub's own lookup is `$2` --
/// which is where the *shape* of the argument vector is checked a second time
/// and from the other side: a producer that put the context anywhere else in
/// the list gets *no context named `ps`* rather than an answer.
///
/// One argument per line in `argv`, `tests/it/checkout_ipc.rs`' rule: the count is
/// half of what is under test, and a space-joined line could not tell one
/// argument holding a space from two arguments.
#[cfg(unix)]
fn stub_docker(dir: &std::path::Path, answers: &[(&str, &str)]) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;

    for (context, answer) in answers {
        std::fs::write(dir.join(format!("{context}.json")), answer).unwrap();
    }
    let stub = dir.join("docker");
    std::fs::write(
        &stub,
        format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$@\" >> '{dir}/argv'\n\
             printf -- '--\\n' >> '{dir}/argv'\n\
             answer='{dir}/'\"$2\"'.json'\n\
             if [ ! -f \"$answer\" ]; then\n\
             \x20 echo \"docker: no context named $2\" >&2\n\
             \x20 exit 1\n\
             fi\n\
             cat \"$answer\"\n",
            dir = dir.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    stub
}

/// Every argument vector the stub was given, one run per inner list.
#[cfg(unix)]
fn recorded_argv(dir: &std::path::Path) -> Vec<Vec<String>> {
    let recorded = std::fs::read_to_string(dir.join("argv")).unwrap_or_default();
    let mut runs = Vec::new();
    let mut one = Vec::new();
    for line in recorded.lines() {
        if line == "--" {
            runs.push(std::mem::take(&mut one));
        } else {
            one.push(line.to_owned());
        }
    }
    runs
}

/// The produced file's entries, as `(id, parent, properties)`.
#[cfg(unix)]
fn produced_entries(file: &str) -> Vec<(String, Option<String>, serde_json::Value)> {
    let parsed: serde_json::Value = serde_json::from_str(file).expect("the produced file is JSON");
    parsed["assets"]
        .as_array()
        .expect("a list of assets")
        .iter()
        .map(|entry| {
            (
                entry["id"].as_str().unwrap().to_owned(),
                entry
                    .get("parent")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                entry["properties"].clone(),
            )
        })
        .collect()
}

/// **Every recorded container is already in the tree, and nothing would
/// change.**
///
/// The recorded half of `just estate-live`'s Docker criterion, and the
/// strongest thing this suite can say without the real engine: the produced
/// ids are `asset:docker-<context>/<name>` and none of them is in the estate,
/// so every entry is matched by its **origin key** -- the context and the name,
/// both properties (#508's mechanism, #510's values) -- and previews under the
/// tree's own id.
///
/// *No changes* is what pins the property **spellings**: this producer writes
/// `docker_context` and `container_name`, and both have to be the keys
/// `estate.json` carries with the values it carries. A producer that also wrote
/// `image` would land containers in *would change* with an image id, which is
/// the measurement `assets::docker`'s header records.
///
/// **The type filter is not under test here any more.** Until 2026-11-01 the
/// estate's OrbStack VM carried `docker_context` as well as its engine (and
/// until #634 the three Hetzner servers did); the WSL VM does not, so the
/// filter's witness is
/// [`a_new_container_lands_under_its_engine_and_an_engine_with_no_context_is_named`],
/// whose hand-built VM carries the engine's context.
#[cfg(unix)]
#[tokio::test]
async fn every_recorded_container_is_already_in_the_tree_and_nothing_would_change() {
    let dir = tempfile::tempdir().expect("a directory for the stub");
    let stub = stub_docker(
        dir.path(),
        &[(
            "wsl",
            [
                DOCKER_PS_ORBSTACK,
                "{\"Names\":\"knobas-docker-proxy\"}\n",
                DOCKER_PS_TEAMCITY,
                "{\"Names\":\"knobas-jira\"}\n{\"Names\":\"knobas-jira-db\"}\n",
                "{\"Names\":\"knobas-confluence\"}\n{\"Names\":\"knobas-confluence-db\"}\n",
            ]
            .concat()
            .as_str(),
        )],
    );
    let pool = imported("docker-known").await;

    let produced = assets::docker::produce(&pool, &assets::docker::cli(&stub))
        .await
        .expect("the docker importer runs against the stub");
    let assets::Produced::Ready {
        file,
        new_servers,
        skipped,
    } = produced
    else {
        panic!(
            "the Docker importer asked for something. It has no credential and \
             no landing question, so neither state is reachable: {produced:?}"
        );
    };
    assert!(
        new_servers.is_empty(),
        "these containers are not in `testenv/estate.json` under their \
         context and name: {new_servers:?}"
    );
    assert!(
        skipped.is_empty(),
        "every container engine in the checked-in estate carries a \
         `docker_context`, so nothing is skipped: {skipped:?}"
    );

    // One spawn per engine, and the whole argument vector each time.
    assert_eq!(
        recorded_argv(dir.path()),
        [vec!["--context", "wsl", "ps", "--format", "json"]],
        "one read per engine, each under the context that engine's property \
         names and nothing else substituted (ADR-0016)"
    );

    let preview = assets::preview_import(&pool, &file, assets::DOCKER_PRODUCER)
        .await
        .expect("the produced file previews");
    assert!(
        preview.new.is_empty(),
        "the preview calls these new: {:?}",
        preview
            .new
            .iter()
            .map(|entry| (&entry.id, &entry.name))
            .collect::<Vec<_>>()
    );
    assert!(
        preview.changes.is_empty(),
        "the stubbed docker and `testenv/estate.json` disagree: {:?}",
        preview
            .changes
            .iter()
            .map(|change| (
                change.id.clone(),
                change
                    .properties
                    .iter()
                    .map(|property| (property.key.clone(), property.to.clone()))
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>()
    );

    let mut known: Vec<&str> = preview
        .known
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    known.sort_unstable();
    assert_eq!(
        known,
        [
            "asset:knobas-confluence",
            "asset:knobas-confluence-db",
            "asset:knobas-docker-proxy",
            "asset:knobas-gitea",
            "asset:knobas-jira",
            "asset:knobas-jira-db",
            "asset:knobas-teamcity",
            "asset:knobas-teamcity-agent",
            "asset:knobas-uptime-kuma",
        ],
        "each under the id the estate gives it, which is what says the origin \
         key matched rather than the file's invented id being lucky"
    );
}

/// **A recreated container -- new id, same name -- is the same asset.**
///
/// Story 67's whole reason, at the seam that answers it: the same context
/// answers twice, with every container id changed and nothing else. The
/// produced file has to be **byte-identical**, because the id is read by
/// nothing, and both previews land in *already in the tree*.
///
/// Asserting the file rather than a parsed field is deliberate: it is the
/// strongest form of *the id changed nothing*, and a producer that put the
/// container id into a property would fail it whichever property it chose.
#[cfg(unix)]
#[tokio::test]
async fn a_recreated_container_keeps_its_asset() {
    let before = "{\"ID\":\"3cb4f18ace38\",\"Names\":\"knobas-gitea\",\"State\":\"running\"}\n\
                  {\"ID\":\"215ec0488ae7\",\"Names\":\"knobas-uptime-kuma\",\"State\":\"running\"}\n";
    let after = "{\"ID\":\"a1a1a1a1a1a1\",\"Names\":\"knobas-gitea\",\"State\":\"running\"}\n\
                 {\"ID\":\"b2b2b2b2b2b2\",\"Names\":\"knobas-uptime-kuma\",\"State\":\"running\"}\n";
    let pool = imported("docker-recreated").await;

    let mut files = Vec::new();
    for answer in [before, after] {
        let dir = tempfile::tempdir().expect("a directory for the stub");
        // The one context the checked-in estate names answers, because a
        // missing one is a refusal for the whole run and this test is about
        // something else.
        let stub = stub_docker(dir.path(), &[("wsl", answer)]);
        let assets::Produced::Ready { file, .. } =
            assets::docker::produce(&pool, &assets::docker::cli(&stub))
                .await
                .expect("the docker importer runs")
        else {
            panic!("the Docker importer asks nothing");
        };
        let preview = assets::preview_import(&pool, &file, assets::DOCKER_PRODUCER)
            .await
            .expect("the produced file previews");
        assert!(
            preview.new.is_empty() && preview.changes.is_empty(),
            "a container whose id changed is the same container: {preview:?}"
        );
        files.push(file);
    }
    assert_eq!(
        files[0], files[1],
        "the container ids changed and the produced file did not, because this \
         producer never reads one (`CONTEXT.md`, Origin key)"
    );
}

/// **A new container lands under the engine whose context found it**, and an
/// engine with no `docker_context` is skipped and named.
///
/// Both halves of story 68 in one run, because they are one arrangement: the
/// parent is not a question anybody is asked, it is the engine the context was
/// read off -- so an engine with no context contributes no containers *and* has
/// no way to say so except by being named in the answer.
#[cfg(unix)]
#[tokio::test]
async fn a_new_container_lands_under_its_engine_and_an_engine_with_no_context_is_named() {
    let pool = pool("docker-landing").await;
    // Two engines, one with a context and one without -- the shape
    // `testenv/estate.json` had before this ticket, where the engine's
    // property was on the VM above it. The VM carries the engine's context
    // as well, as OrbStack's did until 2026-11-01: that is the witness of the
    // engine-type filter, since a producer that read every asset carrying the
    // property would read `box` twice and refuse two assets naming one
    // context, or spawn it twice, and the argument vector below says once.
    assets::apply_import(
        &pool,
        r#"{"version":1,"name":"two engines","assets":[
             {"id":"asset:box","type":"vm","name":"a box",
              "properties":{"docker_context":"box"}},
             {"id":"asset:engine","type":"container_engine","name":"Docker engine (box)",
              "parent":"asset:box","properties":{"docker_context":"box"}},
             {"id":"asset:silent","type":"container_engine","name":"Docker engine (nameless)",
              "parent":"asset:box"}],
           "routes":[]}"#,
        ESTATE_FILE_PRODUCER,
    )
    .await
    .expect("the two-engine estate imports");

    let dir = tempfile::tempdir().expect("a directory for the stub");
    let stub = stub_docker(dir.path(), &[("box", "{\"Names\":\"a-container\"}\n")]);
    let assets::Produced::Ready {
        file,
        new_servers,
        skipped,
    } = assets::docker::produce(&pool, &assets::docker::cli(&stub))
        .await
        .expect("the docker importer runs")
    else {
        panic!("the Docker importer asks nothing");
    };

    assert_eq!(new_servers, ["a-container"]);
    assert_eq!(
        skipped,
        ["Docker engine (nameless)"],
        "an engine with no `docker_context` is not read, and the answer says \
         which one -- the file cannot tell that apart from an engine holding \
         nothing"
    );
    assert_eq!(
        recorded_argv(dir.path()),
        [vec!["--context", "box", "ps", "--format", "json"]],
        "the engine with no context is not spawned under a guessed one"
    );
    assert_eq!(
        produced_entries(&file),
        [(
            "asset:docker-box/a-container".to_owned(),
            Some("asset:engine".to_owned()),
            serde_json::json!({ "docker_context": "box", "container_name": "a-container" })
        )],
        "the parent is the engine the context was read off, which is why Docker \
         has no *land under* question (spec #491, story 68)"
    );

    // And it applies: the container is created under that engine, **with both
    // halves of its origin key on the asset** and not only in the file. The
    // second half is the one worth reading -- a producer that wrote the
    // properties and an apply that dropped them would pass every assertion
    // above, and the next import would then match nothing and make a second
    // copy of every container.
    assets::apply_import(&pool, &file, assets::DOCKER_PRODUCER)
        .await
        .expect("the produced file applies");
    let held: Vec<String> = assets::tree(&pool, Some("asset:engine"))
        .await
        .expect("the engine's column")
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert_eq!(held, ["a-container"]);

    let stored = assets::get(&pool, "asset:docker-box/a-container")
        .await
        .expect("the container the import created");
    assert_eq!(stored.asset.parent_id.as_deref(), Some("asset:engine"));
    let mut bag: Vec<(&str, &PropertyValue)> = stored
        .properties
        .iter()
        .filter_map(|property| Some((property.key.as_str(), property.value.as_ref()?)))
        .collect();
    bag.sort_by_key(|(key, _)| *key);
    assert_eq!(
        bag,
        [
            ("container_name", &text("a-container")),
            ("docker_context", &text("box")),
        ],
        "both halves of the origin key are on the asset, not only in the file"
    );
}

/// **A column this build has never read does not refuse the run**, and a line
/// that is not a container does.
///
/// The first half is the recording's job: `docker ps --format json` grows
/// columns on docker's schedule, and a producer that refused an unknown one
/// would break on an upgrade nobody made for it. The second is the opposite
/// direction and matters more: a line this parse cannot read is a **container
/// missing from the file**, which previews as nothing at all.
#[cfg(unix)]
#[tokio::test]
async fn a_column_this_build_has_never_read_does_not_refuse_the_run() {
    let pool = imported("docker-unknown-column").await;
    let dir = tempfile::tempdir().expect("a directory for the stub");
    // Every column the real CLI wrote on 2026-09-08, plus one it has never
    // written, on a container the estate holds.
    let stub = stub_docker(
        dir.path(),
        &[(
            "wsl",
            concat!(
                r#"{"Names":"knobas-gitea","ID":"3cb4f18ace38","Image":"gitea/gitea","#,
                r#""Platform":null,"Size":"0B","Mounts":"knobas-testenv…","#,
                r#""SomeColumnDockerHasNotShippedYet":{"nested":true}}"#,
                "\n"
            ),
        )],
    );
    let assets::Produced::Ready { file, .. } =
        assets::docker::produce(&pool, &assets::docker::cli(&stub))
            .await
            .expect("an unknown column is not a refusal")
    else {
        panic!("the Docker importer asks nothing");
    };
    assert_eq!(
        produced_entries(&file)
            .into_iter()
            .map(|(id, _, _)| id)
            .collect::<Vec<_>>(),
        ["asset:docker-wsl/knobas-gitea"]
    );

    // The other direction: a line that is not a container object.
    let dir = tempfile::tempdir().expect("a directory for the stub");
    let stub = stub_docker(
        dir.path(),
        &[("wsl", "docker: 'ps' is not a docker command.\n")],
    );
    let refused = assets::docker::produce(&pool, &assets::docker::cli(&stub))
        .await
        .expect_err("a line that is not a container");
    assert_eq!(code(&refused), IpcErrorCode::Internal);
    assert!(
        refused.message.contains("is not a docker command"),
        "the refusal quotes the line it could not read: {refused:?}"
    );
}

/// **A context that cannot be read is a refusal, not a gap in the file.**
///
/// The two are one sentence from opposite sides: a file that quietly omitted
/// one engine's containers would preview as *nothing to say about them*, which
/// is indistinguishable from an engine holding nothing -- and the containers
/// that engine really holds would stay unimported with no line anywhere saying
/// why. `unreachable` and not `internal`: the docker CLI ran and the engine did
/// not answer, which is a thing a person goes and fixes.
#[cfg(unix)]
#[tokio::test]
async fn a_context_this_machine_cannot_read_refuses_the_whole_run() {
    let pool = imported("docker-unreachable").await;
    // A second engine beside the WSL box's, under a context this machine does
    // not have -- the shape the estate had until #634, when three Hetzner
    // engines sat beside OrbStack's.
    assets::apply_import(
        &pool,
        r#"{"version":1,"name":"a second engine","assets":[
             {"id":"asset:elsewhere-docker","type":"container_engine",
              "name":"Docker engine (elsewhere)","parent":"asset:notebook",
              "properties":{"docker_context":"knobas-elsewhere"}}],
           "routes":[]}"#,
        ESTATE_FILE_PRODUCER,
    )
    .await
    .expect("a second engine");
    let dir = tempfile::tempdir().expect("a directory for the stub");
    // Only one of the two contexts answers.
    let stub = stub_docker(dir.path(), &[("wsl", DOCKER_PS_ORBSTACK)]);

    let refused = assets::docker::produce(&pool, &assets::docker::cli(&stub))
        .await
        .expect_err("a context the stub does not have");
    assert_eq!(code(&refused), IpcErrorCode::Unreachable);
    assert!(
        refused.message.contains("no context named knobas-"),
        "the refusal carries docker's own stderr, which is what names the \
         context: {refused:?}"
    );
    assert!(
        refused.source_id.is_none(),
        "an importer is not a source (ADR-0015): {refused:?}"
    );

    // And a docker that is not there at all is the same refusal, because from
    // this importer's side it is the same fact: the engine was not read.
    let missing = assets::docker::produce(
        &pool,
        &assets::docker::cli(dir.path().join("no-docker-here")),
    )
    .await
    .expect_err("a docker that is not on the PATH");
    assert_eq!(code(&missing), IpcErrorCode::Unreachable);
}

/// **The context reaches docker verbatim and as one argument** (ADR-0016).
///
/// A property holding shell metacharacters is passed to the program as a single
/// element of its argument vector -- there is no shell between the two -- so the
/// worst a mistyped or hostile property can do is name a context docker does
/// not have. Read back off the stub's own record rather than off the code that
/// built it, which is what makes this a statement about the spawn.
#[cfg(unix)]
#[tokio::test]
async fn the_context_property_reaches_docker_as_one_argument() {
    let hostile = "; touch /tmp/knobas-should-not-exist #";
    let pool = pool("docker-argument-rule").await;
    assets::apply_import(
        &pool,
        &format!(
            r#"{{"version":1,"name":"one engine","assets":[
                 {{"id":"asset:engine","type":"container_engine","name":"Docker engine",
                   "properties":{{"docker_context":{}}}}}],
               "routes":[]}}"#,
            serde_json::Value::from(hostile)
        ),
        ESTATE_FILE_PRODUCER,
    )
    .await
    .expect("an engine whose context is hostile");

    let dir = tempfile::tempdir().expect("a directory for the stub");
    let stub = stub_docker(dir.path(), &[]);
    let touched = dir.path().join("knobas-should-not-exist");
    assets::docker::produce(&pool, &assets::docker::cli(&stub))
        .await
        .expect_err("docker has no context by that name");

    // The effect, not only the record: the `touch` in that property did not
    // run, because nothing between the property and the program interprets it.
    assert!(
        !touched.exists() && !std::path::Path::new("/tmp/knobas-should-not-exist").exists(),
        "the context was interpreted by a shell somewhere"
    );
    assert_eq!(
        recorded_argv(dir.path()),
        [vec!["--context", hostile, "ps", "--format", "json"]],
        "the property is one argument, verbatim, and nothing else in the list \
         moved"
    );
}

/// **Two engines naming one docker context is refused by name**, and an engine
/// that is not a container engine is not read at all.
///
/// Both are the same failure seen twice: a context read twice emits two entries
/// with one origin key, and the Import refuses *that file* as describing one
/// asset twice -- a refusal about the file rather than about the read that made
/// it, and pointing at the wrong place. The estate's own `vm` assets carry
/// `docker_context` beside their engines, so without the type filter this is
/// the state every run of the real estate would be in.
#[cfg(unix)]
#[tokio::test]
async fn one_context_is_read_once_and_only_a_container_engine_is_read_at_all() {
    let dir = tempfile::tempdir().expect("a directory for the stub");
    let stub = stub_docker(dir.path(), &[("box", "{\"Names\":\"a-container\"}\n")]);

    // The estate's own shape: a `vm` carrying the context, and the engine on it
    // carrying the same one. Only the engine is read.
    let one_context = pool("docker-one-context").await;
    assets::apply_import(
        &one_context,
        r#"{"version":1,"name":"a vm and its engine","assets":[
             {"id":"asset:box","type":"vm","name":"a box","properties":{"docker_context":"box"}},
             {"id":"asset:engine","type":"container_engine","name":"Docker engine (box)",
              "parent":"asset:box","properties":{"docker_context":"box"}}],
           "routes":[]}"#,
        ESTATE_FILE_PRODUCER,
    )
    .await
    .expect("the estate imports");
    assets::docker::produce(&one_context, &assets::docker::cli(&stub))
        .await
        .expect("the vm's copy of the context is not a second engine");
    assert_eq!(
        recorded_argv(dir.path()).len(),
        1,
        "the `vm` carrying the same `docker_context` is not a container engine \
         and is not read"
    );

    // Two engines naming one context, which is a broken estate and is said so.
    let two_engines = pool("docker-two-engines").await;
    assets::apply_import(
        &two_engines,
        r#"{"version":1,"name":"two engines, one context","assets":[
             {"id":"asset:first","type":"container_engine","name":"first",
              "properties":{"docker_context":"box"}},
             {"id":"asset:second","type":"container_engine","name":"second",
              "properties":{"docker_context":"box"}}],
           "routes":[]}"#,
        ESTATE_FILE_PRODUCER,
    )
    .await
    .expect("the estate imports");
    let refused = assets::docker::produce(&two_engines, &assets::docker::cli(&stub))
        .await
        .expect_err("one context on two engines");
    assert_eq!(code(&refused), IpcErrorCode::Invalid);
    for named in ["asset:first", "asset:second", "box"] {
        assert!(
            refused.message.contains(named),
            "the refusal names {named}: {refused:?}"
        );
    }
}

/// **A token sent to the Docker importer is refused by name, at the command.**
///
/// The one behaviour of `produce_estate_file`'s Docker arm that can be reached
/// without a docker on the far end, and the arm's only witness above
/// `assets::docker::produce`: the dispatch happened, the estate-file producer's
/// refusal is not what came back, and the credential was refused rather than
/// written under an account nothing would ever read (ADR-0015 -- an importer's
/// keychain namespace is its own, and this importer has nothing to put in it).
///
/// The pool is **unreachable**, which is what makes this a statement about
/// order: the refusal is reached before anything queries, so a guard that ran
/// after the first read would surface a connection error instead of this
/// sentence. `tests/it/ipc.rs`' `demo_load_is_refused_outside_the_demo_profile`
/// is the same arrangement.
#[test]
fn the_docker_importer_takes_no_credential_and_says_so() {
    let lifecycle = knobas_app::Lifecycle::new();
    lifecycle.install(knobas_app::AppState::over_pool(
        tauri::async_runtime::block_on(async {
            sqlx::postgres::PgPoolOptions::new()
                .acquire_timeout(std::time::Duration::from_secs(1))
                .connect_lazy("postgres://knobas@127.0.0.1:1/knobas")
                .expect("a lazy pool needs no server")
        }),
    ));
    lifecycle.set(knobas_app::DbState::Ready);

    let rejection = invoke_over(
        "produce_estate_file",
        serde_json::json!({ "producer": assets::DOCKER_PRODUCER, "token": "a-token" }),
        lifecycle,
    )
    .expect_err("the Docker importer has nowhere to put a token");
    assert!(
        rejection.contains("invalid"),
        "the refusal carries IpcErrorCode::Invalid: {rejection}"
    );
    for named in ["no credential", "docker CLI"] {
        assert!(
            rejection.contains(named),
            "the refusal says {named:?}, so a reader knows why the field is not \
             wanted rather than that something went wrong: {rejection}"
        );
    }
    assert!(
        !rejection.contains("not_ready") && !rejection.contains("state not managed"),
        "the command never reached its Docker arm, so this proves nothing: {rejection}"
    );
}
