import { expect, test } from "vitest";

import type { Attachment, AttachmentBytes } from "../../ipc/entity";
import { ticketImages } from "./attachment-image";
import { createAttachmentPreviews } from "./attachment-previews.svelte";

function file(id: string, name: string, size = 10): Attachment {
  return { id, name, mime: "image/png", size, author: null, created: null, content_url: `https://jira.example/a/${id}`, thumbnail_url: null };
}

const FILES = [file("50000", "psp-409-trace.png"), file("50001", "retry-timeline.png"), file("50009", "huge.png", 6 * 1024 * 1024)];

/** The page's previews over a read that answers every file with one dot, or refuses as `error`. */
function previews(asked: string[], error: unknown = null) {
  const read = (entityId: string, id: string): Promise<AttachmentBytes> => {
    asked.push(`${entityId}/${id}`);
    return error === null ? Promise.resolve({ mime: "image/png", data: "AAAA" }) : Promise.reject(error);
  };
  return createAttachmentPreviews({ entityId: "jira:PAY-231", files: FILES, source: "Tidewater Jira", read, observe: null });
}

test("an id the ticket does not list is refused without a read (#2406)", async () => {
  const asked: string[] = [];
  const images = ticketImages(previews(asked), "Jira", null);
  images.watch!(document.createElement("img"), "49999");
  await expect(images.load("49999")).rejects.toBeDefined();
  expect(asked).toEqual([]);
});
