// The canvas renderer: an annotation lane, one row a channel, a decode's tracks under them, and a
// time axis, drawn at the device pixel ratio. It draws whatever data has arrived and asks for more;
// a fetch that completes schedules another frame.

import { covers, laneAnnotations, noteText, type Annotation, type Resolved } from "../annotations.ts";
import { rgba, type Palette } from "../palette.ts";
import { formatMarks, widestMark } from "../readouts.ts";
import { lengthAt, paintStretches, roleLook, type Look, type PaintSpan, type Role } from "../roles.ts";
import { clampRange, edgePlace, fitRange, markPlaces, rangeMarks, rounded, scaleLimits, type Marks, type ScaleLimits, type ValueRange } from "./scale.ts";
import { dashRuns, limits as overlayLimits, ranges as overlayRanges, resolutions as overlayResolutions, rows as overlayRows, swatchLength, traceColour, traceDash, wholes as overlayWholes, type Overlay } from "./overlay.ts";
import {
  axisPeriod,
  channelExtent,
  channelStart,
  endLosses,
  knownSpans,
  lostSpans,
  named,
  rebased,
  sampleTicks,
  spanned,
  type AnalogChannel,
  type Channel,
  type RecordingInfo,
  type Source,
} from "../source.ts";
import { timeAxis } from "./axis.ts";
import {
  analogFromOverview,
  analogFromSamples,
  columnsOver,
  digitalFromEdges,
  digitalFromLevels,
  HIGH,
  LineFit,
  lineRuns,
  lineSamples,
  lineValues,
  LOW,
  NONE,
  type AnalogColumns,
  type Grid,
} from "./columns.ts";
import { boxAt, DASH, drawTracks, LANE_PX, PALE, sameKey, stacked, trackGutter, trackHeight, NOTHING_DECODED, type Box, type Decoded, type Picked, type TrackPlace, type TrackRow } from "./decoded.ts";
import { reducedMotion } from "../face.ts";
import { LONGEST_SIDE, canvasRatio, clear, onColours, tallestCanvas } from "./canvas.ts";
import { fitName } from "./fit.ts";
import { grown, GROWS_TO } from "./heights.ts";
import type { Columns } from "../decode/protocol.ts";
import { layoutNotes, type NoteIn, type NoteOut } from "./notes.ts";
import { NAME_PX, drawNames, NAME_X, placed, type ListLine, type RowList, type Sized } from "./listed.ts";
import { AXIS_HEIGHT, drawMarks, flagsOf, heldAt, type Flag } from "./marks.ts";
import { looks } from "./shade.ts";
import { drawSheet, inkOf } from "./strips.ts";
import { digitalTrace, FillPen, type Fills, type Pen } from "./trace.ts";
import { EDGES_AT_MOST, grain, shareOf, Track, type Layer, type Tile } from "./track.ts";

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
interface Stretch {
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

/** Added to a role's name where a decode's paint from a provisional window gives it. */
const PROVISIONAL = "\u0001provisional";
/** What `bitPx` is kept by among a font's text widths. */
const BIT = "\u0001bit";

/** A digital row's fills: each layer's alpha, a column a device pixel from `left`, and the
 * layer's top and depth in device pixels, the band's and each rail's. */
interface Strips {
  readonly fills: Fills;
  readonly left: number;
  readonly layers: readonly (readonly [number, number])[];
}

export interface PlotConfig {
  readonly axis: boolean;
  /** Sub-lanes in the annotation lane; 0 for none. */
  readonly lanes: number;
  readonly rowHeight: number;
  readonly analogHeight: number;
  /** Mark a decoded item whose end lies past the part decoded with a question mark, beside the break
   * in its edge. */
  readonly openMark: boolean;
  /** Draw the boundaries of every note across the rows, as the inset does. */
  readonly noteRules: boolean;
  /** The size of channel names and notes, in CSS pixels. */
  readonly labelPx: number;
}

export interface Row {
  /** The channel's; an overlaid row's first trace's. */
  readonly track: Track;
  readonly top: number;
  readonly height: number;
  /** For an analog row, the values at its bottom and top, and the two values its scale labels; an
   * overlaid row's first trace's. */
  readonly range?: RowRange;
  /** An overlaid row's overlay and the traces it draws. */
  readonly overlay?: OverlayRow;
  /** The line of the view's list it is drawn in, with the line its name stands in. */
  readonly line?: ListLine;
}

/** The overlay an overlaid row draws (ANNOTATIONS.md, "Overlays"): its index in `Plot.overlays`,
 * and the traces the view shows, in the overlay's order, each with its place in the overlay's list
 * and its range. Under a shared scale every trace's range is the same. */
export interface OverlayRow {
  readonly index: number;
  readonly overlay: Overlay;
  readonly traces: readonly { readonly track: Track; readonly place: number; readonly range?: RowRange }[];
}

/** A row the layout gives a top and a height: a channel's track, or an overlay's traces. */
interface Planned {
  readonly track: Track;
  readonly overlay?: { readonly index: number; readonly traces: readonly { readonly track: Track; readonly place: number }[] };
}

export interface RowRange extends ValueRange {
  /** The labelled values, each a multiple of 10^place; null where none falls inside (`rangeMarks`). */
  readonly marks: Marks | null;
}

/** A band above the first row of a group of channels, such as one input of a merge, with its name. */
export interface Head {
  readonly group: string;
  /** The channel index of the row it heads. */
  readonly index: number;
  readonly top: number;
  readonly height: number;
}

export interface Layout {
  readonly width: number;
  readonly height: number;
  readonly plotLeft: number;
  readonly plotRight: number;
  readonly laneTop: number;
  readonly laneHeight: number;
  /** The rows drawn: the first of `of`, where they don't all fit in a canvas. */
  readonly rows: readonly Row[];
  readonly of: number;
  readonly heads: readonly Head[];
  /** A decode's tracks, one an analysis: under the rows, or where the view's list has them. */
  readonly decoded: readonly TrackRow[];
  /** Every row of the view's list from top to bottom; none where the plot isn't given one. */
  readonly lines: readonly ListLine[];
  /** The axis's band: under everything, or over it where the plot is given a list. */
  readonly axisTop: number;
  /** Where the rows begin: over it are the axis and the lane, which a view keeps in sight. */
  readonly rowsTop: number;
}

const AXIS_PX = 11;
const LANE_ROW = 18;
/** A group's head band: its name at the labels' size, with room above and below. */
const HEAD_PX = 22;
/** The selection's bar along the top of the axis band, clear of the labels below it. */
const SELECTION_BAR = 4;
const RIGHT_PAD = 10;
/** Between the last channel row and a decode's first track. */
const TRACKS_GAP = 4;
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
/** An overlaid row's key: a swatch at least this long, in CSS pixels, then the channel's name. */
export const KEY_SWATCH = 18;
/** Between a key's or a mark's swatch and its text, and between an overlaid row's key and its
 * marks, in CSS pixels. */
const KEY_GAP = 4;
const MARKS_GAP = 10;
/** What the row of a channel this version can't read says. */
export const UNAVAILABLE = "unavailable to this version";
/** A zoom step's ease, in milliseconds, in a view and an inset. */
export const EASE_MS = 150;
/** Opacity of what the reader is moving, at the place it would land. */
const MOVING_ALPHA = 0.4;
/** The height of a decoder's row, and of one whose items may overlap, which holds the words of two
 * over each other; and the most either takes of a plot's spare height. */
const DECODER_PX = 32;
const OVERLAPPING_PX = 40;
const DECODER_MOST = 56;
/** A frame at 60 Hz, in milliseconds: a view whose draws take longer can't ease a step at 60 fps. */
export const FRAME_MS = 1000 / 60;
/** How long a read may run before the element says it is still loading. */
export const STALL_MS = 5000;

/** A failed read as the reader meets it: data that did not load. The name stays, for a page to tell the cause. */
function notLoaded(e: unknown): Error {
  const out = named(e instanceof Error ? e.name : "Error", `Data did not load: ${e instanceof Error ? e.message : String(e)}`);
  out.cause = e;
  return out;
}

/** The columns a track counts `window` in across `width` CSS pixels of plot: a pixel's width
 * each, on a grid of that width from tick 0, so a pan keeps its bins. */
export function trackColumns(window: { start: number; end: number }, width: number): Columns {
  const per = (window.end - window.start) / Math.max(1, width);
  const x0 = Math.floor(window.start / per) * per;
  return { x0, per, count: Math.ceil((window.end - x0) / per) };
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

/**
 * A digital pulse measured under the pointer, drawn inside its row: a span along the pulse's level
 * between its edges, and one along the other level over its period. The trace's own edges end both.
 */
export interface PulseMark {
  readonly row: number;
  readonly level: 0 | 1;
  readonly start: number;
  readonly end: number;
  /** The edge that closes the period; null where there is none. */
  readonly next: number | null;
  /** The figures for the two spans. Each sits on its span where `markFits` says it does. */
  readonly width: string;
  readonly period: string | null;
}

/** The point an analog reading reads, marked over the trace in ink at `tick`: a dot where `lo` is
 * `hi`, else a bar from one to the other. */
export interface PointMark {
  readonly row: number;
  readonly tick: number;
  readonly lo: number;
  readonly hi: number;
  /** On an overlaid row, the trace read, by its place among the row's traces: over its range. */
  readonly trace?: number;
}

/** A point mark's dot's radius, a bar's width and its least half height. Under placement.ts's GAP,
 * which a reading keeps from the trace the mark sits on. */
const POINT = 3;

/** The closest zoom: this many CSS pixels a tick. */
const MAX_PX_PER_TICK = 40;

/** The narrowest span a reader can zoom a plot `width` CSS px wide to, in ticks: MAX_PX_PER_TICK
 * pixels a tick, and 2 ticks at least. */
export function leastSpan(width: number): number {
  return Math.max(2, width / MAX_PX_PER_TICK);
}

/** A span's figure: its box's height, and the room it keeps from the span's ends. */
const FIGURE_BOX = 16;
const FIGURE_PAD = 4;
const ARROW = 5;
/** A figure's box lets its span show faintly through. */
const FIGURE_ALPHA = 0.8;
/** Between the trace's levels, the room two figures and their spans need. */
const FIGURES_ROOM = 30;

export type Hit =
  | { readonly area: "lane"; readonly note: NoteOut | null }
  | { readonly area: "row"; readonly row: number }
  | { readonly area: "track"; readonly analysis: number; readonly box: Box | null }
  | { readonly area: "axis" }
  | { readonly area: "none" };

/** The aliases of decoded items among the annotations, by id: the anchor their lane and label sit
 * at in every state, and how they look. */
export type AliasNotes = ReadonlyMap<string, { readonly anchor: number; readonly look: "current" | "pending" | "missing" }>;

/** What a plot tells the element it draws for. */
export interface PlotHost {
  onDraw(): void;
  /** Called as a frame begins, once, when the element should lay the plot out again (`resize`):
   * the layout was held for analog rows' bases that are all in now, or rows it gave no whole range
   * have one now. Their scales' labels may widen the names column. Once a frame, so rows whose
   * bases land a few at a time aren't laid out again for each. */
  onRange(): void;
  onError(e: unknown): void;
  /** A problem `onError` reported that has gone: every track has read since. */
  onRecovered(message: string): void;
  /** Called with STALL_MS once a read has run that long, and with null once no read is running. */
  onStall(waitedMs: number | null): void;
}

/** What a plot asks of the decode whose tracks it draws. */
export interface TrackSource {
  /** Called as the view is going to `window`, `width` CSS pixels of plot counted in `columns`: the
   * tracks' answer for it is asked for. */
  need(window: { start: number; end: number }, width: number, columns: Columns, bit: number): void;
  /** Called as a frame draws with answers kept, with the window it draws: those still to keep,
   * which leaves out each whose window a newer answer's holds the window drawn in, and the paint
   * where that changes it. */
  prune(drawn: { start: number; end: number }): Partial<Decoded>;
  /** Whether the tracks have their answer for where the view is: `settled` waits for it. */
  settled(): boolean;
}

export class Plot {
  readonly canvas: HTMLCanvasElement;
  readonly #ctx: CanvasRenderingContext2D;
  readonly config: PlotConfig;
  readonly #host: PlotHost;
  #info: RecordingInfo | null = null;
  #tracks: readonly Track[] = [];
  #laidOut: readonly Track[] = [];
  /** The name a channel shows under, by its recorded name, where the page renamed it. */
  shownNames: ReadonlyMap<string, string> = new Map();
  #annotations: Resolved | null = null;
  #aliasNotes: AliasNotes = new Map();
  /** The annotation lane shows even with nothing in it, as while a page edits the annotations. */
  keepLane = false;
  /** The view's rows, in the order they stand, with the axis and the lane over them. Null draws
   * the channels, the tracks under them and the axis last, as an inset has them. */
  list: RowList | null = null;
  /** The room each row's reading takes in the names column, by the row's id (`rowId`). */
  readings: ReadonlyMap<string, number> = new Map();
  /** Said in a kept lane where no annotation falls on a shown channel, anywhere in the recording.
   * Null while the annotations are read, or where the sidecar failed and the notice speaks. */
  emptyLane: string | null = null;
  /** Whether an annotation falls on a shown channel, for these annotations and these channels. */
  #onShown: { annotations: Resolved | null; channels: string; on: boolean } | null = null;
  /** CSS pixels kept at the names column's left for the view's move grips, while it shapes. */
  grip = 0;
  /** Rows' kept spans, by channel index, in the plot's ticks: the trace outside one fades, as the
   * part a trim leaves out. */
  readonly kept = new Map<number, { readonly from: number; readonly to: number }>();
  /** Each channel's group, by channel index: a row whose group differs from the row above's gets a
   * head band with the group's name. Empty: no heads. */
  groups: ReadonlyMap<number, string> = new Map();
  #palette: Palette | null = null;
  #layout: Layout | null = null;
  #view = { start: 0, end: 1 };
  /** A zoom step under way: the window drawn goes from `from` to `to` over `ms` from `t0`. */
  #ease: { from: { start: number; end: number }; to: { start: number; end: number }; t0: number; ms: number } | null = null;
  /** How long the last three draws took, in milliseconds, the last first. */
  #drawn = [0, 0, 0];
  cursors: { readonly a: number | null; readonly b: number | null } = { a: null, b: null };
  /** The view stands flags of its own over the axis, so the cursors' rules start at its top, and only
   * a picture has flags drawn. */
  flagsOver = false;
  selection: { readonly start: number; readonly end: number } | null = null;
  hoverRow: number | null = null;
  /** A row tall enough for the reading inside it, which the pointer doesn't wash. */
  tallRow: number | null = null;
  hoverNote: string | null = null;
  pulseMark: PulseMark | null = null;
  #pointMarks: readonly PointMark[] = [];
  /** The point marks, elements beside the canvas, so a pointer's move redraws nothing: one a mark,
   * and one kept hidden where there is none. */
  #pointEls: HTMLElement[] = [];
  /** What the decode draws. */
  decoded: Decoded = NOTHING_DECODED;
  /** The list's rows' ids in the order the last layout gave them. */
  #sequence: readonly string[] = [];
  /** Each of the list's rows' top as the last frame drew it, by its id. */
  #lineDrawn = new Map<string, number>();
  /** Rows sliding to the places a new order gave them: since when, and how far each was from its
   * place as it began, by id. */
  #slide: { readonly t0: number; readonly from: ReadonlyMap<string, number> } | null = null;
  /** Set once, by what decodes for the plot. */
  trackSource: TrackSource | null = null;
  /** A decode is binding: the layout holds, as for an analog row's base, so the first frame has
   * every track's rows. */
  decodeHeld = false;
  /** The item selected, outlined. */
  selectedItem: Picked | null = null;
  /** The boxes the tracks drew last. */
  #boxes: Box[] = [];
  /** Row heights the reader set, by channel index; the others take the config's. */
  readonly heights = new Map<number, number>();
  /** Overlaid rows' heights the reader set, by the overlay's index: whichever of its channels a
   * view shows, the row keeps it. */
  readonly overlayHeights = new Map<number, number>();
  /** Value ranges the reader set for analog rows, by channel index; the others show the whole. An
   * overlaid row's traces each have theirs, the same under a shared scale. */
  readonly ranges = new Map<number, ValueRange>();
  /** The overlays the sidecar declares, their channels by index: those with two or more channels
   * the plot shows and can read draw in one row (`rows`, overlay.ts). */
  overlays: readonly Overlay[] = [];
  /** The values each analog row drew last, by channel index. */
  readonly #shown = new Map<number, ValueRange>();
  /** The annotation the element is about, drawn emphasised. */
  focus: string | null = null;
  /** When set, the lane draws only these annotations. */
  laneFilter: ReadonlySet<string> | null = null;
  /** Traces and notes are drawn only left of this x (CSS px); null draws everything. */
  reveal: number | null = null;
  #notes: readonly NoteOut[] = [];
  /** Whether the layout gives some analog row no range. */
  #rangeless = false;
  /** Whether the layout was made while an analog row's base was out: the canvas keeps its size
   * and what it shows, and nothing is drawn, until the bases are in and a frame lays the plot out
   * again (`onRange`). So no frame shows a names column that then widens. */
  #held = false;
  /** Whether a frame's `onRange` is running: the layout it makes is drawn by that frame. */
  #inFrame = false;
  /** The failed reads reported, until every track reads again. */
  #notLoaded = new Set<string>();
  #stallTimer: ReturnType<typeof setTimeout> | undefined;
  #stalled = false;
  #frame = 0;
  #dpr = 1;
  #settledWaiters: (() => void)[] = [];
  /** Text widths by font, then by text. A new palette, which a face or a web font arriving brings,
   * empties it. */
  readonly #measured = new Map<string, Map<string, number>>();

  constructor(canvas: HTMLCanvasElement, config: PlotConfig, host: PlotHost) {
    this.canvas = canvas;
    this.#ctx = canvas.getContext("2d")!;
    this.config = config;
    this.#host = host;
  }

  get info(): RecordingInfo | null {
    return this.#info;
  }

  get tracks(): readonly Track[] {
    return this.#tracks;
  }

  /** The tracks of the rows laid out: all of them, but where the rows don't all fit in a canvas.
   * The rest read nothing. */
  get drawn(): readonly Track[] {
    return this.#laidOut;
  }

  /** What the last `resize` laid out; null before one, and from a new recording until the next. */
  get layout(): Layout | null {
    return this.#layout;
  }

  /** The lane's notes as the last frame drew them. */
  get notes(): readonly NoteOut[] {
    return this.#notes;
  }

  setRecording(source: Source, info: RecordingInfo, channels: readonly number[]): void {
    this.#info = info;
    // The rows this replaces may still be reading. What they find, or fail to, is not about these.
    const tracks: Track[] = channels.map(
      (i) =>
        new Track(
          source,
          i,
          info.channels[i],
          () => {
            if (this.tracks !== tracks) return;
            this.#recovered();
            this.invalidate();
          },
          (e) => {
            if (this.tracks !== tracks) return;
            this.#watchStall();
            const error = notLoaded(e);
            this.#notLoaded.add(error.message);
            this.#host.onError(error);
            // A failed base is in, for a held layout.
            this.invalidate();
          },
        ),
    );
    this.#tracks = tracks;
    this.#laidOut = tracks;
    this.#layout = null;
    // Too few to be left out: they begin before there is a width to lay them out at.
    if (tracks.length * (this.config.analogHeight + HEAD_PX) <= LONGEST_SIDE / 2) for (const t of tracks) t.begin();
  }

  /** Has the tracks of `rows` begin to read, and those no longer among them let go. */
  #draws(rows: readonly Row[], all: boolean): void {
    const drawn = all ? this.#tracks : rows.flatMap((r) => r.overlay?.traces.map((t) => t.track) ?? [r.track]);
    for (const t of drawn) t.begin();
    if (drawn !== this.#laidOut) {
      const still = new Set(drawn);
      for (const t of this.#laidOut) if (!still.has(t)) t.rest();
    }
    this.#laidOut = drawn;
  }

  /** Whether every analog row's base is in: landed, null or failed. */
  #based(): boolean {
    return this.drawn.every((t) => t.channel.kind !== "analog" || t.baseSettled);
  }

  /** Whether the layout can be drawn: every analog row's base is in, and no decode is binding. */
  #ready(): boolean {
    return this.#based() && !this.decodeHeld;
  }

  /** Whether the layout waits for a frame to size the canvas and draw it. */
  get held(): boolean {
    return this.#held;
  }

  /** Once no track's last read failed, the failures reported are over. */
  #recovered(): void {
    if (this.#notLoaded.size === 0 || this.tracks.some((t) => t.failed)) return;
    for (const message of this.#notLoaded) this.#host.onRecovered(message);
    this.#notLoaded.clear();
  }

  // Layout -------------------------------------------------------------------------------------

  #font(px: number, weight = 400, family = this.palette?.fontText ?? "sans-serif"): string {
    return `${weight} ${px}px ${family}`;
  }

  get palette(): Palette | null {
    return this.#palette;
  }

  set palette(p: Palette | null) {
    this.#palette = p;
    this.#measured.clear();
  }

  #measuredIn(font: string): Map<string, number> {
    let widths = this.#measured.get(font);
    if (!widths) this.#measured.set(font, (widths = new Map()));
    return widths;
  }

  /** The least width, CSS px, a sequence's cell in a bits row takes for its value to show: the
   * wider of "0" and "1" by the ink they leave in the figures font the row draws them in, not by
   * their advance, and 1 px. */
  bitPx(): number {
    const font = this.#font(this.config.labelPx - 1, 400, this.palette?.fontFigures);
    const widths = this.#measuredIn(font);
    let w = widths.get(BIT);
    if (w === undefined) {
      this.#ctx.font = font;
      const ink = (d: string) => {
        const m = this.#ctx.measureText(d);
        return m.actualBoundingBoxLeft + m.actualBoundingBoxRight;
      };
      w = Math.max(ink("0"), ink("1")) + 1;
      widths.set(BIT, w);
    }
    return w;
  }

  measure(text: string, font: string): number {
    const widths = this.#measuredIn(font);
    let w = widths.get(text);
    if (w === undefined) {
      // Eliding probes many prefixes of each label: bounded, so a long session does not grow it.
      if (widths.size > 8192) widths.clear();
      this.#ctx.font = font;
      w = this.#ctx.measureText(text).width;
      widths.set(text, w);
    }
    return w;
  }

  get annotations(): Resolved | null {
    return this.#annotations;
  }

  /** Draws `annotations`, with the `aliases` among them, from the next frame on, which it doesn't
   * ask for. */
  annotate(annotations: Resolved, aliases: AliasNotes = new Map()): void {
    this.#annotations = annotations;
    this.#aliasNotes = aliases;
  }

  /** Annotations the lane draws. */
  laneNotes(): Annotation[] {
    const r = this.annotations;
    if (!r) return [];
    return laneAnnotations(r, new Set(this.tracks.map((t) => t.channel.name)), this.laneFilter);
  }

  /** The lane's notes as it lays them out: each annotation's text (`noteText`), an alias of a
   * decoded item at its anchor. */
  noteIns(lane: readonly Annotation[]): NoteIn[] {
    return lane.map((a) => ({ id: a.id, start: a.start, end: a.end, label: noteText(a) || null, at: this.#aliasNotes.get(a.id)?.anchor }));
  }

  /** What the lane says for itself: `emptyLane` where no annotation, drawn in the lane or painting
   * a row, falls on a shown channel; else nothing. */
  laneSays(): string | null {
    const say = this.emptyLane;
    const l = this.layout;
    if (say === null || !l || l.laneHeight === 0) return null;
    // Asked at every draw; the list is walked again only for other annotations or other channels.
    const names = this.tracks.map((t) => t.channel.name);
    const key = names.join("\n");
    let m = this.#onShown;
    if (!m || m.annotations !== this.annotations || m.channels !== key) {
      const shown = new Set(names);
      const on = (this.annotations?.byTime ?? []).some((a) => a.channels === null || a.channels.some((c) => shown.has(c)));
      m = this.#onShown = { annotations: this.annotations, channels: key, on };
    }
    return m.on ? null : say;
  }

  /** Analog row `t`'s whole range: its channel's least and greatest values (`Track.wholeRange`), out
   * to round steps. Null until the row's base lands. */
  wholeRange(t: Track): { lo: number; hi: number; place: number } | null {
    const r = t.wholeRange();
    if (!r || t.channel.kind !== "analog") return null;
    return rounded(r, t.channel.resolution);
  }

  #rowRange(t: Track): RowRange | undefined {
    const c = t.channel;
    if (c.kind !== "analog") return undefined;
    const set = this.ranges.get(t.index);
    if (set) return { lo: set.lo, hi: set.hi, marks: rangeMarks(set, c.resolution) };
    const whole = this.wholeRange(t);
    if (!whole) return undefined;
    return { lo: whole.lo, hi: whole.hi, marks: { top: whole.hi, bottom: whole.lo, place: whole.place } };
  }

  /** Each trace's range in overlaid row `o`. Under a shared scale every trace takes one range: the
   * one the reader set, else the whole over all the traces' values, out to round steps by the
   * finest resolution among them. Each its own takes its own, as a channel's row does, but its
   * marks are the values at its range's top and bottom, which its labels stack beside: its labels
   * can't sit at their values, as the traces' differ. */
  #overlayRanges(o: NonNullable<Planned["overlay"]>, shared: boolean): (RowRange | undefined)[] {
    const traces = o.traces.map((t) => t.track);
    if (shared) {
      const set = this.ranges.get(traces[0].index);
      if (set) return traces.map(() => ({ lo: set.lo, hi: set.hi, marks: rangeMarks(set, overlayResolutions("shared", this.#resolutions(traces))[0] ?? null) }));
      const whole = this.#sharedWhole(traces);
      return traces.map(() => (whole ? { lo: whole.lo, hi: whole.hi, marks: { top: whole.hi, bottom: whole.lo, place: whole.place } } : undefined));
    }
    return traces.map((t) => {
      const r = this.#rowRange(t);
      if (!r) return undefined;
      // Unzoomed, its edges are its whole's round steps; zoomed, a place finer than its marks',
      // never finer than its channel's digits.
      const c = t.channel;
      const place = this.ranges.has(t.index) ? edgePlace(r, c.kind === "analog" ? c.resolution : null) : r.marks?.place;
      return { lo: r.lo, hi: r.hi, marks: place === null || place === undefined ? null : { top: r.hi, bottom: r.lo, place } };
    });
  }

  /** A shared scale's whole range over `traces`: their least and greatest values, out to round
   * steps by the finest resolution among them, as `wholeRange` gives a channel's. */
  #sharedWhole(traces: readonly Track[]): { lo: number; hi: number; place: number } | null {
    const raws = traces.map((t) => (t.channel.kind === "analog" ? t.wholeRange() : null));
    return overlayWholes("shared", raws, this.#resolutions(traces))[0] ?? null;
  }

  /** Each of `traces`' channel's resolution; null where it has none. */
  #resolutions(traces: readonly Track[]): (number | null)[] {
    return traces.map((t) => (t.channel.kind === "analog" && t.channel.resolution ? t.channel.resolution : null));
  }

  /**
   * Analog row `row`'s traces as its scale moves them: each one's channel, the range it shows and
   * its limits. A channel's row has one. An overlaid row has a trace for each channel it shows:
   * under a shared scale every one has the row's range and the same limits (overlay.ts `limits`,
   * over the row's whole range); each its own, its own. Null before the row has its ranges.
   */
  rowTraces(row: number): { readonly index: number; readonly range: ValueRange; readonly limits: ScaleLimits }[] | null {
    const r = this.layout?.rows[row];
    if (!r) return null;
    const o = r.overlay;
    if (!o) {
      const c = r.track.channel;
      const whole = this.wholeRange(r.track);
      return r.range && whole && c.kind === "analog" ? [{ index: r.track.index, range: r.range, limits: scaleLimits(whole, c.resolution) }] : null;
    }
    const tracks = o.traces.map((t) => t.track);
    const resolutions = tracks.map((t) => (t.channel.kind === "analog" ? t.channel.resolution : null));
    const shared = o.overlay.scale === "shared";
    const whole = shared ? this.#sharedWhole(tracks) : null;
    const wholes = shared ? tracks.map(() => whole) : tracks.map((t) => this.wholeRange(t));
    const limits = overlayLimits(shared ? "shared" : "own", wholes, resolutions);
    const out = o.traces.map((t, k) => (t.range && limits[k] ? { index: t.track.index, range: { lo: t.range.lo, hi: t.range.hi }, limits: limits[k]! } : null));
    return out.every((t) => t !== null) ? out : null;
  }

  /**
   * Sets analog row `row`'s traces' ranges, `ranges` in `rowTraces`'s order, each within its
   * limits; null shows each its whole range. Under a shared scale the first range is the row's:
   * every channel of the overlay takes it, shown or not, so another subset of its channels keeps
   * it. The caller lays the plot out again.
   */
  setRowRanges(row: number, ranges: readonly ValueRange[] | null): void {
    const traces = this.rowTraces(row);
    const o = this.layout?.rows[row]?.overlay;
    if (!traces) return;
    if (o?.overlay.scale === "shared") {
      const to = ranges && clampRange(ranges[0], traces[0].limits);
      for (const t of o.overlay.traces) {
        if (to) this.ranges.set(t.channel, to);
        else this.ranges.delete(t.channel);
      }
      return;
    }
    traces.forEach((t, k) => {
      if (ranges) this.ranges.set(t.index, clampRange(ranges[k], t.limits));
      else this.ranges.delete(t.index);
    });
  }

  /**
   * The ranges that fit what analog row `row`'s traces drew last, in `rowTraces`'s order: each
   * channel's least to greatest value within its limits; under a shared scale, every trace's over
   * all of them. A trace that drew nothing keeps its range. Null before the row has its ranges.
   */
  fitRanges(row: number): ValueRange[] | null {
    const traces = this.rowTraces(row);
    if (!traces) return null;
    const shown = traces.map((t) => this.shownRange(t.index));
    if (this.layout!.rows[row].overlay?.overlay.scale === "shared") {
      const all = overlayRanges("shared", shown)[0];
      const to = all && fitRange(all.lo, all.hi, traces[0].limits);
      return traces.map((t) => to ?? t.range);
    }
    return traces.map((t, k) => (shown[k] && fitRange(shown[k]!.lo, shown[k]!.hi, t.limits)) || t.range);
  }

  /** Row `row`'s least height, where it has one beyond its kind's: an overlaid row's, which its
   * names column needs. */
  rowLeast(row: number): number | null {
    const o = this.layout?.rows[row]?.overlay;
    return o ? this.#overlayLeast(o, o.overlay.scale === "shared") : null;
  }

  /** The least and greatest values row `index`'s channel drew last, or null if it drew none. */
  shownRange(index: number): ValueRange | null {
    return this.#shown.get(index) ?? null;
  }

  /** Where value `v` sits in row `r`, in CSS pixels: its range spans the row less 6 px each end. On
   * an overlaid row, over trace `trace`'s range, by its place among the row's traces. */
  valueY(r: Row, v: number, trace?: number): number {
    const range = trace === undefined ? r.range! : r.overlay!.traces[trace].range!;
    const top = r.top + 6;
    const bottom = r.top + r.height - 6;
    return bottom - ((v - range.lo) / (range.hi - range.lo)) * (bottom - top);
  }

  /** The value at `y` in row `r`, the inverse of valueY. */
  valueAt(r: Row, y: number, trace?: number): number {
    const range = trace === undefined ? r.range! : r.overlay!.traces[trace].range!;
    const top = r.top + 6;
    const bottom = r.top + r.height - 6;
    return range.lo + ((bottom - y) / (bottom - top)) * (range.hi - range.lo);
  }

  defaultHeight(t: Track): number {
    return t.channel.kind === "analog" ? this.config.analogHeight : this.config.rowHeight;
  }

  /** The track row `row` reads: its channel's, an overlaid row's first trace's. */
  trackOf(row: number): Track | undefined {
    return this.layout?.rows[row]?.track;
  }

  /** How trace `place` of overlay `o` draws: its colour and its dash, in line widths, null for a
   * solid line (`traceColour`, `traceDash`). */
  traceLook(o: Overlay, place: number): { colour: string; dash: readonly number[] | null } {
    const p = this.palette;
    const t = o.traces[place];
    return {
      colour: p ? traceColour(p, t.series ? p.seriesColour(t.series) : null, t.colour, place) : "",
      dash: traceDash(t.dash, place, (name) => p?.dashToken(name) ?? null),
    };
  }

  /** The name row `r` shows under: its channel's, or its overlay's label. */
  rowName(r: Row): string {
    return r.overlay ? this.#overlayLabel(r.overlay) : this.shownName(r.track.channel);
  }

  /** An overlaid row's label: its own, else its shown traces' channel names joined by " / ". */
  #overlayLabel(o: OverlayRow | NonNullable<Planned["overlay"]>): string {
    const own = this.overlays[o.index].label;
    return own ?? o.traces.map((t) => this.shownName(t.track.channel)).join(" / ");
  }

  /** The width an overlaid row's names column takes: its label and key at the left, and its marks
   * at the right, apart, so neither runs over the other. Each own scale's mark has its trace's
   * swatch before it. */
  #overlayGutter(o: NonNullable<Planned["overlay"]>, markLabels: (t: Track) => string[]): number {
    const nameFont = this.#font(this.config.labelPx, 500);
    const keyFont = this.#font(this.config.labelPx);
    const axisFont = this.#font(AXIS_PX);
    const overlay = this.overlays[o.index];
    const swatch = (place: number) => swatchLength(this.traceLook(overlay, place).dash, this.palette?.lineWeight ?? 1.5, KEY_SWATCH);
    let left = this.measure(this.#overlayLabel(o), nameFont);
    for (const t of o.traces) left = Math.max(left, swatch(t.place) + KEY_GAP + this.measure(this.shownName(t.track.channel), keyFont));
    let right = 0;
    o.traces.forEach((t, k) => {
      if (overlay.scale === "shared" && k > 0) return;
      const widest = Math.max(0, ...markLabels(t.track).map((label) => this.measure(label, axisFont)));
      right = Math.max(right, widest + (overlay.scale === "shared" ? 0 : swatch(t.place) + KEY_GAP));
    });
    return left + MARKS_GAP + right;
  }

  /** The rows the plot lays out, in its tracks' order: each track's own, but for the overlays'
   * (`rows`, overlay.ts). A channel this version can't read keeps a row of its own. */
  #planned(): Planned[] {
    const byIndex = new Map(this.tracks.map((t) => [t.index, t]));
    const unavailable = this.tracks.filter((t) => t.channel.kind === "unavailable").map((t) => t.index);
    const channels = this.overlays.map((o) => o.traces.map((t) => t.channel));
    return overlayRows([...byIndex.keys()], channels, unavailable).map((r): Planned => {
      if ("channel" in r) return { track: byIndex.get(r.channel)! };
      const traces = r.traces.map((place) => ({ track: byIndex.get(channels[r.overlay][place])!, place }));
      return { track: traces[0].track, overlay: { index: r.overlay, traces } };
    });
  }

  /** An overlaid row's least height, so its names column's lines don't meet: the label and the key,
   * a line a trace, and its marks, a line each under a shared scale, two a trace under each its own,
   * stacked at its top and bottom. */
  #overlayLeast(o: { readonly traces: readonly unknown[] }, shared: boolean): number {
    const n = o.traces.length;
    const key = (n + 1) * (this.config.labelPx + 3);
    const marks = (shared ? 2 : 2 * n) * (AXIS_PX + 2);
    return Math.ceil(Math.max(key, marks) + 12);
  }

  /** The height the reader set for a row, if they did. */
  #own(plan: Planned): number | undefined {
    return plan.overlay ? this.overlayHeights.get(plan.overlay.index) : this.heights.get(plan.track.index);
  }

  #height(plan: Planned): number {
    const own = this.#own(plan);
    if (!plan.overlay) return own ?? this.defaultHeight(plan.track);
    const shared = this.overlays[plan.overlay.index].scale === "shared";
    return Math.max(own ?? this.config.analogHeight, this.#overlayLeast(plan.overlay, shared));
  }

  /** Whether the row at position `i` of `plans` starts a group, and so has a head band above it. */
  #headed(plans: readonly Planned[], i: number): boolean {
    const g = this.groups.get(plans[i].track.index);
    return g !== undefined && (i === 0 || this.groups.get(plans[i - 1].track.index) !== g);
  }

  /** The space above the row at position `i`: a head band, or an analog row's room for its top label. */
  #above(plans: readonly Planned[], i: number): number {
    if (this.#headed(plans, i)) return HEAD_PX;
    return i > 0 && plans[i].track.channel.kind === "analog" ? 8 : 0;
  }

  #laneHeight(): number {
    return this.config.lanes > 0 && (this.keepLane || this.laneNotes().length > 0) ? this.config.lanes * LANE_ROW + 4 : 0;
  }

  /** The lane, the rows at their own heights and the axis: what the plot stacks, with no height given. */
  #stack(plans: readonly Planned[]): { laneHeight: number; top: number; natural: number[]; fixed: number } {
    const laneHeight = this.#laneHeight();
    const top = 2 + laneHeight + (laneHeight > 0 ? 2 : 4);
    const natural = plans.map((p) => this.#height(p));
    const gaps = plans.reduce((sum, _, i) => sum + this.#above(plans, i), 0);
    const fixed = top + gaps + natural.reduce((a, b) => a + b, 0) + this.#tracksHeight() + (this.config.axis ? AXIS_HEIGHT + 2 : 4);
    return { laneHeight, top, natural, fixed };
  }

  /** The height a decode's tracks take under the rows, with the gap above them. */
  #tracksHeight(): number {
    if (this.decoded.specs.length === 0) return 0;
    return TRACKS_GAP + this.decoded.specs.reduce((sum, t) => sum + trackHeight(t), 0);
  }

  /** The first of `plans` that fit in the tallest canvas, one at least. A decode's tracks and the
   * axis keep their room under them. */
  #fitting(plans: readonly Planned[], tallest: number): readonly Planned[] {
    let { natural, fixed } = this.#stack(plans);
    let n = plans.length;
    while (n > 1 && fixed > tallest) fixed -= natural[--n] + this.#above(plans, n);
    return n < plans.length ? plans.slice(0, n) : plans;
  }

  /** Lays the plot out at `width` CSS pixels; `height` above the natural one goes to the rows. Where
   * the rows take more than a canvas holds, it lays out the first that fit. */
  resize(width: number, height: number | null): Layout {
    return this.#laid(this.list ? this.#listed(this.list, width, height) : this.#stacked(width, height));
  }

  /** The view's list laid out: the axis and the lane, then its rows, each a trace or a row of a
   * track with its name beside it, or over it. */
  #listed(list: RowList, width: number, height: number | null): Layout {
    const plans = new Map(this.#planned().map((p) => [p.track.index, p]));
    const tallest = tallestCanvas(width);
    const laneTop = this.config.axis ? AXIS_HEIGHT : 0;
    const laneHeight = this.#laneHeight();
    const rowsTop = laneTop + laneHeight + 2;
    const overlapping = new Set(list.rows.flatMap(({ row, place }) => (row.kind === "decoder" && place!.lanes > 1 ? [row.analysis] : [])));
    const sized = (row: ListLine["row"]): Sized => {
      if (row.kind === "decoder") return { height: overlapping.has(row.analysis) ? OVERLAPPING_PX : DECODER_PX, most: DECODER_MOST };
      const plan = "channel" in row ? plans.get(row.channel) : undefined;
      if (!plan) return { height: LANE_PX, most: 0 };
      // One the reader set stays as it is.
      return { height: this.#height(plan), most: this.#own(plan) === undefined ? GROWS_TO[plan.track.channel.kind] : 0 };
    };
    // The layout ends a pixel under its last row.
    const room = height === null ? null : Math.min(height, tallest) - rowsTop - 1;
    const lines = placed(list, rowsTop, room, tallest, sized, (of) => (list.heads.has(of) ? HEAD_PX : 0));
    const heads = lines.flatMap((line, i): Head[] => {
      const head = lines[i - 1]?.of === line.of ? undefined : list.heads.get(line.of);
      return head ? [{ ...head, top: line.top - HEAD_PX, height: HEAD_PX }] : [];
    });
    const rows = lines.flatMap((line) => {
      const plan = "channel" in line.row ? plans.get(line.row.channel) : undefined;
      return plan ? [{ ...this.#rowOf(plan, line.top + list.band, line.height - list.band), line }] : [];
    });
    const tracks = new Map<number, TrackPlace[]>();
    for (const { row, place, top, height } of lines) {
      if (!place || !("analysis" in row)) continue;
      const places = tracks.get(row.analysis) ?? [];
      tracks.set(row.analysis, [...places, { ...place, top: top + list.band, height: height - list.band }]);
    }
    const last = lines[lines.length - 1];
    this.#slides(lines);
    return {
      width,
      height: Math.ceil(last ? last.top + last.height : rowsTop) + 1,
      plotLeft: Math.min(list.column, width - RIGHT_PAD - 1),
      plotRight: width - RIGHT_PAD,
      laneTop,
      laneHeight,
      rows,
      of: rows.length + list.rows.length - lines.length,
      heads,
      decoded: Array.from(tracks, ([analysis, places]) => ({ analysis, spec: this.decoded.specs[analysis], places, listed: true })),
      lines,
      axisTop: 0,
      rowsTop,
    };
  }

  /** `plan`'s row at `top`, with its traces' ranges. */
  #rowOf({ track, overlay }: Planned, top: number, height: number): Row {
    if (!overlay) {
      const range = this.#rowRange(track);
      return { track, top, height, ...(range && { range }) };
    }
    const own = this.overlays[overlay.index];
    const ranges = this.#overlayRanges(overlay, own.scale === "shared");
    const traces = overlay.traces.map((t, k) => ({ ...t, ...(ranges[k] && { range: ranges[k] }) }));
    return { track, top, height, ...(ranges[0] && { range: ranges[0] }), overlay: { index: overlay.index, overlay: own, traces } };
  }

  /** The channels' rows, a decode's tracks under them and the axis last. */
  #stacked(width: number, height: number | null): Layout {
    const font = this.#font(this.config.labelPx, 500);
    const axisFont = this.#font(AXIS_PX);
    let gutter = 0;
    const planned = this.#planned();
    const tallest = tallestCanvas(width);
    const plans = this.#fitting(planned, tallest);
    /** The labels an analog trace's marks take room for in the names column: the widest its unit
     * can take, whatever its range, so a zoom or a move of its scale leaves the plot where it is,
     * as egui's graph keeps it. */
    const markLabels = (t: Track): string[] => (t.channel.kind === "analog" ? [widestMark(t.channel.unit)] : []);
    plans.forEach((plan) => {
      if (plan.overlay) {
        gutter = Math.max(gutter, this.#overlayGutter(plan.overlay, markLabels));
        return;
      }
      const t = plan.track;
      gutter = Math.max(gutter, this.measure(this.shownName(t.channel), font));
      for (const label of markLabels(t)) gutter = Math.max(gutter, this.measure(label, axisFont));
    });
    for (const t of this.decoded.specs) gutter = Math.max(gutter, trackGutter(t, (text) => this.measure(text, font)));
    const plotLeft = Math.ceil(Math.min(Math.max(gutter + 14, 40), Math.max(40, width * 0.3))) + this.grip;
    const laneTop = 2;
    const { laneHeight, top: rowsTop, natural, fixed } = this.#stack(plans);
    let top = rowsTop;
    const extra = height !== null ? Math.max(0, Math.min(height, tallest) - fixed) : 0;
    // One the reader set stays as it is.
    const most = plans.map((p) => (this.#own(p) === undefined ? GROWS_TO[p.track.channel.kind] : 0));
    const heights = grown(natural, most, extra);
    const heads: Head[] = [];
    const rows: Row[] = plans.map((plan, i) => {
      // An analog row's scale labels sit at its top and bottom edges; keep them off the row above.
      // A head band does that too.
      const above = this.#above(plans, i);
      const { index } = plan.track;
      if (this.#headed(plans, i)) heads.push({ group: this.groups.get(index)!, index, top, height: above });
      const row = this.#rowOf(plan, top + above, heights[i]);
      top += above + heights[i];
      return row;
    });
    if (this.decoded.specs.length > 0) top += TRACKS_GAP;
    const order = this.decoded.order ?? this.decoded.specs.map((_, k) => k);
    const decoded = order.flatMap((analysis): TrackRow[] => {
      const spec = this.decoded.specs[analysis];
      if (!spec) return [];
      const places = stacked(spec, top);
      top += trackHeight(spec);
      return [{ analysis, spec, places, listed: false }];
    });
    const axisTop = top + 2;
    return {
      width,
      height: Math.ceil(this.config.axis ? axisTop + AXIS_HEIGHT : top + 4),
      plotLeft,
      plotRight: Math.max(plotLeft + 1, width - RIGHT_PAD),
      laneTop,
      laneHeight,
      rows,
      of: planned.length,
      heads,
      decoded,
      lines: [],
      axisTop,
      rowsTop,
    };
  }

  /** Takes `layout`, sizing the canvas to it, or holding it until it can be drawn. */
  #laid(layout: Layout): Layout {
    const { width, rows } = layout;
    this.#layout = layout;
    this.#draws(rows, rows.length === layout.of && this.list === null);
    this.#rangeless = rows.some((r) => r.track.channel.kind === "analog" && !r.range);
    // A layout made outside a frame, as an annotation file landing makes, holds on: the frame
    // sizes the canvas and draws it, once, rather than a task before it.
    this.#held = !this.#ready() || (this.#held && !this.#inFrame);
    this.#dpr = canvasRatio(width, this.#layout.height);
    if (this.#held) {
      this.invalidate();
      return this.#layout;
    }
    // Setting a canvas's size clears it, even to the size it has, and the page can paint before the
    // next frame draws: a row dragged taller would flash blank. So keep a bitmap that still fits,
    // and draw a new one at once.
    const w = Math.round(width * this.#dpr);
    const h = Math.round(this.#layout.height * this.#dpr);
    this.canvas.style.width = `${width}px`;
    this.canvas.style.height = `${this.#layout.height}px`;
    if (w !== this.canvas.width || h !== this.canvas.height) {
      this.canvas.width = w;
      this.canvas.height = h;
      if (!this.#inFrame) this.drawNow();
    }
    this.invalidate();
    return this.#layout;
  }

  // Coordinates --------------------------------------------------------------------------------

  /** The narrowest span a reader can zoom to, in ticks (`leastSpan`). */
  get minSpan(): number {
    const l = this.layout;
    return l ? leastSpan(l.plotRight - l.plotLeft) : 2;
  }

  /** Ticks a CSS pixel in the plot. */
  get perPx(): number {
    const l = this.layout;
    return l ? (this.view.end - this.view.start) / (l.plotRight - l.plotLeft) : 1;
  }

  xAt(tick: number): number {
    const l = this.layout!;
    return l.plotLeft + (tick - this.view.start) / this.perPx;
  }

  tickAt(x: number): number {
    const l = this.layout!;
    return this.view.start + (x - l.plotLeft) * this.perPx;
  }

  /** The box the tracks drew last for `item`, where they drew one. */
  boxOf(item: Picked): Box | null {
    return this.#boxes.find((b) => b.analysis === item.analysis && sameKey(b.key, item.key)) ?? null;
  }

  hit(x: number, y: number): Hit {
    const l = this.layout;
    if (!l) return { area: "none" };
    if (l.laneHeight > 0 && y >= l.laneTop && y < l.laneTop + l.laneHeight) {
      const lane = Math.floor((y - l.laneTop - 2) / LANE_ROW);
      const note = this.notes.find((n) => n.lane === lane && x >= n.left - 3 && x <= n.right + 3) ?? null;
      return { area: "lane", note };
    }
    if (this.config.axis && y >= l.axisTop - 2 && y < l.axisTop + AXIS_HEIGHT) return { area: "axis" };
    const within = (r: { readonly top: number; readonly height: number }) => y >= r.top && y < r.top + r.height;
    const row = l.rows.findIndex((r) => within(r.line ?? r));
    if (row >= 0) return { area: "row", row };
    const line = l.lines.find(within);
    const analysis = line ? ("analysis" in line.row ? line.row.analysis : undefined) : l.decoded.find((r) => r.places.some(within))?.analysis;
    if (analysis !== undefined) return { area: "track", analysis, box: x >= l.plotLeft && x <= l.plotRight ? boxAt(this.#boxes, x, y) : null };
    return { area: "none" };
  }

  /** The highest box the tracks drew last over tick `t`: the item a key reaches there. */
  boxOver(t: number): Box | null {
    let best: Box | null = null;
    for (const b of this.#boxes) if (b.start <= t && t < b.end && (best === null || b.y0 < best.y0)) best = b;
    return best;
  }

  /** The window drawn. Setting it draws there at once, and ends an ease. */
  get view(): { start: number; end: number } {
    return this.#view;
  }

  set view(v: { start: number; end: number }) {
    this.#view = v;
    this.#ease = null;
  }

  /** Where the view is going: an ease's end, or the window drawn. The rows read for it. */
  get target(): { start: number; end: number } {
    return this.#ease?.to ?? this.#view;
  }

  /** Whether the window drawn is easing to the target. */
  get easing(): boolean {
    return this.#ease !== null;
  }

  /** Whether the last three draws each took longer than a frame: one or two may be the machine's
   * hiccup, or a page's first draws running cold, not the view's cost. */
  get slow(): boolean {
    return Math.min(...this.#drawn) > FRAME_MS;
  }

  /** Eases the window drawn from where it is to `to` over `ms`, quick at first, frame by frame. */
  easeTo(to: { start: number; end: number }, ms: number): void {
    this.#ease = { from: { ...this.#view }, to, t0: performance.now(), ms };
    this.invalidate();
  }

  /** The window drawn now: the ease's, or the window drawn where none is under way. An ease that
   * has run its time ends, and so does one while the draws are `slow`, at its first frame if they
   * were slow before it; one under way asks for the next frame. */
  #eased(): void {
    const e = this.#ease;
    if (!e) return;
    const k = Math.min(1, (performance.now() - e.t0) / e.ms);
    if (k >= 1 || this.slow) {
      this.#view = e.to;
      this.#ease = null;
      return;
    }
    const f = 1 - (1 - k) ** 3;
    this.#view = { start: e.from.start + (e.to.start - e.from.start) * f, end: e.from.end + (e.to.end - e.from.end) * f };
    this.invalidate();
  }

  /** Where a layout puts rows both it and the last one have in another order, each slides from
   * where the last frame drew it to its place over EASE_MS, so the reader sees where each went. */
  #slides(lines: readonly ListLine[]): void {
    const ids = lines.map((l) => l.id);
    const [was, now] = [this.#sequence.filter((id) => ids.includes(id)), ids.filter((id) => this.#sequence.includes(id))];
    this.#sequence = ids;
    if (was.join() === now.join()) return;
    const from = new Map<string, number>();
    for (const { id, top } of lines) {
      const drawn = this.#lineDrawn.get(id);
      if (drawn !== undefined && drawn !== top) from.set(id, drawn - top);
    }
    this.#slide = from.size > 0 ? { t0: performance.now(), from } : null;
  }

  /** The width row `r`'s scale labels can take, whatever range they give. */
  scaleWidth(r: Row): number {
    const traces = r.overlay?.traces ?? [{ track: r.track, place: null }];
    const analog = traces.flatMap(({ track: { channel }, place }) => (channel.kind === "analog" ? [{ unit: channel.unit, place }] : []));
    const labels = Math.max(0, ...analog.map(({ unit }) => this.measure(widestMark(unit), this.#font(AXIS_PX))));
    const own = r.overlay && r.overlay.overlay.scale !== "shared" ? r.overlay.overlay : null;
    const swatches = own ? analog.map(({ place }) => swatchLength(this.traceLook(own, place!).dash, this.palette!.lineWeight, KEY_SWATCH) + KEY_GAP) : [0];
    return Math.ceil(labels + Math.max(0, ...swatches));
  }

  /** What analysis `k`'s rows take of the plot, from the first to the last. */
  trackAt(k: number): { readonly top: number; readonly height: number } | null {
    const places = this.#layout?.decoded.find((r) => r.analysis === k)?.places ?? [];
    const last = places.at(-1);
    return last ? { top: places[0].top, height: last.top + last.height - places[0].top } : null;
  }

  /** Where the last frame drew the list's row `id`: on its way to its place while it slides. */
  drawnTop(id: string): number | undefined {
    return this.#lineDrawn.get(id);
  }

  /** How wide a view's row draws its name `text`. */
  nameWidth(text: string): number {
    return this.measure(text, this.#font(NAME_PX, 600));
  }

  /** The channels that have a row, in the tracks' order, each with the name it shows under: an
   * overlaid row's is its first trace's, under the row's label. */
  rowChannels(): Map<number, string> {
    return new Map(this.#planned().map((p) => [p.track.index, p.overlay ? this.#overlayLabel(p.overlay) : this.shownName(p.track.channel)]));
  }

  /** The layout as this frame draws it: each row on its way to its place, quick at first. One under
   * way asks for the next frame. Each is there at once where the page asks for less motion, and
   * while the draws are `slow`, as an ease ends. */
  #sliding(): Layout {
    const l = this.#layout!;
    const slide = this.#slide;
    const k = slide ? (performance.now() - slide.t0) / EASE_MS : 1;
    if (!slide || k >= 1 || this.slow || reducedMotion()) {
      this.#slide = null;
      this.#lineDrawn = new Map(l.lines.map((line) => [line.id, line.top]));
      return l;
    }
    this.invalidate();
    const moved = <T extends { readonly top: number }>(at: T, id: string): T => ({ ...at, top: at.top + (slide.from.get(id) ?? 0) * (1 - k) ** 3 });
    const lines = l.lines.map((line) => moved(line, line.id));
    this.#lineDrawn = new Map(lines.map((line) => [line.id, line.top]));
    const idAt = new Map(l.lines.map((line) => [line.top + (this.list?.band ?? 0), line.id]));
    return {
      ...l,
      lines,
      rows: l.rows.map((r) => moved(r, r.line!.id)),
      heads: l.heads.map((h) => moved(h, idAt.get(h.top + h.height + (this.list?.band ?? 0))!)),
      decoded: l.decoded.map((t) => ({ ...t, places: t.places.map((place) => moved(place, idAt.get(place.top)!)) })),
    };
  }

  // Frames -------------------------------------------------------------------------------------

  /** The name channel `c` shows under: the page's for it, else its recorded one. */
  shownName(c: { readonly name: string }): string {
    return this.shownNames.get(c.name) ?? c.name;
  }

  invalidate(): void {
    if (this.#frame) return;
    // The first change before a frame sends its reads now, not at the frame; the frame's draw asks
    // again for where the view has gone since.
    this.#need();
    this.#frame = requestAnimationFrame(() => {
      // Before `#frame` clears, so the layout's own `invalidate` asks for no second frame.
      if (this.#held ? this.#ready() : this.#rangeless && this.layout?.rows.some((r) => r.track.channel.kind === "analog" && !r.range && this.wholeRange(r.track))) {
        this.#inFrame = true;
        try {
          this.#host.onRange();
        } finally {
          this.#inFrame = false;
        }
      }
      this.#frame = 0;
      this.drawNow();
    });
  }

  /** The most edges or samples a row reads for where the view is going (`shareOf`). */
  #most = EDGES_AT_MOST;

  /** Each row reads for where the view is going, so an ease's step asks for its data at once and
   * draws what it holds until that lands. */
  #need(): void {
    const l = this.layout;
    if (!l || !this.info) return;
    const to = this.target;
    const per = (to.end - to.start) / this.columns;
    this.#most = shareOf(this.drawn.map((t) => t.wants(to.start, to.end, per)));
    for (const t of this.drawn) t.need(to.start, to.end, per, this.#most);
    if (this.trackSource && this.decoded.specs.length > 0) {
      const width = l.plotRight - l.plotLeft;
      this.trackSource.need(to, width, trackColumns(to, width), this.bitPx());
    }
  }

  /** Whether the view is where it is going, and every row has the data it wants there. */
  get settled(): boolean {
    if (this.#ease || this.#slide) return false;
    const per = this.#perColumn();
    return this.drawn.every((t) => t.settled(this.view.start, this.view.end, per, this.#most)) && (this.trackSource?.settled() ?? true);
  }

  /** Resolves after the first frame drawn with every row's data. */
  whenSettled(): Promise<void> {
    return new Promise((resolve) => {
      this.#settledWaiters.push(resolve);
      this.invalidate();
    });
  }

  /** The columns a row reads and draws in: a device pixel each. */
  get columns(): number {
    const l = this.layout;
    return l ? Math.max(1, Math.round((l.plotRight - l.plotLeft) * this.#dpr)) : 1;
  }

  #perColumn(): number {
    return this.layout ? (this.view.end - this.view.start) / this.columns : 1;
  }

  /** The plot as it stands over `colours` (`onColours`), without what the pointer adds to it, the
   * room kept for the view's grips, and a lane that shows no note. */
  picture(colours: readonly string[]): HTMLCanvasElement {
    const { hoverRow, hoverNote, pulseMark, readings, flagsOver } = this;
    Object.assign(this, { hoverRow: null, hoverNote: null, pulseMark: null, readings: new Map(), flagsOver: false });
    this.drawNow();
    const l = this.layout;
    const bare = l && l.laneHeight > 0 && this.#notes.length === 0 ? [l.laneTop, l.laneTop + l.laneHeight] : [0, 0];
    const picture = onColours(this.canvas, colours, Math.round(this.grip * this.#dpr), bare.map((y) => Math.round(y * this.#dpr)));
    Object.assign(this, { hoverRow, hoverNote, pulseMark, readings, flagsOver });
    this.drawNow();
    return picture;
  }

  drawNow(): void {
    const l = this.layout;
    const p = this.palette;
    if (!l || !p || !this.info) return;
    if (this.#held) {
      // A slow base still says so.
      this.#watchStall();
      return;
    }
    const began = performance.now();
    this.#eased();
    this.#layout = this.#sliding();
    try {
      this.#draw(this.#layout, p);
    } finally {
      this.#layout = l;
    }
    this.#drawn = [performance.now() - began, this.#drawn[0], this.#drawn[1]];

    this.#host.onDraw();
    this.#watchStall();
    if (this.#settledWaiters.length > 0 && this.settled) {
      const waiters = this.#settledWaiters;
      this.#settledWaiters = [];
      for (const w of waiters) w();
    }
  }

  #draw(l: Layout, p: Palette): void {
    const ctx = this.#ctx;
    const dpr = this.#dpr;
    clear(ctx);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.textBaseline = "alphabetic";

    const ncols = Math.max(1, Math.round((l.plotRight - l.plotLeft) * dpr));
    const grid: Grid = { x0: this.view.start, per: (this.view.end - this.view.start) / ncols, count: ncols };
    this.#need();

    const revealX = this.reveal ?? Infinity;
    const lane = this.laneNotes();
    const noteIns = this.noteIns(lane);
    const noteFont = this.#font(this.config.labelPx);
    this.#notes = this.config.lanes > 0 && l.laneHeight > 0
      ? layoutNotes(noteIns, (t) => this.xAt(t), l.plotLeft, l.plotRight, this.config.lanes, (s) => this.measure(s, noteFont))
      : [];

    // The row under the pointer, but one tall enough for the reading inside it.
    if (this.hoverRow !== null && this.hoverRow !== this.tallRow && l.rows[this.hoverRow]) {
      const r = l.rows[this.hoverRow].line ?? l.rows[this.hoverRow];
      ctx.fillStyle = p.wash;
      ctx.fillRect(0, r.top, l.width, r.height);
    }
    // Where every note's bounds are drawn, as in the inset, the note under the pointer washes its
    // span across the rows.
    const lit = this.config.noteRules && this.hoverNote !== null ? lane.find((a) => a.id === this.hoverNote) : undefined;
    if (lit && lit.end !== null && l.rows.length > 0) {
      const x0 = Math.max(l.plotLeft, this.xAt(lit.start));
      const x1 = Math.min(l.plotRight, this.xAt(lit.end));
      const last = l.rows[l.rows.length - 1];
      ctx.fillStyle = p.wash;
      if (x1 > x0) ctx.fillRect(x0, l.rows[0].top, x1 - x0, last.top + last.height - l.rows[0].top);
    }

    this.#drawRules(lane, revealX);

    // Before the rows, whose paint leaves out what it drops.
    if (this.decoded.kept && this.trackSource) this.decoded = { ...this.decoded, ...this.trackSource.prune(this.view) };
    // Rows, each group's under its head.
    this.#drawHeads();
    if (this.list) this.#drawNames(this.list, l);
    for (const r of l.rows) this.#drawRow(r, grid, revealX);
    // Every box's ends go through this scale.
    const [{ start }, per] = [this.view, this.perPx];
    this.#boxes =
      l.decoded.length > 0
        ? drawTracks({
            ctx,
            palette: p,
            rows: l.decoded,
            answers: this.decoded.answers,
            kept: this.decoded.kept,
            errors: this.decoded.errors,
            plotLeft: l.plotLeft,
            plotRight: l.plotRight,
            dpr,
            view: this.view,
            timebase: this.info!.timebase,
            xAt: (t) => l.plotLeft + (t - start) / per,
            measure: (text, font) => this.measure(text, font),
            font: (px, weight, family) => this.#font(px, weight, family),
            labelPx: this.config.labelPx,
            openMark: this.config.openMark,
            roleColour: (name) => this.#decodedLook(name)?.colour ?? null,
            selected: this.selectedItem,
          })
        : [];
    // What the reader is moving, faded under the page's colour as a trim's rest is.
    for (const line of this.list?.moving == null ? [] : l.lines) {
      if (line.of !== this.list!.moving) continue;
      ctx.globalAlpha = 1 - MOVING_ALPHA;
      ctx.fillStyle = p.page;
      ctx.fillRect(0, line.top, l.width, line.height);
      ctx.globalAlpha = 1;
    }

    this.#drawPulseMark();
    this.#placePointMarks();
    this.#drawLane(revealX);
    if (this.config.axis) this.#drawAxis();
    this.#drawMarks();
  }

  #watchStall(): void {
    clearTimeout(this.#stallTimer);
    const since = Math.min(...this.drawn.map((t) => t.waitingSince ?? Infinity));
    if (since === Infinity) {
      if (this.#stalled) {
        this.#stalled = false;
        this.#host.onStall(null);
      }
      return;
    }
    const due = since + STALL_MS - performance.now();
    if (due > 0) this.#stallTimer = setTimeout(() => this.#watchStall(), due);
    else if (!this.#stalled) {
      this.#stalled = true;
      this.#host.onStall(STALL_MS);
    }
  }

  // Rows ---------------------------------------------------------------------------------------

  /** Each group's name in its band, over a rule that runs across the plot under it. The name may
   * run past the names column: nothing is drawn beside it. */
  #drawHeads(): void {
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    const font = this.#font(this.config.labelPx, 600);
    ctx.font = font;
    ctx.textAlign = "left";
    for (const h of l.heads) {
      const base = h.top + h.height - 7;
      ctx.fillStyle = p.ink;
      ctx.fillText(h.group, 6 + this.grip, base, l.plotRight - 6 - this.grip);
      const end = 6 + this.grip + this.measure(h.group, font) + 8;
      if (end >= l.plotRight) continue;
      ctx.strokeStyle = p.hair;
      ctx.lineWidth = 1;
      ctx.beginPath();
      const y = Math.round(base - 4) + 0.5;
      ctx.moveTo(Math.max(end, l.plotLeft), y);
      ctx.lineTo(l.plotRight, y);
      ctx.stroke();
    }
  }

  /** The names column's, beside or over the rows of the view's `list`. */
  #drawNames(list: RowList, l: Layout): void {
    const p = this.palette!;
    const rowOf = new Map(l.rows.map((r) => [r.line!.id, r]));
    drawNames({
      ctx: this.#ctx,
      palette: p,
      list,
      lines: l.lines,
      width: l.width,
      measure: (text, font) => this.measure(text, font),
      font: (px, weight) => this.#font(px, weight),
      readings: this.readings,
      scale: ({ id }) => {
        const r = rowOf.get(id);
        return r?.range ? this.scaleWidth(r) + 4 : 0;
      },
      key: ({ id }) => {
        const r = rowOf.get(id);
        if (r?.overlay) return r.overlay.traces.map((t) => ({ name: this.shownName(t.track.channel), ...this.traceLook(r.overlay!.overlay, t.place), weight: p.lineWeight }));
        return r ? this.#drivers(r.track.channel.name) : [];
      },
      named: ({ id }) => list.band === 0 && !!rowOf.get(id)?.overlay,
    });
  }

  /** Who a decode has shown driving `channel`, each in the look its paint has: once one has, it
   * stays, so the names after it hold their places. */
  #drivers(channel: string): { name: string; label: string; colour: string; dash: readonly number[] | null; weight: number }[] {
    const { specs, paint } = this.decoded;
    if (this.#painted.specs !== specs) this.#painted = { specs, by: new Map() };
    let names = this.#painted.by.get(channel);
    if (!names) this.#painted.by.set(channel, (names = new Set()));
    for (const { roles, spans } of paint.get(channel) ?? []) {
      for (const span of spans) for (let i = 0; i < span.length; i += 3) if (roles[span[i]] !== undefined) names.add(roles[span[i]]);
    }
    if (names.size === 0) return [];
    const parts = this.#rolesWithDecoded().flatMap(({ name, label }) => {
      const look = names.has(name) ? this.#decodedLook(name) : null;
      return look ? [{ name, label, colour: look.colour, dash: look.dash, weight: this.palette!.lineWeight + look.weight }] : [];
    });
    // Roles that draw alike have nothing to tell apart.
    const looks = new Set(parts.map((k) => `${k.colour} ${k.weight} ${k.dash?.join(" ")}`));
    return parts.length > 1 && looks.size === 1 ? [] : parts;
  }

  /** The roles `#drivers` has seen paint each channel, and the tracks they were seen for. */
  #painted: { specs: Decoded["specs"]; by: Map<string, Set<string>> } = { specs: [], by: new Map() };

  #drawRow(r: Row, grid: Grid, revealX: number): void {
    if (r.overlay) {
      this.#drawOverlay(r, r.overlay, grid, revealX);
      return;
    }
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    const c = r.track.channel;

    // The name, and an analog row's scale. A view's list names its rows itself (`#drawNames`).
    const over = this.list !== null && this.list.band > 0;
    const nameFont = this.#font(this.config.labelPx, 500);
    ctx.font = nameFont;
    ctx.textAlign = "left";
    if (!this.list) {
      ctx.fillStyle = this.hoverRow !== null && l.rows[this.hoverRow] === r ? p.ink : p.ink2;
      const room = l.plotLeft - 10 - this.grip;
      const name = fitName(this.shownName(c), room, (s) => this.measure(s, nameFont));
      if (name) ctx.fillText(name, 6 + this.grip, r.top + r.height / 2 + 4, room);
    }
    const scale = () => r.range?.marks && c.kind === "analog" && this.#drawScaleMarks(r, r.range, r.range.marks, c.unit);
    if (r.range && c.kind === "analog") {
      if (!over) scale();
      this.#shown.delete(r.track.index);
    }
    // An analog row before its base lands has no whole range to place a value by: its name alone,
    // until the base comes and the element lays the plot out again (`onRange`).
    if (c.kind === "analog" && !r.range) return;
    // A channel this version can't read holds its place, and says so (FORMAT.md, "Unavailable
    // channels").
    if (c.kind === "unavailable") {
      ctx.font = nameFont;
      ctx.fillStyle = p.ink2;
      ctx.fillText(UNAVAILABLE, l.plotLeft + 6, r.top + r.height / 2 + 4, l.plotRight - l.plotLeft - 12);
      return;
    }
    this.#drawTrace(r, r.track, r.range, null, grid, revealX);
    // Names over the rows leave the scale no column: its labels stand on the trace.
    if (over) scale();
  }

  /** A scale's label at the right of the names column, or, with names over the rows, at the plot's
   * right on the page's colour. */
  #scaleLabel(text: string, y: number): void {
    const ctx = this.#ctx;
    const { plotLeft, plotRight } = this.layout!;
    ctx.textAlign = "right";
    if (this.list && this.list.band > 0) {
      ctx.strokeStyle = this.palette!.page;
      ctx.lineWidth = 3;
      ctx.lineJoin = "round";
      ctx.strokeText(text, plotRight - 2, y);
      ctx.fillText(text, plotRight - 2, y);
    } else ctx.fillText(text, plotLeft - 6, y);
  }

  /** Row `r`'s marks `m` over `range` in `unit`: each label at its value in the names column, on
   * its rule across the plot, the top one under it and the bottom one over it; one where the two
   * meet, on the side that keeps it in the row (`markPlaces`). */
  #drawScaleMarks(r: Row, range: ValueRange, m: Marks, unit: string): void {
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    ctx.font = this.#font(AXIS_PX);
    ctx.textAlign = "right";
    ctx.fillStyle = p.ink2;
    const [topLabel, bottomLabel] = formatMarks(m.top, m.bottom, m.place, unit);
    const rules: number[] = [];
    // On the trace a label stands clear of its rule; beside it, it runs into the rule's end.
    const clear = this.list && this.list.band > 0 ? 4 : 0;
    for (const [value, under] of markPlaces(range, m)) {
      const y = this.valueY(r, value);
      this.#scaleLabel(under ? topLabel : bottomLabel, under ? y + 7 + clear : y + 2 - clear);
      rules.push(under ? Math.round(y + 0.5) + 0.5 : Math.round(y - 0.5) + 0.5);
    }
    ctx.strokeStyle = p.hair;
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (const y of rules) {
      ctx.moveTo(l.plotLeft, y);
      ctx.lineTo(l.plotRight, y);
    }
    ctx.stroke();
  }

  /**
   * Overlaid row `r`: its label and a key in the names column, a swatch and name a trace, and its
   * marks beside them; then its traces, the later over the earlier, each in its look and over its
   * range; and where any of them lost data, shaded once for the row.
   */
  #drawOverlay(r: Row, o: OverlayRow, grid: Grid, revealX: number): void {
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    const overlay = o.overlay;
    const shared = overlay.scale === "shared";
    const looks = o.traces.map((t) => this.traceLook(overlay, t.place));
    const swatches = looks.map((look) => swatchLength(look.dash, p.lineWeight, KEY_SWATCH));
    const swatch = (k: number, x: number, y: number) => {
      ctx.save();
      ctx.strokeStyle = looks[k].colour;
      ctx.lineWidth = p.lineWeight;
      ctx.setLineDash(looks[k].dash ? looks[k].dash!.map((d) => d * p.lineWeight) : []);
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(x + swatches[k], y);
      ctx.stroke();
      ctx.restore();
    };

    const over = this.list !== null && this.list.band > 0;
    if (over) for (const [k, t] of o.traces.entries()) if (t.range) this.#drawTrace(r, t.track, t.range, looks[k], grid, revealX);

    // The marks, at the right of the names column: under a shared scale as a channel's row has
    // them, at their values; each its own, each trace's two stacked in the traces' order, the first
    // trace's outermost, its swatch before each.
    const axisFont = this.#font(AXIS_PX);
    ctx.font = axisFont;
    ctx.textAlign = "right";
    ctx.fillStyle = p.ink2;
    const marked = o.traces.flatMap((t, k) => {
      const c = t.track.channel;
      const m = t.range?.marks;
      return t.range && m && c.kind === "analog" ? [{ k, range: t.range, marks: m, unit: c.unit, labels: formatMarks(m.top, m.bottom, m.place, c.unit) }] : [];
    });
    const rules: number[] = [];
    let marksWidth = 0;
    if (shared && marked.length > 0) {
      const { range, marks, unit, labels } = marked[0];
      this.#drawScaleMarks(r, range, marks, unit);
      marksWidth = Math.max(...labels.map((t) => this.measure(t, axisFont)));
    } else if (marked.length > 0) {
      const widest = Math.max(...marked.flatMap((m) => m.labels.map((t) => this.measure(t, axisFont))));
      const step = AXIS_PX + 2;
      marked.forEach(({ k, labels }, line) => {
        const top = r.top + (over ? 17 : 13) + line * step;
        const bottom = r.top + r.height - (over ? 10 : 4) - line * step;
        this.#scaleLabel(labels[0], top);
        this.#scaleLabel(labels[1], bottom);
        const x = (over ? l.plotRight - 2 : l.plotLeft - 6) - widest - KEY_GAP - swatches[k];
        swatch(k, x, top - 4);
        swatch(k, x, bottom - 4);
      });
      marksWidth = widest + KEY_GAP + Math.max(...marked.map((m) => swatches[m.k]));
      rules.push(Math.round(r.top + 6.5) + 0.5, Math.round(r.top + r.height - 6.5) + 0.5);
    }
    if (rules.length > 0) {
      ctx.strokeStyle = p.hair;
      ctx.lineWidth = 1;
      ctx.beginPath();
      for (const y of rules) {
        ctx.moveTo(l.plotLeft, y);
        ctx.lineTo(l.plotRight, y);
      }
      ctx.stroke();
    }

    if (!over) this.#drawOverlayKey(r, o, swatch, swatches, marksWidth);

    if (!over) for (const [k, t] of o.traces.entries()) if (t.range) this.#drawTrace(r, t.track, t.range, looks[k], grid, revealX);

    // Where any trace lost data, once: the spans meet, so no shade lies over another.
    const spans: [number, number][] = [];
    for (const t of o.traces) {
      const c = t.track.channel;
      const extent = channelExtent(c);
      const lx0 = Math.max(l.plotLeft, this.xAt(extent.start));
      const lx1 = Math.min(l.plotRight, this.xAt(extent.end), revealX);
      for (const g of lostIn(c, t.track.layers())) {
        const a = Math.max(lx0, this.xAt(g.from));
        const b = Math.min(lx1, this.xAt(g.to));
        if (b > a) spans.push([a, Math.max(b, a + 1)]);
      }
    }
    spans.sort((a, b) => a[0] - b[0]);
    this.#shadeLost(r, spans);
  }

  /** Overlaid row `r`'s label and its key, at the names column's left in the middle of the row, clear
   * of the marks' `marksWidth`. */
  #drawOverlayKey(r: Row, o: OverlayRow, swatch: (k: number, x: number, y: number) => void, swatches: readonly number[], marksWidth: number): void {
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    const x = this.list ? NAME_X : 6 + this.grip;
    const room = l.plotLeft - 4 - x - (marksWidth > 0 ? marksWidth + MARKS_GAP : 0);
    const lineH = this.config.labelPx + 3;
    const y0 = r.top + (r.height - (o.traces.length + 1) * lineH) / 2;
    const nameFont = this.list ? this.#font(NAME_PX, 600) : this.#font(this.config.labelPx, 500);
    const keyFont = this.#font(this.config.labelPx);
    ctx.textAlign = "left";
    ctx.fillStyle = this.list || (this.hoverRow !== null && l.rows[this.hoverRow] === r) ? p.ink : p.ink2;
    ctx.font = nameFont;
    const label = fitName(this.#overlayLabel(o), room, (t) => this.measure(t, nameFont));
    if (label) ctx.fillText(label, x, y0 + lineH - 3, room);
    ctx.font = keyFont;
    o.traces.forEach((t, k) => {
      const base = y0 + (k + 2) * lineH - 3;
      swatch(k, x, base - 4);
      const nameRoom = room - swatches[k] - KEY_GAP;
      const name = fitName(this.shownName(t.track.channel), nameRoom, (s) => this.measure(s, keyFont));
      ctx.fillStyle = p.ink2;
      if (name) ctx.fillText(name, x + swatches[k] + KEY_GAP, base, nameRoom);
    });
  }

  /** Shades row `r` over `spans`, in order by where they start. Those less than a device pixel apart
   * are one, as the native viewer has them, so no shade lies over another. */
  #shadeLost(r: Row, spans: readonly (readonly [number, number])[]): void {
    const ctx = this.#ctx;
    ctx.fillStyle = this.palette!.wash;
    let at: [number, number] | null = null;
    const shade = () => at && ctx.fillRect(at[0], r.top, at[1] - at[0], r.height);
    for (const [a, b] of spans) {
      if (at && a - at[1] < 1 / this.#dpr) at[1] = Math.max(at[1], b);
      else {
        shade();
        at = [a, b];
      }
    }
    shade();
  }

  /**
   * Track `track`'s trace in row `r`, over `range` where it is analog, in `look` where it is an
   * overlay's trace, else as its channel's row draws it, roles' paint and all; and where its
   * channel lost data, unless `look` is given: an overlaid row shades its losses once.
   */
  #drawTrace(r: Row, track: Track, range: RowRange | undefined, look: { colour: string; dash: readonly number[] | null } | null, grid: Grid, revealX: number): void {
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    const dpr = this.#dpr;
    const c = track.channel;

    // Nothing before the channel's data, at or past its end, or right of the sweep; the samples an
    // analog channel lost before its first and after its last are pale out to the extent.
    const x0 = Math.max(l.plotLeft, this.xAt(channelStart(c)));
    const x1 = Math.min(l.plotRight, this.xAt(c.end), revealX);
    const extent = channelExtent(c);
    const lx0 = Math.max(l.plotLeft, this.xAt(extent.start));
    const lx1 = Math.min(l.plotRight, this.xAt(extent.end), revealX);
    if (lx1 <= lx0) return;
    const width = (weight: number) => Math.max(1, Math.round(weight * dpr));
    // Each layer in device pixels, at each line width a stretch draws at (the shapes align to the
    // width). Neighbours share a rounded edge, so no seam shows between them. A layer with buckets
    // wider than a column is coarse: its analog bands may claim values the view does not hold, so
    // they draw faded. A digital row's shades come from its model alone (shade.ts).
    const shown = { lo: Infinity, hi: -Infinity };
    // Off the plot, the trace leaves only the losses at either end to draw.
    const traced = x1 > x0;
    const stretches = traced ? this.#stretches(c.name, Math.round(x0 * dpr), Math.round(x1 * dpr), look) : [];
    // A digital row in several stretches takes its line in paths of `LINE_COLUMNS`, each stretch
    // stroking those it meets; in one, a path.
    const columns = stretches.length > 1 ? LINE_COLUMNS : Infinity;
    const dashed = stretches.some((s) => s.dash !== null);
    const left = Math.round(l.plotLeft * dpr);
    const byWidth = new Map<number, Piece[]>();
    const piecesAt = (lw: number): Piece[] => {
      let all = byWidth.get(lw);
      if (all) return all;
      all = [];
      for (const { tile, start, end } of track.layers()) {
        // A channel whose list is in pages takes each tile's.
        const cc = spanned(c, tile.data.listed);
        const coarse = grain(tile) > grid.per;
        const spans = knownSpans(cc, start, end, this.tickAt(x0), this.tickAt(x1))
          .map(([from, to]) => ({ from, to, px0: Math.round(Math.max(x0, this.xAt(from)) * dpr), px1: Math.round(Math.min(x1, this.xAt(to)) * dpr) }))
          .filter(({ px0, px1 }) => px1 > px0);
        if (spans.length === 0) continue;
        // A dash starts again with each span, so a dashed row keeps them apart.
        const apart = dashed || spans.length <= PIECES_APART;
        const whole = { px0: spans[0].px0, px1: spans[spans.length - 1].px1, steep: [], coarse };
        if (cc.kind === "analog") {
          const one: Piece | null = apart ? null : { ...whole, lines: [], fill: new Path2D() };
          if (one) all.push(one);
          for (const s of spans) {
            const piece = one ?? { ...whole, px0: s.px0, px1: s.px1, steep: [], lines: [], fill: new Path2D() };
            if (!one) all.push(piece);
            this.#analogShapes(piece, r, range!, cc, grid, tile, s, lw, shown, dashed);
          }
          continue;
        }
        const { yH, yL, layers } = this.#levels(r, lw);
        // One row of fills holds every span's, each its own columns; a lone span as wide as the row
        // keeps its own.
        let row: FillPen | null = null;
        let fills: Fills | null = null;
        for (const { from, to, px0, px1 } of spans) {
          const part = columnsOver(grid, from, to);
          // Past a gap in the tile the level is the gap's, not the one its edges carry to there.
          const cols =
            tile.kind === "edges"
              ? digitalFromEdges(part, rebased(cc, tile.start, tile.data, from).edges, from, to)
              : tile.kind === "digital-overview"
                ? digitalFromLevels(part, tile.data, from, to)
                : null;
          if (!cols) continue;
          let pen: Pen;
          if (apart) {
            const own = new Lines(left, columns, lw, dashed);
            all.push({ ...whole, px0, px1, lines: own.lines });
            pen = own;
          } else {
            row ??= new FillPen(grid.count, left, { yH, yL, lw });
            row.over(px0, px1);
            pen = row;
          }
          const look = looks(cols, 0, part.count, lw, grid.per, this.info!.timebase);
          const got = digitalTrace(cols, look, part.count, { left: left + part.skip, yH, yL, lw }, pen);
          if (got && spans.length === 1 && part.count === grid.count) fills = got;
          else if (got) (row ??= new FillPen(grid.count, left, { yH, yL, lw })).take(got, part.skip, px0, px1);
        }
        fills ??= row?.fills ?? null;
        if (fills) all.push({ ...whole, lines: [], fills: { fills, left, layers } });
      }
      byWidth.set(lw, all);
      return all;
    };
    if (traced && piecesAt(width(p.lineWeight)).length === 0) return;
    if (shown.lo <= shown.hi) this.#shown.set(track.index, { lo: shown.lo, hi: shown.hi });

    ctx.save();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.lineJoin = "miter";
    // Every pixel is painted once, so a faded fill never lands on another colour's. On a wire a
    // decode paints, the solid stretches of one look draw together, clipped to all of them at once:
    // it paints in hundreds of stretches, a role a part, and the row's paths are drawn once a look.
    // Anywhere else, and a dashed one anywhere, a stretch draws alone, clipped to its own rect, its
    // dash's phase from its own start.
    const decodedRow = this.decoded.paint.has(c.name);
    const groups = new Map<string, Stretch[]>();
    const weights = [...new Set(stretches.map((s) => s.weight))];
    const inked = weights.some((weight) => piecesAt(width(weight)).some((piece) => piece.lines.length > 0 || piece.fill));
    for (const s of inked ? stretches : []) {
      const key = s.dash || !decodedRow ? `${groups.size}` : `${s.colour}\n${s.weight}\n${s.alpha}`;
      const g = groups.get(key);
      if (g) g.push(s);
      else groups.set(key, [s]);
    }
    for (const group of groups.values()) {
      const { colour, weight, dash, alpha } = group[0];
      const lw = width(weight);
      ctx.lineWidth = lw;
      // A dash is in line widths, the role's weight included.
      ctx.setLineDash(dash ? dash.map((d) => d * lw) : []);
      for (const { px0, px1, lines, fill, steep, coarse } of piecesAt(lw)) {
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
    for (const weight of weights) {
      const over = stretches.filter((s) => s.weight === weight);
      for (const { fills } of piecesAt(width(weight))) if (fills) this.#drawFills(fills, over);
    }
    ctx.restore();

    // Where the instrument lost data: a digital channel's gaps, an analog channel's lost samples. A
    // pause only breaks the trace.
    if (!look) {
      const lost: [number, number][] = [];
      for (const g of lostIn(c, track.layers())) {
        const a = Math.max(lx0, this.xAt(g.from));
        const b = Math.min(lx1, this.xAt(g.to));
        if (b > a) lost.push([a, Math.max(b, a + 1)]);
      }
      this.#shadeLost(r, lost);
    }

    // What a trim leaves out, faded under the page's colour: still there to trim back to.
    const kept = this.kept.get(track.index);
    if (kept) {
      ctx.save();
      ctx.globalAlpha = 0.7;
      ctx.fillStyle = p.page;
      for (const [a, b] of [
        [x0, Math.min(x1, this.xAt(kept.from))],
        [Math.max(x0, this.xAt(kept.to)), x1],
      ]) {
        if (b > a) ctx.fillRect(a, r.top, b - a, r.height);
      }
      ctx.restore();
    }
  }

  /** Channel `index` moved by `by` ticks, as `info` now has it: its row's tiles move with it. */
  moveChannel(info: RecordingInfo, index: number, by: number): void {
    this.#info = info;
    for (const t of this.tracks) if (t.index === index) t.moveBy(info.channels[index], by);
    this.invalidate();
  }

  /**
   * The device-pixel stretches of a channel's row between px0 and px1, each in the colour, line
   * weight and dash that draw it: the look (`roleLook`) of the role of the last annotation in the
   * list that paints the channel there with a declared role, else the trace's (`paintStretches`):
   * `own`, an overlay's trace's, where given.
   */
  #stretches(channel: string, px0: number, px1: number, own: { colour: string; dash: readonly number[] | null } | null = null): Stretch[] {
    const p = this.palette!;
    const dpr = this.#dpr;
    const spans: PaintSpan[] = [];
    // A decode's paint first, so a sidecar's annotation painting the same stretch wins.
    const decoded = this.decoded.paint.get(channel) ?? [];
    const mark = decoded.some((d) => d.provisional) ? PROVISIONAL : "";
    for (const d of decoded) {
      const names = d.provisional ? d.roles.map((name) => name + PROVISIONAL) : d.roles;
      for (const paint of d.spans) {
        for (let i = 0; i < paint.length; i += 3) {
          const role = names[paint[i]];
          if (role !== undefined) spans.push({ from: Math.round(this.xAt(paint[i + 1]) * dpr), to: Math.round(this.xAt(paint[i + 2]) * dpr), role });
        }
      }
    }
    const declared = this.annotations?.declared.roles ?? [];
    if (declared.length > 0) {
      for (const a of this.annotations?.list ?? []) {
        if (a.paint === null || a.end === null || !covers(a, channel)) continue;
        spans.push({ from: Math.round(this.xAt(a.start) * dpr), to: Math.round(this.xAt(a.end) * dpr), role: a.paint });
      }
    }
    const roles = this.#rolesWithDecoded();
    // The trace's own colour is the first driver's too: where nothing says who drives, neither has it.
    const plain = this.decoded.counted?.has(channel) ? p.ink2 : p.trace;
    // Each role a second time where the decode's paint is provisional, so the cut keeps where it
    // draws and the sidecar's over it doesn't.
    const cut = mark ? [...roles, ...roles.map((r) => ({ ...r, name: r.name + mark }))] : roles;
    const lookOf = new Map<string, Look>();
    return paintStretches(spans, cut, px0, px1).map(({ px0, px1, role }) => {
      if (role === null) return { px0, px1, colour: own?.colour ?? plain, weight: p.lineWeight, dash: own?.dash ?? null, alpha: 1 };
      const provisional = mark !== "" && role.endsWith(mark);
      const name = provisional ? role.slice(0, -mark.length) : role;
      let look = lookOf.get(name);
      if (!look) lookOf.set(name, (look = roleLook(p, roles, name)!));
      const weight = p.lineWeight + look.weight;
      if (!provisional) return { px0, px1, colour: look.colour, weight, dash: look.dash, alpha: 1 };
      // Its role's dash where it has one, else the provisional dash, in line widths.
      return { px0, px1, colour: look.colour, weight, dash: look.dash ?? DASH.map((d) => d / weight), alpha: PALE };
    });
  }

  /** The sidecar's roles, then each a decode's analyses declare that the sidecar doesn't, with no
   * look of its own: a page's tokens or its place give it one. */
  #rolesWithDecoded(): readonly Role[] {
    const annotations = this.annotations;
    const { specs } = this.decoded;
    if (this.#roles && this.#roles.annotations === annotations && this.#roles.specs === specs) return this.#roles.roles;
    const declared = annotations?.declared.roles ?? [];
    const named = new Set(declared.map((r) => r.name));
    const extra = new Set(specs.flatMap((s) => s.roles).filter((name) => !named.has(name)));
    const roles = [...declared, ...Array.from(extra, (name) => ({ name, label: name, colour: null, weight: 0, dash: null }))];
    this.#roles = { annotations, specs, roles };
    return roles;
  }

  /** What `#rolesWithDecoded` last gave, and what it gave it for. */
  #roles: { annotations: Resolved | null; specs: Decoded["specs"]; roles: readonly Role[] } | null = null;

  /** A decoded role's look, by its name. */
  #decodedLook(name: string): Look | null {
    return roleLook(this.palette!, this.#rolesWithDecoded(), name);
  }

  /** Where digital row `r`'s levels sit at line width `lw`, in device pixels, and its fills' layers. */
  #levels(r: Row, lw: number): { yH: number; yL: number; layers: Strips["layers"] } {
    const snap = (y: number) => (lw % 2 === 1 ? Math.floor(y) + 0.5 : Math.round(y));
    const yH = snap((r.top + 6) * this.#dpr);
    const yL = snap((r.top + r.height - 6) * this.#dpr);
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
  #drawFills({ fills, left, layers }: Strips, stretches: readonly Stretch[]): void {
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
    drawSheet(this.#ctx, pixels, columns, left, layers.map(([y, depth], row) => [row, y, depth]));
  }

  /** Draws one run of analog row `r`'s samples, ticks `from` to `to`, into `piece`. */
  #analogShapes(
    piece: Piece,
    r: Row,
    range: ValueRange,
    c: AnalogChannel,
    grid: Grid,
    tile: Tile,
    { from, to, px0, px1 }: { readonly from: number; readonly to: number; readonly px0: number; readonly px1: number },
    lw: number,
    shown: { lo: number; hi: number },
    dashed: boolean,
  ): void {
    const l = this.layout!;
    const dpr = this.#dpr;
    const top = (r.top + 6) * dpr;
    const bottom = (r.top + r.height - 6) * dpr;
    const y = (v: number) => bottom - ((v - range.lo) / (range.hi - range.lo)) * (bottom - top);
    const left = l.plotLeft * dpr;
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
      const fit = new LineFit(this.view.start, this.view.end);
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

  // The pulse under the pointer ----------------------------------------------------------------

  /**
   * Where a mark's spans and figures go. The width's span runs between the pulse's edges just
   * inside its level; the period's runs from its start to the closing edge just inside the other
   * level. A figure sits on its span, over the stretch where the trace leaves room (the pulse for
   * the width, the rest of the period for the period), when the row and that stretch are big enough.
   */
  #markGeometry(m: PulseMark) {
    const l = this.layout;
    const r = l?.rows[m.row];
    if (!l || !r) return null;
    const yH = r.top + 6;
    const yL = r.top + r.height - 6;
    const roomy = yL - yH >= FIGURES_ROOM;
    const d = roomy ? FIGURE_BOX / 2 + 2 : 3;
    const font = this.#font(this.config.labelPx);
    const x = (t: number) => this.xAt(t);
    const visible = (a: number, b: number) => ({ a: Math.max(l.plotLeft, a), b: Math.min(l.plotRight, b) });
    const figure = (text: string | null, over: { a: number; b: number }, y: number) => {
      if (!text || !roomy) return null;
      const w = this.measure(text, font) + 2 * FIGURE_PAD;
      return over.b - over.a >= w + 2 * ARROW + 4 ? { text, x: (over.a + over.b) / 2, y, w } : null;
    };
    const near = m.level ? yH + d : yL - d;
    const far = m.level ? yL - d : yH + d;
    const width = { x0: x(m.start), x1: x(m.end), y: near, figure: figure(m.width, visible(x(m.start), x(m.end)), near) };
    const period =
      m.next === null
        ? null
        : { x0: x(m.start), x1: x(m.next), y: far, figure: figure(m.period, visible(x(m.end), x(m.next)), far) };
    return { width, period, font };
  }

  /**
   * What row `row` draws over x0..x1 that a reading inside it keeps clear of, as y spans in CSS
   * pixels, as the drawing places it: an analog row's line through its samples, or each column's
   * least to greatest value; a digital row's levels, edges and crowded columns; and the pulse's
   * marks and their figures. The point mark sits on the trace, inside the gap a reading keeps.
   */
  traceSpans(row: number, x0: number, x1: number): [number, number][] {
    const l = this.layout;
    const r = l?.rows[row];
    if (!l || !r) return [];
    const spans: [number, number][] = [];
    const lo = Math.max(l.plotLeft, x0);
    const hi = Math.min(l.plotRight, x1);
    const meets = (a: number, b: number) => a <= hi && b >= lo;
    if (hi > lo) {
      const from = Math.floor(lo);
      const grid: Grid = { x0: this.tickAt(from), per: this.perPx, count: Math.max(1, Math.ceil(hi) - from) };
      const [t0, t1] = [this.tickAt(lo), this.tickAt(hi)];
      const [yH, yL] = [r.top + 6, r.top + r.height - 6];
      // An overlaid row's every trace, each over its range.
      const traces = r.overlay ? r.overlay.traces.map((t, k) => ({ track: t.track, trace: k as number | undefined, range: t.range })) : [{ track: r.track, trace: undefined, range: r.range }];
      for (const { track, trace, range } of traces) {
        for (const { tile, start, end } of track.layers()) {
          const c = spanned(track.channel, tile.data.listed);
          for (const [a, b] of knownSpans(c, start, end, t0, t1)) {
            if (c.kind === "analog" && range) this.#analogSpans(spans, r, trace, c, tile, a, b, grid, lo, hi);
            else if (c.kind === "digital") this.#digitalSpans(spans, c, tile, a, b, grid, yH, yL);
          }
        }
      }
    }
    const m = this.pulseMark?.row === row ? this.#markGeometry(this.pulseMark) : null;
    for (const span of m ? [m.width, m.period] : []) {
      if (!span) continue;
      if (meets(span.x0, span.x1)) spans.push([span.y - 3, span.y + 3]);
      const f = span.figure;
      if (f && meets(f.x - f.w / 2, f.x + f.w / 2)) spans.push([f.y - FIGURE_BOX / 2, f.y + FIGURE_BOX / 2]);
    }
    return spans;
  }

  /** `traceSpans` of analog row `r`, or its trace `trace`, over lo..hi, from channel `c`'s `tile`
   * over ticks a..b: a line through its samples, or each column's least to greatest value. */
  #analogSpans(spans: [number, number][], r: Row, trace: number | undefined, c: AnalogChannel, tile: Tile, a: number, b: number, grid: Grid, lo: number, hi: number): void {
    const y = (v: number) => this.valueY(r, v, trace);
    if (tile.kind === "samples" && this.perPx / this.#dpr < axisPeriod(c)) {
      // A line through the samples: each segment's part over lo..hi, and each sample there that
      // draws alone.
      const s = tile.data;
      const tickOf = sampleTicks(c);
      const [k0, k1] = lineSamples(grid, s, c, a, b, 0);
      const points: [number, number, boolean][] = [];
      for (let k = k0; k < k1; k++) points.push([this.xAt(tickOf(s.first + k)), s.values[k], k > k0]);
      for (const [v0, v1] of lineValues(points, lo, hi)) spans.push([y(v1), y(v0)]);
    } else {
      const cols =
        tile.kind === "samples" ? analogFromSamples(grid, tile.data, c, a, b) : tile.kind === "analog-overview" ? analogFromOverview(grid, tile.data, a, b) : null;
      if (cols) for (let k = 0; k < grid.count; k++) if (cols.min[k] <= cols.max[k]) spans.push([y(cols.max[k]), y(cols.min[k])]);
    }
  }

  /** `traceSpans` of a digital row between levels yH and yL, from channel `c`'s `tile` over ticks
   * a..b: its levels, edges and crowded columns. */
  #digitalSpans(spans: [number, number][], c: Channel, tile: Tile, a: number, b: number, grid: Grid, yH: number, yL: number): void {
    // Past a gap in the tile the level is the gap's, as the drawing has it.
    let t: Tile = tile;
    if (tile.kind === "edges") {
      const at = rebased(c, tile.start, tile.data, a);
      t = { ...tile, start: at.start, data: at.edges };
    }
    const cols = t.kind === "edges" ? digitalFromEdges(grid, t.data, a, b) : t.kind === "digital-overview" ? digitalFromLevels(grid, t.data, a, b) : null;
    if (cols) {
      for (let k = 0; k < grid.count; k++) {
        const st = cols.state[k];
        if (st === LOW) spans.push([yL, yL]);
        else if (st === HIGH) spans.push([yH, yH]);
        else if (st !== NONE) spans.push([yH, yL]);
      }
    }
  }

  get pointMarks(): readonly PointMark[] {
    return this.#pointMarks;
  }

  /** Marks the points read, or none, at once: they move with the window at each draw. */
  set pointMarks(m: readonly PointMark[]) {
    this.#pointMarks = m;
    this.#placePointMarks();
  }

  #placePointMarks(): void {
    const marks = this.#pointMarks;
    // As many elements as marks, one at least, the others gone: a reading of a channel's row has
    // one mark, of an overlaid row one a trace.
    while (this.#pointEls.length > Math.max(1, marks.length)) this.#pointEls.pop()!.remove();
    while (this.#pointEls.length < marks.length) {
      const el = Object.assign(document.createElement("div"), { className: "point" });
      el.setAttribute("aria-hidden", "true");
      // A layer of its own, moved by its transform: a move repaints nothing under it.
      el.style.cssText = "position: absolute; left: 0; top: 0; pointer-events: none; will-change: transform";
      (this.#pointEls.at(-1) ?? this.canvas).after(el);
      this.#pointEls.push(el);
    }
    this.#pointEls.forEach((el, k) => (el.hidden = !this.#placePointMark(el, marks[k])));
  }

  /** Puts `el` on mark `m`: false where the mark is none, or off the plot. */
  #placePointMark(el: HTMLElement, m: PointMark | undefined): boolean {
    const l = this.layout;
    const r = m && l?.rows[m.row];
    const x = r ? this.xAt(m.tick) : NaN;
    const range = m?.trace === undefined ? r?.range : r?.overlay?.traces[m.trace]?.range;
    if (!m || !l || !r || !range || !this.palette || !(x >= l.plotLeft && x <= l.plotRight)) return false;
    const [top, bottom] = [this.valueY(r, m.hi, m.trace), this.valueY(r, m.lo, m.trace)];
    const dot = m.lo === m.hi;
    const [w, h] = dot ? [2 * POINT, 2 * POINT] : [POINT, Math.max(2 * POINT, bottom - top)];
    Object.assign(el.style, {
      transform: `translate(${this.canvas.offsetLeft + x - w / 2}px, ${this.canvas.offsetTop + (top + bottom) / 2 - h / 2}px)`,
      width: `${w}px`,
      height: `${h}px`,
      borderRadius: dot ? "50%" : "0",
      background: this.palette.ink,
    });
    return true;
  }

  /** Which of a mark's figures sit on their spans: the others are the caller's to show. */
  markFits(m: PulseMark): { width: boolean; period: boolean } {
    const g = this.#markGeometry(m);
    return { width: !!g?.width.figure, period: !!g?.period?.figure };
  }

  #drawPulseMark(): void {
    const m = this.pulseMark;
    const g = m && this.#markGeometry(m);
    if (!g) return;
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    ctx.save();
    ctx.beginPath();
    ctx.rect(l.plotLeft, 0, l.plotRight - l.plotLeft, l.height);
    ctx.clip();
    ctx.strokeStyle = p.ink;
    ctx.fillStyle = p.ink;
    ctx.lineWidth = 1;
    for (const s of [g.width, g.period]) {
      if (!s) continue;
      const y = Math.round(s.y) + 0.5;
      // An end far off the plot is drawn just past its side, where the clip hides it.
      const off = ARROW + 2;
      const a = Math.max(l.plotLeft - off, Math.round(s.x0) + 1);
      const b = Math.min(l.plotRight + off, Math.round(s.x1) - 1);
      if (b <= a) continue;
      ctx.beginPath();
      ctx.moveTo(a, y);
      ctx.lineTo(b, y);
      ctx.stroke();
      // Heads that point at the edges, where the span is wide enough to show them.
      if (s.x1 - s.x0 >= 2 * ARROW + 6) {
        ctx.beginPath();
        ctx.moveTo(a, y);
        ctx.lineTo(a + ARROW, y - 3);
        ctx.lineTo(a + ARROW, y + 3);
        ctx.closePath();
        ctx.moveTo(b, y);
        ctx.lineTo(b - ARROW, y - 3);
        ctx.lineTo(b - ARROW, y + 3);
        ctx.closePath();
        ctx.fill();
      }
    }
    ctx.font = g.font;
    ctx.textAlign = "center";
    for (const f of [g.width.figure, g.period?.figure]) {
      if (!f) continue;
      ctx.fillStyle = p.page;
      ctx.globalAlpha = FIGURE_ALPHA;
      ctx.fillRect(Math.round(f.x - f.w / 2), Math.round(f.y - FIGURE_BOX / 2), Math.round(f.w), FIGURE_BOX);
      ctx.globalAlpha = 1;
      ctx.fillStyle = p.ink;
      ctx.fillText(f.text, f.x, f.y + 4);
    }
    ctx.restore();
  }

  // Annotations, axis, marks -------------------------------------------------------------------

  /** Hair rules at note boundaries: every note in the inset, the emphasised one in a view. */
  #drawRules(lane: Annotation[], revealX: number): void {
    const l = this.layout!;
    const ctx = this.#ctx;
    const shown = this.config.noteRules ? lane : lane.filter((a) => a.id === this.focus || a.id === this.hoverNote);
    if (shown.length === 0) return;
    const last = l.lines.at(-1) ?? l.rows.at(-1);
    const bottom = last ? last.top + last.height : l.laneTop + l.laneHeight;
    const xs = new Set<number>();
    for (const a of shown) {
      xs.add(Math.round(this.xAt(a.start)));
      if (a.end !== null) xs.add(Math.round(this.xAt(a.end)));
    }
    ctx.strokeStyle = this.palette!.hair;
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (const x of xs) {
      if (x < l.plotLeft || x > l.plotRight || x > revealX) continue;
      ctx.moveTo(x + 0.5, l.laneTop + l.laneHeight);
      ctx.lineTo(x + 0.5, bottom);
    }
    ctx.stroke();
  }

  #drawLane(revealX: number): void {
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    // While a sweep plays, the notes draw on with the traces, each as far as the sweep has reached.
    ctx.save();
    if (revealX < Infinity) {
      ctx.beginPath();
      ctx.rect(0, l.laneTop, revealX, l.laneHeight);
      ctx.clip();
    }
    for (const n of this.notes) {
      if (n.left > revealX) continue;
      const y = l.laneTop + 2 + n.lane * LANE_ROW;
      const emphasised = n.id === this.focus;
      if (n.id === this.hoverNote) {
        ctx.fillStyle = p.wash;
        ctx.fillRect(n.left - 3, y, n.right - n.left + 6, LANE_ROW);
      }
      // An alias of a decoded item: pending, pale and dashed; missing, dashed in the attention ink.
      const look = this.#aliasNotes.get(n.id)?.look ?? "current";
      const ink = look === "missing" ? p.attention : emphasised ? p.ink : p.ink2;
      // Pending, as a provisional window's items; pending or missing, dashed as egui's markers.
      ctx.globalAlpha = look === "pending" ? PALE : 1;
      ctx.setLineDash(look === "current" ? [] : [...DASH]);
      ctx.strokeStyle = ink;
      ctx.lineWidth = 1;
      ctx.beginPath();
      const by = Math.round(y + LANE_ROW - 4) + 0.5;
      if (n.point) {
        ctx.moveTo(Math.round(n.x0) + 0.5, y + 3);
        ctx.lineTo(Math.round(n.x0) + 0.5, y + LANE_ROW);
      } else {
        const a = Math.round(n.x0) + 0.5;
        const b = Math.max(a, Math.round(n.x1) - 0.5);
        ctx.moveTo(a, by + 3);
        ctx.lineTo(a, by);
        ctx.lineTo(b, by);
        ctx.lineTo(b, by + 3);
      }
      ctx.stroke();
      ctx.setLineDash([]);
      if (n.label) {
        ctx.font = this.#font(this.config.labelPx, emphasised ? 600 : 400);
        ctx.fillStyle = ink;
        ctx.textAlign = "left";
        ctx.fillText(n.label, n.labelX, y + LANE_ROW - 7);
      }
      ctx.globalAlpha = 1;
    }
    ctx.restore();
    // In the first sub-lane, where a label sits after the start of its note.
    const say = this.laneSays();
    if (say !== null) {
      ctx.font = this.#font(this.config.labelPx, 400);
      ctx.fillStyle = p.ink2;
      ctx.textAlign = "left";
      ctx.fillText(say, l.plotLeft + 4, l.laneTop + 2 + LANE_ROW - 7);
    }
  }

  #drawAxis(): void {
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    const font = this.#font(AXIS_PX);
    const width = l.plotRight - l.plotLeft;
    const axis = timeAxis(this.view.start, this.view.end, width, this.info!.timebase, (s) => this.measure(s, font));
    // Its line and ticks are on the rows' side.
    const over = this.list !== null;
    const edge = (y: number, height: number) => (over ? l.axisTop + AXIS_HEIGHT - y - height : l.axisTop + y);
    const y = edge(0, 1) + 0.5;
    ctx.strokeStyle = p.hair;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(l.plotLeft, y);
    ctx.lineTo(l.plotRight, y);
    ctx.stroke();
    const sel = this.selection;
    const sx0 = sel ? Math.max(l.plotLeft, this.xAt(Math.min(sel.start, sel.end))) : 0;
    const sx1 = sel ? Math.min(l.plotRight, this.xAt(Math.max(sel.start, sel.end))) : 0;
    if (sel && sx1 > sx0) {
      // The selection: an ink bar along the axis, above the labels, which stay as they are.
      ctx.fillStyle = p.ink;
      ctx.fillRect(sx0, edge(0, SELECTION_BAR), Math.max(1, sx1 - sx0), SELECTION_BAR);
    }
    // Cursor flags sit in the axis band; a label they would cover is left out.
    const flags = this.#flags();
    const ticks = axis.ticks.filter((t) => {
      const x = l.plotLeft + t.x;
      return !flags.some((f) => x + t.width / 2 + 4 > f.x && x - t.width / 2 - 4 < f.x + f.w);
    });
    ctx.font = font;
    ctx.textAlign = "left";
    ctx.beginPath();
    for (const t of ticks) {
      const x = Math.round(l.plotLeft + t.x) + 0.5;
      ctx.moveTo(x, edge(0, 0));
      ctx.lineTo(x, edge(4, 0));
    }
    ctx.strokeStyle = p.ink2;
    ctx.stroke();
    ctx.fillStyle = p.ink2;
    for (const t of ticks) ctx.fillText(t.label, l.plotLeft + t.x - t.width / 2, l.axisTop + (over ? 14 : 16));
  }

  /** Where the cursor flags go: an ink fill with page text, in the axis band. */
  #flags(): Flag[] {
    return flagsOf(this, this.layout!, this.flagsOver ? null : this.#font(AXIS_PX, 600));
  }

  /** The cursor a press at (x, y) takes hold of (`heldAt`). */
  cursorAt(x: number, y: number, finger: boolean): "a" | "b" | null {
    return this.layout && heldAt(this, this.layout, this.#flags(), x, y, finger);
  }

  #drawMarks(): void {
    const l = this.layout!;
    const flags = this.config.axis && !this.flagsOver ? { flags: this.#flags(), font: this.#font(AXIS_PX, 600) } : null;
    // From the flags, wherever the axis is, across the rows.
    const [top, bottom] = this.list ? [l.axisTop + AXIS_HEIGHT - SELECTION_BAR, l.height] : [l.laneTop + l.laneHeight, this.config.axis ? l.axisTop : l.height];
    drawMarks(this.#ctx, this.palette!, this, l, top, bottom, flags, this.flagsOver ? l.axisTop : top);
  }
}

/** Channel `name`'s index in `info`; null where it has none. */
export function channelIndex(info: RecordingInfo, name: string): number | null {
  const i = info.channels.findIndex((c: Channel) => c.name === name);
  return i < 0 ? null : i;
}

export function channelIndices(info: RecordingInfo, names: readonly string[] | null): { indices: number[]; missing: string[] } {
  if (names === null) return { indices: info.channels.map((_, i) => i), missing: [] };
  const indices: number[] = [];
  const missing: string[] = [];
  for (const n of names) {
    const i = info.channels.findIndex((c: Channel) => c.name === n);
    if (i < 0) missing.push(n);
    else indices.push(i);
  }
  return { indices, missing };
}
