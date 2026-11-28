# 2026-11-14: knobas ships its PostgreSQL

**Found (the Windows pass, PR #2479):** a packaged ux10 and ux11 took 24.7 and 26.5 s from launch to "The database is
up, migrated and ready" on a fresh profile on Björn's PC. About 15 s of that was the app downloading PostgreSQL 18.6
from GitHub, which every machine did on its first start. With the network cut off the first start fails, and the boot
screen says `embedded postgres: Request failed after 3 retries` (reproduced on the Mac). Björn's work laptops are the
target, and a work laptop is where a proxy blocks that download.

**Ruled (Fable, under Björn's standing instruction: "Directness, performance, responsiveness over data scarcity"):**
every installer carries PostgreSQL, and the first start unpacks it. The download stays as the fallback of a build
that carries none.

## What ships

- **The upstream archive, as one file.** Each installer holds `postgresql/postgresql-18.6.0.tar.gz` in its
  resources. It is the unmodified build for its platform from `theseus-rs/postgresql-binaries`, the same bytes the app
  downloaded before. *Amended 2026-11-28: the build less its GPL and GNU files, see the last section.*
- **Pinned by hash.** `crates/knobas-app/postgresql/archives.sha256` lists the SHA-256 of the three archives.
  `scripts/fetch-postgres.sh` downloads the one for its target before `tauri build` and refuses a file that does not
  match.
- **Checked in the build.** After `tauri build`, `release.yml` opens every bundle with its own format's tool and
  hashes the archive inside against the pin (`scripts/check-bundled-postgres.sh`, and `.ps1` on Windows). A bundle
  without it fails the run before anything is uploaded. Nothing else would notice, because such a bundle installs
  and runs and only downloads again.

| | where the archive sits | installer before | after |
|---|---|---|---|
| macOS `.dmg` | `knobas.app/Contents/Resources/postgresql/` | 37.2 MB | 50.1 MB (built here) |
| Windows `.msi` | `<install folder>\postgresql\` | 37.6 MB | about 91.6 MB |
| Windows `-setup.exe` | `<install folder>\postgresql\` | 29.1 MB | about 83.2 MB |
| Linux `.deb`, `.rpm` | `/usr/lib/knobas/postgresql/` | 41.6 MB | about 53.8 MB |
| Linux `.AppImage` | `usr/lib/knobas/postgresql/` in the image | 120.4 MB | about 132.6 MB |

*Before* is ux11's release. The archive is gzip already, so an installer adds its size whole: 13.1 MB on macOS,
54.1 MB on Windows, 12.2 MB on Linux. The Windows archive is four times the others: its file list is the EDB
distribution's, with ICU and StackBuilder's libraries in it. The three sizes after it are sums, not builds; the
Windows and Linux bundles are built by `release.yml` alone.

## What a start does

1. Bring-up asks whether `~/.theseus/postgresql/18.6.0` is there. On a machine that has run any knobas before, it is,
   and nothing changes.
2. If it is not and the build carries the archive, bring-up unpacks it there (`knobas_db::install::install_from`)
   with the extractor a download went through. That writes into a scratch folder beside the target and renames it
   into place, so an unpack cut short leaves no version folder and the next start unpacks again.
3. `EmbeddedDb::start` then finds PostgreSQL installed and downloads nothing.
4. A build without the archive (`just dev`, the tests) skips step 2 and downloads as before. So does a start whose
   unpack failed.

The boot screen's line says which of these is happening: *first run: unpacking and initialising PostgreSQL*,
*first run: initialising PostgreSQL*, or the old *downloading* line.

When the download is all that is left and it fails, the boot screen now says so in words a person can act on. It names
PostgreSQL and the version, says this copy carries none and that a release installer does, and keeps the upstream
reason at the end (`DbError::NotInstalled`).

## Why unpacked, and not run where the installer put it

Running the programs in place would save the unpack (0.27 s here, 1.6 s on Björn's PC, once per machine). I gave that
up for four reasons.

- **A server outlives the app.** A killed knobas leaves its PostgreSQL running, and the next start adopts it. If its
  programs lived in the install folder, an upgrade or an uninstall would meet files in use on Windows.
- **An AppImage's files vanish.** Its mount goes when the app exits, under an orphaned server.
- **macOS quarantines a downloaded `.app` with everything in it.** Files knobas writes itself carry no quarantine
  flag. ADR-0001 rejected a sidecar binary for the neighbouring reason, and this keeps its "extract to home".
- **One place on every platform.** `pg_dump`, `pg_restore`, the tests and adoption keep finding the programs where
  they always were, and an older version stays beside a newer one, which a major upgrade needs for its dump.

## Why not keep the download and harden it

The downloader already retries three times and goes through a proxy named in `HTTPS_PROXY` or in the system's
settings. What is left to fail is a machine with no route to GitHub, and no retry fixes that. Size is the only cost of carrying it, and the rule puts
performance ahead of size.

## Measured

On this Mac, a release bundle on a scratch `HOME`, from launch to `Ready`:

| | launch to `Ready` |
|---|---|
| before, with a network | 13.7 s and 18.7 s |
| before, network cut off | fails after 3.8 s |
| after, network cut off | 1.27, 1.30 and 1.39 s |

The 1.3 s is 0.2 s to bring-up, 0.27 s unpacking 44 MB, 0.6 s for `initdb`, the server's start and `create database`,
and 0.2 s for the 85 migrations and the engines. The network was cut with a dead proxy in the app's environment.

**Windows should land near 10 s**, down from 25. That is the ux10 breakdown less its 15 s of download: 1.2 s to the
profile folder, 1.6 s unpacking 156 MB, 4.7 s `initdb`, 1.5 s to start and migrate. The log now times the unpack,
`initdb` and the server's start, so the next Windows pass reads the split off the log file.

## Not taken: a data directory made at build time

A ready-made data directory in the bundle would replace `initdb`. On the Mac that is 0.6 s. On Windows it is the 4.7 s
that will be the largest part left.

I did not take it. A cluster made on the build machine carries that machine's time zone in its `postgresql.conf`
(the server reads its zone from there, not from the system), one superuser password for every install until
something rewrites it, and one system identifier for all of them. Each is fixable, and together they are a second
way for a cluster to come to exist, which every rule in `embedded.rs` about half-made and unfinished directories
would have to learn. It saves four seconds once per profile.

Two measurements on the PC would say whether to reopen it or do something smaller:

- `initdb` by hand with and without `--no-sync`. If the final sync is most of the 4.7 s, a deferred sync is a smaller
  change than a shipped cluster.
- Launch to the log's `knobas starting` line. Bring-up starts 1.2 s after launch on Windows and 0.2 s here. If the
  second is the WebView2 window, built before bring-up is spawned, the unpack could start ahead of it.

The 85 migrations from scratch cost 0.2 s and the background fills find nothing to fill, so neither is worth a change.

## Not taken: a trimmed archive

*Superseded 2026-11-28 for the GPL and GNU files and the Mac's JIT: see the last section.*

The Windows archive unpacks to 164 MB in 2,973 files, and the server uses perhaps half of it. ICU's data is 32 MB, and
StackBuilder's wxWidgets libraries, the C headers, the import libraries and 24 MB of message catalogues come along
unused. An archive repacked without them would shrink both Windows installers and the 1.6 s unpack. I kept upstream's
bytes: one pinned hash covers what ships, the unpacked tree is the one every test has run on, and a keep-list for
Windows can only be proven on Windows. Worth a ticket once the Windows number is in.

## Moving PostgreSQL to another version

Change `PG_VERSION_REQ` in `knobas-db` and the three lines of `archives.sha256`. A test in `knobas-app` fails while
the two disagree. The next release carries the new archive, and an updated app unpacks it beside the old version on
its first start. A major version still needs the dump and restore ADR-0001 describes.

## Licence

The archive holds PostgreSQL's licence and, on Windows, the third-party licence texts, and unpacks them beside the
programs. `postgresql/README.md` ships next to the archive with the PostgreSQL License in full and a note on OpenSSL.

## What reversing costs

Remove the `resources` entry from `tauri.conf.json` and the fetch and check steps from `release.yml`. The app then
finds no archive and downloads, as before; nothing in a profile changes either way.

## No GPL or GNU file (2026-11-28, #2642)

**Ruled (Björn):** "I do not want gpl/gnu stuff in my codebase." Move it out of the bundle. This overrides *The upstream
archive, as one file* and *Not taken: a trimmed archive* as far as needed.

**What ships now.** `scripts/fetch-postgres.sh` downloads the pinned upstream archive and checks it against
`archives.sha256`, as before. It then repacks it with `scripts/repack-postgres.py`, leaving out every path
`crates/knobas-db/left-out.txt` names, and checks the result against a second pin,
`crates/knobas-app/postgresql/bundled.sha256`. That pin is the SHA-256 of the tar inside the `.tar.gz`, not of the gzip,
because zlib's output differs between builds while the tar can't. The repack keeps upstream's order, names, modes,
owners and times, and its gzip header carries no time or name. Anyone can remake each pinned archive from upstream's
bytes and the list: Python 3.12 (musl) and 3.15 (macOS) produce the same three hashes. `knobas_db::install`'s
extractor reads the same list, so a first start that downloads upstream's archive (`just dev`, the tests) unpacks the
same tree. `scripts/check-bundled-postgres.sh` (and `.ps1`) hashes each installer's copy against `bundled.sha256` and
lists it for any left-out path.

**What is left out:**

| platform | left out | licence | why it can go |
|---|---|---|---|
| macOS, Linux | `bin/psql`, `lib/libreadline*`, readline's notices | GPL-3.0 | knobas never runs psql; nothing else loads readline (Linux's Python `readline` module goes with it) |
| Windows | `bin/psql.exe` | PostgreSQL | not GPL; left out so every platform carries the same programs |
| Linux | `lib/libstdc++.so.6`, `lib/libgcc_s.so.1` | GPL-3.0 with the GCC Runtime Library Exception | the host's load instead: `knobas-app` links `libgcc_s` itself and its WebKitGTK needs `libstdc++` |
| Linux | `lib/libkeyutils.so.1` | LGPL-2.1 | the host's loads instead: libsoup pulls in krb5 and with it libkeyutils wherever WebKitGTK is installed |
| Linux | `lib/libcrypt.so.1`, `lib/libnsl.so.2`, Python's `_crypt` and `nis` modules | LGPL-2.1 | only those two Python modules load them, and knobas runs no PL/Python |
| Windows | `bin/charset-1.dll` (GNU libcharset) | LGPL-2.1 | no program or library in the archive imports it |
| macOS | `lib/libLLVM*`, `lib/llvmjit*`, `lib/bitcode/` | Apache-2.0 | not GPL: the JIT knobas already left out of the unpack (#2632), now out of the `.dmg` too |

The `.deb` and the `.rpm` name the three host libraries (`tauri.conf.json`: `libkeyutils1`, `libstdc++6`, `libgcc-s1`;
the `.rpm` by soname). Ubuntu 24.04 and 26.04 and Fedora 45 have `libstdc++` and `libgcc_s` in their base images, and
`libkeyutils` comes with `libwebkit2gtk-4.1-0` on Ubuntu and is in Fedora's base. `scripts/check-postgres-starts.sh`
now counts on the host for those three beside glibc, and runs its XML query in the server's single-user mode, since no
psql is carried. In bare amd64 containers, with `libkeyutils` installed, the repacked Linux archive ran initdb, the XML
query, a start, pg_dump and a stop on Ubuntu 26.04.1, Ubuntu 24.04.5 and Fedora 45. On 26.04 without `libkeyutils`,
initdb stops on the missing library, which is why the packages name it.

The AppImage names no dependencies, and its own `usr/lib/libkeyutils.so.1` doesn't reach the server: linuxdeploy's
`AppRun` sets no `LD_LIBRARY_PATH` (read in the v3.3.0-rc1 AppImage), and PostgreSQL runs from the unpacked
`~/.theseus/postgresql/<version>`, not from inside the AppImage. So an AppImage host needs the three libraries from its
own distribution. `libstdc++` and `libgcc_s` are in every glibc desktop. `libkeyutils` comes with krb5, which nearly
every desktop has (Fedora's base, Ubuntu's and Debian's GSSAPI libraries, Arch's curl). On a host without it, the first
start fails at initdb naming `libkeyutils.so.1`, and installing the distribution's package fixes it. Not witnessed: an
AppImage start on such a host (merge-manager on Opus, 2026-11-28).

**Sizes:** the Mac archive goes from 88.8 MB to 37.8 MB (most of it the JIT), so the `.dmg` shrinks by about 50 MB.
The Linux archive goes from 40.5 to 38.7 MB, and the Windows one from 48.7 to 48.2 MB.

**What stays, and why:**

- **Windows: `bin/iconv-2.dll`, GNU libiconv, LGPL-2.1.** `postgres.exe` imports `libxml2.dll` at its start, and
  theseus's vcpkg libxml2 imports `iconv-2.dll`. Leaving it out stops the server from starting at all. It is a
  separate DLL the server loads, with its licence text in `dependency-notices/vcpkg/libiconv`. Taking it out means a
  PostgreSQL built with a libxml2 without iconv (libxml2 can use ICU or Windows' code pages): a build of knobas's own.
  *Kept by Björn's ruling of 2026-11-28: see* LGPL libraries knobas keeps *below.*
- **The Linux AppImage carries GTK 3, WebKitGTK, GLib, libsoup, GnuTLS, libgcrypt, GStreamer and the rest of their
  stack**, nearly all LGPL, with some GPL-or-LGPL dual-licensed libraries (nettle, libunistring, libidn2). An AppImage
  exists to carry the libraries a desktop may lack, and Tauri needs GTK and WebKitGTK on Linux. Only dropping the
  AppImage format takes them out, and the AppImage is how a Linux knobas updates itself
  (`2026-11-21-knobas-updates-itself.md`). The `.deb` and the `.rpm` carry none of them: they depend on the
  distribution's packages. *Kept by Björn's ruling of 2026-11-28: see* LGPL libraries knobas keeps *below.*
- **The platform's own:** glibc on Linux, `/usr/lib` and `/System` on macOS (Apple's `libiconv` among them, which
  libxml2 loads), and Windows with its Visual C++ runtime. None ships with knobas.

**Guarded:** `just licences` (`scripts/licence-guard.py`) fails `just check` on a GPL, LGPL or AGPL licence among the
Cargo and npm dependencies, with the exceptions in `scripts/licence-allow.txt`. The bundled PostgreSQL's GPL files are
guarded by `left-out.txt`, the extractor's test `install::tests::no_gpl_file_is_unpacked`, and the release run's bundle
check.

**What reversing costs:** a line taken out of `left-out.txt` and the three hashes in `bundled.sha256` re-pinned.
`scripts/fetch-postgres.sh` prints the new hash when a pin doesn't match.

## LGPL libraries knobas keeps (2026-11-28, #2642)

**Ruled (Björn):** keep both LGPL items above as accepted exceptions, Windows `bin/iconv-2.dll` (GNU libiconv) and the
AppImage's GTK/WebKitGTK stack, provided they ask nothing of knobas's own source. Meet the LGPL's conditions: ship the
licence texts, make the exact source of each library available next to the release, and keep knobas's terms from
forbidding a user to replace those libraries.

**Why knobas's source is unaffected.** The LGPL reaches a program that is a "work that uses the library" only through
the conditions below; it asks for the program's source only when the library is linked into it so that it can't be
swapped. Neither is. `iconv-2.dll` is a separate DLL that PostgreSQL's `libxml2.dll` imports, in a separate server
process that knobas starts, and knobas's own program never loads it. The AppImage's libraries are separate shared
objects in `usr/lib/` that the knobas binary loads dynamically at its start, and each can be swapped by unpacking the
AppImage. knobas links none of them statically and changes none of them.

**What meets the conditions:**

- **Licence texts.** `crates/knobas-app/notices/` holds `LGPL-2.1.txt`, `LGPL-3.0.txt`, `LGPL-2.0.txt` (the Library
  GPL, which a few of the AppImage's packages name) and `GPL-3.0.txt` (LGPL 3 is a set of permissions on top of GPL 3),
  copied from Ubuntu 26.04's `/usr/share/common-licenses`. `tauri.conf.json`'s `bundle.resources` ships the folder in
  every installer: `notices/` beside the executable on Windows, `Contents/Resources/notices/` on macOS,
  `usr/lib/knobas/notices/` in the Linux packages. The PostgreSQL archive still carries libiconv's own copy in
  `dependency-notices/vcpkg/libiconv/copyright`.
- **Source.** `notices/LGPL-SOURCES.md` names each library, its version and its source. libiconv is 1.19 (the DLL's
  `FileVersion`; vcpkg's port at theseus's build date was 1.19), from GNU's
  `https://ftp.gnu.org/pub/gnu/libiconv/libiconv-1.19.tar.gz` (SHA-256 `88dd96a8…c4a19aa6`), with vcpkg's port
  pinned by commit as the recipe. The AppImage's libraries change with every build, so they are listed per release:
  `scripts/lgpl-sources.sh` unpacks the AppImage on the build machine right after `tauri build`, asks dpkg which
  package and version each ELF file under `usr/lib` came from, and prints one row per Ubuntu source package and
  version with its Launchpad page, which keeps the upstream tarball, the Debian diff and the `.dsc` of every version
  Ubuntu published. `release.yml` uploads it as `knobas_<version>_amd64.AppImage.LGPL-SOURCES.md` beside the AppImage.
  Run in an Ubuntu 26.04 container with the runner's `-dev` packages against the 3.3.0-rc1 AppImage, it placed all 146
  files in 75 source packages, 37 of whose `debian/copyright` name the LGPL (WebKitGTK, GTK 3, GLib, libsoup, GnuTLS,
  nettle, libgcrypt, GStreamer and the rest); none was left unplaced.
- **Terms.** knobas ships no licence or end-user terms of its own (the workspace's `license` is `UNLICENSED`, and no
  installer shows terms). `LGPL-SOURCES.md` grants what LGPL 2.1 §6 and LGPL 3 §4 ask: a user may replace any of these
  libraries with a modified version and modify and reverse-engineer knobas as far as needed to debug such a change.
  Whatever terms knobas takes on later must keep that.

**Seen in passing:** the AppImage also carries `libatomic.so.1` (GCC's runtime, GPL-3.0 with the GCC Runtime Library
Exception), copied by linuxdeploy beside the stack. The exception lets it ship with any program, as with `libgcc_s`
and `libstdc++` above, and its source row is in the AppImage's list.

**What reversing costs:** dropping the AppImage format removes the Linux stack and the release step; a PostgreSQL built
by knobas with a libxml2 without iconv removes libiconv. Either way `LGPL-SOURCES.md` loses a section.
