//! How a bring-up reaches its own server (ux28, ADR-0053): over TCP on the
//! loopback and over the Unix-domain socket in the data folder, the first of
//! the two that connects. A firewall rule or security software that blocks
//! the app's loopback TCP connect (os error 10013 on Windows) is stood in for
//! by `seam::refuse_tcp_connects`, which refuses this data folder's TCP
//! routes with that error.

use std::path::{Path, PathBuf};

use knobas_db::embedded::seam;
use knobas_db::report::{StartReport, WSAEACCES};
use knobas_db::{DbConfig, EmbeddedDb};

/// A root short enough for a socket path: the Mac's `$TMPDIR` is too deep
/// (103 bytes), `/tmp` is not.
fn short_root() -> tempfile::TempDir {
    let base = if cfg!(unix) {
        PathBuf::from("/tmp")
    } else {
        std::env::temp_dir()
    };
    tempfile::Builder::new()
        .prefix("kl")
        .tempdir_in(base)
        .unwrap()
}

fn config(root: &Path) -> DbConfig {
    DbConfig {
        root_dir: root.to_path_buf(),
        existing_url: None,
    }
}

/// Undoes the seam for a data folder when the test ends, however it ends.
struct Refusing(PathBuf);

impl Refusing {
    fn tcp(data_dir: PathBuf) -> Refusing {
        seam::refuse_tcp_connects(&data_dir, WSAEACCES);
        Refusing(data_dir)
    }
}

impl Drop for Refusing {
    fn drop(&mut self) {
        seam::allow_tcp_connects(&self.0);
    }
}

async fn select_one(db: &EmbeddedDb) -> i32 {
    let (one,): (i32,) = sqlx::query_as("select 1")
        .fetch_one(db.pool())
        .await
        .unwrap();
    one
}

/// ux27's failure, with the socket to fall back on: TCP refused for
/// permissions, and the start ends on the socket. Every connection after it
/// takes the socket too: the pool, a connection of its own, and `pg_dump`,
/// which reads `PGHOST` as the socket's folder.
#[tokio::test]
async fn a_start_whose_tcp_is_refused_ends_on_the_socket_and_a_backup_runs_over_it() {
    let root = short_root();
    let _refusing = Refusing::tcp(root.path().join("data"));
    let mut report = StartReport::default();
    let db = EmbeddedDb::start_reporting(config(root.path()), &mut report)
        .await
        .unwrap_or_else(|error| panic!("{error}\n{report:#?}"));

    assert_eq!(db.connector().link(), "socket", "{report:#?}");
    assert_eq!(select_one(&db).await, 1);
    db.connector()
        .connect()
        .await
        .expect("a connection of its own");
    let last = report.attempts.last().unwrap();
    assert!(
        last.route.starts_with("unix ") && last.error.is_none(),
        "{report:#?}"
    );
    if knobas_db::embedded::preferred_link() == knobas_db::embedded::Link::Tcp {
        let tcp = &report.attempts[0];
        assert!(
            tcp.route.starts_with("tcp 127.0.0.1:") && tcp.denied,
            "{report:#?}"
        );
    }
    assert!(!report.blocked(), "the start went on: {report:#?}");

    // A backup dumps the schema, so it is there first.
    knobas_db::migrate::run(db.pool()).await.unwrap();
    let archive = root.path().join("backup.dump");
    let bytes = knobas_db::backup::dump(&db.connector(), &archive)
        .await
        .expect("pg_dump over the socket");
    assert!(bytes > 0);
    db.stop().await.unwrap();
}
