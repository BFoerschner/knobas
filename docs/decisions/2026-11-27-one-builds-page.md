# 2026-11-27: Builds is one page, and a run is unread in one of five bubbles

**Asked (Björn, #2554).** Builds' *Recent* (2026-11-25) jumped when you switched to it and back, had no rail, and was
slow to open. He also asked for a way to see at a glance what ran and failed since he last looked.

**Before.** Two views behind a switch, *Pipelines / Recent*: a pipeline's page beside the rail, or one table of every
run with no rail. Only a finished failure could be unread. The top bar counted the pipelines whose newest run failed
unread. There were three *Mark all as read*: the rail's icon, the pipeline header's button and Recent's bar.

**After.** One page (spec #2566, mockup `mockups/builds-recent/`). The rail stands at every scope. Its first row is
*All pipelines*. Whatever row it has selected is whose runs the table lists, newest first: every pipeline's, a
folder's, or one pipeline's on its own page. A run is unread until it is opened or marked, and an unread run counts in
one of five bubbles: blue running, green passed, yellow passed with warnings, red failed, grey cancelled. The top bar
shows one bubble. The rail has five columns. A run row carries a dot. There is one *Mark all as read*, the filter
bar's last control. The read model is [ADR-0063](../adr/0063-a-run-is-unread-until-opened-or-marked-and-counts-in-one-of-five-bubbles.md).

## Björn's answers

On the mockup's nine open questions (#2554, 2026-11-27: "approved, build it"; the designer's defaults stand):

1. A run swept by *Mark all as read* while it runs asks again if it later fails. Only opening it counts as having looked.
2. Green numbers and dots stay for the visit and clear when Builds is left.
3. Opening a failed run reads it, and its Inbox line goes with it: read and *Done* stay one row.
4. A bare Builds opens on *All pipelines* the first time in a session.
5. The rail stays beside the runs. It can be dragged narrow, not folded away.
6. The rail keeps *Failing* and *Running*. The bar keeps *Result*.
7. No tests column at 1440 px. It comes back from about 1525 px, not swapped with who started the run.
8. A number in the top bar may push *Docs*, *Monitors* and *Time* right, as the Inbox's does.
9. The rail's first row is *All pipelines*, not *Recent*.

Also accepted with the mockup: one *Mark all as read* at the end of the filter bar, the rail's times hidden at a
window of 1240 px or less, and a folder's shared name prefix cut first.

Later the same day:

- **Five states, not three** (#2567). Passed with warnings is its own state, yellow, and cancelled is grey. Both can be
  unread. Queued is in no bubble.
- **One bubble in the top bar** (#2568), replacing the mockup's up to three numbers: the total of unread runs, in the
  colour of the most critical state among them (red, yellow, green, grey; blue only with nothing finished unread). On
  hover or keyboard focus it shows the counts by state, red first and blue last, each hidden at zero. After
  *Mark all as read* there is no bubble. The rail keeps a column per state.
- **`Esc` is not Back** (#2559). `Esc` goes one level up the page's own section. A run goes to its pipeline, and a
  pipeline or a folder goes to *All pipelines*, whatever opened it. This overrules the mockup's *Back* and the spec's
  story 22, which had `Esc` from a run land on the scope it was opened from. The way back to that scope is `⌘[`, or
  the top bar's *Builds*, which comes back to the scope the run was opened from.

## What the tickets built

What the spec's tickets shipped, so this record says what the page does. These are not Björn's rulings. The agents'
rulings behind them stay on each issue and its PR under **Rulings**, with their reasoning and the cost of reversing
them, and are not recorded here (`README.md`). Where one of them settles the read model, ADR-0063 binds.

- **The read model** (#2567, ADR-0063). Any run can carry one mark. The mark records how it was got (*opened* or
  *marked*) and whether the run had finished. A mark taken while the run ran takes only its blue. A finished status
  that fits no colour is grey: TeamCity's undeclared `ERROR` lands there. Opening a run writes no activity line.
- **Green's instant** (#2568). Green, yellow and grey count the runs that ended after Builds was last left. A source's
  first sync, and the sync after a restore, are history and turn nothing green. The backend holds the visit
  (`builds.seen.visit`) and hears a section change 600 ms after it, the last one only. An upgrade marks read every
  finished run that did not pass, except each pipeline's newest, so red starts where the old count stood.
- **The toast** after *Mark all as read* counts the rows written plus the green, yellow and grey the instant cleared.
- **The first open** (#2569, #2569b): about 60 runs first, the rest of the 200 once those have painted. Numbers are in
  `2026-11-27-builds-first-open.md`.
- **A folder's address** (#2570): `#/builds/folder/<source>/<group>/…`, or `#/builds/folder/~repo/<repository>` By
  repository. A folder lists every pipeline under it, whatever the rail's chips keep. Its name selects it and opens it.
  A bare `#/builds` draws the last place stood on without rewriting its address.
- **The rail's read** (#2571): `rail_pipelines`, each pipeline's latest run and its runs in flight, without the
  twelve-run strip.
- **The run row** (#2572): the folders end and the name starts at one vertical line. The folders give way from their
  start, then the name's lead, then its last word. A name's last word is what follows its last `_`, space, `-` or `.`,
  else what follows its last small-to-capital step. The folders link to the pipeline's own folder. The columns step by
  the table's own width (1000, 1180 and 1300 px).
- **The rail's columns** (#2573): five on every row, in the top bar's order (red, yellow, green, grey, blue), 16 px
  each. A zero keeps its room unseen, and past 99 a cell says 99. *Mark all as read* zeroes a scope's columns at once.
  One run's mark changes them when the next counts read answers, about 30 ms after its write.
- **Live rows** (#2574): a run in flight fills a bar of its pipeline's usual time beside a ticking clock, and its row
  keeps its place when it starts or ends. `m` takes a running run out of the blue or puts it back. It does nothing on
  a passed run.
- **One *Mark all as read*** (#2575): the bar's last control at every scope. At *All pipelines* it marks everything and
  needs no list from the page. At a folder it marks the folder's pipelines, and at a pipeline, that pipeline. With a
  filter on it marks the runs listed that are in a bubble, by id. At a folder whose pipelines are still being read it
  is held (`aria-disabled`, its tip says why), never every pipeline. A rail row's right-click keeps *Mark N runs as
  read*, N its red and blue from the counts, with no item at none. Its press also moves the pipelines' instant, so the
  row's columns go empty and the toast counts the green too.

## Superseded

- `2026-11-25-recent-runs.md`: the switch and its kept choice (`knobas.builds.view`), the rail-less page and its own
  header and count, and `Esc` *Back to Recent*.
- `2026-11-17-mark-builds-as-read.md`: who can be unread, opening reads nothing, the top bar's count of pipelines,
  the fold's *N failing*, and the rail's and the header's *Mark all as read*. Each is marked there.

## Timing

*Mark all as read* at *All pipelines*, the bar's control, on the Mac: headless Chrome at 1440x868@1, the release
windowless backend over the saved scale database (91 pipelines, 2,620 runs; 513 red and blue rows written), real
presses, 7 each, medians at 1x / 4x / 6x (`testenv/perf/runs-read.mjs`, 2026-11-28). The lines are the 2026-11-17
table's; the probe holds the Mac to half of them.

| Press, to the frame that shows it | ms | Line |
|---|---|---|
| *Mark all as read* (no number in the rail or the top bar, no dot on a run listed) | 33 / 40 / 56 | 100 / 100 / 200 |
| its toast, after the backend's write | 66 / 82 / 85 | 100 / 200 / 300 |
| *Undo* (the rail's numbers back) | 33 / 41 / 57 | 100 / 100 / 200 |

The toast at 1x is over the Mac's half line (50 ms). It waits on the backend: `mark_runs_read` of everything wrote 513
rows in a median of 27 ms (22 to 38), `move_seen` 0.7 ms. *Undo* drew its numbers only when its writes and the next
count had answered (66 / 100 / 104 ms) until it drew back the counts the press took, at once.
