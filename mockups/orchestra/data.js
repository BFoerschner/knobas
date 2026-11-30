/*
  data.js: stands in for two Orchestra servers (Remote Webservices 5.0.0.0). Nothing here is knobas.

  It is a small simulation, not a fixture, because the page is about things that move: processes start, walk their
  steps and end; a stopped channel makes every process that reaches it wait for recovery; a recovered process runs on.
  The page never reads this state directly. It asks through the read functions at the bottom, which answer a copy, the
  way the adapter would answer `getProcessInfosLazy` or `getCumulatedInfo`, so what is on screen only changes when the
  page reads again.

  What belongs to what follows the WSDLs in gruessung/orcui (`wsdl/`):

    a scenario group      a label; a scenario may carry several (`getScenarioGroups`)
    a scenario            the deployable unit. Channels (`getAdapterInfo(scenario)`), landscape entries
                          (`getLandcapeInfo(scenario)`), timers (`getTimings(scenarioId)`) and the five process
                          counters (`getCumulatedInfo`) are the scenario's. None of those services names a process model.
    a process model       a definition inside a scenario (`getProcessModellsForScenario`); a scenario has several
    a process             one run of a process model: the pair processIdentifier and node

  A process's state is 2 paused, 3 completed, 9 aborted, 10 warning (waits for recovery), 18 running; a trace entry has
  a severity (0 info, 1 warning, 2 error), a source and an action code; a message has a format of XML, BIN or JSON.
  Every name, host and value is made up.
*/
(function () {
  "use strict";

  var MIN = 60e3, HOUR = 3600e3;
  var simNow = Date.now();
  var seed = 11;
  function rnd() { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; }
  function pick(list) { return list[Math.floor(rnd() * list.length)]; }

  var SOURCES = ["Undefined", "Message store", "Process engine", "Communication engine", "Channel", "Timer service", "Security", "Queue engine", "Message dispatcher", "Mapping engine", "Event engine", "Service bus", "Script engine", "Partner system", "Cell communication", "Housekeeping"];

  var CUSTOMERS = [["C-204417", "Brückner Fördertechnik GmbH", "Hafenstraße 12", "28217", "Bremen"], ["C-118020", "Nordlicht Verpackung AG", "Am Kai 3", "24103", "Kiel"], ["C-300912", "Søndergaard Transport ApS", "Industrivej 41", "6000", "Kolding"], ["C-077431", "Meißner & Töchter KG", "Lange Gasse 7", "90403", "Nürnberg"], ["C-251008", "Weserstahl Handel GmbH", "Stahlweg 20", "27568", "Bremerhaven"]];

  /* ---------- a long process: one pass of three steps for each of twelve zones ---------- */
  var ZONES = ["A01", "A02", "A03", "A04", "B01", "B02", "B03", "B04", "C01", "C02", "C03", "C04"];
  function counted(k) { return 380 + (k * 137) % 240; }
  function inSap(k) { return counted(k) + (k % 4 === 2 ? 3 : k === 7 ? -1 : 0); }
  function countSteps() {
    var out = [["Read count list", 1200, "WMS_STOCK_OUT", null, [[4, "GET /wms/counts/today 200, 12 zones"]]]];
    ZONES.forEach(function (z) {
      out.push(["Read zone", 1300, "WMS_STOCK_OUT", null, [[4, "GET /wms/zones/" + z + " 200"]], z], ["Compare with SAP", 1700, "SAP_RFC_OUT", null, [[4, "BAPI_MATERIAL_STOCK ok"]], z], ["Book difference", 800, null, null, [], z]);
    });
    out.push(["Report differences", 900, null, null, [[9, "Mapping COUNT_TO_REPORT"]]]);
    return out;
  }

  /* ---------- scenario definitions ---------- */
  // A model: [id, name, manual restart, ms between starts on PROD (0: not in this window), business key name, first
  // number, how a key is written, steps]. A step: [name, typical ms, channel reference or null, message variable set
  // when it ends or null, lines it logs].
  function defs(prod) {
    var ord = function (n) { return "ORD-2026-" + n; };
    return [
      { id: "ORDERS", name: "Order processing", group: "Logistics", version: prod ? "2026.11.3" : "2026.12.0-rc1",
        desc: "Shop orders into SAP, their changes, and SAP's confirmations back to the shop.",
        models: [
          ["1_OrderIn", "Order inbound", true, 7000, "orderId", 118790, ord, [["Receive order", 260, "SHOP_REST_IN", "orderIn", [[4, "POST /orders accepted, 1.9 KB"]]], ["Validate order", 420, null, null, [[12, "3 positions, customer known, no hold"]]], ["Map to openTRANS", 800, null, "orderXml", [[9, "Mapping ORDER_JSON_TO_OPENTRANS, 3 positions"]]], ["Map to IDoc", 650, null, "idocOut", [[9, "Mapping OPENTRANS_TO_ORDERS05, lookup PLANT_BY_ZIP"]]], ["Send order to SAP", 2400, "SAP_PI_OUT", null, [[4, "POST https://sap-pi.tidewater.example:50000/idoc 200"]]], ["Confirm to shop", 380, "SHOP_REST_OUT", null, [[4, "PUT /orders/{id}/state 204"]]]]],
          ["2_OrderChange", "Order change", true, 47000, "orderId", 118420, ord, [["Receive change", 240, "SHOP_REST_IN", "payload", [[4, "PATCH /orders/{id} accepted"]]], ["Map change to IDoc", 520, null, null, [[9, "Mapping ORDER_CHANGE_TO_ORDCHG"]]], ["Send change to SAP", 2000, "SAP_PI_OUT", null, [[4, "POST https://sap-pi.tidewater.example:50000/idoc 200"]]]]],
          ["3_Confirm", "SAP confirmation", false, 16000, "orderId", 118610, ord, [["Receive ORDRSP", 260, "SAP_IDOC_IN", "payload", [[4, "IDoc ORDRSP02"]]], ["Map confirmation", 420, null, null, [[9, "Mapping ORDRSP_TO_SHOP_STATE"]]], ["Tell the shop", 380, "SHOP_REST_OUT", null, [[4, "PUT /orders/{id}/state 204"]]]]],
        ],
        channels: [["SHOP_REST_IN", "Shop orders", "REST", true], ["SAP_PI_OUT", "SAP PI, outbound IDocs", "SAP IDoc over HTTP", false], ["SAP_IDOC_IN", "SAP IDocs, inbound", "SAP IDoc over HTTP", true], ["SHOP_REST_OUT", "Shop order states", "REST", false]],
        timers: [["T_RETRY_HELD", "Retry held orders", "Process model Order inbound", "Every 5 minutes"]] },
      { id: "SHIPPING", name: "Shipping", group: "Logistics", version: "2026.10.1",
        desc: "Carriers' despatch advices into the warehouse system, and parcel states to the shop.",
        models: [
          ["1_Desadv", "DESADV inbound", true, 19000, "despatchNo", 7730460, function (n) { return "LS-" + n; }, [["Receive DESADV", 300, "CARRIER_SFTP_IN", "desadvIn", [[4, "Picked up from /in/desadv, 1 file"]]], ["Parse EDIFACT", 500, null, null, [[9, "Interchange read, 1 message"]]], ["Map to shipment", 700, null, "shipment", [[9, "Mapping DESADV_TO_SHIPMENT"]]], ["Update warehouse", 1500, "WMS_OUT", null, [[4, "POST /wms/shipments 201"]]], ["Notify customer", 500, "MAIL_OUT", null, [[4, "Mail queued"]]]]],
          ["2_Track", "Tracking update", false, 5200, "trackingNo", 55210300, function (n) { return "TW" + n + "DE"; }, [["Read carrier state", 900, "CARRIER_REST_OUT", "payload", [[4, "GET /track 200"]]], ["Map state", 200, null, null, [[9, "Lookup CARRIER_CODES"]]], ["Update shop", 500, "SHOP_PARCEL_OUT", null, [[4, "PATCH /parcels 204"]]]]],
        ],
        channels: [["CARRIER_SFTP_IN", "Carrier drop folder", "SFTP", true], ["WMS_OUT", "Warehouse system", "REST", false], ["MAIL_OUT", "Customer mail", "SMTP", false], ["CARRIER_REST_OUT", "Carrier API", "REST", false], ["SHOP_PARCEL_OUT", "Shop parcels", "REST", false]],
        timers: [["T_POLL_SFTP", "Poll the drop folder", "Channel CARRIER_SFTP_IN", "Every 30 seconds"], ["T_POLL_CARRIER", "Ask the carriers", "Process model Tracking update", "Every minute"]] },
      { id: "STOCK", name: "Warehouse stock", group: "Logistics", version: "2026.8.0",
        desc: "Stock levels from the warehouse system to the shop and to SAP, and the rolling count of the zones.",
        models: [
          ["1_Stock", "Stock batch", true, 31000, "batch", 90418, function (n) { return "STK-" + n; }, [["Read stock", 1200, "WMS_STOCK_OUT", "payload", [[4, "GET /wms/stock 200, 412 articles"]]], ["Split by plant", 600, null, null, []], ["Send to shop", 900, "SHOP_STOCK_OUT", null, [[4, "PUT /stock 204"]]], ["Send to SAP", 1400, "SAP_RFC_OUT", null, [[4, "BAPI_MATERIAL_STOCK ok"]]]]],
          ["2_Count", "Cycle count", true, 68000, "countRun", 20261400, function (n) { return "CNT-" + n; }, countSteps()],
        ],
        channels: [["WMS_STOCK_OUT", "Warehouse stock", "REST", false], ["SHOP_STOCK_OUT", "Shop stock", "REST", false], ["SAP_RFC_OUT", "SAP RFC", "SAP RFC", false]],
        timers: [["T_FULL_SYNC", "Full stock sync", "Process model Stock batch", "Every day at 02:00"], ["T_COUNT", "Count the next zones", "Process model Cycle count", "Every minute"]] },
      { id: "INVOICING", name: "Invoicing", group: "Finance", version: "2026.11.0",
        desc: "Outgoing invoices and credit notes as XRechnung, booked in DATEV.",
        models: [
          ["1_Invoice", "Invoice outbound", true, 24000, "invoiceNo", 2026114380, function (n) { return "RE-" + n; }, [["Receive invoice", 300, "ERP_JMS_IN", "payload", [[4, "Queue erp.invoice.out"]]], ["Build XRechnung", 900, null, null, [[9, "Mapping INVOICE_TO_XRECHNUNG"]]], ["Check against schema", 700, null, null, [[12, "UBL 2.1, XRechnung 3.0: valid"]]], ["Send to DATEV", 1900, "DATEV_OUT", null, [[4, "POST /belege 201"]]]]],
          ["2_Credit", "Credit note outbound", true, 140000, "creditNo", 2026110212, function (n) { return "GS-" + n; }, [["Receive credit note", 300, "ERP_JMS_IN", "payload", [[4, "Queue erp.credit.out"]]], ["Build XRechnung", 900, null, null, [[9, "Mapping CREDIT_TO_XRECHNUNG"]]], ["Send to DATEV", 1900, "DATEV_OUT", null, [[4, "POST /belege 201"]]]]],
        ],
        channels: [["ERP_JMS_IN", "ERP document queue", "JMS", true], ["DATEV_OUT", "DATEV Belegtransfer", "REST", false]],
        timers: [] },
      { id: "PAYMENTS", name: "Payments", group: "Finance", version: "2026.6.2",
        desc: "Payment states from the PSP to the ERP.",
        models: [["1_Pay", "Payment state", false, 13000, "paymentId", 884120, function (n) { return "PAY-" + n; }, [["Receive webhook", 200, "PSP_REST_IN", "payload", [[4, "POST /psp/hook accepted"]]], ["Check signature", 150, null, null, [[6, "HMAC valid"]]], ["Book in ERP", 1100, "ERP_JMS_OUT", null, [[4, "Queue erp.payment.in"]]]]]],
        channels: [["PSP_REST_IN", "PSP webhook", "REST", true], ["ERP_JMS_OUT", "ERP payment queue", "JMS", false]],
        timers: [] },
      { id: "SEPA_RET", name: "SEPA returns", group: "Finance", version: "2026.3.0", inactive: true,
        desc: "Returned direct debits (camt.054) into dunning. Switched off until the bank's new format is mapped.",
        models: [["1_Ret", "Return inbound", true, 0, "returnId", 4410, function (n) { return "RET-" + n; }, [["Receive camt.054", 300, "BANK_SFTP_IN", "payload", []], ["Map to dunning", 600, null, null, []], ["Book return", 900, "ERP_DUN_OUT", null, []]]]],
        channels: [["BANK_SFTP_IN", "Bank drop folder", "SFTP", true], ["ERP_DUN_OUT", "ERP dunning queue", "JMS", false]],
        timers: [["T_POLL_BANK", "Poll the bank folder", "Channel BANK_SFTP_IN", "Every 15 minutes"]] },
      { id: "MASTERDATA", name: "Master data from SAP", group: "Master data", version: "2026.7.1",
        desc: "Customer and article changes from SAP to the shop and the CRM.",
        models: [
          ["1_Cust", "Customer change", true, 47000, "customerNo", 204500, function (n) { return "C-" + n; }, [["Receive DEBMAS", 300, "SAP_MD_IN", "payload", [[4, "IDoc DEBMAS07"]]], ["Map customer", 500, null, null, []], ["Update shop", 600, "SHOP_MD_OUT", null, [[4, "PUT /customers 200"]]], ["Update CRM", 800, "CRM_OUT", null, [[4, "PATCH /accounts 200"]]]]],
          ["2_Art", "Article change", true, 58000, "sku", 4410, function (n) { return "TW-" + n + "-B"; }, [["Receive MATMAS", 300, "SAP_MD_IN", "payload", [[4, "IDoc MATMAS05"]]], ["Map article", 500, null, null, []], ["Update shop", 600, "SHOP_MD_OUT", null, [[4, "PUT /articles 200"]]]]],
        ],
        channels: [["SAP_MD_IN", "SAP IDocs, inbound", "SAP IDoc over HTTP", true], ["SHOP_MD_OUT", "Shop master data", "REST", false], ["CRM_OUT", "CRM accounts", "REST", false]],
        timers: [] },
    ];
  }

  var FAIL = {
    http503: { info: "HTTP 503 Service Unavailable from sap-pi.tidewater.example:50000", source: 4,
      detail: "emds.epi.decl.exceptions.TechnicalException: HTTP 503 Service Unavailable\n  POST https://sap-pi.tidewater.example:50000/idoc\n  ICM: backend pool SAP_PI_PRD has no available server\n  attempt 3 of 3, gave up after 6.4 s" },
    stopped: { info: "Channel SAP_PI_OUT is not active", source: 3,
      detail: "emds.epi.decl.exceptions.TechnicalException: Channel 'SAP_PI_OUT' is not active\n  the channel stopped itself at 5 failed deliveries in a row\n  nothing was sent" },
    parse: { info: "UNT says 17 segments, the message has 16 (interchange DES0048213)", source: 9,
      detail: "emds.epi.decl.exceptions.TechnicalException: EDIFACT message 1 is not well formed\n  UNT+17+1: segment count 17, counted 16 from UNH to UNT\n  interchange DES0048213, sender 4012345000009" },
    locked: { info: "BAPI_MATERIAL_STOCK: material TW-7002-K is locked by WM_BATCH", source: 13,
      detail: "emds.epi.decl.exceptions.TechnicalException: RFC call failed\n  BAPI_MATERIAL_STOCK, return E M3 023\n  material TW-7002-K is locked by user WM_BATCH\n  zone B03, 2 of 5 materials compared" },
    lookup: { info: "Lookup table CARRIER_CODES has no entry for 'DPX'", source: 9,
      detail: "emds.epi.decl.exceptions.TechnicalException: Lookup failed\n  table CARRIER_CODES, key 'DPX', no default value" },
  };

  /* ---------- variables ----------
     A trace entry carries two lists, `processVariables` and `localVariables` (ProcessTokenInfo): the process's own,
     which every step of it sees, and one token's, which only that path of execution sees. Here an entry holds what it
     changed, with what the value was. A message variable holds a message id, and a step that writes it again makes a
     new message, so a variable can have several versions of its message. */
  var CUST = function (p) { return CUSTOMERS[p.cust][0]; };
  // [scope P or L, name, type, value or how to make it, is a message]
  var LEAVES = {
    "1_OrderIn": [
      [["P", "channel", "String", "shop-de"], ["P", "orderIn", "Message", null, true], ["P", "status", "String", "received"]],
      [["P", "customerNo", "String", CUST], ["P", "positions", "Integer", "3"], ["P", "totalGross", "Decimal", "433.76"], ["P", "hold", "Boolean", "false"], ["P", "orderIn", "Message", null, true], ["P", "status", "String", "valid"]],
      [["P", "orderXml", "Message", null, true], ["P", "status", "String", "mapped"]],
      [["P", "idocOut", "Message", null, true], ["P", "plant", "String", "HB01"], ["P", "targetSystem", "String", "SAP_PRD"]],
      [["L", "httpStatus", "Integer", "200"], ["P", "sapDocNum", "String", function (p) { return "0000000000" + p.key.split("-").pop(); }], ["P", "status", "String", "sent"]],
      [["P", "status", "String", "confirmed"]],
    ],
    "1_Desadv": [
      [["P", "fileName", "String", "DESADV_20261130_1412.edi"], ["P", "desadvIn", "Message", null, true], ["P", "status", "String", "received"]],
      [["P", "interchange", "String", "DES0048213"], ["P", "messages", "Integer", "1"], ["P", "status", "String", "parsed"]],
      [["P", "shipment", "Message", null, true], ["P", "packages", "Integer", "2"], ["P", "status", "String", "mapped"]],
      [["P", "wmsId", "String", function (p) { return "SHP-" + p.key.slice(-5); }], ["P", "status", "String", "booked"]],
      [["P", "status", "String", "notified"]],
    ],
  };
  LEAVES["2_Count"] = (function () {
    var out = [[["P", "countList", "Message", null, true], ["P", "zones", "Integer", "12"], ["P", "checked", "Integer", "0"], ["P", "differences", "Integer", "0"], ["P", "status", "String", "counting"]]], sum = 0, diffs = 0;
    ZONES.forEach(function (z, k) {
      sum += counted(k); if (inSap(k) !== counted(k)) diffs++;
      out.push([["P", "zone", "String", z], ["L", "countQty", "Integer", String(counted(k))]]);
      out.push([["L", "sapQty", "Integer", String(inSap(k))], ["L", "delta", "Integer", String(counted(k) - inSap(k))]]);
      out.push([["P", "checked", "Integer", String(sum)], ["P", "differences", "Integer", String(diffs)]]);
    });
    out.push([["P", "report", "Message", null, true], ["P", "status", "String", "reported"]]);
    return out;
  })();
  var ENTERS = { "1_OrderIn": { 4: [["L", "attempt", "Integer", "1"], ["L", "endpoint", "String", "https://sap-pi.tidewater.example:50000/idoc"]] } };
  function put(p, e, scope, key, type, value, ref) {
    var was = p.vars[key], ver = ref ? (was ? was.ver + 1 : 0) : 0;
    if (typeof value === "function") value = value(p);
    if (ref) value = "msg:" + p.id + ":" + key + "@" + ver;
    if (was && !ref && was.value === value) return;
    p.vars[key] = { scope: scope, key: key, type: type, value: value, ref: !!ref, ver: ver };
    (e.vars = e.vars || []).push({ scope: scope, key: key, type: type, value: value, ref: !!ref, ver: ver, was: was ? was.value : null });
  }
  function apply(p, e, list) { (list || []).forEach(function (x) { put(p, e, x[0], x[1], x[2], x[3], x[4]); }); }

  /* ---------- a world: one server ---------- */
  function world(cfg) {
    var prod = cfg.id === "prod";
    var W = { id: cfg.id, name: cfg.name, short: cfg.short, host: cfg.host, node: cfg.node, down: false, procs: [], byId: {}, scenarios: [], nextPid: cfg.pid, syncedAt: simNow - cfg.syncAgo, syncEvery: 5 * MIN, calls: 0 };

    defs(prod).forEach(function (d) {
      var off = !!d.inactive || (cfg.off || []).indexOf(d.id) >= 0;
      var sc = { id: d.id, name: d.name, group: d.group, desc: d.desc, version: d.version, active: !off,
        deployedAt: simNow - (3 + Math.floor(rnd() * 40)) * 24 * HOUR - 5 * HOUR, deployedBy: pick(["m.keller", "a.gruessung", "j.brandt"]),
        models: d.models.map(function (m) {
          var per = prod ? m[3] : m[3] * (cfg.slow || 4);
          return { id: m[0], name: m[1], manualRestart: m[2], per: per, acc: rnd() * per, keyName: m[4], seq: m[5], fmt: m[6],
            steps: m[7].map(function (s) { return { name: s[0], ms: s[1], ch: s[2], msg: s[3], says: s[4] || [], loop: s[5] || null }; }),
            base: { runs: Math.floor(rnd() * 30000) + (m[3] ? 4000 : 14), last: m[3] ? null : simNow - 11 * HOUR } };
        }),
        channels: d.channels.map(function (c) { return { ref: c[0], name: c[1], type: c[2], inbound: c[3], state: off ? 2 : 1, lastError: "", lastErrorAt: null, since: simNow - 9 * 24 * HOUR, processed: Math.floor(rnd() * 90000) + 4000, failed: Math.floor(rnd() * 30), node: cfg.node }; }),
        timers: d.timers.map(function (t) { return { id: t[0], name: t[1], owner: t[2], text: t[3], paused: false, suspended: off }; }),
        base: { aborted: Math.floor(rnd() * 14) }, landscape: [] };
      W.scenarios.push(sc);
    });

    function scn(id) { return W.scenarios.filter(function (s) { return s.id === id; })[0]; }
    function mdl(sc, id) { return sc.models.filter(function (m) { return m.id === id; })[0]; }
    function chan(sc, ref) { return sc.channels.filter(function (c) { return c.ref === ref; })[0]; }
    W.scn = scn; W.chan = chan; W.mdl = function (scId, id) { return mdl(scn(scId), id); };

    function ev(p, t, type, source, action, step, info, vars) {
      var e = { order: p.trace.length + 1, date: t, type: type, source: source, action: action, activity: step === null ? 0 : (step + 1) * 10, step: step, info: info, depth: 0, token: "T1", vars: vars || null };
      p.trace.push(e);
      return e;
    }

    function said(s) { return s.name + (s.loop ? ", zone " + s.loop : ""); }
    function spawn(sc, m, t) {
      var p = { id: String(W.nextPid++), node: W.node, sc: sc.id, model: m.id, name: m.name, keyName: m.keyName, key: m.fmt(m.seq++), state: 18, start: t, end: null, step: 0,
        enter: [t], dur: m.steps.map(function (s) { return Math.round(s.ms * (0.6 + rnd() * 0.9)); }), fail: null, was: null, restarts: 0, restartAt: null, restarted: false, rev: 1, trace: [], vars: {}, poison: null, fixed: false, by: null, cust: Math.floor(rnd() * CUSTOMERS.length) };
      ev(p, t, 0, 2, 2, null, "Process created by " + (m.steps[0].ch ? "channel " + m.steps[0].ch : "a timer"));
      put(p, ev(p, t + 1, 0, 2, 30, null, "Business key set"), "P", m.keyName, "String", p.key);
      ev(p, t + 2, 0, 2, 18, null, "Execution started on " + W.node);
      apply(p, ev(p, t + 3, 0, 2, 4, 0, "Entered " + said(m.steps[0])), (ENTERS[m.id] || {})[0]);
      W.procs.unshift(p); W.byId[p.id] = p;
      return p;
    }

    function fail(p, kind, at) {
      var f = FAIL[kind];
      p.state = 10; p.fail = { kind: kind, step: p.step, at: at, info: f.info, detail: f.detail, source: f.source }; p.rev++;
      if (kind === "http503") {
        var en = p.enter[p.step];
        put(p, ev(p, en + 2100, 1, 4, 13, p.step, "HTTP 503, trying again"), "L", "attempt", "Integer", "2");
        put(p, ev(p, en + 4200, 1, 4, 13, p.step, "HTTP 503, trying a last time"), "L", "attempt", "Integer", "3");
      }
      var e = ev(p, at, 2, f.source, 22, p.step, f.info);
      if (kind === "http503") { put(p, e, "L", "httpStatus", "Integer", "503"); put(p, e, "P", "sapResponse", "Message", null, true); }
      if (kind === "parse") { put(p, e, "L", "segmentCount", "Integer", "16"); put(p, e, "L", "interchange", "String", "DES0048213"); }
      if (kind === "lookup") put(p, e, "L", "carrierCode", "String", "DPX");
      if (kind === "locked") put(p, e, "L", "sapError", "String", "E M3 023");
      ev(p, at + 1, 1, 2, 10, p.step, "Token T1 waits for manual recovery");
    }

    // Walk one process up to `t`. `hist` builds history: channels as they were, nothing fails unless poisoned.
    function advance(p, t, hist) {
      var sc = scn(p.sc), m = mdl(sc, p.model);
      while (p.state === 18) {
        var s = m.steps[p.step], enter = p.enter[p.step];
        if (p.poison && p.poison.step === p.step && !p.fixed) {
          if (t < enter + p.poison.after) break;
          fail(p, p.poison.kind, enter + p.poison.after);
          break;
        }
        var ch = s.ch ? chan(sc, s.ch) : null;
        if (!hist && ch && !ch.inbound && ch.state !== 1) {
          if (t < enter + 180) break;
          ch.failed++;
          fail(p, "stopped", enter + 180);
          break;
        }
        var due = enter + p.dur[p.step];
        if (t < due) break;
        s.says.forEach(function (line, i) { ev(p, enter + Math.round(p.dur[p.step] * (i + 1) / (s.says.length + 1)), 0, line[0], 13, p.step, line[1]); });
        var left = ev(p, due, 0, 2, 5, p.step, "Left " + said(s) + " after " + (due - enter) + " ms");
        if (LEAVES[m.id]) apply(p, left, LEAVES[m.id][p.step]);
        else { if (s.msg) put(p, left, "P", s.msg, "Message", null, true); put(p, left, "P", "lastStep", "String", s.name); }
        if (ch && !hist) ch.processed++;
        if (p.step === m.steps.length - 1) {
          p.state = 3; p.end = due; p.rev++;
          ev(p, due + 1, 0, 2, 3, null, "Process finished");
          break;
        }
        p.step++; p.enter[p.step] = due; p.rev++;
        apply(p, ev(p, due + 1, 0, 2, 4, p.step, "Entered " + said(m.steps[p.step])), (ENTERS[m.id] || {})[p.step]);
      }
    }

    /* ---------- history: the last hours, as the server would hold them ---------- */
    W.scenarios.forEach(function (sc) {
      sc.models.forEach(function (m) {
        if (!m.per || !sc.active) return;
        var n = Math.min(40, Math.round(90 * MIN / m.per)), times = [];
        for (var i = 0; i < n; i++) times.push(simNow - 25e3 - Math.floor(Math.pow(rnd(), 1.7) * 150 * MIN));
        times.sort(function (a, b) { return a - b; }).forEach(function (t) { var p = spawn(sc, m, t); advance(p, t + 10 * MIN, true); });
      });
    });

    if (prod) {
      var ord = scn("ORDERS"), orderIn = mdl(ord, "1_OrderIn"), change = mdl(ord, "2_OrderChange"), sap = chan(ord, "SAP_PI_OUT");
      // SAP PI went away at -6:40. Five orders got a 503, then the channel stopped itself. Every process of the
      // scenario that reaches the channel since then waits: new orders, and order changes too.
      var t503 = simNow - 6 * MIN - 40e3;
      for (var k = 0; k < 5; k++) {
        var p5 = spawn(ord, orderIn, t503 + k * 14e3);
        p5.poison = { step: 4, kind: "http503", after: 6400 }; p5.cust = k % CUSTOMERS.length;
        advance(p5, simNow, true);
        p5.poison = null;
      }
      W.hero = W.procs.filter(function (p) { return p.fail && p.fail.kind === "http503"; }).slice(-1)[0];
      W.hero.cust = 0;
      sap.state = 2; sap.since = t503 + 4 * 14e3 + 6500; sap.lastError = "Stopped after 5 failed deliveries in a row: HTTP 503 from sap-pi.tidewater.example:50000"; sap.lastErrorAt = sap.since; sap.failed += 5;
      for (var t = sap.since + 9e3; t < simNow - 4e3; t += 52e3 + Math.floor(rnd() * 30e3)) advance(spawn(ord, orderIn, t), simNow, false);
      advance(spawn(ord, change, sap.since + 71e3), simNow, false);
      advance(spawn(ord, change, sap.since + 4 * MIN), simNow, false);

      var ship = scn("SHIPPING");
      var bad = spawn(ship, mdl(ship, "1_Desadv"), simNow - 38 * MIN);
      bad.key = "LS-7730491"; bad.poison = { step: 1, kind: "parse", after: 320 };
      advance(bad, simNow, true);
      W.parse = bad;

      var lk = spawn(ship, mdl(ship, "2_Track"), simNow - 71 * MIN);
      lk.poison = { step: 1, kind: "lookup", after: 90 };
      advance(lk, simNow, true);

      var inv = scn("INVOICING");
      var ab = spawn(inv, mdl(inv, "1_Invoice"), simNow - 52 * MIN);
      ab.poison = { step: 3, kind: "http503", after: 99e9 };
      advance(ab, ab.start + 4e3, true);
      ab.poison = null; ab.state = 9; ab.end = ab.start + 9 * MIN; ab.by = "j.brandt"; ab.rev++;
      ev(ab, ab.end, 1, 2, 9, ab.step, "Aborted by j.brandt: duplicate of RE-2026114377");

      var stock = scn("STOCK");
      var cnt = spawn(stock, mdl(stock, "2_Count"), simNow - 9 * MIN);
      cnt.poison = { step: 20, kind: "locked", after: 2600 };
      advance(cnt, simNow, true);
      W.long = cnt;
      // And one count under way, so a long process can be watched running from the first moment.
      W.counting = spawn(stock, mdl(stock, "2_Count"), simNow - 19e3);
      advance(W.counting, simNow, false);
      var held = spawn(stock, mdl(stock, "1_Stock"), simNow - 18 * MIN);
      advance(held, held.start + 1500, true);
      held.state = 2; held.rev++; ev(held, held.start + 1600, 1, 2, 13, held.step, "Paused by m.keller");

      W.procs.sort(function (a, b) { return b.start - a.start; });

      ord.landscape = [
        { ref: "LS_SAP_PI", name: "SAP PI", type: "HTTP connection", desc: "Where the scenario's IDocs go. Order inbound and Order change both deliver through it.", values: [
          { id: "host", label: "Host", type: 0, value: "sap-pi.tidewater.example", group: "Connection", desc: "" },
          { id: "port", label: "Port", type: 1, value: "50000", group: "Connection", desc: "" },
          { id: "protocol", label: "Protocol", type: 2, value: "https", options: [["HTTPS", "https"], ["HTTP", "http"]], group: "Connection", desc: "" },
          { id: "path", label: "Path", type: 0, value: "/idoc", group: "Connection", desc: "" },
          { id: "user", label: "User", type: 0, value: "ORCH_PRD", group: "Sign-in", desc: "" },
          { id: "password", label: "Password", type: 0, value: "••••••••••••", encrypted: true, group: "Sign-in", desc: "Stored encrypted. Orchestra never sends it back." },
          { id: "connectTimeout", label: "Connect timeout", type: 1, value: "2000", unit: "ms", group: "Delivery", desc: "" },
          { id: "readTimeout", label: "Read timeout", type: 1, value: "6000", unit: "ms", group: "Delivery", desc: "" },
          { id: "retries", label: "Attempts", type: 1, value: "3", group: "Delivery", desc: "A delivery that fails this often is given up, and the process waits for recovery." },
          { id: "stopAfter", label: "Stop the channel after", type: 1, value: "5", unit: "failed deliveries in a row", group: "Delivery", desc: "" },
          { id: "system", label: "SAP system", type: 0, value: "PRD / 100", disabled: true, group: "Connection", desc: "Set by the deployment." },
        ], history: [
          { tag: "v14", by: "m.keller", at: simNow - 2 * 24 * HOUR - 3 * HOUR, changes: [["Read timeout", "4000", "6000"]] },
          { tag: "v13", by: "a.gruessung", at: simNow - 16 * 24 * HOUR, changes: [["Attempts", "2", "3"], ["Stop the channel after", "10", "5"]] },
          { tag: "v12", by: "m.keller", at: simNow - 41 * 24 * HOUR, changes: [["Host", "sap-pi-old.tidewater.example", "sap-pi.tidewater.example"]] },
        ] },
        { ref: "LS_SHOP_API", name: "Shop API", type: "REST connection", desc: "Orders and changes come from here, order states go back.", values: [
          { id: "base", label: "Base address", type: 0, value: "https://shop.tidewater.example/api/v3", group: "Connection", desc: "" },
          { id: "key", label: "API key", type: 0, value: "••••••••••••••••••••", encrypted: true, group: "Sign-in", desc: "" },
          { id: "timeout", label: "Timeout", type: 1, value: "5000", unit: "ms", group: "Delivery", desc: "" },
        ], history: [{ tag: "v3", by: "j.brandt", at: simNow - 60 * 24 * HOUR, changes: [["Base address", "…/api/v2", "…/api/v3"]] }] },
        { ref: "LS_ORDER_RULES", name: "Order rules", type: "Parameters", desc: "Limits and defaults the scenario's mappings read.", values: [
          { id: "maxPos", label: "Most positions in an order", type: 1, value: "250", group: "Checks", desc: "" },
          { id: "holdOver", label: "Hold orders over", type: 1, value: "25000", unit: "EUR", group: "Checks", desc: "" },
          { id: "plant", label: "Plant when the ZIP is unknown", type: 0, value: "HB01", group: "Routing", desc: "" },
          { id: "mode", label: "Unknown customer", type: 2, value: "hold", options: [["Hold the order", "hold"], ["Create the customer", "create"], ["Refuse", "refuse"]], group: "Checks", desc: "" },
        ], history: [] },
      ];
    } else {
      W.procs.sort(function (a, b) { return b.start - a.start; });
      W.hero = null;
    }
    // Every scenario has a landscape. The ones not written out above get an entry for each of their channels.
    W.scenarios.forEach(function (sc) {
      if (sc.landscape.length) return;
      sc.landscape = sc.channels.map(function (c) {
        return { ref: "LS_" + c.ref, name: c.name, type: c.type + " connection", desc: "Where " + sc.name + (c.inbound ? " takes input." : " delivers."), history: [], values: [
          { id: "host", label: c.type === "SFTP" ? "Host" : "Address", type: 0, value: c.ref.toLowerCase().replace(/_/g, "-") + ".tidewater.example", group: "Connection", desc: "" },
          { id: "port", label: "Port", type: 1, value: c.type === "SFTP" ? "22" : c.type === "JMS" ? "61616" : c.type === "SMTP" ? "587" : "443", group: "Connection", desc: "" },
          { id: "user", label: "User", type: 0, value: "orchestra", group: "Sign-in", desc: "" },
          { id: "password", label: "Password", type: 0, value: "••••••••••••", encrypted: true, group: "Sign-in", desc: "Stored encrypted. Orchestra never sends it back." },
          { id: "timeout", label: "Timeout", type: 1, value: "5000", unit: "ms", group: "Delivery", desc: "" },
        ] };
      });
    });

    /* ---------- the server itself ---------- */
    W.info = { version: "5.0.0.0", releaseDate: "2026-09-18", os: "Windows Server 2022", java: "17.0.13", appServer: "Orchestra Runtime", started: simNow - (prod ? 41 * 24 * HOUR + 7 * HOUR : 2 * 24 * HOUR), processors: prod ? 16 : 4, jvmMax: (prod ? 24 : 8) * 1024, jvmUsed0: (prod ? 14.2 : 2.1) * 1024 };
    W.events = !prod ? [
      { id: 2210, date: simNow - 2 * HOUR, type: 0, source: 18, text: "Server started", node: cfg.node },
    ] : [
      { id: 88214, date: simNow - 6 * MIN + 30e3, type: 2, source: 3, text: "Channel SAP_PI_OUT stopped: 5 failed deliveries in a row", node: cfg.node, scenario: "ORDERS", element: "SAP_PI_OUT",
        ctx: { type: "emds.epi.decl.exceptions.TechnicalException", message: "HTTP 503 Service Unavailable", at: "POST https://sap-pi.tidewater.example:50000/idoc",
          stack: "emds.epi.decl.exceptions.TechnicalException: HTTP 503 Service Unavailable\n\tat channel SAP_PI_OUT (SAP IDoc over HTTP), delivery 5 of 5\n\tat process model 1_OrderIn, activity 50 \"Send order to SAP\"\nCaused by: java.io.IOException: Server returned HTTP response code: 503 for URL: https://sap-pi.tidewater.example:50000/idoc\n\tat java.base/sun.net.www.protocol.http.HttpURLConnection.getInputStream0(HttpURLConnection.java:2000)\n\tat java.base/sun.net.www.protocol.https.HttpsURLConnectionImpl.getInputStream(HttpsURLConnectionImpl.java:224)\n\t... 14 more" } },
      { id: 88209, date: simNow - 6 * MIN - 40e3, type: 1, source: 4, text: "Channel SAP_PI_OUT: delivery failed, HTTP 503 (1 of 5)", node: cfg.node, scenario: "ORDERS", element: "SAP_PI_OUT" },
      { id: 88190, date: simNow - 38 * MIN, type: 2, source: 9, text: "EDIFACT message not well formed: UNT says 17 segments, counted 16", node: cfg.node, scenario: "SHIPPING", element: "Parse EDIFACT",
        ctx: { type: "emds.epi.decl.exceptions.TechnicalException", message: "EDIFACT message 1 is not well formed", at: "interchange DES0048213, message 1",
          stack: "emds.epi.decl.exceptions.TechnicalException: EDIFACT message 1 is not well formed\n\tat mapping EDIFACT_READER, segment UNT+17+1\n\tat process model 1_Desadv, activity 20 \"Parse EDIFACT\"" } },
      { id: 88151, date: simNow - 71 * MIN, type: 1, source: 9, text: "Lookup table CARRIER_CODES has no entry for 'DPX'", node: cfg.node, scenario: "SHIPPING", element: "Map state" },
      { id: 88102, date: simNow - 3 * HOUR, type: 1, source: 15, text: "Message store at 78 % of its quota", node: cfg.node },
      { id: 88031, date: simNow - 7 * HOUR, type: 0, source: 15, text: "Housekeeping removed 41,220 processes older than 14 days", node: cfg.node },
      { id: 87990, date: simNow - 26 * HOUR, type: 0, source: 6, text: "User j.brandt signed in to the monitor", node: cfg.node },
    ];
    W.checks = [
      { id: "HC_WARN_PROCS", name: "Processes waiting for recovery", type: "DatabaseCheck", value: null, unit: "", warn: "5", err: "25", op: "greater", result: "ok", last: simNow - 14 * MIN, took: 41, solution: "Open the processes that wait, look at the step they stopped at, fix what it needs and recover them." },
      { id: "HC_DISK_DATA", name: "Free space on the data volume", type: "FileCheck", value: prod ? "14" : "61", unit: "%", warn: "20", err: "10", op: "less", result: prod ? "warning" : "ok", last: simNow - 14 * MIN, took: 8, solution: "Shorten how long finished processes are kept, or move the message store to a larger volume." },
      { id: "HC_DB_POOL", name: "Database connections in use", type: "DatabaseCheck", value: prod ? "38" : "6", unit: "of 120", warn: "90", err: "110", op: "greater", result: "ok", last: simNow - 14 * MIN, took: 12, solution: "" },
      { id: "HC_QUEUE_AGE", name: "Oldest entry in the process queue", type: "DatabaseCheck", value: "3", unit: "s", warn: "60", err: "600", op: "greater", result: "ok", last: simNow - 14 * MIN, took: 19, solution: "" },
      { id: "HC_MSG_STORE", name: "Message store against its quota", type: "DatabaseCheck", value: prod ? "78" : "12", unit: "%", warn: "75", err: "90", op: "greater", result: prod ? "warning" : "ok", last: simNow - 14 * MIN, took: 230, solution: "Housekeeping removes messages with their processes. Check how long each scenario keeps them." },
      { id: "HC_LOG_DIR", name: "Log folder is writable", type: "FileCheck", value: "yes", unit: "", warn: "", err: "no", op: "equal", result: "ok", last: simNow - 14 * MIN, took: 3, solution: "" },
    ];

    /* ---------- time ---------- */
    W.step = function (t) {
      W.scenarios.forEach(function (sc) {
        if (!sc.active) return;
        sc.models.forEach(function (m) {
          if (!m.per) return;
          m.acc += t - (W.lastStep || t);
          while (m.acc >= m.per) { m.acc -= m.per * (0.55 + rnd() * 0.9); spawn(sc, m, t); }
        });
      });
      for (var i = 0; i < W.procs.length; i++) if (W.procs[i].state === 18) advance(W.procs[i], t, false);
      if (t - W.syncedAt > W.syncEvery && !W.down) W.syncedAt = t;
      W.lastStep = t;
    };

    /* ---------- reads: each answers a copy, and throws while the server is away ---------- */
    function ask() { W.calls++; if (W.down) throw new Error("timed out after 10 s"); }
    function row(p) {
      var sc = scn(p.sc), m = mdl(sc, p.model);
      return { id: p.id, node: p.node, sc: p.sc, scName: sc.name, model: p.model, name: p.name, keyName: p.keyName, key: p.key, state: p.state, start: p.start, end: p.end, step: p.step, stepName: m.steps[p.step].name, loop: m.steps[p.step].loop, steps: m.steps.length,
        took: (p.end || simNow) - p.start, fail: p.fail ? { kind: p.fail.kind, step: p.fail.step, stepName: m.steps[p.fail.step].name, loop: m.steps[p.fail.step].loop, ch: m.steps[p.fail.step].ch, info: p.fail.info, detail: p.fail.detail, at: p.fail.at } : null, restarts: p.restarts, restartAt: p.restartAt, restarted: !!p.restarted, rev: p.rev, by: p.by, manualRestart: m.manualRestart };
    }
    function counters(sc) {
      var c = { running: 0, warning: 0, aborted: sc.base.aborted, paused: 0, finished: 0 };
      sc.models.forEach(function (m) { c.finished += m.base.runs; });
      W.procs.forEach(function (p) { if (p.sc !== sc.id) return; if (p.state === 18) c.running++; else if (p.state === 10) c.warning++; else if (p.state === 9) c.aborted++; else if (p.state === 2) c.paused++; else c.finished++; });
      return c;
    }

    W.read = {
      // getCumulatedInfo: one call, five counters a scenario. Cheap, so it is what the rail watches.
      cumulated: function () { ask(); var out = {}; W.scenarios.forEach(function (sc) { out[sc.id] = counters(sc); }); return out; },
      // getProcessInfosLazy(filterObject, dataFilter, size, start): filtered, sorted and cut on the server.
      // `scenarios` stands for one call a scenario (processScenario takes one); `model` is processModells.
      processes: function (f) {
        ask();
        var from = f.range ? simNow - f.range : 0, key = (f.key || "").toLowerCase();
        var all = W.procs.filter(function (p) {
          if (f.scenarios && f.scenarios.indexOf(p.sc) < 0) return false;
          if (f.model && p.model !== f.model) return false;
          if (f.states && f.states.length && f.states.indexOf(p.state) < 0) return false;
          if (p.start < from) return false;
          if (key && p.key.toLowerCase().indexOf(key) < 0) return false;
          return true;
        });
        // The server holds two weeks of finished processes, far more than this simulation walks. They show in the
        // count, which Orchestra then says is estimated, and not in the rows.
        var total = all.length, estimated = false, done = !f.states || !f.states.length || f.states.indexOf(3) >= 0;
        if (!key && done && (!f.range || f.range > 3 * HOUR)) {
          estimated = true;
          W.scenarios.forEach(function (sc) { if (f.scenarios && f.scenarios.indexOf(sc.id) < 0) return; sc.models.forEach(function (m) { if (!f.model || f.model === m.id) total += Math.round(m.base.runs * (f.range ? Math.min(1, f.range / (14 * 24 * HOUR)) : 1)); }); });
        }
        var by = { key: function (p) { return p.key; }, name: function (p) { return p.name; }, state: function (p) { return [10, 9, 18, 2, 3].indexOf(p.state); }, took: function (p) { return (p.end || simNow) - p.start; } }[f.sort];
        if (by) all = all.slice().sort(function (a, b) { var x = by(a), y = by(b); return (x < y ? -1 : x > y ? 1 : b.start - a.start) * (f.asc ? 1 : -1); });
        else if (f.asc) all = all.slice().reverse();
        return { data: all.slice(0, f.size).map(row), count: total, estimated: estimated, more: all.length > f.size };
      },
      process: function (id) { ask(); var p = W.byId[id]; return p ? row(p) : null; },
      // getProcessTokenInfo
      trace: function (id) { ask(); var p = W.byId[id]; return p ? p.trace.map(function (e) { return Object.assign({}, e); }) : []; },
      keyValues: function (text, scenarios) { ask(); var t = text.toLowerCase(), out = []; for (var i = 0; i < W.procs.length && out.length < 7; i++) { var p = W.procs[i]; if ((!scenarios || scenarios.indexOf(p.sc) >= 0) && p.key.toLowerCase().indexOf(t) >= 0) out.push({ key: p.key, keyName: p.keyName, id: p.id, state: p.state, scName: scn(p.sc).name, name: p.name }); } return out; },
      sameStep: function (id) { ask(); var p = W.byId[id]; if (!p || !p.fail) return []; return W.procs.filter(function (q) { return q.id !== p.id && q.sc === p.sc && q.model === p.model && q.state === 10 && q.fail && q.fail.step === p.fail.step; }).map(function (q) { return q.id; }); },
      // getProcessModellsForScenario with getProcessExecutionData: a scenario's models and how they ran.
      models: function (scId) {
        ask();
        return scn(scId).models.map(function (m) {
          var mine = W.procs.filter(function (p) { return p.sc === scId && p.model === m.id; }), ended = mine.filter(function (p) { return p.end && p.state === 3; }), sum = 0, max = 0;
          ended.forEach(function (p) { sum += p.end - p.start; max = Math.max(max, p.end - p.start); });
          var typical = m.steps.reduce(function (n, s) { return n + s.ms; }, 0);
          return { id: m.id, name: m.name, manualRestart: m.manualRestart, keyName: m.keyName, steps: m.steps.length, runs: m.base.runs + mine.length, avg: ended.length ? sum / ended.length : typical, max: ended.length ? max : typical * 1.6, last: mine.length ? mine[0].start : m.base.last,
            running: mine.filter(function (p) { return p.state === 18; }).length, waiting: mine.filter(function (p) { return p.state === 10; }).length };
        });
      },
      // getAdapterInfo, one call a scenario
      channels: function (scenarios) { ask(); var out = []; W.scenarios.forEach(function (sc) { if (scenarios && scenarios.indexOf(sc.id) < 0) return; sc.channels.forEach(function (c) { var used = sc.models.filter(function (m) { return m.steps.some(function (s) { return s.ch === c.ref; }); }).map(function (m) { return m.name; }); out.push(Object.assign({ sc: sc.id, scName: sc.name, used: used }, c)); }); }); return out; },
      timers: function (scenarios) { ask(); var out = []; W.scenarios.forEach(function (sc) { if (scenarios && scenarios.indexOf(sc.id) < 0) return; sc.timers.forEach(function (t) { out.push(Object.assign({ sc: sc.id, scName: sc.name }, t)); }); }); return out; },
      server: function () { ask(); var up = simNow - W.info.started; return Object.assign({ upFor: up, jvmUsed: Math.round(W.info.jvmUsed0 + 600 * Math.sin(simNow / 9000)), calls: W.calls }, W.info); },
      events: function () { ask(); return W.events.slice(); },
      checks: function () { ask(); var waits = W.procs.filter(function (p) { return p.state === 10; }).length; return W.checks.map(function (c) { var o = Object.assign({}, c); if (c.id === "HC_WARN_PROCS") { o.value = String(waits); o.result = waits > 25 ? "error" : waits > 5 ? "warning" : "ok"; } return o; }); },
    };

    /* ---------- writes ---------- */
    function restartFrom(p, t, how) {
      p.was = p.fail; p.fail = null; p.state = 18; p.restarts++; p.restartAt = t; p.enter[p.step] = t; p.rev++;
      var e = ev(p, t, 0, 2, how === "skip" ? 12 : 11, p.step, how === "skip" ? "Step skipped by you" : how === "vars" ? "Recovered by you with changed variables" : "Recovered by you");
      if (p.vars.attempt) put(p, e, "L", "attempt", "Integer", "1");
    }
    W.write = {
      recover: function (ids, how) { var n = 0; ids.forEach(function (id) { var p = W.byId[id]; if (p && p.state === 10) { if (how === "vars") p.fixed = true; restartFrom(p, simNow, how); n++; } }); return n; },
      skip: function (id) { var p = W.byId[id]; if (!p || p.state !== 10) return 0; var m = W.mdl(p.sc, p.model); restartFrom(p, simNow, "skip"); p.fixed = true; if (p.step < m.steps.length - 1) { p.step++; p.enter[p.step] = simNow; apply(p, ev(p, simNow + 1, 0, 2, 4, p.step, "Entered " + m.steps[p.step].name), (ENTERS[m.id] || {})[p.step]); } return 1; },
      restart: function (ids) { var n = 0; ids.forEach(function (id) { var p = W.byId[id]; if (!p || p.state === 18) return; var sc = scn(p.sc), q = spawn(sc, mdl(sc, p.model), simNow); q.key = p.key; q.cust = p.cust; q.restarted = true; ev(q, simNow + 4, 0, 2, 26, null, "Restarted by you from process " + p.id); n++; }); return n; },
      abort: function (ids) { var n = 0; ids.forEach(function (id) { var p = W.byId[id]; if (p && (p.state === 18 || p.state === 10 || p.state === 2)) { p.state = 9; p.end = simNow; p.by = "you"; p.rev++; ev(p, simNow, 1, 2, 9, p.step, "Aborted by you"); n++; } }); return n; },
      remove: function (ids) { var n = 0; ids.forEach(function (id) { var p = W.byId[id]; if (p) { W.procs.splice(W.procs.indexOf(p), 1); delete W.byId[id]; n++; } }); return n; },
      channel: function (scId, ref, what) { var c = chan(scn(scId), ref); if (what === "start") { c.state = 1; c.since = simNow; } else if (what === "stop") { c.state = 2; c.since = simNow; } else { c.lastError = ""; c.lastErrorAt = null; c.failed = 0; c.processed = 0; } },
      scenario: function (scId, active) { var sc = scn(scId); sc.active = active; sc.channels.forEach(function (c) { c.state = active ? 1 : 2; c.since = simNow; }); sc.timers.forEach(function (t) { t.suspended = !active; }); },
      timer: function (scId, id, paused) { scn(scId).timers.forEach(function (t) { if (t.id === id) t.paused = paused; }); },
      landscape: function (scId, ref, changes) { var e = scn(scId).landscape.filter(function (x) { return x.ref === ref; })[0]; var list = []; e.values.forEach(function (v) { if (v.id in changes && changes[v.id] !== v.value) { list.push([v.label, v.encrypted ? "••••" : v.value, v.encrypted ? "•••• (new)" : changes[v.id]]); v.value = v.encrypted ? "••••••••••••" : changes[v.id]; } }); if (list.length) e.history.unshift({ tag: "v" + (parseInt((e.history[0] || { tag: "v0" }).tag.slice(1), 10) + 1), by: "you", at: simNow, changes: list }); },
      checks: function () { W.checks.forEach(function (c) { c.last = simNow; c.took = Math.round(c.took * (0.8 + rnd() * 0.5)); }); },
      dropEvents: function (ids) { W.events = W.events.filter(function (e) { return ids.indexOf(e.id) < 0; }); },
    };
    return W;
  }

  /* ---------- messages: what getMessageData answers, built for the process asked about ---------- */
  function utf8(text) { return new TextEncoder().encode(text); }
  function latin1(text) { var b = new Uint8Array(text.length); for (var i = 0; i < text.length; i++) b[i] = text.charCodeAt(i) & 0xff; return b; }
  function b64(bytes) { var s = ""; for (var i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]); return btoa(s); }
  function pad2(n) { return (n < 10 ? "0" : "") + n; }
  function iso(t) { var d = new Date(t); return d.getFullYear() + "-" + pad2(d.getMonth() + 1) + "-" + pad2(d.getDate()) + "T" + pad2(d.getHours()) + ":" + pad2(d.getMinutes()) + ":" + pad2(d.getSeconds()) + "+01:00"; }

  var LINES = [[10, "TW-4410-B", "Pallet strap 25 mm, 50 m", 12, "PCE", 18.4], [20, "TW-0931", "Edge protector, cardboard", 400, "PCE", 0.21], [30, "TW-7002-K", "Stretch film 23 µm", 6, "ROL", 9.95]];
  var gzBody = null;

  function pdfBytes(no) {
    // Enough of a PDF to be one by its first bytes; the mockup draws its page itself.
    var body = "%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R >> endobj\n4 0 obj << /Length 96 >> stream\nBT /F1 18 Tf 56 770 Td (Auftragsbestaetigung AB-" + no + ") Tj ET\nendstream endobj\n";
    for (var i = 0; i < 9; i++) body += "% Tidewater Logistik GmbH, Hafenstrasse 12, 28217 Bremen, order confirmation, page 1 of 1, line " + i + "\n";
    return latin1(body + "trailer << /Root 1 0 R >>\n%%EOF\n");
  }

  var BUILD = {
    orderIn: function (p, ver) {
      // As the shop sent it: quantities as text, the country in lower case. The validation step writes it again, cleaned,
      // with what it found.
      var c = CUSTOMERS[p.cust], net = 364.5, raw = !ver;
      var o = { orderId: p.key, placedAt: iso(p.start - 2000), channel: "shop-de", customer: { number: c[0], name: c[1], vatId: "DE811907980" }, deliverTo: { street: c[2], zip: c[3], city: c[4], country: raw ? "de" : "DE" }, currency: "EUR",
        lines: LINES.map(function (l) { return { pos: l[0], sku: l[1], name: l[2], qty: raw ? String(l[3]) : l[3], unit: l[4], net: l[5] }; }), total: { net: net, tax: 69.26, gross: 433.76 }, note: "Bitte vor 12 Uhr anliefern." };
      if (!raw) o.validated = { customerKnown: true, hold: false, positions: 3 };
      return { format: "JSON", contentType: "application/json", encoding: "UTF-8", bytes: utf8(JSON.stringify(o, null, 2)) };
    },
    orderXml: function (p) {
      var c = CUSTOMERS[p.cust], no = p.key.split("-").pop();
      var x = ['<?xml version="1.0" encoding="UTF-8"?>', '<ORDER xmlns="http://www.opentrans.org/XMLSchema/2.1" xmlns:bmecat="http://www.bmecat.org/bmecat/2005" version="2.1" type="standard">', "  <ORDER_HEADER>", "    <CONTROL_INFO>", "      <GENERATOR_INFO>Orchestra ORDER_JSON_TO_OPENTRANS</GENERATOR_INFO>", "      <GENERATION_DATE>" + iso(p.start) + "</GENERATION_DATE>", "    </CONTROL_INFO>", "    <ORDER_INFO>", "      <ORDER_ID>" + p.key + "</ORDER_ID>", "      <ORDER_DATE>" + iso(p.start - 2000) + "</ORDER_DATE>", "      <PARTIES>", "        <PARTY>", '          <bmecat:PARTY_ID type="customer_specific">' + c[0] + "</bmecat:PARTY_ID>", "          <PARTY_ROLE>buyer</PARTY_ROLE>", "          <ADDRESS>", "            <bmecat:NAME>" + c[1].replace("&", "&amp;") + "</bmecat:NAME>", "            <bmecat:STREET>" + c[2] + "</bmecat:STREET>", "            <bmecat:ZIP>" + c[3] + "</bmecat:ZIP>", "            <bmecat:CITY>" + c[4] + "</bmecat:CITY>", "            <bmecat:COUNTRY_CODED>DE</bmecat:COUNTRY_CODED>", "          </ADDRESS>", "        </PARTY>", "        <PARTY>", '          <bmecat:PARTY_ID type="gln">4399901000003</bmecat:PARTY_ID>', "          <PARTY_ROLE>supplier</PARTY_ROLE>", "        </PARTY>", "      </PARTIES>", "      <bmecat:CURRENCY>EUR</bmecat:CURRENCY>", "      <REMARKS type=\"delivery\">Bitte vor 12 Uhr anliefern.</REMARKS>", "      <HEADER_UDX>", '        <UDX.TIDEWATER.CONFIRMATION filename="AB-' + no + '.pdf" encoding="base64">' + b64(pdfBytes(no)) + "</UDX.TIDEWATER.CONFIRMATION>", "      </HEADER_UDX>", "    </ORDER_INFO>", "  </ORDER_HEADER>", "  <ORDER_ITEM_LIST>"];
      LINES.forEach(function (l) {
        x.push("    <ORDER_ITEM>", "      <LINE_ITEM_ID>" + l[0] + "</LINE_ITEM_ID>", "      <PRODUCT_ID>", '        <bmecat:SUPPLIER_PID type="supplier_specific">' + l[1] + "</bmecat:SUPPLIER_PID>", "        <bmecat:DESCRIPTION_SHORT>" + l[2] + "</bmecat:DESCRIPTION_SHORT>", "      </PRODUCT_ID>", "      <QUANTITY>" + l[3] + "</QUANTITY>", "      <bmecat:ORDER_UNIT>" + l[4] + "</bmecat:ORDER_UNIT>", "      <PRODUCT_PRICE_FIX>", "        <bmecat:PRICE_AMOUNT>" + l[5].toFixed(2) + "</bmecat:PRICE_AMOUNT>", "      </PRODUCT_PRICE_FIX>", "      <PRICE_LINE_AMOUNT>" + (l[3] * l[5]).toFixed(2) + "</PRICE_LINE_AMOUNT>", "    </ORDER_ITEM>");
      });
      x.push("  </ORDER_ITEM_LIST>", "  <ORDER_SUMMARY>", "    <TOTAL_ITEM_NUM>3</TOTAL_ITEM_NUM>", "    <TOTAL_AMOUNT>364.50</TOTAL_AMOUNT>", "  </ORDER_SUMMARY>", "</ORDER>", "");
      return { format: "XML", contentType: "text/xml", encoding: "UTF-8", bytes: utf8(x.join("\n")) };
    },
    idocOut: function (p) {
      var c = CUSTOMERS[p.cust], no = p.key.split("-").pop();
      var x = '<?xml version="1.0" encoding="UTF-8"?><ORDERS05><IDOC BEGIN="1"><EDI_DC40 SEGMENT="1"><TABNAM>EDI_DC40</TABNAM><MANDT>100</MANDT><DOCNUM>0000000000' + no + "</DOCNUM><IDOCTYP>ORDERS05</IDOCTYP><MESTYP>ORDERS</MESTYP><SNDPOR>ORCH_PRD</SNDPOR><SNDPRT>LS</SNDPRT><SNDPRN>ORCHESTRA</SNDPRN><RCVPOR>SAPPRD</RCVPOR><RCVPRT>LS</RCVPRT><RCVPRN>PRDCLNT100</RCVPRN></EDI_DC40>" +
        '<E1EDK01 SEGMENT="1"><CURCY>EUR</CURCY><BSART>ZSHP</BSART><BELNR>' + p.key + '</BELNR></E1EDK01><E1EDK14 SEGMENT="1"><QUALF>012</QUALF><ORGID>ZSHP</ORGID></E1EDK14><E1EDK03 SEGMENT="1"><IDDAT>012</IDDAT><DATUM>' + iso(p.start).slice(0, 10).replace(/-/g, "") + '</DATUM></E1EDK03><E1EDKA1 SEGMENT="1"><PARVW>AG</PARVW><PARTN>' + c[0].replace("C-", "0000") + "</PARTN><NAME1>" + c[1].replace("&", "&amp;") + "</NAME1><STRAS>" + c[2] + "</STRAS><PSTLZ>" + c[3] + "</PSTLZ><ORT01>" + c[4] + "</ORT01><LAND1>DE</LAND1></E1EDKA1>" +
        LINES.map(function (l) { return '<E1EDP01 SEGMENT="1"><POSEX>' + ("00000" + l[0]).slice(-6) + "</POSEX><MENGE>" + l[3] + ".000</MENGE><MENEE>" + l[4] + "</MENEE><WERKS>HB01</WERKS><E1EDP19 SEGMENT=\"1\"><QUALF>002</QUALF><IDTNR>" + l[1] + "</IDTNR><KTEXT>" + l[2] + "</KTEXT></E1EDP19></E1EDP01>"; }).join("") +
        '<E1EDS01 SEGMENT="1"><SUMID>002</SUMID><SUMME>364.50</SUMME></E1EDS01></IDOC></ORDERS05>';
      return { format: "XML", contentType: "application/xml", encoding: "UTF-8", bytes: utf8(x) };
    },
    sapResponse: function () { return { format: "BIN", contentType: "application/octet-stream", encoding: "", bytes: gzBody || utf8("{}") }; },
    desadvIn: function (p) {
      var bad = p.poison && p.poison.kind === "parse" || p.was && p.was.kind === "parse" || p.fail && p.fail.kind === "parse";
      var seg = ["UNA:+.? ", "UNB+UNOC:3+4012345000009:14+4399901000003:14+261130:1412+DES0048213", "UNH+1+DESADV:D:96A:UN:EAN005", "BGM+351+" + p.key + "+9", "DTM+137:20261130:102", "DTM+11:20261201:102", "RFF+ON:ORD-2026-118611", "NAD+SU+4012345000009::9++Spedition Müller & Söhne+Industriestraße 4+Köln++50735+DE", "NAD+BY+4399901000003::9++Tidewater Logistik GmbH+Hafenstraße 12+Bremen++28217+DE", "NAD+DP+4399901000027::9++Tidewater Lager Süd+Am Güterbahnhof 9+Nürnberg++90441+DE", "CPS+1", "PAC+2++201", "LIN+1++4006381333931:EN", "QTY+12:240:PCE", "LIN+2++4006381333948:EN", "QTY+12:96:PCE", "CNT+2:2", "UNT+" + (bad ? 17 : 16) + "+1", "UNZ+1+DES0048213"];
      return { format: "BIN", contentType: "application/edifact", encoding: "", bytes: latin1(seg.join("'") + "'") };
    },
    shipment: function (p) {
      var o = { despatchNo: p.key, order: "ORD-2026-118611", carrier: { gln: "4012345000009", name: "Spedition Müller & Söhne" }, shipTo: { name: "Tidewater Lager Süd", street: "Am Güterbahnhof 9", zip: "90441", city: "Nürnberg" }, arrives: "2026-12-01", packages: 2, lines: [{ ean: "4006381333931", qty: 240, unit: "PCE" }, { ean: "4006381333948", qty: 96, unit: "PCE" }] };
      return { format: "JSON", contentType: "application/json", encoding: "UTF-8", bytes: utf8(JSON.stringify(o, null, 2)) };
    },
    countList: function (p) {
      var o = { run: p.key, date: iso(p.start).slice(0, 10), zones: ZONES.map(function (z, k) { return { zone: z, materials: 5, counted: counted(k) }; }) };
      return { format: "JSON", contentType: "application/json", encoding: "UTF-8", bytes: utf8(JSON.stringify(o, null, 2)) };
    },
    report: function (p) {
      var o = { run: p.key, zones: 12, differences: ZONES.map(function (z, k) { return { zone: z, counted: counted(k), sap: inSap(k) }; }).filter(function (x) { return x.counted !== x.sap; }) };
      return { format: "JSON", contentType: "application/json", encoding: "UTF-8", bytes: utf8(JSON.stringify(o, null, 2)) };
    },
    payload: function (p) {
      var o = {}; o[p.keyName] = p.key; o.receivedAt = iso(p.start); o.source = p.name; o.attributes = { tenant: "tidewater", region: "eu-central", priority: "normal" };
      return { format: "JSON", contentType: "application/json", encoding: "UTF-8", bytes: utf8(JSON.stringify(o, null, 2)) };
    },
  };

  // Every message a process set, in the order it set them: one for each time a message variable was written.
  function messages(W, id) {
    var p = W.byId[id]; if (!p) return [];
    var sc = W.scn(p.sc), m = W.mdl(p.sc, p.model), out = [], count = {};
    p.trace.forEach(function (e) {
      (e.vars || []).forEach(function (v) {
        if (!v.ref) return;
        count[v.key] = (count[v.key] || 0) + 1;
        out.push(Object.assign({ id: v.value, name: v.key, ver: v.ver, step: e.step === null ? "the start" : m.steps[e.step].name + (m.steps[e.step].loop ? " · " + m.steps[e.step].loop : ""), stepIdx: e.step === null ? 0 : e.step, at: e.date, scenario: sc.id, scName: sc.name, model: m.id, modelName: m.name, node: p.node }, (BUILD[v.key] || BUILD.payload)(p, v.ver)));
      });
    });
    out.forEach(function (x) { x.versions = count[x.name]; });
    return out;
  }

  // getLocalVariables: what a token and its process hold now.
  function variables(W, id) {
    var p = W.byId[id]; if (!p) return { process: [], local: [] };
    var sizes = {}; messages(W, id).forEach(function (m) { sizes[m.id] = m; });
    var all = Object.keys(p.vars).map(function (k) { var v = p.vars[k], m = sizes[v.value]; return { key: v.key, scope: v.scope, type: v.type, value: v.value, ref: v.ref, ver: v.ver, format: m ? m.format : null, size: m ? m.bytes.length : 0 }; });
    return { process: all.filter(function (v) { return v.scope === "P"; }), local: all.filter(function (v) { return v.scope === "L"; }) };
  }

  /* ---------- the two servers, and the clock ---------- */
  // A source is named as its reader named it in Settings › Sources. prod-01 has the story; the others are quiet.
  var worlds = {
    prod: world({ id: "prod", name: "prod-01", short: "prod-01", host: "orchestra-prod-01.tidewater.example", node: "prod-01", pid: 48211400, syncAgo: 2 * MIN + 10e3 }),
    stage: world({ id: "stage", name: "stage-01", short: "stage-01", host: "orchestra-stage-01.tidewater.example", node: "stage-01", pid: 9100200, syncAgo: 4 * MIN, slow: 4 }),
    dev1: world({ id: "dev1", name: "dev-01", short: "dev-01", host: "orchestra-dev-01.tidewater.example", node: "dev-01", pid: 310400, syncAgo: 1 * MIN, slow: 7, off: ["INVOICING", "PAYMENTS"] }),
    dev2: world({ id: "dev2", name: "dev-02", short: "dev-02", host: "orchestra-dev-02.tidewater.example", node: "dev-02", pid: 77100, syncAgo: 3 * MIN, slow: 9, off: ["MASTERDATA"] }),
  };
  var order = ["prod", "stage", "dev1", "dev2"];

  var last = Date.now();
  setInterval(function () {
    var now = Date.now(); simNow += now - last; last = now;
    order.forEach(function (id) { worlds[id].step(simNow); });
  }, 200);

  var ready = Promise.resolve();
  if (typeof CompressionStream === "function") {
    var body = JSON.stringify({ status: 503, error: "Service Unavailable", detail: "ICM: backend pool SAP_PI_PRD has no available server", node: "sap-pi-02", retryAfter: 30, requestId: "0A1F3C2298D14E7B", maintenance: { planned: false, since: "2026-11-30T14:26:02+01:00" } });
    ready = new Response(new Blob([utf8(body)]).stream().pipeThrough(new CompressionStream("gzip"))).arrayBuffer().then(function (buf) { gzBody = new Uint8Array(buf); }, function () {});
  }

  window.OC = {
    now: function () { return simNow; }, ready: ready, worlds: worlds, sources: order, SOURCES: SOURCES,
    world: function (id) { return worlds[id]; },
    messages: messages, variables: variables,
    ACTIONS: { 2: "Created", 3: "Finished", 4: "Entered", 5: "Left", 9: "Aborted", 10: "Needs recovery", 11: "Recovered", 12: "Skipped", 13: "Info", 18: "Started", 22: "Error", 26: "Restarted", 30: "Business key" },
  };
})();
