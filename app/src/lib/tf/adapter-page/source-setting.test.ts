/** A setting of an adapter page chosen again before the first choice is stored (#2863): the last one is what is drawn and stored. */
import { expect, test } from "vitest";

import { createSourceSetting } from "./source-setting.svelte";

/** A backend that answers each write when the test says so. */
function slowly() {
  const asked: { value: string; answer: () => void; fail: () => void }[] = [];
  const write = (_key: string, value: string) =>
    new Promise<string>((resolve, reject) => asked.push({ value, answer: () => resolve(value), fail: () => reject(new Error("no")) }));
  return { asked, write };
}
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

test("the first choice's answer does not take the second one back, and they are written one after the other", async () => {
  const setting = createSourceSetting<string>();
  const { asked, write } = slowly();
  const unread = () => new Promise<string>(() => {});
  void setting.choose("desk", "grid", write);
  void setting.choose("desk", "changes", write);
  expect(setting.get("desk", unread)).toBe("changes");
  expect(asked.map(({ value }) => value), "the second waits for the first").toEqual(["grid"]);
  asked[0]!.answer();
  await settled();
  expect(setting.get("desk", unread), "still the last choice").toBe("changes");
  expect(asked.map(({ value }) => value)).toEqual(["grid", "changes"]);
  asked[1]!.answer();
  await settled();
  expect(setting.get("desk", unread)).toBe("changes");
});

test("a choice that could not be stored puts back what the backend holds, unless another was made since", async () => {
  const setting = createSourceSetting<string>();
  const { asked, write } = slowly();
  setting.get("desk", () => Promise.resolve("grid"));
  await settled();
  const failed = [setting.choose("desk", "at_step", write), setting.choose("desk", "changes", write)].map((one) => one.catch(() => "failed"));
  asked[0]!.fail();
  await settled();
  expect(setting.get("desk", () => Promise.resolve("grid")), "the one made since stands").toBe("changes");
  asked[1]!.fail();
  expect(await Promise.all(failed)).toEqual(["failed", "failed"]);
  expect(setting.get("desk", () => Promise.resolve("grid")), "never the one that was not stored").toBe("grid");
});
