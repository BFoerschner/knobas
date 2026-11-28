# PostgreSQL, as knobas carries it

knobas keeps its data in a PostgreSQL server of its own. A release installer
holds that server as one file in this folder, `postgresql-<version>.tar.gz`,
and knobas unpacks it into `~/.theseus/postgresql/<version>` the first time it
starts on a machine, so a first start needs no network.

The archive is the build published at
<https://github.com/theseus-rs/postgresql-binaries/releases> for this
platform, less the files knobas leaves out: `psql` and GNU readline, the
other GPL and LGPL libraries in it (on Linux GCC's runtime, libkeyutils,
libxcrypt and libnsl, which the system provides or nothing knobas runs
loads; on Windows libcharset), and the Mac build's JIT. `archives.sha256`
lists the SHA-256 of each platform's upstream archive, which the release
build checks before it repacks it, and `bundled.sha256` the SHA-256 of the
tar inside the archive it carries; the release build refuses either that does
not match. The list of what is left out is `crates/knobas-db/left-out.txt` in
knobas's source, and `scripts/repack-postgres.py` remakes the archive from
upstream's.

## Licenses

PostgreSQL is released under the PostgreSQL License, below. The archive holds
the license texts of everything in it (`COPYRIGHT` and `LICENSE`, and each
bundled library's own in `dependency-notices/`), and they are unpacked beside
the programs. Every platform's build includes OpenSSL 3, which is under the
Apache License 2.0 (<https://www.openssl.org/source/license.html>).

On Windows, the archive's `bin/iconv-2.dll` is GNU libiconv, under the GNU
Lesser General Public License 2.1: the libxml2 that the server loads at its
start imports it, so it cannot be left out. It is a separate library the
server loads, and its license text is in `dependency-notices/vcpkg/libiconv`.
Its version (1.19), a link to its source and how to replace it are in
`LGPL-SOURCES.md` in the `notices` folder beside this one.

    PostgreSQL Database Management System
    (also known as Postgres, formerly known as Postgres95)

    Portions Copyright (c) 1996-2026, PostgreSQL Global Development Group

    Portions Copyright (c) 1994, The Regents of the University of California

    Permission to use, copy, modify, and distribute this software and its
    documentation for any purpose, without fee, and without a written agreement
    is hereby granted, provided that the above copyright notice and this
    paragraph and the following two paragraphs appear in all copies.

    IN NO EVENT SHALL THE UNIVERSITY OF CALIFORNIA BE LIABLE TO ANY PARTY FOR
    DIRECT, INDIRECT, SPECIAL, INCIDENTAL, OR CONSEQUENTIAL DAMAGES, INCLUDING
    LOST PROFITS, ARISING OUT OF THE USE OF THIS SOFTWARE AND ITS
    DOCUMENTATION, EVEN IF THE UNIVERSITY OF CALIFORNIA HAS BEEN ADVISED OF THE
    POSSIBILITY OF SUCH DAMAGE.

    THE UNIVERSITY OF CALIFORNIA SPECIFICALLY DISCLAIMS ANY WARRANTIES,
    INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY
    AND FITNESS FOR A PARTICULAR PURPOSE.  THE SOFTWARE PROVIDED HEREUNDER IS
    ON AN "AS IS" BASIS, AND THE UNIVERSITY OF CALIFORNIA HAS NO OBLIGATIONS TO
    PROVIDE MAINTENANCE, SUPPORT, UPDATES, ENHANCEMENTS, OR MODIFICATIONS.
