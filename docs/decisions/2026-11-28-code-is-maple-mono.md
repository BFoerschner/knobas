# 2026-11-28: Code is knobas's build of Maple Mono 7.9, hinted and unhinted, ligatures on

**Asked (Björn, issue #2639):** Björn picked Maple Mono as the coding font after comparing it with Cascadia Code, Commit
Mono and Ioskeley Mono on a comparison page, at weight 550, its own line height, with ligatures on and nine switches.

- "i meant ligatures on ofcourse"
- "I don't need knobas to know those settings. Just that the supplied font sets them by itself automatically already"
- "bundled and shipped with, made default for code"
- "bundle both versions, with like <=1080p and >1440p or some hint that's what they're for. Maybe even let knobas
  decide which to use at first start of the program."

Amends `2026-11-21-code-is-cascadia-mono.md` and `2026-11-21-fonts-you-can-tune.md` for code's default face, and
supersedes #2516 (spec #2514, 2026-11-26), which had made it Cascadia Code 2009.22 at a line of 1.60: Björn's settings
here name Maple Mono at "the font's own, 1.32 em", so *Joined* is the default line spacing again. #2516's storage
stays: ligatures kept as `off` when off, a newer or older Cascadia kept by its release, `joined` read as Joined. The
Cascadias stay, offered in Settings › Fonts as before. The implementer's rulings on what the issue left open (the
screen threshold, the Mac, what the carry-over moves, the weight knob's note) are on #2639 and in the PR; the
bullets below say what knobas does.

## What was decided

- **Code is Maple Mono 7.9, knobas's build** (`app/src/lib/tf/fonts/maple-mono/`, `SOURCE.md` there for the build,
  the check and every hash). The files carry Björn's settings: weight 550 cut into the regular and italic, `cv01`,
  `cv06`, `cv08`, `ss03`, `ss05`, `ss07`, `ss08`, `ss10` and `ss11` frozen into the glyphs, `&=` patched to draw as the
  stock font draws it with `cv01` and `ss11`. knobas sets nothing but ligatures on. Four static files a set, re-wrapped
  from TTF to WOFF2 (lossless: every glyph the same, the `head` box still −400 to 1120, so no paint tile cuts a box bar).
- **Two sets, named for the screens they suit.** "Maple Mono" (unhinted, "for screens above 1080p", the picture Björn
  chose) and "Maple Mono Hinted" ("for screens at 1080p and below", which joins arrows of fixed lengths only, as
  Maple's README says). Both head Settings › Fonts › Code's *Comes with knobas* rows; picking one keeps the switch.
- **The first start picks the set**: hinted where the screen's short side is 1080 device pixels or fewer
  (`hintingFits`: 1920x1080 at 100 %, 1536x864 at 125 %), unhinted otherwise (1440p and up, every Retina screen), and
  unhinted on any Mac, since macOS draws no TrueType hints. The pick is kept (`knobas.code.release`, absent for
  unhinted), so a later screen does not change it.
- **Ligatures in code is on until turned off.** `knobas.code.ligatures` is `off` when off and absent when on;
  `--mono-ligatures` is `normal` in `css/tokens.css` and `none` when off. Off draws Maple without its ligatures (the
  upright files still draw `cv01`, `cv06` and `cv08`); with a Cascadia, off is Cascadia Mono and on Cascadia Code, as
  before.
- **Size, line and weight.** No `size-adjust`: Maple's lower case at 100 % is .55 em, the bundled Cascadia's at 105 % was
  .544, so code's 100 % stays the size it was. *Joined* rows are Maple's own line, 1.32 (`--code-lh-face`), 17 px at
  13 px where Cascadia drew 16. The regular and italic `@font-face` say 400, the weight they stand for; bold says 700.
  Code's *Text weight* knob draws only in a Cascadia or a chosen font, and Settings says so under it while Maple draws.
- **What a machine keeps** (`fonts.svelte.ts`, `toMaple`, once a machine, marked by `knobas.code.maple`, after the
  2026-11-21 carry-over): the bundled face becomes Maple Mono whatever release or switch was kept, the older Cascadia
  included, set by the screen as above, with ligatures on. A chosen installed face stays chosen with its ligatures as
  they drew (an earlier build's `on` is on, nothing was off). Sizes stay.
- **Stand-ins**: Menlo and Consolas sized to Maple's advance (.6 em) and line (1020 and 300 of 1000), "Maple over
  Menlo" and "Maple over Consolas", in place of the Cascadia ones.

## Bundle

Font files before: 13 files, 1,300,916 bytes. After: 21 files, 2,054,968 bytes (Maple's unhinted set 323,356, hinted
430,696; the TTFs were 1,110,992 and 1,486,824). Loaded at run time: Inter and the one Maple set the machine uses, four files, 323,356 or 430,696 bytes
(Cascadia Mono was 364,192 in two files). The Cascadias and the other set load only when picked.

## Not tested

- Either set in WKWebView or in WebView2 (Chrome 158 headless only, as the issue's own check).
- The hinted set on a Windows screen, which is where hinting shows.
