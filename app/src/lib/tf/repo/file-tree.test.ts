/**
 * The Files tab's tree, its pure half (#2311): what *Go to file* finds, how
 * the arrow keys move through the rows drawn, and what the file header and
 * the last-commit strip say.
 */
import { expect, test } from "vitest";

import { goToFile, graftedPaths } from "./file-tree";

const PATHS = ["README.md", "Cargo.toml", "src/main.rs", "src/sepa/retry.rs", "docs/retry-policy.md", "tests/sepa_retry.rs"];

test("go to file narrows every path to the ones holding each word, names first", () => {
  expect(goToFile(PATHS, "retry")).toEqual(["src/sepa/retry.rs", "docs/retry-policy.md", "tests/sepa_retry.rs"]);
  expect(goToFile(PATHS, "sepa retry")).toEqual(["src/sepa/retry.rs", "tests/sepa_retry.rs"]);
  expect(goToFile(PATHS, "RETRY.RS")).toEqual(["src/sepa/retry.rs", "tests/sepa_retry.rs"]);
  expect(goToFile(PATHS, "nothing")).toEqual([]);
  expect(goToFile(PATHS, "  ")).toEqual([]);
});

test("go to file with a graft on drops the folder's real paths and adds its generated ones", () => {
  const real = ["README.md", "apps/order-flow/main.lcproj", "apps/order-flow-old/old.lcproj"];
  const found = graftedPaths(real, [{ folder: "apps/order-flow", files: [{ path: "docs/index.md" }] }]);
  expect(found).toEqual(["README.md", "apps/order-flow-old/old.lcproj", "apps/order-flow/docs/index.md"]);
});
