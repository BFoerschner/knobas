import { expect, test } from "vitest";

import { downloadedSha, stillUsed, withDownload } from "./xsd-point";

test("a download is kept in the place of the answer it replaces; its file stays while another entry uses it", () => {
  const sha = (c: string) => c.repeat(64);
  const list = [
    { namespace: "urn:a", location: "a.xsd", to: { repo: "r", path: "a.xsd" } },
    { namespace: "urn:b", location: "https://schemas.example/b.xsd", to: { url: "https://schemas.example/b.xsd", sha256: sha("1"), at: "2026-11-01" } },
    { namespace: "urn:c", location: "c.xsd", to: { url: "https://schemas.example/b.xsd", sha256: sha("1"), at: "2026-11-01" } },
  ];
  const again = withDownload(list, "urn:b", "https://schemas.example/b.xsd", { url: "https://schemas.example/b.xsd", sha256: sha("2"), size: 9, at: "2026-11-24" });
  expect(again.map((p) => p.namespace)).toEqual(["urn:a", "urn:b", "urn:c"]);
  expect(again[1]!.to).toEqual({ url: "https://schemas.example/b.xsd", sha256: sha("2"), at: "2026-11-24" });
  // The old file still answers urn:c; once none uses it, it can go.
  expect(stillUsed(again, sha("1"), -1)).toBe(true);
  expect(stillUsed(again, sha("1"), 2)).toBe(false);
  expect(downloadedSha(`@download/${sha("a")}`)).toBe(sha("a"));
  expect(downloadedSha("@download/../x")).toBeNull();
  expect(downloadedSha(`@repo/r/${sha("a")}`)).toBeNull();
});
