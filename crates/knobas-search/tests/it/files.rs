//! D9's ranking table (the everything-search decisions, 2026-11-20): where a
//! repository its files found stands in its kind, over a mirror of
//! repositories and a files index written for it. Each test is a row or two
//! of the table; `SearchFilters::sources` keeps each to its own source in the
//! shared database.

use std::collections::HashMap;

use chrono::{DateTime, Duration, TimeZone, Utc};
use knobas_files::{FileIndex, Repo};
use knobas_search::picker::Picker;
use knobas_search::{EverythingMatches, SearchFilters, SearchQuery, SearchResponse, Searcher};

use super::item_search::source;
use super::one_letter::pool;

fn at(minutes: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 1, 12, 0, 0).unwrap() + Duration::minutes(minutes)
}

const SERVER: &str = "package com.tidewater.settlebridge;\n\
                      \n\
                      import com.tidewater.settlebridge.config.SettleBridgeConfig;\n\
                      \n\
                      // Forwards settlement batches to the ledger.\n\
                      public final class SettleBridgeServer {\n\
                      \x20   private final SettleBridgeConfig config;\n\
                      }\n";

/// A mirror of repositories, and the files index of their files.
struct World {
    pool: sqlx::PgPool,
    source: String,
    picker: Picker,
    files: FileIndex,
    _dir: tempfile::TempDir,
    /// The repository a short name makes, by that name.
    ids: HashMap<&'static str, String>,
}

/// One repository: its short name, its full name, its description, its
/// files, and how many minutes after the hour it changed.
type Repository = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    i64,
);

async fn world(repositories: &[Repository], favourites: &[&str]) -> World {
    let pool = pool().await;
    let source = source("files");
    let dir = tempfile::tempdir().unwrap();
    let files = FileIndex::open(&dir.path().join("files-1")).unwrap();
    let mut writer = files.writer().unwrap();
    let mut repos = HashMap::new();
    let mut ids = HashMap::new();
    for (no, (short, name, description, contents, minutes)) in repositories.iter().enumerate() {
        let id = format!("{source}:{name}");
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'repo', $2)")
            .bind(&id)
            .bind(name)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, body_text, payload, item_updated_at)
             values ($1, $2, 'repo', $3, $4, '{}'::jsonb, $5)",
        )
        .bind(&id)
        .bind(&source)
        .bind(name)
        .bind(format!("{name}\n{description}"))
        .bind(at(*minutes))
        .execute(&pool)
        .await
        .unwrap();
        let no = u64::try_from(no).unwrap() + 1;
        for (path, text) in *contents {
            writer.put(no, path, Some(text)).unwrap();
        }
        repos.insert(
            no,
            Repo {
                entity_id: id.clone(),
                source_id: source.clone(),
                favourite: favourites.contains(short),
                updated: at(*minutes).timestamp(),
                branch: "main".to_owned(),
            },
        );
        ids.insert(*short, id);
    }
    writer.commit().unwrap();
    drop(writer);
    files.set_repos(repos);
    let picker = Picker::default();
    picker.reload(&pool).await.unwrap();
    World {
        pool,
        source,
        picker,
        files,
        _dir: dir,
        ids,
    }
}

impl World {
    async fn ask_with(
        &self,
        raw: &str,
        titles: bool,
        files: Option<FileIndex>,
        matches: EverythingMatches,
    ) -> SearchResponse {
        let mut searcher = Searcher::new(self.pool.clone())
            .with_picker(self.picker.clone())
            .with_everything(matches);
        if let Some(files) = files {
            searcher = searcher.with_files(files);
        }
        searcher
            .search(SearchQuery {
                titles,
                raw: raw.to_owned(),
                limit: 40,
                filters: SearchFilters {
                    sources: vec![self.source.clone()],
                    ..SearchFilters::default()
                },
            })
            .await
            .unwrap()
    }

    async fn ask(&self, raw: &str) -> SearchResponse {
        self.ask_with(
            raw,
            false,
            Some(self.files.clone()),
            EverythingMatches::default(),
        )
        .await
    }

    /// The repositories' kind of `response`, by short name.
    fn repos(&self, response: &SearchResponse) -> Vec<&'static str> {
        let by_id: HashMap<&String, &'static str> =
            self.ids.iter().map(|(short, id)| (id, *short)).collect();
        response
            .groups
            .iter()
            .filter(|group| group.kind == "repo")
            .flat_map(|group| &group.hits)
            .filter_map(|hit| by_id.get(&hit.row.entity_id).copied())
            .collect()
    }
}

const GATEWAY: Repository = (
    "gateway",
    "tidewater/ledger-gateway",
    "Settles batches against the ledger.",
    &[
        (
            "src/main/java/com/tidewater/settlebridge/SettleBridgeServer.java",
            SERVER,
        ),
        (
            "src/main/java/com/tidewater/settlebridge/config/SettleBridgeConfig.java",
            "public record SettleBridgeConfig() {}",
        ),
        (
            "src/test/java/com/tidewater/settlebridge/SettleBridgeServerTest.java",
            "class SettleBridgeServerTest {}",
        ),
        ("deploy/k8s/deployment.yaml", "image: settle-bridge:4.2.0"),
        ("README.md", "The ledger gateway."),
        ("pom.xml", "<artifactId>ledger-gateway</artifactId>"),
    ],
    10,
);
const API: Repository = (
    "api",
    "tidewater/ledger-api",
    "The ledger's public face.",
    &[
        (
            "src/Settle.java",
            "import com.tidewater.settlebridge.client.Client;",
        ),
        (
            "src/Batch.java",
            "import com.tidewater.settlebridge.client.Batch;",
        ),
        ("src/LedgerClient.java", "public class LedgerClient {}"),
    ],
    20,
);

/// Row 5: the repository named by the word, then one with a file named by
/// it, then one whose files only say it.
#[tokio::test]
async fn a_name_then_a_files_name_then_a_files_text() {
    let w = world(
        &[
            (
                "says",
                "tidewater/billing",
                "",
                &[("src/Invoice.java", "// a payout follows")],
                30,
            ),
            (
                "named",
                "tidewater/payout-service",
                "",
                &[("src/Main.java", "x")],
                10,
            ),
            (
                "filed",
                "tidewater/scheduler",
                "",
                &[(
                    "src/payout/PayoutScheduler.java",
                    "class PayoutScheduler {}",
                )],
                20,
            ),
        ],
        &[],
    )
    .await;
    assert_eq!(w.repos(&w.ask("payout").await), ["named", "filed", "says"]);
}

/// Rows 9 and 10: more files first; among equals a favourite, then the newer.
#[tokio::test]
async fn more_files_first_then_a_favourite_then_the_newer() {
    let five: &[(&str, &str)] = &[
        ("a", "RetryQueue"),
        ("b", "RetryQueue"),
        ("c", "RetryQueue"),
        ("d", "RetryQueue"),
        ("e", "RetryQueue"),
    ];
    let two: &[(&str, &str)] = &[("a", "RetryQueue"), ("b", "RetryQueue")];
    let w = world(
        &[
            ("two", "tidewater/billing", "", two, 30),
            ("five", "tidewater/payout-service", "", five, 10),
            ("newer", "tidewater/ledger", "", two, 40),
            ("favourite", "tidewater/refunds", "", two, 5),
        ],
        &["favourite"],
    )
    .await;
    assert_eq!(
        w.repos(&w.ask("retryqueue").await),
        ["five", "favourite", "newer", "two"]
    );
}

/// Row 12: a quoted phrase only where a line holds it side by side.
#[tokio::test]
async fn a_phrase_finds_only_a_line_that_holds_it() {
    let w = world(
        &[
            (
                "side",
                "tidewater/a",
                "",
                &[("log.txt", "the connection refused the call")],
                10,
            ),
            (
                "apart",
                "tidewater/b",
                "",
                &[("log.txt", "a connection was refused")],
                20,
            ),
        ],
        &[],
    )
    .await;
    assert_eq!(w.repos(&w.ask("\"connection refused\"").await), ["side"]);
    assert_eq!(
        w.repos(&w.ask("connection refused").await),
        ["apart", "side"]
    );
}

/// Row 20's rule, and the way back: a searcher with no files index answers
/// as one with an index that holds nothing, and as one with none at all.
#[tokio::test]
async fn no_index_and_an_empty_one_answer_as_before() {
    let w = world(&[GATEWAY, API], &[]).await;
    let dir = tempfile::tempdir().unwrap();
    let empty = FileIndex::open(&dir.path().join("files-1")).unwrap();
    for typed in ["ledger", "payout", "settlebridge", "gate"] {
        let groups = |r: SearchResponse| serde_json::to_value(r.groups).unwrap();
        let without = groups(
            w.ask_with(typed, false, None, EverythingMatches::default())
                .await,
        );
        let none = groups(
            w.ask_with(
                typed,
                false,
                Some(FileIndex::none()),
                EverythingMatches::default(),
            )
            .await,
        );
        let held_nothing = groups(
            w.ask_with(
                typed,
                false,
                Some(empty.clone()),
                EverythingMatches::default(),
            )
            .await,
        );
        assert_eq!(without, none, "{typed}");
        assert_eq!(without, held_nothing, "{typed}");
    }
}

/// D11: the pane's read of one repository's files, name matches first, each
/// with its line, and the counts the count line says.
#[tokio::test]
async fn the_pane_reads_a_repositorys_files_name_matches_first() {
    let w = world(&[GATEWAY, API], &[]).await;
    let searcher = Searcher::new(w.pool.clone()).with_files(w.files.clone());
    let found = searcher
        .files_in_repo(&w.ids["gateway"], "settlebridge")
        .await
        .unwrap();
    assert_eq!((found.by_text, found.by_name, found.more), (4, 3, false));
    assert_eq!(found.branch, "main");
    let paths: Vec<&str> = found
        .files
        .iter()
        .map(|e| e.file.as_ref().unwrap().path.as_str())
        .collect();
    assert_eq!(paths.len(), 4);
    assert!(
        paths[..3]
            .iter()
            .all(|path| path.contains("/settlebridge/")),
        "{paths:?}"
    );
    assert_eq!(paths[3], "deploy/k8s/deployment.yaml");
    assert_eq!(found.files[0].file.as_ref().unwrap().line, Some(6));
    // A repository the index does not know, and no index at all, list nothing.
    assert!(
        searcher
            .files_in_repo("nowhere", "settlebridge")
            .await
            .unwrap()
            .files
            .is_empty()
    );
    let none = Searcher::new(w.pool.clone());
    assert!(
        none.files_in_repo(&w.ids["gateway"], "settlebridge")
            .await
            .unwrap()
            .files
            .is_empty()
    );
}
