/**
 * Build chains (#857, R-9.13) on plain data: which steps of a long chain are
 * drawn around the run's own, and the short name of a repository.
 */
import { expect, test } from "vitest";

import { chainWindow, repositoryShortName } from "./chain";

test("a chain of up to seven steps draws every box; a longer one folds its middle around the run's own", () => {
  expect(chainWindow(7, 3)).toEqual([0, 1, 2, 3, 4, 5, 6]);
  // Step 64 of 70: the first, 62 to 66 around it, the last.
  expect(chainWindow(70, 63)).toEqual([0, null, 61, 62, 63, 64, 65, null, 69]);
  // Near an end, a gap of one step draws the step, not a fold.
  expect(chainWindow(10, 3)).toEqual([0, 1, 2, 3, 4, 5, null, 9]);
  expect(chainWindow(10, 0)).toEqual([0, 1, 2, null, 9]);
  expect(chainWindow(10, 9)).toEqual([0, null, 7, 8, 9]);
  // No step of the run's own: the first steps and the last.
  expect(chainWindow(10, -1)).toEqual([0, 1, 2, 3, 4, null, 9]);
});

test("a repository named by its address is its own name; any other name is itself", () => {
  expect(repositoryShortName("https://git.example.com/org/very-long-repo.git#refs/heads/main")).toBe("very-long-repo");
  expect(repositoryShortName("ssh://git@git.example.com:7999/team/sub/repo.git")).toBe("repo");
  expect(repositoryShortName("git@github.com:acme/widgets.git")).toBe("widgets");
  expect(repositoryShortName("http://gitea.example/tidewater/payout-service/")).toBe("payout-service");
  expect(repositoryShortName("https://git.example.com/")).toBe("https://git.example.com/");
  expect(repositoryShortName("payout-service")).toBe("payout-service");
  expect(repositoryShortName("Payouts / main repo")).toBe("Payouts / main repo");
});
