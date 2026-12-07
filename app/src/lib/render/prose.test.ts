import { describe, expect, it } from "vitest";

import { jiraWikiToMarkdown } from "./prose";

describe("jiraWikiToMarkdown (#2308)", () => {
  it("reads *bold*, _italic_, -struck-, {{mono}} and keeps words with hyphens and stars", () => {
    expect(jiraWikiToMarkdown("*Bold* and _it_ and -gone- and {{a_b*c}} in well-known 2*3*4")).toBe(
      "**Bold** and *it* and ~~gone~~ and `a_b*c` in well-known 2*3*4",
    );
  });

  it("makes a {code:lang} block a fence, its body untouched, so a Mermaid block is a mermaid fence", () => {
    expect(jiraWikiToMarkdown("Flow:\n{code:mermaid}\ngraph TD\n  A --> *B*\n{code}\nafter")).toBe(
      "Flow:\n```mermaid\ngraph TD\n  A --> *B*\n```\nafter",
    );
    expect(jiraWikiToMarkdown("{code:title=Foo.java|borderStyle=solid}\nint x;\n{code}")).toBe("```\nint x;\n```");
    expect(jiraWikiToMarkdown("{code:java|title=Foo}\nint x;\n{code}")).toBe("```java\nint x;\n```");
    expect(jiraWikiToMarkdown("{noformat}\nh1. not a heading\n{noformat}")).toBe("```\nh1. not a heading\n```");
  });

  it("keeps Jira's line breaks, and draws raw HTML as text", () => {
    expect(jiraWikiToMarkdown("one\ntwo\n\nthree <b>x</b>")).toBe("one  \ntwo\n\nthree &lt;b>x&lt;/b>");
  });
});

describe("jiraWikiToMarkdown: what Jira draws as text stays text (#2308)", () => {
  it("keeps the words after a block's closing tag", () => {
    expect(jiraWikiToMarkdown("{code}x{code} and *more*")).toBe("```\nx\n```\nand **more**");
  });

  it("escapes a line start Markdown would read as a list or a quote", () => {
    expect(jiraWikiToMarkdown("1. not a list\n> not a quote\n+ nor this")).toBe(
      "1\\. not a list  \n\\> not a quote  \n\\+ nor this",
    );
  });
});

