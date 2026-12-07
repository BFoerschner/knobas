//! The app's server goes when knobas does, however knobas goes (2026-11-24).
//!
//! On Linux a logout ends the display, and GTK ends knobas from inside
//! (Xlib's I/O-error handler calls `exit(1)`), before its quit has stopped
//! PostgreSQL or in the middle of it. The postmaster was left running: a
//! `SIGTERM` followed at once by the display's end did it three runs in
//! three. Each case here starts this very executable again as a child that
//! runs only [`probe`]: an [`EmbeddedDb`] on a profile folder of the parent's,
//! held and never stopped, as the app holds its own. The case ends the child
//! without a quit -- `exit(1)` from a thread that is not the one holding the
//! database, as Xlib's handler does, or a `SIGKILL` -- and asserts that the
//! postmaster is gone within seconds, that its data directory is intact, and
//! that the next start opens it.
//!
//! Before the server had a supervisor both cases left the postmaster
//! running until the next start adopted it.

use std::io::Write;
use std::path::PathBuf;

use knobas_db::{DbConfig, EmbeddedDb};

/// How the child is told which way to end; unset, [`probe`] does nothing.
const MODE_VAR: &str = "KNOBAS_APP_END_PROBE";
/// The profile folder the child starts its server in.
const ROOT_VAR: &str = "KNOBAS_APP_END_ROOT";
/// The line the child prints once its database answers.
const READY: &str = "knobas-app-end-probe-ready";

/// The child's half: the app's server, held, then -- once the parent has
/// seen it running and says so with a line on stdin -- the end it asked for.
/// In the `SIGKILL` case no line comes.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "the child the app-end cases start; does nothing on its own"]
async fn probe() {
    let (Ok(mode), Ok(root)) = (std::env::var(MODE_VAR), std::env::var(ROOT_VAR)) else {
        return;
    };
    let db = EmbeddedDb::start(DbConfig {
        root_dir: PathBuf::from(root),
        existing_url: None,
    })
    .await
    .expect("the probe's server starts");
    sqlx::query("select 1").execute(db.pool()).await.unwrap();
    let mut out = std::io::stdout();
    writeln!(out, "{READY}").unwrap();
    out.flush().unwrap();
    let ended = std::thread::spawn(move || {
        let mut go = String::new();
        std::io::stdin().read_line(&mut go).unwrap();
        if mode == "exit" {
            // What Xlib's I/O-error handler does when the display has gone:
            // from another thread, with the database still held, no quit.
            std::process::exit(1);
        }
    });
    tokio::task::spawn_blocking(move || ended.join())
        .await
        .unwrap()
        .unwrap();
    // Reached only if the parent went first.
    std::mem::forget(db);
}
