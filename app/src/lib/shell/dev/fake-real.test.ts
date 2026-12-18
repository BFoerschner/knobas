// `?fake-real=<port>&fake-real-lanes=<n>` (#3048): the calls to the windowless backend spread over n ports, so headless
// Chrome's six connections a port do not hold a page's call behind reads the stand-in holds.
import { afterEach, expect, it, vi } from "vitest";
import { pickableValues, realBackend } from "./fake-tauri";

afterEach(() => vi.unstubAllGlobals());

const answering = () => {
  const fetch = vi.fn(async (_url: string, _init?: RequestInit) => new Response(JSON.stringify({ ok: 1 })));
  vi.stubGlobal("fetch", fetch);
  return fetch;
};
const ports = (fetch: ReturnType<typeof answering>) => fetch.mock.calls.map(([url]) => new URL(url).port);

it("sends each call to the next lane's port in turn", async () => {
  const fetch = answering();
  const backend = realBackend(5440, {}, 3);
  for (const cmd of ["sync_status", "page_held", "page_view", "page_rail"]) await backend[cmd]!({});
  expect(ports(fetch)).toEqual(["5440", "5441", "5442", "5440"]);
});

it("sends every call to the one port without lanes", async () => {
  const fetch = answering();
  const backend = realBackend(5431, {});
  await backend.sync_status!({});
  await backend.page_view!({});
  expect(ports(fetch)).toEqual(["5431", "5431"]);
});

it("leaves the reader to pick a values by step block's view (`?fake-page-views`), over the real backend too", async () => {
  const block = { type: "values_by_step", view: "step_by_step", pick: "step", columns: [], writes: [] };
  vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ ok: { sections: [{ blocks: [block] }] } }))));
  const backend = pickableValues(realBackend(5431, {}));
  const left = { sections: [{ blocks: [{ type: "values_by_step", columns: [], writes: [] }] }] };
  expect(await backend.page_view!({})).toEqual(left);
  expect(await backend.page_held!({})).toEqual(left);
  expect(await backend.page_rail!({}), "only a page's view is changed").toEqual({ sections: [{ blocks: [block] }] });
});
