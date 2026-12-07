//! A test binary's own server goes when the binary does, however it goes.
//!
//! Each case starts this very executable again as a child that runs only
//! [`probe`]: a test that takes the by-hand path of `test_util` (no
//! `KNOBAS_TEST_DB_URL`), so it runs `initdb`, starts a postmaster in
//! `$TMPDIR/knobas-test-<child pid>` and the supervisor beside it. The child
//! says when its database answers; the case then ends it -- a normal return, a
//! panic, an abort, a `SIGKILL` mid-run -- and asserts that within a few
//! seconds nothing whose command line names that scratch root is still
//! running (neither the postmaster, whose `-D` is under it, nor the
//! supervisor), and that the root and its lock are gone.
//!
//! Before the supervisor the postmaster outlived every one of these:
//! `test_util` keeps the server in a `static`, statics are never dropped, and
//! only the *next* run's reaper stopped it.

use std::io::Write;

/// How the child is told which way to end; unset, [`probe`] does nothing.
const MODE_VAR: &str = "KNOBAS_SUPERVISOR_PROBE";

/// The line the child prints once its database answers.
const READY: &str = "knobas-supervisor-probe-ready";

/// The child's half: a database on a server of this process's own, then --
/// once the parent has seen that server and its supervisor running, and says
/// so with a line on stdin -- the end it asked for. In the `SIGKILL` case no
/// line comes: the child is killed while it waits for one.
#[tokio::test]
#[ignore = "the child the supervisor cases start; does nothing on its own"]
async fn probe() {
    let Ok(mode) = std::env::var(MODE_VAR) else {
        return;
    };
    let pool = knobas_db::test_util::test_pool().await;
    sqlx::query("select 1").execute(&pool).await.unwrap();
    let mut out = std::io::stdout();
    writeln!(out, "{READY}").unwrap();
    out.flush().unwrap();
    let mut go = String::new();
    std::io::stdin().read_line(&mut go).unwrap();
    match mode.as_str() {
        "exit" => {}
        "panic" => panic!("the probe panics, as a failing test does"),
        "abort" => std::process::abort(),
        // Killed in `read_line`; here only if the parent went first.
        "kill" => {}
        other => panic!("unknown probe mode {other}"),
    }
}
