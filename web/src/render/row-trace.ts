// One channel's trace over a band of a canvas: a plot's row (plot.ts), or a small one beside a list's
// (small.ts). It draws what its layers hold, in the looks its frame gives each stretch of it.

import type { Palette } from "../palette.ts";
import { rgba } from "../palette.ts";
import { lengthAt } from "../roles.ts";
import { axisPeriod, channelExtent, channelStart, endLosses, knownSpans, lostSpans, rebased, sampleTicks, spanned, type AnalogChannel, type Channel, type RecordingInfo } from "../source.ts";
import { analogFromOverview, analogFromSamples, columnsOver, digitalFromEdges, digitalFromLevels, LineFit, lineRuns, lineSamples, type AnalogColumns, type DigitalColumns, type Grid } from "./columns.ts";
import { dashRuns } from "./overlay.ts";
import type { ValueRange } from "./scale.ts";
import { looks } from "./shade.ts";
import { drawHeld, drawSheet, inkOf } from "./strips.ts";
import { digitalTrace, FillPen, type Fills, type Pen } from "./trace.ts";
import { grain, type Layer, type Tile } from "./track.ts";

/** The room above and below what is drawn in a row's band, CSS pixels. */
export const PADDING = 6;

/** What a trace is drawn over: the canvas, the ticks it shows and where, and each stretch's look. */
export interface TraceFrame {
  readonly ctx: CanvasRenderingContext2D;
  readonly palette: Palette;
  readonly dpr: number;
  readonly plotLeft: number;
  readonly plotRight: number;
  readonly view: { readonly start: number; readonly end: number };
  readonly timebase: RecordingInfo["timebase"];
  /** How `channel` draws between two device pixels; `own` is an overlay's trace's look. */
  stretches(channel: string, px0: number, px1: number, own: TraceLook | null): Stretch[];
  /** Whether a decode paints `channel`. */
  painted(channel: string): boolean;
}

export interface TraceLook {
  readonly colour: string;
  readonly dash: readonly number[] | null;
}

/** Where a trace stands, CSS pixels. */
export interface Band {
  readonly top: number;
  readonly height: number;
}

/** A channel and what of it is in hand (track.ts). */
export interface Traced {
  readonly channel: Channel;
  layers(): readonly Layer[];
}

export interface TraceOf {
  /** The values at an analog trace's bottom and top. */
  readonly range: ValueRange | undefined;
  /** The look of an overlay's trace; null for a channel's row, roles' paint and all. */
  readonly look: TraceLook | null;
  readonly grid: Grid;
  readonly revealX: number;
}

/** The opacity of an analog band a coarse layer cannot place: the trace's colour, faded. */
const UNRESOLVED_ALPHA = 0.35;
/** The segments in each path of a line through samples: Firefox strokes a long path of steep
 * segments far slower than the same segments a few hundred at a time. */
const LINE_SEGMENTS = 256;
/** The device-pixel columns of each path of a digital row's line (`Lines`). */
const LINE_COLUMNS = 256;
/** The most spans of its data between gaps or breaks that a row draws a piece each, clipped to its
 * own columns. A capture can have thousands in view, and a clip and a stroke each cost a browser
 * far more than the columns do. So past it they draw as one piece, each kept to its columns as it is
 * drawn: a digital row's lines as fills (`FillPen`). */
const PIECES_APART = 16;
/** What a row's trace draws in one go, clipped to its device-pixel columns `px0` to `px1`: its line,
 * stroked a path at a time, an analog row's bands and dots, and a digital row's fills (trace.ts). */
interface Piece {
  readonly px0: number;
  readonly px1: number;
  readonly lines: Line[];
  readonly fill?: Path2D;
  readonly fills?: Strips;
  /** An analog band's device-pixel columns, `[from, to)`, whose band is taller than two line widths:
   * steep, as an edge or a spike is, which a dash may not clip away (overlay.ts's `dashRuns`). */
  readonly steep: [number, number][];
  /** Whether its layer's buckets are wider than a column. */
  readonly coarse: boolean;
}

/** A path of a row's line, and the device-pixel columns its stroke can paint, `x0` to `x1`. */
interface Line {
  readonly path: Path2D;
  x0: number;
  x1: number;
  /** In a line through samples, the segments it holds. */
  segments?: number;
  /** In a row a dashed role draws: the length of the row's line before this path, in device
   * pixels, and each of its points' x and length, flat. A dash's phase runs on along the line from
   * where its stretch starts (`lengthAt`), whatever paths it is stroked in. */
  readonly at?: number;
  readonly points?: number[];
}

/**
 * A digital row's line as a pen, in a path for each `width` columns from `left`, so a stretch of the
 * row strokes only the paths it overlaps. A trace's lines are level or upright (trace.ts): a level
 * one goes on in the next path from each boundary it crosses, butt ends meeting at a whole pixel.
 * One that starts on a boundary carries its path past it, so the join before it stays in one path.
 * A move past the path's columns starts another.
 */
class Lines implements Pen {
  readonly lines: Line[] = [];
  #line: Line | null = null;
  /** Where the current path's columns end, and the pen's place. */
  #end = 0;
  #x = 0;
  #y = 0;
  /** The line's length so far, where `dashed`. */
  #length = 0;
  readonly left: number;
  readonly width: number;
  /** How far past its points a path's stroke paints. */
  readonly reach: number;
  /** Whether a dashed role draws the row: each move starts a path, since a dash starts again at
   * every move in a path, and each path keeps its points' lengths. */
  readonly dashed: boolean;

  constructor(left: number, width: number, reach: number, dashed = false) {
    [this.left, this.width, this.reach, this.dashed] = [left, width, reach, dashed];
  }

  #start(x: number, y: number): void {
    this.#line = this.dashed
      ? { path: new Path2D(), x0: x - this.reach, x1: x + this.reach, at: this.#length, points: [x, this.#length] }
      : { path: new Path2D(), x0: x - this.reach, x1: x + this.reach };
    this.lines.push(this.#line);
    this.#line.path.moveTo(x, y);
    this.#end = this.left + (Math.floor((x - this.left) / this.width) + 1) * this.width;
    [this.#x, this.#y] = [x, y];
  }

  moveTo(x: number, y: number): void {
    if (this.dashed || !this.#line || x >= this.#end || x < this.#end - this.width) return this.#start(x, y);
    this.#line.path.moveTo(x, y);
    [this.#x, this.#y] = [x, y];
  }

  #to(x: number, y: number): void {
    const l = this.#line!;
    l.path.lineTo(x, y);
    if (this.dashed) {
      this.#length += Math.hypot(x - this.#x, y - this.#y);
      l.points!.push(x, this.#length);
    }
    [this.#x, this.#y] = [x, y];
  }

  lineTo(x: number, y: number): void {
    if (y === this.#y) {
      while (this.#end < x) {
        if (this.#end === this.#x) {
          this.#end += this.width;
          continue;
        }
        this.#to(this.#end, y);
        this.#line!.x1 = Math.max(this.#line!.x1, this.#end + this.reach);
        this.#start(this.#end, y);
      }
    }
    const l = this.#line!;
    this.#to(x, y);
    l.x0 = Math.min(l.x0, x - this.reach);
    l.x1 = Math.max(l.x1, x + this.reach);
  }
}

/** A stretch of a row's device-pixel columns and how its line draws there. */
export interface Stretch {
  readonly px0: number;
  readonly px1: number;
  readonly colour: string;
  /** In CSS pixels. */
  readonly weight: number;
  /** In line widths; null for a solid line. */
  readonly dash: readonly number[] | null;
  /** Its opacity: `PALE` where a decode's paint from a provisional window draws it. */
  readonly alpha: number;
}

/** A digital row's fills: each layer's alpha, a column a device pixel from `left`, and the
 * layer's top and depth in device pixels, the band's and each rail's. */
interface Strips {
  readonly fills: Fills;
  readonly left: number;
  readonly layers: readonly (readonly [number, number])[];
}

/** A run of a channel's data: its ticks, and the device pixels they take. */
interface Span {
  readonly from: number;
  readonly to: number;
  readonly px0: number;
  readonly px1: number;
}

/** Where channel `c` lost data, as `layers` draw it: a digital channel's gaps, an analog channel's
 * lost samples. A channel whose list is in pages has each layer's, inside the layer's span, and
 * the samples lost before its first from its header. */
export function lostIn(c: Channel, layers: readonly Layer[]): readonly { from: number; to: number }[] {
  const of = (cc: Channel): readonly { from: number; to: number }[] => (cc.kind === "digital" ? (cc.gaps ?? []) : cc.kind === "analog" ? lostSpans(cc) : []);
  if (c.kind === "unavailable" || !c.paged) return of(c);
  const out: { from: number; to: number }[] = c.kind === "analog" ? endLosses(c) : [];
  // The loss before the first is the header's, already in: no layer pales it again.
  const rest: Channel = c.kind === "analog" ? { ...c, lostBefore: undefined } : c;
  for (const { tile, start, end } of layers) {
    for (const g of of(spanned(rest, tile.data.listed))) {
      const from = Math.max(g.from, start);
      const to = Math.min(g.to, end);
      if (to > from) out.push({ from, to });
    }
  }
  return out;
}

/** Shades row `r` over `spans`, in order by where they start. Those less than a device pixel apart
 * are one, as the native viewer has them, so no shade lies over another. */
export function shadeLost({ ctx, palette, dpr }: Pick<TraceFrame, "ctx" | "palette" | "dpr">, r: Band, spans: readonly (readonly [number, number])[]): void {
  if (spans.length > 0) drawHeld(ctx);
  ctx.fillStyle = palette.wash;
  let at: [number, number] | null = null;
  const shade = () => at && ctx.fillRect(at[0], r.top, at[1] - at[0], r.height);
  for (const [a, b] of spans) {
    if (at && a - at[1] < 1 / dpr) at[1] = Math.max(at[1], b);
    else {
      shade();
      at = [a, b];
    }
  }
  shade();
}

/**
 * Draws `track`'s trace in `r`, and where its channel lost data, unless it is an overlay's trace: an
 * overlaid row shades its losses once. The least and the greatest value an analog one drew, null
 * where it drew none.
 */
export function drawTrace(f: TraceFrame, r: Band, track: Traced, of: TraceOf): ValueRange | null {
  const { plotLeft, plotRight, view } = f;
  const { look, revealX } = of;
  const perPx = (view.end - view.start) / (plotRight - plotLeft);
  const xAt = (tick: number) => plotLeft + (tick - view.start) / perPx;
  const c = track.channel;

  // Nothing before the channel's data, at or past its end, or right of the sweep; the samples an
  // analog channel lost before its first and after its last are pale out to the extent.
  const x0 = Math.max(plotLeft, xAt(channelStart(c)));
  const x1 = Math.min(plotRight, xAt(c.end), revealX);
  const extent = channelExtent(c);
  const lx0 = Math.max(plotLeft, xAt(extent.start));
  const lx1 = Math.min(plotRight, xAt(extent.end), revealX);
  if (lx1 <= lx0) return null;
  // Off the plot, the trace leaves only the losses at either end to draw.
  const shapes = x1 > x0 ? new Shapes(f, r, track, of, [x0, x1], xAt, perPx) : null;
  if (shapes && !shapes.draw()) return null;

  // Where the instrument lost data: a digital channel's gaps, an analog channel's lost samples. A
  // pause only breaks the trace.
  if (!look) {
    const lost: [number, number][] = [];
    for (const g of lostIn(c, track.layers())) {
      const a = Math.max(lx0, xAt(g.from));
      const b = Math.min(lx1, xAt(g.to));
      if (b > a) lost.push([a, Math.max(b, a + 1)]);
    }
    shadeLost(f, r, lost);
  }
  const { lo, hi } = shapes?.shown ?? { lo: Infinity, hi: -Infinity };
  return lo <= hi ? { lo, hi } : null;
}

/** A trace's shapes between two places of its band, at each line width a stretch draws at: the
 * shapes align to the width. */
class Shapes {
  /** The least and the greatest value drawn. */
  readonly shown = { lo: Infinity, hi: -Infinity };
  readonly #f: TraceFrame;
  readonly #r: Band;
  readonly #track: Traced;
  readonly #of: TraceOf;
  readonly #x: readonly [number, number];
  readonly #xAt: (tick: number) => number;
  readonly #perPx: number;
  readonly #stretches: Stretch[];
  readonly #dashed: boolean;
  readonly #byWidth = new Map<number, Piece[]>();

  constructor(f: TraceFrame, r: Band, track: Traced, of: TraceOf, x: readonly [number, number], xAt: (tick: number) => number, perPx: number) {
    [this.#f, this.#r, this.#track, this.#of, this.#x, this.#xAt, this.#perPx] = [f, r, track, of, x, xAt, perPx];
    this.#stretches = f.stretches(track.channel.name, Math.round(x[0] * f.dpr), Math.round(x[1] * f.dpr), of.look);
    this.#dashed = this.#stretches.some((s) => s.dash !== null);
  }

  #width(weight: number): number {
    return Math.max(1, Math.round(weight * this.#f.dpr));
  }

  /** Each layer in device pixels, at line width `lw`. Neighbours share a rounded edge, so no seam
   * shows between them. A layer with buckets wider than a column is coarse: its analog bands may
   * claim values the view does not hold, so they draw faded. A digital row's shades come from its
   * model alone (shade.ts). */
  #piecesAt(lw: number): Piece[] {
    let all = this.#byWidth.get(lw);
    if (all) return all;
    all = [];
    const { dpr, view, plotLeft } = this.#f;
    const [x0, x1] = this.#x;
    const tickAt = (x: number) => view.start + (x - plotLeft) * this.#perPx;
    for (const { tile, start, end } of this.#track.layers()) {
      // A channel whose list is in pages takes each tile's.
      const cc = spanned(this.#track.channel, tile.data.listed);
      const spans = knownSpans(cc, start, end, tickAt(x0), tickAt(x1))
        .map(([from, to]) => ({ from, to, px0: Math.round(Math.max(x0, this.#xAt(from)) * dpr), px1: Math.round(Math.min(x1, this.#xAt(to)) * dpr) }))
        .filter(({ px0, px1 }) => px1 > px0);
      if (spans.length === 0) continue;
      // A dash starts again with each span, so a dashed row keeps them apart.
      const apart = this.#dashed || spans.length <= PIECES_APART;
      const whole = { px0: spans[0].px0, px1: spans[spans.length - 1].px1, steep: [], coarse: grain(tile) > this.#of.grid.per };
      if (cc.kind !== "analog") {
        this.#digital(all, whole, cc, tile, spans, lw, apart);
        continue;
      }
      const one: Piece | null = apart ? null : { ...whole, lines: [], fill: new Path2D() };
      if (one) all.push(one);
      for (const s of spans) {
        const piece = one ?? { ...whole, px0: s.px0, px1: s.px1, steep: [], lines: [], fill: new Path2D() };
        if (!one) all.push(piece);
        analogShapes(this.#f, piece, this.#r, this.#of.range!, cc, this.#of.grid, tile, s, lw, this.shown, this.#dashed);
      }
    }
    this.#byWidth.set(lw, all);
    return all;
  }

  /** Adds what `tile` holds of digital channel `c` over `spans` to `all`. */
  #digital(all: Piece[], whole: Omit<Piece, "lines">, c: Channel, tile: Tile, spans: readonly Span[], lw: number, apart: boolean): void {
    const { grid } = this.#of;
    const { yH, yL, layers } = levels(this.#f.dpr, this.#r, lw);
    const left = Math.round(this.#f.plotLeft * this.#f.dpr);
    // A row in several stretches takes its line in paths of `LINE_COLUMNS`, each stretch stroking
    // those it meets; in one, a path.
    const columns = this.#stretches.length > 1 ? LINE_COLUMNS : Infinity;
    // One row of fills holds every span's, each its own columns; a lone span as wide as the row
    // keeps its own.
    let row: FillPen | null = null;
    let fills: Fills | null = null;
    for (const { from, to, px0, px1 } of spans) {
      const part = columnsOver(grid, from, to);
      // Past a gap in the tile the level is the gap's, not the one its edges carry to there.
      const cols =
        tile.kind === "edges"
          ? digitalFromEdges(part, rebased(c, tile.start, tile.data, from).edges, from, to)
          : tile.kind === "digital-overview"
            ? digitalFromLevels(part, tile.data, from, to)
            : null;
      if (!cols) continue;
      let pen: Pen;
      if (apart) {
        const own = new Lines(left, columns, lw, this.#dashed);
        all.push({ ...whole, px0, px1, lines: own.lines });
        pen = own;
      } else {
        row ??= new FillPen(grid.count, left, { yH, yL, lw });
        row.over(px0, px1);
        pen = row;
      }
      const look = looks(cols, 0, part.count, lw, grid.per, this.#f.timebase);
      const got = digitalTrace(cols, look, part.count, { left: left + part.skip, yH, yL, lw }, pen);
      if (got && spans.length === 1 && part.count === grid.count) fills = got;
      else if (got) (row ??= new FillPen(grid.count, left, { yH, yL, lw })).take(got, part.skip, px0, px1);
    }
    fills ??= row?.fills ?? null;
    if (fills) all.push({ ...whole, lines: [], fills: { fills, left, layers } });
  }

  /** Draws them; false where there is nothing to draw. */
  draw(): boolean {
    const { ctx, palette } = this.#f;
    if (this.#piecesAt(this.#width(palette.lineWeight)).length === 0) return false;
    const weights = [...new Set(this.#stretches.map((s) => s.weight))];
    ctx.save();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.lineJoin = "miter";
    if (weights.some((weight) => this.#piecesAt(this.#width(weight)).some((piece) => piece.lines.length > 0 || piece.fill))) {
      for (const group of this.#groups()) this.#ink(group);
    }
    for (const weight of weights) {
      const over = this.#stretches.filter((s) => s.weight === weight);
      for (const { fills } of this.#piecesAt(this.#width(weight))) if (fills) drawFills(ctx, fills, over);
    }
    ctx.restore();
    return true;
  }

  /** The stretches that draw together. Every pixel is painted once, so a faded fill never lands on
   * another colour's. On a wire a decode paints, the solid stretches of one look draw together,
   * clipped to all of them at once: it paints in hundreds of stretches, a role a part, and the row's
   * paths are drawn once a look. Anywhere else, and a dashed one anywhere, a stretch draws alone,
   * clipped to its own rect, its dash's phase from its own start. */
  #groups(): Iterable<Stretch[]> {
    const painted = this.#f.painted(this.#track.channel.name);
    const groups = new Map<string, Stretch[]>();
    for (const s of this.#stretches) {
      const key = s.dash || !painted ? `${groups.size}` : `${s.colour}\n${s.weight}\n${s.alpha}`;
      const g = groups.get(key);
      if (g) g.push(s);
      else groups.set(key, [s]);
    }
    return groups.values();
  }

  /** Strokes and fills the pieces over the stretches of `group`, which look alike. */
  #ink(group: readonly Stretch[]): void {
    const { ctx, dpr } = this.#f;
    const r = this.#r;
    const { colour, weight, dash, alpha } = group[0];
    const lw = this.#width(weight);
    ctx.lineWidth = lw;
    // A dash is in line widths, the role's weight included.
    ctx.setLineDash(dash ? dash.map((d) => d * lw) : []);
    for (const { px0, px1, lines, fill, steep, coarse } of this.#piecesAt(lw)) {
      const spans: [number, number][] = [];
      for (const s of group) {
        const a = Math.max(px0, s.px0);
        const b = Math.min(px1, s.px1);
        if (b > a) spans.push([a, b]);
      }
      if (spans.length === 0) continue;
      ctx.save();
      ctx.beginPath();
      for (const [a, b] of spans) ctx.rect(a, r.top * dpr, b - a, r.height * dpr);
      ctx.clip();
      ctx.strokeStyle = colour;
      ctx.globalAlpha = alpha;
      if (dash) {
        // One phase along the stretch, from its start or the data's after a gap, in whatever
        // paths its line is in.
        const [a, b] = spans[0];
        const origin = lengthAt(lines, a);
        for (const line of lines) {
          if (line.x1 <= a || line.x0 >= b) continue;
          ctx.lineDashOffset = line.at! - origin;
          ctx.stroke(line.path);
        }
      } else {
        for (const line of lines) if (spans.some(([a, b]) => line.x1 > a && line.x0 < b)) ctx.stroke(line.path);
      }
      ctx.fillStyle = colour;
      ctx.globalAlpha = (coarse ? UNRESOLVED_ALPHA : 1) * alpha;
      if (fill && dash && lines.length === 0) {
        // An analog trace drawn as columns' bands has no line to dash: its fill takes the dash
        // along the row instead, from the stretch's start, but for its steep columns.
        ctx.save();
        ctx.beginPath();
        const pattern = dash.map((d) => d * lw);
        for (const [x0, x1] of dashRuns(spans[0][0], spans[spans.length - 1][1], pattern, steep)) ctx.rect(x0, r.top * dpr, x1 - x0, r.height * dpr);
        ctx.clip();
        ctx.fill(fill);
        ctx.restore();
      } else if (fill) ctx.fill(fill);
      ctx.restore();
    }
  }
}

/** Draws a digital trace of `grid`'s columns in `r`, in the traces' own look, and shades where its level
 * isn't known. */
export function drawColumns(f: Pick<TraceFrame, "ctx" | "palette" | "dpr" | "plotLeft" | "timebase">, r: Band, cols: DigitalColumns, grid: Grid, unknown: readonly (readonly [number, number])[]): void {
  const { ctx, palette, dpr } = f;
  const lw = Math.max(1, Math.round(palette.lineWeight * dpr));
  const { yH, yL, layers } = levels(dpr, r, lw);
  const left = Math.round(f.plotLeft * dpr);
  const line = new Path2D();
  const fills = digitalTrace(cols, looks(cols, 0, grid.count, lw, grid.per, f.timebase), grid.count, { left, yH, yL, lw }, line);
  ctx.save();
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  Object.assign(ctx, { lineJoin: "miter", lineWidth: lw, strokeStyle: palette.trace });
  ctx.stroke(line);
  if (fills) drawFills(ctx, { fills, left, layers }, [{ px0: left, px1: left + grid.count, colour: palette.trace, weight: palette.lineWeight, dash: null, alpha: 1 }]);
  ctx.restore();
  shadeLost(f, r, unknown);
}

/** Where digital row `r`'s levels sit at line width `lw`, in device pixels, and its fills' layers. */
function levels(dpr: number, r: Band, lw: number): { yH: number; yL: number; layers: Strips["layers"] } {
  const snap = (y: number) => (lw % 2 === 1 ? Math.floor(y) + 0.5 : Math.round(y));
  const yH = snap((r.top + PADDING) * dpr);
  const yL = snap((r.top + r.height - PADDING) * dpr);
  const h = lw / 2;
  return {
    yH,
    yL,
    layers: [
      [yH + h, yL - yH - lw],
      [yH - h, lw],
      [yL - h, lw],
    ],
  };
}

/** A row's fills over `stretches`, each column in the look of the stretch it lies in: a row can
 * have a thousand, a role a part of a decoded wire. */
function drawFills(ctx: CanvasRenderingContext2D, { fills, left, layers }: Strips, stretches: readonly Stretch[]): void {
  const columns = fills.band.length;
  const pixels = new Uint32Array(columns * layers.length);
  for (const { px0, px1, colour, alpha } of stretches) {
    const paint = rgba(colour);
    const ink = inkOf(paint);
    const [from, to] = [Math.max(0, px0 - left), Math.min(columns, px1 - left)];
    [fills.band, fills.high, fills.low].forEach((of, row) => {
      for (let c = from; c < to; c++) if (of[c] > 0) pixels[row * columns + c] = ink | ((paint[3] * alpha * of[c] + 0.5) << 24);
    });
  }
  drawSheet(ctx, { pixels, columns, left, at: layers.map(([y, depth], row) => [row, y, depth]) });
}

/** Draws one run of analog row `r`'s samples, ticks `from` to `to`, into `piece`. */
function analogShapes(
  f: TraceFrame,
  piece: Piece,
  r: Band,
  range: ValueRange,
  c: AnalogChannel,
  grid: Grid,
  tile: Tile,
  { from, to, px0, px1 }: Span,
  lw: number,
  shown: { lo: number; hi: number },
  dashed: boolean,
): void {
  const { dpr } = f;
  const top = (r.top + PADDING) * dpr;
  const bottom = (r.top + r.height - PADDING) * dpr;
  const y = (v: number) => bottom - ((v - range.lo) / (range.hi - range.lo)) * (bottom - top);
  const left = f.plotLeft * dpr;
  const { lines, steep } = piece;
  const fill = piece.fill!;
  const period = axisPeriod(c);
  if (tile.kind === "samples" && grid.per < period) {
    // Fewer samples than columns: a line through the samples, with a dot on each once they
    // stand apart.
    const s = tile.data;
    const dots = period / grid.per >= 8 * dpr;
    // A held tile can be far wider than the view. The pad, ten line widths, is twice the reach
    // of a miter join at the default limit, and more than a dot's radius.
    const [k0, k1] = lineSamples(grid, s, c, from, to, 10 * lw * grid.per);
    const tickOf = sampleTicks(c);
    // A path ends halfway along a segment and the next starts there, so each join is in one path.
    // The pixels the two butt ends share come out a shade lighter. A miter join at the default
    // limit reaches five line widths from its point.
    const reach = 5 * lw;
    // A dashed row's paths carry their lengths, as `Lines` gives a digital row's.
    let length = 0;
    const path = (x: number): Line =>
      dashed ? { path: new Path2D(), x0: Infinity, x1: -Infinity, segments: 0, at: length, points: [x, length] } : { path: new Path2D(), x0: Infinity, x1: -Infinity, segments: 0 };
    const point = (l: Line, x: number) => {
      l.x0 = Math.min(l.x0, x - reach);
      l.x1 = Math.max(l.x1, x + reach);
    };
    const along = (l: Line, x0: number, y0: number, x: number, yy: number) => {
      l.path.lineTo(x, yy);
      if (!dashed) return;
      length += Math.hypot(x - x0, yy - y0);
      l.points!.push(x, length);
    };
    let line: Line | null = null;
    let lx = 0;
    let ly = 0;
    const dot = (x: number, yy: number) => {
      fill.moveTo(x + lw, yy);
      fill.arc(x, yy, lw, 0, 2 * Math.PI);
    };
    // A fit takes what the line draws over the window.
    const fit = new LineFit(f.view.start, f.view.end);
    // A piece is one run of the channel's data, so only a NaN sample breaks its line.
    for (const [a, b] of lineRuns(s.values, null, k0, k1)) {
      line = null;
      for (let k = a; k < b; k++) {
        const t = tickOf(s.first + k);
        const x = left + (t - grid.x0) / grid.per;
        const yy = y(s.values[k]);
        fit.add(t, s.values[k], k > a);
        if (b - a === 1) {
          // Joined to neither neighbour: it draws alone, as a dot.
          dot(x, yy);
          continue;
        }
        if (!line) {
          // The path under way takes the next run too, or thousands of short ones would be a
          // stroke each.
          const last = lines[lines.length - 1];
          if (last && !dashed && last.segments! < LINE_SEGMENTS) line = last;
          else lines.push((line = path(x)));
          line.path.moveTo(x, yy);
        } else if (line.segments! >= LINE_SEGMENTS) {
          const [mx, my] = [(lx + x) / 2, (ly + yy) / 2];
          along(line, lx, ly, mx, my);
          point(line, mx);
          line = path(mx);
          lines.push(line);
          line.path.moveTo(mx, my);
          point(line, mx);
          along(line, mx, my, x, yy);
          line.segments = 1;
        } else {
          along(line, lx, ly, x, yy);
          line.segments!++;
        }
        point(line, x);
        lx = x;
        ly = yy;
        if (dots) dot(x, yy);
      }
    }
    if (fit.lo <= fit.hi) [shown.lo, shown.hi] = [Math.min(shown.lo, fit.lo), Math.max(shown.hi, fit.hi)];
    return;
  }
  const part = columnsOver(grid, from, to);
  let cols: AnalogColumns;
  if (tile.kind === "samples") cols = analogFromSamples(part, tile.data, c, from, to);
  else if (tile.kind === "analog-overview") cols = analogFromOverview(part, tile.data, from, to);
  else return;
  // Each run of columns with a band is one outline, along the bands' tops and back along their
  // bottoms, with a corner only where a band's end moves: the pixels of a rectangle a column,
  // which Firefox fills far slower.
  const x0 = Math.round(left) + part.skip;
  for (let k = 0; k < part.count; k++) {
    if (cols.min[k] < shown.lo) shown.lo = cols.min[k];
    if (cols.max[k] > shown.hi) shown.hi = cols.max[k];
  }
  // A column the run ends in part way is its where it takes the pixel.
  const end = Math.min(part.count, px1 - x0);
  for (let k = Math.max(0, px0 - x0); k < end; ) {
    if (cols.min[k] > cols.max[k]) {
      k++;
      continue;
    }
    let top = y(cols.max[k]) - lw / 2;
    fill.moveTo(x0 + k, top);
    let j = k;
    for (; j < end && cols.min[j] <= cols.max[j]; j++) {
      // The band is the values' span and a line width: taller than two line widths, steep.
      if (dashed && y(cols.min[j]) - y(cols.max[j]) > lw) {
        const last = steep[steep.length - 1];
        if (last && last[1] === x0 + j) last[1]++;
        else steep.push([x0 + j, x0 + j + 1]);
      }
      const t = y(cols.max[j]) - lw / 2;
      if (t !== top) {
        fill.lineTo(x0 + j, top);
        fill.lineTo(x0 + j, t);
        top = t;
      }
    }
    let bottom = y(cols.min[j - 1]) + lw / 2;
    fill.lineTo(x0 + j, top);
    fill.lineTo(x0 + j, bottom);
    for (let m = j - 2; m >= k; m--) {
      const b = y(cols.min[m]) + lw / 2;
      if (b !== bottom) {
        fill.lineTo(x0 + m + 1, bottom);
        fill.lineTo(x0 + m + 1, b);
        bottom = b;
      }
    }
    // Left open: a fill closes it, and Chromium's `closePath` walks the whole path each time.
    fill.lineTo(x0 + k, bottom);
    k = j;
  }
}
