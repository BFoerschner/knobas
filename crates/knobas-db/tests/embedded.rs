// A crate root resolves `mod` beside itself, so the path is spelled out.
#[cfg(unix)]
#[path = "embedded/app_end.rs"]
mod app_end;
#[path = "embedded/called_off.rs"]
mod called_off;
#[path = "embedded/link.rs"]
mod link;
#[path = "embedded/locale.rs"]
mod locale;
#[cfg(unix)]
#[path = "embedded/supervisor.rs"]
mod supervisor;

use knobas_db::{DbConfig, EmbeddedDb};

#[tokio::test]
async fn starts_answers_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = DbConfig {
        root_dir: dir.path().to_path_buf(),
        existing_url: None,
    };

    let db = EmbeddedDb::start(cfg.clone()).await.unwrap();
    let one: (i32,) = sqlx::query_as("select 1")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(one.0, 1);
    db.stop().await.unwrap();

    // Second start on the same root_dir must reuse the data dir, not re-initdb.
    let db = EmbeddedDb::start(cfg).await.unwrap();
    let one: (i32,) = sqlx::query_as("select 1")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(one.0, 1);
    db.stop().await.unwrap();
}

/// #2007: the same directory with `postmaster.opts`, which every server
/// start writes and `initdb` never does, is one a server ran on. It is kept,
/// left unmarked, and the launch fails naming it.
#[tokio::test]
async fn a_data_directory_a_server_ran_on_that_lost_an_initdb_file_is_kept_unmarked() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    cut_cleanup(
        &data,
        &["PG_VERSION", "pg_hba.conf", "postgresql.auto.conf"],
    );
    std::fs::write(data.join("postmaster.opts"), "postgres -D data\n").unwrap();

    let refused = EmbeddedDb::start(DbConfig {
        root_dir: dir.path().to_path_buf(),
        existing_url: None,
    })
    .await;

    let error = match refused {
        Ok(db) => {
            db.stop().await.unwrap();
            panic!("a directory with no pg_control started");
        }
        Err(error) => error.to_string(),
    };
    assert!(
        error.contains(data.to_str().unwrap()),
        "the error names the directory: {error}"
    );
    assert!(data.join("PG_VERSION").is_file(), "kept");
    assert!(data.join("base/5").is_dir(), "kept");
    assert!(
        !data.join("knobas-initdb-finished").exists(),
        "not marked finished"
    );
}

/// What `initdb`'s cleanup leaves at `data` when a kill cuts it short after
/// it removed some of the top level's files: `files`, and every directory a
/// finished `initdb` makes, `base/1`, `4` and `5` among them.
fn cut_cleanup(data: &std::path::Path, files: &[&str]) {
    for sub in [
        "base/1",
        "base/4",
        "base/5",
        "global",
        "pg_tblspc",
        "pg_wal",
        "pg_xact",
    ] {
        std::fs::create_dir_all(data.join(sub)).unwrap();
    }
    for file in files {
        std::fs::write(data.join(file), "# written by initdb\n").unwrap();
    }
}

/// #1819: a data directory that holds a database is never removed, whatever
/// else it lacks. Each one here fails to start, and every file in it is still
/// there afterwards.
///
/// A database is a directory under `base/` other than the templates `1` and
/// `4`, or anything under `pg_tblspc/`. A killed `initdb` leaves no other
/// directory under `base/` but `5`, the `postgres` database it makes last.
/// Each fixture here lacks `global/pg_control` and has no marker, so only the
/// database keeps it. The second and third have no `postgresql.conf`, so
/// `initdb` runs and refuses a directory that is not empty. The second's
/// `base/5` counts as a database because a server ran there
/// (`postmaster.opts`). Without one, it is what a cut-short cleanup leaves
/// (#2007). The third has no `postmaster.opts`, as a finished
/// `pg_basebackup` copy has none: its `knobas` database keeps it.
#[tokio::test]
async fn a_data_directory_that_holds_a_database_is_never_removed() {
    for (with_conf, database) in [
        (true, "base/16384"),
        (false, "base/5"),
        (false, "base/16384"),
        (true, "pg_tblspc/16385"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir_all(data.join("base/1")).unwrap();
        std::fs::create_dir_all(data.join("pg_tblspc")).unwrap();
        std::fs::create_dir_all(data.join(database)).unwrap();
        std::fs::write(data.join("PG_VERSION"), "18\n").unwrap();
        std::fs::write(data.join("keep-me"), "a reader's file\n").unwrap();
        if with_conf {
            std::fs::write(data.join("postgresql.conf"), "# written by initdb\n").unwrap();
        } else if database == "base/5" {
            std::fs::write(data.join("postmaster.opts"), "postgres -D data\n").unwrap();
        }

        let refused = EmbeddedDb::start(DbConfig {
            root_dir: dir.path().to_path_buf(),
            existing_url: None,
        })
        .await;
        if let Ok(db) = refused {
            db.stop().await.unwrap();
            panic!("a directory with no pg_control started ({database})");
        }
        assert!(
            data.join("PG_VERSION").is_file() && data.join("keep-me").is_file(),
            "the directory is kept ({database})"
        );
        assert_eq!(
            data.join("postgresql.conf").is_file(),
            with_conf,
            "the directory is kept ({database})"
        );
        assert!(
            data.join(database).is_dir(),
            "the directory is kept ({database})"
        );
    }
}

/// #1642: the superuser password file is readable by its owner alone, and so
/// is the data directory, on a fresh profile and on one an older build left
/// wider. The file is the whole key to the mirror: the server listens on
/// loopback with password auth, and any local account could connect with it.
#[cfg(unix)]
#[tokio::test]
async fn the_password_file_and_the_data_directory_are_the_owners_alone() {
    use std::os::unix::fs::PermissionsExt;
    let mode =
        |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let dir = tempfile::tempdir().unwrap();
    let password_file = dir.path().join(".pgpass");
    let data = dir.path().join("data");
    let cfg = DbConfig {
        root_dir: dir.path().to_path_buf(),
        existing_url: None,
    };

    let db = EmbeddedDb::start(cfg.clone()).await.unwrap();
    db.stop().await.unwrap();
    assert_eq!(mode(&password_file), 0o600, "a fresh password file");
    assert_eq!(mode(&data) & 0o077, 0, "a fresh data directory");

    // What a build before #1642 left: `File::create`'s 0644, and a data
    // directory PostgreSQL itself accepts (group access, 0750).
    std::fs::set_permissions(&password_file, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o750)).unwrap();
    let db = EmbeddedDb::start(cfg).await.unwrap();
    db.stop().await.unwrap();
    assert_eq!(
        mode(&password_file),
        0o600,
        "an older build's password file"
    );
    assert_eq!(mode(&data), 0o700, "an older build's data directory");
}

/// The server listens on `127.0.0.1` and nowhere else on its port (#1775).
/// PostgreSQL's default, `localhost`, adds `::1`, and a server that came up
/// there alone, because a stranger held `127.0.0.1:<port>`, was alive while
/// the stranger answered our clients. On one address that start fails
/// instead, which is what lets a stranger's answer clear our lock.
#[tokio::test]
async fn a_started_server_listens_on_the_ipv4_loopback_alone() {
    let dir = tempfile::tempdir().unwrap();
    let db = EmbeddedDb::start(DbConfig {
        root_dir: dir.path().to_path_buf(),
        existing_url: None,
    })
    .await
    .unwrap();
    let port = running_port(dir.path());
    let answers = |ip: std::net::IpAddr| {
        std::net::TcpStream::connect_timeout(
            &std::net::SocketAddr::new(ip, port),
            std::time::Duration::from_millis(500),
        )
        .is_ok()
    };
    let on_v4 = answers(std::net::Ipv4Addr::LOCALHOST.into());
    let on_v6 = answers(std::net::Ipv6Addr::LOCALHOST.into());
    // What the server was told, not only what answered: no wildcard (`*`,
    // `0.0.0.0`, `::`) and no other interface on any platform.
    let (listen,): (String,) = sqlx::query_as("show listen_addresses")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let connector = db.connector();
    db.stop().await.unwrap();
    assert!(on_v4, "the server answers on 127.0.0.1");
    assert!(!on_v6, "the server must not listen on ::1 as well");
    assert_eq!(
        listen, "127.0.0.1",
        "the server listens on the loopback alone"
    );
    assert!(
        connector.url().contains("@127.0.0.1:"),
        "every client dials the loopback: {}",
        connector.url().split('@').nth(1).unwrap_or_default()
    );
}

/// #1896: an orphan a build before the fix left runs with `fsync` off, and
/// the launch that adopts it starts it again with `fsync` on, data intact.
/// The gate's test server stands in for that build: it is the one start that
/// still passes `fsync=off`, on the same data directory layout.
#[tokio::test]
async fn an_orphan_running_with_fsync_off_is_adopted_with_fsync_on() {
    let dir = tempfile::tempdir().unwrap();
    let orphan = EmbeddedDb::start_with_max_connections(dir.path().to_path_buf(), 20)
        .await
        .unwrap();
    sqlx::query("create table kept as select 1896 as issue")
        .execute(orphan.pool())
        .await
        .unwrap();
    assert_eq!(
        durability(orphan.pool()).await[0],
        "fsync=off",
        "the orphan"
    );
    orphan.abandon();

    let adopted = EmbeddedDb::start(DbConfig {
        root_dir: dir.path().to_path_buf(),
        existing_url: None,
    })
    .await
    .expect("the orphan is adopted");
    let settings = durability(adopted.pool()).await;
    let kept: i32 = sqlx::query_scalar("select issue from kept")
        .fetch_one(adopted.pool())
        .await
        .unwrap();
    adopted.stop().await.unwrap();

    assert_eq!(settings, DURABLE_SETTINGS);
    assert_eq!(kept, 1896);
    assert!(
        !dir.path().join("data/postmaster.pid").exists(),
        "the quit stops the server the adoption started"
    );
}

/// `fsync`, `synchronous_commit` and `full_page_writes` at PostgreSQL's
/// defaults: the values a crash cannot corrupt a database under.
const DURABLE_SETTINGS: [&str; 3] = ["fsync=on", "synchronous_commit=on", "full_page_writes=on"];

/// What the server behind `pool` runs those three settings at, each as
/// `name=value`.
async fn durability(pool: &sqlx::PgPool) -> Vec<String> {
    let mut read = Vec::new();
    for name in ["fsync", "synchronous_commit", "full_page_writes"] {
        let value: String = sqlx::query_scalar("select current_setting($1)")
            .bind(name)
            .fetch_one(pool)
            .await
            .unwrap();
        read.push(format!("{name}={value}"));
    }
    read
}

/// A second `start()` on a profile a **live** owner has open is refused, and
/// leaves the owner's server standing.
///
/// The refusal used to be an adoption: the second handle borrowed the server,
/// and the owner's quit stopped it under the borrower (CORE-3). Before that,
/// it was worse: `postgresql_embedded`'s `Drop` runs `pg_ctl stop -m fast`
/// whenever `postmaster.pid` merely exists, so the *failed* second handle
/// killed the first one's database on its way out. The assertion that the
/// first pool still answers afterwards is what pins that down.
#[tokio::test]
async fn a_second_start_on_a_live_owner_is_refused_and_never_stops_its_server() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = DbConfig {
        root_dir: dir.path().to_path_buf(),
        existing_url: None,
    };

    let first = EmbeddedDb::start(cfg.clone()).await.unwrap();

    match EmbeddedDb::start(cfg).await {
        Err(knobas_db::DbError::AlreadyRunning { .. }) => {}
        Err(other) => panic!("expected AlreadyRunning, got {other}"),
        Ok(second) => {
            second.stop().await.unwrap();
            panic!("a second start on a live owner was let in");
        }
    }

    let one: (i32,) = sqlx::query_as("select 1")
        .fetch_one(first.pool())
        .await
        .expect("a refused second start must never stop the owner's server");
    assert_eq!(one.0, 1);

    first.stop().await.unwrap();
}

/// Adoption must finish the setup the managed path performs, not assume it
/// already happened: a server serving our data directory but with no `knobas`
/// database in it gets one.
///
/// That is the shape a run killed between `initdb` and `create database` leaves
/// behind. Without this step the adopted server is reported as unreachable --
/// the connection to a database that does not exist is what fails -- and knobas
/// never starts again on that profile.
#[tokio::test]
async fn adoption_creates_the_database_when_the_running_server_has_none() {
    use sqlx::Connection;

    let dir = tempfile::tempdir().unwrap();
    let cfg = DbConfig {
        root_dir: dir.path().to_path_buf(),
        existing_url: None,
    };

    // An orphan, as a signal-kill leaves one: a live owner would refuse the
    // second start before adoption is reached.
    EmbeddedDb::start(cfg.clone()).await.unwrap().abandon();

    // Take the database away from under the running server. `with (force)`
    // terminates the orphan's sessions, which is what makes the drop possible
    // at all while its leaked pool is connected.
    let mut admin = sqlx::PgConnection::connect(&maintenance_url(dir.path()))
        .await
        .unwrap();
    sqlx::query("drop database knobas with (force)")
        .execute(&mut admin)
        .await
        .unwrap();
    admin.close().await.unwrap();

    let adopted = EmbeddedDb::start(cfg)
        .await
        .expect("adopting a server with no knobas database must create it");
    let (current,): (String,) = sqlx::query_as("select current_database()")
        .fetch_one(adopted.pool())
        .await
        .unwrap();
    assert_eq!(current, "knobas");

    // Adopted from an orphan, so this handle's stop is the one that stops it.
    assert!(adopted.owns_server());
    adopted.stop().await.unwrap();
}

/// `existing_url` must connect to a server we do not own -- and `stop()` must
/// leave that server running. Getting this wrong shuts down a user's own
/// production PostgreSQL.
#[tokio::test]
async fn existing_url_connects_without_taking_ownership() {
    let dir = tempfile::tempdir().unwrap();
    let owned = EmbeddedDb::start(DbConfig {
        root_dir: dir.path().to_path_buf(),
        existing_url: None,
    })
    .await
    .unwrap();

    let borrowed = EmbeddedDb::start(DbConfig {
        // Ignored on this branch; a path that does not exist proves it.
        root_dir: dir.path().join("never-touched"),
        existing_url: Some(running_url(dir.path())),
    })
    .await
    .unwrap();

    let one: (i32,) = sqlx::query_as("select 1")
        .fetch_one(borrowed.pool())
        .await
        .unwrap();
    assert_eq!(one.0, 1);

    borrowed.stop().await.unwrap();
    assert!(
        !dir.path().join("never-touched").exists(),
        "existing_url must not touch root_dir"
    );

    // The borrowed handle owned nothing, so the server is still up.
    let one: (i32,) = sqlx::query_as("select 1")
        .fetch_one(owned.pool())
        .await
        .expect("stopping a borrowed handle must not stop the server");
    assert_eq!(one.0, 1);

    owned.stop().await.unwrap();
}

/// [`run_a_child`], with `env` set in the child's environment too.
fn run_a_child_with(
    test: &str,
    url: Option<&str>,
    env: &[(&str, &str)],
) -> (u32, std::process::Output) {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", test, "--nocapture"])
        .envs(env.iter().copied())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    match url {
        Some(url) => child.env("KNOBAS_TEST_DB_URL", url),
        None => child.env_remove("KNOBAS_TEST_DB_URL"),
    };
    let child = child.spawn().expect("re-run this binary as a child");
    let pid = child.id();
    let output = child.wait_with_output().expect("wait for the child");
    (pid, output)
}

/// A child's stdout, once it has passed and has run at least one test.
fn stdout_of_a_passed_child(test: &str, output: &std::process::Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "the child failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ran = stdout
        .lines()
        .find_map(|line| line.strip_prefix("running "))
        .and_then(|rest| rest.split(' ').next())
        .and_then(|count| count.parse::<u32>().ok())
        .unwrap_or_else(|| panic!("no `running N tests` line in:\n{stdout}"));
    assert_ne!(ran, 0, "the child ran no test named {test}:\n{stdout}");
    stdout
}

/// The port a running managed instance recorded in `postmaster.pid` line 4.
fn running_port(root_dir: &std::path::Path) -> u16 {
    let pid_file = std::fs::read_to_string(root_dir.join("data").join("postmaster.pid")).unwrap();
    pid_file.lines().nth(3).unwrap().trim().parse().unwrap()
}

/// Reconstruct the URL of a running managed instance from what it wrote to
/// disk: the port from `postmaster.pid` line 4, the password from `.pgpass`.
fn running_url(root_dir: &std::path::Path) -> String {
    database_url(root_dir, "knobas")
}

/// The same, against the `postgres` maintenance database -- the one that stays
/// connectable while `knobas` is being dropped or created.
///
/// It names the address as knobas's own connections do, since sqlx would dial
/// `PGHOSTADDR` from the environment before the URL's host (#3122).
/// [`database_url`] doesn't: what is handed that URL has to see to it.
fn maintenance_url(root_dir: &std::path::Path) -> String {
    format!("{}?hostaddr=127.0.0.1", database_url(root_dir, "postgres"))
}

fn database_url(root_dir: &std::path::Path, database: &str) -> String {
    let port = running_port(root_dir);
    let password = std::fs::read_to_string(root_dir.join(".pgpass")).unwrap();
    format!(
        "postgresql://postgres:{}@127.0.0.1:{port}/{database}",
        password.trim_end()
    )
}

/// A connection that belongs to no pool at all -- what §10.6(c) makes the sync
/// run hold its advisory lock on.
#[tokio::test]
async fn a_connector_hands_out_connections_outside_every_pool() {
    use sqlx::Connection;

    let dir = tempfile::tempdir().unwrap();
    let db = EmbeddedDb::start(DbConfig {
        root_dir: dir.path().to_path_buf(),
        existing_url: None,
    })
    .await
    .unwrap();
    let connector = db.connector();

    // The pool is exhausted for the whole of this test...
    let pool = db.pool_for(1).await.unwrap();
    let held = pool.acquire().await.unwrap();

    // ...and the connector still answers, because it draws on nothing.
    let mut conn = connector.connect().await.unwrap();
    let (one,): (i32,) = sqlx::query_as("select 1")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(one, 1);
    conn.close().await.unwrap();

    drop(held);
    pool.close().await;
    db.stop().await.unwrap();
}

/// A `Connector` carries the superuser password, so `{:?}` must not.
#[tokio::test]
async fn a_connector_does_not_print_its_password() {
    let dir = tempfile::tempdir().unwrap();
    let db = EmbeddedDb::start(DbConfig {
        root_dir: dir.path().to_path_buf(),
        existing_url: None,
    })
    .await
    .unwrap();

    let password = std::fs::read_to_string(dir.path().join(".pgpass")).unwrap();
    let password = password.trim_end();
    assert!(!password.is_empty(), "initdb recorded a password");

    let printed = format!("{:?}", db.connector());
    assert!(
        !printed.contains(password),
        "the connector printed its password: {printed}"
    );
    assert!(printed.contains("<redacted>"), "{printed}");

    db.stop().await.unwrap();
}
