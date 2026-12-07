import { describe, expect, test } from "vitest";

import { answerXsd, type Checked, type Opened, type XsdCall, type XsdSessions } from "./xsd-answer";
import { fixture } from "./doc-fixture";
import { keptOf, type KeepAt } from "./xsd-kept";
import { bundledFiles, familyFiles } from "./xsd-fixture";
import { plain } from "./xsd-findings";
import { entryFor, rootSays } from "../tf/render/doc/doc-check.svelte";
import { ns } from "./xml-names";
import { XS } from "./xsd-xml";
import { sniffNamespace } from "./xsd-sniff";

const b = bundledFiles();
const BUNDLED = { byNs: b.byNs, texts: b.texts };
const OT = ns("www.opentrans.org/XMLSchema/2.1");
const PIN: KeepAt = { scope: '["gitea:t/ledger-api","gitea:t/ledger-api",null]', at: '["c1",null,null]' };
/** openTRANS where the orders name it, as `ledger-api` holds it. */
const FILES = familyFiles("opentrans-2.1", "schemas/opentrans/");
const ORDER_4711 = fixture("order-4711.xml");

type Open = Extract<XsdCall, { kind: "open" }>;

/** A worker's sessions, and every path the port was asked to read, in order. */
function worker(at: ReadonlyMap<string, string> = FILES) {
  const sessions: XsdSessions = new Map();
  /** The files as the pin reads them: changed by a test to stand for another commit. */
  const repo = { files: at };
  const read: string[] = [];
  let next = 0;
  /** Opens a session on `open` and answers what it needs, round after round, as the port does: the open's own answer. */
  const open = (call: Omit<Open, "kind">, away: (path: string) => string | null = () => null, elsewhere: (ns: string) => unknown[] = () => []) => {
    const id = ++next;
    const first = answerXsd(sessions, id, { kind: "open", ...call }, BUNDLED) as Opened;
    let a = first;
    const asked = new Set<string>();
    for (let i = 0; i < 10 && a.ok && a.need.length > 0; i += 1) {
      const ask = a.need.filter((p) => !asked.has(p));
      if (ask.length === 0) break;
      for (const p of ask) asked.add(p);
      const paths = ask.filter((p) => !p.startsWith("?"));
      read.push(...ask);
      const ns = ask.find((p) => p.startsWith("?elsewhere:"))?.slice("?elsewhere:".length);
      const index = ask.includes("?index") ? { declares: [...repo.files].map(([p, t]) => [p, sniffNamespace(t) ?? null] as [string, string | null]), catalogs: [], total: repo.files.size, read: repo.files.size } : undefined;
      a = answerXsd(sessions, id, {
        kind: "addFiles",
        files: paths.map((p) => ({ path: p, text: p.startsWith("@") ? away(p) : (repo.files.get(p) ?? null) })),
        ...(index !== undefined ? { index, paths: [...repo.files.keys()] } : {}),
        ...(ns !== undefined ? { elsewhere: { namespace: ns, list: elsewhere(ns) as never } } : {}),
      }, BUNDLED) as Opened;
    }
    return {
      id,
      first,
      check: (xml: string) => answerXsd(sessions, id, { kind: "check", xml }, BUNDLED) as Promise<Checked>,
      close: () => answerXsd(sessions, id, { kind: "close" }, BUNDLED),
    };
  };
  return { sessions, read, open, repo, kept: () => keptOf(sessions) };
}

/** The order's check as the XML view opens it: its schema as an entry beside it, lean, pinned to `keep`. */
const orderOpen = (xml: string, path: string, keep: KeepAt | null = PIN, pointed: Open["pointed"] = []): Omit<Open, "kind"> => {
  const e = entryFor(path, rootSays(xml)!)!;
  return { entry: e.path, text: e.text, paths: null, pointed, home: OT, lean: true, ...(keep !== null ? { keep } : {}) };
};
const verdict = (c: Checked) => (c.state === "checked" ? c.findings.map((f) => plain(f.words.text)) : c.state);

describe("a check's set kept whole (the schema session cache)", () => {
  test("any part of the key that differs misses, and the set is read", () => {
    const base = orderOpen(ORDER_4711, "orders/order-4711.xml");
    const pointed = [{ namespace: OT, location: "../schemas/opentrans/opentrans_2_1.xsd", to: { repo: "gitea:t/ledger-api", path: "schemas/opentrans/opentrans_2_1.xsd" } }];
    const variants: [string, Omit<Open, "kind">][] = [
      ["the repository", { ...base, keep: { ...PIN, scope: '["gitea:t/other",null]' } }],
      ["the commit", { ...base, keep: { ...PIN, at: '["c2",null,null]' } }],
      ["the working tree's stamp", { ...base, keep: { ...PIN, at: '["c1","c1","stamp-2"]' } }],
      ["the entry's folder", { ...base, entry: "elsewhere/.knobas-document-schema.xsd" }],
      ["the entry's text (another prefix)", { ...base, text: base.text.replace("<xs:import", '<xs:import xmlns:x="urn:x"') }],
      ["the namespace written bare", { ...base, home: "urn:other" }],
      ["lean or not", { ...base, lean: false }],
      ["a file pointed to", { ...base, pointed }],
      ["a download (its SHA-256)", { ...base, pointed: [{ namespace: OT, location: "x.xsd", to: { url: "https://schemas.example/x.xsd", sha256: "a".repeat(64), at: "2026-11-24" } }] as never }],
    ];
    for (const [what, call] of variants) {
      const w = worker();
      w.open(base).close();
      w.read.length = 0;
      w.open(call);
      expect(w.read.length, what).toBeGreaterThan(0);
    }
    // The bundled schemas changed: another version of them.
    const w = worker();
    w.open(base).close();
    w.read.length = 0;
    const sessions = w.sessions;
    const changed = { byNs: BUNDLED.byNs, texts: new Map([...BUNDLED.texts].map(([p, t]) => [p, `${t} `])) };
    const a = answerXsd(sessions, 99, { kind: "open", ...base }, changed) as Opened;
    expect(a.ok && a.need.length).toBeGreaterThan(0);
  });

  test("a new commit misses, reads the changed file, and drops the set kept for the commit before", async () => {
    const w = worker();
    const c1 = w.open(orderOpen(ORDER_4711, "orders/order-4711.xml"));
    const before = verdict(await c1.check(ORDER_4711));
    c1.close();
    // At c2 the order's header takes no ORDER_INFO: the check must say so, not answer from c1's set.
    const main = "schemas/opentrans/opentrans_2_1.xsd";
    w.repo.files = new Map([...FILES, [main, FILES.get(main)!.replace('<xsd:element ref="ORDER_INFO"/>', '<xsd:element ref="ORDER_INFO" minOccurs="0" maxOccurs="0"/>')]]);
    w.read.length = 0;
    const c2 = w.open(orderOpen(ORDER_4711, "orders/order-4711.xml", { ...PIN, at: '["c2",null,null]' }));
    expect(w.read).toContain(main);
    expect([...w.kept().values()].map((k) => k.at)).toEqual(['["c2",null,null]']);
    expect(verdict(await c2.check(ORDER_4711))).not.toEqual(before);
  });

  test("another repository's file that moved under the pin is asked again, and the set is read again, not served stale", async () => {
    // The order's schema is pointed to another repository's copy, read at its branch's tip.
    const away = "@repo/gitea%3At%2Fschemas/opentrans/opentrans_2_1.xsd";
    const pointed = [{ namespace: OT, location: "../schemas/opentrans/opentrans_2_1.xsd", to: { repo: "gitea:t/schemas", path: "opentrans/opentrans_2_1.xsd", name: "t/schemas" } }];
    const files = new Map([...FILES].map(([p, t]) => [p.replace("schemas/opentrans/", "@repo/gitea%3At%2Fschemas/opentrans/"), t]));
    let tip = files;
    const w = worker();
    const awayRead = (p: string) => tip.get(p) ?? null;
    const one = w.open(orderOpen(ORDER_4711, "orders/order-4711.xml", PIN, pointed), awayRead);
    const before = verdict(await one.check(ORDER_4711));
    expect(before).toHaveLength(5);
    one.close();
    expect([...w.kept().values()][0]?.verify).toContain(away);
    // Unmoved: asked again, alike, served whole.
    w.read.length = 0;
    const same = w.open(orderOpen(ORDER_4711, "orders/order-4711.xml", PIN, pointed), awayRead);
    expect(same.first.ok && same.first.need).toEqual([...w.kept().values()][0]!.verify);
    expect(w.read.filter((p) => !p.startsWith("@repo/"))).toEqual([]);
    expect(verdict(await same.check(ORDER_4711))).toHaveLength(5);
    same.close();
    // Moved: the order's type takes no ORDER_INFO now.
    tip = new Map(files);
    tip.set(away, files.get(away)!.replace('<xsd:element ref="ORDER_INFO"/>', '<xsd:element ref="ORDER_INFO" minOccurs="0" maxOccurs="0"/>'));
    w.read.length = 0;
    const moved = w.open(orderOpen(ORDER_4711, "orders/order-4711.xml", PIN, pointed), awayRead);
    expect(w.read).toContain(away);
    const after = verdict(await moved.check(ORDER_4711));
    expect(after).not.toEqual(before);
    moved.close();
    // The stale set went, and the set read again is the one kept: served whole, once its file answers as it does now.
    expect([...w.kept().values()].map((k) => k.base.texts.get(away))).toEqual([tip.get(away)]);
    w.read.length = 0;
    const next = w.open(orderOpen(ORDER_4711, "orders/order-4711.xml", PIN, pointed), awayRead);
    expect(next.first.ok && next.first.need).toEqual([...w.kept().values()][0]!.verify);
    expect(verdict(await next.check(ORDER_4711))).toEqual(after);
  });
});

describe("libxml2's compiled schema is kept by the set's files, never by their lengths", () => {
  test("a file changed to the same length is compiled again", async () => {
    const xs = `xmlns:xs="${XS}"`;
    const schema = (n: number) => `<xs:schema ${xs}><xs:element name="a"><xs:simpleType><xs:restriction base="xs:string"><xs:maxLength value="${n}"/></xs:restriction></xs:simpleType></xs:element></xs:schema>`;
    expect(schema(5).length).toBe(schema(3).length);
    const sessions: XsdSessions = new Map();
    const run = async (id: number, n: number) => {
      answerXsd(sessions, id, { kind: "open", entry: "a.xsd", text: schema(n), paths: null, pointed: [] }, BUNDLED);
      return (await answerXsd(sessions, id, { kind: "check", xml: "<a>abcd</a>" }, BUNDLED)) as Checked;
    };
    expect((await run(1, 5)).state === "checked" && (await run(1, 5))).toMatchObject({ total: 0 });
    const after = await run(2, 3);
    expect(after.state === "checked" && after.total).toBe(1);
  });
});
