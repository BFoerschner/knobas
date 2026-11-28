# Maple Mono 7.9, knobas's build

The face knobas draws code in (2026-11-28, `docs/decisions/2026-11-28-code-is-maple-mono.md`, issue #2639): Maple Mono
7.9 built with Björn's settings frozen into the files, so the face draws them with nothing set but ligatures on. Two
sets of the same four styles: unhinted (`MapleMono-*.woff2`, for screens above 1080p, the picture Björn chose) and
hinted (`MapleMono-Hinted-*.woff2`, for screens at 1080p and below).

- **From:** <https://github.com/subframe7536/maple-font>, tag `v7.9`, commit `4d847729cbfc5b5d8cbae5795fd2348c70112648`,
  built on Björn's Mac on 2026-11-28:
  1. `git clone --depth 1 -b v7.9 https://github.com/subframe7536/maple-font`.
  2. Two changes to its `config.json`, every other key as shipped:
     `"weight_mapping": { "regular": 550 }` and `"feature_freeze"` set to `"enable"` for `cv01`, `cv06`, `cv08`,
     `ss03`, `ss05`, `ss07`, `ss08`, `ss10` and `ss11`.
  3. `uv run --python 3.13 build.py --no-nf --ttf-only --least-styles`, which writes `fonts/TTF` (unhinted) and
     `fonts/TTF-AutoHint` (hinted by ttfautohint 1.8.4).
  4. `patch_ampersand_equal.py` over both folders: with `cv01` and `ss11` both frozen, the build draws `&=` with the
     default ampersand (`ampersand_equal.liga.ss11`) where the stock font with both switches on draws the plain one
     (`ampersand_equal.liga.cv01.ss11`); the script copies that glyph's outline, instructions and metrics over the
     other in each file.
  5. Wrapped in WOFF2 here, on 2026-11-28, with fontTools 4 and Brotli: `fontTools.ttLib.woff2.compress(ttf, woff2)`
     for each file. Unwrapped again, every table is the TTF's but `head`, whose only changes are `checkSumAdjustment`
     and `flags` bit 11 (the WOFF2 spec's "converted losslessly"); every glyph compiles to the same bytes. The `head`
     box stays at y −400 to 1120, which holds the box-drawing bar (`│`, −400 to 1120), so no paint tile cuts it.
- **What the files say:** family `Maple Mono`, fixed pitch, 1000 units an em, an advance of 600 (a column is .6 em),
  x-height 550, cap height 730, `hhea` and typo ascent 1020, descent −300, no gap (a line of 1.32 em). Regular and
  Italic are cut at weight 550 and say weight class 550; Bold and Bold Italic are 700. `fsType` 0: no restriction on
  embedding.
- **The settings frozen in** (the stock font draws the same with `font-weight: 550` and `font-feature-settings: "calt"
  1, "cv01" 1, "cv06" 1, "cv08" 1, "ss03" 1, "ss05" 1, "ss07" 1, "ss08" 1, "ss10" 1, "ss11" 1`): `cv01` plainer `@ $ &
  % Q` and arrows, `cv06` `i` without a bottom bar and `cv08` `r` with one (upright), `ss03` lower-case tags as
  badges, `ss05` a plain backslash in escapes, `ss07` `>>` always joined, `ss08` double-headed and reverse arrows,
  `ss10` `=~` and `!~` as approximately equal and not, `ss11` `|=`, `/=`, `?=` and `&=` joined. With ligatures off the
  upright files still draw `cv01`, `cv06` and `cv08`, the italics `cv01`; the six ligature switches stop drawing.
- **Checked** (issue #2639): 227 lines (Kotlin samples, printable ASCII, every ligature in the font's list, the
  switches' samples) shaped with HarfBuzz and drawn with FreeType at 64 px an em, in the release's variable file at
  550 with the switches and in the built file with nothing set. Unhinted: all 227 the same in all four styles. Hinted:
  203 the same; the other 24 are arrows and rules, because the hinted build drops arrows of any length (Maple's
  README): `<-->`, `>--`, `--<`, `-------`, `=======` and `>=<` stay as typed, and `=>`, `==>`, `<==`, `<=>`, `<==>`,
  `=>=`, `>->`, `<-<`, `|->`, `<-|`, `<=|`, `|=>`, `:=`, `=:`, `:=:` and `=:=` join as one fixed glyph each.
- **Licence:** `OFL.txt`, the repository's licence at the tag: SIL Open Font License 1.1, "Copyright 2022 The Maple Mono
  Project Authors". It names no Reserved Font Name, so a modified copy may keep the name Maple Mono.
- **A rebuild** will not give these checksums: the build stamps its time into each file. The TTFs as built are on
  Björn's Mac in `~/Downloads/maple-mono-knobas-7.9/` (their SHA-256 in issue #2639).

| File | Bytes | SHA-256 |
|---|---|---|
| `MapleMono-Regular.woff2` | 75,984 | `2b3b3f1d24c52d4b80446d42a72f379270fb8fb9ed8c03b8c5f89f154d1cec60` |
| `MapleMono-Italic.woff2` | 85,476 | `cc99f2059f5e312d3d7724a5d29c6041bf5f5d164bfc74f04ba72eeecb0785a9` |
| `MapleMono-Bold.woff2` | 76,268 | `286ad652e998ccf979b9d11410e95e318ed3015264c1fc3caf8be7ca32b626d7` |
| `MapleMono-BoldItalic.woff2` | 85,628 | `6b0ead1d24bcd79f8aa3947201e2d28acccaedf364937f9d5b5abb488d776960` |
| `MapleMono-Hinted-Regular.woff2` | 101,796 | `18cb7bf3d04abcad1eaa35898a52c9ba8d409fd84fd01900846530022c1e01ce` |
| `MapleMono-Hinted-Italic.woff2` | 112,880 | `54679d9a52c9a1ad867cc9f5d705469f3dffde2f14b08ec24a99b925ef9116ef` |
| `MapleMono-Hinted-Bold.woff2` | 102,432 | `68b6008d4dea204ce141d7fe56706e1625b09aa1440f659ff7a52c100a5c7dee` |
| `MapleMono-Hinted-BoldItalic.woff2` | 113,588 | `ac7c4f36710a7c345e21a005bdbf7b2925f876a8cb3ced413f60c22b893202c8` |
| `OFL.txt` | 4,394 | `eb2d28d2e565a0757e3d64e34ebb452e75a0cad87c0ab3faf4e08ba7596de902` |
