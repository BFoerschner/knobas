/** A setting of an adapter page chosen again before the first choice is stored (#2863): the last one is what is drawn and stored. */
import { expect, test } from "vitest";

import { createSourceSetting } from "./source-setting.svelte";

/** A backend that answers each write when the test says so. */
function slowly<T = string>() {
  const asked: { value: T; answer: () => void; fail: () => void }[] = [];
  const write = (_key: string, value: T) =>
    new Promise<T>((resolve, reject) => asked.push({ value, answer: () => resolve(value), fail: () => reject(new Error("no")) }));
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

test("a choice that fails puts back the last one that was stored, the source's default (null) too, and holds up no other source", async () => {
  const setting = createSourceSetting<string | null>();
  const { asked, write } = slowly<string | null>();
  const read = () => Promise.resolve("5s");
  setting.get("desk", read);
  await settled();
  const first = setting.choose("desk", null, write);
  const second = setting.choose("desk", "1m", write).catch(() => "failed");
  void setting.choose("yard", "2s", write);
  expect(asked.map(({ value }) => value), "the yard's write waits for none of the desk's").toEqual([null, "2s"]);
  asked[0]!.answer();
  expect(await first).toBeNull();
  await settled();
  asked[2]!.fail();
  expect(await second).toBe("failed");
  expect(setting.get("desk", read), "the default stored before it, not the one read at first").toBeNull();
});

test("a choice that fails before the setting was ever read asks the backend what it holds", async () => {
  const setting = createSourceSetting<boolean>();
  let reads = 0;
  const read = () => {
    reads += 1;
    return reads === 1 ? Promise.reject(new Error("the backend is starting")) : Promise.resolve(false);
  };
  setting.get("desk", read);
  await settled();
  const thrown = () => {
    throw new Error("no bridge");
  };
  await expect(setting.choose("desk", true, thrown)).rejects.toThrow("no bridge");
  expect(setting.get("desk", read), "never the choice that was not stored").toBeUndefined();
  await settled();
  expect(setting.get("desk", read)).toBe(false);
});

test("a read answered after the choice does not take it back, and is what a failed write puts back", async () => {
  const setting = createSourceSetting<string>();
  const { asked, write } = slowly();
  let answer = (_: string) => {};
  const read = () => new Promise<string>((resolve) => (answer = resolve));
  setting.get("desk", read);
  const chosen = setting.choose("desk", "changes", write).catch(() => "failed");
  answer("grid");
  await settled();
  expect(setting.get("desk", read)).toBe("changes");
  asked[0]!.fail();
  expect(await chosen).toBe("failed");
  expect(setting.get("desk", read)).toBe("grid");
});
