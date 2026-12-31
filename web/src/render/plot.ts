// The canvas renderer: an annotation lane, one row a channel, a decode's tracks under them, and a
// time axis, drawn at the device pixel ratio. It draws whatever data has arrived and asks for more;
// a fetch that completes schedules another frame.

import { covers, laneAnnotations, noteText, type Annotation, type Resolved } from "../annotations.ts";
import type { Palette } from "../palette.ts";
import { formatMarks, formatMarksLine, widestMark } from "../readouts.ts";
import { paintStretches, roleLook, type Look, type PaintSpan, type Role } from "../roles.ts";
import { clampRange, edgePlace, fitRange, markPlaces, rangeMarks, rounded, scaleLimits, type Marks, type ScaleLimits, type ValueRange } from "./scale.ts";
import { limits as overlayLimits, ranges as overlayRanges, resolutions as overlayResolutions, rows as overlayRows, swatchLength, traceColour, traceDash, wholes as overlayWholes, type Overlay } from "./overlay.ts";
import {
  axisPeriod,
  channelExtent,
  channelStart,
  knownSpans,
  named,
  rebased,
  RETRY_MS,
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
  digitalFromEdges,
  digitalFromLevels,
  HIGH,
  lineSamples,
  lineValues,
  LOW,
  NONE,
  type Grid,
} from "./columns.ts";
import { boxAt, DASH, drawTracks, LANE_PX, PALE, sameKey, stacked, trackGutter, trackHeight, NOTHING_DECODED, type Box, type Decoded, type DecodedPaint, type Picked, type TrackPlace, type TrackRow } from "./decoded.ts";
import { onPaper, reducedMotion } from "../face.ts";
import { LONGEST_SIDE, canvasRatio, clear, onColours, tallestCanvas } from "./canvas.ts";
import { Names, type Name } from "./names.ts";
import { elide, fitName } from "./fit.ts";
import { drawHeld, inOneSheet } from "./strips.ts";
import { grown, GROWS_TO } from "./heights.ts";
import type { Columns } from "../decode/protocol.ts";
import { inOneLane, layoutNotes, type NoteIn, type NoteOut } from "./notes.ts";
import { LENGTH_LETTERS, LENGTH_LINE, LENGTHS_PX, WIDEST_LENGTH, drawLengths, lengthsLine, type DotsAsk, type LengthRow } from "./lengths.ts";
import { readFailed } from "../insist.ts";
import type { Placing } from "../shaped-source.ts";
import { NAME_PX, TRACE_PX, drawNames, keyWidth, linesIn, nameEnd, nameMiddle, NAME_X, placed, type KeyPart, type ListLine, type RowList, type Sized } from "./listed.ts";
import { AXIS_HEIGHT, drawMarks, flagsOf, heldAt, washMarked, type Flag } from "./marks.ts";
import { drawTrace, lostIn, shadeLost, type Stretch, type TraceFrame, type TraceLook } from "./row-trace.ts";
import { EDGES_AT_MOST, shareOf, Track, type Tile } from "./track.ts";
import { type Marked, of, tr, trMark } from "../tr.ts";

/** Added to a role's name where a decode's paint from a provisional window gives it. */
const PROVISIONAL = "\u0001provisional";
/** What `bitPx` is kept by among a font's text widths. */
const BIT = "\u0001bit";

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
/** How far into the axis band the marks' rules reach, clear of its labels. */
const RULES_IN = 4;
const RIGHT_PAD = 10;
/** Between the last channel row and a decode's first track. */
const TRACKS_GAP = 4;
/** An overlaid row's key: a swatch at least this long, in CSS pixels, then the channel's name. */
export const KEY_SWATCH = 18;
/** Between a key's or a mark's swatch and its text, and between an overlaid row's key and its
 * marks, in CSS pixels. */
const KEY_GAP = 4;
/** Beside a row of several: from a swatch to its trace's name, and what takes a trace out of the row. */
const SWATCH_GAP = 7;
const SPLIT_PX = 22;
const MARKS_GAP = 10;
/** What the row of a channel this version can't read says. */
export const UNAVAILABLE = trMark("unavailable to this version");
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
/** How long the view stays as it is before the traces far off screen are drawn too. */
const REST_MS = 400;

/** A failed read as the reader meets it: data that did not load. The name stays, for a page to tell the cause. */
function notLoaded(e: unknown): Error {
  const out = named(e instanceof Error ? e.name : "Error", tr("Data did not load: {why}", { why: e instanceof Error ? e.message : String(e) }));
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
  /** The row of how long each pulse of `channel` lasts. */
  | { readonly area: "lengths"; readonly channel: number }
  | { readonly area: "axis" }
  | { readonly area: "none" };

/** The aliases of decoded items among the annotations, by id: the anchor their lane and label sit
 * at in every state, and how they look. */
export type AliasNotes = ReadonlyMap<string, { readonly anchor: number; readonly look: "current" | "pending" | "missing" }>;

/** What a channel's trace is painted with, beside the sidecar's paint (`Plot#stretches`). */
export interface PaintOver {
  readonly paint: readonly DecodedPaint[];
  /** The device pixel a tick is drawn at. */
  pxAt(tick: number): number;
  readonly own?: TraceLook | null;
  readonly counted?: boolean;
}

/** Whether some of a row lies in this stretch of the canvas. */
const isNear = (r: Row, [top, foot]: readonly [number, number]): boolean => r.top < foot && r.top + r.height > top;

/** What a plot tells the element it draws for. */
export interface PlotHost {
  onDraw(): void;
  /** Where what is on screen begins and ends, from the canvas's top down. Without it every frame draws
   * every row. */
  sight?(): readonly [top: number, foot: number];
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
  #ctx: CanvasRenderingContext2D;
  readonly config: PlotConfig;
  readonly #host: PlotHost;
  #info: RecordingInfo | null = null;
  #tracks: readonly Track[] = [];
  #laidOut: readonly Track[] = [];
  /** What the channels are called. */
  readonly names = new Names();
  #annotations: Resolved | null = null;
  #aliasNotes: AliasNotes = new Map();
  /** A note as it is being written, which stands in the lane before any other, and the annotations
   * it stands for, which aren't drawn. */
  draft: { readonly note: Annotation; readonly instead: readonly string[]; readonly role: Role | null } | null = null;
  /** The annotation lane shows even with nothing in it, as while a page edits the annotations. */
  keepLane = false;
  /** The lane has no more lines than its notes need where they lie closest, two at most, and none
   * without a note: as in a view for reading. */
  snug = false;
  /** On a phone the rows need the room: two lines of notes at most. */
  scant = false;
  /** The least height of a row whose name stands beside it to be pressed: a finger's. */
  least = 0;
  /** What the lane's lines were last counted for, and how many that gave. */
  #counted: { readonly of: readonly unknown[]; readonly lines: number } = { of: [], lines: 0 };
  /** The view's rows, in the order they stand, with the axis and the lane over them. Null draws
   * the channels, the tracks under them and the axis last, as an inset has them. */
  list: RowList | null = null;
  /** What the rows of how long each pulse lasts have to draw, by channel, and the heights the reader gave
   * them. */
  lengths: ReadonlyMap<number, LengthRow> = new Map();
  readonly lengthHeights = new Map<number, number>();
  /** The height of the form that makes a digital channel, which draws its row itself. */
  levelsHeight = 0;
  /** The room each row's reading takes in the names column, by the row's id (`rowId`). */
  readings: ReadonlyMap<string, number> = new Map();
  /** The rows drawn with their key under their name, by id: what else stands by the name goes up
   * with it. */
  keyed: ReadonlySet<string> = new Set();
  /** Said in a kept lane where no annotation falls on a shown channel, anywhere in the recording.
   * Null while the annotations are read, or where the sidecar failed and the notice speaks. */
  emptyLane: Marked | null = null;
  /** Whether an annotation falls on a shown channel, for these annotations and these channels. */
  #onShown: { annotations: Resolved | null; channels: string; on: boolean } | null = null;
  /** CSS pixels kept at the names column's left for the view's move grips, while it shapes. */
  grip = 0;
  /** Rows' kept spans, by channel index, in the plot's ticks: the trace outside one fades, as the
   * part a trim leaves out. */
  readonly kept = new Map<number, { readonly from: number; readonly to: number }>();
  /** The channels whose names the page writes itself over the names column, by index, and those drawn
   * pale, as a capture's that aren't taken are. */
  given: ReadonlySet<number> = new Set();
  pale: ReadonlySet<number> = new Set();
  /** The height of a group's head band, and whether the page fills it in. */
  headHeight = HEAD_PX;
  headsGiven = false;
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
  /** The rows as last drawn, while only what lies under or over them changes (`mark`); null until a frame
   * of those needs them. */
  #still: HTMLCanvasElement | null = null;
  /** The stretch of the canvas that the last frame drew the traces of, where that left some out: they are
   * drawn once the view rests. */
  #near: readonly [top: number, foot: number] | null = null;
  #rest: ReturnType<typeof setTimeout> | undefined;
  /** What the rows show may have changed since they were drawn. */
  #stale = true;
  cursors: { readonly a: number | null; readonly b: number | null } = { a: null, b: null };
  /** The view stands flags of its own over the axis, so the cursors' rules start at its top, and only
   * a picture has flags drawn. */
  flagsOver = false;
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
  /** The item selected. The view outlines it with an element over the plot, so that a step from one
   * to the next draws no plot; a picture has the outline in it. */
  selectedItem: Picked | null = null;
  #outlines = false;
  /** The boxes the tracks drew last. */
  #boxes: Box[] = [];
  /** Row heights the reader set, by channel index; the others take the config's. */
  readonly heights = new Map<number, number>();
  /** Overlaid rows' heights the reader set, by the overlay's first channel: whichever of its channels a
   * view shows, the row keeps it. */
  readonly overlayHeights = new Map<number, number>();

  /** Whose scale stands at the right of an overlaid row with one for each trace, by the overlay's first
   * channel; the second's where none is given. The first trace's stands beside the row. */
  readonly scaledRight = new Map<number, number>();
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
    this.#info = this.names.info = info;
    // The rows this replaces may still be reading. What they find, or fail to, is not about these.
    const tracks: Track[] = channels.map(
      (i) =>
        new Track(
          // A row makes a read that failed again itself, as it is redrawn.
          source.plain ?? source,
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
            // Nothing else may move, and a redraw is what asks again.
            if (readFailed(e)) setTimeout(() => this.tracks === tracks && this.invalidate(), RETRY_MS);
          },
        ),
    );
    this.#tracks = tracks;
    this.#figured.clear();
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
  laneNotes(): readonly Annotation[] {
    const r = this.annotations;
    if (!r) return [];
    const lane = laneAnnotations(r, new Set(this.tracks.map((t) => t.channel.name)), this.laneFilter);
    return this.#withDraft(lane, (a, note) => a.start > note.start);
  }

  /** `list` with the note being written before the first that is `after` it. */
  #withDraft(list: readonly Annotation[], after: (a: Annotation, note: Annotation) => boolean): readonly Annotation[] {
    const d = this.draft;
    if (!d) return list;
    const rest = list.filter((a) => !d.instead.includes(a.id));
    const at = rest.findIndex((a) => after(a, d.note));
    rest.splice(at < 0 ? rest.length : at, 0, d.note);
    return rest;
  }

  /** The lane's notes as it lays them out: each annotation's text (`noteText`), an alias of a
   * decoded item at its anchor. */
  noteIns(lane: readonly Annotation[]): NoteIn[] {
    return lane.map((a) => ({ id: a.id, start: a.start, end: a.end, label: noteText(a) || null, at: this.#aliasNotes.get(a.id)?.anchor, first: a === this.draft?.note }));
  }

  /** What the lane says for itself: `emptyLane` where no annotation, drawn in the lane or painting
   * a row, falls on a shown channel, nor one is being written; else nothing. */
  laneSays(): string | null {
    const say = this.emptyLane === null ? null : of(this.emptyLane);
    const l = this.layout;
    if (say === null || this.draft !== null || !l || l.laneHeight === 0) return null;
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

  /** What analog channel `index` is drawn on in its row, zoomed or not; undefined where the plot has
   * no row of it, or not its values yet. */
  scaleOf(index: number): ValueRange | undefined {
    const t = this.tracks.find((t) => t.index === index);
    return t && this.#rowRange(t);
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
  traceLook(o: Overlay, place: number): TraceLook {
    const p = this.palette;
    const t = o.traces[place];
    return {
      colour: p ? traceColour(p, t.series ? p.seriesColour(t.series) : null, t.colour, place) : "",
      dash: traceDash(t.dash, place, (name) => p?.dashToken(name) ?? null),
    };
  }

  /** What row `r` is called: its channel's name, or its overlay's label. */
  rowName(r: Row): Name {
    return this.#nameOf(r.track, r.overlay);
  }

  #nameOf(track: Track, o: OverlayRow | Planned["overlay"]): Name {
    if (!o) return this.names.of(track.channel.name);
    const by = (is: keyof Name) => this.#overlayLabel(o, is);
    return { shown: by("shown"), whole: by("whole") };
  }

  /** An overlaid row's label: its own, else its shown traces' channel names joined by " / ". */
  #overlayLabel(o: OverlayRow | NonNullable<Planned["overlay"]>, is: keyof Name = "shown"): string {
    const own = this.overlays[o.index].label;
    return own ?? o.traces.map((t) => this.names.of(t.track.channel.name)[is]).join(" / ");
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

  /** What overlay `index` is known by while its channels come and go: the first of them. */
  overlayKey(index: number): number {
    return this.overlays[index].traces[0].channel;
  }

  /** Whether an overlaid row has its traces' names beside it, a line each. */
  get #lined(): boolean {
    return this.list !== null && this.list.band === 0;
  }

  /** Whether each row's name stands in a line over it, with its scale's figures at the line's right. */
  get #titled(): boolean {
    return this.list !== null && this.list.band > 0;
  }

  /** The lines beside overlaid row `r`, down from its top: its label's, where it has one of its own,
   * and each trace's. */
  traceLines(r: Row): { readonly label: number | null; readonly traces: readonly number[] } | null {
    if (!r.overlay || !this.#lined) return null;
    const own = r.overlay.overlay.label !== null;
    const all = linesIn(r.height, r.overlay.traces.length + (own ? 1 : 0));
    return own ? { label: all[0], traces: all.slice(1) } : { label: null, traces: all };
  }

  /** The trace of overlaid row `r` whose scale stands at the row's right: none where they share one. */
  traceRight(r: Row): number | null {
    const o = r.overlay;
    if (!o || o.overlay.scale === "shared" || !this.#lined) return null;
    const at = o.traces.findIndex((t) => t.track.index === this.scaledRight.get(this.overlayKey(o.index)));
    return at > 0 ? at : 1;
  }

  /** The names of overlaid row `r`'s traces beside it: where they begin, after the widest swatch, and
   * where they end, short of what takes one out of the row. */
  traceNames(r: Row): { readonly from: number; readonly to: number } {
    const { overlay, traces } = r.overlay!;
    const widest = Math.max(...traces.map((t) => swatchLength(this.traceLook(overlay, t.place).dash, this.palette?.lineWeight ?? 1.5, KEY_SWATCH)));
    return { from: NAME_X + widest + SWATCH_GAP, to: nameEnd(r.line!, this.list!, this.layout!.width, this.scaleWidth(r) + 4) - SPLIT_PX };
  }

  /** An overlaid row's least height, so its names column's lines don't meet: the label and the key,
   * a line a trace, and its marks, a line each under a shared scale, two a trace under each its own,
   * stacked at its top and bottom. */
  #overlayLeast(o: { readonly index: number; readonly traces: readonly unknown[] }, shared: boolean): number {
    const n = o.traces.length;
    if (this.#lined) return (n + (this.overlays[o.index].label === null ? 0 : 1)) * TRACE_PX + 4;
    if (this.#titled) return 0;
    const key = (n + 1) * (this.config.labelPx + 3);
    const marks = (shared ? 2 : 2 * n) * (AXIS_PX + 2);
    return Math.ceil(Math.max(key, marks) + 12);
  }

  /** The height the reader set for a row, if they did. */
  #own(plan: Planned): number | undefined {
    return plan.overlay ? this.overlayHeights.get(this.overlayKey(plan.overlay.index)) : this.heights.get(plan.track.index);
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
    if (this.#headed(plans, i)) return this.headHeight;
    return i > 0 && plans[i].track.channel.kind === "analog" ? 8 : 0;
  }

  #laneHeight(width: number): number {
    const lines = this.#laneLines(width);
    return lines > 0 ? lines * LANE_ROW + 4 : 0;
  }

  /** The lines of the notes' lane in a plot `width` wide: the same for every window, so it moves no
   * row. */
  #laneLines(width: number): number {
    const { lanes } = this.config;
    const notes = this.laneNotes();
    if (!this.snug || lanes === 0) return this.keepLane || notes.length > 0 ? (this.scant ? Math.min(lanes, 2) : lanes) : 0;
    // More may lie anywhere until every one is read.
    if (this.annotations?.partial) return 2;
    if (notes.length === 0) return this.keepLane ? 1 : 0;
    const of = [this.annotations, this.#aliasNotes, this.tracks, width];
    if (of.some((v, i) => v !== this.#counted.of[i])) {
      const per = (this.info?.length ?? 1) / width;
      const ins = this.noteIns(notes);
      // Points lie closest with the whole recording in sight, and spans that overlap may be too short
      // to show it there.
      const one = [per, 1].every((ticks) => inOneLane(ins, (t) => t / ticks, -Infinity, Infinity));
      this.#counted = { of, lines: one ? 1 : 2 };
    }
    return this.#counted.lines;
  }

  /** The lane, the rows at their own heights and the axis: what the plot stacks, with no height given. */
  #stack(plans: readonly Planned[]): { laneHeight: number; top: number; natural: number[]; fixed: number } {
    const laneHeight = this.#laneHeight(0);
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
    const laneHeight = this.#laneHeight(width - RIGHT_PAD - list.column);
    const rowsTop = laneTop + laneHeight + 2;
    const overlapping = new Set(list.rows.flatMap(({ row, place }) => (row.kind === "decoder" && place!.lanes > 1 ? [row.analysis] : [])));
    const pressed = list.band === 0 ? this.least : 0;
    const sized = (row: ListLine["row"]): Sized => {
      const own = ownSize(row);
      return own.height >= pressed || row.kind === "track" || row.kind === "bits" ? own : { ...own, height: pressed };
    };
    const ownSize = (row: ListLine["row"]): Sized => {
      if (row.kind === "lengths") return { height: this.lengthHeights.get(row.of) ?? LENGTHS_PX, most: 0 };
      if (row.kind === "levels") return { height: this.levelsHeight, most: 0 };
      if (row.kind === "decoder") return { height: overlapping.has(row.analysis) ? OVERLAPPING_PX : DECODER_PX, most: DECODER_MOST };
      const plan = "channel" in row ? plans.get(row.channel) : undefined;
      if (!plan) return { height: LANE_PX, most: 0 };
      // One the reader set stays as it is.
      return { height: this.#height(plan), most: this.#own(plan) === undefined ? GROWS_TO[plan.track.channel.kind] : 0 };
    };
    // The layout ends a pixel under its last row.
    const room = height === null ? null : Math.min(height, tallest) - rowsTop - 1;
    const { lines, heads: tops } = placed(list, rowsTop, room, tallest, sized, this.headHeight);
    const heads = Array.from(tops, ([of, top]): Head => ({ ...list.heads.get(of)!, top, height: this.headHeight }));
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
    const foot = [...lines, ...heads].reduce((y, l) => Math.max(y, l.top + l.height), rowsTop);
    this.#slides(lines);
    return {
      width,
      height: Math.ceil(foot) + 1,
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
      if (!this.#inFrame) this.#drawFrame(false);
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

  /** The ticks from and to which the pixel under the plot's `x` draws. */
  pixelAt(x: number): [number, number] {
    const left = this.layout!.plotLeft;
    const col = Math.floor(x - left) + left;
    return [this.tickAt(col), this.tickAt(col + 1)];
  }

  /** The box the tracks drew last for `item`, where they drew one. */
  boxOf(item: Picked): Box | null {
    return this.#boxes.find((b) => b.analysis === item.analysis && sameKey(b.key, item.key)) ?? null;
  }

  /** The line that stands for `item` where its track draws counts, not boxes: where it starts, two
   * pixels wide. Null where the window doesn't show it, or its track draws boxes. */
  countedAt(item: Picked): { readonly x: number; readonly y: number; readonly width: number; readonly height: number; readonly open: boolean } | null {
    const l = this.layout;
    const place = l?.decoded.find((t) => t.analysis === item.analysis)?.places[0];
    const x = l ? this.xAt(item.start) : 0;
    if (!l || !place || !this.decoded.answers[item.analysis]?.lane.density || x < l.plotLeft || x > l.plotRight) return null;
    return { x: Math.round(x) - 1, y: place.top, width: 2, height: Math.min(place.height, LANE_PX), open: false };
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
    if (line?.row.kind === "lengths") return { area: "lengths", channel: line.row.of };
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

  /** The most the figures of each row's scale have taken in the line over it, by the row's id: a scale that
   * follows the window doesn't move what stands beside them. */
  readonly #figured = new Map<string, number>();

  /** Row `r`'s scale as the line over it says it; none where its traces have one each, which stand after
   * their names. */
  #scaleLine(r: Row): string {
    const c = r.track.channel;
    const m = r.range?.marks;
    return !m || c.kind !== "analog" || (r.overlay && r.overlay.overlay.scale !== "shared") ? "" : formatMarksLine(m.top, m.bottom, m.place, c.unit);
  }

  /** The width row `r`'s scale labels can take, whatever range they give. */
  scaleWidth(r: Row): number {
    if (this.#titled) {
      const { id } = r.line!;
      const wide = Math.max(this.#figured.get(id) ?? 0, Math.ceil(this.measure(this.#scaleLine(r), this.#font(AXIS_PX))));
      this.#figured.set(id, wide);
      return wide;
    }
    // Beside a row of several, the first's stands alone.
    const traces = (!this.#lined && r.overlay?.traces) || [{ track: r.track, place: null }];
    const analog = traces.flatMap(({ track: { channel }, place }) => (channel.kind === "analog" ? [{ unit: channel.unit, place }] : []));
    const labels = Math.max(0, ...analog.map(({ unit }) => this.measure(widestMark(unit), this.#font(AXIS_PX))));
    const own = r.overlay && !this.#lined && r.overlay.overlay.scale !== "shared" ? r.overlay.overlay : null;
    const swatches = own ? analog.map(({ place }) => swatchLength(this.traceLook(own, place!).dash, this.palette!.lineWeight, KEY_SWATCH) + KEY_GAP) : [0];
    return Math.ceil(labels + Math.max(0, ...swatches));
  }

  /** The room `line`'s scale takes at the right of its name, that of row `r` where it is one's. */
  scaled({ id, row }: ListLine, r = this.layout?.rows.find((r) => r.line!.id === id)): number {
    // In the line over the row they stand beside the reading, not over it.
    const gap = this.#titled ? MARKS_GAP : 4;
    const wide = (text: string) => this.measure(text, this.#font(AXIS_PX)) + gap;
    if (row.kind === "lengths") return wide(this.#titled ? tr("{first} to {second}", { first: WIDEST_LENGTH, second: WIDEST_LENGTH }) : WIDEST_LENGTH);
    const scale = r?.range ? this.scaleWidth(r) : 0;
    return scale === 0 ? 0 : scale + gap;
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

  /** How wide `line` draws its name: over a row that several traces share, each of theirs. */
  lineWidth(line: ListLine): number {
    const o = this.#lined ? undefined : this.layout?.rows.find((r) => r.line === line)?.overlay;
    return o?.overlay.label === null ? keyWidth(this.#keyOf(o), (name) => this.nameWidth(name), (says) => this.measure(says, this.#font(AXIS_PX))) : this.nameWidth(line.name);
  }

  /** The channel that stands for the row `channel` is drawn in: an overlaid row's first. */
  rowHolding(channel: number): number {
    const p = this.#planned().find((p) => p.overlay?.traces.some((t) => t.track.index === channel));
    return p?.track.index ?? channel;
  }

  /** The channels that have a row, in the tracks' order, each with what the row is called: an overlaid
   * row's is its first trace's, under the row's label. */
  rowChannels(): Map<number, Name> {
    return new Map(this.#planned().map((p) => [p.track.index, this.#nameOf(p.track, p.overlay)]));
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

  /** The name channel `c` shows under: the page's for it, else its recorded one, without the scopes that
   * all share. */
  shownName(c: { readonly name: string }): string {
    return this.names.of(c.name).shown;
  }

  /** Channel `c`'s whole name, for a screen reader and what is copied. */
  wholeName(c: { readonly name: string }): string {
    return this.names.of(c.name).whole;
  }

  invalidate(): void {
    this.#stale = true;
    // The first change before a frame sends its reads now, not at the frame; the frame's draw asks
    // again for where the view has gone since.
    if (!this.#frame) this.#need();
    this.#ask();
  }

  /** Draws again for what lies under or over the rows alone: a cursor, the row or the note under the
   * pointer, a reading. The rows stay as they are drawn, so what changes them calls `invalidate`. */
  mark(): void {
    this.#ask();
  }

  #ask(): void {
    this.#frame ||= requestAnimationFrame(() => {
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
      this.#drawFrame(!this.#stale);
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
    return this.#pictured(() => this.drawNow(), colours);
  }

  /** `picture` for a sheet of paper: laid out `width` wide, narrower than the screen's, with the names of
   * `list` in the colours of `palette`, and its rows as tall as they are by themselves. It has a column for
   * each of the screen's, so that all it draws is here already: a page about to be printed can't wait. */
  sheet(width: number, list: RowList, palette: Palette, colours: readonly string[]): HTMLCanvasElement | null {
    const { layout, canvas, columns, list: own, palette: worn } = this;
    if (!layout || !this.info || this.#held) return null;
    const [dpr, wide, high] = [this.#dpr, canvas.width, canvas.height];
    Object.assign(this, { list, palette });
    const l = this.#listed(list, width, null);
    [this.#layout, this.#dpr] = [l, canvasRatio(width, l.height, columns / (l.plotRight - l.plotLeft))];
    Object.assign(canvas, { width: Math.round(width * this.#dpr), height: Math.round(l.height * this.#dpr) });
    try {
      return this.#pictured(() => this.#draw(l, palette), colours);
    } finally {
      Object.assign(this, { list: own, palette: worn });
      [this.#layout, this.#dpr] = [layout, dpr];
      Object.assign(canvas, { width: wide, height: high });
      this.drawNow();
    }
  }

  #pictured(draw: () => void, colours: readonly string[]): HTMLCanvasElement {
    const { hoverRow, hoverNote, pulseMark, readings, keyed, flagsOver } = this;
    Object.assign(this, { hoverRow: null, hoverNote: null, pulseMark: null, readings: new Map(), flagsOver: false });
    this.#outlines = true;
    this.#near = null;
    draw();
    const l = this.layout;
    const bare = l && l.laneHeight > 0 && this.#notes.length === 0 ? [l.laneTop, l.laneTop + l.laneHeight] : [0, 0];
    const picture = onColours(this.canvas, colours, Math.round(this.grip * this.#dpr), bare.map((y) => Math.round(y * this.#dpr)));
    Object.assign(this, { hoverRow, hoverNote, pulseMark, readings, keyed, flagsOver });
    this.#outlines = false;
    draw();
    return picture;
  }

  drawNow(): void {
    this.#drawFrame(false, true);
  }

  /** The page scrolled: draws the traces that come near what is on screen. */
  scrolled(): void {
    if (!this.#near) return;
    const [top, foot] = this.#host.sight!();
    const half = (foot - top) / 2;
    if (top - half < this.#near[0] || foot + half > this.#near[1]) this.invalidate();
  }

  /** The stretch to draw the traces of: what is on screen and as much again above and below it. Null for
   * all of them. */
  #nearby(l: Layout): readonly [top: number, foot: number] | null {
    if (!this.#host.sight) return null;
    const [top, foot] = this.#host.sight();
    const near = [2 * top - foot, 2 * foot - top] as const;
    return l.rows.every((r) => isNear(r, near)) ? null : near;
  }

  /** With `still`, the rows as they were last drawn, and with `whole` those far off screen too. */
  #drawFrame(still: boolean, whole = false): void {
    const l = this.layout;
    const p = this.palette;
    if (!l || !p || !this.info) return;
    if (this.#held) {
      // A slow base still says so.
      this.#watchStall();
      return;
    }
    const began = performance.now();
    this.#stale = false;
    this.#eased();
    this.#layout = this.#sliding();
    if (!still) {
      this.#still = null;
      clearTimeout(this.#rest);
      this.#near = whole ? null : this.#nearby(this.#layout);
      if (this.#near) this.#rest = setTimeout(() => this.drawNow(), REST_MS);
    }
    try {
      this.#draw(this.#layout, p, still);
    } finally {
      this.#layout = l;
    }
    if (!still) this.#drawn = [performance.now() - began, this.#drawn[0], this.#drawn[1]];

    this.#host.onDraw();
    this.#watchStall();
    if (this.#settledWaiters.length > 0 && this.settled) {
      if (this.#near) return this.drawNow();
      const waiters = this.#settledWaiters;
      this.#settledWaiters = [];
      for (const w of waiters) w();
    }
  }

  #draw(l: Layout, p: Palette, still = false): void {
    const ctx = this.#ctx;
    const dpr = this.#dpr;
    // A picture gets its ground once it is drawn.
    clear(ctx, !this.#outlines);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.textBaseline = "alphabetic";

    const ncols = Math.max(1, Math.round((l.plotRight - l.plotLeft) * dpr));
    const grid: Grid = { x0: this.view.start, per: (this.view.end - this.view.start) / ncols, count: ncols };
    this.#need();

    const revealX = this.reveal ?? Infinity;
    const lane = this.laneNotes();
    const noteIns = this.noteIns(lane);
    const noteFont = this.#font(this.config.labelPx);
    this.#notes = l.laneHeight > 0
      ? layoutNotes(noteIns, (t) => this.xAt(t), l.plotLeft, l.plotRight, Math.floor(l.laneHeight / LANE_ROW), (s) => this.measure(s, noteFont))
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

    washMarked(this.#ctx, this.palette!, this, this.layout!, this.#marksReach());
    this.#drawRules(lane, revealX);

    // Before the rows, whose paint leaves out what it drops.
    if (this.decoded.kept && this.trackSource) this.decoded = { ...this.decoded, ...this.trackSource.prune(this.view) };
    // Rows, each group's under its head.
    this.#drawHeads();
    if (this.list) this.#drawNames(this.list, l);
    // A row drawn pale takes some of the ground with it, one with no list has its name in it, and paper takes
    // them as shapes.
    if (still && this.list && this.pale.size === 0 && !onPaper()) this.#drawStill(() => this.#drawRows(l, p, grid, revealX));
    else this.#drawRows(l, p, grid, revealX);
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

  /** Draws the rows once with `rows` on a canvas of their own, and from there until they are drawn again. */
  #drawStill(rows: () => void): void {
    const ctx = this.#ctx;
    const { width, height } = this.canvas;
    if (!this.#still) {
      this.#still = Object.assign(document.createElement("canvas"), { width, height });
      this.#ctx = this.#still.getContext("2d")!;
      this.#ctx.setTransform(this.#dpr, 0, 0, this.#dpr, 0, 0);
      this.#ctx.textBaseline = "alphabetic";
      try {
        rows();
      } finally {
        this.#ctx = ctx;
      }
    }
    ctx.save();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.drawImage(this.#still, 0, 0);
    ctx.restore();
  }

  /** Every row's traces, the lengths under them and the tracks. */
  #drawRows(l: Layout, p: Palette, grid: Grid, revealX: number): void {
    const ctx = this.#ctx;
    const near = this.#near;
    const rows = near ? l.rows.filter((r) => isNear(r, near)) : l.rows;
    inOneSheet(ctx, () => rows.forEach((r) => {
      this.#drawRow(r, grid, revealX);
      if (!this.pale.has(r.track.index)) return;
      drawHeld(ctx);
      // Thinned, whatever ground the canvas lies on.
      ctx.globalCompositeOperation = "destination-out";
      ctx.globalAlpha = 0.6;
      ctx.fillStyle = p.ink;
      ctx.fillRect(l.plotLeft, r.top, l.plotRight - l.plotLeft, r.height - 1);
      ctx.globalAlpha = 1;
      ctx.globalCompositeOperation = "source-over";
    }));
    for (const line of l.lines) if (line.row.kind === "lengths") this.#drawLengths(line, line.row.of);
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
            dpr: this.#dpr,
            view: this.view,
            timebase: this.info!.timebase,
            xAt: (t) => l.plotLeft + (t - start) / per,
            measure: (text, font) => this.measure(text, font),
            font: (px, weight, family) => this.#font(px, weight, family),
            labelPx: this.config.labelPx,
            openMark: this.config.openMark,
            roleColour: (name) => this.lookOf(name)?.colour ?? null,
            selected: this.#outlines ? this.selectedItem : null,
          })
        : [];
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
    for (const h of this.headsGiven ? [] : l.heads) {
      const base = h.top + h.height / 2 + 4;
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
    this.keyed = drawNames({
      ctx: this.#ctx,
      palette: p,
      list,
      lines: l.lines,
      width: l.width,
      measure: (text, font) => this.measure(text, font),
      font: (px, weight) => this.#font(px, weight),
      readings: this.readings,
      scale: (line) => this.scaled(line, rowOf.get(line.id)),
      key: ({ id }) => {
        const r = rowOf.get(id);
        if (r && this.given.has(r.track.index)) return [];
        if (r?.overlay) return this.#keyOf(r.overlay);
        return r ? this.#drivers(r.track.channel.name) : [];
      },
      named: ({ id }) => {
        const r = rowOf.get(id);
        return !!r && (this.given.has(r.track.index) || (list.band === 0 && !!r.overlay));
      },
      keyed: ({ id }) => rowOf.get(id)?.overlay?.overlay.label === null,
    });
  }

  /** Overlaid row `o`'s traces by name, each in its look, and where each has a scale of its own and a line
   * stands over the row, with that. */
  #keyOf({ overlay, traces }: OverlayRow): KeyPart[] {
    const says = this.#titled && overlay.scale !== "shared";
    return traces.map(({ track: { channel: c }, place, range }) => {
      const m = says && c.kind === "analog" ? range?.marks : null;
      return { name: this.shownName(c), ...this.traceLook(overlay, place), weight: this.palette?.lineWeight ?? 1.5, ...(m && c.kind === "analog" && { says: formatMarksLine(m.top, m.bottom, m.place, c.unit) }) };
    });
  }

  /** Who drives `channel`, each in the look its paint has: as the sidecar's annotations say, and as a
   * decode has shown. Once one has, it stays, so the names after it hold their places. */
  #drivers(channel: string): { name: string; label: string; colour: string; dash: readonly number[] | null; weight: number }[] {
    const { specs, paint } = this.decoded;
    if (this.#painted.specs !== specs) this.#painted = { specs, by: new Map() };
    let names = this.#painted.by.get(channel);
    if (!names) this.#painted.by.set(channel, (names = new Set()));
    for (const { roles, spans } of paint.get(channel) ?? []) {
      for (const span of spans) for (let i = 0; i < span.length; i += 3) if (roles[span[i]] !== undefined) names.add(roles[span[i]]);
    }
    const noted = this.#painters(channel);
    if (names.size + noted.size === 0) return [];
    const parts = this.#rolesWithDecoded().flatMap(({ name, label }) => {
      const look = names.has(name) || noted.has(name) ? this.lookOf(name) : null;
      return look ? [{ name, label, colour: look.colour, dash: look.dash, weight: this.palette!.lineWeight + look.weight }] : [];
    });
    // Roles that draw alike have nothing to tell apart.
    const looks = new Set(parts.map((k) => `${k.colour} ${k.weight} ${k.dash?.join(" ")}`));
    return parts.length > 1 && looks.size === 1 ? [] : parts;
  }

  /** The roles the annotations paint `channel` with. */
  #painters(channel: string): ReadonlySet<string> {
    const list = this.annotations?.list ?? [];
    if (this.#noted.list !== list) this.#noted = { list, by: new Map() };
    let names = this.#noted.by.get(channel);
    if (!names) this.#noted.by.set(channel, (names = new Set(list.flatMap((a) => (a.paint !== null && a.end !== null && covers(a, channel) ? [a.paint] : [])))));
    return names;
  }

  /** What `#painters` last gave, and the annotations it gave it for. */
  #noted: { list: readonly Annotation[]; by: Map<string, ReadonlySet<string>> } = { list: [], by: new Map() };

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
    const nameFont = this.#font(this.config.labelPx, 500);
    ctx.font = nameFont;
    ctx.textAlign = "left";
    if (!this.list) {
      ctx.fillStyle = this.hoverRow !== null && l.rows[this.hoverRow] === r ? p.ink : p.ink2;
      const room = l.plotLeft - 10 - this.grip;
      const name = fitName(this.shownName(c), room, (s) => this.measure(s, nameFont));
      if (name) ctx.fillText(name, 6 + this.grip, r.top + r.height / 2 + 4, room);
    }
    if (r.range && c.kind === "analog") {
      if (r.range.marks) this.#drawScaleMarks(r, r.range, r.range.marks, c.unit);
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
      ctx.fillText(of(UNAVAILABLE), l.plotLeft + 6, r.top + r.height / 2 + 4, l.plotRight - l.plotLeft - 12);
      return;
    }
    this.#drawTrace(r, r.track, r.range, null, grid, revealX);
  }

  /** What the dots of `line`, a row of how long each pulse lasts, are asked for by: `window`, else where
   * the view is going. */
  dotsAsk(line: ListLine, { start, end } = this.target): DotsAsk {
    const l = this.layout!;
    const [from, to] = [Math.floor(start), Math.ceil(end)];
    const font = this.#font(AXIS_PX, 400, this.palette?.fontFigures);
    return {
      start: from,
      end: to,
      wide: ((to - from) * (l.plotRight - l.plotLeft)) / (end - start),
      tall: line.height - (this.list?.band ?? 0),
      ratio: this.#dpr,
      high: LENGTH_LINE,
      letters: LENGTH_LETTERS,
      widths: Float64Array.from(LENGTH_LETTERS, (c) => this.measure(c, font)),
    };
  }

  #drawLengths(line: ListLine, channel: number): void {
    const l = this.layout!;
    const band = this.list!.band;
    drawLengths({
      ctx: this.#ctx,
      palette: this.palette!,
      row: this.lengths.get(channel),
      top: line.top + band,
      height: line.height - band,
      left: l.plotLeft,
      right: l.plotRight,
      xAt: (t) => this.xAt(t),
      scale: (says, y) => this.#titled || this.#scaleLabel(says, y),
      fonts: { text: this.#font(this.config.labelPx), scale: this.#font(AXIS_PX), figures: this.#font(AXIS_PX, 400, this.palette!.fontFigures) },
    });
    if (this.#titled) this.#sayScale(line, lengthsLine(this.lengths.get(channel)));
  }

  /** What `line`'s scale `says`, at the right of the line over its row. */
  #sayScale(line: ListLine, says: string): void {
    const ctx = this.#ctx;
    ctx.font = this.#font(AXIS_PX);
    ctx.textAlign = "right";
    ctx.fillStyle = this.palette!.ink2;
    ctx.fillText(says, nameEnd(line, this.list!, this.layout!.width, 0), line.top + nameMiddle(line, this.list!.band, false) + 4);
  }

  /** A scale's label at the right of the names column, or with `within`, at the plot's right on the page's
   * colour. */
  #scaleLabel(text: string, y: number, within = false): void {
    const ctx = this.#ctx;
    const { plotLeft, plotRight } = this.layout!;
    ctx.textAlign = "right";
    if (within) {
      ctx.strokeStyle = this.palette!.surface;
      ctx.lineWidth = 6;
      ctx.lineJoin = "round";
      ctx.strokeText(text, plotRight - 2, y);
      ctx.fillText(text, plotRight - 2, y);
    } else ctx.fillText(text, plotLeft - 6, y);
  }

  /** Row `r`'s marks `m` over `range` in `unit`: each label at its value in the names column, on
   * its rule across the plot, the top one under it and the bottom one over it; one where the two
   * meet, on the side that keeps it in the row (`markPlaces`). Where a line stands over the row, that says
   * both. Those of the trace `right`, one of several, stand at the plot's right instead, the first after
   * its swatch, and have no rules. */
  #drawScaleMarks(r: Row, range: ValueRange, m: Marks, unit: string, right: { readonly trace: number; swatch(x: number, y: number): void } | null = null): void {
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    ctx.font = this.#font(AXIS_PX);
    ctx.textAlign = "right";
    ctx.fillStyle = p.ink2;
    const [topLabel, bottomLabel] = formatMarks(m.top, m.bottom, m.place, unit);
    const rules: number[] = [];
    // On the trace a label stands clear of its rule; beside it, it runs into the rule's end.
    const within = right !== null;
    const clear = within ? 4 : 0;
    for (const [i, [value, under]] of markPlaces(range, m).entries()) {
      const y = this.valueY(r, value, right?.trace);
      const [text, base] = under ? [topLabel, y + 7 + clear] : [bottomLabel, y + 2 - clear];
      if (!this.#titled) this.#scaleLabel(text, base, within);
      if (i === 0) right?.swatch(l.plotRight - 2 - this.measure(text, ctx.font), base - 4);
      rules.push(under ? Math.round(y + 0.5) + 0.5 : Math.round(y - 0.5) + 0.5);
    }
    if (right) return;
    if (this.#titled) this.#sayScale(r.line!, this.#scaleLine(r));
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
   * Overlaid row `r`: its names, a line a trace with its swatch, or in a figure its label and a key, and
   * its marks beside them; then its traces, the later over the earlier, each in its look and over its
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
    } else if (this.#lined) {
      const first = marked.find((m) => m.k === 0);
      if (first) this.#drawScaleMarks(r, first.range, first.marks, first.unit);
    } else if (marked.length > 0) {
      rules.push(Math.round(r.top + 6.5) + 0.5, Math.round(r.top + r.height - 6.5) + 0.5);
    }
    if (marked.length > 0 && !shared && this.list === null) {
      const widest = Math.max(...marked.flatMap((m) => m.labels.map((t) => this.measure(t, axisFont))));
      const step = AXIS_PX + 2;
      marked.forEach(({ k, labels }, line) => {
        const top = r.top + 13 + line * step;
        const bottom = r.top + r.height - 4 - line * step;
        this.#scaleLabel(labels[0], top);
        this.#scaleLabel(labels[1], bottom);
        const x = l.plotLeft - 6 - widest - KEY_GAP - swatches[k];
        swatch(k, x, top - 4);
        swatch(k, x, bottom - 4);
      });
      marksWidth = widest + KEY_GAP + Math.max(...marked.map((m) => swatches[m.k]));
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

    if (this.#lined) this.#drawTraceNames(r, o, swatch);
    else if (!this.#titled) this.#drawOverlayKey(r, o, swatch, swatches, marksWidth);
    for (const [k, t] of o.traces.entries()) if (t.range) this.#drawTrace(r, t.track, t.range, looks[k], grid, revealX);

    // The scale of another trace stands on them, at the row's right.
    const right = this.traceRight(r);
    const other = marked.find((m) => m.k === right);
    if (other) this.#drawScaleMarks(r, other.range, other.marks, other.unit, { trace: other.k, swatch: (x, y) => swatch(other.k, x - KEY_GAP - swatches[other.k], y) });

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
    shadeLost(this.#over(), r, spans);
  }

  /** Overlaid row `r`'s names beside it, a line each: its label's, where it has one of its own, and
   * each trace's after its swatch. */
  #drawTraceNames(r: Row, o: OverlayRow, swatch: (k: number, x: number, y: number) => void): void {
    const p = this.palette!;
    const ctx = this.#ctx;
    const { label, traces } = this.traceLines(r)!;
    const { from, to } = this.traceNames(r);
    ctx.textAlign = "left";
    ctx.fillStyle = p.ink;
    const say = (text: string, x: number, y: number, font: string) => {
      ctx.font = font;
      const said = elide(text, to - x, (s) => this.measure(s, font), 1);
      if (said) ctx.fillText(said, x, r.top + y + 4.5);
    };
    const bold = this.#font(NAME_PX, 600);
    if (label !== null) say(this.#overlayLabel(o), NAME_X, label, bold);
    for (const [k, y] of traces.entries()) {
      swatch(k, NAME_X, r.top + y);
      say(this.shownName(o.traces[k].track.channel), from, y, label === null ? bold : this.#font(NAME_PX));
    }
  }

  /** Overlaid row `r`'s label and its key, at a figure's left in the middle of the row, clear of the
   * marks' `marksWidth`. */
  #drawOverlayKey(r: Row, o: OverlayRow, swatch: (k: number, x: number, y: number) => void, swatches: readonly number[], marksWidth: number): void {
    const l = this.layout!;
    const p = this.palette!;
    const ctx = this.#ctx;
    const x = 6 + this.grip;
    const room = l.plotLeft - 4 - x - (marksWidth > 0 ? marksWidth + MARKS_GAP : 0);
    const lineH = this.config.labelPx + 3;
    const y0 = r.top + (r.height - (o.traces.length + 1) * lineH) / 2;
    const nameFont = this.#font(this.config.labelPx, 500);
    const keyFont = this.#font(this.config.labelPx);
    ctx.textAlign = "left";
    ctx.fillStyle = this.hoverRow !== null && l.rows[this.hoverRow] === r ? p.ink : p.ink2;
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

  /** What a row's trace is drawn over (row-trace.ts). */
  #over(): TraceFrame {
    const l = this.layout!;
    return {
      ctx: this.#ctx,
      palette: this.palette!,
      dpr: this.#dpr,
      plotLeft: l.plotLeft,
      plotRight: l.plotRight,
      view: this.view,
      timebase: this.info!.timebase,
      stretches: (channel, px0, px1, own) => this.stretches(channel, px0, px1, { paint: this.decoded.paint.get(channel) ?? [], pxAt: (t) => this.xAt(t) * this.#dpr, own, counted: this.decoded.counted?.has(channel) }),
      painted: (channel) => this.decoded.paint.has(channel),
    };
  }

  /** Track `track`'s trace in row `r`, as `drawTrace` draws it, and what a trim leaves out of it. */
  #drawTrace(r: Row, track: Track, range: RowRange | undefined, look: TraceLook | null, grid: Grid, revealX: number): void {
    const shown = drawTrace(this.#over(), r, track, { range, look, grid, revealX });
    if (shown) this.#shown.set(track.index, shown);
    const kept = this.kept.get(track.index);
    if (!kept) return;
    // Faded under the page's colour: still there to trim back to.
    const l = this.layout!;
    const ctx = this.#ctx;
    drawHeld(ctx);
    const x0 = Math.max(l.plotLeft, this.xAt(channelStart(track.channel)));
    const x1 = Math.min(l.plotRight, this.xAt(track.channel.end), revealX);
    ctx.save();
    ctx.globalAlpha = 0.7;
    ctx.fillStyle = this.palette!.page;
    for (const [a, b] of [
      [x0, Math.min(x1, this.xAt(kept.from))],
      [Math.max(x0, this.xAt(kept.to)), x1],
    ]) {
      if (b > a) ctx.fillRect(a, r.top, b - a, r.height);
    }
    ctx.restore();
  }

  /** Channel `index`, which lay at `was`, lies at `now`, as `info` has it: its row's tiles go with it. */
  layChannel(info: RecordingInfo, index: number, was: Placing, now: Placing): void {
    this.#info = info;
    for (const t of this.tracks) if (t.index === index) t.lay(info.channels[index], was, now);
    this.invalidate();
  }

  /**
   * The device-pixel stretches of a channel's row between px0 and px1, each in the colour, line
   * weight and dash that draw it: the look (`roleLook`) of the role of the last annotation in the
   * list that paints the channel there with a declared role, else the trace's (`paintStretches`):
   * `own`, an overlay's trace's, where given. `paint` is a decode's over them, `counted` whether it
   * only counts what paints there, and `pxAt` where a tick is among the pixels.
   */
  stretches(channel: string, px0: number, px1: number, { paint: decoded, pxAt, own = null, counted = false }: PaintOver): Stretch[] {
    const p = this.palette!;
    const spans: PaintSpan[] = [];
    // A decode's paint first, so a sidecar's annotation painting the same stretch wins.
    const mark = decoded.some((d) => d.provisional) ? PROVISIONAL : "";
    for (const d of decoded) {
      const names = d.provisional ? d.roles.map((name) => name + PROVISIONAL) : d.roles;
      for (const paint of d.spans) {
        for (let i = 0; i < paint.length; i += 3) {
          const role = names[paint[i]];
          if (role !== undefined) spans.push({ from: Math.round(pxAt(paint[i + 1])), to: Math.round(pxAt(paint[i + 2])), role });
        }
      }
    }
    if (this.#declared().length > 0) {
      for (const a of this.#withDraft(this.annotations?.list ?? [], () => false)) {
        if (a.paint === null || a.end === null || !covers(a, channel)) continue;
        spans.push({ from: Math.round(pxAt(a.start)), to: Math.round(pxAt(a.end)), role: a.paint });
      }
    }
    const roles = this.#rolesWithDecoded();
    // The trace's own colour is the first driver's too: where nothing says who drives, neither has it.
    const plain = counted ? p.ink2 : p.trace;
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

  /** The sidecar's roles, and the one that the note being written adds. */
  #declared(): readonly Role[] {
    const [there, added] = [this.annotations?.declared.roles ?? [], this.draft?.role];
    return added ? [...there, added] : there;
  }

  /** The sidecar's roles, then each a decode's analyses declare that the sidecar doesn't, with no
   * look of its own: a page's tokens or its place give it one. */
  #rolesWithDecoded(): readonly Role[] {
    const annotations = this.annotations;
    const { specs } = this.decoded;
    const added = this.draft?.role ?? null;
    if (this.#roles && this.#roles.annotations === annotations && this.#roles.specs === specs && this.#roles.added === added) return this.#roles.roles;
    const declared = this.#declared();
    const named = new Set(declared.map((r) => r.name));
    const extra = new Set(specs.flatMap((s) => s.roles).filter((name) => !named.has(name)));
    const roles = [...declared, ...Array.from(extra, (name) => ({ name, label: name, colour: null, weight: 0, dash: null }))];
    this.#roles = { annotations, specs, added, roles };
    return roles;
  }

  /** What `#rolesWithDecoded` last gave, and what it gave it for. */
  #roles: { annotations: Resolved | null; specs: Decoded["specs"]; added: Role | null; roles: readonly Role[] } | null = null;

  /** A role's look, by its name, a decoder's as a sidecar's; null for one neither declares. */
  lookOf(name: string): Look | null {
    return roleLook(this.palette!, this.#rolesWithDecoded(), name);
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
  #drawRules(lane: readonly Annotation[], revealX: number): void {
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
    const strong = this.draft?.note.id ?? this.focus;
    // The bracket drawn last in each lane: zoomed out, very many lie on its pixels.
    const last: { a: number; b: number | null; look: string }[] = [];
    for (const n of this.notes) {
      if (n.left > revealX) continue;
      const y = l.laneTop + 2 + n.lane * LANE_ROW;
      const emphasised = n.id === strong;
      if (n.id === this.hoverNote) {
        ctx.fillStyle = p.wash;
        ctx.fillRect(n.left - 3, y, n.right - n.left + 6, LANE_ROW);
      }
      // An alias of a decoded item: pending, pale and dashed; missing, dashed in the attention ink.
      const look = this.#aliasNotes.get(n.id)?.look ?? "current";
      const a = Math.round(n.x0) + 0.5;
      const b = n.point ? null : Math.max(a, Math.round(n.x1) - 0.5);
      const under = last[n.lane];
      if (under?.a === a && under.b === b && under.look === look && !emphasised && n.label === null) continue;
      last[n.lane] = { a, b, look };
      const ink = look === "missing" ? p.attention : emphasised ? p.ink : p.ink2;
      // Pending, as a provisional window's items; pending or missing, dashed as egui's markers.
      ctx.globalAlpha = look === "pending" ? PALE : 1;
      ctx.setLineDash(look === "current" ? [] : [...DASH]);
      ctx.strokeStyle = ink;
      ctx.lineWidth = 1;
      ctx.beginPath();
      const by = Math.round(y + LANE_ROW - 4) + 0.5;
      if (b === null) {
        ctx.moveTo(a, y + 3);
        ctx.lineTo(a, y + LANE_ROW);
      } else {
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
    const flags = this.config.axis && !this.flagsOver ? { flags: this.#flags(), font: this.#font(AXIS_PX, 600) } : null;
    const [top, bottom] = this.#marksReach();
    drawMarks(this.#ctx, this.palette!, this, this.layout!, top, bottom, flags);
  }

  /** The cursors' rules go from the flags, wherever the axis is, across the rows. */
  #marksReach(): readonly [number, number] {
    const l = this.layout!;
    if (this.list) return [this.flagsOver ? l.axisTop : l.axisTop + AXIS_HEIGHT - RULES_IN, l.height];
    return [l.laneTop + l.laneHeight, this.config.axis ? l.axisTop : l.height];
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
