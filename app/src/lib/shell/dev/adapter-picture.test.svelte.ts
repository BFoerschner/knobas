/**
 * A transfer's *Diagram* tab over the fake (spec #2857, #2866): a *picture* block, its flow's image with the steps the
 * transfer took marked on their boxes. The image is a loose file, read when the tab draws it and never by a watch read.
 * jsdom lays nothing out, so a mark's place is read as the share of the picture its box is given, which holds at every
 * width; how it looks is the shots'.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { SourceView, ViewBlock } from "../../ipc/entity";
import { frameLoose } from "../../ipc/sources";
import { STOPPED_COUNT } from "./fake/views/adapter-page";
import { drawPicturesAs, pictureBytes } from "./fake/views/pictures";
import { advanceWatch, fakeClock, notes, openPage, press, reads, shown, steps, text, timeline, title, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

// jsdom makes no blob URLs: each is named for its blob's type, and the ones let go are kept.
const gone: string[] = [];
beforeEach(() => {
  let n = 0;
  gone.length = 0;
  URL.createObjectURL = vi.fn((blob: Blob) => `blob:${++n}:${blob.type}`);
  URL.revokeObjectURL = vi.fn((url: string) => void gone.push(url));
});
afterEach(() => {
  Reflect.deleteProperty(URL, "createObjectURL");
  Reflect.deleteProperty(URL, "revokeObjectURL");
});

const at = (key: string, tab = "diagram") => `${YARD}/transfer/${key}?tab=${tab}`;
const image = () => shown()?.querySelector<HTMLImageElement>(".tf-picture img") ?? null;
/** What stands in the picture's place where it is not drawn. */
const why = () => text(shown()?.querySelector(".tf-picture-why"));
const marks = () => [...(shown()?.querySelectorAll<HTMLElement>(".tf-picture-mark") ?? [])];
/** A mark as it is drawn: what its badge says, its tone, and its box in the pixels of a picture of `w` by `h`. */
const drawn = (w: number, h: number) =>
  marks().map((mark) => {
    const px = (side: "left" | "top" | "width" | "height", of: number) => {
      const share = mark.style[side];
      expect(share, `${side} is a share of the picture, so it holds at every width`).toMatch(/%$/);
      return Math.round((parseFloat(share) / 100) * of);
    };
    const tone = ["ok", "info", "warn", "err", "muted"].find((one) => mark.classList.contains(`tf-${one}`));
    return `${text(mark)} ${tone} ${px("left", w)},${px("top", h)} ${px("width", w)}x${px("height", h)}`;
  });

/** `handlers` with every byte read counted, by key, and answered by `answer` where it gives one. */
function counting(asked: string[], answer: () => Uint8Array | null = () => null): (handlers: Handlers) => Handlers {
  return (handlers) => ({
    ...handlers,
    loose_bytes: (args) => {
      asked.push((args["file"] as { key: string }).key);
      return answer() ?? handlers["loose_bytes"]!(args);
    },
  });
}

/** `handlers` whose transfer's *Diagram* draws the picture `change` makes of its own. */
const redrawn =
  (change: (block: Extract<ViewBlock, { type: "picture" }>) => void) =>
  (handlers: Handlers): Handlers => ({
    ...handlers,
    page_view: (args) => {
      const answer = structuredClone(handlers["page_view"]!(args)) as SourceView | null;
      for (const block of answer?.sections.flatMap((section) => section.blocks) ?? []) if (block.type === "picture") change(block);
      return answer;
    },
  });

test("Diagram draws the flow's picture with each step the transfer took marked on its box, the one it stopped at in its tone and a loop's once with its passes", async () => {
  const asked: string[] = [];
  await openPage(at(STOPPED_COUNT), counting(asked));
  await until(() => image() !== null, "the picture never drew");
  expect(image()!.src).toBe("blob:1:image/png");
  expect(image()!.alt).toBe("Count/model");
  expect(drawn(1020, 148)).toEqual([
    "1 ok 60,66 148x48",
    // Three passes ran the loop's steps; it stopped in the third, at *Compare*. *Close* was never reached.
    "2×3 ok 248,66 148x48",
    "3×3 ok 436,66 148x48",
    "4×3 err 624,66 148x48",
  ]);
  // Said on hover and to a screen reader, as a step's tip is.
  const tips = [
    "Open, step 1 of 5",
    "Locate, step 2 of 5, pass 3",
    "Scan, step 3 of 5, pass 3",
    "Compare, step 4 of 5, pass 3. Compare failed. The bay holds one container more than its plan.",
  ];
  expect(marks().map((mark) => mark.title)).toEqual(tips);
  expect(marks().map((mark) => mark.getAttribute("aria-label"))).toEqual(tips);
  expect(asked).toEqual(["model-count"]);
});

/** A mark's shape as it is drawn, in the picture's pixels from its box's corner; `null` where it is its box's frame. */
const shapeOf = (mark: HTMLElement) => {
  const drawing = mark.querySelector("svg.tf-picture-shape");
  if (drawing === null) return null;
  const it = drawing.firstElementChild!;
  const of = (...names: string[]) => names.map((name) => it.getAttribute(name)).join(" ");
  // Stretched over the mark's box, which is its share of the picture, so it stays on its item at every width.
  expect(drawing.getAttribute("preserveAspectRatio")).toBe("none");
  const [, , w, h] = drawing.getAttribute("viewBox")!.split(" ").map(Number);
  return `${it.localName} ${it.localName === "rect" ? of("width", "height", "rx") : it.localName === "ellipse" ? of("cx", "cy", "rx", "ry") : of("points")} in ${w}x${h}`;
};

test("a step's mark is a box with its picture's round corners", async () => {
  await openPage(at(STOPPED_COUNT));
  await until(() => marks().length === 4, "the marks never drew");
  expect(marks().map(shapeOf)).toEqual(Array(4).fill("rect 148 48 5 in 148x48"));
});

test("a mark of each shape lies on its item, its badge where the shape begins, and one with no shape is its box's frame", async () => {
  const sheet = document.createElement("style");
  sheet.textContent = readFileSync(resolve("src/lib/tf/css/blocks.css"), "utf8");
  document.head.append(sheet);
  try {
    await openPage(at(STOPPED_COUNT), (handlers) => {
      drawPicturesAs("shapes");
      return handlers;
    });
    await until(() => marks().length === 6, "the marks never drew");
    expect(drawn(880, 130)).toEqual(["1 ok 30,45 40x40", "2×3 ok 110,41 148x48", "3 info 300,35 60x60", "4×12 warn 402,37 140x56", "5 muted 584,41 148x48", "6 err 774,45 40x40"]);
    expect(marks().map(shapeOf)).toEqual([
      "ellipse 20 20 20 20 in 40x40",
      "rect 148 48 14 in 148x48",
      "polygon 30,0 60,30 30,60 0,30 in 60x60",
      "ellipse 70 28 70 28 in 140x56",
      null,
      "ellipse 20 20 20 20 in 40x40",
    ]);
    // A shape's line keeps its width as the shape is stretched; the one with no shape has its box's frame, as before #2902.
    for (const mark of marks()) {
      const drawing = mark.querySelector("svg.tf-picture-shape");
      // The frame by its class: jsdom computes no border whose colour is a variable.
      expect(mark.classList.contains("tf-picture-frame")).toBe(drawing === null);
      if (drawing === null) {
        expect(getComputedStyle(mark.querySelector(".tf-picture-badge")!).left).toBe("-10px");
        continue;
      }
      expect(getComputedStyle(drawing).getPropertyValue("stroke-width")).toBe("2px");
      expect(getComputedStyle(drawing.firstElementChild!).getPropertyValue("vector-effect")).toBe("non-scaling-stroke");
    }
    // Where each badge's middle stands, on a picture at its own width and at half of it: its place is a share of the box.
    for (const scale of [1, 0.5]) {
      const middle = (n: number, w: number, h: number): [number, number] => {
        const { left, top, transform } = getComputedStyle(marks()[n]!.querySelector(".tf-picture-badge")!);
        expect([left, top].every((side) => /^([\d.]+%|0px)$/.test(side)), `${left} ${top} follows the box`).toBe(true);
        expect(transform).toBe("translate(-50%, -50%)");
        return [(parseFloat(left) / 100) * w * scale, (parseFloat(top) / 100) * h * scale];
      };
      expect(middle(1, 148, 48), "a box's corner").toEqual([0, 0]);
      expect(middle(2, 60, 60), "the middle of a diamond's upper-left side").toEqual([15 * scale, 15 * scale]);
      for (const [n, w, h] of [[0, 40, 40], [3, 140, 56]] as const) {
        const [x, y] = middle(n, w, h);
        const [rx, ry] = [(w / 2) * scale, (h / 2) * scale];
        expect(((x - rx) / rx) ** 2 + ((y - ry) / ry) ** 2, "on an ellipse's outline").toBeCloseTo(1, 3);
        expect(x < rx && y < ry, "at its upper left").toBe(true);
      }
    }
  } finally {
    sheet.remove();
  }
});

test("a press on a mark opens Trace at the entry that began its step last", async () => {
  await openPage(at(STOPPED_COUNT));
  await until(() => marks().length === 4, "the marks never drew");
  press(marks()[3]!);
  await until(() => timeline().length > 0, "the trace never opened");
  expect(location.hash).toBe(`${YARD}/transfer/${STOPPED_COUNT}?entry=9&tab=trace`);
  expect(text(shown()!.querySelector("[aria-current=true]"))).toContain("Step 4 of 5, pass 3");
});

test("a watch read of a running transfer moves its marks on and reads no byte: the picture stays the same image", async () => {
  fakeClock();
  const asked: string[] = [];
  let further = false;
  await openPage(at("reefer-89806319"), (handlers) =>
    redrawn((block) => {
      if (further) block.marks = [{ ...block.marks![0]!, tone: "ok" }, { ...block.marks![0]!, x: 248, label: "2" }];
    })(counting(asked)(handlers)),
  );
  await until(() => image() !== null, "the picture never drew");
  const before = image()!;
  expect(drawn(832, 116)).toEqual(["1 info 60,34 148x48"]);
  further = true;
  reads.length = 0;
  await advanceWatch(2_000);
  await until(() => marks().length === 2, "the watch never moved the marks on");
  expect(drawn(832, 116)).toEqual(["1 ok 60,34 148x48", "2 info 248,34 148x48"]);
  expect(reads.length, "the watch read the view").toBeGreaterThan(0);
  expect(asked, "and no byte").toEqual(["model-discharge"]);
  expect(image() === before && gone.length === 0, "the image drawn stays").toBe(true);
});

test("the flow whose picture is smaller than its steps' boxes shows the picture alone, under the source's note", async () => {
  await openPage(at("rail-89806317"));
  await until(() => image() !== null, "the picture never drew");
  expect(title()).toContain("Restow");
  expect(marks()).toEqual([]);
  expect(notes().map((note) => note.words)).toEqual(["The yard draws Restow's picture smaller than it measures its steps, so no step is marked on it."]);
});

test.each([
  ["too large", () => frameLoose({ outcome: "too_large", size: 3 * 1024 * 1024, cap: null }), "Not read: the picture is 3.0 MB, more than the source hands over (its own limit or its server's)."],
  ["gone", () => frameLoose({ outcome: "gone" }), "The picture is no longer on the server, and nothing kept it."],
])("a picture that is %s is a line in its place, its marks not drawn, and the page's other tabs work", async (_, answer, words) => {
  await openPage(at(STOPPED_COUNT), counting([], answer));
  await until(() => why() !== "", "nothing was said");
  expect(why()).toBe(words);
  expect([image(), marks()]).toEqual([null, []]);
  expect(steps().length, "the head stands").toBeGreaterThan(0);
  press(shown()!.querySelector('nav a[href$="tab=trace"]')!);
  await until(() => timeline().length > 0, "the trace never opened");
});

test("a picture whose read fails says why in its place, and reads again on a press", async () => {
  let down = true;
  await openPage(at(STOPPED_COUNT), counting([], () => {
    if (down) throw { code: "unreachable", message: "the yard did not answer", source_id: null };
    return null;
  }));
  await until(() => why() !== "", "nothing was said");
  expect(why()).toContain("Could not read the picture: the yard did not answer");
  down = false;
  press([...shown()!.querySelectorAll("button")].find((one) => text(one) === "Read again")!);
  await until(() => image() !== null, "the picture never drew");
  expect(why()).toBe("");
});

test("an SVG is drawn as an image, never inline, and one whose bytes are no image says so", async () => {
  const svg = '<svg width="10" height="10"><script>alert(1)</script><rect width="10" height="10"/></svg>';
  await openPage(at(STOPPED_COUNT), (handlers) =>
    redrawn((block) => (block.file.content_type = "image/svg+xml"))(counting([], () => frameLoose({ outcome: "read" }, new TextEncoder().encode(svg)))(handlers)),
  );
  await until(() => image() !== null, "the picture never drew");
  expect(image()!.src).toBe("blob:1:image/svg+xml");
  expect(shown()!.querySelector(".tf-picture svg:not(.tf-picture-shape)"), "no SVG but the marks' own shapes").toBeNull();
  image()!.dispatchEvent(new Event("error"));
  await until(() => why() !== "", "nothing was said");
  expect(why()).toBe("Could not draw the picture: its bytes are no image knobas can draw.");
  expect(marks()).toEqual([]);
});

test("a picture whose size the source does not know takes it from the image, and is marked once it has it", async () => {
  await openPage(at(STOPPED_COUNT), redrawn((block) => {
    delete block.width;
    delete block.height;
  }));
  await until(() => image() !== null, "the picture never drew");
  expect(marks()).toEqual([]);
  Object.defineProperties(image()!, { naturalWidth: { value: 1020 }, naturalHeight: { value: 148 } });
  image()!.dispatchEvent(new Event("load"));
  await until(() => marks().length === 4, "the marks never drew");
  expect(drawn(1020, 148)[3]).toBe("4×3 err 624,66 148x48");
});

test("leaving the tab lets the image go and reads nothing again", async () => {
  const asked: string[] = [];
  await openPage(at(STOPPED_COUNT), counting(asked));
  await until(() => image() !== null, "the picture never drew");
  press(shown()!.querySelector('nav a[href$="tab=trace"]')!);
  await until(() => timeline().length > 0, "the trace never opened");
  expect(gone).toEqual(["blob:1:image/png"]);
  expect(asked).toEqual(["model-count"]);
});

test("the fake's pictures are the fixture's own", () => {
  for (const flow of ["Discharge", "Load", "Restow", "Count", "Tally"]) {
    const own = readFileSync(resolve(`../crates/knobas-wasm-fixture/src/pictures/${flow.toLowerCase()}.png`));
    expect(Buffer.from(pictureBytes(flow)).equals(own), flow).toBe(true);
  }
});
