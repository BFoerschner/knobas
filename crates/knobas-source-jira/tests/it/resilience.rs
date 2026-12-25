//! End-to-end HTTP resilience tests for Jira sync (#3228, #3229, #3230).
//!
//! Uses `wiremock` over real `knobas-http` so JSON parse failures, HTTP 400
//! error envelopes, 401/403/404/500 status classifications, and `fields=` query
//! parameters are exercised across the actual transport layer.

use std::collections::BTreeMap;

use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source, SourceError, SyncItem};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

fn issue_json(key: &str, id: &str, updated: &str, comment_total: u32, worklog_total: u32) -> Value {
    let inline_comments = if comment_total > 0 {
        vec![json!({ "id": format!("{key}-c0"), "body": "inline comment" })]
    } else {
        Vec::new()
    };
    let inline_worklogs = if worklog_total > 0 {
        vec![json!({ "id": format!("{key}-w0"), "timeSpentSeconds": 60 })]
    } else {
        Vec::new()
    };
    json!({
        "id": id,
        "key": key,
        "fields": {
            "summary": format!("{key} summary"),
            "issuetype": { "id": "10001", "name": "Task", "subtask": false },
            "status": { "id": "1", "name": "Open" },
            "project": { "id": "10000", "key": key.split('-').next().unwrap_or("PAY"), "name": "Project" },
            "created": "2026-10-30T09:00:00.000+0000",
            "updated": updated,
            "comment": {
                "startAt": 0,
                "maxResults": inline_comments.len(),
                "total": comment_total,
                "comments": inline_comments
            },
            "worklog": {
                "startAt": 0,
                "maxResults": inline_worklogs.len(),
                "total": worklog_total,
                "worklogs": inline_worklogs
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

/// #3228 over HTTP: 403 on comments degrades to the search record + `left_out`,
/// 404 on worklogs leaves the ticket out and withholds `walked_whole`, and the
/// healthy ticket still syncs.
#[tokio::test]
async fn comment_and_worklog_failures_follow_3228_rules_over_http() {
    let server = MockServer::builder().start().await;
    mount_base(&server).await;

    let issues = vec![
        issue_json("PAY-1", "10001", "2026-10-31T09:00:00.000+0000", 3, 0),
        issue_json("PAY-2", "10002", "2026-10-31T09:05:00.000+0000", 0, 3),
        issue_json("PAY-3", "10003", "2026-10-31T09:10:00.000+0000", 0, 0),
    ];
    Mock::given(method("GET"))
        .and(path("/rest/api/2/search"))
        .respond_with(move |req: &Request| {
            let query: BTreeMap<String, String> = req.url.query_pairs().into_owned().collect();
            let jql = query.get("jql").map(String::as_str).unwrap_or_default();
            if jql.ends_with("ORDER BY updated DESC") {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "startAt": 0, "maxResults": 1, "total": issues.len(),
                    "issues": [issues[2].clone()]
                }));
            }
            let start: usize = query
                .get("startAt")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let max: usize = query
                .get("maxResults")
                .and_then(|s| s.parse().ok())
                .unwrap_or(50);
            let slice: Vec<Value> = issues.iter().skip(start).take(max).cloned().collect();
            ResponseTemplate::new(200).set_body_json(json!({
                "startAt": start, "maxResults": max, "total": issues.len(),
                "issues": slice
            }))
        })
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/rest/api/2/issue/PAY-1/comment"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "errorMessages": ["You do not have permission to view comments."],
            "errors": {}
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/rest/api/2/issue/PAY-2/worklog"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "errorMessages": ["Issue Does Not Exist"],
            "errors": {}
        })))
        .mount(&server)
        .await;

    let mut sink = Recorded::default();
    let cfg = json!({ "boards": "none", "favourite_filters": false });
    source(&server.uri(), cfg)
        .sync(None, &mut sink)
        .await
        .expect("run degrades cleanly");

    let keys: Vec<&str> = sink.items.iter().map(|i| i.entity.key.as_str()).collect();
    assert_eq!(keys, ["PAY-1", "PAY-3"]);
    assert_eq!(sink.left_out, ["comments or worklogs incomplete: PAY-1"]);
    assert!(
        sink.whole.is_empty(),
        "404 on PAY-2 must withhold walked_whole: {:?}",
        sink.whole
    );
}

/// #3228 over HTTP: a 401 on worklog completion still fails immediately.
#[tokio::test]
async fn a_401_on_worklog_completion_still_fails_over_http() {
    let server = MockServer::builder().start().await;
    mount_base(&server).await;

    let pay1 = issue_json("PAY-1", "10001", "2026-10-31T09:00:00.000+0000", 0, 3);
    Mock::given(method("GET"))
        .and(path("/rest/api/2/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "startAt": 0, "maxResults": 1, "total": 1, "issues": [pay1]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/2/issue/PAY-1/worklog"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let mut sink = Recorded::default();
    let cfg = json!({ "boards": "none", "favourite_filters": false });
    let err = source(&server.uri(), cfg)
        .sync(None, &mut sink)
        .await
        .unwrap_err();
    assert!(
        matches!(err, SourceError::Unauthorized { status: Some(401) }),
        "{err:?}"
    );
    assert!(sink.items.is_empty());
}

/// #3229 over HTTP: an unparseable full search page containing `PAY-2` halves
/// down to a single ticket, retries without `comment`/`worklog`, and recovers
/// every ticket.
#[tokio::test]
async fn a_broken_search_page_halves_and_retries_thin_over_http() {
    let server = MockServer::builder().start().await;
    mount_base(&server).await;

    let issues = vec![
        issue_json("PAY-1", "10001", "2026-10-31T09:00:00.000+0000", 0, 0),
        issue_json("PAY-2", "10002", "2026-10-31T09:05:00.000+0000", 0, 0),
        issue_json("PAY-3", "10003", "2026-10-31T09:10:00.000+0000", 0, 0),
    ];
    Mock::given(method("GET"))
        .and(path("/rest/api/2/search"))
        .respond_with(move |req: &Request| {
            let query: BTreeMap<String, String> = req.url.query_pairs().into_owned().collect();
            let jql = query.get("jql").map(String::as_str).unwrap_or_default();
            if jql.ends_with("ORDER BY updated DESC") {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "startAt": 0, "maxResults": 1, "total": issues.len(),
                    "issues": [issues[2].clone()]
                }));
            }
            let start: usize = query
                .get("startAt")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let max: usize = query
                .get("maxResults")
                .and_then(|s| s.parse().ok())
                .unwrap_or(50);
            let fields = query.get("fields").map(String::as_str).unwrap_or_default();
            let mut slice: Vec<Value> = issues.iter().skip(start).take(max).cloned().collect();
            let is_full = fields.contains("comment");
            if is_full && slice.iter().any(|i| i["key"] == "PAY-2") {
                // Unparseable JSON body triggers `SourceError::Protocol { status: None }`.
                return ResponseTemplate::new(200).set_body_string("{not valid json");
            }
            if !is_full {
                for hit in &mut slice {
                    if let Some(obj) = hit["fields"].as_object_mut() {
                        obj.remove("comment");
                        obj.remove("worklog");
                    }
                }
            }
            ResponseTemplate::new(200).set_body_json(json!({
                "startAt": start, "maxResults": max, "total": issues.len(),
                "issues": slice
            }))
        })
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/rest/api/2/issue/PAY-2/comment"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "startAt": 0, "maxResults": 0, "total": 0, "comments": []
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/rest/api/2/issue/PAY-2/worklog"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "worklogs": []
        })))
        .mount(&server)
        .await;

    let mut sink = Recorded::default();
    let cfg = json!({ "page_size": 4, "boards": "none", "favourite_filters": false });
    source(&server.uri(), cfg)
        .sync(None, &mut sink)
        .await
        .expect("halving + thin retry recovers PAY-2");

    let keys: Vec<&str> = sink.items.iter().map(|i| i.entity.key.as_str()).collect();
    assert_eq!(keys, ["PAY-1", "PAY-2", "PAY-3"]);
    assert!(sink.left_out.is_empty(), "{:?}", sink.left_out);
}

/// #3230 over HTTP: HTTP 400 on `project in ("PAY", "GONE")` probes each
/// project individually, walks `PAY`, names `GONE` in `left_out`, and
/// withholds `walked_whole`.
#[tokio::test]
async fn a_gone_project_returns_400_and_falls_back_per_project_over_http() {
    let server = MockServer::builder().start().await;
    mount_base(&server).await;

    let pay1 = issue_json("PAY-1", "10001", "2026-10-31T09:00:00.000+0000", 0, 0);
    Mock::given(method("GET"))
        .and(path("/rest/api/2/search"))
        .respond_with(move |req: &Request| {
            let query: BTreeMap<String, String> = req.url.query_pairs().into_owned().collect();
            let jql = query.get("jql").map(String::as_str).unwrap_or_default();
            if jql.contains("\"GONE\"") {
                return ResponseTemplate::new(400).set_body_json(json!({
                    "errorMessages": ["The value 'GONE' does not exist for the field 'project'."],
                    "errors": {}
                }));
            }
            ResponseTemplate::new(200).set_body_json(json!({
                "startAt": 0, "maxResults": 1, "total": 1,
                "issues": [pay1.clone()]
            }))
        })
        .mount(&server)
        .await;

    let mut sink = Recorded::default();
    let cfg = json!({
        "projects": ["PAY", "GONE"],
        "boards": "none",
        "favourite_filters": false
    });
    source(&server.uri(), cfg)
        .sync(None, &mut sink)
        .await
        .expect("PAY syncs despite GONE returning 400");

    let keys: Vec<&str> = sink.items.iter().map(|i| i.entity.key.as_str()).collect();
    assert_eq!(keys, ["PAY-1"]);
    assert_eq!(sink.left_out, ["projects not synced (HTTP 400): GONE"]);
    assert!(
        sink.whole.is_empty(),
        "inaccessible project must withhold walked_whole: {:?}",
        sink.whole
    );
}
