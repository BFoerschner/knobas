/**
 * The launcher row (#2421): three cells, the monogram coloured by the state's
 * tone, and everything drawn as text.
 *
 * Mounted directly; the cell rule per kind is `cells.ts`'s and is witnessed
 * through the launcher in `Launcher.test.svelte.ts`.
 */
import { flushSync, mount, unmount } from "svelte";
import { expect, test, vi } from "vitest";

import Row from "./Row.svelte";

function render(over: Record<string, unknown> = {}) {
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(Row, {
    target,
    props: {
      monogram: "PG",
      kindName: "Page",
      cell: "Engineering",
      title: "SEPA payout retry design",
      id: "opt-0",
      selected: false,
      onopen: vi.fn(),
      onhover: vi.fn(),
      ...over,
    },
  });
  flushSync();
  return {
    target,
    done: () => {
      unmount(app);
      target.remove();
    },
  };
}

test("a cell or title that looks like markup is drawn as text", () => {
  const { target, done } = render({ cell: "<b>ENG</b>", title: '<img src=x onerror="alert(1)">' });
  expect(target.textContent).toContain("<b>ENG</b>");
  expect(target.querySelectorAll("b, img")).toHaveLength(0);
  done();
});
