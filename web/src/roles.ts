// Paint roles (ANNOTATIONS.md, "Roles"): what a sidecar declares, each role's look, field by field,
// from the page's tokens, then the declaration, and for its colour the role's place in the order of
// declarations, and which role draws each stretch of a row. The view core's `roles` module ports
// it; both are held to testdata/view/roles.json.

import type { Palette } from "./palette.ts";

/** A role's colour on the page's day face and on its night face, each `#rrggbb`. */
export interface Colour {
  readonly day: string;
  readonly night: string;
}

/** A role as a sidecar declares it, with its defaults: a label left out is the name, a weight 0. */
export interface Role {
  readonly name: string;
  readonly label: string;
  readonly colour: Colour | null;
  /** Added to the trace's line weight, in CSS pixels. */
  readonly weight: number;
  /** (dash, gap) pairs in the role's line widths; null for a solid line. */
  readonly dash: readonly number[] | null;
}

/** How a role's lines draw, and what its key says. */
export interface Look {
  readonly label: string;
  readonly colour: string;
  /** Added to the trace's line weight, in CSS pixels. */
  readonly weight: number;
  /** (dash, gap) pairs in the role's line widths; null for a solid line. */
  readonly dash: readonly number[] | null;
}

/** The most a weight adds, in CSS pixels, the longest dash or gap, in line widths, the most
 * numbers in a dash, and the least they sum to, in line widths, as a declaration is held to them
 * (ANNOTATIONS.md, "Roles"). */
export const WEIGHT_AT_MOST = 4;
export const DASH_AT_MOST = 64;
export const DASH_NUMBERS = 8;
export const DASH_PERIOD_AT_LEAST = 1;

/** Whether a page's weight for a role is one a declaration may give: 0 to `WEIGHT_AT_MOST`. */
export function weightFits(weight: number): boolean {
  return weight >= 0 && weight <= WEIGHT_AT_MOST;
}

/** Whether a page's dash for a role is one a declaration may give: (dash, gap) pairs, at most
 * `DASH_NUMBERS`, each 0 to `DASH_AT_MOST`, together at least `DASH_PERIOD_AT_LEAST`. */
export function dashFits(numbers: readonly number[]): boolean {
  return (
    numbers.length > 0 &&
    numbers.length % 2 === 0 &&
    numbers.length <= DASH_NUMBERS &&
    numbers.every((n) => n >= 0 && n <= DASH_AT_MOST) &&
    numbers.reduce((a, b) => a + b, 0) >= DASH_PERIOD_AT_LEAST
  );
}

/** A key's swatch for `look`: a short line as the role's lines draw, `lineWeight` the trace's in
 * CSS pixels, its dash in line widths. */
export function swatch(look: Look, lineWeight: number): SVGSVGElement {
  const ns = "http://www.w3.org/2000/svg";
  const width = lineWeight + look.weight;
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("width", "18");
  svg.setAttribute("height", "8");
  svg.setAttribute("aria-hidden", "true");
  const line = document.createElementNS(ns, "line");
  for (const [k, v] of [
    ["x1", "0"],
    ["x2", "18"],
    ["y1", "4"],
    ["y2", "4"],
    ["stroke", look.colour],
    ["stroke-width", String(width)],
  ])
    line.setAttribute(k, v);
  if (look.dash) line.setAttribute("stroke-dasharray", look.dash.map((d) => d * width).join(" "));
  svg.append(line);
  return svg;
}

/** The numbers of a dash a page gives, `--tickwave-role-<name>-dash`, apart by spaces or commas;
 * null where they don't read as numbers. `roleLook` holds them to a dash's bounds. */
export function parseDash(css: string): number[] | null {
  const text = css.trim();
  if (text === "") return null;
  const pieces = text.split(/[\s,]+/);
  const numbers = pieces.map(Number);
  return pieces.every((t, i) => t !== "" && Number.isFinite(numbers[i])) ? numbers : null;
}

/** A weight a page gives, `--tickwave-role-<name>-weight`: CSS pixels, with or without `px`; null
 * where it doesn't read. `roleLook` holds it to a weight's bounds. */
export function parseWeight(css: string): number | null {
  const m = /^\s*(\+?(?:\d+\.?\d*|\.\d+))\s*(?:px)?\s*$/i.exec(css);
  return m ? Number(m[1]) : null;
}

/**
 * Role `name`'s look, each field from the first that gives it: the page (`--tickwave-role-<name>`,
 * `-weight`, `-dash`, read through `p.roleTokens`), then the recording's declaration. A colour
 * neither gives is the place's in `roles`, the order the sidecar declares them in: the first role
 * that declares none takes the trace's colour, the rest ink. A dash neither gives is solid, and a weight the
 * declaration's, 0 where it gives none. A page's weight or dash past a declaration's bounds
 * (`weightFits`, `dashFits`) is left to the declaration. Null for a role the sidecar doesn't
 * declare: a paint naming one draws as if it painted nothing.
 */
export function roleLook(p: Palette, roles: readonly Role[], name: string): Look | null {
  const at = roles.findIndex((r) => r.name === name);
  if (at < 0) return null;
  const declared = roles[at];
  const page = p.roleTokens(name);
  const stored = declared.colour ? (p.night ? declared.colour.night : declared.colour.day) : null;
  const pageDash = page.dash === "none" || (page.dash !== null && dashFits(page.dash)) ? page.dash : null;
  const dash = pageDash ?? declared.dash;
  return {
    label: declared.label,
    colour: page.colour ?? stored ?? (roles.slice(0, at).every((r) => r.colour) ? p.trace : p.ink),
    weight: page.weight !== null && weightFits(page.weight) ? page.weight : declared.weight,
    dash: dash === "none" ? null : dash,
  };
}

/** A paint over a row, `from` to `to` in its columns, whole ones, in role `role`. */
export interface PaintSpan {
  readonly from: number;
  readonly to: number;
  readonly role: string;
}

/** A stretch of a row's columns, and the role that draws it: null for the trace's own look. */
export interface PaintStretch {
  readonly px0: number;
  readonly px1: number;
  readonly role: string | null;
}

/**
 * Columns `px0` to `px1` of a row cut where the role drawing them changes. `spans` are the paints
 * over the row in sidecar order; where several cover a column, the latest draws it. A span naming a
 * role `roles` doesn't declare draws nothing, so what lies under it shows. Neighbours in one role
 * are one stretch.
 */
export function paintStretches(spans: readonly PaintSpan[], roles: readonly Role[], px0: number, px1: number): PaintStretch[] {
  if (px1 <= px0) return [];
  if (spans.length === 0) return [{ px0, px1, role: null }];
  const names = new Set(roles.map((r) => r.name));
  const width = px1 - px0;
  /** The span that draws each column, by its place in `spans` from 1; 0 for none. */
  const drawn = new Int32Array(width);
  /** From each column drawn, how far on the next that none draws yet is known to be. */
  const on = new Int32Array(width + 1);
  const undrawn = (c: number): number => {
    let end = c;
    while (on[end] > 0) end += on[end];
    // What was walked now leads straight there.
    while (c < end) {
      const next = c + on[c];
      on[c] = end - c;
      c = next;
    }
    return end;
  };
  // From the last back, each over the columns those after it leave, so a column is drawn once
  // however many spans cover it.
  for (let i = spans.length - 1; i >= 0 && undrawn(0) < width; i--) {
    const { from, to, role } = spans[i];
    if (from >= px1 || to <= px0 || !names.has(role)) continue;
    const end = Math.min(px1, to) - px0;
    for (let c = undrawn(Math.max(px0, from) - px0); c < end; ) {
      const at = c;
      while (c < end && drawn[c] === 0) drawn[c++] = i + 1;
      on.fill(1, at, c);
      on[at] = c - at;
      c = undrawn(at);
    }
  }
  const out: { px0: number; px1: number; role: string | null }[] = [];
  for (let c = 0; c < width; ) {
    const at = c;
    const by = drawn[c];
    while (c < width && drawn[c] === by) c++;
    const role = by === 0 ? null : spans[by - 1].role;
    const last = out[out.length - 1];
    if (last?.role === role) last.px1 = px0 + c;
    else out.push({ px0: px0 + at, px1: px0 + c, role });
  }
  return out;
}

/**
 * The length of a row's line at device-pixel column `x`, where a dashed stretch starting there
 * starts its pattern: the last point at or before `x`, and the way along the segment after it.
 * `paths` are the line's paths in order, each its points' x and the line's length there, flat. A
 * lifted pen adds nothing, so between two paths the length is the first's at its end. A path with
 * no whole point is passed over, and a number past a path's last whole point is not read. 0 where
 * no path has a point.
 *
 * The paths, and the points in each, are found by halving: a row's run left to right. Out of
 * order, the length is unreliable, but every read stays in the paths given.
 */
export function lengthAt(paths: readonly { readonly points?: readonly number[] }[], x: number): number {
  const pts = (i: number) => paths[i].points ?? [];
  const whole = (i: number) => pts(i).length >= 2;
  // The last path whose first point is at or before `x`, else the first with a point. A path with
  // no point counts as at or before, so the paths up to the halving's end hold the one.
  let [lo, hi] = [0, paths.length];
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    const p = pts(mid);
    if (p.length === 0 || p[0] <= x) lo = mid + 1;
    else hi = mid;
  }
  let chosen = -1;
  for (let i = lo - 1; i >= 0 && chosen < 0; i--) if (whole(i) && pts(i)[0] <= x) chosen = i;
  for (let i = 0; i < paths.length && chosen < 0; i++) if (whole(i)) chosen = i;
  if (chosen < 0) return 0;
  const all = pts(chosen);
  const n = all.length >> 1;
  // The last point at or before `x`, or the first.
  [lo, hi] = [0, n];
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (all[2 * mid] <= x) lo = mid + 1;
    else hi = mid;
  }
  const k = 2 * Math.max(lo - 1, 0);
  if (k + 2 >= 2 * n || all[k] > x) return all[k + 1];
  return all[k + 1] + ((x - all[k]) * (all[k + 3] - all[k + 1])) / (all[k + 2] - all[k]);
}
