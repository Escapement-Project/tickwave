// A view's rows as one list (rows.ts), laid out from the top and named in the names column: each
// row's height, the lines of the tree beside decoders that share wires, and the names. The plot
// draws the traces and the items in the places this gives.

import type { ViewRow } from "../rows.ts";
import type { Palette } from "../palette.ts";
import { grown } from "./heights.ts";
import { elide, elideName } from "./fit.ts";
import { of } from "../tr.ts";

/** A row of a view: one of rows.ts's, or under the digital channel `of`, how long each of its pulses lasts;
 * or where a digital channel is being made from the analog one `of`, the form that makes it. */
export type ShownRow = ViewRow | { readonly kind: "lengths"; readonly of: number } | { readonly kind: "levels"; readonly of: number };

/** A row of a view's list, with what its names column says. A channel is its place in the recording,
 * an overlaid row its first trace's. */
export interface ListRow {
  readonly row: ShownRow;
  /** The place, among what the reader moves as a whole, of what it belongs to. */
  readonly of: number;
  readonly name: string;
  /** After its name in quiet ink while it has the room: a decoder's wires, or what it stands on. */
  readonly beside: string;
  /** The two with their channels' names whole, where they have any. */
  readonly whole?: { readonly name?: string; readonly beside?: string };
  /** How far in the tree under one set of wires it stands; null outside one. */
  readonly depth: number | null;
  /** Whether a control before its name folds it. */
  readonly folds: boolean;
  /** For a row of a track, which of the track's rows it is (decoded.ts's `TrackPlace`). */
  readonly place: { readonly lane: number; readonly lanes: number; readonly bits: number | null } | null;
}

export interface RowList {
  readonly rows: readonly ListRow[];
  /** The rows there would be if the reader had opened and folded no decoder: the plot's height is shared
   * among these, so opening one moves nothing above it. */
  readonly first: readonly ViewRow[];
  /** The group of channels named in a band over what stands at a place, with its first channel. */
  readonly heads: ReadonlyMap<number, { readonly group: string; readonly index: number }>;
  /** The names column's width. Where names stand over their rows, the plot's margin. */
  readonly column: number;
  /** The height of the line over each row that its name stands in; 0 for names beside the rows. */
  readonly band: number;
  /** Where a channel's name starts, after its row's grip where it has one, and that of its row of pulse
   * lengths, after what takes the row away. */
  readonly names: { readonly channel: number; readonly lengths: number };
  /** How many of the places, from the first, stay in sight as the others scroll. */
  readonly kept: number;
  /** What the reader is moving, by its place (`ListRow.of`), drawn faded. */
  readonly moving: number | null;
}

/** A row of the list where the layout puts it, the line its name stands in included. */
export interface ListLine extends ListRow {
  readonly id: string;
  readonly top: number;
  readonly height: number;
}

/** What tells a row from every other of its list, whatever is open. */
export function rowId(row: ShownRow): string {
  if (row.kind === "channel" || row.kind === "wire") return `c${row.channel}`;
  if (row.kind === "lengths") return `l${row.of}`;
  if (row.kind === "levels") return `v${row.of}`;
  if (row.kind === "bits") return `b${row.analysis}.${row.bits}`;
  if (row.kind === "more") return `m${row.analyses.join(".")}`;
  return `t${row.analysis}.${row.row}`;
}

/** What a row takes, and with room to spare, the most it takes. */
export interface Sized {
  readonly height: number;
  readonly most: number;
}

/** `list`'s rows from `top` on, each as high as `sized` says or, for those of the first,
 * with its share of `room`, and where the bands of its `heads` stand, each `head` high, by their
 * places. Only the first rows that end by `tallest`, one at least. */
export function placed(list: RowList, top: number, room: number | null, tallest: number, sized: (row: ShownRow) => Sized, head: number): { readonly lines: ListLine[]; readonly heads: ReadonlyMap<number, number> } {
  const first = list.first.map(sized);
  const taken = first.reduce((sum, s) => sum + s.height + list.band, list.heads.size * head);
  const shared = grown(first.map((s) => s.height), first.map((s) => s.most), room === null ? 0 : Math.max(0, room - taken));
  const heights = new Map(list.first.map((row, i) => [rowId(row), shared[i]]));
  const lines: ListLine[] = [];
  const heads = new Map<number, number>();
  // A group that is shut has its band and no rows.
  const waiting = [...list.heads.keys()].sort((a, b) => a - b);
  const headsBy = (of: number) => {
    for (; waiting.length > 0 && waiting[0] <= of; top += head) heads.set(waiting.shift()!, top);
  };
  for (const r of list.rows) {
    const under = top;
    headsBy(r.of);
    const id = rowId(r.row);
    const height = list.band + (heights.get(id) ?? sized(r.row).height);
    if (lines.length > 0 && top + height > tallest) {
      // Nor has a band a row under it there.
      for (const [of, at] of heads) if (at >= under) heads.delete(of);
      return { lines, heads };
    }
    lines.push({ ...r, id, top, height });
    top += height;
  }
  headsBy(Infinity);
  return { lines, heads };
}

/** The names column's places, in CSS pixels from the left: a row's grip, the control that folds it,
 * and its name, further in after such a control, and by `STEP` for each decoder it stands on. */
export const GRIP_X = 4;
export const FOLD_X = 18;
export const NAME_X = 25;
export const NAME_IN = 45;
const STEP = 9;
/** Where the tree's lines run, under the grip. */
const TREE_X = 9;
export const NAME_PX = 13;
const BESIDE_PX = 11.5;
/** The height of a line of text a name stands in, and of the key's under it: in a row with the room,
 * and in one of an article's. */
const LINES = [17, 13] as const;
/** The same for a row `height` high; 0 for one that holds no two. */
const linePx = (height: number): number => LINES.find((px) => height >= 2 * px) ?? 0;
const GAP = 8;

/** Where `line`'s name starts. */
export function nameX(line: ListRow, names: RowList["names"]): number {
  const { kind } = line.row;
  const channel = kind === "channel" || (line.depth === null && (kind === "wire" || kind === "lengths"));
  return (channel ? names[kind === "lengths" ? "lengths" : "channel"] : NAME_IN) + (line.depth ?? 0) * STEP;
}

/** The middle of the text `line`'s name stands in, down from its top; `keyed` with a key under it. */
export function nameMiddle(line: ListLine, band: number, keyed: boolean): number {
  if (band > 0) return band / 2;
  return line.height / 2 - (keyed ? linePx(line.height) / 2 : 0);
}

/** The height of a line that one trace of several in a row has its name on. */
export const TRACE_PX = 20;

/** The middles of `n` such lines in a row `height` high, down from its top. */
export function linesIn(height: number, n: number): number[] {
  const px = Math.min(TRACE_PX, height / n);
  return Array.from({ length: n }, (_, i) => height / 2 + (i - (n - 1) / 2) * px);
}

/** A part of a row's key: a line as the trace draws it, and what it is, shorter by `name`. */
export interface KeyPart {
  readonly name: string;
  readonly label?: string;
  /** Its scale, after its name where the line holds every part's. */
  readonly says?: string;
  readonly colour: string;
  readonly dash: readonly number[] | null;
  readonly weight: number;
}

export interface DrawNames {
  readonly ctx: CanvasRenderingContext2D;
  readonly palette: Palette;
  readonly list: RowList;
  readonly lines: readonly ListLine[];
  readonly width: number;
  readonly measure: (text: string, font: string) => number;
  readonly font: (px: number, weight?: number) => string;
  /** The room at the names column's right that a row's reading takes, by its id. */
  readonly readings: ReadonlyMap<string, number>;
  /** The room an analog row's scale takes there. */
  readonly scale: (line: ListLine) => number;
  /** Who drives a wire, or an overlaid row's traces, each with the line it draws in. */
  readonly key: (line: ListLine) => readonly KeyPart[];
  /** Whether the row's names are drawn elsewhere: a line a trace, beside a row that several share. */
  readonly named: (line: ListLine) => boolean;
  /** Whether the key is the row's name: several traces', in the line over them. */
  readonly keyed: (line: ListLine) => boolean;
}

/** How far right a row's name may go. */
export function nameEnd(line: ListLine, list: RowList, width: number, scale: number): number {
  const scaled = ["channel", "wire", "lengths"].includes(line.row.kind);
  return (list.band > 0 ? width - 10 : list.column - 8) - (scaled ? scale : 0);
}

/** How far right its reading goes: over the scale's room, between the values at the row's top and
 * bottom, or in the line over the row, up to the scale's figures there. */
export const readingEnd = (line: ListLine, list: RowList, width: number, scale: number): number => nameEnd(line, list, width, list.band > 0 ? scale : 0);

const SWATCH_PX = 14;

/** Draws each row's name, its key, and the tree's lines, on the ground its kind stands on: the ids
 * of the rows whose key stands under the name. */
export function drawNames(d: DrawNames): ReadonlySet<string> {
  const keyed = new Set<string>();
  const { ctx, palette: p, list, lines } = d;
  const right = list.band > 0 ? d.width : list.column;
  const nameFont = d.font(NAME_PX, 600);
  const quietFont = d.font(BESIDE_PX);
  ctx.textAlign = "left";
  for (const line of lines) {
    const height = list.band || line.height;
    const inner = !["channel", "decoder", "levels"].includes(line.row.kind);
    if (inner) {
      ctx.fillStyle = p.wash;
      ctx.globalAlpha = 0.5;
      ctx.fillRect(0, line.top, right, height);
      ctx.globalAlpha = 1;
    }
    ctx.fillStyle = p.hair;
    ctx.fillRect(0, Math.round(line.top + line.height) - 1, right, 1);
    if (d.named(line)) continue;
    const key = d.key(line);
    if (d.keyed(line)) {
      drawKey(d, key, nameX(line, list.names), line.top + nameMiddle(line, list.band, false) + 4.5, nameEnd(line, list, d.width, 0), false, true);
      continue;
    }
    const under = key.length > 0 && list.band === 0 && linePx(line.height) > 0;
    if (under) keyed.add(line.id);
    const base = line.top + nameMiddle(line, list.band, under) + 4.5;
    const x = nameX(line, list.names);
    const reading = d.readings.get(line.id) ?? 0;
    const scale = d.scale(line);
    const end = Math.min(nameEnd(line, list, d.width, scale), readingEnd(line, list, d.width, scale) - (reading > 0 ? reading + GAP : 0));
    ctx.font = nameFont;
    const measure = (s: string) => d.measure(s, nameFont);
    const name = elideName(line.name, end - x, measure, 1);
    const plain = line.row.kind === "decoder" || line.row.kind === "channel" || line.row.kind === "wire";
    ctx.fillStyle = plain ? p.ink : p.ink2;
    if (name) ctx.fillText(name, x, base);
    let at = x + (name ? measure(name) : 0) + GAP;
    // Beside a reading, what stands after the name shows whole or not at all, so that it stays as it
    // is while the figures come and go.
    const quiet = (s: string) => d.measure(s, quietFont);
    const said = line.row.kind === "lengths" ? of(line.beside) : line.beside;
    if (said && (reading === 0 || quiet(said) <= end - at)) {
      ctx.font = quietFont;
      ctx.fillStyle = p.ink2;
      const beside = elide(said, end - at, quiet, 2);
      if (beside) {
        ctx.fillText(beside, at, base);
        at += quiet(beside) + GAP;
      }
    }
    if (key.length === 0) continue;
    const [from, to] = under ? [x, nameEnd(line, list, d.width, 0)] : [at, end];
    drawKey(d, key, from, base + (under ? linePx(line.height) : 0), to, !under && reading > 0);
  }
  drawTree(d);
  return keyed;
}

/** How a key that is a row's name is set where it has the room. */
const NAMED = { px: NAME_PX, swatch: 18, gap: 12 } as const;
/** The size of what a part says after its name, and the room before that. */
const SAYS = { px: 11, gap: 5 } as const;

/** What such a key takes, `measure` giving a name's width, and `figures` that of what stands after it. */
export const keyWidth = (key: readonly KeyPart[], measure: (name: string) => number, figures: (says: string) => number): number =>
  key.reduce((sum, { name, says }) => sum + NAMED.swatch + 3 + measure(name) + (says ? SAYS.gap + figures(says) : 0) + NAMED.gap, -NAMED.gap);

/** `key` from `x` to `end` on the line `y`: in full where that holds it, else by its names, those set
 * closer where they need it, as many as it holds, or with `whole`, all or none. `named` sets it as a
 * row's name where it can. */
function drawKey({ ctx, palette: p, measure, font: fontOf }: DrawNames, key: readonly KeyPart[], x: number, y: number, end: number, whole: boolean, named = false): void {
  const names = key.map((k) => k.name);
  const font = (px: number) => fontOf(px, named ? 600 : undefined);
  const says = key.some((k) => k.says);
  const ways = [
    ...(says ? [{ texts: names, ...(named ? NAMED : { px: BESIDE_PX, swatch: SWATCH_PX, gap: GAP }), says }] : []),
    named ? { texts: names, ...NAMED } : { texts: key.map((k) => k.label ?? k.name), px: BESIDE_PX, swatch: SWATCH_PX, gap: GAP },
    { texts: names, px: BESIDE_PX, swatch: SWATCH_PX, gap: GAP },
    { texts: names, px: 10.5, swatch: 10, gap: 6 },
    { texts: names, px: 9.5, swatch: 8, gap: 5 },
  ].map((way) => ({ says: false, ...way }));
  const said = (i: number) => key[i].says ?? "";
  const wideIn = (way: (typeof ways)[number]) => (text: string, i: number) => way.swatch + 3 + measure(text, font(way.px)) + (way.says && said(i) ? SAYS.gap + measure(said(i), fontOf(SAYS.px)) : 0);
  const fits = ways.find((way) => way.texts.reduce((sum, text, i) => sum + wideIn(way)(text, i) + way.gap, x - way.gap) <= end);
  if (whole && !fits) return;
  const way = fits ?? ways[1];
  const { texts, px, swatch, gap } = way;
  for (const [i, { colour, dash, weight }] of key.entries()) {
    const wide = wideIn(way)(texts[i], i);
    if (x + wide > end) return;
    ctx.font = font(px);
    ctx.strokeStyle = colour;
    ctx.lineWidth = weight;
    ctx.setLineDash(dash ? dash.map((d) => d * weight) : []);
    ctx.beginPath();
    ctx.moveTo(x, y - 4);
    ctx.lineTo(x + swatch, y - 4);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = named ? p.ink : p.ink2;
    ctx.fillText(texts[i], x + swatch + 3, y);
    if (way.says && said(i)) {
      ctx.font = fontOf(SAYS.px);
      ctx.fillStyle = p.ink2;
      ctx.fillText(said(i), x + wide - measure(said(i), ctx.font), y);
    }
    x += wide + gap;
  }
}

/** The lines that join the rows under one set of wires: from the first down, a branch to each, and
 * to a decoder that stands on another from that one. */
function drawTree({ ctx, palette: p, list, lines }: DrawNames): void {
  ctx.strokeStyle = p.ink2;
  ctx.globalAlpha = 0.6;
  ctx.lineWidth = 1;
  ctx.beginPath();
  const middle = (line: ListLine) => Math.round(line.top + nameMiddle(line, list.band, false)) + 0.5;
  lines.forEach((line, i) => {
    if (line.depth === null) return;
    const branch = line.row.kind === "wire" || line.row.kind === "decoder";
    if (!branch) return;
    const depth = line.row.kind === "wire" ? 0 : line.depth;
    // Names over their rows leave the lines only the margin.
    const x = Math.round(TREE_X + (list.band > 0 ? 0 : depth * STEP)) + 0.5;
    // Up to the row it hangs from: the branch before it at its depth, or what it stands on. The
    // first of its group holds the grip, and the line starts under that.
    let from = i - 1;
    for (; from >= 0 && lines[from].of === line.of; from--) {
      const l = lines[from];
      if (l.row.kind === "wire" ? depth === 0 : l.row.kind === "decoder" && l.depth !== null && l.depth <= depth) break;
    }
    const over = from >= 0 && lines[from].of === line.of ? lines[from] : null;
    if (!over) return;
    const first = lines[from - 1]?.of !== line.of;
    const y = middle(line);
    ctx.moveTo(x, middle(over) + (first || over.depth !== depth ? 9 : 0));
    ctx.lineTo(x, y);
    ctx.lineTo(x + 5, y);
  });
  ctx.stroke();
  ctx.globalAlpha = 1;
}
