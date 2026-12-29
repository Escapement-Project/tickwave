// A whole recording in small, for a page that lists recordings: its first channels under one
// another, each from the recording's first tick to its last.

import { resolvePalette } from "../palette.ts";
import { absolute, infoFor, keepOpen, sourceFor } from "../registry.ts";
import { drawTrace, type TraceFrame } from "../render/row-trace.ts";
import { rounded } from "../render/scale.ts";
import { Track } from "../render/track.ts";
import type { RecordingInfo, Source } from "../source.ts";

/** `TickwaveView[SMALL](src, width, height)` is `smallRecording`. As `CORNER` (corner.ts), a
 * registered symbol, not for pages. */
export const SMALL: unique symbol = Symbol.for("tickwave-view/small/1");

/** The most channels it draws, and the tallest each stands, CSS px. */
const LANES = 6;
const TALLEST = 30;
/** The room between two. */
const GAP = 4;
/** What a plot's rows have over and under a trace, which these go without. */
const SPARE = 3;
/** Pixels a CSS px, whatever the screen's: a page may keep the picture for another. */
const SCALE = 2;
/** The most edges or samples a channel reads: past it a coarser level draws. */
const READS = 2 ** 16;

/** The recording at `src`, `width` by `height` CSS px, as the address of a PNG that is black on
 * nothing, for a page to mask its own ink with. Null where none of its channels can be read. */
export async function smallRecording(src: string, width: number, height: number): Promise<string | null> {
  const url = absolute(src);
  const letGo = keepOpen(url);
  try {
    const info = await infoFor(url);
    const source = await sourceFor(url);
    const indices = info.channels.flatMap((c, i) => (c.kind === "unavailable" ? [] : [i])).slice(0, LANES);
    if (indices.length === 0 || width < 1) return null;
    const per = info.length / Math.round(width * SCALE);
    return drawn(await Promise.all(indices.map((i) => whole(source, info, i, per))), info, width, height);
  } finally {
    letGo();
  }
}

/** Channel `index` from end to end, at `per` ticks a column. */
function whole(source: Source, info: RecordingInfo, index: number, per: number): Promise<Track> {
  return new Promise((done, failed) => {
    const analog = info.channels[index].kind === "analog";
    const t: Track = new Track(source, index, info.channels[index], () => t.tile && (!analog || t.wholeRange()) && done(t), failed);
    if (analog) t.begin();
    t.need(0, info.length, per, READS);
  });
}

function drawn(tracks: readonly Track[], info: RecordingInfo, width: number, height: number): string {
  const canvas = Object.assign(document.createElement("canvas"), { width: Math.round(width * SCALE), height: Math.round(height * SCALE) });
  const ctx = canvas.getContext("2d")!;
  ctx.setTransform(SCALE, 0, 0, SCALE, 0, 0);
  const probe = document.createElement("i");
  probe.style.cssText = "display: none; --ink: #000; --ink-2: rgb(0 0 0 / .6); --page: #fff";
  document.body.append(probe);
  const palette = resolvePalette(probe, null);
  probe.remove();
  const frame: TraceFrame = {
    ctx, palette, dpr: SCALE, view: { start: 0, end: info.length }, plotLeft: 0, plotRight: width, timebase: info.timebase,
    stretches: (_, px0, px1) => [{ px0, px1, colour: palette.trace, weight: 1, dash: null, alpha: 1 }],
    painted: () => false,
  };
  const grid = { x0: 0, per: info.length / canvas.width, count: canvas.width };
  const lane = Math.min(TALLEST + GAP, height / tracks.length);
  const top = (height - lane * tracks.length + GAP) / 2;
  tracks.forEach((t, i) => {
    const range = t.wholeRange();
    drawTrace(frame, { top: top + i * lane - SPARE, height: lane - GAP + 2 * SPARE }, t, {
      range: range && t.channel.kind === "analog" ? (rounded(range, t.channel.resolution) ?? undefined) : undefined,
      look: null, grid, revealX: Infinity,
    });
  });
  return canvas.toDataURL();
}
