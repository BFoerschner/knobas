//! Schema migrations, embedded in the binary and applied at startup.
//!
//! `sqlx::migrate!` bakes `migrations/` into the executable at compile time,
//! so a shipped build carries its own schema; `build.rs` reruns the build when
//! the directory changes.
//!
//! A migration's file, comments included, is frozen once released: sqlx
//! checksums the whole file, and an edited one fails startup on every database
//! that applied it (#2327). Change the schema with a new migration and append
//! its line to `migrations.sha384`. This module's test fails when a file no
//! longer matches its pinned line, or a file has no line; a changed line in the
//! list is a diff for review to catch.
//!
//! # Line endings
//!
//! A checksum is of the file's bytes, so the same migration checked out with
//! CRLF hashes differently. Builds before 2026-11-11 made on Windows did that:
//! the runner's git converted line endings, and every Windows database recorded
//! the CRLF checksums, which a Mac or Linux build refused (and the reverse).
//! `.gitattributes` now keeps the files LF on every checkout, and [`run`]
//! accepts a recorded checksum of the same migration with the other line
//! endings, rewriting it to the embedded one first
//! ([`adopt_other_line_endings`]).
//!
//! # A file changed before its release
//!
//! Two migrations of PR #2479 changed while the PR was a draft
//! ([`SUPERSEDED`]): `0093` and `0094` each wrote `sync.item_initial` in one
//! pass before the window opened, and the long-words pass (2026-11-16) took
//! the pass out of both for a fill behind the app (`0095`). No release
//! carried the first files, but the profiles the draft was run on recorded
//! their checksums. [`run`] accepts those two and rewrites them, as it does
//! the other line endings: what the first files left is a table `0095`'s
//! fill reads as it reads an empty one.
//!
//! `0109` (spec #2638) changed in its header comment alone before any
//! release carried it, so the integration branch's profiles open too.

/// Bring `pool`'s database up to the current schema.
///
/// Re-entrant: sqlx records what it applied in `_sqlx_migrations` and takes an
/// advisory lock, so running this repeatedly -- or concurrently from several
/// connections -- applies each migration exactly once.
///
/// On a one-connection pool of its own, opened with `pool`'s options but no
/// `statement_timeout`: the app's pool carries one
/// ([`crate::embedded::UI_STATEMENT_TIMEOUT`], #745), and a migration that
/// rewrites the mirror on a large database may legitimately run past it
/// (`0027` measured 6.9 s at 100,000 rows). A pool of its own rather than a
/// connection borrowed from `pool`, so a cleared limit never goes back into
/// the app's pool.
///
/// # Errors
///
/// Returns [`crate::DbError::Migrate`] if a migration fails to apply, or if an
/// already-applied migration's checksum no longer matches the embedded file;
/// [`crate::DbError::Sqlx`] if no connection can be had.
pub async fn run(pool: &sqlx::PgPool) -> Result<(), crate::DbError> {
    run_reporting(pool, |_| {}).await
}

/// [`run`], telling `report` about each migration before it runs (#3004): what
/// the boot screen counts. A database with nothing pending reports nothing.
///
/// # Errors
///
/// As [`run`].
pub async fn run_reporting(
    pool: &sqlx::PgPool,
    report: impl FnMut(Migrating<'_>) + Send,
) -> Result<(), crate::DbError> {
    run_with_reporting(&sqlx::migrate!("./migrations"), pool, report).await
}

/// How far a run is, as a migration starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migrating<'a> {
    /// The migrations this run has applied.
    pub done: usize,
    /// The migrations that were pending when this run began, `running` among
    /// them.
    pub total: usize,
    /// What sqlx calls the one that runs now: its file name's words, such as
    /// *the names a run changed*.
    pub running: &'a str,
}

/// The greatest migration version this build embeds: the schema it migrates a database to.
/// The update page compares it with a release's `knobas.schema` to say whether that release
/// changes the database (ADR-0052).
#[must_use]
pub fn newest() -> i64 {
    sqlx::migrate!("./migrations")
        .iter()
        .map(|migration| migration.version)
        .max()
        .unwrap_or(0)
}

/// [`run`] with another set of migrations: what a test uses to stand for a
/// build whose files had other line endings.
///
/// # Errors
///
/// As [`run`].
pub async fn run_with(
    migrator: &sqlx::migrate::Migrator,
    pool: &sqlx::PgPool,
) -> Result<(), crate::DbError> {
    run_with_reporting(migrator, pool, |_| {}).await
}

/// [`run_reporting`] with another set of migrations, as [`run_with`] is
/// [`run`] with one.
///
/// # Errors
///
/// As [`run`].
pub async fn run_with_reporting(
    migrator: &sqlx::migrate::Migrator,
    pool: &sqlx::PgPool,
    report: impl FnMut(Migrating<'_>) + Send,
) -> Result<(), crate::DbError> {
    let options = (*pool.connect_options())
        .clone()
        .options([("statement_timeout", "0")]);
    let migrating = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    let outcome = async {
        adopt_other_line_endings(migrator, &migrating).await?;
        let mut conn = migrating.acquire().await?;
        let mut counted = Counted {
            conn: &mut conn,
            versions: migrator
                .iter()
                .filter(|m| !m.migration_type.is_down_migration())
                .map(|m| m.version)
                .collect(),
            done: 0,
            total: 0,
            report,
        };
        // What `Migrator::run` does with the connection it acquires.
        migrator.run_direct(None, &mut counted, false).await?;
        Ok::<(), crate::DbError>(())
    }
    .await;
    migrating.close().await;
    outcome
}

type Step<'e, T> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, sqlx::migrate::MigrateError>> + Send + 'e>>;

/// The connection sqlx's migrator runs on, counting what the migrator does:
/// the pending ones are the embedded versions missing from the list the
/// migrator itself reads, under its own lock, and the applied ones are the
/// [`apply`](sqlx::migrate::Migrate::apply) calls that came back well. So the
/// count costs no query of its own, and a second process that migrated first
/// leaves nothing to count. Every call goes to the connection as it is.
struct Counted<'c, F> {
    conn: &'c mut sqlx::PgConnection,
    /// The versions the migrator would run on an empty database.
    versions: Vec<i64>,
    done: usize,
    total: usize,
    report: F,
}

impl<F: FnMut(Migrating<'_>) + Send> sqlx::migrate::Migrate for Counted<'_, F> {
    fn create_schema_if_not_exists<'e>(&'e mut self, schema_name: &'e str) -> Step<'e, ()> {
        self.conn.create_schema_if_not_exists(schema_name)
    }

    fn ensure_migrations_table<'e>(&'e mut self, table_name: &'e str) -> Step<'e, ()> {
        self.conn.ensure_migrations_table(table_name)
    }

    fn dirty_version<'e>(&'e mut self, table_name: &'e str) -> Step<'e, Option<i64>> {
        self.conn.dirty_version(table_name)
    }

    fn list_applied_migrations<'e>(
        &'e mut self,
        table_name: &'e str,
    ) -> Step<'e, Vec<sqlx::migrate::AppliedMigration>> {
        Box::pin(async move {
            let applied = self.conn.list_applied_migrations(table_name).await?;
            self.done = 0;
            self.total = self
                .versions
                .iter()
                .filter(|version| !applied.iter().any(|a| a.version == **version))
                .count();
            Ok(applied)
        })
    }

    fn lock(&mut self) -> Step<'_, ()> {
        self.conn.lock()
    }

    fn unlock(&mut self) -> Step<'_, ()> {
        self.conn.unlock()
    }

    fn apply<'e>(
        &'e mut self,
        table_name: &'e str,
        migration: &'e sqlx::migrate::Migration,
    ) -> Step<'e, std::time::Duration> {
        Box::pin(async move {
            (self.report)(Migrating {
                done: self.done,
                total: self.total,
                running: &migration.description,
            });
            let took = self.conn.apply(table_name, migration).await?;
            self.done += 1;
            Ok(took)
        })
    }

    fn revert<'e>(
        &'e mut self,
        table_name: &'e str,
        migration: &'e sqlx::migrate::Migration,
    ) -> Step<'e, std::time::Duration> {
        self.conn.revert(table_name, migration)
    }

    fn skip<'e>(
        &'e mut self,
        table_name: &'e str,
        migration: &'e sqlx::migrate::Migration,
    ) -> Step<'e, ()> {
        self.conn.skip(table_name, migration)
    }
}

/// The migrations table sqlx keeps, in the schema the connection resolves it
/// in, as sqlx itself names it.
const APPLIED: &str = "_sqlx_migrations";

/// The migrations whose file changed before any release carried it, each
/// with the SHA-384 of the file it was first run as, in hex: a database that
/// recorded one ran the same migration, and [`adopt_other_line_endings`]
/// rewrites its row to the embedded checksum.
///
/// **Only for a file no release shipped, and only where the schema the first
/// file left is one every later migration and the app read as they read the
/// new file's.** `0093` and `0094` as they were left `sync.item_initial`
/// filled; as they are they leave it empty, and `0095`'s fill writes an item
/// that has no row under the empty start, which is every item either way.
/// `0109` changed in its header comment alone (the final review of #2638,
/// finding 16), so every schema it left is the same.
const SUPERSEDED: &[(i64, &str)] = &[
    (
        109,
        "9b46e1bced46b7a6fd66923860307a6d9bff3db4921e1ef8ac966448e1d98f1680eb77b19c5a31feccfe53e3a7358a23",
    ),
    (
        93,
        "98f277a00a18f76889eaac08383995e0a45b862e80d63cadc502aa4ce8b0e3e807259738b0e9f2ad248f7e08e5a7e455",
    ),
    (
        94,
        "3aea0a6a5ad23c1c09d03acef89f7b89f4707eb5f2096e206901f261717e89d4969202f024f68cfa95fa24f016eea737",
    ),
];

/// Whether `checksum` is the one `version` was first run under
/// ([`SUPERSEDED`]).
fn superseded(version: i64, checksum: &[u8]) -> bool {
    let recorded = checksum.iter().fold(String::new(), |mut hex, byte| {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    SUPERSEDED
        .iter()
        .any(|(of, first)| *of == version && *first == recorded)
}

/// Rewrite every recorded checksum that is an embedded migration's with the
/// other line endings to the embedded one, in one transaction. Returns how
/// many rows changed; 0 on a database that has none, or no migrations table.
///
/// A recorded checksum counts as the same migration when it is the SHA-384 of
/// the embedded SQL with every line ending LF, or with every one CRLF, or the
/// one the migration was first run under where its file changed before a
/// release ([`SUPERSEDED`]), and nothing else: a migration whose text changed
/// in any other way is still the "previously applied but has been modified"
/// the runner reports. Under
/// `select ... for update`, so two launches that meet here rewrite each row
/// once; sqlx's own advisory lock comes after, in [`sqlx::migrate::Migrator::run`].
async fn adopt_other_line_endings(
    migrator: &sqlx::migrate::Migrator,
    pool: &sqlx::PgPool,
) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let (present,): (bool,) = sqlx::query_as("select to_regclass($1) is not null")
        .bind(APPLIED)
        .fetch_one(&mut *tx)
        .await?;
    if !present {
        return Ok(0);
    }
    let recorded: Vec<(i64, Vec<u8>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select version, checksum from {APPLIED} order by version for update"
    )))
    .fetch_all(&mut *tx)
    .await?;
    let mut rewritten = 0;
    for (version, checksum) in recorded {
        let Some(migration) = migrator
            .iter()
            .find(|m| m.version == version && !m.migration_type.is_down_migration())
        else {
            continue;
        };
        if checksum == *migration.checksum {
            continue;
        }
        let (lf, crlf) = line_ending_checksums(migration.sql.as_str());
        if checksum != lf && checksum != crlf && !superseded(version, &checksum) {
            continue;
        }
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "update {APPLIED} set checksum = $1 where version = $2"
        )))
        .bind(migration.checksum.as_ref())
        .bind(version)
        .execute(&mut *tx)
        .await?;
        rewritten += 1;
    }
    tx.commit().await?;
    if rewritten > 0 {
        tracing::info!(
            rewritten,
            "migration checksums recorded with the other line endings, or under a file that \
             changed before its release, now name the same files"
        );
    }
    Ok(rewritten)
}

/// The checksums sqlx gives `sql` with every line ending LF, and with every
/// one CRLF: [`sqlx::migrate::Migration::new`]'s own, so the hash is sqlx's.
fn line_ending_checksums(sql: &str) -> (Vec<u8>, Vec<u8>) {
    let lf = sql.replace("\r\n", "\n");
    let crlf = lf.replace('\n', "\r\n");
    let hash = |text: String| {
        sqlx::migrate::Migration::new(
            0,
            "".into(),
            sqlx::migrate::MigrationType::Simple,
            sqlx::SqlSafeStr::into_sql_str(sqlx::AssertSqlSafe(text)),
            false,
        )
        .checksum
        .into_owned()
    };
    (hash(lf), hash(crlf))
}

#[cfg(test)]
mod tests {
    //! `migrations.sha384` pins the SHA-384 sqlx records for every migration.
    //! The test reads the checksums off the same `sqlx::migrate!` that [`run`]
    //! embeds and compares. A new migration fails it once, with the line to
    //! append.
    //!
    //! [`run`]: super::run

    use std::collections::BTreeMap;
    use std::fmt::Write as _;

    const LIST: &str = include_str!("../migrations.sha384");
    const LIST_PATH: &str = "crates/knobas-db/migrations.sha384";

    const FROZEN: &str = "A released migration may never be edited, comments included: \
         sqlx checksums the whole file, and every database that applied it fails to start \
         with \"migration N was previously applied but has been modified\" (#2327). \
         Restore the file's released bytes (`git checkout <last release tag> -- <file>`) \
         and make the change in a new migration.";

    /// `newest` is the greatest file number in `migrations/`, the number
    /// `scripts/update-manifest.sh` writes into a release's `knobas.schema`.
    #[test]
    fn newest_is_the_greatest_file_number() {
        let greatest = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/migrations"))
            .unwrap()
            .filter_map(|entry| {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                name.split('_').next()?.parse::<i64>().ok()
            })
            .max()
            .unwrap();
        assert_eq!(super::newest(), greatest);
    }

    /// One line of the list: version, checksum, file name.
    struct Pinned {
        checksum: &'static str,
        file: &'static str,
    }

    fn pinned() -> BTreeMap<i64, Pinned> {
        let mut out = BTreeMap::new();
        let mut last = 0_i64;
        for (n, line) in LIST.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [version, checksum, file] = fields[..] else {
                panic!(
                    "{LIST_PATH}:{}: expected `<version> <sha384> <file>`, got {line:?}",
                    n + 1
                );
            };
            let version: i64 = version
                .parse()
                .unwrap_or_else(|_| panic!("{LIST_PATH}:{}: version {version:?}", n + 1));
            assert!(
                version > last,
                "{LIST_PATH}:{}: version {version} after {last}; the list is append only, in version order",
                n + 1
            );
            last = version;
            out.insert(version, Pinned { checksum, file });
        }
        out
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
    }

    #[test]
    fn every_migration_keeps_the_checksum_it_was_pinned_with() {
        let migrator = sqlx::migrate!("./migrations");
        let mut pinned = pinned();
        let mut failures = Vec::new();

        for migration in migrator.iter() {
            let actual = hex(&migration.checksum);
            let version = migration.version;
            match pinned.remove(&version) {
                Some(p) if p.checksum == actual => {}
                Some(p) => failures.push(format!(
                    "migration {version} ({}) changed: pinned {}, now {actual}. {FROZEN}",
                    p.file, p.checksum
                )),
                None => failures.push(format!(
                    "migration {version} ({description}) has no line in {LIST_PATH}. A new \
                     migration's line is appended at the end of the list, never inserted; \
                     append:\n{version:04} {actual} {version:04}_{file}.sql",
                    description = migration.description,
                    file = migration.description.replace(' ', "_"),
                )),
            }
        }
        for (version, p) in pinned {
            failures.push(format!(
                "migration {version} ({}) is pinned in {LIST_PATH} but its file is gone. {FROZEN}",
                p.file
            ));
        }

        assert!(failures.is_empty(), "\n{}\n", failures.join("\n\n"));
    }
}
