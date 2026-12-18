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
import { readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";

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

/**
 * Roadmap §4 gotcha 7 and the network rule below: the hosts that cannot reach anything.
 *
 * Loopback, plus the reserved names of RFC 2606 and RFC 6761 — `.example`, `.invalid`,
 * `.test`, `.localhost`, and `example.com/net/org`.
 */
const RESERVED_HOST =
  /^(?:localhost|127\.0\.0\.1|\[::1\]|(?:[\w-]+\.)*(?:example|invalid|test|localhost)|(?:[\w-]+\.)*example\.(?:com|net|org))(?::[^/.]*)?$/;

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
 * `'self'` covers. Dynamic geometry uses a class, or the element's style object (`TfProgress`).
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
 * A hostname that is neither loopback nor reserved is an offence wherever it
 * appears, test file or not.
 */
test("no runtime network references (default-src 'self')", () => {
  expect(
    networkSources()
      .filter((file) => hasRemoteReference(readFileSync(file, "utf8")))
      .map((file) => resolve(file).slice(resolve(ROOT, "..").length + 1)),
  ).toEqual([]);
});
