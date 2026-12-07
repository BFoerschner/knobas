/**
 * The PDF engine (#2260) under vitest with the real pdf.js: its legacy (Node)
 * build, the one the app's modern build shares its parser with. What is
 * witnessed is what the viewer gets back: the pages and their sizes, and
 * the links it may draw, nothing a PDF asks to run among them.
 */
import { expect, test } from "vitest";

import { DOCUMENT_OPTIONS, openPdf, type PdfLib } from "./pdf-core";
import { fakePdf, HOSTILE_PDF } from "./pdf-fixture";
import type { PdfDocument } from "./port";

const lib = async () => (await import("pdfjs-dist/legacy/build/pdf.mjs")) as unknown as PdfLib;

async function open(bytes: Uint8Array): Promise<PdfDocument> {
  const answer = await openPdf(await lib(), bytes);
  if (!("pdf" in answer)) throw new Error(`not opened: ${answer.error}`);
  return answer.pdf;
}

test("a hostile PDF opens, and of its links only the web page is drawn: no script, javascript: URI or launch", async () => {
  const pdf = await open(HOSTILE_PDF());
  try {
    expect(pdf.pages).toBe(2);
    expect((await (await pdf.page(1)).links()).map((link) => link.target)).toEqual([{ url: "https://psp.example.com/" }]);
  } finally {
    pdf.close();
  }
});

test("a link to a scheme a Markdown link may not take (mailto, ftp) is not drawn", async () => {
  const pdf = await open(
    fakePdf({
      pages: [
        {
          lines: ["x"],
          links: [
            { rect: [72, 700, 200, 720], to: { uri: "mailto:ops@example.com" } },
            { rect: [72, 650, 200, 670], to: { uri: "ftp://example.com/x" } },
            { rect: [72, 600, 200, 620], to: { uri: "http://example.com/plain" } },
          ],
        },
      ],
    }),
  );
  try {
    expect((await (await pdf.page(1)).links()).map((link) => link.target)).toEqual([{ url: "http://example.com/plain" }]);
  } finally {
    pdf.close();
  }
});

test("bytes that are not a PDF answer an error, not a document", async () => {
  const answer = await openPdf(await lib(), new TextEncoder().encode("not a pdf at all"));
  expect(answer).toEqual({ error: expect.stringMatching(/Invalid PDF/i) });
});

test("the document is opened with eval and XFA forms off", () => {
  expect(DOCUMENT_OPTIONS).toMatchObject({ isEvalSupported: false, enableXfa: false });
});
