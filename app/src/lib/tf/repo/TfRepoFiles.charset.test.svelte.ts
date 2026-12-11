/**
 * The Windows-1252 offer on the Code page over the fake backend (#2841): a file whose bytes are not UTF-8 offers
 * *Read as Windows-1252*, never applies it by itself, and a press adds the character set step. The fake's
 * `?fake-pipeline` tree holds the ISO 8859-1 EDIFACT order, the gzip fixture and the README.
 */
import { afterEach, expect, test } from "vitest";

import { openPage, press, shown, text, until, usePageHarness } from "../../shell/dev/page-harness";

usePageHarness();
afterEach(() => history.replaceState(null, "", location.pathname));

const FILES = "#/repo/mock%3Atidewater%2Fpayout-service/files";

/** Opens the Code page's file `path` in the fake's `?fake-pipeline` tree. */
async function openFile(path: string, header: string) {
  history.replaceState(null, "", `${location.pathname}?fake-pipeline`);
  await openPage(`${FILES}/${path}`);
  await until(() => text(shown()?.querySelector(".tf-fileview header")).includes(header), `${path} never opened`, { timeout: 10_000 });
}

const fileView = () => shown()?.querySelector<HTMLElement>(".tf-fileview") ?? null;
const offer = () => fileView()?.querySelector<HTMLElement>(".tf-suggest") ?? null;
const offerButton = (words: string) => [...(offer()?.querySelectorAll("button") ?? [])].find((b) => text(b) === words);
const pipeSteps = () => [...(fileView()?.querySelectorAll(".tf-pipe [aria-label^='Step ']") ?? [])].map((s) => s.getAttribute("aria-label"));

test("a file in ISO 8859-1 offers Read as Windows-1252, applies nothing until pressed, and then shows its ü", async () => {
  await openFile("edi/orders-1252.edi", "orders-1252.edi");
  // The file waits for the byte read behind the offer, so the line comes with its first draw and pushes nothing down.
  expect(offer(), "the offer comes with the file").not.toBeNull();

  expect(text(offer())).toContain("These bytes are not UTF-8.");
  expect(text(fileView()), "nothing applied: the file as read").toContain("M�ller");
  expect(pipeSteps(), "no step until pressed").toEqual([]);

  press(offerButton("Read as Windows-1252")!);
  await until(() => text(fileView()).includes("Müller GmbH"), "the character set step never drew the ü");
  expect(pipeSteps()).toEqual(["Step 1, read as Windows-1252"]);
  expect(offer(), "the offer goes once the step is on").toBeNull();
});

test("a gzip file and a UTF-8 file are offered no character set", async () => {
  await openFile("fixtures/events.json.gz", "events.json.gz");
  await until(() => offer() !== null, "the gunzip offer never came");
  expect(offerButton("Unwrap with gunzip")).toBeDefined();
  expect(offerButton("Read as Windows-1252")).toBeUndefined();
});

test("a UTF-8 file is offered nothing", async () => {
  await openFile("README.md", "README.md");
  await until(() => text(fileView()).includes("payout-service"), "the README never drew");
  expect(offer()).toBeNull();
});

test("a UTF-8 file that writes U+FFFD itself has its bytes read and is offered nothing", async () => {
  // Its text shows U+FFFD, so its bytes are read; they are valid UTF-8, so the file draws with no offer.
  await openFile("docs/decoding.md", "decoding.md");
  await until(() => text(fileView()).includes("REPLACEMENT CHARACTER"), "the file that writes U+FFFD never drew");
  expect(offer()).toBeNull();
});
