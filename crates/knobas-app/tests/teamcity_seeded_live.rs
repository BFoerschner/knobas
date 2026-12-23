//! **The standup digest over the seeded, self-hosted TeamCity** (issue #389).
//!
//! M3.3's exit criterion is *"the digest is drawn from a day of real activity
//! across the seeded Gitea, TeamCity, Jira and Confluence"*. Three of those
//! four now have a live witness: Jira and Confluence in
//! `tests/atlassian_live.rs`, Gitea at the end of `tests/start_work_live.rs`.
//! This file is TeamCity's, and it exists as a file of its own for a reason
//! the brief names: `knobas-source-teamcity/tests/live_teamcity_seeded.rs`
//! certifies the adapter against the same server, thoroughly, but it is in the
//! **adapter's** crate and cannot reach `knobas_app::commands::entity`. The
//! digest is an app-crate read, so the assertion has to be made from here.
//!
//! **`_seeded_` is in the name because `just teamcity-live` does not run this
//! file.** Only `just teamcity-live-seeded` does, against the TeamCity
//! `./seed --teamcity` filled; the public JetBrains instance the sibling
//! recipe reads has no build of ours on it and could not satisfy a word of
//! this. Same distinction, same spelling, as the adapter crate's
//! `live_teamcity.rs` / `live_teamcity_seeded.rs` pair.
//!
//! **What "across" does and does not mean here.** Four sources now have a
//! live digest witness, but they are four suites over four
//! `scratch_database`s, each reading the day *its own* server acted on --
//! there is no single digest read that spans all four, and there cannot be one
//! while the Atlassian pair lives behind a three-hour timebomb licence and its
//! own recipe (`testenv/README.md`, "Jira and Confluence, end to end"). The
//! criterion is met route by route. Whether that is what the exit sentence
//! asks for is Björn's call at the gate, not this file's.
//!
//! # What it asserts, and what it does not
//!
//! One thing: a build the seed really ran, on the day the server really ran it
//! on, is a line on the digest, attributed to the account knobas is configured
//! as. Everything about the *adapter* -- the locators, the branch dimension,
//! the cursor, the payload fields -- belongs to `live_teamcity_seeded.rs` and
//! is not restated here.
//!
//! The build is **not** one this suite triggers. Issue #320's finding stands:
//! the seeded server will not run a build queued from a fresh cold start
//! without an agent picking it up, and `live_teamcity_seeded.rs` is the suite
//! that owns queueing and its cleanup. So the subject is a build that is
//! already there and that the mirror attributes to the reader -- which is what
//! the seed leaves, because *"a build queued through this token is triggered by
//! `knobas`, not by the fixture's `mara` or by a VCS trigger"*
//! (`testenv/seed-teamcity-builds.sh`).
//!
//! **Read-only.** Nothing is created at TeamCity, nothing is deleted, and
//! there is no litter guard because there is no litter. It may therefore run
//! after `live_teamcity_seeded.rs` in the same recipe without disturbing that
//! suite's exact-set assertions or its leftover clearing.
//!
//! # The `under:` witness (issue #644)
//!
//! The second test is the SQL `under:` path on this server's records: each
//! fixture configuration, by its id and its name, through the app's own
//! search, and its builds' stored parents, which that search no longer shows.
//! Read-only too, and for the same reason it lives here and not in the
//! adapter's crate: the search is an app-crate read.
//!
//! # A build leads to its code (issue #683)
//!
//! `a_builds_change_and_its_revision_open_the_mirrored_gitea_commit` is the one
//! test here that needs **both** products: it configures the seeded Gitea
//! beside TeamCity in the same app, syncs both, and opens the build view the
//! detail panel opens. The change witness's second build lists a change, and
//! fixture build 1187 lists none; each row named by repository and sha must
//! carry the mirrored commit's id. `just teamcity-live-seeded` already starts
//! and seeds Gitea (the VCS roots clone it) and exports `KNOBAS_GITEA_URL` and
//! `KNOBAS_GITEA_TOKEN`, so it needs no recipe of its own. Read-only like the
//! rest.
//!
//! # Running it
//!
//! `#[ignore]`d, so `just check` runs none of it. The recipe is
//! `just teamcity-live-seeded`, which runs the adapter suite and then this one:
//!
//! ```text
//! cd testenv
//! docker compose --env-file images.env --profile real-teamcity up -d teamcity teamcity-agent
//! ./seed && ./seed --teamcity        # Gitea first: the VCS roots point at it
//! cd .. && just teamcity-live-seeded
//! ```
//!
//! **One environment, one owner at a time** -- `testenv/README.md`.

mod live_digest;
mod live_refresh;
mod live_under;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use knobas_app::sources::{Registry, SourcesState};
use knobas_live_cleanup::Cleanup;
use knobas_secrets::{MemoryStore, Secret, SecretStore};
use knobas_source::AuthMethod;
use knobas_sync::scheduler::{RefreshEnd, Scheduler, SchedulerDeps, SyncEvents};
use live_digest::{Connections, Quiet, day_window, on_digest, sync};
use live_refresh::{Snapshots, remote_id};
use serde_json::json;

/// The configured source id, which is also the entity namespace.
const TEAMCITY: &str = "teamcity";

/// The fixture build this suite reads, by the number the fixture gives it.
///
/// `1187` -- `Payout_IntegrationTests`, the failed build on
/// `feature/PAY-231-sepa-retry`. Named rather than "whatever the newest build
/// is": a suite that took the first row it found would stay green against a
/// mirror holding one row of somebody else's, which is exactly the reading
/// `live_teamcity_seeded.rs` refuses for the adapter and this file refuses for
/// the digest. Its **real** id is the server's to assign and is looked up in
/// `testenv/seed-state.json`.
const FIXTURE_BUILD: i64 = 1187;

/// How long any one direct request to TeamCity may take.
///
/// `reqwest` carries no default timeout; the same ten seconds
/// `start_work_live.rs` bounds its own direct calls with, for the same reason.
const REQUEST_BUDGET: std::time::Duration = std::time::Duration::from_secs(10);

struct Env {
    url: String,
    token: String,
}

/// Panics with the commands to run rather than skipping: an unset variable
/// that skipped would be counted a pass by libtest, which is issue #351 and
/// the reason `just teamcity-live-seeded` gates on the variables at all.
fn env() -> Env {
    let need = |key: &str| {
        std::env::var(key)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                panic!(
                    "{key} is not set -- start testenv's TeamCity and seed it first \
                     (`docker compose --env-file images.env --profile real-teamcity up -d teamcity teamcity-agent`, \
                     `./seed`, `./seed --teamcity`), then run `just teamcity-live-seeded`"
                )
            })
    };
    Env {
        url: need("KNOBAS_TEAMCITY_URL").trim_end_matches('/').to_owned(),
        token: need("KNOBAS_TEAMCITY_TOKEN"),
    }
}

impl Env {
    /// Every finished build of `config`, as the entity ids the mirror should
    /// give them, asked of the server's own listing with the locator of the
    /// sync's finished walk (`knobas-source-teamcity`'s `sync.rs`).
    async fn finished_builds(&self, config: &str) -> BTreeSet<String> {
        self.get(&format!(
            "app/rest/builds?locator=buildType:(id:{config}),state:finished,canceled:any,\
             failedToStart:any,branch:default:any,count:10000&fields=build(id)"
        ))
        .await["build"]
            .as_array()
            .unwrap_or_else(|| panic!("{config}: the server lists builds"))
            .iter()
            .map(|b| format!("{TEAMCITY}:build:{}", b["id"].as_i64().expect("a build id")))
            .collect()
    }

    async fn get(&self, path_and_query: &str) -> serde_json::Value {
        let response = reqwest::Client::builder()
            .timeout(REQUEST_BUDGET)
            .build()
            .expect("a bounded client")
            .get(format!("{}/{path_and_query}", self.url))
            .header("Accept", "application/json")
            .bearer_auth(&self.token)
            .send()
            .await
            .unwrap_or_else(|e| panic!("GET {path_and_query}: {e}"));
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        assert!(
            status.is_success(),
            "GET {path_and_query} answered {status}: {body}"
        );
        serde_json::from_str(&body)
            .unwrap_or_else(|e| panic!("GET {path_and_query}: {e} in {body}"))
    }

    /// The TeamCity account this token belongs to, as the server names it.
    ///
    /// `GET /app/rest/users/current`, which is the call the adapter's own
    /// `test_connection` makes to fill `TeamCityConfig::username` in at add
    /// time -- *"the TeamCity account this credential belongs to ... what
    /// `@me`-style filters match `sync.item.author` against"*. Asked of the
    /// **server** rather than read out of the mirror row this test is about,
    /// which would take the identity under test from the field under test.
    async fn account(&self) -> String {
        let me = self
            .get("app/rest/users/current?fields=username,name")
            .await;
        me["username"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| panic!("/app/rest/users/current named no username: {me}"))
            .to_owned()
    }
}

/// The real build id the seed recorded for [`FIXTURE_BUILD`].
///
/// A real server assigns ids and the seed cannot dictate them, so
/// `seed-state.json` is the bridge -- the same file and the same reading
/// `live_teamcity_seeded.rs` uses, and `KNOBAS_TEAMCITY_SEED_STATE` overrides
/// its location there and here alike.
fn seeded_build_id() -> i64 {
    seeded_builds()
        .into_iter()
        .find(|b| b.number == FIXTURE_BUILD)
        .map(|b| b.real_id)
        .unwrap_or_else(|| panic!("the seed recorded no real id for fixture build {FIXTURE_BUILD}"))
}

/// One build the seed ran, as `seed-state.json` records it.
struct SeededBuild {
    /// The fixture's `num`.
    number: i64,
    /// The configuration it ran in, the fixture's `cfg`.
    config: String,
    /// The id the server assigned.
    real_id: i64,
}

/// The projects the seed made, by id: the project of every configuration it
/// recorded (a configuration id is `<project>_<name>`) and the chain's. The
/// adapter suite's `Seeded::owned_projects`, without `_Root`.
fn seeded_projects() -> Vec<String> {
    let whole = live_under::seed_state("KNOBAS_TEAMCITY_SEED_STATE");
    let tc = &whole["teamcity"];
    let configs = tc["builds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["build_type"].as_str())
        .chain(tc["settings"]["build_type"].as_str())
        .chain(tc["changes"]["build_type"].as_str());
    let mut projects: BTreeSet<String> = configs
        .filter_map(|id| id.split('_').next())
        .map(str::to_owned)
        .collect();
    projects.extend(tc["chain"]["project"].as_str().map(str::to_owned));
    assert!(
        !projects.is_empty(),
        "seed-state.json: no `teamcity.builds` -- run `./seed --teamcity`"
    );
    projects.into_iter().collect()
}

/// Every build the seed recorded.
fn seeded_builds() -> Vec<SeededBuild> {
    let whole = live_under::seed_state("KNOBAS_TEAMCITY_SEED_STATE");
    whole["teamcity"]["builds"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("seed-state.json: no `teamcity.builds` -- run `./seed --teamcity`")
        })
        .iter()
        .map(|b| SeededBuild {
            number: b["fixture_number"].as_i64().expect("a fixture number"),
            config: b["build_type"].as_str().expect("a build type").to_owned(),
            real_id: b["real_id"].as_i64().expect("a real id"),
        })
        .collect()
}

// -- the app, wired the way the app wires it --------------------------------

/// A `SourcesState` over a database of this test's own, with the TeamCity
/// source configured and its token in the (in-memory) keychain.
///
/// `account` goes into `username`, which is what
/// `knobas_search::Vocabulary::load` collects into the identity behind `@me` --
/// and that identity is what the digest's mirror half matches
/// `sync.live_item.author` against. Without it the app knows of nobody and the
/// digest is empty for everyone.
async fn app(env: &Env, account: &str) -> SourcesState {
    app_with(env, account, None, None).await
}

/// The Gitea source a cross-product test adds beside TeamCity (#683): the
/// seeded Gitea, as `./seed --env` names it, over the two repositories the
/// seeded VCS roots build.
struct GiteaEnv {
    url: String,
    token: String,
}

/// The configured Gitea source's id and entity namespace.
const GITEA: &str = "gitea";

fn gitea_env() -> GiteaEnv {
    let need = |key: &str| {
        std::env::var(key)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                panic!("{key} is not set -- `just teamcity-live-seeded` seeds Gitea and exports it")
            })
    };
    GiteaEnv {
        url: need("KNOBAS_GITEA_URL").trim_end_matches('/').to_owned(),
        token: need("KNOBAS_GITEA_TOKEN"),
    }
}

/// The app over the seeded TeamCity, with Gitea beside it when given, and,
/// given `events`, the app's own scheduler
/// (`knobas_app::sources::start_scheduler`) telling them: there a landed
/// write is followed as in the app, by its refresh and then a run (#2099,
/// ADR-0031).
async fn app_with(
    env: &Env,
    account: &str,
    gitea: Option<&GiteaEnv>,
    events: Option<&dyn Fn(sqlx::PgPool) -> Arc<dyn SyncEvents>>,
) -> SourcesState {
    let connector = knobas_db::test_util::scratch_database(if events.is_some() {
        "teamcity_live_refresh"
    } else {
        "teamcity_live_digest"
    })
    .await;
    let pool = connector
        .pool(4)
        .await
        .expect("a pool onto the scratch database");
    // Bring-up's order (#627): the declarations before the first sync.
    live_under::declare(&pool).await;

    let secrets = Arc::new(MemoryStore::new());
    secrets
        .put(
            &knobas_secrets::KeychainAccount::source(TEAMCITY),
            &Secret::just(AuthMethod::Pat, env.token.clone()),
        )
        .expect("the TeamCity token is stored");

    knobas_sync::config::insert(
        &pool,
        &knobas_sync::config::InsertConfig {
            id: TEAMCITY.to_owned(),
            adapter_kind: "teamcity".to_owned(),
            display_name: "Tidewater CI (seeded)".to_owned(),
            base_url: env.url.clone(),
            auth_kind: knobas_sync::config::AuthKind::Method(AuthMethod::Pat),
            // The seed's projects: the server may hold other estates beside
            // it (`just seed-scale teamcity`'s `Scale` tree), which the
            // `under:` test's exact sets would otherwise count.
            config: json!({ "username": account, "project_ids": seeded_projects() }),
            sync_interval_secs: 86_400,
            enabled: true,
            sync_by_hand: false,
        },
    )
    .await
    .expect("the source row is written");

    if let Some(gitea) = gitea {
        secrets
            .put(
                &knobas_secrets::KeychainAccount::source(GITEA),
                &Secret::just(AuthMethod::Pat, gitea.token.clone()),
            )
            .expect("the Gitea token is stored");
        knobas_sync::config::insert(
            &pool,
            &knobas_sync::config::InsertConfig {
                id: GITEA.to_owned(),
                adapter_kind: "gitea".to_owned(),
                display_name: "Tidewater Git (seeded)".to_owned(),
                base_url: gitea.url.clone(),
                auth_kind: knobas_sync::config::AuthKind::Method(AuthMethod::Pat),
                // The address the seeded VCS roots clone from, inside the
                // compose network: what lets a change named by it open the
                // commit this source mirrors under its own URL (#683).
                config: json!({
                    "repos": ["tidewater/payout-service", "tidewater/ledger-api"],
                    "clone_urls": ["http://gitea:3000"]
                }),
                sync_interval_secs: 86_400,
                enabled: true,
                sync_by_hand: false,
            },
        )
        .await
        .expect("the Gitea source row is written");
    }

    let deps = |events: Arc<dyn SyncEvents>| SchedulerDeps {
        pool: pool.clone(),
        connections: Arc::new(Connections(connector.clone())),
        registry: Arc::new(Registry::for_process()),
        secrets: secrets.clone(),
        events,
        timing: knobas_sync::scheduler::SchedulerTiming::default(),
        quit: knobas_sync::scheduler::Quit::default(),
    };
    let scheduler = match events {
        None => Scheduler::start(deps(Arc::new(Quiet))).await,
        Some(events) => {
            knobas_app::sources::start_scheduler(
                deps(events(pool.clone())),
                knobas_sync::background::Background::new(),
            )
            .await
        }
    }
    .expect("a scheduler over the scratch database");

    SourcesState {
        live: Default::default(),
        pool,
        scheduler,
        secrets,
        registry: Arc::new(Registry::for_process()),
    }
}

/// **A seeded build the mirror attributes to the reader is on the digest for
/// the day it ran** (issue #389, M3.3's exit criterion).
///
/// The mirror row is asserted first, and separately, because the digest
/// reaches a line by two filters at once -- whose the item is, and whether the
/// day is in the window. An empty list on its own could not tell "TeamCity
/// named nobody" from "the day is wrong", and the first of those is the
/// finding this ticket exists to make either way: `map.rs` fills `author` from
/// `triggered.user.username` and *"`None` is a build no person started -- a
/// VCS, schedule or dependency trigger -- which is effectively all of them on
/// a real server"*. It is not all of them **here**, because the seed queued
/// these through its own token.
///
/// The digest is read for the day the *mirror* dates the build on rather than
/// for today: the seed ran when it ran, and a fixture that assumed "today"
/// would be witnessing the calendar.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testenv's seeded TeamCity: `just teamcity-live-seeded`"]
async fn a_seeded_build_the_mirror_attributes_to_the_reader_is_on_that_days_digest() {
    let env = env();
    let account = env.account().await;
    let state = app(&env, &account).await;
    sync(&state, TEAMCITY).await;

    let build = format!("{TEAMCITY}:build:{}", seeded_build_id());
    let (attributed_to, at): (Option<String>, chrono::DateTime<chrono::Utc>) = sqlx::query_as(
        "select author, coalesce(item_updated_at, synced_at)
           from sync.live_item where entity_id = $1",
    )
    .bind(&build)
    .fetch_one(&state.pool)
    .await
    .unwrap_or_else(|e| {
        panic!("fixture build {FIXTURE_BUILD} ({build}) is not in the mirror after a sync: {e}")
    });
    assert_eq!(
        attributed_to.as_deref(),
        Some(account.as_str()),
        "the mirror attributes {build} to {attributed_to:?} and the source is configured as \
         {account:?}, so the digest's mirror half -- `where i.author = any($1)`, matched \
         case-sensitively against the configured usernames -- cannot reach it. TeamCity names \
         a person only in `triggered.user.username`, which is what the adapter maps"
    );

    let day = at.date_naive();
    let digest = knobas_app::commands::entity::standup_digest_inner(
        &state.pool,
        state.registry.as_ref(),
        // A clock **outside** the day being asked about, so no running timer of
        // this scratch database's own can join the list -- the precaution
        // `tests/atlassian_live.rs` states in as many words. The window is
        // half-open, so its own `to` is already outside it. There is no timer
        // here and nothing in this file starts one; the argument costs one
        // expression and the alternative is a list whose length depends on
        // something the fixture never wrote.
        day_window(day).to,
        day_window(day),
        &[],
    )
    .await
    .expect("the digest reads");
    on_digest(
        &digest.today,
        &format!("fixture build {FIXTURE_BUILD}"),
        day,
        &build,
        TEAMCITY,
        "build",
        "attributed",
    );
    for line in &digest.today {
        assert!(
            !line.reason.trim().is_empty(),
            "a line whose provenance cannot be shown is not shippable: {line:?}"
        );
    }
    println!(
        "SEEDED digest for {day}: {} lines under today, including {build}",
        digest.today.len()
    );

    state.scheduler.shutdown().await;
}

/// **`under:` a configuration, by its id and by its name, answers with its
/// pipeline through the search the app runs, and each of its builds names it as
/// parent** (#644, spec #2419 story 16).
///
/// The configurations are the fixture's: `work.json`'s build `cfg`s, each named
/// by `seed-teamcity-builds.sh`'s rule -- the id is the `cfg` byte for byte, the
/// name is what follows its first `_`, with `_` as a space. A name with a space
/// is typed quoted, as the query box writes it (#601).
///
/// The launcher answers a configuration as kind `pipeline` and leaves a run out
/// (#2422), so the search's answer is the pipeline alone, and a run in it fails
/// this test. The builds are then held where the launcher cannot show them: the
/// parents the `sync.item_parent` trigger stored off the server's real records.
///
/// Which builds sit in a configuration is read off `buildTypeId`, the field the
/// server sends at the build's root -- not the `buildType` object the
/// descriptor declares the parent at -- so a declaration that missed would
/// leave this set full and the stored parents empty. That field is the mirror's
/// copy, so a build the sync dropped would leave both short: every build the
/// server's own listing says had finished before the sync
/// ([`Env::finished_builds`]) has to be in the set, and each fixture build the
/// seed recorded in `seed-state.json` too, so an empty mirror cannot pass.
/// Read-only, like the digest test above.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testenv's seeded TeamCity: `just teamcity-live-seeded`"]
async fn under_each_seeded_configuration_answers_its_pipeline_and_its_builds_name_it_as_parent() {
    let env = env();
    let account = env.account().await;
    let state = app(&env, &account).await;

    let fixture = live_under::fixture();
    let mut configurations: Vec<String> = live_under::rows(&fixture, "builds")
        .iter()
        .map(|b| b["cfg"].as_str().expect("a build's cfg").to_owned())
        .collect();
    configurations.sort();
    configurations.dedup();
    assert_eq!(
        configurations.len(),
        3,
        "the fixture's three configurations"
    );

    // Before the sync, so a build finishing during it cannot be in the listing
    // and not yet in the mirror.
    let mut listed = BTreeMap::new();
    for id in &configurations {
        listed.insert(id.clone(), env.finished_builds(id).await);
    }
    sync(&state, TEAMCITY).await;

    let builds: Vec<(String, String)> = sqlx::query_as(
        "select entity_id, payload->>'buildTypeId'
           from sync.live_item where source_id = $1 and kind = 'build'",
    )
    .bind(TEAMCITY)
    .fetch_all(&state.pool)
    .await
    .expect("the mirror is readable");
    let seeded = seeded_builds();

    for id in &configurations {
        let name = id
            .split_once('_')
            .map(|(_, rest)| rest.replace('_', " "))
            .unwrap_or_else(|| panic!("{id} has a project prefix"));
        let of_config: BTreeSet<String> = builds
            .iter()
            .filter(|(_, config)| config == id)
            .map(|(entity, _)| entity.clone())
            .collect();
        for seeded in seeded.iter().filter(|b| &b.config == id) {
            let (number, build) = (
                seeded.number,
                format!("{TEAMCITY}:build:{}", seeded.real_id),
            );
            assert!(
                of_config.contains(&build),
                "fixture build {number} ({build}) of {id} is mirrored: {of_config:?}"
            );
            assert!(
                listed[id].contains(&build),
                "the server lists fixture build {number} ({build}) under {id}: {:?}",
                listed[id]
            );
        }
        let unmirrored: Vec<&String> = listed[id].difference(&of_config).collect();
        assert!(
            unmirrored.is_empty(),
            "every finished build the server lists under {id} is mirrored there: {unmirrored:?}"
        );
        let expected = BTreeMap::from([(
            "pipeline".to_owned(),
            BTreeSet::from([format!("{TEAMCITY}:buildType:{id}")]),
        )]);

        let names = [id.clone(), name];
        live_under::each_exactly(&state.pool, TEAMCITY, &names, &expected).await;
        for parent in &names {
            assert_eq!(
                live_under::children_named(&state.pool, TEAMCITY, "build", parent).await,
                of_config,
                "the builds that name {parent} as parent are the ones whose buildTypeId is {id}"
            );
        }
    }
    state.scheduler.shutdown().await;
}

/// Puts one seeded parameter back to its recorded value when dropped,
/// passing or panicking alike: the fixture is shared with
/// `live_teamcity_seeded.rs`, whose view test asserts the seed's values.
struct ParameterBack {
    url: String,
    token: String,
    config: String,
    name: &'static str,
    value: String,
}

impl Drop for ParameterBack {
    fn drop(&mut self) {
        let url = format!(
            "{}/app/rest/buildTypes/id:{}/parameters/{}/value",
            self.url, self.config, self.name
        );
        let (token, value) = (self.token.clone(), self.value.clone());
        Cleanup::new(
            format!(
                "{} of {} was not put back to {:?}; re-run `./seed --teamcity`",
                self.name, self.config, self.value
            ),
            "it may still hold the value the test wrote",
        )
        .run(move || async move {
            let status = reqwest::Client::builder()
                .timeout(REQUEST_BUDGET)
                .build()
                .expect("a bounded client")
                .put(&url)
                .bearer_auth(&token)
                .header("Accept", "text/plain")
                .header("Content-Type", "text/plain")
                .body(value)
                .send()
                .await
                .map_err(|e| e.to_string())?
                .status();
            if status.is_success() {
                Ok(())
            } else {
                Err(format!("PUT answered {status}"))
            }
        });
    }
}

/// **A seeded parameter changed through the write queue reads back changed in
/// the next view** (spec #660 story 19, issue #668).
///
/// Every step is the shipped path, as `kuma_write_live.rs` has it for a
/// pause: `write_queue::submit` is what the *Parameters* tab's Enter calls --
/// it decodes the op, finds the source, checks the instance declares
/// `set_parameter`, writes the queue row with its whole-record snapshot,
/// flushes it -- and the view is the app's own read, `crud::view`, which is
/// what `entity_view` answers the detail with. What this adds to the adapter
/// suite's three cases is the queue itself: the row settles `sent`.
///
/// The configuration is synced first, so the write's target is in the mirror
/// and its hold snapshot is of a real record, as in the app.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testenv's seeded TeamCity: `just teamcity-live-seeded`"]
async fn a_seeded_parameter_changed_through_the_write_queue_reads_back_in_the_next_view() {
    use knobas_app::sources::{crud, write_queue};
    use knobas_core::write_queue::WriteState;
    use knobas_source::view::Block;

    const NAME: &str = "env.SEPA_RETRIES";
    let env = env();
    let account = env.account().await;
    let config =
        live_under::seed_state("KNOBAS_TEAMCITY_SEED_STATE")["teamcity"]["settings"]["build_type"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("seed-state.json has no teamcity.settings -- re-run `./seed --teamcity`")
            })
            .to_owned();
    let entity = format!("{TEAMCITY}:buildType:{config}");

    // The restore point, read from the server before anything is written.
    let before = env
        .get(&format!(
            "app/rest/buildTypes/id:{config}/parameters/{NAME}?fields=name,value"
        ))
        .await["value"]
        .as_str()
        .expect("the seeded parameter has a value")
        .to_owned();
    let back = ParameterBack {
        url: env.url.clone(),
        token: env.token.clone(),
        config: config.clone(),
        name: NAME,
        value: before.clone(),
    };

    let state = app(&env, &account).await;
    sync(&state, TEAMCITY).await;
    let value_in_view = async || -> String {
        let view = crud::view(
            &state.pool,
            &state.secrets,
            &state.registry,
            &state.live,
            &entity,
            None,
        )
        .await
        .unwrap_or_else(|e| panic!("the view of {entity} reads: {e:?}"))
        .expect("TeamCity draws a build configuration");
        let section = view
            .sections
            .iter()
            .find(|s| s.id == "parameters")
            .unwrap_or_else(|| panic!("no parameters: {view:#?}"));
        let [Block::Settings { values, .. }] = section.blocks.as_slice() else {
            panic!("one settings block: {section:#?}");
        };
        values
            .iter()
            .find(|s| s.name == NAME)
            .unwrap_or_else(|| panic!("no {NAME}: {values:#?}"))
            .value
            .clone()
    };
    let base = value_in_view().await;
    assert_eq!(base, before);

    // Edited against the value the view drew, as the shell sends it.
    let after = "knobas-668 through the queue";
    let queued = write_queue::submit(
        &state,
        json!({ "SetParameter": { "entity": entity, "name": NAME, "value": after, "base": base } }),
    )
    .await
    .expect("the queue takes a parameter set for a source that declares it");
    assert_eq!(queued.op, "set_parameter");
    assert_eq!(queued.entity_id, entity);
    // Settled, not merely queued: `submit` flushes before it returns.
    let settled = knobas_core::write_queue::get(&state.pool, queued.id)
        .await
        .expect("the queue row is readable")
        .expect("the queue row exists");
    assert_eq!(
        settled.state,
        WriteState::Sent,
        "the write did not leave the queue: {:?}",
        settled.detail
    );
    assert_eq!(
        value_in_view().await,
        after,
        "the next view reads the new value"
    );
    println!(
        "SEEDED {entity}: {NAME} {before:?} -> {after:?} through the write queue (row {} sent)",
        queued.id
    );

    drop(back);
    assert_eq!(
        value_in_view().await,
        before,
        "the parameter is back at its recorded value"
    );
    println!("SEEDED {entity}: {NAME} restored to {before:?} and read back so");
}

/// The mirrored Gitea commit whose page is `<gitea>/tidewater/<repo>/commit/<sha>`,
/// read by the web URL as Gitea wrote it -- not through the resolver under test.
async fn mirrored_commit(state: &SourcesState, gitea: &GiteaEnv, repo: &str, sha: &str) -> String {
    let page = format!("{}/tidewater/{repo}/commit/{sha}", gitea.url);
    sqlx::query_scalar(
        "select entity_id from sync.live_item
          where source_id = $1 and kind = 'commit' and web_url = $2",
    )
    .bind(GITEA)
    .bind(&page)
    .fetch_optional(&state.pool)
    .await
    .expect("the mirror is readable")
    .unwrap_or_else(|| panic!("the Gitea sync mirrored no commit at {page}"))
}

/// The rows of one entity-list block of a section, by the block's title.
fn rows_of<'v>(
    view: &'v knobas_source::view::SourceView,
    section: &str,
    title: Option<&str>,
) -> &'v [knobas_source::view::ViewRow] {
    use knobas_source::view::Block;
    let found = view
        .sections
        .iter()
        .find(|s| s.id == section)
        .unwrap_or_else(|| panic!("no section {section}: {view:#?}"));
    found
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Entities { title: t, rows } if t.as_deref() == title => Some(rows.as_slice()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {title:?} rows in {section}: {found:#?}"))
}

/// **A build's change and its revision open the mirrored Gitea commit**
/// (#683, spec #660 story 23), with Gitea and TeamCity synced in one app.
///
/// The seed's change witness is a configuration built twice on a branch that
/// moved between, so its second build lists the head commit as a change; the
/// failed fixture build 1187 is its configuration's first and lists none, and
/// its *Revision* row is what still leads to its code. Both rows are drawn by
/// the app's own read, `crud::view`, which resolves the adapter's commit hint
/// against this mirror. The seeded VCS roots clone `http://gitea:3000`, the
/// compose network's name, while every mirrored commit's page carries Gitea's
/// ROOT_URL, `127.0.0.1:3000`; the Gitea source's `clone_urls` says the two
/// are one server, as a real deployment whose CI clones over an internal
/// hostname would.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testenv's seeded TeamCity and Gitea: `just teamcity-live-seeded`"]
async fn a_builds_change_and_its_revision_open_the_mirrored_gitea_commit() {
    use knobas_app::sources::crud;

    let env = env();
    let gitea = gitea_env();
    let account = env.account().await;
    let state = app_with(&env, &account, Some(&gitea), None).await;
    sync(&state, TEAMCITY).await;
    sync(&state, GITEA).await;

    let view_of = async |id: i64| {
        let entity = format!("{TEAMCITY}:build:{id}");
        crud::view(
            &state.pool,
            &state.secrets,
            &state.registry,
            &state.live,
            &entity,
            None,
        )
        .await
        .unwrap_or_else(|e| panic!("the view of {entity} reads: {e:?}"))
        .expect("TeamCity draws a build")
    };

    // The change witness: one change, and the revision it ran on, both the
    // head the seed recorded.
    let changes = &live_under::seed_state("KNOBAS_TEAMCITY_SEED_STATE")["teamcity"]["changes"];
    let (after, repo, sha) = (
        changes["after_id"].as_i64().unwrap_or_else(|| {
            panic!("seed-state.json has no teamcity.changes -- re-run `./seed --teamcity`")
        }),
        changes["repo"].as_str().expect("a repo").to_owned(),
        changes["sha"].as_str().expect("a sha").to_owned(),
    );
    let commit = mirrored_commit(&state, &gitea, &repo, &sha).await;
    let view = view_of(after).await;
    let listed = rows_of(&view, "changes", None);
    assert_eq!(
        listed
            .iter()
            .map(|r| r.entity_id.as_deref())
            .collect::<Vec<_>>(),
        [Some(commit.as_str())],
        "build {after}'s one change opens the mirrored commit: {listed:#?}"
    );
    let built = rows_of(&view, "overview", Some("Revision"));
    assert_eq!(
        built
            .iter()
            .map(|r| r.entity_id.as_deref())
            .collect::<Vec<_>>(),
        [Some(commit.as_str())],
        "build {after}'s revision opens the same commit: {built:#?}"
    );
    println!(
        "SEEDED CHANGE ROW (build {after}): {}",
        serde_json::to_string(&listed[0]).expect("json")
    );
    println!(
        "SEEDED REVISION ROW (build {after}): {}",
        serde_json::to_string(&built[0]).expect("json")
    );

    // 1187: no change -- a first build -- and still a way to its code.
    let failed = seeded_build_id();
    let record = env
        .get(&format!(
            "app/rest/builds/id:{failed}?fields=revisions(revision(version))"
        ))
        .await;
    let built_sha = record["revisions"]["revision"][0]["version"]
        .as_str()
        .unwrap_or_else(|| panic!("build {failed} names no revision: {record}"))
        .to_owned();
    let commit = mirrored_commit(&state, &gitea, "payout-service", &built_sha).await;
    let view = view_of(failed).await;
    assert!(
        rows_of(&view, "changes", None).is_empty(),
        "fixture build {FIXTURE_BUILD} is its configuration's first and lists no change"
    );
    let built = rows_of(&view, "overview", Some("Revision"));
    assert_eq!(
        built
            .iter()
            .map(|r| r.entity_id.as_deref())
            .collect::<Vec<_>>(),
        [Some(commit.as_str())],
        "fixture build {FIXTURE_BUILD}'s revision opens the mirrored commit: {built:#?}"
    );
    println!(
        "SEEDED REVISION ROW (build {failed}, no changes): {}",
        serde_json::to_string(&built[0]).expect("json")
    );
    let wire = serde_json::to_string(&view).expect("json");
    assert!(
        !wire.contains("\"commit\""),
        "the hint never reaches the shell: {wire}"
    );

    state.scheduler.shutdown().await;
}

// -- a landed write's build, refreshed before the run after it (#2099) -------

/// A bounded client for the guards' own requests.
fn bounded() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(REQUEST_BUDGET)
        .build()
        .expect("a bounded client")
}

/// Every enabled agent disabled while the guard lives, so the builds the
/// writes queue stay on the queue, and re-enabled from `Drop` passing or
/// panicking alike -- `live_teamcity_seeded.rs`'s `AgentsParked`, which this
/// crate cannot reach. Told each agent the moment it disabled it.
struct Parked {
    url: String,
    token: String,
    disabled: Vec<i64>,
}

impl Parked {
    async fn park(&mut self, env: &Env) {
        let body = env
            .get("app/rest/agents?locator=authorized:any&fields=agent(id,enabled)")
            .await;
        let agents = body["agent"].as_array().cloned().unwrap_or_default();
        assert!(!agents.is_empty(), "the server lists an agent: {body}");
        for agent in agents {
            if agent["enabled"] == json!(false) {
                continue;
            }
            let id = agent["id"]
                .as_i64()
                .unwrap_or_else(|| panic!("an agent's id is a number: {agent}"));
            self.disabled.push(id);
            set_agent(&self.url, &self.token, id, false)
                .await
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }
}

/// `PUT /app/rest/agents/id:{id}/enabled`, and the failure in words.
async fn set_agent(url: &str, token: &str, id: i64, enabled: bool) -> Result<(), String> {
    let status = bounded()
        .put(format!("{url}/app/rest/agents/id:{id}/enabled"))
        .header("Content-Type", "text/plain")
        .header("Accept", "text/plain")
        .bearer_auth(token)
        .body(enabled.to_string())
        .send()
        .await
        .map_err(|e| format!("set agent {id} enabled={enabled}: {e}"))?
        .status();
    if status.is_success() {
        Ok(())
    } else {
        Err(format!("set agent {id} enabled={enabled} -> {status}"))
    }
}

impl Drop for Parked {
    fn drop(&mut self) {
        if self.disabled.is_empty() {
            return;
        }
        let (url, token, ids) = (self.url.clone(), self.token.clone(), self.disabled.clone());
        Cleanup::new(
            "the live suite did not re-enable the agents it disabled, so no later build will \
             run (enable them under Agents in TeamCity, or re-seed)",
            format!("agents {ids:?} may still be disabled"),
        )
        .run(move || async move {
            for id in ids {
                set_agent(&url, &token, id, true).await?;
            }
            Ok(())
        });
    }
}

/// The builds the writes queued, canceled and deleted from `Drop` passing or
/// panicking alike, and checked gone. What a killed run leaves is the
/// adapter suite's leftover clearing's, which removes every build in the
/// seed's projects that the seed did not record.
struct QueuedBuilds {
    url: String,
    token: String,
    ids: Arc<std::sync::Mutex<Vec<i64>>>,
}

impl Drop for QueuedBuilds {
    fn drop(&mut self) {
        let ids = std::mem::take(&mut *self.ids.lock().unwrap());
        if ids.is_empty() {
            return;
        }
        let (url, token) = (self.url.clone(), self.token.clone());
        Cleanup::new(
            "the live suite did not remove the builds its writes queued, so the server is no \
             longer in the plain-seed state",
            format!(
                "builds {ids:?} may still be standing; the adapter suite's leftover clearing \
                 removes them"
            ),
        )
        .run(move || async move {
            let http = bounded();
            for id in ids {
                let at = format!("{url}/app/rest/builds/id:{id}");
                // Cancels a queued build as well as a running one, which then
                // finishes canceled and can be deleted.
                let canceled = http
                    .post(&at)
                    .header("Accept", "application/json")
                    .bearer_auth(&token)
                    .json(&json!({ "comment": "canceled by the knobas app's TeamCity live suite", "readdIntoQueue": false }))
                    .send()
                    .await
                    .map_err(|e| format!("cancel build {id}: {e}"))?;
                if !canceled.status().is_success() && canceled.status() != 404 {
                    return Err(format!("cancel build {id} -> {}", canceled.status()));
                }
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
                loop {
                    let state = http
                        .get(format!("{at}?fields=state"))
                        .header("Accept", "application/json")
                        .bearer_auth(&token)
                        .send()
                        .await
                        .map_err(|e| format!("GET build {id}: {e}"))?;
                    if state.status() == 404 {
                        break;
                    }
                    let body: serde_json::Value = state.json().await.unwrap_or_default();
                    if body["state"] == "finished" {
                        let deleted = http
                            .delete(&at)
                            .bearer_auth(&token)
                            .send()
                            .await
                            .map_err(|e| format!("DELETE build {id}: {e}"))?
                            .status();
                        if !deleted.is_success() && deleted != 404 {
                            return Err(format!("DELETE build {id} -> {deleted}"));
                        }
                    }
                    if std::time::Instant::now() > deadline {
                        return Err(format!("build {id} is still there after its delete: {body}"));
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
            }
            Ok(())
        });
    }
}

/// **A trigger and a re-run, each through the write queue, are in the mirror
/// as the build TeamCity queued, by the key the receipt names, before the
/// run after the write starts** (#2099, ADR-0031): the refresh reads the
/// queued build by id, so it needs no run to have listed it.
///
/// The agents are parked, so each build is still on the queue when the
/// refresh reads it and when the test compares it with the server's record;
/// both builds are canceled and deleted again, and the agents re-enabled.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testenv's seeded TeamCity: `just teamcity-live-seeded`"]
async fn a_landed_trigger_and_rerun_are_mirrored_as_their_queued_build_before_the_run_after_them() {
    use knobas_app::sources::write_queue;
    use knobas_core::write_queue::WriteState;

    let env = env();
    let account = env.account().await;
    let rerun_of = seeded_build_id();
    let rerun_config = seeded_builds()
        .into_iter()
        .find(|b| b.real_id == rerun_of)
        .expect("the fixture build")
        .config;
    let trigger_config = seeded_builds()
        .into_iter()
        .map(|b| b.config)
        .find(|c| *c != rerun_config)
        .expect("a second seeded configuration");

    let mut parked = Parked {
        url: env.url.clone(),
        token: env.token.clone(),
        disabled: Vec::new(),
    };
    let queued = QueuedBuilds {
        url: env.url.clone(),
        token: env.token.clone(),
        ids: Arc::default(),
    };

    let taken = Arc::new(std::sync::Mutex::new(Vec::new()));
    let heard = std::sync::Mutex::new(None);
    let state = app_with(
        &env,
        &account,
        None,
        Some(&|pool: sqlx::PgPool| -> Arc<dyn SyncEvents> {
            let snapshots = Snapshots {
                pool,
                taken: Arc::clone(&taken),
            };
            *heard.lock().unwrap() = Some(snapshots.clone());
            Arc::new(snapshots)
        }),
    )
    .await;
    let snapshots = heard.lock().unwrap().take().expect("the events were built");
    sync(&state, TEAMCITY).await;
    parked.park(&env).await;

    for (what, op, config) in [
        (
            "a trigger",
            json!({ "TriggerBuild": { "entity": format!("{TEAMCITY}:buildType:{trigger_config}") } }),
            &trigger_config,
        ),
        (
            "a re-run",
            json!({ "RerunBuild": { "entity": format!("{TEAMCITY}:build:{rerun_of}") } }),
            &rerun_config,
        ),
    ] {
        let sent = write_queue::submit(&state, op)
            .await
            .unwrap_or_else(|e| panic!("the queue takes {what}: {e:?}"));
        let row = knobas_core::write_queue::get(&state.pool, sent.id)
            .await
            .expect("the queue row is readable")
            .expect("the queue row exists");
        assert_eq!(row.state, WriteState::Sent, "{what}: {:?}", row.detail);
        let key = remote_id(&state.pool, sent.id).await;
        let id: i64 = key
            .strip_prefix("build:")
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("{what}'s receipt names a build: {key:?}"));
        queued.ids.lock().unwrap().push(id);

        let shot = snapshots.of(sent.id).await;
        assert_eq!(
            shot.ended.entity_id,
            format!("{TEAMCITY}:{key}"),
            "{what} is refreshed by the build its receipt names"
        );
        assert_eq!(shot.ended.ended, RefreshEnd::Refreshed, "{what}");
        assert_eq!(
            shot.runs_since_the_write, 0,
            "{what}: a run started before the refresh ended"
        );
        let payload = shot
            .payload
            .unwrap_or_else(|| panic!("{what}'s build is mirrored"));
        let theirs = env
            .get(&format!(
                "app/rest/builds/id:{id}?fields=id,state,buildTypeId,branchName,queuedDate"
            ))
            .await;
        println!("SEEDED {what}: mirrored {payload}; TeamCity holds {theirs}");
        assert_eq!(payload["id"], json!(id), "{what}");
        assert_eq!(payload["state"], "queued", "{what}: {payload}");
        assert_eq!(payload["state"], theirs["state"], "{what}");
        assert_eq!(payload["buildTypeId"], json!(config), "{what}");
        assert_eq!(payload["branchName"], theirs["branchName"], "{what}");
        assert_eq!(payload["queuedDate"], theirs["queuedDate"], "{what}");
    }

    state.scheduler.shutdown().await;
    drop(queued);
    drop(parked);
}

// -- after a branch moved, its builds are looked for (#2585) -----------------

/// The scratch branch a live case made at the seeded Gitea, deleted again
/// from `Drop`, passing or panicking alike.
struct ScratchBranch {
    url: String,
    token: String,
    repo: String,
    name: String,
}

impl Drop for ScratchBranch {
    fn drop(&mut self) {
        let (url, token, repo, name) = (
            self.url.clone(),
            self.token.clone(),
            self.repo.clone(),
            self.name.clone(),
        );
        Cleanup::new(
            "the live suite did not delete the branch it made at the seeded Gitea",
            format!("branch {name} of {repo} may still be standing"),
        )
        .run(move || async move {
            let status = bounded()
                .delete(format!("{url}/api/v1/repos/{repo}/branches/{name}"))
                .header("Authorization", format!("token {token}"))
                .send()
                .await
                .map_err(|e| format!("DELETE branch {name}: {e}"))?
                .status();
            if status.is_success() || status == 404 {
                Ok(())
            } else {
                Err(format!("DELETE branch {name} -> {status}"))
            }
        });
    }
}

/// **A branch made in knobas: the build CI queues for its repository shows
/// on the bounded schedule, without a TeamCity run** (#2585, ADR-0064 rule
/// 2), on the seeded Gitea and TeamCity and the wall clock. A branch is made
/// through the write queue; the repository's schedule begins with its builds
/// side; a build of one of its pipelines is queued at TeamCity as CI would;
/// within the schedule's 120 s the build is in the mirror and on the
/// repository's Builds tab, and no TeamCity run has started since the write.
/// The branch is deleted and the build canceled and deleted again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testenv's seeded TeamCity and Gitea: `just teamcity-live-seeded`"]
async fn a_new_branch_finds_the_build_ci_queued_for_its_repository_without_a_teamcity_run() {
    use knobas_app::sources::{look_again, write_queue};
    use knobas_core::write_queue::WriteState;

    let env = env();
    let gitea = gitea_env();
    let account = env.account().await;
    let state = app_with(
        &env,
        &account,
        Some(&gitea),
        Some(&|_pool: sqlx::PgPool| -> Arc<dyn SyncEvents> { Arc::new(Quiet) }),
    )
    .await;
    sync(&state, TEAMCITY).await;
    sync(&state, GITEA).await;

    let repo = format!("{GITEA}:tidewater/payout-service");
    let builds = knobas_app::commands::entity::repo_pipelines_inner(
        &state.pool,
        state.registry.as_ref(),
        &repo,
    )
    .await
    .expect("the repository's Builds tab reads");
    let pipeline = builds
        .pipelines
        .first()
        .unwrap_or_else(|| panic!("a seeded pipeline builds {repo}"))
        .entity_id
        .clone();
    let config = pipeline
        .rsplit_once(":buildType:")
        .map(|(_, id)| id.to_owned())
        .expect("a build configuration's id");

    let name = format!(
        "knobas-2585-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let _branch = ScratchBranch {
        url: gitea.url.clone(),
        token: gitea.token.clone(),
        repo: "tidewater/payout-service".to_owned(),
        name: name.clone(),
    };
    let sent = write_queue::submit(
        &state,
        json!({ "CreateBranch": { "entity": repo, "name": name, "from_ref": "main" } }),
    )
    .await
    .expect("the queue takes the branch");
    let row = knobas_core::write_queue::get(&state.pool, sent.id)
        .await
        .expect("the queue row is readable")
        .expect("the queue row exists");
    assert_eq!(row.state, WriteState::Sent, "{:?}", row.detail);
    let began = std::time::Instant::now();
    let looking = || {
        look_again::looking(&state.scheduler)
            .into_iter()
            .find(|each| each.scope == repo)
    };
    while looking().is_none_or(|each| !each.builds) {
        assert!(
            began.elapsed() < std::time::Duration::from_secs(60),
            "the repository's schedule never began with its builds side: {:?}",
            look_again::looking(&state.scheduler)
        );
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }

    // CI queues a build of the repository's pipeline, as a VCS trigger would.
    let queued = QueuedBuilds {
        url: env.url.clone(),
        token: env.token.clone(),
        ids: Arc::default(),
    };
    let answer: serde_json::Value = bounded()
        .post(format!("{}/app/rest/buildQueue", env.url))
        .header("Accept", "application/json")
        .bearer_auth(&env.token)
        .json(&json!({ "buildType": { "id": config } }))
        .send()
        .await
        .expect("the build is queued")
        .json()
        .await
        .expect("TeamCity answers the queued build");
    let id = answer["id"]
        .as_i64()
        .unwrap_or_else(|| panic!("a queued build's id: {answer}"));
    queued.ids.lock().unwrap().push(id);
    let build = format!("{TEAMCITY}:build:{id}");

    let in_the_tab = async || {
        knobas_app::commands::entity::repo_pipelines_inner(
            &state.pool,
            state.registry.as_ref(),
            &repo,
        )
        .await
        .is_ok_and(|answer| {
            answer
                .pipelines
                .iter()
                .any(|p| p.latest.iter().any(|run| run.entity_id == build))
        })
    };
    while !in_the_tab().await {
        assert!(
            began.elapsed() < std::time::Duration::from_secs(130),
            "build {id} never showed on {repo}'s Builds tab within the schedule; looking: {:?}",
            looking()
        );
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    let shown_at = began.elapsed();
    let teamcity_runs: i64 = sqlx::query_scalar(
        "select count(*) from knobas.sync_run r, knobas.write_queue w
          where w.id = $2 and r.source_id = $1 and r.started_at > w.settled_at",
    )
    .bind(TEAMCITY)
    .bind(sent.id)
    .fetch_one(&state.pool)
    .await
    .expect("the runs are counted");
    println!(
        "LOOKED AGAIN: build {id} of {config} on {repo}'s Builds tab {shown_at:?} after the branch landed; looking now: {:?}",
        looking()
    );
    assert_eq!(teamcity_runs, 0, "no TeamCity run started since the write");
    let showed = std::time::Instant::now();
    while looking().is_some_and(|each| each.builds) {
        assert!(
            showed.elapsed() < std::time::Duration::from_secs(5),
            "the builds side stops once the build showed: {:?}",
            looking()
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    state.scheduler.shutdown().await;
    drop(queued);
}

/// **TeamCity's builds are its runs on the Inbox, the signals and the
/// proposals** (#2706). Those reads find a source's runs by the kinds its
/// declaration frames a run, as the CI role does, where they read the kind
/// name `build` before; over the seeded server's real records:
///
/// * TeamCity's run kind is `build` and nothing else, in the declarations the
///   app binds and in the one it stores;
/// * the failed builds on the Inbox are exactly the reader's finished
///   `FAILURE` builds with no newer finished `SUCCESS` of the same
///   configuration, read here at TeamCity's own keys, and there is one;
/// * fixture build 1187, on `feature/PAY-231-sepa-retry`, proposes PAY-231
///   from its parameters; linked to that ticket it lights its failing-build
///   signal, on the card's read and in the ends `has:` walks from.
///
/// Writes only to the scratch database.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testenv's seeded TeamCity: `just teamcity-live-seeded`"]
async fn teamcity_s_builds_are_its_runs_on_the_inbox_the_signals_and_the_proposals() {
    let env = env();
    let account = env.account().await;
    let state = app(&env, &account).await;
    sync(&state, TEAMCITY).await;
    let pool = &state.pool;

    let declared = knobas_app::sources::paths::declared_paths(pool, state.registry.as_ref())
        .await
        .expect("the declarations");
    let bound: Vec<(String, String)> = sqlx::query_as(concat!(
        "select r.source_id, r.kind from ",
        knobas_core::run_kinds!("$1"),
        " r order by 1, 2"
    ))
    .bind(declared.as_param())
    .fetch_all(pool)
    .await
    .unwrap();
    let only_build = vec![(TEAMCITY.to_owned(), "build".to_owned())];
    assert_eq!(bound, only_build, "the bound declarations' runs");
    let stored: Vec<(String, String)> = sqlx::query_as(
        "select distinct sc.id, kp.p->>'kind'
           from knobas.source_config sc
           join sync.parent_declaration pd on pd.adapter_kind = sc.kind
          cross join lateral jsonb_array_elements(pd.payload_paths) as kp(p)
          where kp.p->>'frame' = 'run'
          order by 1, 2",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(stored, only_build, "the stored declaration's runs");

    let stream = knobas_app::commands::entity::inbox_items_inner(
        pool,
        state.registry.as_ref(),
        // Fixed and in the past (#2924): the failed-build rule reads no
        // clock, and nothing here is snoozed.
        "2026-12-01T12:00:00Z".parse().unwrap(),
        knobas_core::inbox::Shelf::Stream,
    )
    .await
    .expect("the inbox reads");
    let mut failed: Vec<String> = stream
        .iter()
        .filter(|e| e.item.category == knobas_core::inbox::Category::FailedBuild)
        .filter_map(|e| e.item.entity_id.clone())
        .collect();
    failed.sort();
    let expected: Vec<String> = sqlx::query_scalar(
        "select i.entity_id from sync.live_item i
          where i.source_id = $1 and i.kind = 'build' and i.author = $2
            and i.payload->>'state' = 'finished' and i.payload->>'status' = 'FAILURE'
            and not exists (
                  select from sync.live_item g
                   where g.source_id = i.source_id and g.kind = 'build'
                     and g.payload->>'state' = 'finished' and g.payload->>'status' = 'SUCCESS'
                     and g.payload->>'buildTypeId' = i.payload->>'buildTypeId'
                     and coalesce(g.item_updated_at, g.synced_at)
                         > coalesce(i.item_updated_at, i.synced_at))
          order by 1",
    )
    .bind(TEAMCITY)
    .bind(&account)
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(
        !expected.is_empty(),
        "the reader has an unresolved red build"
    );
    assert_eq!(failed, expected, "the Inbox's failed builds");

    let build = format!("{TEAMCITY}:build:{}", seeded_build_id());
    let ticket = "jira:PAY-231";
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 'PAY-231')")
        .bind(ticket)
        .execute(pool)
        .await
        .unwrap();
    let rule = knobas_core::suggest::rule("build_parameter_key").expect("the rule");
    knobas_core::suggest::detect_rule(pool, rule)
        .await
        .expect("the pass");
    // The build's own tray, not the room's: that one draws three proposals an item
    // (#774), and the seed has four builds that propose the ticket, made by one
    // statement, so the draw between them is by their random ids (#3267).
    let of_the_ticket = knobas_core::suggest::proposal_count(pool, &[], Some(&[ticket.to_owned()]))
        .await
        .expect("the count");
    println!("{ticket} has {of_the_ticket} proposals");
    let members = [build.clone()];
    let tray = knobas_core::suggest::proposals(pool, &[], Some(&members), 200)
        .await
        .expect("the tray");
    let proposal = tray
        .iter()
        .find(|e| e.link.from_id == build && e.link.to_id == ticket)
        .unwrap_or_else(|| {
            panic!(
                "fixture build {FIXTURE_BUILD} proposes {ticket}: {:?}",
                tray.iter()
                    .map(|e| (&e.link.from_id, &e.link.to_id))
                    .collect::<Vec<_>>()
            )
        });

    // Accepted, the build is confirm-linked to the ticket.
    knobas_core::suggest::accept(pool, proposal.link.id)
        .await
        .expect("the proposal is accepted");
    let signals: Vec<String> = sqlx::query_scalar(concat!(
        "select s.kind from ",
        knobas_core::ticket_signals!("$1", "$2", "(select $3::text as tid)", "null"),
        " s"
    ))
    .bind(declared.as_param())
    .bind(Vec::<String>::new())
    .bind(ticket)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(signals, ["failing-build"], "{ticket}'s signals");
    let ends: Vec<String> = sqlx::query_scalar(concat!(
        "select e.tid from ",
        knobas_core::signal_ends!("$1", "$2", "$3"),
        " e"
    ))
    .bind(declared.as_param())
    .bind(Vec::<String>::new())
    .bind(vec!["failing-build".to_owned()])
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(ends.iter().any(|e| e == ticket), "has:'s ends: {ends:?}");
    println!(
        "SEEDED runs: {} failed builds on the Inbox, {build} proposes {ticket} and lights it",
        failed.len()
    );

    state.scheduler.shutdown().await;
}
