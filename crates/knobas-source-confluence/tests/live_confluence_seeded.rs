//! The adapter against the **seeded, real Confluence Data Center** that
//! `testenv/seed-atlassian-content.sh` fills with the Tidewater dataset
//! (issue #284, ADR-0013).
//!
//! This adapter has never had a mock and never will. Atlassian publishes no
//! machine-readable specification for Confluence DC, which is exactly why
//! ADR-0013 refused a `knobas-mockd` half for it: a mock built from reading
//! the documentation would have been this crate's own assumptions checked
//! against themselves. **This file is the only witness there is.** Every claim
//! the crate's unit tests make about a response shape -- that a content search
//! answers `_links.next` and no total, that `version.when` carries the
//! instance's UTC offset, that `children.comment` is where an expanded
//! discussion lands -- is a claim re-made here against Confluence itself.
//!
//! `#[ignore]`d, so `just check` runs none of it:
//!
//! ```text
//! just atlassian-live      # from the repo root: stands the pair up, seeds,
//!                          # runs this, tears the pair down again
//! ```
//!
//! or, inside a licence window already open (`testenv/README.md`, *Jira and
//! Confluence, end to end*):
//!
//! ```text
//! cd testenv && eval "$(./seed --env)"
//! cd .. && env -u RUSTUP_TOOLCHAIN cargo test -p knobas-source-confluence \
//!     --test live_confluence_seeded -- --ignored --nocapture --test-threads=1
//! ```
//!
//! # What this file asserts that nothing else can
//!
//! * **The seeded corpus by content**: every fixture page of the ENG space, at
//!   the ids Confluence assigned, with the comments the seed posted, the
//!   storage format the seed built, the space key and name at the paths
//!   ADR-0010's census reads them from, and the tree the seed built -- each
//!   page under the parent `seed-state.json` records for it, one of them
//!   nested a level deeper so an ancestor path is more than one segment.
//! * **Battery clause 2 against a real search index**: an incremental run
//!   after nothing changed emits nothing and hands back the byte-identical
//!   cursor. Nothing else in the repo can measure that for this adapter.
//! * **A rename keeps the id.** The suite renames a seeded page through
//!   Confluence's own REST API and restores it afterwards; the next
//!   incremental run returns *that page*, under the *same* entity id, and the
//!   watermark advances to that page's own `version.when` and no further --
//!   which is `CONTEXT.md`'s **Watermark** rule and the criterion at once.
//! * **What a real Confluence does with a credential it does not accept**,
//!   measured rather than assumed. The Jira certification (#276) found that a
//!   bad *bearer* token there never reaches Seraph and lets `/search` answer
//!   **200 with an empty result set** -- which on an exhaustive kind is a
//!   licence to tombstone the mirror. The same question is asked here, at the
//!   wire, and `the_search_that_could_read_as_an_empty_corpus_is_never_the_first_call`
//!   is what stops the answer mattering.
//! * **The paged walk**, driven with a page size of two over a corpus of
//!   five, so each result after the first is asked from the last page read
//!   for real and the expansions are checked to survive it.
//!
//! # What this file writes, and what it takes away
//!
//! One **title**, on one seeded page, changed to make it the *renamed* page of
//! the incremental test (and again, as the walk-reading test's edit inside its
//! window, #2113) and changed back when each test ends -- passing or
//! panicking alike, from [`Renamed`]'s `Drop`, through
//! `knobas_live_cleanup::Cleanup`, and checked afterwards rather than
//! assumed. A title is the smallest edit that moves `version.when` while
//! touching no field the fixture's *content* describes, and it is the one
//! edit that makes the id-not-title criterion visible.
//!
//! One **user**, its token and a private **space** it may only view, minted
//! for the refused-writes test (#2053) and deleted again from [`Minted`]'s
//! `Drop`: the token's delete checked by its answer, the space and the user
//! each checked gone; a killed run's are deleted by the next run's
//! [`Minted::new`] before it mints its own.
//!
//! What a *killed* run left behind is put back by the next one:
//! [`Seeded::clear_leftovers`] restores every seeded page's title from
//! `seed-state.json`, which is the union of what this suite writes. Every test
//! that asserts an exact set calls it before taking its baseline. Recovery
//! from a dirty environment is "run the suite again".
//!
//! **One owner at a time**, as for the seeded Jira and TeamCity
//! (`testenv/README.md`): the exact-set assertions and clause 2 mean nothing
//! while somebody else is writing to this Confluence.
//!
//! # What this server does that the documentation did not say
//!
//! Both were measured on Confluence 9.2.21 on 2026-09-03, and both are the
//! kind of thing a mock built from reading the docs would have got wrong.
//!
//! * **`version.when` comes back in UTC, with a `Z`** -- not in the
//!   instance's configured zone with an offset, which is what Jira DC sends
//!   (`2026-08-22T12:40:00.000+02:00`). So the offset this adapter learns from
//!   it is `0`, and every CQL literal is rendered in UTC. That is *fine* and
//!   it is why the offset is read off a timestamp the server rendered rather
//!   than assumed: had the adapter hard-coded Jira's shape, or guessed the
//!   host's zone, every incremental query would have been bounded two hours
//!   wrong on this container. `the_cursor_records_the_zone_the_server_renders_in`
//!   pins the reading.
//! * **A bearer token this Confluence cannot resolve is a clean 401 on the
//!   content search too**, with `{"message":"Client must be authenticated to
//!   access this resource.","status-code":401}` -- it does **not** answer 200
//!   with an empty result set the way Jira's `/search` does for the same
//!   mistake (#276's finding). So the emptied-mirror hazard that ordering
//!   guard exists for does not arise on this container's default
//!   configuration. The guard stays and
//!   [`the_search_that_could_read_as_an_empty_corpus_is_never_the_first_call`]
//!   still asserts the **ordering** rather than the permission, which is what
//!   makes it hold on an instance where anonymous access is switched on -- and
//!   Confluence has that switch.
//!
//! # A red run here is never answered by running it again
//!
//! When the adapter and the server disagree, the **adapter** is wrong. A
//! failure here names a defect in this crate, or a product that has changed --
//! and in the second case the change is written down before the assertion is.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use knobas_core::payload::resolve_string;
use knobas_live_cleanup::Cleanup;
use knobas_source::contract::{Fault, VecSink, Walking, battery};
use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source, SourceError, SyncItem};

/// How long one HTTP exchange with the container may take. A localhost
/// Confluence answers a content search in tens of milliseconds; a request that
/// reaches thirty seconds is not coming back.
const REQUEST_BUDGET: Duration = Duration::from_secs(30);

/// How long Confluence's search index may lag an edit made through its REST
/// API.
///
/// CQL reads a Lucene index the write path updates asynchronously, so the run
/// that first sees an edit is not necessarily the one straight after it. Every
/// incremental assertion here polls to this deadline rather than sleeping a
/// guessed amount.
const INDEX_BUDGET: Duration = Duration::from_secs(90);

/// The marker this suite puts in the title it changes, so a person looking at
/// the server can tell whose litter it is.
///
/// A constant rather than a per-run salt, deliberately: the leftovers that
/// matter are the ones a *killed* run left, and a process that is gone cannot
/// be asked what it salted with. The cost is the one-owner rule, which this
/// environment is under anyway.
///
/// It is a marker and not the mechanism: [`Seeded::clear_leftovers`] restores
/// every title from `seed-state.json`, so a leftover that lost the marker is
/// reached anyway.
const LITTER_SUFFIX: &str = " [knobas-live-suite]";

/// The `confluence` block of `testenv/seed-state.json`: what the seed actually
/// got from the server.
#[derive(Debug, Clone, serde::Deserialize)]
struct Seed {
    /// The space key the seed created (`ENG`).
    space: String,
    /// The space's home page: the outermost ancestor of every seeded page,
    /// since the seed builds the tree under it (the fixture names no
    /// ancestors of its own).
    home_page_id: String,
    /// The admin account every comment is authored by.
    author: String,
    /// One row per fixture page, with the id Confluence assigned.
    pages: Vec<SeededPage>,
    /// The Docs reader showcase (#2456): pages the seed adds beside the
    /// fixture, in this space and in a second one. Not the fixture's corpus,
    /// so nothing here asserts on them one by one; a full sync of the space
    /// returns them too.
    #[serde(default)]
    showcase: Showcase,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
struct Showcase {
    #[serde(default)]
    pages: Vec<ShowcasePage>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct ShowcasePage {
    id: String,
    space: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct SeededPage {
    /// The fixture's own id (`sepa-design`), for messages.
    fixture_id: String,
    title: String,
    id: String,
    /// The content id this page was seeded **under** -- the space home for
    /// every page but the one the seed nests deeper, and read back off the
    /// server for a page an earlier run had already created. Recorded per
    /// page rather than assumed, which is what lets the ancestor assertion
    /// below be an equality against the seed's own tree.
    parent_id: String,
    comments: Vec<SeededComment>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct SeededComment {
    id: String,
    text: String,
}

/// Where the seeded server is, how to talk to it, and what the seed put in it.
struct Seeded {
    url: String,
    user: String,
    password: String,
    http: reqwest::Client,
    seed: Seed,
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(REQUEST_BUDGET)
        .build()
        .expect("a reqwest client with a timeout")
}

/// Panics with the command to run rather than skipping: this suite is only
/// ever run by name, and a silent skip would read as a green certification of
/// nothing.
fn seeded() -> Seeded {
    let need = |key: &str| {
        std::env::var(key)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                panic!(
                    "{key} is not set -- this suite needs testenv's seeded Confluence. From the \
                     repo root: `just atlassian-live`, which stands the pair up, seeds it, runs \
                     every Atlassian-gated suite and tears it down again; or, inside a licence \
                     window already open, `eval \"$(cd testenv && ./seed --env)\"`"
                )
            })
    };
    let url = need("KNOBAS_CONFLUENCE_URL")
        .trim_end_matches('/')
        .to_owned();
    let user = need("KNOBAS_CONFLUENCE_USER");
    let password = need("KNOBAS_CONFLUENCE_PASSWORD");
    let state = std::env::var("KNOBAS_CONFLUENCE_SEED_STATE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testenv/seed-state.json")
        });
    let raw = std::fs::read_to_string(&state).unwrap_or_else(|e| {
        panic!(
            "{}: {e} -- `./seed-atlassian-content.sh` writes the title-to-id map this suite \
             reads (or point KNOBAS_CONFLUENCE_SEED_STATE at it)",
            state.display()
        )
    });
    let whole: serde_json::Value = serde_json::from_str(&raw).expect("seed-state.json is JSON");
    let seed: Seed = serde_json::from_value(whole["confluence"].clone()).unwrap_or_else(|e| {
        panic!(
            "{}: no `confluence` block with `space`, `home_page_id`, `author` and `pages` \
             (each page carrying the `parent_id` the seed put it under) -- run \
             `./seed-atlassian-content.sh`: {e}",
            state.display()
        )
    });
    assert!(
        !seed.pages.is_empty(),
        "{}: the seed recorded no pages; `./seed-atlassian-content.sh` did not finish",
        state.display()
    );
    Seeded {
        url,
        user,
        password,
        http: client(),
        seed,
    }
}

impl Seeded {
    /// One raw request, with the credential `./seed --env` prints.
    async fn request(
        &self,
        method: reqwest::Method,
        path_and_query: &str,
        body: Option<serde_json::Value>,
    ) -> (u16, serde_json::Value) {
        let mut request = self
            .http
            .request(method.clone(), format!("{}/{path_and_query}", self.url))
            .header("Accept", "application/json")
            .basic_auth(&self.user, Some(&self.password));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request
            .send()
            .await
            .unwrap_or_else(|e| panic!("{method} {path_and_query}: {e}"));
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        let json = serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text));
        (status, json)
    }

    async fn get(&self, path_and_query: &str) -> (u16, serde_json::Value) {
        self.request(reqwest::Method::GET, path_and_query, None)
            .await
    }

    /// One page's record, with whatever `expand` asks for.
    async fn content(&self, id: &str, expand: &str) -> serde_json::Value {
        let (status, body) = self
            .get(&format!("rest/api/content/{id}?expand={expand}"))
            .await;
        assert_eq!(status, 200, "GET content {id}: {body}");
        body
    }

    /// The adapter over this instance, authenticating as `./seed --env` says:
    /// user and password, which is what the setup wizard's admin account has
    /// (it holds no personal access token).
    fn source(&self, config: serde_json::Value) -> Box<dyn Source> {
        self.source_at(&self.url, config)
    }

    /// The same, against another base URL -- the [`Fault::Unreachable`] case.
    fn source_at(&self, base_url: &str, config: serde_json::Value) -> Box<dyn Source> {
        self.build_source(base_url, AuthMethod::UserPassword, &self.password, config)
    }

    /// A source whose credential this Confluence will not accept, as a
    /// **bearer token** and never as a wrong password.
    ///
    /// The scheme is not incidental, and the reasoning is the Jira
    /// certification's (#276), transplanted because the product family is the
    /// same: a real Atlassian server counts failed *password* logins per
    /// account and, past a small threshold, starts refusing the **correct**
    /// password too until an administrator clears the check. A suite that drew
    /// its 401s from a wrong password would lock the seed's admin account out
    /// part-way through its own run and fail every test after it on a cause
    /// none of them names.
    ///
    /// A bearer token the server cannot resolve is not a login attempt and
    /// counts against nothing.
    /// [`a_rejected_credential_is_refused_and_the_seed_account_still_works`]
    /// is the one test that sends a wrong password, one request at a time and
    /// under a username that does not exist.
    fn refused_source(&self, config: serde_json::Value) -> Box<dyn Source> {
        self.build_source(&self.url, AuthMethod::Pat, &bad_token(), config)
    }

    fn build_source(
        &self,
        base_url: &str,
        auth: AuthMethod,
        secret: &str,
        mut config: serde_json::Value,
    ) -> Box<dyn Source> {
        config["username"] = serde_json::Value::String(self.user.clone());
        match knobas_source_confluence::build(SourceInstance {
            id: "confluence".to_owned(),
            kind: knobas_source_confluence::ADAPTER_KIND.to_owned(),
            display_name: "Tidewater Confluence (seeded)".to_owned(),
            base_url: base_url.to_owned(),
            auth: Some(auth),
            secret: Some(secret.to_owned()),
            account: None,
            config,
        }) {
            Ok(s) => s,
            // `Box<dyn Source>` is not `Debug`, so `expect` is unavailable.
            Err(e) => panic!("the adapter must build against the seeded URL: {e:?}"),
        }
    }

    /// A source scoped to the seeded space -- what a real configuration looks
    /// like, and what keeps the assertions below about *this* corpus.
    fn scoped(&self) -> serde_json::Value {
        serde_json::json!({ "spaces": [self.seed.space.clone()] })
    }

    /// The ids of the seeded pages, ascending.
    fn seeded_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.seed.pages.iter().map(|p| p.id.clone()).collect();
        ids.sort();
        ids
    }

    /// The ids of every page the seed made in this space: the fixture's and
    /// the showcase's (#2456).
    fn space_ids(&self) -> Vec<String> {
        let mut ids = self.seeded_ids();
        ids.extend(
            self.seed
                .showcase
                .pages
                .iter()
                .filter(|p| p.space == self.seed.space)
                .map(|p| p.id.clone()),
        );
        ids
    }

    fn seeded_page(&self, fixture_id: &str) -> &SeededPage {
        self.seed
            .pages
            .iter()
            .find(|p| p.fixture_id == fixture_id)
            .unwrap_or_else(|| panic!("seed-state.json records no page {fixture_id}"))
    }

    /// One page's `version.when` **as the record has it**: the database, which
    /// no index sits in front of.
    ///
    /// Parsed as RFC 3339 and not through the adapter's `time::parse_time`,
    /// which is `pub(crate)`: this file already reads the same field the same
    /// way twice over, and `src/time.rs` records what this product actually
    /// sends -- "measured on Confluence 9.2.21, this container renders **UTC
    /// with a `Z`**". A stamp this cannot read is a product change, which is
    /// the one thing this suite exists to report.
    async fn recorded_when(&self, id: &str) -> chrono::DateTime<chrono::Utc> {
        let record = self.content(id, "version").await;
        let raw = record["version"]["when"]
            .as_str()
            .unwrap_or_else(|| panic!("page {id} has no version.when: {record}"))
            .to_owned();
        chrono::DateTime::parse_from_rfc3339(&raw)
            .unwrap_or_else(|e| {
                panic!(
                    "page {id}: version.when {raw:?} is not the RFC 3339 this adapter parses: {e}"
                )
            })
            .with_timezone(&chrono::Utc)
    }

    /// The corpus **in the search index's `lastmodified` order**, asked for
    /// in one page and read for ids alone: the order this suite's own writes
    /// move, which is what [`Seeded::settled_index_order`] waits on.
    ///
    /// It was the walk's own query until #1976 moved the walk to `order by
    /// created asc, id asc`, which no write moves. It is no longer a copy of
    /// `cql::build_cql`; the full syncs below are what send that form.
    async fn index_order(&self) -> Vec<String> {
        self.search_ids(&format!(
            "type = page AND space in (\"{}\") order by lastmodified asc",
            self.seed.space
        ))
        .await
    }

    /// The ids one CQL content search answers, in its order, from one page
    /// of 50: the index's view, where `content` reads the record's.
    ///
    /// Sent through `query` rather than `Seeded::get`'s pre-built path,
    /// because a CQL string carries spaces, quotes and an `=`, which this
    /// encodes rather than hand-escapes.
    async fn search_ids(&self, cql: &str) -> Vec<String> {
        let response = self
            .http
            .get(format!("{}/rest/api/content/search", self.url))
            .header("Accept", "application/json")
            .basic_auth(&self.user, Some(&self.password))
            .query(&[("cql", cql), ("limit", "50")])
            .send()
            .await
            .unwrap_or_else(|e| panic!("the search ({cql}): {e}"));
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        assert_eq!(status, 200, "the search ({cql}): {text}");
        let body: serde_json::Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("the search ({cql}): unreadable body {text}: {e}"));
        body["results"]
            .as_array()
            .unwrap_or_else(|| panic!("a content search answers `results`: {body}"))
            .iter()
            .map(|r| {
                r["id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("a search result carries an id: {r}"))
                    .to_owned()
            })
            .collect()
    }

    /// **Wait until the search index orders the corpus the way the records do**,
    /// and answer that order.
    ///
    /// CQL reads a Lucene index Confluence's write path updates
    /// asynchronously ([`INDEX_BUDGET`]); `GET /rest/api/content/{id}` reads
    /// the record itself. Asking both is what turns "the index may be behind"
    /// into a question with an answer: a page whose index entry still carries
    /// the `lastmodified` it had before an edit sorts *earlier* under `order
    /// by lastmodified asc` than its own record says it should, and that
    /// disagreement is what this polls out.
    ///
    /// **Why the paged walk waits for it.** A walk asks the server for
    /// offsets, so while it was ordered by `lastmodified` a page that moved
    /// toward the end between two of its requests dragged the whole tail one
    /// place with it: one id served twice and one never served at all (#341).
    /// The walk is ordered by `created` since #1976, which the index moves for
    /// no write, so it no longer needs this to be right; it still waits, so a
    /// failure there is the adapter's paging and not a write still landing.
    ///
    /// Not a sleep. A sleep long enough to be safe is a guess, and a guess
    /// that is too short is a race made rarer rather than a race removed. This
    /// returns only once the index's *order* stops contradicting the records,
    /// or fails at [`INDEX_BUDGET`] naming the disagreement -- the shape
    /// [`a_renamed_page_keeps_its_id_and_moves_the_watermark_to_itself`] polls
    /// its own read with.
    ///
    /// **What it is and is not.** It is agreement about order, not about
    /// values: an index entry stale in a way that inverts nothing passes, and
    /// so it should -- a page whose stale entry leaves the order right is a
    /// page the walk cannot be hurt by. Once it returns, the order can move
    /// again only if something writes to the space, and nothing in this suite
    /// writes after it.
    ///
    /// **That last sentence needs the suite to be serial, so here it is
    /// written down.** `just atlassian-live` runs this file with
    /// `--test-threads=1`, and so does the manual command in this module's
    /// header. Run in parallel instead, the rename test's edit and its `Drop`
    /// restore land *while* the walk is walking, and no wait can help: a write
    /// concurrent with a paged read is not something a reader can settle.
    async fn settled_index_order(&self) -> Vec<String> {
        let deadline = std::time::Instant::now() + INDEX_BUDGET;
        let started = std::time::Instant::now();
        loop {
            let order = self.index_order().await;
            let mut recorded: Vec<(String, chrono::DateTime<chrono::Utc>)> =
                Vec::with_capacity(order.len());
            for id in &order {
                recorded.push((id.clone(), self.recorded_when(id).await));
            }
            let absent: Vec<String> = self
                .seeded_ids()
                .into_iter()
                .filter(|id| !order.contains(id))
                .collect();
            // Sub-second slack: the ordering the index applies need not carry
            // the record's millisecond precision, so two pages the seed
            // created inside one second may come back either way round. A
            // write this suite would be waiting on is minutes newer than
            // anything it could tie with, so the slack costs the check
            // nothing.
            let inverted = recorded
                .windows(2)
                .find(|w| (w[0].1 - w[1].1).num_milliseconds() > 1_000);
            match (absent.as_slice(), inverted) {
                ([], None) => {
                    println!(
                        "SEEDED index settled after {:?}: {order:?}",
                        started.elapsed()
                    );
                    return order;
                }
                (absent, inverted) => {
                    let disagreement = match inverted {
                        Some(w) => format!(
                            "the index puts {} ({}) before {} ({}), which its own records \
                             contradict",
                            w[0].0, w[0].1, w[1].0, w[1].1
                        ),
                        None => format!("the index does not have the seeded page(s) {absent:?}"),
                    };
                    assert!(
                        std::time::Instant::now() < deadline,
                        "Confluence's search index still disagrees with its own records after \
                         {INDEX_BUDGET:?}: {disagreement}"
                    );
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    }

    /// **Wait until the search index serves `id` under `title`**: the entry an
    /// edit through the REST API makes, and not the one from before it.
    ///
    /// The record changes at once and the index later ([`INDEX_BUDGET`]), so
    /// a run that starts straight after a rename can probe a ceiling, and
    /// walk a window, that the rename is not in yet. A title is what the
    /// rename changed, so the index answering the page for its new title is
    /// the index holding the rename's entry, `lastmodified` included.
    async fn indexed_as(&self, id: &str, title: &str) {
        let cql = format!(
            "type = page AND space in (\"{}\") AND title = \"{title}\"",
            self.seed.space
        );
        let deadline = std::time::Instant::now() + INDEX_BUDGET;
        let started = std::time::Instant::now();
        loop {
            if self.search_ids(&cql).await.iter().any(|found| found == id) {
                println!(
                    "SEEDED index serves {id} as {title:?} after {:?}",
                    started.elapsed()
                );
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "Confluence's search index does not serve {id} as {title:?} after {INDEX_BUDGET:?}"
            );
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// Put every seeded page's title back to what the seed created it with,
    /// and say what had to be put back -- **the recovery path**, since only a
    /// process that unwinds reaches a `Drop` and a run that was *killed*
    /// reaches none.
    ///
    /// Scoped by `seed-state.json` and by nothing a run remembers, which is
    /// the only way to reach the leftovers of a run that is gone. Read-only in
    /// the ordinary case: a clean server costs one request per seeded page.
    ///
    /// Not "sweep": `CONTEXT.md` spends that word on the engine pass that
    /// tombstones what a full sync no longer emitted.
    async fn clear_leftovers(&self) {
        let mut cleared: Vec<String> = Vec::new();
        for page in &self.seed.pages {
            let record = self.content(&page.id, "version").await;
            let title = record["title"].as_str().unwrap_or_default();
            if title == page.title {
                continue;
            }
            self.retitle(&page.id, &page.title).await;
            cleared.push(format!("{} back from {title:?}", page.id));
        }
        if cleared.is_empty() {
            return;
        }
        println!(
            "live suite: put back {} title(s) a run that was killed rather than failed left \
             behind: {}",
            cleared.len(),
            cleared.join("; ")
        );
    }

    /// Rename one page, keeping its body byte for byte.
    ///
    /// Confluence's content `PUT` **replaces** the record, so a request that
    /// omitted the body would blank the page -- this suite would then have
    /// destroyed the fixture it is asserting against. The body is read back
    /// and sent again for exactly that reason.
    async fn retitle(&self, id: &str, title: &str) {
        let current = self.content(id, "body.storage,version").await;
        let version = current["version"]["number"]
            .as_u64()
            .unwrap_or_else(|| panic!("page {id} has no version number: {current}"));
        let body = current["body"]["storage"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let (status, answer) = self
            .request(
                reqwest::Method::PUT,
                &format!("rest/api/content/{id}"),
                Some(serde_json::json!({
                    "id": id,
                    "type": "page",
                    "title": title,
                    "version": { "number": version + 1 },
                    "body": { "storage": { "value": body, "representation": "storage" } }
                })),
            )
            .await;
        assert_eq!(status, 200, "renaming {id} to {title:?}: {answer}");
    }
}

/// One test's rename, undone when the guard drops -- passing or panicking
/// alike -- and the removal checked.
struct Renamed {
    url: String,
    user: String,
    password: String,
    /// `(id, the title the seed created it with)`.
    page: Option<(String, String)>,
}

impl Renamed {
    /// Clears an earlier run's leftovers first, so the corpus a test measures
    /// its baseline over is already clean.
    async fn new(seeded: &Seeded) -> Renamed {
        seeded.clear_leftovers().await;
        Renamed {
            url: seeded.url.clone(),
            user: seeded.user.clone(),
            password: seeded.password.clone(),
            page: None,
        }
    }

    /// Append [`LITTER_SUFFIX`] to `id`'s title, and own the restoration from
    /// this line on. Returns the new title.
    async fn rename(&mut self, seeded: &Seeded, id: &str, original: &str) -> String {
        assert!(self.page.is_none(), "this guard owns exactly one edit");
        self.page = Some((id.to_owned(), original.to_owned()));
        let renamed = format!("{original}{LITTER_SUFFIX}");
        seeded.retitle(id, &renamed).await;
        renamed
    }
}

impl Drop for Renamed {
    fn drop(&mut self) {
        let Some((id, original)) = self.page.take() else {
            return;
        };
        let (url, user, password) = (self.url.clone(), self.user.clone(), self.password.clone());
        let edited = id.clone();
        Cleanup::new(
            "the live suite did not undo the rename it made, so the server is no longer in the \
             plain-seed state",
            format!(
                "page {id} may still be renamed; the next run's leftover clearing puts it back"
            ),
        )
        .run(move || async move {
            restore_title(&client(), &url, &user, &password, &edited, &original).await
        });
    }
}

/// Put one page's title back and **check** it is back -- the check is what
/// keeps a container that stopped answering from reading as an edit undone.
async fn restore_title(
    http: &reqwest::Client,
    url: &str,
    user: &str,
    password: &str,
    id: &str,
    title: &str,
) -> Result<(), String> {
    let get = |expand: &str| {
        http.get(format!("{url}/rest/api/content/{id}?expand={expand}"))
            .header("Accept", "application/json")
            .basic_auth(user, Some(password))
            .send()
    };
    let response = get("body.storage,version")
        .await
        .map_err(|e| format!("GET content {id}: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "GET content {id} -> {}: {}",
            response.status(),
            response.text().await.unwrap_or_default()
        ));
    }
    let current: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("GET content {id}: unreadable body: {e}"))?;
    let version = current["version"]["number"]
        .as_u64()
        .ok_or_else(|| format!("GET content {id}: no version number in {current}"))?;
    let body = current["body"]["storage"]["value"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let response = http
        .put(format!("{url}/rest/api/content/{id}"))
        .header("Accept", "application/json")
        .basic_auth(user, Some(password))
        .json(&serde_json::json!({
            "id": id,
            "type": "page",
            "title": title,
            "version": { "number": version + 1 },
            "body": { "storage": { "value": body, "representation": "storage" } }
        }))
        .send()
        .await
        .map_err(|e| format!("PUT content {id}: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "PUT content {id} -> {}: {}",
            response.status(),
            response.text().await.unwrap_or_default()
        ));
    }
    let back: serde_json::Value = get("version")
        .await
        .map_err(|e| format!("GET content {id}: {e}"))?
        .json()
        .await
        .map_err(|e| format!("GET content {id}: unreadable body: {e}"))?;
    if back["title"].as_str() != Some(title) {
        return Err(format!(
            "{id} is still titled {:?} rather than {title:?}",
            back["title"]
        ));
    }
    Ok(())
}

async fn full(source: &dyn Source) -> (Vec<SyncItem>, String) {
    sync_from(source, None).await
}

async fn sync_from(source: &dyn Source, cursor: Option<String>) -> (Vec<SyncItem>, String) {
    let mut sink = VecSink(Vec::new());
    let next = source
        .sync(cursor, &mut sink)
        .await
        .expect("a sync against the seeded server");
    (sink.0, next)
}

fn ids(items: &[SyncItem]) -> Vec<String> {
    let mut ids: Vec<String> = items.iter().map(|i| i.entity.key.clone()).collect();
    ids.sort();
    ids
}

fn item<'a>(items: &'a [SyncItem], id: &str) -> &'a SyncItem {
    items
        .iter()
        .find(|i| i.entity.key == id)
        .unwrap_or_else(|| panic!("{id} is not in the run: {:?}", ids(items)))
}

/// The watermark inside the adapter's cursor.
fn modified_to(cursor: &str) -> chrono::DateTime<chrono::Utc> {
    let raw = serde_json::from_str::<serde_json::Value>(cursor)
        .ok()
        .and_then(|v| v["modified_to"].as_str().map(str::to_owned))
        .unwrap_or_else(|| panic!("not a cursor this adapter wrote: {cursor}"));
    raw.parse().unwrap_or_else(|e| panic!("{raw:?}: {e}"))
}

/// A port nothing listens on: bound to learn the number, then dropped.
fn dead_url() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

/// A bearer token that never existed, salted with the process id so a run
/// cannot accidentally collide with a real one.
fn bad_token() -> String {
    format!("revoked-{}", std::process::id())
}

/// A username this Confluence does not have, for the one test that sends a
/// wrong password: a failed login under it counts against an account that does
/// not exist, so the seed's admin cannot be locked out by it
/// ([`Seeded::refused_source`] has the whole reasoning).
fn nobody() -> String {
    format!("knobas-live-nobody-{}", std::process::id())
}

// ---------------------------------------------------------------------------

/// The cleanup's "really back" check is a check only if a server that does not
/// answer reads as a failure rather than as an edit undone.
///
/// Witnessed on a port nothing listens on. Needs no container -- but it lives
/// here, and is `#[ignore]`d with the rest, because [`restore_title`] does and
/// because the claim it pins is [`Renamed`]'s. The seeded Jira and TeamCity
/// suites carry the same test for the same reason.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn the_cleanup_reports_a_server_it_cannot_reach_rather_than_calling_the_edit_undone() {
    let failure = restore_title(
        &client(),
        &dead_url(),
        "knobas",
        "irrelevant",
        "98307",
        "SEPA payout retry design",
    )
    .await
    .expect_err("a port nothing listens on is not an edit undone");
    assert!(failure.starts_with("GET content 98307: "), "{failure}");
}

/// *Test connection* against the server the seed set up: the account the
/// credential belongs to, which is the criterion.
///
/// The version is deliberately **absent**. Confluence DC publishes it through
/// `/rest/api/settings/systemInfo`, which is administrators-only, so an
/// adapter that reported one would report *unreachable* for an ordinary
/// account. `ConnectionInfo` is explicitly "an adapter fills only what its API
/// actually exposes".
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn test_connection_names_the_seed_account() {
    let seeded = seeded();
    let info = seeded
        .source(seeded.scoped())
        .test_connection()
        .await
        .expect("the seeded server answers /rest/api/user/current");
    assert_eq!(
        info.account.as_deref(),
        Some(seeded.user.as_str()),
        "`/rest/api/user/current` names the account the credential belongs to: {info:?}"
    );
    assert_eq!(
        info.server_version, None,
        "the version endpoint is administrators-only, so this adapter says nothing rather than \
         something wrong"
    );
    assert_eq!(
        info.secret_expires_at, None,
        "PAT expiry needs /rest/pat/latest/tokens, which is outside this adapter's endpoint set"
    );
    println!(
        "SEEDED Confluence: account={:?} detail={:?}",
        info.account, info.detail
    );
}

/// **Every seeded page of the ENG space, by the id Confluence assigned.**
///
/// The exact set and nothing else: the `page` kind claims
/// `full_sync_exhaustive: true`, which is the engine's licence to tombstone
/// every row a `cursor: None` run did not return -- so a full sync that
/// quietly returned four of five pages would *delete* the fifth from the
/// mirror rather than merely sync fewer.
///
/// The space home page is deliberately **not** in the expected set: the seed
/// records the pages it created, the home page is the space's own, and this
/// assertion is about the fixture. It is checked to be present as an
/// *ancestor* instead, which is the thing the launcher path reads.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn a_full_sync_mirrors_every_seeded_page_of_the_space() {
    let seeded = seeded();
    seeded.clear_leftovers().await;
    let (items, cursor) = full(&*seeded.source(seeded.scoped())).await;

    let got = ids(&items);
    for id in seeded.space_ids() {
        assert!(
            got.contains(&id),
            "the seed created page {id} and the full sync did not return it: {got:?}"
        );
    }
    // The home page is the only thing the seed did not create and the space
    // does have, so this is the whole corpus of the space, not a window. The
    // space holds the showcase's pages besides the fixture's (#2456).
    assert!(
        got.len() <= seeded.space_ids().len() + 1,
        "the run returned pages the seed knows nothing about: {got:?}"
    );

    for it in &items {
        assert_eq!(it.entity.namespace, "confluence");
        assert_eq!(it.kind, "page", "{}", it.entity);
        assert!(!it.deleted, "a CQL search cannot report deletions");
        assert!(
            it.entity.key.chars().all(|c| c.is_ascii_digit()),
            "the entity key is Confluence's content id: {:?}",
            it.entity.key
        );
        // P5: the page Confluence itself named, on the URL the user typed.
        let web = it.web_url.as_deref().unwrap_or_else(|| {
            panic!(
                "{}: no web_url, so the detail view offers no Open in browser",
                it.entity
            )
        });
        assert!(web.starts_with(&seeded.url), "{web}");
        assert!(!it.title.trim().is_empty(), "{}", it.entity);
        assert!(
            it.body_text.starts_with(&it.title),
            "body_text is what FTS matches on and starts with the title: {:?}",
            it.body_text
        );
        // The record's own stamp, never `now()` -- and the newest one it
        // carries, page **and** discussion (#287). A comment in Confluence is
        // separate content and does not move its page's `version.when`, so an
        // item dated by the page alone would be a page commented on this
        // morning wearing last year's date; every reader that filters on
        // recency drops it, `knobas_core::inbox`'s mention window first. The
        // expected value is computed from the payload the same way
        // `crate::map` computes it, so this stays an assertion about **the
        // server's own timestamps** rather than about knobas' arithmetic.
        let stamps: Vec<&str> = std::iter::once(&it.payload["version"]["when"])
            .chain(
                it.payload["children"]["comment"]["results"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| &c["version"]["when"]),
            )
            .filter_map(serde_json::Value::as_str)
            .collect();
        assert!(
            !stamps.is_empty(),
            "{}: no version.when anywhere on {}",
            it.entity,
            it.payload
        );
        let newest = stamps
            .iter()
            .filter_map(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|t| t.with_timezone(&chrono::Utc))
            .max()
            .unwrap_or_else(|| panic!("{}: no parseable stamp in {stamps:?}", it.entity));
        assert_eq!(
            it.updated_at.map(|t| t.to_rfc3339()),
            Some(newest.to_rfc3339()),
            "{}: {stamps:?}",
            it.entity
        );
        // `children.comment.version` is asked for by `api::EXPAND`, and a page
        // with a discussion is where it can be seen to have arrived. Without
        // it every comment falls back to the page's date silently.
        if let Some(comments) = it.payload["children"]["comment"]["results"].as_array()
            && let Some(first) = comments.first()
        {
            assert!(
                first["version"]["when"].is_string(),
                "{}: this Confluence did not expand children.comment.version, so a comment \
                 can no longer date the page it is on: {first}",
                it.entity
            );
        }
    }

    // **The watermark is one of the stamps this run read off a page.** It was
    // `modified_to(&cursor) <= Utc::now()` until #347, which is the one shape
    // that cannot witness the sentence it carried: `Utc::now()` is evaluated
    // after the sync returned, so a watermark *set* from a clock reading
    // during the walk satisfies it by construction.
    //
    // Membership rather than equality with the newest, deliberately, and for
    // the reason the rename test below sets out at length: the position is
    // `min(newest emitted, ceiling)`, the ceiling is the newest page the
    // *probe* saw at run start, and the two are read a fraction of a second
    // apart through a CQL index that catches up when it likes. Both candidates
    // are a page's own `version.when` from this same scope, so both are in
    // this list -- and `now()` is in it under no implementation at all.
    let page_stamps: Vec<chrono::DateTime<chrono::Utc>> = items
        .iter()
        .filter_map(|it| it.payload["version"]["when"].as_str())
        .filter_map(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(&chrono::Utc))
        .collect();
    assert!(
        page_stamps.contains(&modified_to(&cursor)),
        "a full sync's watermark is a page's own version time, never a clock reading: {} is not \
         one of {page_stamps:?}",
        modified_to(&cursor)
    );
    println!(
        "SEEDED full sync: {} page(s) {:?}; cursor {cursor}",
        items.len(),
        got
    );
}

/// **The storage format verbatim in the payload, and the same body stripped to
/// text** -- the two halves of the criterion, on the page the fixture gives a
/// body to.
///
/// The verbatim half is what the next ticket renders; the stripped half is
/// what FTS indexes and what the detail view shows today. Asserted through the
/// *adapter*, so what is certified is what reaches the mirror.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn the_storage_format_is_verbatim_in_the_payload_and_stripped_in_the_body() {
    let seeded = seeded();
    seeded.clear_leftovers().await;
    let design = seeded.seeded_page("sepa-design").clone();
    let (items, _) = full(&*seeded.source(seeded.scoped())).await;
    let it = item(&items, &design.id);

    // What the server itself holds, fetched raw -- so "verbatim" is measured
    // against Confluence and not against the adapter's own reading of it.
    let record = seeded.content(&design.id, "body.storage").await;
    let storage = record["body"]["storage"]["value"]
        .as_str()
        .expect("the seeded page has a storage body");
    assert_eq!(
        it.payload["body"]["storage"]["value"], storage,
        "the payload keeps the storage format byte for byte"
    );
    assert_eq!(it.payload["body"]["storage"]["representation"], "storage");
    assert!(
        storage.contains("<h2>") && storage.contains("<p>"),
        "the seed builds <h2>/<p> sections, so this page is a real test of the stripper: \
         {storage}"
    );

    // The normalized half: the same words, no markup, headings on their own
    // lines.
    assert!(!it.body_text.contains('<'), "{:?}", it.body_text);
    assert!(
        it.body_text.contains("Backoff policy"),
        "the heading survives as text: {:?}",
        it.body_text
    );
    assert!(
        it.body_text.contains("TEMP_UNAVAILABLE"),
        "the <code> span's word survives, unbroken: {:?}",
        it.body_text
    );
    println!(
        "SEEDED storage ({} bytes) -> body_text:\n{}",
        storage.len(),
        it.body_text
    );
}

/// **The comments the seed posted, in the payload the way Jira's are** -- at
/// Confluence's own `children.comment` path, by the ids Confluence assigned,
/// and reaching `body_text` so the discussion is searchable.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn each_page_carries_its_comments_as_seeded() {
    let seeded = seeded();
    seeded.clear_leftovers().await;
    let (items, _) = full(&*seeded.source(seeded.scoped())).await;

    let mut with_comments = 0_usize;
    for page in &seeded.seed.pages {
        let it = item(&items, &page.id);
        let results = it.payload["children"]["comment"]["results"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "{} ({}): no comment container at children.comment -- a page with no \
                     comments must carry an empty one, or 'the server was not asked' is \
                     indistinguishable from 'there are none': {}",
                    page.id, page.title, it.payload["children"]
                )
            });
        let got: Vec<&str> = results.iter().filter_map(|c| c["id"].as_str()).collect();
        let want: Vec<&str> = page.comments.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            got, want,
            "{} ({}): the comments the seed recorded",
            page.id, page.title
        );

        for (record, seeded_comment) in results.iter().zip(&page.comments) {
            with_comments += 1;
            let body = record["body"]["storage"]["value"]
                .as_str()
                .unwrap_or_default();
            assert!(
                body.contains(&seeded_comment.text),
                "{}: the comment's own text, in its storage body: {body:?}",
                page.id
            );
            // The discussion reaches `body_text`, which is what FTS indexes --
            // the whole reason the comments are expanded at all.
            assert!(
                it.body_text.contains(&seeded_comment.text),
                "{}: {:?}",
                page.id,
                it.body_text
            );
        }
    }
    assert!(
        with_comments > 0,
        "no seeded page has a comment, so this test asserted nothing -- \
         `testenv/seed-atlassian-content.sh` no longer posts the fixture's comments"
    );
    println!(
        "SEEDED comments: {with_comments} across {} page(s), authored by {:?}",
        seeded.seed.pages.len(),
        seeded.seed.author
    );
}

/// **A search says when it was answered** (#3227): its `Date` header is the only
/// clock of Confluence's the adapter sees, and it decides which dates are not
/// believed. Without one the adapter takes this machine's clock. How the
/// container renders a date far ahead can't be shown here: no REST call sets
/// `version.when`.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn a_search_answers_with_the_servers_clock() {
    let seeded = seeded();
    let response = seeded
        .http
        .get(format!(
            "{}/rest/api/content/search?cql=type%3Dpage&limit=1",
            seeded.url
        ))
        .basic_auth(&seeded.user, Some(&seeded.password))
        .send()
        .await
        .expect("Confluence answers");
    let date = response
        .headers()
        .get(reqwest::header::DATE)
        .expect("a Date header")
        .to_str()
        .expect("a readable header");
    chrono::DateTime::parse_from_rfc2822(date)
        .unwrap_or_else(|e| panic!("{date:?} is not the date this adapter parses: {e}"));
}

/// **The zone this instance renders timestamps in**, read off a timestamp the
/// server rendered rather than assumed.
///
/// CQL date literals carry no zone and are read in the instance's own, and
/// Confluence publishes its settings only to administrators -- so the adapter
/// learns the offset from `version.when` on its run-start probe. Measured
/// here: this container answers **UTC with a `Z`**, so the cursor records
/// `tz_offset_secs: 0`. Jira DC sends `+02:00` for the same field on the same
/// host, which is exactly why this is read and not shared between the two
/// adapters.
///
/// The assertion is that the cursor's recorded zone is the one the payload was
/// rendered in -- not that it is zero. An instance configured otherwise stays
/// green, and an adapter that stopped reading the offset at all goes red.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn the_cursor_records_the_zone_the_server_renders_in() {
    let seeded = seeded();
    seeded.clear_leftovers().await;
    let (items, cursor) = full(&*seeded.source(seeded.scoped())).await;

    let stamped = items
        .iter()
        .find_map(|i| i.payload["version"]["when"].as_str())
        .expect("a seeded page carries version.when");
    let rendered = chrono::DateTime::parse_from_rfc3339(stamped)
        .unwrap_or_else(|e| panic!("{stamped:?} is not the RFC 3339 this adapter parses: {e}"));
    let offset = rendered.offset().local_minus_utc();

    let recorded = serde_json::from_str::<serde_json::Value>(&cursor).expect("the cursor is JSON")
        ["tz_offset_secs"]
        .as_i64()
        .expect("the cursor records the zone it queried in");
    // What makes the equality below a witness, asserted **before** it and on
    // the server's rendering rather than on the cursor's (#347). The same
    // `assert_ne!` stood *after* the equality and read `recorded`, where it
    // could not fail: once `recorded == offset` is pinned, the case it names
    // -- the probe read no timestamp and took the safe guess -- is already a
    // failure of the equality. The live hazard is the other one: a server that
    // really did render UTC-12 would make the equality true of an adapter that
    // had read nothing at all and fallen back.
    assert_ne!(
        i64::from(offset),
        i64::from(knobas_source_confluence::MIN_UTC_OFFSET_SECS),
        "this instance renders {stamped:?} in UTC-12, which is exactly the offset the probe \
         falls back to when it reads no timestamp -- so the equality below could no longer tell \
         a real read from the fallback"
    );
    assert_eq!(
        recorded,
        i64::from(offset),
        "the cursor's zone is the one the server rendered {stamped:?} in, so every CQL literal \
         is read back the way it was written"
    );
    println!("SEEDED zone: version.when {stamped:?} -> tz_offset_secs {recorded}");
}

/// **The declared project paths (#277) and the ancestor path, against the
/// real payload.**
///
/// A space is what a Jira project is (ADR-0010), and since #277 the census
/// resolves it through this adapter's **declaration** -- `space.key` and
/// `space.name` -- rather than through a per-source arm in knobas' own SQL.
/// A declaration is a claim about the corpus, so the corpus is where it is
/// checked: `passes_the_contract_battery_against_the_seeded_server` runs
/// clause 6 over these same items and refuses a path no item resolves, and
/// this test reads the two paths directly so a failure names the field rather
/// than the clause. The launcher and detail path reads the same payload for
/// its ancestors, and neither read lives in this crate.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn the_space_and_the_ancestors_are_where_their_readers_look() {
    let seeded = seeded();
    seeded.clear_leftovers().await;
    let (items, _) = full(&*seeded.source(seeded.scoped())).await;

    let mut spaces: BTreeMap<String, String> = BTreeMap::new();
    let mut depths: BTreeMap<String, usize> = BTreeMap::new();
    for page in &seeded.seed.pages {
        let it = item(&items, &page.id);
        // Read through the **declaration**, not through a literal path, so
        // what is certified is the thing the census actually resolves: an
        // adapter that moved its declaration without moving its expand -- or
        // the other way round -- fails here.
        let declared = knobas_source_confluence::descriptor_template()
            .payload_paths
            .into_iter()
            .find(|p| p.kind == it.kind)
            .unwrap_or_else(|| panic!("{}: no declaration for kind {:?}", page.id, it.kind));
        let key = resolve_string(&it.payload, &declared.project_key).unwrap_or_else(|| {
            panic!(
                "{}: the declared project_key {:?} resolves to nothing on the server's own \
                 payload: {}",
                page.id, declared.project_key, it.payload["space"]
            )
        });
        let name = resolve_string(&it.payload, &declared.project_name).unwrap_or_else(|| {
            panic!(
                "{}: the declared project_name {:?} resolves to nothing: {}",
                page.id, declared.project_name, it.payload["space"]
            )
        });
        let (key, name) = (key.as_str(), name.as_str());
        assert_eq!(key, seeded.seed.space, "{}", page.id);
        spaces.insert(key.to_owned(), name.to_owned());

        // The launcher's path: ancestor **titles**, outermost first. The seed
        // builds the tree under the space home, so the *outermost* ancestor is
        // that home page for every page; the *innermost* is whatever the seed
        // put this page under, which is the home page for all but the one page
        // it nests deeper (#396). Both ends are asserted, against
        // `seed-state.json`'s own record of where each page went, so a tree
        // that flattened or re-rooted itself fails here rather than quietly
        // shortening every path.
        let ancestors = it.payload["ancestors"].as_array().unwrap_or_else(|| {
            panic!(
                "{}: no ancestors array: {}",
                page.id, it.payload["ancestors"]
            )
        });
        let first = ancestors
            .first()
            .unwrap_or_else(|| panic!("{} ({}): no ancestors at all", page.id, page.title));
        assert_eq!(
            first["id"].as_str(),
            Some(seeded.seed.home_page_id.as_str()),
            "{}: the space home is the outermost ancestor of every seeded page",
            page.id
        );
        assert_eq!(
            ancestors.last().and_then(|a| a["id"].as_str()),
            Some(page.parent_id.as_str()),
            "{}: the innermost ancestor is the page the seed put it under",
            page.id
        );
        for a in ancestors {
            assert!(
                a["title"].as_str().is_some_and(|t| !t.trim().is_empty()),
                "{}: an ancestor with no title is a path segment the launcher cannot draw: {a}",
                page.id
            );
        }
        depths.insert(page.fixture_id.clone(), ancestors.len());
    }
    // The seed nests one page and hangs the other four straight off the space
    // home, and the whole corpus is in hand here, so the *shape* is asserted
    // rather than any one page's place. It has to be, twice over. A corpus that
    // lost the nesting would leave every path assertion in this repo true and
    // one segment long -- including the launcher's, which asserts equality
    // against whatever the server says. And a corpus that gained a nesting
    // cannot be caught by the per-page equality above: on the find-by-title
    // path `parent_id` is the server's own answer, so a page an earlier run had
    // moved under a sibling records that sibling and matches itself.
    let deeper: Vec<_> = depths.iter().filter(|&(_, &d)| d != 1).collect();
    assert_eq!(
        deeper.len(),
        1,
        "the seed nests exactly one page and puts the rest directly under the space home. None \
         deeper, and nothing here or in the launcher's live test can witness a joined ancestor \
         path; more than one, and a page is somewhere the seed did not put it: {depths:?}"
    );
    assert_eq!(
        deeper[0].1, &2,
        "the nested page sits two deep -- the space home and the one page below it: {depths:?}"
    );
    println!("SEEDED spaces, as ADR-0010's census reads them: {spaces:?}");
    println!("SEEDED ancestor depths, by fixture id: {depths:?}");
}

/// **The paged walk, for real.**
///
/// A page size of two over a corpus of five means the walk asks at least
/// three results, each after the first one row early, from the last page read
/// (`order by created asc, id asc`, #1976), and the expansions have to
/// survive it. Without this the adapter would be certified only on corpora
/// that fit in one page -- which every fixture does.
///
/// # The one precondition a paged walk has, and why it is waited for
///
/// The walk's ordering key was the corpus's `lastmodified` until #1976, and
/// this suite moves one page's twice: `a_renamed_page_keeps_its_id_and_moves_the_watermark_to_itself`
/// renames `sepa-design` and then puts the title back, each a version bump,
/// and `a_run_reports_its_walk_over_the_real_pages` does the same (#2113).
/// Each polls the index out to [`INDEX_BUDGET`] for the *rename*; the restore
/// happens in [`Renamed`]'s `Drop`, which checks the record but cannot wait
/// on the index. `clear_leftovers` above is a second such write whenever a
/// killed run left a title behind.
///
/// Confluence indexes those asynchronously, so the reordering they cause can
/// land at any moment afterwards -- including between two requests of this
/// walk, which is the one read in this suite that cannot survive it. That
/// happened once, on #317's live run (issue #341): one id served twice and one
/// missed, which is arithmetic and not chance. In pages of two over six pages,
/// a page that moves from second to last between the first and second request
/// pulls the tail one place left, so the offset that would have returned the
/// third page returns the fourth, and the moved page comes round again at the
/// end.
///
/// So the walk waits for the index to agree with the records before it starts
/// ([`Seeded::settled_index_order`]) rather than assuming ten intervening
/// tests were enough time. Waiting, and not reordering the tests: libtest runs
/// them alphabetically, which is not a fact this file states anywhere and not
/// one a rename would preserve, and it would leave `clear_leftovers`' own
/// write unwaited-for anyway.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn a_walk_in_pages_of_two_returns_the_whole_corpus_and_the_expansions_survive_it() {
    let seeded = seeded();
    seeded.clear_leftovers().await;
    let settled = seeded.settled_index_order().await;
    let mut config = seeded.scoped();
    config["page_size"] = serde_json::json!(2);

    let (paged, _) = full(&*seeded.source(config)).await;
    let (whole, _) = full(&*seeded.source(seeded.scoped())).await;
    // Read back, for the failure message alone: an order that moved anyway
    // says the corpus was written to while the walk ran, which is a different
    // report from the adapter dropping a page.
    let after = seeded.index_order().await;
    assert_eq!(
        ids(&paged),
        ids(&whole),
        "a walk in pages of two returns the same corpus as one in pages of fifty -- the index \
         ordered the corpus {settled:?} before the walk and {after:?} after it, so an order \
         that moved is a write this run did not wait out and an order that did not is the \
         adapter's own paging"
    );
    assert!(
        paged.len() > 2,
        "the corpus fits in one page of two, so no second result was asked for and this \
         test asserted nothing: {:?}",
        ids(&paged)
    );
    for it in &paged {
        assert!(
            it.payload["body"]["storage"].get("value").is_some(),
            "{}: the body expansion did not survive the paged walk: {}",
            it.entity,
            it.payload["body"]
        );
        assert!(
            it.payload["space"].get("key").is_some(),
            "{}: the space expansion did not survive the paged walk",
            it.entity
        );
        assert!(
            it.payload["children"]["comment"].get("results").is_some(),
            "{}: the comment container did not survive the paged walk",
            it.entity
        );
    }
    println!("SEEDED paged walk: {} page(s) in pages of two", paged.len());
}

/// **CQL offers no keyset on `id`** (#1976), which is why the walk anchors
/// its offset results instead (`crate::walk`'s module docs in the adapter):
/// a range on `id` is refused, and `order by created asc, id asc`, the walk's
/// order, is accepted.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn a_cql_range_on_id_is_refused_and_the_walks_order_is_not() {
    let seeded = seeded();
    let ask = |cql: String| {
        let seeded = &seeded;
        async move {
            let response = seeded
                .http
                .get(format!("{}/rest/api/content/search", seeded.url))
                .header("Accept", "application/json")
                .basic_auth(&seeded.user, Some(&seeded.password))
                .query(&[("cql", cql.as_str()), ("limit", "1")])
                .send()
                .await
                .unwrap_or_else(|e| panic!("{cql}: {e}"));
            let status = response.status().as_u16();
            (status, response.text().await.unwrap_or_default())
        }
    };
    let space = &seeded.seed.space;
    let (status, body) = ask(format!(
        "type = page AND space in (\"{space}\") AND id > 1 order by id asc"
    ))
    .await;
    println!("id > 1: {status} {body}");
    assert_eq!(status, 400, "a range on id: {body}");
    let (status, body) = ask(format!(
        "type = page AND space in (\"{space}\") order by created asc, id asc"
    ))
    .await;
    assert_eq!(status, 200, "the walk's order: {body}");
}

/// **Battery clause 2 against a real index, then a rename.**
///
/// Full run; idle run (clause 2, which no other suite can measure for this
/// adapter); one seeded page renamed through Confluence's own REST API; then
/// the next run returns *exactly* that page, **under the same entity id**, the
/// watermark moves to that page's own `version.when`, and the run after that
/// is idle again.
///
/// Three criteria in one sequence, because they are one behaviour: the id
/// survives the rename, the position advances only as far as the run
/// witnessed, and the overlap does not turn into "everything arrives twice".
///
/// The idle poll at the end is not ceremony: it is the only shape that shows a
/// cursor whose `seen` set forgot what the run *skipped*. Full sync then idle
/// is stable under that bug, because a full sync skips nothing.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn a_renamed_page_keeps_its_id_and_moves_the_watermark_to_itself() {
    let seeded = seeded();
    let mut guard = Renamed::new(&seeded).await;
    let source = seeded.source(seeded.scoped());
    let target = seeded.seeded_page("sepa-design").clone();

    let (items, cursor) = full(&*source).await;
    let before = item(&items, &target.id);
    assert_eq!(before.title, target.title, "the seed's own title, to start");
    let baseline = before
        .updated_at
        .expect("a real Confluence always stamps version.when");

    let (idle, same) = sync_from(&*source, Some(cursor.clone())).await;
    assert!(
        idle.is_empty(),
        "nothing changed, so nothing is emitted: {:?}",
        ids(&idle)
    );
    assert_eq!(same, cursor, "byte-identical");

    let renamed_title = guard.rename(&seeded, &target.id, &target.title).await;

    // Confluence's CQL reads an index its write path updates asynchronously,
    // so the run that first sees the rename is polled for rather than assumed
    // to be the very next one. Every poll before that one is idle and hands
    // the cursor straight back.
    let deadline = std::time::Instant::now() + INDEX_BUDGET;
    let (changed, moved) = loop {
        let (items, next) = sync_from(&*source, Some(cursor.clone())).await;
        if !items.is_empty() {
            break (items, next);
        }
        assert_eq!(
            next, cursor,
            "an idle poll hands back the cursor it was given"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "the rename of {} did not reach Confluence's search index within {INDEX_BUDGET:?}",
            target.id
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    };

    assert_eq!(
        ids(&changed),
        vec![target.id.clone()],
        "the next incremental run returns exactly the page that was renamed"
    );
    let after = item(&changed, &target.id);
    // **The criterion.** A rename in Confluence is not a new entity: the id is
    // the content id, so every link, note and timer knobas drew to this page
    // survives the rename.
    assert_eq!(
        after.entity, before.entity,
        "a renamed page keeps its id -- {:?} became {renamed_title:?}",
        target.title
    );
    assert_eq!(after.title, renamed_title, "and the new title is mirrored");

    let witnessed = after
        .updated_at
        .expect("a real Confluence always stamps version.when");
    assert!(
        witnessed > baseline,
        "the rename moved the page's own version time forward: {witnessed} after {baseline}"
    );

    // **The watermark rule, as the ceiling makes it** -- and the inequality is
    // the assertion, not a weaker version of an equality.
    //
    // Measured on this container (2026-09-03): a run probes for its ceiling
    // and then walks, and Confluence's CQL index caught up *in between* on the
    // run that first saw the rename -- so the probe returned the previous
    // newest page and the walk returned the renamed one, whose stamp is later
    // than the ceiling. Clamping is exactly what is supposed to happen there:
    // advancing to an edit made after run start would put the run's own
    // duration below the next query's lower bound and hide every other edit
    // made while it ran. The next run re-walks from two minutes before the
    // clamped position and re-offers it, which is what the idle poll below
    // shows settling.
    //
    // So the position sits between the baseline and what this run witnessed,
    // and never at `now()`. An equality here would be green or red depending
    // on which side of a millisecond the index landed.
    let moved_to = modified_to(&moved);
    assert!(
        moved_to >= baseline,
        "the position never moves backwards: {moved_to} before {baseline}"
    );
    assert!(
        moved_to <= witnessed,
        "the position never passes what the run witnessed -- and never reaches `now()`: \
         {moved_to} is after the renamed page's own {witnessed}"
    );
    // A third clause stood here until #347 -- `moved_to <= Utc::now()`,
    // carrying "a watermark after `now()` would mean the run advanced past
    // what it witnessed". The clause above says exactly that, against what
    // this run actually witnessed instead of against the test host's clock,
    // and it fails first on anything that falsifies the inequality. Its own
    // message already spells out "and never reaches `now()`", which is the
    // claim; a wall-clock comparison was a stand-in for it.
    println!(
        "SEEDED watermark after the rename: {moved_to} (the page's own stamp is {witnessed}; \
         equal when the run-start probe already saw the edit, earlier when the index caught up \
         between the probe and the walk)"
    );

    let (idle, still) = sync_from(&*source, Some(moved.clone())).await;
    assert!(
        idle.is_empty(),
        "the run after the rename skips it -- the record stayed in the cursor's `seen` set: \
         {:?}",
        ids(&idle)
    );
    assert_eq!(still, moved, "byte-identical");
    println!("SEEDED cursor after renaming {}: {moved}", target.id);
}

/// **What a real Confluence does with a credential it does not accept**,
/// measured at the wire and then through the adapter.
///
/// The Jira half of this certification (#276) found the product does three
/// different things depending on the scheme, and that a bad *bearer* token
/// there searches **anonymously** and answers 200 with an empty result set.
/// The same question has to be asked of this product rather than assumed from
/// the other, which is what the raw probes below are for -- they print what
/// they found, so a reviewer reads the answer rather than the guess.
///
/// Whatever the statuses turn out to be, the adapter's job is fixed: 401 and
/// 403 alike are [`SourceError::Unauthorized`] (contract §4.1), which is what
/// puts *Re-enter* on screen, and the classification must be the same from
/// `test_connection` and from mid-`sync`.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn a_rejected_credential_is_refused_and_the_seed_account_still_works() {
    let seeded = seeded();

    async fn probe(request: reqwest::RequestBuilder) -> (u16, String) {
        let response = request.send().await.expect("Confluence answered");
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        (status, body)
    }
    let get = |path: &str| {
        seeded
            .http
            .get(format!("{}/{path}", seeded.url))
            .header("Accept", "application/json")
    };
    let search = "rest/api/content/search?cql=type%20%3D%20page&limit=1";

    // A wrong bearer token. Never a wrong password on the seed's own account:
    // see `Seeded::refused_source`.
    for path in ["rest/api/user/current", search] {
        let (status, body) = probe(get(path).bearer_auth(bad_token())).await;
        println!(
            "SEEDED wrong bearer token on /{path}: {status} {}",
            &body[..body.len().min(200)]
        );
        assert_ne!(
            status, 200,
            "/{path} answered a token this Confluence cannot resolve with 200. If that is now \
             the product's behaviour, `the_search_that_could_read_as_an_empty_corpus_is_never_\
             the_first_call` is the test that has to hold the line -- read it before changing \
             this one: {body}"
        );
    }

    // A wrong password, under a username this Confluence does not have, one
    // request and no more: a failed login under a name that does not exist
    // counts against no account.
    let (status, body) =
        probe(get("rest/api/user/current").basic_auth(nobody(), Some("nope"))).await;
    println!(
        "SEEDED wrong password on /rest/api/user/current: {status} {}",
        &body[..body.len().min(200)]
    );
    assert!(
        status == 401 || status == 403,
        "a credential this Confluence refuses must be a refusal: {status} {body}"
    );

    // Whatever the scheme and whatever the body, the adapter classifies it the
    // one way the engine acts on -- and identically from both entry points,
    // which is what makes the sources view offer *Re-enter* for a credential
    // that expired after the source was added.
    let refused = seeded.refused_source(seeded.scoped());
    let connected = refused.test_connection().await;
    assert!(
        matches!(connected, Err(SourceError::Unauthorized { .. })),
        "{connected:?}"
    );
    let mut sink = VecSink(Vec::new());
    let synced = refused.sync(None, &mut sink).await;
    assert!(
        matches!(synced, Err(SourceError::Unauthorized { .. })),
        "{synced:?}"
    );
    assert!(
        sink.0.is_empty(),
        "nothing is emitted from a refused run: {:?}",
        ids(&sink.0)
    );

    // And the seed's own account still works. Not decoration: this is the
    // assertion that fails the moment somebody "simplifies" the wrong-password
    // probe above onto the real username, which locks the account out and
    // takes every later test in this run with it.
    seeded
        .source(seeded.scoped())
        .test_connection()
        .await
        .expect(
            "the seeded admin account must still authenticate after this test: an Atlassian \
             server answers a refusal to the *correct* password once an account has failed a \
             few logins, so nothing here may send a wrong password under it",
        );
}

/// **The search that could read as an empty corpus is never the first call a
/// run makes.**
///
/// A content search is a read a server may allow anonymously. Where it does,
/// an unresolvable credential answers 200 with an empty result set -- which is
/// indistinguishable from a wiki whose pages were all deleted. The `page` kind
/// claims `full_sync_exhaustive: true`, so a `cursor: None` run reported `Ok`
/// with no items is the engine's licence to tombstone every page in the
/// mirror. A run that started at the search would therefore answer a bad
/// credential by deleting the corpus.
///
/// It does not, because the run asks `/rest/api/user/current` first -- a call
/// that has no anonymous answer. This test is what stops a later
/// "optimization" (a cached identity, say) from quietly removing the guard,
/// and it holds whether or not this particular instance allows anonymous
/// reads: the ordering is asserted, not the permission.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn the_search_that_could_read_as_an_empty_corpus_is_never_the_first_call() {
    let seeded = seeded();
    let mut sink = VecSink(Vec::new());
    let refused = seeded
        .refused_source(seeded.scoped())
        .sync(None, &mut sink)
        .await;
    assert!(
        matches!(refused, Err(SourceError::Unauthorized { .. })),
        "a credential this Confluence will not resolve must be refused before the search, not \
         reported as a source with no pages: {refused:?}"
    );
    assert!(
        sink.0.is_empty(),
        "nothing is emitted from a refused run -- an `Ok` with an empty sink here is the \
         tombstoning case: {:?}",
        ids(&sink.0)
    );
    println!("SEEDED refused run: {refused:?}, sink empty");
}

/// The contract battery -- the suite every adapter must pass -- against the
/// server that decides.
///
/// Three clauses matter most here, and none of them can be run anywhere else:
///
/// * **Clause 2** is what this corpus was seeded for -- an incremental run
///   after no changes emits nothing and returns the same cursor.
/// * **Clause 5** is what this adapter's read-only descriptor rests on: it
///   declares no write ops, so the battery calls `write` with *every* op the
///   SPI knows and each must be refused with `Protocol`.
/// * **Clause 6** (#277) holds the payload declaration against this adapter's
///   own corpus: `space.key` and `space.name` must resolve to strings on the
///   server's real records, and every field this adapter declares nothing for
///   must resolve to nothing. A declaration is a claim about a corpus, so a
///   real corpus is the only thing that can judge it.
///
/// Faults are real: a bearer token that never existed draws Confluence's own
/// refusal, and a port nothing listens on is unreachable.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn passes_the_contract_battery_against_the_seeded_server() {
    let seeded = seeded();
    seeded.clear_leftovers().await;
    battery(move |fault| match fault {
        Fault::None => seeded.source(seeded.scoped()),
        Fault::Unauthorized => seeded.refused_source(seeded.scoped()),
        Fault::Unreachable => seeded.source_at(&dead_url(), seeded.scoped()),
    })
    .await;
}

/// A source with **no** space list mirrors every space the account can see --
/// which is what the criterion says an empty list means, and the direction
/// that is easy to get backwards (an empty list read as "nothing" would make
/// an unconfigured source sync silently nothing at all).
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn an_empty_space_list_means_every_space_the_account_can_see() {
    let seeded = seeded();
    seeded.clear_leftovers().await;
    let (unscoped, _) = full(&*seeded.source(serde_json::json!({}))).await;
    let (scoped, _) = full(&*seeded.source(seeded.scoped())).await;

    for id in seeded.seeded_ids() {
        assert!(
            ids(&unscoped).contains(&id),
            "an unconfigured source must see the seeded pages too: {:?}",
            ids(&unscoped)
        );
    }
    assert!(
        unscoped.len() >= scoped.len(),
        "every space is not fewer pages than one space: {} vs {}",
        unscoped.len(),
        scoped.len()
    );
    println!(
        "SEEDED scope: {} page(s) with no space list, {} scoped to {}",
        unscoped.len(),
        scoped.len(),
        seeded.seed.space
    );
}

/// The role data check (#1199, ADR-0028) on the seeded corpus: the wiki the
/// adapter claims is filled by the pages a full sync emits.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn fills_every_role_it_claims_on_the_seeded_corpus() {
    let seeded = seeded();
    knobas_source::contract::fills_its_roles(&*seeded.source(seeded.scoped())).await;
}

/// The walk reading against the real server (#1381): a full run reports every
/// page of the space as `pages`, with the total where this Confluence reports
/// `totalSize` and without it where it does not. What the real server does is
/// printed, because the adapter cannot know which it will meet.
///
/// Over 2-result pages, so a `totalSize` that counted only *this* page (the
/// envelope's `size`) reads below the whole space on the first reading, which
/// the clamp to `done` would otherwise hide by the last.
///
/// **The window is made, not found (#2113).** The idle run's window is the
/// two minutes before the full run's watermark, read from the records, and
/// the CQL behind it reads the index. After a quiet spell the first edit
/// moves the record at once and the index seconds later, so a run in between
/// takes a watermark two minutes past every `lastmodified` the index holds
/// and walks an empty window -- red on a Confluence left up between runs. So
/// the test makes that edit itself, a rename, and waits for the index to
/// serve it before either run: record and index then agree on the newest
/// page, and the window holds it on any fixture.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn a_run_reports_its_walk_over_the_real_pages() {
    let seeded = seeded();
    let mut guard = Renamed::new(&seeded).await;
    let target = seeded.seeded_page("sepa-design").clone();
    let renamed = guard.rename(&seeded, &target.id, &target.title).await;
    seeded.indexed_as(&target.id, &renamed).await;
    let mut paged = seeded.scoped();
    paged["page_size"] = serde_json::json!(2);
    let source = seeded.source(paged);
    let mut first = Walking::default();
    let cursor = source.sync(None, &mut first).await.expect("full sync");
    let mut idle = Walking::default();
    source
        .sync(Some(cursor), &mut idle)
        .await
        .expect("idle sync");
    println!(
        "walk: full run {} items, {} readings, first {:?}, last {:?}; idle run {} items, {} readings, first {:?}, last {:?}",
        first.items.len(),
        first.readings.len(),
        first.readings.first(),
        first.readings.last(),
        idle.items.len(),
        idle.readings.len(),
        idle.readings.first(),
        idle.readings.last()
    );
    let (done, of, unit) = first.readings.last().cloned().expect("readings");
    assert_eq!(unit, "pages");
    assert!(done > 0, "the seeded space has pages");
    assert!(done > 2, "the space spans more than one result page");
    let expected: Vec<_> = (0..=done)
        .map(|n| (n, of.map(|_| done), "pages".to_owned()))
        .collect();
    assert_eq!(
        first.readings, expected,
        "0 to N of the whole result's N on every reading, or of nothing on every one"
    );
    assert_eq!(idle.items.len(), 0);
    // The idle run sweeps every page's place first and reports it (#1389):
    // one count of `pages` from 0 through the sweep and on through the
    // window, never going back, and ending at its own total.
    let (idle_done, idle_of, idle_unit) =
        idle.readings.last().cloned().expect("the idle run reports");
    assert_eq!(idle_unit, "pages");
    assert!(
        idle_done > done,
        "the full run's {done} pages, then the window on top, the rename of {} in it: {idle_done}",
        target.id
    );
    assert_eq!(idle_of, of.map(|_| idle_done), "it ends at its own total");
    let counts: Vec<u64> = idle.readings.iter().map(|r| r.0).collect();
    assert_eq!(
        counts,
        (0..=idle_done).collect::<Vec<_>>(),
        "one step at a time"
    );
    assert!(idle.readings.iter().all(|r| r.2 == "pages"));
}

// -- What the credential may not write (#2053) ------------------------------

/// The user [`a_viewer_is_refused_the_writes_of_a_space_it_may_only_view`]
/// mints, and the private space only it and the seed's admin can see.
const VIEWER: &str = "knobas-live-viewer";
const VIEWER_PASSWORD: &str = "knobas-live-viewer-2053";
const VIEWER_SPACE: &str = "KNOBASRO";

/// One request as `user`, answering the status and the JSON body (`Null`
/// for none).
async fn call_as(
    seeded: &Seeded,
    (user, password): (&str, &str),
    method: reqwest::Method,
    path: &str,
    body: Option<serde_json::Value>,
) -> (u16, serde_json::Value) {
    let mut request = seeded
        .http
        .request(method.clone(), format!("{}/{path}", seeded.url))
        .basic_auth(user, Some(password))
        .header("Accept", "application/json");
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request
        .send()
        .await
        .unwrap_or_else(|e| panic!("{method} {path}: {e}"));
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    (
        status,
        serde_json::from_str(&text).unwrap_or(serde_json::Value::Null),
    )
}

/// The viewer and its space, taken away again from `Drop` and checked gone.
struct Minted(Mint);

/// What [`Minted`] takes away, and how.
#[derive(Clone)]
struct Mint {
    url: String,
    admin: (String, String),
    /// The viewer's token id, once it minted one.
    token: Option<u64>,
}

impl Minted {
    /// Clears what a killed run left, then mints the viewer and the space,
    /// and gives the viewer *View* there and nothing else.
    async fn new(seeded: &Seeded) -> (Minted, String) {
        let mint = Mint {
            url: seeded.url.clone(),
            admin: (seeded.user.clone(), seeded.password.clone()),
            token: None,
        };
        if let Err(left) = mint.take_away(&seeded.http).await {
            panic!("an earlier run's viewer could not be taken away: {left}");
        }
        let admin = (seeded.user.as_str(), seeded.password.as_str());
        let (status, made) = call_as(
            seeded,
            admin,
            reqwest::Method::POST,
            "rest/api/admin/user",
            Some(serde_json::json!({
                "userName": VIEWER,
                "fullName": "Live viewer",
                "email": "viewer@example.com",
                "password": VIEWER_PASSWORD,
                "notifyViaEmail": false,
            })),
        )
        .await;
        assert!(
            matches!(status, 200 | 201),
            "minting {VIEWER}: {status} {made}"
        );
        // From here on `Drop` takes the user away again, and the space if
        // it was made.
        let minted = Minted(mint);
        let viewer_key = made["userKey"].as_str().expect("a user key").to_owned();
        // A private space: only its creator holds anything in it.
        let (status, space) = call_as(
            seeded,
            admin,
            reqwest::Method::POST,
            "rest/api/space/_private",
            Some(serde_json::json!({ "key": VIEWER_SPACE, "name": "Read only" })),
        )
        .await;
        assert_eq!(status, 200, "creating {VIEWER_SPACE}: {space}");
        let home = space["homepage"]["id"]
            .as_str()
            .expect("the space has a home page")
            .to_owned();
        let (status, granted) = call_as(
            seeded,
            admin,
            reqwest::Method::PUT,
            &format!("rest/api/space/{VIEWER_SPACE}/permissions/user/{viewer_key}/grant"),
            Some(serde_json::json!([{ "targetType": "space", "operationKey": "read" }])),
        )
        .await;
        assert_eq!(
            status, 204,
            "granting {VIEWER} View on {VIEWER_SPACE}: {granted}"
        );
        (minted, home)
    }

    /// The viewer's personal access token, minted by the viewer.
    async fn token(&mut self, seeded: &Seeded) -> String {
        let (status, made) = call_as(
            seeded,
            (VIEWER, VIEWER_PASSWORD),
            reqwest::Method::POST,
            "rest/pat/latest/tokens",
            Some(serde_json::json!({ "name": "knobas-live-2053", "expirationDuration": 1 })),
        )
        .await;
        assert_eq!(status, 201, "minting the viewer's token: {made}");
        self.0.token = made["id"].as_u64();
        made["rawToken"].as_str().expect("a raw token").to_owned()
    }
}

impl Mint {
    /// The token deleted (its `204` checked), then the space and the user,
    /// each checked gone. Deleting the user takes its tokens too.
    async fn take_away(&self, http: &reqwest::Client) -> Result<(), String> {
        let (url, (user, password)) = (&self.url, &self.admin);
        let send = |method: reqwest::Method, path: String, auth: (String, String)| {
            let request = http
                .request(method, format!("{url}/{path}"))
                .basic_auth(auth.0, Some(auth.1))
                .header("Accept", "application/json");
            async move {
                let response = request.send().await.map_err(|e| format!("{path}: {e}"))?;
                let status = response.status().as_u16();
                let body = response.text().await.unwrap_or_default();
                Ok::<_, String>((status, body))
            }
        };
        let admin = (user.clone(), password.clone());
        let viewer = (VIEWER.to_owned(), VIEWER_PASSWORD.to_owned());
        if let Some(id) = self.token {
            let (status, body) = send(
                reqwest::Method::DELETE,
                format!("rest/pat/latest/tokens/{id}"),
                viewer.clone(),
            )
            .await?;
            if status != 204 {
                return Err(format!(
                    "the viewer's token {id} answered {status} to its delete: {body}"
                ));
            }
        }
        let gone = |path: String| {
            let send = &send;
            let admin = admin.clone();
            async move {
                for _ in 0..60 {
                    if send(reqwest::Method::GET, path.clone(), admin.clone())
                        .await?
                        .0
                        == 404
                    {
                        return Ok(());
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                Err(format!("{path} is still there"))
            }
        };
        let space = format!("rest/api/space/{VIEWER_SPACE}");
        if send(reqwest::Method::GET, space.clone(), admin.clone())
            .await?
            .0
            != 404
        {
            send(reqwest::Method::DELETE, space.clone(), admin.clone()).await?;
            gone(space).await?;
        }
        let user_path = format!("rest/api/user?username={VIEWER}");
        if send(reqwest::Method::GET, user_path.clone(), admin.clone())
            .await?
            .0
            != 404
        {
            send(
                reqwest::Method::DELETE,
                format!("rest/api/admin/user/{VIEWER}"),
                admin.clone(),
            )
            .await?;
            gone(user_path).await?;
        }
        Ok(())
    }
}

impl Drop for Minted {
    fn drop(&mut self) {
        let mint = self.0.clone();
        Cleanup::new(
            "the live suite did not take away the viewer it minted, so the server is no longer \
             in the plain-seed state",
            format!("{VIEWER} and space {VIEWER_SPACE} may still exist; the next run clears them"),
        )
        .run(move || async move { mint.take_away(&client()).await });
    }
}

/// **A user who may only view a space is refused its writes, saying why, and
/// the same user may write the seeded space** (#2053). The viewer is minted
/// for the case (ADR-0013) with *View* on a private space and nothing else,
/// and asks through its own personal access token. The seeded space grants
/// `confluence-users`, which the viewer is in, so its writes there stay
/// enabled, and so do the seed admin's in the viewer's space.
///
/// No write is sent to find out: the pages asked about keep their version
/// and their comments.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn a_viewer_is_refused_the_writes_of_a_space_it_may_only_view() {
    use knobas_source::grants::WriteAsk;

    let seeded = seeded();
    seeded.clear_leftovers().await;
    let (mut minted, home) = Minted::new(&seeded).await;
    let token = minted.token(&seeded).await;
    let viewer = seeded.build_source(&seeded.url, AuthMethod::Pat, &token, seeded.scoped());
    let eng = seeded.seeded_page("sepa-design").id.clone();
    let asks = |id: &str| -> Vec<WriteAsk> {
        ["comment", "update_page", "create_page"]
            .into_iter()
            .map(|op| WriteAsk {
                entity: format!("confluence:{id}"),
                op: op.to_owned(),
                field: None,
            })
            .collect()
    };
    let state = |id: String| {
        let seeded = &seeded;
        async move {
            let (status, page) = call_as(
                seeded,
                (&seeded.user, &seeded.password),
                reqwest::Method::GET,
                &format!("rest/api/content/{id}?expand=version,children.comment"),
                None,
            )
            .await;
            assert_eq!(status, 200, "reading {id}: {page}");
            (
                page["version"]["number"].clone(),
                page["children"]["comment"]["size"].clone(),
            )
        }
    };
    let before = (state(home.clone()).await, state(eng.clone()).await);

    let refused = viewer
        .refused_writes(&asks(&home))
        .await
        .expect("the viewer's answer");
    let said: Vec<(&str, &str)> = refused
        .iter()
        .map(|r| (r.op.as_str(), r.reason.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            (
                "comment",
                "This Confluence user cannot comment in Read only: it lacks the Add comment \
                 permission"
            ),
            (
                "update_page",
                "This Confluence user cannot edit pages in Read only: it lacks the Add page \
                 permission"
            ),
            (
                "create_page",
                "This Confluence user cannot add pages to Read only: it lacks the Add page \
                 permission"
            ),
        ],
        "{refused:?}"
    );
    assert!(
        refused
            .iter()
            .all(|r| r.entity == format!("confluence:{home}"))
    );
    assert_eq!(
        viewer.refused_writes(&asks(&eng)).await.expect("an answer"),
        vec![],
        "confluence-users may write the seeded space"
    );
    assert_eq!(
        seeded
            .source(seeded.scoped())
            .refused_writes(&asks(&home))
            .await
            .expect("an answer"),
        vec![],
        "the space's creator may write it"
    );
    assert_eq!(
        (state(home).await, state(eng).await),
        before,
        "nothing was written to find out"
    );
    drop(minted);
}

// -- the refresh: one page read by id (ADR-0031, #2096) ----------------------

/// A page this suite creates to read back and then delete, deleted from the
/// trash too when the guard drops -- passing or panicking alike -- and the
/// removal checked. A killed run's page is the seed's to clear: the content
/// seed deletes every ENG page it did not create (#2114).
struct Created {
    url: String,
    user: String,
    password: String,
    id: Option<String>,
}

impl Drop for Created {
    fn drop(&mut self) {
        let Some(id) = self.id.take() else {
            return;
        };
        let (url, user, password) = (self.url.clone(), self.user.clone(), self.password.clone());
        Cleanup::new(
            "the live suite did not delete the page its refresh test created",
            format!("page {id} may still be in the ENG space or its trash"),
        )
        .run(move || async move { purge(&client(), &url, &user, &password, &id).await });
    }
}

/// Delete a page and purge it from the trash, and check nothing answers for
/// it afterwards in either status.
async fn purge(
    http: &reqwest::Client,
    url: &str,
    user: &str,
    password: &str,
    id: &str,
) -> Result<(), String> {
    let send = |method: reqwest::Method, query: &'static str| {
        http.request(method, format!("{url}/rest/api/content/{id}{query}"))
            .header("Accept", "application/json")
            .basic_auth(user, Some(password))
            .send()
    };
    for query in ["", "?status=trashed"] {
        let status = send(reqwest::Method::DELETE, query)
            .await
            .map_err(|e| format!("DELETE content {id}{query}: {e}"))?
            .status();
        if !status.is_success() && status != reqwest::StatusCode::NOT_FOUND {
            return Err(format!("DELETE content {id}{query} -> {status}"));
        }
    }
    for query in ["", "?status=trashed"] {
        let status = send(reqwest::Method::GET, query)
            .await
            .map_err(|e| format!("GET content {id}{query}: {e}"))?
            .status();
        if status != reqwest::StatusCode::NOT_FOUND {
            return Err(format!("GET content {id}{query} still answers {status}"));
        }
    }
    Ok(())
}

/// **A page is read back by id as Confluence holds it the moment it exists,
/// and as gone once it is deleted**: in the trash, and purged from it.
///
/// The battery's clause 13 holds every kind the sync emits to the refresh,
/// but never asks it of a deleted page, which a full sync does not emit. This
/// is that half, against the real server: what
/// Data Center answers `GET /rest/api/content/{id}` for a page in the trash,
/// and for one purged.
///
/// Created and read straight away, with no wait for the search index: the
/// refresh reads by id, which is what lets it follow a write before CQL has
/// caught up.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just atlassian-live`"]
async fn a_new_page_reads_back_at_once_and_a_deleted_one_reads_as_gone() {
    use knobas_source::RefreshAnswer;
    let seeded = seeded();
    let source = seeded.source(seeded.scoped());
    let mut created = Created {
        url: seeded.url.clone(),
        user: seeded.user.clone(),
        password: seeded.password.clone(),
        id: None,
    };
    let title = format!("Refresh probe{LITTER_SUFFIX}");
    let body = "<p>read back by id</p>";
    let (status, page) = seeded
        .request(
            reqwest::Method::POST,
            "rest/api/content",
            Some(serde_json::json!({
                "type": "page",
                "title": title,
                "space": { "key": seeded.seed.space },
                "ancestors": [{ "id": seeded.seed.home_page_id }],
                "body": { "storage": { "value": body, "representation": "storage" } },
            })),
        )
        .await;
    assert_eq!(status, 200, "creating the probe page: {page}");
    let id = page["id"].as_str().expect("the new page's id").to_owned();
    created.id = Some(id.clone());
    let entity = format!("confluence:{id}");

    let item = match source.refresh(&entity).await.expect("the read") {
        RefreshAnswer::Item(item) => item,
        other => panic!("a page created a moment ago reads back, not {other:?}"),
    };
    assert_eq!(item.entity.to_string(), entity);
    assert_eq!(item.kind, "page");
    assert_eq!(item.title, title);
    assert_eq!(item.payload["body"]["storage"]["value"], body);
    assert_eq!(item.payload["space"]["key"], seeded.seed.space.as_str());
    assert_eq!(
        item.payload["ancestors"]
            .as_array()
            .and_then(|a| a.last())
            .and_then(|a| a["id"].as_str()),
        Some(seeded.seed.home_page_id.as_str()),
        "under the page it was created under"
    );

    // The same page, out of this source's spaces: gone, as a full sync of a
    // source configured so would tombstone it.
    let elsewhere = seeded.source(serde_json::json!({ "spaces": ["NOSUCHSPACE"] }));
    assert!(
        matches!(
            elsewhere.refresh(&entity).await.expect("the read"),
            RefreshAnswer::Gone
        ),
        "a page outside the configured spaces is gone"
    );

    let (status, answer) = seeded
        .request(
            reqwest::Method::DELETE,
            &format!("rest/api/content/{id}"),
            None,
        )
        .await;
    assert!(
        status == 200 || status == 204,
        "deleting {id}: {status} {answer}"
    );
    let in_the_trash = source.refresh(&entity).await.expect("the read");
    assert!(
        matches!(in_the_trash, RefreshAnswer::Gone),
        "a page in the trash is gone, not {in_the_trash:?}"
    );

    purge(&client(), &seeded.url, &seeded.user, &seeded.password, &id)
        .await
        .expect("the probe page is purged");
    created.id = None;
    let purged = source.refresh(&entity).await.expect("the read");
    assert!(
        matches!(purged, RefreshAnswer::Gone),
        "a purged page is gone, not {purged:?}"
    );
}

// ---- who answers (#2705) ----

/// One JSON-RPC call as the seed's administrator. Confluence 9.2 has no REST
/// resource for the global *Use Confluence* permission, and still answers
/// `confluenceservice-v2` (measured on 9.2.21).
async fn rpc(
    http: &reqwest::Client,
    (url, user, password): (&str, &str, &str),
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let response = http
        .post(format!("{url}/rpc/json-rpc/confluenceservice-v2/{method}"))
        .basic_auth(user, Some(password))
        .json(&params)
        .send()
        .await
        .map_err(|e| format!("{method}: {e}"))?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    if status != 200 {
        return Err(format!("{method} -> {status}: {text}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("{method}: {e}: {text}"))
}

/// Anonymous access off again: `space`'s anonymous *View* revoked, the global
/// *Use Confluence* taken from anonymous, and both checked.
async fn close_to_anonymous(
    http: &reqwest::Client,
    login: (&str, &str, &str),
    space: &str,
) -> Result<(), String> {
    let (url, user, password) = login;
    let response = http
        .put(format!(
            "{url}/rest/api/space/{space}/permissions/anonymous/revoke"
        ))
        .basic_auth(user, Some(password))
        .json(&serde_json::json!([{ "targetType": "space", "operationKey": "read" }]))
        .send()
        .await
        .map_err(|e| format!("revoking anonymous View on {space}: {e}"))?;
    let status = response.status().as_u16();
    // 204 revoked; 400 when there was no such grant to revoke.
    if status != 204 && status != 400 {
        return Err(format!(
            "revoking anonymous View on {space} -> {status}: {}",
            response.text().await.unwrap_or_default()
        ));
    }
    rpc(
        http,
        login,
        "removeAnonymousUsePermission",
        serde_json::json!([]),
    )
    .await?;
    // Checked, not assumed.
    let sets = rpc(
        http,
        login,
        "getSpacePermissionSets",
        serde_json::json!([space]),
    )
    .await?;
    let anonymous: Vec<&serde_json::Value> = sets
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|set| set["spacePermissions"].as_array().into_iter().flatten())
        .filter(|grant| grant["userName"].is_null() && grant["groupName"].is_null())
        .collect();
    if !anonymous.is_empty() {
        return Err(format!("{space} still grants anonymous {anonymous:?}"));
    }
    let status = http
        .get(format!("{url}/rest/api/user/current"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("user/current: {e}"))?
        .status()
        .as_u16();
    if status != 401 {
        return Err(format!(
            "an anonymous user/current answers {status}, not 401: anonymous access is still on"
        ));
    }
    Ok(())
}

/// Anonymous access on: the global *Use Confluence* for anonymous, and
/// anonymous *View* on the seeded space; taken back by `Drop`.
struct OpenToAnonymous {
    url: String,
    user: String,
    password: String,
    space: String,
}

impl OpenToAnonymous {
    async fn new(seeded: &Seeded) -> OpenToAnonymous {
        let space = seeded.seed.space.clone();
        let login = (
            seeded.url.as_str(),
            seeded.user.as_str(),
            seeded.password.as_str(),
        );
        // A killed run's switch first.
        close_to_anonymous(&client(), login, &space)
            .await
            .unwrap_or_else(|e| panic!("switching a killed run's anonymous access off: {e}"));
        let guard = OpenToAnonymous {
            url: seeded.url.clone(),
            user: seeded.user.clone(),
            password: seeded.password.clone(),
            space: space.clone(),
        };
        let on = rpc(
            &client(),
            login,
            "addAnonymousUsePermission",
            serde_json::json!([]),
        )
        .await
        .unwrap_or_else(|e| panic!("anonymous Use Confluence: {e}"));
        assert_eq!(on, serde_json::json!(true), "anonymous Use Confluence");
        let (status, body) = seeded
            .request(
                reqwest::Method::PUT,
                &format!("rest/api/space/{space}/permissions/anonymous/grant"),
                Some(serde_json::json!([{ "targetType": "space", "operationKey": "read" }])),
            )
            .await;
        assert_eq!(status, 204, "anonymous View on {space}: {body}");
        guard
    }
}

impl Drop for OpenToAnonymous {
    fn drop(&mut self) {
        let (url, user, password, space) = (
            self.url.clone(),
            self.user.clone(),
            self.password.clone(),
            self.space.clone(),
        );
        Cleanup::new(
            "the live suite did not switch off the anonymous access it switched on, so the \
             server is no longer in the plain-seed state",
            format!(
                "anonymous users may still use Confluence and view {space}; the next run of \
                 this test switches it off"
            ),
        )
        .run(move || async move {
            close_to_anonymous(&client(), (&url, &user, &password), &space).await
        });
    }
}

/// `raw` percent-encoded for a query string.
fn url_encode(raw: &str) -> String {
    raw.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// One request with no credential, or with a bearer token Confluence cannot
/// resolve: the status and the body.
async fn unsigned(
    seeded: &Seeded,
    path_and_query: &str,
    token: Option<&str>,
) -> (u16, serde_json::Value) {
    let mut request = seeded
        .http
        .get(format!("{}/{path_and_query}", seeded.url))
        .header("Accept", "application/json");
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.expect("Confluence answered");
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    (
        status,
        serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text)),
    )
}

/// **A dead token on a Confluence open to anonymous is refused before
/// anything is read** (#2705). With anonymous access on, `user/current`
/// answers a dead bearer token `200` with the anonymous user, and the content
/// search answers it with what anonymous may view. A run under that token
/// would walk anonymous's corpus whole and the engine would sweep every page
/// anonymous cannot see; a refresh would read such a page as gone. The run
/// from nothing and from a cursor, the refresh and the connection test are
/// each refused as unauthorized, and the sink is handed nothing.
///
/// Measured, and printed, on the way: what `user/current` and the search
/// answer the dead token.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just confluence-live`"]
async fn a_dead_token_on_a_confluence_open_to_anonymous_is_refused_before_anything_is_read() {
    let seeded = seeded();
    seeded.clear_leftovers().await;
    let (items, cursor) = full(&*seeded.source(seeded.scoped())).await;
    let page = items
        .first()
        .unwrap_or_else(|| panic!("a seeded page"))
        .entity
        .to_string();

    let open = OpenToAnonymous::new(&seeded).await;
    let token = bad_token();
    let (whoami, me) = unsigned(&seeded, "rest/api/user/current", Some(&token)).await;
    let cql = format!(
        "rest/api/content/search?cql={}&limit=1",
        url_encode(&format!(
            "space = \"{}\" and type = page",
            seeded.seed.space
        ))
    );
    // The index may take a moment to answer the new grant.
    let deadline = tokio::time::Instant::now() + INDEX_BUDGET;
    let (search, found) = loop {
        let (status, body) = unsigned(&seeded, &cql, Some(&token)).await;
        if body["size"].as_u64().unwrap_or(0) > 0 || tokio::time::Instant::now() >= deadline {
            break (status, body);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    println!(
        "MEASURED a dead token on a Confluence open to anonymous: user/current {whoami} {me}; \
         search {search} size {}",
        found["size"]
    );
    assert_eq!(whoami, 200, "the premise: anonymous is answered, {me}");
    assert!(
        me.get("username").is_none(),
        "the premise: the anonymous user names no username, {me}"
    );
    assert!(
        found["size"].as_u64().unwrap_or(0) > 0,
        "the premise: a dead token reads {} once anonymous may view it -- {search} {found}",
        seeded.seed.space
    );

    let dead = seeded.refused_source(seeded.scoped());
    for previous in [None, Some(cursor.clone())] {
        let mut sink = Walking::default();
        let got = dead.sync(previous.clone(), &mut sink).await;
        assert!(
            matches!(got, Err(SourceError::Unauthorized { .. })),
            "a run from {previous:?}: {got:?}"
        );
        assert!(sink.items.is_empty(), "{:?}", ids(&sink.items));
        assert!(sink.whole.is_empty(), "{:?}", sink.whole);
    }
    let refreshed = dead.refresh(&page).await;
    assert!(
        matches!(refreshed, Err(SourceError::Unauthorized { .. })),
        "{page}: {refreshed:?}"
    );
    let tested = dead.test_connection().await;
    assert!(
        matches!(tested, Err(SourceError::Unauthorized { .. })),
        "{tested:?}"
    );
    drop(open); // anonymous access, checked off
    println!(
        "SEEDED dead token on a Confluence open to anonymous: sync, incremental sync, refresh \
         of {page} and test connection refused as unauthorized, nothing delivered"
    );
}

/// **A token that is another account's is refused** (#2705). The minted
/// viewer's personal access token, pasted into a source configured for the
/// seed's administrator, signs in fine -- as the viewer, who reads another
/// corpus -- and is refused as unauthorized before anything is read. The
/// control: the same token under the viewer's own name syncs the viewer's
/// space.
#[tokio::test]
#[ignore = "needs testenv's seeded Confluence: `just confluence-live`"]
async fn a_token_that_signs_in_as_another_account_is_refused() {
    let seeded = seeded();
    let (mut minted, _) = Minted::new(&seeded).await;
    let token = minted.token(&seeded).await;
    let under = |username: &str| match knobas_source_confluence::build(SourceInstance {
        id: "confluence".to_owned(),
        kind: knobas_source_confluence::ADAPTER_KIND.to_owned(),
        display_name: "Tidewater Confluence (minted token)".to_owned(),
        base_url: seeded.url.clone(),
        auth: Some(AuthMethod::Pat),
        secret: Some(token.clone()),
        account: None,
        config: serde_json::json!({ "username": username, "spaces": [VIEWER_SPACE] }),
    }) {
        Ok(s) => s,
        Err(e) => panic!("the adapter must build: {e:?}"),
    };

    let mut sink = Walking::default();
    let got = under(&seeded.user).sync(None, &mut sink).await;
    assert!(
        matches!(got, Err(SourceError::Unauthorized { .. })),
        "{VIEWER}'s token under {}: {got:?}",
        seeded.user
    );
    assert!(sink.items.is_empty() && sink.whole.is_empty());
    // Test connection says which account it is and which is configured.
    match under(&seeded.user).test_connection().await {
        Err(SourceError::Protocol { message, .. }) => assert!(
            message.contains(&format!("signs in as {VIEWER}"))
                && message.contains(&format!("configured username {}", seeded.user)),
            "{message}"
        ),
        other => panic!("{VIEWER}'s token under {}: {other:?}", seeded.user),
    }

    // The space is new: its home page reaches the search index a moment on.
    let deadline = tokio::time::Instant::now() + INDEX_BUDGET;
    let items = loop {
        let (items, _) = full(&*under(VIEWER)).await;
        if !items.is_empty() {
            break items;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{VIEWER}'s token under its own name reads {VIEWER_SPACE}"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    drop(minted); // the token, the space and the viewer, checked gone
    println!(
        "SEEDED another account's token: refused under {}, {} items under {VIEWER}",
        seeded.user,
        items.len()
    );
}
