# The frame probes

How smooth the app is, measured instead of felt, from the two smoothness reports of PR #2479 (2026-11-11): Windows in
WebView2 with the main thread slowed to stand in for a slower laptop, and the Mac in WKWebView at 120 Hz. Rulings in
`docs/decisions/2026-11-11-smooth-on-slow-laptops.md`.

## The speed targets (Björn, 2026-11-14)

Three throttles, one weight each. On the saved scale database in headless Chrome, with the page's main thread slowed:

| CPU | A page usable after its press | A key's rows drawn | Scrolling |
|---|---|---|---|
| 1x | 100 ms | 100 ms | the display's rate |
| 4x | 200 ms | 200 ms | 55 frames a second, no task over 60 ms |
| 6x, a slow work laptop | 300 ms, drawn | 200 ms | no visible stall: 55 frames a second, no task over 60 ms |

`just open-budget --real`, `just keys-budget --real` and `just frame-budget` run all three by default and hold them
(`budget-open.json`, `budget-keys.json`, `budget.json`); a pass that changes what the app draws runs them. At 6x an open is
held by when it is drawn (`drawnMs`), not only when its first useful frame starts, since a long task after the rows
holds the frame that shows them. The inner pages (`--inner`) run at 1x, 4x and 6x too, each throttle at items of its own
(`inner-items.json`; the 6x set since the inner-6x pass, 2026-11-15); the extremes (`--extremes`) stay at 1x and 4x,
their items living on the live products. Windows runs
the same pages in about twice the Mac's time (the Windows pass, 2026-11-14), so a line met with little room on the Mac
is a line missed on a slow Windows laptop; `docs/decisions/2026-11-14-what-a-page-costs-to-build.md` has the numbers.

### At every window size (the sizes pass, 2026-11-15)

The targets hold at every size a person runs the app at, full screen and at high DPI as much as at the 1440 x 868 the
probes always drew. Every probe that starts its own browser takes `--size WxH@scale`: the page's CSS pixels and the
display's scale (`cdp.mjs`), 1440x868@1 by default. A scale of 1.25 or 1.5 is Windows at 125 % or 150 %, a scale of 2 a
4K screen at 200 % or a Mac's Retina panel, so `1920x1080@2` is a maximised window on a 3840 x 2160 screen at 200 %.

| Budget | Sizes it runs | Throttles |
|---|---|---|
| `just frame-budget`, `just open-budget --real`, `just keys-budget --real` | 1440x868@1 | 1x, 4x, 6x |
| the same, by default after it | `1920x1080@2` (4K at 200 %, the most device pixels) and `2560x1440@1.25` (1440p at 125 %, the most CSS pixels at a fractional scale) | 4x, 6x |

*Monitors*' scroll at 6x on `2560x1440@1.25`, the one red cell of the sizes pass, holds 60 since issue #2508
(`docs/decisions/2026-11-16-a-row-swap-paints-its-own-rows.md`): a row swap moved every row that stayed by a fraction of
a pixel at a fractional scale, and so painted the whole table again. A red cell now is new. When a list's scroll
misses, trace it with `disabled-by-default-devtools.timeline.invalidationTracking` and look at the frames that swap
rows apart from the rest: a swap that draws again more than its own rows (`PaintImage` on the main thread) is rows
that moved, and a frame with no swap that paints at all is something invalidated every frame
(`InvalidateDisplayItemClient` names it).

`--sizes "WxH@s ..."` names others and `--sizes none` runs the default size alone; the inner pages and the extremes run
at 1440x868@1 unless `--sizes` names sizes for them. The lines are the same at every size. `run.mjs`'s scroll records, a
scenario, what grows with the device pixels a window paints: each presented frame's main-thread paint (`Paint`,
`PrePaint`, `Layerize`), raster, compositor thread, GPU main thread and display compositor (`pixels`, `frames.mjs`'s
`pixelWork`), and the page's composited layers and their area in device megapixels (`layers`, from the `LayerTree`
domain). A headless Chrome draws at 60 Hz whatever the size; what a 240 Hz display asks of a frame (4.2 ms) only the
person's own window can show (`docs/decisions/2026-11-15-every-window-size.md`, *Owed on Windows*).

## `just frame-budget`

Builds the app as the probes measure it, serves it on loopback, drives it in a headless Chrome at 1x, 4x and 6x, and
fails when something is over its line in `budget.json` or a box that scrolls has no opaque background:

```sh
just frame-budget                         # the fixture at scale (?fake-ipc&fake-scale), the targets' lists: runs anywhere
just frame-budget --real 5411             # the windowless backend on a saved database (below)
just frame-budget --only monitors,code    # the scenarios whose name holds one of the words
```

**An adapter page's table** (`adapter-table`, spec #2719, #2755): the fixture corpus holds the fixture's yard with 3,000
transfers (`?fake-page=3000`, which `frame-budget.sh` adds to `?fake-scale`), and the case sets the yard's pace to 2 s
(`set_page_pace`) before it scrolls, so reads land during the scroll. Its lines are the lists', and at 4x and 6x no task
over 60 ms is the line that the reads landing hold. With the pace at *press* the same scroll measures the table alone.
The fixture's only: the saved database's yard holds the last half hour, about 150 rows.

**A transfer's page and a picked table** (`adapter-trace`, `adapter-picked`, spec #2784, #2806). `adapter-trace` opens
the yard's failed transfer on its *Trace* tab and scrolls it: the page head with its steps bar, then a timeline of 500
entries, a timeline's most (`?fake-page-trace=500`, which `frame-budget.sh` adds: each step's heading gets entries under
it, each with two changes (#2860), and the steps and how the transfer came to rest stay the fixture's). The list draws
its first 60 entries in the frame it lands and 60 more on each frame after, so the case waits for the rest. The address reads again every 2 s at its own pace, so reads land
during the scroll. `adapter-picked` is `adapter-table` with three rows' boxes ticked and the bulk bar drawn over the
header (#2799, #2800): a table that draws boxes keeps its header sticky, and new rows wait while anything is picked.
Both hold `adapter-table`'s lines and are the fixture's only: the fixture's own traces hold a handful of entries.

**A long transfer's *Variables*** (`adapter-values-*`, spec #2857, #2868) opens the yard's transfer of 527 trace entries
over 130 passes of a loop (`LONG`, `rail-89806245`), whose block holds the newest 500, so 125 pass columns.
`adapter-values-grid` scrolls the grid sideways (`sideways` in `run.mjs`, from script alone), `adapter-values-at-step` the
side of *At a step*, `adapter-values-changes` the page under *Changes* with every step open, and `adapter-values-steps`
the page under *Step by step*. The fixture fixes *Step by step* (#2942), so the first three load the app with
`?fake-page-views` (a case's `params`), which takes the block's fixed view off its answers, the fixture's and the real
backend's alike. Their lines are `adapter-table`'s, and they are the fixture's only.

**A transfer's message** (`adapter-messages`, spec #2838, #2853) opens the yard's first transfer on its *Messages* tab
with its invoice picked, and scrolls what the viewer draws: the XML view's source lines, its own box beside the list
of messages. At scale the invoice holds 2,000 lines of goods after its attachment (`?fake-page-message=2000`, which
`frame-budget.sh` adds; about 190 KB), where the fixture's own is 710 bytes. The address reads again at its own pace
during the scroll, and the viewer reads nothing again for it. Its lines are `adapter-table`'s, and it misses them at 4x
and 6x (issue #2887), so the default run leaves it out, and says so, until that is fixed: a run that always fails hides
the next miss. `just frame-budget --only adapter-messages` runs it. The same XML on the Code page misses them too: 49
and 50 fps at 4x, 36 and 37 at 6x, in two runs on 2026-12-10. The tab ran at 44 and 50, and at 32 and 43, in the same
ABBA order, but in a layout #2891 changes, so its numbers are taken again after that.

**Typing in a form of 40 fields** (`adapter-form`, spec #2870, #2878) is a `type` case, the fixture's only. At scale each
lane's *Settings* form holds 40 fields (`?fake-form=40`, which `frame-budget.sh` adds): the lane's own, then a text
field a bay, `Bay 1` on, each naming the crane that works it. The cranes move on every 2 s and the tab is read
at that pace, where it reads every minute otherwise, so a watch read lands on every field while a field holds unsaved
input. The case empties *Bay 20* (an edit) and types 32 letters into it, a key every 120 ms. Two or three reads land
in that time, the typed field's own change named beside it (*Now crane … on the source*). Its lines are Björn's key
targets for the slowest key, 100, 200 and 200 ms. `reads` (the `page_view` reads that landed while typing) must be at
least one, and `landed` (that change named) must hold: a run where no read landed measured nothing of them. A read
that lands between two keys is in no key's time, so `gapMax`, the worst gap between frames over the typing, is held to
the same targets: a key pressed at its start waited that long. The fixture's own form is `"form_fields": 40` in its
config (`lane_settings::widen`), which the keys budget types into.

It prints the table it checked and leaves the run, the scrollers and `budget.md` in the folder it names. The lines are
what the branch measured on the Mac (M2 Pro) with margin; a slower machine reads higher, so read a failure against the
line's measure, then measure the same commit before the change to see what the change cost.

**The build** is `KNOBAS_PERF=1 testenv/ui-checks/build-app.sh`: a development build, so `?fake-ipc` is there, with
Svelte compiled and its runtime resolved as the release's (`vite.config.ts`). Svelte's development mode records a stack
trace on every state write, which made the measured app's filter keys several times dearer than the shipped one's.

**A sidebar's drag** (`run.mjs --kinds drag`, the `drag-` cases; the sidebar-resize pass, 2026-11-16,
`docs/decisions/2026-11-16-every-sidebar-drags.md`): the edge of each busy page's sidebar (`TfSideEdge`) held with real
mouse events, a move every 4.2 ms as a 239 Hz pointer sends them, out 220 px and back twice in 2.4 s, then let go. It
reports the drag's frame rate, its worst frame gap, whether the drag tripped the ghost (`side-pace.ts`: a page that
cannot lay itself out at a frame's pace) and the rate from the trip on. The real lines hold no trip at 1x and 55 fps
with no gap over 60 ms at 4x and 6x. The moves are sent without waiting on each answer, since the protocol answers a
move once the page has handled it. `drag-fixture-compare` and `drag-fixture-compare-files` run on the fixture only
(`--app '...?fake-ipc#/inbox' --only drag-fixture`): the saved database's repositories hold one branch. `--attach` with
`--size` sets the attached page's size, so the cases run as well in a headless Chrome on another machine reached over
an SSH tunnel.

## The pieces

| File | Does |
|---|---|
| `run.mjs` | the scenarios: `scroll` (a script-driven scroll at 3,000 px/s for 4 s, under a trace), `wheel` (a wheel scroll the browser synthesizes), `type` (a filter typed a key every 120 ms) and `nav` (each page switch, first visit and return), at each `--throttle` |
| `probe.js` | the page half: every frame, the time from its callback to the end of its rendering (`frame work`), script by kind, long animation frames, event timings, IPC |
| `frames.mjs` | the trace readers: what reached the display (the compositor's frame reporters), how many elements each style pass computed, the main thread's time by kind, its longest tasks |
| `budget.mjs`, `budget.json` | the lines, per corpus (`fake`, `real`), and the check |
| `long.mjs` | the long-run probe (the monitors-builds pass, 2026-11-12): Monitors left open while every source's run ends every `--every` seconds, then kept hidden behind the Inbox; main-thread time a minute, the longest task, a small read's wait, DOM, listener and heap growth, and a hover's cost at 1x and 4x, against `budget.json`'s `long` lines. `--attach` joins a running app (knobas's own WebView2), whose own syncs end its runs: an emit from the page (`plugin:event|emit`) froze the app's window for good |
| `scrollers.mjs` | every box that scrolls on the app's pages, light and dark, with its own background and the colour under it; `--strict` fails on a transparent one, on a fixed or absolute layer over one where it draws nothing, and on a list whose wheel is hit-tested on the main thread (*A layer over a list*, below) |
| `colour.mjs` | a computed CSS colour as `[r, g, b, alpha]` in whatever space Chromium writes it (`rgb()`, `color(srgb …)`, `oklab()`), for `scrollers.mjs`'s question whether a box paints |
| `invalidations.mjs` | why a scroll restyles what it does, from Chromium's own invalidation records: for a rule that restyles far more than the rows that changed |
| `profile.mjs` | a CPU profile of one moment (`--setup`, then `--act`), by function, for a slow key or page switch the frame probe names only by its task |
| `moment.mjs` | the same moment under a Chrome trace (the inner-6x pass, 2026-11-15): each long task after `--act` split into script, style, layout and paint, and each style or layout pass in it with its elements or objects and, where script forced it, the frame that did. A profile's "(program)" is this |
| `serve.mjs` | serves a built app on 127.0.0.1 where there is no Python (Windows) |
| `cdp.mjs` | the DevTools-protocol client: `launch()` a headless Chrome of its own, or `attach(port)` to one listening; every wait has a deadline and each case runs under `runCase()` (*No probe waits for good*, below) |
| `frame-budget.sh` | what `just frame-budget` runs |
| `open.mjs`, `open-probe.js` | how long a press takes to show a page's content, first visit to after a sync (below) |
| `budget-open.json`, `open-budget.sh` | the opens' lines and what `just open-budget` runs (`--inner`, `--forge`: below) |
| `fixture-page.mjs`, `perf-estate.mjs` | what the budgets load into their copy of the saved home before they measure: the fixture's page (*Opening a page*) and the asset tree (*The perf estate*) |
| `open-cold.sh` | Recent's first open on a cold start, a fresh backend each round (`just open-cold`, *Opening a page*, below) |
| `inner-items.json`, `slow-forge.mjs` | the inner pages' items per throttle, and the proxy that slows the forge (below) |
| `extremes.mjs`, `extremes-items.json` | the extremes an `--extremes` run seeds, syncs, presses and removes (*The extremes*, below) |
| `big-folders.mjs`, `folders.mjs` | the big folders an `--inner` run makes, presses and removes, and one folder's press broken down (*Big folders*, below) |
| `syncing.mjs`, `lane-probe.mjs` | one source kept syncing for a run's length, and the felt waits a sync can hold timed at the backend per adapter (*With a sync running*, below) |
| `passwords.mjs` | the Passwords page's lines (ADR-0056, the design's section 28) over the dev fake at `?pw-scale=<n>`: first open, return, folder presses, a filter keystroke, `↓` held through 600 rows, the tree's folds opened and scrolled, at 1x, 4x and 6x, over the probes' build (`KNOBAS_PERF=1 testenv/ui-checks/build-app.sh`) |
| `docs-blocks.mjs` | a Docs page's XML, JSON and schema blocks (D1) over the dev fake's *EDI message formats*: the page's opens, *Schema*, *XML view* and *JSON view* (first in a session too), a declaration in place, keys and a caret inside a block, and the file viewer opening PAY-228's `junit.xml` and folding, at 1x and 6x, over the probes' build |
| `monitors.mjs`, `budget-monitors.json`, `monitors-budget.sh` | Monitors' moments against a 239 Hz frame, and the lines (*Monitors at 239 Hz*, below) |
| `keys.mjs`, `budget-keys.json`, `keys-budget.sh` | how long a key that keeps most of a page takes to draw the rows it asks for, the lines, and what `just keys-budget` runs (below) |
| `long-transfer.mjs` | the key of the yard's transfer of 527 trace entries on a real backend, and the pick of a view of its *Variables* (*Opening a page*, below) |
| `card-drag.mjs` | a pickup, a drop and the carry's keys on the ticket board, with real mouse and key input, to the frame that shows them (ADR-0054), on boards of 20, about 40, 87, about 90 to 180 and about 220 cards (`--cases`, the probe's header); `--attach <port>` drives a page already open (knobas's own WebView2 window, its size kept unless `--size` is given), `--hz <n>` glides at a display's rate (a move every 1000/n ms) instead of eight moves 16 ms apart, `--trace <prefix>` traces the first two rounds of each case; its lines are `budget-keys.json`'s `drag` |
| `soak.mjs`, `soak.sh`, `soak-repo.sh` | a repository's Code page browsed for a long while, then every other page, with what grows counted; what `just soak` runs and the repository it browses (*The soak*, below) |
| `git-starts.mjs`, `git-shim/git`, `git-starts.sh` | how many `git` processes a press at a cloned repository starts, the counting `git` the backend runs under, and what `just git-starts` runs (*Starts of git*, below) |
| `folder-render.mjs` | folder renderers' pages and presses (ADR-0044): a repository's landing with its folders' glyphs, a folder's render opened from its row and on return with its drawing kept, *Run again*, Settings › Renderers and a folder renderer's page, over the built app under `?fake-ipc&fake-folder-render`, five times a case at each throttle, against the page and press lines (`--machine pc` for the PC's whole lines) |
| `zoom.mjs` | a zoom step (⌘= with the window's viewport and device scale set as the webview's zoom sets them) on Tickets, Code, Builds and Docs at each throttle and level: from the key to the end of its first frame, that frame's work and the longest animation frame; and a scroll at the scale Chrome was started at, with the rows that moved. A device-scale override does not move Chrome's layout grid, so a level's scroll is measured with Chrome started at the product (`--size 2327x1309@1.375 --levels 1`); `docs/decisions/2026-11-16-zoom-is-the-window-s.md` |
| `fonts.mjs` | Settings › Fonts: a role's size stepped by → on its slider as real input, from the key to its frame; the page with the longest list shown again at the new size against the same return at 100 %, and the rows that moved; and its list scrolled at both sizes, at each throttle (`docs/decisions/2026-11-18-every-face-is-yours.md`) |
| `first-paint.mjs` | The first window: cold loads of a built app with the cache off, at each throttle; the first contentful paint, the shell's first frame with its words, when every face it asked for has landed, whether the interface's face was in that first frame, and the layout shifts after the first paint (a face landing late shows there). `node testenv/perf/first-paint.mjs --app <url> --out <file.json> [--size WxH@s] [--throttle 1,4,6] [--runs 5]` (`docs/decisions/2026-11-20-the-faces-knobas-brings.md`) |
| `theme-switch.mjs` | A theme switch and the first paint (ADR-0055): on the Tickets board, a repository's page and a pull request's files of the fixture, the time from a window slot changing (every property `themes.svelte.ts` writes for Dracula, in one task) to the end of the frame that draws it, beside the light and dark toggle on the same page; the layouts its colours cost to the end of their frame (none is the rule), and the diagrams' redraw it sets off, followed to its frames' loads (frames, layouts, ms; no layout where no diagram stands, no box moved and no shift where one does), the toggle's the same way, and the first draw in a new palette apart; then cold loads with Dracula kept, and the page colour of the first frame. The line: a slot change costs no more than the toggle plus 10 %, with the layout rules above (Fable's ruling of 2026-11-23). `node testenv/perf/theme-switch.mjs --app <url> --out <file.json> [--size WxH@s] [--throttle 1,4,6] [--runs 7] [--attach <port>]` (`--attach`: an already-open page such as knobas's WebView2 window, its size kept unless `--size` is given) (`docs/decisions/2026-11-21-a-theme-colours-the-whole-window.md`) |
| `theme-picker.mjs` | The Theme editor's colour picker dragged (ADR-0055, the themes decisions' risk 9): on a copy of the theme the window draws, one row's `<input type="color">`, found by its swatch's name (`--swatch`, Page by default: the heaviest drag and the gated case, Fable's ruling of 2026-11-24; a name not found fails), gets an `input` event with a new value `--hz` times a second for `--seconds` (what the system's picker sends the page; the popup itself is out of a page's reach, and Björn's PC is never pressed by position), each timed to the end of the frame that paints it, and every frame's length from the first pick to the last pick's paint; then the drag's end as Chromium sends it (a `change` in a task of its own), timed to its paint. Lines: a pick and the end painted within the key line (100 / 100 / 200 ms at 1x / 4x / 6x), no drag frame over 34 ms at 4x. Every pick is queued at its own time from the start, as the picker's messages queue. `--profile` puts the first rate's drag under the CPU profiler and prints the functions with the most self time. `node testenv/perf/theme-picker.mjs --app <url> --out <file.json> [--throttle 1,4,6] [--hz 170] [--seconds 2] [--size WxH@s] [--attach <port>] [--profile] [--swatch Page]` |
| `runs-read.mjs` | *Mark as read* on a failed run's row and back, and *All pipelines*' *Mark all as read*, the filter bar's (#2575: drawn when the rail and the top bar say no number and no listed run has a dot, then said by its toast after the backend's write) and its *Undo*, as real presses at each throttle against the windowless backend (`docs/decisions/2026-11-17-mark-builds-as-read.md`); the marks are put back as found |
| `wk/` | WKWebView, which has no DevTools protocol: below |
| `win/` | the guard and display helpers for a run on a person's Windows PC |

## No probe waits for good (the probe-watchdog pass, 2026-11-18)

`keys.mjs` hung for 27 minutes in the ux18 gate at 1920x1080@2: the page drawn and idle, a DevTools call that never
answered, and no deadline on it. Now every wait in `cdp.mjs` has one, at `LIMITS` (each far past the slowest healthy
run, 6x at 5120x1440@2 on the scale database):

| Wait | Limit | Why that long |
|---|---|---|
| a DevTools command | 30 s | answered in milliseconds; a throttled renderer acks input within a second or two |
| a trace's end, a screenshot, a heap collection, a profile's stop, a synthesized scroll | 120 s | they do the work before they answer |
| an awaited evaluate (`js()`) | its own `timeout` (180 s by default) + 15 s | the probes' in-page waits give up after 20 s; an expanded board's setup takes up to a minute |
| an event (`once`, a page's load) | 60 s | the app loads in under 10 s at 6x |
| the debug port's page list and the socket's opening | 15 s | a local socket opens in milliseconds |
| a launched Chrome's debug port | 30 s | Chrome writes it within a second |
| a probe's `fetch` (the backend's `/invoke`) | 120 s | a cold scale-database read takes seconds; `sync_now` only starts a sync |
| a case, setup and every press (`runCase`) | 10 min (a soak's lap 20) | the longest case, an open with every section toured at 6x, takes about two |

A socket that closes fails every call still waiting at once, and a stall's error names the probe, the size, the
throttle, the case and the call (`keys.mjs 1920x1080@2 4x tickets-letter: Page.loadEventFired did not come in 60000
ms`). A stalled case is tried once more on a fresh page, the old one closed (in a fresh Chrome when the one the probe
launched died), with the calls that set the page up made again (domains, emulation, scripts for every document); a
second stall makes it failed-to-run: `FAILED TO RUN ...` in the log, `failedToRun` in the JSON, over its line in every
check, and the probe goes on with the next case. Calls from the attempt that was given up fail from then on, so it
cannot act on the fresh page, and so does every later call of an attempt that stalled, so a probe that catches the
error and goes on cannot wait out each deadline in turn. A soak's lap is not tried again (a fresh page would not read
what the session grew): the soak ends failed-to-run. `compare.mjs` keeps its own way, a fresh Chrome for the next step.
`KNOBAS_PERF_WATCHDOG_SCALE` multiplies every limit.

## A layer over a list (the ux24 pass, 2026-11-20)

Twice in one release a layer that drew nothing took a list's scroll off the compositor in WebView2: the open chip's
layer, fixed over the whole window (`8ab2aed9`), and the asset tree's wire layer, absolute over the whole tree
(`cfd8cd01`), both `pointer-events: none`. Chromium then posts each wheel notch's hit test to the main thread, and the
list moves at the main thread's pace (the board at 29 fps at CPU 6x). `frame-budget` caught neither: its `scroll` cases
set `scrollTop` from script, which hit-tests nothing, and `run.mjs`'s `wheel` is one synthesized gesture with one hit
test at its start, after which the compositor scrolls. A mouse wheel begins a scroll at each notch.

`scrollers.mjs` (run by `frame-budget`, `--strict`) now checks it two ways at every stop, the light pass only:

- **`layers()`**, in the DOM: each fixed or absolute element over a box that scrolls, on a 12 x 12 grid of the box,
  let take presses for the question alone and asked whether it is above the list there and draws anything there (its
  background, border, shadow, an SVG shape, its text). Seven bare points of 144 fail (`LAYER OVER A LIST`).
- **`wheels`**, in Chromium itself: a real wheel notch (`Input.dispatchMouseEvent`) at five points of each list under a
  trace of the `input` category, and every `PostingHitTestToMainThread` by the list and point it came from
  (`MAIN-THREAD HIT TEST`). `--no-wheels` skips it.

`frame-budget` runs it on the fixture with `?fake-assets=300`, so the tree has a long column (the bulk rack). With each
fix reverted, both checks fail it in headless Chrome on the Mac: the chip's layer over the board (all five points of
`.tf-cols` and a `.tf-vlist`) and the long column; the wire layer over the column. The head passes. The DOM check also
names the chip's layer over Inbox and Builds, whose wheels Chromium still hit-tests on the compositor (as WebView2 did:
the ux21 pass saw those on the compositor with the layer there); it fails them anyway, since nothing guarantees which
lists an engine spares.

Whether a layer draws is read from its computed colours, and Chromium writes a `color-mix()` in the space it mixed in:
`color(srgb r g b / a)` or `oklab(L a b / a)`, not `rgba()`. Since app themes step 1 (`e5e1f432`) every scrim is a
`color-mix()` of `--scrim`, and a reader of `rgb()` alone took the open launcher's dimmed window for a layer that draws
nothing over the page under it (the ux30 end gate, 2026-11-23: `div.tf-modal` over `main.tf-main`, `.tf-vlist` and the
board; v3.2.9-ux29 the same). The scrim draws over the whole window and takes the wheel itself, so no list under it is
wheeled. `colour.mjs` reads any space's alpha (`test/colour.test.mjs`).

## What the numbers mean

- **rAF fps, dropped**: the page's own `requestAnimationFrame` rate, counted against the display's interval (60 Hz in
  headless Chrome, 240 on Björn's PC).
- **frame work**: from a frame's callback to the end of its rendering on the main thread. Under 4x it is four times the
  script and style a frame does.
- **elements a style pass**: how many elements one style recalculation computed, from the trace. A row entering a
  list should restyle that row: 566 on Monitors at the branch's head, 3,543 before.
- **longest task**: the main thread's longest task in the window, ms.
- **moved fps** (wheel): the pictures a second in which the list was somewhere new, from the compositor's frame
  reporters, and which thread scrolled. Headless Chrome on the Mac scrolls every list on the compositor, since macOS
  keeps no LCD text; Windows at 100% or 125% scale scrolls a transparent box on the main thread. So the compositor's
  side needs Windows (below), and the main thread's side shows anywhere.
- **keys to paint**: from each synthetic input event to the frame that draws it.
- **switch ms**: a page switch's first frame or its longest frame after, whichever is longer.
- **throttle Nx**: `Emulation.setCPUThrottlingRate`, the page's main thread only; not the compositor, raster or GPU.
- **size WxH@s** (`--size`): the page's CSS pixels and device scale; a probe's results name it (`size`).
- **a frame's paint, raster, compositor, gpu, viz** (scroll, `pixels`): those threads' task time over the scroll
  divided by the frames presented, ms. Headless Chrome on the Mac rasters on the GPU process, so raster's cost shows
  under `gpu` more than under `raster`.
- **layers, Mpx** (scroll, `layers`): composited layers that draw, and their bounds' area in device megapixels; a
  scroller's contents layer is its whole height, of which the compositor rasters only the tiles near the view.

## Opening a page: `just open-budget`

How long a press takes to show a page's content, from the instant-open pass of PR #2479 (2026-11-12, rulings in
`docs/decisions/2026-11-12-opening-a-page-draws-what-the-mirror-holds.md`). `open.mjs` presses each place's nav
entry or row with real input over the DevTools protocol, at each throttle, in four rounds:

| Round | What it is |
|---|---|
| `first` | the first press after the app started and was up 6 s (`--first-after`) |
| `return` | left for one other page, pressed again |
| `late` | left for every other section first, so the kept pages have turned over |
| `synced` | left, every source ends a run that changed something (`?fake-hooks`'s `__fake.emit`), pressed again |

For each it records, in the page (`open-probe.js`): the first frame after the press, the first frame in which the
place's own rows are drawn and nothing in the shown page waits (no skeleton, nothing `aria-busy`), the page's DOM
quiet 700 ms after that, the rows that moved or went after that first useful frame, every IPC call between the press
and settled with when it started and ended, and the long tasks. `--check budget-open.json --lines real` fails a place
whose useful time or settling is over its line, or whose rows moved.

```sh
cp -cR <saved home> "$TMPDIR/home"            # as *On a real database* above, the secrets moved out
HOME="$TMPDIR/home" cargo run --release -p knobas-app --features test-util --example headless_ipc -- \
  --data-dir "$TMPDIR/home/Library/Application Support/dev.knobas.desktop" --port 5411 --timings "$TMPDIR/ipc.jsonl"
just open-budget --real 5411
curl -X POST http://127.0.0.1:5411/quit
```

The run itself loads what the saved home lacks into the copy: the fixture's page (*An adapter page*, below) and the perf
estate (*The perf estate*, under *On a real database*, which also has the whole run step by step).

Every place above reloads the page on a backend that has been up for minutes, which no start of the app does: its
bring-up work (the fills, the picker's names, the sync engine's first runs) has long ended. `just open-cold --backend
<release headless_ipc> --home <a copy of the saved home>` starts the backend afresh each round, loads the page the moment
it answers and presses Recent as soon as the nav draws (`builds-recent-start`, at 1x unless `--throttle` says otherwise),
so Recent's first read meets the start-up reads and whatever bring-up left running (#2569b).

**A start with live sources syncing (`--live`, #2612).** The saved home syncs nothing by itself, so the place above
never met a sync. `--live` adds two sources to the copy, `perf-gitea` (the seeded owner on the local Gitea) and
`perf-teamcity` (the local TeamCity), from this checkout's `testenv/seed-state.json`, each at its adapter's shortest
interval (60 s and 20 s), and waits for their first syncs before the rounds; their credentials go in the copy's
`dev-secrets.json`, which a `test-util` backend reads as a debug build does. Each round's start then finds them due:
the scheduler starts them 2 s after the backend comes up, and each round waits for them to end before it quits.
`--after <s>` loads the page that long after the backend answers, so Recent's first read lands inside the runs.
Each round prints Recent's first read as the backend saw it: when it arrived, its time there, how many of the app
pool's five connections were idle as it arrived (the `--timings` line's `pool_idle`), and which runs were in flight.
Bring the products up first (`just live-up teamcity` starts Gitea too; `just live-down teamcity` afterwards, which
frees the JVM lock), and compare with the same rounds without `--live`:

```sh
cp -cR <saved home> "$TMPDIR/home-live"        # the secrets may stay: the saved sources never come due
just open-cold --backend <release headless_ipc> --home "$TMPDIR/home-live" --live --after 2.5 --rounds 8
just open-cold --backend <release headless_ipc> --home <another copy> --after 2.5 --rounds 8      # the idle start
```

The local products sync in moments (TeamCity about 0.1 s, the Gitea owner about 2 s when due), far less than a
person's sources at Björn's scale. The first measurement with it (2026-11-28) is on #2612.

`--timings` makes the windowless backend append one line a command (its name, its arguments, when it arrived and
left, the backend's time on it, the answer's bytes), which splits an open into what the backend spent and what the
page did, and how many of the app pool's connections were idle as the command arrived. The places are the saved
scale database's (`SCLENG`, a TeamCity pipeline); there is no fixture run. Two things differ from the app: a headless Chrome sends at most six requests to the backend at once, where Tauri's IPC
has no such limit, and the backend is the example's mock runtime, whose answers are the app's.

**An adapter page** (`adapter-page`, `adapter-row`, spec #2719, #2755). The saved scale database holds no adapter, so the
nav pages' run installs one into the backend's copy first. `testenv/perf/fixture-page.mjs --port <port>` stages the
built fixture (`testenv/fixture-sources.sh --stage`), installs it through the backend's own `install_adapter` (a local
manifest path is an origin as a URL is), adds the source `perf-yard` with its yard on and a ten-year interval, and syncs
it once. Run again on the same copy, it installs and adds nothing twice. `open-budget.sh` runs it after
`just wasm-fixture`, so `just open-budget --real <port>` needs nothing more. A backend started by hand on a clone can
take it the same way. `adapter-page` presses the page's nav entry (the copy's one source of it, `perf-yard`), useful once
its table's rows are drawn; `adapter-row` presses a row, a transfer's address. The yard moves with the wall clock, a
transfer every 20 s in its busiest lane, so a round's read often brings rows the held read or the mirror's draw lacked.
They join at the table's top at once, since nobody points at it (ADR-0067, #2745). The place names its table's body
(`joins`), and a row there pushed down by whole rows, with the body where it was and the rows' order kept, has `joined`
rather than moved (#2767). Any other move of a row is `moved`, and fails. `adapter-trace` (#2806) presses the *Trace* tab
of the address the first row opens (pressed once before the rounds), useful once the timeline's first entry is drawn, not one of the log panel's on *Overview* (#2868);
*Overview* shows the address again before the return. The mirror keeps no trace, so the first press waits for one read
of the source, as the return waits for `page_held`'s answer: one round trip either way. The backend answers the first
read of a *Trace* address as fast as the watch's later reads: a median of 3.9 ms against 3.7, over 34 presses at load 3
to 9 (#2815). On those runs the first press held its lines in five runs of six (4x 72 to 122 ms, 6x drawn 109 to 147).
The other run took 462 ms at 4x in a busy moment: its reads went out 134 ms after the press (21 to 42 on the other runs)
and the backend took four to five times its median to answer them. `adapter-page` went over at 4x in both runs that
pressed it beside this place. That was not spec #2784's yard work (#2816): see *Comparing two fronts* below. At load 12
or more each read took 30 to 190 ms and the 1x first press went over, while `adapter-row`, which draws from the row with
no read, held (#2806). Before taking such a miss for the page's, compare the first `page_view` in `--timings` with the
ticks around it: when they cost the same, the time is the machine's.

**A failed transfer's Overview** (`adapter-problem`, spec #2784, story 79, #2817) starts on the yard narrowed to
*Failed* (`?state=failed`) and presses its first row, useful once the *Overview*'s problem block (`.tf-problem`) is
drawn: the step it failed at, the fixture's words for why, how many others of its lane stopped there, and *Retry…*. It
measures the page where the problem block is drawn, which `adapter-row` passes by, since it is useful at the head's
title. One transfer in twelve fails, so the yard always holds a few. The return goes back by the narrowed yard's address
(`backGo`), so it presses a failed row again. It holds the yard's lines.

**A transfer's messages** (`adapter-messages`, spec #2838, #2853) presses the *Messages* tab of the address the first
row opens (pressed once before the rounds), useful once the first message is read and the viewer beside the list says
what it is: the viewer neither reading nor running a chain, and something drawn under its header. That message is a gzip,
so what is drawn is its offer and that a binary file is not drawn. `adapter-message-xml` presses the invoice's row in
*Overview*'s short list instead, which opens the tab on it, and is useful once the XML view shows its lines. The list
comes with the address's read; a message's bytes are read live on the first press, through the fixture's `loose-bytes`,
and the return meets them kept (#2844). `adapter-messages` misses its line in some runs, as `adapter-trace` does (issue
#2890, which has the numbers; those of *Messages* were taken in a layout #2891 changes, and are taken again after it). A
front from before spec #2838 misses on `adapter-trace` too, and its presses take as long. No more is installed for these
than for the yard: `fixture-page.mjs` stages the fixture's current build, which is the one that names messages (1.13.0
and on), so every transfer of `perf-yard` has its *Messages* tab on the saved database's copy. Their lines are the yard's.

**A long transfer** (`adapter-long-trace`, `adapter-long-tick`, `adapter-values-*`, spec #2857, #2868) starts on the
*Overview* of the newest transfer of `perf-yard` with 527 trace entries over 130 passes that has come to rest
(`long-transfer.mjs` reckons its key from the clock, as the fixture does), and presses its *Trace* tab, a tick in the
middle of its steps bar (`?entry=272`, useful once that entry is drawn and marked), or its *Variables* tab in one of the
four views. `adapter-values-steps` opens the view the fixture fixes; the other three load the app with `?fake-page-views`
and pick their view on the backend first (`view`, kept for the page as a reader's pick is). Their lines are the yard's.

**Why an open took what it took** (#2775). `--trace <dir>` on `open-budget.sh` or `open.mjs` records the heap and
`localStorage` before every press (`heap` in the results, and on each line), and runs the rounds of the places
`--trace-places` names (every place without it) under a Chrome trace with V8's and Blink's GC events, one file a round
(`<size>-<rate>x-<place>-<round>.json`, which DevTools opens), marked `open:press`, `open:useful` and `open:drawn` at the
probe's times. `--trace-cpu` samples the JavaScript too, which slows the open. `node testenv/perf/trace-open.mjs
<trace>...` prints, from the press to the drawn frame, the main thread's busy time by kind (script, style, layout,
paint, GC), every GC with the heap before and after, and each task of 10 ms or more with what it holds.

**Comparing two fronts** (#2816). Build `main`'s front from a `git archive` with the worktree's `node_modules` linked,
run both against one backend, and alternate them in ABBA order. If every round runs main first, anything that rises or
falls over the run counts against the later side. #2815's review saw the spec's front take about 40 ms more than
`main`'s on the yard's first press at 4x, over three rounds, each with main first. #2816 could not reproduce it. In
alternated ABBA runs at load 2 to 5, four a side, the two fronts' means came within 11 ms of each other on both backends
(the head's number first). On `be8b53fec`, the backend #2815 used, with its throttles `1,4,6`: 4x first useful 132
against 139 ms, 6x drawn 230 against 219. On `7a74f865f`, with throttles `4,6`: 186 against 185, and 267 against 261.
With `--throttle 20` the two overlapped (first useful 732 to 952 ms against 664 to 911), and at that rate the 10 ms of
extra work at 1x that a 40 ms gap at 4x means would add 200 ms. The CPU profile put the yard's table at 21.3 ms against
21.6 at 4x, and none of the spec's new code took more than 0.2 ms. Compare runs that use the same `--throttle` list: a
4x first press that opens its run came about 35 ms later than one that follows a 1x round, on both fronts. Below load 5
the same front's 4x first press still spread over 50 ms. At load 6 or more, main alone ran from 117 to 415 ms, too wide
to show a 40 ms gap. There, compare the profile's time by function between the two fronts (`--trace-cpu` on a build with
`--minify false`), not the wall-clock times.

```bash
just open-budget --real 5411 --throttle 6 --sizes 2560x1440@1.25 --trace "$TMPDIR/traces" --trace-places adapter-page
node testenv/perf/trace-open.mjs "$TMPDIR/traces/2560x1440@1.25-6x-adapter-page-first.json"
```

A box held unseen in its room (`visibility: hidden`: a detail page's header and tabs waiting for their reads, Backup's
ticks, a ticket's actions; `docs/decisions/2026-11-17-nothing-moves-once-drawn.md`) is not useful until it shows, so a
hold counts in the time it delays. The places held that way have their own: Settings › Backup and Renderers, Sets, and
Tickets' *List* pressed (`settings-backup`, `settings-renderers`, `sets`, `tickets-list-switch`, first open and return
only); a ticket's, a pull request's and a Docs page's held part is timed as their `held` mark. `--only` takes a name or
the start of one, and a name ending in `$` alone (`--only 'ticket$'` is not Tickets' board). With the Mac's lock taken,
`--attach <port>` drives a headless Chrome on the WSL box, as `moves.mjs` does (*Nothing moves*); its page reaches the
app and the backend on the Mac through `ssh -R`, which adds the tunnel's round trip to each read.

## Monitors at 239 Hz: `just monitors-budget`

From the monitors-page pass (2026-11-19, `docs/decisions/2026-11-19-monitors-is-a-quiet-board.md`; Björn: "it should be
one of the smoothest pages of all" and "it should be near 240 like everything else too"). `monitors.mjs` runs each
moment a person has on Monitors under its own Chrome trace, at 1x, 4x and 6x, at 1440x868@1 and 2560x1440@1.25: the
first open from Time (`open`, from the press until five monitors' rows are drawn), a `return`, the page
`idle` for 3 s, a `beat` (every enabled source's run ends, as each Uptime Kuma poll does; `--beat` runs a command first
that appends a sample to every monitor, as the poll's samples do) and `beats` (four, 2 s apart), a wheel `scroll` of
the roster down 2,400 px and back at 3,000 px/s, a `hover` sweep with a move every 4 ms as a 239 Hz pointer sends them,
and a `monitor` opened by its row's press and closed by `Esc`. For each it records the main thread's longest task, its
tasks over a 239 Hz frame (`over4`, 4.2 ms), its work a presented frame (`perFrameMs`), the frames dropped at headless
Chrome's 60 Hz, the rows the moment changed in the DOM (`rowsTouched`) and the IPC it made with the bytes.
`--check budget-monitors.json` holds the lines; `--css <rules>` adds a stylesheet to every document, to measure a CSS
change before making it.

A beat needs a database whose monitors have a day of samples: the saved scale database's are from the day it was made,
so a bar there is empty. Append one first (a sample a minute for 24 hours a monitor, some down, some slow; the pass's
`day.sql` is in its decision note), and point `--beat` at a command that inserts one sample a monitor. `--attach`
drives a Chrome on the WSL box through a tunnel, as `keys.mjs --attach` does.

## The inner pages: `just open-budget --inner`

A repository's landing and tabs, its files, a commit, Compare, *New pull request*, a pull request's tabs and a run's
tabs, from the inner-pages pass of PR #2479 (2026-11-12, `docs/decisions/2026-11-12-the-inner-pages-draw-what-knobas-holds.md`).
These read past the mirror, so they are measured against the **live** forge: the backend syncs and reads the live Gitea
on the WSL box (`testenv/README.md`, *Live products on a remote machine*), over the tunnel, through `slow-forge.mjs`.

```sh
cp -cR <saved home> "$TMPDIR/home"            # the sources as saved, with their credentials (not moved out)
# once: the Gitea source behind the proxy, so its address, and its held reads, are the same live or slowed
curl -X POST http://127.0.0.1:5411/invoke -d '{"cmd":"update_source","args":{"id":"live-gitea","patch":{"base_url":"https://127.0.0.1:3900"}}}'
just open-budget --real 5411 --inner                # the live forge: `inner` lines
just open-budget --real 5411 --inner --forge 1000   # every request held 1 s: `forge` lines
```

- **A backend that reads the forge** needs the source's credential. A release build reads it from the keychain only,
  and a scratch `HOME` has none, so build the example with debug assertions on, which keeps the dev profile's
  `dev-secrets.json` (`CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true cargo build --release ... --target-dir <scratch>`,
  a target of its own so the shared one keeps its cache).
- **`slow-forge.mjs`** forwards bytes between knobas and the https front (`127.0.0.1:3443`) and holds the first chunk
  of each request `--delay` ms from when it came, as `crates/knobas-app/tests/slow_proxy` does for the Rust rigs; holds
  overlap, so requests sent together on knobas's one HTTP/2 connection each wait the delay once (until the WSL block of
  2026-11-14 they queued, each behind every hold before it); `--control <port>`
  takes `POST /delay?ms=` and answers `GET /count`. Over TLS a new connection's handshake is held too, as a far
  network would.
- **The items** are `inner-items.json`: one repository, files, a commit, a branch and pull requests per throttle, so
  each throttle's first open is a read knobas never made. A place's `first` round is the first open in that backend's
  life; to measure an open of a page read in an earlier session, start the backend again and run `--rounds first`.
  `firstUsefulMs` in a line bounds the first round alone, since only the forge answers a read never made.
- **Six requests at once.** Headless Chrome sends at most six requests to the backend at once, so with the forge
  slowed a page's local reads queue behind the page before's forge reads, which Tauri's IPC never does: a commit's page
  measured 14.2 s with a clone, its diff answered by the backend in 80 ms. Read a slow cell against the backend's own
  `--timings` before blaming the page.
- **What waits on the forge is named per call**: each IPC call in `open.json` carries its arguments (`what`), and
  `--timings` on the backend each command's time, so a slow open says which section of which entity it waited for.

### The inner pages on the Mac: the stand-in forge

From the inner-6x pass (2026-11-15, `docs/decisions/2026-11-15-inner-pages-at-6x.md`), with the live products someone
else's. The scale estate's Gitea repositories are built from a seed, so they can be built again locally with the same
commits: `testenv/scale/gitea.py`'s `History` for `scale-commerce/cart-service`, `payments-gateway` and `mobile-android`
(the three item sets), at the seed's count of 10,000 and each person's address `<first name>@tidewater.test`, gives the
very shas the saved database mirrors. `standin-forge.mjs --repos <dir>` then answers each repository from
`<dir>/<owner>-<name>.git`: its record, branches and tips, trees, files, a commit and its diff, a path's commits, a
commit's statuses, and with `--pulls <file.json>` (each pull request's record by `owner/name#n`, the mirror's payload as
`get_entity` gives it) a pull request's record, commits and `.diff`. Reviews and comments answer empty, the account is
`knobas`, an organisation's labels answer empty, and every other route 404 (`--log` prints every request with its status and time, so a slow page can be told
from a slow stand-in: its git runs off the event loop, and a branch's commit records are read in one `git show`).

```sh
python3 -I testenv/perf/standin-repos.py --out <dir> scale-commerce/cart-service scale-commerce/payments-gateway scale-commerce/mobile-android
cp -cR <saved home> "$TMPDIR/inner"           # keep only `source:live-gitea` in its dev-secrets.json
node testenv/perf/standin-forge.mjs --listen 3961 --delay 30 --repos <dir> --pulls pulls.json --real-compare --log &
HOME="$TMPDIR/inner" <headless_ipc built with debug assertions> --data-dir "$TMPDIR/inner/Library/Application Support/dev.knobas.desktop" --port 5472 &
curl -X POST http://127.0.0.1:5472/invoke -d '{"cmd":"update_source","args":{"id":"live-gitea","patch":{"base_url":"http://127.0.0.1:3961"}}}'
just open-budget --real 5472 --inner --no-big --throttle 6 --only repo-,files-,file-small,file-large,file-readme,new-pull-request,pr-
```

- **The pull requests' records** come from a backend on the saved database: `standin-repos.py --port <its port> --pulls
  pulls.json --pr scale-commerce/cart-service#124 --pr …` (the items' `pr` and `prLarge`).
- **One throttle a fresh copy and backend**, so each first open is a read the backend never made. 30 ms a request is
  what the live Gitea took for a file it had read (the Windows pass); `--delay` sets it.
- **The saved home holds writes queued on the live products**: a backend whose Gitea source answers sends them (the
  stand-in refuses them, `POST …/branches`). Never point such a copy at a live forge you mean to keep as it is.
- **The saved home stores no tree**: its sync never ran the stored-trees pass, so its landings are the first fill's,
  read at the mirror's tip (the forge-rounds pass, 2026-11-15). For the landing as an app that has synced draws it,
  make a base once: a backend on a copy (so its migrations run), then `stored_trees_fill --db <its url> --source
  live-gitea --base-url http://127.0.0.1:3961 --passes 2` (each pass stores the stand-in repositories' default branches
  and their READMEs first; `--until-done` never ends here, as the estate's other repositories answer 404), quit the
  backend, and take copies of that copy. A backend older than the base's newest migration refuses it.
- **Left out:** the big folders and compares (`--no-big`: they are made on the live Gitea for the run), the PDF
  (`tidewater/milestone-review` is seeded by `seed-gitea.sh`, not built here) and a run's tabs (TeamCity).

### A person's read beside a running sync, and a page left open

From the ux13 forge-load pass (2026-11-15, `docs/decisions/2026-11-15-a-persons-read-beside-a-running-sync.md`). The
stand-in can model a forge that answers in turn: `--workers 1` answers one request at a time, the rest waiting in the
order they came (`--log` prints each one's wait and how many were ahead of it), and `--heavy <ms>` holds it longer for
the listings a run walks than `--delay` for a page's routes. `--sync` answers `/repos/search` with every repository of
`--repos`, so a scale profile's Gitea source runs whole against it.

```sh
node testenv/perf/standin-forge.mjs --listen 3987 --delay 40 --heavy 100 --workers 1 --repos <dir> --pulls pulls.json \
  --real-compare --sync --control 3988 --log &
node testenv/perf/lane-probe.mjs --port <backend port> --probes probes.json --source live-gitea --mode backfill
node testenv/perf/page-requests.mjs --app "http://127.0.0.1:5980/?fake-ipc&fake-hooks&fake-real=<port>#/repo/<id>" \
  --control 3988 --seconds 120 --every 40 --news alternate [--hide 10]
```

`landing-requests.mjs` prints what a repository's landing asks the stand-in on its first open, in order (`--log`'s
lines from `--log-file`): the landing-rounds pass (2026-11-16) found the default branch's tip read three times and the
early compare in the landing's own round with it. `page-requests.mjs` opens a page, lets it settle, then counts what the stand-in answers while the page is told a run of
its source ended every `--every` seconds (`--news` says which ended with something), hidden from `--hide` on. Build the
before and after backends into **separate target directories**: cargo's dep-info names sources relative to the
workspace, so a second checkout built into the first's target directory takes the first's crates as fresh.

### Big folders

Part of every `--inner` run (the big-folder pass, 2026-11-13, `docs/decisions/2026-11-13-a-big-folder-opens-in-a-frame.md`).
`big-folders.mjs` makes two scratch repositories on the live Gitea for the run, `knobas-perf-big-folders/cloned` and
`/forge`, each with folders of 300, 3,000 and 12,000 entries and one of 800 ten directories down (made with `git
fast-import` at a fixed date, so every run pushes the same commit). It adds the org to the profile's `live-gitea`
source (`KNOBAS_PERF_GITEA_SOURCE` names another), syncs, and clones `cloned` into a clones root of the run's own. It
pushes with this worktree's seed token (`testenv/seed-state.json`, or `KNOBAS_GITEA_TOKEN`). When the run ends, or is
stopped, the org and the repositories are deleted on Gitea, and the source's owners and the profile's clones root are put
back. `--no-big-folders` on `open.mjs` leaves them out.

| Place | Press | Line |
|---|---|---|
| `folder-300`, `folder-3000`, `folder-12000`, `folder-deep` | the folder's row in the cloned repository (`deep` opens at a file beside it) | the aim on every round, the first too: no IPC, the rows in the next frame or two |
| `forge-folder-300`, `forge-folder-3000`, `forge-folder-12000` | the same in the repository with no clone; the 4x run presses twins of its own (`hundreds-2`), so its first press is a read knobas never made | the first press reads the folder's own level of Gitea's tree (about 0.1, 0.2 and 0.6 s on the WSL box; `contents` took 0.7 s, 9 s and never), within 2, 3 and 5 s; the rounds after it are held to the aim |

A place's line holds `drawnMs` too: the probe's frame after the one that found the rows, by which time that frame has
drawn. `usefulMs` alone is taken at the start of the frame the rows are in, so it read 12 ms for a folder whose 12,006
rows then took 2.7 s to lay out and paint at 4x. A return folds the folder and presses it again; a round that comes
back to the tab with it still open folds it first (`undo`). The repositories hold about 31,400 entries, so the
clone's folders past the 20,000th are pressed too (round two of the pass).

`folders.mjs` is the same press broken down, for a pass on one repository: the main thread's script, style, layout and
paint from a trace, the IPC calls, and how many rows are in the DOM, unfolded, folded and unfolded again.
`--fetched <ms>` tells the page the app's `view:fresh` and `checkout:fetched` that long after it drew, for a clone
behind the mirror's commit, since the windowless backend tells the page no event. `--by-key` presses by `Enter` with the pointer off the
tree, so no read is asked early, as resting the pointer on a folder asks it; `--open` first times the tab's own open
from Code to its tree drawn, with its IPC calls.

```sh
node testenv/perf/folders.mjs --app "http://127.0.0.1:5362/?fake-ipc&fake-hooks&fake-real=5411#/time" \
  --repo live-gitea:knobas-perf-big-folders/cloned --folders hundreds,thousands,huge --throttle 1,4
```

### A file after a sync, and Compare with no clone: `synced-file.mjs`, `compare-open.mjs`

From the forge-waits pass (2026-11-13, `docs/decisions/2026-11-13-a-file-after-a-sync-and-a-first-compare-wait-on-nothing.md`),
measured on the Mac while the live products were in use. A scratch copy of a saved home has every source turned off
but Gitea, pointed at `standin-forge.mjs` (`base_url` `http://127.0.0.1:3911`): Gitea's compare for any two refs after
`--delay`, and with `--git <repo>` the routes *Files* reads, served from that local repository. Turn the sources off in
the copy's database before the backend first starts: a saved home's sources point at the WSL box's tunnels. The
scheduler starts no run on the saved home (*On a real database*), but a page's reads behind still reach the products.

```sh
node testenv/perf/standin-forge.mjs --listen 3911 --delay 1000 --git <repo> --control 3912 &
node testenv/perf/synced-file.mjs --app "http://127.0.0.1:5373/?fake-ipc&fake-hooks&fake-real=<port>#/time" \
  --db <the copy's database url> --git <repo> --clone <its clone, or ''> --repo <entity id> --path <file>
node testenv/perf/compare-open.mjs --app "http://127.0.0.1:5373/?fake-ipc&fake-hooks&fake-real=<port>#/time" \
  --items <items.json> --rounds press,address --dwell 3000
```

- **`synced-file.mjs`** draws a file, moves its branch as a sync does (a commit on the stand-in's repository, fetched
  into the clone, the mirror's tip and `synced_at` moved), and times the return to the kept page and a page loaded
  afresh to the frame showing the new commit's text. The windowless backend emits no events, so the probe raises
  `view:fresh` once the stand-in has answered the new commit's tree (`--control`'s `/tree`); asking the backend
  instead would start reads behind of its own. Leave seconds between syncs: a read behind still out across a sync
  is kept as read after it.
- **`compare-open.mjs`** presses *New pull request* after looking at the landing for `--dwell` ms, and loads a
  branch's compare by address; run it again on a restarted backend for a second session. The address rows include
  the app's own start.

### Every branch's tree: `stored-trees.mjs`, `stored_trees_fill`

From the stored-trees pass (2026-11-14, `docs/decisions/2026-11-14-every-branchs-tree-is-stored.md`), on the Mac with
the stand-in. A scratch copy of a saved home with every source off, Gitea at the stand-in, and each Gitea branch of the
mirror at a commit of a local repository named by its per-repository alias (`standin-forge.mjs --distinct`: two
repositories share no object, as two real ones do not; `--tips` names each branch's tip for `branches/{name}`).

```sh
node testenv/perf/standin-forge.mjs --listen 3911 --delay 50 --git <local repo> --distinct --tips tips.json --control 3912 &
cargo run --release -p knobas-app --example stored_trees_fill -- --db <the copy's database url> --source live-gitea --until-done
node testenv/perf/stored-trees.mjs --app "http://127.0.0.1:5373/?fake-ipc&fake-hooks&fake-real=<port>#/time" \
  --repo live-gitea:<owner>/<name> --deep <a/b/c> --find <file name> --throttle 1
```

- **`stored_trees_fill`** runs the pass alone, on the background lane and at the adapter's quota, against the copy's
  database: one JSON line a pass (requests, time, branches and levels stored, branches left, the store's bytes).
  Against a live forge it needs the profile's credential: `--secrets <profile>/dev-secrets.json` (the live pass,
  2026-11-14). `--check live-gitea:<owner>/<name> [--check-branches 3]` fills nothing: it draws each stored branch's
  top, every folder and *Go to file* from the store and compares each with the forge's own read of the same section,
  one JSON line a branch with the sections that differ. Read both through the address the mirror was synced at: the
  folders' links carry it.
- **`stored-trees.mjs`** times a repository's Files tab with no clone: its first open from Code to the tree's rows, a
  deep folder's first press (the folders above it opened first), and *Go to file*'s first use to the frame listing the
  file with nothing left reading. Each is a read the backend has not made, so start a fresh backend (and a fresh copy)
  for each throttle.

### Each open pull request's *Files*: `held_files_fill`

From the held-files pass (2026-11-15, `docs/decisions/2026-11-15-the-files-a-pull-request-opens-are-held.md`): the
sync's pass that holds each open pull request's *Files*, run alone against a copy's database, one JSON line a pass
(requests, time, sections held, too large, refused, left, and the held store's size). Point the copy's Gitea row at
the forge first (the held rows are keyed by the row's address), and give the stand-in every open pull request's record
(`--pulls`, the mirror's payloads by `owner/name#n`; build their repositories with `standin-repos.py`). For the inner
pages as an app that has run a sync draws them, fill a base this way and take copies of it.

```sh
cargo run --release -p knobas-app --example held_files_fill -- --db <the copy's database url> --source live-gitea --until-done
```

### Big compares on the Mac: `compare.mjs` against the stand-in

From the stored-compare pass (2026-11-14, `docs/decisions/2026-11-14-a-compare-lists-its-names-first.md`), with the live
products out of reach: `big-compare.mjs`'s repository made locally (its `stream()` through `git fast-import`, plus a
`trunk` two commits past `main` and `topic-3000` forked from the first of them), put into a scratch copy's mirror
under `live-gitea` as `knobas-perf-big-compare/cloned` and `/forge` (a repository row and a branch row per ref, each at
the local tip), its trees stored with `stored_trees_fill`, and `cloned` pinned to a local clone with
`set_checkout_override`. The Gitea source points at the stand-in and **stays on**: the mirror's rows of a source turned
off are left out of `sync.live_item`, and Compare then predicts nothing at the clone (the first try of this rig measured
the forge at 0 ms as "with a clone").

```sh
node testenv/perf/standin-forge.mjs --listen 3931 --delay 0 --git <local repo> --real-compare --refuse-rest --control 3932 &
node testenv/perf/compare.mjs --app "http://127.0.0.1:<app>/?fake-ipc&fake-hooks&fake-real=<port>#/time" \
  --repo live-gitea:knobas-perf-big-compare/cloned --throttle 1 --twins 0 --moved
```

- `--real-compare` answers the compare as Gitea does from the local repository (the three-dot diff, the commits with
  their parents); `--refuse-rest` answers every other route 503, so the source's scheduled run fails as unreachable and
  sweeps nothing.
- `--moved` adds two steps: `files-10000` into `trunk`, and `topic-3000` from `trunk`, whose merge base is no branch's
  head.
- One throttle a fresh copy and backend (`--twins 0`): each step's first pick is then a read the backend never made.
  Run the cells with a clone at a forge delay of 0: with the forge slowed, headless Chrome's six connections are held by
  the page's forge reads and the clone's answer queues behind them, which Tauri's IPC does not do. The steps' times move
  by about 30 ms run to run on a loaded Mac: take the median of three.

### Moving through a big compare: `just open-budget --real <port> --moves`

From the big-compare pass (2026-11-16, `docs/decisions/2026-11-16-a-big-compare-moves-at-once.md`): `big-compare.mjs`'s
long-lived branch, `many-commits` (300 commits over 4,200 files of `main`, about 67,000 changed lines, titles of every
length) and its 4x twin, with a pull request open from each in the cloned repository. `compare-moves.mjs` presses, at
each throttle and size, from the press to the frame that shows the answer:

- **jump-mid**, **jump-last**: a file half way down the file list and the last, picked in the list after the page and
  the list were scrolled to it; `lines` is the frame its lines are drawn with its head at the foot of the diff's band
  (within 2 px; in view, for the last), `drift` how far it moved after, `offBand` where its head stands from the band's
  foot once settled.
- **jump-small** (the compare-jump pass, 2026-11-17): each small file among big ones, picked the same way: a line, two,
  an added line, a pure rename, a binary file and a deleted one, between files of 400 changed lines half way down the
  list (`pkg/m20-mix`) and at its end (`zz-mix`; its last file is the compare's last since then). Over its line when the
  head is more than 2 px off the band's foot once settled (`offBand`; 0 where the scroll's end stops it lower), moved
  after it landed (`drift`), or not marked in the file list and on its card (`marked`).
- **top**: *Back to top* from the last file, until *From* is on screen.
- **swap-from**, **swap-into**, **swap-from-2**: three pairs never drawn (the page reads the next picks' names ahead
  while idle); **swap-back**: *Into* back to the pair the moves started on.
- **open-diff**: *Open as diff*, until the diff page lists the branch's file and draws a card's lines; `reads` counts
  its range reads.
- **pr-jump**: in the pull request's *Files changed*, file 1,900 (the whole diff stops at its 50,000-line ceiling,
  which since the small files' mix falls short of the middle file); **pr-jump-small**: a file of one line and the pure rename among the big files before it, against the same
  lines as `jump-small`.

The page holds a picked file where it landed until the reader touches it (`TfDiffView`'s `landed`): a probe that moves the
page itself sends a `wheel` first, as `compare-moves.mjs`' `scrollToEl` does, or the file is put back.

```sh
just open-budget --real <port> --moves                     # make, press at three sizes, remove
node testenv/perf/compare-moves.mjs --app "<app>?fake-ipc&fake-hooks&fake-real=<port>#/time" \
  --repo live-gitea:knobas-perf-big-compare/cloned --pr 'live-gitea:knobas-perf-big-compare/cloned#1' \
  --pr-b 'live-gitea:knobas-perf-big-compare/cloned#2' --throttle 1,4,6 [--size 2560x1440@1.25] [--trace <dir>] [--profile]
```

- `--trace <dir>` saves a Chrome trace of each move; `--profile` prints its script time by function.
- **A Windows laptop's git**: put a `git` that sleeps 100 ms and then runs the real one first on the windowless
  backend's `PATH`. Every start of git then costs what one costs there, which is most of a per-file read's wait.

### The extremes: `just open-budget --real <port> --extremes`

The worst shapes a real team's data has (the extremes pass, 2026-11-13,
`docs/decisions/2026-11-13-pages-draw-the-worst-shapes-in-a-frame.md`; `testenv/README.md`, *The extremes*): a ticket
of 500 comments and 200 attachments, a pull request of 3,000 files, 500 commits and 300 comments, a repository of
5,000 branches and 2,000 open pull requests, a Confluence page of a 2,000-row table and 300 comments, a 5 MB page, a
space of 3,000 pages at one level, a run of 5,000 artifacts and 20,000 tests. `extremes.mjs` seeds what is missing on
the live products (`testenv/seed-extremes.sh`, each product under its live lock), adds the scopes to the profile's own
sources, syncs them, and `open.mjs --set extremes` presses each page's own link or tab, first and on return, against
`budget-open.json`'s `extremes` lines. When the run ends, or is stopped, the scopes are put back and the extremes
removed from the products (`--keep-extremes` leaves them, for the next run).

```sh
just open-budget --real 5411 --extremes                    # seed, sync, press, remove
node testenv/perf/open.mjs --app "<app>?fake-ipc&fake-hooks&fake-real=5411#/time" --set extremes --no-seed \
  --throttle 1,4 --rounds first,return --out x.json        # on a profile synced with them already
```

- The pages whose ids the products give (the Confluence pages, the TeamCity run) are read from the products; with a
  product down, `KNOBAS_EXTREMES_IDS` (JSON: `page`, `hugePage`, `run`) names them, and a place without its item is
  left out.
- **Scrolling them:** `run.mjs`'s `x-` scenarios (`--only x-`) scroll the same pages under a trace, with
  `KNOBAS_EXTREMES_IDS` for the ids the products give.
- A place's useful selector waits for its first rows on screen; a page that draws in pieces (the 5 MB page) is useful
  at its first section, and `settled` says when its pieces near the view are drawn.

### The Orchestra places: `just open-budget --orchestra`

Whether an Orchestra page draws from the mirror before the server answers (spec #3047, #3048). Orchestra servers
take hundreds of milliseconds a request, so a place counts only what the mirror gives it: every read of the source is
held for the whole run. `testenv/perf/orchestra-budget.sh` does it all, and needs no backend of yours:

```sh
just open-budget --orchestra                      # 1x, 4x and 6x: 20 minutes, 35 with the first build and profile
just open-budget --orchestra --throttle 4 --only orc-j,orc-overview
```

- **The profile.** The demo profile filled from the Orchestra adapter's mirror sample, at the pin
  `testenv/orchestra-sample.sh` names (fetched there once with `gh`), with the pinned release installed, as `just
  orchestra-demo` does. Its processes, traces and messages are multiplied to the server's counts in the sample's
  `counts.json` (`orchestra-mirror.mjs`): 24,702 processes, 14,806 traces and 27,997 messages, so every kind passes the
  1,000 records a page draw is handed. A copy has new ids of the same form, the same in each of its items, and times
  moved back six hours a copy; its scenario, channels and timers are the sample's own, which the sample holds whole. The
  profile is made once per pin, multiplier, stand-in port and newest migration under `target/orchestra-budget/` (about
  3 minutes, 2.6 GB), by a debug `knobas-app live-sources`, and each run starts on an APFS clone of it.
- **The stand-in.** `standin-hold.mjs` on 127.0.0.1:3911 (`KNOBAS_ORCHESTRA_STANDIN_PORT`), the source's base URL.
  It records each request and holds it `--hold` ms (30 s), then closes the connection with no answer: no read lands.
  `GET /__standin/requests` answers its record, from which `open.mjs --standin` says, for each round, how many
  requests the source sent between the press and the useful frame (`requests to the source before useful`) and before
  settled. The run ends with the total, and that the stand-in answered none.
- **The backend.** A release `headless_ipc` (built when `--backend` names none, `KNOBAS_UPDATE=off`) on the clone, on
  127.0.0.1:5431, reached over 16 lanes from 5440 (`ipc-lanes.mjs`, `?fake-real-lanes=16`). Headless Chrome opens six
  connections a port, where Tauri's IPC has no limit; a held `page_view` or `page_rail` keeps its connection for the
  host's deadline (60 s), so on one port a J press's draw waited 6 to 11 s behind six of them, all of it the rig's.
- **The places** (`open.mjs --set orchestra`), rounds `first`, `return` and, for a place opened by an address or the
  nav, `synced`:

  | Place | What is pressed | Useful when |
  |---|---|---|
  | `orc-every` | the address of every process of the source (`processes`; the nav entry opens the server's page, whose events only a read can say) | 5 rows |
  | `orc-scenario` | a scenario's address, the sample's busiest (BOLT_Mudguard, some 3,100 processes) | 5 rows |
  | `orc-group` | a group's address (*Bearing*) | 5 rows |
  | `orc-channels`, `orc-landscape`, `orc-timers` | a scenario's tab: BOLT_PA_Wheel's for *Channels*, which has 14, BOLT_Mudguard's for the others | its rows (5, 1, 1), none it drew before the press |
  | `orc-health` | the server's *Health checks* by address | 5 rows |
  | `orc-overview` | an ended process's address (completed, its trace and three messages kept) | its head and its run's first step |
  | `orc-trace`, `orc-message` | its *Trace*, its *Messages* | the first step, which stands open; the first message drawn |
  | `orc-j` | J on a process opened from the scenario's list; the return K, then J | the next process's identifier, the last crumb |

  The scenario and the group are opened by their addresses, as a rail row would set them. A tab place and the J press count nothing until the address has
  moved. A tab place is then useful only on rows that were not in the page when it was pressed, and whose words no row
  there read (`fresh: "nodes"`): the tab left stays drawn under the new one, and its running rows' *Took* counts on,
  which once made *Timers* look drawn 5 to 7 s after the press. The J press counts only an identifier other than
  the process's it left (`fresh: "words"`), since the next process is drawn into the same boxes.
- **The lines** are `orchestra` in `budget-open.json`: 100, 200 and 300 ms at 1x, 4x and 6x, drawn by 300 at 6x, no row
  moved. A place that misses its line names its owner there, `"owed": "<issue>: <why>"` beside its throttles (or inside
  one throttle's line), with `"owedRounds": ["first"]` where only its first open misses, and is listed `OWED` with it;
  only a miss that is not owed fails the run (`open-check.mjs`). An owed place that met every line is listed `MET`: its
  entry goes when that holds over runs. `node testenv/perf/open-check.mjs <out>/open.json --lines orchestra` judges a
  kept run again against the lines as they stand. An owed place's owner is the
  ticket of spec #3047 that changes its draw or its reads, or the adapter's issue, where the pinned release or its
  sample cannot draw it from the mirror. Since the sample holds the landscape entries (#3068) no Orchestra place is
  owed.
- **Before you read a number**, the same noise rule as everywhere (*Comparing two fronts*): one place's first open
  spreads by tens of milliseconds between runs at 4x and 6x.

## Nothing moves: `just moves`

The movement gate (the nothing-moves pass, 2026-11-17, `docs/decisions/2026-11-17-nothing-moves-once-drawn.md`; Björn:
"Check if any other page moves after it's drawn. That's not good behavior."). `moves.mjs` opens every place a person
can open by the press a person makes: every nav page and its tabs, a repository and each of its tabs, a file, a commit,
*Open in…* and *Add an application*, a pull request and its tabs, a pipeline, a run and its tabs, the Docs home, a space
and a page, Monitors, a monitor, Sets, Time and its tabs, the Assets tree and an asset, every Settings section, a source's
page, an application's page (from Open in… and from Settings' list) and a folder renderer's, the launcher, a ticket card's right-click menu and the dialogs (*Create monitor…*,
*Link something to it*, *Add a source…*). Each on its first open after the app started and on its return.

`moves-probe.js`, in the page, tracks from the first frame the place is drawn (the DOM changed after the press, or after
the `hashchange` a link's address brings, a task after the address itself) the box of every row, heading, button, link,
field, tab, option and the focused element in the shown page, any dialog or menu, and the top and status bars, every frame
for 5 s past the first useful frame (nothing visible waiting). A box that moves or changes size by more than `--px` (2) is
a mover, with when, by how much, and what came in or grew above it in its column or beside it in its row that frame.
Layout-shift entries are kept beside it. Left out: what a running animation or transition moves, and for 150 ms after it
ends; anything after the person's own input; a box held unseen (`visibility: hidden`) in its room; a heading whose box only
narrows or widens with its words in place; and the press's own swap, a control the page left drawn while it read that takes
the new item's words in the frame the pressed item lands, keeping one edge, with nothing else moving.

A key is a place too (`tickets-key`, the ux19 overs pass, `docs/decisions/2026-11-18-a-tickets-key-changes-nothing-until-its-answer.md`):
a letter typed into Tickets' filter as real key input. Its place is drawn when the columns' counts change, its answer's
frame; until then the cards on screen before the key are held to their boxes, and one that comes in, goes, moves or
resizes is a mover (*before its answer drew*). Its return clears the filter and types the letter again.

A run's answer is a place's too (`rerender-graft`, `rerender-again`; `docs/decisions/2026-11-20-a-runs-answer-lands-in-one-frame.md`). A press that starts a tool draws its wait at once and its files when the tool ends. The place names where they land and what says they did (`answer`). In that one frame the boxes there are taken anew, but for those it holds (`answer.hold`: the folder's row and the band). Before it, after it, and everywhere else in it, a box that moves is a mover. A first open whose answer never landed fails.

A place may land reads of its own late on the fixture (`late`, in `fake-late`'s form, joined to the corpus's, and `fake`,
more of the fixture's switches), for a read the real backend answers after the page draws and the fixture at once:
`settings-renderers-java-late` opens Settings › Renderers with the Decompiler's Java read 900 ms late, past any hold,
and a Java too old to say why (the ux19 gate, `docs/decisions/2026-11-19-the-decompiler-line-keeps-its-room.md`);
`repo-checkout-late` opens a repository not cloned with its views at once and its checkout 450 ms late, so *Clone*
lands after the README drew (the ux21 pass, `docs/decisions/2026-11-19-what-the-ux21-moves-pass-held-still.md`);
`repo-readme-image` opens `payout-service`, whose README's images and Mermaid diagrams were never seen, the images'
bytes 150 ms after the views (`forget` removes the image and diagram sizes kept in `localStorage` first:
`docs/decisions/2026-11-19-a-readme-image-keeps-its-room.md`); `repo-readme-diagram-late` opens the same README with
every drawing 900 ms late (`?fake-diagram-late=<ms>`, the fixture's: the app's port asks its engine that much later),
past the text's hold, so each drawing lands with the page under it drawn and must stay in its source's room
(`docs/decisions/2026-11-20-a-diagram-keeps-its-room.md`); `diff-rendered-late` presses *Rendered* on a commit's README
with each side's bytes 400 ms late, and `repo-local-rendered` the same on Local changes' Markdown file, so each side lands
inside the stage and nothing outside it may move; `repo-compare-working` opens Compare with *From* the working tree, its
names 60 ms late and its counts 300 ms late, which fill the rows in place (ux26,
`docs/decisions/2026-11-20-a-comparison-is-drawn-rendered-and-may-end-at-the-working-tree.md`); `folder-compare-answer`,
`folder-compare-failed` and `folder-compare-same` open that comparison with *Rendered* on (`store`), `docs` grouped
under its bar by `?fake-rerender`'s *Low-code site*, and press *Run*: both sides run 1.5 s and their answer (the
generated cards and the rail's generated rows, a side's stderr under the bar, the note's words) is a run's answer, the
pressed folder's bar, row and band held (`FOLDER_ANSWER`); the rows under the group move down for its rows in that
frame, by design, and nowhere else (`?fake-rerender-fail` fails the working tree's side, `?fake-rerender-same` makes both
sides the same). Such a place is the fixture's only; `--real` leaves it out.

```sh
just moves                                   # the fixture, every read late, 1x and 4x, 1440x868@1 and 2560x1440@1.25
just moves --real 5411                       # and the saved scale database (*On a real database*)
just moves --real 5411 --sync                # every source ends a run that changed something every 1.5 s while each records
just moves --only repo,pull-request --sizes 1440x868@1 --throttle 4
just moves --only tickets-key --sizes "1440x868@1 2560x1440@1.25"
```

**An adapter page** (`adapter-page`, `adapter-row`, #2755) is a fixture place: the dev fake's yard (`?fake-page`), drawn
from its mirror and then from the source's answer, and a row's press. `adapter-step` (#2810) presses the first step of
that transfer's steps bar, which opens *Trace* at the step's entry, marked and scrolled to in the frame it draws. The fake's yard does not move between reads; the
real one is in the open budget's places. `adapter-trace` (#2806) presses a transfer's *Trace* tab, where the timeline
comes in under the head and its steps bar, and `adapter-picked` ticks a row's box, which brings the bulk bar over the
table's header; nothing else may move. `adapter-problem` (#2817) narrows the yard to *Failed* and presses its first row,
drawn once the *Overview*'s problem block is (`.tf-problem`); its return goes back by the narrowed yard's address.

**The anchor case** (`anchor.mjs`, #2773, the final review of spec #2719): #2745's *scrolled down, new rows join above and
the rows in view keep their place*, which nothing saw before. On the fixture, after the places: the fake yard at 3,000
rows with five new transfers above the rest at each read (`?fake-page-joins=5`) and the pace at 2 s, wheeled down into
the table and the pointer taken off it, so new rows join at once; then every frame across four reads, each row that
stood fully in view. A row off its place by more than 1 px in two frames running was painted off in the frame between,
and fails (`MOVED anchor`). A landing moves the rows in a frame's callbacks, before `Windowed`'s resize observer holds
its anchor and the frame paints; that is counted (*held back before a paint*) and passes. Chrome's layout-shift entries
are no witness: they count a row moved inside its scroller as shifted though the list scrolled it back in the same
frame. With the anchor's scroll taken out of `Windowed`, every row in view is a mover. `just moves --only anchor` runs it
alone.

**The scroll case** (`columns.mjs`, the code-list-columns pass, 2026-11-20,
`docs/decisions/2026-11-20-a-windowed-table-sets-its-columns.md`; Björn: "when i scroll the code repositories down the
width of the columns keeps jumping"). After the places, at each size and throttle, every windowed list is wheeled to its
end and back as real input: Code's repositories and pull requests, Tickets' list, the Inbox, Builds' pipelines and a
pipeline's runs, a Docs space, Monitors, an asset column, a repository's branches, commits, pull requests and builds, a
pull request's commits and Compare's files and commits. Every frame it records the box of each header cell and of each
cell of every row drawn; a cell whose left edge or width differs by more than `--px` (1) from when its row first drew,
or a header cell from its first frame, is a mover (`MOVED … cols-<list>`). A list opened by its address is recorded
from the frame its first row draws (armed by `?columns-list=` in the address), so a value a late read brings into a drawn
row while the reader scrolls counts too: a table sized to its rows took new widths from the repositories' team,
language and checkout as they landed, and would from each window of rows (`cols-code-repos-many`, 500 more
repositories on the fixture). `windowed-columns.test.ts` refuses the same shape in the source. `--only cols-code`
picks lists by name; `--no-columns` leaves the case out.

`--workers 3` (the default) runs three browsers, each a share of the places: a move is the order of frames, not their
time. `--trace <selector>` on `moves.mjs` prints what a box's children are each frame they change, which names a mover's
cause. The fixture's late reads (`fake-late`) are each under the 500 ms a header waits for its reads
(`tf/held-head.svelte.ts`), as the saved scale database's are at 4x; a read slower than that draws the header anyway, and
what it brings must keep its own room. With the Mac's lock taken, Chrome on the WSL box serves as well: `--attach <port>`
on a headless Chrome there, its debug port and the app's reached through `ssh -L` and `-R`.

## A broad key: `just keys-budget`

How long one key takes to show the rows it asks for, from the broad-filters pass of PR #2479 (2026-11-13, rulings in
`docs/decisions/2026-11-13-a-broad-key-answers-in-a-frame-or-two.md`). The keys are the dear ones, those that keep most
of a page: the first letter typed into Tickets' filter, a `-project:` and a `-priority:` that leave one value out, and a
single letter under Everything in the launcher, with the second, the third, the fourth, the fifth and the last
letter of a word after it. `keys.mjs`
presses each as real input over the DevTools protocol, each
press a key the session never asked before so the answer cache cannot answer it, and records in the page, from the
key's own event time:

| Measure | What it is |
|---|---|
| `rows` | the first frame after the reads the key sent at once (every read sent before the first answered) have answered and their rows are in the DOM: the answer, seen. A page's whole read once the keys pause (the list after *Show N more*, an expanded board: fifty a column on the key, the rest after `LIST_SETTLE_MS`, since the ux13-overs pass, 2026-11-15) is not waited for; it is in `reads` and `settled`, and `moved` fails a row on screen it moves |
| `answered` | when that read answered, so `rows - answered` is the page's own work and `answered` the wait for the backend |
| `moved` | the frames after `rows` in which a row drawn on screen in it moved or went; a row drawn later below them is none |
| `late` | what changed after `rows`, by element, for a `moved` to be read against |

```sh
just keys-budget --real 5411                  # the windowless backend on the saved scale database, as below
just keys-budget --real 5411 --only tickets   # the cases whose name holds a word
```

`--check budget-keys.json --lines real` fails a case whose median `rows` is over its line or whose rows moved. The
backend's own `--timings` splits `answered` into what it spent and what the IPC took. A release build of the backend is
what the app runs, and its number, not a debug build's, is the one the lines hold.

The 1x lines are Björn's 100 ms since the broad-keys pass of the same day (90 for `-priority:`), the 4x lines 200,
and since the render-cost pass (2026-11-14) the 6x lines 200 too, over the median of seven presses a case. They were measured at 71, 83, 64 and 91 ms with other agents' test runs and
browsers on the machine, and a press feels that: a letter's backend read was 54 ms asked alone and 65 to 75 during a
run, and one letter under *Everything*, which ranks its matches on four processes, slows most when something else has
the cores. Read a miss of a few ms against the machine's load and the backend's `--timings` before the code.

**An adapter page's keys** (spec #2719, #2755): `adapter-pill` presses a pill of the fixture's yard with `Enter`,
`adapter-pick` picks the next row with `↓`, `adapter-tick` ticks the focused row's box with `x` (#2799), and `adapter-walk-j` and `adapter-walk-k` step from a transfer's address to the
next and the previous row's. `keys-budget.sh` installs the fixture into the backend's copy first (`fixture-page.mjs`,
*Opening a page*), and imports the asset tree `assets-letter` and `assets-two-letters` search (*The perf estate*).
Each is timed by a `ready` predicate: a pill's, the table holding other rows than before the key;
`J`'s and `K`'s, the next transfer's title drawn; `x`'s, the focused row's box ticked. `adapter-trace-show` (#2806)
presses `Enter` on a button of a transfer's *Trace* filter (*Everything*, *Steps*, *Problems*), ready when the
timeline shows another list than before the key. Its transfer is the first of the yard's rows that came to rest, since a
running one's *Steps* is its *Everything*. The filter reads nothing. Whichever of the page's reads lands first draws them, and a pill's rows
were drawn before `page_held` answered in some presses, which timed to its answer then drew nothing. The pill's and the
pick's table counts a row pushed down by rows joining above it as no move, as `open-probe.js` does (#2767). Their lines
are Björn's key targets, 100, 200 and 200 ms.

**`↑` and `↓` in *At a step*** (`adapter-values-at-step`, spec #2857, #2868) step from a column of the long transfer's
125 to the one beside it, from both ends and between, ready once the side marks another column and the table names it.
The keys read nothing. Their lines are the yard's keys'.

**A transfer's messages' keys** (spec #2838, #2853): `adapter-message-next` and `adapter-message-walk-j` stand
on a transfer's *Messages* tab with a message open: `]` opens the next message, ready once the list's current row moved
and the viewer draws the new one (neither reading nor running a chain); `J` walks to the next row of the yard, keeping
the message, ready once the next transfer's title is drawn and so is its message of the same path. `J` starts on a
row whose next row runs the same flow, since a message's path names its flow and the walk carries the path. The backend
keeps a message that never changes for the session (#2844), so a press that met one read before would time memory: no
press goes to a kept message, the keys of those read held in the tab's `sessionStorage` across the cases and throttles
(`READ_MESSAGES`). That holds within one size's run on a backend just started: the next size starts a browser of its
own, and a case the watchdog tries again starts a tab of its own, and either may meet messages the backend kept. Both cases pick from the yard's drawn rows. `J`
carries message 2, 3 or 4, and where a message has run out of rows it takes another: message 4 may change, so it is
never kept and never runs out. Their lines are the yard's keys'.

**A form's key** (spec #2870, #2878): `adapter-form-letter` types a letter into *Bay 20* of a lane's *Settings* form of
40 fields on the fixture's yard (`fixture-page.mjs` sets `"form_fields": 40`, so the form holds the lane's own fields
and a text field a bay after them). Each press starts from a field holding an edit, and is ready once the title of the
field's mark says what it now holds (`was crane … → is …`). The key reads nothing, and the mark is drawn in the first frame after
it. A form's fields (`.tf-bform-f`) count as rows, so `moved` holds no field moving after the key. Its lines are
Björn's key targets, 100, 200 and 200 ms. The watch read landing under the edit is the frame budget's `adapter-form`.

**A 1 MB message's keys** (spec #2879, #2886): `adapter-message-start`, `adapter-message-middle` and
`adapter-message-end` type a letter at the start, the middle and the end of a message in a waiting transfer's *Recover
with changes…* form, in the shared editor (`TfTextEditor`, the Code page's). `fixture-page.mjs` sets
`"form_message_lines": 10300`, so the form's `invoiceOut` is the fixture's long invoice of 10,300 lines of goods,
1,000,053 bytes, under the fixture's own 1 MiB limit; *Messages* keeps the invoice as written, so the message cases
above meet no long one. A case's first press finds a waiting transfer that holds the invoice (one at its third step or
later) and opens the editor; each press puts the caret at its place and scrolls the page to it, so the key scrolls
nothing. A press is ready once the letter is in the box and the field is marked *changed*: the form's handler has run.
The key reads nothing. Their lines are Björn's key targets, 100, 200 and 200 ms. The first run (2026-12-15, load 3 to
7) measured medians of 22, 18 and 24 ms at 1x, 35, 43 and 44 at 4x and 55, 75 and 69 at 6x (start, middle, end), with
the editor as #2881 left it: no change was owed. A case's first press is the edit that first marks the field
*changed*, and reads 47 to 61 ms at 1x, 112 to 136 at 4x and 184 to 244 at 6x. The middle's and the end's (216 and 244) are over the 200 ms target; the line holds the
median, so the case passes, and that press is an open speed miss of the spec's, not a pass.

**A `ready` case is timed when its frame runs** (#2878): `rows` is `performance.now()` in the first frame callback
that finds the answer drawn, not that frame's rAF time. The rAF time is when the frame began, stamped before a key
whose handler held the main thread had run: an input whose handler spun 300 ms read 0 to 15 ms at 1x, 4x and 6x,
and a cheap key read up to 11 ms below zero. Every `ready` case read that clock until #2878.

`everything-letter` has lines of its own since the one-letter pass (2026-11-15,
`docs/decisions/2026-11-15-one-letter-is-answered-by-names.md`): 70, 100 and 130 ms at 1x, 4x and 6x, where it measured
42, 63 and 94. One character is answered by names off an index, in about 10 ms of backend where the ranking took 57,
and the list draws an answer's first 24 rows in the frame it lands. Björn's key targets are 100, 100 and 200 ms on his
PC, whose read is about 1.5 times the Mac's, so the Mac's lines sit under his. With other agents' builds on the cores
it read 74 at 1x. `knobas-search`'s own tests hold the statement to the index, so a miss here is the page or the
machine: read the backend's `--timings` for `search`, which is about 10 ms.

`everything-two-letters` and `everything-three-letters` (the two-letters pass, 2026-11-16,
`docs/decisions/2026-11-16-two-letters-by-names-and-keys-wait-for-their-answer.md`) press the next letter of a word
into a box that holds the letters before, with their answer drawn and the keys long paused, so the key is asked at
once. They hold one letter's lines, 70, 100 and 130 ms, and measured 34, 61 and 73 for the second letter and 31, 59
and 73 for the third, where the ranking of words took 96, 126 and 145 and 89, 103 and 118. A press must change what
the list draws: `keys.mjs` reads an answer off the change it makes, so a key that asks for the rows already drawn
(`d` after `le`, which name the same rows) counts as one that drew nothing.

`everything-four-letters`, `everything-five-letters` and `everything-word` (the long-words pass, 2026-11-16,
`docs/decisions/2026-11-16-a-word-many-rows-hold.md`) press the fourth letter, the fifth and the last of words the
scale seed's bodies are built from, each in 13,000 to 22,000 of the 39,770 rows, into a box that holds the letters
before with their answer drawn. Ranked over every match they took 48 to 59 ms of backend. Counted first and answered
by their names and each kind's newest text they take 11 to 15, under one plan a connection. Their lines are the
letters', 70, 100 and 130 ms. A later letter often asks for the rows already drawn (`payo` and `payou` hold the same
rows, `invoic` is `invoice`'s own lexeme), so the fifth letters and the last ones are those that change the list.
The backend makes each statement's plan once on each of its five connections, 10 to 30 ms, and keeps it for the
app's life, so `keys.mjs` asks a letter and three words twelve times each before its first case: the lines hold the
keys after that.

## Starts of git: `just git-starts`

How many `git` processes a press at a cloned repository starts, from the git-starts pass of PR #2479 (2026-11-16,
`docs/decisions/2026-11-16-a-clone-is-read-in-process.md`, ADR-0043). A start is a few ms on a Mac and tens of ms on
Windows, so a press that starts git several times in a row misses its line there while every number here looks fine.
`git-starts.mjs` presses each action with real input, as `open.mjs` does, at a repository that is cloned, and reads
what a counting `git` on the backend's `PATH` wrote (`git-shim/git`: one line a start, an optional sleep, then the real
git):

| Action | What is pressed |
|---|---|
| `code`, `repo-landing`, `folder`, `file-small`, `file-large`, `file-deep`, `go-to-file` | Code, a repository, a folder of its tree, three files, *Go to file* |
| `branch-switch`, `files-refresh` | another branch picked on *Files*; every source's run ending while a file is open |
| `commits`, `commit` | the Commits tab, one commit's diff |
| `compare`, `new-pull-request` | a branch's compare by address, *New pull request* |
| `pr-files`, `pr-files-large` | two pull requests' *Files changed* |
| `local-changes`, `launcher` | the *Local changes* tab, the launcher with four letters typed |

Each is pressed twice (`first`: the first press in the backend's life; `again`: left and pressed again), one item set
a throttle (`inner-items.json`), and printed with its starts (the subcommand and when it began after the press), how
many were at once, and the press's useful, drawn and settled times. With `--check`, which `just git-starts` passes, a
press that started git at all fails, but for `fetch`, `clone` and `worktree`, which are writes behind an answer.
`local-changes` is the one action that may, on its first press: the working tree is git's to read (ADR-0043), so the
check passes its `diff`, `diff --cached` and `status` there, three at most and at once (told apart from in a row where
the shim sleeps 50 ms or more), and none on the press again, while nothing changed. `--count` only counts, for a
before.

```sh
python3 -I testenv/perf/standin-repos.py --out <dir> scale-commerce/cart-service scale-commerce/payments-gateway scale-commerce/mobile-android
for r in cart-service payments-gateway mobile-android; do git clone -q <dir>/scale-commerce-$r.git <clones>/$r; done
cp -cR <saved home> "$TMPDIR/starts"           # its dev-secrets.json moved out for the first start
# once, with no secret in reach: the Gitea source at the stand-in, the other sources off, each repository's clone named
HOME="$TMPDIR/starts" <headless_ipc> --data-dir "$TMPDIR/starts/Library/Application Support/dev.knobas.desktop" --port 5811 &
curl -X POST http://127.0.0.1:5811/invoke -d '{"cmd":"update_source","args":{"id":"live-gitea","patch":{"base_url":"http://127.0.0.1:3981"}}}'
curl -X POST http://127.0.0.1:5811/invoke -d '{"cmd":"set_checkout_override","args":{"entityId":"live-gitea:scale-commerce/cart-service","path":"<clones>/cart-service"}}'
curl -X POST http://127.0.0.1:5811/quit        # then only `source:live-gitea` back in dev-secrets.json
node testenv/perf/standin-forge.mjs --listen 3981 --delay 30 --repos <dir> --pulls pulls.json --real-compare &
log="$TMPDIR/git-starts.log"
HOME="$TMPDIR/starts" PATH="$PWD/testenv/perf/git-shim:$PATH" KNOBAS_GIT_SHIM_REAL="$(command -v git)" \
  KNOBAS_GIT_SHIM_LOG="$log" KNOBAS_GIT_SHIM_DELAY=0.1 \
  <headless_ipc built with debug assertions> --data-dir "$TMPDIR/starts/Library/Application Support/dev.knobas.desktop" --port 5811 &
just git-starts --real 5811 --shim-log "$log" --delay 100
```

- **`KNOBAS_GIT_SHIM_DELAY=0.1`** holds each start 100 ms, a slow Windows laptop's process start, so the Mac shows what
  the starts cost there; `--delay 100` tells the probe, which then says which starts were at once and which in a row.
  Leave both out to count alone.
- **The pull requests' records** (`pulls.json`) come from a backend on the saved database, as for the inner pages
  (`standin-repos.py --port <port> --pulls pulls.json --pr scale-commerce/cart-service#124 ...`).
- **The source is pointed at the stand-in before its credential is back**, so nothing the saved home has queued
  reaches the live Gitea.

Two more instruments sit with the reader itself (`crates/knobas-git/examples`), and run on any machine with a clone:

| Example | Does |
|---|---|
| `parity -- <repository> [--commits 2000] [--pairs 300]` | every read of the reader against the `git` on `PATH` over the repository's history: each commit's diff in every form, trees, files, and merge bases, logs and range diffs of commit pairs. Prints each difference; any is exit 1 |
| `timing -- <repository> <old> <new>` | what each read costs in-process and as a start of `git`, medians of nine: the number a Windows machine owes this pass |

### With a sync running: `just open-budget --inner --syncing <source>`

The case a person's read used to queue behind (the priority lane, 2026-11-13, `docs/decisions/2026-11-13-a-persons-read-goes-ahead-of-the-sync.md`):
a sync keeps the server's quota full, and the forge is loaded by it. `--syncing live-gitea` keeps a backfill of that
source running for the length of the run (`syncing.mjs` asks for another each time one ends) and presses the inner
pages once it is into its reads, checked against the `syncing` lines. A regression in the lane (a person's read
waiting behind the sync's requests again) shows as first opens of seconds where the lines allow one. The big folders
are left out: their set-up waits for a run of its own to mirror two new repositories. The windowless backend emits no
events, so a view it answered from what knobas held is never replaced in the page by its read behind (no
`view:fresh`): a place that waits for that read reads *never* here, where the app's window would draw it when the
read lands. `lane-probe.mjs` times those reads.

`lane-probe.mjs` times the same thing for every adapter at the backend, without a browser: a probes file names each
page's or press's live reads (`entity_view`, `reachable_transitions`, `test_source`, `refresh_entity`, and
`submit_write` with `"until": "sent"`, timed until the write leaves the queue), sent together as the page sends
them, while `--source` is kept syncing. A view answered from what knobas held is followed until its read behind lands
(its `held_at` moves past the send). Start each measured backend on a fresh clone, so every probe is a first open.

```sh
node testenv/perf/lane-probe.mjs --port 5411 --probes jira.json --source live-jira --out jira-after.json
```

## State colours: `state-colours.mjs`

From the state-colours bug of PR #2479 (2026-11-17, `docs/decisions/2026-11-17-state-colours-draw-at-once-and-move-on-every-platform.md`),
against the windowless backend on the saved scale database. At each throttle it times Settings › Appearance's board from
leaving Keyboard to its ticket chips drawn (and fails if one moves in the 700 ms after), and a change four ways with
real input by CDP, each from its input to the frame that draws the chip in its new column: a pick in a word's menu, a
pointer drag onto another column, → on the focused word, and *Reset*. Then `applied`: the launcher over Tickets draws a
ticket of that status at its default, and in the error tone once its status is set to *Error*. A board from before the fix
has no menu and drags by HTML5, so its run is `--cases open,key,reset`.

```sh
node testenv/perf/state-colours.mjs --app "http://127.0.0.1:<static>/?fake-ipc&fake-hooks&fake-real=<port>" \
  --size 2560x1440@1.25 --reps 3 [--throttle 1,4,6] [--cases open,menu,drag,key,reset,applied] [--word "In Review" --key PAY-228]
```

## The soak: `just soak`

What a page costs after it has been used for a while, from the hover-lag pass of PR #2479 (2026-11-16,
`docs/decisions/2026-11-16-a-refresh-reads-what-can-have-changed.md`). Every other probe here measures a page fresh:
its first open, its return, a scroll. Björn's report was of a page that got slow with use: "Hovering over the filelist
on the left side is incredibly slow ... it just happens when you browse the code-page for a longer time." A hover at
rest never showed it, at any throttle, after any amount of browsing. What grew was the work each run's end and each
return to the page started: every folder opened so far read again and the tree drawn again once a folder.

`soak.mjs` browses a repository's Code page as a person does. A lap opens two or three folders and two files, scrolls,
folds a folder now and then, and every few laps looks at Commits and a commit, at *New pull request*, at a pull request
and its files, at another section, and comes back. After each lap, at rest on Files, it records:

| Measure | What it is |
|---|---|
| `hover` | a sweep over the tree's rows on screen at each throttle: `felt`, from the mouse move's own time to the end of the frame that draws it, and `cost`, the main thread's share (the move's handlers and that frame's rendering) |
| `afterSync` | the pointer kept moving over the tree, a row every 80 ms, through the end of a run of every source that changed something (`sync:state`, told through `?fake-hooks`; every `--sync-every` seconds), at the slowest throttle: each move's `felt`, the main thread's time in the two seconds after it (`mainMs`), and the IPC calls it asked (`calls`) |
| `afterReturn` | the same through a return from another section (every second lap) |
| `nodesKept`, `listenersKept`, `heapMB` | every fifth lap, after a collection: DOM nodes, DOM listeners and the JS heap the page holds |
| `tauriListeners` | Tauri event listeners registered and not dropped |
| `idleMsPerMin` | the main thread's time while nothing is pressed |
| `hoverStyle` | every `--trace-every` laps, the sweep under a trace: the elements each style pass computed (two to four: the row left and the row entered) |

`--check budget.json --lines real` holds the `soak` lines: what the page keeps late in the run against early in it
(the median of the last third of the collected laps less that of the first: one lap against another reads which page
keep-alive happened to hold), the hovers at rest, and over the run's second half the hover through a run's end and a
return, the calls a run's end asks and how much they grew. `--tour` asks the same of every other page: each lap visits
the sections, a pipeline, a run, a space, a doc, the repository's other tabs, a pull request, its files and its
conversation, presses what a page offers more of (a board column's *Show 50 more*, *Older runs*, a diff's *Expand
all*), and keeps the pointer moving over its rows through a run's end; the `soak-tour` lines hold the page whose run's
end grew most between its second and third visits and its last, and the slowest hover through one. The tour's nodes
and heap are printed and not held: what it presses is kept by design, a hundred more cards a lap on the board and a
diff's context, so they grow until there is no more to press (a pull request's page levelled at 31,000 nodes after
eight laps; Tickets, 1,200 more cards on, still asked 17 calls a run's end and drew a hover in 22 to 59 ms).

```sh
testenv/perf/soak-repo.sh <dir>               # the stand-in's cart-service with 9,700 files on main, and a clone
cp -cR <saved home> "$TMPDIR/soak"            # keep only `source:live-gitea` in its dev-secrets.json
node testenv/perf/standin-forge.mjs --listen 3973 --delay 30 --repos <dir>/repos --pulls pulls.json --real-compare &
HOME="$TMPDIR/soak" <headless_ipc built with debug assertions> --data-dir "$TMPDIR/soak/Library/Application Support/dev.knobas.desktop" --port 5733 &
curl -X POST http://127.0.0.1:5733/invoke -d '{"cmd":"update_source","args":{"id":"live-gitea","patch":{"base_url":"http://127.0.0.1:3973"}}}'
psql <the copy's database url> -c "<the update soak-repo.sh printed>"       # the mirror's main at the big commit
curl -X POST http://127.0.0.1:5733/invoke -d '{"cmd":"set_checkout_override","args":{"entityId":"live-gitea:scale-commerce/cart-service","path":"<dir>/clone"}}'
just soak --real 5733 --repo live-gitea:scale-commerce/cart-service                  # ten minutes, then the tour
just soak --real 5733 --repo live-gitea:scale-commerce/cart-service --minutes 40 --size 2560x1440@1.25
```

- **The pull requests' records** (`pulls.json`) come from the backend itself, as for the inner pages:
  `standin-repos.py --out <dir>/repos --port 5733 --pulls pulls.json --pr scale-commerce/cart-service#124 …`.
- **A fresh copy a run.** The browsing writes visits, and a backend that has answered a tree keeps it.
- **Six requests at once.** Headless Chrome sends at most six requests to the backend at a time, so a burst of reads
  the app's own window would send together (300 folders read again) reaches the backend six at a time here. The
  page's side of such a burst, its main thread's time and the hover through it, shows in full; the backend's side does
  not. `crates/knobas-app`'s own tests hold that (`folders_asked_at_once_read_the_tree_once`).
- **The fixture's bridge kept every listener's callback** until this pass, and with it the page that listened: a soak
  over it grew by 2,500 nodes and 1.2 MB a minute that the app's own window never held. Tauri drops the callback with
  the listener, and so does `fake-tauri.ts` now; a soak's node and heap growth is the app's.
- **The lines.** The calls a run's end asks and their growth hold the fault itself whatever else the machine is
  doing (25 calls against 113 after ten minutes of the old re-read). A hover's `felt` lines are Björn's targets, 100, 100
  and 200 ms, and 300 through a return: a quiet Mac measures 18, 21 and 23 ms at rest, 27 through a run's end and 170
  through a return, and one at a load of 40 from other sessions 66, 24 and 33, 128 and 284. The `cost` lines hold the
  main thread's share of a hover at rest.
- **Read `afterSync` and `afterReturn`, not `hover`,** for a page that reads again too much: a hover at rest is two
  restyled elements whatever the page holds. A return's hover includes the return's own first frame, which
  `open-budget`'s `return` rounds hold.

`everything-part`, `everything-loose`, `everything-typo` and `everything-twenty` (the fuzzy-search pass, 2026-11-19,
`docs/decisions/2026-11-19-names-are-found-as-a-picker-finds-them.md`) press the last key that changes the list of a
part of a name (`syste` to `system` for the `DesignSystem` pipelines), of an abbreviation no word holds (`obssta` to
`obsstac`), of a word with two letters swapped, which the one-typo pass answers (`shcedule` to `shceduler`), and a
text's twentieth character. The names are read in memory beside PostgreSQL's words, about 2.5 ms a key, and the rows
they choose by key. Their lines are the letters', 70, 100 and 130 ms. A press that asks for the rows the letter before
drew (`obsstac` to `obsstack`) gives the probe no frame to time, so each case's words were screened for it.

## On a real database

**The saved home** is `~/Library/Caches/knobas-perf/scale-db/final-home`, Björn's scale (`testenv/README.md`,
*Björn's scale*): 39,770 items (20,007 Jira tickets, 5,032 Confluence pages, 62 Gitea repositories with 2,886 issues
and 1,707 pull requests, 2,620 TeamCity builds, 218 monitors), at the head's schema. Its sources keep the live
products' addresses, their credentials are in the profile's `dev-secrets.json` and none of them syncs by itself (a
ten-year interval). `<saved home>` below means that path. Its dump is beside it (`scale-final-home.dump`), and
`testenv/scale-db-restore.sh <dump> <new home>` rebuilds the home from the dump, migrated to the checkout's head, in
about a minute. That is the way to bring it to a newer schema, and the way back after a loss: the first copy, under
`/private/tmp`, was deleted by macOS's periodic clean-up on 2026-11-15.

```sh
cp -cR <saved home> "$TMPDIR/home"                        # an APFS clone, never the original
mv "$TMPDIR/home/Library/Application Support/dev.knobas.desktop/demo/dev-secrets.json" "$TMPDIR/"   # no sync while measuring
HOME="$TMPDIR/home" cargo run -p knobas-app --features test-util --example headless_ipc -- \
  --data-dir "$TMPDIR/home/Library/Application Support/dev.knobas.desktop" --port 5411
just frame-budget --real 5411
curl -X POST http://127.0.0.1:5411/quit
```

The scenarios name the saved scale database's pages (`#/page/live-confluence%3A362334`, `#/docs/space/SCLENG`,
a TeamCity pipeline); on the fixture those find nothing and are left out of its lines.

### The perf estate

The saved home holds no asset. The Assets places press, search and scroll a tree made for them, the perf estate: one
site, 8 hypervisors, 60 VMs on each, 300 containers on the first VM and 4 on every other. That is 2,705 assets, every id
starting `asset:perf-`. Until #2763 nothing loaded it, and the open budget failed 18 lines with "never useful" and
"nothing to press".

```sh
node testenv/perf/perf-estate.mjs --port 5411
```

It imports `testenv/estate.json` (20 assets) and then the perf estate, through the running backend, and ends with
`perf-estate: ready`. Run again on the same copy, it says both are there already and writes nothing. It takes both
because the tree needs two roots: the app opens a lone root by itself, so `asset` would press a row that is open already
and time nothing. It writes to whatever home the backend has open, so start the backend on a copy, never on the saved
home.

| Budget, with `--real <port>` | Its Assets places | Runs the step itself |
|---|---|---|
| `just open-budget` | `assets`, `asset`, `asset-long` | yes |
| `just keys-budget` | `assets-letter`, `assets-two-letters` | yes |
| `just frame-budget` | `assets-column`, `assets-filter` and the switch to `#/assets`, not in a plain run: ask for them with `--only assets`, or `--all`. The scrollers' audit of every run opens the long column too | yes |
| `just moves` | `assets`, `assets-nav`, `asset`, `cols-assets-column`, all optional | no: run it by hand first to have them |

**The Assets places from nothing**, for somebody who has never run a budget. You need the saved home (above), Google
Chrome, `just`, rustup, a newer bash than macOS's own (`brew install bash`) and `npm ci` run in `app/`. Use one terminal
throughout, at the root of the checkout you want to measure. Each block waits for the one before.

1. Build the backend.

   ```sh
   env -u RUSTUP_TOOLCHAIN cargo build --release -p knobas-app --features test-util --example headless_ipc
   ```

2. Copy the saved home into a new folder, and move its secrets out so that nothing syncs while you measure.

   ```sh
   run=$(mktemp -d)
   data="$run/home/Library/Application Support/dev.knobas.desktop"
   cp -cR ~/Library/Caches/knobas-perf/scale-db/final-home "$run/home"
   mv "$data/demo/dev-secrets.json" "$run/"
   ```

3. Start the backend on the copy. Its first start migrates the copy to the checkout's schema, so give it a minute.

   ```sh
   HOME="$run/home" KNOBAS_UPDATE=off target/release/examples/headless_ipc --data-dir "$data" --port 5411 --timings "$run/ipc.jsonl" > "$run/backend.log" 2>&1 &
   ```

   Run this until it prints `{"ok":[]}`, an empty asset tree; until then the backend refuses the connection or answers
   with an error. If a few minutes pass, read `"$run/backend.log"`.

   ```sh
   curl -X POST http://127.0.0.1:5411/invoke -d '{"cmd":"asset_tree","args":{}}'
   ```

4. Run the places. The run loads the fixture's page and the perf estate first, so look for `perf-estate: ready`. Leave
   `--only ...` out for every place.

   ```sh
   uptime
   just open-budget --real 5411 --only assets,asset,asset-long --out "$run/results"
   uptime
   ```

5. Stop the backend, keep what you want from `"$run/results"`, and delete the folder.

   ```sh
   curl -X POST http://127.0.0.1:5411/quit
   wait
   rm -rf "$run"
   ```

`nothing to press` or `never useful` means the tree isn't in the copy. A line over its budget is a timing, and counts
only from a quiet machine, so write both `uptime` loads beside the numbers.

## In Edge or WebView2 on Windows

What the Mac cannot show: whether a list scrolls on the compositor at 100% scale. On a person's own PC, from one
scratch folder, and only while they are away:

1. A portable `node.exe` in the folder (the official zip, unpacked), and this folder's files beside it.
2. The built app in the folder, served on loopback: `node serve.mjs <app> 5412`. Loopback only, so Windows asks no
   firewall question.
3. For real data, the Mac's windowless backend through the WSL box: `ssh -N -R 127.0.0.1:5411:127.0.0.1:5411 <wsl
   host>`; Windows reaches WSL's loopback.
4. An Edge of the run's own, on its own profile folder, as an app window with
   `--remote-debugging-port=9444 --user-data-dir=<folder>\edge-profile --app=http://127.0.0.1:5412/?fake-ipc&fake-real=5411`.
5. `node.exe run.mjs --attach 9444 --match http://127.0.0.1:5412 --throttle 1,4,6 --guard "powershell.exe -NoProfile
   -File guard.ps1" --out <file>`: the guard runs before every scenario and stops the run when the last input in the
   session is under five minutes old.
6. The soak. With no window at all (the hover-lag pass ran it so, 2026-11-16, under the PC's timing lock): the probe
   starts a headless Edge of its own from the portable Node where `KNOBAS_CHROME` names `msedge.exe` (through WSL
   interop, `WSLENV=KNOBAS_CHROME`). `launch()` cannot stop it on Windows, so stop the processes whose command line
   holds the run's profile folder afterwards. Or in the app window of step 4 (`--attach` loads the page afresh with
   `?fake-hooks`, at the size the window has):
   `node.exe soak.mjs --attach 9444 --match http://127.0.0.1:5412 --app "http://127.0.0.1:5412/?fake-ipc&fake-hooks&fake-real=5411#/code"
   --repo <entity id> --minutes 15 --out <file>`, the backend's repository built and pinned on the Mac as *The soak* says.

`win/` has the three PowerShell helpers, for a `scripts` folder one below the scratch folder: `guard.ps1` (go on only
if the last input is five minutes old or the run's own), `wake.ps1 -Do wake|hold|release` (a pointer move of zero
pixels to turn the display on, refused unless the person is away, and a hidden holder that keeps it on). The display
must be on: with it off Windows presents nothing and the page idles at about 167 frames a second on a fallback timer.
Remove the scratch folder at the end.

## WKWebView (`wk/`)

WKWebView has no DevTools protocol, and it scrolls on a thread of its own, so what it shows takes a recording of the
window. The Mac report's instruments:

| File | Does |
|---|---|
| `wkhost.swift` | a bare WKWebView window on a URL; `--uncap` turns off WebKit's 60 fps preference before the web view is made |
| `kn.swift` | real wheel input at the HID level, one event a display refresh, and the window's frames through ScreenCaptureKit: how far a column of pixels moved in each shown frame (`kn scroll <pid> X Y PX_PER_SEC SECONDS --hid --capture --strip`) |
| `serve-probe.mjs`, `probe-page.js` | the app served with the probe first in its `<head>`, evaluated over HTTP (`POST /__probe`), since there is no protocol to drive it with |
| `host.sh` | `start [--uncap] [HASH]`, `stop`, `js`: the fixture at scale in `wkhost` |
| `self-scroll.mjs` | the Tickets list with every row loaded under a real wheel scroll, several runs, with the list's row changes counted |

Build the tools with `swiftc -O wkhost.swift -o $WORK/tools/wkhost` and `swiftc -O kn.swift -o $WORK/tools/kn`. They
post real input and record the screen, so the Mac must be free: nothing else of yours on screen, and the pointer goes
where the scroll is. The report measured the native AppKit table at 109.5 to 112.7 shown frames a second with the
same input, which is this method's ceiling on a 120 Hz panel.
