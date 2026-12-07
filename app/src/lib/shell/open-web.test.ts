/**
 * Where a web address opens (ADR-0050, decisions §12): the site of its source when that source's pages open inside
 * knobas, else the browser.
 */
import { describe, expect, test } from "vitest";

import type { SiteSetting } from "../ipc/site";
import { createSiteStore } from "../tf/site/site.svelte";
import { owner, webPlace } from "./open-web";

function setting(source: string, base: string, on = true, extra: Partial<SiteSetting> = {}): SiteSetting {
  return {
    source,
    open_inside: on,
    base,
    own: new URL(base).origin,
    allowed: [],
    suggested: [],
    kept_since: null,
    offered: true,
    persists: true,
    sign_in_user: null,
    own_sign_in: null,
    confined: false,
    ...extra,
  };
}

function store(...settings: SiteSetting[]) {
  const held = createSiteStore();
  held.hold(settings);
  held.nameAll(settings.map((one) => ({ id: one.source, display_name: one.source.toUpperCase() })));
  return held;
}

describe("webPlace", () => {
  test("with it on, an own address opens the site, with or without the source named", () => {
    const s = store(setting("jira", "https://jira.example"));
    expect(webPlace("https://jira.example/browse/A-1", { source: "jira" }, s)).toEqual({ to: "site", source: "jira" });
    expect(webPlace("https://jira.example/browse/A-1", {}, s)).toEqual({ to: "site", source: "jira" });
  });

  test("a foreign origin with the source named is the browser", () => {
    const s = store(setting("gitea", "https://git.example"));
    expect(webPlace("https://gitea.lan.test:3000/o/r", { source: "gitea" }, s)).toEqual({ to: "browser" });
  });

  test("an allowed origin with the source named opens its site", () => {
    const s = store(setting("gitea", "https://git.example", true, { allowed: ["https://gitea.lan.test:3000"] }));
    expect(webPlace("https://gitea.lan.test:3000/o/r", { source: "gitea" }, s)).toEqual({ to: "site", source: "gitea" });
  });

  test("two sources on one origin: the longest base at a segment wins", () => {
    const s = store(setting("jira", "https://tools.example/jira"), setting("jira2", "https://tools.example/jira2"));
    expect(owner("https://tools.example/jira2/browse/B-1", s)).toBe("jira2");
    expect(owner("https://tools.example/jira/browse/A-1", s)).toBe("jira");
    expect(owner("https://tools.example/jiraX", s)).toBeNull();
    expect(webPlace("https://tools.example/jira2/browse/B-1", { source: "jira" }, s)).toEqual({ to: "site", source: "jira2" });
  });

  test("by host alone is not enough: the port and the scheme are the origin's", () => {
    const s = store(setting("jira", "https://jira.example"));
    expect(webPlace("http://jira.example/x", {}, s)).toEqual({ to: "browser" });
    expect(webPlace("https://jira.example:8443/x", {}, s)).toEqual({ to: "browser" });
    expect(webPlace("https://jira.example.evil.test/x", {}, s)).toEqual({ to: "browser" });
  });

  test("an address that is not http or https never reaches a site", () => {
    const s = store(setting("jira", "https://jira.example"));
    for (const url of ["javascript:alert(1)", "file:///etc/passwd", "ms-msdt:x", "not a url"]) {
      expect(webPlace(url, { source: "jira" }, s)).toEqual({ to: "browser" });
    }
  });
});
