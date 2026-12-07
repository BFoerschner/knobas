import { expect, test } from "vitest";
import { readSecretsInMemory } from "./secret-store";

test("a failed app_status reads as the keychain", async () => {
  expect(await readSecretsInMemory(() => Promise.reject(new Error("no")))).toBe(false);
  expect(await readSecretsInMemory(() => Promise.resolve({ secrets_in_memory: true } as never))).toBe(true);
});
