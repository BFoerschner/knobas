/**
 * `?fake-ipc`: the picture of each flow (spec #2857, #2866), as the fixture's 1.14.0 build draws a transfer's *Diagram*
 * tab (`crates/knobas-wasm-fixture/src/pictures.rs`, whose PNGs these bytes are, in base64): black ink on nothing, so
 * it is drawn for white paper. The marks are the steps the transfer's trace reached, a loop's once with how many passes
 * ran it, the one it stands or stopped at in the tone the trace ends in, each with its name and state as its tip and
 * opening *Trace* at the entry that began its step last. Each is a box, its corners as round as the picture draws them.
 * `Restow`'s picture is smaller than its steps' boxes, so it stands alone under a note.
 *
 * The fixture's steps are all boxes. `?fake-page-picture=shapes` (#2902) draws every transfer a picture with an item of
 * each shape a mark can take instead, and one its mark names no shape for. `?fake-page-picture=big` and `=small` (#2981)
 * make the model a drawing of 4,000 × 3,000 px and one of 400 × 500 px, an SVG of steps in a grid, for a shot of the
 * dialog's room; in the big one the step the address is on stands far from the middle, and a mark says forty facts.
 */
import { onFakeReset } from "../../fake-seed";
import type { PictureMark, Tone, ViewBlock } from "../../../../ipc/entity";
import { frameLoose } from "../../../../ipc/sources";
import { endsOf, kindOf, openedOf, STEP_PICK, VARIABLES_TAB, type Entry } from "./variables";

/** The value of `tab` that opens a transfer's *Diagram* tab. */
export const DIAGRAM_TAB = "diagram";

/** What a picture's key starts with, before its flow's name. */
const KEY = "model-";
/** A step's box, which stand in a row, `STRIDE` apart from `LEFT` on, as the fixture's. */
const [LEFT, STRIDE, WIDE, HIGH] = [60, 188, 148, 48];
/** How round the pictures draw a box's corners, in pixels. */
const RADIUS = 5;

const PICTURES: Readonly<Record<string, { width: number; height: number; top: number; base64: string }>> = {
  Discharge: { width: 832, height: 116, top: 34, base64: "iVBORw0KGgoAAAANSUhEUgAAA0AAAAB0BAMAAABeTk9XAAAAMFBMVEUAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABaPxwLAAAAEHRSTlMAESIzRFVmd4iZqrvM3e7/dpUBFQAABUFJREFUeNrtnFFoW1UYx78ka3ubre1dFfYgM9dNmC+yTAZjCEt980FJfBEU4XY+VJBisoniUEjAqqMI6ZyCL+0tjLqhsMbtFgvORVG7ga7Ng9LNPrT6YlaRFrt2N13bIzdJa9om95xTbmzE/++lvZfbP+eeHzk59zu3hwgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAMC2cORTVziJdLl0URT2w5cucIUlkC6TLkwy4c4HUbGQLpMuitdya6hMBpEuni5Mw6xbzWiJIV08XRj/1241Y1c/0sXTxQWl3GrGzn6ki6dDEARBEARBELoQgpAOQRAEQRAEQdUXlBI7919Jr2bP+F56vVx97vnJ5QEIqgFBdWOMLUU2Xfc4Y4xdhqBtF+QxbBM5daM2lify/xO0uwqCWg9tve0PsJUL3TPs8w2XhQqC5tZODHOb0cLYzdXf76deqWYMO3ehxyIK5FfEwlrxlHfetfQizf1ETT3KvR0qybfdsWfqGbtE+9cOx8XShws/DHuNVWG5DZelC4Lu/XPC4gq69sbY6rKirskJyqeLCNK3IoiTXiLIH2v+NhAh+bY79kx45Mkl6ls7zIql53OpjuVvVN8wmBVHuJIxLs0snqAeaspsVZCdXj1BzuklgogCMWlB3J4xNDI0eUF2Lu0qvKSgsPULTv5VQf0lHymLK2hnht76Rav/6Prkd72d06rMTTKLK+jUC9Oqru25+gntGb3svXvxe5fSSwQ1nkjfGhuXFcTrmUGVjh6YuVR38QvVl76mZunNNiFBtqHQSuFoZm7dVU2rgjKlY57lLOjc4Xi7P9f5m8KGjJNG1ugRfxzjpBcEGb8P9uta8p3BNqNj1MvOT2rupJd+B52JDsQ/lHuU5KfHR4K04+rx8EAycXDESGSVBZH0fC5FF4uSFzZ+4ReYXX1fa8Y+WuZMElaCoZjHUuZJ1wzNn3FqxvS6t8E46UVBmj+ja+9RIHaDHtm3SKGIO+nrJgmBdv4QJ5veMMPOUh89R00pQ2vMZI2ISHo+14oX30ZJ3q0k6LOSyyccBZ1pferX6IXT08os6VofKVOSNznBEWRH6pqvezIWv/2Md4EC7e6kuyHIOd33Mgv2kffUWOqGPVotq8KCfqogqPwQZ/K+g3zz8Y9Pv6tM5ScJzoI2DxNO6YtEoVhvXpAxrMd876+0zjsJkkuXFSSZ7ukiCif6KHq9MzVhC3J8h27dEGdWGuLKThJM7iSh/o4eode2JsgxfVSleFte0EMWHYy9TaEX5QSZVE1BnPQ/Cp//H6kplabGVNY/JyjIrDhJKDfNNnnT7KFn05kHfz56R5mi8HFZQc7punlkiQqCFvePJa48EX1MSpApUAVpHuno2GsL+kBWEC89efbhdDAZ/Gqf8U34XDSR9fypCgkyK0+zyzyomgKVhFuqb3KlXZmivQuSgjjp9Xatw44Ma6+w7vljLOeVEWSKlKmaGWOP9rS0+3OSgrjpCmNDdOyvp9n5XAO7rY6TnhARZDo8qG4u9XQJ1uJ8hbKTKneT3HTvWjXLEyTNc1hzNV2uGieffl8w3yWHaDe1kmh6l2Opp+rFUizYCaZXKJZWfbkBggTTKyw3VH3BDoJE0yss2JUFXbgd6RWWvCGodtKFQRdCENIhCIIgCIIgqNqCepAung5BEARB/44g/KN8bf8bPraaoNreyMLn3oYnGtLF0yX+Gtsd1fRmStgwrNa3I6MD7mxb9yrS5dIBAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABUm78BkuUI41nEM3kAAAAASUVORK5CYII=" },
  Load: { width: 1020, height: 116, top: 34, base64: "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" },
  Restow: { width: 290, height: 52, top: 34, base64: "iVBORw0KGgoAAAANSUhEUgAAASIAAAA0BAMAAADcaCi3AAAAMFBMVEUAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABaPxwLAAAAEHRSTlMAESIzRFVmd4iZqrvM3e7/dpUBFQAAAedJREFUeNpjYBgFo2AUjIJRMApGwQgGTMb4gQDRKhXgKhmJVonNQR3l+MFUuNIKAirb4SojCajswOckNgcCYcgB082aQEAlWwDMlw0EVLIU4JHkFCBkD8zJ7AYEVDLD7GEh5HbGCYPORQvwSHKNuginiwQGhYtUEJku71/BIHCR9v/fMCdx/P//A0Q7oLjIjLGBgQOkoQDTRRzoLuJkcC4NwOYiDjQXFUFUY7iogYHxtqPPBaiQ/f///0EW7G9AzmvmjFPLpdgbLRx3GGC4iL8DzUVcDCbXL2FzEf8PVBcVM1gEpEu1YuT+Hw3sFxkYn0GF6v///98aGhp6//8qFBfNNPNSSZ8SuBEp5XGA1IWGxv9fg+6ikAmoCZR5KVTlbzQXBR1abCOFnDoYt4aGhv7/tWoCA8MqDBfdRlKpyVQpGuVZbrapAZuLbhPtoltoLlp2MDKLA9NFf7uQXASKNVBs7N+CHGtcay1FozxXVSxCdhEs1ragxRrvzJQJm7DG2hbUWKuatuLKiihUF4Fi7bcDcqzBUnYLapkNYjMyMGLLayxE5zUWjLyGbiTERQ4oKRuR+we0XkPK/YgScmBrWhWF0bofl4saRttHFLmIfUBatQlDquU/+HpHo2AUjIJRMApGwSgY7gAA5xog+LxseqYAAAAASUVORK5CYII=" },
  Count: { width: 1020, height: 148, top: 66, base64: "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" },
  Tally: { width: 832, height: 148, top: 66, base64: "iVBORw0KGgoAAAANSUhEUgAAA0AAAACUBAMAAABIClTVAAAAMFBMVEUAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABaPxwLAAAAEHRSTlMAESIzRFVmd4iZqrvM3e7/dpUBFQAAB3pJREFUeNrtnW9sE2Ucx39td2u7P6yMSITFXIWEP0GzCiYGfQESX/DC0GmiUZSsYkR946YmEF/gJhItmOxqYpRETSdKMBDGlJqQTOlM0GSQbFOMEHAM4gsjbuv+tb2tax957jYYsPbutqs95Pt5AbR0X3rPZ/09zz13+0EEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAACAOwCbB2NgaaTWmZ51d/NfHSMYn4LT54MgS1e4JEGQlalKNy4aOEaf7PQSPdwXoLV9u2hx/y73751fEDkS0ZMkdJ2lw56qEMaqICwcX9/5Upe3a9xDjvQrsm1iWx9d3NHvzuwZI3KwgzFf7QEp5A+FfRirwpS4hBAnMdTlJSq9TNKC/SQJcXpt5TAdIXIkSQz1kGvIPZbEUBVKkGuIylpPXV3PVZwLRn0LP2WuISL3JWpS5qCyH2USRm29rRiqQglyD1J5a4cqKLgk/XHYPagsEqYEJSGosIKcIySGuKDybtp49zCFnSO0ZaUqKEFiKKWUuASGqlCC7KklYR8X5JSX9TlHl7HKicf+mPwEZTaEfeEnNjX7G6NYJBSIBG1icepQNhXYt7audF33JrZ/UtAYS9Bilprf76nuxlAV7EO0ZuoPq4nsXpuH7r32dws8REuxWwcAAAAAAMCtuNrySiNGeI6UpvLpJ4p9ujkLar190yEIgiAIQBAEQRAEQRAEQRCAoP8dH7RFU21tEGRZ/IwxJkOQdQscFzQIQZaliAtqhCDrEr0qCIsEa09CMgRZexIahCBrT0KNEGTtSQgnqtaehGQIsvYkNHi7C3rokCm8YdH0w+fzmd5yZdbpenGx02bc3vL9zHMx0rOl60YyaZHjkpFuJF0vdtPmUMmHdP3punGaNodW1CNdf7puStrNehtlzUjXn65fkGnrxNJmpOtPhyAIgiAIgiAMIQQhHYIgCIIgCILyL6hV33O3S3o+R8bx8vaZ9uc296YPQJAFBAldjE3U3PK6R/hNfMcgqOCCbGFuYuzmRloCU6iBoEILqmKZr/fG2Dc3vWydKuh6v+7jud8G768qKZabpj3rvKTzbRzXHkJ+43R8dgepnS4x9pPaq2+W6TkEVbRTdTeJfO63KwcgDOtKP67+FubXWF1s7KaXRVVBqetPyPkUpKTnFlQcDEqjsxtC7XTp/bdivo45pOcQVDJEdcPkD/ByddKAICWXBPW7svamYjZZ4abVuCi/KTZ/gni6ZhGSQrMcQs10yUP++o45pOcQVDxKLQmSvNcHV6cg5TbkMvUmBRe78YJTyZSg5mkfKVlL0PzvWn6mJlo18CGt6PmIhB/26RfEZE1BQopsn5/zVD3bznv0GxpCrXTJozT03fzP67zdv9L631h6DkGOJMnn6QQt6nnHFqHnzr0qJE4c0yWIG1qXUR/FbvzfIcqnBHVPr3myhqBKdjDmbbJPPN1Pndu7PLVney/pPB3TSJ+cF3+he/56u13MNPIe/QZO9rTTJQ81rO8oGn9G5u3+eet/E9OvOEabaMx2cUefPS6kdmYEtm9AR7qSS3Xj6qOjN7Z7rpgSNDh1v1aMP0prCBqndTVN7iHy13xFtb4empdd0I23iGmkq+vNXh81+IpGxXalR39OQUbTpdOdaeoQQnSBt/tfdXmyXJuT3uIc8q+JO0fIvyFe3k4DQoLqvNrpSq7cMPmtIiWzCTo87eUXNAQlSAw0lbWTWC/sjT0wxvvmGzjIC7kFlcaJjgb3JMR6pUe/UUE506V9wReog5Z/luIHorT+Ny+97r5mcftwiRwMb42L9dQiDFOtT6eg37IImrnERbJ/kJ0jRFF7nAsqbyWx/uLBhtVJchkpcRGNEsfvPIsGg7vFgNKj32CJi2iVOKKO4on3TvN2/7z1v9e89OqGQMmp7lI5GNzABTUJw+T36StxkWwlbsZFQiTHVCgkydanCiodpNqn4lTrS1G5AUERjZM9gS/5wx77u2JA6dFvTJBGuiqorJ0u8Hb/93fTRo956fNi3uJMyD1EK1bHK1qpU7+gSNZFwkzL7EiuxaSt68Xn46ogQa7sLEreFasJPynpFxTROhuvTm7btnXdl49fFgNKj35DgrTSVUGlv66c4O3+eet/E9PdabKzGsf4g52Vcbe8NqNbUCT7MnuGE9VI7tOxKpYJqIKogZ2ho5ktQ1Xsb92CIprbJXxvI17M0j4xoPToNyJIM10VVNQ73hDaxPbz1v8mpgsyUa+H6tgZe9wWnjiiV1Akx4nqrVs9u7V2nBZcq9q8cb7NS15aqvsgNdOv/SvKkV3r0W9yusOjtvvnR2B6uvKm7V7PIZ3vfXfOrZ68b5beoRfs3H8KSWPpWTZL83654Q4VZOtlzcbSs1xuyPsFuzv1krf9UaPpWS7YzbwxC0EFSM9yyRuCrJOuGwwhBCEdgiAIgiAIgvItKIR0/ekQBEEQ9N8Iwg/KW/vH8NFqgqzdyMJhXsMTL9L1pxv4arQ7snQzJTQMs3o7MlpuTsu9N5FuLB0AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAEC++RezO47FUNBaQwAAAABJRU5ErkJggg==" },
};
/** How many steps each flow has: how far its boxes reach. */
const STEPS: Readonly<Record<string, number>> = { Discharge: 4, Load: 5, Restow: 3, Count: 5, Tally: 4 };

/** The bytes of flow `flow`'s picture. */
export const pictureBytes = (flow: string): Uint8Array => Uint8Array.from(atob(PICTURES[flow]!.base64), (c) => c.charCodeAt(0));

/** The *Diagram* tab of a transfer of flow `flow` whose trace is `trace`, as the fixture's `pictures::diagram`. */
export function diagramOf(flow: string, trace: readonly Entry[]): ViewBlock[] {
  if (drawnAs === "shapes") return [shapes()];
  const picture = PICTURES[flow];
  if (picture === undefined) return [];
  const { width, height, top } = picture;
  const block: Extract<ViewBlock, { type: "picture" }> = {
    type: "picture",
    file: { key: `${KEY}${flow.toLowerCase()}`, path: `${flow}/model`, content_type: "image/png", size: pictureBytes(flow).length, unchanging: true },
    width,
    height,
  };
  if (LEFT + (STEPS[flow]! - 1) * STRIDE + WIDE <= width && top + HIGH <= height) return [{ ...block, marks: marksOf(top, trace) }];
  return [{ type: "note", tone: "info", actions: [], text: `The yard draws ${flow}'s picture smaller than it measures its steps, so no step is marked on it.` }, block];
}

/** The words of the button that opens a transfer's picture as a dialog (#2949). */
const DIALOG = "Model";

/**
 * The picture of transfer `transfer` as a dialog (#2949), as the fixture's `pictures::model`: what every tab of it sends,
 * the same picture under the same key, and the marks of {@link diagramOf}, each labelled with its step's number in the run
 * as *Step by step*'s row says it (a loop's boxes the loop's one number), each opening its step in *Step by step* and
 * saying in its detail its kind, when it began, and for a loop how many passes ran it and the loop it called. Where the
 * boxes don't fit, no marks. `null` for a flow with no picture.
 */
export function modelOf(transfer: string, flow: string, trace: readonly Entry[]): ViewBlock | null {
  const picture = PICTURES[flow];
  if (picture === undefined || trace.length === 0) return null;
  // `?fake-page-picture=shapes`: the model is the SVG of every shape too, which the dialog draws as large as it has room for (#2976).
  if (drawnAs === "shapes") return { ...(shapes() as Extract<ViewBlock, { type: "picture" }>), dialog: DIALOG, heading: "Every shape, as an SVG" };
  if (drawnAs === "big" || drawnAs === "small") return { ...gridModel(drawnAs, transfer), dialog: DIALOG, heading: `The ${drawnAs === "big" ? "yard's whole" : "short"} flow, as an SVG` };
  const { width, height, top } = picture;
  const block: Extract<ViewBlock, { type: "picture" }> = {
    type: "picture",
    dialog: DIALOG,
    heading: `The ${flow} flow, as the yard runs it`,
    file: { key: `${KEY}${flow.toLowerCase()}`, path: `${flow}/model`, content_type: "image/png", size: pictureBytes(flow).length, unchanging: true },
    width,
    height,
  };
  if (!(LEFT + (STEPS[flow]! - 1) * STRIDE + WIDE <= width && top + HIGH <= height)) return block;
  const marks = marksOf(top, trace).map((mark): PictureMark => {
    const at = Number(mark.state?.["entry"]?.[0] ?? 0);
    const opened = openedOf(flow, trace, at);
    if (opened === null) return mark;
    const step = String(opened.first);
    const fact = (label: string, value: string) => ({ label, value, tone: null });
    const facts = [fact("Kind", kindOf(trace[at]!.stepName)), fact("Began", intoTheRun(trace[opened.first]!.at - trace[0]!.at))];
    const { looped } = opened;
    const called =
      looped === null
        ? []
        : [{ context: flow, name: looped.label, count: looped.passes, path: `transfer/${transfer}`, state: { tab: [VARIABLES_TAB], [STEP_PICK]: [step] } }];
    if (looped !== null) facts.push(fact("Passes", String(looped.passes)));
    // The step's number in the run, as its row says it (spec #2939, *A column*): a loop's boxes each carry the loop's.
    return { ...mark, label: String(opened.number), state: { [STEP_PICK]: [step] }, detail: { facts, ...(called.length === 0 ? {} : { called }) } };
  });
  return { ...block, marks };
}

/** `ms` after a run's first entry, in words, as the fixture's `pictures::into_the_run`: `12.4 s into the run`. */
const intoTheRun = (ms: number): string => {
  const tenths = Math.floor(Math.max(0, ms) / 100);
  return `${Math.floor(tenths / 10)}.${tenths % 10} s into the run`;
};

/** A mark for each step `trace` reached, in the order it reached each last, as the fixture's `marks`. */
function marksOf(top: number, trace: readonly Entry[]): PictureMark[] {
  const headings = trace.flatMap((entry, at) => (entry.heading ? [{ entry, at }] : []));
  const last = headings.at(-1)?.at;
  const ends = endsOf(trace);
  return headings
    .filter(({ entry }, n) => !headings.slice(n + 1).some((later) => later.entry.step === entry.step))
    .map(({ entry, at }) => {
      const passes = new Set(headings.flatMap(({ entry: one }) => (one.step === entry.step && one.pass !== null ? [one.pass] : [])));
      const place = `${entry.stepName}, ${entry.text.toLowerCase()}`;
      const [tone, tip]: [Tone, string] = at !== last ? ["ok", place] : ends !== undefined ? [ends.tone, `${place}. ${ends.text}`] : ["info", `${place}. Running`];
      return {
        x: LEFT + (entry.step - 1) * STRIDE,
        y: top,
        width: WIDE,
        height: HIGH,
        shape: "box",
        radius: RADIUS,
        label: String(entry.step),
        tone,
        tip,
        ...(passes.size > 1 ? { count: passes.size } : {}),
        state: { tab: ["trace"], entry: [String(at)] },
      };
    });
}

/**
 * How every picture is drawn (`?fake-page-picture=`), for a shot of it: `large`, `gone` and `refused` end its read so, and
 * `shapes` draws {@link shapes} in its place. `null` draws the flow's own.
 */
let drawnAs: string | null = null;
onFakeReset(() => {
  drawnAs = null;
});
export function drawPicturesAs(how: string | null): void {
  drawnAs = how;
}

/**
 * An SVG with an item of each shape, as an adapter draws one from its model: its names carry the width they were measured
 * at, and every mark is on an item of exactly its box. The sanitizer writes the namespace.
 */
const SHAPES = `<svg viewBox="0 0 880 130" width="880" height="130" font-family="Helvetica, Arial, sans-serif" font-size="15" text-anchor="middle">
<g fill="none" stroke="#000" stroke-width="1.5"><path d="M70 65H110M258 65H300M360 65H402M542 65H584M732 65H774"/><circle cx="50" cy="65" r="20"/><rect x="110" y="41" width="148" height="48" rx="14"/><path d="M330 35L360 65L330 95L300 65Z"/><ellipse cx="472" cy="65" rx="70" ry="28"/><rect x="584" y="41" width="148" height="48"/><circle cx="794" cy="65" r="20" stroke-width="3"/></g>
<text x="184" y="70" textLength="60" lengthAdjust="spacingAndGlyphs">Weigh in</text><text x="472" y="70" textLength="56" lengthAdjust="spacingAndGlyphs">Crane</text><text x="658" y="70" textLength="44" lengthAdjust="spacingAndGlyphs">Lash</text></svg>`;

function shapes(): ViewBlock {
  const opens = { state: { tab: ["trace"], entry: ["0"] } };
  return {
    type: "picture",
    file: { key: `${KEY}shapes`, path: "Shapes/model", content_type: "image/svg+xml", size: SHAPES.length, unchanging: true },
    width: 880,
    height: 130,
    marks: [
      { x: 30, y: 45, width: 40, height: 40, shape: "ellipse", label: "1", tone: "ok", tip: "Arrived", ...opens },
      { x: 110, y: 41, width: 148, height: 48, shape: "box", radius: 14, label: "2", tone: "ok", count: 3, tip: "Weigh in, pass 3", ...opens },
      { x: 300, y: 35, width: 60, height: 60, shape: "diamond", label: "3", tone: "info", tip: "Over the limit?", ...opens },
      { x: 402, y: 37, width: 140, height: 56, shape: "ellipse", label: "4", tone: "warn", count: 12, tip: "Crane", ...opens },
      // The same again with no shape named, as a component built before #2902 hands it.
      { x: 584, y: 41, width: 148, height: 48, label: "5", tone: "muted", tip: "Lash", ...opens },
      { x: 774, y: 45, width: 40, height: 40, shape: "ellipse", label: "6", tone: "err", tip: "Left" },
    ],
  };
}

/** The grids of `?fake-page-picture=big` and `=small`: columns, rows, the drawing's size, and a box's room and size. */
const GRIDS = {
  big: { cols: 8, rows: 6, width: 4000, height: 3000, stride: [480, 460], box: [300, 120], font: 28 },
  small: { cols: 1, rows: 3, width: 400, height: 500, stride: [0, 160], box: [240, 90], font: 22 },
} as const;
/** Step `n`'s box in grid `grid`, in its drawing's pixels: rows of columns, centred. */
function gridBox(grid: (typeof GRIDS)[keyof typeof GRIDS], n: number): { x: number; y: number; width: number; height: number } {
  const [sx, sy] = grid.stride;
  const [w, h] = grid.box;
  const [left, top] = [(grid.width - (grid.cols - 1) * sx - w) / 2, (grid.height - (grid.rows - 1) * sy - h) / 2];
  return { x: left + (n % grid.cols) * sx, y: top + Math.floor(n / grid.cols) * sy, width: w, height: h };
}
/** Grid `name`'s SVG: a box for each step, its name in it, and a line from each to the next. */
function gridSvg(name: keyof typeof GRIDS): string {
  const grid = GRIDS[name];
  const boxes = Array.from({ length: grid.cols * grid.rows }, (_, n) => gridBox(grid, n));
  const middle = (b: (typeof boxes)[number]) => [b.x + b.width / 2, b.y + b.height / 2];
  const lines = boxes.slice(1).map((b, n) => `M${middle(boxes[n]!).join(" ")}L${middle(b).join(" ")}`).join("");
  const drawn = boxes.map((b) => `<rect x="${b.x}" y="${b.y}" width="${b.width}" height="${b.height}" rx="10" fill="#fff"/>`).join("");
  const words = boxes.map((b, n) => `<text x="${b.x + b.width / 2}" y="${b.y + b.height / 2 + grid.font / 3}">Step ${n + 1}</text>`).join("");
  return `<svg viewBox="0 0 ${grid.width} ${grid.height}" width="${grid.width}" height="${grid.height}" font-family="Helvetica, Arial, sans-serif" font-size="${grid.font}" text-anchor="middle"><path d="${lines}" fill="none" stroke="#000" stroke-width="2"/><g stroke="#000" stroke-width="2">${drawn}</g>${words}</svg>`;
}
/**
 * Grid `name` as transfer `transfer`'s model: a mark on each box, opening step `n` in *Step by step*. In the big one the
 * step `1` stands at box 38, low and to the right, and its mark says forty facts and calls two flows; box 1 says four.
 */
function gridModel(name: keyof typeof GRIDS, transfer: string): Extract<ViewBlock, { type: "picture" }> {
  const grid = GRIDS[name];
  const svg = gridSvg(name);
  const count = grid.cols * grid.rows;
  const stepOf = (n: number) => (name === "big" && n === 38 ? 1 : name === "big" && n === 1 ? 38 : n);
  const fact = (label: string, value: string) => ({ label, value, tone: null });
  const marks = Array.from({ length: count }, (_, n): PictureMark => {
    const step = stepOf(n);
    const many = name === "big" && step === 1;
    const facts = many
      ? Array.from({ length: 40 }, (_, f) => fact(`var_${String(f + 1).padStart(2, "0")}`, f === 2 ? "a value long enough to be cut at the card's edge, as a path or a message is" : String(1000 + f * 37)))
      : [fact("Kind", "Check"), fact("Began", `${step * 3}.0 s into the run`), fact("Took", "1.2 s"), fact("Passes", "1")];
    const called = many
      ? [
          { context: "Rail lane", name: "Count bays across the whole of the northern yard", count: 12, path: `transfer/${transfer}`, state: { tab: [VARIABLES_TAB], [STEP_PICK]: ["1"] } },
          { context: "Rail lane", name: "Tally", count: null, path: `transfer/${transfer}`, state: { tab: ["trace"] } },
        ]
      : [];
    return {
      ...gridBox(grid, n),
      shape: "box",
      radius: 10,
      label: String(step + 1),
      tone: n === count - 1 ? "info" : "ok",
      tip: `Step ${n + 1}, step ${step + 1} of ${count}`,
      state: { [STEP_PICK]: [String(step)] },
      detail: { facts, ...(called.length === 0 ? {} : { called }) },
    };
  });
  return {
    type: "picture",
    file: { key: `${KEY}${name}`, path: `${name}/model`, content_type: "image/svg+xml", size: svg.length, unchanging: true },
    width: grid.width,
    height: grid.height,
    marks,
  };
}

/** `loose_bytes` of a picture: the bytes of the one keyed `key`, framed as the backend answers; `null` for a message's key. */
export function fakePictureBytes(key: string): Uint8Array | null {
  if (!key.startsWith(KEY)) return null;
  if (key === `${KEY}shapes`) return frameLoose({ outcome: "read" }, new TextEncoder().encode(SHAPES));
  if (key === `${KEY}big` || key === `${KEY}small`) return frameLoose({ outcome: "read" }, new TextEncoder().encode(gridSvg(key.slice(KEY.length) as keyof typeof GRIDS)));
  const flow = Object.keys(PICTURES).find((one) => one.toLowerCase() === key.slice(KEY.length));
  if (flow === undefined) throw { code: "internal", message: `wasm-fixture adapter: no flow has the picture "${key}"`, source_id: null };
  if (drawnAs === "large") return frameLoose({ outcome: "too_large", size: 3 * 1024 * 1024, cap: null });
  if (drawnAs === "gone") return frameLoose({ outcome: "gone" });
  if (drawnAs === "refused") throw { code: "unreachable", message: "the yard did not answer", source_id: null };
  return frameLoose({ outcome: "read" }, pictureBytes(flow));
}
