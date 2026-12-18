# Archives made by the real tar programs

One tree, tarred in both forms that hold a path over 100 bytes, by both tars people run. `code_archive`'s tests unpack
them (#2715). `bsdtar-*` is bsdtar 3.5.3 (macOS), `gnutar-*` GNU tar 1.34 (Debian bookworm); the second word is the
`--format`. GNU form carries a long path in an `L` entry and a long link in a `K` one, pax form both in an `x` entry.

The tree is `top/`, with

- `z.txt`, holding `short`
- `Straßen/Überführung/größe-日本.txt`, holding `non-ascii`
- `Straßen/<70 × ü>.txt`, holding `both`: over 100 bytes and not ASCII
- `<60 × d>/<120 × f>.txt`, holding `long`
- `link`, a symlink to the last

each file's word ending in a newline. Made with `COPYFILE_DISABLE=1 tar --format=<form> -cf - top | gzip -9n` under a
UTF-8 locale, with the owner and group ids set to 0.
