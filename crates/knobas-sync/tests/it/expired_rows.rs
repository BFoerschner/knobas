//! An expired item's rows are deleted behind the run that expired it (#3138,
//! ADR-0068): all of them, in batches, and only where nothing a reader made
//! and no live item still names the item. Over `expiry`'s source, each test
//! in a database of its own, since a pass takes whatever expired in it.

use std::sync::Arc;
use std::time::Duration as Wait;

use chrono::Duration;
use knobas_db::embedded::Connector;
use knobas_db::test_util::OwnServer;
use knobas_secrets::MemoryStore;
use knobas_source::instance::SourceInstance;
use knobas_source::{Source, SourceDescriptor, SourceError};
use knobas_sync::config;
use knobas_sync::expired_rows::{self, Batch};
use knobas_sync::refresh::RefreshOutcome;
use knobas_sync::run_log::SyncTrigger;
use knobas_sync::scheduler::{
    AdapterRegistry, RunConnections, Scheduler, SchedulerDeps, SchedulerTiming, SourceSyncStatus,
    SyncEvents,
};
use tokio_util::sync::CancellationToken;

use super::expiry::{Fixture, Run, Runs, Step, left, noon, run, slip, stays};

/// A hang guard: far longer than a pass here ever takes.
pub(super) const PATIENCE: Wait = Wait::from_secs(60);

/// A pass, without its pauses.
async fn clear(f: &Fixture) -> u64 {
    clear_by(f, 100).await
}

async fn clear_by(f: &Fixture, at_most: i64) -> u64 {
    let mut conn = f.connector.connect().await.unwrap();
    let quit = CancellationToken::new();
    let (deleted, ended) = tokio::time::timeout(
        PATIENCE,
        expired_rows::pass(&mut conn, &quit, at_most, Wait::ZERO),
    )
    .await
    .expect("a pass waits for nobody");
    ended.unwrap();
    deleted
}

/// `keys` as done runs that finished at noon, mirrored then.
async fn mirrored(f: &Fixture, keys: &[&str]) {
    f.hands(done(keys));
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
}

fn done(keys: &[&str]) -> Vec<Run> {
    keys.iter()
        .map(|key| run(key, "done", Some(noon())))
        .collect()
}

/// Two days on: every done run nothing holds is marked as expired.
async fn two_days_on(f: &Fixture) {
    f.run_at(noon() + Duration::days(2)).await.unwrap();
}

async fn execute(f: &Fixture, sql: &'static str, id: &str) {
    sqlx::query(sql)
        .bind(id)
        .execute(&f.pool)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
}

/// How many rows of `table` name `id` in `column`.
async fn rows(f: &Fixture, table: &str, column: &str, id: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "select count(*) from {table} where {column} = $1"
    )))
    .bind(id)
    .fetch_one(&f.pool)
    .await
    .unwrap()
}

/// Each table of the mirror with a key to an item, and the tables without one
/// that the engine keeps of an item.
async fn mirror_tables(f: &Fixture) -> Vec<(String, String)> {
    let mut tables: Vec<(String, String)> = sqlx::query_as(
        "select c.conrelid::regclass::text, a.attname::text
           from pg_constraint c
           join pg_attribute a on a.attrelid = c.conrelid and a.attnum = c.conkey[1]
          where c.contype = 'f'
            and c.confrelid in ('knobas.entity'::regclass, 'sync.item'::regclass)
            and c.connamespace = 'sync'::regnamespace",
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert!(tables.len() > 15, "{tables:?}");
    for (table, column) in [
        ("knobas.entity", "id"),
        ("sync.item_leaves_with", "entity_id"),
        ("sync.item_readable", "entity_id"),
    ] {
        tables.push((table.to_owned(), column.to_owned()));
    }
    tables
}

/// **What expired is deleted, every row of it**, and nothing else is: not a
/// run that still runs, not a failed one kept for a week. The run itself only
/// marks, as before.
#[tokio::test]
async fn an_expired_item_is_deleted_with_every_row_the_mirror_keeps_of_it() {
    let mut f = Fixture::alone("expired-rows").await;
    f.source.slips_leave = true;
    f.hands(vec![
        run("done", "done", Some(noon())),
        run("failed", "failed", Some(noon())),
        run("running", "running", None),
    ]);
    f.hands_slips(vec![slip("a", "done"), slip("b", "failed")]);
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    f.hands_slips(Vec::new());
    assert_eq!(clear(&f).await, 0, "nothing has expired yet");

    two_days_on(&f).await;
    assert_eq!(
        f.held().await,
        [left("done"), stays("failed"), stays("running")]
    );
    assert_eq!(f.slips().await, [left("a"), stays("b")]);

    assert_eq!(clear(&f).await, 2);
    assert_eq!(f.written().await, ["b", "failed", "running"]);
    for (table, column) in mirror_tables(&f).await {
        for key in ["done", "a"] {
            assert_eq!(
                rows(&f, &table, &column, &f.id(key)).await,
                0,
                "{table} of {key}"
            );
        }
    }
    assert_eq!(clear(&f).await, 0, "and nothing is left to do");
}

/// **What the engine keeps of an item without a key goes too.** No cascade
/// reaches `sync.item_leaves_with` and `sync.item_readable`. A slip that leaves
/// at a run's end has its stored parent dropped there; one the run refuses on
/// arrival, with its parent, keeps it, and here is where it goes. What can be
/// read of an item is dropped as it expires, so a row of it is put there by hand:
/// the pass leaves none behind, whoever wrote it.
#[tokio::test]
async fn what_is_kept_of_a_deleted_item_without_a_key_goes_with_it() {
    let mut f = Fixture::alone("expired-beside").await;
    f.source.slips_leave = true;
    f.hands(vec![
        run("parent", "done", Some(noon())),
        run("on", "running", None),
    ]);
    f.hands_slips(vec![slip("refused", "parent"), slip("stays", "on")]);
    f.run_at(noon()).await.unwrap();
    f.hands(done(&["parent"]));
    f.hands_slips(vec![slip("refused", "parent")]);
    two_days_on(&f).await;
    assert_eq!(f.slips().await, [left("refused"), stays("stays")]);
    for key in ["refused", "stays"] {
        sqlx::query(
            "insert into sync.item_readable (entity_id, source_id, kind, state, vals)
             values ($1, $2, 'slip', 'sent', 0)",
        )
        .bind(f.id(key))
        .bind(&f.source.id)
        .execute(&f.pool)
        .await
        .unwrap();
    }
    let kept = async |key: &str| {
        let mut kept = Vec::new();
        for table in ["sync.item_leaves_with", "sync.item_readable"] {
            kept.push(rows(&f, table, "entity_id", &f.id(key)).await);
        }
        kept
    };
    assert_eq!(kept("refused").await, [1, 1], "still there as it expired");

    assert_eq!(clear(&f).await, 2);
    assert_eq!(kept("refused").await, [0, 0]);
    assert_eq!(kept("stays").await, [1, 1], "a live item's stay");
}

/// **Only what expired.** An item the adapter tombstoned and one a sweep took
/// keep their rows. So does a live one past its keep time that no run has
/// judged yet.
#[tokio::test]
async fn an_item_withdrawn_for_another_reason_keeps_its_rows() {
    let f = Fixture::alone("expired-others").await;
    f.hands(vec![
        run("by-the-adapter", "running", None),
        run("past-but-live", "done", Some(noon())),
    ]);
    *f.source.lanes.lock().unwrap() = vec!["kept", "swept"];
    f.run_at(noon()).await.unwrap();
    f.hands(vec![Run {
        deleted: true,
        ..run("by-the-adapter", "running", None)
    }]);
    *f.source.lanes.lock().unwrap() = vec!["kept"];
    f.run_at(noon()).await.unwrap();
    assert_eq!(
        f.held().await,
        [
            ("by-the-adapter".to_owned(), false, false),
            stays("past-but-live")
        ]
    );

    assert_eq!(clear(&f).await, 0);
    assert_eq!(
        f.written().await,
        ["by-the-adapter", "lane-kept", "lane-swept", "past-but-live"]
    );
}

/// **A run the tombstone hold stops deletes nothing**: what it marked is
/// rolled back with it, so a pass after it finds nothing.
#[tokio::test]
async fn what_a_held_run_would_have_expired_is_not_deleted() {
    let f = Fixture::alone("expired-held").await;
    let many: Vec<String> = (0..12).map(|n| format!("r{n:02}")).collect();
    let mut all: Vec<Run> = many.iter().map(|key| run(key, "running", None)).collect();
    all.extend(done(&["past"]));
    f.hands(all);
    f.run_at(noon()).await.unwrap();

    f.hands(
        many.iter()
            .map(|key| Run {
                deleted: true,
                ..run(key, "running", None)
            })
            .collect(),
    );
    let held = f.run_at(noon() + Duration::days(2)).await;
    assert!(
        matches!(held, Err(knobas_sync::SyncError::Held(_))),
        "{held:?}"
    );
    assert_eq!(clear(&f).await, 0);
    assert_eq!(f.live().await.len(), 13);
}

/// **A source that is turned off changes nothing.** What expired goes, as it
/// does where the source was removed, whose purge leaves an entity with the
/// mark and no item, as a restored backup does. What is only hidden because the
/// source is off, live or swept, never expired and stays.
#[tokio::test]
async fn a_turned_off_source_loses_what_expired_and_nothing_else() {
    let f = Fixture::alone("expired-off").await;
    *f.source.lanes.lock().unwrap() = vec!["kept", "swept"];
    f.hands([done(&["a", "b"]), vec![run("on", "running", None)]].concat());
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    *f.source.lanes.lock().unwrap() = vec!["kept"];
    two_days_on(&f).await;
    execute(
        &f,
        "update knobas.source_config set enabled = false where id = $1",
        &f.source.id,
    )
    .await;
    execute(&f, "delete from sync.item where entity_id = $1", &f.id("a")).await;

    assert_eq!(clear(&f).await, 2, "with and without an item row");
    assert_eq!(f.written().await, ["lane-kept", "lane-swept", "on"]);

    f.hands(done(&["c"]));
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    two_days_on(&f).await;
    config::delete(&f.pool, &f.source.id, true).await.unwrap();
    assert_eq!(clear(&f).await, 1);
    assert_eq!(
        f.written().await,
        ["lane-kept", "lane-swept", "on"],
        "a purge's tombstones are no expiry"
    );
}

/// What a reader makes that names an item (`$1`), each with how it is taken
/// away again. The item stays while the first stands, whatever else is gone.
const THE_READERS: &[(&str, &str, &str)] = &[
    (
        "a link drawn after it expired",
        "insert into knobas.link (from_id, to_id, origin, created_by)
         select $1, id, 'manual', 'user' from knobas.entity where kind = 'note'",
        "delete from knobas.link where from_id = $1",
    ),
    (
        "a link that was withdrawn",
        "insert into knobas.link (from_id, to_id, origin, created_by, deleted_at)
         select id, $1, 'manual', 'user', now() from knobas.entity where kind = 'note'",
        "delete from knobas.link where to_id = $1",
    ),
    (
        "a proposal that was dismissed",
        "insert into knobas.link
                (from_id, to_id, origin, created_by, confirmed_at, rule, rule_class, reason,
                 deleted_at)
         select $1, id, 'suggested', 'knobas', null, 'branch_name_key', 'exact_key', 'a key', now()
           from knobas.entity where kind = 'note'",
        "delete from knobas.link where from_id = $1",
    ),
    (
        "a job anchored on it",
        "with job as (insert into knobas.entity (id, kind, title)
                      values ('ctx:late', 'ctx', 'Late') returning id)
         insert into knobas.context (id, kind, title, anchor_id)
         select id, 'ticket', 'Late', $1 from job",
        "delete from knobas.context where anchor_id = $1",
    ),
    (
        "tracked time",
        "insert into knobas.block (started_at, ended_at, entity_id, kind)
         values ('2026-12-01T12:00:00Z', '2026-12-01T13:00:00Z', $1, 'manual')",
        "delete from knobas.block where entity_id = $1",
    ),
    (
        "the running timer",
        "insert into knobas.timer (entity_id, started_at, last_heartbeat)
         values ($1, '2026-12-01T12:00:00Z', '2026-12-01T12:00:00Z')",
        "delete from knobas.timer where entity_id = $1",
    ),
    (
        "logged work",
        "insert into knobas.worklog (entity_id, started_at, seconds, comment, block_ids)
         values ($1, '2026-12-01T12:00:00Z', 3600, 'Looked into it', '{}')",
        "delete from knobas.worklog where entity_id = $1",
    ),
    (
        "observed time",
        "insert into knobas.heartbeat (at, entity_id) values ('2026-12-01T12:00:00Z', $1)",
        "delete from knobas.heartbeat where entity_id = $1",
    ),
    (
        "a write that waits",
        "insert into knobas.write_queue (source_id, entity_id, op, payload, target_snapshot)
         values ('any', $1, 'comment', '{}', '{}')",
        "delete from knobas.write_queue where entity_id = $1",
    ),
    (
        "a write that was sent",
        "insert into knobas.write_queue
                (source_id, entity_id, op, payload, target_snapshot, state, settled_at)
         values ('any', $1, 'comment', '{}', '{}', 'sent', '2026-12-01T12:00:00Z')",
        "delete from knobas.write_queue where entity_id = $1",
    ),
    (
        "a write whose answer is linked to it",
        "insert into knobas.write_queue
                (source_id, entity_id, op, payload, target_snapshot, link_to)
         values ('any', 'any:else', 'comment', '{}', '{}', $1)",
        "delete from knobas.write_queue where link_to = $1",
    ),
    (
        "a place in a link set",
        "with s as (insert into knobas.link_set (id, name) values ('set-m', 'Members') returning id)
         insert into knobas.link_set_member (set_id, kind, entity_id, position)
         select id, 'pipeline', $1, 0 from s",
        "delete from knobas.link_set_member where entity_id = $1",
    ),
    (
        "a link set's rule",
        "with s as (insert into knobas.link_set (id, name) values ('set-r', 'Rules') returning id)
         insert into knobas.link_set_rule (set_id, kind, value, position)
         select id, 'manual', $1, 0 from s",
        "delete from knobas.link_set_rule where value = $1",
    ),
    (
        "the steps of a start of work",
        "insert into knobas.start_work_step (ticket_id, step, position, payload)
         values ($1, 'create_branch', 0, '{}')",
        "delete from knobas.start_work_step where ticket_id = $1",
    ),
    (
        "a checkout path set by hand",
        "insert into knobas.checkout_override (entity_id, path) values ($1, '/src/payouts')",
        "delete from knobas.checkout_override where entity_id = $1",
    ),
    (
        "a monitor that was hidden",
        "insert into knobas.monitor_hidden (entity_id) values ($1)",
        "delete from knobas.monitor_hidden where entity_id = $1",
    ),
];

/// What names an item (`$1`) and keeps nothing, each with the table and column
/// it stands in and whether it is still there once the item went.
const KEEP_NOTHING: &[(&str, &str, &str, bool)] = &[
    (
        "insert into knobas.favourite (position, entity_id) values (1, $1)",
        "knobas.favourite",
        "entity_id",
        true,
    ),
    (
        "insert into knobas.link_set_hidden (ticket_id, member_id) values ('any:ticket', $1)",
        "knobas.link_set_hidden",
        "member_id",
        true,
    ),
    (
        "insert into knobas.run_read (entity_id, read_at) values ($1, '2026-12-01T12:00:00Z')",
        "knobas.run_read",
        "entity_id",
        true,
    ),
    (
        "insert into knobas.inbox_state (item_key, done_at) values ($1, '2026-12-01T12:00:00Z')",
        "knobas.inbox_state",
        "item_key",
        true,
    ),
    (
        "insert into knobas.activity (actor, verb, entity_id) values ('user', 'commented', $1)",
        "knobas.activity",
        "entity_id",
        true,
    ),
    (
        "insert into knobas.monitor_sample (entity_id, taken_at, state)
         values ($1, '2026-12-01T12:00:00Z', 'up')",
        "knobas.monitor_sample",
        "entity_id",
        false,
    ),
    (
        "insert into knobas.monitor_alert (entity_id, opened_at, state)
         values ($1, '2026-12-01T12:00:00Z', 'down')",
        "knobas.monitor_alert",
        "entity_id",
        false,
    ),
    (
        "insert into knobas.link
                (from_id, to_id, origin, created_by, confirmed_at, rule, rule_class, reason)
         select $1, id, 'suggested', 'knobas', null, 'branch_name_key', 'exact_key', 'a key'
           from knobas.entity where kind = 'note'",
        "knobas.link",
        "from_id",
        false,
    ),
];

/// **Nothing a reader made is lost.** Each expired item that one of
/// [`THE_READERS`] names keeps both its rows, title included, and so does what
/// names it; the plain one beside them goes. Once the thing is taken away its
/// item goes with the next pass.
#[tokio::test]
async fn an_expired_item_stays_while_something_of_the_readers_names_it() {
    let f = Fixture::alone("expired-readers").await;
    execute(
        &f,
        "insert into knobas.entity (id, kind, title) values ($1, 'note', 'A note')",
        "note:other-end",
    )
    .await;
    let keys: Vec<String> = (0..THE_READERS.len())
        .map(|n| format!("kept-{n:02}"))
        .collect();
    let mut all: Vec<&str> = keys.iter().map(String::as_str).collect();
    all.push("plain");
    mirrored(&f, &all).await;
    two_days_on(&f).await;
    for (key, (_, made, _)) in keys.iter().zip(THE_READERS) {
        execute(&f, made, &f.id(key)).await;
    }

    assert_eq!(clear(&f).await, 1, "the plain one alone");
    for (key, (what, _, _)) in keys.iter().zip(THE_READERS) {
        let kept: Option<(String, bool)> = sqlx::query_as(
            "select e.title, e.expired from knobas.entity e join sync.item i on i.entity_id = e.id
              where e.id = $1",
        )
        .bind(f.id(key))
        .fetch_optional(&f.pool)
        .await
        .unwrap();
        assert_eq!(
            kept,
            Some((format!("{key} done"), true)),
            "{what} keeps its item"
        );
    }

    for (n, (key, (what, _, taken))) in keys.iter().zip(THE_READERS).enumerate() {
        let sql: &'static str = taken;
        let gone = sqlx::query(sql)
            .bind(f.id(key))
            .execute(&f.pool)
            .await
            .unwrap()
            .rows_affected();
        assert_eq!(gone, 1, "{what} was still there");
        assert_eq!(clear(&f).await, 1, "{what} held its item alone");
        assert_eq!(f.written().await, keys[n + 1..]);
    }
}

/// **A column that comes to name an item is judged.** Every key to an entity,
/// and every column of knobas's own tables that holds an entity id, is listed
/// here with what the pass does about it: those named `entity_id`, and those that
/// compare bytewise, as ADR-0027 has each of them do. Beside them a rule's
/// value, which is an id or a word, and which neither mark shows: another column
/// of that sort has to be added here by hand. A new one of the rest fails this test until `NAMED` says whether it
/// keeps its item.
#[tokio::test]
async fn every_column_that_names_an_item_is_judged() {
    let f = Fixture::alone("expired-keys").await;
    let mut named: Vec<String> = sqlx::query_scalar(
        "select distinct named from (
           select c.conrelid::regclass::text || '.' || a.attname as named
             from pg_constraint c
             join pg_attribute a on a.attrelid = c.conrelid and a.attnum = c.conkey[1]
            where c.contype = 'f' and c.confrelid = 'knobas.entity'::regclass
           union all
           select a.attrelid::regclass::text || '.' || a.attname
             from pg_attribute a join pg_class t on t.oid = a.attrelid
            where t.relkind = 'r' and t.relnamespace = 'knobas'::regnamespace
              and a.attnum > 0 and not a.attisdropped
              and (a.attname = 'entity_id' or a.attcollation = '\"C\"'::regcollation
                   or (t.relname = 'link_set_rule' and a.attname = 'value'))) n
          where named <> 'knobas.entity.id'",
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    named.sort();
    const OWN: &str = "knobas's own, never expires";
    const KEEPS: &str = "keeps it";
    const STAYS: &str = "stays, and holds again if the item comes back";
    const GOES: &str = "goes with it";
    let judged = [
        ("knobas.activity.entity_id", STAYS),
        ("knobas.asset.id", OWN),
        ("knobas.asset.parent_id", OWN),
        ("knobas.block.context_id", OWN),
        ("knobas.block.entity_id", KEEPS),
        ("knobas.checkout_override.entity_id", KEEPS),
        ("knobas.context.anchor_id", KEEPS),
        ("knobas.context.id", OWN),
        ("knobas.favourite.entity_id", STAYS),
        ("knobas.heartbeat.entity_id", KEEPS),
        ("knobas.item_read.entity_id", "gone as it expired"),
        ("knobas.link.from_id", "keeps it, but a mere proposal"),
        ("knobas.link.to_id", "keeps it, but a mere proposal"),
        ("knobas.link_set_hidden.member_id", STAYS),
        ("knobas.link_set_hidden.ticket_id", STAYS),
        ("knobas.link_set_member.entity_id", KEEPS),
        ("knobas.link_set_rule.value", KEEPS),
        ("knobas.monitor_alert.entity_id", GOES),
        ("knobas.monitor_half_hour.entity_id", GOES),
        ("knobas.monitor_hidden.entity_id", KEEPS),
        ("knobas.monitor_sample.entity_id", GOES),
        ("knobas.note.id", OWN),
        ("knobas.route.asset_id", OWN),
        ("knobas.route.id", OWN),
        ("knobas.route.target_id", OWN),
        ("knobas.run_preset.pipeline_id", STAYS),
        ("knobas.run_read.entity_id", STAYS),
        ("knobas.start_work_step.ticket_id", KEEPS),
        ("knobas.ticket_view.saved_view", STAYS),
        ("knobas.timer.context_id", OWN),
        ("knobas.timer.entity_id", KEEPS),
        ("knobas.worklog.entity_id", KEEPS),
        ("knobas.write_queue.entity_id", KEEPS),
        ("knobas.write_queue.link_to", KEEPS),
        ("sync.item.entity_id", GOES),
    ];
    assert_eq!(named, judged.map(|(name, _)| name));
}

/// A proposal nobody answered is knobas's own and goes with its item, also
/// where its key would have refused the delete. Its other end stays, and so
/// does a proposal between two items that stay.
#[tokio::test]
async fn a_proposal_nobody_answered_goes_with_its_item() {
    let f = Fixture::alone("expired-proposals").await;
    f.hands(vec![
        run("a", "done", Some(noon())),
        run("b", "done", Some(noon())),
        run("c", "running", None),
        run("d", "running", None),
    ]);
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    f.propose("a", "b").await;
    f.propose("c", "a").await;
    f.propose("c", "d").await;
    two_days_on(&f).await;

    assert_eq!(clear(&f).await, 2);
    assert_eq!(f.written().await, ["c", "d"]);
    let left: Vec<(String, String)> = sqlx::query_as("select from_id, to_id from knobas.link")
        .fetch_all(&f.pool)
        .await
        .unwrap();
    assert_eq!(left, [(f.id("c"), f.id("d"))]);
}

/// **An item that comes back is a new one**: its source hands it again in a
/// state that is kept, and it is live, with nothing of its first life. Handed
/// again past its keep time, it is not written.
#[tokio::test]
async fn an_item_that_comes_back_after_its_rows_went_is_a_new_one() {
    let f = Fixture::alone("expired-again").await;
    mirrored(&f, &["a", "b"]).await;
    two_days_on(&f).await;
    assert_eq!(clear(&f).await, 2);

    f.hands(vec![
        run("a", "running", None),
        run("b", "done", Some(noon())),
    ]);
    let report = f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!((report.upserted, report.deleted, report.swept), (1, 0, 0));
    assert_eq!(f.held().await, [stays("a")]);
    assert_eq!(
        f.written().await,
        ["a"],
        "b is past its day and not written"
    );
    assert_eq!(clear(&f).await, 0);

    f.hands(done(&["a"]));
    two_days_on(&f).await;
    assert_eq!(clear(&f).await, 1, "and expires again as any item does");
}

/// **No item stays behind because its parent's rows went first** (#2855). A
/// slip the reader linked outlives its expired run, whose rows wait for it.
/// Unlinked, it expires in the next run, as it did before, and then both go.
#[tokio::test]
async fn an_expired_parent_stays_until_the_last_live_item_under_it_has_left() {
    let mut f = Fixture::alone("expired-parents").await;
    f.source.slips_leave = true;
    f.hands(vec![
        run("parent", "done", Some(noon())),
        run("other", "running", None),
    ]);
    f.hands_slips(vec![slip("gone", "parent"), slip("linked", "parent")]);
    f.run_at(noon()).await.unwrap();
    f.link("linked", "other").await;
    f.hands(Vec::new());
    f.hands_slips(Vec::new());
    two_days_on(&f).await;
    assert_eq!(f.slips().await, [left("gone"), stays("linked")]);

    assert_eq!(clear(&f).await, 1, "the slip nothing holds");
    assert_eq!(f.written().await, ["linked", "other", "parent"]);

    execute(
        &f,
        "delete from knobas.link where from_id = $1",
        &f.id("linked"),
    )
    .await;
    two_days_on(&f).await;
    assert_eq!(f.slips().await, [left("linked")]);
    assert_eq!(clear(&f).await, 2);
    assert_eq!(f.written().await, ["other"]);
}

/// **Only a live item keeps its parent.** Two runs expire as they arrive, each
/// with a slip under it that the mirror holds. One slip is refused with its run
/// and stays for the time observed on it: expired itself, it needs no parent any
/// more, and the run goes with the first pass. The other is linked, so it is
/// live, and its run stays.
#[tokio::test]
async fn an_expired_child_that_is_kept_does_not_keep_its_parent() {
    let mut f = Fixture::alone("expired-child-kept").await;
    f.source.slips_leave = true;
    let slips = || vec![slip("a-observed", "goes"), slip("b-linked", "waits")];
    f.hands([done(&["goes", "waits"]), vec![run("on", "running", None)]].concat());
    f.hands_slips(slips());
    f.run_at(noon()).await.unwrap();
    f.link("b-linked", "on").await;
    f.hands(done(&["goes", "waits"]));
    f.hands_slips(slips());
    two_days_on(&f).await;
    assert_eq!(f.slips().await, [left("a-observed"), stays("b-linked")]);
    for (child, parent) in [("a-observed", "goes"), ("b-linked", "waits")] {
        let named: i64 = rows(&f, "sync.item_leaves_with", "parent_id", &f.id(parent)).await;
        assert_eq!(named, 1, "{child} still names {parent}");
    }
    execute(
        &f,
        "insert into knobas.heartbeat (at, entity_id) values ('2026-12-01T12:00:00Z', $1)",
        &f.id("a-observed"),
    )
    .await;

    assert_eq!(clear(&f).await, 1);
    assert_eq!(
        f.written().await,
        ["a-observed", "b-linked", "on", "waits"],
        "the parent of the expired one went"
    );
}

/// What an adapter that hands a slip alone gets, once its run was deleted: the
/// slip is written and stays, as one whose parent was never mirrored does
/// (ADR-0068), until a run hands the parent again, past its keep time.
#[tokio::test]
async fn an_item_handed_alone_after_its_parent_s_rows_went_waits_for_the_parent() {
    let mut f = Fixture::alone("expired-alone").await;
    f.source.slips_leave = true;
    mirrored(&f, &["parent"]).await;
    two_days_on(&f).await;
    assert_eq!(clear(&f).await, 1);

    f.hands_slips(vec![slip("late", "parent")]);
    two_days_on(&f).await;
    assert_eq!(f.slips().await, [stays("late")]);

    f.hands(done(&["parent"]));
    f.hands_slips(Vec::new());
    two_days_on(&f).await;
    assert_eq!(f.slips().await, [left("late")]);
    assert_eq!(clear(&f).await, 1);
    assert_eq!(f.written().await, Vec::<String>::new());
}

/// A refresh brings no item in whose parent the mirror holds no more: no run
/// would ever take it along. A walk that hands the parent beside it does, down
/// a chain too, and one the mirror holds live is written as before.
#[tokio::test]
async fn a_refresh_brings_no_item_in_without_its_parent() {
    let mut f = Fixture::alone("expired-refresh").await;
    f.source.slips_leave = true;
    let under = |key: &str, parent: &str| Step::Slip(slip(key, parent));
    f.hands(done(&["parent"]));
    f.hands_slips(vec![slip("held", "never-mirrored")]);
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    f.hands_slips(Vec::new());
    two_days_on(&f).await;
    assert_eq!(clear(&f).await, 1);

    let walks = async |steps: Vec<Step>, of: &str| {
        *f.source.walk.lock().unwrap() = Some(steps);
        f.refresh_at(noon(), of).await.unwrap();
    };
    walks(
        vec![
            under("alone", "parent"),
            under("slip-below", "alone"),
            under("held", "never-mirrored"),
        ],
        "alone",
    )
    .await;
    assert_eq!(f.slips().await, [stays("held")]);

    walks(
        vec![
            under("slip-below", "slip-first"),
            under("slip-first", "back"),
            Step::Run(run("back", "running", None)),
        ],
        "back",
    )
    .await;
    assert_eq!(
        f.slips().await,
        [stays("held"), stays("slip-below"), stays("slip-first")]
    );
}

/// **A child a refresh wrote keeps its parent too.** No run has read its parent
/// when that expires, here by a refresh of its own, and is looked at by a pass.
/// The next run still finds the child and takes it along.
#[tokio::test]
async fn a_parent_stays_for_an_item_only_a_refresh_has_written() {
    let mut f = Fixture::alone("expired-refreshed-child").await;
    f.source.slips_leave = true;
    mirrored(&f, &["parent"]).await;
    *f.source.walk.lock().unwrap() = Some(vec![Step::Slip(slip("child", "parent"))]);
    f.refresh_at(noon(), "child").await.unwrap();
    *f.source.walk.lock().unwrap() = None;
    f.hands(done(&["parent"]));
    let later = noon() + Duration::days(2);
    assert_eq!(
        f.refresh_at(later, "parent").await.unwrap(),
        RefreshOutcome::Gone
    );

    assert_eq!(clear(&f).await, 0, "the child is live");
    f.hands(Vec::new());
    f.run_at(later).await.unwrap();
    assert_eq!(f.slips().await, [left("child")]);
    assert_eq!(clear(&f).await, 2);
}

/// **A refresh still writes an item the mirror holds live**, though it holds no
/// parent of it: such an item stays, so what its source says of it now has to
/// reach the reader.
#[tokio::test]
async fn a_refresh_writes_a_live_item_whose_parent_is_not_held() {
    let mut f = Fixture::alone("expired-refreshed-live").await;
    f.source.slips_leave = true;
    f.hands_slips(vec![slip("held", "never-mirrored")]);
    f.run_at(noon()).await.unwrap();

    let changed = vec![Step::Slip(slip("held", "nor-this-one"))];
    *f.source.walk.lock().unwrap() = Some(changed);
    assert_eq!(
        f.refresh_at(noon(), "held").await.unwrap(),
        RefreshOutcome::Refreshed
    );
    let title: String = sqlx::query_scalar("select title from sync.live_item where entity_id = $1")
        .bind(f.id("held"))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(title, "held of nor-this-one");
}

/// A refresh of an item past its keep time says *gone* while the mirror still
/// holds it, and nothing once its rows went: it writes nothing and changes
/// nothing then.
#[tokio::test]
async fn a_refresh_of_a_deleted_item_changes_nothing() {
    let f = Fixture::alone("expired-refreshed").await;
    mirrored(&f, &["r"]).await;
    let later = noon() + Duration::days(2);
    f.hands(done(&["r"]));
    assert_eq!(
        f.refresh_at(later, "r").await.unwrap(),
        RefreshOutcome::Gone
    );
    assert_eq!(clear(&f).await, 1);
    assert_eq!(
        f.refresh_at(later, "r").await.unwrap(),
        RefreshOutcome::Unchanged
    );
    // So does one that walks what stands under it.
    *f.source.walk.lock().unwrap() = Some(vec![Step::Run(done(&["r"]).remove(0))]);
    assert_eq!(
        f.refresh_at(later, "r").await.unwrap(),
        RefreshOutcome::Unchanged
    );
    assert_eq!(f.written().await, Vec::<String>::new());
}

/// **A source that clears its old items doesn't hold its own sync.** It hands
/// tombstones for items that expired here and are gone, or are about to be:
/// none is written, where each would be a tombstone no pass may take, and the
/// tombstone hold counts none. One of an item held live is a tombstone as ever.
#[tokio::test]
async fn a_tombstone_of_an_item_the_mirror_no_longer_holds_is_nothing() {
    let f = Fixture::alone("expired-tombstones").await;
    let old: Vec<String> = (0..20).map(|n| format!("old-{n:02}")).collect();
    let old: Vec<&str> = old.iter().map(String::as_str).collect();
    f.hands([done(&old), vec![run("on", "running", None)]].concat());
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    two_days_on(&f).await;
    assert_eq!(clear_by(&f, 1_000).await, 20);
    f.hands(done(&["marked"]));
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    two_days_on(&f).await;

    let gone: Vec<Run> = old
        .iter()
        .copied()
        .chain(["marked", "on"])
        .map(|key| Run {
            deleted: true,
            ..run(key, "done", Some(noon()))
        })
        .collect();
    f.hands(gone);
    let report = f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(report.deleted, 1, "the one it held live");
    assert_eq!(
        f.held().await,
        [left("marked"), ("on".to_owned(), false, false)]
    );
    assert_eq!(clear(&f).await, 1);
    assert_eq!(f.written().await, ["on"]);
}

/// **In batches, each on its own.** Twenty-five expired items go in threes,
/// past two that are kept. What one batch deleted stays deleted, and the next
/// starts after the last item it looked at.
#[tokio::test]
async fn a_pass_goes_batch_by_batch_past_what_it_keeps() {
    let f = Fixture::alone("expired-batches").await;
    let keys: Vec<String> = (0..25).map(|n| format!("r{n:02}")).collect();
    mirrored(&f, &keys.iter().map(String::as_str).collect::<Vec<_>>()).await;
    two_days_on(&f).await;
    for key in ["r01", "r09"] {
        execute(
            &f,
            "insert into knobas.heartbeat (at, entity_id) values ('2026-12-01T12:00:00Z', $1)",
            &f.id(key),
        )
        .await;
    }

    let mut conn = f.connector.connect().await.unwrap();
    let first = expired_rows::delete_batch(&mut conn, "", 3).await.unwrap();
    assert_eq!(
        first,
        Batch {
            last: Some(f.id("r02")),
            deleted: 2
        }
    );
    assert_eq!(f.written().await.len(), 23, "committed by itself");

    assert_eq!(clear_by(&f, 3).await, 21);
    assert_eq!(f.written().await, ["r01", "r09"]);
}

/// **A quit in the middle loses nothing.** One that has begun starts no batch.
/// One that cuts a batch rolls the whole of it back, the proposal it had taken
/// first included, and the next pass takes it again.
#[tokio::test]
async fn a_batch_that_is_cut_takes_nothing() {
    let f = Fixture::alone("expired-cut").await;
    mirrored(&f, &["a", "b"]).await;
    f.propose("a", "b").await;
    two_days_on(&f).await;

    let mut conn = f.connector.connect().await.unwrap();
    let quit = CancellationToken::new();
    quit.cancel();
    let (deleted, ended) = expired_rows::pass(&mut conn, &quit, 100, Wait::ZERO).await;
    ended.unwrap();
    assert_eq!(deleted, 0);

    // The cascade waits for this row, with the proposal deleted by then.
    let mut reader = f.pool.begin().await.unwrap();
    sqlx::query("select 1 from sync.item_search where entity_id = $1 for update")
        .bind(f.id("b"))
        .execute(&mut *reader)
        .await
        .unwrap();
    let cut = tokio::time::timeout(
        Wait::from_millis(250),
        expired_rows::delete_batch(&mut conn, "", 100),
    )
    .await;
    assert!(
        !matches!(cut, Ok(Ok(_))),
        "the batch waited and was cut: {cut:?}"
    );
    drop(conn);
    reader.rollback().await.unwrap();
    assert_eq!(f.written().await, ["a", "b"]);
    assert_eq!(rows(&f, "knobas.link", "from_id", &f.id("a")).await, 1);

    assert_eq!(clear(&f).await, 2);
    assert_eq!(rows(&f, "knobas.link", "from_id", &f.id("a")).await, 0);
}

/// **It waits for nobody.** A run holds what it wrote until it commits, across
/// its network work: an entity it wrote, or an item it only stamped. A reader
/// who draws a link holds the entity. Each is passed over, and goes once it is
/// let go. Where only a row the cascade reaches is held, the batch gives up
/// after a moment and ends the pass without an error.
#[tokio::test]
async fn a_pass_goes_past_what_somebody_holds() {
    let f = Fixture::alone("expired-locks").await;
    mirrored(&f, &["entity", "free", "item", "linking"]).await;
    two_days_on(&f).await;

    let mut holder = f.pool.begin().await.unwrap();
    for (sql, key) in [
        (
            "select 1 from knobas.entity where id = $1 for no key update",
            "entity",
        ),
        (
            "update sync.item set synced_at = now() where entity_id = $1",
            "item",
        ),
        (
            "select 1 from knobas.entity where id = $1 for key share",
            "linking",
        ),
    ] {
        sqlx::query(sql)
            .bind(f.id(key))
            .execute(&mut *holder)
            .await
            .unwrap();
    }
    assert_eq!(clear(&f).await, 1);
    assert_eq!(f.written().await, ["entity", "item", "linking"]);
    holder.rollback().await.unwrap();

    let mut holder = f.pool.begin().await.unwrap();
    sqlx::query("select 1 from sync.item_search where entity_id = $1 for update")
        .bind(f.id("item"))
        .execute(&mut *holder)
        .await
        .unwrap();
    assert_eq!(
        clear_by(&f, 1).await,
        1,
        "the first went, the second gave up"
    );
    assert_eq!(f.written().await, ["item", "linking"]);
    holder.rollback().await.unwrap();
    assert_eq!(clear(&f).await, 2);
}

/// **What is written while a batch looks is seen.** The batch has found nothing
/// that names the item, and then a reader's block on it commits, before the
/// batch has the item's row: here the reader holds the table, which lets the
/// batch read and stops it at its lock. It asks again, and the item stays.
#[tokio::test]
async fn what_is_written_between_the_look_and_the_lock_keeps_its_item() {
    let f = Fixture::alone("expired-between").await;
    mirrored(&f, &["a"]).await;
    two_days_on(&f).await;

    let mut reader = f.pool.begin().await.unwrap();
    sqlx::query("lock table knobas.entity in exclusive mode")
        .execute(&mut *reader)
        .await
        .unwrap();
    sqlx::query(
        "insert into knobas.block (started_at, ended_at, entity_id, kind)
         values ('2026-12-01T12:00:00Z', '2026-12-01T13:00:00Z', $1, 'manual')",
    )
    .bind(f.id("a"))
    .execute(&mut *reader)
    .await
    .unwrap();
    let commit = async {
        knobas_db::test_util::until_one_waits(&f.pool).await;
        reader.commit().await.unwrap();
    };
    let mut conn = f.connector.connect().await.unwrap();
    let (looked, ()) = tokio::join!(expired_rows::delete_batch(&mut conn, "", 100), commit);
    // It came to its lock and past it: it did not give up waiting.
    let kept = Batch {
        last: Some(f.id("a")),
        deleted: 0,
    };
    assert_eq!(looked.unwrap(), kept);
    assert_eq!(f.written().await, ["a"]);
}

/// **A mirror as the migration before this one leaves it**, with one expired
/// item for each thing the ruling names, two hundred plain ones, and beside
/// them what never expired. The migration deletes nothing. The first pass after
/// it takes exactly those that nothing of the reader's names.
#[tokio::test]
async fn the_first_pass_after_the_update_takes_exactly_what_may_go() {
    let f = Fixture::alone("expired-before").await;
    for undo in [
        "drop index knobas.entity_expired_idx",
        "drop index sync.item_leaves_with_parent_idx",
        "drop index knobas.block_entity_idx",
        "drop index knobas.heartbeat_entity_idx",
        "delete from public._sqlx_migrations where version = 124",
    ] {
        let undone = sqlx::query(undo).execute(&f.pool).await;
        undone.unwrap_or_else(|error| panic!("{undo}: {error}"));
    }
    execute(
        &f,
        "insert into knobas.entity (id, kind, title) values ($1, 'note', 'A note')",
        "note:other-end",
    )
    .await;
    let kept: Vec<String> = (0..THE_READERS.len())
        .map(|n| format!("kept-{n:02}"))
        .collect();
    let goes: Vec<String> = (0..KEEP_NOTHING.len())
        .map(|n| format!("goes-{n:02}"))
        .collect();
    let plain: Vec<String> = (0..200).map(|n| format!("plain-{n:03}")).collect();
    let all: Vec<&str> = [&kept, &goes, &plain]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect();
    *f.source.lanes.lock().unwrap() = vec!["kept", "swept"];
    f.hands([done(&all), vec![run("on", "running", None)]].concat());
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    *f.source.lanes.lock().unwrap() = vec!["kept"];
    two_days_on(&f).await;
    for (key, (_, made, _)) in kept.iter().zip(THE_READERS) {
        execute(&f, made, &f.id(key)).await;
    }
    for (key, (made, ..)) in goes.iter().zip(KEEP_NOTHING) {
        execute(&f, made, &f.id(key)).await;
    }
    let before = f.written().await;

    knobas_db::migrate::run(&f.pool).await.unwrap();
    assert_eq!(f.written().await, before, "the migration deletes nothing");
    assert_eq!(
        clear(&f).await,
        u64::try_from(goes.len() + plain.len()).unwrap()
    );
    let mut stay = kept.clone();
    stay.extend(["lane-kept", "lane-swept", "on"].map(str::to_owned));
    assert_eq!(f.written().await, stay);
    for (key, (_, table, column, stands)) in goes.iter().zip(KEEP_NOTHING) {
        assert_eq!(
            rows(&f, table, column, &f.id(key)).await,
            i64::from(*stands),
            "{table}"
        );
    }
}

/// **A write to the source needs no row here.** Two comments checked while their
/// items are live are queued while a batch has the rows, without waiting for it,
/// and after they went: none fails, none is lost. A third comes from a page that
/// still draws the item from its source.
#[tokio::test]
async fn a_write_is_queued_whatever_a_batch_does_to_its_item() {
    use knobas_sync::write_queue::{check, queue, queue_checked};
    let f = Fixture::alone("expired-write").await;
    mirrored(&f, &["a", "b"]).await;
    let scheduler = scheduler(&f, Wait::from_secs(3_600)).await;
    let comment = |key: &str| knobas_source::WriteOp::Comment {
        entity: f.id(key),
        body: "Looked into it".to_owned(),
    };
    let mut checked = Vec::new();
    for key in ["a", "b"] {
        checked.push(
            check(scheduler.deps(), &f.source.id, &comment(key), &[])
                .await
                .unwrap(),
        );
    }
    let after = checked.pop().unwrap();

    let mut batch = f.pool.begin().await.unwrap();
    for key in ["a", "b"] {
        sqlx::query("delete from knobas.entity where id = $1")
            .bind(f.id(key))
            .execute(&mut *batch)
            .await
            .unwrap();
    }
    tokio::time::timeout(PATIENCE, queue_checked(scheduler.deps(), checked))
        .await
        .expect("it waits for no batch")
        .unwrap();
    batch.commit().await.unwrap();
    queue_checked(scheduler.deps(), vec![after]).await.unwrap();
    queue(scheduler.deps(), &f.source.id, comment("a"))
        .await
        .unwrap();

    let queued: Vec<(String, String)> = sqlx::query_as(
        "select entity_id, payload->'Comment'->>'body' from knobas.write_queue order by id",
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        queued,
        ["a", "b", "a"].map(|key| (f.id(key), "Looked into it".to_owned()))
    );
    scheduler.shutdown().await;
}

/// What `conn`'s transaction has read of knobas's own tables and indexes so
/// far, in blocks. Not of the catalog, which a connection reads again whenever
/// the server has thrown its caches away, whoever made it do so (#3134).
async fn blocks(conn: &mut sqlx::PgConnection) -> i64 {
    sqlx::query_scalar(
        "select sum(pg_stat_get_xact_blocks_fetched(c.oid))::bigint from pg_class c
          where c.relkind in ('r', 'i')
            and c.relnamespace in ('knobas'::regnamespace, 'sync'::regnamespace)",
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

/// **A pass at rest is cheap and writes nothing.** It comes after every run, and
/// what is kept only grows. Beside 80,000 observations, 10,000 blocks and as many
/// links of live items, five hundred kept items were 209,751 blocks when each
/// table was asked an item at a time. They are asked together now, for 206 blocks, and
/// five thousand for 482.
///
/// **Whatever the statistics say**, which a sync or a big pass has just made wrong.
/// So once with none at all: then the planner, left to choose, expects each id to
/// be named often and reads whole tables. And once analyzed.
#[tokio::test]
async fn a_pass_with_nothing_to_delete_reads_little_and_locks_nothing() {
    let f = Fixture::alone("expired-at-rest").await;
    for table in [
        "knobas.entity",
        "knobas.heartbeat",
        "knobas.block",
        "knobas.link",
        "knobas.worklog",
        "sync.item",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "alter table {table} set (autovacuum_enabled = false)"
        )))
        .execute(&f.pool)
        .await
        .unwrap();
    }
    for sql in [
        "insert into knobas.entity (id, kind, deleted_at, expired)
         select 'rest:' || g, 'run', case when g > 20000 then now() end, g > 20000
           from generate_series(1, 25000) g",
        "insert into sync.item (entity_id, source_id, kind, payload)
         select id, 'rest', 'run', '{}' from knobas.entity where id like 'rest:%'",
        "insert into knobas.heartbeat (at, entity_id)
         select timestamptz '2026-12-01T12:00:00Z' + make_interval(secs => g * 30),
                'rest:' || 1 + g % 300 from generate_series(1, 80000) g",
        "insert into knobas.block (started_at, ended_at, entity_id, kind)
         select at, at, entity_id, 'manual' from knobas.heartbeat limit 10000",
        "insert into knobas.link (from_id, to_id, origin, created_by)
         select 'rest:' || g, 'rest:' || g + 10000, 'manual', 'user'
           from generate_series(1, 10000) g",
        // Each expired one is kept by one thing of four.
        "insert into knobas.heartbeat (at, entity_id)
         select timestamptz '2026-12-01T12:00:00Z', 'rest:' || g
           from generate_series(20001, 25000) g cross join generate_series(1, 10)
          where g % 4 = 0",
        "insert into knobas.block (started_at, ended_at, entity_id, kind)
         select timestamptz '2026-12-01T12:00:00Z', timestamptz '2026-12-01T12:00:00Z',
                'rest:' || g, 'manual' from generate_series(20001, 25000) g where g % 4 = 1",
        "insert into knobas.link (from_id, to_id, origin, created_by, deleted_at)
         select 'rest:' || g, 'rest:1', 'manual', 'user', now()
           from generate_series(20001, 25000) g where g % 4 = 2",
        "insert into knobas.worklog (entity_id, started_at, seconds, comment, block_ids)
         select 'rest:' || g, timestamptz '2026-12-01T12:00:00Z', 60, '', '{}'
           from generate_series(20001, 25000) g where g % 4 = 3",
    ] {
        sqlx::query(sql)
            .execute(&f.pool)
            .await
            .unwrap_or_else(|error| panic!("{sql}: {error}"));
    }
    for (analyzed, kept, at_most) in [
        (false, 500, 450),
        (false, 5_000, 1_000),
        (true, 500, 450),
        (true, 5_000, 1_000),
    ] {
        if analyzed {
            sqlx::query("analyze").execute(&f.pool).await.unwrap();
        }
        // The first so many of them alone are still marked.
        let mut tx = f.pool.begin().await.unwrap();
        sqlx::query(
            "update knobas.entity set expired = false
              where expired and id not in (select id from knobas.entity where expired
                                            order by id limit $1)",
        )
        .bind(kept)
        .execute(&mut *tx)
        .await
        .unwrap();
        // Once for the plans, which read the first page of every index.
        let mut walked = 0;
        for counted in [false, true] {
            let before = blocks(&mut tx).await;
            let mut after = String::new();
            loop {
                let batch = expired_rows::delete_batch(&mut tx, &after, expired_rows::BATCH)
                    .await
                    .unwrap();
                assert_eq!(batch.deleted, 0);
                let Some(last) = batch.last else { break };
                after = last;
            }
            walked = blocks(&mut tx).await - before;
            println!("analyzed {analyzed}, {kept} kept, counted {counted}: {walked} blocks");
        }
        assert!(
            walked <= at_most,
            "{walked} blocks to delete nothing beside {kept} kept items, {at_most} allowed \
             (analyzed: {analyzed})"
        );
        // With the batches' transaction still open, somebody else can have every
        // kept item's row: no batch holds one. The last one is taken here, so
        // that the question is seen to find a lock.
        let free = async |nowait: &'static str, most: i64| {
            sqlx::query_scalar::<_, String>(nowait)
                .bind(most)
                .fetch_all(&f.pool)
                .await
        };
        const NOWAIT: &str = "select id from knobas.entity where expired
           order by id limit $1 for update nowait";
        let taken = free(NOWAIT, kept).await.expect("no kept item is locked");
        assert_eq!(i64::try_from(taken.len()).unwrap(), kept);
        sqlx::query("select from knobas.entity where id = $1 for key share")
            .bind(taken.last().unwrap())
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(free(NOWAIT, kept).await.is_err(), "a lock would be found");
        tx.rollback().await.unwrap();
    }
}

/// A mirror on a server of the test's own, for a test that asserts what a vacuum freed.
/// On the shared one it may free nothing: a snapshot in the test's own database, such as
/// an autovacuum worker's, is as old as the oldest transaction of any other test. The
/// server outlives what is returned, so it is started first.
async fn on_its_own(server: &OwnServer) -> Fixture {
    let connector = server.connector();
    Fixture::on(connector.pool(5).await.unwrap(), connector).await
}

/// **Also in the state a big pass leaves**, where fresh tables hide the cost:
/// live and expired items mixed in the same blocks, twice as many of the second
/// as of the first, and the pass and its vacuum as the app makes them. What is
/// kept is kept by observations, and by live items that leave with it: a hundred
/// for each of two hundred parents, of which one is enough.
#[tokio::test(flavor = "multi_thread")]
async fn a_pass_at_rest_reads_little_after_a_big_one() {
    let server = OwnServer::start().await;
    let f = on_its_own(&server).await;
    for sql in [
        "insert into knobas.entity (id, kind, deleted_at, expired)
         select 'big:' || g, 'run', case when (g / 15) % 3 <> 0 then now() end, (g / 15) % 3 <> 0
           from generate_series(1, 60000) g",
        "insert into sync.item (entity_id, source_id, kind, payload)
         select id, 'big', 'run', '{}' from knobas.entity where id like 'big:%'",
        "insert into sync.item_leaves_with
                (entity_id, source_id, kind, parent_id, read_at, declared)
         select 'big:' || g, 'big', 'run', 'big:' || 45 * (1 + g % 200) + 15, now(), 0
           from generate_series(1, 60000) g where (g / 15) % 3 = 0",
        "insert into knobas.heartbeat (at, entity_id)
         select timestamptz '2026-12-01T12:00:00Z', id from knobas.entity
          where expired and id like 'big:%7' and length(id) = 9 limit 300",
        "insert into knobas.heartbeat (at, entity_id)
         select timestamptz '2026-12-01T12:00:00Z' + make_interval(secs => g * 30),
                'big:' || 1 + g % 14 from generate_series(1, 40000) g",
        "analyze",
    ] {
        sqlx::query(sql)
            .execute(&f.pool)
            .await
            .unwrap_or_else(|error| panic!("{sql}: {error}"));
    }
    let connections: Arc<dyn RunConnections> = Arc::new(Conns(f.connector.clone()));
    let analyzer = knobas_sync::analyze::Analyzer::new(Arc::clone(&connections));
    let rows =
        expired_rows::ExpiredRows::new(connections, analyzer.clone(), CancellationToken::new());
    rows.request();
    tokio::time::timeout(PATIENCE * 3, rows.idle())
        .await
        .unwrap();
    analyzer.idle().await;
    let kept: i64 = sqlx::query_scalar("select count(*) from knobas.entity where expired")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(kept, 500, "two hundred parents and three hundred observed");

    let mut tx = f.pool.begin().await.unwrap();
    let mut walked = 0;
    // Once for the plans, which read the first page of every index.
    for _ in 0..2 {
        let before = blocks(&mut tx).await;
        let batch = expired_rows::delete_batch(&mut tx, "", expired_rows::BATCH)
            .await
            .unwrap();
        assert_eq!(batch.deleted, 0);
        walked = blocks(&mut tx).await - before;
        println!("after a big pass, {kept} kept: {walked} blocks");
    }
    assert!(walked <= 3_000, "{walked} blocks to delete nothing");
}

/// **The pass vacuums what it left dead**, where autovacuum would not come: it
/// waits for a fifth of a table. A fiftieth is enough here, and a thousand. Fewer
/// are counted up until they are, and so is what a vacuum could not free yet.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_pass_deleted_is_vacuumed_once_it_is_a_fiftieth() {
    let server = OwnServer::start().await;
    let f = on_its_own(&server).await;
    for sql in [
        "insert into knobas.entity (id, kind) select 'v:' || g, 'run' from generate_series(1, 52000) g",
        "insert into sync.item (entity_id, source_id, kind, title, payload)
         select id, 'v', 'run', id, '{}' from knobas.entity where id like 'v:%'",
        "analyze",
    ] {
        sqlx::query(sql).execute(&f.pool).await.unwrap();
    }
    let connections: Arc<dyn RunConnections> = Arc::new(Conns(f.connector.clone()));
    let analyzer = knobas_sync::analyze::Analyzer::new(Arc::clone(&connections));
    let rows =
        expired_rows::ExpiredRows::new(connections, analyzer.clone(), CancellationToken::new());
    let vacuumed = async || -> (i64, i64) {
        sqlx::query_as(
            "select vacuum_count, n_dead_tup from pg_stat_user_tables
              where relid = 'sync.item_search'::regclass",
        )
        .fetch_one(&f.pool)
        .await
        .unwrap()
    };
    // 900 are too few; with 200 more they are past a thousand and a fiftieth.
    // Another 1,200 are deleted while a transaction is open that may still see
    // them, as a run's is: that vacuum frees none.
    let mut run = f.pool.begin().await.unwrap();
    for (from, to, vacuums) in [(1, 900, 0_i64), (901, 1_100, 1), (1_101, 2_300, 2)] {
        if vacuums == 2 {
            sqlx::query("set transaction isolation level repeatable read")
                .execute(&mut *run)
                .await
                .unwrap();
            sqlx::query("select count(*) from knobas.entity")
                .execute(&mut *run)
                .await
                .unwrap();
        }
        sqlx::query(
            "update knobas.entity set deleted_at = now(), expired = true
              where id in (select 'v:' || g from generate_series($1::int, $2::int) g)",
        )
        .bind(from)
        .bind(to)
        .execute(&f.pool)
        .await
        .unwrap();
        rows.request();
        tokio::time::timeout(PATIENCE, rows.idle()).await.unwrap();
        // An analysis may see the deleted rows too.
        analyzer.idle().await;
        let left: i64 = sqlx::query_scalar("select count(*) from knobas.entity where expired")
            .fetch_one(&f.pool)
            .await
            .unwrap();
        assert_eq!(
            (left, vacuumed().await.0),
            (0, vacuums),
            "after the first {to}"
        );
    }
    assert!(
        vacuumed().await.1 >= 1_200,
        "the open transaction keeps them"
    );
    // It ends, and the next pass, which deletes nothing, vacuums once more. The
    // one after that has nothing left to free.
    run.rollback().await.unwrap();
    for _ in 0..2 {
        rows.request();
        tokio::time::timeout(PATIENCE, rows.idle()).await.unwrap();
        analyzer.idle().await;
    }
    assert_eq!(vacuumed().await, (3, 0));
}

pub(super) struct Conns(pub(super) Connector);

#[async_trait::async_trait]
impl RunConnections for Conns {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

struct Only(Runs);

impl AdapterRegistry for Only {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        vec![self.0.descriptor()]
    }
    fn build(&self, _instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        Ok(Box::new(self.0.clone()))
    }
}

struct Silent;

impl SyncEvents for Silent {
    fn sync_state(&self, _status: SourceSyncStatus) {}
    fn source_health(&self, _health: knobas_sync::config::CredentialHealth) {}
    fn activity_new(&self, _row: knobas_core::activity::ActivityRow) {}
}

pub(super) async fn scheduler(f: &Fixture, startup_delay: Wait) -> Scheduler {
    let timing = SchedulerTiming {
        startup_delay,
        ..SchedulerTiming::default()
    };
    scheduler_that(f, timing).await
}

pub(super) async fn scheduler_that(f: &Fixture, timing: SchedulerTiming) -> Scheduler {
    Scheduler::start(SchedulerDeps {
        pool: f.connector.pool(5).await.unwrap(),
        connections: Arc::new(Conns(f.connector.clone())),
        registry: Arc::new(Only(f.source.clone())),
        secrets: Arc::new(MemoryStore::new()),
        events: Arc::new(Silent),
        timing,
        quit: knobas_sync::scheduler::Quit::default(),
    })
    .await
    .unwrap()
}

/// Until `scheduler` has finished a pass and owes none.
pub(super) async fn a_pass_of(scheduler: &Scheduler) {
    tokio::time::timeout(PATIENCE, async {
        while scheduler.expired_rows().passes() == 0 {
            tokio::time::sleep(Wait::from_millis(10)).await;
        }
        scheduler.expired_rows().idle().await;
    })
    .await
    .expect("no pass was made");
}

/// **A start asks for a pass**, with no run: what expired before it, here of a
/// source that is gone, so nothing is due.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_deletes_what_expired_before_it() {
    let f = Fixture::alone("expired-start").await;
    mirrored(&f, &["a", "b"]).await;
    two_days_on(&f).await;
    config::delete(&f.pool, &f.source.id, false).await.unwrap();

    let scheduler = scheduler(&f, Wait::from_millis(10)).await;
    a_pass_of(&scheduler).await;
    assert_eq!(f.written().await, Vec::<String>::new());
    scheduler.shutdown().await;
}

/// **A run that commits asks for one**: what it expired is deleted behind it,
/// and the run's own count still says what left.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_s_expired_items_are_deleted_behind_it() {
    let f = Fixture::alone("expired-behind").await;
    mirrored(&f, &["a", "b"]).await;
    f.do_not_keep_done_runs().await;
    f.hands(vec![run("on", "running", None)]);
    // No credential to look for: the store here is empty.
    execute(
        &f,
        "update knobas.source_config set auth_kind = 'none' where id = $1",
        &f.source.id,
    )
    .await;

    let scheduler = scheduler(&f, Wait::from_secs(3_600)).await;
    let id = scheduler
        .trigger(&f.source.id, SyncTrigger::Manual, None)
        .await
        .unwrap();
    a_pass_of(&scheduler).await;
    assert_eq!(f.written().await, ["on"]);
    let swept: i32 = sqlx::query_scalar("select swept::int from knobas.sync_run where id = $1")
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(swept, 2);
    scheduler.shutdown().await;
}
