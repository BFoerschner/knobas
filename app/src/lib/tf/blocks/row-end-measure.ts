/**
 * How wide a table's row actions and their echoes draw (#3015): measured on a canvas in the interface's face, at the
 * reader's size and letter spacing (Settings › Fonts), so a width is known for a row that is not drawn. With no canvas
 * to measure on every width is 0.
 */
import { fonts } from "../fonts.svelte";
import type { Measure } from "./row-end";

let pen: CanvasRenderingContext2D | null = null;

/**
 * The measure at the fonts as they stand. Read in a derived it is made again when the face, the size, the weight or the
 * spacing changes. Each text is measured once: an adapter's actions are a handful of labels over thousands of rows.
 */
export function rowEndMeasure(): Measure {
  const scale = fonts.size("ui") / 100;
  const spacing = fonts.knob("ui", "ls") / 100;
  void fonts.family("ui");
  let face: string | null = null;
  const width = (weight: number, px: number) => {
    const known = new Map<string, number>();
    return (text: string) => {
      const before = known.get(text);
      if (before !== undefined) return before;
      pen ??= document.createElement("canvas").getContext("2d");
      if (pen === null) return 0;
      face ??= getComputedStyle(document.documentElement).getPropertyValue("--sans");
      pen.font = `${weight} ${px * scale}px ${face}`;
      // The spacing comes after every character, as the browser draws it.
      const measured = pen.measureText(text).width + [...text].length * spacing * px * scale;
      known.set(text, measured);
      return measured;
    };
  };
  // `.tf .tf-btn` at `--t-sm`, and `.tf-chip` at `--t-xs`.
  return { label: width(500, 13), chip: width(600, 12) };
}
