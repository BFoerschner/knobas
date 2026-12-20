//! *Clone* over a scratch database and a real `git` (#823, ADR-0023).
//!
//! The network half is `tests/clone_live.rs` against the testenv Gitea. What is
//! here needs no Docker: the refusals, a clone from a local repository (admitted
//! as `file` through `start_admitting`, the test-only door), and a stop that
//! comes after the clone ended. And one test that runs git with the production
//! flags to show git itself refuses what the protocol rule keeps out.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use knobas_app::IpcErrorCode;
use knobas_app::checkout::clone::{
    CloneAnswer, CloneEvent, CloneEvents, CloneState, Clones, start, start_admitting, stop,
    stop_all,
};
use knobas_app::checkout::set_clones_root;
use knobas_app::sources::Registry;
use knobas_core::checkout::clone::{PROTOCOLS, clone_args};
use sqlx::PgPool;

async fn pool() -> PgPool {
    knobas_db::test_util::scratch_database("clone-ipc")
        .await
        .pool(4)
        .await
        .expect("a pool onto the scratch db")
}

fn unique() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_owned()
}

/// The events one test's clones sent, in order.
#[derive(Default)]
struct Seen(Mutex<Vec<CloneEvent>>);

impl CloneEvents for Seen {
    fn clone_progress(&self, event: CloneEvent) {
        self.0.lock().unwrap().push(event);
    }
}

impl Seen {
    fn all(&self) -> Vec<CloneEvent> {
        self.0.lock().unwrap().clone()
    }

    /// Wait for the clone's last event: done, failed or stopped.
    async fn end(&self) -> CloneEvent {
        for _ in 0..600 {
            if let Some(last) = self.all().last()
                && !matches!(last.state, CloneState::Progress { .. })
            {
                return last.clone();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the clone did not end within a minute: {:?}", self.all());
    }
}

/// A source of `kind` at `base_url`, and one repo of it named `full_name`.
async fn repo(pool: &PgPool, kind: &str, base_url: &str, full_name: &str) -> String {
    repo_with(pool, kind, base_url, &serde_json::json!({}), full_name).await
}

/// [`repo`], its source configured with `config`.
async fn repo_with(
    pool: &PgPool,
    kind: &str,
    base_url: &str,
    config: &serde_json::Value,
    full_name: &str,
) -> String {
    let source = format!("{kind}-{}", unique());
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, config)
         values ($1, $2, $1, $3, 'token', $4)",
    )
    .bind(&source)
    .bind(kind)
    .bind(base_url)
    .bind(config)
    .execute(pool)
    .await
    .unwrap();
    let id = format!("{source}:{full_name}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'repo', $2)")
        .bind(&id)
        .bind(full_name)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload, web_url)
         values ($1, $2, 'repo', $3, '', '{}'::jsonb, $4)",
    )
    .bind(&id)
    .bind(&source)
    .bind(full_name)
    .bind(format!("{base_url}/{full_name}"))
    .execute(pool)
    .await
    .unwrap();
    id
}

fn git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&status.stderr)
    );
}

/// A server folder holding `owner/repo.git` with two commits, and its
/// `file://` address.
fn upstream(owner: &str, repo: &str) -> (tempfile::TempDir, String) {
    let server = tempfile::tempdir().unwrap();
    let dir = server.path().join(owner).join(format!("{repo}.git"));
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    for n in 0..2 {
        std::fs::write(dir.join(format!("f{n}")), format!("{n}\n")).unwrap();
        git(&dir, &["add", "."]);
        git(
            &dir,
            &[
                "-c",
                "user.name=k",
                "-c",
                "user.email=k@example.com",
                "commit",
                "-qm",
                &format!("{n}"),
            ],
        );
    }
    // `localhost`, because a clone is matched by host and `file:///` has none.
    let base = format!("file://localhost{}", server.path().display());
    (server, base)
}

/// A clones root, set, under a temporary directory.
async fn root(pool: &PgPool) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("code");
    set_clones_root(pool, Some(&root.to_string_lossy()))
        .await
        .unwrap();
    (dir, root)
}

fn origin_of(dir: &Path) -> String {
    knobas_core::checkout::clone_at(dir)
        .expect("a clone, with an origin")
        .remote
}

/// And git refuses it too, given the production flags: the scheme check is
/// not the only thing between a `file://` (or an `ext::`) and a clone.
#[test]
fn git_refuses_any_other_protocol_given_the_production_flags() {
    let (server, base) = upstream("tidewater", "payout-service");
    let into = server.path().join("into");
    let output = std::process::Command::new("git")
        .args(clone_args(
            &format!("{base}/tidewater/payout-service.git"),
            &into,
            &PROTOCOLS,
        ))
        .env("LC_ALL", "C")
        .env_remove("GIT_ALLOW_PROTOCOL")
        .env_remove("GIT_CONFIG_PARAMETERS")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("transport 'file' not allowed"), "{stderr}");
    assert!(!into.exists());
}

#[tokio::test]
async fn a_clone_lands_in_the_root_under_the_repository_name() {
    let pool = pool().await;
    let (_server, base) = upstream("tidewater", "payout-service");
    let id = repo(&pool, "gitea", &base, "tidewater/payout-service").await;
    let (_dir, root) = root(&pool).await;
    let seen = Arc::new(Seen::default());

    let answer = start_admitting(
        &pool,
        &Registry::for_process(),
        &Clones::global(),
        seen.clone(),
        &id,
        &["file"],
    )
    .await
    .unwrap();
    let target = root.join("payout-service");
    assert_eq!(
        answer,
        CloneAnswer::Cloning {
            path: target.to_string_lossy().into_owned()
        }
    );

    let end = seen.end().await;
    assert_eq!(end.state, CloneState::Done, "{:?}", seen.all());
    assert_eq!(end.entity_id, id);
    assert_eq!(
        origin_of(&target),
        format!("{base}/tidewater/payout-service.git"),
        "the URL is the source's address and the full name"
    );
    assert!(target.join("f1").is_file(), "the files were checked out");
    // Progress came before the end, and every share is a share.
    let progress: Vec<u8> = seen
        .all()
        .iter()
        .filter_map(|event| match &event.state {
            CloneState::Progress { percent, .. } => Some(*percent),
            _ => None,
        })
        .collect();
    assert!(!progress.is_empty(), "no progress: {:?}", seen.all());
    assert!(progress.iter().all(|p| *p <= 100));
}

/// **A stop that comes after the clone ended stops nothing**, says so, and leaves
/// the finished clone alone (#3212).
#[tokio::test]
async fn a_stop_after_the_clone_ended_answers_not_cloning_and_keeps_it() {
    let pool = pool().await;
    let (_server, base) = upstream("tidewater", "payout-service");
    let id = repo(&pool, "gitea", &base, "tidewater/payout-service").await;
    let (_dir, root) = root(&pool).await;
    let seen = Arc::new(Seen::default());
    let clones = Clones::global();
    start_admitting(
        &pool,
        &Registry::for_process(),
        &clones,
        seen.clone(),
        &id,
        &["file"],
    )
    .await
    .unwrap();
    assert_eq!(seen.end().await.state, CloneState::Done, "{:?}", seen.all());
    let events = seen.all();

    assert_eq!(
        stop(&pool, &clones, &id).await.unwrap(),
        CloneAnswer::NotCloning
    );
    assert!(root.join("payout-service").join("f1").is_file());
    assert_eq!(seen.all(), events, "and tells nobody anything");
}

#[tokio::test]
async fn a_folder_that_is_not_a_clone_of_it_is_refused_and_left_alone() {
    let pool = pool().await;
    let (_server, base) = upstream("tidewater", "booking-web");
    let id = repo(&pool, "gitea", &base, "tidewater/booking-web").await;
    let (_dir, root) = root(&pool).await;

    // Two folders: one with a file in it, and one empty, which git itself
    // would clone into.
    for content in [Some("mine\n"), None] {
        let target = root.join("booking-web");
        let _ = std::fs::remove_dir_all(&target);
        std::fs::create_dir_all(&target).unwrap();
        if let Some(content) = content {
            std::fs::write(target.join("notes.txt"), content).unwrap();
        }

        let error = start_admitting(
            &pool,
            &Registry::for_process(),
            &Clones::global(),
            Arc::new(Seen::default()),
            &id,
            &["file"],
        )
        .await
        .expect_err("an existing folder is never written into");

        assert_eq!(error.code, IpcErrorCode::Conflict);
        assert!(
            error
                .message
                .contains("exists and is not a clone of this repository"),
            "{}",
            error.message
        );
        let left: Vec<_> = std::fs::read_dir(&target).unwrap().collect();
        assert_eq!(
            left.len(),
            usize::from(content.is_some()),
            "the folder was touched"
        );
    }
}

#[tokio::test]
async fn a_name_outside_the_pattern_is_refused_before_anything_is_made() {
    let pool = pool().await;
    let (_server, base) = upstream("tidewater", "x");
    let (_dir, root) = root(&pool).await;
    for name in ["tidewater/..", "tidewater/x;touch y", "tidewater/a b"] {
        let id = repo(&pool, "gitea", &base, name).await;

        let error = start_admitting(
            &pool,
            &Registry::for_process(),
            &Clones::global(),
            Arc::new(Seen::default()),
            &id,
            &["file"],
        )
        .await
        .expect_err("a bad name");

        assert_eq!(error.code, IpcErrorCode::Invalid, "{name}");
        assert!(
            error.message.contains("is not a repository name"),
            "{}",
            error.message
        );
    }
    assert!(!root.exists(), "nothing was made");
}

/// The production entry point refuses an address that is not https, ssh or
/// http, before git and before any folder.
#[tokio::test]
async fn the_app_clones_over_https_and_ssh_only() {
    let pool = pool().await;
    let (_server, base) = upstream("tidewater", "payout-service");
    let id = repo(&pool, "gitea", &base, "tidewater/payout-service").await;
    let (_dir, root) = root(&pool).await;

    let error = start(
        &pool,
        &Registry::for_process(),
        &Clones::global(),
        Arc::new(Seen::default()),
        &id,
    )
    .await
    .expect_err("a file:// source");

    assert_eq!(error.code, IpcErrorCode::Invalid);
    assert!(
        error.message.contains("https, ssh or http"),
        "{}",
        error.message
    );
    assert!(!root.exists());
}

// -- #3216: what git started ends with it ---------------------------------------

/// A stand-in for git: an `sh` script whose child lives on for half a minute, and writes
/// into the clone's folder a second after the start, as a helper git started would. It
/// `ends` as the test needs, once that child runs.
#[cfg(unix)]
struct StandIn {
    pool: PgPool,
    id: String,
    folder: PathBuf,
    script: PathBuf,
    clones: Arc<Clones>,
    seen: Arc<Seen>,
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

#[cfg(unix)]
impl StandIn {
    async fn that(ends: &str) -> Self {
        use std::os::unix::fs::PermissionsExt;

        let pool = pool().await;
        let id = repo(
            &pool,
            "gitea",
            "https://gitea.example",
            "tidewater/payout-service",
        )
        .await;
        let (code, root) = root(&pool).await;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("git");
        let text = format!(
            "#!/bin/sh
for folder; do :; done
( sleep 1; mkdir -p \"$folder\"; : > \"$folder/late\"; sleep 30 ) > /dev/null 2>&1 &
echo $$ > \"$0.tmp\"; mv \"$0.tmp\" \"$0.pid\"
{ends}
"
        );
        std::fs::write(&script, text).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let stand_in = Self {
            pool,
            id,
            folder: root.join("payout-service"),
            clones: Clones::with_git(script.clone()),
            script,
            seen: Arc::new(Seen::default()),
            _dirs: (code, dir),
        };
        start(
            &stand_in.pool,
            &Registry::for_process(),
            &stand_in.clones,
            stand_in.seen.clone(),
            &stand_in.id,
        )
        .await
        .unwrap();
        stand_in
    }

    /// Its process id, once its child runs.
    async fn pid(&self) -> i32 {
        let written = self.script.with_extension("pid");
        for _ in 0..1_000 {
            if let Ok(pid) = std::fs::read_to_string(&written) {
                return pid.trim().parse().unwrap();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the stand-in did not start");
    }

    async fn stopped(&self) -> CloneAnswer {
        tokio::time::timeout(
            Duration::from_secs(20),
            stop(&self.pool, &self.clones, &self.id),
        )
        .await
        .expect("the stop waits without an end")
        .unwrap()
    }

    /// The folder is gone, and still is when the child would have written.
    async fn stays_gone(&self) {
        assert!(!self.folder.exists(), "gone when it is said");
        tokio::time::sleep(Duration::from_millis(1_800)).await;
        assert!(!self.folder.exists(), "what git started made it again");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_stop_ends_what_git_started_and_the_folder_stays_gone() {
    let git = StandIn::that("exec sleep 600").await;
    git.pid().await;
    let path = git.folder.to_string_lossy().into_owned();
    assert_eq!(
        git.stopped().await,
        CloneAnswer::Stopped {
            path,
            removed: true
        }
    );
    git.stays_gone().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_clone_ends_what_git_started_and_the_folder_stays_gone() {
    let git = StandIn::that("exit 1").await;
    let end = git.seen.end().await;
    assert!(
        matches!(end.state, CloneState::Failed { removed: true, .. }),
        "{end:?}"
    );
    git.stays_gone().await;
}

#[cfg(unix)]
#[tokio::test]
async fn the_quit_ends_what_git_started_and_the_folder_stays_gone() {
    let git = StandIn::that("exec sleep 600").await;
    git.pid().await;
    stop_all(&git.clones).await;
    assert_eq!(
        git.seen.end().await.state,
        CloneState::Stopped { removed: true }
    );
    git.stays_gone().await;
}

/// Somebody is left in git's group: here a process that has ended and that the test,
/// its parent, has not reaped. The wait has an end, and what can't be promised is not.
#[cfg(unix)]
#[tokio::test]
async fn a_stop_leaves_the_folder_and_says_so_while_gits_group_has_a_member() {
    use std::os::unix::process::CommandExt;

    let git = StandIn::that("exec sleep 600").await;
    let mut member = std::process::Command::new("sleep")
        .arg("600")
        .process_group(git.pid().await)
        .spawn()
        .unwrap();
    let answer = git.stopped().await;
    member.wait().unwrap();
    let path = git.folder.to_string_lossy().into_owned();
    assert_eq!(
        answer,
        CloneAnswer::Stopped {
            path,
            removed: false
        }
    );
    assert!(git.folder.is_dir(), "it is still there, as was said");
}

/// What git leaves in the background of a clone that worked is the person's.
#[cfg(unix)]
#[tokio::test]
async fn a_finished_clone_ends_nobody() {
    let git = StandIn::that("exit 0").await;
    assert_eq!(git.seen.end().await.state, CloneState::Done);
    let late = git.folder.join("late");
    for _ in 0..1_000 {
        if late.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("its child did not live on");
}
