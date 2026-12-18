//! The marks a reader's items of an adapter's page carry (#3020, ADR-0073):
//! an item in a tone its kind declares is unread until it is marked, and a
//! mark holds for what the reader saw. Driven through the engine's own runs
//! and refreshes of a source that counts what it is sent.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use knobas_source::expiry::{Expiry, Keep, Rest};
use knobas_source::{
    AuthMethod, Cursor, KindPaths, ParentPath, PayloadPath, Sink, Source, SourceDescriptor,
    SourceError, StatePath, StateValue, SyncItem, Tone, WriteOp,
};
use knobas_sync::config::{self, AuthKind, InsertConfig};
use knobas_sync::item_read::{Ask, Of, mark, newest_unread, unmark, unread_counts, unread_ids};
use sqlx::PgPool;
use tokio::sync::oneshot;

fn at(instant: &str) -> DateTime<Utc> {
    instant.parse().unwrap()
}

const NOON: &str = "2026-12-01T12:00:00Z";

/// A run of the yard as its source hands it: its key, its lane, its state
/// and when it finished.
#[derive(Clone, PartialEq)]
struct Run(
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
);

/// Says a batch is written, and waits to be let go.
type Pause = (oneshot::Sender<()>, oneshot::Receiver<()>);

/// A source of `run`s under lanes, red when they failed, kept a week.
struct Runs {
    id: String,
    next: Mutex<Vec<Run>>,
    /// Filler runs handed first, so a batch is written before the pause.
    filler: usize,
    /// Says the first batch is written, then waits to be let go.
    pause: Mutex<Option<Pause>>,
    /// Declares its failed runs readable.
    readable: bool,
    /// Declares the finished instant, and that the kind expires.
    finishes: bool,
    /// Declares two state candidates more: one ahead that no record has, and
    /// the run's phase behind.
    other_path: bool,
    /// What every run's record says of its phase, which no chip draws.
    phase: Mutex<Option<&'static str>>,
    /// How often it was sent a write.
    written_to: Arc<AtomicUsize>,
}

impl Runs {
    fn paths(&self) -> KindPaths {
        let state = |at: &str| StatePath {
            at: PayloadPath::of([at]),
            values: vec![
                StateValue::of("running", Tone::Info),
                StateValue::of("done", Tone::Ok),
                StateValue::of("failed", Tone::Err),
            ],
            ..StatePath::default()
        };
        let mut candidates = vec![state("state")];
        if self.other_path {
            candidates.insert(0, state("condition"));
            candidates.push(state("phase"));
        }
        KindPaths {
            kind: "run".into(),
            state: candidates,
            parent: vec![ParentPath {
                kind: "lane".into(),
                at: PayloadPath::of(["lane"]),
                names: vec![PayloadPath::of(["key"])],
                key: vec![PayloadPath::of(["key"])],
            }],
            expiry: self.finishes.then(|| Expiry {
                finished: vec![PayloadPath::of(["finished"])],
                rest: vec![Rest {
                    value: "failed".into(),
                    keep: Keep::Week,
                }],
                group: None,
            }),
            unread: if self.readable {
                vec![Tone::Err]
            } else {
                Vec::new()
            },
            ..KindPaths::default()
        }
    }

    fn item(&self, Run(key, lane, state, finished): &Run) -> SyncItem {
        SyncItem {
            entity: knobas_core::entity::EntityRef::new(&self.id, key),
            // A run handed as a memo is another kind under the same id.
            kind: if *state == "memo" { "memo" } else { "run" }.into(),
            title: format!("{key} {state}"),
            body_text: String::new(),
            author: None,
            updated_at: finished.map(at),
            payload: serde_json::json!({
                "state": state, "finished": finished, "lane": { "key": lane },
                "phase": *self.phase.lock().unwrap(),
            }),
            web_url: None,
            deleted: *state == "deleted",
        }
    }
}

#[async_trait]
impl Source for Runs {
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        let mut d: SourceDescriptor = serde_json::from_value(serde_json::json!({
            "id": self.id, "adapter_kind": "runs", "name": "Runs", "capabilities": [],
            "adapter_version": "0.1.0", "auth_methods": ["Pat"], "write_ops": [],
            "entity_kinds": [{ "id": "run", "label": "Run", "plural": "Runs", "monogram": "RN",
                               "full_sync_exhaustive": true },
                             { "id": "memo", "label": "Memo", "plural": "Memos", "monogram": "ME",
                               "full_sync_exhaustive": false }],
            "config_schema": { "type": "object", "properties": {} }
        }))
        .unwrap();
        d.payload_paths = vec![self.paths()];
        d
    }

    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        Ok(knobas_source::ConnectionInfo::default())
    }

    async fn sync(
        &self,
        _cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        let next = self.next.lock().unwrap().clone();
        for run in &next {
            sink.item(self.item(run)).await?;
        }
        for n in 0..self.filler {
            let mut filler = self.item(&Run("filler", "quay", "done", None));
            filler.entity = knobas_core::entity::EntityRef::new(&self.id, &format!("filler-{n}"));
            sink.item(filler).await?;
        }
        let pause = self.pause.lock().unwrap().take();
        if let Some((reached, release)) = pause {
            let _ = reached.send(());
            let _ = release.await;
        }
        Ok("walked".into())
    }

    async fn refresh(&self, entity: &str) -> Result<knobas_source::RefreshAnswer, SourceError> {
        let next = self.next.lock().unwrap().clone();
        Ok(next
            .iter()
            .find(|run| format!("{}:{}", self.id, run.0) == entity)
            .map_or(knobas_source::RefreshAnswer::Gone, |run| {
                knobas_source::RefreshAnswer::Item(self.item(run))
            }))
    }

    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        self.written_to.fetch_add(1, Ordering::SeqCst);
        Err(SourceError::protocol("read-only"))
    }

    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        Err(SourceError::protocol(format!("no workflow for {entity:?}")))
    }
}

struct Yard {
    pool: PgPool,
    source: Runs,
}

impl Yard {
    /// A source of its own that handed `runs` in one full sync.
    async fn of(runs: &[Run]) -> Self {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.unwrap();
        let id = format!("read-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        config::insert(
            &pool,
            &InsertConfig {
                id: id.clone(),
                adapter_kind: "runs".into(),
                display_name: "Runs".into(),
                base_url: String::new(),
                auth_kind: AuthKind::Method(AuthMethod::Pat),
                config: serde_json::json!({}),
                sync_interval_secs: 300,
                enabled: true,
                sync_by_hand: false,
            },
        )
        .await
        .unwrap();
        let yard = Self {
            pool,
            source: Runs {
                id,
                next: Mutex::new(runs.to_vec()),
                filler: 0,
                pause: Mutex::new(None),
                readable: true,
                finishes: true,
                other_path: false,
                phase: Mutex::new(None),
                written_to: Arc::default(),
            },
        };
        yard.full_sync().await;
        yard
    }

    fn hands(&self, runs: &[Run]) {
        *self.source.next.lock().unwrap() = runs.to_vec();
    }

    async fn full_sync(&self) {
        knobas_sync::expiry::at(
            at(NOON),
            knobas_sync::run_once(&self.pool, &self.source, None),
        )
        .await
        .unwrap();
    }

    /// A run from a position: it sweeps nothing.
    async fn sync_on(&self) {
        let from = Some("walked".to_owned());
        knobas_sync::expiry::at(
            at(NOON),
            knobas_sync::run_once(&self.pool, &self.source, from),
        )
        .await
        .unwrap();
    }

    fn id(&self, key: &str) -> String {
        format!("{}:{key}", self.source.id)
    }

    fn keys(&self, ids: Vec<String>) -> Vec<String> {
        let prefix = format!("{}:", self.source.id);
        let mut keys: Vec<String> = ids
            .into_iter()
            .map(|id| id.strip_prefix(&prefix).unwrap().to_owned())
            .collect();
        keys.sort();
        keys
    }

    fn ask<'a>(&'a self, paths: &'a KindPaths, of: Of<'a>) -> Ask<'a> {
        Ask {
            source_id: &self.source.id,
            paths,
            tones: &[Tone::Err],
            of,
        }
    }

    async fn unread(&self) -> Vec<String> {
        let paths = self.source.paths();
        self.keys(
            unread_ids(&self.pool, &self.ask(&paths, Of::All))
                .await
                .unwrap(),
        )
    }

    /// The unread counts by lane, beside which the unread items are read:
    /// the two always agree, and so do the marks and their kept count.
    async fn counts(&self) -> Vec<(String, u64)> {
        let mut counts: Vec<(String, u64)> =
            unread_counts(&self.pool, &[&self.source.id], &self.source.paths())
                .await
                .unwrap()
                .into_iter()
                .map(|row| (row.of.parent_key.unwrap_or_default(), row.unread))
                .collect();
        counts.sort();
        let all: u64 = counts.iter().map(|(_, n)| n).sum();
        assert_eq!(usize::try_from(all).unwrap(), self.unread().await.len());
        let [kept, marks] = [
            "select kind, vals, items from knobas.item_read_count where source_id = $1
              order by kind, vals",
            "select kind, vals, count(*) from knobas.item_read where source_id = $1
              group by kind, vals order by kind, vals",
        ]
        .map(|sql| {
            sqlx::query_as::<_, (String, i64, i64)>(sql)
                .bind(&self.source.id)
                .fetch_all(&self.pool)
        });
        assert_eq!(kept.await.unwrap(), marks.await.unwrap());
        counts
    }

    async fn mark(&self, of: Of<'_>, when: &str) -> Vec<String> {
        let paths = self.source.paths();
        self.keys(
            mark(&self.pool, &[self.ask(&paths, of)], at(when))
                .await
                .unwrap(),
        )
    }

    async fn unmark(&self, keys: &[&str], when: Option<&str>) -> Vec<String> {
        let ids: Vec<String> = keys.iter().map(|key| self.id(key)).collect();
        self.keys(unmark(&self.pool, &ids, when.map(at)).await.unwrap())
    }

    /// Until someone waits for the lock of the source's marks.
    async fn until_waited_for(&self) {
        let waits = async {
            loop {
                let waiting: bool = sqlx::query_scalar(
                    "select exists (select 1 from pg_locks
                                     where locktype = 'advisory' and not granted
                                       and classid = hashtext('knobas.item_read')::bigint & 4294967295
                                       and objid = hashtext($1)::bigint & 4294967295)",
                )
                .bind(&self.source.id)
                .fetch_one(&self.pool)
                .await
                .unwrap();
                if waiting {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), waits)
            .await
            .expect("nothing waited for the marks' lock");
    }

    /// Every mark the source's items have, whatever reads them.
    async fn marks(&self) -> Vec<String> {
        self.keys(
            sqlx::query_scalar("select entity_id from knobas.item_read where source_id = $1")
                .bind(&self.source.id)
                .fetch_all(&self.pool)
                .await
                .unwrap(),
        )
    }
}

const ONE: &str = "2026-12-01T09:00:00Z";
const TWO: &str = "2026-12-01T10:00:00Z";
const PRESS: &str = "2026-12-01T12:01:00Z";
const LATER: &str = "2026-12-01T12:05:00Z";

fn yard_runs() -> Vec<Run> {
    vec![
        Run("a", "north", "failed", Some(ONE)),
        Run("b", "north", "failed", Some(TWO)),
        Run("c", "south", "failed", Some(ONE)),
        Run("d", "south", "done", Some(ONE)),
        Run("e", "south", "running", None),
    ]
}

/// A failed run is unread and no other is. A lane's mark leaves the other
/// lane's as they were, a whole source's takes the rest, and *Undo* takes
/// back what its own press wrote. Nothing is sent to the source.
#[tokio::test]
async fn a_mark_takes_its_scope_and_undo_takes_back_that_press() {
    let yard = Yard::of(&yard_runs()).await;
    assert_eq!(yard.unread().await, ["a", "b", "c"]);
    assert_eq!(
        yard.counts().await,
        [("north".into(), 2), ("south".into(), 1)]
    );

    let north = [yard.id("north")];
    assert_eq!(yard.mark(Of::Under(&north), PRESS).await, ["a", "b"]);
    assert_eq!(yard.counts().await, [("south".into(), 1)]);

    // The second press writes the one that was left, and its *Undo* leaves
    // the first press's marks.
    assert_eq!(yard.mark(Of::All, LATER).await, ["c"]);
    assert_eq!(yard.counts().await, []);
    assert_eq!(yard.unmark(&["a", "b", "c"], Some(LATER)).await, ["c"]);
    assert_eq!(yard.unread().await, ["c"]);

    // By id: one that is not in a tone that can be read gets none.
    let ids = [yard.id("c"), yard.id("d"), yard.id("e")];
    assert_eq!(yard.mark(Of::Items(&ids), LATER).await, ["c"]);
    // *Mark as unread*, whichever press marked it.
    assert_eq!(yard.unmark(&["a", "d"], None).await, ["a"]);
    assert_eq!(yard.unread().await, ["a"]);
    assert_eq!(yard.source.written_to.load(Ordering::SeqCst), 0);
}

/// Marks stay through a full sync that changes neither the state nor the
/// finished instant, whatever else of the record it changes: a run that
/// moved to another lane is counted under none. One whose finished instant
/// moved is unread again though its state is the same, and one that ran in
/// between is too. An *Undo* of the press then touches neither, and leaves
/// the mark the reader wrote since.
#[tokio::test]
async fn a_run_that_fails_anew_is_unread_and_an_undo_leaves_what_changed_since() {
    let yard = Yard::of(&yard_runs()).await;
    assert_eq!(yard.mark(Of::All, PRESS).await, ["a", "b", "c"]);

    yard.hands(&[
        Run("a", "south", "failed", Some(ONE)),
        Run("b", "north", "failed", Some(LATER)),
        Run("c", "south", "running", None),
    ]);
    yard.full_sync().await;
    assert_eq!(yard.unread().await, ["b"], "a moved lanes, b failed anew");
    assert_eq!(yard.counts().await, [("north".into(), 1)]);
    assert_eq!(yard.marks().await, ["a"]);

    yard.hands(&[
        Run("a", "south", "failed", Some(ONE)),
        Run("b", "north", "failed", Some(LATER)),
        Run("c", "south", "failed", Some(ONE)),
    ]);
    yard.sync_on().await;
    assert_eq!(
        yard.unread().await,
        ["b", "c"],
        "c failed as before, after it ran"
    );

    let b = [yard.id("b")];
    assert_eq!(yard.mark(Of::Items(&b), LATER).await, ["b"]);
    assert_eq!(yard.unmark(&["a", "b", "c"], Some(PRESS)).await, ["a"]);
    assert_eq!(
        yard.unread().await,
        ["a", "c"],
        "b was read since the press"
    );
}

/// A run compares the marks of the items it brought and no other. One that
/// walks the source whole compares them all.
#[tokio::test]
async fn a_run_compares_the_marks_of_what_it_brought_alone() {
    let yard = Yard::of(&yard_runs()).await;
    yard.mark(Of::All, PRESS).await;
    // A mark no writer leaves: only comparing it drops it.
    sqlx::query("update knobas.item_read set state = 'other' where entity_id = $1")
        .bind(yard.id("b"))
        .execute(&yard.pool)
        .await
        .unwrap();

    yard.hands(&[Run("a", "north", "failed", Some(LATER))]);
    yard.sync_on().await;
    assert_eq!(yard.marks().await, ["b", "c"], "a failed anew");

    let mut runs = yard_runs();
    runs[0].3 = Some(LATER);
    yard.hands(&runs);
    yard.full_sync().await;
    assert_eq!(yard.marks().await, ["c"]);
    let due: i64 =
        sqlx::query_scalar("select count(*) from sync.item_read_due where source_id = $1")
            .bind(&yard.source.id)
            .fetch_one(&yard.pool)
            .await
            .unwrap();
    assert_eq!(due, 0, "each run leaves nothing noted");
    assert_eq!(yard.counts().await, [("north".into(), 2)]);
}

/// The stored number of marks is theirs after presses, an *Undo* and a *Mark
/// as unread* at once, a mark written over another and a truncated table; `counts` compares the
/// two. And a full sync puts right one that is wrong all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_number_of_marks_follows_them_and_a_full_sync_puts_it_right() {
    let yard = Yard::of(&yard_runs()).await;
    yard.mark(Of::All, PRESS).await;
    let north = [yard.id("north")];
    for _ in 0..20 {
        tokio::join!(
            yard.mark(Of::All, PRESS),
            yard.mark(Of::Under(&north), LATER),
            yard.unmark(&["a", "c"], Some(PRESS)),
            yard.unmark(&["b"], None),
        );
        yard.counts().await;
    }

    // Marked twice: `b`'s mark is of another state and other values.
    yard.mark(Of::All, PRESS).await;
    sqlx::query("update knobas.item_read set state = 'other', vals = 7 where entity_id = $1")
        .bind(yard.id("b"))
        .execute(&yard.pool)
        .await
        .unwrap();
    let b = [yard.id("b")];
    assert_eq!(yard.mark(Of::Items(&b), LATER).await, ["b"]);
    assert_eq!(yard.counts().await, []);

    let mut tx = yard.pool.begin().await.unwrap();
    sqlx::query("truncate knobas.item_read")
        .execute(&mut *tx)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("select count(*) from knobas.item_read_count")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(left, 0, "a truncated table has no marks to count");
    tx.rollback().await.unwrap();

    yard.unmark(&["a"], None).await;
    sqlx::query("update knobas.item_read_count set items = items + 5 where source_id = $1")
        .bind(&yard.source.id)
        .execute(&yard.pool)
        .await
        .unwrap();
    yard.full_sync().await;
    assert_eq!(yard.counts().await, [("north".into(), 1)]);
}

/// A mark of an item that failed anew while its kind was not read goes when
/// the kind is: no run could note that item.
#[tokio::test]
async fn a_kind_read_for_the_first_time_has_its_marks_compared() {
    let yard = Yard::of(&yard_runs()).await;
    yard.mark(Of::All, PRESS).await;
    for before in [
        "delete from sync.item_readable_paths where source_id = $1",
        "delete from sync.item_readable where source_id = $1",
        "update sync.item set payload = payload || '{\"finished\": \"2026-12-01T11:00:00Z\"}'
          where entity_id = $1 || ':a'",
    ] {
        sqlx::query(before)
            .bind(&yard.source.id)
            .execute(&yard.pool)
            .await
            .unwrap();
    }
    yard.hands(&[]);
    yard.sync_on().await;
    assert_eq!(yard.marks().await, ["b", "c"]);
    assert_eq!(yard.counts().await, [("north".into(), 1)]);
}

/// A mark written under a new declaration while a run under the last one was
/// out goes if its item failed anew in that run, which could not see it: the
/// finished instant is the new declaration's alone. The marks that held under
/// the last one hold on.
#[tokio::test]
async fn a_new_declaration_carries_over_the_marks_that_held_and_no_other() {
    let mut yard = Yard::of(&yard_runs()).await;
    yard.source.finishes = false;
    yard.full_sync().await;
    assert_eq!(yard.mark(Of::All, PRESS).await, ["a", "b", "c"]);
    // As such a press and that run leave `a`.
    for left in [
        "update knobas.item_read set finished = '2026-12-01T09:00:00Z' where entity_id = $1",
        "update sync.item set payload = payload || '{\"finished\": \"2026-12-01T11:00:00Z\"}'
          where entity_id = $1",
    ] {
        sqlx::query(left)
            .bind(yard.id("a"))
            .execute(&yard.pool)
            .await
            .unwrap();
    }
    yard.source.finishes = true;
    assert_eq!(yard.counts().await, [("north".into(), 1)]);
    assert_eq!(yard.unread().await, ["a"]);
    assert_eq!(yard.marks().await, ["b", "c"]);
}

/// The same of a kind that declares no finished instant: its state alone
/// says it failed anew. And a refresh of the one item drops its mark as a run
/// does, and leaves the others'.
#[tokio::test]
async fn without_a_finished_instant_the_state_says_it_and_a_refresh_drops_one_mark() {
    let mut yard = Yard::of(&yard_runs()).await;
    yard.source.finishes = false;
    yard.full_sync().await;
    yard.mark(Of::All, PRESS).await;

    let mut conn = knobas_db::test_util::test_connector()
        .await
        .connect()
        .await
        .unwrap();
    for (state, unread) in [("running", vec![]), ("failed", vec!["a"])] {
        yard.hands(&[Run("a", "north", state, None)]);
        knobas_sync::refresh::refresh_item(&mut conn, &yard.source, &yard.id("a"))
            .await
            .unwrap();
        assert_eq!(yard.unread().await, unread, "{state}");
        assert_eq!(yard.marks().await, ["b", "c"]);
    }
}

/// A mark goes with its item: one the adapter tombstones, one a full walk no
/// longer hands, one that expires, and one refreshed and gone.
#[tokio::test]
async fn an_item_that_is_gone_leaves_no_mark() {
    let mut runs = yard_runs();
    runs.extend([
        Run("f", "north", "failed", Some(TWO)),
        Run("g", "north", "failed", Some(TWO)),
    ]);
    let yard = Yard::of(&runs).await;
    assert_eq!(yard.mark(Of::All, PRESS).await, ["a", "b", "c", "f", "g"]);

    // `a` is handed deleted; `b` is past its week in the state it was in.
    yard.hands(&[
        Run("a", "north", "deleted", Some(ONE)),
        Run("b", "north", "failed", Some("2026-11-01T10:00:00Z")),
    ]);
    yard.sync_on().await;
    assert_eq!(yard.marks().await, ["c", "f", "g"]);

    let mut conn = knobas_db::test_util::test_connector()
        .await
        .connect()
        .await
        .unwrap();
    knobas_sync::refresh::refresh_item(&mut conn, &yard.source, &yard.id("c"))
        .await
        .unwrap();
    assert_eq!(yard.marks().await, ["f", "g"]);

    yard.hands(&[Run("g", "north", "failed", Some(TWO))]);
    yard.full_sync().await;
    assert_eq!(yard.marks().await, ["g"], "f was swept");
    assert_eq!(yard.counts().await, []);

    // Expired by the engine's own pass over what nobody handed.
    let week_on = at("2026-12-20T12:00:00Z");
    yard.hands(&[]);
    let from = Some("walked".to_owned());
    knobas_sync::expiry::at(
        week_on,
        knobas_sync::run_once(&yard.pool, &yard.source, from),
    )
    .await
    .unwrap();
    assert_eq!(yard.marks().await, Vec::<String>::new());
}

/// A press during a run answers while the run is still out, though the run
/// has written the very items, and an *Undo* too. The mark is for what the
/// reader saw: an item the run brings failed anew is unread once it commits,
/// and one it left as it was is read.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_press_during_a_run_does_not_wait_for_it() {
    let mut yard = Yard::of(&yard_runs()).await;
    let (reached_tx, reached_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    yard.source.filler = knobas_sync::BATCH;
    yard.source.pause = Mutex::new(Some((reached_tx, release_rx)));
    // All of it in the batch written before the pause: `a` failed anew.
    yard.hands(&[
        Run("a", "north", "failed", Some(LATER)),
        Run("b", "north", "failed", Some(TWO)),
        Run("c", "south", "failed", Some(ONE)),
    ]);
    let yard = Arc::new(yard);
    let running = Arc::clone(&yard);
    let run = tokio::spawn(async move { running.sync_on().await });
    reached_rx.await.unwrap();

    let press = async {
        assert_eq!(yard.mark(Of::All, PRESS).await, ["a", "b", "c"]);
        assert_eq!(yard.counts().await, []);
        assert_eq!(yard.unmark(&["c"], Some(PRESS)).await, ["c"]);
        assert_eq!(yard.counts().await, [("south".into(), 1)]);
    };
    tokio::time::timeout(Duration::from_secs(10), press)
        .await
        .expect("the press waited for the run");
    assert!(!run.is_finished(), "the run is still out");
    release_tx.send(()).unwrap();
    run.await.unwrap();
    assert_eq!(yard.unread().await, ["a", "c"]);
    assert_eq!(yard.marks().await, ["b"]);
}

/// A press that waits for a run's last step marks what the reader saw before
/// it: not the failure that step commits, though it stands under the same lane
/// in the same state, nor one that failed anew in it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_press_that_waits_marks_nothing_the_reader_never_saw() {
    use sqlx::Connection as _;
    let yard = Arc::new(Yard::of(&yard_runs()).await);
    let mut step = sqlx::PgConnection::connect_with(&yard.pool.connect_options())
        .await
        .unwrap();
    let mut tx = step.begin().await.unwrap();
    // The step as the engine leaves it before it commits: the source's marks
    // held, `new` brought in beside `a`, and `b` failed anew.
    for (statement, key) in [
        (
            "select pg_advisory_xact_lock(hashtext('knobas.item_read'), hashtext($1))",
            None,
        ),
        (
            "insert into sync.item_readable
             select $1 || ':new', source_id, kind, state, finished, vals
               from sync.item_readable where entity_id = $1 || ':' || $2",
            Some("a"),
        ),
        (
            "update sync.item_readable set finished = 'later' where entity_id = $1 || ':' || $2",
            Some("b"),
        ),
    ] {
        let mut query = sqlx::query(statement).bind(&yard.source.id);
        if let Some(key) = key {
            query = query.bind(key);
        }
        query.execute(&mut *tx).await.unwrap();
    }
    let pressing = Arc::clone(&yard);
    let press = tokio::spawn(async move { pressing.mark(Of::All, PRESS).await });
    yard.until_waited_for().await;
    tx.commit().await.unwrap();
    assert_eq!(press.await.unwrap(), ["a", "c"]);
    assert_eq!(yard.unread().await, ["b", "new"]);
}

/// A mark is for the state the chip draws: another value the record holds at
/// a later candidate leaves it. And an id that comes back as another kind
/// takes its mark along, so the count it left is right.
#[tokio::test]
async fn a_mark_holds_for_the_state_drawn_and_goes_with_its_kind() {
    let mut yard = Yard::of(&yard_runs()).await;
    yard.source.other_path = true;
    yard.full_sync().await;
    yard.mark(Of::All, PRESS).await;
    *yard.source.phase.lock().unwrap() = Some("done");
    yard.full_sync().await;
    assert_eq!(yard.marks().await, ["a", "b", "c"]);

    let mut runs = yard_runs();
    runs[0].2 = "memo";
    runs.push(Run("f", "north", "failed", Some(TWO)));
    yard.hands(&runs);
    yard.full_sync().await;
    assert_eq!(yard.marks().await, ["b", "c"]);
    assert_eq!(yard.counts().await, [("north".into(), 1)], "f is new");
}

/// The marks outlive a mirror that is filled anew, as after a restore, and a
/// declaration that reads the same items by other paths: nothing read turns
/// red by either.
#[tokio::test]
async fn marks_outlive_an_empty_mirror_and_another_declaration() {
    let mut yard = Yard::of(&yard_runs()).await;
    yard.mark(Of::Under(&[yard.id("north")]), PRESS).await;

    yard.source.other_path = true;
    assert_eq!(yard.counts().await, [("south".into(), 1)], "read at once");
    yard.full_sync().await;
    assert_eq!(yard.counts().await, [("south".into(), 1)]);

    // A restore brings the `knobas` schema and an empty mirror.
    for emptied in [
        "delete from sync.item where source_id = $1",
        "delete from sync.item_readable where source_id = $1",
        "delete from sync.item_readable_paths where source_id = $1",
        "delete from sync.kind_count where source_id = $1",
        "delete from sync.kind_count_paths where source_id = $1",
    ] {
        sqlx::query(emptied)
            .bind(&yard.source.id)
            .execute(&yard.pool)
            .await
            .unwrap();
    }
    yard.full_sync().await;
    assert_eq!(yard.unread().await, ["c"]);
    assert_eq!(yard.marks().await, ["a", "b"]);
}

/// The newest unread items with their records, at most as many as asked, and
/// none of a kind that declares nothing readable.
#[tokio::test]
async fn the_newest_unread_items_are_handed_and_a_silent_kind_has_none() {
    let mut yard = Yard::of(&yard_runs()).await;
    yard.mark(Of::Items(&[yard.id("a")]), PRESS).await;
    let paths = yard.source.paths();
    let newest = newest_unread(&yard.pool, &yard.ask(&paths, Of::All), 1)
        .await
        .unwrap();
    let ids: Vec<&str> = newest.iter().map(|(id, _, _)| id.as_str()).collect();
    assert_eq!(ids, [yard.id("b")], "b finished after c");
    assert_eq!(newest[0].1["finished"], TWO);

    yard.source.readable = false;
    assert_eq!(yard.unread().await, Vec::<String>::new());
    assert_eq!(yard.counts().await, []);
    assert_eq!(yard.mark(Of::All, LATER).await, Vec::<String>::new());
}

/// A source removed with its items takes its marks; one removed with its
/// items kept keeps them.
#[tokio::test]
async fn a_purged_source_takes_its_marks() {
    for (purged, left) in [(true, 0), (false, 3)] {
        let yard = Yard::of(&yard_runs()).await;
        yard.mark(Of::All, PRESS).await;
        config::delete(&yard.pool, &yard.source.id, purged)
            .await
            .unwrap();
        assert_eq!(yard.marks().await.len(), left, "purged: {purged}");
    }
}

/// A source removed with its items while a press is out takes the marks that
/// press writes too.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_source_removed_during_a_press_takes_its_marks() {
    let yard = Yard::of(&yard_runs()).await;
    yard.mark(Of::Items(&[yard.id("b")]), PRESS).await;
    let mut press = yard.pool.begin().await.unwrap();
    sqlx::query("select pg_advisory_xact_lock(hashtext('knobas.item_read'), hashtext($1))")
        .bind(&yard.source.id)
        .execute(&mut *press)
        .await
        .unwrap();
    let (pool, id) = (yard.pool.clone(), yard.source.id.clone());
    let delete = tokio::spawn(async move { config::delete(&pool, &id, true).await });
    yard.until_waited_for().await;
    sqlx::query(
        "insert into knobas.item_read (entity_id, source_id, kind, state, vals)
         values ($1 || ':a', $1, 'run', 'failed', 1)",
    )
    .bind(&yard.source.id)
    .execute(&mut *press)
    .await
    .unwrap();
    press.commit().await.unwrap();
    assert!(delete.await.unwrap().unwrap());
    assert_eq!(yard.marks().await, Vec::<String>::new());
    let left: i64 =
        sqlx::query_scalar("select count(*) from knobas.item_read_count where source_id = $1")
            .bind(&yard.source.id)
            .fetch_one(&yard.pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
}
