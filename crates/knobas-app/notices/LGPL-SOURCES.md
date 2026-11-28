# LGPL libraries knobas ships, and their source

knobas itself is not under the GNU licences. Two parts of what its installers
carry are libraries under the GNU Lesser General Public License (LGPL), which
knobas loads dynamically and does not link into its own program:

1. **Windows:** GNU libiconv, inside the PostgreSQL that knobas carries.
2. **Linux, the AppImage only:** GTK 3, WebKitGTK and the libraries they need.

The macOS `.dmg`, the Linux `.deb` and the Linux `.rpm` carry neither: the
`.deb` and the `.rpm` use the distribution's own GTK and WebKitGTK.

This folder holds the licence texts: `LGPL-2.1.txt`, `LGPL-3.0.txt`,
`LGPL-2.0.txt` (the GNU Library General Public License, which a few of the
AppImage's libraries name) and `GPL-3.0.txt`, whose terms LGPL 3 builds on.

## Your rights

Nothing in the terms knobas is distributed under limits these libraries'
licences. You may replace any of them with a version of your own, modified or
not, and run knobas with it. You may also modify knobas and reverse-engineer it
as far as you need to change or debug such a replacement.

## Windows: GNU libiconv 1.19

| | |
|---|---|
| file | `bin/iconv-2.dll` in `postgresql-18.6.1-x86_64-pc-windows-msvc.tar.gz` (this installer's `postgresql` folder), unpacked to `%USERPROFILE%\.theseus\postgresql\18.6.1\bin\iconv-2.dll` on knobas's first start |
| version | 1.19 (the DLL's `FileVersion` and `ProductVersion`) |
| licence | LGPL 2.1 or later (`LGPL-2.1.txt`; also `dependency-notices/vcpkg/libiconv/copyright` in the archive) |
| source | <https://ftp.gnu.org/pub/gnu/libiconv/libiconv-1.19.tar.gz>, SHA-256 `88dd96a8c0464eca144fc791ae60cd31cd8ee78321e67397e25fc095c4a19aa6`, with its signature at `libiconv-1.19.tar.gz.sig` |
| build recipe | vcpkg's `libiconv` port 1.19: <https://github.com/microsoft/vcpkg/tree/f6672d8e480ccdecddfad3fd1b838ba369ffe6cd/ports/libiconv>. The archive comes from <https://github.com/theseus-rs/postgresql-binaries/releases/tag/18.6.1>, built with the vcpkg on GitHub's Windows runner; port revision 1 (<https://github.com/microsoft/vcpkg/tree/d208d23cd962bdc2a61cc44f3cc64ed671ddc8bd/ports/libiconv>) changes only the MinGW build |

PostgreSQL's libxml2 imports `iconv-2.dll` when the server starts. To replace
it, build libiconv as `iconv-2.dll` for x64 and put it in place of the one in
`%USERPROFILE%\.theseus\postgresql\18.6.1\bin\` while knobas is closed.

## Linux AppImage: GTK, WebKitGTK and their libraries

The AppImage carries about 150 library files from some 75 Ubuntu source
packages (146 and 75 in 3.3.0-rc1), copied from the packages on the machine
that built it, and they change with every build. So each release lists them
beside the AppImage, as
`knobas_<version>_amd64.AppImage.LGPL-SOURCES.md` on that release's page,
<https://github.com/BFoerschner/knobas/releases>: every file, the Ubuntu
source package and exact version it comes from, and a link to that version's
source on Launchpad. The release build writes the list with
`scripts/lgpl-sources.sh` from knobas's source, run on the build machine
right after the AppImage is made.

To replace a library, unpack the AppImage
(`./knobas_<version>_amd64.AppImage --appimage-extract`), put your build in
place of the file in `squashfs-root/usr/lib/`, and start
`squashfs-root/AppRun`.
