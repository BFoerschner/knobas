/**
 * The diagram worker's side of the port (#2259): Graphviz runs its WASM in a
 * worker, and D2 in a frame held as one (#2381), started on the first such
 * diagram, never before, and each answer reaches the request it belongs to.
 */
import { expect, test } from "vitest";

import { frameWorker, type DiagramMessage, type Palette } from "./port";

const PALETTE: Palette = {
  dark: false, paper: "#E4E8EC", sheet: "#F7F8F9", sheet2: "#EEF1F4", ink: "#17212B", ink2: "#4B5663",
  rule: "#CBD2D9", mutedBg: "#E6E9EC", mark: "#F6E08F",
};

/**
 * D2's frame as the diagram worker (#2381): a hidden `sandbox="allow-scripts"`
 * frame from the backend's scheme, which says hello once it listens. What is
 * sent before that waits for it; only what the frame itself posts is an
 * answer; a frame that never says hello is a failed worker.
 */
function framed(limit = 1000) {
  const worker = frameWorker("knobas-render://localhost/d2-frame.html", document, limit);
  const frame = document.querySelector<HTMLIFrameElement>("iframe[src='knobas-render://localhost/d2-frame.html']")!;
  const into: unknown[] = [];
  frame.contentWindow!.postMessage = ((message: unknown) => into.push(message)) as Window["postMessage"];
  const heard: unknown[] = [];
  worker.addEventListener("message", (event) => heard.push((event as MessageEvent).data));
  const from = (source: Window | null, data: unknown) => window.dispatchEvent(new MessageEvent("message", { data, source }));
  return { worker, frame, into, heard, from };
}

test("D2's frame is hidden and sandboxed to scripts alone, and holds what is sent until it says hello", () => {
  const { worker, frame, into, heard, from } = framed();
  try {
    expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
    expect(frame.hidden).toBe(true);
    const ask = { id: 1, engine: "d2", code: "a -> b", palette: PALETTE } satisfies DiagramMessage;
    worker.postMessage(ask);
    expect(into).toEqual([]);

    from(frame.contentWindow, { hello: "d2" });
    expect(into).toEqual([ask]);
    expect(heard).toEqual([]);

    // Only the frame's own messages are answers.
    from(window, { id: 1, answer: { svg: "<svg>forged</svg>" } });
    expect(heard).toEqual([]);
    from(frame.contentWindow, { id: 1, answer: { svg: "<svg/>" } });
    expect(heard).toEqual([{ id: 1, answer: { svg: "<svg/>" } }]);
  } finally {
    worker.terminate();
  }
  expect(frame.isConnected).toBe(false);
});
