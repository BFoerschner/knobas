/*
  app.js: the Orchestra page. The shell around it (top bar, status bar) is knobas's; everything under `.tf-main` is
  the proposal. README.md has the argument; this file is how it behaves.

  Three ideas carry it:

  1. The page follows Builds. The rail is the scope (every scenario, a group, one scenario), and what it has selected
     is whose processes the one table lists, newest first. A process opens as a run does.
  2. A list that is shown is *watched*: read from the server again every few seconds while the window shows it, and
     only then. That is not the sync, which runs every few minutes and fills the mirror. `watch` below is the whole
     mechanism, and `landRows` is the rule that nothing moves under the reader when a read lands.
  3. A message is a file. It opens in the Code page's viewer (viewer.js) with *Render as*, the pipeline and commands.
*/
(function () {
  "use strict";
  var esc = UI.esc, num = UI.num;
  var $ = function (s, r) { return (r || document).querySelector(s); };
  var $$ = function (s, r) { return Array.prototype.slice.call((r || document).querySelectorAll(s)); };

  var W = null, R = null, page = null, counters = {};
  // Each source's counters as last read, which sources did not answer, and which are open in the rail.
  var counts = {}, silent = {}, openSrc = {};
  var STATE = { 18: ["Running", "info", "run"], 3: ["Completed", "ok", "ok"], 10: ["Needs recovery", "warn", "warn"], 9: ["Aborted", "err", "err"], 2: ["Paused", "", "pause"] };
  var PILLS = [[10, "Needs recovery", "warning"], [9, "Aborted", "aborted"], [18, "Running", "running"], [2, "Paused", "paused"], [3, "Completed", null]];
  var RANGES = [[15 * 60e3, "Last 15 minutes"], [3600e3, "Last hour"], [24 * 3600e3, "Last 24 hours"], [7 * 24 * 3600e3, "Last 7 days"], [0, "Any time"]];

  /* ---------- glyphs: Builds' run glyph vocabulary (`TfRunGlyph`, builds.css `.tf-rg`) ---------- */
  var G = {
    ok: '<svg class="tf-rg tf-rg-ok" viewBox="0 0 12 12" aria-hidden="true"><path class="tf-rg-line" stroke-width="1.8" d="M2.5 6.3l2.4 2.4 4.6-5.2"/></svg>',
    err: '<svg class="tf-rg tf-rg-err" viewBox="0 0 12 12" aria-hidden="true"><circle cx="6" cy="6" r="5.5" fill="currentColor"/><path class="tf-rg-x" stroke-width="1.6" d="M4 4l4 4M8 4l-4 4"/></svg>',
    warn: '<svg class="tf-rg tf-rg-warn" viewBox="0 0 12 12" aria-hidden="true"><circle cx="6" cy="6" r="5.5" fill="currentColor"/><path class="tf-rg-x" stroke-width="1.6" d="M6 3.1v3.5"/><circle class="tf-rg-dot" cx="6" cy="8.8" r=".95"/></svg>',
    run: '<svg class="tf-rg tf-rg-run" viewBox="0 0 12 12" aria-hidden="true"><circle class="tf-rg-pulse" cx="6" cy="6" r="3.6" fill="currentColor"/></svg>',
    pause: '<svg class="tf-rg tf-rg-muted" viewBox="0 0 12 12" aria-hidden="true"><path class="tf-rg-line" stroke-width="2" d="M4.2 3v6M7.8 3v6"/></svg>',
    off: '<svg class="tf-rg tf-rg-none" viewBox="0 0 12 12" aria-hidden="true"><circle class="tf-rg-dash" cx="6" cy="6" r="4.5" stroke-width="1.4" stroke-dasharray="2 2"/></svg>',
  };
  var CARET = '<svg class="tf-caret" width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M4 6l4 4 4-4"/></svg>';
  var LENS = '<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><circle cx="7" cy="7" r="5"/><path d="M11 11l3.5 3.5"/></svg>';
  function chip(state) { var s = STATE[state]; return '<span class="tf-chip' + (s[1] ? " tf-" + s[1] : "") + '">' + s[0] + "</span>"; }

  /* ---------- addresses ---------- */
  function parse() {
    var p = location.hash.replace(/^#\/?/, "").split("/").map(decodeURIComponent), src = OC.world(p[0]) ? p[0] : "prod";
    // `hero` and `edifact` are the mockup's names for two processes whose ids change with every load.
    if (p[1] === "p") { var named = { hero: OC.world(src).hero, edifact: OC.world(src).parse, long: OC.world(src).long }[p[2]]; return { src: src, view: "process", pid: named ? named.id : p[2], tab: p[3] || "overview", sub: p[4] || null }; }
    if (p[1] === "server") return { src: src, view: "server", tab: p[2] || "overview" };
    if (p[1] === "s" && OC.world(src).scn(p[2])) return { src: src, view: "scope", scope: "s:" + p[2], tab: p[3] || "processes", sub: p[4] || null };
    if (p[1] === "g") return { src: src, view: "scope", scope: "g:" + p[2], tab: p[3] || "processes", sub: null };
    return { src: src, view: "scope", scope: "all", tab: p[2] || "processes", sub: null };
  }
  function scopeHref(scope, tab, sub, src) { var base = "#/" + (src || R.src) + (scope === "all" ? "/all" : "/" + scope[0] + "/" + encodeURIComponent(scope.slice(2))); return base + (tab && tab !== "processes" || sub ? "/" + (tab || "processes") : "") + (sub ? "/" + encodeURIComponent(sub) : ""); }
  function procHref(id, tab, sub) { return "#/" + R.src + "/p/" + id + (tab && tab !== "overview" || sub ? "/" + (tab || "overview") : "") + (sub ? "/" + encodeURIComponent(sub) : ""); }
  function serverHref(tab, src) { return "#/" + (src || R.src) + "/server" + (tab && tab !== "overview" ? "/" + tab : ""); }
  function go(h) { if (location.hash === h) route(); else location.hash = h; }

  function scopeScenarios(scope, w) { if (scope === "all") return null; if (scope[0] === "g") return (w || W).scenarios.filter(function (s) { return s.group === scope.slice(2); }).map(function (s) { return s.id; }); return [scope.slice(2)]; }
  function scopeName(scope) { return scope === "all" ? W.name : scope[0] === "g" ? scope.slice(2) : W.scn(scope.slice(2)).name; }
  function sum(ids, field, w) { var n = 0, c = counts[(w || W).id] || {}; (w || W).scenarios.forEach(function (s) { if (!ids || ids.indexOf(s.id) >= 0) n += (c[s.id] || {})[field] || 0; }); return n; }
  // The first crumb is the page, the second the source: `Orchestra › prod-01 › …`. It ends inside the source's link.
  function rootCrumb() { return '<span class="tf-dim">Orchestra</span><span class="tf-sep">›</span><a class="tf-crumb" href="' + scopeHref("all") + '">' + esc(W.name); }
  // The counters of the other sources open in the rail: one cheap call each, and a source that is silent says so on
  // its own row and nowhere else.
  function readOthers() {
    OC.sources.forEach(function (id) {
      if (id === W.id || !openSrc[id]) return;
      try { counts[id] = OC.world(id).read.cumulated(); silent[id] = false; } catch (e) { silent[id] = true; }
    });
  }

  /* =====================================================================================================
     The watch: a shown page's read, again every few seconds. Not the sync.
     ===================================================================================================== */
  var watch = { every: 5000, paused: false, next: 0, lastOk: 0, lastTry: 0, fails: 0, fail: null, follow: 0 };
  function pace() {
    if (watch.fails) return Math.min(60e3, Math.max(5000, watch.every || 5000) * Math.pow(2, watch.fails - 1));
    if (OC.now() < watch.follow) return 2000;
    if (!watch.every) return 0;
    // A page with a pace of its own (a running process, the server) keeps it unless the reader chose another.
    return page && page.fast && watch.every === 5000 ? page.fast() : watch.every;
  }
  function readNow(how) {
    if (!page) return;
    var now = OC.now(); watch.lastTry = now;
    try {
      var c = W.read.cumulated(), d = page.read();
      counters = c; counts[W.id] = c; silent[W.id] = false; readOthers(); watch.lastOk = now; watch.fails = 0; watch.fail = null;
      drawRailCounts(); page.land(d, how || "tick");
    } catch (e) {
      watch.fails++; watch.fail = e.message; silent[W.id] = true; readOthers();
      drawRailCounts();
    }
    var p = pace(); watch.next = p ? now + p : Infinity;
    drawLive(); drawStatus(); drawHeld();
  }
  function follow() { watch.follow = OC.now() + 20e3; watch.next = OC.now() + 600; }
  setInterval(function () {
    if (!page) return;
    var now = OC.now(), shown = !document.hidden;
    if (shown && !watch.paused && now >= watch.next) readNow("tick");
    drawLive(); tickClocks();
  }, 200);
  document.addEventListener("visibilitychange", function () { if (!document.hidden && page && !watch.paused && watch.every && OC.now() - watch.lastOk > 2000) readNow("tick"); });

  function liveHtml() { return '<span class="tf-or-live" id="live"><button type="button" class="tf-btn tf-sm" data-do="livemenu" aria-haspopup="menu" aria-expanded="false"><svg class="tf-or-ring" viewBox="0 0 16 16" aria-hidden="true"><circle class="tf-or-ring-t" cx="8" cy="8" r="6"/><circle class="tf-or-ring-v" cx="8" cy="8" r="6" pathLength="100" stroke-dasharray="100" stroke-dashoffset="100" transform="rotate(-90 8 8)"/></svg><span class="tf-or-live-w"></span>' + CARET + "</button></span>"; }
  function drawLive() {
    var el = $("#live"); if (!el) return;
    var now = OC.now(), p = pace(), word, cls = "", left = Math.max(0, watch.next - now), frac = 1, title;
    if (watch.fails) { word = "No answer, again in " + Math.ceil(left / 1000) + " s"; cls = "tf-or-live-bad"; frac = p ? left / p : 1; title = W.name + " did not answer: " + watch.fail + "."; }
    else if (watch.paused) { word = "Paused"; cls = "tf-or-live-off"; title = "Not reading. Press L to go on, R to read once."; }
    else if (!watch.every && now >= watch.follow) { word = "On a press"; cls = "tf-or-live-off"; title = "Read only when you press R."; }
    else if (document.hidden) { word = "Waiting"; cls = "tf-or-live-off"; title = "Nothing is read while the window is hidden."; }
    else { word = "Live <b>" + (p >= 60e3 ? p / 60e3 + " min" : p / 1000 + " s") + "</b>"; frac = p ? left / p : 1; title = now < watch.follow ? "Every 2 s for a while after your write, then back to every " + watch.every / 1000 + " s." : "Read again every " + p / 1000 + " s while this page is shown. Last read " + UI.clock(watch.lastOk) + "."; }
    el.className = "tf-or-live " + cls;
    var w = $(".tf-or-live-w", el); if (w.innerHTML !== word) w.innerHTML = word;
    $(".tf-or-ring-v", el).setAttribute("stroke-dashoffset", String(Math.round(100 * (1 - Math.min(1, Math.max(0, 1 - frac))))));
    $("button", el).title = title;
  }
  function liveMenu(btn) {
    var opts = [[2000, "Every 2 seconds"], [5000, "Every 5 seconds"], [15000, "Every 15 seconds"], [60000, "Every minute"], [0, "Only when I press R"]];
    UI.menu(btn, '<div class="tf-rsw-mh">While this page is shown, read it</div>' + opts.map(function (o) { var on = !watch.paused && watch.every === o[0]; return '<button type="button" role="menuitemradio" data-pick="' + o[0] + '" class="' + (on ? "tf-on" : "") + '"><span class="tf-rsw-tick">' + (on ? "✓" : "") + "</span><span>" + o[1] + "</span>" + (o[0] === 5000 ? '<span class="tf-rsw-tag">Default for ' + esc(W.name) + "</span>" : "") + "</button>"; }).join("") +
      '<button type="button" data-pick="pause"><span class="tf-rsw-tick">' + (watch.paused ? "✓" : "") + '</span><span>Paused</span><span class="tf-rsw-kb"><kbd>L</kbd></span></button><hr>' +
      '<div class="tf-or-syncnote"><p><b>This is not the sync.</b> ' + esc(W.name) + " syncs every 5 min and last did " + UI.ago(W.syncedAt) + ". The sync brings what search, links and the Inbox need: scenarios, channels, landscape entries, timers, and the processes that stopped.</p><p>A live read asks " + esc(W.name) + " for this page only, at most 4 requests at once, and stops when you leave.</p></div>" +
      '<button type="button" data-pick="read"><span class="tf-rsw-tick"></span><span>Read now</span><span class="tf-rsw-kb"><kbd>R</kbd></span></button><button type="button" data-pick="sync"><span class="tf-rsw-tick"></span><span>Sync ' + esc(W.name) + " now</span></button>",
      { cls: "tf-rsw-m tf-or-livemenu", align: "end", onpick: function (v) {
        if (v === "pause") watch.paused = !watch.paused;
        else if (v === "read") { readNow("manual"); return; }
        else if (v === "sync") { if (W.down) UI.toast(W.name + " does not answer. The sync waits for it.", { err: true }); else { W.syncedAt = OC.now(); UI.toast("Synced " + W.name + ": " + W.scenarios.length + " scenarios, " + W.read.channels(null).length + " channels, " + sum(null, "warning") + " stopped processes."); } drawStatus(); return; }
        else { watch.every = +v; watch.paused = false; }
        watch.next = OC.now() + (pace() || 0); drawLive();
      } });
  }
  // What knobas last read, said over it while the source is silent (ADR-0042's held line).
  function drawHeld() {
    var el = $("#held"); if (!el) return;
    if (!watch.fails) { el.hidden = true; return; }
    el.hidden = false;
    el.innerHTML = "<b>" + esc(W.name) + " did not answer</b> (" + esc(watch.fail) + "). " + (watch.lastOk ? "This is what it said at " + UI.clock(watch.lastOk) + ". " : "") + "knobas asks again on its own, less often each time. Writes you make now wait in the queue.";
  }

  /* =====================================================================================================
     Writes: through the queue, as every write in knobas. A silent source holds them.
     ===================================================================================================== */
  var queue = [], echoes = {};
  function write(o) {
    var w = Object.assign({ at: OC.now(), state: "queued" }, o); queue.push(w);
    (o.ids || []).forEach(function (id) { echoes[id] = { text: o.verb + " queued", until: Infinity }; });
    drawStatus(); pump(); redrawEchoes();
  }
  function pump() {
    queue.forEach(function (w) {
      if (w.state !== "queued" || W.down) return;
      w.state = "sending";
      setTimeout(function () {
        var said = w.run();
        queue.splice(queue.indexOf(w), 1);
        (w.ids || []).forEach(function (id) { echoes[id] = { text: w.verb + " sent", until: OC.now() + 2600 }; });
        UI.toast(typeof said === "string" ? said : w.done);
        follow(); readNow("tick"); drawStatus();
      }, 520);
    });
    drawStatus();
  }
  function echoOf(id) { var e = echoes[id]; if (!e) return ""; if (OC.now() > e.until) { delete echoes[id]; return ""; } return '<span class="tf-or-echo">' + esc(e.text) + "</span>"; }
  function redrawEchoes() { if (page && page.echo) page.echo(); }

  function ask(o) {
    UI.dialog({ title: o.title, body: "<p>" + o.text + "</p>" + (o.note ? '<p class="tf-dim tf-small">' + o.note + "</p>" : ""), foot: '<button type="button" class="tf-btn" data-close>Cancel</button><button type="button" class="tf-btn tf-primary' + (o.danger ? " tf-danger" : "") + '" data-ok>' + esc(o.ok) + "</button>",
      onopen: function (el, api) { $("[data-ok]", el).onclick = function () { api.close(); o.run(); }; } });
  }

  var Do = {
    recover: function (ids, label) { write({ label: "Recover " + label, verb: "Recover", ids: ids, done: ids.length === 1 ? "Recovered " + label + ". It runs its stopped step again." : "Recover sent for " + ids.length + " processes.", run: function () { W.write.recover(ids); } }); },
    recoverAll: function (ids, scName, steps) { ask({ title: "Recover " + ids.length + " processes?", text: "Each of the " + ids.length + " processes of <b>" + esc(scName) + "</b> that stopped at " + steps.map(function (s) { return "<b>" + esc(s) + "</b>"; }).join(" or ") + " runs its stopped step again, with the variables it had.", note: "Orchestra recovers them one after another. This page follows them while they run.", ok: "Recover " + ids.length, run: function () { Do.recover(ids, ids.length + " processes"); } }); },
    restart: function (ids, label) { write({ label: "Restart " + label, verb: "Restart", ids: ids, done: ids.length === 1 ? "Restarted " + label + " from its first step, as a new process." : "Restarted " + ids.length + " processes.", run: function () { W.write.restart(ids); } }); },
    abort: function (ids, label) { ask({ title: ids.length === 1 ? "Abort " + label + "?" : "Abort " + ids.length + " processes?", text: ids.length === 1 ? "The process ends where it stands. It can't be recovered afterwards, only restarted from its first step." : "Each ends where it stands. An aborted process can't be recovered, only restarted from its first step.", ok: ids.length === 1 ? "Abort the process" : "Abort " + ids.length, danger: true, run: function () { write({ label: "Abort " + label, verb: "Abort", ids: ids, done: ids.length === 1 ? "Aborted " + label + "." : "Aborted " + ids.length + " processes.", run: function () { W.write.abort(ids); } }); } }); },
    remove: function (ids, label, then) { ask({ title: ids.length === 1 ? "Delete " + label + "?" : "Delete " + ids.length + " processes?", text: "Orchestra aborts what still runs and deletes the " + (ids.length === 1 ? "process with its trace and its messages." : "processes with their traces and their messages."), note: "This can't be undone. knobas keeps nothing of a deleted process.", ok: "Delete", danger: true, run: function () { write({ label: "Delete " + label, verb: "Delete", ids: ids, done: ids.length === 1 ? "Deleted " + label + "." : "Deleted " + ids.length + " processes.", run: function () { W.write.remove(ids); if (then) then(); } }); } }); },
    channel: function (sc, ref, what) {
      var send = function () { write({ label: (what === "start" ? "Start " : what === "stop" ? "Stop " : "Reset ") + ref, verb: what, done: what === "start" ? ref + " runs again." : what === "stop" ? ref + " is stopped." : "Reset " + ref + ": its counters are 0 and its last error is cleared.", run: function () { W.write.channel(sc, ref, what); } }); };
      if (what === "stop") ask({ title: "Stop " + ref + "?", text: "Nothing goes through <b>" + esc(ref) + "</b> until it is started again. A process that reaches it waits for recovery.", ok: "Stop the channel", danger: true, run: send }); else send();
    },
    scenario: function (id, active) {
      var sc = W.scn(id), send = function () { write({ label: (active ? "Activate " : "Deactivate ") + sc.name, verb: active ? "Activate" : "Deactivate", done: sc.name + (active ? " is active again." : " is switched off."), run: function () { W.write.scenario(id, active); drawRail(); } }); };
      if (!active) ask({ title: "Deactivate " + sc.name + "?", text: "Its " + sc.channels.length + " channels stop and its timers are suspended, so nothing new starts. Processes that run now finish.", note: "Orchestra does this under a deployment token and reports each step. The write queue shows them.", ok: "Deactivate", danger: true, run: send }); else send();
    },
  };

  /* ---------- status bar and the nav's bubble ---------- */
  function drawStatus() {
    var el = $("#status"), waits = queue.length, others = 7 + OC.sources.length - 1;
    var bad = watch.fails >= 1 ? '<span class="tf-bad"><span class="tf-bad-t">' + esc(W.name) + " has not answered since " + UI.clock(watch.lastOk || OC.now()) + '</span><a href="#" data-do="mock-down">Check</a></span>' : "";
    el.innerHTML = '<a class="tf-sources" href="#" data-do="nomock">Sources</a>' + bad + '<span class="tf-healthy"><span class="tf-read' + (W.down ? " tf-muted" : "") + '">' + esc(W.name) + " synced " + UI.ago(W.syncedAt) + '</span><span class="tf-read">' + others + " more synced, oldest 4 min ago</span></span>" +
      '<span class="tf-queue">' + (waits ? '<button type="button" class="tf-queued" data-do="queue">' + (W.down ? waits + (waits === 1 ? " write waits" : " writes wait") + " for " + esc(W.name) : "Writing: " + esc(queue[0].label)) + "</button>" : '<span class="tf-dim">No queued writes</span>') + "</span>";
    var n = 0, b = $("#nav-bubble");
    OC.sources.forEach(function (id) { var c = counts[id] || {}; Object.keys(c).forEach(function (k) { n += c[k].warning || 0; }); });
    b.textContent = n || ""; b.hidden = !n;
  }
  function queueDialog() {
    UI.dialog({ title: "Queued writes", sub: queue.length ? "In the order you made them." : "Nothing waits.", cls: "tf-wq-dialog", body: queue.map(function (w) { return '<div class="tf-wq-row tf-wq-pending"><div class="tf-wq-row-h"><b>' + esc(w.label) + '</b><span class="tf-wq-when">' + UI.clock(w.at) + '</span></div><div class="tf-wq-why">' + (W.down ? esc(W.name) + " does not answer. knobas sends this when it does." : "Sending to " + esc(W.name) + ".") + "</div></div>"; }).join("") || '<p class="tf-dim">Every write you made has landed.</p>', foot: '<button type="button" class="tf-btn" data-close>Close</button>' });
  }

  /* =====================================================================================================
     The rail: the scope, with three bubbles in fixed columns (running, needs recovery, aborted).
     ===================================================================================================== */
  var railFilter = "";
  function bubs(scope, src) { return '<span class="tf-or-bubs" data-bubs="' + esc(scope) + '" data-src="' + src + '"><span role="button" class="tf-count tf-info" data-b="running" title="Running: show only these"></span><span role="button" class="tf-count tf-warn" data-b="warning" title="Need recovery: show only these"></span><span role="button" class="tf-count tf-err" data-b="aborted" title="Aborted: show only these"></span></span>'; }
  /* One tree. A source is a top row, named as its reader named it, and its name is the place that lists all of its
     processes. Beneath it stand its scenario groups, their scenarios, and its server. A source that is shut reads
     nothing live: its row keeps the counts of its last sync. */
  function drawRail() {
    var cur = R.view === "scope" ? R.scope : R.view === "process" && page && page.row ? "s:" + page.row.sc : R.view === "server" ? "server" : "";
    openSrc[R.src] = true;
    var html = '<div class="tf-pl-top"><label class="tf-fsearch">' + LENS + '<input id="railfilter" placeholder="Filter scenarios" aria-label="Filter scenarios" value="' + esc(railFilter) + '"></label></div><div class="tf-pl-list" id="raillist">', any = false;
    OC.sources.forEach(function (id) {
      var w = OC.world(id), mine = id === R.src, groups = [], by = {};
      w.scenarios.forEach(function (s) { if (railFilter && s.name.toLowerCase().indexOf(railFilter) < 0) return; if (!by[s.group]) groups.push(by[s.group] = { name: s.group, list: [] }); by[s.group].list.push(s); });
      if (railFilter && !groups.length) return;
      any = true;
      html += '<details class="tf-pl-fold tf-or-src" data-src="' + id + '"' + (railFilter || openSrc[id] ? " open" : "") + '><summary class="tf-tr tf-tfold tf-d0" data-do="group" data-href="' + scopeHref("all", null, null, id) + '"' + (mine && cur === "all" ? ' aria-current="true"' : "") + ' title="' + esc(w.host) + '"><span class="tf-or-rg" data-srv="' + id + '"></span><span class="tf-fold-nm tf-or-srcnm">' + esc(w.name) + '</span><span class="tf-fold-n">' + w.scenarios.length + "</span>" + bubs("all", id) + "</summary>";
      groups.forEach(function (g) {
        html += '<details class="tf-pl-fold" open><summary class="tf-tr tf-tfold tf-d1" data-do="group" data-href="' + scopeHref("g:" + g.name, null, null, id) + '"' + (mine && cur === "g:" + g.name ? ' aria-current="true"' : "") + '><span class="tf-fold-nm">' + esc(g.name) + '</span><span class="tf-fold-n">' + g.list.length + "</span>" + bubs("g:" + g.name, id) + "</summary>";
        g.list.forEach(function (s) { html += '<a class="tf-tr tf-pi tf-d2' + (s.active ? "" : " tf-or-inactive") + '" href="' + scopeHref("s:" + s.id, null, null, id) + '"' + (mine && cur === "s:" + s.id ? ' aria-current="true"' : "") + '><span class="tf-or-rg" data-rg="' + s.id + '" data-src="' + id + '"></span><span class="tf-pi-nm">' + esc(s.name) + "</span>" + (s.active ? "" : '<span class="tf-pi-why">off</span>') + bubs("s:" + s.id, id) + "</a>"; });
        html += "</details>";
      });
      if (!railFilter) html += '<a class="tf-tr tf-pi tf-d1 tf-or-srvrow" href="' + serverHref(null, id) + '"' + (mine && cur === "server" ? ' aria-current="true"' : "") + '><span class="tf-pi-nm">Server</span><span class="tf-pi-when" data-srvn="' + id + '"></span></a>';
      html += "</details>";
    });
    if (!any) html += '<p class="tf-pl-note">No scenario of any source has “' + esc(railFilter) + "” in its name.</p>";
    html += '</div><div class="tf-or-railfoot"><span><kbd>/</kbd> find a process</span><span><kbd>F</kbd> scenarios</span></div>';
    var keep = document.activeElement && document.activeElement.id === "railfilter", list = $("#raillist"), top = list ? list.scrollTop : 0;
    $("#rail").innerHTML = html;
    $("#raillist").scrollTop = top;
    if (keep) { var f = $("#railfilter"); f.focus(); f.setSelectionRange(f.value.length, f.value.length); }
    drawRailCounts();
  }
  function drawRailCounts() {
    $$("[data-bubs]").forEach(function (el) {
      var w = OC.world(el.getAttribute("data-src")), scope = el.getAttribute("data-bubs"), ids = scopeScenarios(scope, w);
      $$("[data-b]", el).forEach(function (b) { var f = b.getAttribute("data-b"), n = f === "aborted" ? abortedToday(ids, w) : sum(ids, f, w); b.textContent = n ? (n > 999 ? "999+" : n) : ""; b.classList.toggle("tf-or-nobub", !n); b.setAttribute("data-do", "bubble"); b.setAttribute("data-scope", scope); b.setAttribute("data-src", w.id); });
    });
    $$("[data-rg]").forEach(function (el) { var w = OC.world(el.getAttribute("data-src")), s = w.scn(el.getAttribute("data-rg")), c = (counts[w.id] || {})[s.id] || {}; var g = !s.active ? "off" : c.warning ? "warn" : c.running ? "run" : "ok"; if (el.getAttribute("data-g") !== g) { el.setAttribute("data-g", g); el.innerHTML = G[g]; } });
    $$("[data-srv]").forEach(function (el) { var w = OC.world(el.getAttribute("data-srv")), errs = w.events.filter(function (e) { return e.type === 2; }).length, g = silent[w.id] ? "off" : errs ? "err" : "ok"; if (el.getAttribute("data-g") !== g) { el.setAttribute("data-g", g); el.innerHTML = G[g]; } });
    $$("[data-srvn]").forEach(function (el) { var w = OC.world(el.getAttribute("data-srvn")), errs = w.events.filter(function (e) { return e.type === 2; }).length; el.textContent = silent[w.id] ? "silent" : errs ? errs + (errs === 1 ? " error" : " errors") : ""; el.className = "tf-pi-when" + (errs && !silent[w.id] ? " tf-err" : ""); });
    drawStatus();
  }
  // The counters hold every aborted process the server still has; the bubble is about today's, which the page can act on.
  function abortedToday(ids, w) { var n = 0; (w || W).procs.forEach(function (p) { if (p.state === 9 && (!ids || ids.indexOf(p.sc) >= 0)) n++; }); return n; }

  /* =====================================================================================================
     A scope's page: Processes, Channels, Landscape, Timers
     ===================================================================================================== */
  var filters = {}, L = null, causeIds = {};
  function F() { var k = R.src + "|" + R.scope; return filters[k] || (filters[k] = { states: [], key: "", range: 24 * 3600e3, size: 50, sort: "start", asc: false }); }

  function scopeHead() {
    var ids = scopeScenarios(R.scope), one = R.scope[0] === "s" ? W.scn(R.scope.slice(2)) : null, title, sub, acts = "";
    var crumbs = '<div class="tf-crumbs">' + (R.scope === "all" ? '<span class="tf-dim">Orchestra</span><span class="tf-sep">›</span><b>' + esc(W.name) + "</b>" : rootCrumb() + '</a><span class="tf-sep">›</span>' + (one ? '<a class="tf-crumb" href="' + scopeHref("g:" + one.group) + '">' + esc(one.group) + '</a><span class="tf-sep">›</span><b>' + esc(one.name) + "</b>" : "<b>" + esc(scopeName(R.scope)) + "</b>")) + "</div>";
    if (one) {
      title = esc(one.name) + ' <span class="tf-chip ' + (one.active ? "tf-ok" : "") + ' tf-run-chip">' + (one.active ? "Active" : "Switched off") + "</span>";
      sub = esc(one.desc) + " " + one.models.length + (one.models.length === 1 ? " process model" : " process models") + ", version " + esc(one.version) + ", deployed " + UI.when(one.deployedAt) + " by " + esc(one.deployedBy) + ".";
      acts = (one.active ? '<button type="button" class="tf-btn" data-do="deactivate" data-id="' + one.id + '">Deactivate…</button>' : '<button type="button" class="tf-btn tf-primary" data-do="activate" data-id="' + one.id + '">Activate</button>') + '<button type="button" class="tf-btn tf-ghost" data-do="scmore" aria-haspopup="menu" aria-expanded="false">More ' + CARET + "</button>";
    } else {
      var list = W.scenarios.filter(function (s) { return !ids || ids.indexOf(s.id) >= 0; }), off = list.filter(function (s) { return !s.active; }).length;
      title = esc(scopeName(R.scope));
      sub = list.length + " scenarios" + (R.scope === "all" ? " on " + esc(W.host) : " of " + esc(W.name)) + (off ? ", " + off + " switched off" : "") + ". " + (R.scope === "all" ? "Every process of this source" : "Their processes") + ", newest first.";
    }
    acts += liveHtml();   // where a page's *Refresh* stands in knobas
    var chans = W.scenarios.reduce(function (n, s) { return n + (!ids || ids.indexOf(s.id) >= 0 ? s.channels.length : 0); }, 0), stopped = W.scenarios.reduce(function (n, s) { return n + (!ids || ids.indexOf(s.id) >= 0 ? s.channels.filter(function (c) { return c.state !== 1 && s.active; }).length : 0); }, 0);
    var timers = W.scenarios.reduce(function (n, s) { return n + (!ids || ids.indexOf(s.id) >= 0 ? s.timers.length : 0); }, 0);
    var tabs = [["processes", "Processes", ""], ["channels", "Channels", '<span class="tf-count' + (stopped ? " tf-err" : "") + '">' + (stopped ? stopped + " stopped" : chans) + "</span>"]];
    if (one) tabs.push(["landscape", "Landscape", '<span class="tf-count">' + one.landscape.length + "</span>"]);
    tabs.push(["timers", "Timers", '<span class="tf-count">' + timers + "</span>"]);
    return crumbs + '<div class="tf-fhead tf-bhead"><div><h1>' + title + '</h1><p class="tf-sub">' + sub + '</p></div><div class="tf-acts">' + acts + '</div></div><nav class="tf-tabs tf-countroom" aria-label="' + esc(scopeName(R.scope)) + '">' + tabs.map(function (t) { return '<a href="' + scopeHref(R.scope, t[0]) + '"' + (R.tab === t[0] ? ' aria-current="page"' : "") + ">" + t[1] + " " + t[2] + "</a>"; }).join("") + "</nav>";
  }

  /* ---------- Processes ---------- */
  // A step by its name, with the pass of a loop it belongs to.
  function stepLabel(name, loop) { return esc(name) + (loop ? ' <span class="tf-or-pass">' + esc(loop) + "</span>" : ""); }
  // The steps of a process, one mark each. Past ten they are one bar that fills: thirty marks in a row say nothing.
  function pips(r) {
    var out = "", done = r.state === 3 ? r.steps : r.step;
    if (r.steps > 10) {
      var tone = r.state === 3 ? "ok" : r.state === 18 ? "run" : r.state === 10 ? "warn" : r.state === 9 ? "bad" : "held", at = Math.round(done / r.steps * 100);
      return '<span class="tf-or-prog tf-or-prog-' + tone + '" title="Step ' + Math.min(r.steps, done + 1) + " of " + r.steps + '"><svg viewBox="0 0 100 7" preserveAspectRatio="none" aria-hidden="true"><rect class="tf-or-prog-t" width="100" height="7"/><rect class="tf-or-prog-v" width="' + at + '" height="7"/>' + (r.state === 3 ? "" : '<rect class="tf-or-prog-at" x="' + at + '" width="4" height="7"/>') + "</svg></span>";
    }
    for (var i = 0; i < r.steps; i++) { var c = r.state === 3 || i < r.step ? "ok" : i > r.step ? "todo" : r.state === 18 ? "run" : r.state === 10 ? "bad" : r.state === 9 ? "bad" : "held"; out += '<i class="tf-or-pip-' + c + '"></i>'; }
    return '<span class="tf-or-pips" title="Step ' + (r.state === 3 ? r.steps : r.step + 1) + " of " + r.steps + '">' + out + "</span>";
  }
  function whatHtml(r) {
    var nth = r.steps > 10 ? ' <span class="tf-dim">step ' + (r.step + 1) + " of " + r.steps + "</span>" : "";
    if (r.state === 18) return pips(r) + '<span class="tf-or-what">at <b>' + stepLabel(r.stepName, r.loop) + "</b>" + nth + (r.restarts ? ' <span class="tf-dim">after ' + r.restarts + (r.restarts === 1 ? " recovery" : " recoveries") + "</span>" : "") + "</span>";
    if (r.state === 10) return pips(r) + '<span class="tf-or-what tf-or-why" title="' + esc(r.fail.info) + '"><b>' + stepLabel(r.fail.stepName, r.fail.loop) + "</b> " + esc(r.fail.info) + (r.restarts ? ' <span class="tf-dim">· stopped again after ' + r.restarts + (r.restarts === 1 ? " recovery" : " recoveries") + "</span>" : "") + "</span>";
    if (r.state === 9) return pips(r) + '<span class="tf-or-what">aborted' + (r.by ? " by " + esc(r.by) : "") + " at <b>" + stepLabel(r.stepName, r.loop) + "</b></span>";
    if (r.state === 2) return pips(r) + '<span class="tf-or-what">paused at <b>' + stepLabel(r.stepName, r.loop) + "</b></span>";
    return pips(r) + '<span class="tf-or-what tf-dim">' + r.steps + " steps" + (r.restarted ? ", a restart" : "") + (r.restarts ? ", recovered " + (r.restarts === 1 ? "once" : r.restarts + " times") : "") + "</span>";
  }
  function rowHtml(r, all, was) {
    var st = STATE[r.state], cls = "tf-row tf-or-r tf-or-s" + r.state + (L.sel[r.id] ? " tf-or-sel" : "") + (L.cur === r.id ? " tf-or-cur" : "") + (was === undefined ? (L.entered[r.id] ? " tf-or-new" : "") : was !== r.rev ? " tf-or-moved" : "");
    var end = "", hov = '<a class="tf-btn tf-sm tf-ghost" href="' + procHref(r.id, "messages") + '">Messages</a>';
    if (r.state === 10) end = '<button type="button" class="tf-btn tf-sm" data-do="recover" data-id="' + r.id + '">Recover</button>';
    if (r.state === 18 || r.state === 2) hov += '<button type="button" class="tf-btn tf-sm tf-ghost tf-danger" data-do="abort" data-id="' + r.id + '">Abort…</button>';
    if ((r.state === 9 || r.state === 3) && r.manualRestart) hov += '<button type="button" class="tf-btn tf-sm tf-ghost" data-do="restart" data-id="' + r.id + '">Restart</button>';
    return '<tr class="' + cls + '" data-id="' + r.id + '"><td class="tf-or-ck"><input type="checkbox" data-do="pick" data-id="' + r.id + '" aria-label="Select ' + esc(r.key) + '"' + (L.sel[r.id] ? " checked" : "") + '></td><td class="tf-or-st" title="' + st[0] + '">' + G[st[2]] + '</td><td class="tf-or-key"><a class="tf-mono tf-key-lead" href="' + procHref(r.id) + '">' + esc(r.key) + '</a></td><td class="tf-or-proc"><span class="tf-cut">' + (all ? esc(r.scName) + ' <span class="tf-dim">' + esc(r.name) + "</span>" : esc(r.name)) + '</span></td><td class="tf-or-whatc"><span class="tf-or-whatrow">' + whatHtml(r) + '</span></td><td class="tf-num tf-or-when">' + UI.when(r.start, true) + '</td><td class="tf-num tf-or-took" data-took="' + r.id + '">' + UI.took(r.took) + '</td><td class="tf-or-end"><span class="tf-rowend"><span class="tf-rowacts">' + hov + "</span>" + (echoOf(r.id) || end) + "</span></td></tr>";
  }
  function procsFrame() {
    var f = F();
    return '<div class="tf-fbar"><label class="tf-fsearch tf-or-keyf">' + LENS + '<input id="key" placeholder="Business key, such as ' + esc(exampleKey()) + '" aria-label="Find by business key" autocomplete="off" spellcheck="false" value="' + esc(f.key) + '"><kbd>/</kbd></label>' +
      '<span class="tf-fchips" role="group" aria-label="State" id="pills"></span><span class="tf-ftail"><label class="tf-fsel">Started <select id="range"' + (f.range !== 24 * 3600e3 ? ' class="tf-set"' : "") + ">" + RANGES.map(function (r) { return '<option value="' + r[0] + '"' + (r[0] === f.range ? " selected" : "") + ">" + r[1] + "</option>"; }).join("") + "</select></label>" +
      '<span class="tf-fend"><span class="tf-fcount" id="count" data-room="about 888,888 processes"></span></span></span></div>' +
      '<p class="tf-or-heldline" id="held" hidden></p><div id="cause"></div><div class="tf-or-bulk" id="bulk" hidden></div>' +
      '<div class="tf-or-listpad"><table class="tf-tbl tf-or-procs' + (R.scope[0] === "s" ? " tf-or-one" : "") + '"><thead><tr><th class="tf-or-ck"><input type="checkbox" data-do="pickall" aria-label="Select every process shown"></th><th class="tf-or-st"></th>' + [["key", "Business key"], ["name", R.scope[0] === "s" ? "Process model" : "Scenario"], ["state", "What it is doing"], ["start", "Started"], ["took", "Took"]].map(function (h) { return "<th" + (f.sort === h[0] ? ' aria-sort="' + (f.asc ? "ascending" : "descending") + '"' : "") + (h[0] === "start" || h[0] === "took" ? ' class="tf-num"' : "") + '><button type="button" data-do="sort" data-by="' + h[0] + '">' + h[1] + "</button></th>"; }).join("") + '<th></th></tr></thead><tbody id="rows"></tbody></table><div id="after"></div>' +
      '<p class="tf-or-keys"><span><kbd>↑</kbd><kbd>↓</kbd> move</span><span><kbd>Enter</kbd> open</span><span><kbd>X</kbd> select</span><span><kbd>/</kbd> find</span><span><kbd>R</kbd> read now</span><span><kbd>L</kbd> pause</span></p></div>';
  }
  function exampleKey() { var ids = scopeScenarios(R.scope), p = W.procs.filter(function (q) { return !ids || ids.indexOf(q.sc) >= 0; })[0]; return p ? p.key : "ORD-2026-118842"; }
  function drawPills() {
    var f = F(), ids = scopeScenarios(R.scope);
    $("#pills").innerHTML = PILLS.map(function (p) { var n = p[2] === "aborted" ? abortedToday(ids) : p[2] ? sum(ids, p[2]) : 0; return '<button type="button" data-do="pill" data-state="' + p[0] + '" aria-pressed="' + (f.states.indexOf(p[0]) >= 0) + '">' + p[1] + (p[2] ? ' <span class="tf-or-pn">' + (n || "") + "</span>" : "") + "</button>"; }).join("");
  }
  function drawCount() {
    var el = $("#count"); if (!el) return;
    var words = (L.estimated ? "about " : "") + num(L.count) + (L.count === 1 ? " process" : " processes");
    if (el.textContent !== words) el.textContent = words;
  }
  function drawRows() {
    var all = R.scope[0] !== "s", f = F(), body = $("#rows"); if (!body) return;
    var focus = document.activeElement && body.contains(document.activeElement) ? [document.activeElement.getAttribute("data-do"), document.activeElement.getAttribute("data-id")] : null;
    // Rows that join above the ones on screen leave those where they are: the first row in view keeps its place.
    var sc = $("#scroller"), edge = sc.getBoundingClientRect().top + 50, anchor = null, top = 0, i, b;
    if (sc.scrollTop > 60) for (i = 0; i < body.children.length; i++) { b = body.children[i].getBoundingClientRect(); if (b.bottom > edge) { anchor = body.children[i].getAttribute("data-id"); top = b.top; break; } }
    body.innerHTML = L.rows.map(function (r) { return rowHtml(r, all, L.drawn[r.id]); }).join("");
    if (anchor) { var same = $('tr[data-id="' + anchor + '"]', body); if (same) sc.scrollTop += same.getBoundingClientRect().top - top; }
    L.drawn = {}; L.rows.forEach(function (r) { L.drawn[r.id] = r.rev; }); L.entered = {};
    if (focus) { var el = $('[data-do="' + focus[0] + '"][data-id="' + focus[1] + '"]', body); if (el) el.focus(); }
    var after = $("#after");
    if (!L.rows.length) after.innerHTML = '<div class="tf-empty"><p>' + (f.key ? "No process " + (f.states.length ? "in these states " : "") + "has “" + esc(f.key) + "” in its business key" + (R.scope === "all" ? "" : " in " + esc(scopeName(R.scope))) + "." : f.states.length ? "Nothing here is in " + (f.states.length === 1 ? "that state" : "those states") + " right now." : "No process started in this time.") + '</p><div class="tf-empty-acts">' + (f.key || f.states.length || f.range !== 24 * 3600e3 ? '<button type="button" class="tf-btn tf-sm" data-do="clearfilter">Clear the filter</button>' : "") + (R.scope !== "all" ? '<a class="tf-btn tf-sm tf-ghost" href="' + scopeHref("all") + '">Look in all of ' + esc(W.name) + "</a>" : "") + "</div></div>";
    else after.innerHTML = L.more ? '<div class="tf-or-more"><button type="button" class="tf-btn tf-sm" data-do="more">Show 50 more</button><span class="tf-dim tf-small">' + L.rows.length + " shown. Orchestra answers a page at a time.</span></div>" : "";
    var pa = $('[data-do="pickall"]'); if (pa) { var n = Object.keys(L.sel).length; pa.checked = n > 0 && n >= L.rows.length; pa.indeterminate = n > 0 && n < L.rows.length; }
  }
  function drawBulk() {
    var el = $("#bulk"); if (!el) return;
    var ids = Object.keys(L.sel), rows = L.rows.filter(function (r) { return L.sel[r.id]; });
    el.hidden = !ids.length; if (!ids.length) return;
    var can = function (fn) { return rows.filter(fn).map(function (r) { return r.id; }); };
    var rec = can(function (r) { return r.state === 10; }), ab = can(function (r) { return r.state === 18 || r.state === 10 || r.state === 2; }), re = can(function (r) { return (r.state === 9 || r.state === 3) && r.manualRestart; });
    var btn = function (doo, label, list, cls, why) { return '<button type="button" class="tf-btn tf-sm ' + (cls || "") + '" data-do="' + doo + '"' + (list.length ? "" : ' disabled title="' + why + '"') + ">" + label.replace("…", "") + (list.length && list.length !== ids.length ? " " + list.length : "") + (label.slice(-1) === "…" ? "…" : "") + "</button>"; };
    el.innerHTML = "<b>" + ids.length + " selected</b>" + btn("bulk-recover", "Recover", rec, "", "None of them waits for recovery") + btn("bulk-restart", "Restart", re, "", "Only an ended process of a model with manual restart can be restarted") + btn("bulk-abort", "Abort…", ab, "tf-danger", "None of them is still open") + btn("bulk-delete", "Delete…", ids, "tf-danger", "") + '<button type="button" class="tf-btn tf-sm tf-ghost" data-do="bulk-clear">Clear <kbd>Esc</kbd></button>';
  }
  // Why processes wait, where the page can tell. A channel is its scenario's, and several of the scenario's process
  // models may deliver through it, so the processes that stopped at steps using one channel are one cause, whichever
  // model they run. Without a channel, several that stopped at one step of one model are.
  function causes(ids) {
    var out = [];
    W.scenarios.forEach(function (sc) {
      if (ids && ids.indexOf(sc.id) < 0) return;
      var by = {};
      W.read.processes({ scenarios: [sc.id], states: [10], size: 500 }).data.forEach(function (r) {
        var key = r.fail.ch ? "ch:" + r.fail.ch : "st:" + r.model + ":" + r.fail.step, part = r.model + ":" + r.fail.step;
        var c = by[key] || (by[key] = { key: sc.id + "|" + key, sc: sc.id, scName: sc.name, ids: [], parts: {}, order: [], ch: null });
        c.ids.push(r.id);
        if (!c.parts[part]) { c.parts[part] = { n: 0, stepName: r.fail.stepName }; c.order.push(part); }
        c.parts[part].n++;
        if (r.fail.ch && !c.ch) { var ch = W.chan(sc, r.fail.ch); c.ch = { ref: ch.ref, state: ch.state, since: ch.since }; }
      });
      Object.keys(by).forEach(function (k) { var c = by[k]; if (c.ids.length >= 2 || c.ch && c.ch.state !== 1) out.push(c); });
    });
    return out;
  }
  function causeHtml(list) {
    return list.map(function (c) {
      var n = c.ids.length, stopped = c.ch && c.ch.state !== 1, steps = c.order.map(function (k) { return c.parts[k].stepName; });
      var where = c.order.length === 1 ? " at <b>" + esc(steps[0]) + "</b>" : ": " + c.order.map(function (k) { return c.parts[k].n + " at <b>" + esc(c.parts[k].stepName) + "</b>"; }).join(", ");
      var lead = "<b>" + n + (n === 1 ? " process waits" : " processes wait") + "</b>" + where + (R.scope[0] === "s" ? "" : " of " + esc(c.scName)) + ". ";
      var say = stopped ? "Channel <span class=\"tf-mono\">" + esc(c.ch.ref) + "</span> has been stopped since " + UI.when(c.ch.since) + ", so each new one stops there too." : c.ch ? "Channel <span class=\"tf-mono\">" + esc(c.ch.ref) + "</span> runs since " + UI.when(c.ch.since) + ". They are still waiting for you." : "They stopped for the same reason.";
      causeIds[c.key] = { ids: c.ids, scName: c.scName, steps: steps };
      return '<div class="tf-banner ' + (stopped ? "tf-warn" : "tf-info") + ' tf-or-cause"><span>' + lead + say + '</span><span class="tf-trail">' + (stopped ? '<button type="button" class="tf-btn tf-sm tf-primary" data-do="chan" data-what="start" data-sc="' + c.sc + '" data-ref="' + c.ch.ref + '">Start ' + esc(c.ch.ref) + "</button>" : "") + '<button type="button" class="tf-btn tf-sm' + (stopped ? "" : " tf-primary") + '" data-do="recoverall" data-cause="' + esc(c.key) + '">Recover all ' + n + "…</button></span></div>";
    }).join("");
  }
  // Nobody is pointing at the list, and nothing in it is picked.
  function atRest() { return !$(".tf-or-procs:hover") && !Object.keys(L.sel).length && !L.cur; }
  // The rows that waited while the reader was on the list join it, the moment the reader is off it. No button.
  function letIn() {
    if (!L || !L.waiting.length || !atRest()) return;
    var f = F();
    if (f.sort !== "start" || f.asc) { readNow("manual"); return; }
    L.rows = L.waiting.concat(L.rows); L.waiting.forEach(function (r) { L.entered[r.id] = 1; }); L.waiting = [];
    drawRows();
  }
  // A read lands. What is drawn stays where it is: a row changes in place, and a row that no longer matches stays in
  // its new state until the reader filters again. New rows join at once unless the reader is on the list (the pointer
  // over it, a row picked or selected); then they wait, with nothing to press, until the reader is off it. Scrolled
  // down, they join above and the rows in view keep their place.
  function landRows(d, how) {
    var by = {}, shown = {}, f = F();
    d.list.data.forEach(function (r) { by[r.id] = r; });
    if (how !== "tick" || !L.rows.length && !L.landed) { L.rows = d.list.data.slice(); L.waiting = []; if (how !== "tick") L.drawn = Object.assign({}, by2rev(L.rows)); }
    else {
      L.rows = L.rows.map(function (r) { shown[r.id] = 1; return by[r.id] || d.stale[r.id] || null; }).filter(Boolean);
      var fresh = d.list.data.filter(function (r) { return !shown[r.id]; });
      if (fresh.length && atRest()) {
        fresh.forEach(function (r) { L.entered[r.id] = 1; });
        // Newest first, they join at the top. Under another order they join where they sort.
        if (f.sort === "start" && !f.asc) L.rows = fresh.concat(L.rows);
        else { var rest = L.rows.filter(function (r) { return !by[r.id]; }); L.rows = d.list.data.concat(rest); }
        fresh = [];
      }
      L.waiting = fresh;
    }
    L.landed = true; L.count = d.list.count; L.estimated = d.list.estimated; L.more = d.list.more;
    Object.keys(L.sel).forEach(function (id) { if (!L.rows.some(function (r) { return r.id === id; })) delete L.sel[id]; });
    L.causes = d.causes;
    drawRows(); drawCount(); drawPills(); drawBulk();
    var c = $("#cause"), html = causeHtml(d.causes); if (c && c.getAttribute("data-h") !== html) { c.innerHTML = html; c.setAttribute("data-h", html); }
  }
  function by2rev(rows) { var o = {}; rows.forEach(function (r) { o[r.id] = r.rev; }); return o; }
  var procsTab = {
    frame: procsFrame,
    start: function () { L = { rows: [], waiting: [], sel: {}, cur: null, drawn: {}, entered: {}, landed: false, count: 0, causes: [] }; },
    read: function () {
      var f = F(), ids = scopeScenarios(R.scope), have = {}, stale = {};
      var list = W.read.processes({ scenarios: ids, states: f.states, key: f.key, range: f.range, size: f.size, sort: f.sort, asc: f.asc });
      list.data.forEach(function (r) { have[r.id] = 1; });
      L.rows.forEach(function (r) { if (!have[r.id]) { var x = W.read.process(r.id); if (x) stale[r.id] = x; } });
      return { list: list, stale: stale, causes: causes(ids) };
    },
    land: landRows,
    echo: function () { drawRows(); },
  };

  /* ---------- Channels ---------- */
  var chanTab = {
    frame: function () { return '<div class="tf-fbar"><span class="tf-dim tf-small">A channel is where a scenario meets another system. A stopped outbound channel makes every process that reaches it wait.</span></div><p class="tf-or-heldline" id="held" hidden></p><div class="tf-or-listpad"><table class="tf-tbl tf-or-chans"><thead><tr><th class="tf-or-st"></th><th>Channel</th>' + (R.scope[0] === "s" ? "" : "<th>Scenario</th>") + '<th>Kind</th><th>State</th><th class="tf-num tf-or-right">Passed</th><th class="tf-num tf-or-right">Failed</th><th>Last error</th><th></th></tr></thead><tbody id="rows"></tbody></table></div>'; },
    start: function () {},
    read: function () { return W.read.channels(scopeScenarios(R.scope)); },
    land: function (list) {
      var one = R.scope[0] === "s";
      $("#rows").innerHTML = list.map(function (c) {
        var up = c.state === 1, sc = W.scn(c.sc), off = !sc.active;
        var end = up ? "" : off ? "" : '<button type="button" class="tf-btn tf-sm tf-primary" data-do="chan" data-what="start" data-sc="' + c.sc + '" data-ref="' + c.ref + '">Start</button>';
        var hov = (up ? '<button type="button" class="tf-btn tf-sm tf-ghost tf-danger" data-do="chan" data-what="stop" data-sc="' + c.sc + '" data-ref="' + c.ref + '">Stop…</button>' : "") + '<button type="button" class="tf-btn tf-sm tf-ghost" data-do="chan" data-what="reset" data-sc="' + c.sc + '" data-ref="' + c.ref + '" title="Sets the counters to 0 and clears the last error">Reset</button>';
        return '<tr class="tf-or-r' + (up ? "" : " tf-or-s9") + '"><td class="tf-or-st">' + (up ? G.ok : off ? G.off : G.err) + '</td><td><b class="tf-or-cname">' + esc(c.name) + '</b> <span class="tf-mono tf-dim">' + esc(c.ref) + "</span></td>" + (one ? "" : '<td><a class="tf-or-lnk" href="' + scopeHref("s:" + c.sc, "channels") + '">' + esc(c.scName) + "</a></td>") + "<td>" + esc(c.type) + ", " + (c.inbound ? "in" : "out") + ' <span class="tf-dim" title="Its scenario\'s process models with a step on this channel: ' + esc(c.used.join(", ")) + '">· ' + (c.used.length === 1 ? esc(c.used[0]) : c.used.length + " process models") + '</span></td><td class="tf-or-nowrap"><span class="tf-chip ' + (up ? "tf-ok" : off ? "" : "tf-err") + '">' + (up ? "Running" : off ? "Off with its scenario" : "Stopped") + '</span> <span class="tf-dim tf-small">since ' + UI.when(c.since) + '</span></td><td class="tf-num tf-or-right">' + num(c.processed) + '</td><td class="tf-num tf-or-right' + (c.failed ? "" : " tf-dim") + '">' + num(c.failed) + '</td><td class="tf-or-lasterr"><span class="tf-cut" title="' + esc(c.lastError) + '">' + (c.lastError ? esc(c.lastError) : '<span class="tf-dim">none</span>') + '</span></td><td class="tf-or-end"><span class="tf-rowend"><span class="tf-rowacts">' + hov + "</span>" + end + "</span></td></tr>";
      }).join("");
    },
  };

  /* ---------- Landscape: one entry's values as a form, tested before they are saved ---------- */
  var edits = {};
  var landTab = {
    frame: function () { return '<div class="tf-or-land"><nav class="tf-or-entries" id="entries" aria-label="Landscape entries"></nav><section id="entry"></section></div>'; },
    start: function () { edits = {}; },
    read: function () { return W.scn(R.scope.slice(2)).landscape; },
    fast: function () { return 60000; },
    land: function (list, how) {
      var form = $("#lsform");
      if (how === "tick" && (Object.keys(edits).length || form && form.contains(document.activeElement))) return;   // a form being filled in is not redrawn under the reader
      var sc = W.scn(R.scope.slice(2)), cur = list.filter(function (e) { return e.ref === R.sub; })[0] || list[0];
      $("#entries").innerHTML = list.map(function (e) { return '<a class="tf-or-entry" href="' + scopeHref(R.scope, "landscape", e.ref) + '"' + (e === cur ? ' aria-current="true"' : "") + "><b>" + esc(e.name) + '</b><span class="tf-dim">' + esc(e.type) + "</span></a>"; }).join("");
      if (!cur) { $("#entry").innerHTML = '<div class="tf-empty"><p>' + esc(sc.name) + " has no landscape entries.</p></div>"; return; }
      var groups = [], by = {};
      cur.values.forEach(function (v) { if (!by[v.group]) groups.push(by[v.group] = { name: v.group, list: [] }); by[v.group].list.push(v); });
      var field = function (v) {
        var id = "ls-" + v.id, val = v.id in edits ? edits[v.id] : v.encrypted ? "" : v.value, ctl;
        if (v.type === 2) ctl = '<select id="' + id + '" data-ls="' + v.id + '"' + (v.disabled ? " disabled" : "") + ">" + v.options.map(function (o) { return '<option value="' + esc(o[1]) + '"' + (o[1] === val ? " selected" : "") + ">" + esc(o[0]) + "</option>"; }).join("") + "</select>";
        else ctl = '<input id="' + id + '" data-ls="' + v.id + '" type="' + (v.encrypted ? "password" : "text") + '"' + (v.type === 1 ? ' inputmode="numeric" class="tf-or-numf"' : "") + ' value="' + esc(val) + '"' + (v.encrypted ? ' placeholder="Unchanged. Type a new one to replace it." autocomplete="new-password"' : "") + (v.disabled ? " disabled" : "") + ' spellcheck="false">';
        return '<label for="' + id + '">' + esc(v.label) + '</label><div class="tf-or-fld">' + ctl + (v.unit ? '<span class="tf-dim tf-small">' + esc(v.unit) + "</span>" : "") + (v.id in edits ? '<span class="tf-chg">changed</span>' : "") + (v.desc ? '<small class="tf-dim">' + esc(v.desc) + "</small>" : "") + "</div>";
      };
      $("#entry").innerHTML = '<div class="tf-panel tf-or-form"><header><div><h3>' + esc(cur.name) + ' <span class="tf-mono tf-dim">' + esc(cur.ref) + '</span></h3><p class="tf-dim tf-small">' + esc(cur.type) + ". " + esc(cur.desc) + '</p></div></header><form id="lsform" data-ref="' + cur.ref + '">' +
        groups.map(function (g) { return '<fieldset><legend>' + esc(g.name) + '</legend><div class="tf-formgrid">' + g.list.map(field).join("") + "</div></fieldset>"; }).join("") +
        '<div class="tf-or-formfoot"><span id="lssay" class="tf-dim tf-small" role="status">Nothing changed.</span><span class="tf-trail"><button type="button" class="tf-btn tf-sm" data-do="lstest">Test</button><button type="button" class="tf-btn tf-sm tf-ghost" data-do="lsdiscard" disabled>Discard</button><button type="submit" class="tf-btn tf-sm tf-primary" disabled>Save…</button></span></div></form></div>' +
        '<details class="tf-collapse tf-or-hist"' + (cur.history.length ? "" : " hidden") + "><summary>History <span class=\"tf-count\">" + cur.history.length + "</span></summary>" + cur.history.map(function (h, i) { return '<div class="tf-or-ver"><div><b class="tf-mono">' + esc(h.tag) + "</b> " + (i === 0 ? '<span class="tf-chip tf-ok">In use</span> ' : "") + '<span class="tf-dim">' + UI.when(h.at) + " by " + esc(h.by) + "</span></div><ul>" + h.changes.map(function (c) { return "<li>" + esc(c[0]) + ': <span class="tf-or-was">' + esc(c[1]) + "</span> → <b>" + esc(c[2]) + "</b></li>"; }).join("") + "</ul>" + (i === 0 ? "" : '<button type="button" class="tf-btn tf-sm tf-ghost" data-do="lsrevert" data-tag="' + esc(h.tag) + '">Go back to ' + esc(h.tag) + "…</button>") + "</div>"; }).join("") + "</details>";
      landSay();
    },
  };
  function landSay(test) {
    var n = Object.keys(edits).length, f = $("#lsform"); if (!f) return;
    $('[type="submit"]', f).disabled = !n; $('[data-do="lsdiscard"]', f).disabled = !n;
    $("#lssay").className = "tf-small " + (test ? (test.ok ? "tf-or-okline" : "tf-fail") : "tf-dim");
    $("#lssay").innerHTML = test ? test.text : n ? n + (n === 1 ? " value changed. " : " values changed. ") + "Nothing is sent until you save." : "Nothing changed.";
  }

  /* ---------- Timers ---------- */
  var timerTab = {
    frame: function () { return '<div class="tf-or-listpad tf-or-padtop"><table class="tf-tbl"><thead><tr><th>Timer</th>' + (R.scope[0] === "s" ? "" : "<th>Scenario</th>") + '<th>Belongs to</th><th>Runs</th><th>State</th><th></th></tr></thead><tbody id="rows"></tbody></table></div>'; },
    start: function () {}, fast: function () { return 15000; },
    read: function () { return W.read.timers(scopeScenarios(R.scope)); },
    land: function (list) {
      var one = R.scope[0] === "s";
      $("#rows").innerHTML = list.map(function (t) { return "<tr><td><b>" + esc(t.name) + '</b> <span class="tf-mono tf-dim">' + esc(t.id) + "</span></td>" + (one ? "" : "<td>" + esc(t.scName) + "</td>") + "<td>" + esc(t.owner) + "</td><td>" + esc(t.text) + '</td><td><span class="tf-chip ' + (t.suspended || t.paused ? "" : "tf-ok") + '">' + (t.suspended ? "Suspended with its scenario" : t.paused ? "Paused" : "Running") + '</span></td><td class="tf-or-end">' + (t.suspended ? "" : '<button type="button" class="tf-btn tf-sm" data-do="timer" data-sc="' + t.sc + '" data-id="' + t.id + '" data-paused="' + (t.paused ? "0" : "1") + '">' + (t.paused ? "Continue" : "Pause") + "</button>") + "</td></tr>"; }).join("") || '<tr><td colspan="6"><div class="tf-empty"><p>No timers here.</p></div></td></tr>';
    },
  };

  var scopePage = {
    tabs: { processes: procsTab, channels: chanTab, landscape: landTab, timers: timerTab },
    draw: function () { this.tab = this.tabs[R.tab] || procsTab; this.tab.start(); $("#page").innerHTML = '<div id="head">' + scopeHead() + '</div><div id="tab">' + this.tab.frame() + "</div>"; this.fast = this.tab.fast; this.echo = this.tab.echo; },
    read: function () { return this.tab.read(); },
    land: function (d, how) { this.tab.land(d, how); var h = scopeHead(); if (this.h !== h && !UI.menuOpen()) { $("#head").innerHTML = h; this.h = h; } },
  };

  /* =====================================================================================================
     A process: opened as a run is on Builds
     ===================================================================================================== */
  var listCtx = { ids: [], from: null };
  // A step, or one pass of a loop: what the steps bar, the grid's columns and the list of steps count in.
  function stepUnits(m) {
    var units = [];
    m.steps.forEach(function (s, i) { var last = units[units.length - 1]; if (s.loop && last && last.loop === s.loop) last.steps.push(i); else units.push({ loop: s.loop, steps: [i], name: s.loop || s.name }); });
    return units;
  }
  function unitState(r, u) { var a = u.steps[0], b = u.steps[u.steps.length - 1]; return r.state === 3 || b < r.step ? "ok" : a > r.step ? "wait" : r.state === 18 ? "run" : r.state === 2 ? "wait" : "err"; }
  function stepsBar(r) {
    var m = W.mdl(r.sc, r.model), groups = [];
    stepUnits(m).forEach(function (u) { var g = groups[groups.length - 1]; if (u.loop && g && g.loop) g.units.push(u); else groups.push({ loop: !!u.loop, units: [u] }); });
    // A width goes by the root of the usual time: the slow part reads as slow and the quick ones keep their names.
    var wt = function (g) { var ms = 0; g.units.forEach(function (u) { u.steps.forEach(function (i) { ms += Math.max(m.steps[i].ms, 300); }); }); return Math.sqrt(ms); };
    var total = groups.reduce(function (n, g) { return n + wt(g); }, 0), x = 0;
    return '<div class="tf-stepsbar"><svg role="group" aria-label="Steps" width="100%" height="30">' + groups.map(function (g, gi) {
      var w = wt(g) / total * 100, at = x, gap = gi ? '<rect class="tf-sbgap" width="2" height="100%"/>' : ""; x += w;
      if (!g.loop) {
        var u = g.units[0], st = unitState(r, u);
        return '<a href="' + procHref(r.id, "trace") + '" aria-label="' + esc(u.name) + '"><title>' + esc(u.name) + (st === "err" ? ": stopped here" : st === "run" ? ": running" : st === "wait" ? ": not reached" : "") + '</title><svg x="' + at + '%" width="' + w + '%" height="100%"><rect class="tf-sbseg' + (st === "ok" ? "" : " tf-" + st) + '" width="100%" height="100%"/>' + gap + '<text x="10" y="19">' + esc(u.name) + "</text></svg></a>";
      }
      // The passes of a loop: one segment, a tick a pass, so thirty passes are still one line to read.
      var n = g.units.length, cur = g.units.filter(function (u) { var s = unitState(r, u); return s === "run" || s === "err"; })[0];
      var ticks = g.units.map(function (u, k) { var s = unitState(r, u); return '<rect class="tf-sbseg' + (s === "ok" ? "" : " tf-" + s) + '" x="' + (k / n * 100) + '%" width="' + (100 / n) + '%" height="100%"><title>' + esc(u.name) + '</title></rect><rect class="tf-sbgap" x="' + (k / n * 100) + '%" width="1" height="100%"/>'; }).join("");
      var label = n + " passes, " + g.units[0].name + " to " + g.units[n - 1].name + (cur ? " · in " + cur.name : "");
      return '<a href="' + procHref(r.id, "trace") + '" aria-label="' + esc(label) + '"><svg x="' + at + '%" width="' + w + '%" height="100%">' + ticks + gap + '<text class="tf-or-sblab" x="10" y="19">' + esc(label) + "</text></svg></a>";
    }).join("") + "</svg></div>";
  }
  function procHead(d) {
    var r = d.row, sc = W.scn(r.sc), st = STATE[r.state], at = listCtx.ids.indexOf(r.id);
    var stepper = at >= 0 && listCtx.ids.length > 1 ? '<span class="tf-or-stepper"><a class="tf-iconbtn tf-sm" ' + (at > 0 ? 'href="' + procHref(listCtx.ids[at - 1], R.tab === "messages" ? "messages" : R.tab) + '"' : 'aria-disabled="true"') + ' title="The one above (K)" aria-label="Previous process"><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M10 4l-4 4 4 4"/></svg></a><span class="tf-num">' + (at + 1) + " of " + listCtx.ids.length + '</span><a class="tf-iconbtn tf-sm" ' + (at < listCtx.ids.length - 1 ? 'href="' + procHref(listCtx.ids[at + 1], R.tab === "messages" ? "messages" : R.tab) + '"' : 'aria-disabled="true"') + ' title="The one below (J)" aria-label="Next process"><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M6 4l4 4-4 4"/></svg></a></span>' : "";
    // *Back* goes to the list this process was opened from, and to its scenario where it was opened by its address.
    var back = at >= 0 && listCtx.from || scopeHref("s:" + r.sc), backName = at >= 0 && listCtx.fromName || sc.name;
    var crumbs = '<div class="tf-crumbs">' + rootCrumb() + '</a><span class="tf-sep">›</span><a class="tf-crumb" href="' + scopeHref("s:" + r.sc) + '">' + esc(sc.name) + '</a><span class="tf-sep">›</span><b class="tf-mono">' + esc(r.key) + "</b>" + stepper + '<a class="tf-esc" href="' + back + '"><span class="tf-esc-t">Back to ' + esc(backName) + "</span><kbd>Esc</kbd></a></div>";
    var sub = esc(r.name) + " of " + esc(sc.name) + ", version " + esc(sc.version) + ". Started " + UI.when(r.start, true) + " on " + esc(r.node) + ", " + (r.state === 18 ? "running for " + UI.took(r.took) : r.state === 10 ? "stopped at " + esc(r.fail.stepName) + (r.fail.loop ? " · " + esc(r.fail.loop) : "") + " " + UI.ago(r.fail.at) : r.state === 3 ? "finished in " + UI.took(r.took) : r.state === 9 ? "aborted after " + UI.took(r.took) : "paused") + (r.restarts ? ", recovered " + (r.restarts === 1 ? "once" : r.restarts + " times") : "") + ".";
    var acts = "";
    if (r.state === 10) acts += '<button type="button" class="tf-btn tf-primary" data-do="recover" data-id="' + r.id + '">Recover</button><button type="button" class="tf-btn" data-do="recovervars" data-id="' + r.id + '">Recover with changes…</button><button type="button" class="tf-btn" data-do="skip" data-id="' + r.id + '">Skip the step…</button>';
    if (r.state === 18 || r.state === 2 || r.state === 10) acts += '<button type="button" class="tf-btn tf-danger" data-do="abort" data-id="' + r.id + '">Abort…</button>';
    if ((r.state === 3 || r.state === 9) && r.manualRestart) acts += '<button type="button" class="tf-btn" data-do="restart" data-id="' + r.id + '">Restart</button>';
    acts += '<button type="button" class="tf-btn tf-ghost" data-do="pmore" aria-haspopup="menu" aria-expanded="false">More ' + CARET + "</button>" + liveHtml();
    var tabs = [["overview", "Overview", ""], ["trace", "Trace", '<span class="tf-count">' + d.trace.length + "</span>"], ["messages", "Messages", '<span class="tf-count">' + d.messages.length + "</span>"], ["variables", "Variables", ""], ["diagram", "Diagram", ""]];
    return crumbs + '<div class="tf-fhead tf-bhead"><div><h1 class="tf-mono">' + esc(r.key) + ' <span class="tf-chip ' + (st[1] ? "tf-" + st[1] : "") + ' tf-run-chip">' + st[0] + "</span>" + echoOf(r.id) + '</h1><p class="tf-sub">' + sub + '</p></div><div class="tf-acts">' + acts + "</div></div>" + stepsBar(r, sc) +
      '<nav class="tf-tabs tf-countroom" aria-label="Process">' + tabs.map(function (t) { return '<a href="' + procHref(r.id, t[0]) + '"' + (R.tab === t[0] ? ' aria-current="page"' : "") + ">" + t[1] + " " + t[2] + "</a>"; }).join("") + "</nav>";
  }
  function problemHtml(d) {
    var r = d.row, f = r.fail, same = d.same, ch = d.ch;
    causeIds["p:" + r.id] = { ids: same.concat([r.id]), scName: r.scName, steps: [f.stepName] };
    var resp = d.messages.filter(function (m) { return m.name === "sapResponse"; })[0], last = d.messages.filter(function (m) { return m.stepIdx <= f.step && m.name !== "sapResponse"; }).slice(-1)[0];
    var ctx = "";
    if (same.length) ctx += same.length + " more " + (same.length === 1 ? "process" : "processes") + " of " + esc(r.scName) + " wait at this step. ";
    if (ch) ctx += ch.state !== 1 ? 'Channel <span class="tf-mono">' + esc(ch.ref) + "</span> has been stopped since " + UI.when(ch.since) + ". A recovery stops here again until it runs." : 'Channel <span class="tf-mono">' + esc(ch.ref) + "</span> runs since " + UI.when(ch.since) + ".";
    return '<div class="tf-problem"><h3>Stopped ' + (r.restarts ? "again " : "") + "at " + esc(f.stepName) + (f.loop ? " · " + esc(f.loop) : "") + ": " + esc(f.info) + "</h3><pre>" + esc(f.detail) + '</pre><div class="tf-acts"><a class="tf-btn tf-sm" href="' + procHref(r.id, "trace") + '">Show in the trace</a>' +
      (resp ? '<a class="tf-btn tf-sm tf-ghost" href="' + procHref(r.id, "messages", "sapResponse") + '">Open what SAP PI answered</a>' : "") + (last ? '<a class="tf-btn tf-sm tf-ghost" href="' + procHref(r.id, "messages", last.name) + '">Open ' + esc(last.name) + "</a>" : "") +
      '<button type="button" class="tf-btn tf-sm tf-ghost" data-do="ticket">Create ticket…</button></div>' + (ctx ? '<span class="tf-dim">' + ctx + "</span>" : "") +
      (ch && ch.state !== 1 || same.length ? '<div class="tf-acts">' + (ch && ch.state !== 1 ? '<button type="button" class="tf-btn tf-sm tf-primary" data-do="chan" data-what="start" data-sc="' + r.sc + '" data-ref="' + ch.ref + '">Start ' + esc(ch.ref) + "</button>" : "") + (same.length ? '<button type="button" class="tf-btn tf-sm" data-do="recoverall" data-cause="p:' + r.id + '">Recover all ' + (same.length + 1) + "…</button>" : "") + "</div>" : "") + "</div>";
  }
  // A message variable written twice is two messages. Each has its own address, `name@version`.
  function msgSub(m) { return m.versions > 1 ? m.name + "@" + m.ver : m.name; }
  function findMsg(list, sub) { var same = list.filter(function (m) { return m.name === sub; }); return list.filter(function (m) { return m.name + "@" + m.ver === sub; })[0] || same[same.length - 1] || list[list.length - 1] || null; }
  function msgRow(r, m, cur) { return '<a class="tf-or-msg" href="' + procHref(r.id, "messages", msgSub(m)) + '"' + (cur ? ' aria-current="true"' : "") + '><svg class="tf-ficon" viewBox="0 0 16 16" aria-hidden="true"><path d="M4 1.8h5.2L12 4.6V14H4z"/><path d="M9 2v3h3"/></svg><span class="tf-or-msgn"><b class="tf-mono">' + esc(m.name) + '</b><span class="tf-dim">' + esc(m.step) + (m.ver ? ", written again" : "") + '</span></span><span class="tf-or-msgm tf-dim">' + (m.format === "BIN" ? "binary" : m.format) + " · " + UI.size(m.bytes.length) + "</span></a>"; }
  function overviewHtml(d) {
    var r = d.row, html = '<div class="tf-runov">';
    if (r.state === 10) html += problemHtml(d);
    else if (r.state === 18) html += '<div class="tf-callout tf-info">At <b>' + stepLabel(r.stepName, r.loop) + "</b>, step " + (r.step + 1) + " of " + r.steps + "." + (r.restarts ? " Recovered " + UI.ago(r.restartAt) + "." : "") + " This page reads it every 2 s until it ends.</div>";
    else if (r.state === 9) html += '<div class="tf-callout">Aborted' + (r.by ? " by " + esc(r.by) : "") + " at <b>" + esc(r.stepName) + "</b>, " + UI.when(r.end, true) + ". An aborted process can be restarted from its first step, not recovered.</div>";
    html += '<div class="tf-grid"><section class="tf-panel tf-headed" aria-label="Process"><header><h3>Process</h3></header><dl class="tf-facts tf-runfacts"><dt>Scenario</dt><dd><a class="tf-or-lnk" href="' + scopeHref("s:" + r.sc) + '">' + esc(r.scName) + "</a></dd><dt>Model</dt><dd>" + esc(r.name) + ' <span class="tf-mono tf-dim">' + esc(r.model) + "</span></dd><dt>" + esc(r.keyName) + '</dt><dd class="tf-mono">' + esc(r.key) + '</dd><dt>Process id</dt><dd class="tf-mono">' + esc(r.id) + " on " + esc(r.node) + "</dd><dt>Started</dt><dd>" + UI.when(r.start, true) + "</dd><dt>" + (r.end ? "Took" : "Open for") + '</dt><dd data-took="' + r.id + '">' + UI.took(r.took) + "</dd><dt>Recovered</dt><dd>" + (r.restarts ? r.restarts + (r.restarts === 1 ? " time, " : " times, last ") + UI.when(r.restartAt, true) : '<span class="tf-dim">never</span>') + "</dd></dl></section>" +
      '<section class="tf-panel tf-headed" aria-label="Messages"><header><h3>Messages</h3><a class="tf-open" href="' + procHref(r.id, "messages") + '">All messages</a></header><div class="tf-or-msgs">' + (d.messages.map(function (m) { return msgRow(r, m, false); }).join("") || '<p class="tf-dim tf-or-pad">It holds no message yet.</p>') + "</div></section></div></div>";
    return html;
  }
  var traceMode = "all";
  function traceHtml(d) {
    var r = d.row, list = d.trace.filter(function (e) { return traceMode === "all" || (traceMode === "steps" ? e.action === 4 || e.action === 5 || e.type > 0 : e.type > 0 || e.action === 11 || e.action === 12); });
    return '<div class="tf-or-tbar"><span class="tf-seg" role="group" aria-label="Show">' + [["all", "Everything"], ["steps", "Steps"], ["problems", "Problems"]].map(function (m) { return '<button type="button" data-do="tracemode" data-mode="' + m[0] + '" aria-pressed="' + (traceMode === m[0]) + '">' + m[1] + "</button>"; }).join("") + '</span><span class="tf-dim tf-small">' + list.length + " of " + d.trace.length + " entries" + (r.state === 18 ? ", growing" : "") + '</span></div><div class="tf-panel tf-or-trace">' + list.map(function (e) {
      var tone = e.type === 2 ? "err" : e.type === 1 ? "warn" : e.action === 3 ? "ok" : e.action === 11 || e.action === 12 || e.action === 26 ? "info" : "";
      // What the entry changed, named under it: a message as a chip that opens it, a value with what it was.
      var vars = (e.vars || []).map(function (v) {
        if (v.ref) return '<a class="tf-chip tf-info tf-key" href="' + procHref(r.id, "messages", v.key + "@" + v.ver) + '" title="' + (v.ver ? "Written again here. Open this version." : "Open this message") + '">' + esc(v.key) + (v.ver ? " · changed" : "") + "</a>";
        return '<span class="tf-or-chg' + (v.scope === "L" ? " tf-or-chg-l" : "") + '" title="' + (v.scope === "L" ? "Local to token T1" : "A process variable") + '"><span class="tf-mono">' + esc(v.key) + "</span>" + (v.was !== null ? ' <span class="tf-or-was tf-mono">' + esc(v.was) + "</span> →" : " =") + ' <b class="tf-mono">' + esc(v.value) + "</b></span>";
      }).join("");
      if (vars) vars = '<span class="tf-or-chgs">' + vars + "</span>";
      return '<div class="tf-or-te' + (tone ? " tf-or-te-" + tone : "") + (e.action === 4 ? " tf-or-te-step" : "") + '"><span class="tf-or-tt tf-num">' + UI.clock(e.date) + '<span class="tf-dim">.' + ("00" + (e.date % 1000)).slice(-3) + '</span></span><span class="tf-dot' + (tone ? " tf-" + tone : "") + '"></span><span class="tf-or-ts">' + esc(OC.SOURCES[e.source]) + '</span><span class="tf-or-ti">' + esc(e.info) + vars + "</span></div>";
    }).join("") + "</div>";
  }
  /* The variables, by step. A row is a variable, a column is a step, and a value stands only where a step set or
     changed it; the line after it says it still holds. So a row reads as that variable's life, and a column as what
     one step did. The page works it out from the trace: each entry's two lists, compared with the entry before. */
  var varMode = "changes", varView = null, varFilter = "";
  function varRows(d) {
    var by = {}, order = [];
    d.trace.forEach(function (e) {
      (e.vars || []).forEach(function (v) {
        if (!by[v.key]) { by[v.key] = { key: v.key, scope: v.scope, type: v.type, ref: v.ref, changes: [] }; order.push(v.key); }
        by[v.key].changes.push({ col: e.step === null ? -1 : e.step, at: e.date, value: v.value, was: v.was, ver: v.ver });
      });
    });
    return order.map(function (k) { return by[k]; });
  }
  function varValue(d, h, c, cut) {
    if (h.ref) { var m = d.messages.filter(function (x) { return x.id === c.value; })[0]; return (m ? (m.format === "BIN" ? "binary" : m.format) + " · " + UI.size(m.bytes.length) : "message"); }
    return c.value === "" ? "empty" : cut && c.value.length > 22 ? c.value.slice(0, 21) + "…" : c.value;
  }
  function nameAt(m, i) { return i < 0 ? "Start" : m.steps[i].name + (m.steps[i].loop ? " · " + m.steps[i].loop : ""); }
  function reachedStep(r, m) { return r.state === 3 ? m.steps.length - 1 : r.step; }
  function variablesHtml(d) {
    var r = d.row, m = W.mdl(r.sc, r.model), units = stepUnits(m), view = varView || (units.length > 9 ? "at" : "grid");
    var views = [["grid", "Grid"], ["at", "At a step"], ["log", "Changes"]];
    var say = view === "grid" ? "A value stands where a step set or changed it. The line after it means it still holds." + (units.length < m.steps.length ? " A pass of the loop is one column." : "") : view === "at" ? "Every variable as one step left it, with what that step changed first." : "Every write, in the order it happened.";
    return '<div class="tf-or-tbar"><span class="tf-seg" role="group" aria-label="View">' + views.map(function (v) { return '<button type="button" data-do="varview" data-view="' + v[0] + '" aria-pressed="' + (view === v[0]) + '">' + v[1] + "</button>"; }).join("") + "</span>" +
      (view === "grid" ? '<span class="tf-seg" role="group" aria-label="Show"><button type="button" data-do="varmode" data-mode="changes" aria-pressed="' + (varMode === "changes") + '">Changes</button><button type="button" data-do="varmode" data-mode="values" aria-pressed="' + (varMode === "values") + '">Every value</button></span>' : "") +
      (view === "log" ? '<label class="tf-fsearch tf-or-vfilter">' + LENS + '<input id="varfilter" placeholder="A variable’s name" aria-label="Filter by variable" spellcheck="false" value="' + esc(varFilter) + '"></label>' : "") +
      '<span class="tf-dim tf-small">' + say + "</span></div>" + (view === "grid" ? varGrid(d, m, units) : view === "at" ? varAt(d, m) : varLog(d, m)) +
      (r.state === 10 ? '<p class="tf-dim tf-small tf-or-note">A recovery runs <b>' + stepLabel(r.fail.stepName, r.fail.loop) + '</b> again with the values it holds now. <button type="button" class="tf-linkish" data-do="recovervars" data-id="' + r.id + '">Recover with changes…</button></p>' : "");
  }
  /* The grid. A row is a variable and a column is a step, or one pass of a loop, so a loop of twelve passes over
     three steps is twelve columns and not thirty-six. The variable's column stays while the steps scroll. */
  function varGrid(d, m, units) {
    var r = d.row, rows = varRows(d), reached = reachedStep(r, m), cols = [{ start: true, steps: [-1], name: "Start" }].concat(units);
    var has = function (c, col) { return c.steps.indexOf(col) >= 0; };
    var head = '<th class="tf-or-vn">Variable</th>' + cols.map(function (c) {
      var st = c.start ? "ok" : unitState(r, c), tip = c.start ? "What the process was started with" : c.loop ? "Pass " + c.name + ": " + c.steps.map(function (i) { return m.steps[i].name; }).join(", ") : c.name;
      return '<th class="tf-or-vh tf-or-vh-' + (st === "wait" ? "todo" : st) + (c.loop ? " tf-or-vh-pass" : "") + '"><span class="tf-cut" title="' + esc(tip) + '">' + esc(c.name) + "</span></th>";
    }).join("");
    var group = function (scope, title, say) {
      var list = rows.filter(function (h) { return h.scope === scope; });
      if (!list.length) return "";
      return '<tr class="tf-or-vg"><th colspan="' + (cols.length + 1) + '"><span>' + title + ' <span class="tf-dim">' + say + "</span></span></th></tr>" + list.map(function (h) {
        var firstCol = h.changes[0].col, cells = cols.map(function (c) {
          var here = h.changes.filter(function (x) { return has(c, x.col); }), last = here[here.length - 1], lastStep = c.steps[c.steps.length - 1];
          if (here.length) {
            var set = here[0].was === null, tip = (set ? "Set" : "Changed") + " by " + nameAt(m, last.col) + (here.length > 1 ? ", " + here.length + " writes here: " + here.map(function (x) { return x.value; }).join(", ") : set ? "" : ". It was " + here[0].was) + ".";
            return '<td class="tf-or-vc tf-or-vc-' + (set ? "set" : "chg") + '"><button type="button" class="tf-or-vcell' + (h.ref ? " tf-chip tf-info" : " tf-mono") + '" data-do="varcell" data-key="' + esc(h.key) + '" data-col="' + last.col + '" title="' + esc(tip) + '">' + esc(varValue(d, h, last, true)) + "</button>" + (here.length > 1 ? '<span class="tf-or-vx" title="' + esc(tip) + '">' + here.length + "×</span>" : "") + "</td>";
          }
          if (c.steps[0] > firstCol && c.steps[0] <= reached) { var held = h.changes.filter(function (x) { return x.col < c.steps[0]; }).slice(-1)[0]; return '<td class="tf-or-vc tf-or-vc-same" title="Still ' + esc(varValue(d, h, held, false)) + '">' + (varMode === "values" ? '<span class="tf-dim' + (h.ref ? "" : " tf-mono") + '">' + esc(varValue(d, h, held, true)) + "</span>" : "<i></i>") + "</td>"; }
          return '<td class="tf-or-vc' + (lastStep > reached ? " tf-or-vc-todo" : "") + '"></td>';
        }).join("");
        return '<tr><th class="tf-or-vn"><button type="button" class="tf-or-vname tf-mono" data-do="varcell" data-key="' + esc(h.key) + '" data-col="x" title="Every write of ' + esc(h.key) + '">' + esc(h.key) + '</button> <span class="tf-dim">' + esc(h.type) + "</span></th>" + cells + "</tr>";
      }).join("");
    };
    var colgroup = '<colgroup><col class="tf-or-c-name">' + cols.map(function (c) { return '<col class="' + (c.loop ? "tf-or-c-pass" : "tf-or-c-step") + '">'; }).join("") + "</colgroup>";
    return '<div class="tf-or-vwrap" data-keep="grid"><table class="tf-tbl tf-or-vgrid' + (cols.length > 9 ? " tf-or-vwide" : "") + '">' + colgroup + "<thead><tr>" + head + "</tr></thead><tbody>" + group("P", "Process variables", "every step of this process sees them") + group("L", "Local to token T1", "only this path of the process sees them") + "</tbody></table></div>";
  }
  /* At a step. The steps down the side, however many, and every variable as the picked step left it: what it changed
     first, with what the value was, then the rest with the step that last wrote it. One trace entry holds every
     variable, so this view needs the entries around one step and not the whole trace. Nothing picked follows the
     process: a running one shows its newest step. */
  function varAt(d, m) {
    var r = d.row, rows = varRows(d), reached = reachedStep(r, m), pick = procPage.at === null ? (r.fail ? r.fail.step : reached) : Math.min(procPage.at, reached);
    var count = {}; rows.forEach(function (h) { h.changes.forEach(function (c) { count[c.col] = (count[c.col] || 0) + 1; }); });
    var item = function (i) {
      var st = i < 0 ? "ok" : r.state === 3 || i < r.step ? "ok" : i > r.step ? "todo" : r.state === 18 ? "run" : r.state === 2 ? "todo" : "err", s = m.steps[i];
      return '<button type="button" class="tf-or-srow' + (s && s.loop ? " tf-or-sin" : "") + '" data-do="varat" data-step="' + i + '"' + (i === pick ? ' aria-current="true"' : "") + (st === "todo" ? " disabled" : "") + ">" + (st === "ok" ? G.ok : st === "err" ? G.warn : st === "run" ? G.run : G.off) + '<span class="tf-cut">' + esc(i < 0 ? "Start" : s.name) + "</span>" + (count[i] ? '<span class="tf-or-sn" title="' + count[i] + (count[i] === 1 ? " write" : " writes") + '">' + count[i] + "</span>" : "") + "</button>";
    };
    var list = item(-1), pass = null;
    m.steps.forEach(function (s, i) { if (s.loop && s.loop !== pass) list += '<div class="tf-or-spass">Pass ' + esc(s.loop) + "</div>"; pass = s.loop; list += item(i); });
    var when = d.trace.filter(function (e) { return pick < 0 ? e.step === null : e.step === pick; }).slice(-1)[0];
    var changed = [], rest = { P: [], L: [] };
    rows.forEach(function (h) {
      var upto = h.changes.filter(function (c) { return c.col <= pick; }); if (!upto.length) return;
      var here = upto.filter(function (c) { return c.col === pick; }), last = upto[upto.length - 1];
      if (here.length) changed.push([h, last, here[0].was, here.length]); else rest[h.scope].push([h, last]);
    });
    var val = function (h, c) { return h.ref ? '<a class="tf-chip tf-info tf-key" href="' + procHref(r.id, "messages", h.key + "@" + c.ver) + '">' + esc(varValue(d, h, c, false)) + "</a>" : '<span class="tf-mono tf-or-aval">' + esc(c.value === "" ? "empty" : c.value) + "</span>"; };
    var nm = function (h) { return '<td><button type="button" class="tf-or-vname tf-mono" data-do="varcell" data-key="' + esc(h.key) + '" data-col="' + pick + '">' + esc(h.key) + '</button> <span class="tf-dim">' + esc(h.type) + (h.scope === "L" ? ", local" : "") + "</span></td>"; };
    var sec = function (title, html) { return html ? '<tr class="tf-or-vg"><th colspan="3"><span>' + title + "</span></th></tr>" + html : ""; };
    var body = sec("Changed by this step", changed.map(function (x) { return '<tr class="tf-or-achg">' + nm(x[0]) + "<td>" + val(x[0], x[1]) + (x[3] > 1 ? ' <span class="tf-or-vx">' + x[3] + "×</span>" : "") + '</td><td class="tf-dim">' + (x[2] === null ? "new" : x[0].ref ? "written again" : 'was <span class="tf-or-was tf-mono">' + esc(x[2]) + "</span>") + "</td></tr>"; }).join("")) +
      ["P", "L"].map(function (scope) { return sec(scope === "P" ? 'Process variables it left alone' : "Local to token T1, left alone", rest[scope].map(function (x) { return "<tr>" + nm(x[0]) + "<td>" + val(x[0], x[1]) + '</td><td class="tf-dim">since ' + esc(nameAt(m, x[1].col)) + "</td></tr>"; }).join("")); }).join("");
    var total = rows.length, exist = changed.length + rest.P.length + rest.L.length;
    return '<div class="tf-or-vsplit"><nav class="tf-or-slist" aria-label="Steps" data-keep="steps">' + list + '</nav><section class="tf-or-atpane"><header class="tf-or-athead"><span class="tf-or-stepper"><button type="button" class="tf-iconbtn tf-sm" data-do="varat" data-step="' + (pick - 1) + '"' + (pick <= -1 ? " disabled" : "") + ' aria-label="The step before" title="The step before"><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M10 4l-4 4 4 4"/></svg></button><button type="button" class="tf-iconbtn tf-sm" data-do="varat" data-step="' + (pick + 1) + '"' + (pick >= reached ? " disabled" : "") + ' aria-label="The step after" title="The step after"><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M6 4l4 4-4 4"/></svg></button></span><b>' + (pick < 0 ? "Start" : stepLabel(m.steps[pick].name, m.steps[pick].loop)) + '</b><span class="tf-dim tf-small">' + (pick < 0 ? "what the process was started with" : "step " + (pick + 1) + " of " + m.steps.length + (when ? ", " + UI.clock(when.date) : "")) + " · " + exist + " of " + total + " variables exist here" + (procPage.at === null && r.state === 18 ? " · following the process" : "") + "</span></header>" +
      '<table class="tf-tbl tf-or-attbl"><thead><tr><th>Variable</th><th>Value</th><th>Before</th></tr></thead><tbody>' + (body || '<tr><td colspan="3"><span class="tf-dim">No variable exists yet.</span></td></tr>') + "</tbody></table></section></div>";
  }
  /* The changes. Every write as a row, in the order it happened: the trace with everything that changed nothing left
     out. A variable's name narrows the list to it. */
  function varLog(d, m) {
    var r = d.row, list = [], f = varFilter.trim().toLowerCase();
    varRows(d).forEach(function (h) { h.changes.forEach(function (c) { list.push([c.at, h, c]); }); });
    list.sort(function (a, b) { return a[0] - b[0]; });
    var shown = list.filter(function (x) { return !f || x[1].key.toLowerCase().indexOf(f) >= 0; });
    return '<table class="tf-tbl tf-or-logtbl"><thead><tr><th>When</th><th>Step</th><th>Variable</th><th>Was</th><th>Now</th></tr></thead><tbody>' + (shown.map(function (x) {
      var h = x[1], c = x[2];
      return '<tr><td class="tf-num">' + UI.clock(c.at) + '<span class="tf-dim">.' + ("00" + (c.at % 1000)).slice(-3) + "</span></td><td>" + (c.col < 0 ? "Start" : stepLabel(m.steps[c.col].name, m.steps[c.col].loop)) + '</td><td><button type="button" class="tf-or-vname tf-mono" data-do="varonly" data-key="' + esc(h.key) + '" title="Only ' + esc(h.key) + '">' + esc(h.key) + "</button>" + (h.scope === "L" ? ' <span class="tf-dim">local</span>' : "") + '</td><td class="tf-dim tf-mono">' + (c.was === null ? "" : h.ref ? "" : esc(c.was)) + "</td><td>" + (h.ref ? '<a class="tf-chip tf-info tf-key" href="' + procHref(r.id, "messages", h.key + "@" + c.ver) + '">' + esc(varValue(d, h, c, false)) + (c.ver ? " · written again" : "") + "</a>" : '<b class="tf-mono">' + esc(c.value === "" ? "empty" : c.value) + "</b>") + "</td></tr>";
    }).join("") || '<tr><td colspan="5"><div class="tf-empty"><p>No variable has “' + esc(varFilter) + '” in its name.</p></div></td></tr>') + '</tbody></table><p class="tf-dim tf-small tf-or-note">' + shown.length + (f ? " of " + list.length : "") + (list.length === 1 ? " write" : " writes") + " in " + (reachedStep(r, m) + 1) + " steps.</p>";
  }
  // One variable's history, at the cell pressed: each change with its step and time, and for a message the way to it.
  function varPopover(btn) {
    var d = procPage.d, r = d.row, m = W.mdl(r.sc, r.model), h = varRows(d).filter(function (x) { return x.key === btn.getAttribute("data-key"); })[0], col = btn.getAttribute("data-col");
    if (!h) return;
    var at = h.changes.filter(function (c) { return String(c.col) === col; }).slice(-1)[0] || h.changes[h.changes.length - 1];
    var list = h.changes.map(function (c) {
      var on = c === at;
      return '<div class="tf-or-hrow' + (on ? " tf-or-hon" : "") + '"><span class="tf-num tf-dim">' + UI.clock(c.at) + '</span><span class="tf-cut">' + esc(c.col < 0 ? "Start" : m.steps[c.col].name) + "</span>" + (h.ref ? '<a class="tf-chip tf-info tf-key" data-pick="go:' + esc(h.key + "@" + c.ver) + '" href="' + procHref(r.id, "messages", h.key + "@" + c.ver) + '">' + esc(varValue(d, h, c, false)) + "</a>" : '<span class="tf-mono tf-or-hval">' + esc(c.value === "" ? "empty" : c.value) + "</span>") + "</div>";
    }).join("");
    var acts = h.ref ? '<hr><button type="button" data-pick="go:' + esc(h.key + "@" + at.ver) + '"><span>Open ' + esc(h.key) + (h.changes.length > 1 ? ", as " + esc(at.col < 0 ? "the start" : m.steps[at.col].name) + " left it" : "") + "</span></button>" + (at.ver > 0 ? '<button type="button" data-pick="cmp:' + at.ver + '"><span>Compare with the version before</span></button>' : "") : '<hr><button type="button" data-pick="copy"><span>Copy the value</span></button>';
    UI.menu(btn, '<div class="tf-rsw-mh">' + esc(h.key) + ", " + (h.scope === "L" ? "local to token T1" : "a process variable") + ", " + esc(h.type) + (h.changes.length > 1 ? ". Written " + h.changes.length + " times." : ". Written once.") + '</div><div class="tf-or-hist">' + list + "</div>" + acts,
      { cls: "tf-rsw-m tf-or-vpop", onpick: function (v) {
        if (v.slice(0, 3) === "go:") go(procHref(r.id, "messages", v.slice(3)));
        else if (v.slice(0, 4) === "cmp:") { var ver = +v.slice(4), a = d.messages.filter(function (x) { return x.name === h.key && x.ver === ver - 1; })[0], b = d.messages.filter(function (x) { return x.name === h.key && x.ver === ver; })[0]; if (a && b) Viewer.compare(a, b); }
        else UI.toast("Copied " + h.key + ".");
      } });
  }
  function diagramHtml(d) {
    var r = d.row, sc = W.scn(r.sc), m = W.mdl(r.sc, r.model), units = stepUnits(m), w = 150, gap = 34, x0 = 60, y = 86;
    // The model's activities: a loop's body once, however often it ran. The pass the process is in colours it.
    var nodes = [], loop = null;
    units.forEach(function (u) {
      if (!u.loop) { nodes.push({ steps: [u.steps[0]], name: u.name, ch: m.steps[u.steps[0]].ch }); return; }
      if (!loop) { loop = { from: nodes.length, passes: 0, units: [] }; u.steps.forEach(function (i, k) { nodes.push({ body: k, steps: [], name: m.steps[i].name, ch: m.steps[i].ch }); }); loop.to = nodes.length - 1; }
      loop.passes++; loop.units.push(u); u.steps.forEach(function (i, k) { nodes[loop.from + k].steps.push(i); });
    });
    var st = function (n) {
      var a = n.steps[0], b = n.steps[n.steps.length - 1], here = n.steps.indexOf(r.step) >= 0;
      if (r.state === 3 || b < r.step) return "ok";
      if (here) return r.state === 18 ? "run" : r.state === 2 ? "todo" : "bad";
      return a < r.step ? "ok" : "todo";
    };
    var n = nodes.length, width = x0 + n * (w + gap) + 60, X = function (i) { return x0 + i * (w + gap); };
    var boxes = nodes.map(function (nd, i) { var k = st(nd); return '<g class="tf-or-node tf-or-n-' + k + '"><rect x="' + X(i) + '" y="' + (y - 24) + '" width="' + w + '" height="48" rx="6"/><text x="' + (X(i) + w / 2) + '" y="' + (y + 4) + '">' + esc(nd.name) + "</text>" + (nd.ch ? '<text class="tf-or-nch" x="' + (X(i) + w / 2) + '" y="' + (y + 44) + '">' + esc(nd.ch) + "</text>" : "") + "</g>"; }).join("");
    var edges = "";
    for (var i = 0; i <= n; i++) { var a = i === 0 ? x0 - 26 : X(i - 1) + w, b = i === n ? X(n) - gap + 26 : X(i), done = r.state === 3 || i === 0 || st(nodes[i - 1]) === "ok" && (i === n ? r.state === 3 : st(nodes[i]) !== "todo"); edges += '<path class="tf-or-edge' + (done ? " tf-or-e-done" : "") + '" d="M' + a + " " + y + "H" + (b - 2) + '" marker-end="url(#oc-arrow' + (done ? "-d" : "") + ')"/>'; }
    var frame = "";
    if (loop) {
      var cur = loop.units.filter(function (u) { return u.steps.indexOf(r.step) >= 0; })[0], gone = loop.units.filter(function (u) { return unitState(r, u) === "ok"; }).length, fx = X(loop.from) - 14, fw = X(loop.to) + w + 14 - fx;
      frame = '<rect class="tf-or-loop" x="' + fx + '" y="' + (y - 52) + '" width="' + fw + '" height="118" rx="8"/><path class="tf-or-edge' + (gone ? " tf-or-e-done" : "") + '" d="M' + (X(loop.to) + w / 2) + " " + (y - 24) + "v-14H" + (X(loop.from) + w / 2) + 'v12" marker-end="url(#oc-arrow' + (gone ? "-d" : "") + ')"/><text class="tf-or-looplab" x="' + (fx + 10) + '" y="' + (y - 60) + '">' + loop.passes + " passes, " + esc(loop.units[0].name) + " to " + esc(loop.units[loop.passes - 1].name) + " · " + gone + " done" + (cur ? ", in " + esc(cur.name) : "") + "</text>";
    }
    var at = nodes.filter(function (nd) { return nd.steps.indexOf(r.step) >= 0; })[0], ai = nodes.indexOf(at);
    var failed = (r.state === 10 || r.state === 9) && at ? '<g class="tf-or-node tf-or-n-bad"><path class="tf-or-edge tf-or-e-bad" d="M' + (X(ai) + w / 2) + " " + (y + 52) + 'v34" marker-end="url(#oc-arrow-b)"/><rect x="' + (X(ai) + w / 2 - 80) + '" y="' + (y + 90) + '" width="160" height="36" rx="18"/><text x="' + (X(ai) + w / 2) + '" y="' + (y + 113) + '">' + (r.state === 10 ? "Waits for recovery" : "Aborted") + "</text></g>" : "";
    return '<div class="tf-panel tf-or-diagram"><svg viewBox="0 0 ' + width + ' 226" width="100%" role="img" aria-label="The process model, with the way this process took"><defs><marker id="oc-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0L10 5L0 10z"/></marker><marker id="oc-arrow-d" class="tf-or-m-done" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0L10 5L0 10z"/></marker><marker id="oc-arrow-b" class="tf-or-m-bad" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0L10 5L0 10z"/></marker></defs>' +
      frame + '<circle class="tf-or-start" cx="' + (x0 - 38) + '" cy="' + y + '" r="10"/><circle class="tf-or-stop' + (r.state === 3 ? " tf-or-e-done" : "") + '" cx="' + (X(n) - gap + 40) + '" cy="' + y + '" r="10"/>' + edges + boxes + failed + '</svg><p class="tf-dim tf-small">' + esc(r.name) + ", version " + esc(sc.version) + ". The way this process took is in ink" + (loop ? ", and a loop is drawn once, as the model has it" : "") + ". In knobas the picture is the one Orchestra draws, with this laid over it from the model's node positions.</p></div>";
  }
  var procPage = {
    fast: function () { return this.row && this.row.state === 18 ? 2000 : 5000; },
    at: null,
    draw: function () { this.sig = null; this.msgSig = null; this.view = null; this.row = null; if (this.pid !== R.pid) { this.at = null; this.pid = R.pid; } $("#page").innerHTML = '<div id="head"></div><p class="tf-or-heldline tf-or-heldpad" id="held" hidden></p><div class="tf-runbody" id="tab"></div>'; },
    read: function () {
      var id = R.pid, row = W.read.process(id); if (!row) return { gone: true };
      var sc = W.scn(row.sc), st = row.fail ? W.mdl(row.sc, row.model).steps[row.fail.step] : null, ch = st && st.ch ? W.chan(sc, st.ch) : null;
      return { row: row, trace: W.read.trace(id), messages: OC.messages(W, id), vars: OC.variables(W, id), same: W.read.sameStep(id), ch: ch ? { ref: ch.ref, state: ch.state, since: ch.since } : null };
    },
    land: function (d) {
      if (d.gone) { $("#head").innerHTML = '<div class="tf-crumbs">' + rootCrumb() + '</a></div>'; $("#tab").innerHTML = '<div class="tf-empty tf-nohere"><p>' + esc(W.name) + " no longer has process " + esc(R.pid) + ". It was deleted, or housekeeping removed it.</p><a class=\"tf-btn tf-sm\" href=\"" + scopeHref("all") + '">All scenarios</a></div>'; return; }
      var first = !this.row; this.row = d.row; this.d = d;
      var sig = d.row.rev + "|" + d.trace.length + "|" + d.same.length + "|" + (d.ch ? d.ch.state : "") + "|" + R.tab + "|" + (echoes[d.row.id] ? echoes[d.row.id].text : "");
      if (sig !== this.sig) { if (!UI.menuOpen()) $("#head").innerHTML = procHead(d); if (first) drawRail(); }
      if (R.tab === "messages") this.messages(d);
      else if (sig !== this.sig || first) {
        var tab = $("#tab"), keep = {};
        $$("[data-keep]", tab).forEach(function (el) { keep[el.getAttribute("data-keep")] = [el.scrollTop, el.scrollLeft]; });
        tab.innerHTML = R.tab === "trace" ? traceHtml(d) : R.tab === "variables" ? variablesHtml(d) : R.tab === "diagram" ? diagramHtml(d) : overviewHtml(d);
        $$("[data-keep]", tab).forEach(function (el) {
          var k = keep[el.getAttribute("data-keep")], cur = $('[aria-current="true"]', el);
          if (k) { el.scrollTop = k[0]; el.scrollLeft = k[1]; } else if (cur) el.scrollTop = cur.offsetTop - el.clientHeight / 2;
        });
      }
      this.sig = sig; drawLive();
    },
    // The viewer is drawn once for a message and left alone by later reads: a fold or a pipeline being edited stays.
    messages: function (d) {
      var r = d.row, cur = findMsg(d.messages, R.sub), msgSig = d.messages.map(function (m) { return m.id; }).join(",") + "|" + (cur ? cur.id : "");
      if (msgSig === this.msgSig) return;
      this.msgSig = msgSig;
      if (!cur) { $("#tab").innerHTML = '<div class="tf-empty"><p>This process holds no message yet.</p></div>'; return; }
      $("#tab").innerHTML = '<div class="tf-or-mgrid"><aside class="tf-ftreebox tf-or-mlist" aria-label="Messages"><header><span class="tf-pane-h">In the order the process set them</span></header><div class="tf-or-msgs">' + d.messages.map(function (m) { return msgRow(r, m, m === cur); }).join("") + '</div><footer class="tf-or-mfoot"><span><kbd>[</kbd><kbd>]</kbd> message</span><span><kbd>J</kbd><kbd>K</kbd> process</span></footer></aside><article class="tf-fileview" id="fileview"></article></div>';
      var before = d.messages.filter(function (m) { return m.name === cur.name && m.ver === cur.ver - 1; })[0] || null;
      this.view = Viewer.mount($("#fileview"), cur, { before: before, onstep: function () { go(procHref(r.id, "trace")); } });
    },
    echo: function () { if (this.d) { this.sig = null; this.land(this.d); } },
  };

  function recoverVars(id) {
    var d = procPage.d, r = d.row, v = d.vars, msg = d.messages.filter(function (m) { return m.stepIdx <= r.fail.step && m.name !== "sapResponse"; }).slice(-1)[0];
    var text = msg ? new TextDecoder(msg.encoding ? "utf-8" : "windows-1252").decode(msg.bytes) : "";
    if (msg && msg.contentType === "application/edifact") text = text.replace(/'/g, "'\n").replace(/\n$/, "");
    var rows = v.local.concat(v.process.filter(function (x) { return !x.ref; })).map(function (x, i) { return '<label for="rv' + i + '" class="tf-k">' + esc(x.key) + '</label><input id="rv' + i + '" value="' + esc(x.value) + '" spellcheck="false">'; }).join("");
    UI.dialog({ title: "Recover with changes", sub: "The step <b>" + esc(r.fail.stepName) + "</b> of " + esc(r.key) + " runs again, with what you set here.", cls: "tf-dwide", body: '<div class="tf-formgrid">' + rows + "</div>" + (msg ? '<p class="tf-pane-h">' + esc(msg.name) + ", the message this step reads</p><textarea class=\"tf-or-edit tf-mono\" rows=\"11\" spellcheck=\"false\" data-msg>" + esc(text) + '</textarea><p class="tf-dim tf-small">Edited here as text. knobas uploads the changed copy and hands the step that one. The message the process holds stays as it was.</p>' : ""),
      foot: '<span class="tf-dwhy" data-why>Nothing changed yet. Recover runs the step as it was.</span><button type="button" class="tf-btn" data-close>Cancel</button><button type="button" class="tf-btn tf-primary" data-ok>Recover</button>',
      onopen: function (el, api) {
        var changed = false; el.addEventListener("input", function () { changed = true; $("[data-why]", el).textContent = "Changed. The step runs with your values."; $("[data-ok]", el).textContent = "Recover with these"; });
        $("[data-ok]", el).onclick = function () { api.close(); write({ label: "Recover " + r.key + (changed ? " with changes" : ""), verb: "Recover", ids: [id], done: "Recovered " + r.key + (changed ? " with your changes." : "."), run: function () { W.write.recover([id], changed ? "vars" : undefined); } }); };
      } });
  }

  /* =====================================================================================================
     The server
     ===================================================================================================== */
  var openEvent = null;
  var serverPage = {
    fast: function () { return 15000; },
    draw: function () { $("#page").innerHTML = '<div id="head"></div><p class="tf-or-heldline tf-or-heldpad" id="held" hidden></p><div class="tf-runbody" id="tab"></div>'; this.sig = null; },
    read: function () { return { info: W.read.server(), events: W.read.events(), checks: W.read.checks(), channels: W.read.channels(null) }; },
    land: function (d) {
      this.d = d;
      var errs = d.events.filter(function (e) { return e.type === 2; }).length, warn = d.checks.filter(function (c) { return c.result !== "ok"; }).length;
      var tabs = [["overview", "Overview", ""], ["events", "System events", '<span class="tf-count' + (errs ? " tf-err" : "") + '">' + (errs ? errs + (errs === 1 ? " error" : " errors") : d.events.length) + "</span>"], ["health", "Health checks", '<span class="tf-count' + (warn ? " tf-warn" : "") + '">' + (warn ? warn + " not ok" : d.checks.length) + "</span>"]];
      var head = '<div class="tf-crumbs">' + rootCrumb() + '</a><span class="tf-sep">›</span><b>Server</b></div><div class="tf-fhead tf-bhead"><div><h1 class="tf-mono">' + esc(W.host) + ' <span class="tf-chip ' + (errs ? "tf-err" : warn ? "tf-warn" : "tf-ok") + ' tf-run-chip">' + (errs ? errs + (errs === 1 ? " error" : " errors") + " in its log" : warn ? "Running, " + warn + " checks not ok" : "Running") + '</span></h1><p class="tf-sub">Orchestra ' + esc(d.info.version) + " on " + esc(d.info.os) + ", Java " + esc(d.info.java) + ", " + d.info.processors + " processors. Up for " + UI.took(d.info.upFor) + '.</p></div><div class="tf-acts"><button type="button" class="tf-btn" data-do="checks">Run the health checks</button>' + liveHtml() + '</div></div><nav class="tf-tabs tf-countroom">' + tabs.map(function (t) { return '<a href="' + serverHref(t[0]) + '"' + (R.tab === t[0] ? ' aria-current="page"' : "") + ">" + t[1] + " " + t[2] + "</a>"; }).join("") + "</nav>";
      if (head !== this.h && !UI.menuOpen()) { $("#head").innerHTML = head; this.h = head; }
      var body;
      if (R.tab === "events") body = '<table class="tf-tbl tf-or-events"><thead><tr><th>When</th><th>Kind</th><th>From</th><th>What happened</th><th></th></tr></thead><tbody>' + d.events.map(function (e) {
        var open = openEvent === e.id, sc = e.scenario ? W.scn(e.scenario) : null;
        return '<tr class="tf-row' + (open ? " tf-or-open" : "") + '" data-do="event" data-id="' + e.id + '"><td class="tf-num">' + UI.when(e.date, true) + '</td><td><span class="tf-chip ' + ["", "tf-warn", "tf-err"][e.type] + '">' + ["Info", "Warning", "Error"][e.type] + "</span></td><td>" + esc(OC.SOURCES[e.source]) + "</td><td>" + esc(e.text) + (sc ? ' <a class="tf-or-lnk tf-dim" href="' + scopeHref("s:" + sc.id, e.element && /^[A-Z_0-9]+$/.test(e.element) ? "channels" : "processes") + '">' + esc(sc.name) + "</a>" : "") + '</td><td class="tf-or-end">' + (e.ctx ? '<span class="tf-dim tf-small">' + (open ? "Hide" : "Stack trace") + "</span>" : "") + "</td></tr>" +
          (open && e.ctx ? '<tr class="tf-or-ctx"><td colspan="5"><dl class="tf-facts tf-or-facts"><dt>Exception</dt><dd class="tf-mono">' + esc(e.ctx.type) + "</dd><dt>Message</dt><dd>" + esc(e.ctx.message) + "</dd><dt>At</dt><dd>" + esc(e.ctx.at) + '</dd></dl><pre class="tf-code tf-or-stack">' + e.ctx.stack.split("\n").map(function (l, i) { return '<div class="tf-l"><span>' + (i + 1) + "</span><span>" + esc(l) + "</span></div>"; }).join("") + '</pre><div class="tf-acts"><button type="button" class="tf-btn tf-sm tf-ghost" data-do="ticket">Create ticket…</button><button type="button" class="tf-btn tf-sm tf-ghost tf-danger" data-do="dropevent" data-id="' + e.id + '">Delete this event…</button></div></td></tr>' : "");
      }).join("") + "</tbody></table>";
      else if (R.tab === "health") body = '<table class="tf-tbl"><thead><tr><th class="tf-or-st"></th><th>Check</th><th>Result</th><th>Now</th><th>Warns at</th><th>Fails at</th><th>Last run</th></tr></thead><tbody>' + d.checks.map(function (c) { var bad = c.result !== "ok", cmp = c.op === "less" ? "under " : c.op === "greater" ? "over " : ""; return '<tr><td class="tf-or-st">' + (c.result === "ok" ? G.ok : c.result === "warning" ? G.warn : G.err) + "</td><td><b>" + esc(c.name) + "</b>" + (bad && c.solution ? '<div class="tf-dim tf-small tf-or-sol">' + esc(c.solution) + "</div>" : "") + '</td><td><span class="tf-chip ' + (c.result === "ok" ? "tf-ok" : c.result === "warning" ? "tf-warn" : "tf-err") + '">' + (c.result === "ok" ? "Ok" : c.result === "warning" ? "Warning" : "Failed") + '</span></td><td class="tf-num">' + esc(c.value) + " " + esc(c.unit) + '</td><td class="tf-dim">' + (c.warn ? cmp + esc(c.warn) : "") + '</td><td class="tf-dim">' + (c.err ? cmp + esc(c.err) : "") + '</td><td class="tf-dim">' + UI.ago(c.last) + ", " + c.took + " ms</td></tr>"; }).join("") + "</tbody></table>";
      else {
        var needs = [], stopped = d.channels.filter(function (c) { return c.state !== 1 && W.scn(c.sc).active; }), waits = sum(null, "warning");
        if (waits) needs.push([G.warn, "<b>" + waits + (waits === 1 ? " process waits" : " processes wait") + "</b> for recovery", scopeHref("all"), "Open them"]);
        stopped.forEach(function (c) { needs.push([G.err, "Channel <b class=\"tf-mono\">" + esc(c.ref) + "</b> of " + esc(c.scName) + " has been stopped since " + UI.when(c.since), scopeHref("s:" + c.sc, "channels"), "Channels"]); });
        if (errs) needs.push([G.err, "<b>" + errs + (errs === 1 ? " error" : " errors") + "</b> in the system event log", serverHref("events"), "System events"]);
        d.checks.filter(function (c) { return c.result !== "ok" && c.id !== "HC_WARN_PROCS"; }).forEach(function (c) { needs.push([c.result === "warning" ? G.warn : G.err, esc(c.name) + ": <b>" + esc(c.value) + " " + esc(c.unit) + "</b>", serverHref("health"), "Health checks"]); });
        var mem = d.info.jvmUsed / d.info.jvmMax;
        body = '<div class="tf-grid"><section class="tf-panel tf-headed"><header><h3>Needs you</h3></header><div class="tf-or-needs">' + (needs.map(function (n) { return '<a class="tf-or-need" href="' + n[2] + '">' + n[0] + "<span>" + n[1] + '</span><span class="tf-or-go">' + n[3] + "</span></a>"; }).join("") || '<p class="tf-dim tf-or-pad">Nothing. Every channel runs, no process waits, the checks are ok.</p>') + "</div></section>" +
          '<section class="tf-panel tf-headed"><header><h3>Server</h3></header><dl class="tf-facts tf-runfacts"><dt>Version</dt><dd>Orchestra ' + esc(d.info.version) + ", released " + esc(d.info.releaseDate) + "</dd><dt>Node</dt><dd class=\"tf-mono\">" + esc(W.node) + ' <span class="tf-dim">standalone</span></dd><dt>Started</dt><dd>' + UI.when(d.info.started) + ", up " + UI.took(d.info.upFor) + '</dd><dt>Memory</dt><dd><svg class="tf-or-meter" viewBox="0 0 100 6" preserveAspectRatio="none" aria-hidden="true"><rect class="tf-or-meter-t" width="100" height="6"/><rect class="tf-or-meter-' + (mem > 0.85 ? "warn" : "ok") + '" width="' + Math.round(mem * 100) + '" height="6"/></svg> ' + (d.info.jvmUsed / 1024).toFixed(1) + " of " + (d.info.jvmMax / 1024).toFixed(0) + ' GB</dd></dl></section></div>' +
          '<section class="tf-panel tf-headed tf-or-how"><header><h3>How knobas reads this server</h3><a class="tf-open" href="#" data-do="nomock">Settings › Sources › ' + esc(W.name) + '</a></header><div class="tf-or-howgrid"><div><b>The sync, every 5 minutes</b><p>Scenarios and their groups, channels, landscape entries, timers, health checks, and each process that stopped, with the step it stopped at. This is what search, links, the Inbox and a restart of knobas draw from. Last ran ' + UI.ago(W.syncedAt) + '.</p></div><div><b>A page that is shown, every 5 seconds</b><p>The counts in the rail, the process list, channel states, a running process’s trace. Read from the server while you look, never stored, never more than 4 requests at once. A process you wrote to is read every 2 s until it settles.</p></div><div><b>Only on a press</b><p>A message’s content, a log file, the thread dump, a health check run. They can be large, so nothing asks for them by itself.</p></div></div></section>';
      }
      if (body !== this.b) { $("#tab").innerHTML = body; this.b = body; }
    },
  };

  /* =====================================================================================================
     Routing, clicks, keys
     ===================================================================================================== */
  function route() {
    var prev = R; R = parse(); W = OC.world(R.src);
    UI.closeMenu();
    if (prev && prev.view === "scope" && R.view === "process" && L) { listCtx = { ids: L.rows.map(function (r) { return r.id; }), from: location.hash && scopeHref(prev.scope, prev.tab), fromName: scopeName(prev.scope) }; }
    if (R.view === "scope") listCtx.keep = null;
    page = R.view === "process" ? procPage : R.view === "server" ? serverPage : scopePage;
    watch.fails = 0; watch.fail = null;
    try { counters = counts[W.id] = W.read.cumulated(); silent[W.id] = false; } catch (e) { /* the rail keeps what it had */ }
    OC.sources.forEach(function (id) { if (!counts[id]) { try { counts[id] = OC.world(id).read.cumulated(); } catch (e2) { counts[id] = {}; } } });
    page.h = null; page.b = null; page.draw();
    if (!prev || prev.src !== R.src || R.view !== "process") drawRail();
    $$("#nav a").forEach(function (a) { if (a.id === "nav-orchestra") a.setAttribute("aria-current", "page"); });
    $("#scroller").scrollTop = 0;
    readNow("first");
    drawMock();
    document.title = (R.view === "process" && procPage.row ? procPage.row.key + " · " : R.view === "scope" ? scopeName(R.scope) + " · " : "") + W.name + " · knobas";
  }
  function tickClocks() {
    // Durations of open processes run between reads, so a running row is never a frozen number.
    if (!page) return;
    var rows = page === scopePage && L ? L.rows : page === procPage && procPage.row ? [procPage.row] : [];
    rows.forEach(function (r) { if (r.state !== 18) return; var el = document.querySelector('[data-took="' + r.id + '"]'); if (el) { var t = UI.took(OC.now() - r.start); if (el.textContent !== t) el.textContent = t; } });
  }

  document.addEventListener("click", function (e) {
    var t = e.target.closest("[data-do]"); if (!t) return;
    var d = t.getAttribute("data-do"), id = t.getAttribute("data-id");
    if (t.tagName === "A" && t.getAttribute("href") === "#") e.preventDefault();
    var label = function (i) { var r = L && L.rows.filter(function (x) { return x.id === i; })[0] || procPage.row; return r ? r.key : i; };
    if (d === "group") { if (!e.target.closest(".tf-fold-nm, .tf-fold-n")) return; e.preventDefault(); go(t.getAttribute("data-href")); }   // the chevron folds, the name is the scope
    else if (d === "bubble") { e.preventDefault(); e.stopPropagation(); var scope = t.getAttribute("data-scope"), bsrc = t.getAttribute("data-src"), st = { running: 18, warning: 10, aborted: 9 }[t.getAttribute("data-b")]; filters[bsrc + "|" + scope] = { states: [st], key: "", range: 24 * 3600e3, size: 50, sort: "start", asc: false }; go(scopeHref(scope, null, null, bsrc)); }
    else if (d === "livemenu") liveMenu(t);
    else if (d === "pill") { var f = F(), s = +t.getAttribute("data-state"), at = f.states.indexOf(s); if (at >= 0) f.states.splice(at, 1); else f.states.push(s); f.size = 50; L.cur = null; readNow("manual"); }
    else if (d === "sort") { var f2 = F(), by = t.getAttribute("data-by"); if (f2.sort === by) f2.asc = !f2.asc; else { f2.sort = by; f2.asc = by === "key" || by === "name"; } $("#tab").innerHTML = procsFrame(); readNow("manual"); }
    else if (d === "more") { F().size += 50; readNow("manual"); }
    else if (d === "clearfilter") { filters[R.src + "|" + R.scope] = null; $("#tab").innerHTML = procsFrame(); readNow("manual"); }
    else if (d === "pick") { if (t.checked) L.sel[id] = 1; else delete L.sel[id]; drawRows(); drawBulk(); }
    else if (d === "bulk-clear") { L.sel = {}; drawRows(); drawBulk(); letIn(); }
    else if (d === "pickall") { if (t.checked) L.rows.forEach(function (r) { L.sel[r.id] = 1; }); else L.sel = {}; drawRows(); drawBulk(); }
    else if (d.slice(0, 5) === "bulk-") {
      var rows = L.rows.filter(function (r) { return L.sel[r.id]; }), pickIds = function (fn) { return rows.filter(fn).map(function (r) { return r.id; }); }, done = function () { L.sel = {}; drawRows(); drawBulk(); };
      if (d === "bulk-recover") { var a = pickIds(function (r) { return r.state === 10; }); Do.recover(a, a.length === 1 ? label(a[0]) : a.length + " processes"); done(); }
      else if (d === "bulk-restart") { var b = pickIds(function (r) { return (r.state === 9 || r.state === 3) && r.manualRestart; }); Do.restart(b, b.length === 1 ? label(b[0]) : b.length + " processes"); done(); }
      else if (d === "bulk-abort") { var c = pickIds(function (r) { return r.state === 18 || r.state === 10 || r.state === 2; }); Do.abort(c, c.length === 1 ? label(c[0]) : c.length + " processes"); }
      else if (d === "bulk-delete") Do.remove(rows.map(function (r) { return r.id; }), rows.length === 1 ? rows[0].key : rows.length + " processes");
    }
    else if (d === "recover") { e.preventDefault(); Do.recover([id], label(id)); }
    else if (d === "abort") Do.abort([id], label(id));
    else if (d === "restart") Do.restart([id], label(id));
    else if (d === "recovervars") recoverVars(id);
    else if (d === "skip") { var r0 = procPage.row, nxt = W.mdl(r0.sc, r0.model).steps[r0.fail.step + 1]; ask({ title: "Skip " + r0.fail.stepName + "?", text: "The process goes on at " + (nxt ? "<b>" + esc(nxt.name) + "</b>" : "its end") + " as if <b>" + esc(r0.fail.stepName) + "</b> had worked. What that step would have done does not happen.", note: "Use it when the step's work was done another way, for example by hand in the other system.", ok: "Skip the step", danger: true, run: function () { write({ label: "Skip " + r0.fail.stepName + " of " + r0.key, verb: "Skip", ids: [id], done: "Skipped " + r0.fail.stepName + ". " + r0.key + " goes on.", run: function () { W.write.skip(id); } }); } }); }
    else if (d === "recoverall") { var cause = causeIds[t.getAttribute("data-cause")]; if (cause) { var still = cause.ids.filter(function (i) { var p = W.byId[i]; return p && p.state === 10; }); if (still.length) Do.recoverAll(still, cause.scName, cause.steps); } }
    else if (d === "chan") Do.channel(t.getAttribute("data-sc"), t.getAttribute("data-ref"), t.getAttribute("data-what"));
    else if (d === "timer") { var paused = t.getAttribute("data-paused") === "1", tsc = t.getAttribute("data-sc"); write({ label: (paused ? "Pause " : "Continue ") + id, verb: paused ? "Pause" : "Continue", done: (paused ? "Paused " : "Continued ") + id + ".", run: function () { W.write.timer(tsc, id, paused); } }); }
    else if (d === "deactivate") Do.scenario(id, false);
    else if (d === "activate") Do.scenario(id, true);
    else if (d === "scmore") UI.menu(t, '<button type="button" data-pick="x">Suspend its triggers…</button><button type="button" data-pick="x">Download the scenario file</button><button type="button" data-pick="x">Deploy a new version…</button><button type="button" data-pick="x">Deployment history</button><button type="button" data-pick="x">Lookup tables</button><button type="button" data-pick="x">Users and roles</button>', { align: "end", onpick: function () { UI.toast("Offered by the API, not drawn in this mockup. README.md says where it would go."); } });
    else if (d === "pmore") { var pr = procPage.row; UI.menu(t, '<button type="button" data-pick="id">Copy the process id</button><button type="button" data-pick="link">Copy a link to this page</button><button type="button" data-pick="ticket">Create ticket…</button><button type="button" data-pick="site">Open in Orchestra’s monitor</button><hr><button type="button" data-pick="delete" class="tf-or-dangeritem">Delete…</button>', { align: "end", onpick: function (v) { if (v === "delete") Do.remove([pr.id], pr.key, function () { go(scopeHref("s:" + pr.sc)); }); else if (v === "id") UI.toast("Copied " + pr.id + "."); else if (v === "link") UI.toast("Copied the link."); else UI.toast("Not part of this mockup."); } }); }
    else if (d === "tracemode") { traceMode = t.getAttribute("data-mode"); procPage.sig = null; procPage.land(procPage.d); }
    else if (d === "varmode") { varMode = t.getAttribute("data-mode"); procPage.sig = null; procPage.land(procPage.d); }
    else if (d === "varcell") varPopover(t);
    else if (d === "varview") { varView = t.getAttribute("data-view"); procPage.sig = null; procPage.land(procPage.d); }
    else if (d === "varat") { procPage.at = +t.getAttribute("data-step"); procPage.sig = null; procPage.land(procPage.d); }
    else if (d === "varonly") { varFilter = varFilter === t.getAttribute("data-key") ? "" : t.getAttribute("data-key"); procPage.sig = null; procPage.land(procPage.d); }
    else if (d === "event") { if (e.target.closest("a, button")) return; openEvent = openEvent === +id ? null : +id; serverPage.land(serverPage.d); }
    else if (d === "dropevent") ask({ title: "Delete this event?", text: "It leaves Orchestra's event log. The server's state light goes by what is left in the log.", ok: "Delete", danger: true, run: function () { write({ label: "Delete event " + id, verb: "Delete", done: "Deleted the event.", run: function () { W.write.dropEvents([+id]); openEvent = null; } }); } });
    else if (d === "checks") write({ label: "Run the health checks", verb: "Run", done: "The health checks ran.", run: function () { W.write.checks(); } });
    else if (d === "lstest") { var changed = Object.keys(edits).length; $("#lssay").className = "tf-small tf-dim"; $("#lssay").textContent = "Testing…"; setTimeout(function () { var port = edits.port, bad = port !== undefined && !/^\d+$/.test(port); landSay(bad ? { ok: false, text: "The test failed: Port must be a number. Nothing was saved." } : W.down ? { ok: false, text: W.name + " did not answer, so nothing was tested." } : { ok: true, text: "The test passed in 212 ms" + (changed ? " with your " + changed + (changed === 1 ? " change" : " changes") + ". Nothing is saved yet." : " with the values in use.") }); }, 500); }
    else if (d === "lsdiscard") { edits = {}; landTab.land(landTab.read(), "manual"); }
    else if (d === "lsrevert") { var tag = t.getAttribute("data-tag"); ask({ title: "Go back to " + tag + "?", text: "Every value of this entry is set to what it was in <b>" + esc(tag) + "</b>. Orchestra keeps the version in use now in the history.", ok: "Go back to " + tag, run: function () { write({ label: "Revert to " + tag, verb: "Revert", done: "The entry is back at " + tag + ".", run: function () {} }); } }); }
    else if (d === "ticket") UI.toast("Create ticket… is knobas's own dialog, with the failure as its draft. Not part of this mockup.");
    else if (d === "queue") queueDialog();
    else if (d === "nomock") UI.toast("Not part of this mockup.");
    else if (d === "mock-down") toggleDown();
    else if (d === "mock-theme") { var root = document.documentElement, dark = root.getAttribute("data-theme") === "dark" || !root.getAttribute("data-theme") && matchMedia("(prefers-color-scheme: dark)").matches; root.setAttribute("data-theme", dark ? "light" : "dark"); }
    else if (d === "mock-go") go(t.getAttribute("data-href"));
  });
  // A source is opened or shut in the rail. Open, its counters are read with the page's; shut, they rest.
  document.addEventListener("toggle", function (e) {
    var d = e.target; if (!d.classList || !d.classList.contains("tf-or-src")) return;
    openSrc[d.getAttribute("data-src")] = d.open;
    if (d.open) { readOthers(); drawRailCounts(); }
  }, true);
  // The pointer leaves the list: the rows that waited for that join it.
  document.addEventListener("mouseleave", function (e) { if (e.target.classList && e.target.classList.contains("tf-or-procs") && page === scopePage) letIn(); }, true);
  // A process's row opens it wherever it is pressed, except on a control of its own.
  document.addEventListener("click", function (e) {
    var tr = e.target.closest(".tf-or-procs tbody tr[data-id]");
    if (!tr || e.target.closest("a, button, input, .tf-or-ck") || String(window.getSelection())) return;
    go(procHref(tr.getAttribute("data-id")));
  });
  function toggleDown() { W.down = !W.down; if (!W.down) { watch.fails = 0; watch.fail = null; pump(); readNow("tick"); UI.toast(W.name + " answers again."); } else readNow("tick"); drawMock(); }

  document.addEventListener("submit", function (e) {
    var f = e.target.closest("#lsform"); if (!f) return;
    e.preventDefault();
    var ref = f.getAttribute("data-ref"), sc = W.scn(R.scope.slice(2)), entry = sc.landscape.filter(function (x) { return x.ref === ref; })[0], ch = Object.assign({}, edits);
    var lines = entry.values.filter(function (v) { return v.id in ch; }).map(function (v) { return "<li>" + esc(v.label) + ': <span class="tf-or-was">' + (v.encrypted ? "the stored one" : esc(v.value)) + "</span> → <b>" + (v.encrypted ? "a new one" : esc(ch[v.id])) + "</b></li>"; }).join("");
    UI.dialog({ title: "Save " + entry.name + "?", body: '<ul class="tf-or-changes">' + lines + '</ul><p class="tf-dim tf-small">It takes effect for the next process that reaches a step using this entry. The version in use now stays in the history, so you can go back.</p>', foot: '<button type="button" class="tf-btn" data-close>Cancel</button><button type="button" class="tf-btn tf-primary" data-ok>Save</button>',
      onopen: function (el, api) { $("[data-ok]", el).onclick = function () { api.close(); write({ label: "Save " + entry.name, verb: "Save", done: "Saved " + entry.name + ".", run: function () { W.write.landscape(sc.id, ref, ch); edits = {}; landTab.land(landTab.read(), "manual"); } }); }; } });
  });

  var keyTimer = null;
  document.addEventListener("input", function (e) {
    var t = e.target;
    if (t.id === "key") {
      clearTimeout(keyTimer);
      keyTimer = setTimeout(function () {
        F().key = t.value.trim(); F().size = 50; readNow("manual");
        var hits = t.value.trim().length >= 3 ? W.read.keyValues(t.value.trim(), scopeScenarios(R.scope)) : [];
        UI.closeMenu();
        if (hits.length && document.activeElement === t) UI.menu(t.parentNode, '<div class="tf-rsw-mh">Open a process</div>' + hits.map(function (h) { return '<button type="button" data-pick="' + h.id + '"><span class="tf-or-st">' + G[STATE[h.state][2]] + '</span><span class="tf-mono">' + esc(h.key) + '</span><span class="tf-rsw-kb">' + esc(h.scName) + "</span></button>"; }).join(""), { cls: "tf-rsw-m tf-or-keymenu", onpick: function (id) { go(procHref(id)); } });
      }, 240);
    } else if (t.id === "varfilter") { varFilter = t.value; var caret = t.selectionStart; procPage.sig = null; procPage.land(procPage.d); var vf = $("#varfilter"); if (vf) { vf.focus(); vf.setSelectionRange(caret, caret); } }
    else if (t.id === "railfilter") { railFilter = t.value.trim().toLowerCase(); drawRail(); }
    else if (t.getAttribute("data-ls")) lsEdit(t);
  });
  document.addEventListener("change", function (e) {
    var t = e.target;
    if (t.id === "range") { F().range = +t.value; F().size = 50; t.classList.toggle("tf-set", +t.value !== 24 * 3600e3); readNow("manual"); }
    else if (t.getAttribute("data-ls")) lsEdit(t);
  });
  function lsEdit(t) {
    var id = t.getAttribute("data-ls"), sc = W.scn(R.scope.slice(2)), entry = sc.landscape.filter(function (x) { return x.ref === $("#lsform").getAttribute("data-ref"); })[0], v = entry.values.filter(function (x) { return x.id === id; })[0];
    if (v.encrypted ? t.value === "" : t.value === v.value) delete edits[id]; else edits[id] = t.value;
    var holder = t.closest(".tf-or-fld"), mark = $(".tf-chg", holder);
    if (id in edits && !mark) t.insertAdjacentHTML("afterend", '<span class="tf-chg">changed</span>'); else if (!(id in edits) && mark) mark.remove();
    landSay();
  }

  document.addEventListener("keydown", function (e) {
    var t = e.target, typing = /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName);
    if (e.key === "Escape") {
      if (UI.menuOpen()) { UI.closeMenu(); return; }
      var dlg = UI.topDialog(); if (dlg) { dlg.close(); return; }
      if (typing) { t.blur(); return; }
      if (L && page === scopePage && Object.keys(L.sel).length) { L.sel = {}; drawRows(); drawBulk(); letIn(); return; }
      if (L && page === scopePage && L.cur) { L.cur = null; drawRows(); letIn(); return; }
      var back = $(".tf-crumbs .tf-esc"); if (back) go(back.getAttribute("href"));
      return;
    }
    if (t.id === "key" && e.key === "Enter") {
      // One match opens. Several leave the reader on the first row, where the arrows and Enter go on.
      clearTimeout(keyTimer); UI.closeMenu(); F().key = t.value.trim(); readNow("manual"); t.blur();
      if (L.rows.length === 1) go(procHref(L.rows[0].id)); else if (L.rows.length) { L.cur = L.rows[0].id; drawRows(); }
      return;
    }
    if (typing || e.metaKey || e.ctrlKey || e.altKey || UI.topDialog() || UI.menuOpen()) return;
    var k = e.key.toLowerCase();
    if (k === "/") { var key = $("#key"); if (key) { e.preventDefault(); key.focus(); key.select(); } else { e.preventDefault(); go(scopeHref("all")); setTimeout(function () { var kk = $("#key"); if (kk) kk.focus(); }, 0); } }
    else if (k === "f") { e.preventDefault(); $("#railfilter").focus(); }
    else if (k === "r") { readNow("manual"); }
    else if (k === "l") { watch.paused = !watch.paused; watch.next = OC.now() + (watch.paused ? 0 : 400); drawLive(); UI.toast(watch.paused ? "Paused. Nothing is read until you press L or R." : "Live again."); }
    else if (page === scopePage && R.tab === "processes" && L) {
      var at = L.rows.map(function (r) { return r.id; }).indexOf(L.cur);
      if (k === "arrowdown" || k === "j" || k === "arrowup" || k === "k") { e.preventDefault(); var to = k === "arrowdown" || k === "j" ? Math.min(L.rows.length - 1, at + 1) : Math.max(0, at < 0 ? 0 : at - 1); if (L.rows[to]) { L.cur = L.rows[to].id; drawRows(); var el = $('tr[data-id="' + L.cur + '"]'); if (el) el.scrollIntoView({ block: "nearest" }); } }
      else if (k === "enter" && at >= 0 && !/^(A|BUTTON|SUMMARY)$/.test(t.tagName)) go(procHref(L.cur));
      else if (k === "x" && at >= 0) { if (L.sel[L.cur]) delete L.sel[L.cur]; else L.sel[L.cur] = 1; drawRows(); drawBulk(); }
    } else if (page === procPage && procPage.row) {
      var i = listCtx.ids.indexOf(procPage.row.id), tab = R.tab;
      if ((k === "j" || k === "k") && i >= 0) { var n = listCtx.ids[i + (k === "j" ? 1 : -1)]; if (n) go(procHref(n, tab)); }
      else if ((k === "[" || k === "]") && tab === "messages" && procPage.d) { var ms = procPage.d.messages, mi = ms.indexOf(findMsg(ms, R.sub)), nm = ms[mi + (k === "]" ? 1 : -1)]; if (nm) go(procHref(procPage.row.id, "messages", msgSub(nm))); }
    }
  });

  /* ---------- the mockup's own bar: not part of the app ---------- */
  function drawMock() {
    var el = $("#mk"); if (!el || /[?&]bar=0/.test(location.search)) { if (el) el.hidden = true; return; }
    var prod = OC.world("prod"), hero = prod.hero, parse = prod.parse;
    var links = [["#/prod/all", "Every process"], ["#/prod/s/ORDERS", "Orders that wait"], [hero ? "#/prod/p/" + hero.id : "#", "A stopped order"], [hero ? "#/prod/p/" + hero.id + "/variables" : "#", "Its variables"], [prod.long ? "#/prod/p/" + prod.long.id + "/variables" : "#", "A long process"], [hero ? "#/prod/p/" + hero.id + "/messages/orderXml" : "#", "Its XML"], [hero ? "#/prod/p/" + hero.id + "/messages/sapResponse" : "#", "A gzipped answer"], [parse ? "#/prod/p/" + parse.id + "/messages/desadvIn" : "#", "An EDIFACT message"], ["#/prod/s/ORDERS/channels", "Channels"], ["#/prod/s/ORDERS/landscape", "Landscape"], ["#/prod/server", "Server"]];
    el.innerHTML = "<b>Mockup</b>" + links.map(function (l) { return '<a href="' + l[0] + '">' + l[1] + "</a>"; }).join("") + '<span class="mk-sep"></span><button type="button" data-do="mock-down" aria-pressed="' + (W && W.down ? "true" : "false") + '">' + (W && W.down ? (W.name + " is silent") : "Make " + (W ? W.name : "prod-01") + " go silent") + '</button><button type="button" data-do="mock-theme">Light / dark</button>';
  }

  window.addEventListener("hashchange", route);
  OC.ready.then(function () {
    var m = /[?&]theme=(light|dark)/.exec(location.search); if (m) document.documentElement.setAttribute("data-theme", m[1]);
    if (!location.hash) history.replaceState(null, "", "#/prod/all");
    route(); drawMock();
  });
})();
