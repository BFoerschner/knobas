/** An answer's words (ux31, section 19): the tone a status takes, the size in words, its file name and its view (#2533). */
import { expect, test } from "vitest";

import { bodyKind } from "./oas-answer";

test("an answer is drawn by the view its content type names, else what its text is; HTML is only ever its source (#2533)", () => {
  expect(bodyKind("application/json", "answer-200.json", "{}")).toBe("json");
  expect(bodyKind("application/hal+json", "answer-200.json", "{}")).toBe("json");
  expect(bodyKind("text/xml", "answer-200.xml", "<a/>")).toBe("xml");
  expect(bodyKind("application/atom+xml", "answer-200.xml", "<feed/>")).toBe("xml");
  // HTML never renders, not even as an XML document: it is text.
  expect(bodyKind("text/html", "answer-200.html", "<?xml version=\"1.0\"?><html><script>x()</script></html>")).toBe("text");
  expect(bodyKind("application/xhtml+xml", "answer-200.xml", "<html/>")).toBe("text");
  // A body whose type says nothing is read for what it is.
  expect(bodyKind("text/plain", "answer-200.txt", ' \n{"a": 1}')).toBe("json");
  expect(bodyKind("text/plain", "answer-200.txt", '<?xml version="1.0"?><a/>')).toBe("xml");
  expect(bodyKind("text/plain", "answer-200.txt", "hello")).toBe("text");
  // After a pipeline, the run's name speaks: gunzip made `answer-200.json` of `answer-200.json.gz`.
  expect(bodyKind("application/gzip", "answer-200.json", "[1]")).toBe("json");
});
