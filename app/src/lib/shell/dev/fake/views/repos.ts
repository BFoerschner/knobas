/**
 * `?fake-ipc`: the repository page's reads (#838), the source view of a
 * repository, a branch and a commit, as `knobas-source-gitea` draws them:
 * a repository's *Branches* (the default first, `default` chip), the tree
 * a directory at a time (`files`, `files:<dir>`, `file:<path>`), *Commits*
 * (the default branch's latest; a branch's, what it carries over the default),
 * and a commit's *Diff*. A branch's whole view (#839, #840) as
 * `view/branch.rs` draws it: *Overview* (the open pull request, then *Base*,
 * *Ahead*, *Behind*, the last commit), *Commits*, the deferred *Diff* against
 * the default branch, and the toolbar's actions. A file carries a blob sha
 * (#883), so *Edit* (#845) opens under `?fake-ipc`.
 *
 * Answers no command of its own, so it sits below the feature glob:
 * `entity_view` is `entity.ts`'s, which asks {@link repoView} first. The files are prototype-6's `repoFiles` for
 * `payout-service` and its `genericFiles` for every other repository. A
 * divergence: the mock adapter draws no view for a repository at all.
 */
import { longInvoiceText } from "./messages";
import { keepSeed } from "../../fake-seed";
import { JAR_FILES, jarSize } from "../jar";
import { ASCII_AFTER, asciiArt } from "../../fake-ascii";
import type { BranchPull, DiffFile, PipeRun, PipeStep, RefusedWrite, SourceView, TreeEntry, ViewAction, ViewRow, WriteAsk } from "../../../../ipc/entity";
import { lineDiff } from "../../../../tf/diff/line-diff";
import { ago, agoStamp } from "../../../time";
import { CODE_FACTS, CORPUS, FAKE_IDENTITY, SYNCED_AT } from "../corpus";
import { fakePdf, HOSTILE_PDF, SCAN_PDF, SPEC_PDF, type FakePage } from "../../../../render/pdf-fixture";
import { DEEP_30_JSON, ITEMS_YAML, MODEL_31_JSON, ORDER_YAML, PETS_30_YAML, PETS_XML_YAML, SPLIT_31_YAML, bigSpec } from "../../../../render/openapi-fixture";
import { fakePage } from "../folder-render";
import { fakeXpath, nameAfterXpath } from "./xpath";

const RETRY_MAIN = `use std::time::Duration;

use crate::psp::errors::PspError;

pub const RETRY_DELAY: Duration = Duration::from_secs(60);

/// Sends the batch once more after a fixed delay.
pub async fn send_with_retry<F, Fut>(mut send: F) -> Result<(), PspError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<(), PspError>>,
{
    match send().await {
        Ok(()) => Ok(()),
        Err(_) => {
            tokio::time::sleep(RETRY_DELAY).await;
            send().await
        }
    }
}`;

const RETRY_A41 = `use std::time::Duration;
use rand::Rng;

use crate::psp::errors::PspError;

pub const BASE: Duration = Duration::from_secs(30);
pub const FACTOR: u32 = 2;
pub const MAX_ATTEMPTS: u32 = 10;
pub const JITTER: f64 = 0.2;

/// Delay before the given attempt, with jitter.
pub fn next_delay(attempt: u32) -> Duration {
    let mut rng = rand::thread_rng();
    let jitter = rng.gen_range(-JITTER..JITTER);
    let base = BASE * FACTOR.pow(attempt);
    base.mul_f64(1.0 + jitter)
}

pub fn is_transient(err: &PspError) -> bool {
    matches!(err, PspError::Http(503) | PspError::Code(ref c) if c == "TEMP_UNAVAILABLE")
}

pub async fn send_with_retry<F, Fut>(mut send: F) -> Result<(), PspError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<(), PspError>>,
{
    let mut attempt = 0;
    while attempt <= MAX_ATTEMPTS {
        match send().await {
            Ok(()) => return Ok(()),
            Err(e) if is_transient(&e) => {
                tokio::time::sleep(next_delay(attempt)).await;
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
    Err(PspError::GaveUp { attempts: attempt })
}`;

const RETRY_HEAD = RETRY_A41.replace("MAX_ATTEMPTS: u32 = 10", "MAX_ATTEMPTS: u32 = 5")
  .replace("JITTER: f64 = 0.2", "JITTER: f64 = 0.1")
  .replace("with jitter.", "with ±10 % jitter.");

const TEST_HEAD = `use payout_service::sepa::retry::{send_with_retry, MAX_ATTEMPTS};
use payout_service::psp::errors::PspError;
use std::sync::atomic::{AtomicU32, Ordering};

#[tokio::test(start_paused = true)]
async fn gives_up_after_max_attempts() {
    let attempts = AtomicU32::new(0);
    let result = send_with_retry(|| async {
        attempts.fetch_add(1, Ordering::SeqCst);
        Err(PspError::Http(503))
    })
    .await;
    assert!(result.is_err());
    assert_eq!(attempts.load(Ordering::SeqCst), MAX_ATTEMPTS);
}`;

/** `payout-service`'s README: GitHub-flavoured Markdown for the Markdown component (#2255). */
const PAYOUT_README = [
  "# payout-service",
  "",
  "![payout-service](docs/img/logo.png)",
  "",
  "Sends payout batches to the PSP and books them in the ledger. The retry policy is in [src/sepa/retry.rs](src/sepa/retry.rs);",
  "the PSP's own docs are on [their portal](https://psp.example.com/docs).",
  "",
  "## Run locally",
  "",
  "```sh",
  "cargo run -- --env dev",
  "```",
  "",
  "## Status",
  "",
  "| Area | State | Owner |",
  "|---|---|---|",
  "| SEPA batches | live | @mara |",
  "| Instant payouts | beta | @jonas |",
  "| Refunds | ~~manual~~ automated | @priya |",
  "",
  "- [x] Retry transient PSP errors",
  "- [x] Book each batch in the ledger",
  "- [ ] Dead-letter queue with replay",
  "",
  "## How a delivery flows",
  "",
  "```mermaid",
  "flowchart LR",
  "  pay[Payment] --> outbox[(outbox)]",
  "  outbox --> worker[retry worker]",
  "  worker -->|5xx: backoff| worker",
  "  worker --> psp[PSP]",
  "```",
  "",
  "```mermaid",
  "sequenceDiagram",
  "  participant S as Scheduler",
  "  participant P as PSP",
  "  S->>P: POST /batches",
  "  P-->>S: 202 Accepted",
  "  Note over S,P: retried with backoff on 5xx",
  "```",
  "",
  "```rust",
  "pub async fn run() -> anyhow::Result<()> {",
  "    sepa::batch::schedule().await",
  "}",
  "```",
  "",
  "## Architecture",
  "",
  "![How a batch flows](docs/img/flow.svg)",
].join("\n");

/** `payout-service`'s README images (#2256), read through the byte read: a PNG, and an SVG with a script the sanitizer drops. */
const PAYOUT_IMAGES: Record<string, () => Uint8Array> = {
  "docs/img/logo.png": () =>
    Uint8Array.from(
      atob(
        "iVBORw0KGgoAAAANSUhEUgAAAGAAAAAgCAIAAABiouoDAAAAW0lEQVR42u3YsQ0AIAwDsF7CicxczMLCCTxQcUBrKWMmT1Fi35NmrJmmWz8AAQIECBAgQGWBQPz7gAABAgQIEKC6QCAsaUCAAAECBMgfZCha0oAAAQIECFCr/gP3NZ9LUPv2+wAAAABJRU5ErkJggg==",
      ),
      (c) => c.charCodeAt(0),
    ),
  "docs/img/flow.svg": () =>
    new TextEncoder().encode(
      [
        '<svg width="360" height="60" viewBox="0 0 360 60" onload="window.__pwned = \'svg-image\'">',
        "<script>window.__pwned = 'svg-image-script'</script>",
        '<rect x="2" y="12" width="96" height="36" rx="6" fill="#e6f0eb" stroke="#1e786e"/>',
        '<text x="50" y="35" font-family="sans-serif" font-size="13" text-anchor="middle" fill="#1e786e">batch</text>',
        '<path d="M100 30 H128" stroke="#1e786e" stroke-width="2"/>',
        '<rect x="132" y="12" width="96" height="36" rx="6" fill="#e6f0eb" stroke="#1e786e"/>',
        '<text x="180" y="35" font-family="sans-serif" font-size="13" text-anchor="middle" fill="#1e786e">PSP</text>',
        '<path d="M230 30 H258" stroke="#1e786e" stroke-width="2"/>',
        '<rect x="262" y="12" width="96" height="36" rx="6" fill="#e6f0eb" stroke="#1e786e"/>',
        '<text x="310" y="35" font-family="sans-serif" font-size="13" text-anchor="middle" fill="#1e786e">ledger</text>',
        "</svg>",
      ].join(""),
    ),
};

/** Diagram files (#2258, #2259): one that draws, with a click directive that must not run, and one that does not parse. */
const DIAGRAMS = {
  "docs/architecture.mmd": [
    "flowchart TB",
    "  %% payments-api and what it talks to",
    '  shop["shop frontend"] -->|POST /pay| api["payments-api"]',
    '  api --> psp["card PSP"]',
    '  api --> sepa["SEPA bank"]',
    '  api --> db[("postgres · payments")]',
    '  click api href "javascript:window.__pwned = \'click\'"',
    "  click psp call evil()",
  ].join("\n"),
  "docs/broken.mermaid": ["flowchart TB", '  shop["shop frontend"] --> api', "  api --> |outbox worker"].join("\n"),
  // D2 and Graphviz (#2259): a README with one fence of each, a file of each that draws, and one of each that does not parse.
  "docs/README.md": [
    "# Diagrams",
    "",
    "```d2",
    "shop -> api: POST /pay",
    "api -> outbox: enqueue",
    'outbox -> psp: "retry worker" {style.stroke-dash: 3}',
    'api.link: "javascript:window.__pwned = \'d2\'"',
    "```",
    "",
    "```dot",
    "digraph deps {",
    "  rankdir=LR;",
    '  "payments-api" -> "sepa-batch" -> ledger;',
    '  "payments-api" -> psp [label="card"];',
    "}",
    "```",
  ].join("\n"),
  "docs/flow.d2": ["direction: right", "shop -> api: POST /pay", "api -> db: payments {shape: cylinder}", "api -> psp: authorise"].join("\n"),
  "docs/deps.gv": ["graph services {", '  api -- db [label="sql"];', "  api -- psp;", "  api -- sepa;", "}"].join("\n"),
  "docs/broken.d2": ["shop -> api", "api -> {"].join("\n"),
  "docs/broken.dot": ["digraph {", "  api -> ", "}"].join("\n"),
};

/** `?fake-md-hostile`'s file (#2255): raw HTML that must not run, for the sanitizer's headless Chrome witness. */
const HOSTILE_MD = [
  "# Hostile",
  "",
  "<script>window.__pwned = 'script'</script>",
  '<img src="nope.png" onerror="window.__pwned = \'onerror\'">',
  '<p onclick="window.__pwned = \'onclick\'" style="color: red">styled paragraph</p>',
  '<a href="javascript:window.__pwned=\'href\'">javascript link</a>',
  '<a href="JaVaScRiPt:window.__pwned=\'mixed\'">mixed-case link</a>',
  '<svg><script>window.__pwned = \'svg\'</script></svg>',
  '<iframe srcdoc="<script>parent.__pwned = \'iframe\'</script>"></iframe>',
  "",
  "[markdown link](javascript:window.__pwned='md')",
].join("\n");

/** `payout-service` on its default branch, as prototype-6's `repoFiles` (with `main`'s retry). */
const PAYOUT_MAIN: Record<string, string> = {
  "Cargo.toml": `[package]\nname = "payout-service"\nversion = "1.9.0-rc1"\nedition = "2021"\n\n[dependencies]\ntokio = { version = "1.40", features = ["full"] }\nreqwest = "0.12"\nrand = "0.8"\nthiserror = "1"`,
  "README.md": PAYOUT_README,
  ...DIAGRAMS,
  "src/main.rs": `use payout_service::run;\n\n#[tokio::main]\nasync fn main() {\n    run().await.expect("payout-service failed");\n}`,
  "src/lib.rs": `pub mod psp;\npub mod sepa;\n\npub async fn run() -> anyhow::Result<()> {\n    sepa::batch::schedule().await\n}`,
  "src/psp/client.rs": `use crate::psp::errors::PspError;\n\npub struct PspClient { base_url: String }\n\nimpl PspClient {\n    pub async fn send_batch(&self, body: &[u8]) -> Result<(), PspError> {\n        todo!("POST {}/batches", self.base_url)\n    }\n}`,
  "src/psp/errors.rs": `#[derive(Debug, thiserror::Error)]\npub enum PspError {\n    #[error("http {0}")]\n    Http(u16),\n    #[error("psp code {0}")]\n    Code(String),\n    #[error("gave up after {attempts} attempts")]\n    GaveUp { attempts: u32 },\n}`,
  "src/sepa/mod.rs": `pub mod batch;\npub mod retry;`,
  "src/sepa/batch.rs": `pub async fn schedule() -> anyhow::Result<()> {\n    // 13:00 daily batch, see PAY-231\n    Ok(())\n}`,
  "src/sepa/retry.rs": RETRY_MAIN,
  ".teamcity/settings.kts": `import jetbrains.buildServer.configs.kotlin.*\n\nproject {\n    buildType(Payout_Build)\n    buildType(Payout_IntegrationTests)\n}`,
};

/** The job's branch: the retry rewritten, its test and the design note added. */
const PAYOUT_FEATURE: Record<string, string> = {
  ...PAYOUT_MAIN,
  "src/sepa/retry.rs": RETRY_HEAD,
  "tests/sepa_retry.rs": TEST_HEAD,
  "docs/backoff.md": `# Backoff for SEPA payouts\n\nTransient PSP errors (HTTP 503, TEMP_UNAVAILABLE) are retried.\n\n- base delay 30 s, factor 2\n- at most 5 attempts\n- jitter ±10 %`,
};

const PAYOUT = "mock:tidewater/payout-service";
const FEATURE = "feat/PAY-231-idempotent-retry";
const FEATURE_NAME = FEATURE;

/** The three commits the job's branch carries, newest first: id, subject, author, when, the change. */
export const PAYOUT_COMMITS: [sha: string, subject: string, author: string, at: string, path: string, before: string, after: string][] = [
  ["c90d11e4a7b2", "PAY-231: jitter in backoff, cap at 5 attempts", "mara", "2026-08-22T09:42:00Z", "src/sepa/retry.rs", RETRY_A41, RETRY_HEAD],
  ["a41f2c08d3e9", "PAY-231 backoff jitter", "mara", "2026-08-22T08:02:00Z", "src/sepa/retry.rs", RETRY_MAIN, RETRY_A41],
  ["7be0e4f15c60", "PAY-231: retry SEPA payouts on transient PSP errors", "mara", "2026-08-21T15:30:00Z", "tests/sepa_retry.rs", "", TEST_HEAD],
];

/** Main's tip, which the branch's oldest commit sits on. */
export const PAYOUT_MAIN_SHA = "5d77e1a2c3b4";

/** A path's text at one of the branch's commits or at main's tip, `null` where it is not there. */
function payoutTextAt(sha: string, path: string): string | null {
  const at = sha === PAYOUT_MAIN_SHA ? PAYOUT_COMMITS.length : PAYOUT_COMMITS.findIndex(([commit]) => commit === sha);
  if (at === -1) return null;
  const touched = PAYOUT_COMMITS.map((commit, n) => [n, commit] as const).filter(([, commit]) => commit[4] === path);
  const last = touched.find(([n]) => n >= at);
  const text = last ? last[1][6] : (touched.at(-1)?.[1][5] ?? PAYOUT_MAIN[path] ?? null);
  return text === "" ? null : text;
}

/**
 * `?fake-rendered-diff` (#2279): the newest commit also changes a README, a Mermaid diagram and a PNG, adds a
 * Markdown file and deletes one, so its diff offers *Rendered*. Each changed file reads whole at that commit
 * (after) and at its parent (before); the PNG's bytes the same way.
 */
const RENDERED_DIFF: Record<string, [before: string | null, after: string | null]> = {
  "README.md": [
    "# payout-service\n\nPays out **SEPA** batches once a day.\n\n- retries: 3\n- backoff: none",
    "# payout-service\n\nPays out **SEPA** batches once a day, retrying transient PSP errors.\n\n- retries: 5\n- backoff: exponential with jitter\n\n> See `docs/backoff.md`.",
  ],
  "docs/retry-flow.mmd": ["flowchart LR\n  batch --> PSP --> ledger", "flowchart LR\n  batch --> PSP\n  PSP -->|503| retry\n  retry --> PSP\n  PSP --> ledger"],
  "docs/rollout.md": [null, "# Rollout\n\n1. Ship behind `retry.enabled`.\n2. Turn it on for one PSP.\n3. Watch the **retry rate** for a day."],
  "docs/old-retry.md": ["# Old retry notes\n\nRetries were manual: an operator re-sent the batch.", null],
};
const LOGO_AFTER =
  "iVBORw0KGgoAAAANSUhEUgAAAGAAAAAgCAIAAABiouoDAAAAW0lEQVR42u3YIREAIBBE0UtCRDTByITBIAhAAYYA3Jv5ctWTG7uHHiEABAgQIECA/gUqrV4ba17LtgcECBAgQIAAAQIECBAgQIAAAfoNyCXmUQQECBAgQICSdgCzYkA8nT/7cAAAAABJRU5ErkJggg==";
const renderedDiffOn = () => new URLSearchParams(globalThis.location?.search).has("fake-rendered-diff");
const bytesOf = (base64: string) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
/** The README's logo before and after its change, for `?fake-working-png`'s binary file in the working tree's compare. */
export const logoSides = (): [before: Uint8Array, after: Uint8Array] => [PAYOUT_IMAGES["docs/img/logo.png"]!(), bytesOf(LOGO_AFTER)];

/** `?fake-rendered-diff`'s files on the newest commit's diff. */
function renderedDiffFiles(): DiffFile[] {
  const text = Object.entries(RENDERED_DIFF).map(([path, [before, after]]) => {
    const made = lineDiff(path, before ?? "", after ?? "");
    return { ...made, change: before === null ? "added" : after === null ? "deleted" : made.change } as DiffFile;
  });
  const png: DiffFile = { path: "docs/img/logo.png", old_path: null, change: "binary", additions: 0, deletions: 0, hunks: [], truncated: false, threads: [] };
  return [...text, png];
}

/**
 * `?fake-pdf-diff` (#2282): the newest commit also changes three PDFs, read as bytes at it (after) and its parent
 * (before). `docs/spec.pdf` changes the text of page 2 of 4; `docs/handbook.pdf` gains a page between pages 1
 * and 2 of 3; `docs/brand.pdf` changes only the colour of the image on page 2 of 3 (page 3 keeps its image);
 * `docs/notice.pdf` changes a Japanese line set in a predefined CMap, whose text pdf.js reads only with the CMaps
 * served (#2315).
 */
const pdfPage = (title: string, line: string, image?: string): FakePage => ({ lines: [title, line], ...(image ? { image } : {}) });
const SPEC_PAGES = [
  pdfPage("Payout service: design", "Pays out SEPA batches once a day."),
  pdfPage("Retries", "Transient PSP errors are retried three times."),
  pdfPage("Backoff", "None: a retry goes out at once."),
  pdfPage("Ledger", "Every payout is booked once it settles."),
];
const HANDBOOK_PAGES = [pdfPage("On-call handbook", "Who is paged, and when."), pdfPage("Escalation", "Page the PSP's desk after 30 minutes."), pdfPage("Hand-over", "Write up the shift in the channel.")];
const BRAND_PAGES = (colour: string) => [pdfPage("Brand", "The logo and its colours."), pdfPage("Logo", "The mark, 2 by 2.", colour), pdfPage("Type", "Helvetica throughout.", "8a5600")];
const PDF_DIFF: Record<string, [before: () => Uint8Array, after: () => Uint8Array]> = {
  "docs/spec.pdf": [
    () => fakePdf({ pages: SPEC_PAGES }),
    () => fakePdf({ pages: SPEC_PAGES.map((page, i) => (i === 1 ? pdfPage("Retries", "Transient PSP errors are retried five times, with jitter.") : page)) }),
  ],
  "docs/handbook.pdf": [
    () => fakePdf({ pages: HANDBOOK_PAGES }),
    () => fakePdf({ pages: [HANDBOOK_PAGES[0]!, pdfPage("Runbooks", "Each alert links its runbook."), ...HANDBOOK_PAGES.slice(1)] }),
  ],
  "docs/brand.pdf": [() => fakePdf({ pages: BRAND_PAGES("1f7444") }), () => fakePdf({ pages: BRAND_PAGES("2f55d4") })],
  "docs/notice.pdf": [
    () => fakePdf({ pages: [{ lines: ["Notice", "Payouts in Japan."], cjk: ["支払いは毎日行われます。", "問い合わせ先: 経理部"] }] }),
    () => fakePdf({ pages: [{ lines: ["Notice", "Payouts in Japan."], cjk: ["支払いは毎週月曜日に行われます。", "問い合わせ先: 経理部"] }] }),
  ],
};
const pdfDiffOn = () => new URLSearchParams(globalThis.location?.search).has("fake-pdf-diff");
const pdfDiffFiles = (): DiffFile[] =>
  Object.keys(PDF_DIFF).map((path) => ({ path, old_path: null, change: "binary", additions: 0, deletions: 0, hunks: [], truncated: false, threads: [] }));

/**
 * `?fake-xsd-diff` (S7, with `?fake-xsd`): the newest commit also edits openTRANS's main schema: a length narrowed and
 * one widened, an optional element made required, two elements swapped, a value added, and an element written again
 * with other spacing, which is no change. The set's other files read the same at both commits.
 */
const XSD_DIFF_PATH = "schemas/opentrans/opentrans_2_1.xsd";
const XSD_EDITS: readonly [string, string][] = [
  ['<xsd:simpleType name="typePAYMENT_TERM">\n\t\t<xsd:restriction base="bmecat:dtSTRING">\n\t\t\t<xsd:maxLength value="250"/>', '<xsd:simpleType name="typePAYMENT_TERM">\n\t\t<xsd:restriction base="bmecat:dtSTRING">\n\t\t\t<xsd:maxLength value="100"/>'],
  ['<xsd:simpleType name="typePHONE">\n\t\t<xsd:restriction base="bmecat:dtSTRING">\n\t\t\t<xsd:maxLength value="50"/>', '<xsd:simpleType name="typePHONE">\n\t\t<xsd:restriction base="bmecat:dtSTRING">\n\t\t\t<xsd:maxLength value="64"/>'],
  ['<xsd:enumeration value="2.1"/>', '<xsd:enumeration value="2.1"/>\n\t\t\t<xsd:enumeration value="2.2"/>'],
  ['<xsd:element ref="BANK_CODE" minOccurs="0"/>\n\t\t\t\t<xsd:element ref="BANK_NAME" minOccurs="0"/>\n\t\t\t\t<xsd:element ref="BANK_COUNTRY" minOccurs="0"/>', '<xsd:element ref="BANK_CODE"/>\n\t\t\t\t<xsd:element ref="BANK_COUNTRY" minOccurs="0"/>\n\t\t\t\t<xsd:element ref="BANK_NAME" minOccurs="0"/>'],
  ['<xsd:element name="ACCOUNT">', '<xsd:element   name="ACCOUNT" >'],
];
const xsdDiffOn = () => new URLSearchParams(globalThis.location?.search).has("fake-xsd-diff");
/** The schema before and after the edits; `null` until `?fake-xsd`'s texts are read. */
function xsdDiffSides(): [string, string] | null {
  const before = xsdFiles()[XSD_DIFF_PATH];
  if (before === undefined) return null;
  return [before, XSD_EDITS.reduce((text, [from, to]) => text.replace(from, to), before)];
}
/** A `?fake-xsd-diff` file at the newest commit (`at` 0) or its parent (`at` 1): the schema's side, else the set's file. */
function xsdDiffSide(at: number, path: string): string | undefined {
  if (!xsdDiffOn() || (at !== 0 && at !== 1)) return undefined;
  if (path === XSD_DIFF_PATH) return xsdDiffSides()?.[at === 0 ? 1 : 0];
  return xsdFiles()[path];
}
function xsdDiffFiles(): DiffFile[] {
  const sides = xsdDiffSides();
  return sides === null ? [] : [lineDiff(XSD_DIFF_PATH, sides[0], sides[1]) as DiffFile];
}

/**
 * `?fake-doc-diff` (C1, with `?fake-xml`): the newest commit also changes an order (a quantity, an item's text), lays
 * the POM out again with deeper indentation (no change by element), and in the export changes a total and moves an
 * order to the front.
 */
const DOC_DIFF: Record<string, (text: string) => string> = {
  "orders/order-4711.xml": (t) => t.replace("<QUANTITY>8</QUANTITY>", "<QUANTITY>10</QUANTITY>").replace("<QUANTITY>16</QUANTITY>", "<QUANTITY>20</QUANTITY>"),
  "build/pom.xml": (t) => t.replace(/\n( +)</g, "\n$1$1<"),
  "exports/orders-2026-11.json": (t) => {
    const doc = JSON.parse(t) as { orders: { total: number }[] };
    doc.orders[0]!.total += 1;
    doc.orders.unshift(doc.orders.splice(3, 1)[0]!);
    return `${JSON.stringify(doc, null, 2)}\n`;
  },
};
const docDiffOn = () => new URLSearchParams(globalThis.location?.search).has("fake-doc-diff");
/** A `?fake-doc-diff` file at the newest commit (`at` 0, after) or its parent (`at` 1, before). */
function docDiffSide(at: number, path: string): string | undefined {
  const edit = DOC_DIFF[path];
  if (!docDiffOn() || edit === undefined || (at !== 0 && at !== 1)) return undefined;
  const before = xmlFiles()[path];
  return before === undefined ? undefined : at === 0 ? edit(before) : before;
}
function docDiffFiles(): DiffFile[] {
  return Object.keys(DOC_DIFF).flatMap((path) => {
    const [a, b] = [docDiffSide(1, path), docDiffSide(0, path)];
    return a === undefined || b === undefined ? [] : [lineDiff(path, a, b) as DiffFile];
  });
}

/** A `?fake-rendered-diff` file at the newest commit (`at` 0, after) or its parent (`at` 1, before); `undefined` for none. */
function renderedDiffSide(at: number, path: string): string | null | undefined {
  if (!renderedDiffOn() || (at !== 0 && at !== 1)) return undefined;
  const sides = RENDERED_DIFF[path];
  return sides === undefined ? undefined : sides[at === 0 ? 1 : 0];
}

/**
 * `?fake-diff-pipeline` (#2270): the newest commit also changes a base64-encoded JSON fixture, and
 * `fake-tauri.ts` installs a default pipeline for `*.json.b64` (base64 decode, then pretty JSON), so its
 * diff is of the decoded JSON. {@link repoFilePiped} runs those two steps on either side.
 */
const DIFF_PIPELINE: Record<string, [before: string, after: string]> = {
  "fixtures/webhooks.json.b64": [
    JSON.stringify({ subscribers: [{ url: "ledger.internal/hook", timeout_ms: 5000 }, { url: "mail.internal/hook" }] }),
    JSON.stringify({ subscribers: [{ url: "ledger.internal/hook", timeout_ms: 2000, retry: { max: 10, base_s: 2 }, jitter: 0.2 }, { url: "mail.internal/hook" }] }),
  ],
};
const diffPipelineOn = () => new URLSearchParams(globalThis.location?.search).has("fake-diff-pipeline");
/** `?fake-diff-pipeline`'s file on the newest commit's diff: two lines of base64. */
function diffPipelineFiles(): DiffFile[] {
  return Object.entries(DIFF_PIPELINE).map(([path, [before, after]]) => lineDiff(path, btoa(before), btoa(after)));
}

/** A commit's entity id on `payout-service`, in the Gitea key grammar (`owner/repo@sha`). */
export const payoutCommitId = (sha: string) => `${PAYOUT}@${sha}`;

/** The default branch's latest, none of them in the mirror: drawn plain, opening nothing. */
const MAIN_COMMITS: [string, string, string, string][] = [
  ["5d77e1a2c3b4", "Bump tokio to 1.40", "jonas", "2026-08-21T10:15:00Z"],
  ["3a9c40b1e2f7", "Settlement export: one file per currency", "priya", "2026-08-20T14:02:00Z"],
  ["e81f2d6c0a95", "Ledger booking for partial refunds", "tomasz", "2026-08-19T09:30:00Z"],
  ["b07c93e4d1a8", "README: how to run locally", "jonas", "2026-08-18T16:44:00Z"],
];

/** `?fake-file-kinds`'s files (#2254). */
const FILE_KINDS: Record<string, string> = {
  "web/client.ts": `import type { Payout } from "./types";\n\n/** Sends one payout batch; retried by the service, not here. */\nexport async function sendBatch(base: string, batch: Payout[]): Promise<number> {\n  const response = await fetch(\`\${base}/batches\`, { method: "POST", body: JSON.stringify(batch) });\n  return response.status; // 202 when queued\n}`,
  "notes/plan.zzq": "fn main() { this is no language knobas knows }",
};

/**
 * `?fake-pipeline`'s files (#2264): a gzipped JSON fixture, drawn as binary until a pipeline unwraps it. The fake
 * keeps what is inside, not the gzip; {@link repoFilePiped} unwraps by name.
 */
const EVENTS_JSON = JSON.stringify({
  events: [
    { at: "2026-10-29T08:14:02Z", level: "info", code: 200, msg: "delivered" },
    { at: "2026-10-29T08:14:09Z", level: "error", code: 503, msg: "subscriber returned 503, retry 1 in 2 s" },
    { at: "2026-10-29T08:14:11Z", level: "error", code: 503, msg: "subscriber returned 503, retry 2 in 4 s" },
    { at: "2026-10-29T08:14:15Z", level: "error", code: null, msg: "connection reset by peer" },
  ],
});
const WRAPPED: Record<string, { inner: string; size: number }> = {
  "fixtures/events.json.gz": { inner: EVENTS_JSON, size: 49_357 },
};
/**
 * `?fake-pipeline`'s file in ISO 8859-1 (#2841): an EDIFACT order whose buyer is `Müller`. The source reads it as text
 * with U+FFFD where UTF-8 fails, as `file_text::capped` does; the byte read answers one byte a character; the `charset`
 * step reads them back.
 */
const LATIN1: Record<string, string> = {
  "edi/orders-1252.edi": "UNA:+.? 'UNB+UNOC:3+TIDEWATER+ACME+261029:0814+1'UNH+1+ORDERS:D:96A:UN'NAD+BY+++Müller GmbH'UNT+3+1'UNZ+1+1'\n",
};
const latin1Bytes = (text: string) => Uint8Array.from(text, (c) => c.charCodeAt(0));
/**
 * `?fake-pipeline`'s UTF-8 file that writes U+FFFD itself (#2841): its text shows the character, so the viewer reads its
 * bytes, and they are valid UTF-8, so it offers nothing.
 */
const WRITES_FFFD: Record<string, string> = {
  "docs/decoding.md": "# Decoding\n\nA byte UTF-8 cannot read is drawn as \uFFFD, U+FFFD REPLACEMENT CHARACTER.\n",
};

/**
 * `?fake-binary`'s files (#2260): binary files in payout-service's tree, read through the byte read. A three-page
 * PDF with an external link and a link to a page, a hostile PDF (JavaScript on open, script and launch links, a
 * scripted field), a PDF with a JPEG 2000 image (#2313) and the README's PNG.
 */
const BINARY: Record<string, () => Uint8Array> = {
  "docs/spec.pdf": SPEC_PDF,
  "docs/hostile.pdf": HOSTILE_PDF,
  "docs/scan.pdf": SCAN_PDF,
  "docs/img/logo.png": () => PAYOUT_IMAGES["docs/img/logo.png"]!(),
};
/**
 * `?fake-openapi` (ux18; ux31 added today's failures): a spec of the pet store, one with refs into other files, one
 * of 5,000 operations, one whose every path starts `/v1` with no tags and with `allOf` and `oneOf` three deep (as
 * Stripe's), one of servers, schemes, links and webhooks, and TeamCity's real 1.2 MB. Built once, when first asked:
 * constants, so nothing here goes back to a seed.
 */
const openapiFiles: () => Record<string, string> = (() => {
  let specs: Record<string, string> | null = null;
  // The repository's own TeamCity spec (1.2 MB, real), read only under `?fake-openapi` and only once: the fake's chunk
  // ships with the app, and the spec stays a chunk of its own. It is the file's text, which no handler changes.
  let teamcitySpec: string | null = null;
  if (new URLSearchParams(globalThis.location?.search).has("fake-openapi")) {
    void import("../../../../../../../testenv/specs/teamcity.json?raw").then((m: { default: string }) => (teamcitySpec = m.default));
  }
  return () => {
    specs ??= {
      "api/openapi.yaml": PETS_30_YAML,
      "api/pets-xml.yaml": PETS_XML_YAML,
      "api/split.yaml": SPLIT_31_YAML,
      "api/schemas/order.yaml": ORDER_YAML,
      "api/paths/items.yaml": ITEMS_YAML,
      "api/big.yaml": bigSpec(5000),
      "api/payments.json": DEEP_30_JSON,
      "api/model.json": MODEL_31_JSON,
    };
    if (teamcitySpec !== null && specs["api/teamcity.json"] === undefined) specs["api/teamcity.json"] = teamcitySpec;
    return specs;
  };
})();

/**
 * `?fake-xml` (the XML view, 2026-11-23): the two openTRANS orders, the POM, the JSON view's export, the image and the
 * contract the orders name, from `fixtures/doc/files/tidewater/ledger-api/`, as the seed pushes them (made by the clickdummy's data script,
 * `fixtures/doc/SOURCE.md`).
 */
const XML_ROOT = "../../../../../../../fixtures/doc/files/tidewater/ledger-api/";
const XML_TEXT = import.meta.glob<string>("../../../../../../../fixtures/doc/files/tidewater/ledger-api/**/*.{xml,json}", { query: "?raw", import: "default", eager: true });
const XML_BYTES = import.meta.glob<string>("../../../../../../../fixtures/doc/files/tidewater/ledger-api/**/*.{png,pdf}", { query: "?url", import: "default", eager: true });
const xmlOn = () => new URLSearchParams(globalThis.location?.search).has("fake-xml");
/**
 * What `?fake-xml` holds once read: the fixture's binary files, by path, and `?fake-xml-big`'s order, the first item
 * repeated to about 50 MB (the design's section 3), made once. Kept as a seed is, so a test starts with neither.
 */
const xmlHeld: { binary: Map<string, Uint8Array>; big: string | null } = { binary: new Map(), big: null };
keepSeed(xmlHeld);
function madeBig(order: string): string {
  if (xmlHeld.big !== null) return xmlHeld.big;
  const from = order.indexOf("<ORDER_ITEM>");
  const to = order.indexOf("</ORDER_ITEM>", from) + "</ORDER_ITEM>".length;
  const item = order.slice(from, to);
  const times = Math.max(1, Math.floor((50 * 1024 * 1024 - order.length) / (item.length + 5)));
  xmlHeld.big = order.slice(0, to) + `\n    ${item}`.repeat(times) + order.slice(to);
  return xmlHeld.big;
}
function xmlFiles(): Record<string, string> {
  const out: Record<string, string> = {};
  if (new URLSearchParams(globalThis.location?.search).has("fake-xml-big")) {
    const order = Object.entries(XML_TEXT).find(([f]) => f.endsWith("order-4710.xml"))?.[1];
    if (order !== undefined) out["orders/order-big.xml"] = madeBig(order);
  }
  for (const [file, text] of Object.entries(XML_TEXT)) out[file.slice(XML_ROOT.length)] = text;
  // `?fake-xml-line` (#3005): order-4711 on one line, as a system writes it, which the XML view lays out.
  if (new URLSearchParams(globalThis.location?.search).has("fake-xml-line")) out["orders/order-line.xml"] = out["orders/order-4711.xml"]!.replace(/>\s+</g, "><");
  out["media/kugellager-6204-2rs.png"] = "";
  out["contracts/rahmenvertrag-2026.pdf"] = "";
  return out;
}
if (xmlOn()) {
  for (const [file, url] of Object.entries(XML_BYTES)) {
    const at = file.slice(XML_ROOT.length);
    void fetch(url).then((r) => r.arrayBuffer()).then((b) => xmlHeld.binary.set(at, new Uint8Array(b)), () => {});
  }
}

/**
 * `?fake-xsd` (the schema explorer, 2026-11-23): the four schema families of `fixtures/xsd/`, as a repository would
 * hold them. openTRANS stands where `?fake-xml`'s orders name it (`schemas/opentrans/`); `schemas/mixed/` is the same
 * set with BME's own `bmecat_2005.xsd` beside it, which declares another namespace (the design's section 2, item 2).
 */
const XSD_ROOT = "../../../../../../../fixtures/xsd/";
const XSD_TEXT = import.meta.glob<string>("../../../../../../../fixtures/xsd/**/*.xsd", { query: "?raw", import: "default" });
/** The families' texts, read once `?fake-xsd` is asked for, never otherwise: 3.9 MB the other fakes do without. */
const xsdHeld = new Map<string, string>();
keepSeed(xsdHeld);
if (new URLSearchParams(globalThis.location?.search).has("fake-xsd")) {
  for (const [file, load] of Object.entries(XSD_TEXT)) void load().then((text) => xsdHeld.set(file, text), () => {});
}
function xsdFiles(): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [file, text] of xsdHeld) {
    const rel = file.slice(XSD_ROOT.length);
    const [family, ...rest] = rel.split("/");
    const at = rest.join("/");
    if (family === "opentrans-2.1") {
      out[`schemas/opentrans/${at}`] = text;
      if (at !== "bmecat_2005.xsd") out[`schemas/mixed/${at}`] = text;
    } else if (family === "bmecat-2005fd") out[`schemas/mixed/${at}`] = text;
    else if (family === "ubl-2.1") out[`ubl/${at}`] = text;
    else if (family === "cii-d16b") out[`cii/${at}`] = text;
  }
  return out;
}

const binaryOf = (path: string) => (new URLSearchParams(globalThis.location?.search).has("fake-binary") ? BINARY[path] : undefined);

function filesOf(repoId: string, branch: string | null): Record<string, string> | null {
  const repo = CORPUS.find((entry) => entry.entity_id === repoId && entry.kind === "repo");
  if (!repo) return null;
  if (repoId === PAYOUT) {
    const files = branch === FEATURE ? PAYOUT_FEATURE : PAYOUT_MAIN;
    const query = new URLSearchParams(globalThis.location?.search);
    const invoice = longInvoiceText();
    // `?fake-file-kinds` (#2254): a TypeScript file and a file in no known language, for highlighting.
    const kinds = {
      ...(query.has("fake-file-kinds") ? FILE_KINDS : {}),
      // `?fake-md-hostile` (#2255): a Markdown file of raw HTML that tries to run script.
      ...(query.has("fake-md-hostile") ? { "docs/hostile.md": HOSTILE_MD } : {}),
      // `?fake-pipeline` (#2264): a gzipped JSON file to unwrap.
      ...(query.has("fake-pipeline") ? Object.fromEntries(Object.keys(WRAPPED).map((path) => [path, ""])) : {}),
      ...(query.has("fake-pipeline") ? Object.fromEntries(Object.entries(LATIN1).map(([path, text]) => [path, new TextDecoder().decode(latin1Bytes(text))])) : {}),
      ...(query.has("fake-pipeline") ? WRITES_FFFD : {}),
      // `?fake-binary` (#2260): binary files; the text here is a stand-in, `binaryOf` has their bytes.
      ...(query.has("fake-binary") ? Object.fromEntries(Object.keys(BINARY).map((path) => [path, ""])) : {}),
      ...(query.has("fake-openapi") ? openapiFiles() : {}),
      ...(query.has("fake-xml") ? xmlFiles() : {}),
      // `?fake-page-message=<n>` (#2887): the long invoice of a transfer's *Messages*, the same bytes as a file, so the
      // frame budget scrolls one document on both pages.
      ...(invoice === null ? {} : { "messages/invoiceOut.xml": invoice }),
      ...(query.has("fake-xsd") ? xsdFiles() : {}),
      // `?fake-ascii` (2026-11-21): ASCII art, box drawing and arrows, for the code face (`../../fake-ascii.ts`).
      ...(asciiArt() ? { "docs/states.txt": ASCII_AFTER } : {}),
      // `?fake-jar` (ux19): a library JAR and a Spring Boot fat JAR; `fake/jar.ts` answers the archive reads.
      ...(query.has("fake-jar") ? Object.fromEntries(Object.keys(JAR_FILES).map((path) => [path, ""])) : {}),
      // `?fake-render-page=<words>` (2026-11-17): a long page the saved *Cat* renderer draws as HTML, shaped by the words
      // as a folder renderer's `page` is (`fakePage`: `hidden`, `vh`, `wide`, `fixed`, `inner`).
      ...(query.has("fake-render-page") ? { "docs/report.cat.html": fakePage("docs/report.cat.html", `page ${query.get("fake-render-page") ?? ""}`) } : {}),
    };
    // `?fake-file-lines=<n>` (perf audit, #2200's class): one file of `n` lines.
    const n = Number(query.get("fake-file-lines") ?? 0) || 0;
    if (n === 0) return { ...files, ...kinds };
    return { ...files, ...kinds, "BULK.rs": Array.from({ length: n }, (_, i) => `    let value_${i} = payout.amount * ${i};`).join("\n") };
  }
  const name = repo.title.slice(repo.title.indexOf("/") + 1);
  return {
    "README.md": `# ${name}\n\nOwned by the payments team.`,
    "src/main.rs": `// ${name}\n`,
    ".teamcity/settings.kts": "project { }",
  };
}

const section = (id: string, title: string, blocks: unknown[], count: number | null = null) => ({
  id,
  title,
  count,
  deferred: false,
  blocks,
});

/** One directory's listing: its directories first, then its files, each by name. */
function listing(files: Record<string, string>, dir: string): TreeEntry[] {
  const prefix = dir === "" ? "" : `${dir}/`;
  const dirs = new Set<string>();
  const entries: TreeEntry[] = [];
  for (const [path, text] of Object.entries(files)) {
    if (!path.startsWith(prefix)) continue;
    const rest = path.slice(prefix.length);
    if (rest.includes("/")) dirs.add(rest.slice(0, rest.indexOf("/")));
    else entries.push({ name: rest, kind: "file", size: jarSize(path) ?? binaryOf(path)?.().length ?? text.length, section: `file:${path}` });
  }
  return [
    ...[...dirs].sort().map((name): TreeEntry => ({ name, kind: "dir", size: null, section: `files:${prefix}${name}` })),
    ...entries.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase())),
  ];
}

/** An age in the words the adapters write (`knobas_source::view::ago`), against the fixture's clock: an ISO date past a day, which the read turns into words. */
const age = (at: string) => (agoStamp(at, new Date(SYNCED_AT)) ?? ago(at, new Date(SYNCED_AT)));

/** A commit row, the same in every list, as the adapter's `commit_row` is. */
export function commitRow(entityId: string | null, sha: string, subject: string, author: string, at: string): ViewRow {
  return { entity_id: entityId, title: subject, meta: `${author} · ${age(at)}`, tone: null, chip: sha.slice(0, 10), url: null, author };
}

/** Prototype-6's `lineDiff` and `hunks`, shared with the commit dialog (#845). */
const diffOf = (path: string, before: string, after: string): DiffFile => lineDiff(path, before, after);

/**
 * PR #142's change (#842), as prototype-6's `prFiles(142)`: the retry
 * rewritten, its test and the design note added, against `main`.
 */
export function payoutPrFiles(): DiffFile[] {
  return [
    diffOf("src/sepa/retry.rs", RETRY_MAIN, RETRY_HEAD),
    diffOf("tests/sepa_retry.rs", "", TEST_HEAD),
    diffOf("docs/backoff.md", "", PAYOUT_FEATURE["docs/backoff.md"]!),
  ];
}

/** A blob sha for a file's text: the same text, the same sha, as git's is. */
function blobOf(text: string): string {
  let hash = 0x811c9dc5;
  for (let at = 0; at < text.length; at += 1) hash = Math.imul(hash ^ text.charCodeAt(at), 0x01000193) >>> 0;
  return hash.toString(16).padStart(8, "0").repeat(5);
}

/**
 * Prototype-6's branches of `payout-service` (`branches`, `branchMeta`), the
 * job's branch under the fixture's own name: ahead and behind `main`, the
 * pull request open from it, its tip, and what it carries.
 */
const PAYOUT_BRANCHES: {
  name: string;
  ahead: number;
  behind: number;
  pr: string | null;
  tip: [sha: string, subject: string, author: string, at: string];
}[] = [
  { name: FEATURE_NAME, ahead: 3, behind: 0, pr: "mock:payout-service#142", tip: ["c90d11e4a7b2", "PAY-231: jitter in backoff, cap at 5 attempts", "mara", "2026-08-22T09:42:00Z"] },
  { name: "feature/csv-export", ahead: 4, behind: 1, pr: "mock:payout-service#150", tip: ["d41e0a9b7c21", "CSV export: one row per payout", "jonas", "2026-08-22T11:40:00Z"] },
  { name: "spike/sepa-instant", ahead: 2, behind: 9, pr: null, tip: ["9a1b2c3d4e5f", "Spike: SEPA Instant through the PSP sandbox", "mara", "2026-08-13T15:10:00Z"] },
  { name: "chore/bump-tokio", ahead: 0, behind: 6, pr: null, tip: ["5d77e1a2c3b4", "Bump tokio to 1.40", "jonas", "2026-08-17T10:15:00Z"] },
];

/**
 * `?fake-branch-pulls` (the compare-first-open pass, 2026-11-20): the mirror's `repo_branch_pulls` of `payout-service`,
 * from the branches above, as the real mirror answers it: each branch with its tip and the pull request open from it. By
 * default the fixture's mirror lists none, so the header reads each branch's view; Compare pressed before its standing
 * lands then draws *New pull request* over a branch whose standing says a pull request is open.
 */
export function payoutBranchPulls(repoId: string): BranchPull[] {
  if (repoId !== PAYOUT) return [];
  return [
    { entity_id: `${PAYOUT}@refs/heads/main`, name: "main", tip: "5d77e1a2c3b4", is_default: true, pull: null },
    ...PAYOUT_BRANCHES.map(({ name, pr, tip }) => ({
      entity_id: `${PAYOUT}@refs/heads/${name}`,
      name,
      tip: tip[0],
      is_default: false,
      pull: pr === null ? null : { branch: name, entity_id: pr, cell: `#${pr.slice(pr.lastIndexOf("#") + 1)}` },
    })),
  ];
}

// `code_facts` for the branches above and `main` (#986): the mirror holds every
// branch, its author its tip's.
CODE_FACTS.push((ids) =>
  [
    { name: "main", author: "jonas" },
    ...PAYOUT_BRANCHES.map(({ name, tip }) => ({ name, author: tip[2] })),
  ]
    .map(({ name, author }) => ({ entity_id: `${PAYOUT}@refs/heads/${name}`, author }))
    .filter(({ entity_id }) => ids.has(entity_id))
    .map(({ entity_id, author }) => ({ entity_id, author, mine: author === FAKE_IDENTITY, language: null, teams: [] })),
);

// The branch's commits, whose author the mirror holds as the adapter's rows name it.
CODE_FACTS.push((ids) =>
  PAYOUT_COMMITS.map(([sha, , author]) => ({ entity_id: payoutCommitId(sha), author }))
    .filter(({ entity_id }) => ids.has(entity_id))
    .map(({ entity_id, author }) => ({ entity_id, author, mine: author === FAKE_IDENTITY, language: null, teams: [] })),
);

const branchAction = (write_op: string, label: string, over: Partial<ViewAction> = {}): ViewAction => ({
  write_op,
  label,
  fields: [],
  confirm: null,
  primary: false,
  danger: false,
  disabled: null,
  with_settings: false,
  values: {},
  entity: PAYOUT,
  ...over,
}) as ViewAction;

/** What a branch other than the job's changes against `main`: one file. */
function sideDiff(name: string): DiffFile[] {
  if (name === "feature/csv-export")
    return [diffOf("src/export/csv.rs", "", "pub fn header() -> &'static str {\n    \"payout_id,amount,currency,status\"\n}")];
  if (name === "spike/sepa-instant")
    return [diffOf("src/sepa/batch.rs", PAYOUT_MAIN["src/sepa/batch.rs"]!, PAYOUT_MAIN["src/sepa/batch.rs"]!.replace("// 13:00 daily batch, see PAY-231", "// 13:00 daily batch, see PAY-231\n    // spike: instant payouts skip the batch"))];
  return [];
}

/**
 * `?fake-branches=<n>` (perf audit, #2200's class): `payout-service` has `n`
 * more branches, `bulk/branch-0000` on, each one commit ahead and no PR.
 */
const BULK_BRANCHES: (typeof PAYOUT_BRANCHES)[number][] = Array.from(
  { length: Number(new URLSearchParams(globalThis.location?.search).get("fake-branches") ?? 0) || 0 },
  (_, i) => ({
    name: `bulk/branch-${String(i).padStart(4, "0")}`,
    ahead: 1,
    behind: i % 7,
    pr: null,
    tip: [`b${String(i).padStart(11, "0")}`, `Bulk change ${i}`, i % 3 ? "jonas" : "mara", "2026-08-20T09:00:00Z"],
  }),
);

/** A branch of `payout-service`'s whole view, or one of its sections. */
function branchView(name: string, sectionId: string | null): SourceView | undefined {
  const branch = PAYOUT_BRANCHES.find((candidate) => candidate.name === name) ?? BULK_BRANCHES.find((candidate) => candidate.name === name);
  if (branch === undefined) return undefined;
  const isJob = name === FEATURE_NAME;
  const carried = isJob
    ? PAYOUT_COMMITS.map(([sha, subject, author, at]) => commitRow(payoutCommitId(sha), sha, subject, author, at))
    : branch.ahead === 0
      ? []
      : [commitRow(null, branch.tip[0], branch.tip[1], branch.tip[2], branch.tip[3])];
  const files = isJob
    ? [
        diffOf("docs/backoff.md", "", PAYOUT_FEATURE["docs/backoff.md"]!),
        diffOf("src/sepa/retry.rs", RETRY_MAIN, RETRY_HEAD),
        diffOf("tests/sepa_retry.rs", "", TEST_HEAD),
      ]
    : sideDiff(name);
  if (sectionId === "diff")
    return { sections: [section("diff", "Diff", [{ type: "diff", files, truncated: false, commentable: null, gone: [] }], files.length)], actions: [] } as unknown as SourceView;
  const pr = branch.pr === null ? null : CORPUS.find((row) => row.entity_id === branch.pr);
  const overview = section("overview", "Overview", [
    ...(pr
      ? [{ type: "entities", title: "Pull request", rows: [{ entity_id: pr.entity_id, title: pr.title, meta: `#${pr.entity_id.split("#")[1]} · ${name} → main`, tone: "info", chip: "open", url: null }] }]
      : []),
    {
      type: "facts",
      facts: [
        { label: "Base", value: "main", tone: null },
        { label: "Ahead", value: String(branch.ahead), tone: null },
        { label: "Behind", value: String(branch.behind), tone: null },
        ...(pr ? [] : [{ label: "Pull request", value: "none", tone: "muted" }]),
      ],
    },
    { type: "entities", title: "Last commit", rows: [commitRow(null, ...branch.tip)] },
  ]);
  const commits = section("commits", "Commits", [{ type: "entities", title: null, rows: carried }], carried.length);
  const actions: ViewAction[] = [
    ...(pr ? [] : [branchAction("create_pull_request", "Open pull request…", { primary: true, disabled: branch.ahead === 0 ? "No commits ahead of main" : null })]),
    branchAction("create_branch", "New branch…"),
    branchAction("delete_branch", "Delete branch…", { danger: true, entity: null }),
  ];
  const sections = [overview, commits, { ...section("diff", "Diff", [], files.length), deferred: true }];
  // One section asked for is that section alone, without the toolbar, as the adapter answers it.
  if (sectionId !== null) return { sections: sections.filter((candidate) => candidate.id === sectionId), actions: [] } as unknown as SourceView;
  return { sections, actions } as unknown as SourceView;
}

/** The tree's three kinds of section, at a ref. */
function treeSection(files: Record<string, string>, id: string, ref: string) {
  if (id === "files" || id.startsWith("files:")) {
    const dir = id === "files" ? "" : id.slice("files:".length);
    return section(id, "Files", [{ type: "tree", trail: [], entries: listing(files, dir), truncated: false, url: null, paths: "paths" }]);
  }
  // The whole tree (#2311): every file by its whole path, for *Go to file*.
  if (id === "paths") {
    const entries = Object.keys(files)
      .sort()
      .map((path) => ({ name: path, kind: "file" as const, size: files[path]!.length, section: `file:${path}` }));
    return section(id, "Files", [{ type: "tree", trail: [], entries, truncated: false, url: null }]);
  }
  const path = id.slice("file:".length);
  const text = files[path];
  if (text === undefined) throw { code: "not_found", message: `gitea: no file ${path} at ${ref}`, source_id: null };
  const wrapped = WRAPPED[path];
  if (wrapped !== undefined) {
    return section(id, "Files", [
      { type: "file", trail: [], path, text: "", language: null, size: wrapped.size, truncated: false, binary: true, url: null, sha: blobOf(wrapped.inner), commit: ref },
    ]);
  }
  const jar = jarSize(path);
  if (jar !== undefined)
    return section(id, "Files", [
      { type: "file", trail: [], path, text: "", language: null, size: jar, truncated: false, binary: true, url: null, sha: blobOf(path), commit: ref },
    ]);
  const bytes = binaryOf(path)?.();
  if (bytes !== undefined)
    return section(id, "Files", [
      { type: "file", trail: [], path, text: "", language: null, size: bytes.length, truncated: false, binary: true, url: null, sha: blobOf(path), commit: ref },
    ]);
  // No action beside the file (#2241): *Commit change…*'s standing is `refused_writes`' ({@link repoRefusals}).
  // Cut at 10,000 lines as Gitea's file view is (`files.rs`' LINE_CAP); the byte read answers it whole (Spec 4).
  const lines = text.split("\n");
  const cut = lines.length > 10_000;
  return section(id, "Files", [
    {
      type: "file",
      trail: [],
      path,
      text: cut ? lines.slice(0, 10_000).join("\n") : text,
      language: null,
      size: text.length,
      truncated: cut,
      binary: false,
      url: cut ? `https://gitea.example/tidewater/payout-service/raw/${path}` : null,
      sha: blobOf(text),
      commit: ref,
    },
  ]);
}

/**
 * `entity_file_bytes` for the repositories this module draws (#2256): a README image, or any file's text as bytes,
 * at the entity's branch (the fake's commit is the branch name it was read at). `undefined` for another entity.
 */
export function repoFileBytes(entityId: string, path: string): Uint8Array | undefined {
  // `?fake-rendered-diff`'s PNG at the newest commit (after) and its parent (before).
  const commitAt = PAYOUT_COMMITS.findIndex(([sha]) => payoutCommitId(sha) === entityId);
  const pdf = PDF_DIFF[path];
  if (commitAt !== -1 && commitAt <= 1 && pdf !== undefined && pdfDiffOn()) return pdf[commitAt === 0 ? 1 : 0]();
  if (commitAt !== -1) {
    const schema = xsdDiffSide(commitAt, path) ?? docDiffSide(commitAt, path);
    if (schema !== undefined) return new TextEncoder().encode(schema);
  }
  if (commitAt !== -1 && renderedDiffOn()) {
    if (path === "docs/img/logo.png" && commitAt <= 1) return commitAt === 0 ? bytesOf(LOGO_AFTER) : PAYOUT_IMAGES[path]!();
    // A text side as bytes, as the app reads every rendered side (the stage pass, 2026-11-20).
    const text = renderedDiffSide(commitAt, path);
    if (typeof text === "string") return new TextEncoder().encode(text);
    throw { code: "not_found", message: `gitea: no file ${path} at this commit`, source_id: null };
  }
  const branchAt = entityId.indexOf("@refs/heads/");
  const repoId = branchAt === -1 ? entityId : entityId.slice(0, branchAt);
  const branch = branchAt === -1 ? null : entityId.slice(branchAt + "@refs/heads/".length);
  const files = filesOf(repoId, branch);
  if (files === null) return undefined;
  // A wrapped fixture's bytes start as gzip's do, so the viewer offers its unwrap (#2265).
  if (WRAPPED[path] !== undefined) return Uint8Array.of(0x1f, 0x8b, 0x08, 0, 0, 0, 0, 0, 0, 0x03);
  // A file in ISO 8859-1 answers its own bytes, so the viewer offers Windows-1252 (#2841).
  if (LATIN1[path] !== undefined && files[path] !== undefined) return latin1Bytes(LATIN1[path]);
  const held = repoId === PAYOUT ? xmlHeld.binary.get(path) : undefined;
  if (held !== undefined) return held;
  const image = repoId === PAYOUT ? (binaryOf(path) ?? PAYOUT_IMAGES[path]) : undefined;
  const text = files[path];
  if (image === undefined && text === undefined) throw { code: "not_found", message: `gitea: no file ${path}`, source_id: null };
  return image !== undefined ? image() : new TextEncoder().encode(text);
}

/** Why `main` takes no commit straight onto it: protected, as prototype-6 has it (#985). */
export const MAIN_PROTECTED =
  "main is a protected branch that this account may not push to: commit to a new branch and open a pull request instead";

/**
 * `refused_writes` for the repositories this module draws (#2241): a commit
 * onto `main` (the repository itself, or its `main` branch) is refused, as
 * Gitea's answer for a protected branch says it; every other ask is taken.
 */
export function repoRefusals(asks: readonly WriteAsk[]): RefusedWrite[] {
  return asks
    .filter((ask) => {
      if (ask.op !== "commit_file") return false;
      const branchAt = ask.entity.indexOf("@refs/heads/");
      const repoId = branchAt === -1 ? ask.entity : ask.entity.slice(0, branchAt);
      const branch = branchAt === -1 ? "main" : ask.entity.slice(branchAt + "@refs/heads/".length);
      return branch === "main" && filesOf(repoId, null) !== null;
    })
    .map((ask) => ({ ...ask, reason: MAIN_PROTECTED }));
}

/**
 * The view of a repository, one of its branches or one of `payout-service`'s
 * commits, or `undefined` for an entity this module does not draw.
 */
export function repoView(entityId: string, sectionId: string | null): SourceView | undefined {
  const at = PAYOUT_COMMITS.findIndex(([sha]) => payoutCommitId(sha) === entityId);
  const commit = PAYOUT_COMMITS[at];
  if (commit) {
    const [, , , , path, before, after] = commit;
    if (sectionId?.startsWith("file:")) {
      const wanted = sectionId.slice("file:".length);
      const side = renderedDiffSide(at, wanted);
      if (side !== undefined) {
        if (side === null) throw { code: "not_found", message: `gitea: no file ${wanted}`, source_id: null };
        return { sections: [section(sectionId, "Files", [{ type: "file", trail: [], path: wanted, text: side, language: null, size: side.length, truncated: false, binary: false, url: null, sha: blobOf(side), commit: null }])], actions: [] } as unknown as SourceView;
      }
    }
    // Its file whole at the commit, as a commit at a sha answers it (#2267's expanded context).
    if (sectionId === `file:${path}`)
      return { sections: [section(sectionId, "Files", [{ type: "file", trail: [], path, text: after, language: null, size: after.length, truncated: false, binary: false, url: null, sha: blobOf(after) }])], actions: [] } as unknown as SourceView;
    // The parent: the next commit down, where it changed the same file to this one's `before`.
    const next = PAYOUT_COMMITS[at + 1];
    const parent = next && next[4] === path && next[6] === before ? payoutCommitId(next[0]) : null;
    const overview = section("overview", "Overview", [{ type: "entities", title: "Parent", rows: [{ entity_id: parent, title: next?.[0].slice(0, 10) ?? "", meta: null, tone: null, chip: null, url: null }] }]);
    // `?fake-diff-lines=<n>` (#2269): forty more files of n/40 added lines each.
    const bulk = Number(new URLSearchParams(globalThis.location?.search).get("fake-diff-lines") ?? 0) || 0;
    const more = bulk === 0 ? [] : Array.from({ length: 40 }, (_, f) => diffOf(`bulk/f${String(f).padStart(2, "0")}.rs`, "", Array.from({ length: Math.ceil(bulk / 40) }, (_, i) => `let v${f}_${i} = ${i};`).join("\n")));
    const diff = section("diff", "Diff", [{ type: "diff", files: [...(at === 0 && xsdDiffOn() ? xsdDiffFiles() : []), ...(at === 0 && docDiffOn() ? docDiffFiles() : []), diffOf(path, before, after), ...(at === 0 && renderedDiffOn() ? renderedDiffFiles() : []), ...(at === 0 && pdfDiffOn() ? pdfDiffFiles() : []), ...(at === 0 && diffPipelineOn() ? diffPipelineFiles() : []), ...more], truncated: false, commentable: null, gone: [] }], 1 + more.length);
    // The whole view's toolbar (#707): a branch from this commit, its whole sha the value.
    const from = { value: commit[0], label: commit[0].slice(0, 10) };
    const actions =
      sectionId === null
        ? [
            branchAction("create_branch", "New branch…", {
              fields: [
                { name: "name", label: "Name", kind: { type: "text", suggestions: [] }, value: null, required: true, placeholder: "feature/…" },
                { name: "from_ref", label: "From", kind: { type: "choice", options: [from] }, value: null, required: true, placeholder: null },
              ],
            }),
          ]
        : [];
    // The whole view defers its diff, as Gitea's (#2319): the commit tab reads it local-first.
    const deferred = { ...diff, count: null, deferred: true, blocks: [] };
    return { sections: sectionId === null ? [overview, deferred] : [diff], actions } as SourceView;
  }
  const branchAt = entityId.indexOf("@refs/heads/");
  const repoId = branchAt === -1 ? entityId : entityId.slice(0, branchAt);
  const branch = branchAt === -1 ? null : entityId.slice(branchAt + "@refs/heads/".length);
  const files = filesOf(repoId, branch);
  if (files === null) return undefined;
  const ref = branch ?? "main";
  const one = (built: ReturnType<typeof section>) => ({ sections: [built], actions: [] }) as unknown as SourceView;
  // Any two of the branch's commits (#2271): `compare:<base>...<head>`, each end
  // a sha (the base maybe `<sha>^`) or a branch, as the Gitea adapter reads it.
  if (repoId === PAYOUT && branch === null && sectionId?.startsWith("compare:")) {
    const [base = "", head = ""] = sectionId.slice("compare:".length).split("...");
    const at = (end: string) => PAYOUT_COMMITS.findIndex(([sha]) => sha === end || sha.startsWith(end));
    const newest = Math.max(at(head), 0);
    const parent = base.endsWith("^");
    const below = at(parent ? base.slice(0, -1) : base);
    const oldest = below === -1 ? PAYOUT_COMMITS.length - 1 : parent ? below : below - 1;
    // One file per path, as a compare has it: from its text before the oldest commit to after the newest.
    const sides = new Map<string, [before: string, after: string]>();
    for (const [, , , , path, before, after] of PAYOUT_COMMITS.slice(newest, oldest + 1).reverse()) {
      sides.set(path, [sides.get(path)?.[0] ?? before, after]);
    }
    const diffs = [...sides].map(([path, [before, after]]) => diffOf(path, before, after));
    // What it is between (#2310): the commit before the oldest (main's tip below the first), and the newest; and the
    // commits it carries, newest first, as Gitea's compare lists them (2026-11-13: Compare draws them from the default branch).
    // A head named by another branch than the job's lists that branch's own commits, as its view does: Compare draws the
    // compare's commits wherever it lists them (the compare pass, 2026-11-13).
    const other = at(head) === -1 && head !== FEATURE_NAME ? (PAYOUT_BRANCHES.find((b) => b.name === head) ?? BULK_BRANCHES.find((b) => b.name === head)) : undefined;
    const listed: (readonly [string, string, string, string])[] =
      other !== undefined ? (other.ahead === 0 ? [] : [other.tip]) : PAYOUT_COMMITS.slice(newest, oldest + 1).map(([sha, subject, author, at]) => [sha, subject, author, at] as const);
    const commits = listed.map(([sha, subject, author, at]) => ({ sha, title: subject, meta: `${author} · ${age(at)}` }));
    const range = { repository: PAYOUT, base: PAYOUT_COMMITS[oldest + 1]?.[0] ?? PAYOUT_MAIN_SHA, head: PAYOUT_COMMITS[newest]![0], commits };
    return one(section(sectionId, "Diff", [{ type: "diff", files: diffs, truncated: false, commentable: null, gone: [], range }], diffs.length));
  }
  // A file whole at one of the branch's commits or main's tip (#2310): `file@<sha>:<path>`.
  if (repoId === PAYOUT && sectionId?.startsWith("file@")) {
    const [sha = "", path = ""] = sectionId.slice("file@".length).split(/:(.*)/s);
    const text = payoutTextAt(sha, path);
    if (text === null) throw { code: "not_found", message: `gitea: no file ${path} at ${sha}`, source_id: null };
    return one(section(sectionId, "Files", [{ type: "file", trail: [], path, text, language: null, size: text.length, truncated: false, binary: false, url: null, sha: blobOf(text), commit: sha }]));
  }
  if (repoId === PAYOUT && branch !== null && branch !== "main" && (sectionId === null || sectionId === "overview" || sectionId === "commits" || sectionId === "diff")) {
    return branchView(branch, sectionId);
  }
  if (sectionId === "branches") {
    const rows: ViewRow[] = [
      { entity_id: `${repoId}@refs/heads/main`, title: "main", meta: "5d77e1a2c3 · 2026-08-21", tone: "muted", chip: "default", url: null },
      ...(repoId === PAYOUT
        ? [...PAYOUT_BRANCHES, ...BULK_BRANCHES].map(({ name, tip }) => ({
            entity_id: `${PAYOUT}@refs/heads/${name}`,
            title: name,
            meta: `${tip[0].slice(0, 10)} · ${age(tip[3])}`,
            tone: null,
            chip: null,
            url: null,
          }))
        : []),
    ];
    return one(section("branches", "Branches", [{ type: "entities", title: null, rows }], rows.length));
  }
  if (sectionId === "commits") {
    const rows =
      repoId === PAYOUT && branch === FEATURE
        ? PAYOUT_COMMITS.map(([sha, subject, author, at]) => commitRow(payoutCommitId(sha), sha, subject, author, at))
        : branch !== null && branch !== "main"
          ? []
          : MAIN_COMMITS.map(([sha, subject, author, at]) => commitRow(null, sha, subject, author, at));
    // Every commit main has, as Gitea counts them (#2311); the rows are its latest.
    return one(section("commits", "Commits", [{ type: "entities", title: null, rows }], branch === null || branch === "main" ? 318 : rows.length));
  }
  if (sectionId !== null && (sectionId === "files" || sectionId === "paths" || sectionId.startsWith("files:") || sectionId.startsWith("file:"))) {
    return one(treeSection(files, sectionId, ref));
  }
  return { sections: [], actions: [] };
}

/** A fake jq: `.`, `.key`, `.[]`, `.key[]` and `.[n]` joined by `|`; anything else is refused as jq would refuse it. */
function fakeJq(filter: string, input: unknown): unknown[] {
  const at = filter.search(/\|\s*\|/);
  if (at !== -1) throw new Error(`the filter does not parse: expected term at column ${filter.indexOf("|", at + 1) + 1}`);
  let values = [input];
  for (const part of filter.split("|").map((p) => p.trim())) {
    if (part === ".") continue;
    const match = /^\.([A-Za-z_][\w]*)?(\[(\d*)\])?$/.exec(part);
    if (match === null) throw new Error(`jq: error: the dev fake's jq knows only paths, not ${part}`);
    const [, key, brackets, index] = match;
    values = values.flatMap((value) => {
      let picked: unknown = key === undefined ? value : (value as Record<string, unknown> | null)?.[key] ?? null;
      if (brackets === undefined) return [picked];
      if (!Array.isArray(picked)) throw new Error(`jq: error: cannot iterate over ${picked === null ? "null" : typeof picked}`);
      if (index !== undefined && index !== "") picked = picked[Number(index)] ?? null;
      return index !== undefined && index !== "" ? [picked] : picked;
    });
  }
  return values;
}

/**
 * `entity_file_piped` for the repositories this module draws (#2264): gunzip unwraps a `?fake-pipeline` file by
 * name, Windows-1252 reads the ISO 8859-1 one, jq is {@link fakeJq}, pretty-print JSON re-lays it; any other step
 * fails, naming the dev fake.
 */
export function repoFilePiped(entityId: string, path: string, steps: PipeStep[]): PipeRun | undefined {
  // `?fake-diff-pipeline`'s fixture at the newest commit (after) and its parent (before).
  const commitAt = PAYOUT_COMMITS.findIndex(([sha]) => payoutCommitId(sha) === entityId);
  const piped = DIFF_PIPELINE[path];
  if (commitAt !== -1 && commitAt <= 1 && piped && diffPipelineOn()) {
    let text = btoa(piped[commitAt === 0 ? 1 : 0]);
    let name = path;
    for (const [index, step] of steps.entries()) {
      if (step.step === "base64_decode") (text = atob(text)), (name = name.replace(/\.b64$/, ""));
      else if (step.step === "pretty" && step.format === "json") text = `${JSON.stringify(JSON.parse(text), null, 2)}\n`;
      else
        return {
          outcome: "failed",
          failure: { index, name: step.step, why: "error", error: `the dev fake does not run ${step.step}`, input: { size: text.length, head: text.slice(0, 64), binary: false } },
        };
    }
    return { outcome: "done", name, output: { kind: "text", text } };
  }
  const branchAt = entityId.indexOf("@refs/heads/");
  const repoId = branchAt === -1 ? entityId : entityId.slice(0, branchAt);
  const files = filesOf(repoId, branchAt === -1 ? null : entityId.slice(branchAt + "@refs/heads/".length));
  if (files === null) return undefined;
  // A value pipeline (ADR-0059): its value taken out of the file, then the steps a value is wrapped in.
  if (steps[0]?.step === "take" && files[path] !== undefined) return fakeValuePiped(files[path], steps);
  let gz = WRAPPED[path];
  const read = gz === undefined ? files[path] : "";
  if (read === undefined) throw { code: "not_found", message: `gitea: no file ${path}`, source_id: null };
  let text = read;
  let name = path;
  for (const [index, step] of steps.entries()) {
    const input = gz === undefined ? text : "\u001f\u008b\u0008…";
    const fail = (error: string): PipeRun => ({
      outcome: "failed",
      failure: { index, name: step.step === "jq" ? "jq" : step.step, why: "error", error, input: { size: gz?.size ?? text.length, head: input, binary: gz !== undefined } },
    });
    try {
      if (step.step === "gunzip") {
        if (gz === undefined) return fail("invalid gzip header");
        text = gz.inner;
        gz = undefined;
        name = name.replace(/\.gz$/, "");
      } else if (step.step === "charset" && step.charset === "windows1252" && index === 0 && LATIN1[path] !== undefined) {
        text = LATIN1[path];
      } else if (gz !== undefined) {
        return fail("the input is not JSON: expected value at 1:1");
      } else if (step.step === "xpath") {
        const got = fakeXpath(text, step.expression);
        if ("error" in got) return fail(got.error);
        text = got.text;
        name = nameAfterXpath(name, text);
      } else if (step.step === "base64_decode" && index > 0 && steps[index - 1]?.step === "xpath") {
        // What an XPath step took out, decoded: the fake's bytes are text, so only an ASCII payload stays whole.
        text = atob(text.replace(/\s+/g, ""));
      } else if (step.step === "jq") {
        text = fakeJq(step.filter, JSON.parse(text)).map((value) => `${JSON.stringify(value, null, 2)}\n`).join("");
        name = name.replace(/(\.[^./]+)?$/, ".json");
      } else if (step.step === "pretty" && step.format === "json") {
        text = `${JSON.stringify(JSON.parse(text), null, 2)}\n`;
      } else if (step.step === "command" && step.id === "upper") {
        // The fake's one command step (#2265), `tr a-z A-Z`.
        text = text.toUpperCase();
      } else {
        return fail(`the dev fake does not run ${step.step}`);
      }
    } catch (error) {
      return fail(error instanceof Error ? error.message : String(error));
    }
  }
  if (gz !== undefined) return { outcome: "done", name, output: { kind: "bytes", base64: "H4sIAAAAAAAAAw==", size: gz.size } };
  return { outcome: "done", name, output: { kind: "text", text } };
}

/** A value pipeline in the dev fake: `take` and the steps that need no decompressor, on the file's text. */
export function fakeValuePiped(text: string, steps: PipeStep[]): PipeRun {
  let bytes = new TextEncoder().encode(text.replace(/^\uFEFF/, ""));
  const decode = (b: Uint8Array) => new TextDecoder().decode(b);
  const named: Record<string, string> = { lt: "<", gt: ">", amp: "&", quot: '"', apos: "'" };
  const refs = (s: string) =>
    s.replace(/&(lt|gt|amp|quot|apos|#\d+|#x[0-9a-f]+);/gi, (whole, n: string) => named[n] ?? (n.startsWith("#x") || n.startsWith("#X") ? String.fromCodePoint(parseInt(n.slice(2), 16)) : n.startsWith("#") ? String.fromCodePoint(Number(n.slice(1))) : whole));
  for (const [index, step] of steps.entries()) {
    const fail = (error: string): PipeRun => ({ outcome: "failed", failure: { index, name: step.step, why: "error", error, input: { size: bytes.length, head: decode(bytes.subarray(0, 256)), binary: false } } });
    try {
      if (step.step === "take") {
        if (step.to > bytes.length || step.from > step.to) return fail(`the value's place, bytes ${step.from} to ${step.to}, is not in the file`);
        const cut = decode(bytes.subarray(step.from, step.to));
        bytes = new TextEncoder().encode(step.read === "xml_text" ? refs(cut.replace(/<!\[CDATA\[|\]\]>/g, "")) : step.read === "xml_attribute" ? refs(cut) : cut);
      } else if (step.step === "base64_decode") {
        const raw = atob(decode(bytes).replace(/\s+/g, "").replace(/-/g, "+").replace(/_/g, "/"));
        bytes = Uint8Array.from(raw, (c) => c.charCodeAt(0));
      } else if (step.step === "url_decode") {
        bytes = new TextEncoder().encode(decodeURIComponent(decode(bytes)));
      } else if (step.step === "unescape") {
        bytes = new TextEncoder().encode(refs(decode(bytes)));
      } else if (step.step === "json_string") {
        const t = decode(bytes).trim();
        bytes = new TextEncoder().encode(JSON.parse(t.startsWith('"') ? t : `"${t}"`) as string);
      } else if (step.step === "jwt") {
        const [h, p] = decode(bytes).trim().split(".");
        const part = (x: string | undefined) => JSON.parse(atob((x ?? "").replace(/-/g, "+").replace(/_/g, "/"))) as unknown;
        bytes = new TextEncoder().encode(`${JSON.stringify({ header: part(h), payload: part(p), signature: "not checked: knobas has no key to check it with" }, null, 2)}\n`);
      } else return fail(`the dev fake does not run ${step.step} on a value`);
    } catch (error) {
      return fail(error instanceof Error ? error.message : String(error));
    }
  }
  try {
    return { outcome: "done", name: "value", output: { kind: "text", text: new TextDecoder("utf-8", { fatal: true }).decode(bytes) } };
  } catch {
    let raw = "";
    for (const b of bytes) raw += String.fromCharCode(b);
    return { outcome: "done", name: "value", output: { kind: "bytes", base64: btoa(raw), size: bytes.length } };
  }
}
