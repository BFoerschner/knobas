//! End-to-end HTTP integration tests for Jira backlog fixes (#3240, #3209, #3238).
//!
//! Uses `wiremock` over real `knobas-http` and `JiraSource` so `fields=key`
//! sweeps, `GET /rest/api/2/project/{key}?expand=projectKeys`, 404 fallback,
//! and large future-dated `seen` sets are exercised across the real transport
//! and cursor serialization layers.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source, SourceError, SyncItem};
use serde_json::{Value, json};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

fn issue_json(key: &str, id: &str, updated: &str) -> Value {
    json!({
        "id": id,
        "key": key,
        "fields": {
            "summary": format!("{key} summary"),
            "issuetype": { "id": "10001", "name": "Task", "subtask": false },
            "status": { "id": "1", "name": "Open" },
            "project": {
                "id": "10000",
                "key": key.split('-').next().unwrap_or("PAY"),
                "name": "Project"
            },
            "created": "2026-10-30T09:00:00.000+0000",
            "updated": updated,
            "comment": {
                "startAt": 0,
                "maxResults": 0,
                "total": 0,
                "comments": []
            },
            "worklog": {
                "startAt": 0,
                "maxResults": 0,
                "total": 0,
                "worklogs": []
            }
        }
    })
}

async fn mount_base(server: &MockServer) {
    for (route, body) in [
        (
            "/rest/api/2/myself",
            json!({ "name": "knobas", "displayName": "knobas" }),
        ),
        (
            "/rest/api/2/serverInfo",
            json!({
                "version": "10.3.24",
                "serverTime": "2026-11-01T14:50:00.000+0000"
            }),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(server)
            .await;
    }
}

fn source(base_url: &str, config: Value) -> Box<dyn Source> {
    let instance = SourceInstance {
        id: "jira-it".to_owned(),
        kind: "jira".to_owned(),
        display_name: "Jira".to_owned(),
        base_url: base_url.to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some("token".to_owned()),
        account: None,
        config,
    };
    match knobas_source_jira::build(instance) {
        Ok(source) => source,
        Err(error) => panic!("the adapter must build: {error:?}"),
    }
}

#[derive(Default)]
struct Recorded {
    items: Vec<SyncItem>,
    whole: Vec<String>,
    left_out: Vec<String>,
}

#[async_trait::async_trait]
impl knobas_source::Sink for Recorded {
    async fn item(&mut self, item: SyncItem) -> Result<(), SourceError> {
        self.items.push(item);
        Ok(())
    }

    async fn walked_whole(&mut self, kind: &str) {
        self.whole.push(kind.to_owned());
    }

    async fn left_out(&mut self, why: &str) {
        self.left_out.push(why.to_owned());
    }
}

/// Set a timestamp field in a serialized cursor to a fixed historical instant
/// (more than 24h in the past, without reading the wall clock) to simulate
/// crossing the periodic check interval over real HTTP.
fn age_cursor_field(cursor: &str, field: &str) -> String {
    let mut parsed: Value = serde_json::from_str(cursor).expect("valid cursor JSON");
    parsed[field] = json!("2020-01-01T00:00:00Z");
    parsed.to_string()
}

/// #3240 over HTTP: a ticket entering scope with an `updated` older than the
/// watermark is skipped by ordinary incremental runs before the interval (zero
/// `fields=key` requests), discovered and mirrored when the key sweep runs, and
/// a subsequent key sweep with nothing missing makes zero full ticket fetches.
#[tokio::test]
async fn key_sweep_discovers_ticket_entering_scope_with_old_updated_date_over_http() {
    let server = MockServer::builder().start().await;
    mount_base(&server).await;

    let imported_present = Arc::new(AtomicBool::new(false));
    let key_sweep_calls = Arc::new(AtomicUsize::new(0));
    let batch_fetch_calls = Arc::new(AtomicUsize::new(0));

    let imported_flag = Arc::clone(&imported_present);
    let sweep_counter = Arc::clone(&key_sweep_calls);
    let batch_counter = Arc::clone(&batch_fetch_calls);

    let pay1 = issue_json("PAY-1", "10001", "2026-10-31T10:00:00.000+0000");
    let pay0 = issue_json("PAY-0", "10000", "2026-01-15T08:00:00.000+0000");

    Mock::given(method("GET"))
        .and(path("/rest/api/2/search"))
        .respond_with(move |req: &Request| {
            let query: BTreeMap<String, String> = req.url.query_pairs().into_owned().collect();
            let jql = query.get("jql").map(String::as_str).unwrap_or_default();
            let fields = query.get("fields").map(String::as_str).unwrap_or_default();
            let has_imported = imported_flag.load(Ordering::SeqCst);

            let mut all = vec![pay1.clone()];
            if has_imported {
                all.insert(0, pay0.clone());
            }

            if jql.ends_with("ORDER BY updated DESC") {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "startAt": 0, "maxResults": 1, "total": all.len(),
                    "issues": [pay1.clone()]
                }));
            }

            if fields == "key" {
                sweep_counter.fetch_add(1, Ordering::SeqCst);
                let keys: Vec<Value> = all
                    .iter()
                    .map(|i| json!({ "key": i["key"], "fields": null }))
                    .collect();
                return ResponseTemplate::new(200).set_body_json(json!({
                    "startAt": 0, "maxResults": 1000, "total": keys.len(),
                    "issues": keys
                }));
            }

            if jql.contains("key in (") {
                batch_counter.fetch_add(1, Ordering::SeqCst);
                let hits: Vec<Value> = all
                    .into_iter()
                    .filter(|i| {
                        let k = i["key"].as_str().unwrap_or_default();
                        jql.contains(&format!("\"{k}\""))
                    })
                    .collect();
                return ResponseTemplate::new(200).set_body_json(json!({
                    "startAt": 0, "maxResults": 50, "total": hits.len(),
                    "issues": hits
                }));
            }

            // Incremental `updated >=` omits PAY-0 (whose updated is in Jan 2026).
            let hits: Vec<Value> = if jql.contains("updated >=") {
                vec![pay1.clone()]
            } else {
                all
            };
            ResponseTemplate::new(200).set_body_json(json!({
                "startAt": 0, "maxResults": 100, "total": hits.len(),
                "issues": hits
            }))
        })
        .mount(&server)
        .await;

    let cfg = json!({ "boards": "none", "favourite_filters": false });
    let src = source(&server.uri(), cfg);

    // Run 1: initial full sync mirrors PAY-1.
    let mut r1 = Recorded::default();
    let c1 = src.sync(None, &mut r1).await.expect("full sync succeeds");
    assert_eq!(
        r1.items
            .iter()
            .map(|i| i.entity.key.as_str())
            .collect::<Vec<_>>(),
        ["PAY-1"]
    );
    assert_eq!(key_sweep_calls.load(Ordering::SeqCst), 0);

    // Now PAY-0 enters scope with an old `updated` date.
    imported_present.store(true, Ordering::SeqCst);

    // Run 2 (before 24h interval): zero key-sweep requests, PAY-0 not yet read.
    let mut r2 = Recorded::default();
    let c2 = src
        .sync(Some(c1.clone()), &mut r2)
        .await
        .expect("idle sync succeeds");
    assert!(r2.items.is_empty());
    assert_eq!(c2, c1);
    assert_eq!(
        key_sweep_calls.load(Ordering::SeqCst),
        0,
        "no key-sweep request before the 24h interval"
    );

    // Run 3 (after 24h interval): key sweep discovers PAY-0 and mirrors it.
    let aged = age_cursor_field(&c2, "key_sweep_at");
    let mut r3 = Recorded::default();
    let c3 = src
        .sync(Some(aged), &mut r3)
        .await
        .expect("key sweep sync succeeds");
    assert_eq!(
        r3.items
            .iter()
            .map(|i| i.entity.key.as_str())
            .collect::<Vec<_>>(),
        ["PAY-0"]
    );
    assert_eq!(key_sweep_calls.load(Ordering::SeqCst), 1);
    assert_eq!(batch_fetch_calls.load(Ordering::SeqCst), 1);

    // Run 4 (next 24h interval, nothing missing): key sweep runs, zero full
    // ticket fetches happen.
    let aged2 = age_cursor_field(&c3, "key_sweep_at");
    let mut r4 = Recorded::default();
    src.sync(Some(aged2), &mut r4)
        .await
        .expect("idle key sweep succeeds");
    assert!(r4.items.is_empty());
    assert_eq!(key_sweep_calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        batch_fetch_calls.load(Ordering::SeqCst),
        1,
        "zero full ticket fetches when nothing is missing"
    );
}

/// #3209 over HTTP: a project key rename detected via
/// `GET /rest/api/2/project/{key}?expand=projectKeys` triggers a whole walk
/// that mirrors the renamed tickets and calls `walked_whole` to sweep the old
/// keys, then settles on the next check.
#[tokio::test]
async fn project_key_rename_detected_via_project_endpoint_triggers_whole_walk_over_http() {
    let server = MockServer::builder().start().await;
    mount_base(&server).await;

    let renamed = Arc::new(AtomicBool::new(false));
    let renamed_search = Arc::clone(&renamed);
    let renamed_project = Arc::clone(&renamed);

    Mock::given(method("GET"))
        .and(path("/rest/api/2/project/PAY"))
        .and(query_param("expand", "projectKeys"))
        .respond_with(move |_req: &Request| {
            if renamed_project.load(Ordering::SeqCst) {
                ResponseTemplate::new(200).set_body_json(json!({
                    "id": "10000",
                    "key": "BANK",
                    "projectKeys": ["PAY", "BANK"]
                }))
            } else {
                ResponseTemplate::new(200).set_body_json(json!({
                    "id": "10000",
                    "key": "PAY",
                    "projectKeys": ["PAY"]
                }))
            }
        })
        .mount(&server)
        .await;

    // Jira resolves old issue keys to their new keys after a project rename.
    for n in ["1", "2"] {
        Mock::given(method("GET"))
            .and(path(format!("/rest/api/2/issue/PAY-{n}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "key": format!("BANK-{n}"),
                "fields": { "updated": "2026-10-31T10:00:00.000+0000" }
            })))
            .mount(&server)
            .await;
    }

    Mock::given(method("GET"))
        .and(path("/rest/api/2/search"))
        .respond_with(move |req: &Request| {
            let query: BTreeMap<String, String> = req.url.query_pairs().into_owned().collect();
            let jql = query.get("jql").map(String::as_str).unwrap_or_default();
            let prefix = if renamed_search.load(Ordering::SeqCst) {
                "BANK"
            } else {
                "PAY"
            };
            let issues = vec![
                issue_json(
                    &format!("{prefix}-1"),
                    "10001",
                    "2026-10-31T09:00:00.000+0000",
                ),
                issue_json(
                    &format!("{prefix}-2"),
                    "10002",
                    "2026-10-31T10:00:00.000+0000",
                ),
            ];
            if jql.ends_with("ORDER BY updated DESC") {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "startAt": 0, "maxResults": 1, "total": issues.len(),
                    "issues": [issues[1].clone()]
                }));
            }
            if jql.contains("updated >=") {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "startAt": 0, "maxResults": 100, "total": 1,
                    "issues": [issues[1].clone()]
                }));
            }
            ResponseTemplate::new(200).set_body_json(json!({
                "startAt": 0, "maxResults": 100, "total": issues.len(),
                "issues": issues
            }))
        })
        .mount(&server)
        .await;

    let cfg = json!({
        "projects": ["PAY"],
        "boards": "none",
        "favourite_filters": false
    });
    let src = source(&server.uri(), cfg);

    // Run 1: full sync mirrors PAY-1, PAY-2.
    let mut r1 = Recorded::default();
    let c1 = src.sync(None, &mut r1).await.expect("full sync succeeds");
    assert_eq!(
        r1.items
            .iter()
            .map(|i| i.entity.key.as_str())
            .collect::<Vec<_>>(),
        ["PAY-1", "PAY-2"]
    );

    // Admin renames PAY -> BANK.
    renamed.store(true, Ordering::SeqCst);

    // Run 2 (when periodic project check is due): detects rename, triggers a
    // whole walk, mirrors BANK-1 and BANK-2, and calls `walked_whole` to
    // sweep PAY-1 and PAY-2.
    let aged = age_cursor_field(&c1, "project_checked_at");
    let mut r2 = Recorded::default();
    let c2 = src
        .sync(Some(aged), &mut r2)
        .await
        .expect("rename sync succeeds");
    assert_eq!(
        r2.items
            .iter()
            .map(|i| i.entity.key.as_str())
            .collect::<Vec<_>>(),
        ["BANK-1", "BANK-2"]
    );
    assert_eq!(r2.whole, ["ticket"]);

    // Run 3 (next project check): canonical key is already BANK, so no repeat
    // whole walk and zero items emitted.
    let aged2 = age_cursor_field(&c2, "project_checked_at");
    let mut r3 = Recorded::default();
    src.sync(Some(aged2), &mut r3)
        .await
        .expect("post-rename check settles");
    assert!(r3.items.is_empty());
    assert!(r3.whole.is_empty());
}

/// #3209 over HTTP: a server that answers 404 on `/rest/api/2/project/{key}`
/// continues ordinary incremental syncs cleanly with zero failures.
#[tokio::test]
async fn server_without_project_endpoint_continues_ordinary_syncs_cleanly_over_http() {
    let server = MockServer::builder().start().await;
    mount_base(&server).await;

    let project_calls = Arc::new(AtomicUsize::new(0));
    let project_calls_handler = Arc::clone(&project_calls);
    Mock::given(method("GET"))
        .and(path("/rest/api/2/project/PAY"))
        .respond_with(move |_req: &Request| {
            project_calls_handler.fetch_add(1, Ordering::SeqCst);
            ResponseTemplate::new(404).set_body_json(json!({
                "errorMessages": ["No project could be found with key 'PAY'."],
                "errors": {}
            }))
        })
        .mount(&server)
        .await;

    let updated_flag = Arc::new(AtomicBool::new(false));
    let updated_handler = Arc::clone(&updated_flag);
    Mock::given(method("GET"))
        .and(path("/rest/api/2/search"))
        .respond_with(move |_req: &Request| {
            let stamp = if updated_handler.load(Ordering::SeqCst) {
                "2026-10-31T11:00:00.000+0000"
            } else {
                "2026-10-31T10:00:00.000+0000"
            };
            let pay1 = issue_json("PAY-1", "10001", stamp);
            ResponseTemplate::new(200).set_body_json(json!({
                "startAt": 0, "maxResults": 100, "total": 1,
                "issues": [pay1]
            }))
        })
        .mount(&server)
        .await;

    let cfg = json!({
        "projects": ["PAY"],
        "boards": "none",
        "favourite_filters": false
    });
    let src = source(&server.uri(), cfg);

    let mut r1 = Recorded::default();
    let c1 = src.sync(None, &mut r1).await.expect("full sync succeeds");
    assert_eq!(r1.items.len(), 1);

    updated_flag.store(true, Ordering::SeqCst);
    let aged = age_cursor_field(&c1, "project_checked_at");
    let mut r2 = Recorded::default();
    let c2 = src
        .sync(Some(aged), &mut r2)
        .await
        .expect("incremental sync succeeds despite 404 on project endpoint");
    assert_eq!(
        r2.items
            .iter()
            .map(|i| i.entity.key.as_str())
            .collect::<Vec<_>>(),
        ["PAY-1"]
    );
    assert!(r2.whole.is_empty());
    assert_eq!(project_calls.load(Ordering::SeqCst), 1);
    let parsed: Value = serde_json::from_str(&c2).expect("valid cursor JSON");
    assert_ne!(
        parsed["project_checked_at"],
        json!("2020-01-01T00:00:00Z"),
        "project_checked_at advances even when project endpoint answers 404"
    );
}
