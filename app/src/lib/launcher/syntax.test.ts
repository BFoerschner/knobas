/**
 * The launcher's filter tokens: a typed `#` letter is added to the filter token
 * it belongs to, and a `#word` that is no filter letters is not one.
 */
import { expect, test } from "vitest";

import { SYNTAX, addFilter } from "./syntax";

/** The table's row for `token`. */
function row(token: string) {
  const found = SYNTAX.find((entry) => entry.token === token);
  if (!found) throw new Error(`no row ${token}`);
  return found;
}

test("a #word that is not filter letters is no filter token, so the letter goes first", () => {
  expect(addFilter("#PAY-210", row("#t"), SYNTAX)).toBe("#t #PAY-210 ");
  // `#tx`: `x` is no letter, so `#tx` is the word `tx`.
  expect(addFilter("#tx", row("#r"), SYNTAX)).toBe("#r #tx ");
  expect(addFilter("#", row("#r"), SYNTAX)).toBe("#r # ");
});
