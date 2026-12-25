//! A **refresh** (`CONTEXT.md`, ADR-0031, #2097): one issue read by a search
//! on its key, so the item is the one a run's walk would emit for it -- the
//! same `/search` record (no `expand`, #2165), the same completed
//! comment and worklog containers, the same `updated` to the second.
//!
//! # Why `/issue/{key}` is asked, and what it is not asked for
//!
//! `/search` reads Jira's Lucene index, and the index lags the database by
//! seconds after a write (`atlassian_live`'s `Env::indexed`, #325). A refresh
//! is what follows a landed write, so a search fired at once can answer the
//! issue as it was before the write, or not at all for a ticket just filed.
//! So the database is asked first, for `updated` alone
//! (`GET /rest/api/2/issue/{key}?fields=updated`), and the search is asked
//! again until its record is at least as new, to the second. The item is
//! never built from that GET: it keeps milliseconds where `/search` rounds
//! to the second, and the mirror would hold two precisions for one issue.
//!
//! The same GET is what says *gone*: a 404 is an issue deleted, or one this
//! account may no longer see, and an issue moved to another project answers
//! under its new key. Both are gone under the id asked, as a full sync would
//! leave them. An issue the index holds fresh outside this source's scope
//! (its filter, its projects) is gone too: a run would not read it.
//!
//! Before any of it, `/myself` says Jira answers as the configured account
//! ([`crate::identity`], #2704): an anonymous answer would read every issue
//! anonymous cannot see as gone. A token that expires between the two requests
//! is not caught. That is accepted: it costs one row, and a second check would
//! not catch a proxy that answers for Jira either (#3220's ruling).
//!
//! An index that does not catch up within [`PATIENCE`] is a failed read
//! ([`SourceError::Unreachable`]), never *gone*: the issue is there.

use std::time::Duration;

use chrono::{DateTime, SubsecRound, Utc};
use knobas_source::{RefreshAnswer, SourceError};

use crate::jql::{Within, build_key_jql, is_scoped};
use crate::model::{Issue, RawIssue};
use crate::sync::SyncRun;
use crate::time::parse_jira_time;

/// How long a refresh waits for the search index: how often it asks, and how
/// many times. Ten seconds, a quarter of a second apart, the step
/// `atlassian_live`'s wait for the same index takes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Patience {
    /// The wait between two searches.
    pub every: Duration,
    /// How many searches, the first included.
    pub tries: u32,
}

/// The production wait (see [`Patience`]).
pub(crate) const PATIENCE: Patience = Patience {
    every: Duration::from_millis(250),
    tries: 40,
};

/// The `updated` of an issue as the database holds it ([`JiraApi::issue_stamp`]),
/// to the second: what `/search` keeps of it.
///
/// [`JiraApi::issue_stamp`]: crate::api::JiraApi::issue_stamp
pub(crate) fn held_by(stamp: &Issue) -> Option<DateTime<Utc>> {
    stamp
        .fields
        .updated
        .as_deref()
        .and_then(parse_jira_time)
        .map(|at| at.trunc_subsecs(0))
}

impl SyncRun<'_> {
    /// Read the issue `key` as a run would emit it (module docs).
    ///
    /// # Errors
    ///
    /// What a request answers, classified as a sync's are, and
    /// [`SourceError::Unreachable`] for an index that never caught up.
    pub(crate) async fn refresh(
        &self,
        key: &str,
        patience: Patience,
    ) -> Result<RefreshAnswer, SourceError> {
        // A 404 below reads as gone, and an issue anonymous may not see
        // answers 404: who answers is asked first (#2704).
        crate::identity::confirm(self.api, self.cfg).await?;
        let Some(stamp) = self.api.issue_stamp(key).await? else {
            return Ok(RefreshAnswer::Gone);
        };
        // A ticket moved to another project, or whose project key was renamed
        // (#3209), answers under its new key. Without widening the
        // `knobas-source` adapter trait, refresh reports the old key as `Gone`;
        // the renamed tickets are mirrored under their new keys by the sync's
        // periodic project-key check.
        if stamp.key != key {
            return Ok(RefreshAnswer::Gone);
        }
        let held = held_by(&stamp);
        let fields = self.fields();
        for attempt in 0..patience.tries {
            if attempt > 0 {
                tokio::time::sleep(patience.every).await;
            }
            if let Some(raw) = self.indexed(key, Within::Scope, held, &fields).await? {
                return self.item(raw).await;
            }
            // Not in the scope's answer: outside the scope, or not indexed
            // yet. Only the index can say which. Once it holds the issue
            // fresh, the scope is asked once more, since the index may have
            // caught up between the two searches.
            if is_scoped(self.cfg)
                && self
                    .indexed(key, Within::Anywhere, held, &fields)
                    .await?
                    .is_some()
            {
                return match self.indexed(key, Within::Scope, held, &fields).await? {
                    Some(raw) => self.item(raw).await,
                    None => Ok(RefreshAnswer::Gone),
                };
            }
        }
        Err(SourceError::Unreachable(format!(
            "Jira's search index has not caught up with {key} after {:?}; the next run reads it",
            patience.every * patience.tries
        )))
    }

    /// The record completed and mapped as the walk completes and maps it.
    async fn item(&self, mut raw: RawIssue) -> Result<RefreshAnswer, SourceError> {
        if !self.complete(&mut raw).await? {
            return Ok(RefreshAnswer::Gone);
        }
        Ok(RefreshAnswer::Item(self.item_of(&raw)))
    }

    /// The search's record of `key`, when it is at least as new as `held`.
    pub(crate) async fn indexed(
        &self,
        key: &str,
        within: Within,
        held: Option<DateTime<Utc>>,
        fields: &str,
    ) -> Result<Option<RawIssue>, SourceError> {
        let page = self
            .api
            .search(&build_key_jql(self.cfg, key, within), 0, 1, fields)
            .await?;
        Ok(page.issues.into_iter().find(|raw| {
            let indexed = raw
                .issue
                .fields
                .updated
                .as_deref()
                .and_then(parse_jira_time);
            raw.issue.key == key
                && match (held, indexed) {
                    (Some(held), Some(indexed)) => indexed >= held,
                    // No stamp on either side gives nothing to compare: the
                    // record is taken as it stands, as the walk takes one
                    // with no `updated` (`crate::sync`).
                    _ => true,
                }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::JiraApi;
    use crate::model::{CommentPage, Myself, SearchPage, ServerInfo, WorklogPage};
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::sync::Mutex;

    const QUICK: Patience = Patience {
        every: Duration::from_millis(1),
        tries: 5,
    };

    /// An issue as `/search` returns it: `updated` to the second, one comment
    /// inline of the two it has.
    fn record(key: &str, summary: &str, updated: &str) -> Value {
        json!({
            "id": "10001",
            "key": key,
            "fields": {
                "summary": summary,
                "updated": updated,
                "project": { "key": key.split('-').next().unwrap() },
                "comment": { "startAt": 0, "maxResults": 1, "total": 2,
                    "comments": [{ "id": "1", "body": "first" }] },
                "worklog": { "startAt": 0, "maxResults": 0, "total": 0, "worklogs": [] }
            }
        })
    }

    /// A Jira whose database and search index can disagree. `index` is what
    /// `/search` answers until `catch_up_after` searches have been made, the
    /// database's records from then on.
    #[derive(Default)]
    struct Jira {
        db: HashMap<String, Value>,
        /// Old key → the key Jira answers it under now.
        moved: HashMap<String, String>,
        index: Mutex<HashMap<String, Value>>,
        catch_up_after: Option<usize>,
        /// `/myself` answers 401 (#2704), and every issue reads as anonymous
        /// sees it: not there.
        anonymous: bool,
        calls: Mutex<Vec<String>>,
    }

    impl Jira {
        fn holding(records: &[Value]) -> Self {
            let db: HashMap<String, Value> = records
                .iter()
                .map(|r| (r["key"].as_str().unwrap().to_owned(), r.clone()))
                .collect();
            Self {
                index: Mutex::new(db.clone()),
                db,
                ..Self::default()
            }
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
        fn searches(&self) -> usize {
            self.calls()
                .iter()
                .filter(|c| c.starts_with("search"))
                .count()
        }
    }

    #[async_trait::async_trait]
    impl JiraApi for Jira {
        async fn server_info(&self) -> Result<ServerInfo, SourceError> {
            unreachable!("a refresh reads no server info")
        }
        async fn myself(&self) -> Result<Myself, SourceError> {
            if self.anonymous {
                return Err(SourceError::Unauthorized { status: Some(401) });
            }
            Ok(serde_json::from_value(json!({ "name": "mara.lindqvist" })).unwrap())
        }
        async fn fields(&self) -> Result<Vec<crate::model::FieldMeta>, SourceError> {
            unreachable!()
        }
        async fn issue_stamp(&self, key: &str) -> Result<Option<Issue>, SourceError> {
            self.calls.lock().unwrap().push(format!("issue:{key}"));
            if self.anonymous {
                return Ok(None);
            }
            let now = self.moved.get(key).map_or(key, String::as_str);
            Ok(self.db.get(now).map(|r| {
                // The database keeps milliseconds.
                let mut stamp =
                    json!({ "key": now, "fields": { "updated": r["fields"]["updated"] } });
                if let Some(at) = r["fields"]["updated"].as_str() {
                    stamp["fields"]["updated"] = json!(at.replace(".000", ".700"));
                }
                serde_json::from_value(stamp).unwrap()
            }))
        }
        async fn search(
            &self,
            jql: &str,
            _start_at: u32,
            _max_results: u32,
            _fields: &str,
        ) -> Result<SearchPage, SourceError> {
            self.calls.lock().unwrap().push(format!("search:{jql}"));
            if self.catch_up_after.is_some_and(|n| self.searches() > n) {
                *self.index.lock().unwrap() = self.db.clone();
            }
            let key = jql.split("key = \"").nth(1).unwrap().trim_end_matches('"');
            let in_scope = |r: &&Value| {
                jql.split("project in (").nth(1).is_none_or(|list| {
                    list.contains(&format!(
                        "\"{}\"",
                        r["fields"]["project"]["key"].as_str().unwrap()
                    ))
                })
            };
            let hits: Vec<Value> = self
                .index
                .lock()
                .unwrap()
                .get(key)
                .filter(in_scope)
                .cloned()
                .into_iter()
                .collect();
            Ok(serde_json::from_value(json!({ "total": hits.len(), "issues": hits })).unwrap())
        }
        async fn comments(
            &self,
            key: &str,
            _start_at: u32,
            _max_results: u32,
        ) -> Result<CommentPage, SourceError> {
            self.calls.lock().unwrap().push(format!("comments:{key}"));
            Ok(
                serde_json::from_value(json!({ "startAt": 0, "maxResults": 2, "total": 2,
                "comments": [{ "id": "1", "body": "first" }, { "id": "2", "body": "second" }] }))
                .unwrap(),
            )
        }
        async fn worklogs(&self, _key: &str) -> Result<WorklogPage, SourceError> {
            unreachable!("the worklog container is complete")
        }
    }

    fn cfg(value: Value) -> crate::JiraConfig {
        crate::JiraConfig::from_json(&value).unwrap()
    }

    async fn refresh(
        jira: &Jira,
        cfg: &crate::JiraConfig,
        key: &str,
    ) -> Result<RefreshAnswer, SourceError> {
        SyncRun {
            api: jira,
            cfg,
            source_id: "jira",
            base_url: "https://jira.example",
            now: DateTime::UNIX_EPOCH,
        }
        .refresh(key, QUICK)
        .await
    }

    /// A key Jira answers 404 for is gone, and no search is made for it.
    #[tokio::test]
    async fn a_key_jira_does_not_hold_is_gone() {
        let jira = Jira::holding(&[]);
        assert!(matches!(
            refresh(&jira, &cfg(json!({})), "PAY-999").await.unwrap(),
            RefreshAnswer::Gone
        ));
        assert_eq!(jira.calls(), ["issue:PAY-999"]);
    }

    /// #2704: an issue anonymous may not see answers 404, which reads as
    /// gone. A refresh answered anonymously fails as unauthorized before it
    /// asks for the issue.
    #[tokio::test]
    async fn a_refresh_answered_anonymously_fails_as_unauthorized() {
        let mut jira = Jira::holding(&[record("PAY-231", "held", "2026-08-22T11:48:05.000+0000")]);
        jira.anonymous = true;
        let got = refresh(
            &jira,
            &cfg(json!({ "username": "mara.lindqvist" })),
            "PAY-231",
        )
        .await;
        assert!(
            matches!(got, Err(SourceError::Unauthorized { status: Some(401) })),
            "{got:?}"
        );
        assert!(jira.calls().is_empty(), "{:?}", jira.calls());
    }

    /// An issue moved to another project answers under its new key, so the
    /// id asked is gone, as the next full sync leaves it.
    #[tokio::test]
    async fn an_issue_moved_to_another_key_is_gone_under_the_old_one() {
        let mut jira = Jira::holding(&[record("OPS-5", "moved", "2026-08-22T11:48:05.000+0000")]);
        jira.moved.insert("PAY-231".to_owned(), "OPS-5".to_owned());
        assert!(matches!(
            refresh(&jira, &cfg(json!({})), "PAY-231").await.unwrap(),
            RefreshAnswer::Gone
        ));
    }
}
