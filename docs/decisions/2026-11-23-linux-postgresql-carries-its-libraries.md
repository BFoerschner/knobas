# On Linux, knobas's PostgreSQL carries its own libraries (2026-11-23)

**Found (the ux30 end gate, mutants run 45221186058):** every Rust test that starts the embedded PostgreSQL failed on
GitHub's `ubuntu-latest`, which became Ubuntu 26.04 (image `ubuntu-26.04`, 20261116). The reason:
`~/.theseus/postgresql/18.6.0/bin/postgres: error while loading shared libraries: libxml2.so.2`, and then initdb
failed. theseus's 18.6.0 Linux build links the host's `libxml2.so.2`, `libssl.so.3`, `libcrypto.so.3`,
`libgssapi_krb5.so.2`, zstd, lz4 and zlib. Ubuntu 26.04 and Fedora 45 ship libxml2 2.14 as `libxml2.so.16` only, and
no package of theirs provides `libxml2.so.2`. The WSL box is 26.04 too, but it kept the old `libxml2` 2.9.14 package
from its upgrade, so the gate's Linux real-app runs there worked.

**This broke users, not only CI.** In fresh containers, with the released v3.2.9-ux33 packages installed with their
declared dependencies, started under Xvfb on a scratch HOME as a plain user:

| | the database |
|---|---|
| Ubuntu 26.04.1, `.deb` | **Failed**: the archive unpacks, then `postgres: ... libxml2.so.2: cannot open shared object file`, "failed at: creating the database files (initdb)" |
| Ubuntu 24.04.5, `.deb` | Ready in 3.1 s (its webkit pulls in `libxml2.so.2`) |
| Fedora 45, bare 18.6.0 archive | initdb fails the same way (`libxml2.so.2`, then `libssl.so.3`) |

So no Linux release of knobas up to ux33 could start on a fresh Ubuntu 26.04 or Fedora 45. ux30 didn't introduce
this: every release that ran 18.6.0 has it. No package dependency could fix it, because nothing on those systems
provides the library.

## The fix: theseus's 18.6.1 on Linux

theseus published `18.6.1` on 2026-10-18. It is the same PostgreSQL 18.6 source (tag `REL_18_6`), rebuilt on Debian
12 with every library it needs in its own `lib/`: libxml2, ICU 72, OpenSSL 3, krb5, zstd, lz4, and a Python 3.11 for
PL/Python. Its programs find them through `RUNPATH $ORIGIN/../lib`. Outside the archive it needs only glibc (2.36 or
newer). `knobas-app` itself already needs glibc 2.39 (ux33's binary), so no distribution that ran knobas before loses
it.

Measured in bare containers with no packages installed: initdb, a start, an XML parse and pg_dump all pass on Ubuntu
26.04, Ubuntu 24.04 and Fedora 45.

**Ruled (Fable, while Björn was away):** pin 18.6.1 on Linux only, and keep 18.6.0 on macOS and Windows for this
hotfix. Moving every platform was ruled out:
- theseus's 18.6.1 swaps the Windows server from EDB's build to one compiled with MSVC and vcpkg, which nobody has run
  with knobas yet.
- It would add 76 MB to the `.dmg` for nothing, since macOS and Windows aren't broken.

Shipping our own copy of the missing libraries beside 18.6.0 was ruled out too:
- knobas would have to maintain a library set by hand (ICU and its soname chain).
- It gives up the unmodified, hash-pinned upstream archive (`2026-11-14-knobas-ships-its-postgresql.md`).
- It would need a second fix for the download path that dev builds and CI use.

The split is temporary. A ticket moves macOS and Windows to the same build after a Windows pass.

- `PG_VERSION_REQ` (`crates/knobas-db/src/embedded.rs`) is `=18.6.1` on Linux and `=18.6.0` elsewhere.
  `crates/knobas-app/postgresql/archives.sha256` pins the Linux archive of 18.6.1. `fetch-postgres.sh` and both
  `check-bundled-postgres` scripts already read each target's version from that file.
- **Size:** the Linux archive goes from 12.1 MB to 40.4 MB, so the `.deb`, `.rpm` and `.AppImage` each grow by about
  28 MB. The unpacked install goes from 38 MB to 116 MB.
- **Its hard links are unpacked too.** The 18.6.1 archive stores 257 of its time zones as hard links, `UTC` among
  them. `postgresql_archive` 0.21's extractor, which both the carried archive's unpack and the download go through,
  writes files, directories and symlinks and skips hard links. Without them the server refuses knobas's
  `TimeZone=UTC` ("invalid value for parameter"), and the start fails. This showed up two ways: 14 `knobas-db` tests
  failed on Linux, and ux33's own `.deb` on 26.04 failed with the 18.6.1 archive swapped in.
  - `knobas_db::install::keep_hard_links` registers an extractor for theseus's URL. The crate's registry tries newer
    registrations first. The extractor runs the crate's own theseus extractor, then lays each hard link from the same
    bytes next to the file it names. Where a filesystem has no hard links, it copies the file instead, and it skips a
    path that would leave the install.
  - `postgresql_embedded` 0.22 keeps hard links itself. It also rewrites the command builders that knobas's start
    depends on (the `-F` before `-c fsync=on`), so that upgrade is its own change, not part of a hotfix.
- **Machines that ran knobas before:** the first start after the update unpacks 18.6.1 into
  `~/.theseus/postgresql/18.6.1`, beside the old folder. The old folder is left alone, because an orphan server may
  still run from it.
  - The data directory carries over unchanged, since both builds are PostgreSQL 18.6.
  - An orphan left by 18.6.0 is still adopted, because `pg_ctl` only signals the pid in `postmaster.pid`.

## The rpm requires libssl.so.3

**Superseded (#2512, 2026-11-28):** `knobas-app` takes rustls on Linux and links no `libssl` or `libcrypto`, so the
`.rpm` requires neither, and `scripts/check-bundled-postgres.sh` now fails a Linux bundle whose programs link them. The
paragraphs below are what held from ux34 until then.

Fedora 45's OpenSSL is 4 (`openssl-libs` 4.0.3, `libssl.so.4` only). `knobas-app` links `libssl.so.3` through
native-tls, so the `.rpm` couldn't start on any Fedora 45, desktop or not, before PostgreSQL even came into it. Its
Requires named only webkit and gtk. `tauri.conf.json` now adds `libssl.so.3()(64bit)` to `bundle.linux.rpm.depends`,
and Tauri appends its webkit and gtk requirements to that list. dnf resolves the requirement to `openssl-libs` on
older Fedora and to `openssl3-libs` on 45, which carries `libcrypto.so.3` too. Neither the `.deb` nor the AppImage is
affected: Ubuntu 26.04 still ships `libssl3t64`, and the AppImage carries its own `libssl.so.3`.

**Ruled (Fable):** in the hotfix. Its first side ruling, to ticket this, rested on my claim that a desktop has
`libssl.so.3`, which is false on Fedora 45. The lasting fix is rustls or a vendored OpenSSL (#2512), because Fedora
will drop the compat package one day.

## The checks that would have caught it

- **`scripts/check-postgres-starts.sh <archive>`** fails unless every library a program or library in the archive
  needs is in the archive's own `lib/` or is part of glibc (since #2642 also libgcc_s, libstdc++ and libkeyutils,
  which the bundled archive leaves to the host). That rule holds on any host, so it fails even on a runner
  that happens to have the library. It then runs the server the way the app does: initdb, a start, an XML query (the
  libxml2 path), pg_dump (the nightly backup), and a stop. On 18.6.0 it names `libxml2.so.2`, `libssl.so.3` and the
  rest. On 18.6.1 it passes.
- **`light.yml`** runs it on every push, on `ubuntu-latest` (26.04) and `ubuntu-24.04`. It is one archive download and a
  server start, about 30 s, standard runners, no cargo.
- **`release.yml`** runs it through `scripts/check-bundled-postgres.sh` on the archive inside each Linux bundle (`.deb`,
  `.rpm`, `.AppImage`) before anything is uploaded. The same script failed an `.rpm` that didn't require
  `libssl.so.3()(64bit)`, until #2512 turned that check around. A hotfix gets no separate boot check, so the release
  run is where the Linux bundles prove they can start their database.
- **`install::tests::a_hard_link_in_the_archive_is_unpacked_with_it`** packs an archive with a hard-linked `UTC` and
  unpacks it through knobas's path. It fails without `keep_hard_links`. The shell check above unpacks with `tar`,
  which keeps hard links, so only this Rust test guards the extractor.

## Workflows on `ubuntu-latest`

- **`check.yml`**, the full gate, which is manual only, runs on `ubuntu-latest`. Before this fix, every test that starts
  PostgreSQL would have failed there the same way. With 18.6.1 it doesn't need `libxml2.so.2`. Its cache of
  `~/.theseus` is keyed on `embedded.rs`, which this change edits, so a cached 18.6.0 isn't reused.
- **`mutants.yml`**: the gate's `044c4708` moved its Linux leg to `ubuntu-24.04` and installs libxml2. That stays
  harmless, and it can go back to `ubuntu-latest` once this has been through a mutants run.

## Proven, and what is owed

In fresh containers on the WSL box:
- The fixed `knobas-db` test binary ran on a bare Ubuntu 26.04 with no `libxml2.so.2`. It downloaded 18.6.1, `UTC` was
  in place, and every test that starts PostgreSQL passed: 95 of 96. The other one reads the source tree's
  `migrations/` folder, which isn't in the container.
- On Ubuntu 24.04, a data directory made and written by 18.6.0 opened with 18.6.1, and its rows read back.
- ux33's AppImage on 26.04 with 18.6.1 laid out reached Ready, so the AppImage's library path doesn't get in its way.

On WSL itself, `cargo test -p knobas-db` passed 224 tests, and `knobas-app`'s postgres tests passed.

**ux34, the hotfix built from this:**
- Release run 45238088766's new check passed 7 of 7 on the `ubuntu-26.04` runner, for the `.deb`, `.rpm` and
  `.AppImage`.
- Opened on the Mac:
  - both packages carry the pinned 18.6.1 archive;
  - its 207 ELF files need nothing outside its `lib/` and glibc, and `UTC` is in it;
  - both `knobas-app` binaries hold `=18.6.1` and the hard-link extractor;
  - the `.rpm` requires `libssl.so.3()(64bit)`, `libwebkit2gtk-4.1.so.0()(64bit)` and `libgtk-3.so.0()(64bit)`.

**Still owed (Fable's condition, needs containers; WSL was taken back before it could run):** ux34's `.deb` reaches
Ready on a fresh 26.04 and on 24.04 over ux33's data, its `.rpm` installs with dnf on Fedora 45 and reaches Ready, and
its AppImage reaches Ready on 26.04.

## Left for later

- ~~**macOS and Windows are on 18.6.0** until their 18.6.1 builds have been through a Windows pass (#2511).~~ Done:
  see *Every platform on 18.6.1* below.
- **The AppImage leaves fribidi to the host.** On a bare 26.04 it stops on a missing `libfribidi.so.0`. Every GTK
  desktop has it, so nothing is needed there.

## Every platform on 18.6.1 (2026-11-28, #2511)

The split ended. `PG_VERSION_REQ` is `=18.6.1` everywhere, and `archives.sha256` pins 18.6.1 for all three targets. Each
hash matches theseus's asset digest and its published `.sha256`. Björn accepted the size growth on macOS, and the
Windows checks moved to #2631, the ticket for everything only a Windows machine can witness.

| archive | 18.6.0 | 18.6.1 | unpacked, 18.6.0 → 18.6.1 |
|---|---|---|---|
| macOS arm64 | 13.1 MB | 88.8 MB | 42 → 263 MB |
| Windows x64 | 54.1 MB | 48.7 MB | 164 → 125 MB |
| Linux x64 | 12.1 MB | 40.5 MB | 38 → 116 MB |

The `.dmg` went from 63.0 MB (v3.3.0-rc1) to 139.1 MB. 118 MB of the Mac unpack is `libLLVM.dylib` for the JIT. A
trimmed archive is still not taken (`2026-11-14-knobas-ships-its-postgresql.md`, *Not taken: a trimmed archive*).

**What changed in the archives:**
- **macOS:** the build now carries Homebrew's libraries (ICU 78, OpenSSL 3, libxml2 2.15, zstd, lz4, readline, a
  Python 3.13) in its `lib/` and loads them through `@loader_path`. From the host it needs only `/usr/lib` and
  `/System`. Like Linux, it stores 257 time zones as hard links, `UTC` among them, so `keep_hard_links` now matters on
  the Mac too. It was already registered on every platform.
- **Windows:** the new build is compiled with MSVC and vcpkg, not repackaged from EDB. The programs keep their names
  and places (`bin/postgres.exe`, `pg_ctl.exe`, `pg_dump.exe`, `pg_restore.exe`), and the DLLs sit beside them in
  `bin/`. `share/timezone/UTC` is a plain file, and the archive has no hard links. StackBuilder, wxWidgets and EDB's
  licence files are gone; the licence texts are `COPYRIGHT`, `LICENSE` and `dependency-notices/`. No knobas code named
  anything that changed.

**`scripts/check-postgres-starts.sh` runs on macOS too.** It fails unless every Mach-O load command names a library
relative to the archive or one in `/usr/lib` or `/System`, and then runs initdb, a start, an XML query, pg_dump and a
stop. `check-bundled-postgres.sh` runs it on the archive in the `.app`. On 18.6.1 it passes in about 7 s. On 18.6.0's
Mac archive it fails: three pgxs test tools load `libpq` from theseus's build folder. A copy of 18.6.1 with
`bin/postgres` repointed at `/opt/homebrew` fails too.

**Measured on the Mac (M2 Pro, macOS 27.0.1),** with a release `.dmg` built from the branch. The image was quarantined
the way a download is, and the `.app` copied out of it with quarantine on every file. Each start ran on a scratch
HOME, with a dead proxy (so nothing could download) and `KNOBAS_UPDATE=off`:

| | launch to Ready | unpack | initdb |
|---|---|---|---|
| first start, long scratch HOME | 3.39 s | 2.06 s | 0.49 s |
| first start, short HOME | 3.12 s | 1.96 s | 0.45 s |
| second start, same profile | 0.27 s | none | none |

- The unpack went from 0.27 s (2026-11-14, 44 MB) to about 2 s (263 MB), once per machine. A first start now takes
  about 3.3 s where it took 1.3 s.
- Nothing knobas unpacked carries `com.apple.quarantine`. `UTC` arrived hard-linked.
- On the short HOME the server made its socket in the data folder. With `KNOBAS_DB_LINK=socket` the app connected
  over it (`route=unix …`). The long scratch path (175 bytes) fell back to TCP alone, as designed.
- The nightly backup 30 s after Ready wrote its archive with the unpacked `pg_dump`. `knobas_db::backup::restore` put
  that archive into a fresh 18.6.1 database, and its rows came back. `cargo test -p knobas-db` passed all 227 tests on
  18.6.1.
- A machine that ran 18.6.0 unpacks 18.6.1 beside it on its first start after the update, and the data directory
  carries over, as on Linux (both are PostgreSQL 18.6).

## The Mac's JIT is left out of the unpack (merge-manager, PR #2632)

Of theseus's 18.6.1 builds, only the Mac's carries LLVM for PostgreSQL's JIT: `lib/libLLVM.dylib` (118 MB), the
provider `lib/llvmjit.dylib`, and the `lib/bitcode/` it inlines from. Linux, Windows and the Mac's 18.6.0 carry none of
it. With LLVM unpacked, PostgreSQL 18's defaults (`jit=on`, provider `llvmjit`) switch JIT on for Mac users for the
first time. knobas sets no server-wide `jit`, and its one search statement that sets it turns it off.

knobas now unpacks theseus's archive with its own extractor (`knobas_db::install::register_extractor`, which replaces
`keep_hard_links`), and that extractor leaves those three names in `lib/` out. The archive is still upstream's bytes
under the pinned hash, so this is not the trimmed archive `2026-11-14-knobas-ships-its-postgresql.md` rules out. The
download path goes through the same extractor, so the test runs see the same tree. The extractor unpacks in one pass,
lays hard links as it meets them, refuses a path or symlink target that would leave the install, and renames a scratch
directory into place.

- **Without the provider,** the server starts and says nothing. `pg_jit_available()` is false, and a statement with
  `jit=on` and `jit_above_cost=0` runs without JIT. initdb, `TimeZone=UTC` (hard-linked), and `pg_dump` all worked on
  the unpacked tree.
- **Measured on the Mac (M2 Pro), release build of `install::unpack` on the real archive, three runs each:** 1.97 to
  2.03 s and 260 MB before, 1.20 to 1.49 s and 115 MB after. A first start saves about 0.7 s.
- A machine that already unpacked the full 18.6.1 keeps its copy, LLVM included, until the next version.

*Superseded 2026-11-28 (#2642): knobas carries no `psql` and no GNU readline, and on Linux leaves GCC's runtime and
libkeyutils to the host (`2026-11-14-knobas-ships-its-postgresql.md`, *No GPL or GNU file*). The paragraph below is
what held until then.*

`psql` stays in. knobas never runs it, but `testenv/scale-sync.sh` and `scale-db-restore.sh` run the installed one, and
leaving it out would save about 1 MB. Skipping it would not change the readline licence question either, because the
`.dmg` ships the archive whole. That question is Björn's: the Mac and Linux archives carry GNU readline 8 (GPLv3) for
`psql`, under `dependency-notices/`.
