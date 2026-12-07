import { expect, test } from "vitest";

import type { SiteSetting } from "../../ipc/site";
import { fillsAs, opensInside } from "./web";

const SITE: SiteSetting = {
  source: "pw", open_inside: true, base: "https://pw.example", own: "https://pw.example", allowed: [], suggested: [],
  kept_since: null, offered: true, persists: true, sign_in_user: null, own_sign_in: null, confined: true,
};

test("inside needs the toggle on and sites offered; the sign-in is the saved one, else the source's own when on", () => {
  expect(opensInside(SITE)).toBe(true);
  expect(opensInside({ ...SITE, open_inside: false })).toBe(false);
  expect(opensInside({ ...SITE, offered: false })).toBe(false);
  expect(opensInside(undefined)).toBe(false);
  expect(fillsAs(SITE)).toBeNull();
  expect(fillsAs({ ...SITE, own_sign_in: { user: "mara", on: true } })).toBe("mara");
  expect(fillsAs({ ...SITE, own_sign_in: { user: "mara", on: false } })).toBeNull();
  expect(fillsAs({ ...SITE, sign_in_user: "admin", own_sign_in: { user: "mara", on: false } })).toBe("admin");
});
