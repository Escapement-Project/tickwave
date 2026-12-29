// Overlaid channels' rows, ranges, gestures and dashes, from testdata/view/overlay.json, which the
// Rust view core's tests read too. Expected values are worked by hand.

import type { Palette } from "../src/palette.ts";
import { test } from "node:test";
import assert from "node:assert/strict";
import { dashRuns, limits, moveEach, neutral, overlaysIn, ranges, resolutions, rows, swatchLength, traceColour, traceDash, wholes, zoomEach, type Scale } from "../src/render/overlay.ts";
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
  surface: "",
  wash: "",
  attention: "",
  fault: "",
  faultFill: "",
  attentionFill: "",
  trace: "trace",
  night,
  fontText: "",
  fontFigures: "",
  lineWeight: 1.5,
  roleTokens: () => ({ colour: null, weight: null, dash: null }),
  seriesColour: () => null,
  dashToken: () => null,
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
  dash_runs: (a) => dashRuns(a.a, a.b, a.pattern, a.steep),
  resolutions: (a) => resolutions(a.scale as Scale, a.own),
  wholes: (a) => wholes(a.scale as Scale, a.raws, a.own),
});

test("overlaysIn: each trace's channel by its index, and an overlay naming a channel the recording lacks left out", () => {
  const trace = (channel: string) => ({ channel, series: null, colour: null, dash: null });
  const index = (name: string) => ({ V: 2, I: 0 })[name] ?? null;
  const got = overlaysIn(
    [
      { label: "Supply", scale: "own", traces: [trace("V"), { ...trace("I"), series: "verge", dash: [2, 1] }] },
      { label: null, scale: "shared", traces: [trace("V"), trace("X")] },
    ],
    index,
  );
  const at = (channel: number) => ({ channel, series: null, colour: null, dash: null });
  assert.deepEqual(got, [{ label: "Supply", scale: "own", traces: [at(2), { ...at(0), series: "verge", dash: [2, 1] }] }]);
});
