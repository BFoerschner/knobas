/**
 * The XPath step (#2901) as the dev fake runs it: the query field's own engine over the outline, as the backend's port
 * of it answers. An element is its text as written; the backend adds the namespace declarations it needs from above,
 * which the fake leaves out. Several results are a line each; none is the step's failure.
 */
import { EL, DOC, readXml, stringOf } from "../../../../render/xml-outline";
import { XPathError, compile, numStr, run } from "../../../../render/xml-xpath";

/** What `expression` hands on from `text`, or what the step says where it hands nothing on. */
export function fakeXpath(text: string, expression: string): { text: string } | { error: string } {
  let compiled;
  try {
    compiled = compile(expression);
  } catch (cause) {
    if (cause instanceof XPathError) return { error: `the expression does not read as XPath 1.0, at character ${cause.at + 1}: ${cause.message}` };
    throw cause;
  }
  const o = readXml(text.replace(/^﻿/, ""));
  if (o.error !== null) return { error: `the input is not XML: ${o.error.message} (line ${o.error.line})` };
  let answer;
  try {
    answer = run(o, compiled);
  } catch (cause) {
    if (cause instanceof XPathError) return { error: cause.budget ? cause.message : `the expression cannot be answered on this document: ${cause.message}` };
    throw cause;
  }
  if (answer.type === "nodes" && answer.ids.length === 0) return { error: `nothing in the document answers ${expression}, so there is nothing to hand on` };
  const parts =
    answer.type === "nodes"
      ? answer.ids.map((id) => (id < o.n && o.type[id] === EL ? o.text.slice(o.start[id], o.end[id]) : id < o.n && o.type[id] === DOC ? o.text : stringOf(o, id)))
      : [answer.type === "number" ? numStr(answer.value) : answer.text];
  const out = parts.join("\n");
  return out === "" ? { error: `what ${expression} answers is empty, so there is nothing to hand on` } : { text: out };
}

/** The name XPath's output goes by, as the backend names it: XML where it gave an element, else no ending. */
export function nameAfterXpath(name: string, out: string): string {
  const base = name.slice(name.lastIndexOf("/") + 1);
  const dot = base.lastIndexOf(".");
  const stem = dot <= 0 ? name : name.slice(0, name.length - (base.length - dot));
  return out.trimStart().startsWith("<") ? `${stem}.xml` : stem;
}
