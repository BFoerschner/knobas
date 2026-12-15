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
  Tally: { width: 832, height: 148, top: 66, base64: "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" },
};
/**
 * Each flow's upright picture (#2972), as the fixture's `UPRIGHTS`: its steps one under the other, 300 pixels wide, so it
 * reads at its own size in the side column of a transfer's *Overview*. The model's dialog and its inline copy are this one.
 */
const UPRIGHTS: Readonly<Record<string, { height: number; base64: string }>> = {
  Discharge: { height: 376, base64: "iVBORw0KGgoAAAANSUhEUgAAASwAAAF4BAMAAAAcTNmnAAAAMFBMVEUAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABaPxwLAAAAEHRSTlMAESIzRFVmd4iZqrvM3e7/dpUBFQAABVpJREFUeNrt3G9oG2UcB/Anl5p/Nd21CgNh5txEfaNNZSB94VLf+UJNfCMKwqW+6AspJgqCY0oCOh1DSGoVfNPeYMwJQhOnZeJmg6jdYK4JiNTpi8wimLbIzbapSZfl8S6X9KXrAw/tr/X7ZfQaGLcPl1/untx9GWMIguylDM4sj9NT+biVNDWVu2yzGmGKB4ve4Yo4rFViLMNh1Ymxig7rJjGW6bCaYG0lBZpvYsZh1Yix+h3WAjGW12ElGcUzRAOX6l29sGGsO8/AAgsssMACCyzWba8g6MG6bNYQvcNVoPcFw06U8zWaw0Vx5rtIjpY1XBRHyxquNZKsnuvb/28+8NmF22Vm+bZ/5ethuSqPeeWChFxsxqWyEmNy9nPPukyVsiFrTzlN5o2PFVl76pd58yRQkrWn4CmSSympizKwwAILLLDAAmsLO9vH+S+d3+9mE2RYl94optu/6xodVpYFSyRZ3SX25q+a56PL5e8nRpdUGqzTh1PxQH10wcenjdeMipGlMvLNcCTpqvmq1ptoaP+5wt5G1ljfU78nPj2x5LthsSaZ7zqV2XJXUx+feNfy2CNPh+VZ02PsdWKs6ecKpXt/HlyzPNFhOizOr6nucjNueQ6sk2E5cQ+0Niou1WCBBRZYYIEFVjtEb4B7b8jaU0jm4wJlUdaeplSJLKKPoqg+uCP6mHPbP/tggQUWWGCBBRZYYIEF1v+bhb68UNCXFxwu9OUFhgt9eYGgL98J+vICQV9eJOjLgwUWWGCBBRZYMnfmqjEWSre+YXRWUkqVEksHa4usoy8uqbq2f+YTtn/uC+WfqR9osIw/c6d0LXM8N2SMzCn8bFmjwdICJV17j4WSV9lDBzdYJEaCZZfkdc19spxMLT6rrLNQfKfPW9ZXtUhyosUyvtKT7vebfVUCrDmVpYZarPtq1tett1nkJQos/cvHGsxhbRwqpi8+kXiUAstj8s9brKj2Cj9ZPcLrCgUWUwY2xz/MNNdhDZdqsMACCyywwAKrFfTlRYK+vFDQl5cdVH/AAgsssMACCyywwAILLHko9OVFgr684HChLy8wXOjLCwR9+U7QlxcI+vIiQV8eLLDAAgsssPYEq5cYq8daGASzvptdKjlWINnzXShGjmWXHAiy/K8WrhXn6c3WWOJM6kOCIx+KE3wTwdrtrNmRkQM26wNaLM75w9l98UCd5qW6lyYLCxuwwAILLLDA2gEW+vIiQV9eKOjLyw6qP2CBBRZYYIEFFlhggQWWPBT68iJBX15wuNCXFxgu9OUFgr58J+jLCwR9eZGgLw8WWGCBBRZYu5jVN0CR5eH8HDu0+XKeCCs6+2SDTW6+rBBhGZr1hx4rp7LBB81zd0ydV92FS2qFHRuiwErNhlnXzHD0TCbdP2ukK751EkfLa/Jxa7ZeYMG8oflLFSNG4wThfpmHJ5lytJi/ar0yb6kUWK53rA9jepIlLo/mf7NZmTSJo7Xs/H/8P1pvYoH585XAKglWZvz+QjgT/uag8W30dCJdcf2lUmD5OJ9mR1ae5mfrXr6ozjM9TWLk7wpbP1Q2wHpZH1YQYIEFFlhggQVWJ+jLiwR9eaGgLy87qP6ABRZYYIEFFlh7hIWWrlDQ0hUcLrR0BYYLLV2B7ERLdwsJliiqjpnN8/RUj9tn+Z+oqby8cfz5Ik8SY0XsezEec5UYq7xg/3zkFi2Vh8edTYwUy990tmaW1qm03VzP0Tp39bfviSb+psWqOlt9hdabWHO2GVrXxTvbi5oCrZWgn4edpSCtT6JiOqfTpkbrfKo3Y/bFh9pKkOilmj1jL2z+ILfecr3F+by0x1//AqQexwsxqounAAAAAElFTkSuQmCC" },
  Load: { height: 456, base64: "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" },
  Restow: { height: 296, base64: "iVBORw0KGgoAAAANSUhEUgAAASwAAAEoBAMAAAAQwtFQAAAAMFBMVEUAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABaPxwLAAAAEHRSTlMAESIzRFVmd4iZqrvM3e7/dpUBFQAABBlJREFUeNrt2strE1EYBfCbSe0jfRhbsCBIRgVxoxNFUBea6B9g464LcaJgV2LjSnzRooggSlsfS2031oXQKgqKSrPwsRGbgAtxlSqK2ArRxsQ+c81k0uKuuXCxp/WcRbMJtz+SLzN3Zo4QDMMsp+waGruOp6qWhXSiqbwphzUTRPyw8D6ukMvKgLF6XdYkGCvhsqbBWGmXlSernMQxv8QulzUBxrJc1icwVpXLignEI8QMT9VLemMjRO19QRZZZJFFFllkiVpnB4EHq3BYYbyPK453geGkRcpfmMOFOPMVkKNVGC7E0SoM1y9IVsPIv/+fG+89WyhDYwu+5elhvarK9JtnGvI8H9XKau/Rs86anE6VMaVrpUFT542PcV0rWTpvnviSulaq74PcSmndlJFFFllkkUUWWQst5pkQItBZvMKY20kZWSSWTVaZrFMHR/222TzUL5qHHxq/B15hsHq/DvbZZtfFwXBv27Ah76ZMDJbpS9rmJRGIvRWb1k+JUASCdVtUj9im93Iq1vHtgJETgehiH7cKl2qh2K0iq/eJHfNeyTdmAVjDftERLrLWTRQuty6I0BEElv1ox4xwWVMbEp3P97ZvQ2BVpuWDIqvFPC4vZ/fISQOBJYyt8+MfFKZnu8lTNVlkkUUWWWSRVQzoDfCqH7pWCuh8XGB807XSgF8jC/RRFOqDO9DHnP/8t08WWWSRRRZZZJFFFllk/d8s9uWVwr684nCxL68wXOzLK4R9+bmwL68Q9uVVwr48WWSRRRZZZC0L1iowVkNhY1DfXT1d4Ydj+WINLwIROJZTcgBk1ZyIf0i8x5utnvY7HTcARz4QBfwSyVrqrNdtbWsd1jUslpRyc/fKqG8SilX2WZE7CLLIIossssj6f1jsy6uEfXmlsC+vO6z+kEUWWWSRRRZZZJFFFln6UOzLq4R9ecXhYl9eYbjYl1cI+/JzYV9eIezLq4R9ebLIIossssgiS/diob+2nFaErCXLMq5+CHvOjgWt098jQKy6r8d+1uSOjVhT58aBWL7wikxd0jhv9XmzSLPVOpCpyt/0W1FPDohVP3oyI3YmPloRKJYdWZGpDnpzSKz+tqMtJw5la1+uziCxpJz1yS+pprTsBmIV0ygM0bSPp2qyyCKLLLLIIms+7MurhH15pbAvrzus/pBFFllkkUUWWcuExZauUtjSVRwutnQVhostXYUsRku3jNQnEVVn0vnHeKrdzlH+HZqqSs5cbE3IGBgr5NyLqUxnwFipT87fLbNYqkoZdV8iUKyavPua7sY6lJaa64NYxy6rdE+0/ScWq1SsscexvsQJ97UL67xYV9rUxLF2gjUy6G4FsX6JRto9nOZNrOOpnY84Jx+0nSDoqVrsdzY2n+H2W55zUr7X9vjrD5cXK5Oyvo1RAAAAAElFTkSuQmCC" },
  Count: { height: 456, base64: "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" },
  Tally: { height: 376, base64: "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" },
};
/** An upright picture's width, and its boxes one under the other, `DOWN` apart from `UPRIGHT_TOP` on, as the fixture's. */
const [UPRIGHT_WIDE, UPRIGHT_LEFT, UPRIGHT_TOP, DOWN] = [300, 76, 44, 80];
/** What an upright picture's key ends with, after its flow's name. */
const UPRIGHT = "-upright";
/** The bytes of flow `flow`'s upright picture. */
const uprightBytes = (flow: string): Uint8Array => Uint8Array.from(atob(UPRIGHTS[flow]!.base64), (c) => c.charCodeAt(0));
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
  if (LEFT + (STEPS[flow]! - 1) * STRIDE + WIDE <= width && top + HIGH <= height) return [{ ...block, marks: marksOf((nth) => [LEFT + nth * STRIDE, top], trace) }];
  return [{ type: "note", tone: "info", actions: [], text: `The yard draws ${flow}'s picture smaller than it measures its steps, so no step is marked on it.` }, block];
}

/** The words of the button that opens a transfer's picture as a dialog (#2949). */
const DIALOG = "Model";

/**
 * The picture of transfer `transfer` as a dialog (#2949), as the fixture's `pictures::model`: what every tab of it sends,
 * the flow's upright picture (#2972), and the marks of {@link diagramOf} placed down it, each labelled with its step's number in the run
 * as *Step by step*'s row says it (a loop's boxes the loop's one number), each opening its step in *Step by step* and
 * saying in its detail its kind, when it began, and for a loop how many passes ran it and the loop it called. Where the
 * boxes don't fit, no marks. `null` for a flow with no picture.
 */
export function modelOf(transfer: string, flow: string, trace: readonly Entry[]): ViewBlock | null {
  const picture = UPRIGHTS[flow];
  if (picture === undefined || trace.length === 0) return null;
  // `?fake-page-picture=shapes`: the model is the SVG of every shape too, which the dialog draws as large as it has room for (#2976).
  if (drawnAs === "shapes") return { ...(shapes() as Extract<ViewBlock, { type: "picture" }>), dialog: DIALOG, heading: "Every shape, as an SVG" };
  if (drawnAs === "big" || drawnAs === "small") return { ...gridModel(drawnAs, transfer), dialog: DIALOG, heading: `The ${drawnAs === "big" ? "yard's whole" : "short"} flow, as an SVG` };
  const block: Extract<ViewBlock, { type: "picture" }> = {
    type: "picture",
    dialog: DIALOG,
    heading: `The ${flow} flow, as the yard runs it`,
    file: { key: `${KEY}${flow.toLowerCase()}${UPRIGHT}`, path: `${flow}/model${UPRIGHT}`, content_type: "image/png", size: uprightBytes(flow).length, unchanging: true },
    width: UPRIGHT_WIDE,
    height: picture.height,
  };
  const marks = marksOf((nth) => [UPRIGHT_LEFT, UPRIGHT_TOP + nth * DOWN], trace).map((mark): PictureMark => {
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
function marksOf(boxAt: (nth: number) => [number, number], trace: readonly Entry[]): PictureMark[] {
  const headings = trace.flatMap((entry, at) => (entry.heading ? [{ entry, at }] : []));
  const last = headings.at(-1)?.at;
  const ends = endsOf(trace);
  return headings
    .filter(({ entry }, n) => !headings.slice(n + 1).some((later) => later.entry.step === entry.step))
    .map(({ entry, at }) => {
      const passes = new Set(headings.flatMap(({ entry: one }) => (one.step === entry.step && one.pass !== null ? [one.pass] : [])));
      const place = `${entry.stepName}, ${entry.text.toLowerCase()}`;
      const [tone, tip]: [Tone, string] = at !== last ? ["ok", place] : ends !== undefined ? [ends.tone, `${place}. ${ends.text}`] : ["info", `${place}. Running`];
      const [x, y] = boxAt(entry.step - 1);
      return {
        x,
        y,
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
  const upright = key.endsWith(UPRIGHT);
  const named = key.slice(KEY.length, upright ? -UPRIGHT.length : undefined);
  const flow = Object.keys(PICTURES).find((one) => one.toLowerCase() === named);
  if (flow === undefined) throw { code: "internal", message: `wasm-fixture adapter: no flow has the picture "${key}"`, source_id: null };
  if (drawnAs === "large") return frameLoose({ outcome: "too_large", size: 3 * 1024 * 1024, cap: null });
  if (drawnAs === "gone") return frameLoose({ outcome: "gone" });
  if (drawnAs === "refused") throw { code: "unreachable", message: "the yard did not answer", source_id: null };
  return frameLoose({ outcome: "read" }, upright ? uprightBytes(flow) : pictureBytes(flow));
}
