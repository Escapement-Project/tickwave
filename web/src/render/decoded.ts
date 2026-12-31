// A decode's tracks on the plot: one per analysis, under the channel rows, on the plot's time axis.
// Each takes the rows its analysis's layout gives, with its bits rows under a wire analysis's, from
// the first frame on. Zoomed out, each row draws where its items start as a crowded channel draws
// its edges, with its conditions marked along its top, and each bits row where the items start
// whose bits it draws, but for rows of summary kinds, which draw their items where few enough meet
// the window; zoomed in, each item as a box with the fullest label that fits, or a box a line of
// what the row's items say where they are narrower than a letter, and its parts and bits in a bits
// row. Input not decoded yet is hatched. Lost input is shaded, and so is what comes after a decoder
// broke a rule and was stopped. What a track draws comes from the decode worker as it is
// (decode/protocol.ts): this module fits text and paints.

import type { Palette } from "../palette.ts";
import { byKey, type Columns, type ItemAnswer, type ItemKey, type LaneAnswer, type SaidAnswer } from "../decode/protocol.ts";
import type { Ratio } from "../source.ts";
import { elide, fitName, leastRoom } from "./fit.ts";
import { band, rate } from "./shade.ts";
import { Bands } from "./strips.ts";

/** A lane's height, as egui's track's. */
export const LANE_PX = 24;
/** Room in a box around its label, and above and below it in its lane. */
const PAD = 3;
/** The hatch's spacing, where the input isn't decoded yet. */
const HATCH = 6;
/** The names column's room between a track's name and its rows' names. */
const NAME_GAP = 12;
/** How far left of the plot a row of more than one lane has its bracket, between its name, which
 * ends 6 px left of the plot, and the plot. */
const BRACKET = 4;
/** Opacity of a provisional window's shapes, its paint on the wire and a pending alias's note,
 * and its dash and gap in CSS pixels: as egui draws them, testdata/present/provisional.json
 * holding both views to them. */
export const PALE = 0.35;
export const DASH: readonly number[] = [3, 2];
/** Opacity of a part's fill in its role's colour. */
const PART = 0.18;

/** An analysis as its track lays it out: its name, its lanes, the rows under them of its items'
 * parts and bits, each by its name and the first lanes of the rows whose items' it draws, each named
 * row by its first lane, each row of more than one lane by its first lane and its lanes, and
 * its roles by place, as the decode worker binds it. */
export interface TrackSpec {
  /** The analysis's id, which its track keeps when the analyses are bound again. */
  readonly id: string;
  readonly label: string;
  readonly lanes: number;
  readonly bits: readonly (readonly [string, readonly number[]])[];
  readonly rows: readonly (readonly [number, string])[];
  readonly spans: readonly (readonly [number, number])[];
  /** The first lane of the row that stands for it, where that isn't its first. */
  readonly lead?: number;
  readonly roles: readonly string[];
}

/** Where a plot draws one of a track's rows: its items from lane `lane` on, `lanes` of them, or
 * where `bits` isn't null, that bits row. */
export interface TrackPlace {
  readonly lane: number;
  readonly lanes: number;
  readonly bits: number | null;
  readonly top: number;
  readonly height: number;
}

/** A track laid out on the plot: the analysis it draws, by its place, its spec and the rows shown. */
export interface TrackRow {
  readonly analysis: number;
  readonly spec: TrackSpec;
  readonly places: readonly TrackPlace[];
  /** Whether its rows are a view's, which names them itself. There items that overlap share their
   * row's height, a box too narrow for its words has them beside it, and what went wrong is marked
   * on what it happened to. */
  readonly listed: boolean;
}

/** What a track draws: the worker's answer for an analysis, with the columns it counted in. */
export interface TrackAnswer {
  readonly lane: LaneAnswer;
  readonly columns: Columns;
}

/** A window an answer is for, in ticks. */
export interface Answered {
  readonly start: number;
  readonly end: number;
}

/** The answers drawn before the one last answered, kept under it through an ease, newest first:
 * each with the window it answered, and each analysis's answer by its place. Each draws only
 * outside the windows of those newer than it, `under` the last answer's. */
export interface KeptAnswers {
  readonly layers: readonly { readonly window: Answered; readonly answers: readonly (TrackAnswer | null)[] }[];
  readonly under: Answered;
}

/** A channel's paint by who drives it, from its analysis's items over the window answered: each
 * stretch its role, by its place among `roles`, and its span in ticks. */
export interface DecodedPaint {
  readonly roles: readonly string[];
  /** As `LaneAnswer.paint` is written, each drawn over those before it. */
  readonly spans: readonly ArrayLike<number>[];
  /** From a window decoded ahead of the forward pass: drawn pale and dashed, as its items are. */
  readonly provisional: boolean;
}

/** What a decode draws on the plot, replaced whole: its tracks as it bound them, and what it last
 * answered for them. */
export interface Decoded {
  /** A decode's tracks, one an analysis, as it bound them: their rows are laid out under the
   * channel rows. */
  readonly specs: readonly TrackSpec[];
  /** The places in `specs` in the order the tracks lay out, top down: each place once.
   * Null lays them out in their places' order. */
  readonly order: readonly number[] | null;
  /** What each track draws, as the decode last answered for it. */
  readonly answers: readonly (TrackAnswer | null)[];
  /** What the tracks drew before the last answer, drawn under it outside its window while the
   * view eases out of what it drew, so it draws no less there than it did. */
  readonly kept: KeptAnswers | null;
  /** The channels a decode paints by who drives them, each with each analysis's paint, in the
   * decode's order: a later analysis's drawn over an earlier one's where both paint. */
  readonly paint: ReadonlyMap<string, readonly DecodedPaint[]>;
  /** The channels whose items a decode only counts here, so nothing says who drives them: a view
   * draws them in no driver's colour. */
  readonly counted?: ReadonlySet<string>;
  /** Where each track's errors start, as far as a search of the whole capture has found them. */
  readonly errors?: readonly ArrayLike<number>[];
}

export const NOTHING_DECODED: Decoded = { specs: [], order: null, answers: [], kept: null, paint: new Map() };

/** A box drawn this frame, for the pointer to find. */
export interface Box {
  readonly analysis: number;
  readonly key: ItemKey;
  readonly start: number;
  readonly end: number;
  readonly x0: number;
  readonly x1: number;
  readonly y0: number;
  readonly y1: number;
  readonly hover: string;
  readonly label: string;
  /** How the item selected is outlined: all round, or open at its right, where its end isn't known
   * or was cut off. None for the mark of an error at its row's foot. */
  readonly outline: "whole" | "open" | null;
}

/** An item, by its analysis and key. */
export interface Picked {
  readonly analysis: number;
  readonly key: ItemKey;
  /** Where it starts, for its mark while its track draws density. */
  readonly start: number;
}

export function trackHeight(spec: TrackSpec): number {
  return (spec.lanes + spec.bits.length) * LANE_PX;
}

/** `spec`'s rows and bits rows one under the other from `top`, each lane `LANE_PX` high. */
export function stacked(spec: TrackSpec, top: number): TrackPlace[] {
  const places: TrackPlace[] = [];
  for (let lane = 0; lane < spec.lanes; ) {
    const lanes = spec.spans.find(([first]) => first === lane)?.[1] ?? 1;
    places.push({ lane, lanes, bits: null, top: top + lane * LANE_PX, height: lanes * LANE_PX });
    lane += lanes;
  }
  spec.bits.forEach((_, bits) => places.push({ lane: spec.lanes + bits, lanes: 1, bits, top: top + (spec.lanes + bits) * LANE_PX, height: LANE_PX }));
  return places;
}

/** A track laid out from one window's answer, as an inset lays out its track once: its spec, and
 * each row it keeps by its first lane in the full layout, its first lane here and its lanes. */
export interface WindowLayout {
  readonly spec: TrackSpec;
  readonly rows: readonly (readonly [from: number, at: number, lanes: number])[];
}

/** `spec` cut to the rows `lane`'s answer holds an item in, in their order, each as many lanes high
 * as its items take: as many as the answer laid them on, or a crowded row's every lane. Where it
 * holds none, the first row, one lane high. A bits row stays where a row it draws for does, and the
 * first where none does. */
export function windowLayout(spec: TrackSpec, lane: LaneAnswer): WindowLayout {
  const used = new Map<number, number>();
  const take = (from: number, lanes: number) => used.set(from, Math.max(used.get(from) ?? 0, lanes));
  for (const item of lane.items ?? []) take(item.row, item.lane === null ? 1 : item.lane - item.row + 1);
  for (const r of lane.density?.rows ?? []) take(r.lane, r.lanes);
  if (used.size === 0) used.set(0, 1);
  const rows: (readonly [number, number, number])[] = [];
  let at = 0;
  for (const [from, lanes] of [...used].sort((a, b) => a[0] - b[0])) {
    rows.push([from, at, lanes]);
    at += lanes;
  }
  const named = spec.rows.flatMap(([from, name]) => {
    const row = rows.find((r) => r[0] === from);
    return row ? [[row[1], name] as const] : [];
  });
  const spans = rows.flatMap(([, at, lanes]) => (lanes > 1 ? [[at, lanes] as const] : []));
  const bits = spec.bits.map(([name, of]) => [name, of.flatMap((from) => rows.filter((r) => r[0] === from).map((r) => r[1]))] as const);
  const kept = bits.filter(([, of]) => of.length > 0);
  return { spec: { ...spec, lanes: at, bits: kept.length > 0 ? kept : bits.slice(0, 1), rows: named, spans }, rows };
}

/** `lane`'s answer on `layout`'s lanes: each item and crowded row in a row it keeps moved to that
 * row's lanes there, an item past them marked as overflow, as one in a full row is; the rest left
 * out. */
export function laidOut(lane: LaneAnswer, layout: WindowLayout): LaneAnswer {
  const row = (from: number) => layout.rows.find((r) => r[0] === from);
  const items = lane.items?.flatMap((item) => {
    const r = row(item.row);
    if (!r) return [];
    const k = item.lane === null ? null : item.lane - item.row;
    return [{ ...item, row: r[1], lane: k !== null && k < r[2] ? r[1] + k : null }];
  });
  const density = lane.density && {
    rows: lane.density.rows.flatMap((d) => {
      const r = row(d.lane);
      return r ? [{ ...d, lane: r[1], lanes: r[2] }] : [];
    }),
  };
  const said = lane.said?.flatMap((s) => {
    const r = row(s.row);
    return r ? [{ ...s, row: r[1] }] : [];
  });
  return { ...lane, ...(items && { items }), ...(said && { said }), ...(density && { density }) };
}

/** A track's named rows, by first lane, and its bits rows. */
const namedRows = (spec: TrackSpec): (readonly [number, string])[] => [...spec.rows, ...spec.bits.map(([name], k) => [spec.lanes + k, name] as const)];

/** The names column a track needs: its name, then its rows' names. A bits row's name sits in a lane of
 * its own, under the name, so it needs no room beside it. */
export function trackGutter(spec: TrackSpec, measure: (text: string) => number): number {
  const rows = spec.rows.reduce((w, [, name]) => Math.max(w, measure(name) + NAME_GAP), 0);
  return Math.max(measure(spec.label) + rows, ...spec.bits.map(([name]) => measure(name)));
}

/** Which of `spec`'s bits rows draws the parts of the items in the row whose first lane is `lane`; -1
 * where none does. */
const bitsRow = (spec: TrackSpec, lane: number): number => spec.bits.findIndex(([, of]) => of.includes(lane));

export const sameKey = (a: ItemKey, b: ItemKey) => byKey(a, b) === 0;

/** Whether `lane`'s answer holds the item of key `key`. */
function holds(lane: LaneAnswer | undefined, key: ItemKey): boolean {
  const items = lane?.items ?? [];
  let [from, to] = [0, items.length];
  while (from < to) {
    const mid = (from + to) >> 1;
    if (byKey(items[mid].key, key) < 0) from = mid + 1;
    else to = mid;
  }
  return from < items.length && sameKey(items[from].key, key);
}

/** How near a column a pointer finds it, in CSS pixels: a crowded track's columns are a few wide. */
const COLUMN_PX = 3;

/** The column `answer`'s track counts items in nearest `x`, within a few pixels, as its ticks: what
 * a click there zooms in on. Null where the track draws its items, or counts none there. */
export function countedAt(answer: TrackAnswer | null, x: number, xAt: (tick: number) => number): { start: number; end: number } | null {
  const density = answer?.lane.density;
  if (!answer || !density) return null;
  const c = answer.columns;
  const px = xAt(c.x0 + c.per) - xAt(c.x0);
  if (!(px > 0)) return null;
  const at = Math.floor((x - xAt(c.x0)) / px);
  const reach = Math.ceil(COLUMN_PX / px);
  const counts = (i: number) => density.rows.some((r) => (r.counts[i] ?? 0) > 0 || (r.marked[i] ?? 0) > 0);
  let best: number | null = null;
  for (let i = Math.max(0, at - reach); i <= Math.min(c.count - 1, at + reach); i++) {
    if (counts(i) && (best === null || Math.abs(i - at) < Math.abs(best - at))) best = i;
  }
  return best === null ? null : { start: c.x0 + best * c.per, end: c.x0 + (best + 1) * c.per };
}

/** What a tip at `x` says of where `answer`'s decoder stopped: null short of it, and on a track
 * that hasn't stopped. */
export function stoppedAt(answer: TrackAnswer | null, x: number, xAt: (tick: number) => number): string | null {
  const stop = answer?.lane.stopped;
  return stop && x >= xAt(stop.at) ? stop.said : null;
}

export interface DrawTracks {
  readonly ctx: CanvasRenderingContext2D;
  readonly palette: Palette;
  readonly rows: readonly TrackRow[];
  readonly answers: readonly (TrackAnswer | null)[];
  /** The answer drawn before, where the view still shows what it drew outside the last's window. */
  readonly kept?: KeptAnswers | null;
  readonly errors?: readonly ArrayLike<number>[];
  readonly plotLeft: number;
  readonly plotRight: number;
  /** Device pixels in a CSS pixel. */
  readonly dpr: number;
  readonly view: { readonly start: number; readonly end: number };
  /** The axis's ticks a second. */
  readonly timebase: Ratio;
  readonly xAt: (tick: number) => number;
  readonly measure: (text: string, font: string) => number;
  readonly font: (px: number, weight?: number, family?: string) => string;
  readonly labelPx: number;
  readonly openMark: boolean;
  /** A role's colour, by its name; null for none. */
  readonly roleColour: (name: string) => string | null;
  /** The item to outline; none where an element over the plot does. */
  readonly selected: Picked | null;
}

/** Draws every track; the boxes drawn, for the pointer. */
export function drawTracks(d: DrawTracks): Box[] {
  const boxes: Box[] = [];
  for (const row of d.rows) drawTrack(d, row.analysis, row, d.answers[row.analysis] ?? null, boxes);
  return boxes;
}

/** A path over `places` from `x0` to `x1`, to clip or fill. */
function across(ctx: CanvasRenderingContext2D, places: readonly TrackPlace[], x0: number, x1: number): void {
  ctx.beginPath();
  for (const p of places) ctx.rect(x0, p.top, x1 - x0, p.height);
}

/** The stretches of the view outside every window of `windows`. */
function outsideOf(view: Answered, windows: readonly Answered[]): Answered[] {
  const out: Answered[] = [];
  let at = view.start;
  for (const w of [...windows].sort((p, q) => p.start - q.start)) {
    out.push({ start: at, end: Math.min(w.start, view.end) });
    at = Math.max(at, w.end);
  }
  out.push({ start: at, end: view.end });
  return out.filter((s) => s.end > s.start);
}

/** What a draw shows of one of an analysis's answers: a part of the view, and the items it leaves to a
 * newer answer that holds them. */
interface Sight {
  readonly answer: TrackAnswer;
  readonly view: Answered;
  readonly drawn: (item: ItemAnswer) => boolean;
}

/** What shows of `kept`'s answers for analysis `k`, oldest first, each outside the windows of the
 * answers newer than it, of which `answer` is the last. */
function keptSights(d: DrawTracks, k: number, kept: KeptAnswers, answer: TrackAnswer | null): Sight[] {
  const layers = [{ window: kept.under, answer }, ...kept.layers.map((l) => ({ window: l.window, answer: l.answers[k] }))];
  const sights: Sight[] = [];
  for (let n = layers.length - 1; n > 0; n--) {
    const old = layers[n].answer;
    if (!old) continue;
    const newer = layers.slice(0, n);
    const drawn = (item: ItemAnswer) => newer.some((l) => holds(l.answer?.lane, item.key));
    for (const view of outsideOf(d.view, newer.map((l) => l.window))) sights.push({ answer: old, view, drawn });
  }
  return sights;
}

/** What analysis `k`'s older answers show in `sights`: their counts, their items and their lost
 * input. Their boxes are found by the pointer where they show. */
function keptTrack(d: DrawTracks, k: number, row: TrackRow, sights: readonly Sight[], boxes: Box[]): void {
  const { ctx } = d;
  const alpha = ctx.globalAlpha;
  for (const { answer, view, drawn } of sights) {
    const { lane } = answer;
    const x0 = Math.max(d.plotLeft, d.xAt(view.start));
    const x1 = Math.min(d.plotRight, d.xAt(view.end));
    const there = { ...d, view, plotLeft: x0, plotRight: x1 };
    ctx.save();
    across(ctx, row.places, x0, x1);
    ctx.clip();
    if (lane.provisional) ctx.globalAlpha = alpha * PALE;
    if (lane.density) density(there, row, answer);
    if (lane.items) items(there, k, row, lane, boxes, drawn);
    ctx.globalAlpha = alpha;
    ctx.fillStyle = d.palette.wash;
    for (const [from, to] of lane.lost) {
      const l = Math.max(x0, d.xAt(from));
      const r = Math.min(x1, d.xAt(to));
      if (r > l) for (const p of row.places) ctx.fillRect(l, p.top, Math.max(1, r - l), p.height);
    }
    ctx.restore();
  }
}

/** Where a track draws its names in the names column: the analysis's, at the column's left,
 * `NAME_LEFT` from it, as much of it as fits the room left of its first lane's row name
 * (`fitName`), and that room; and each row's, at the column's right, as much as fits the room it
 * has. A row's name fits the column where it alone overflows it, so neither runs into the other.
 * Where the room its first lane's row name leaves can't show the analysis's name, that row's name
 * gives way, cut or left off: the analysis's name opens its decoder, so it shows wherever the
 * column holds it (`leastRoom`). */
export function trackName(
  spec: TrackSpec,
  plotLeft: number,
  measure: (s: string) => number,
): { label: string | null; room: number; rows: (readonly [lane: number, name: string | null, room: number])[] } {
  const column = plotLeft - 12;
  const rows = namedRows(spec).map(([lane, name]) => [lane, fitName(name, column, measure), column] as const);
  const k = rows.findIndex(([lane]) => lane === 0);
  const first = k < 0 ? null : rows[k][1];
  let room = first ? column - Math.min(measure(first), column) - NAME_GAP : column;
  let label = fitName(spec.label, room, measure);
  const least = leastRoom(spec.label, measure);
  if (label === null && first && least <= column) {
    room = least;
    label = fitName(spec.label, room, measure);
    const left = column - room - NAME_GAP;
    rows[k] = [0, fitName(namedRows(spec)[k][1], left, measure), left];
  }
  return { label, room, rows };
}

/** How far right of the names column's left a track's name starts. */
export const NAME_LEFT = 6;

/** The names of a track that stands under a plot's channels, in its names column: the analysis's at
 * the column's left (`trackName`), and each named row's beside the plot. */
function names(d: DrawTracks, { spec, places }: TrackRow): void {
  const { ctx, palette: p, plotLeft } = d;
  const middle = (lane: number) => places[0].top + (lane + 0.5) * LANE_PX + 4;
  const labelFont = d.font(d.labelPx, 500);
  ctx.font = labelFont;
  const { label, room, rows } = trackName(spec, plotLeft, (s) => d.measure(s, labelFont));
  ctx.textAlign = "left";
  ctx.fillStyle = p.ink;
  if (label) ctx.fillText(label, NAME_LEFT, middle(0), room);
  ctx.textAlign = "right";
  ctx.fillStyle = p.ink2;
  for (const [lane, name, width] of rows) if (name) ctx.fillText(name, plotLeft - 6, middle(lane), width);
  ctx.textAlign = "left";
  // A row of more than one lane bracketed down its lanes beside the plot, so a lane under its
  // name, or under the track's where the row has none, reads as the row's.
  for (const { lanes, top: y, height } of places) {
    if (lanes < 2) continue;
    const [top, bottom] = [y + PAD, y + height - PAD];
    ctx.fillRect(plotLeft - BRACKET, top, 1, bottom - top);
    ctx.fillRect(plotLeft - BRACKET, top, BRACKET - 1, 1);
    ctx.fillRect(plotLeft - BRACKET, bottom - 1, BRACKET - 1, 1);
  }
}

function drawTrack(d: DrawTracks, k: number, row: TrackRow, answer: TrackAnswer | null, boxes: Box[]): void {
  const { ctx, palette: p, plotLeft, plotRight } = d;
  const { places } = row;
  if (places.length === 0) return;
  if (!row.listed) names(d, row);
  ctx.save();
  across(ctx, places, plotLeft, plotRight);
  ctx.clip();
  // Where its decoder stopped: past it nothing is still to come, so it's no input not decoded yet.
  const stop = answer?.lane.stopped ?? null;
  const stopX = stop === null ? plotRight : Math.min(plotRight, Math.max(plotLeft, d.xAt(stop.at)));
  const settledX = answer === null ? plotLeft : answer.lane.settled === null ? Infinity : Math.max(plotLeft, d.xAt(answer.lane.settled));
  if (settledX < stopX) for (const place of places) hatch(d, place, places[0].top, settledX, stopX);
  const kept = d.kept ? keptSights(d, k, d.kept, answer) : [];
  keptTrack(d, k, row, kept, boxes);
  if (answer) {
    const a = answer.lane;
    ctx.save();
    if (a.provisional) ctx.globalAlpha *= PALE;
    if (a.density) density(d, row, answer);
    if (a.density && row.listed) errorMarks(d, row, a.density, d.errors?.[k] ?? []);
    // A crowded track's rows of summary kinds, beside the others' counts.
    if (a.items) items(d, k, row, a, boxes);
    ctx.restore();
  }
  lines(d, k, row, answer ? [...kept, { answer, view: d.view, drawn: () => false }] : kept);
  if (answer) {
    const a = answer.lane;
    const selected = d.selected;
    if (a.density && selected?.analysis === k && !a.items?.some((i) => sameKey(i.key, selected.key))) {
      const x = d.xAt(selected.start);
      if (x >= plotLeft && x <= plotRight) {
        ctx.fillStyle = p.ink;
        ctx.fillRect(Math.round(x) - 1, places[0].top, 2, Math.min(places[0].height, LANE_PX));
      }
    }
    // Lost input, across every row, as a channel's lost time is shaded.
    ctx.fillStyle = p.wash;
    const shade = (x0: number, w: number) => places.forEach((place) => ctx.fillRect(x0, place.top, w, place.height));
    for (const [from, to] of a.lost) {
      const x0 = Math.max(plotLeft, d.xAt(from));
      const x1 = Math.min(plotRight, d.xAt(to));
      if (x1 > x0) shade(x0, Math.max(1, x1 - x0));
    }
    // From a stop on, as over lost input.
    if (stopX < plotRight) shade(stopX, plotRight - stopX);
  }
  ctx.restore();
}

/** Not decoded yet, from `x0` to `x1`: a pale wash with hairlines across it, quiet and without
 * hue. The hairlines run on from row to row of the track, whose first row is at `first`. */
function hatch(d: DrawTracks, { top, height }: TrackPlace, first: number, x0: number, x1: number): void {
  const { ctx, palette: p } = d;
  ctx.save();
  ctx.beginPath();
  ctx.rect(d.plotLeft, top, x1 - d.plotLeft, height);
  ctx.clip();
  ctx.save();
  ctx.globalAlpha *= PALE * 0.25;
  ctx.fillStyle = p.ink2;
  ctx.fillRect(x0, top, x1 - x0, height);
  ctx.restore();
  ctx.strokeStyle = p.hair;
  ctx.lineWidth = 1;
  ctx.beginPath();
  for (let x = x0 - height - ((top - first) % HATCH); x < x1; x += HATCH) {
    ctx.moveTo(x, top + height);
    ctx.lineTo(x + height, top);
  }
  ctx.stroke();
  ctx.restore();
}

/** Where `row` draws the items of the row whose first lane is `lane`, and its bits row `bits`. */
const placeOf = (row: TrackRow, lane: number): TrackPlace | undefined => row.places.find((p) => p.bits === null && p.lane === lane);
const bitsPlace = (row: TrackRow, bits: number): TrackPlace | undefined => row.places.find((p) => p.bits === bits);

/** Where each row's items start, in its lanes, as a crowded channel draws its edges: each column
 * where any does filled to the row's height, at the band's opacity for the rate they start at
 * (shade.ts `band`), so a steady run reads as one band and changes only at its edges; a mark along
 * the row's top where any is a condition. In each bits row, where the items start whose parts it draws:
 * a part lies inside its item, so parts are where items are. */
function density(d: DrawTracks, row: TrackRow, answer: TrackAnswer): void {
  const { ctx, palette: p } = d;
  const c = answer.columns;
  const alpha = ctx.globalAlpha;
  const parts = row.spec.bits.map(() => new Float64Array(c.count));
  const span = (i: number): [number, number] | null => {
    const x0 = d.xAt(c.x0 + i * c.per);
    const x1 = Math.max(x0 + 1, d.xAt(c.x0 + (i + 1) * c.per));
    return x1 < d.plotLeft || x0 > d.plotRight ? null : [x0, x1];
  };
  const fill = (n: number, [x0, x1]: [number, number], top: number, height: number) => {
    ctx.globalAlpha = alpha * band(rate(n, c.per, d.timebase));
    ctx.fillStyle = p.ink;
    ctx.fillRect(x0, top + PAD, x1 - x0, height - 2 * PAD);
    ctx.globalAlpha = alpha;
  };
  for (const r of answer.lane.density!.rows) {
    const place = placeOf(row, r.lane);
    const bits: Float64Array | undefined = parts[bitsRow(row.spec, r.lane)];
    for (let i = 0; i < r.counts.length; i++) {
      const n = r.counts[i];
      const m = r.marked[i] ?? 0;
      if (bits && i < bits.length) bits[i] += n;
      if (!place || (n === 0 && m === 0)) continue;
      const x = span(i);
      if (x === null) continue;
      if (n > 0) fill(n, x, place.top, place.height);
      if (m > 0) {
        ctx.fillStyle = p.attention;
        ctx.fillRect(x[0], place.top, x[1] - x[0], PAD);
      }
    }
  }
  for (const [k, counts] of parts.entries()) {
    const place = bitsPlace(row, k);
    for (let i = 0; place && i < counts.length; i++) {
      const x = counts[i] > 0 ? span(i) : null;
      if (x !== null) fill(counts[i], x, place.top, place.height);
    }
  }
  if (answer.lane.provisional) {
    const { top, height } = row.places[0];
    const y = top + (row.listed ? height : LANE_PX) - PAD / 2;
    ctx.strokeStyle = p.ink2;
    ctx.setLineDash([...DASH]);
    ctx.beginPath();
    ctx.moveTo(d.plotLeft, y);
    ctx.lineTo(d.plotRight, y);
    ctx.stroke();
    ctx.setLineDash([]);
  }
}

/** Marks the foot of the row that stands for a decoder at each error, where it only counts its
 * items, so none says it. */
function errorMarks(d: DrawTracks, row: TrackRow, counts: NonNullable<LaneAnswer["density"]>, errors: ArrayLike<number>): void {
  const lead = row.spec.lead ?? 0;
  const place = placeOf(row, lead);
  if (!place || !counts.rows.some((r) => r.lane === lead)) return;
  d.ctx.fillStyle = d.palette.faultFill;
  let last = -Infinity;
  for (let i = 0; i < errors.length; i++) {
    const x = Math.round(d.xAt(errors[i]));
    if (x > d.plotRight) break;
    if (x < d.plotLeft || x === last) continue;
    d.ctx.fillRect(x - 1, place.top + place.height - FOOT - 1, FOOT, FOOT + 1);
    last = x;
  }
}

/** Room that no text fits, in CSS pixels: thousands of boxes have less, and take no measuring. */
const LEAST_TEXT = 2;

/** Text to draw once the shapes under it are. */
type Text = readonly [font: string, colour: string, align: CanvasTextAlign, text: string, x: number, y: number];

/** The tallest a box is drawn in a view's row, in CSS pixels, and the least height that holds a
 * label clear of the selected item's outline. */
const BOX_PX = 22;
const TEXT_PX = 18;

/** From where to where `place` draws lane `k` of the `of` its height is shared among. In a stacked
 * track each lane has its own height. */
function share({ listed }: TrackRow, place: TrackPlace, k: number, of: number): [number, number] {
  if (!listed) return [place.top + k * LANE_PX + PAD, place.top + (k + 1) * LANE_PX - PAD];
  const each = place.height / of;
  const pad = Math.max(1, Math.min(PAD, (each - TEXT_PX) / 2), (each - BOX_PX) / 2);
  return [Math.round(place.top + k * each + pad), Math.round(place.top + (k + 1) * each - pad)];
}

/** Of each item of an answer: how many lanes the items it overlaps take, with those they overlap
 * in turn, which share one count; and where the next item of its row starts. */
type Shared = ReadonlyMap<ItemAnswer, { readonly over: { readonly lanes: number }; readonly next: number }>;

/** An answer as a view's rows draw it, whose row from lane `lead` on stands for the decoder. An error
 * that happened to nothing in that row (`Wrong.apart`) is one of its items too, among `items`, where
 * the row has nothing at its time; else it is in `over`, and marks the row's foot. */
interface Listed {
  readonly items: readonly ItemAnswer[];
  readonly over: readonly ItemAnswer[];
  readonly shared: Shared;
}
const listedIn = new WeakMap<LaneAnswer, Listed>();

function listed(a: LaneAnswer, lead: number): Listed {
  let out = listedIn.get(a);
  if (out) return out;
  const all = a.items ?? [];
  const apart = all.filter((i) => i.wrong?.apart).map((i): ItemAnswer => ({ ...i, row: lead, lane: lead, parts: [] }));
  const there = apart.length > 0 ? all.filter((i) => i.row === lead) : [];
  const over = apart.filter((e) => there.some((i) => i.start < e.end && e.start < i.end));
  const items = apart.length > over.length ? [...all, ...apart.filter((e) => !over.includes(e))] : all;
  listedIn.set(a, (out = { items, over, shared: sharedOf(items) }));
  return out;
}

function sharedOf(of: readonly ItemAnswer[]): Shared {
  const rows = new Map<number, ItemAnswer[]>();
  for (const item of of) {
    const row = rows.get(item.row);
    if (row) row.push(item);
    else rows.set(item.row, [item]);
  }
  const all = new Map<ItemAnswer, { over: { lanes: number }; next: number }>();
  for (const items of rows.values()) {
    items.sort((p, q) => p.start - q.start);
    let over = { lanes: 1, end: -Infinity };
    items.forEach((item, i) => {
      if (item.start >= over.end) over = { lanes: 1, end: item.end };
      over.end = Math.max(over.end, item.end);
      over.lanes = Math.max(over.lanes, (item.lane ?? item.row) - item.row + 1);
      all.set(item, { over, next: items[i + 1]?.start ?? Infinity });
    });
  }
  return all;
}

const stretchesIn = new WeakMap<LaneAnswer, ReadonlyMap<ItemAnswer, SaidAnswer>>();

/** The stretch of its row's text that each item of `a` is in, where it is in one. */
function stretchesOf(a: LaneAnswer): ReadonlyMap<ItemAnswer, SaidAnswer> {
  const known = stretchesIn.get(a);
  if (known) return known;
  const of = new Map<ItemAnswer, SaidAnswer>();
  for (const { row, stretches } of a.said ?? []) {
    let at = 0;
    for (const item of a.items ?? []) {
      if (item.row !== row) continue;
      while (at < stretches.length && byKey(stretches[at].last, item.key) < 0) at++;
      if (at < stretches.length && byKey(stretches[at].first, item.key) <= 0) of.set(item, stretches[at]);
    }
  }
  stretchesIn.set(a, of);
  return of;
}

/** The rows of `a` that say their text in place of their items' own words: those whose widest item has
 * no room for a W, so that the zoom alone decides it, and no letter a pan brings in. */
function saying(d: DrawTracks, a: LaneAnswer, font: string): ReadonlySet<number> {
  const least = d.measure("W", font) + 2 * PAD;
  const wide = (ticks: number) => d.xAt(d.view.start + ticks) - d.xAt(d.view.start);
  return new Set(a.said?.filter((s) => wide(s.widest) < least).map((s) => s.row));
}

/** How tall the foot of a box is that says something went wrong, and how narrow a box is all in its
 * colour, in CSS pixels. */
const FOOT = 3;
const FOOT_FROM = 4;

/** The items the window meets, as the worker laid them on lanes: boxes with the fullest label
 * that fits, a condition outlined in the attention ink, the selected one in ink; in a view's rows
 * the fault colour along the foot of what went wrong and in its words; and in their bits
 * rows their spanned fields, filled in their drivers' colours, with their values or bits. Of those
 * in a line (`lines`), only the foot of what went wrong. Those for which `drawn` a newer answer
 * draws. */
function items(d: DrawTracks, k: number, row: TrackRow, a: LaneAnswer, boxes: Box[], drawn?: (item: ItemAnswer) => boolean): void {
  const { ctx, palette: p, plotLeft, plotRight } = d;
  const labelFont = d.font(d.labelPx);
  const figuresFont = d.font(d.labelPx - 1, 400, p.fontFigures);
  const dashed = a.provisional;
  const colours = row.spec.roles.map((name) => d.roleColour(name));
  const outlines = new Boxes(d, dashed);
  const { bands } = outlines;
  const texts: Text[] = [];
  const says = saying(d, a, labelFont);
  const places = new Map(row.places.flatMap((place) => (place.bits === null ? [[place.lane, place] as const] : [])));
  const own = row.listed ? listed(a, row.spec.lead ?? 0) : null;
  /** The rows the answer counts items in, which begin anywhere. */
  const crowded = new Set(a.density?.rows.map((r) => r.lane));
  const [from, to] = [Math.floor(d.view.start), Math.ceil(d.view.end)];
  for (const item of own?.items ?? a.items ?? []) {
    // The answer can be for another window than the view's, which has moved on from it.
    if (item.end < from || item.start >= to || drawn?.(item)) continue;
    const x0 = Math.max(plotLeft, d.xAt(item.start));
    const x1 = Math.max(x0 + 1, Math.min(plotRight, d.xAt(item.end)));
    const place = places.get(item.row);
    if (item.lane === null) {
      // Every lane of its row holds an item it overlaps: an overflow mark over its first lane.
      if (place) bands.fill(p.attention, Math.round(x0), place.top, 1, PAD);
      continue;
    }
    const bits = bitsRow(row.spec, item.row);
    const under = bits < 0 ? undefined : bitsPlace(row, bits);
    if (under) parts(d, under.top, item.parts, colours, figuresFont, bands, texts);
    if (!place) continue;
    const beside = own?.shared.get(item);
    const wrong = own ? item.wrong : undefined;
    const [y0, y1] = share(row, place, item.lane - item.row, beside?.over.lanes ?? 1);
    const picked = (s: Picked | null) => s !== null && s.analysis === k && sameKey(s.key, item.key);
    const selected = picked(d.selected);
    const narrow = x1 - x0 < FOOT_FROM;
    const colour = selected ? p.ink : wrong && narrow ? p.faultFill : item.condition ? p.attention : p.ink2;
    const width = selected ? 2 : 1;
    let room = x1 - x0 - 2 * PAD;
    const mark = endMark(d, item, dashed);
    const shape = mark === null ? "whole" : "open";
    if (says.has(item.row) && stretchesOf(a).has(item)) {
      if (wrong) bands.fill(p.faultFill, x0, y1 - width - FOOT, x1 - x0, FOOT);
      boxes.push(boxOf(k, item, x0, x1, y0, y1, shape));
      continue;
    }
    if (mark === null) outlines.outline(colour, width, x0, y0, x1, y1);
    else room -= openBox(d, colour, width, [x0, y0, x1, y1], mark, labelFont, texts);
    if (wrong) bands.fill(p.faultFill, x0, narrow ? y0 : y1 - width - FOOT, x1 - x0, narrow ? y1 - y0 : FOOT);
    const fits = y1 - y0 >= TEXT_PX;
    const labels = wrong?.both ? [wrong.both, ...wrong.error, ...item.labels] : item.labels;
    const said = fits && room >= LEAST_TEXT ? labels.find((text) => d.measure(text, labelFont) <= room) : undefined;
    if (said) texts.push([labelFont, wrong ? p.fault : p.ink, "left", said, x0 + PAD, (y0 + y1) / 2 + 4]);
    else if (fits && beside && !crowded.has(item.row)) {
      const past = Math.min(plotRight, d.xAt(beside.next)) - x1 - 2 * PAD;
      const text = past >= LEAST_TEXT ? labels.find((text) => d.measure(text, labelFont) <= past) : undefined;
      if (text) texts.push([labelFont, wrong ? p.fault : colour, "left", text, x1 + PAD, (y0 + y1) / 2 + 4]);
    }
    boxes.push(boxOf(k, item, x0, x1, y0, y1, shape));
  }
  for (const item of own?.over ?? []) {
    const place = places.get(item.row);
    if (!place || item.end < from || item.start >= to || drawn?.(item)) continue;
    const x0 = Math.max(plotLeft, d.xAt(item.start));
    const x1 = Math.max(x0 + FOOT, Math.min(plotRight, d.xAt(item.end)));
    const [, foot] = share(row, place, 0, 1);
    bands.fill(p.faultFill, x0, foot - 1 - FOOT, x1 - x0, FOOT);
    boxes.push(boxOf(k, item, x0, x1, foot - 2 * FOOT, foot, null));
  }
  outlines.draw(ctx);
  write(ctx, texts);
}

/** What stands in `item`'s box in place of its right side, where it was cut short or has no end yet; null
 * where it has one, or where that is past the plot. */
function endMark(d: DrawTracks, item: ItemAnswer, provisional: boolean): string | null {
  if (item.cut !== null && d.xAt(item.end) <= d.plotRight) return "/";
  return item.open && !provisional ? (d.openMark ? "?" : "") : null;
}

/** Draws a box open at its right, `mark` there where it has the room: how much of that it takes. */
function openBox(d: DrawTracks, colour: string, width: number, [x0, y0, x1, y1]: readonly [number, number, number, number], mark: string, font: string, texts: Text[]): number {
  const { ctx } = d;
  const inset = Math.min(width, x1 - x0) / 2;
  const mid = (y0 + y1) / 2;
  ctx.strokeStyle = colour;
  ctx.lineWidth = width;
  ctx.beginPath();
  ctx.moveTo(x1 - inset, mid - PAD);
  ctx.lineTo(x1 - inset, y0 + inset);
  ctx.lineTo(x0 + inset, y0 + inset);
  ctx.lineTo(x0 + inset, y1 - inset);
  ctx.lineTo(x1 - inset, y1 - inset);
  ctx.lineTo(x1 - inset, mid + PAD);
  ctx.stroke();
  const wide = d.measure(mark, font);
  if (!mark || wide > x1 - x0 - 2 * PAD) return 0;
  texts.push([font, d.palette.ink, "right", mark, x1 - PAD, mid + 4]);
  return wide + PAD;
}

function write(ctx: CanvasRenderingContext2D, texts: readonly Text[]): void {
  for (const [font, colour, align, text, x, y] of texts) {
    ctx.font = font;
    ctx.fillStyle = colour;
    ctx.textAlign = align;
    ctx.fillText(text, x, y);
  }
  ctx.textAlign = "left";
}

/** Boxes' outlines, and what `bands` fills under them: those of a provisional answer dashed, but for the
 * selected one's, 2 wide. */
class Boxes {
  readonly bands: Bands;
  readonly #dashed: boolean;
  /** Those dashed, by colour: a dash can't be drawn by the column. */
  readonly #dashes = new Map<string, number[]>();

  constructor(d: DrawTracks, dashed: boolean) {
    this.bands = new Bands(d.plotLeft, d.plotRight, d.dpr);
    this.#dashed = dashed;
  }

  outline(colour: string, width: number, x0: number, y0: number, x1: number, y1: number): void {
    if (!this.#dashed || width > 1) {
      this.bands.outline(colour, width, x0, y0, x1 - x0, y1 - y0);
      return;
    }
    const rects = this.#dashes.get(colour);
    const rect = [x0 + 0.5, y0 + 0.5, x1 - x0 - 1, y1 - y0 - 1];
    if (rects) rects.push(...rect);
    else this.#dashes.set(colour, rect);
  }

  draw(ctx: CanvasRenderingContext2D): void {
    this.bands.draw(ctx);
    ctx.lineWidth = 1;
    ctx.setLineDash([...DASH]);
    for (const [colour, rects] of this.#dashes) {
      ctx.strokeStyle = colour;
      ctx.beginPath();
      for (let i = 0; i < rects.length; i += 4) ctx.rect(rects[i], rects[i + 1], rects[i + 2], rects[i + 3]);
      ctx.stroke();
    }
    ctx.setLineDash([]);
  }
}

/** What an answer shows of a stretch of a row's text: its box, the words of the items in it, where the
 * next box begins, and where the items are that mark it: the selected one, and those with a condition. */
interface Line {
  readonly stretch: SaidAnswer;
  readonly provisional: boolean;
  readonly x0: number;
  readonly y0: number;
  readonly y1: number;
  readonly first: ItemAnswer;
  x1: number;
  last: ItemAnswer;
  next: number;
  words: string;
  readonly marks: (readonly [item: ItemAnswer, selected: boolean, x0: number, x1: number])[];
}

/** What `sight` shows of the stretches of a row's text, in time order. */
function linesOf(d: DrawTracks, k: number, row: TrackRow, { answer: { lane: a }, view, drawn }: Sight, font: string): Line[] {
  const says = saying(d, a, font);
  if (says.size === 0) return [];
  const lines: Line[] = [];
  const shared = row.listed ? listed(a, row.spec.lead ?? 0).shared : null;
  const [left, right] = [Math.max(d.plotLeft, d.xAt(view.start)), Math.min(d.plotRight, d.xAt(view.end))];
  for (const [item, stretch] of stretchesOf(a)) {
    const place = says.has(item.row) ? placeOf(row, item.row) : undefined;
    if (!place || item.lane === null || item.end <= view.start || item.start >= view.end || drawn(item)) continue;
    const x0 = Math.max(left, d.xAt(item.start));
    const x1 = Math.min(right, Math.max(x0 + 1, d.xAt(item.end)));
    const beside = shared?.get(item);
    let line = lines.at(-1);
    if (line?.stretch !== stretch) {
      const [y0, y1] = share(row, place, item.lane - item.row, beside?.over.lanes ?? 1);
      lines.push((line = { stretch, provisional: a.provisional, x0, x1, y0, y1, first: item, last: item, next: x1, words: "", marks: [] }));
    }
    [line.x1, line.last, line.next] = [x1, item, beside ? d.xAt(beside.next) : x1];
    const selected = d.selected?.analysis === k && sameKey(d.selected.key, item.key);
    if (selected || item.condition) line.marks.push([item, selected, x0, x1]);
  }
  for (const line of lines) {
    const { text, ends } = line.stretch;
    line.words = text.slice(ends.findIndex((end) => end >= line.first.end), ends.findLastIndex((end) => end <= line.last.end) + 1);
  }
  return lines;
}

const within = ({ first, last }: SaidAnswer, { key }: ItemAnswer): boolean => byKey(first, key) <= 0 && byKey(key, last) <= 0;

/** The text of the rows that say it (`saying`), over what `sights` show: a box a stretch, open where its
 * last item is, its words whole in it or beside it, else cut in it. Its top and foot are in the attention
 * ink over an item with a condition, whose sides would cut through the words, and the selected item is
 * outlined over it. A stretch that runs on from one answer's part of the view into another's is one. */
function lines(d: DrawTracks, k: number, row: TrackRow, sights: readonly Sight[]): void {
  const { ctx, palette: p } = d;
  const font = d.font(d.labelPx);
  const all = sights.flatMap((sight) => linesOf(d, k, row, sight, font)).sort((a, b) => a.y0 - b.y0 || a.x0 - b.x0);
  const joined: Line[] = [];
  for (const line of all) {
    const before = joined.at(-1);
    const runsOn = before?.y0 === line.y0 && before.provisional === line.provisional && (within(before.stretch, line.first) || within(line.stretch, before.last));
    if (!runsOn) {
      joined.push(line);
      continue;
    }
    const [words, marks] = [before.words + line.words, [...before.marks, ...line.marks]];
    joined[joined.length - 1] = { ...line, x0: before.x0, first: before.first, words, marks };
  }
  for (const pale of [true, false]) {
    const shown = joined.filter((l) => l.provisional === pale);
    if (shown.length === 0) continue;
    ctx.save();
    if (pale) ctx.globalAlpha *= PALE;
    const boxes = new Boxes(d, pale);
    const texts: Text[] = [];
    for (const line of shown) {
      const { x0, y0, x1, y1, last } = line;
      const mark = endMark(d, last, pale);
      let taken = 0;
      if (mark === null) boxes.outline(p.ink2, 1, x0, y0, x1, y1);
      else taken = openBox(d, p.ink2, 1, [x0, y0, x1, y1], mark, font, texts);
      texts.push(...wordsOf(d, line, taken, font));
    }
    boxes.draw(ctx);
    const over = new Bands(d.plotLeft, d.plotRight, d.dpr);
    for (const { y0, y1, marks } of shown) {
      for (const [item, selected, x0, x1] of marks) {
        if (!selected) for (const y of [y0, y1 - 1]) over.fill(p.attention, x0, y, x1 - x0, 1);
        else if (endMark(d, item, pale) === null) over.outline(p.ink, 2, x0, y0, x1 - x0, y1 - y0);
        else openBox(d, p.ink, 2, [x0, y0, x1, y1], "", font, []);
      }
    }
    over.draw(ctx);
    write(ctx, texts);
    ctx.restore();
  }
}

/** The words of `line` as they are drawn, in its box less what is `taken` there, or beside it; none where
 * neither has room. */
function wordsOf(d: DrawTracks, { words, x0, x1, y0, y1, next }: Line, taken: number, font: string): Text[] {
  if (y1 - y0 < TEXT_PX) return [];
  const measure = (s: string) => d.measure(s, font);
  const [room, y, wide] = [x1 - x0 - 2 * PAD - taken, (y0 + y1) / 2 + 4, measure(words)];
  if (wide > room && wide <= Math.min(d.plotRight, next) - x1 - 2 * PAD) return [[font, d.palette.ink2, "left", words, x1 + PAD, y]];
  const said = room < LEAST_TEXT ? null : elide(words, room, measure, 1);
  return said ? [[font, d.palette.ink, "left", said, x0 + PAD, y]] : [];
}

/** `item`'s box, for the pointer. */
const boxOf = (analysis: number, item: ItemAnswer, x0: number, x1: number, y0: number, y1: number, outline: Box["outline"]): Box => ({ analysis, key: item.key, start: item.start, end: item.end, x0, x1, y0, y1, hover: item.hover, label: item.labels[0] ?? "", outline });

function parts(d: DrawTracks, top: number, list: NonNullable<LaneAnswer["items"]>[number]["parts"], colours: readonly (string | null)[], font: string, bands: Bands, texts: Text[]): void {
  const { palette: p, plotLeft, plotRight } = d;
  const y0 = top + PAD;
  const y1 = top + LANE_PX - PAD;
  for (const part of list) {
    const a = d.xAt(part.start);
    const b = d.xAt(part.end);
    if (b < plotLeft || a > plotRight) continue;
    const x0 = Math.max(plotLeft, a);
    const x1 = Math.min(plotRight, b);
    const colour = part.role === null ? null : colours[part.role];
    if (colour) bands.fill(colour, x0, y0, x1 - x0, y1 - y0, PART);
    bands.outline(p.ink2, 1, x0, y0, x1 - x0, y1 - y0);
    if (part.elements) {
      // Its bits: each cell's start ticked, its value in the cell's middle.
      for (const [s, e, value] of part.elements) {
        const ea = d.xAt(s);
        const eb = d.xAt(e);
        if (eb < plotLeft || ea > plotRight) continue;
        bands.fill(p.ink, Math.round(ea), y1 - 4, 1, 4);
        texts.push([font, p.ink, "center", value, (ea + eb) / 2, (y0 + y1) / 2 + 4]);
      }
      continue;
    }
    const room = x1 - x0 - 2 * PAD;
    if (room < LEAST_TEXT) continue;
    const text = part.texts.find((t) => t !== "" && d.measure(t, font) <= room);
    if (text) texts.push([font, p.ink2, "left", text, x0 + PAD, (y0 + y1) / 2 + 4]);
  }
}

/** How far beside a box, in CSS pixels, the pointer still finds it: an item a pixel wide, as a WAIT
 * is where it first draws, takes no pixel-exact aim. */
export const HIT_PX = 3;

/** The box under (x, y), if any: the last drawn, which is on top; else the nearest in its row within
 * `HIT_PX` of x. */
export function boxAt(boxes: readonly Box[], x: number, y: number): Box | null {
  let near: Box | null = null;
  let gap = HIT_PX;
  for (let i = boxes.length - 1; i >= 0; i--) {
    const b = boxes[i];
    if (y < b.y0 || y > b.y1) continue;
    if (x >= b.x0 && x <= b.x1) return b;
    const d = x < b.x0 ? b.x0 - x : x - b.x1;
    if (d <= gap && (near === null || d < gap)) [near, gap] = [b, d];
  }
  return near;
}
