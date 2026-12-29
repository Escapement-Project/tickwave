// The plot of overlaid rows on node stand-ins, for the overlay tests: a palette whose colours are
// named, a source of five analog channels, two overlays of them, and a plot laid out and drawn.

import { MemorySource } from "../src/memory-source.ts";
import { Plot } from "../src/render/plot.ts";
import type { Overlay } from "../src/render/overlay.ts";
import type { Palette } from "../src/palette.ts";
import { browser, context, frames, host, type Drawn } from "./plot-stub.ts";

export const TRACE = "#111111";
export const INK2 = "#222222";
export const VERGE = "#ff0000";

export const palette: Palette = {
  ink: "#000000",
  hair: "#000000",
  rule: "#000000",
  page: "#ffffff",
  surface: "#ffffff",
  wash: "#333333",
  attention: "#000000",
  fault: "#000000",
  faultFill: "#000000",
  attentionFill: "#000000",
  trace: TRACE,
  ink2: INK2,
  night: false,
  fontText: "sans-serif",
  fontFigures: "monospace",
  lineWeight: 1.5,
  roleTokens: () => ({ colour: null, weight: null, dash: null }),
  seriesColour: (name: string) => (name === "verge" ? VERGE : null),
  dashToken: () => null,
};

/** An analog channel in `unit` of samples every 10 ticks to tick 400, alternating between `a`
 * and `b`, the first at `first`. */
export const analog = (name: string, unit: string, a: number, b: number, first = 0) => ({
  kind: "analog" as const,
  name,
  end: 400,
  unit,
  first,
  period: { num: 10, den: 1 },
  resolution: null,
  values: Float64Array.from({ length: (400 - first) / 10 }, (_, i) => (i % 2 === 0 ? a : b)),
});

/** V5, V3 and V1 in volts, I in amps and T in degrees: Rails overlays the three rails on one
 * scale, and the other overlays I, whose series is verge, and T, dashed 2 1, each on its own. V5
 * lost the 3 samples before its first, at tick 30, and V3 the 2 before its first, at 20. */
export const source = () =>
  new MemorySource(
    {
      title: "rails",
      timebase: { num: 1e6, den: 1 },
      length: 400,
      channels: [analog("V5", "V", 4.9, 5.1, 30), analog("V3", "V", 3.2, 3.4, 20), analog("V1", "V", 1.7, 1.9), analog("I", "A", 0.01, 0.12), analog("T", "°C", 20, 30)],
    },
    { levels: [16, 256] },
  );

export const trace = (channel: number, more: Partial<Overlay["traces"][number]> = {}) => ({ channel, series: null, colour: null, dash: null, ...more });
export const OVERLAYS: Overlay[] = [
  { label: "Rails", scale: "shared", traces: [trace(0), trace(1), trace(2)] },
  { label: null, scale: "own", traces: [trace(3, { series: "verge" }), trace(4, { dash: [2, 1] })] },
];

/** A plot showing `shown`, laid out 800 px wide and drawn once every row's base is in. */
export async function drawn(
  t: { after: (f: () => void) => void },
  shown: number[],
  set?: (p: Plot) => void,
  overlays = OVERLAYS,
  s = source(),
): Promise<{ plot: Plot; d: Drawn; frame: () => boolean; s: MemorySource }> {
  const { frame } = browser(t);
  const d: Drawn = { texts: [], strokes: [], rects: [], clips: [], strips: [] };
  const plot = new Plot({ getContext: () => context(d), style: {}, width: 0, height: 0, after: () => {} } as unknown as HTMLCanvasElement, {
    axis: false,
    lanes: 0,
    rowHeight: 26,
    analogHeight: 56,
    openMark: true,
    noteRules: false,
    labelPx: 11,
  }, { ...host(), onRange: () => plot.resize(800, null) });
  plot.palette = palette;
  // The samples V5 and V3 lost before their first, as a recording's header says.
  const read = await s.info();
  const info = { ...read, channels: read.channels.map((c, i) => (c.kind === "analog" && i < 2 ? { ...c, lostBefore: 3 - i } : c)) };
  plot.setRecording(s, info, shown);
  plot.overlays = overlays;
  set?.(plot);
  plot.view = { start: 0, end: info.length };
  plot.resize(800, null);
  await frames(frame, 40);
  d.texts.length = 0;
  d.strokes.length = 0;
  d.rects!.length = 0;
  d.clips!.length = 0;
  d.strips!.length = 0;
  plot.drawNow();
  return { plot, d, frame, s };
}
