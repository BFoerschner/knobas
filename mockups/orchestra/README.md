# Orchestra in knobas

A clickdummy, 2026-11-30. Mockup: [index.html](index.html), on the app's own stylesheets. Nothing here is built. Björn went through it on 2026-11-30, changed it in several places (the notes below name them) and wants it built: this is the picture to build from, and the open questions at the end are what a spec has to settle first.

One page for a soffico Orchestra integration server: find a process, see why it stopped, read its messages in the Code page's viewer, fix it, watch it finish.

What Orchestra can do was taken from `gruessung/orcui`: the 25 WSDLs, the generated catalog (`pkg/orchestra/catalog`), the record shapes of its service layer and `BACKEND-CHANGES.md`. Its TUI, its desktop UI, their screenshots and `docs/orcui-zusatzfunktionen.html` were not opened. Its README was read, and it lists in prose what the two frontends do. No layout here comes from there.

Open `index.html` as a file or from a static server at the repository root. The yellow bar jumps to the screens, makes the server go silent and switches the theme. `?theme=light|dark` does the same from the address, `&bar=0` hides the bar. `#/prod/p/hero` and `#/prod/p/edifact` are two processes whose ids change with every load.

## It is live

`data.js` is a small simulation of four servers: `prod-01`, `stage-01`, `dev-01` and `dev-02`. Processes start, walk their steps and end. The three that are not production are quiet. On `prod-01`, SAP PI went away seven minutes ago: five orders got a 503, the channel `SAP_PI_OUT` of the scenario *Order processing* stopped itself, and every process of that scenario that reaches the channel has stopped since, new orders at *Send order to SAP* and order changes at *Send change to SAP*. The count grows while you watch.

The fix is two presses, and the page says which: *Start SAP_PI_OUT*, then *Recover all…*. Try a single *Recover* first to see it stop again at the same step.

The page never reads the simulation's state directly. It asks through read functions that answer a copy, as an adapter would answer `getProcessInfosLazy`, so what is drawn changes only when the page reads again.

## Six ideas

### 1. The page follows Builds

Scenarios are what pipelines are on Builds, scenario groups are folders, a process is a run. So the rail is the scope (a source, a group, one scenario), and what it has selected is whose processes the one table lists, newest first.

The rail is one tree (Björn, 2026-11-30: "just like the docs page when we'd mix xwiki and confluence"). A source is a top row, named as its reader named it in Settings › Sources (`prod-01`, `stage-01`, `dev-01`), and its name is the place that lists every process of that source. Beneath it stand its scenario groups, their scenarios and its server. There is no switch between sources and no *All scenarios* row. A source that is shut in the rail reads nothing live and keeps the counts of its last sync; opened, its counters are read with the page's, one cheap call. A source that does not answer says so on its own rows, and the others go on.

The rail stops at the scenario because the API does. Channels, landscape entries, timers and the five process counters are a scenario's (`getAdapterInfo(scenario)`, `getLandcapeInfo(scenario)`, `getTimings(scenarioId)`, `getCumulatedInfo`), and none of those services names a process model. A scenario's process models show as a column of its table, on each process, and in a channel's row as the models that have a step on it. This is the layout of `mockups/builds-recent`, with its three bubbles in fixed columns down the rail: blue running, amber needs recovery, red aborted. A bubble is pressed for that scope with only that state.

A process opens as a run does: crumbs, title with its state, the steps bar, a problem block, tabs. `J` and `K` step through the list you came from, so twelve stopped orders are twelve key presses.

Server-wide things (system events, health checks) are one row at the rail's end. A scenario's own things (channels, landscape, timers) are tabs beside *Processes*.

### 2. A shown page is watched, and that is not the sync

Björn's ask: a source that syncs every few minutes, and a process list that refreshes every 5 seconds. Those are two different reads, and the page says so in one place, the *Live* control where a page's *Refresh* stands.

| | When | What | Kept |
|---|---|---|---|
| **The sync** | every 5 min, in the background | scenarios and groups, channels, landscape entries, timers, health checks, and each process that stopped, with the step it stopped at | the mirror: search, links, the Inbox, a restart of knobas |
| **A watch** | every 5 s, only while the page is shown and the window is in front | the rail's counts, the process list, channel states, a running process's trace | memory, as any live read (ADR-0032) |
| **On a press** | never by itself | a message's content, a log file, a thread dump, a health check run | memory |

The rules of a watch, as drawn:

- **The reader sets the pace.** 2 s, 5 s, 15 s, a minute, or only on `R`. The source sets the default. `L` pauses.
- **A page may have a pace of its own.** A running process reads every 2 s, the server page every 15 s, a landscape form every minute and never while it is being edited.
- **Nothing is read while nobody looks.** A hidden window reads nothing and reads once on its return.
- **After a write, faster for a while.** 2 s for 20 s, which is ADR-0031's read-back of a started run.
- **A silent server costs less each time.** The pace doubles up to a minute. The page keeps what it last read under one line that says from when (ADR-0042's held line), and the status bar names the source.
- **At most 4 requests at once.** orcui's client holds itself to that, because older servers fell over under bursts.

What one tick of the process list costs: `getCumulatedInfo` once (five counters a scenario, which feed every bubble and pill), `getProcessInfosLazy` once, and `getProcessInfosForProcessIDs` once for rows that left the page's window.

### 3. Nothing moves under the reader

A list that changes every 5 seconds is unusable if it shifts. `landRows` in `app.js` is the rule:

- A row that changed is redrawn in place and tinted once.
- A row that stopped matching the filter stays, in its new state, until the reader filters again. Recover a row under *Needs recovery* and it does not vanish from under the pointer.
- New rows join at once while nobody is on the list. While the pointer is over it, or a row is selected or picked by key, they wait, and join the moment the reader is off it. There is nothing to press and no *Show N new* (Björn, 2026-11-30: "it's bad", and the Inbox lost it too).
- Scrolled down, new rows join above and the rows in view keep their place (the app's `landInPlace`).
- Every row is one height, so a row that starts to wait does not grow when its *Recover* appears.
- A running row's duration counts between reads, so it is never a frozen number.

### 4. A message is a file

A message opens in the Code page's file viewer, not in a dialog of its own. `viewer.js` is a hand port of what the app has, with its classes: the file view's header, *Render as*, the pipeline bar, the XML view's lines with folds, the way down, *Levels* and the query, the value viewer, and a command's run in a dialog.

The steps run for real on the message's bytes. Four messages show why this matters for an integration server:

| Message | What it is | What the viewer does |
|---|---|---|
| `sapResponse` | 213 bytes of gzip | a hex dump, and the offer *Unwrap with gunzip*. Then add `jq` and type `.maintenance.since`. A bad filter names the step, its stderr and its input. |
| `desadvIn` | an EDIFACT interchange in ISO 8859-1, on one line | `M�ller`, and the offer *Read as Windows-1252*, because its `UNB` names `UNOC`. Then the reader's own command step *One segment a line*. *Run…* counts the segments and names the line that is wrong. |
| `orderXml` | openTRANS with a PDF in base64 inside | the XML view. The value's chip says *PDF in base64, 1.2 KB*; pressed, it opens in the value viewer through `base64 decode`. |
| `idocOut` | an IDoc on one line | *Source* shows the one line. The XML view lays it out and says so. |

What is new for a message, against a file:

- **The chain starts at a message's bytes.** `getMessageData` answers base64 on the wire; the adapter decodes it, so the first box is `bytes` as for a file.
- **A default is kept for a variable.** A message has no file name to match. *Save as default for `desadvIn` in Shipping…* keeps the chain for that variable of that scenario, or of every scenario. Open the same variable in another process and it is applied, and the bar says so.
- **A command gets the message on stdin**, as the pipeline gives it. There is no checkout, so only commands that read stdin are offered (ADR-0060's `{file}` has nothing to name).
- **Nothing decoded rests.** As ADR-0059 says of a value.

### 5. Variables are read by step

A process has two kinds of variable, and the trace carries both on every entry (`ProcessTokenInfo.processVariables` and `localVariables`): the process's own, which every step sees, and a token's, which only that path of execution sees. An entry lists every variable with its value at that moment (Björn, 2026-11-30), so the page gets a step's whole state from one entry and a change by comparing it with the entry before.

The *Variables* tab has three views of the same data, because no single one holds for both a process of six steps and one of sixty:

| View | What it is | Good for | Where it stops working |
|---|---|---|---|
| **Grid** | A row is a variable, a column is a step. A value stands only where a step set or changed it; a line after it means it still holds. | Seeing the whole process at once: a row is one variable's life (`status`: *received*, *valid*, *mapped*), a column is what one step did. | Past about ten columns it scrolls sideways, and it needs the whole trace. |
| **At a step** | The steps down the side, and every variable as the picked step left it: what it changed first, with what the value was, then the rest with the step that last wrote each. | A long process, and the question *what did it hold when it stopped*. It is one trace entry, so it needs a page of the trace and not all of it. | It shows one moment. A variable's whole life is a press away, in its history. |
| **Changes** | Every write as a row, in the order it happened. A variable's name narrows the list to it. | *When did this change, and from what*, and reading a loop's counters down a column. | It says nothing of what did not change. |

The page picks the grid up to nine steps and *At a step* beyond, and keeps the reader's choice once made. Nothing picked follows the process: a running one shows its newest step.

Around the three views:

- **A cell or a name opens the variable's history**: each write with its step and time. For a message it offers that version and *Compare with the version before*.
- **The trace names each change under the entry that made it**: `status valid → mapped`, and a message as the chip that opens it. A local variable's box is dashed.
- **A message is immutable, so a variable written again holds a new one** (Björn, 2026-11-30). *Messages* lists both versions in the order they were written, the viewer's header gets *Compare with before*, and the comparison is the app's diff. *What did this step do to the order* is one press.

Views that were weighed and not drawn: a variable as a line over time (worth it for a number, such as a counter, and for nothing else); two steps picked and compared, which *At a step* with its *Before* column covers for neighbours; a lane for each token where a process runs several paths at once, which needs a process that does.

### 6. A process of many steps

`#/prod/p/long` is a cycle count of 38 steps: one step, then a loop of twelve passes over three steps, then one more. What changes for it:

- **A pass of a loop is the unit, not a step.** The page folds a run of steps that repeats the same activities into passes. The steps bar draws the loop as one segment with a tick for each pass, the grid gives a pass one column (twelve, not thirty-six), and the list of steps groups by pass.
- **A row draws a bar that fills** in place of one mark a step, past ten steps, with *step 21 of 38* beside the step's name.
- **A step says its pass**: *Compare with SAP* `B03`, in the row, the title, the problem block and the trace.
- **The diagram draws a loop once**, as the model has it, in a frame that says how often it ran and which pass the process is in.
- **The variables open *At a step***, on the step it stopped at.

The mockup's adapter knows a step's pass from its own data. A real one would find passes in the trace: the same activity ids, in the same order, again. What a pass is called (here the zone) would be a variable the adapter is told to name it by, or its number.

Not drawn: a trace of hundreds of entries folded by pass, a process with a subprocess, and a message variable with dozens of versions, which *Messages* would have to fold under one name.

## What makes the common jobs short

| Job | Presses |
|---|---|
| What is wrong on `prod-01` | none. The nav's bubble, the rail's amber column, the banner over the list. |
| Why does this order wait | one. The row already says the step and the error; the page adds the exception, how many others wait there and whether the step's channel is stopped. |
| Fix a stopped channel and what it held up | two, from the list or from any of the processes. |
| Find an order by its number | `/`, type a part of it, `Enter`. One match opens; several leave you on the first row. From anywhere in knobas the launcher finds a stopped one, since the sync mirrors those. |
| Read what was sent | one from the row (*Messages*), `[` and `]` between messages, `J` and `K` between processes on the same tab. |
| Fix a broken message and go on | *Recover with changes…*: the token's variables and the message the step reads, as text. |
| Change a timeout | the scenario's *Landscape* tab. *Test* before *Save*, the change shown as was and is, the old version one press away. |

The banner is a guess the adapter makes, and it says only what it can read: processes of a scenario wait at steps that use one of its channels, whichever process model they run, and that channel is stopped. The API has no field that links a step to a channel (see the questions).

## Writes

Every write goes through the write queue, as on any page. The row or the header says *Recover queued*, then *Recover sent*, then the next read shows the state itself (an echo). While the server is silent a write waits, and the status bar says *1 write waits for prod-01*.

*Recover* asks nothing: it runs a stopped step again with what it had. A bulk recovery, *Skip the step…*, *Abort…*, *Delete…*, stopping a channel and deactivating a scenario ask first, each in a sentence that says what will not happen afterwards.

## What the screens read and write

| Screen | Operations |
|---|---|
| The rail's counts, the pills | `ProcessMonitoring.getCumulatedInfo` |
| The process list | `getProcessInfosLazy` (scenario, state flags, business key, date range, `size`, `start`, sort), `getProcessInfosForProcessIDs`, `getAllBusinessKeyValues` for the field's hits |
| A process | `getProcessInfosForProcess`, `getProcessTokenInfo`, `getBusinessKeys`, `ProcessRecoveryIF.getRecoveryList`, `getLocalVariables` |
| Its variables by step | the same `getProcessTokenInfo` answer: each entry's `processVariables` and `localVariables`, compared with the entry before. `getProcessStartState` for the *Start* column |
| Its diagram | `getProcessImage`, `getProcessModellInfo` for the node positions |
| A message | `getMessageDataWithLimit`, `getMessageProperties` |
| Recover, with changes, skip | `recoverProcess`, `recoverProcesses`, `recoverProcessToken`, `skipProcessToken`; a changed message through `UploadManager` |
| Restart, abort, delete | `restartProcessInstance(s)`, `abortProcessInstance`, `deleteProcessInstance` |
| Channels | `AdapterMonitoring.getAdapterInfo`, `startAdapter`, `stopAdapter`, `resetAdapterState` |
| Landscape | `LandscapeAdmin.getLandcapeInfo`, `getLandscapeData`, `testLandscapeData`, `storeLandscapeData`, `getLandscapeHistory`, `revertLandscape` |
| Timers | `TimerAdministration.getTimings`, `pauseTiming`, `continueTiming` |
| Activate, deactivate | `DeploymentService.activateScenario`, `deActivateScenario`, under a deployment token |
| The server | `ServerLifecycle.getServerInfo`, `SystemEventMonitor.loadSystemEventsLazy`, `loadErrorContext`, `loadScenarioContext`, `deleteSystemEvents`, `HealthCheckService.getActualChecks`, `executeChecks` |

## Not drawn

The API offers these too. Where each would go:

- **On a scenario's *More*:** suspend and resume single triggers, the scenario file, deploying a new version with its token's progress, the deployment history, lookup tables, users, roles and groups, its registered services.
- **Tabs of the server page:** environment settings, log files (on a press), the thread dump (on a press), cluster nodes and cells, signals and topics, KPI timelines, alert rules, the long-time archive as a second scope of the process list.
- **Left out on purpose:** `DatabaseMonitorService.executeSQLQuery`, and every operation the catalog marks internal.
- **The launcher** finding a process by its business key beside tickets and docs. It follows from the sync mirroring stopped processes.

## What knobas would need

1. **A page an adapter brings**, with a nav entry (#2635). This mockup does not answer how. It shows what such a page has to be able to do: a rail of its own, live lists, writes with echoes, and the app's viewers on its content. A second mockup of the same day, `mockups/adapter-page`, asks the other question on the same server: how an adapter composes a page from blocks. It is not on this branch.
2. **The watch** as a named thing: a page's read with a pace, the reader's control over it, and its rules above. ADR-0042 already reads behind what a page draws, and ADR-0031 already follows a started run every 2 and 5 s. A watch is that, asked for by a page instead of by a write.
3. **A file that is not in a repository.** The viewer takes bytes, a name and where it came from. The pipeline's cache key is (sha, path, steps) today; a message needs (source, message id, steps).
4. **A pipeline default by something other than a file pattern.** Here: a variable of a scenario.
5. **Commands on stdin with no checkout.** ADR-0060 runs a command in the checkout. A message has none, so the working directory would be the temp folder, as a renderer's is.
6. **Drawing parts** the app lacks: the trace (a timeline with a tone and a step's heading), the steps' pips in a row, a typed form on a page with *Test*, *changed* marks and a history, the model's picture with a way laid over it. The steps bar, the problem block, the panels, the filter bar, the tables and the row's actions are the app's as they are. `HeldOrder`'s *Nobody pointing* rule is the list's, without the button.

## Open questions

1. **Does a watch write the mirror?** A tick sees a process stop before the sync does. Writing it at once would put it in the Inbox within seconds. The sync alone writes the mirror today (ADR-0031).
2. **Who says a step uses a channel?** The banner needs it. Nothing in the API links the two. The mockup's adapter knows it from its own data; a real one would read the scenario file, or compare the failing trace entry's source and text with the scenario's channels.
3. **Is 5 s right for a real server?** `getProcessInfosLazy` has `countIsEstimated`, so an exact count is not always cheap. The pace should be measured on Björn's server, not guessed.
4. **Does the tree hold for many sources?** Four are drawn. With twenty, the shut ones are a line each, which is fine; whether their counts should come from the sync or be read now and then is open. There is no place yet that lists what waits across every source at once, other than the nav's bubble.
5. **What is a process's key when a scenario has several business keys?** `MonitorProcessInfo.businessKey` is one string of unstated format; `getBusinessKeys` gives names and values, a call a process.
6. **Should *Recover* on a row ask?** It asks nothing here, since it only retries. On a production server someone may want it to.

## Assumed, to be witnessed on a real server

From the API digest, each of these was not stated in the sources:

- Whether business key matching is exact or by part, and which timestamp the date range filters.
- State codes beyond 2, 3, 9, 10 and 18, channel states beyond 1 and 2, and every timer code.
- How an uploaded message is named in `recoverProcessToken`'s variables.
- That a trace entry lists every variable with its value, and that a message variable written again holds a new message id. Both are Björn's reading (2026-11-30) and what the page is built on; neither was seen on the wire here.
- How large a long trace is when every entry carries every variable, and whether `getProcessTokenInfoPaged` is quick enough to read only the entries around one step.
- Whether `getLogFileData` answers at all: orcui's author saw it come back empty.
- The unit of `messageLimit`, and what comes back for a message over it.
- Which role each operation needs. The mockup offers every write to everyone; the real page would draw an undeclared one absent, as ADR-0020 rules.
