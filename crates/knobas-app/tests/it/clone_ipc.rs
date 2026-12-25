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

// -- #3216: the folder goes after git's helpers, and nobody else is killed ------

/// A helper at work: it has git's stderr, writes into the clone's folder a second after
/// the start, making it where it is gone, and ends.
#[cfg(unix)]
const HELPER: &str = r#"( sleep 1; mkdir -p "$folder"; : > "$folder/late" ) > /dev/null &"#;
/// It has git's stderr and does nothing: a sign-in nobody finishes.
#[cfg(unix)]
const HOLDER: &str = "( lives : ) > /dev/null &";
/// It writes to git's stderr five times a second.
#[cfg(unix)]
const TALKER: &str = "( lives 'echo busy' ) >&2 &";
/// The reader's own, which a helper started: it has nothing of git's.
#[cfg(unix)]
const PROGRAM: &str = "( lives : ) > /dev/null 2>&1 &";

/// A limit that no test reaches, for one that waits for an end.
#[cfg(unix)]
const LONG: Duration = Duration::from_secs(60);
/// A limit that runs out, for one that has none to wait for.
#[cfg(unix)]
const SHORT: Duration = Duration::from_secs(1);

/// A clone whose git is an `sh` script that starts one of the above and then goes on or
/// `ends`, as the test needs. What `lives` goes on until the test is over and its script
/// is gone, for two minutes at most. It is called in `( )`: where the call itself is
/// redirected, `dash` keeps git's stderr open beside it.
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
    async fn with(child: &str, ends: &str, helpers: Duration) -> Self {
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
            r#"#!/bin/sh
lives() {{ n=0; while [ -e "$0" ] && [ $n -lt 600 ]; do $1; n=$((n + 1)); sleep 0.2; done; }}
for folder; do :; done
{child}
echo $! > "$0.tmp"; mv "$0.tmp" "$0.child"
{ends}
"#
        );
        std::fs::write(&script, text).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let stand_in = Self {
            pool,
            id,
            folder: root.join("payout-service"),
            clones: Clones::with_git(script.clone(), helpers),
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

    /// One that goes on until it is stopped, and whose child runs.
    async fn running(child: &str, helpers: Duration) -> Self {
        let git = Self::with(child, "exec sleep 600", helpers).await;
        git.child().await;
        git
    }

    /// The process it started.
    async fn child(&self) -> rustix::process::Pid {
        let written = self.script.with_extension("child");
        for _ in 0..1_000 {
            if let Ok(pid) = std::fs::read_to_string(&written) {
                return rustix::process::Pid::from_raw(pid.trim().parse().unwrap()).unwrap();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the stand-in started nothing");
    }

    async fn child_lives(&self) -> bool {
        rustix::process::test_kill_process(self.child().await).is_ok()
    }

    async fn child_ends(&self) {
        for _ in 0..300 {
            if !self.child_lives().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("what it started goes on");
    }

    /// Stop it, and have the folder gone, well before [`LONG`] is out.
    async fn stops(&self) {
        let answer = tokio::time::timeout(LONG / 2, stop(&self.pool, &self.clones, &self.id)).await;
        assert_eq!(
            answer.expect("the stop waits on").unwrap(),
            CloneAnswer::Stopped {
                path: self.folder.to_string_lossy().into_owned(),
                removed: true
            }
        );
    }

    /// The folder is gone, and still is once the helper has ended.
    async fn stays_gone(&self) {
        assert!(!self.folder.exists(), "gone when it is said");
        self.child_ends().await;
        assert!(!self.folder.exists(), "the helper made it again");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_stop_waits_for_a_helper_that_still_writes() {
    let git = StandIn::running(HELPER, LONG).await;
    git.stops().await;
    git.stays_gone().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_clone_waits_for_a_helper_that_still_writes() {
    let git = StandIn::with(HELPER, "exit 1", LONG).await;
    let end = git.seen.end().await;
    assert!(
        matches!(end.state, CloneState::Failed { removed: true, .. }),
        "{end:?}"
    );
    git.stays_gone().await;
}

#[cfg(unix)]
#[tokio::test]
async fn the_quit_waits_for_a_helper_that_still_writes() {
    let git = StandIn::running(HELPER, LONG).await;
    stop_all(&git.clones).await;
    assert_eq!(
        git.seen.end().await.state,
        CloneState::Stopped { removed: true }
    );
    git.stays_gone().await;
}

/// A browser that a credential helper opened for the sign-in is the reader's.
#[cfg(unix)]
#[tokio::test]
async fn a_program_a_helper_started_outlives_a_stop() {
    let git = StandIn::running(PROGRAM, LONG).await;
    // It doesn't hold git's stderr, so the stop is through long before the limit.
    git.stops().await;
    assert!(git.child_lives().await);
}

#[cfg(unix)]
#[tokio::test]
async fn a_stop_does_not_wait_for_a_sign_in_nobody_finishes() {
    let git = StandIn::running(HOLDER, SHORT).await;
    git.stops().await;
    assert!(git.child_lives().await, "nor is it killed");
}

/// A *Stop* just before the quit: the quit waits for it, though there is nothing left for
/// it to stop.
#[cfg(unix)]
#[tokio::test]
async fn the_quit_waits_for_a_stop_that_is_not_through() {
    let git = StandIn::running(HOLDER, 3 * SHORT).await;
    let press = || {
        let (pool, clones, id) = (git.pool.clone(), Arc::clone(&git.clones), git.id.clone());
        tokio::spawn(async move { stop(&pool, &clones, &id).await.unwrap() })
    };
    // Of two presses one has nothing to stop any more. Then the other is at it.
    let (mut one, mut other) = (press(), press());
    let first = tokio::select! { it = &mut one => it, it = &mut other => it };
    assert_eq!(first.unwrap(), CloneAnswer::NotCloning);
    stop_all(&git.clones).await;
    assert!(
        !git.folder.exists(),
        "the app ends here, and nobody removes it"
    );
}

/// The quit gives up on a clone once, and a second call is none.
#[cfg(unix)]
#[tokio::test]
async fn a_second_quit_waits_for_nobody() {
    let git = StandIn::running(HOLDER, LONG).await;
    stop_all(&git.clones).await;
    assert!(git.folder.is_dir(), "the first one ran out of time");
    tokio::time::timeout(Duration::from_secs(5), stop_all(&git.clones))
        .await
        .expect("the second one waits as long again");
}

/// The pipe is closed by then, which ends a helper still at work.
#[cfg(unix)]
#[tokio::test]
async fn a_writer_on_gits_stderr_ends_once_the_limit_is_out() {
    let git = StandIn::running(TALKER, SHORT).await;
    git.stops().await;
    git.child_ends().await;
}

/// Something outside puts a file into the folder as it goes, and the first tries fail.
/// Here it is a folder of its own that nobody may write into for half a second.
#[cfg(unix)]
#[tokio::test]
async fn a_folder_that_cannot_go_at_once_is_removed_a_moment_later() {
    use std::os::unix::fs::PermissionsExt;

    let git = StandIn::running(PROGRAM, LONG).await;
    let outside = git.folder.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join(".DS_Store"), "").unwrap();
    let may = |mode| std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(mode));
    may(0o555).unwrap();
    assert!(
        std::fs::remove_file(outside.join(".DS_Store")).is_err(),
        "run as root, this test can't hold a file"
    );
    tokio::join!(git.stops(), async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        may(0o755).unwrap();
    });
    assert!(!git.folder.exists());
}

/// What git leaves in the background of a clone that worked is the person's.
#[cfg(unix)]
#[tokio::test]
async fn a_finished_clone_ends_nobody() {
    let git = StandIn::with(PROGRAM, "exit 0", LONG).await;
    assert_eq!(git.seen.end().await.state, CloneState::Done);
    assert!(git.child_lives().await);
    assert!(git.folder.is_dir());
}

// -- #3271: git exiting decides the clone even while a background child holds stderr --

/// A finished clone ends promptly even when a program git left behind still holds its
/// stderr, and a *Stop* after that answers `not_cloning` and keeps the folder (#3271).
#[cfg(unix)]
#[tokio::test]
async fn a_finished_clone_does_not_wait_for_a_holder_on_stderr() {
    let git = StandIn::with(
        HOLDER,
        r#"echo "Updating files: 100% (1/1), done." >&2; : > "$folder/f1"; exit 0"#,
        LONG,
    )
    .await;
    let end = tokio::time::timeout(Duration::from_secs(5), git.seen.end())
        .await
        .expect("done arrives promptly despite the stderr holder");
    assert_eq!(end.state, CloneState::Done, "{:?}", git.seen.all());
    assert!(
        git.seen.all().iter().any(|event| {
            matches!(
                &event.state,
                CloneState::Progress {
                    phase,
                    percent: 100
                } if phase == "Updating files"
            )
        }),
        "buffered progress line was drained before done: {:?}",
        git.seen.all()
    );
    assert!(git.child_lives().await, "the holder is not killed");
    let events = git.seen.all();

    assert_eq!(
        stop(&git.pool, &git.clones, &git.id).await.unwrap(),
        CloneAnswer::NotCloning
    );
    assert!(
        git.folder.join("f1").is_file(),
        "the finished clone is kept"
    );
    assert_eq!(git.seen.all(), events, "and tells nobody anything");
}

/// A failed clone does not hang for a background program holding git's stderr: once the
/// helper-drain window runs out, the error is reported and the partial folder is removed
/// (#3271).
#[cfg(unix)]
#[tokio::test]
async fn a_failed_clone_does_not_wait_forever_for_a_holder_on_stderr() {
    let git = StandIn::with(
        HOLDER,
        r#"echo "fatal: repository not found" >&2; : > "$folder/partial"; exit 1"#,
        SHORT,
    )
    .await;
    let end = tokio::time::timeout(Duration::from_secs(10), git.seen.end())
        .await
        .expect("failure arrives once the helper-drain window runs out");
    assert_eq!(
        end.state,
        CloneState::Failed {
            reason: "fatal: repository not found".to_owned(),
            cause: knobas_app::checkout::clone::FailureCause::Other,
            removed: true,
        },
        "{:?}",
        git.seen.all()
    );
    assert!(!git.folder.exists(), "the partial folder was removed");
    assert!(git.child_lives().await, "the holder is not killed");
}
