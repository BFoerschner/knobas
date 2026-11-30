/*
  ui.js: the parts of knobas's shell the mockup needs by hand, each drawn with the app's own classes: a menu
  (`TfMenu`, layers.css), a dialog (`TfDialog`, dialogs.css), a toast (toasts.css), and how knobas says a time,
  a duration and a size. Nothing here knows what Orchestra is.
*/
(function () {
  "use strict";

  function esc(s) { return String(s === null || s === undefined ? "" : s).replace(/[&<>"]/g, function (c) { return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]; }); }
  function pad(n) { return (n < 10 ? "0" : "") + n; }
  function num(n) { return String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ","); }

  var DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
  function clock(t) { var d = new Date(t); return pad(d.getHours()) + ":" + pad(d.getMinutes()) + ":" + pad(d.getSeconds()); }
  function hm(t) { var d = new Date(t); return pad(d.getHours()) + ":" + pad(d.getMinutes()); }
  function dayStart(t) { var d = new Date(t); d.setHours(0, 0, 0, 0); return d.getTime(); }
  // A time as knobas says it: the clock today, *yesterday 18:40*, a weekday inside a week, then the date.
  function when(t, seconds) {
    var now = OC.now(), days = Math.round((dayStart(now) - dayStart(t)) / 864e5);
    if (days <= 0) return seconds ? clock(t) : hm(t);
    if (days === 1) return "yesterday " + hm(t);
    if (days < 7) return DAYS[new Date(t).getDay()] + " " + hm(t);
    var d = new Date(t); return d.getDate() + " " + ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][d.getMonth()];
  }
  function took(ms) {
    if (ms < 1000) return Math.max(0, Math.round(ms)) + " ms";
    var s = ms / 1000;
    if (s < 10) return s.toFixed(1) + " s";
    if (s < 60) return Math.round(s) + " s";
    var m = Math.floor(s / 60);
    if (m < 60) return m + " min " + pad(Math.floor(s % 60)) + " s";
    var h = Math.floor(m / 60);
    if (h < 48) return h + " h " + (m % 60) + " min";
    return Math.floor(h / 24) + " d " + (h % 24) + " h";
  }
  function ago(t) { var ms = OC.now() - t; if (ms < 1500) return "just now"; if (ms < 60e3) return Math.round(ms / 1000) + " s ago"; if (ms < 3600e3) return Math.round(ms / 60e3) + " min ago"; return Math.round(ms / 3600e3) + " h ago"; }
  function size(n) { if (n < 1024) return n + " B"; if (n < 1024 * 1024) return (n / 1024).toFixed(n < 10240 ? 1 : 0) + " KB"; return (n / 1048576).toFixed(1) + " MB"; }

  var floats = function () { return document.getElementById("floats"); };

  /* ---------- menu ---------- */
  var open = null;
  function closeMenu() {
    if (!open) return;
    open.el.remove(); open.opener.setAttribute("aria-expanded", "false");
    document.removeEventListener("mousedown", open.away, true);
    var o = open; open = null;
    if (o.onclose) o.onclose();
  }
  // `html` is the menu's rows; a row with `data-pick` answers through `onpick(value, row)`.
  function menu(opener, html, opts) {
    opts = opts || {};
    if (open && open.opener === opener) { closeMenu(); return null; }
    closeMenu();
    var el = document.createElement("div");
    el.className = "tf-menu " + (opts.cls || ""); el.setAttribute("role", "menu"); el.tabIndex = -1; el.innerHTML = html;
    floats().appendChild(el);
    var r = opener.getBoundingClientRect(), w = el.offsetWidth, h = el.offsetHeight;
    var left = opts.align === "end" ? r.right - w : r.left;
    left = Math.max(8, Math.min(left, window.innerWidth - w - 8));
    var top = r.bottom + 4;
    if (top + h > window.innerHeight - 8) top = Math.max(8, r.top - h - 4);
    el.style.left = left + "px"; el.style.top = top + "px"; el.style.maxHeight = (window.innerHeight - 16) + "px";
    opener.setAttribute("aria-expanded", "true");
    open = { el: el, opener: opener, onclose: opts.onclose, away: function (e) { if (!el.contains(e.target) && !opener.contains(e.target)) closeMenu(); } };
    document.addEventListener("mousedown", open.away, true);
    el.addEventListener("click", function (e) {
      var row = e.target.closest("[data-pick]");
      if (!row || row.getAttribute("aria-disabled") === "true") return;
      var keep = opts.onpick && opts.onpick(row.getAttribute("data-pick"), row) === false;
      if (!keep) closeMenu();
    });
    if (opts.onopen) opts.onopen(el);
    return el;
  }

  /* ---------- dialog ---------- */
  var stack = [];
  function dialog(o) {
    var modal = document.createElement("div");
    modal.className = "tf-modal";
    modal.innerHTML = '<div class="tf-dialog ' + (o.cls || "") + '" role="dialog" aria-modal="true" aria-label="' + esc(o.title) + '">' +
      '<header><div class="tf-dhead"><div class="tf-dtitle"><h2>' + (o.titleHtml || esc(o.title)) + "</h2>" + (o.sub ? '<p class="tf-dsub">' + o.sub + "</p>" : "") + "</div>" +
      '<div class="tf-dctl">' + (o.actions ? '<div class="tf-acts">' + o.actions + '</div><span class="tf-dsep"></span>' : "") +
      '<button type="button" class="tf-iconbtn tf-dclose" data-close aria-label="Close" title="Close (Esc)"><svg viewBox="0 0 16 16"><path d="M4 4l8 8M12 4l-8 8"/></svg></button></div></div></header>' +
      '<div class="tf-body">' + (o.body || "") + "</div>" + (o.foot ? "<footer>" + o.foot + "</footer>" : "") + "</div>";
    floats().appendChild(modal);
    var api = { el: modal, close: function () { modal.remove(); stack.splice(stack.indexOf(api), 1); document.getElementById("toasts").classList.toggle("tf-over-modal", stack.length > 0); if (o.onclose) o.onclose(); } };
    stack.push(api);
    document.getElementById("toasts").classList.add("tf-over-modal");
    modal.addEventListener("mousedown", function (e) { if (e.target === modal) api.close(); });
    modal.addEventListener("click", function (e) { if (e.target.closest("[data-close]")) api.close(); });
    if (o.onopen) o.onopen(modal, api);
    var first = modal.querySelector("[autofocus]") || modal.querySelector(".tf-body input, .tf-body textarea, .tf-body select") || modal.querySelector("footer .tf-primary") || modal.querySelector("[data-close]");
    if (first) first.focus();
    return api;
  }
  function topDialog() { return stack[stack.length - 1] || null; }

  /* ---------- toast ---------- */
  function toast(text, o) {
    o = o || {};
    var el = document.createElement("div");
    el.className = "tf-toast" + (o.err ? " tf-err" : ""); el.setAttribute("role", "status");
    el.innerHTML = '<span class="tf-toast-line"><span class="tf-toast-head">' + esc(text) + "</span></span>" + (o.action ? '<button type="button">' + esc(o.action) + "</button>" : "") + '<button type="button" class="tf-x" aria-label="Dismiss">✕</button>';
    document.getElementById("toasts").appendChild(el);
    var gone = function () { el.remove(); };
    el.querySelector(".tf-x").onclick = gone;
    if (o.action) el.querySelector("button").onclick = function () { gone(); o.onaction(); };
    setTimeout(gone, o.ms || 5200);
  }

  window.UI = { esc: esc, num: num, pad: pad, clock: clock, hm: hm, when: when, took: took, ago: ago, size: size, menu: menu, closeMenu: closeMenu, menuOpen: function () { return !!open; }, dialog: dialog, topDialog: topDialog, toast: toast };
})();
