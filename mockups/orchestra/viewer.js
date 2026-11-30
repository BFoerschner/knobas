/*
  viewer.js: the Code page's file viewer, opened on a message.

  This is a hand port of what the app already has, drawn with its own classes: the file view's header
  (`.tf-fileview`), *Render as* (`TfRendererSwitch`), the pipeline bar (`TfFilePipeline`, `.tf-pipe`), the XML view's
  lines with folds, the way down, *Levels* and the query (`TfDocView`, xml.css), the value viewer (`TfValueViewer`)
  and a command's run in a dialog (`TfRunDialog`, ADR-0060). The steps run for real on the message's bytes, in the
  browser here; in knobas they run in the backend under its caps (ADR-0033, ADR-0059).

  What is new for a message is small and is all in README.md: the chain starts at a message's bytes instead of a
  file's, a default is kept for a variable of a scenario instead of a file pattern, and a command gets the message on
  stdin.
*/
(function () {
  "use strict";
  var esc = UI.esc;

  /* ---------- values and steps ---------- */
  function utf8(t) { return new TextEncoder().encode(t); }
  function bytesOf(v) { return v.bytes || utf8(v.text); }
  function textOf(v) { return v.text !== undefined ? v.text : new TextDecoder("utf-8").decode(v.bytes); }
  function hex(b) { return (b < 16 ? "0" : "") + b.toString(16); }
  function binary(str) { var b = new Uint8Array(str.length); for (var i = 0; i < str.length; i++) b[i] = str.charCodeAt(i); return b; }
  function unbase64(t) {
    t = t.replace(/\s+/g, "");
    var bad = t.search(/[^A-Za-z0-9+/=_-]/);
    if (bad >= 0) throw new Error("not base64: " + JSON.stringify(t[bad]) + " at character " + (bad + 1));
    try { return binary(atob(t.replace(/-/g, "+").replace(/_/g, "/"))); } catch (e) { throw new Error("not base64: its length is not a multiple of four"); }
  }
  function stream(bytes, kind) { return new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream(kind))).arrayBuffer().then(function (b) { return { bytes: new Uint8Array(b) }; }); }

  // The person's own command steps (Settings › Renderers), as the mockup's reader has them.
  var COMMANDS = [{ id: "segments", name: "One segment a line", command: "sed \"s/'/'\\n/g\"", run: function (v) { return { text: textOf(v).replace(/'(?!\n)/g, "'\n").replace(/\n$/, "") }; } }];
  var CHARSETS = [["windows1252", "Windows-1252", "windows-1252"], ["iso_8859_15", "ISO-8859-15", "iso-8859-15"], ["utf16le", "UTF-16 LE", "utf-16le"], ["utf16be", "UTF-16 BE", "utf-16be"]];

  var STEP = {
    base64_decode: { name: "base64 decode", io: "text → bytes", run: function (s, v) { return { bytes: unbase64(textOf(v)) }; } },
    gunzip: { name: "gunzip", menu: "gzip · zstd · bzip2 · xz decompress", io: "bytes → bytes", run: function (s, v) { var b = bytesOf(v); if (b[0] !== 0x1f || b[1] !== 0x8b) throw new Error("not a gzip stream: it starts " + hex(b[0] || 0) + " " + hex(b[1] || 0) + ", and gzip starts 1f 8b"); return stream(b, "gzip"); } },
    jq: { name: "jq", io: "JSON → JSON", make: function () { return { step: "jq", filter: "." }; }, run: function (s, v) { return { text: jq(s.filter, textOf(v)) }; } },
    pretty: { name: "pretty-print", menu: "Pretty-print JSON · YAML · TOML", io: "text → text", run: function (s, v) { try { return { text: JSON.stringify(JSON.parse(textOf(v)), null, 2) }; } catch (e) { throw new Error("not JSON: " + e.message); } } },
    hex_decode: { name: "hex decode", io: "text → bytes", run: function (s, v) { var t = textOf(v).replace(/\s+/g, ""); if (/[^0-9a-f]/i.test(t) || t.length % 2) throw new Error("not hex: it holds something other than pairs of 0-9 and a-f"); var b = new Uint8Array(t.length / 2); for (var i = 0; i < b.length; i++) b[i] = parseInt(t.substr(i * 2, 2), 16); return { bytes: b }; } },
    inflate: { name: "inflate", menu: "inflate (zlib, deflate)", io: "bytes → bytes", run: function (s, v) { return stream(bytesOf(v), "deflate").catch(function () { throw new Error("not a zlib stream"); }); } },
    url_decode: { name: "URL decode", io: "text → text", run: function (s, v) { try { return { text: decodeURIComponent(textOf(v).replace(/\+/g, " ")) }; } catch (e) { throw new Error("a % is not followed by two hex digits"); } } },
    unescape: { name: "unescape", menu: "Unescape XML or HTML", io: "text → text", run: function (s, v) { var d = document.createElement("textarea"); d.innerHTML = textOf(v); return { text: d.value }; } },
    json_string: { name: "JSON string", io: "text → text", run: function (s, v) { try { var x = JSON.parse(textOf(v)); if (typeof x !== "string") throw 0; return { text: x }; } catch (e) { throw new Error("not a JSON string: it does not start and end with a quote"); } } },
    jwt: { name: "read as a JWT", menu: "Read as a JWT", io: "text → JSON", run: function (s, v) { var p = textOf(v).trim().split("."); if (p.length !== 3) throw new Error("not a JWT: it has " + p.length + " parts, a JWT has three"); return { text: JSON.stringify({ header: JSON.parse(new TextDecoder().decode(unbase64(p[0]))), payload: JSON.parse(new TextDecoder().decode(unbase64(p[1]))) }, null, 2) }; } },
    charset: { name: "read as", menu: "Read as a character set", io: "bytes → text", make: function () { return { step: "charset", charset: "windows1252" }; }, run: function (s, v) { var c = CHARSETS.filter(function (x) { return x[0] === s.charset; })[0]; return { text: new TextDecoder(c[2]).decode(bytesOf(v)) }; } },
    base64_encode: { name: "base64 encode", io: "bytes → text", run: function (s, v) { var b = bytesOf(v), t = ""; for (var i = 0; i < b.length; i++) t += String.fromCharCode(b[i]); return { text: btoa(t) }; } },
    hex_dump: { name: "hex dump", menu: "Hex dump", io: "bytes → text", run: function (s, v) { return { text: hexLines(bytesOf(v)).map(function (l) { return l[0] + "  " + l[1] + "  " + l[2]; }).join("\n") }; } },
    command: { run: function (s, v) { return COMMANDS.filter(function (c) { return c.id === s.id; })[0].run(v); } },
  };
  var MENU = ["base64_decode", "gunzip", "jq", "pretty", "hex_decode", "inflate", "url_decode", "unescape", "json_string", "jwt", "charset", "base64_encode", "hex_dump"];
  function stepName(s) { return s.step === "command" ? COMMANDS.filter(function (c) { return c.id === s.id; })[0].name : STEP[s.step].name; }

  /* A small jq: paths, `[]`, `|`, `keys`, `length`, `select(path == literal)` and `{a, b}`. Enough to try the bar. */
  function jqPath(expr, v) {
    var out = [v], re = /\.([A-Za-z_]\w*)|\."([^"]+)"|\.?\[(\d*)\]|\./y, at = 0, m;
    re.lastIndex = 0;
    while (at < expr.length) {
      re.lastIndex = at; m = re.exec(expr);
      if (!m) throw new Error("jq: error: syntax error, unexpected " + JSON.stringify(expr.slice(at, at + 12)) + " (Unix shell quoting issues?)");
      at = re.lastIndex;
      var key = m[1] !== undefined ? m[1] : m[2], next = [];
      out.forEach(function (x) {
        if (key !== undefined) { if (x === null || x === undefined) next.push(null); else if (typeof x !== "object" || Array.isArray(x)) throw new Error("jq: error: Cannot index " + (Array.isArray(x) ? "array" : typeof x) + ' with "' + key + '"'); else next.push(x[key] === undefined ? null : x[key]); }
        else if (m[3] !== undefined) { if (m[3] === "") { if (x === null || typeof x !== "object") throw new Error("jq: error: Cannot iterate over " + (x === null ? "null" : typeof x)); (Array.isArray(x) ? x : Object.keys(x).map(function (k) { return x[k]; })).forEach(function (y) { next.push(y); }); } else next.push(Array.isArray(x) ? (x[+m[3]] === undefined ? null : x[+m[3]]) : null); }
        else next.push(x);
      });
      out = next;
    }
    return out;
  }
  function jq(filter, input) {
    var data; try { data = JSON.parse(input); } catch (e) { throw new Error("jq: error: the input is not JSON (" + e.message + ")"); }
    var values = [data];
    filter.split("|").map(function (t) { return t.trim(); }).filter(Boolean).forEach(function (term) {
      var next = [], m;
      values.forEach(function (v) {
        if (term === "keys") next.push(Object.keys(v || {}).sort());
        else if (term === "length") next.push(v === null ? 0 : typeof v === "object" ? Object.keys(v).length : String(v).length);
        else if ((m = /^select\((.+?)\s*(==|!=|>=|<=|>|<)\s*(.+)\)$/.exec(term))) {
          var l = jqPath(m[1], v)[0], r; try { r = JSON.parse(m[3]); } catch (e) { throw new Error("jq: error: syntax error in " + JSON.stringify(m[3])); }
          if ({ "==": l === r, "!=": l !== r, ">": l > r, "<": l < r, ">=": l >= r, "<=": l <= r }[m[2]]) next.push(v);
        } else if ((m = /^\{(.+)\}$/.exec(term))) {
          var o = {}; m[1].split(",").forEach(function (f) { var kv = f.split(":"), k = kv[0].trim().replace(/^"|"$/g, ""); o[k] = kv[1] ? jqPath(kv[1].trim(), v)[0] : jqPath("." + k, v)[0]; }); next.push(o);
        } else jqPath(term, v).forEach(function (x) { next.push(x); });
      });
      values = next;
    });
    return values.map(function (v) { return JSON.stringify(v, null, 2); }).join("\n");
  }

  function runChain(bytes, steps) {
    var v = { bytes: bytes }, i = 0;
    function next() {
      if (i >= steps.length) return Promise.resolve({ value: v });
      var s = steps[i];
      return Promise.resolve().then(function () { return STEP[s.step].run(s, v); }).then(function (out) { v = out; i++; return next(); }, function (e) { return { failAt: i, why: e.message, input: v }; });
    }
    return next();
  }

  /* ---------- what came out, and what can draw it ---------- */
  function shape(v) {
    var bytes = v.bytes, text = v.text, lossy = false, gzip = false;
    if (text === undefined) {
      if (bytes.length > 4 && bytes[0] === 0x25 && bytes[1] === 0x50 && bytes[2] === 0x44 && bytes[3] === 0x46) return { kind: "pdf", bytes: bytes, text: null };
      gzip = bytes[0] === 0x1f && bytes[1] === 0x8b;
      try { text = new TextDecoder("utf-8", { fatal: true }).decode(bytes); }
      catch (e) {
        var t = new TextDecoder("utf-8").decode(bytes), bad = (t.match(/\uFFFD/g) || []).length;
        if (!gzip && Array.prototype.indexOf.call(bytes.subarray(0, 8192), 0) < 0 && bad / Math.max(1, t.length) < 0.05) { text = t; lossy = true; } else return { kind: "bytes", bytes: bytes, text: null, gzip: gzip };
      }
    } else bytes = utf8(text);
    var lead = text.replace(/^\uFEFF/, "").trimStart(), kind = "text";
    if (lead[0] === "<") kind = "xml";
    else if (lead[0] === "{" || lead[0] === "[") { try { JSON.parse(lead.split("\n}\n{")[0].length === lead.length ? lead : "[" + lead.replace(/\n\}\n\{/g, "\n},\n{").replace(/\n\]\n\[/g, "\n],\n[") + "]"); kind = "json"; } catch (e) { kind = "text"; } }
    else if (/^(UNA|UNB\+)/.test(lead)) kind = "edifact";
    return { kind: kind, bytes: bytes, text: text, lossy: lossy };
  }
  var LANG = { xml: "XML", json: "JSON", edifact: "EDIFACT", text: "text", bytes: "hex", pdf: "hex" };
  function renderersFor(sh) {
    var list = [];
    if (sh.kind === "xml") list.push({ id: "doc", name: "XML view", sub: "built in · folds, the way down, XPath" });
    if (sh.kind === "json") list.push({ id: "doc", name: "JSON view", sub: "built in · folds, the way down, jq" });
    if (sh.kind === "pdf") list.push({ id: "pdf", name: "PDF", sub: "built in · pdf.js, scripting off" });
    list.push({ id: "source", name: "Source", sub: "built in · " + (sh.text === null ? "a hex dump" : "highlighted") });
    return list;
  }

  /* ---------- highlighting, with the app's role classes ---------- */
  function sp(role, text) { return '<span class="tf-hl-' + role + '">' + esc(text) + "</span>"; }
  function hlXml(line) {
    return line.replace(/<!--.*?-->|<\?.*?\?>|<\/?[\w:.-]+(?:\s+[\w:.-]+\s*=\s*(?:"[^"]*"|'[^']*'))*\s*\/?>|[^<]+|</g, function (tok) {
      if (tok.slice(0, 4) === "<!--") return sp("com", tok);
      if (tok.slice(0, 2) === "<?") return sp("com", tok);
      if (tok[0] !== "<") return esc(tok).replace(/&amp;(#?\w+;)/g, '<span class="tf-hl-esc">&amp;$1</span>');
      var m = /^(<\/?)([\w:.-]+)([\s\S]*?)(\/?>)$/.exec(tok);
      if (!m) return esc(tok);
      var attrs = m[3].replace(/([\w:.-]+)(\s*=\s*)("[^"]*"|'[^']*')/g, function (_, a, e, v) { return sp("attr", a) + sp("punct", e) + sp("str", v); });
      return sp("punct", m[1]) + sp("tag", m[2]) + attrs + sp("punct", m[4]);
    });
  }
  function hlJson(line) {
    return line.replace(/("(?:[^"\\]|\\.)*")(\s*:)?|\b(true|false|null)\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|[{}\[\],]|[^"{}\[\],\d-]+|./g, function (tok, str, colon, con) {
      if (str) return colon ? sp("key", str) + sp("punct", colon) : sp("str", str);
      if (con) return sp("con", tok);
      if (/^-?\d/.test(tok)) return sp("num", tok);
      if (/^[{}\[\],]$/.test(tok)) return sp("punct", tok);
      return esc(tok);
    });
  }
  function hlEdifact(line) {
    return line.replace(/(^|')([A-Z]{3})(?=[+':])|\?.|[+:']|[^+:'?]+/g, function (tok, q, seg) {
      if (seg) return (q ? sp("punct", q) : "") + sp("kw", seg);
      if (tok.length === 2 && tok[0] === "?") return sp("esc", tok);
      if (/^[+:']$/.test(tok)) return sp("punct", tok);
      return esc(tok).replace(/\uFFFD/g, '<span class="tf-or-bad" title="A byte that is not UTF-8">\uFFFD</span>');
    });
  }
  function hl(kind, line) { return kind === "xml" ? hlXml(line) : kind === "json" ? hlJson(line) : kind === "edifact" ? hlEdifact(line) : esc(line).replace(/\uFFFD/g, '<span class="tf-or-bad">\uFFFD</span>'); }
  function hexLines(b) {
    var out = [];
    for (var o = 0; o < b.length && o < 16 * 400; o += 16) {
      var h = "", a = "";
      for (var i = 0; i < 16; i++) { if (o + i < b.length) { var x = b[o + i]; h += hex(x) + " "; a += x >= 32 && x < 127 ? String.fromCharCode(x) : "."; } else h += "   "; if (i === 7) h += " "; }
      out.push([("0000" + o.toString(16)).slice(-4), h.replace(/\s+$/, ""), a]);
    }
    return out;
  }

  // A document written on one line, laid out (the XML view's section 6).
  function layoutXml(text) {
    var toks = text.match(/<[^>]+>|[^<]+/g) || [], out = [], depth = 0, pad = function () { return new Array(depth + 1).join("  "); };
    for (var i = 0; i < toks.length; i++) {
      var t = toks[i];
      if (t[0] !== "<") { if (t.trim()) out.push(pad() + t.trim()); continue; }
      if (t[1] === "/") { depth = Math.max(0, depth - 1); out.push(pad() + t); continue; }
      if (t[1] === "?" || t[1] === "!" || t.slice(-2) === "/>") { out.push(pad() + t); continue; }
      if (toks[i + 1] && toks[i + 1][0] !== "<" && toks[i + 2] && toks[i + 2][1] === "/") { out.push(pad() + t + toks[i + 1] + toks[i + 2]); i += 2; continue; }
      out.push(pad() + t); depth++;
    }
    return out;
  }
  function docLines(sh) {
    var raw = sh.text.replace(/\r\n?/g, "\n").replace(/\n+$/, "").split("\n"), laid = false;
    if (raw.length < 3 && sh.text.length > 240) { laid = true; raw = sh.kind === "xml" ? layoutXml(sh.text) : JSON.stringify(JSON.parse(sh.text), null, 2).split("\n"); }
    var ind = raw.map(function (l) { return (l.match(/^ */)[0].length) >> 1; }), end = [];
    for (var i = 0; i < raw.length; i++) {
      var j = i + 1; while (j < raw.length && ind[j] > ind[i]) j++;
      if (j > i + 1 && j < raw.length && ind[j] === ind[i] && /^\s*(<\/|[}\]])/.test(raw[j])) end[i] = j; else end[i] = j > i + 1 ? j - 1 : -1;
    }
    return { lines: raw, ind: ind, end: end, laid: laid, was: sh.text.replace(/\n+$/, "").split("\n").length, depth: Math.max.apply(null, ind) + 1 };
  }
  function nameOf(kind, line) { var m = kind === "xml" ? /^\s*<([\w:.-]+)/.exec(line) : /^\s*"((?:[^"\\]|\\.)*)"\s*:/.exec(line); return m ? m[1] : null; }

  /* ---------- state, kept between visits to a message ---------- */
  var states = {}, kept = {}, keptValues = {};
  function stateOf(src) {
    if (states[src.id]) return states[src.id];
    var k = src.keepKey && (kept[src.keepKey] || kept["*/" + src.name]);
    return (states[src.id] = { steps: k ? JSON.parse(JSON.stringify(k.steps)) : (src.guess || []).slice(), bar: !!k || !!src.guess, keptAs: k || null, guessed: !!src.guess, renderer: null, snooze: {}, folds: {}, level: null, cur: null, query: "", at: null, saving: null });
  }

  var CARET = '<svg class="tf-caret" width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M4 6l4 4 4-4"/></svg>';
  var GRIP = '<svg width="10" height="12" viewBox="0 0 10 12" fill="currentColor" aria-hidden="true"><circle cx="3" cy="2" r="1"/><circle cx="7" cy="2" r="1"/><circle cx="3" cy="6" r="1"/><circle cx="7" cy="6" r="1"/><circle cx="3" cy="10" r="1"/><circle cx="7" cy="10" r="1"/></svg>';
  var XS = '<svg width="10" height="10" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8"/></svg>';

  /* ---------- the view ---------- */
  function View(host, src, o) {
    this.host = host; this.src = src; this.o = o || {}; this.s = stateOf(src); this.value = this.o.mode === "value";
    var self = this;
    host.addEventListener("click", function (e) { self.click(e); });
    host.addEventListener("input", function (e) { self.input(e); });
    host.addEventListener("change", function (e) { self.change(e); });
    host.addEventListener("keydown", function (e) { self.keys(e); });
    this.run();
  }
  View.prototype.run = function () {
    var self = this, n = (this.n = (this.n || 0) + 1);
    this.running = true;
    return runChain(this.src.bytes, this.s.steps).then(function (res) {
      if (n !== self.n) return;
      self.running = false; self.res = res; self.sh = shape(res.value || res.input);
      self.offered = renderersFor(self.sh);
      self.doc = null;
      self.draw();
    });
  };
  View.prototype.renderer = function () {
    var id = this.s.renderer, list = this.offered;
    return list.filter(function (r) { return r.id === id; })[0] || list[0];
  };
  View.prototype.shownAs = function () { var r = this.renderer(); return r.id === "source" ? "Source · " + LANG[this.sh.kind] : r.name; };

  View.prototype.suggestion = function () {
    var s = this.s, sh = this.sh;
    if (this.res.failAt !== undefined) return null;
    if (sh.gzip && !s.snooze.gzip) return { id: "gzip", b: "These bytes look gzip-compressed.", t: "Nothing has been applied. You see the bytes as a hex dump.", act: "Unwrap with gunzip", step: { step: "gunzip" } };
    if (sh.lossy && !s.snooze.charset) return { id: "charset", b: "This is not UTF-8.", t: /UNB\+UNOC/.test(sh.text) ? "Its UNB segment names UNOC, which is ISO 8859-1. Nothing has been applied, so the letters outside ASCII draw as \uFFFD." : "Nothing has been applied, so the letters outside ASCII draw as \uFFFD.", act: "Read as Windows-1252", step: { step: "charset", charset: "windows1252" } };
    return null;
  };

  View.prototype.pipeHtml = function () {
    var s = this.s, self = this, failAt = this.res.failAt;
    var steps = s.steps.map(function (st, i) {
      var name = stepName(st), arg = "";
      if (st.step === "jq") arg = '<input class="tf-parg tf-pfilter" aria-label="jq filter" spellcheck="false" data-v="filter" data-i="' + i + '" value="' + esc(st.filter) + '">';
      if (st.step === "charset") arg = '<select class="tf-parg" aria-label="Character set" data-v="charset" data-i="' + i + '">' + CHARSETS.map(function (c) { return '<option value="' + c[0] + '"' + (c[0] === st.charset ? " selected" : "") + ">" + c[1] + "</option>"; }).join("") + "</select>";
      return '<span class="tf-pstep' + (failAt === i ? " tf-pbad" : "") + (st.step === "command" ? " tf-puser" : "") + '" role="group" aria-label="Step ' + (i + 1) + ", " + esc(name) + '"><button type="button" class="tf-pgrip" data-v="grip" data-i="' + i + '" aria-label="Move ' + esc(name) + '" title="Press ← or → to move it">' + GRIP + '</button><span class="tf-pname">' + esc(name) + "</span>" + arg +
        '<button type="button" class="tf-px" data-v="unstep" data-i="' + i + '" aria-label="Remove ' + esc(name) + '" title="Remove">' + XS + '</button></span><span class="tf-parrow" aria-hidden="true">→</span>';
    }).join("");
    var last = this.value
      ? '<span class="tf-pstep tf-prenderer"><select aria-label="Drawn by" data-v="rsel">' + this.offered.map(function (r) { return '<option value="' + r.id + '"' + (r.id === self.renderer().id ? " selected" : "") + ">" + esc(r.id === "source" ? "Source · " + LANG[self.sh.kind] : r.name) + "</option>"; }).join("") + "</select></span>"
      : '<span class="tf-pstep tf-prenderer">' + esc(failAt !== undefined ? "nothing to draw" : this.shownAs()) + "</span>";
    var status = this.running ? "Running…" : this.value ? (keptValues[this.src.field] ? "Kept as " + keptValues[this.src.field] : s.guessed ? "knobas's guess" : "Not kept") : s.keptAs ? esc(s.keptAs.name) + ", the default for " + esc(s.keptAs.label) : s.steps.length ? "Not saved" : "";
    var acts = '<span class="tf-dim tf-small" aria-live="polite">' + status + "</span>";
    if (this.value) { if (!keptValues[this.src.field] && s.steps.length) acts += '<button type="button" class="tf-btn tf-sm" data-v="keepvalue">Keep for <span class="tf-pmono">' + esc(this.src.field) + "</span>…</button>"; }
    else {
      if (!s.keptAs && s.steps.length && !s.saving) acts += '<button type="button" class="tf-btn tf-sm" data-v="save">Save as default for <span class="tf-pmono">' + esc(this.src.name) + "</span>…</button>";
      if (s.steps.length) acts += '<button type="button" class="tf-btn tf-sm tf-ghost" data-v="reset">Reset</button>';
      acts += '<button type="button" class="tf-btn tf-sm tf-ghost" data-v="bar">Close</button>';
    }
    var save = "";
    if (s.saving) save = '<form class="tf-psave" data-v="saveform"><label>Name <input aria-label="Pipeline name" data-v="savename" value="' + esc(s.saving.name) + '" placeholder="EDIFACT, Latin-1" spellcheck="false"></label>' +
      '<label>Default for <span class="tf-pmono">' + esc(this.src.name) + '</span> in <select class="tf-select" data-v="savescope"><option value="one">' + esc(this.src.scName) + '</option><option value="all">every scenario</option></select></label>' +
      '<button type="submit" class="tf-btn tf-sm tf-primary">Save</button><button type="button" class="tf-btn tf-sm tf-ghost" data-v="savecancel">Cancel</button>' +
      '<span class="tf-dim tf-small tf-psave-note">A message has no file name to match, so the default goes by the variable that holds it. It applies wherever knobas opens that variable.</span></form>';
    return '<div class="tf-pipe' + (s.steps.length && !this.value ? " tf-or-pipe2" : "") + '"><div class="tf-psteps"><span class="tf-plab">Pipeline</span><span class="tf-psrc">' + (this.value ? "value" : "bytes") + '</span><span class="tf-parrow" aria-hidden="true">→</span>' + steps + last +
      '<span class="tf-pmenu"><button type="button" class="tf-btn tf-sm tf-ghost" aria-haspopup="menu" aria-expanded="false" data-v="addstep">Add step…</button></span></div><div class="tf-acts tf-trail">' + acts + "</div>" + save + "</div>";
  };

  View.prototype.metaText = function () {
    var src = this.src, sh = this.sh, parts = [UI.size(src.bytes.length)];
    if (src.format) parts.push(src.format === "BIN" ? "binary" : src.format);
    if (src.encoding) parts.push(src.encoding);
    if (this.s.steps.length && this.res.value) parts.push("drawn after " + this.s.steps.length + (this.s.steps.length === 1 ? " step" : " steps") + ", " + UI.size(sh.bytes.length));
    if (src.where) parts.push(src.where);
    return parts.join(" · ");
  };

  View.prototype.draw = function () {
    var s = this.s, src = this.src, sh = this.sh, r = this.renderer(), sug = this.suggestion(), html = "";
    var keepScroll = this.scrollTop();
    if (!this.value) {
      var runs = this.commands();
      html += '<header><span class="tf-p"><span class="tf-pdir">' + esc(src.dir || "") + "</span>" + esc(src.name) + '</span><span class="tf-or-fmeta" title="' + esc(this.metaText()) + '">' + esc(this.metaText()) + '</span><div class="tf-acts tf-trail">' +
        '<span class="tf-rsw"><button type="button" class="tf-btn tf-sm tf-rsw-face" aria-haspopup="menu" aria-expanded="false" data-v="rsw" title="Render as ' + esc(r.name) + '"><span class="tf-rsw-lab">Render as</span> <b>' + esc(r.name) + "</b>" + CARET + "</button></span>" +
        '<button type="button" class="tf-btn tf-sm" data-v="bar" aria-pressed="' + (s.bar ? "true" : "false") + '">Pipeline' + (s.steps.length ? ' <span class="tf-count">' + s.steps.length + "</span>" : "") + "</button>" +
        '<button type="button" class="tf-btn tf-sm tf-ghost" aria-haspopup="menu" aria-expanded="false" data-v="runmenu"' + (runs.length ? "" : ' disabled title="None of your commands reads this kind of text from stdin"') + ">Run… " + CARET + "</button>" +
        (this.o.before ? '<button type="button" class="tf-btn tf-sm" data-v="compare" title="What ' + esc(src.step) + " changed in " + esc(src.name) + '">Compare with before</button>' : "") +
        '<button type="button" class="tf-btn tf-sm tf-ghost" data-v="download" title="Save what is drawn to Downloads">Download</button>' +
        '<span class="tf-fmore"><button type="button" class="tf-iconbtn tf-sm" aria-haspopup="menu" aria-expanded="false" data-v="more" aria-label="More" title="More"><svg viewBox="0 0 16 16"><circle cx="3" cy="8" r="1.4"/><circle cx="8" cy="8" r="1.4"/><circle cx="13" cy="8" r="1.4"/></svg></button></span></div></header>';
    }
    if (s.bar || this.value) html += this.pipeHtml();
    if (this.value) html += '<div class="tf-xv-flow"><span>' + UI.num(src.bytes.length) + " characters in" + (this.res.value ? ", " + UI.size(sh.bytes.length) + " out" : "") + "</span><span>" + esc(src.from) + "</span></div>";
    if (sug) html += '<div class="tf-suggest"><b>' + esc(sug.b) + "</b><span>" + esc(sug.t) + '</span><div class="tf-acts tf-trail"><button type="button" class="tf-btn tf-sm tf-primary" data-v="take">' + esc(sug.act) + '</button><button type="button" class="tf-btn tf-sm tf-ghost" data-v="snooze">Not now</button></div></div>';
    if (this.res.failAt !== undefined) {
      var fi = this.res.failAt, before = shape(this.res.input);
      html += '<div class="tf-stepfail"><b>Step ' + (fi + 1) + ", " + esc(stepName(s.steps[fi])) + ", failed: " + esc(this.res.why.replace(/^jq: error: /, "")) + '.</b><div class="tf-sfcols"><div><b>What it said</b><pre>' + esc(this.res.why) + "</pre></div><div><b>Its input, " + (fi === 0 ? "the message's bytes" : "the output of step " + fi + " (" + esc(stepName(s.steps[fi - 1])) + ")") + ", " + UI.size(before.bytes.length) + "</b><pre>" + esc(before.text !== null ? before.text.slice(0, 420) + (before.text.length > 420 ? "\n…" : "") : hexLines(before.bytes).slice(0, 6).map(function (l) { return l[0] + "  " + l[1]; }).join("\n")) + "</pre></div></div></div>";
    } else html += this.bodyHtml();
    this.host.innerHTML = html;
    this.host.classList.toggle("tf-fv-doc", r.id === "doc");
    this.restoreScroll(keepScroll);
    if (s.at !== null) { var el = this.host.querySelector('[data-line="' + s.at + '"]'); if (el) el.scrollIntoView({ block: "center" }); }
    if (this.o.ondraw) this.o.ondraw(this);
  };
  View.prototype.scrollTop = function () { var el = this.host.querySelector(".tf-or-scroll"); return el ? [el.scrollTop, el.scrollLeft] : null; };
  View.prototype.restoreScroll = function (k) { var el = this.host.querySelector(".tf-or-scroll"); if (el && k) { el.scrollTop = k[0]; el.scrollLeft = k[1]; } };

  View.prototype.bodyHtml = function () {
    var sh = this.sh, r = this.renderer(), s = this.s;
    if (r.id === "pdf") {
      var no = (new TextDecoder("latin1").decode(sh.bytes).match(/AB-(\d+)/) || [0, "000000"])[1];
      return '<div class="tf-or-pdf tf-or-scroll"><div class="tf-or-pdfbar"><span>Page 1 of 1</span><span class="tf-dim">100 %</span></div><div class="tf-or-page"><p class="tf-or-pg-co">Tidewater Logistik GmbH · Hafenstraße 12 · 28217 Bremen</p><h3>Auftragsbestätigung AB-' + esc(no) + '</h3><p>Vielen Dank für Ihre Bestellung. Wir bestätigen den Auftrag wie folgt.</p><table><tr><th>Pos.</th><th>Artikel</th><th>Menge</th><th>Netto</th></tr><tr><td>10</td><td>Pallet strap 25 mm, 50 m</td><td>12 PCE</td><td>220,80</td></tr><tr><td>20</td><td>Edge protector, cardboard</td><td>400 PCE</td><td>84,00</td></tr><tr><td>30</td><td>Stretch film 23 µm</td><td>6 ROL</td><td>59,70</td></tr><tr><td></td><td></td><td>Summe netto</td><td>364,50</td></tr></table><p class="tf-or-pg-foot">Lieferung frei Haus. Zahlbar innerhalb von 14 Tagen.</p></div><p class="tf-or-standin">The mockup draws this page by hand. In knobas it is pdf.js with scripting off.</p></div>';
    }
    if (sh.text === null) return '<pre class="tf-code tf-or-src tf-or-scroll">' + hexLines(sh.bytes).map(function (l) { return '<div class="tf-l"><span>' + l[0] + '</span><span><span class="tf-hl-num">' + esc(l[1]) + '</span>  <span class="tf-hl-com">' + esc(l[2]) + "</span></span></div>"; }).join("") + "</pre>";
    if (r.id === "source") {
      var lines = sh.text.replace(/\r\n?/g, "\n").replace(/\n$/, "").split("\n");
      return '<pre class="tf-code tf-or-src tf-or-scroll">' + lines.map(function (l, i) { return '<div class="tf-l' + (s.at === i ? " tf-at" : "") + '" data-line="' + i + '"><span>' + (i + 1) + "</span><span>" + (hl(sh.kind, l) || " ") + "</span></div>"; }).join("") + "</pre>";
    }
    return this.docHtml();
  };

  View.prototype.hits = function () {
    var q = this.s.query.trim(), d = this.doc, kind = this.sh.kind, set = {}, n = 0, m;
    if (!q) return { set: set, n: 0, say: (kind === "xml" ? "A path such as <code>" : "A filter such as <code>") + esc(this.exampleQuery()) + "</code>, or words to find." };
    var name = null, text = null;
    if (kind === "xml" && (m = /^\/\/?(?:[\w.-]+:)?([\w.-]+)(?:\[(?:text\(\)|\.)\s*=\s*["']([^"']*)["']\])?\s*$/.exec(q))) { name = m[1]; text = m[2]; }
    else if (kind === "json" && /^\./.test(q) && (m = /([A-Za-z_]\w*)\s*(?:\[\d*\])?\s*$/.exec(q))) name = m[1];
    d.lines.forEach(function (l, i) {
      var nm = nameOf(kind, l), hit;
      if (name) { hit = nm && nm.replace(/^[\w.-]+:/, "") === name && (text === undefined || text === null || l.indexOf(">" + text + "<") >= 0); }
      else hit = l.toLowerCase().indexOf(q.toLowerCase()) >= 0;
      if (hit) { set[i] = true; n++; }
    });
    return { set: set, n: n, say: n ? "<b>" + n + "</b> " + (n === 1 ? "line" : "lines") + (name ? " named <code>" + esc(name) + "</code>" : " hold these words") + "." : "Nothing in this message matches." };
  };

  // A query to offer, made from the document's own names: the element or key it holds most often.
  View.prototype.exampleQuery = function () {
    var d = this.doc, kind = this.sh.kind, n = {}, best = null;
    d.lines.forEach(function (l, i) { var nm = nameOf(kind, l); if (nm && d.end[i] >= 0) { n[nm] = (n[nm] || 0) + 1; if (!best || n[nm] > n[best]) best = nm; } });
    if (!best) best = nameOf(kind, d.lines[kind === "xml" ? 1 : 1] || "") || "name";
    return kind === "xml" ? "//" + best.replace(/^[\w.-]+:/, "") : "." + best;
  };

  View.prototype.docHtml = function () {
    var s = this.s, sh = this.sh, d = this.doc || (this.doc = docLines(sh)), kind = sh.kind, self = this;
    if (s.cur === null) s.cur = Math.min(d.lines.length - 1, kind === "xml" ? 1 : 0);
    var h = this.hits();
    // the way down to the line picked
    var way = [], i = s.cur, at = d.ind[i];
    for (var k = s.cur; k >= 0; k--) if (d.ind[k] < at || k === s.cur) { var nm = nameOf(kind, d.lines[k]); if (nm) way.unshift([k, nm]); else if (k !== s.cur && d.ind[k] < at) way.unshift([k, kind === "json" ? "[ ]" : "…"]); at = Math.min(at, d.ind[k]); }
    var crumbs = way.map(function (w, j) { return (j ? '<span class="tf-sep">›</span>' : "") + '<button type="button" data-v="goto" data-line="' + w[0] + '">' + esc(w[1]) + "</button>"; }).join("");
    var level = s.level === null ? d.depth : s.level;
    var bar = '<div class="tf-xv-bar"><div class="tf-xv-crumbs">' + (crumbs || '<span class="tf-dim">Pick a line to see the way down to it.</span>') + "</div>" + (d.laid ? '<span class="tf-xv-laid">' + (d.was === 1 ? "One line" : d.was + " lines") + ", laid out by knobas</span>" : "") +
      '<span class="tf-xv-lv">Levels <span class="tf-seg tf-xv-step"><button type="button" data-v="level" data-d="-1" aria-label="Fewer levels"' + (level <= 1 ? " disabled" : "") + '>−</button><button type="button" class="tf-xv-stepn" disabled>' + level + '</button><button type="button" data-v="level" data-d="1" aria-label="More levels"' + (level >= d.depth ? " disabled" : "") + ">+</button></span></span></div>";
    var qbar = '<div class="tf-xv-qbar"><label class="tf-minif tf-xv-qfield"><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><circle cx="7" cy="7" r="5"/><path d="M11 11l3.5 3.5"/></svg><input data-v="query" spellcheck="false" aria-label="Query this message" placeholder="' + esc(this.exampleQuery()) + '" value="' + esc(s.query) + '"><span class="tf-xv-lang">' + (kind === "xml" ? "XPATH" : "JQ") + '</span></label><div class="tf-xv-qsay">' + h.say + "</div></div>";
    var rows = "", n = d.lines.length;
    for (i = 0; i < n; i++) {
      var line = d.lines[i], folded = d.end[i] >= 0 && s.folds[i], cls = "tf-l tf-xv-l" + (i === s.cur ? " tf-xv-cur" : "") + (h.set[i] ? " tf-xv-hit" : "") + (s.at === i ? " tf-at" : "");
      var body, endHtml = "", m = kind === "xml" ? /^(\s*<[^>]+>)([^<]{96,})(<\/[^>]+>)$/.exec(line) : null;
      if (m) {
        var val = m[2], b64 = /^[A-Za-z0-9+/=\s]+$/.test(val) && val.length > 200, what = "", field = nameOf("xml", line);
        if (b64) { try { var head = unbase64(val.slice(0, 16)); what = head[0] === 0x25 && head[1] === 0x50 ? "PDF" : head[0] === 0x1f && head[1] === 0x8b ? "gzip" : "bytes"; } catch (e) { b64 = false; } }
        body = hlXml(m[1]) + esc(val.slice(0, 44)) + '<button type="button" class="tf-xv-more" data-v="look" data-line="' + i + '" title="' + UI.num(val.length) + ' characters">+' + UI.num(val.length - 44) + "</button>" + hlXml(m[3]);
        if (b64) endHtml = '<span class="tf-xv-end"><button type="button" class="tf-xv-chip' + (keptValues[field] ? " tf-xv-kept" : "") + '" data-v="look" data-line="' + i + '" title="Look at this value: base64 decode, then ' + what + '">' + (keptValues[field] ? esc(keptValues[field]) : "<b>" + what + "</b> in base64, " + UI.size(Math.floor(val.length * 3 / 4))) + "</button></span>";
      } else body = hl(kind, line) || " ";
      if (folded) {
        var inside = d.end[i] - i - (/^\s*(<\/|[}\]])/.test(d.lines[d.end[i]]) ? 1 : 0), hitIn = 0;
        for (var j = i + 1; j <= d.end[i]; j++) if (h.set[j]) hitIn++;
        body += '<button type="button" class="tf-xv-fold" data-v="fold" data-line="' + i + '"><span class="tf-xv-occ">' + inside + "</span> " + (inside === 1 ? "line" : "lines") + (hitIn ? '<span class="tf-xv-in tf-xv-inhit">' + hitIn + " matching</span>" : "") + '</button><span class="tf-xv-shut">' + esc(d.lines[d.end[i]].trim()) + "</span>";
      }
      rows += '<div class="' + cls + '" data-line="' + i + '" data-v="line"><span>' + (i + 1) + '</span><span class="tf-xv-cc">' + (d.end[i] >= 0 ? '<button type="button" class="tf-xv-caret" data-v="fold" data-line="' + i + '" aria-expanded="' + (folded ? "false" : "true") + '" aria-label="' + (folded ? "Unfold" : "Fold") + '"></button>' : "") + '</span><span class="tf-xv-lt">' + body + "</span>" + (endHtml || "<span></span>") + "</div>";
      if (folded) i = d.end[i];
    }
    return '<div class="tf-xv-doc tf-or-doc">' + bar + qbar + '<div class="tf-xv-lines"><pre class="tf-code tf-lines tf-lscroll tf-or-scroll" tabindex="0">' + rows + "</pre></div></div>";
  };

  View.prototype.commands = function () {
    var sh = this.sh, list = [];
    if (!sh || sh.text === null) return list;
    if (sh.kind === "xml") { if (/opentrans\.org\/XMLSchema\/2\.1/.test(sh.text)) list.push({ id: "ot", name: "Check against openTRANS 2.1", command: "xmllint --noout --schema ~/schemas/opentrans_2_1.xsd -" }); list.push({ id: "wf", name: "Is it well formed", command: "xmllint --noout -" }); }
    if (sh.kind === "json") list.push({ id: "jq", name: "Is it JSON", command: "jq -e type" });
    if (sh.kind === "edifact") list.push({ id: "edi", name: "Count the segments", command: "edi-lint --count -" });
    return list;
  };
  View.prototype.runCommand = function (id) {
    var self = this, sh = this.sh, cmd = this.commands().filter(function (c) { return c.id === id; })[0], lines = sh.text.replace(/\n$/, "").split("\n"), out = [], code = 0;
    if (id === "ot") {
      lines.forEach(function (l, i) { var m = /<bmecat:ORDER_UNIT>(\w+)</.exec(l); if (m && ["C62", "PCE", "RO", "KGM", "MTR", "LTR", "PR", "SET"].indexOf(m[1]) < 0) out.push({ line: i, text: "-:" + (i + 1) + ": element ORDER_UNIT: Schemas validity error : Element '{http://www.bmecat.org/bmecat/2005}ORDER_UNIT': [facet 'enumeration'] The value '" + m[1] + "' is not an element of the set {'C62', 'PCE', 'RO', 'KGM', 'MTR', 'LTR', 'PR', 'SET'}." }); });
      code = out.length ? 3 : 0; out.push({ text: out.length ? "- fails to validate" : "- validates" });
    } else if (id === "wf") { var err = new DOMParser().parseFromString(sh.text, "application/xml").querySelector("parsererror"); if (err) { code = 1; out.push({ text: "-: parser error : " + err.textContent.split("\n")[0] }); } }
    else if (id === "jq") { out.push({ text: JSON.stringify(Array.isArray(JSON.parse(sh.text)) ? "array" : "object") }); }
    else if (id === "edi") {
      var segs = sh.text.replace(/\n/g, "").split("'").filter(Boolean), from = -1, to = -1, said = null;
      segs.forEach(function (sg, i) { if (/^UNH/.test(sg)) from = i; if (/^UNT/.test(sg)) { to = i; said = +sg.split("+")[1]; } });
      var counted = to - from + 1, row = -1; lines.forEach(function (l, i) { if (/(^|')UNT\+/.test(l)) row = i; });
      if (said !== counted) { code = 1; out.push({ line: row, text: "-:" + (row + 1) + ": UNT says " + said + " segments, counted " + counted + " from UNH to UNT" }); } else out.push({ text: "1 message, " + counted + " segments, the counts agree" });
    }
    var body = function (done) { return done ? (out.length ? '<pre class="tf-code tf-or-out">' + out.map(function (o, i) { return '<div class="tf-l"><span>' + (i + 1) + "</span><span>" + (o.line !== undefined ? '<a href="#" class="tf-xv-link" data-jump="' + o.line + '">' + esc(o.text.split(": ")[0]) + "</a>: " + esc(o.text.split(": ").slice(1).join(": ")) : esc(o.text)) + "</span></div>"; }).join("") + "</pre>" : '<p class="tf-dim">It printed nothing.</p>') + '<p class="tf-or-exit ' + (code ? "tf-or-exbad" : "") + '">Exit ' + code + " after 0.3 s. " + (out.some(function (o) { return o.line !== undefined; }) ? "A place it names opens that line of the message." : "") + "</p>" : '<p class="tf-dim">Running…</p>'; };
    var dlg = UI.dialog({ title: cmd.name, sub: '<span class="tf-mono">' + esc(cmd.command) + "</span> with " + esc(this.src.name) + " on stdin, " + (this.s.steps.length ? "as the pipeline gives it" : "as the message holds it") + ".", cls: "tf-dwide tf-or-rundlg", body: body(false), foot: '<span class="tf-dwhy">Your own program, run on this press. What it printed is kept in memory only.</span><button type="button" class="tf-btn" data-close>Close</button>',
      onopen: function (el, api) {
        setTimeout(function () { var b = el.querySelector(".tf-body"); if (b) b.innerHTML = body(true); }, 380);
        el.addEventListener("click", function (e) { var a = e.target.closest("[data-jump]"); if (!a) return; e.preventDefault(); api.close(); self.jump(+a.getAttribute("data-jump")); });
      } });
    return dlg;
  };
  View.prototype.jump = function (line) {
    var s = this.s; s.at = line; s.cur = line;
    if (this.doc) for (var i = 0; i < line; i++) if (this.doc.end[i] >= line) delete s.folds[i];
    this.draw();
    setTimeout(function () { s.at = null; }, 0);
  };

  View.prototype.look = function (line) {
    var d = this.doc, m = /^(\s*<[^>]+>)([^<]+)(<\/[^>]+>)$/.exec(d.lines[line]); if (!m) return;
    var field = nameOf("xml", d.lines[line]), val = m[2], b64 = /^[A-Za-z0-9+/=\s]+$/.test(val) && val.length > 200, self = this;
    var src = { id: this.src.id + "#" + line, name: field, field: field, bytes: utf8(val), guess: b64 ? [{ step: "base64_decode" }] : null, from: "The text of " + field + ", line " + (line + 1) + " of " + this.src.name };
    var name = (/filename="([^"]+)"/.exec(m[1]) || [0, field])[1];
    UI.dialog({ title: name, sub: "A value of " + esc(this.src.name) + ", looked at. " + UI.num(val.length) + " characters.", cls: "tf-viewer tf-xv-dialog", actions: '<button type="button" class="tf-btn" data-vdl><svg class="tf-vglyph" viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2.5v7.5M4.75 6.75 8 10l3.25-3.25M3 13.5h10"/></svg>Download</button>',
      body: '<div class="tf-or-valhost"></div>',
      onopen: function (el) { var v = new View(el.querySelector(".tf-or-valhost"), src, { mode: "value" }); el.addEventListener("click", function (e) { if (e.target.closest("[data-vdl]")) v.download(name); }); },
      onclose: function () { self.draw(); } });
  };

  View.prototype.download = function (name) {
    var sh = this.sh, ext = { xml: ".xml", json: ".json", edifact: ".edi", text: ".txt", pdf: ".pdf", bytes: ".bin" }[sh.kind];
    name = name || this.src.name + ext;
    try { var a = document.createElement("a"); a.href = URL.createObjectURL(new Blob([sh.bytes])); a.download = name; a.click(); setTimeout(function () { URL.revokeObjectURL(a.href); }, 2000); } catch (e) { /* a clickdummy opened as a file may not save */ }
    UI.toast("Saved " + name + " to Downloads, " + UI.size(sh.bytes.length) + ".");
  };

  /* ---------- events ---------- */
  View.prototype.click = function (e) {
    var t = e.target.closest("[data-v]"); if (!t || !this.host.contains(t)) return;
    var v = t.getAttribute("data-v"), s = this.s, self = this, i = +t.getAttribute("data-i"), line = +t.getAttribute("data-line");
    if (v === "rsw") {
      var cur = this.renderer(), pat = this.src.name;
      UI.menu(t, '<div class="tf-rsw-mh">Renderers that can draw this</div>' + this.offered.map(function (r, n) { return '<button type="button" role="menuitemradio" data-pick="' + r.id + '" class="' + (r.id === cur.id ? "tf-on" : "") + '"><span class="tf-rsw-tick">' + (r.id === cur.id ? "✓" : "") + '</span><span class="tf-rsw-name"><span class="tf-rsw-nm">' + esc(r.name) + '</span><span class="tf-rsw-sub">' + esc(r.sub) + "</span></span>" + (n === 0 ? '<span class="tf-rsw-tag">Default</span>' : "") + "</button>"; }).join("") +
        '<hr><button type="button" data-pick="!default"><span class="tf-rsw-tick"></span>Use ' + esc((this.offered.filter(function (r) { return r.id !== this.offered[0].id; }, this)[0] || cur).name) + " for " + esc(pat) + ' by default</button><button type="button" data-pick="!settings"><span class="tf-rsw-tick"></span>Renderers and defaults… <span class="tf-rsw-kb">Settings › Renderers</span></button>',
        { cls: "tf-rsw-m", align: "end", onpick: function (id) { if (id[0] === "!") { UI.toast(id === "!default" ? "Not part of this mockup: the default is kept as a file's is." : "Settings › Renderers is not part of this mockup."); return; } s.renderer = id; s.at = null; self.draw(); } });
    } else if (v === "bar") { s.bar = !s.bar; this.draw(); if (s.bar) { var f = this.host.querySelector('[data-v="addstep"]'); if (f) f.focus(); } }
    else if (v === "addstep") {
      UI.menu(t, '<div class="tf-rsw-mh">Built in</div>' + MENU.map(function (id) { return '<button type="button" role="menuitem" data-pick="' + id + '"><span>' + esc(STEP[id].menu || STEP[id].name) + '</span><span class="tf-rsw-kb">' + STEP[id].io + "</span></button>"; }).join("") +
        '<hr><div class="tf-rsw-mh">Your commands</div>' + COMMANDS.map(function (c) { return '<button type="button" role="menuitem" data-pick="cmd:' + c.id + '" title="' + esc(c.command) + '"><span class="tf-pmenu-nm">' + esc(c.name) + '</span><span class="tf-rsw-kb tf-pmono">' + esc(c.command.split(" ")[0]) + "</span></button>"; }).join("") +
        '<button type="button" data-pick="!cmd"><span>Add a command step…</span><span class="tf-rsw-kb">Settings › Renderers</span></button>',
        { cls: "tf-pmenu-m", onpick: function (id) { if (id === "!cmd") { UI.toast("Settings › Renderers is not part of this mockup."); return; } var st = id.slice(0, 4) === "cmd:" ? { step: "command", id: id.slice(4) } : STEP[id].make ? STEP[id].make() : { step: id }; self.edit(function () { s.steps.push(st); }).then(function () { var f = self.host.querySelectorAll(".tf-pfilter"); if (st.step === "jq" && f.length) { f[f.length - 1].focus(); f[f.length - 1].select(); } }); } });
    } else if (v === "unstep") this.edit(function () { s.steps.splice(i, 1); });
    else if (v === "reset") this.edit(function () { s.steps = []; s.saving = null; });
    else if (v === "take") { var sug = this.suggestion(); this.edit(function () { s.steps.push(sug.step); s.bar = true; }); }
    else if (v === "snooze") { s.snooze[this.suggestion().id] = true; this.draw(); }
    else if (v === "save") { s.saving = { name: "" }; this.draw(); var nm = this.host.querySelector('[data-v="savename"]'); if (nm) nm.focus(); }
    else if (v === "savecancel") { s.saving = null; this.draw(); }
    else if (v === "keepvalue") { keptValues[this.src.field] = "Order confirmation, PDF"; UI.toast("Kept. " + this.src.field + " opens as a PDF wherever a message holds it."); this.draw(); }
    else if (v === "fold") { e.stopPropagation(); if (s.folds[line]) delete s.folds[line]; else s.folds[line] = true; s.cur = line; this.draw(); }
    else if (v === "look") { e.stopPropagation(); this.look(line); }
    else if (v === "line" || v === "goto") { if (window.getSelection && String(window.getSelection())) return; s.cur = line; if (v === "goto") this.jump(line); else this.draw(); }
    else if (v === "level") { var d = this.doc, lv = Math.max(1, Math.min(d.depth, (s.level === null ? d.depth : s.level) + (+t.getAttribute("data-d")))); s.level = lv; s.folds = {}; d.lines.forEach(function (_, k) { if (d.end[k] >= 0 && d.ind[k] >= lv - 1) s.folds[k] = true; }); if (lv >= d.depth) s.level = null; this.draw(); }
    else if (v === "download") this.download();
    else if (v === "compare") compare(this.o.before, this.src);
    else if (v === "runmenu") {
      var cmds = this.commands();
      UI.menu(t, '<div class="tf-rsw-mh">Your commands that read stdin</div>' + cmds.map(function (c) { return '<button type="button" role="menuitem" data-pick="' + c.id + '" title="' + esc(c.command) + '"><span class="tf-rsw-name"><span class="tf-rsw-nm">' + esc(c.name) + '</span><span class="tf-rsw-sub tf-pmono">' + esc(c.command) + "</span></span></button>"; }).join("") + '<hr><button type="button" data-pick="!"><span>Commands…</span><span class="tf-rsw-kb">Settings › Commands</span></button>',
        { cls: "tf-rsw-m", align: "end", onpick: function (id) { if (id === "!") UI.toast("Settings › Commands is not part of this mockup."); else self.runCommand(id); } });
    } else if (v === "more") {
      UI.menu(t, '<button type="button" data-pick="copy">Copy what is drawn</button><button type="button" data-pick="id">Copy the message id</button><button type="button" data-pick="props">Message properties…</button>' + (this.o.onstep ? '<button type="button" data-pick="step">Show ' + esc(this.src.step) + " in the trace</button>" : ""),
        { cls: "tf-fmore-m", align: "end", onpick: function (id) {
          if (id === "copy") { var text = self.sh.text; try { if (text !== null && navigator.clipboard) navigator.clipboard.writeText(text).catch(function () {}); } catch (err) { /* opened as a file */ } UI.toast("Copied " + self.src.name + ", " + UI.size(self.sh.bytes.length) + (s.steps.length ? ", as the pipeline gives it." : ".")); }
          else if (id === "id") UI.toast("Copied " + self.src.id + ".");
          else if (id === "step") self.o.onstep(self.src);
          else UI.dialog({ title: self.src.name, sub: "What Orchestra says of this message.", body: '<dl class="tf-facts tf-or-facts"><dt>Message id</dt><dd class="tf-mono">' + esc(self.src.id) + "</dd><dt>Format</dt><dd>" + esc(self.src.format) + "</dd><dt>Content type</dt><dd class=\"tf-mono\">" + esc(self.src.contentType) + "</dd><dt>Encoding</dt><dd>" + esc(self.src.encoding || "not given") + "</dd><dt>Length</dt><dd>" + UI.num(self.src.bytes.length) + " bytes</dd><dt>Node</dt><dd class=\"tf-mono\">" + esc(self.src.node) + "</dd><dt>Set at</dt><dd>" + esc(self.src.step) + "</dd></dl>", foot: '<button type="button" class="tf-btn" data-close>Close</button>' });
        } });
    }
  };
  View.prototype.edit = function (change) { var s = this.s; change(); s.keptAs = null; s.guessed = false; s.renderer = null; s.folds = {}; s.level = null; s.cur = null; s.at = null; return this.run(); };
  View.prototype.input = function (e) {
    var t = e.target, v = t.getAttribute("data-v"), s = this.s, self = this;
    if (v === "filter") { var i = +t.getAttribute("data-i"), val = t.value; clearTimeout(this.typing); this.typing = setTimeout(function () { s.steps[i].filter = val; var at = t.selectionStart; self.edit(function () {}).then(function () { var f = self.host.querySelector('.tf-pfilter[data-i="' + i + '"]'); if (f) { f.focus(); f.setSelectionRange(at, at); } }); }, 350); }
    else if (v === "query") { clearTimeout(this.asking); this.asking = setTimeout(function () { s.query = t.value; var at = t.selectionStart; self.draw(); var f = self.host.querySelector('[data-v="query"]'); if (f) { f.focus(); f.setSelectionRange(at, at); } }, 220); }
    else if (v === "savename") s.saving.name = t.value;
  };
  View.prototype.change = function (e) {
    var t = e.target, v = t.getAttribute("data-v"), s = this.s;
    if (v === "charset") { var i = +t.getAttribute("data-i"); this.edit(function () { s.steps[i].charset = t.value; }); }
    else if (v === "rsel") { s.renderer = t.value; this.draw(); }
  };
  View.prototype.keys = function (e) {
    var t = e.target, v = t.getAttribute && t.getAttribute("data-v"), s = this.s, self = this;
    if (v === "grip" && (e.key === "ArrowLeft" || e.key === "ArrowRight")) { e.preventDefault(); var i = +t.getAttribute("data-i"), to = i + (e.key === "ArrowLeft" ? -1 : 1); if (to < 0 || to >= s.steps.length) return; this.edit(function () { var x = s.steps.splice(i, 1)[0]; s.steps.splice(to, 0, x); }).then(function () { var g = self.host.querySelectorAll(".tf-pgrip")[to]; if (g) g.focus(); }); }
    else if (e.key === "Escape" && s.bar && !this.value && t.closest(".tf-pipe")) { e.stopPropagation(); s.bar = false; this.draw(); var b = this.host.querySelector('[data-v="bar"]'); if (b) b.focus(); }
  };
  // *Save as default*: the form's submit.
  document.addEventListener("submit", function (e) {
    var f = e.target.closest('[data-v="saveform"]'); if (!f) return;
    e.preventDefault();
    var host = f.closest(".tf-fileview"), view = host && host.__view; if (!view) return;
    var s = view.s, name = (s.saving.name || "").trim(), all = f.querySelector('[data-v="savescope"]').value === "all";
    if (!name) { f.querySelector('[data-v="savename"]').focus(); return; }
    var k = { name: name, steps: JSON.parse(JSON.stringify(s.steps)), label: view.src.name + " in " + (all ? "every scenario" : view.src.scName) };
    kept[(all ? "*" : view.src.scenario) + "/" + view.src.name] = k;
    s.keptAs = k; s.saving = null; view.draw();
    UI.toast("Saved. " + k.label + " opens through " + name + " from now on.");
  });

  /* ---------- two versions of a message, compared: the app's diff (`.tf-diff`), unified ---------- */
  function linesOf(msg) {
    var sh = shape({ bytes: msg.bytes }); if (sh.text === null) return null;
    return { kind: sh.kind, lines: sh.kind === "xml" && sh.text.split("\n").length < 3 ? layoutXml(sh.text) : sh.text.replace(/\r\n?/g, "\n").replace(/\n+$/, "").split("\n") };
  }
  function diffRows(a, b) {
    var n = a.length, m = b.length, t = [], i, j, out = [];
    for (i = 0; i <= n; i++) { t[i] = new Array(m + 1).fill(0); }
    for (i = n - 1; i >= 0; i--) for (j = m - 1; j >= 0; j--) t[i][j] = a[i] === b[j] ? t[i + 1][j + 1] + 1 : Math.max(t[i + 1][j], t[i][j + 1]);
    i = 0; j = 0;
    while (i < n || j < m) {
      if (i < n && j < m && a[i] === b[j]) { out.push([" ", i + 1, j + 1, a[i]]); i++; j++; }
      else if (i < n && (j === m || t[i + 1][j] >= t[i][j + 1])) { out.push(["-", i + 1, null, a[i]]); i++; }
      else { out.push(["+", null, j + 1, b[j]]); j++; }
    }
    return out;
  }
  function compare(before, after) {
    var a = linesOf(before), b = linesOf(after), body, added = 0, removed = 0;
    if (!a || !b) body = '<div class="tf-vempty"><p>These bytes are not text, so there are no lines to compare. Open each and run its pipeline first.</p></div>';
    else {
      var rows = diffRows(a.lines, b.lines), keep = rows.map(function () { return false; }), html = "", gap = 0;
      rows.forEach(function (r, i) { if (r[0] !== " ") { if (r[0] === "+") added++; else removed++; for (var k = Math.max(0, i - 3); k <= Math.min(rows.length - 1, i + 3); k++) keep[k] = true; } });
      for (var g = 0, from = -1; g <= rows.length; g++) { if (g < rows.length && !keep[g]) { if (from < 0) from = g; } else { if (from >= 0 && g - from <= 4 && from > 0 && g < rows.length) for (var q = from; q < g; q++) keep[q] = true; from = -1; } }
      rows.forEach(function (r, i) {
        if (!keep[i]) { gap++; return; }
        if (gap) { html += '<div class="tf-hunk tf-or-hunk">' + gap + (gap === 1 ? " line" : " lines") + " the same</div>"; gap = 0; }
        html += '<div class="tf-ln' + (r[0] === "+" ? " tf-add" : r[0] === "-" ? " tf-del" : "") + '"><span class="tf-no">' + (r[1] || "") + '</span><span class="tf-no">' + (r[2] || "") + "</span><span>" + r[0] + " " + (hl(b.kind, r[3]) || " ") + "</span><span></span></div>";
      });
      if (gap) html += '<div class="tf-hunk tf-or-hunk">' + gap + (gap === 1 ? " line" : " lines") + " the same</div>";
      body = added + removed ? '<div class="tf-diff tf-or-diff"><div class="tf-dbody">' + html + "</div></div>" : '<div class="tf-vempty"><p>The two are the same, line for line.</p></div>';
    }
    UI.dialog({ title: after.name + ": what " + after.step + " changed", sub: "As " + esc(before.step) + " left it at " + UI.clock(before.at) + ", against as " + esc(after.step) + " left it at " + UI.clock(after.at) + "." + (added + removed ? " " + added + (added === 1 ? " line" : " lines") + " added, " + removed + " removed." : ""), cls: "tf-viewer tf-or-diffdlg", body: body });
  }

  window.Viewer = {
    compare: compare,
    // Draws `msg` (a message as data.js answers it) in `host`, an `<article class="tf-fileview">`.
    mount: function (host, msg, o) {
      var src = Object.assign({ keepKey: msg.scenario + "/" + msg.name, dir: (o && o.dir) || "", where: "set at " + msg.step + ", " + UI.clock(msg.at) }, msg);
      var v = new View(host, src, o); host.__view = v; return v;
    },
  };
})();
