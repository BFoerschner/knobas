/**
 * The frontend house rules, enforced instead of remembered.
 *
 * Each rule here is a production failure that is invisible in development:
 * `tauri dev` on desktop navigates straight to the Vite dev server over
 * `http://`, so **no CSP header is attached at all** (`knobas_app`'s crate
 * docs spell this out). A `style="..."` attribute, a remote font, an
 * `{@html}` — every one of them works perfectly under `just dev` and is
 * either blocked or dangerous in a bundle. Nobody notices until a release
 * build, which is exactly when nobody is looking.
 *
 * The scan reads the files off disk rather than importing them, so a rule
 * applies to code no test happens to mount.
 */
import { mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve, sep } from "node:path";

import { expect, test } from "vitest";

/**
 * `app/src/` — everything the bundle is built from.
 *
 * Off `process.cwd()` and not off `import.meta.url`: under the jsdom
 * environment Vitest serves modules over `http://localhost`, so
 * `import.meta.url` is not a `file:` URL and cannot be turned into a path.
 * Vitest's root is `app/` (the directory holding `vite.config.ts`), which is
 * what `cwd` is here.
 */
const ROOT = join(process.cwd(), "src") + "/";

/**
 * This file is excluded from its own scan.
 *
 * It has to contain the very patterns it forbids — `{@html`, a `style=`
 * matcher — so scanning it would make every rule fail on the rule itself, and
 * the only way to keep it green would be to weaken the patterns until they no
 * longer match their own text. That is a lint that has been tuned to pass
 * rather than to catch.
 */
const SELF = "house-rules.test.ts";

/** Every file under `dir` whose name matches `pattern`, absolute, sorted. */
function walkFiles(dir: string, pattern: RegExp): string[] {
  const found: string[] = [];
  const walk = (current: string) => {
    for (const entry of readdirSync(current, { withFileTypes: true })) {
      const path = join(current, entry.name);
      if (entry.isDirectory()) {
        walk(path);
      } else if (pattern.test(entry.name) && entry.name !== SELF) {
        found.push(path);
      }
    }
  };
  walk(dir);
  return found.sort();
}

/** Every `.svelte` and `.ts` file under `app/src/`, absolute, sorted. */
function sources(): string[] {
  return walkFiles(ROOT, /\.(svelte|ts)$/);
}

/** The two HTML documents the bundle is entered through, beside `src/`. */
const ENTRY_HTML = ["index.html", "capture.html"].map((name) => join(ROOT, "..", name));

/**
 * What the network rule reads: the code, and also the files a remote font or
 * script would be spelled in without a `.ts` in sight — stylesheets, JSON and
 * HTML under `root`, plus the two entry documents when `root` is the real
 * `app/src/`.
 */
function networkSources(root: string = ROOT, entries: string[] = ENTRY_HTML): string[] {
  return [...walkFiles(root, /\.(svelte|ts|css|json|html)$/), ...entries].sort();
}

/**
 * A URL with a scheme, or a protocol-relative one (`//host/…`) where a
 * stylesheet's `url(` or an element's `src`/`href` would load it: under
 * `just dev` the page's scheme is `http:`, so `//fonts.googleapis.com` is a
 * fetch like any other (FE-7). A bare `//` elsewhere is a comment or a path.
 */
const REMOTE_URL = [/https?:\/\/([^\s"'`/)\]}>]+)/g, /(?:\burl\(\s*|\b(?:src|href)\s*=\s*)["']?\/\/([^\s"'`/)\]}>]+)/g];

/** True when `text` names a host that is neither loopback nor reserved. */
function hasRemoteReference(text: string): boolean {
  for (const pattern of REMOTE_URL) {
    for (const match of text.matchAll(pattern)) {
      if (!RESERVED_HOST.test(match[1]!)) return true;
    }
  }
  return false;
}

/**
 * A `.svelte` file's template: everything outside its `<script>` blocks, with
 * HTML comments removed.
 *
 * Both removals matter. A `<script>` block is TypeScript, where `style:` is an
 * ordinary object key and `{@html` cannot occur at all; an HTML comment is
 * documentation, and this codebase documents these very rules next to the code
 * that obeys them. Scanning either would make the lint fire on prose.
 */
function markupOf(text: string): string {
  return text
    .replace(/<script\b[\s\S]*?<\/script>/g, "")
    .replace(/<!--[\s\S]*?-->/g, "");
}

/**
 * A file's code with its comments removed, string literals left intact.
 *
 * Load-bearing for any rule that asks whether the *code* does something: this
 * codebase documents its own house rules next to the code that obeys them, so
 * a scan over raw text can be satisfied by the sentence describing the rule
 * rather than by the rule being followed. That is a lint that fails open, and
 * it is exactly how the guard below went green against an unguarded import.
 */
function codeOf(text: string): string {
  let out = "";
  let index = 0;
  while (index < text.length) {
    const c = text[index]!;
    const next = text[index + 1];
    if (c === '"' || c === "'" || c === "`") {
      out += c;
      index += 1;
      while (index < text.length) {
        const s = text[index]!;
        out += s;
        index += 1;
        if (s === "\\") {
          out += text[index] ?? "";
          index += 1;
        } else if (s === c) {
          break;
        }
      }
    } else if (c === "/" && next === "/") {
      while (index < text.length && text[index] !== "\n") index += 1;
    } else if (c === "/" && next === "*") {
      index += 2;
      while (index < text.length && !(text[index] === "*" && text[index + 1] === "/")) index += 1;
      index += 2;
      out += " ";
    } else if (c === "<" && text.startsWith("<!--", index)) {
      const close = text.indexOf("-->", index);
      index = close === -1 ? text.length : close + 3;
      out += " ";
    } else {
      out += c;
      index += 1;
    }
  }
  return out;
}

/** The offending paths, relative to `app/src/`, so a failure is readable. */
function offenders(predicate: (text: string, file: string) => boolean): string[] {
  return sources()
    .filter((file) => predicate(readFileSync(file, "utf8"), file))
    .map((file) => file.slice(ROOT.length));
}

/**
 * `app.security.csp` is `style-src 'self'` with no `'unsafe-inline'`, which
 * blocks inline style *attributes* in CSP2 and later. Component `<style>`
 * blocks are fine: `vite build` extracts them into `assets/index-*.css`, which
 * `'self'` covers. Dynamic geometry uses a class or a native `<progress>`.
 *
 * The scan looks at markup only — `<script>` blocks are stripped first, so a
 * TypeScript object with a `style:` key is not an offence.
 */
test("no inline style attributes or directives (CSP style-src 'self')", () => {
  expect(
    offenders((text, file) => {
      if (!file.endsWith(".svelte")) {
        // A `setAttribute("style", ..)` is the same inline attribute by
        // another route, and CSP refuses it the same way.
        return /setAttribute\(\s*["']style["']/.test(text);
      }
      const markup = markupOf(text);
      return (
        /\sstyle\s*=\s*["'{]/.test(markup) ||
        /\sstyle:(--)?[a-z][a-z0-9-]*/.test(markup) ||
        /setAttribute\(\s*["']style["']/.test(text)
      );
    }),
  ).toEqual([]);
});

/**
 * Roadmap §4 gotcha 7: `ts_headline` output is not XSS-safe, and every title,
 * body, author, payload and snippet segment in this app is raw text somebody
 * typed into a ticket. Rendering any of it as markup is a script-injection
 * path from a source system straight into the webview.
 */
test("no {@html} — source text is untrusted (gotcha 7)", () => {
  // `.svelte` only, and markup only: `{@html}` is template syntax. It cannot
  // appear in a `.ts` module or inside a `<script>` block, so anything that
  // looks like it there is prose about the rule.
  expect(
    offenders(
      (text, file) => file.endsWith(".svelte") && markupOf(text).includes("{@html"),
    ),
  ).toEqual([]);
});

/**
 * `default-src 'self'`: a bundle reaches nothing on the network but the IPC.
 * Fonts are the app's own files (`lib/tf/fonts/`), bundled, never fetched.
 *
 * Two exemptions, and both are exempt because they cannot reach anything:
 *
 * * **loopback**, because the QA convention documents a local preview server;
 * * **the reserved names** of RFC 2606 and RFC 6761 — `.example`, `.invalid`,
 *   `.test`, `.localhost`, and `example.com/net/org`. The IANA guarantees
 *   these never resolve, which is the exact property this rule protects, and
 *   a source's `base_url` is the single most common thing a sources-view
 *   fixture has to spell. Without them the rule pushes fixtures towards a
 *   plausible-looking real domain, which is strictly worse: it is a hostname
 *   that *could* answer.
 *
 * A hostname that is neither loopback nor reserved is an offence wherever it
 * appears, test file or not.
 */
const RESERVED_HOST =
  /^(?:localhost|127\.0\.0\.1|\[::1\]|(?:[\w-]+\.)*(?:example|invalid|test|localhost)|(?:[\w-]+\.)*example\.(?:com|net|org))(?::[^/.]*)?$/;

test("no runtime network references (default-src 'self')", () => {
  expect(
    networkSources()
      .filter((file) => hasRemoteReference(readFileSync(file, "utf8")))
      .map((file) => resolve(file).slice(resolve(ROOT, "..").length + 1)),
  ).toEqual([]);
});

test("the network walk reads stylesheets, JSON and the two entry documents", () => {
  const walked = networkSources().map((file) => resolve(file));
  const count = (pattern: RegExp) => walked.filter((file) => pattern.test(file)).length;
  // 30 stylesheets at the time of writing; a floor, not a census.
  expect(count(/\.css$/), "stylesheets in the network walk").toBeGreaterThanOrEqual(29);
  expect(walked).toContain(join(ROOT, "lib/launcher/syntax.json"));
  expect(walked).toContain(resolve(ROOT, "../index.html"));
  expect(walked).toContain(resolve(ROOT, "../capture.html"));
  // Reported so a narrowed walk shows in the output, not only in a count.
  console.info(`network walk: ${walked.length} files (${sources().length} .svelte/.ts)`);
});

test("a remote @import in a stylesheet fails the network rule", () => {
  const dir = mkdtempSync(join(tmpdir(), "house-rules-"));
  try {
    mkdirSync(join(dir, "tf/css"), { recursive: true });
    const css = join(dir, "tf/css/tokens.css");
    writeFileSync(css, '@import url("https://fonts.googleapis.com/css2?family=Inter");\n');
    writeFileSync(join(dir, "ok.css"), '@import url("http://localhost:5301/x.css");\n');
    const verdicts = networkSources(dir, [])
      .filter((file) => hasRemoteReference(readFileSync(file, "utf8")))
      .map((file) => file.slice(dir.length + 1));
    expect(verdicts).toEqual(["tf/css/tokens.css"]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a protocol-relative url(), src or href fails the network rule (FE-7)", () => {
  const offences = [
    '@import url("//fonts.googleapis.com/css2?family=Inter");',
    "@font-face { src: url(//fonts.gstatic.com/s/inter.woff2); }",
    "<link rel=\"stylesheet\" href=\"//fonts.googleapis.com/css2\">",
    "<script src='//cdn.jsdelivr.net/npm/x.js'></script>",
    "<img src=//cdn.example.co/x.png>",
  ];
  const fine = [
    '@import url("//localhost:5301/x.css");',
    "<img src=\"//cdn.example.com/x.png\">",
    "// a line comment that says src //fonts.googleapis.com",
    "const path = `${base}//double`;",
  ];
  expect(offences.filter((text) => !hasRemoteReference(text))).toEqual([]);
  expect(fine.filter((text) => hasRemoteReference(text))).toEqual([]);
});

/**
 * The rule above is a regex over a hostname, and a regex that is wrong in the
 * permissive direction is a lint that has quietly stopped being one. So it is
 * exercised against the shapes it has to separate, rather than trusted.
 */
test("the reserved-host exemption admits only names that cannot resolve", () => {
  const allowed = [
    "localhost",
    "localhost:5301",
    // The QA convention's documented command line, where the port is a shell
    // variable rather than a number.
    "localhost:$PORT",
    "127.0.0.1:1420",
    "jira.tidewater.example",
    "example.com",
    "api.example.org",
    "anything.invalid",
    "mock.test",
  ];
  const refused = [
    "jira.tidewater.example.co",
    "example.company.com",
    "notexample.com",
    "atlassian.net",
    "fonts.googleapis.com",
    "127.0.0.1.evil.com",
    "example.com.evil.net",
    // The port is allowed to be non-numeric, but it may not smuggle a host in.
    "localhost:evil.com",
  ];
  expect(allowed.filter((host) => !RESERVED_HOST.test(host))).toEqual([]);
  expect(refused.filter((host) => RESERVED_HOST.test(host))).toEqual([]);
});

/** The dev harness, as a path rather than as a spelling. */
const DEV_DIR = join(ROOT, "lib/shell/dev");

/**
 * Every module specifier a file imports, tagged static or dynamic.
 *
 * Three forms, because all three reach the module graph: `… from "x"` (which
 * also covers `export * from`), a bare side-effect `import "x"`, and the
 * dynamic `import("x")`.
 */
function specifiers(code: string): { specifier: string; dynamic: boolean }[] {
  const found: { specifier: string; dynamic: boolean }[] = [];
  for (const match of code.matchAll(/\bfrom\s*["'`]([^"'`]+)["'`]/g)) {
    found.push({ specifier: match[1]!, dynamic: false });
  }
  for (const match of code.matchAll(/\bimport\s+["'`]([^"'`]+)["'`]/g)) {
    found.push({ specifier: match[1]!, dynamic: false });
  }
  for (const match of code.matchAll(/\bimport\s*\(\s*["'`]([^"'`]+)["'`]\s*\)/g)) {
    found.push({ specifier: match[1]!, dynamic: true });
  }
  return found;
}

/**
 * The imports of `file` that land inside the dev harness.
 *
 * **Resolved, not string-matched.** A substring test against the specifier
 * text is spelling-dependent, and the spellings are not equivalent to a
 * reader: every module that would import the harness lives in
 * `lib/shell/`, where the natural form — and the one auto-import produces —
 * is `./dev/fake-tauri`, which contains no `shell/dev/` at all. That is a
 * working, unguarded, static import the old check could not see. Resolving
 * against the importing file's own directory removes the question of how the
 * path happens to be written, which matters more as tasks 7-23 add roughly
 * twenty files into exactly that directory.
 */
function devImports(code: string, file: string): { specifier: string; dynamic: boolean }[] {
  return specifiers(code).filter(({ specifier }) => {
    // Only relative specifiers can reach it; a bare one is a package.
    if (!specifier.startsWith(".")) return false;
    const target = resolve(dirname(file), specifier);
    return target === DEV_DIR || target.startsWith(DEV_DIR + sep);
  });
}

/**
 * `shell/dev/**` answers `invoke` from a fixture. In a production bundle that
 * would be a frontend quietly serving itself fake data, so its only reachable
 * import site is behind `import.meta.env.DEV`, which Rollup constant-folds to
 * `false` and drops the branch — and the module with it.
 */
test("the dev harness is only reachable behind import.meta.env.DEV", () => {
  const importers = sources()
    .filter((file) => !file.startsWith(DEV_DIR + sep))
    .map((file) => ({ file, code: codeOf(readFileSync(file, "utf8")) }))
    .map((entry) => ({ ...entry, imports: devImports(entry.code, entry.file) }))
    .filter((entry) => entry.imports.length > 0);

  expect(
    importers.length,
    "nothing imports the dev harness at all, so this test proves nothing",
  ).toBeGreaterThan(0);

  // The violations first, so a failure names the actual sin rather than the
  // bookkeeping mismatch that follows from it.
  for (const { file, code, imports } of importers) {
    const where = file.slice(ROOT.length);

    // A static import is a hard edge in the module graph: Rollup cannot drop
    // it however the branch around its *use* is written.
    expect(
      imports.filter((entry) => !entry.dynamic).map((entry) => entry.specifier),
      `${where} imports the dev harness statically`,
    ).toEqual([]);

    expect(code, `${where} imports the dev harness without an import.meta.env.DEV guard`).toMatch(
      /if\s*\(\s*import\.meta\.env\.DEV\s*\)/,
    );
  }

  // ...and the set itself, because every door into the fake bridge is a
  // decision someone should have to make on purpose. Growing this list is
  // allowed; doing it without noticing is not.
  expect(
    importers.map((entry) => entry.file.slice(ROOT.length)).sort(),
    "a module started importing the dev harness — add it here only if a second entry point to the fixture is genuinely wanted",
    // `capture.ts` is the second, added on purpose with #503: the capture
    // window is its own document (`capture.html`) with its own mount, so the
    // browser walk that photographs it loads a page `App.svelte` is not on.
    // One door per document, and both behind the same guard. `test-resets.ts`,
    // added with #2004, is no document's: only `test-setup.ts` loads it, to put
    // the fake back to its seed after every test, and it keeps the same guard.
  ).toEqual(["App.svelte", "capture.ts", "lib/shell/test-resets.ts"]);
});

/**
 * **Who may turn a pasted URL into an entity** (spec #491 stories 12 and 13).
 *
 * Two surfaces call the resolver, and both were decided: the launcher, where a
 * pasted link opens what it names (#496), and the note editor, where it
 * becomes the `[[ref]]` the chip pipeline draws (#497). Every other text input
 * in the app — a comment, a section edit, the standup protocol, a worklog
 * draft, the write queue's amend — leaves a pasted URL exactly as it was
 * pasted, because what reaches a source has to be what the user typed.
 *
 * The four component tests that pin story 13 pin four fields. This pins the
 * rule, which is what the *fifth* field needs: a surface that quietly grew the
 * substitution would send a `[[knobas:only]]` spelling to somebody else's Jira
 * or wiki, where the words are what everyone else reads. Growing this list is
 * allowed; doing it without noticing is not.
 *
 * Tests are out of the scan: a suite that mocks `../ipc/entity` names every
 * export it stands in for, resolver included, and that is a fixture rather
 * than a caller.
 */
test("only the launcher resolves a pasted URL to an entity", () => {
  const callers = offenders(
    (text, file) =>
      !/\.test\.(svelte\.)?ts$/.test(file) &&
      file !== join(ROOT, "lib", "ipc", "entity.ts") &&
      !file.startsWith(DEV_DIR + sep) &&
      /\bresolveUrl\b/.test(codeOf(text)),
  );

  // `session.svelte.ts` is the launcher's own machinery and takes the resolver
  // as an *optional* port; `Launcher.svelte` is what passes it one. The rooms
  // UI's note editor resolved one too, and went with it (#881).
  expect(
    callers,
    "a surface started resolving pasted URLs — every other text input has to leave one as text",
  ).toEqual([
    "lib/launcher/Launcher.svelte",
    "lib/launcher/session.svelte.ts",
    // Not a pasted text (#841): a pull request's check links its run, and the
    // page opens the run the mirror holds at that link. No text is rewritten.
    // Not a pasted text either (2026-11-16): a right-click's *Open in knobas* on a link to a mirrored source opens
    // what the mirror holds at it, when chosen. No text is rewritten.
    "lib/tf/context/TfContextMenu.svelte",
    "lib/tf/context/ports.ts",
    "lib/tf/pr/TfPr.svelte",
    // Not a pasted text (ADR-0050): a site's page offers *Open in knobas* for the address it stands at, read from
    // the mirror, and the items it stood on are refreshed when it is left. No text is rewritten.
    "lib/tf/site/visits.ts",
  ]);
});

/** The IPC barrel, as a path rather than as a spelling. */
const IPC_DIR = join(ROOT, "lib/ipc");

/**
 * **Every command the app invokes goes through the IPC barrel** (#544, #560).
 *
 * The `?fake-ipc` census in `lib/shell/dev/fake-tauri.test.ts` parses the
 * command set out of `app/src/lib/ipc/*.ts` and subtracts `demoHandlers()`,
 * so — in that test's own words — *"a command that lands there arrives here
 * on its own"*: a new command either gains a fake handler or is written down
 * as unanswered, with the seam suite that witnesses it instead.
 *
 * That guarantee is exactly as wide as the directory the census reads, and
 * nothing but this rule holds it there. A component that called `invoke`
 * itself would be answered by neither the fixture nor the record: the walk
 * under `?fake-ipc` would quietly stop reaching a surface while the census
 * stayed green, which is the census measuring the barrel and reporting on the
 * app.
 *
 * So the two have to agree on the directory. The census reads the **direct
 * children** of `app/src/lib/ipc/` (`readdirSync`, no recursion, `.ts` only),
 * and this rule allows the same set — a module at `lib/ipc/<sub>/x.ts` is an
 * offence here until the census learns to walk nested modules.
 *
 * Tests are out of the scan, for the reason the rule above gives: a suite that
 * mocks `invoke` names what it stands in for, and that is a fixture rather
 * than a caller.
 *
 * The one exemption is spelled in the expected list rather than filtered out
 * of the scan, and that is what makes this rule fail in both directions.
 * `fake-tauri.ts` *defines* the fake bridge's `invoke` — it is the other end
 * of the call, not a caller — so it has to be **found**; a rule whose pattern
 * or scan reached nothing at all would leave the list empty and fail here,
 * rather than passing as a lint tuned to pass.
 *
 * `codeOf` removes comments and keeps quoted text, and a `.svelte` file is
 * scanned whole, so the word in a string literal or in template prose — an
 * error message reading *"could not invoke the command"* — lands here too.
 * That is the error in the direction this rule can afford: it over-reports a
 * file that is not calling anything, which is a red gate somebody reads,
 * where under-reporting is the silent hole the rule exists to close. The fix
 * for a false positive is to name the file in the list below or to reword the
 * string, never to weaken the pattern until it stops matching.
 */
test("nothing outside the IPC barrel invokes a command", () => {
  expect(
    offenders(
      (text, file) =>
        !/\.test\.(svelte\.)?ts$/.test(file) &&
        !(dirname(file) === IPC_DIR && file.endsWith(".ts")) &&
        /\binvoke\b/.test(codeOf(text)),
    ),
    "a module outside `lib/ipc/` reached for `invoke` — the ?fake-ipc census in lib/shell/dev/fake-tauri.test.ts parses only lib/ipc/*.ts, so that command is invisible to both the fixture and its record of what the walk cannot reach",
  ).toEqual(["lib/shell/dev/fake-tauri.ts"]);
});

/** The ticket-first shell's pages, as a path rather than as a spelling. */
const TF_DIR = join(ROOT, "lib/tf");

/** The argument lists of every `.<method>(` call in `code`, parentheses balanced. */
function callArguments(code: string, method: string): string[] {
  const found: string[] = [];
  const opener = new RegExp(`\\.${method}\\s*\\(`, "g");
  for (let match = opener.exec(code); match !== null; match = opener.exec(code)) {
    let depth = 1;
    let index = match.index + match[0].length;
    const start = index;
    while (index < code.length && depth > 0) {
      if (code[index] === "(") depth += 1;
      else if (code[index] === ")") depth -= 1;
      index += 1;
    }
    found.push(code.slice(start, index - 1));
  }
  return found;
}

/**
 * **The shell filters nothing** (#1293, #1300, ADR-0029 as amended on
 * 2026-10-19): the mirror answers a role, and a page draws what its read
 * answered. Every role change before the amendment (#1196, #1200, #1230,
 * #1256, #1278) edited a dozen sites where a page read rows for every source
 * and then dropped the ones whose source did not fill its role; a page that
 * forgot one drew a source for a role it does not fill. The role module lost
 * the means (`draws`, `keep`, `scope`; `roles.test.ts` pins what it
 * still offers), and this rule keeps a page from growing its own.
 *
 * The scan reads every production file under `lib/tf/` and lists each
 * `.filter(` whose callback names `source_id`, once per call. That
 * over-reports by design: it cannot tell a row filter from a filter that
 * merges one source's status rows, so the legitimate ones are spelled in the
 * expected list with why, which also makes the rule fail in both directions
 * (a pattern that reached nothing would leave the list short). A new entry is
 * a row filter by source until its reason is written beside it; the fix for a
 * page that needs one is to ask the mirror for the role, never to widen this
 * list.
 *
 * The second half pins who reads a source's claims at all: `claims` and
 * `fills` are the role module's, and the one caller outside it is the job's
 * Builds staleness warning, which picks sources to warn about, not rows.
 *
 * Tests are out of the scan: a fixture that builds rows by source is not a
 * page drawing them.
 */
test("no page under the ticket-first shell drops rows by source", () => {
  const production = (file: string) =>
    file.startsWith(TF_DIR + sep) && !/\.test\.(svelte\.)?ts$/.test(file);
  const filters = sources()
    .filter(production)
    .flatMap((file) =>
      callArguments(codeOf(readFileSync(file, "utf8")), "filter")
        .filter((callback) => /\bsource_id\b/.test(callback))
        .map(() => file.slice(ROOT.length)),
    );
  expect(
    filters,
    "a page under lib/tf/ filters by source_id: ask the read for the role (EntityFilter.role, or a read that narrows itself) and draw what it answers",
  ).toEqual([
    // A run's sync status replaces the one the shell held for its source:
    // sync rows, one per source, never entity rows.
    "lib/tf/TfShell.svelte",
    "lib/tf/TfShell.svelte",
    // Code's team filter: a pull request's repository is looked up by its
    // source and path, the repository's address, to read the repo's teams.
    "lib/tf/code/code.ts",
    // A repository's pull requests: rows of the repository's own source,
    // matched as its address names it, not narrowed to a role.
    "lib/tf/repo/repo.ts",
  ]);

  const claimReaders = offenders(
    (text, file) =>
      production(file) &&
      file !== join(TF_DIR, "roles.svelte.ts") &&
      /\b(claims|fills)\s*\(/.test(codeOf(text)),
  );
  expect(claimReaders, "a page reads a source's role claims: the mirror decides who fills a role").toEqual([]);
});

/**
 * A saved view's words name the ticket system it comes from (#2032, spec
 * #1192 story 7): its row's `saved_view_source.system`, or the adapter's
 * declaration on Settings' *Boards and filters*, never the word *Jira*
 * spelled in the shell. A second ticket system's views would otherwise be
 * told "Jira decides" and offered *Open in Jira*.
 *
 * Scanned with comments removed, so markup text and string literals count
 * and the prose explaining Jira's case does not: a component's markup by
 * `markupOf` and its scripts by `codeOf`, apart, since an apostrophe in
 * markup text (*a ticket system's boards*) would open a string for `codeOf`
 * that runs on over the next HTML comment. Tests are out: a fixture may be
 * Jira's.
 */
const NAMES_JIRA = /jira/i;

function drawnText(text: string, file: string): string {
  if (!file.endsWith(".svelte")) return codeOf(text);
  const scripts = [...text.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script>/g)].map((match) => match[1]!);
  return [markupOf(text), ...scripts.map(codeOf)].join("\n");
}
const SAVED_VIEW_WORDS = [join(TF_DIR, "tickets"), join(TF_DIR, "settings", "TfBoardsAndFilters.svelte")];

test("the Jira rule reads markup and strings, not comments", () => {
  const svelte = (script: string, markup: string) => drawnText(`<script lang="ts">${script}</script>\n${markup}`, "A.svelte");
  expect(NAMES_JIRA.test(svelte("", "<p>Open in Jira</p>"))).toBe(true);
  expect(NAMES_JIRA.test(svelte('const done = "The next Jira sync";', ""))).toBe(true);
  expect(NAMES_JIRA.test(drawnText('export const DONE = "The next Jira sync";', "a.ts"))).toBe(true);
  expect(NAMES_JIRA.test(svelte("// Jira's order\n/** Jira */", "<p>a ticket system's boards</p>\n<!-- a Jira view's line -->\n<p>{system}</p>"))).toBe(false);
});

test("no saved-view surface names Jira in what it draws", () => {
  expect(
    offenders(
      (text, file) =>
        SAVED_VIEW_WORDS.some((path) => file === path || file.startsWith(path + sep)) &&
        !/\.test\.(svelte\.)?ts$/.test(file) &&
        NAMES_JIRA.test(drawnText(text, file)),
    ),
    "draw the saved view's source (`saved_view_source.system`), not the word Jira",
  ).toEqual([]);
});

/**
 * An entity id's key is `keyOf` (`lib/time/format.ts`), never a slice past
 * its first colon written in place (#1986). Eight copies survived #1678's
 * grep for `function keyOf`, written inline or under another name
 * (`ticketKey`, `subjectOf`); this scans for the expression itself, and for
 * the `split(":")` forms that truncate a key which holds a colon of its own
 * (`confluence:ENG:SEPA design`).
 *
 * The `split(":")` forms count only on a receiver named as an id
 * (`entity_id`, `ticketId`, `entity`): a clock's minutes
 * (`clock.split(":")[1]`) or a filter token's value split the same way and
 * are not keys.
 *
 * The `?fake-ipc` backend is in the scan: it builds the same keys a surface
 * reads back. Tests are not: a fixture may spell an id however it likes.
 */
const KEY_SPLIT =
  /\.slice\([^()]*\.indexOf\(":"\)\s*\+\s*1\s*\)|(?:_id|Id|\bid|entity|Entity)\??\.split\(":"\)(?:\[1\]|\.pop\(\))/;

test("the key-split rule reads an id's split, not a clock's", () => {
  for (const line of [
    'key.slice(key.indexOf(":") + 1)',
    'entry.entity_id.split(":")[1]',
    'checkout?.repo_entity_id?.split(":").pop()',
    'ticketId.split(":")[1]',
  ]) {
    expect(KEY_SPLIT.test(line), line).toBe(true);
  }
  for (const line of [
    'clock.split(":")[1]',
    '(timer.elapsed ?? "0:00").split(":").pop()',
    'token.split(":")[1]',
    'row.entity_id.split(":")[0]',
    'const [hours, minutes] = clock.split(":").map(Number)',
    'id.slice(0, id.indexOf(":"))',
  ]) {
    expect(KEY_SPLIT.test(line), line).toBe(false);
  }
});

/**
 * A length has one spelling (design system, Words): `secondsLabel` and `minutesLabel`, `lib/time/format.ts`. A run read
 * *4 m 12 s* where a worklog read *2h 10m* because each page wrote its own. Three places keep their own words on
 * purpose: a sync's cadence in a sentence (*every 20 s*, #1188, in `settings.ts` and `diagnostics.ts`), and a developer's
 * error with a fraction of a second in it (`d2.ts`, `port.ts`).
 */
const LENGTH_IN_PLACE = /\$\{[^{}]+\} [sm]\b|\{[^{}]+\} s</;
const OWN_LENGTH_WORDS = ["tf/settings/settings.ts", "sources/diagnostics.ts", "render/d2.ts", "render/port.ts", "time/format.ts"];

test("no module writes a length in place", () => {
  expect(
    offenders(
      (text, file) =>
        !/\.test\.(svelte\.)?ts$/.test(file) &&
        !file.includes(join("shell", "dev")) &&
        !OWN_LENGTH_WORDS.some((own) => file.endsWith(join(...own.split("/")))) &&
        LENGTH_IN_PLACE.test(text),
    ),
    "a length is secondsLabel or minutesLabel from lib/time/format.ts",
  ).toEqual([]);
});

test("no module splits an entity id into its key in place", () => {
  expect(
    offenders(
      (text, file) =>
        !/\.test\.(svelte\.)?ts$/.test(file) && file !== join(ROOT, "lib", "time", "format.ts") && KEY_SPLIT.test(codeOf(text)),
    ),
    "an entity id's key is keyOf from lib/time/format.ts",
  ).toEqual([]);
});

/**
 * Where a web address opens is decided in one place (ADR-0050, decisions §12): `open-web.ts`. A module that takes the
 * browser's own opener (`openExternal`, or `openInBrowser`) opens the browser whatever the source's *Open its pages
 * inside knobas* says, so only `open-web.ts` and the two modules it stands in front of may import them, and an import
 * marked `// browser on purpose` (an item named *Open in browser* or *Browser*), which says why on its line.
 */
const BROWSER_OPENERS = /import\s*\{[^}]*\b(openExternal|openInBrowser)\b[^}]*\}\s*from\s*"[^"]*(open-external|external-links)"/;
const MAY_OPEN_THE_BROWSER = ["shell/open-web.ts", "shell/open-external.ts", "shell/external-links.ts"];

function browserOpenersIn(files: readonly { path: string; text: string }[]): string[] {
  const found: string[] = [];
  for (const { path, text } of files) {
    if (MAY_OPEN_THE_BROWSER.some((allowed) => path.endsWith(allowed)) || /\.test\.(svelte\.)?ts$/.test(path)) continue;
    for (const line of text.split("\n")) {
      if (BROWSER_OPENERS.test(line) && !line.includes("browser on purpose")) found.push(`${path.slice(ROOT.length)}: ${line.trim()}`);
    }
  }
  return found;
}

test("only open-web.ts decides that a web address opens the browser", () => {
  const files = sources().map((path) => ({ path, text: readFileSync(path, "utf8") }));
  expect(browserOpenersIn(files)).toEqual([]);
  // The rule's own witness: a new component that takes the browser's opener is refused, a marked one passes.
  expect(browserOpenersIn([{ path: `${ROOT}lib/tf/x/TfNew.svelte`, text: `  import { openExternal } from "../../shell/open-external";` }])).toHaveLength(1);
  expect(browserOpenersIn([{ path: `${ROOT}lib/tf/x/TfNew.svelte`, text: `  import { openInBrowser, openLink } from "../../shell/external-links";` }])).toHaveLength(1);
  expect(browserOpenersIn([{ path: `${ROOT}lib/tf/x/TfNew.svelte`, text: `  import { openLink } from "../../shell/external-links";` }])).toHaveLength(0);
  expect(browserOpenersIn([{ path: `${ROOT}lib/tf/x/TfNew.svelte`, text: `  import { openExternal } from "../../shell/open-external"; // browser on purpose: *Browser*` }])).toHaveLength(0);
});

/**
 * What the sections are is said in one place (#2722, spec #2719): the shell's list, `tf/sections.svelte.ts`. Eleven
 * places used to enumerate them (the names, the nav, the map from an address to its section, the launcher's rows and
 * filters, the pages opened ahead, ...), and a section added at run time, an adapter's page, is in none of them. A
 * module reads the list instead: `navSections()`, `sectionName()`, `sectionOfHead()`, an entry's `filter` or `ahead`.
 *
 * An enumeration is one literal, array (with what its elements name), object, call or block, that names five or more
 * of the built-in sections' ids directly in it (as a string or an object key, `case "tickets":` included), or a union
 * of five or more of them as string types. A special case names one section, or a few: Code, Time, Monitors and Inbox
 * are the tabbed ones (`route.ts`), four sections that take *This job* (`job/scoped.svelte.ts`). Tests are out: a test
 * spells the list out by hand on purpose, so a dropped section fails it.
 */
const SECTIONS_LIST = join(ROOT, "lib", "tf", "sections.svelte.ts");
const ENUMERATES = 5;

async function builtInSectionIds(): Promise<Set<string>> {
  const { sections } = await import("../tf/sections.svelte");
  return new Set(sections().map((one) => one.id));
}

/**
 * The largest number of distinct section ids one literal, call, block or string union in `code` names directly. An
 * array also counts what its elements name, so a list of entries (`[{ id: "tickets" }, { id: "inbox" }, …]`, the
 * list's own shape) is an enumeration too.
 */
function sectionsNamedTogether(code: string, ids: ReadonlySet<string>): number {
  const token = /"((?:[^"\\\n]|\\.)*)"|'((?:[^'\\\n]|\\.)*)'|`(?:[^`\\]|\\.)*`|([A-Za-z_$][\w$]*)\s*:(?!:)|[[\]{}()]/g;
  const frames: { open: string; names: Set<string> }[] = [{ open: "", names: new Set() }];
  let most = 0;
  for (let match = token.exec(code); match !== null; match = token.exec(code)) {
    const [text, double, single, key] = match;
    if (text === "[" || text === "{" || text === "(") frames.push({ open: text, names: new Set() });
    else if (text === "]" || text === "}" || text === ")") {
      if (frames.length === 1) continue;
      const done = frames.pop()!;
      most = Math.max(most, done.names.size);
      const into = frames[frames.length - 1]!;
      if (into.open === "[") for (const name of done.names) into.names.add(name);
    } else {
      const named = double ?? single ?? key;
      if (named !== undefined && ids.has(named)) frames[frames.length - 1]!.names.add(named);
    }
  }
  most = Math.max(most, ...frames.map((frame) => frame.names.size));
  const union = new RegExp(`(?:"(?:${[...ids].join("|")})"\\s*\\|\\s*)+"(?:${[...ids].join("|")})"`, "g");
  for (const found of code.match(union) ?? []) most = Math.max(most, new Set(found.match(/"\w+"/g)).size);
  return most;
}

test("the enumeration rule finds a list of sections, not a special case", async () => {
  const ids = await builtInSectionIds();
  const named = (code: string) => sectionsNamedTogether(code, ids);
  expect(named('export const NAV = ["tickets", "inbox", "code", "builds", "docs"];')).toBe(5);
  expect(named('const NAME = { tickets: "Tickets", inbox: "Inbox", code: "Code", builds: "Builds", docs: "Docs" };')).toBe(5);
  expect(named("const OF = { repo: 'code', pr: 'code', build: 'builds', page: 'docs', asset: 'assets', route: 'assets', time: 'time', inbox: 'inbox' };")).toBe(6);
  expect(named('switch (s) { case "tickets": return 1; case "inbox": case "code": case "builds": break; default: return s === "docs"; }')).toBe(5);
  expect(named('type Nav = "tickets" | "inbox" | "code" | "builds" | "docs";')).toBe(5);
  expect(named('const AHEAD = [{ id: "tickets" }, { id: "inbox" }, { id: "code" }, { id: "builds" }, { id: "docs" }];')).toBe(5);
  expect(named('const ROWS = [{ id: "tickets", name: "Tickets" }, { id: "inbox" }, { id: "code" }, { id: "builds" }];')).toBe(4);
  expect(named('items.map((one) => { if (one === "code") return 1; }); items.map((one) => { if (one === "time") return 2; });')).toBe(1);
  expect(named('const TABBED = new Set(["code", "time", "monitors", "inbox"]);')).toBe(4);
  expect(named('function up(s) { if (s === "code" || s === "time") return "builds"; return s === "docs" ? "inbox" : null; }')).toBe(3);
  expect(named('const label = `${"tickets"} ${"inbox"} ${"code"} ${"builds"} ${"docs"}`;')).toBe(0);
});

test("no module outside the list of sections enumerates them", async () => {
  const ids = await builtInSectionIds();
  expect(
    offenders(
      (text, file) =>
        file !== SECTIONS_LIST &&
        !/\.test\.(svelte\.)?ts$/.test(file) &&
        sectionsNamedTogether(codeOf(text), ids) >= ENUMERATES,
    ),
    "read the sections from tf/sections.svelte.ts: navSections(), sectionName(), sectionOfHead(), an entry's filter or ahead",
  ).toEqual([]);
});
