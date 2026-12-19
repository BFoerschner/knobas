# sqlx-core 0.9.1, patched for knobas (ux28)

This is the published `sqlx-core` 0.9.1 (MIT OR Apache-2.0, see `LICENSE-MIT`
and `LICENSE-APACHE`) with one change, so that knobas can reach its own
embedded PostgreSQL over a Unix-domain socket on Windows. A firewall rule or
security software that blocks the app's loopback TCP connect (os error 10013,
WSAEACCES) does not see an AF_UNIX connect. The decision is ADR-0053.

## The change

- `src/net/socket/mod.rs`: `connect_uds` gains a Windows branch. Windows has
  AF_UNIX stream sockets since Windows 10 1803; tokio has no `UnixStream`
  there, but its reactor polls any Winsock socket, so the socket is connected
  with `socket2` (blocking: an AF_UNIX connect completes or is refused at
  once) and handed to tokio as a `TcpStream`. Every call sqlx makes on it is
  the same call on an AF_UNIX stream socket.
- `Cargo.toml`: `socket2` 0.6 as a Windows-only dependency (already in the
  tree through tokio), and `deprecated = "allow"`, since a path dependency is
  not lint-capped the way a registry one is.

Nothing else differs from the registry copy (`Cargo.toml.orig`, `Cargo.lock`,
`.cargo-ok` and `.cargo_vcs_info.json` were left out).

## On an upgrade

Copy the new `sqlx-core` from the registry here, apply the same change, raise
`sqlx` in the workspace's `Cargo.toml` to the same version and move the
lockfile (`cargo update sqlx --precise <version>`).

Cargo doesn't hold the two together. Where this copy isn't the version
`Cargo.lock` wants, it warns that the patch "was not used in the crate graph",
downloads the published crate and builds that, and no test on a Mac or Linux
fails for it. `scripts/patches-used.py` does (#3122), in `just witness-unit`,
which every full gate runs.

Then see the Windows socket test pass: `windows.yml` runs it on every pull
request that changes this folder. A tokio or mio upgrade can break the reactor
half: knobas then falls back to TCP at connect time. So the Windows check is
owed at each tokio bump too, where nothing starts it by itself:
`gh workflow run windows.yml --ref <branch>`.
