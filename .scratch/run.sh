#!/usr/bin/env bash
# #3231: what PostgreSQL refuses of one item, read by a run of the engine as it is. A reading, no test to keep.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
cat > crates/knobas-sync/tests/probe.rs <<'PROBE'
//! #3231, a reading and no test: what PostgreSQL says to one odd item beside a plain one.
#![recursion_limit = "512"]
use chrono::TimeZone as _;
use knobas_core::entity::EntityRef;
use knobas_source::{AuthMethod, Cursor, KindInfo, KindPaths, Sink, Source, SourceDescriptor, SourceError, SyncItem, WriteOp};
use knobas_sync::config::{self, AuthKind, InsertConfig};
use serde_json::{Value, json};

const KINDS: [&str; 5] = ["ticket", "pr", "build", "commit", "page"];

fn paths() -> Value {
    let one = |at: &str| json!([[at]]);
    let list = |at: &str| json!([{"at": [at], "entry": []}]);
    Value::Array(KINDS.iter().map(|kind| {
        let mut p = json!({
            "kind": kind, "status_name": one("status"), "priority": one("priority"), "assignee": one("assignee"),
            "assignee_name": one("assignee_name"), "reviewers": list("reviewers"), "project_key": one("project_key"),
            "project_name": one("project_name"), "head": one("head"), "commit": one("commit"),
            "project_path": [{"at": ["project_path"], "key": [["key"]], "name": [["name"]]}],
            "head_repo": one("head_repo"), "issue_type": one("issue_type"), "labels": list("labels"),
            "sprint_state": list("sprint_state"), "reporter": one("reporter"), "reporter_name": one("reporter_name"),
            "created": one("created"), "description": one("description"), "sprint": one("sprint"), "name": one("name"),
            "group": one("group"), "branch": one("branch"), "pipeline": one("pipeline"), "number": one("number"),
            "started": one("started"), "finished": one("finished"), "started_by": one("started_by"), "agent": one("agent"),
            "current_step": one("current_step"), "tests_failed": one("tests_failed"), "owner": one("owner"),
            "position": one("position"), "comment_count": one("comment_count"), "time_spent": one("time_spent"),
            "mentions": list("mentions"), "revision": list("revision"), "waits_on": list("waits_on"),
            "state": [{"at": ["state"], "values": [{"value": "ok", "tone": "ok"}], "text_at": ["state_text"]}],
            "unread": ["ok"], "status_text": one("status_text"),
        });
        if *kind != "page" {
            p["parent"] = json!([{"kind": "page", "at": ["parent"], "names": [["parent_name"]], "key": [["parent_key"]]}]);
        }
        p
    }).collect())
}

struct Odd { id: String, items: Vec<SyncItem> }

#[async_trait::async_trait]
impl Source for Odd {
    async fn view(&self, _: &str, _: Option<&str>) -> Result<Option<knobas_source::view::SourceView>, SourceError> { Ok(None) }
    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor {
            id: self.id.clone(), adapter_kind: "odd".into(), name: "Odd".into(), capabilities: Vec::new(),
            adapter_version: "0.1.0".into(), auth_methods: Vec::new(), accepts_account: false, min_sync_interval_secs: 60,
            roles: Vec::new(), source_actions: Vec::new(), clone_from: Vec::new(), url_forms: Vec::new(),
            mirror_listings: Vec::new(), web_sign_in: None, web_links: None, tree_shape: None, tree_sections: None,
            held_shape: None, direct_actions: Vec::new(), compares_read: Vec::new(), credential_spelling: None,
            undeclared_reasons: Default::default(), code_pages: None, by_hand_by_default: false, search_aliases: Vec::new(),
            passwords: None, write_ops: Vec::new(),
            entity_kinds: KINDS.iter().map(|k| KindInfo {
                id: (*k).into(), label: (*k).into(), plural: (*k).into(), monogram: "OD".into(), full_sync_exhaustive: true,
                refreshes: true, title_stays_in_mirror: false, searchable: true }).collect(),
            config_schema: json!({"type": "object", "properties": {}}),
            payload_paths: serde_json::from_value::<Vec<KindPaths>>(paths()).unwrap(),
        }
    }
    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> { Ok(Default::default()) }
    async fn sync(&self, _: Option<Cursor>, sink: &mut (dyn Sink + Send)) -> Result<Cursor, SourceError> {
        for item in &self.items { sink.item(item.clone()).await?; }
        Ok("1".into())
    }
    async fn write(&self, _: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> { Err(SourceError::protocol("read-only".to_owned())) }
    async fn reachable_transitions(&self, _: &str) -> Result<Vec<String>, SourceError> { Ok(Vec::new()) }
}

/// `n` characters PostgreSQL can't compress much.
fn noise(n: usize) -> String {
    let mut s = String::new();
    while s.len() < n { s.push_str(&uuid::Uuid::new_v4().simple().to_string()); }
    s.truncate(n); s
}
/// `n` bytes of words, each another.
fn words(n: usize) -> String {
    let mut s = String::new();
    while s.len() < n { s.push('w'); s.push_str(&uuid::Uuid::new_v4().simple().to_string()[..9]); s.push(' '); }
    s
}

type Change = Box<dyn Fn(&mut SyncItem)>;

#[tokio::test]
async fn probe() {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let version: String = sqlx::query_scalar("select version()").fetch_one(&pool).await.unwrap();
    println!("PROBE {version}");
    sqlx::query("insert into sync.parent_declaration (adapter_kind, payload_paths) values ('odd', $1)").bind(paths()).execute(&pool).await.unwrap();
    let mut cases: Vec<(String, &str, Change)> = vec![
        ("nothing odd".into(), "ticket", Box::new(|_| {})),
        ("body 0.9 MB of distinct words".into(), "page", Box::new(|i| i.body_text = words(900_000))),
        ("body 1.3 MB of distinct words".into(), "page", Box::new(|i| i.body_text = words(1_300_000))),
        ("body 3 MB of distinct words".into(), "page", Box::new(|i| i.body_text = words(3_000_000))),
        ("body 8 MB of one word".into(), "page", Box::new(|i| i.body_text = "word ".repeat(1_600_000))),
        ("body 3 MB without a space".into(), "page", Box::new(|i| i.body_text = noise(3_000_000))),
        ("title 1.3 MB of distinct words, build".into(), "build", Box::new(|i| i.title = words(1_300_000))),
        ("title 100 kB of distinct words, page".into(), "page", Box::new(|i| i.title = words(100_000))),
        ("title 6000, ticket".into(), "ticket", Box::new(|i| i.title = noise(6000))),
        ("title 2000, ticket".into(), "ticket", Box::new(|i| i.title = noise(2000))),
        ("title 6000, page".into(), "page", Box::new(|i| i.title = noise(6000))),
        ("author 6000".into(), "page", Box::new(|i| i.author = Some(noise(6000)))),
        ("web address 6000 in its path".into(), "page", Box::new(|i| i.web_url = Some(format!("https://example.com/{}", noise(6000))))),
        ("web address 6000 in its query".into(), "page", Box::new(|i| i.web_url = Some(format!("https://example.com/a?b={}", noise(6000))))),
        ("id 2000".into(), "page", Box::new(|i| i.entity.key = noise(2000))),
        ("id 6000".into(), "page", Box::new(|i| i.entity.key = noise(6000))),
        ("NUL in the title".into(), "page", Box::new(|i| i.title = "a\0b".into())),
        ("NUL in the body".into(), "page", Box::new(|i| i.body_text = "a\0b".into())),
        ("NUL in the author".into(), "page", Box::new(|i| i.author = Some("a\0b".into()))),
        ("NUL in the web address".into(), "page", Box::new(|i| i.web_url = Some("https://example.com/a\0b".into()))),
        ("NUL in the id".into(), "page", Box::new(|i| i.entity.key = "a\0b".into())),
        ("NUL in a payload string no path reads".into(), "page", Box::new(|i| i.payload = json!({"other": "a\0b"}))),
        ("NUL in a payload key".into(), "page", Box::new(|i| i.payload = json!({"a\0b": 1}))),
        ("the words \\u0000 as text in the payload".into(), "page", Box::new(|i| i.payload = json!({"other": "a\\u0000b"}))),
        ("a date in the year 200000".into(), "page", Box::new(|i| i.updated_at = Some(chrono::Utc.with_ymd_and_hms(200_000, 1, 1, 0, 0, 0).unwrap()))),
        ("a date in the year -5000".into(), "page", Box::new(|i| i.updated_at = Some(chrono::Utc.with_ymd_and_hms(-5000, 1, 1, 0, 0, 0).unwrap()))),
        ("a payload number 1e308".into(), "page", Box::new(|i| i.payload = json!({"position": 1e308, "comment_count": 1e308, "number": 1e308, "tests_failed": 1e308}))),
        ("a payload of 30 MB in one string".into(), "page", Box::new(|i| i.payload = json!({"other": noise(30_000_000)}))),
    ];
    for field in ["status", "priority", "assignee", "assignee_name", "project_key", "project_name", "head", "commit", "head_repo",
        "issue_type", "reporter", "reporter_name", "created", "description", "sprint", "name", "group", "branch", "pipeline", "number",
        "started", "finished", "started_by", "agent", "current_step", "tests_failed", "owner", "position", "comment_count", "time_spent",
        "state", "state_text", "status_text", "parent", "parent_name", "parent_key"] {
        for kind in ["ticket", "pr", "build", "commit"] {
            cases.push((format!("{field} 6000, {kind}"), kind, Box::new(move |i| i.payload[field] = json!(noise(6000)))));
        }
    }
    for field in ["reviewers", "labels", "sprint_state", "mentions", "revision", "waits_on"] {
        for kind in ["ticket", "pr", "build", "commit"] {
            cases.push((format!("one of {field} 6000, {kind}"), kind, Box::new(move |i| i.payload[field] = json!([noise(6000)]))));
        }
    }
    cases.push(("a project in the path 6000, ticket".into(), "ticket", Box::new(|i| i.payload["project_path"] = json!([{"key": noise(6000), "name": noise(6000)}]))));
    for (n, (name, kind, change)) in cases.into_iter().enumerate() {
        let id = format!("odd-{n}");
        config::insert(&pool, &InsertConfig { id: id.clone(), adapter_kind: "odd".into(), display_name: "Odd".into(), base_url: String::new(),
            auth_kind: AuthKind::Method(AuthMethod::Pat), config: json!({}), sync_interval_secs: 300, enabled: true, sync_by_hand: false }).await.unwrap();
        let plain = |key: &str| SyncItem {
            entity: EntityRef::new(&id, key), kind: kind.into(), title: "Berth plan".into(), body_text: "north quay".into(), author: Some("ann".into()),
            updated_at: Some(chrono::Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap()), web_url: Some("https://example.com/1".into()), deleted: false,
            payload: json!({"status": "Open", "project_key": "PAY", "project_name": "Pay", "head": "main", "branch": "main", "pipeline": "p", "commit": "c1", "state": "ok",
                "started": "2026-12-01T00:00:00Z", "finished": "2026-12-01T00:00:00Z", "number": "7", "parent": "1", "parent_name": "One", "parent_key": "ONE"}),
        };
        let mut odd = plain("2"); change(&mut odd);
        let started = std::time::Instant::now();
        let said = match knobas_sync::run_once(&pool, &Odd { id: id.clone(), items: vec![plain("1"), odd] }, None).await {
            Ok(report) => format!("fine, {} written", report.upserted),
            Err(e) => format!("REFUSED {}", e.to_string().chars().take(230).collect::<String>().replace('\n', " ")),
        };
        println!("PROBE {name}: {said} ({} ms)", started.elapsed().as_millis());
    }
}
PROBE
cargo test --no-run -p knobas-sync --test probe > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^error' /tmp/build.log | head -300; exit 1; }
cargo test -p knobas-sync --test probe -- --nocapture > /tmp/t.log 2>&1; code=$?
grep -a '^PROBE' /tmp/t.log; grep -a -A12 panicked /tmp/t.log | head -40; tail -3 /tmp/t.log; echo "exit $code"
exit $code
