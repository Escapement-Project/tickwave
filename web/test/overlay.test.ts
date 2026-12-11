// Overlaid channels' rows, ranges, gestures and dashes, from testdata/view/overlay.json, which the
// Rust view core's tests read too. Expected values are worked by hand.

import type { Palette } from "../src/palette.ts";
import { limits, moveEach, neutral, ranges, rows, swatchLength, traceColour, traceDash, zoomEach, type Scale } from "../src/render/overlay.ts";
import { scaleLimits, type ValueRange } from "../src/render/scale.ts";
import { runTable } from "./tables.ts";

/** The limits a row's `limits` names: what scaleLimits gives for its `whole` and `resolution`. */
const limitsOf = (l: { whole: ValueRange; resolution: number | null }) => scaleLimits(l.whole, l.resolution);

/** A palette on face `night` whose trace colour and second ink are named as such. */
const palette = (night: boolean): Palette => ({
  ink: "ink",
  ink2: "ink2",
  hair: "",
  rule: "",
  page: "",
  wash: "",
  attention: "",
  trace: "trace",
  night,
  fontText: "",
  fontFigures: "",
  lineWeight: 1.5,
  roleTokens: () => ({ colour: null, weight: null, dash: null }),
});

const dashOut = (d: readonly number[] | null) => d ?? "solid";
const dashIn = (d: readonly number[] | "solid") => (d === "solid" ? null : d);

runTable("overlay", {
  rows: (a) => rows(a.order, a.overlays, a.unavailable),
  ranges: (a) => ranges(a.scale as Scale, a.fits),
  limits: (a) =>
    limits(a.scale as Scale, a.wholes, a.resolutions).map((l) => (l === null ? null : { whole: l.whole, min_span: l.minSpan, max_span: l.maxSpan })),
  zoom_each: (a) => zoomEach(a.ranges, a.limits.map(limitsOf), a.place, a.factor),
  move_each: (a) => moveEach(a.ranges, a.limits.map(limitsOf), a.share),
  neutral: (a) => neutral(a.place),
  dash: (a) => dashOut(traceDash(a.dash, a.place, (name) => a.tokens[name] ?? null)),
  colour: (a) => traceColour(palette(a.night), a.series, a.colour, a.place),
  swatch_length: (a) => swatchLength(dashIn(a.dash), a.line_width, a.at_least),
});
