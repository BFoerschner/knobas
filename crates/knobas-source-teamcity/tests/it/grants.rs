//! What the TeamCity user may not write (#2040), against a wiremock TeamCity.
//!
//! The adapter reads `GET /app/rest/users/current/permissions` and the
//! project tree, and never sends a write to find out: a `POST
//! /app/rest/buildQueue` with a build type queues a build. Every test here
//! checks that nothing but `GET`s reached the server.
//!
//! The permission shapes are the ones the seeded 2026.1.3 server answered on
//! 2026-10-24: one assignment per permission and scope, `{"isGlobalScope":
//! true, "permission": {...}}` for a role at global scope, and
//! `{"isGlobalScope": false, "permission": {...}, "project": {"id": ...}}`
//! for one given on a project, which names the project it was given on and
//! not its subprojects. A server with per-project permissions off answers
//! every assignment `isGlobalScope`, since every role is global there.
//! Whether the real server still answers so is `tests/live_teamcity_seeded.rs`'s
//! to say (`a_viewer_may_run_builds_and_may_not_change_parameters`); on
//! disagreement this fake is what is wrong.

use knobas_source::grants::{RefusedWrite, WriteAsk};
use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source};
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "tidewater-tc-token";
const CONFIG: &str = "teamcity:buildType:Payout_IntegrationTests";
const BUILD: &str = "teamcity:build:11589";

fn source(server: &MockServer) -> Box<dyn Source> {
    let instance = SourceInstance {
        id: "teamcity".to_owned(),
        kind: "teamcity".to_owned(),
        display_name: "Tidewater CI".to_owned(),
        base_url: server.uri(),
        auth: Some(AuthMethod::Pat),
        secret: Some(TOKEN.to_owned()),
        account: None,
        config: json!({}),
    };
    match knobas_source_teamcity::build(instance) {
        Ok(source) => source,
        Err(e) => panic!("the adapter builds against wiremock: {e:?}"),
    }
}

fn ask(entity: &str, op: &str) -> WriteAsk {
    WriteAsk {
        entity: entity.to_owned(),
        op: op.to_owned(),
        field: None,
    }
}

/// One assignment as TeamCity answers it: at global scope, or on `project`.
fn assignment(permission: &str, project: Option<&str>) -> serde_json::Value {
    match project {
        None => json!({
            "permission": { "id": permission, "name": permission, "global": false },
            "isGlobalScope": true
        }),
        Some(project) => json!({
            "isGlobalScope": false,
            "permission": { "id": permission, "name": permission, "global": false },
            "project": { "id": project, "name": project }
        }),
    }
}

/// A TeamCity whose user holds `assignments`, whose configuration lives in
/// `Payout` under `Tidewater`, beside `Ledger`, and whose build 11589 is of
/// that configuration.
async fn teamcity(assignments: Vec<serde_json::Value>) -> MockServer {
    let server = MockServer::builder().start().await;
    Mock::given(method("GET"))
        .and(path("/app/rest/users/current/permissions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "count": assignments.len(),
            "permissionAssignment": assignments,
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/app/rest/projects"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "count": 4,
            "project": [
                { "id": "_Root", "name": "<Root project>" },
                { "id": "Tidewater", "name": "Tidewater", "parentProjectId": "_Root" },
                { "id": "Payout", "name": "Payout", "parentProjectId": "Tidewater" },
                { "id": "Ledger", "name": "Ledger", "parentProjectId": "Tidewater" }
            ]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/app/rest/buildTypes/id:Payout_IntegrationTests"))
        .and(query_param("fields", "projectId"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "projectId": "Payout" })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/app/rest/builds/id:11589"))
        .and(query_param("fields", "buildType(projectId)"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "buildType": { "projectId": "Payout" } })),
        )
        .mount(&server)
        .await;
    server
}

async fn only_reads(server: &MockServer) {
    let asked = server.received_requests().await.expect("recorded");
    assert!(
        asked.iter().all(|r| r.method.as_str() == "GET"),
        "nothing but reads reached TeamCity: {asked:#?}"
    );
}

const CANNOT_CHANGE: &str =
    "This TeamCity user cannot change the settings of Payout: it lacks the Edit project permission";
const CANNOT_RUN: &str =
    "This TeamCity user cannot run builds in Payout: it lacks the Run build permission";

/// The measured case: `PROJECT_VIEWER` at global scope holds `run_build` and
/// not `edit_project`. *Run…*, a trigger and a re-run are the user's to
/// make; a parameter is not.
#[tokio::test]
async fn a_viewer_may_run_builds_and_may_not_change_parameters() {
    let server = teamcity(vec![
        assignment("view_project", None),
        assignment("run_build", None),
    ])
    .await;
    let refused = source(&server)
        .refused_writes(&[
            ask(CONFIG, "run_build"),
            ask(CONFIG, "trigger_build"),
            ask(CONFIG, "set_parameter"),
            ask(BUILD, "rerun_build"),
        ])
        .await
        .expect("the permissions read");
    assert_eq!(
        refused,
        [RefusedWrite {
            entity: CONFIG.to_owned(),
            op: "set_parameter".to_owned(),
            field: None,
            reason: CANNOT_CHANGE.to_owned(),
        }]
    );
    only_reads(&server).await;
}

/// A role given on a project holds in its subprojects, as TeamCity applies
/// it: `edit_project` on `Tidewater` holds for `Payout`. One given on a
/// sibling does not: `run_build` on `Ledger` runs nothing in `Payout`.
#[tokio::test]
async fn a_permission_on_an_ancestor_holds_and_one_on_a_sibling_does_not() {
    let server = teamcity(vec![
        assignment("edit_project", Some("Tidewater")),
        assignment("run_build", Some("Ledger")),
    ])
    .await;
    let refused = source(&server)
        .refused_writes(&[
            ask(CONFIG, "set_parameter"),
            ask(CONFIG, "run_build"),
            ask(BUILD, "rerun_build"),
        ])
        .await
        .expect("the permissions read");
    assert_eq!(
        refused,
        [
            RefusedWrite {
                entity: CONFIG.to_owned(),
                op: "run_build".to_owned(),
                field: None,
                reason: CANNOT_RUN.to_owned(),
            },
            RefusedWrite {
                entity: BUILD.to_owned(),
                op: "rerun_build".to_owned(),
                field: None,
                reason: CANNOT_RUN.to_owned(),
            },
        ]
    );
    only_reads(&server).await;
}

/// No verdict, rather than a guess: a permissions read TeamCity refuses is
/// an error, which the app reads as nothing refused.
#[tokio::test]
async fn a_permissions_read_that_fails_is_an_error() {
    let server = MockServer::builder().start().await;
    Mock::given(method("GET"))
        .and(path("/app/rest/users/current/permissions"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let answer = source(&server)
        .refused_writes(&[ask(CONFIG, "run_build")])
        .await;
    assert!(answer.is_err(), "{answer:?}");
    only_reads(&server).await;
}

// --- What a run may carry (#2055) --------------------------------------------

const CANNOT_OVERRIDE: &str = "This TeamCity user cannot override parameters for one build in \
     Payout: it lacks the Customize build parameters permission";
const CANNOT_PUT_FIRST: &str = "This TeamCity user cannot put a build first in the queue: it lacks the Reorder builds in \
     queue permission";

fn field(entity: &str, op: &str, field: &str) -> WriteAsk {
    WriteAsk::with_field(entity, op, field)
}

/// A custom role may hold `run_build` without `customize_build_parameters`
/// or `reorder_build_queue`: the first is what TeamCity documents as letting
/// a user change a build's parameters when running it, the second what lets
/// it reorder the queue. So the run itself is the user's, and neither field
/// is.
#[tokio::test]
async fn a_runner_may_run_and_may_not_override_parameters_or_jump_the_queue() {
    let server = teamcity(vec![
        assignment("view_project", None),
        assignment("run_build", None),
    ])
    .await;
    let refused = source(&server)
        .refused_writes(&[
            ask(CONFIG, "run_build"),
            field(CONFIG, "run_build", "parameters"),
            field(CONFIG, "run_build", "first_in_queue"),
            field(CONFIG, "run_build", "clean_checkout"),
            field(CONFIG, "run_build", "branch"),
        ])
        .await
        .expect("the permissions read");
    assert_eq!(
        refused,
        [
            RefusedWrite {
                entity: CONFIG.to_owned(),
                op: "run_build".to_owned(),
                field: Some("parameters".to_owned()),
                reason: CANNOT_OVERRIDE.to_owned(),
            },
            RefusedWrite {
                entity: CONFIG.to_owned(),
                op: "run_build".to_owned(),
                field: Some("first_in_queue".to_owned()),
                reason: CANNOT_PUT_FIRST.to_owned(),
            },
        ]
    );
    only_reads(&server).await;
}

/// `customize_build_parameters` holds where a role holds, on the project or
/// an ancestor. `reorder_build_queue` is not a project's: TeamCity documents
/// it as one no project can carry, so it holds wherever the read names it,
/// and a role giving it on
/// some project is not read as a refusal (never refuse on a guess).
#[tokio::test]
async fn overrides_follow_the_project_and_the_queue_top_is_not_refused_on_a_guess() {
    let server = teamcity(vec![
        assignment("run_build", None),
        assignment("customize_build_parameters", Some("Tidewater")),
        assignment("reorder_build_queue", Some("Ledger")),
    ])
    .await;
    let refused = source(&server)
        .refused_writes(&[
            field(CONFIG, "run_build", "parameters"),
            field(CONFIG, "run_build", "first_in_queue"),
        ])
        .await
        .expect("the permissions read");
    assert_eq!(refused, []);

    let elsewhere = teamcity(vec![
        assignment("run_build", None),
        assignment("customize_build_parameters", Some("Ledger")),
    ])
    .await;
    let refused = source(&elsewhere)
        .refused_writes(&[field(CONFIG, "run_build", "parameters")])
        .await
        .expect("the permissions read");
    assert_eq!(
        refused
            .iter()
            .map(|r| r.reason.as_str())
            .collect::<Vec<_>>(),
        [CANNOT_OVERRIDE]
    );
}
