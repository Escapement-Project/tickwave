// Overlaid channels (ANNOTATIONS.md, "Overlays"): which rows a view lays out for the channels it
// shows, an overlay's value ranges, shared or each its own, a gesture on an overlaid row's scale,
// a trace's colour, its dash and its key's swatch, and where a dashed band draws. A port of
// crates/view's `overlay`; both are held to testdata/view/overlay.json.

import type { DeclaredOverlay } from "../annotations.ts";
import type { Palette } from "../palette.ts";
import { dashFits, type Colour } from "../roles.ts";
import { moveRange, rounded, scaleLimits, zoomRange, type Rounded, type ScaleLimits, type ValueRange } from "./scale.ts";

export type Scale = "shared" | "own";

/** An overlay a sidecar declares, its traces' channels by index: `overlaysIn` gives them. */
export interface Overlay {
  readonly label: string | null;
  readonly scale: Scale;
  /** In the sidecar's order, the order they draw in: the later over the earlier. A trace's place
   * here sets the colour and dash it falls back on. */
  readonly traces: readonly {
    readonly channel: number;
    readonly series: string | null;
    readonly colour: Colour | null;
    readonly dash: readonly number[] | null;
  }[];
}

/** The overlays `declared` gives, each trace's channel by its index (`index`, null for none). One
 * naming a channel the recording doesn't have, which a checked sidecar doesn't, is left out. */
export function overlaysIn(declared: readonly DeclaredOverlay[], index: (name: string) => number | null): Overlay[] {
  return declared.flatMap((o) => {
    const traces = o.traces.map((t) => ({ ...t, channel: index(t.channel) }));
    return traces.every((t) => t.channel !== null) ? [{ label: o.label, scale: o.scale, traces: traces as Overlay["traces"] }] : [];
  });
}

/** A row a view lays out: a channel in a row of its own, or an overlay, by its index in the
 * overlays `rows` took, and the places in its list of traces that the row draws, in that order. */
export type RowOf = { readonly channel: number } | { readonly overlay: number; readonly traces: readonly number[] };

/**
 * The rows a view lays out for the channels it shows, `order`, each once, in the view's order.
 * `overlays` gives each overlay's channels in its traces' order, and `unavailable` the channels
 * this version can't read. An overlay with two or more channels shown that the view can read takes
 * one row, at the place of the earliest of them in `order`, and they have no row of their own. A
 * channel the view can't read keeps a row of its own, and one in an overlay with fewer than two
 * such channels is a channel's row as any other.
 */
export function rows(order: readonly number[], overlays: readonly (readonly number[])[], unavailable: readonly number[]): RowOf[] {
  const drawn = (c: number) => order.includes(c) && !unavailable.includes(c);
  const places = overlays.map((channels) => channels.map((_, p) => p).filter((p) => drawn(channels[p])));
  const overlayOf = (c: number) => overlays.findIndex((channels, o) => places[o].length >= 2 && places[o].some((p) => channels[p] === c));
  const out: RowOf[] = [];
  const placed = overlays.map(() => false);
  for (const c of order) {
    const o = overlayOf(c);
    if (o < 0) out.push({ channel: c });
    else if (!placed[o]) {
      placed[o] = true;
      out.push({ overlay: o, traces: places[o] });
    }
  }
  return out;
}

/** The range over every range of `rs` that holds a value; null where none does. */
function union(rs: readonly (ValueRange | null)[]): ValueRange | null {
  let out: ValueRange | null = null;
  for (const r of rs) {
    if (r === null || !(r.lo <= r.hi)) continue;
    out = out === null ? r : { lo: r.lo < out.lo ? r.lo : out.lo, hi: r.hi > out.hi ? r.hi : out.hi };
  }
  return out;
}

/** Each trace's range, from `fits`, each trace's own, in the traces' order: under a shared scale
 * every trace takes the range over all of them, and each its own otherwise. A trace with none yet
 * shares the row's. A consumer rounds the result as it rounds a channel's. */
export function ranges(scale: Scale, fits: readonly (ValueRange | null)[]): (ValueRange | null)[] {
  if (scale !== "shared") return [...fits];
  const all = union(fits);
  return fits.map(() => all);
}

/** The resolution each trace's range is rounded and marked by, from each one's channel's, `own`:
 * under a shared scale the finest among them all, for every trace; each its own otherwise. */
export function resolutions(scale: Scale, own: readonly (number | null)[]): (number | null)[] {
  if (scale !== "shared") return [...own];
  let finest: number | null = null;
  for (const r of own) if (r !== null && (finest === null || r < finest)) finest = r;
  return own.map(() => finest);
}

/** Each trace's whole range from the least and greatest values each holds, `raws`: their `ranges`,
 * out to round steps (`rounded`) by their `resolutions`. Under a shared scale every trace takes the
 * range over all of them, rounded once by the finest resolution among them. */
export function wholes(scale: Scale, raws: readonly (ValueRange | null)[], own: readonly (number | null)[]): (Rounded | null)[] {
  const by = resolutions(scale, own);
  return ranges(scale, raws).map((r, i) => (r === null ? null : rounded(r, by[i])));
}

/** Each trace's scale limits, from its whole range and its channel's resolution, as `scaleLimits`
 * gives a channel's. Under a shared scale every trace takes the same: the whole range over all of
 * them, zooming in as far as the finest trace allows and out to four times that whole. */
export function limits(scale: Scale, wholes: readonly (ValueRange | null)[], resolutions: readonly (number | null)[]): (ScaleLimits | null)[] {
  if (scale !== "shared") return wholes.map((w, i) => (w === null ? null : scaleLimits(w, resolutions[i] ?? null)));
  const whole = union(wholes);
  if (whole === null) return wholes.map(() => null);
  let finest = Infinity;
  for (const r of resolutions) {
    const m = scaleLimits(whole, r).minSpan;
    if (m < finest) finest = m;
  }
  const l = scaleLimits(whole, null);
  const shared = Number.isFinite(finest) ? { ...l, minSpan: finest } : l;
  return wholes.map(() => shared);
}

/** Every trace's range zoomed by `factor` (above 1 zooms out) about the value at `place` in it, 0
 * its low and 1 its high, each within its own limits. A shared scale's traces hold one range and
 * one set of limits, so they stay one. */
export function zoomEach(ranges: readonly ValueRange[], limits: readonly ScaleLimits[], place: number, factor: number): ValueRange[] {
  return ranges.map((r, i) => zoomRange(r, r.lo + place * (r.hi - r.lo), factor, limits[i]));
}

/** Every trace's range moved by `share` of its own span, up for a positive share, each within its
 * own limits. */
export function moveEach(ranges: readonly ValueRange[], limits: readonly ScaleLimits[], share: number): ValueRange[] {
  return ranges.map((r, i) => moveRange(r, share * (r.hi - r.lo), limits[i]));
}

/**
 * The colour a trace in place `place` draws in, from the first that gives one: `series`, the page's
 * colour for the trace's series (`--series-<name>`) where it names one and the page sets it;
 * `colour`, the trace's own, on the page's face; then its place in the overlay's list, as with the
 * dash. The first place takes the trace's colour (`p.trace`) and every later one the second ink,
 * whatever traces a row shows.
 */
export function traceColour(p: Palette, series: string | null, colour: Colour | null, place: number): string {
  return series ?? (colour ? (p.night ? colour.night : colour.day) : null) ?? (place === 0 ? p.trace : p.ink2);
}

/** The line width a token's dash is given at: tokens.css gives its line patterns in px at a 2 px
 * line, scaled with the line's width. */
export const TOKEN_LINE = 2;

/** A place's neutral dash: the design token that gives it, and its value where it can't be read,
 * in px at a `TOKEN_LINE` line. */
export interface Neutral {
  readonly token: string;
  readonly fallback: readonly number[];
}

/** The dashes of the second to fourth places, which mean nothing but a trace's place in its row. */
export const NEUTRAL: readonly Neutral[] = [
  { token: "--dash-overlay-2", fallback: [6, 2, 6, 6] },
  { token: "--dash-overlay-3", fallback: [6, 2, 2, 2, 2, 2] },
  { token: "--dash-overlay-4", fallback: [2, 2, 2, 2, 2, 6] },
];

/** Place `place`'s neutral dash, from 0; null for the first place, which draws solid, and from
 * the fifth on, which the sidecar gives a dash. */
export function neutral(place: number): Neutral | null {
  return place >= 1 ? (NEUTRAL[place - 1] ?? null) : null;
}

/**
 * The dash a trace in place `place` draws, in line widths, null for solid: the sidecar's, `given`,
 * else solid in the first place and the neutral dash in the second to fourth. `token` reads a
 * design token's numbers from the page (`parseDash` of its value), in px at a `TOKEN_LINE` line; a
 * token that doesn't read, or makes no dash a sidecar could give, takes the fallback.
 */
export function traceDash(given: readonly number[] | null, place: number, token: (name: string) => readonly number[] | null): readonly number[] | null {
  if (given !== null) return given;
  const n = neutral(place);
  if (n === null) return null;
  const widths = (px: readonly number[]) => px.map((x) => x / TOKEN_LINE);
  const read = token(n.token);
  const fromToken = read === null ? null : widths(read);
  return fromToken !== null && dashFits(fromToken) ? fromToken : widths(n.fallback);
}

/** A key's swatch length for `dash`, in line widths or null for solid, on a line `lineWidth` wide,
 * at least `atLeast`: one whole period of the dash, so a part of one pattern can't pass for
 * another. */
export function swatchLength(dash: readonly number[] | null, lineWidth: number, atLeast: number): number {
  if (dash === null) return atLeast;
  const period = dash.reduce((a, b) => a + b, 0) * lineWidth;
  return period > atLeast ? period : atLeast;
}

/**
 * Where a dashed band draws from `a` to `b` along x: each dash of `pattern`, dash and gap lengths,
 * from `a`, as a dashed line's phase runs from its start; and each of `steep`, the runs too tall
 * for a dash to cut, whole within `a` to `b`, so an edge or a spike in a gap of the dash still
 * draws. In order, those that meet joined. A pattern that isn't lengths of 0 or more summing to
 * more than 0 draws the band whole.
 */
export function dashRuns(a: number, b: number, pattern: readonly number[], steep: readonly (readonly [number, number])[]): [number, number][] {
  const runs: [number, number][] = [];
  const period = pattern.reduce((x, y) => x + y, 0);
  if (period > 0 && pattern.every((x) => Number.isFinite(x) && x >= 0)) {
    for (let x = a, k = 0; x < b; x += pattern[k], k = (k + 1) % pattern.length) {
      if (k % 2 === 0 && pattern[k] > 0) runs.push([x, Math.min(x + pattern[k], b)]);
    }
  } else runs.push([a, b]);
  for (const [from, to] of steep) if (to > a && from < b) runs.push([Math.max(from, a), Math.min(to, b)]);
  runs.sort((p, q) => p[0] - q[0]);
  const out: [number, number][] = [];
  for (const r of runs) {
    const last = out[out.length - 1];
    if (last && r[0] <= last[1]) last[1] = Math.max(last[1], r[1]);
    else out.push([r[0], r[1]]);
  }
  return out;
}
