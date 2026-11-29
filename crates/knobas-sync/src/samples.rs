//! A sample on a state change, otherwise at most one a minute: the
//! knobas-owned timeseries (issues #443, #1190).
//!
//! Since #1190 a poll is not always a sample: [`append`] writes a monitor's
//! row only when its state differs from the last sample's or that sample is a
//! minute old. [`crate::alerts::reconcile`] reads the newest sample and the
//! open alert, so an unchanged state decides what it decided last run and a
//! changed one is always sampled on the run that sees it.
//!
//! Spec #427: *"At the end of every run of a source that emits `monitor`, the
//! engine appends one sample per live monitor (state, response time, taken at)
//! … Warn is derived from the response-time threshold setting at sample time.
//! Samples live in a knobas-owned table swept by the retention setting through
//! the existing retention tick; they are in the backup and out of the share
//! export."*
//!
//! # Why the engine keeps a history a source will not
//!
//! Uptime Kuma prunes its own heartbeats to a day, and `/metrics` -- the only
//! endpoint an API key opens (contract §4.2 E) -- publishes one number per
//! monitor with no history behind it and no clock in it. A monitor's past
//! therefore exists only if knobas writes it down as it goes.
//!
//! # A poll, not a change
//!
//! The row is written for every **live** monitor on every run, whether or not
//! the run emitted that monitor. That is not an accident of where the code
//! sits: the Kuma adapter's cursor is a digest of the last corpus, so an
//! unchanged Kuma emits *nothing at all* (contract battery clause 2), and a
//! timeseries built out of emitted items would go quiet on exactly the
//! monitors that are steadily up. Reading the mirror instead is also what
//! makes the *other* direction free: a monitor the run tombstoned is not in
//! `sync.live_item` any more, so "a monitor absent from this run gets no
//! sample" is a property of the view rather than a rule anyone maintains.
//!
//! # What this module owns, and what it borrows
//!
//! It owns the sample: what one is, the two settings that shape it, and the
//! retention rule that takes it away. It owns no clock -- [`prune`] takes
//! `now` as a parameter, the shape `knobas_app::time::passive::prune` has, so
//! a fixture can place the horizon; `knobas_app::backup::tick` is the one
//! wall-clock loop in the app and calls it from there. The rule stays with the
//! thing it is about; the clock stays where the app already keeps one.
//!
//! # Reading a monitor's state and response time (ADR-0007, #277, #1224)
//!
//! Both come from the adapter's **declared** paths and never from a key
//! spelled here: the state from `status_name`, the reading from
//! `response_time` (#1224, which the monitoring role requires). Both reads
//! keep ADR-0007's three requirements:
//!
//! 1. **It misses, never guesses.** A payload whose declared reading is
//!    absent, not a number, negative, or one no `i32` can hold, and a source
//!    that declares no reading at all: every one of them is `None`, and a
//!    sample with no reading derives no *warn*. The same applies to the
//!    state: a declaration that resolves to nothing, or to a word [`STATES`]
//!    does not hold, is `None` rather than a new state word.
//! 2. **One named place**, [`sample_of`] -- with `response_time_of`, its one
//!    private helper and its only caller -- reached from [`append`] and from
//!    nowhere else.
//! 3. **The failure direction is absence**, pinned by this module's own tests
//!    and by `tests/it/samples.rs`'
//!    `a_monitor_whose_state_does_not_resolve_is_sampled_as_a_miss` and
//!    `a_source_declaring_no_state_path_samples_no_state`. A drifted read
//!    yields a row whose state is null, which draws as a gap in the Monitors
//!    tab's bar and opens no alert -- never a *down* nobody is having.

use chrono::{DateTime, Duration, Utc};
use knobas_core::payload::{KindPaths, PayloadPath};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};

/// The entity kind a sample is a sample *of*.
///
/// The engine samples any source declaring this kind, not Uptime Kuma by
/// name: spec #427 says "a source that emits `monitor`", and a second
/// monitoring source would be one more configured source and no new code here.
pub const KIND: &str = "monitor";

/// The `knobas.setting` key holding the response time, in milliseconds, above
/// which an otherwise-up monitor samples as [`WARN`].
///
/// `knobas.setting` again, so neither setting needs a migration of its own --
/// the reasoning `backup::SCHEDULE_KEY` and `time::passive::SETTING_KEY`
/// record. Namespaced `monitoring.` because M4.1's alert notification category
/// will want its own.
pub const THRESHOLD_KEY: &str = "monitoring.response_time_warn_ms";

/// The `knobas.setting` key holding how many days of samples knobas keeps.
pub const RETENTION_KEY: &str = "monitoring.sample_retention_days";

/// Where *warn* begins when nobody has said otherwise: 1500 ms (spec #427,
/// story 56, and the roadmap's "One global response-time threshold (default
/// 1500 ms) makes the *warn* state").
pub const DEFAULT_THRESHOLD_MS: i64 = 1500;

/// How long knobas keeps a sample when nobody has said otherwise: ninety days
/// (spec #427, story 55, "so that history outlives Kuma's one-day pruning").
pub const DEFAULT_RETENTION_DAYS: i64 = 90;

/// The state words a sample may carry.
///
/// `up`, `down` and `warn` are `CONTEXT.md`'s **Monitor** vocabulary and the
/// health rollup's order; `pending` and `maintenance` are states Uptime Kuma
/// has that the rollup has no word for, kept because a sample records what was
/// seen and the rollup is a different question. **Anything else is a miss**
/// (see the module header), and this list is the same one migration `0021`'s
/// CHECK constraint holds, pinned by
/// `the_state_words_are_the_ones_the_column_accepts`.
pub const STATES: &[&str] = &["up", "down", "warn", "pending", "maintenance"];

/// The state a monitor answering inside the threshold is in.
pub const UP: &str = "up";

/// The state knobas derives, and Uptime Kuma does not have.
pub const WARN: &str = "warn";

/// One whole-number `knobas.setting` row: where it lives, what it is when
/// nothing is stored, and the range it is held to.
///
/// A type rather than two triples of constants and four near-identical
/// accessors, which is what this was before the code review: "read this key,
/// default it, clamp it" and "clamp this, store it, answer with it" are one
/// rule each, and a second copy of either is a second place for the clamp to
/// stop matching the default.
struct Bounded {
    key: &'static str,
    default: i64,
    range: std::ops::RangeInclusive<i64>,
}

/// Where *warn* begins, and the widest it may be set: ten minutes.
///
/// The bound is not a preference. A threshold read back from a hand-edited row
/// or written by a settings dialog is clamped on both sides, so nothing
/// downstream has to ask whether the number it was handed is in range.
const THRESHOLD: Bounded = Bounded {
    key: THRESHOLD_KEY,
    default: DEFAULT_THRESHOLD_MS,
    range: 0..=600_000,
};

/// How long samples are kept, between one day and ten years.
///
/// The floor is one and not zero for [`prune`]'s sake: a retention of zero
/// would put the horizon at *now* and take every sample the poll a second ago
/// wrote, which is a table that is always empty rather than a retention rule.
const RETENTION: Bounded = Bounded {
    key: RETENTION_KEY,
    default: DEFAULT_RETENTION_DAYS,
    range: 1..=3650,
};

impl Bounded {
    /// The stored value brought into range, or the default when nothing is
    /// stored.
    ///
    /// Absent and *unreadable* are the same answer on purpose, the rule
    /// `backup::read_setting` records: a value that has stopped parsing is a
    /// thing this feature cannot read, and the response to "I cannot read your
    /// threshold" is the ratified default, not a failed sync.
    async fn read<'e, E>(&self, db: E) -> Result<i64, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = Postgres>,
    {
        let stored: Option<Value> =
            sqlx::query_scalar("select value from knobas.setting where key = $1")
                .bind(self.key)
                .fetch_optional(db)
                .await?;
        Ok(stored
            .and_then(|value| value.as_i64())
            .map_or(self.default, |value| self.clamped(value)))
    }

    /// Store `value`, clamped, and answer with what is now stored.
    ///
    /// Takes an executor rather than the pool so [`set_settings`] can write
    /// both settings inside one transaction.
    async fn write<'e, E>(&self, db: E, value: i64) -> Result<i64, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = Postgres>,
    {
        let value = self.clamped(value);
        sqlx::query(
            "insert into knobas.setting (key, value) values ($1, $2)
             on conflict (key) do update set value = excluded.value, updated_at = now()",
        )
        .bind(self.key)
        .bind(Value::from(value))
        .execute(db)
        .await?;
        Ok(value)
    }

    fn clamped(&self, value: i64) -> i64 {
        value.clamp(*self.range.start(), *self.range.end())
    }
}

/// What one poll saw of one monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    /// One of [`STATES`], or `None` for a miss -- see the module header.
    pub state: Option<&'static str>,
    /// The monitor's last reading in milliseconds, or `None` when the source
    /// had none to give.
    pub response_time_ms: Option<i32>,
}

/// What one payload samples as, under `threshold_ms`.
///
/// The one place a payload is read outside an adapter here (ADR-0007
/// requirement 2). `declared` is the adapter's declaration for the `monitor`
/// kind: its `status_name` and `response_time` candidates, each empty when it
/// declares none, which is a source saying nothing and therefore a miss.
///
/// **Warn replaces `up` and nothing else.** A monitor that is down stays down
/// however fast it answered: the rollup order is down > warn > up, so reading
/// a slow *down* as *warn* would be knobas making an outage look milder. A
/// `pending` or `maintenance` monitor is not being watched for latency either.
#[must_use]
pub fn sample_of(payload: &Value, declared: &KindPaths, threshold_ms: i64) -> Sample {
    let response_time_ms = response_time_of(payload, &declared.response_time);
    let word = knobas_core::payload::resolve_string(payload, &declared.status_name);
    let state = word
        .as_deref()
        .and_then(|word| STATES.iter().copied().find(|known| *known == word));
    let over = matches!(response_time_ms, Some(ms) if i64::from(ms) > threshold_ms);
    Sample {
        state: match state {
            Some(UP) if over => Some(WARN),
            other => other,
        },
        response_time_ms,
    }
}

/// The reading a payload carries, in whole milliseconds, or nothing.
///
/// Everything unusable is `None` and never a zero: no declared reading, one
/// that is a string or an object, a negative number (Uptime Kuma's `-1` for a
/// check that did not answer, which the adapter already drops --
/// [`resolve_number`](knobas_core::payload::resolve_number) refuses it again
/// because this module is not entitled to assume which source it is looking
/// at), and one too large for the column. `0` would be a claim about a check
/// that did not happen.
fn response_time_of(payload: &Value, declared: &[PayloadPath]) -> Option<i32> {
    let ms = knobas_core::payload::resolve_number(payload, declared)?;
    if ms > f64::from(i32::MAX) {
        return None;
    }
    // `round`, not `trunc`: a reading of 1500.6 ms is nearer 1501, and the
    // threshold comparison happens after this so the two agree on one number.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "bounded to 0..=i32::MAX two lines above"
    )]
    Some(ms.round() as i32)
}

/// What `descriptor` declares of a monitor (its state and its response time),
/// when it declares the [`KIND`] at all.
///
/// `Some(KindPaths::default())` is *this source emits monitors and says
/// nothing about where their state or reading lives*, which is a miss per
/// monitor and still a row per
/// monitor. `None` is *this source emits no monitors*, and it is a **saved
/// round trip rather than a safety check** -- the rule
/// `run_locked`'s `!sweep_kinds.is_empty()` comment states about itself, and
/// stated here for the same reason. [`append`]'s roster read is filtered on
/// `kind = 'monitor'`, so a source with no monitors would read an empty
/// roster and write nothing anyway; what this saves is the query.
///
/// Measured, not assumed: breaking *either* guard alone leaves
/// `tests/it/samples.rs`' `a_source_that_emits_no_monitor_kind_writes_no_samples`
/// green, because each is sufficient on its own. The read's filter is the one
/// that is load-bearing in general -- spec #427 says "a source that emits
/// `monitor`", not "a source that emits only monitors" -- and
/// `a_source_that_emits_two_kinds_samples_only_its_monitors` is the fixture
/// that can tell the two apart.
#[must_use]
pub(crate) fn monitor_paths(descriptor: &knobas_source::SourceDescriptor) -> Option<KindPaths> {
    descriptor
        .entity_kinds
        .iter()
        .any(|kind| kind.id == KIND)
        .then(|| {
            descriptor
                .payload_paths
                .iter()
                .find(|paths| paths.kind == KIND)
                .cloned()
                .unwrap_or_default()
        })
}

/// How old a monitor's last sample must be, in seconds, before an unchanged
/// state is sampled again (issue #1190, spec #1186): one minute.
pub const MIN_INTERVAL_SECONDS: i64 = 60;

/// One live monitor and what its newest sample says, as the run reads it.
///
/// `last_taken` is `None` for a monitor never sampled. `last_old` is decided by
/// the database against the transaction's own `now()`, the instant the new row
/// would carry, so the age is measured on one clock.
#[derive(sqlx::FromRow)]
struct Live {
    entity_id: String,
    payload: Value,
    last_taken: bool,
    last_state: Option<String>,
    last_old: bool,
}

/// Every live monitor of a source with its newest sample, if any. `$3` is
/// [`MIN_INTERVAL_SECONDS`]; `$4`, when not null, narrows the roster to one
/// monitor (a refresh's, ADR-0031).
const LIVE_WITH_LAST: &str = "select i.entity_id, i.payload,
            l.id is not null as last_taken, l.state as last_state,
            coalesce(l.taken_at <= now() - make_interval(secs => $3::int), false) as last_old
       from sync.live_item i
       left join lateral (
            select s.id, s.state, s.taken_at from knobas.monitor_sample s
             where s.entity_id = i.entity_id
             order by s.taken_at desc, s.id desc limit 1) l on true
      where i.source_id = $1 and i.kind = $2
        and ($4::text is null or i.entity_id = $4)";

/// Whether this run writes a sample for `row`: never sampled, the *state*
/// differs from the last sample's (a miss counts as a state of its own), or
/// the last sample is at least [`MIN_INTERVAL_SECONDS`] old. A response-time
/// change alone is none of these.
fn is_due(row: &Live, state: Option<&str>) -> bool {
    !row.last_taken || row.last_state.as_deref() != state || row.last_old
}

/// Append a sample for each live monitor of `source_id` whose state changed or
/// whose last sample is a minute old (see [`is_due`]), inside the run's own
/// transaction.
///
/// Called from `run_locked` **after** the sweep and before the cursor update,
/// so that a monitor this very run tombstoned is already out of
/// `sync.live_item` and gets no row. Inside the transaction, so a run that
/// fails leaves no samples claiming to have seen something it never committed.
///
/// One `select` and one `insert … select unnest(…)`, whatever the roster size.
///
/// `only` is a **refresh**'s monitor (ADR-0031): a refresh read that one
/// monitor, so it samples that one alone. A sample says what was seen at its
/// instant, and the rest of the roster was not seen then.
///
/// # Errors
///
/// [`sqlx::Error`] if either statement fails; the caller rolls the run back.
pub(crate) async fn append(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
    declared: &KindPaths,
    only: Option<&str>,
) -> Result<u64, sqlx::Error> {
    let threshold = THRESHOLD.read(&mut **tx).await?;

    let live: Vec<Live> = sqlx::query_as(LIVE_WITH_LAST)
        .bind(source_id)
        .bind(KIND)
        .bind(MIN_INTERVAL_SECONDS)
        .bind(only)
        .fetch_all(&mut **tx)
        .await?;
    if live.is_empty() {
        return Ok(0);
    }

    let mut ids: Vec<String> = Vec::with_capacity(live.len());
    let mut states: Vec<Option<String>> = Vec::with_capacity(live.len());
    let mut readings: Vec<Option<i32>> = Vec::with_capacity(live.len());
    for row in live {
        let sample = sample_of(&row.payload, declared, threshold);
        if !is_due(&row, sample.state) {
            continue;
        }
        ids.push(row.entity_id);
        states.push(sample.state.map(ToOwned::to_owned));
        readings.push(sample.response_time_ms);
    }
    if ids.is_empty() {
        return Ok(0);
    }

    // `taken_at` is left to the column default, which is `now()` -- the
    // **transaction** timestamp, so every row of one poll carries one instant
    // and "the samples of this run" is an equality rather than a window.
    let written = sqlx::query(
        "insert into knobas.monitor_sample (entity_id, state, response_time_ms)
         select * from unnest($1::text[], $2::text[], $3::int[])",
    )
    .bind(&ids)
    .bind(&states)
    .bind(&readings)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    Ok(written)
}

/// Delete every sample older than the retention setting reaches back to, and
/// every Monitors half-hour (`0099`) older than two days.
///
/// `now` is a parameter and not a clock, so a fixture can place the horizon --
/// the shape `knobas_app::time::passive::prune` has, and for its reason.
///
/// No stamp beside it, which is the one way this differs from the observation
/// sweep: that one records what it swept because a *day read* has to know
/// whether its evidence is complete, and no reader of a sample asks that
/// question -- a bar draws the samples there are.
///
/// # Errors
///
/// [`sqlx::Error`] if the read of the setting or the delete fails.
pub async fn prune(pool: &PgPool, now: DateTime<Utc>) -> Result<u64, sqlx::Error> {
    let days = retention_days(pool).await?;
    let taken = sqlx::query("delete from knobas.monitor_sample where taken_at < $1")
        .bind(now - Duration::days(days))
        .execute(pool)
        .await?
        .rows_affected();
    // The Monitors tab's half-hours (`0099`) draw the last day only: two days
    // are kept, whatever the samples' retention.
    sqlx::query("delete from knobas.monitor_half_hour where at < $1")
        .bind(now - Duration::days(2))
        .execute(pool)
        .await?;
    Ok(taken)
}

/// Where *warn* begins today, in milliseconds.
///
/// # Errors
/// [`sqlx::Error`] if the read fails.
pub async fn threshold_ms(pool: &PgPool) -> Result<i64, sqlx::Error> {
    THRESHOLD.read(pool).await
}

/// Move where *warn* begins, and answer with what is now stored.
///
/// Clamped on the way in, the rule `BackupSchedule::clamped` follows: a
/// settings dialog and a hand-edited row are both places a number arrives
/// from, and only one of them has a spinner on it.
///
/// # Errors
/// [`sqlx::Error`] if the write fails.
pub async fn set_threshold_ms(pool: &PgPool, ms: i64) -> Result<i64, sqlx::Error> {
    THRESHOLD.write(pool, ms).await
}

/// How many days of samples knobas keeps today.
///
/// # Errors
/// [`sqlx::Error`] if the read fails.
pub async fn retention_days(pool: &PgPool) -> Result<i64, sqlx::Error> {
    RETENTION.read(pool).await
}

/// Change how long samples are kept, and answer with what is now stored.
///
/// # Errors
/// [`sqlx::Error`] if the write fails.
pub async fn set_retention_days(pool: &PgPool, days: i64) -> Result<i64, sqlx::Error> {
    RETENTION.write(pool, days).await
}

/// Store both settings at once, clamped, and answer with what is now stored.
///
/// **One transaction, because they are one save.** The settings surface edits
/// them on one section and presses one button, so a write that stored the
/// retention and then failed on the threshold would leave the database in a
/// state nobody asked for and the dialog reporting a failure -- the half-saved
/// case the single DTO on the bridge exists to rule out. Either both rows move
/// or neither does.
///
/// # Errors
///
/// [`sqlx::Error`] if either write or the commit fails; nothing is stored.
pub async fn set_settings(
    pool: &PgPool,
    retention_days: i64,
    threshold_ms: i64,
) -> Result<(i64, i64), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let days = RETENTION.write(&mut *tx, retention_days).await?;
    let ms = THRESHOLD.write(&mut *tx, threshold_ms).await?;
    tx.commit().await?;
    Ok((days, ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_at(path: &str) -> Vec<PayloadPath> {
        vec![PayloadPath::of([path])]
    }

    /// Uptime Kuma's declaration: the state at `state`, the reading at
    /// `response_time_ms`.
    fn kuma() -> KindPaths {
        KindPaths {
            kind: KIND.into(),
            status_name: state_at("state"),
            response_time: state_at("response_time_ms"),
            ..KindPaths::default()
        }
    }

    fn monitor(state: Value, response_time_ms: Value) -> Value {
        serde_json::json!({ "state": state, "response_time_ms": response_time_ms })
    }

    /// The list this module holds and the list the column accepts are one
    /// list, and the file that says so is the migration.
    ///
    /// A word added here and not there is a failed insert on every poll that
    /// sees it -- green in every unit test, red only against a real database.
    #[test]
    fn the_state_words_are_the_ones_the_column_accepts() {
        let migration =
            include_str!("../../knobas-db/migrations/0021_a_sample_per_poll_per_monitor.sql");
        let check = migration
            .split("monitor_sample_state_chk")
            .nth(1)
            .expect("the constraint is in the migration");
        for state in STATES {
            assert!(
                check.contains(&format!("'{state}'")),
                "`{state}` is a state this module writes and the column refuses"
            );
        }
        assert_eq!(
            check.matches('\'').count(),
            STATES.len() * 2,
            "the column accepts a word this module never writes"
        );
    }

    #[test]
    fn a_slow_up_monitor_is_warn_and_a_quick_one_is_up() {
        let paths = kuma();
        assert_eq!(
            sample_of(&monitor("up".into(), 1501.into()), &paths, 1500),
            Sample {
                state: Some(WARN),
                response_time_ms: Some(1501)
            }
        );
        assert_eq!(
            sample_of(&monitor("up".into(), 1500.into()), &paths, 1500),
            Sample {
                state: Some(UP),
                response_time_ms: Some(1500)
            },
            "*at* the threshold is not over it"
        );
    }

    /// The rollup order is down > warn > up, so warn is never a milder
    /// reading of a broken monitor.
    #[test]
    fn only_an_up_monitor_becomes_warn() {
        let paths = kuma();
        for state in ["down", "pending", "maintenance"] {
            let sample = sample_of(&monitor(state.into(), 9000.into()), &paths, 1500);
            assert_eq!(
                sample.state,
                Some(state),
                "a {state} monitor answering slowly is still {state}"
            );
        }
    }

    /// Requirement 1 and 3 of ADR-0007, in one place: every unusable shape
    /// misses, and a miss is an absence rather than a wrong value.
    #[test]
    fn every_unusable_shape_is_a_miss() {
        let paths = kuma();
        let cases = [
            ("no state key at all", serde_json::json!({})),
            ("a null state", monitor(Value::Null, 35.into())),
            ("a state that is not a string", monitor(7.into(), 35.into())),
            ("a blank state", monitor("   ".into(), 35.into())),
            (
                "a word this module has no meaning for",
                monitor("bewildered".into(), 35.into()),
            ),
        ];
        for (why, payload) in cases {
            assert_eq!(
                sample_of(&payload, &paths, 1500).state,
                None,
                "{why} should miss"
            );
        }

        let readings = [
            ("absent", serde_json::json!({ "state": "up" })),
            ("null", monitor("up".into(), Value::Null)),
            ("a string", monitor("up".into(), "35".into())),
            ("Kuma's -1 sentinel", monitor("up".into(), (-1).into())),
            (
                "wider than the column",
                monitor("up".into(), serde_json::json!(4e9)),
            ),
        ];
        for (why, payload) in readings {
            let sample = sample_of(&payload, &paths, 1500);
            assert_eq!(sample.response_time_ms, None, "{why} should miss");
            assert_eq!(
                sample.state,
                Some(UP),
                "{why} leaves the state alone: no reading derives no warn"
            );
        }
    }

    /// The declaration decides where to look, not this module (#277).
    #[test]
    fn the_declared_path_is_what_is_read() {
        let payload = serde_json::json!({ "state": "up", "elsewhere": "down" });
        assert_eq!(
            sample_of(
                &payload,
                &KindPaths {
                    status_name: state_at("elsewhere"),
                    ..kuma()
                },
                1500
            )
            .state,
            Some("down"),
            "the declaration points at `elsewhere` and that is what is read"
        );
        assert_eq!(
            sample_of(&payload, &KindPaths::default(), 1500).state,
            None,
            "a source that declares nothing gets no state, not the obvious key"
        );
    }

    /// The reading is the declared one too (#1224): a source that declares
    /// its response time elsewhere is read there, and one that declares none
    /// has no reading -- so no *warn* -- whatever key its payload carries.
    #[test]
    fn the_declared_response_time_is_what_is_read() {
        let payload = serde_json::json!({
            "state": "up", "response_time_ms": 9000, "latency": 12
        });
        let elsewhere = KindPaths {
            response_time: state_at("latency"),
            ..kuma()
        };
        assert_eq!(
            sample_of(&payload, &elsewhere, 1500),
            Sample {
                state: Some(UP),
                response_time_ms: Some(12)
            }
        );
        let undeclared = KindPaths {
            response_time: Vec::new(),
            ..kuma()
        };
        assert_eq!(
            sample_of(&payload, &undeclared, 1500),
            Sample {
                state: Some(UP),
                response_time_ms: None
            },
            "no declaration is a miss, not the obvious key"
        );
    }

    /// A reading is rounded once, and the threshold is compared against the
    /// rounded number, so the stored row and the derived state agree.
    #[test]
    fn a_reading_is_rounded_and_the_threshold_reads_the_rounded_number() {
        let paths = kuma();
        let sample = sample_of(
            &monitor("up".into(), serde_json::json!(1500.6)),
            &paths,
            1500,
        );
        assert_eq!(
            sample,
            Sample {
                state: Some(WARN),
                response_time_ms: Some(1501)
            }
        );
    }

    /// The clamp, on both sides of both settings, without a database.
    ///
    /// `clamped` is what `read` applies to a stored row and `write` applies to
    /// what a dialog posts, so this is the one rule and not a copy of it.
    #[test]
    fn a_setting_out_of_range_is_brought_back_into_it() {
        assert_eq!(THRESHOLD.clamped(-9), 0);
        assert_eq!(THRESHOLD.clamped(i64::MAX), 600_000);
        assert_eq!(THRESHOLD.clamped(1500), 1500);
        assert_eq!(RETENTION.clamped(0), 1, "never zero days");
        assert_eq!(RETENTION.clamped(i64::MIN), 1);
        assert_eq!(RETENTION.clamped(90), 90);
        assert_eq!(
            (THRESHOLD.default, RETENTION.default),
            (DEFAULT_THRESHOLD_MS, DEFAULT_RETENTION_DAYS),
            "the constants the settings surface reads are these two"
        );
        assert_eq!(
            (THRESHOLD.key, RETENTION.key),
            (THRESHOLD_KEY, RETENTION_KEY)
        );
    }

    /// A descriptor's kinds decide whether a source is sampled at all, and its
    /// declarations decide what is read -- two questions with two answers.
    #[test]
    fn a_source_with_no_monitor_kind_has_no_monitor_paths() {
        let mut descriptor = knobas_source::SourceDescriptor {
            id: "fake".into(),
            adapter_kind: "fake".into(),
            name: "Fake".into(),
            capabilities: Vec::new(),
            adapter_version: "0".into(),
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
            credential_spelling: None,
            undeclared_reasons: Default::default(),
            code_pages: None,
            by_hand_by_default: false,
            search_aliases: Vec::new(),
            passwords: None,
            write_ops: Vec::new(),
            entity_kinds: vec![knobas_source::KindInfo {
                id: "ticket".into(),
                label: "Ticket".into(),
                plural: "Tickets".into(),
                monogram: "TI".into(),
                full_sync_exhaustive: true,
                refreshes: true,
                title_stays_in_mirror: false,
            }],
            config_schema: serde_json::json!({}),
            payload_paths: Vec::new(),
        };
        assert_eq!(monitor_paths(&descriptor), None);

        descriptor.entity_kinds.push(knobas_source::KindInfo {
            id: KIND.into(),
            label: "Monitor".into(),
            plural: "Monitors".into(),
            monogram: "MO".into(),
            full_sync_exhaustive: true,
            refreshes: true,
            title_stays_in_mirror: false,
        });
        assert_eq!(
            monitor_paths(&descriptor),
            Some(KindPaths::default()),
            "a source that emits monitors and declares no path is sampled, and misses"
        );

        descriptor.payload_paths.push(kuma());
        assert_eq!(monitor_paths(&descriptor), Some(kuma()));
    }
}
