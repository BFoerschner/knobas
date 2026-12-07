import { expect, test } from "vitest";

import type { OpenAlert } from "../ipc/assets";
import { createAlerts } from "./alerts.svelte";

function alert(id: number, monitor: string, state: "down" | "warn" = "down"): OpenAlert {
  return {
    id,
    monitor_id: `kuma:${id}`,
    monitor_name: monitor,
    state,
    opened_at: "2026-09-07T08:00:00Z",
    acked_at: null,
    assets: [],
  };
}

/**
 * **A failed ack outlives the re-read that follows it.**
 *
 * The re-read happens whatever the write did — a `not_found` means the alert
 * closed while the card was on screen, so the stale list is what caused it —
 * and a successful re-read clears `error`. Writing the failure *before* that
 * read would therefore erase it a tick later and the reader would never be
 * told the ack did not land. The list is still refreshed, which is the other
 * half of the claim.
 */
test("a failed ack is still reported after the re-read that follows it", async () => {
  let reads = 0;
  const alerts = createAlerts({
    openAlerts: () => {
      reads += 1;
      return Promise.resolve([alert(1, "gitea")]);
    },
    ackAlert: () => Promise.reject({ code: "not_found", message: "no open alert" }),
    listen: () => Promise.resolve(() => {}),
  });
  await alerts.refresh();
  expect(alerts.error).toBeNull();

  await alerts.ack("kuma:1");
  expect(reads, "the list is re-read whether or not the write landed").toBe(2);
  expect(alerts.error).toContain("no open alert");
  expect(alerts.count, "and the list is the fresh one").toBe(1);
});
