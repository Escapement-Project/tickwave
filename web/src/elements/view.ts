// <tickwave-view>: the full capture. Collapsed to its title and facts until `open`; open, a time
// axis, one row a channel and an annotation lane, with zoom, pan, two cursors and what lies between
// them; and where its sidecar has `[[decode]]` tables, a row a decoder that opens on its wires and
// its other rows.

import { around, citesItem, indexAnnotations, noteText, ofKind, stepCount, stepFrom, stepKinds, type Annotation, type Measure, type MeasureKind, type Resolved, type StoredView } from "../annotations.ts";
import { parseChannels, parseWindow, unreadWindow, VIEW_ATTRIBUTES } from "../attributes.ts";
import { reducedMotion } from "../face.ts";
import { viewCame } from "../host.ts";
import { fileNameOf } from "../names.ts";
import { absolute, BUNDLE_ONLY, events as registryEvents, infoFor, peekInfo } from "../registry.ts";
import { formatInterval, formatMarksSaid, measureReading, plainMs, type Reading } from "../readouts.ts";
import { findEdge, knownSpan } from "../probe.ts";
import { Prober } from "../prober.ts";
import { lowerBound } from "../search.ts";
import { channelIndex, channelIndices, EASE_MS, Plot, type Hit, type Row, type RowRange } from "../render/plot.ts";
import type { Track } from "../render/track.ts";
import type { ValueRange } from "../render/scale.ts";
import { moveEach, overlaysIn } from "../render/overlay.ts";
import { isAbort, named, readingStep, sourceEdges, type RecordingInfo } from "../source.ts";
import { parseTime, toTicks, type TimeSpec } from "../time.ts";
import { DRAG_PX, printCss, readingCss, SCALE_CSS, TAP_AGAIN, TickwaveElement, loadAnnotations, loadHead, readAnnotations, sidecarAhead, zoomKey, type Loaded } from "./base.ts";
import { browserKey } from "../keys.ts";
import { GRIP_PX, SNAP_PX, ShapingEditor, type ChannelGroup, type ChannelShape } from "./shaping.ts";
import { isMergePreview } from "../merge-preview.ts";
import { isRegistered, registeredName, registeredSidecar, WasmSource } from "../wasm/client.ts";
import { sameKey, type Box, type Picked } from "../render/decoded.ts";
import { fitParts } from "../render/fit.ts";
import type { AliasState, ItemAt, Selected } from "../decode/protocol.ts";
import { loadDecoders, rank } from "../decode/client.ts";
import { CHANGING } from "./changing.ts";
import type { NoteOf, NoteShown } from "./card.ts";
import { DecoderDialog, DIALOG_CSS } from "./decoders.ts";
import { Decoding, DECODING_CSS } from "./decoding.ts";
import { deepActiveElement, download, el, scroller } from "./dom.ts";
import { EXPORT_CSS, openExport } from "./export.ts";
import { icon, type IconName } from "./icons.ts";
import { PointerLabel } from "./label.ts";
import { Flags, type FlagTool } from "./flags.ts";
import { MeasureList } from "./measure-list.ts";
import { PAIRS_CSS, PairReadout } from "./pair-readout.ts";
import { ROWS_CSS, RowsList } from "./rows-list.ts";
import { Shelf, SHELF_CSS, type Stands } from "./shelf.ts";
import { SHOWING, wholeMarks, wholeTicks, type Showing } from "./showing.ts";
import { FilesMenu, type SidecarFiles } from "./files-menu.ts";
import { addressOf, itemOf, ItemMenu, viewForPage } from "./item-menu.ts";
import { asksForMenu, ContextMenu, Menu, MENU_CSS, placeAt, type MenuItem, type Point } from "./menu.ts";
import { roleLook, swatch, type Colour } from "../roles.ts";
import type { Palette } from "../palette.ts";
import { Trail, type Window } from "../trail.ts";
import { SUMMARY_CSS } from "./summary-style.ts";
import { shownExtent, shownStart, summaryFacts } from "../summary.ts";
import { tableLabel } from "../persistence.ts";
import { PERSISTENCE_CSS, PersistenceView } from "./persistence.ts";
import { OVER_HTML, Strip, STRIP_CSS } from "./strip.ts";
import { valueScale } from "./value-scale.ts";
import { Writer, type Marks } from "./writer.ts";
import { WRITING, type NoteWriter, type NoteWriting } from "./writing.ts";

/** What `+ Row` takes under the rows, its margins with it. */
const ADD_ROW = 40;
const CSS = `
/* The view keeps its shelf in place itself as a track comes in above it (readerChange in
   decoding.ts): the browser's scroll anchoring, choosing a node inside it, would make up for the
   same move again. */
:host { display: flex; flex-direction: column; overflow-anchor: none; }
.box { background: var(--surface, Canvas); border: 1px solid var(--hair, GrayText); border-radius: 10px; }
${SUMMARY_CSS}.viewer { display: flex; flex-direction: column; flex: 1 1 auto; min-height: 0; box-sizing: border-box;
  border-top: 0; border-radius: 0 0 10px 10px; }
/* The toolbar, the record line and the plot. The toolbar sticks to the top of the window, under the
   page's --tickwave-toolbar-top, while the plot is on screen, in the viewer's own background; with
   none, top takes no value and is auto, and the toolbar stays in its place. */
.stage { display: flex; flex-direction: column; flex: 1 1 auto; min-height: 0; background: inherit; }
.toolbar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px;
  padding: 6px 10px 6px 14px; position: sticky; top: var(--tickwave-toolbar-top, 0px); z-index: 2; background: inherit; }
/* While stuck, rows pass under it: a hairline marks its foot, a shadow that takes no height. */
.toolbar.stuck { box-shadow: 0 1px 0 var(--hair, GrayText); }
.toolbar .group { display: flex; gap: 4px; align-items: center; }
/* The roles the sidecar declares, on the toolbar's line between its groups: one line, so roles
   arriving with the sidecar move nothing else. Where that place doesn't hold every role, the key
   takes lines of its own after the toolbar's groups (#fitKey), each role whole, at the lines' ends;
   a role wider than a line is left off, with those after it. */
.key { display: flex; flex: 1 1 0; min-width: 0; gap: 12px; overflow: hidden;
  white-space: nowrap; font-size: 13px; color: var(--ink-2, GrayText); }
.key.alone { flex-basis: 100%; order: 1; flex-wrap: wrap; justify-content: flex-end; row-gap: 2px; }
.key > :first-child { margin-left: auto; }
.key svg { vertical-align: middle; margin-right: 5px; }
/* The rows scroll in it where the view's height doesn't hold them; elsewhere the page scrolls. */
.scroll { display: flex; flex-direction: column; flex: 1 1 auto; min-height: 0; }
.scroll.capped { overflow: hidden auto; min-height: 140px; scrollbar-width: thin; scroll-padding-top: var(--strip, 0px); }
/* Under the last row's name, in ${ADD_ROW} px. */
.add-row { flex: none; align-self: start; display: flex; align-items: center; gap: 6px; box-sizing: border-box; height: ${ADD_ROW - 8}px; margin: 4px 0 4px 12px; padding: 0 10px 0 7px;
  border: 1px solid var(--rule, GrayText); border-radius: 6px; background: none; color: var(--ink, CanvasText); font: inherit; font-size: 13px; cursor: pointer; }
.add-row:hover { background: var(--wash, transparent); }
.add-row:disabled { opacity: .5; cursor: default; }
/* How many rows lie under what is in sight, over the foot of them. */
.further { position: relative; flex: none; height: 0; z-index: 2; }
.further button { position: absolute; right: 10px; bottom: 8px; min-height: 28px; padding: 0 12px; border: 1px solid var(--rule, GrayText); border-radius: 14px;
  background: var(--raised, Canvas); color: var(--ink, CanvasText); font: inherit; font-size: 13px; cursor: pointer; }
.further button:hover { background: linear-gradient(var(--wash, transparent) 0 0) var(--raised, Canvas); }
.plot { position: relative; flex: 1 0 auto; touch-action: pan-y; cursor: crosshair; }
.plot.persisting { flex-shrink: 1; min-height: 0; }
/* A copy of the time axis and the notes' lane, which stay in sight while the rows scroll. */
.kept-axis { position: absolute; inset: 0; z-index: 2; pointer-events: none; }
.kept-axis canvas { position: sticky; top: 0; box-shadow: 0 1px 0 var(--hair, GrayText); }
/* The plot's focus ring, where it would lie under the copy. */
.plot:focus-visible > .kept-axis canvas { box-shadow: 0 1px 0 var(--hair, GrayText), inset 0 var(--focus-width, 2px) var(--ink, CanvasText),
  inset var(--focus-width, 2px) 0 var(--ink, CanvasText), inset calc(-1 * var(--focus-width, 2px)) 0 var(--ink, CanvasText); }
.plot:focus-visible { outline-offset: -2px; border-radius: 4px; }
.plot.panning { cursor: grabbing; }
canvas { display: block; }
.lane-says { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
.readout { display: grid; align-content: start; gap: 3px; padding: 2px 14px 10px; box-sizing: border-box; font-size: 13px; color: var(--ink-2, GrayText); }
.readout .line { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 14px; }
.readout .figures { color: var(--ink, CanvasText); }
/* A word or a figure set as wide as the widest of its forms (dom.ts's held). */
.held { display: inline-grid; justify-items: start; }
.held > span { grid-area: 1 / 1; }
.held > .widest { visibility: hidden; }
.readout label { display: inline-flex; gap: 6px; align-items: baseline; }
.readout select { min-height: 22px; padding: 1px 4px; font-size: 12px; }
/* Set as text, so the line it ends grows no taller; the padding widens what a finger can hit. */
.readout .clear { margin: -6px -4px -6px auto; padding: 6px 4px; border: 0; background: none; font: inherit;
  color: var(--ink, CanvasText); text-decoration: underline; text-underline-offset: .2em; cursor: pointer; }
.readout .clear:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; border-radius: 4px; }
${PAIRS_CSS}.steps { display: flex; gap: 4px; align-items: center; }
/* As wide as the widest kind it can show, so the stepper holds its width as the selection moves, and
   as tall as the buttons, where a browser gives a select's text more room. */
.steps .kind { min-width: var(--kind-width, auto); padding-block: 2px; }
.steps .count { min-width: 5.5em; text-align: center; color: var(--ink-2, GrayText); font-size: 13px; }
/* "or more" while some annotations are still to read: its room kept, so the count stays put. */
.steps .count::after { content: "+"; visibility: hidden; }
.steps .count.partial::after { visibility: visible; }
.hint { position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); pointer-events: none;
  width: max-content; max-width: calc(100% - 24px); box-sizing: border-box; text-align: center;
  padding: 6px 12px; border-radius: 6px; background: var(--ink, CanvasText); color: var(--page, Canvas);
  font-size: 13px; opacity: 0; transition: opacity .15s; }
.hint.shown { opacity: 1; }
@media (prefers-reduced-motion: reduce) { .hint { transition: none; } }
${printCss(".stage", ".plot")}
@media print { .hint, .kept-axis, .further, .add-row { display: none; } .plot:focus-visible { outline: none; } .scroll.capped { overflow: visible; max-height: none !important; } }
${readingCss(".reading")}
.reading { z-index: 3; }
${ROWS_CSS}${STRIP_CSS}.reading .more { color: var(--ink-2, GrayText); }
.reading.noted > div { white-space: pre-line; overflow-wrap: anywhere; max-width: 44ch; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 6; overflow: hidden; }
${SCALE_CSS}
/* Over the names, which reach under it. */
.scale { left: auto; z-index: 1; }
.scale.fitted { pointer-events: none; }
.row-handle { position: absolute; left: 0; height: 8px; margin-top: -4px; cursor: row-resize; touch-action: none; }
@media (pointer: coarse) { .row-handle { height: 24px; margin-top: -12px; } }
.row-handle::after { content: ""; position: absolute; left: 4px; right: 4px; top: 50%; height: 2px; margin-top: -1px;
  border-radius: 1px; background: var(--ink, CanvasText); opacity: 0; }
/* Past the last row it would have its page scroll. */
.row-handle.last { margin-top: -8px; }
.row-handle.last::after { top: 100%; }
@media (pointer: coarse) { .row-handle.last { margin-top: -24px; } }
.row-handle:hover::after, .row-handle:focus-visible::after, .row-handle.dragging::after { opacity: 1; }
.grip { position: absolute; left: 4px; width: ${GRIP_PX}px; cursor: grab; touch-action: none; border-radius: 4px; }
/* Three dots a row, in the middle of it, so each row's grip stands apart from the next. */
.grip::after { content: ""; position: absolute; left: 0; right: 0; top: 50%; height: 16px; margin-top: -8px;
  background: radial-gradient(circle, var(--ink-2, GrayText) 1.2px, transparent 1.5px) center / 6px 6px repeat-y; }
.grip:hover, .grip.dragging { background-color: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.grip.dragging { cursor: grabbing; }
.grip:focus-visible { outline-offset: -2px; }
${DECODING_CSS}/* A recording's alignment beside the pointer while its grip is dragged. */
.align-says { position: absolute; z-index: 3; pointer-events: none; white-space: nowrap; padding: 2px 6px; border-radius: 4px;
  font: 12px/16px var(--font-figures, inherit); font-variant-numeric: tabular-nums; color: var(--ink, CanvasText);
  background: var(--raised, Canvas); border: 1px solid var(--hair, GrayText); }
/* A trim handle lies outside what its channel keeps, so a press on the data is the plot's. */
.trim { position: absolute; width: 8px; cursor: ew-resize; touch-action: none; }
.trim.start { transform: translateX(-100%); }
/* A finger's, at the plot's right end, comes in over the data by what the plot has no room for, and
   its line stays on the data's end. */
@media (pointer: coarse) {
  .trim { width: 24px; }
  .trim.end { margin-left: min(0px, var(--room) - 24px); }
  .trim.end::after { left: max(0px, 24px - var(--room)); }
}
.trim::after { content: ""; position: absolute; left: 0; top: 2px; bottom: 2px; width: 2px;
  border-radius: 1px; background: var(--ink, CanvasText); opacity: .55; }
.trim.start::after { left: auto; right: 0; }
.trim:hover::after, .trim:focus-visible::after, .trim.dragging::after { opacity: 1; }
.trim:focus-visible { outline: none; }
/* The Annotations button's list, over the page under the button, so it moves nothing. */
.files { position: absolute; z-index: 3; top: calc(100% + 4px); right: 0; display: grid; width: max-content;
  max-width: min(32em, 90vw); padding: 4px; box-sizing: border-box; background: var(--raised, Canvas);
  border: 1px solid var(--hair, GrayText); border-radius: 6px; font-size: 13px; }
.files a { padding: 3px 8px; border-radius: 4px; color: var(--ink, CanvasText); text-decoration: none; overflow-wrap: anywhere; }
.files a:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.files a:focus-visible { outline-offset: -2px; }
.files:focus { outline: none; }
.files .note { margin: 4px 8px; font-size: 12px; color: var(--ink-2, GrayText); }
${MENU_CSS}
${SHELF_CSS}
${DIALOG_CSS}${EXPORT_CSS}
${PERSISTENCE_CSS}`;

const HTML = `
<div class="summary" part="summary">
  <span class="title" part="title"><slot name="title"></slot></span><span class="facts" part="facts"><slot name="facts"></slot></span>
  <span class="actions"><a class="download" part="button download-button" hidden>Download</a><button type="button" class="download annotations" part="button download-button menu-button download-menu-button" aria-expanded="false" aria-controls="annotation-files" hidden>Download ▾</button><div class="files" id="annotation-files" part="menu download-menu" role="group" tabindex="-1" hidden></div><button type="button" class="toggle" part="button open-button">Open</button></span>
</div>
<div class="viewer box" part="viewer" hidden>
  <div class="stage">
  <div class="toolbar" part="toolbar">
    <div class="group"></div>
    <div class="key" part="key"></div>
    <div class="steps" part="steps" hidden>
      <select class="kind" aria-label="Annotation kind"></select>
      <button type="button" class="prev" part="button" aria-label="Previous">‹</button>
      <span class="count figures" aria-live="polite"></span>
      <button type="button" class="next" part="button" aria-label="Next">›</button>
    </div>
  </div>
  <div class="record-line" part="record-line" hidden></div>
  ${OVER_HTML}
  <div class="scroll"><div class="plot" part="plot" tabindex="0" role="group" aria-roledescription="capture"><canvas class="drawing" aria-hidden="true"></canvas><div class="kept-axis" aria-hidden="true" hidden></div><div class="item-wash" aria-hidden="true" hidden></div><div class="cell-wash" aria-hidden="true" hidden></div><div class="figure-wash" aria-hidden="true" hidden></div><div class="column-wash" aria-hidden="true" hidden></div><div class="box-wash" aria-hidden="true" hidden></div><div class="outline" aria-hidden="true" hidden></div><div class="hint" part="hint" aria-hidden="true"></div><div class="reading" part="reading" aria-hidden="true" hidden></div></div><button type="button" class="add-row" part="button add-row" aria-haspopup="dialog">Row</button></div>
  </div>
  <div class="further" hidden><button type="button" part="button rows-below"></button></div>
</div>
<div class="notice" part="notice" role="status" hidden></div>`;


/** What a kept annotation lane says once its annotations are in and none falls on a shown channel. */
const EMPTY_LANE = "No annotations on the channels shown";

/** What the plot says as the keyboard brings the focus to it, until a key is pressed there: the
 * keys its label names. */
const KEYS_SAID = "← → pan, ↑ ↓ zoom, Home fits, Enter places a cursor, . takes A to the next edge and > B, Esc clears";
/** The most steps from edge to edge that wait their turn, so a key held down stops soon after it is
 * let go. */
const STEPS_DUE = 8;
/** The most edges a figure is read from as the ends of the note being written move. */
const WHILE_WRITING = 200_000;

/** What the plot says where the time axis is, until a reader has dragged there on this page. */
const AXIS_SETS = "Drag along the time axis, or Shift-drag on the plot, to set A and B";
/** What the plot says to a drag that can't pan, the whole capture shown. */
const SHIFT_SETS = "Shift-drag to set A and B";
/** The kind dropdown's value while it shows the selected item's kind: no annotation kind's. */
const ITEM_KIND = "\u0000item";

/** The same, for the pairs of edges a figure of theirs was pressed for. */
const PAIR_KIND = "\u0000pair";
/** Whether a reader has set A and B by dragging along a view's time axis on this page. */
let axisDragged = false;

/** The heights a reader can give a row, in CSS pixels. */
const ROW_LIMITS = { digital: [24, 400], analog: [40, 600], unavailable: [24, 400] } as const;
/** The least of the rows left over an open shelf, CSS pixels: under their axis and lane by itself,
 * and with those at a drag. */
const ROWS_LEFT = 100;
const ROWS_DRAGGED = 90;
/** How tall the shelf gets by itself, CSS pixels: `SHELF_FIRST` in an article, and before the rows
 * have `ROWS_LEFT`; elsewhere this share of the view, between these, and on a phone this share. */
const SHELF_FIRST = 200;
const SHELF_SHARE = { of: 0.42, least: 246, most: 420, phone: 0.48 } as const;
/** The least width of the handle on a row's lower edge, where names stand over their rows. */
const HANDLE_PX = 96;
/** The most of a page an article's open view takes. */
const ARTICLE_PX = 540;
/** The most time between the two presses of a double click, ms. */
const DOUBLE_MS = 500;
/** A handle's arrow keys move it this far, or the second with Shift. */
const ROW_STEP = [4, 16] as const;

interface Drag {
  readonly id: number;
  readonly x: number;
  readonly y: number;
  readonly area: "row" | "axis" | "lane" | "track" | "none";
  /** Held with Shift: on the plot, it sets A and B as a drag on the time axis does. */
  readonly sets: boolean;
  readonly row: number;
  readonly view: { start: number; end: number };
  /** The values of a zoomed-in analog row's traces under a mouse or pen, which the drag moves too. */
  readonly values: ValueRange[] | null;
  /** The cursor it moves: which, where it was, and how far from it the press was, CSS px. */
  readonly cursor: { readonly which: "a" | "b"; readonly was: number; readonly off: number } | null;
  /** Where the stretch it sets starts from, and the marks as they were, once it has moved. */
  stretch: { readonly from: Snapped; readonly was: Marks; readonly on: On } | null;
  moved: boolean;
}

/** Where a pointer comes to: a tick, and the channel whose edge that is; null for none's. */
interface Snapped {
  readonly tick: number;
  readonly on: number | null;
}

/** The channel each cursor was last placed on, by its index; -1 for none. */
interface On {
  readonly a: number;
  readonly b: number;
}

/** An item selected on a decode's track. */
export interface SelectedItem {
  /** Its citation, which an alias's `ref` names it by. */
  readonly citation: string;
  /** Its analysis's id, as the `[[decode]]` table gives it. */
  readonly analysis: string;
  readonly kind: string;
  /** On the recording's axis, in ticks; an open or cut item's end is null. */
  readonly start: number;
  readonly end: number | null;
  /** Its fullest label. */
  readonly label: string;
}

/** What a reference asks of its `for` view about an alias it cites: where the alias stands in the
 * view and whether its chain's settings differ from the recording's (`view[ALIAS](id)`, null for
 * no alias of that id); the chain on the recording's settings, or back on the reader's
 * (`view[USE_RECORDING](id, on)`); and a call each time an alias's state or the settings change,
 * until the returned function is called (`view[WATCH](f)`). Not for pages. */
export const ALIAS = Symbol("tickwave alias");
export const USE_RECORDING = Symbol("tickwave use recording");
export const WATCH = Symbol("tickwave watch aliases");

/** An analysis as `decoders` gives it: where its result comes from, "record" where the decode
 * record gives it whole, else "pass", with why not the record. */
export interface DecoderState {
  readonly id: string;
  readonly decoder: string;
  readonly settings: Readonly<Record<string, unknown>>;
  readonly from: "record" | "pass" | "window";
  readonly why: string | null;
}

/** The middle of an item or a note, which has none where it isn't there. */
const middleOf = (s: { readonly start: number; readonly end: number | null } | null) => s && s.start + ((s.end ?? s.start) - s.start) / 2;

/** What the strip marks of a decode not searched for errors. */
const NO_ERRORS: readonly ArrayLike<number>[] = [];

/** The keys that scroll a page, which `reveal` takes as the reader's own scroll. */
const SCROLL_KEYS = new Set(["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "]);

/** Whether `a` and `b` are the same item, or both none. */
function sameItem(a: Picked | null, b: Picked | null): boolean {
  return a === null || b === null ? a === b : a.analysis === b.analysis && sameKey(a.key, b.key);
}

export type { ChannelGroup, ChannelShape } from "./shaping.ts";

/** What a page sets by property that is one recording's: `#pageSet`. */
interface PageSet {
  shape?: Record<string, ChannelShape>;
  aligns?: Record<string, number>;
  recipe?: string;
  item?: string;
  selection?: Marks;
  /** Why the recording shown can't take one of them. */
  refused?: unknown;
}

/** The most characters of a title a view shows. A recording's can be as long as its header, and the
 * browser lays out all it is given. */
const TITLE_SHOWN = 1000;

/** `title` as far as a view shows it. */
const shownTitle = (title: string) => (title.length <= TITLE_SHOWN ? title : `${title.slice(0, TITLE_SHOWN).replace(/[\ud800-\udbff]$/, "")}…`);

export class TickwaveView extends TickwaveElement {
  static observedAttributes = VIEW_ATTRIBUTES;
  readonly #plot: Plot;
  readonly #titleSlot: HTMLSlotElement;
  readonly #factsSlot: HTMLSlotElement;
  readonly #toggle: HTMLButtonElement;
  readonly #files: FilesMenu;
  readonly #viewer: HTMLElement;
  readonly #plotBox: HTMLElement;
  readonly #editor: ShapingEditor;
  readonly #prober: Prober;
  readonly #strip: Strip;
  readonly #flags: Flags;
  /** Where the view has been in this recording. */
  #trail = new Trail();
  readonly #label: PointerLabel;
  readonly #measureList: MeasureList;
  readonly #pairs: PairReadout;
  readonly #stretchMenu: ContextMenu;
  readonly #steps: HTMLElement;
  readonly #kind: HTMLSelectElement;
  #loaded: Loaded | null = null;
  #loading: Promise<Loaded | null> | null = null;
  /** The recording's load expected annotations, so their lane keeps its room for it. */
  #laneKept = false;
  /** The recording's annotations are in, or failed: what `tickwave-ready` waits for besides
   * the rows. */
  #annotated = false;
  #loadKey = "";
  /** The recording and sidecar the attributes named at the last update. */
  #askedKey = "";
  #recordingKey = "";
  /** The recording drawn, whose cursors the plot holds. */
  #shownSrc = "";
  /** The recording alone, null before one was named. */
  #askedSrc: string | null = null;
  /** A window asked for before the head arrived, applied once it has, and the `src` it was asked of. */
  #pendingWindow: [number | TimeSpec, number | TimeSpec] | null = null;
  #pendingFor: string | null = null;
  /** What the page has set since the last update, which takes the attributes up: a page that names
   * another recording beside it, before or after, means it for that one. */
  #pageSet: PageSet = {};
  /** A and B as the page set them before the recording was in. */
  #pendingMarks: Marks | null = null;
  /** Whether the view is on screen: a collapsed one fetches its head then. */
  #inView = false;
  #size = { width: 0, height: 0, shelf: 0 };
  #wasOpen = false;
  #windowAttr: string | null = null;
  #pointers = new Map<number, { x: number; y: number }>();
  #drag: Drag | null = null;
  /** The press that last selected an item on its box. */
  #boxPressed: { readonly box: Box; readonly x: number; readonly y: number; readonly at: number } | null = null;
  #pinch: { distance: number; mid: number; view: { start: number; end: number } } | null = null;
  /** The reader has pressed in the plot with a mouse or a pen, and the pointer hasn't left it: the
   * plain wheel zooms. Before that it scrolls the page, which a view embedded in it mustn't trap,
   * unless the page says otherwise (`#wheelAtOnce`). */
  #wheelZooms = false;
  /** The `values` attribute is `"fit"`: each analog row's values follow what the view shows. */
  #valuesFit = false;
  /** The pointer is on the time axis, as the last move found it. */
  #onAxis = false;
  /** The frame that looks at whether the toolbar is stuck, once asked for. */
  #stuckFrame = 0;
  #nextCursor: "a" | "b" = "a";
  /** The digital channel whose edges the keys step a cursor along: the last one a cursor was placed
   * or dragged on, or stepped along; -1 for the first shown. */
  #along = -1;
  /** The digital channel each cursor was put on, as `#along`. */
  #on: On = { a: -1, b: -1 };
  /** The channel the last step went along, named over the plot as another takes its place. */
  #steppedAlong = -1;
  /** The steps asked for, each after the one before: how many are due, and the `run` they are of,
   * which clearing the cursors ends, as another recording does. */
  readonly #stepping = { last: Promise.resolve(), due: 0, run: 0 };
  #stepIndex = -1;
  #windowEventQueued = false;
  #readyFired = false;
  #summary: Summary | null = null;
  /** The hand-written sidecar as text, from a page editing it; null to read the sidecar's file. */
  #annotationsText: string | null = null;
  /** The stored view's span applied, by recording and span, so it sets the window once. */
  #storedSpanAt = "";
  /** Where the view stood as the recording opened, by itself or at the stored span: null once the
   * page has set a window. */
  #opened: { start: number; end: number } | null = null;
  /** The stored view the facts count channels by, by recording and sidecar (`#storedKey`): what a
   * collapsed view read of it, or a load's sidecar declared. Settled once that read is done,
   * failed or not; the facts wait for it. */
  #storedRead: { key: string; view: StoredView | null; settled: boolean } | null = null;
  /** The channels the stored view leaves out that the reader shows, under those it shows. */
  #broughtBack: ReadonlySet<string> = new Set();
  /** The annotation kind the stepper went back to once no item is selected. */
  #annotationKind = "";
  /** What the kind dropdown is held as wide as, and the width that gives it. */
  #kindForms = "";
  /** The box the pointer is on. */
  #hoverBox: Box | null = null;
  /** The column a crowded track counts under the pointer, which a click zooms in on: its analysis,
   * and its ticks. */
  #hoverColumn: { readonly analysis: number; readonly start: number; readonly end: number } | null = null;
  /** The track under the pointer, past where its decoder stopped, and what a tip says of it. */
  #hoverStop: { readonly analysis: number; readonly said: string } | null = null;
  readonly #shelf: Shelf;
  readonly #writer = this.#makeWriter();
  readonly #itemMenu: ItemMenu;
  readonly #decoding: Decoding;
  /** The table `persistence` names, drawn over the timeline. */
  readonly #persistence: PersistenceView;
  /** The decoder dialog: adding a decoder, and an analysis's ports and settings. */
  readonly #dialog: DecoderDialog;
  /** Closes the export form where it is open. */
  #closeExport: () => void = () => {};
  #key!: HTMLElement;
  /** What the key shows: the roles it was built from, and the palette. */
  #keyShown: { roles: string; palette: Palette } | null = null;
  /** Fits the key again as its room changes: the page's width, or the steps beside it. */
  #keyRoom = new ResizeObserver(() => this.#fitKey());
  /** Counts the texts handed in: one handed in later makes an earlier one's annotations stale. */
  #textSeq = 0;
  /** The last read of the text's annotations (`#reannotate`). */
  #annotating: Promise<void> | null = null;
  /** The rows last drawn, by channel index: a change of order alone keeps the view's place. */
  #rowSet = "";
  /** The mismatches between the page's summary and the recording's, warned of once each. */
  #warned = new Set<string>();
  /** What the plot's rows scroll in, and its axis and lane kept in sight over them. */
  #scroll!: HTMLElement;
  #addRow!: HTMLButtonElement;
  readonly #further: HTMLElement;
  /** Where the rows stood when the shelf opened, and where the view last put them since; and how far
   * the page was scrolled for it, and to where. */
  #stood: { readonly at: number; put: number; readonly by: number; readonly page: number } | null = null;
  #head!: HTMLElement;
  readonly #headCanvas = document.createElement("canvas");
  #rows!: RowsList;
  /** The channels the view opened with, in their order: another gives the rows theirs. */
  #channelsKey = "";
  #resize: ResizeObserver;
  /** The height the page gives the plot, as last laid out; null where it gives none. */
  #given: number | null = null;
  /** The box around the view. Rows that fill the view hold it at the height it had, so
   * the view doesn't shrink with the box until they do. */
  #outside = new ResizeObserver(() => {
    if (this.#given === null) return;
    this.#layout(true);
    this.#persistence.sized();
  });
  /** One a row, on its lower edge in the names column. */
  #handles: HTMLElement[] = [];
  /** One an analog row, over its scale; null for a digital row. */
  #scales: (HTMLElement | null)[] = [];
  /** A collapsed view fetches its recording's head, and only that, once it scrolls into view. */
  #seen = new IntersectionObserver((entries) => {
    this.#inView = entries.some((e) => e.isIntersecting);
    this.#fetchHead();
  });
  #onHead = (e: Event) => {
    if ((e as CustomEvent<string>).detail === this.#src?.href) this.#renderSummary();
  };

  constructor() {
    super(CSS, HTML);
    this.#titleSlot = this.root.querySelector("slot[name=title]")!;
    this.#factsSlot = this.root.querySelector("slot[name=facts]")!;
    for (const slot of [this.#titleSlot, this.#factsSlot]) slot.addEventListener("slotchange", () => this.#renderSummary());
    this.#toggle = this.root.querySelector(".toggle")!;
    this.#files = new FilesMenu(this.root.querySelector(".download.annotations")!, this.root.querySelector(".files")!);
    this.#viewer = this.root.querySelector(".viewer")!;
    this.#plotBox = this.root.querySelector(".plot")!;
    this.#scroll = this.root.querySelector(".scroll")!;
    this.#head = this.root.querySelector(".kept-axis")!;
    this.#steps = this.root.querySelector(".steps")!;
    this.#key = this.root.querySelector(".key")!;
    this.#kind = this.root.querySelector(".kind")!;
    this.#further = this.root.querySelector(".further")!;
    this.#addRow = this.root.querySelector(".add-row")!;
    this.#measureList = new MeasureList({
      plot: () => this.#plot,
      loaded: () => this.#loaded,
      shown: () => this.#shelf.listed === "marks",
      see: (stretch, channel) => this.#seeFigure(stretch, channel),
      light: (s) => this.#decoding.lightFigure(s && [s.start, s.end]),
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
    });
    const pairs = el("div", "readout");
    pairs.setAttribute("part", "pairs-readout");
    this.#shelf = this.#makeShelf({ marks: this.#measureList, pairs });
    this.#further.after(this.#shelf.el, this.#shelf.foot.el);
    this.#itemMenu = new ItemMenu({
      boundary: () => this.#viewer,
      copy: (text) => this.#copy(text),
      frame: (at) => at.start !== null && void this.#decoding.select(at, false).then(() => this.#decoding.frame(at.start!, at.frameEnd ?? at.start!)),
      expect: (of, expects) => void this.#decoding.expect(of, expects),
      files: () => this.#filesNamed(),
      inSidecar: (id) => this.#loaded?.annotations.decode.analyses.some((a) => a.id === id) === true,
    });
    this.#stretchMenu = new ContextMenu("A to B", () => this.#viewer);
    this.root.append(this.#itemMenu.list, this.#stretchMenu.list);
    this.#dialog = new DecoderDialog({
      decoding: () => ({ analyses: this.#decoding.decode?.analyses ?? null, aliases: this.#decoding.decode?.aliases ?? null, progress: this.#decoding.decode?.progress ?? [] }),
      change: (c) => this.#decoding.readerChange((d) => d.change(c)),
      rank: (typed, choices) => rank(typed, choices),
      load: (module) => loadDecoders(module),
      names: () => this.#plot.shownNames,
      hidden: () => this.#hidden().filter((name) => !this.#broughtBack.has(name)),
      show: (name) => this.#bringBack(name),
    });
    this.root.append(this.#dialog.el);
    this.#addRow.prepend(icon("plus"));
    this.#addRow.addEventListener("click", () => void this.#decoding.addDecoder(() => this.#addRow));
    this.#plot = new Plot(this.root.querySelector<HTMLCanvasElement>("canvas.drawing")!, {
      axis: true,
      lanes: 3,
      rowHeight: 28,
      analogHeight: 72,
      openMark: true,
      noteRules: false,
      labelPx: 12,
    }, {
      onError: (e) => this.fail(e),
      onRange: () => this.#layout(true),
      onRecovered: (m) => this.forgetProblem(m),
      onStall: (ms) => this.waiting(ms),
      onDraw: () => {
        this.#followFit();
        this.#strip.follow();
        this.#flags.follow();
        this.#rows.follow();
        this.#shelf.follow();
        this.#decoding.placeSelected();
        this.#drawHead();
        this.#drawn();
        this.#rehover();
        this.#editor.placeTrims();
        this.#prober.probeIfMoved();
      },
    });
    this.#decoding = new Decoding({
      element: this,
      root: this.root,
      plot: this.#plot,
      shelf: this.#shelf,
      dialog: this.#dialog,
      loaded: () => this.#loaded,
      current: () => this.#current,
      shape: () => this.#editor.shaped,
      open: () => this.open,
      hoverColumn: () => this.#hoverColumn,
      layout: (force) => this.#layout(force),
      cite: (id, lane) => this.#rows.cite(id, lane),
      reach: (id, lane) => this.#scrolling(() => this.#rows.reach(id, lane)),
      viewChanged: () => this.#viewChanged(),
      clamped: (w) => this.#clamped(w),
      around: (start, end, length) => this.#around(start, end, length),
      setWindow: (start, end) => this.setWindow(start, end),
      settled: () => this.settled(),
      placeCursorAt: (tick) => this.#placeCursorAt(tick),
      decodersChanged: () => this.#persistence.decodeChanged(),
      renderKinds: () => this.#renderKinds(),
      renderSteps: () => this.#renderSteps(),
      reselected: () => this.#rehover(),
      picked: () => this.#stepFromItem(),
      say: (text) => this.#say(text),
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
      recovered: (m) => this.forgetProblem(m),
    });
    this.#rows = new RowsList({
      plot: this.#plot,
      plotBox: this.#plotBox,
      root: this.root,
      info: () => this.#loaded?.info ?? null,
      analyses: () => this.#decoding.decode?.analyses ?? null,
      article: () => this.#article,
      shaping: () => this.shaping,
      channels: () => this.getAttribute("channels"),
      setChannels: (names) => this.setAttribute("channels", names),
      ordered: (channel) => this.#editor.ordered(channel),
      edit: (k, back) => this.#dialog.openEdit(k, back),
      pointer: () => this.#prober.pointer,
      layout: () => this.#layout(true),
    });
    this.#strip = new Strip(this.root, {
      plot: this.#plot,
      edges: () => this.#persistence.edges ?? this.#plot.layout!,
      info: () => this.#loaded?.info ?? null,
      whole: () => ({ start: this.#start(), end: this.#extent() }),
      marks: () => ({
        errors: this.#plot.decoded.errors ?? NO_ERRORS,
        searched: this.#decoding.searched,
        listed: this.#shelf.starts,
        picked: middleOf(this.#decoding.selectedFull ?? this.#noteAt(this.#plot.focus)),
        cursors: this.#plot.cursors,
      }),
      holds: () => this.#persistence.id === null,
      go: (to, glide) => this.#go(to, glide),
      zoom: (factor) => this.#zoomBy(factor, null),
      wheeled: (e, tick) => {
        const l = this.#plot.layout;
        const { start, end } = this.#plot.target;
        const at = Math.max(0, Math.min(1, (tick - start) / (end - start)));
        if (l) this.#wheeled(e, l.plotLeft + at * (l.plotRight - l.plotLeft), this.#wheelZooms || this.#wheelAtOnce(), null);
      },
      leads: () => (this.#persistence.id === null ? this.#trail.leads : [false, false]),
      travel: (way) => this.#travel(way),
      // A persistence view showing takes it, as it takes the keys.
      fit: () => void (this.#persistence.fit() || this.#fit()),
      all: () => (this.#persistence.id === null ? "The whole capture" : "Fit the window around each occurrence"),
    });
    this.#plot.flagsOver = true;
    this.#flags = new Flags(this.root, {
      plot: this.#plot,
      info: () => this.#loaded?.info ?? null,
      grab: (which, e) => this.#grabCursor(which, e),
      drag: (e) => this.#dragged(e),
      drop: (e) => this.#dropped(e),
      put: (which, tick) => this.#goTo(which, tick),
      tools: () => this.#flagTools(),
      boundary: () => this.#viewer,
      back: () => this.#plotBox.focus(),
    });
    const trackUnder = (on: { readonly analysis: number } | null) => on && this.#plot.trackAt(on.analysis);
    this.#label = new PointerLabel({
      plot: this.#plot,
      plotBox: this.#plotBox,
      headAt: () => this.#headAt(),
      root: this.root,
      pointer: () => this.#prober.pointer,
      forgetPointer: () => (this.#prober.pointer = null),
      hideProbe: () => this.#prober.hide(),
      hoverBox: () => this.#hoverBox,
      hoverColumn: () => trackUnder(this.#hoverColumn),
      hoverStop: () => {
        const track = trackUnder(this.#hoverStop);
        return track && { ...track, said: this.#hoverStop!.said };
      },
      hoverNote: () => {
        const l = this.#plot.layout;
        const a = l && this.#noteAt(this.#plot.hoverNote);
        // What the shelf says already isn't said again over the rows.
        if (!a || this.#shelf.showsNote(a.id)) return null;
        const info = this.#loaded!.info;
        const time = (t: number) => formatInterval(t, info.timebase, readingStep(info));
        const when = a.end !== null && a.end > a.start ? `${time(a.start)} to ${time(a.end)}` : time(a.start);
        const words = noteText(a);
        return { top: l.laneTop + this.#headAt(), height: l.laneHeight, said: words ? `${when} · ${words}` : when, text: a.text?.trim() || null };
      },
    });
    this.#prober = new Prober(
      this.#plot,
      () => this.#loaded,
      (r) => this.#label.shown(r),
      () => !!this.#drag?.moved || !!this.#pinch,
    );
    this.#editor = new ShapingEditor({
      plot: this.#plot,
      plotBox: this.#plotBox,
      root: this.root,
      loaded: () => this.#loaded,
      current: () => this.#current,
      setLoaded: (l) => {
        const moved = l.annotations !== this.#loaded?.annotations;
        this.#loaded = l;
        // A note on one channel moves with it while the view shapes.
        if (moved) {
          this.#decoding.aliased();
          this.#writer.shaped();
        }
      },
      hideProbe: () => this.#prober.hide(),
      local: (e) => this.#local(e),
      snapped: (x, row) => this.#snapped(x, [this.#plot.trackOf(row)]).tick,
      layout: () => this.#layout(true),
      pan: (ticks) => this.#panBy(ticks),
      channels: () => this.getAttribute("channels"),
      reorder: (channel, to) => ("y" in to ? this.#rows.moveTo(channel, to.y) : this.#rows.moveBy(channel, to.by)),
      shapeSettled: () => {
        this.#decoding.shapeSettled();
        this.#persistence.shapeSettled();
        this.#flags.follow();
        this.#pairs.refresh();
        void this.#measureList.render();
      },
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
    });
    this.#pairs = new PairReadout({
      loaded: () => this.#loaded,
      name: (i) => this.#plot.shownName(this.#loaded!.info.channels[i]),
      cursors: () => this.#plot.cursors,
      cursorsOn: () => this.#on,
      digital: () => this.#digital.map((t) => t.index),
      shape: () => {
        const channels = this.#loaded!.info.channels;
        return this.#editor.shaped.map(({ channel, by, keep }) => ({ channel: channels.findIndex((c) => c.name === channel), by, keep }));
      },
      goToPair: ([a, b], from, to) => this.#writer.leave(() => this.#goToPair(a.channel, from, b.channel, to)),
      stepsChanged: (chosen) => this.#renderKinds(chosen ? PAIR_KIND : null),
      say: (text) => this.#say(text),
      fail: (e) => this.fail(e),
    });
    pairs.append(this.#pairs.el);
    this.#persistence = new PersistenceView({
      root: this.root,
      plotBox: this.#plotBox,
      viewer: this.#viewer,
      key: this.#key,
      readout: () => this.#shelf.foot.el,
      // The timeline's: the view keeps its height.
      height: () => this.#scroll.getBoundingClientRect().height + this.#shelf.height,
      given: () => this.#givenHeight() !== null,
      home: (around) => around,
      wheelAtOnce: () => this.#wheelAtOnce(),
      loaded: () => this.#loaded,
      palette: () => this.palette,
      annotations: async () => {
        const l = this.#loaded!;
        return l.annotations.partial ? readAnnotations(l.src, this.getAttribute("annotations"), this.#annotationsText, null) : l.annotations;
      },
      decode: () => this.#decoding.decode,
      shaped: () => this.#editor.shaped.length > 0,
      shownName: (name) => this.#plot.shownName({ name }),
      fitKey: () => this.#fitKey(),
      timelineKey: () => {
        this.#keyShown = null;
        this.#renderKey();
      },
      laid: () => {
        this.#strip.stand();
        this.#strip.follow();
      },
      label: (said) => {
        this.#persistenceSaid = said;
        this.#labelPlot();
        this.#flags.el.hidden = said !== null;
        this.#strip.follow();
      },
      hint: () => this.#hint(),
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
      recovered: (m) => this.forgetProblem(m),
    });
    this.#resize = new ResizeObserver(() => this.#sized());
    const on = (sel: string, f: () => void) => this.root.querySelector(sel)!.addEventListener("click", f);
    on(".toggle", () => {
      this.open = !this.open;
      this.update();
    });
    // The zoom steps, which the plot's keys and the wheel also make, in the toolbar's menu. Then
    // adding a decoder, and the recording's settings in place of the reader's, and back.
    const more = new Menu(
      "toolbar",
      "More for the view",
      () => {
        const a = this.#decoding.decode?.analyses ?? null;
        const cannot = this.#decoding.cannot;
        const all = this.#hidden();
        const hidden = all.length - this.#broughtBack.size;
        const show = `Show ${hidden} hidden channel${hidden === 1 ? "" : "s"}`;
        return [
          // A persistence view showing takes them, as it takes the keys.
          { label: "Zoom in", keys: "ArrowUp", shows: "↑", run: () => this.#persistence.zoom(1 / 1.6) || this.#zoomBy(1 / 1.6, null) },
          { label: "Zoom out", keys: "ArrowDown", shows: "↓", run: () => this.#persistence.zoom(1.6) || this.#zoomBy(1.6, null) },
          ...(all.length > 0 ? [{ label: hidden === 0 ? `Hide ${all.length === 1 ? "it" : "them"} again` : show, run: () => this.#bringBack(...(hidden === 0 ? [] : all)) }] : []),
          { label: "Save a picture", disabled: !this.#loaded, title: "The plot as it stands, as a PNG", run: () => void this.#savePicture() },
          ...(this.hasAttribute("download") ? [{ label: "Export…", title: "As a VCD or a sigrok session file", ...this.#exports(() => more.button) }] : []),
          { label: "Add decoder…", disabled: !this.#loaded || cannot !== null, why: cannot ?? undefined, run: () => void this.#decoding.addDecoder(() => more.button) },
          {
            label: a?.mine ? "Use my settings" : "Use the recording's settings",
            // A recording without tables has no settings of its own to go back to.
            disabled: !a || (!a.differs && !a.mine) || (!a.recordingTables && !a.mine),
            run: () => {
              if (a) void this.#decoding.readerChange((d) => d.useRecordingAll(!a.mine));
            },
          },
        ];
      },
      () => this.#viewer,
    );
    this.root.querySelector(".toolbar .group")!.append(more.button);
    this.root.append(more.list);
    // A scroll in here reaches no listener of the page's.
    this.#scroll.addEventListener("scroll", this.#onScrolled, { passive: true });
    on(".further button", () => this.#scroll.scrollBy({ top: this.#scroll.clientHeight * 0.8, behavior: reducedMotion() ? "auto" : "smooth" }));
    on(".prev", () => this.#stepBy(-1));
    on(".next", () => this.#stepBy(1));
    this.#kind.addEventListener("change", () => {
      if (this.#kind.value !== ITEM_KIND && this.#kind.value !== PAIR_KIND) this.#annotationKind = this.#kind.value;
      this.#stepIndex = -1;
      this.#renderSteps();
    });
    this.#listen();
  }

  override connectedCallback(): void {
    super.connectedCallback();
    this.#resize.observe(this.#plotBox);
    this.#resize.observe(this.#scroll);
    if (this.parentElement) this.#outside.observe(this.parentElement);
    this.#keyRoom.observe(this.#key);
    // On lines of its own its width doesn't tell when they leave it room.
    this.#keyRoom.observe(this.root.querySelector(".steps")!);
    this.#seen.observe(this);
    registryEvents.addEventListener("tickwave-head", this.#onHead);
    viewCame();
    this.#label.forget();
    addEventListener("scroll", this.#label.onScroll, { capture: true, passive: true });
    addEventListener("scroll", this.#onScrolled, { capture: true, passive: true });
    addEventListener("keydown", this.#onPageKey);
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#resize.disconnect();
    this.#outside.disconnect();
    this.#keyRoom.disconnect();
    this.#seen.disconnect();
    registryEvents.removeEventListener("tickwave-head", this.#onHead);
    removeEventListener("scroll", this.#label.onScroll, { capture: true });
    removeEventListener("scroll", this.#onScrolled, { capture: true });
    removeEventListener("keydown", this.#onPageKey);
    this.#files.close(false);
    this.#closeExport();
  }

  protected override left(): void {
    // The fold first, which the decode feeds.
    this.#persistence.letGo();
    this.#decoding.decode?.close();
  }

  get #src(): URL | null {
    const s = this.getAttribute("src");
    return s ? absolute(s) : null;
  }

  get open(): boolean {
    return this.hasAttribute("open");
  }

  set open(v: boolean) {
    this.toggleAttribute("open", !!v);
  }

  /** The `values` attribute: `"fit"` keeps each analog row's values fitted. Null removes it. */
  get values(): string | null {
    return this.getAttribute("values");
  }

  set values(v: string | null) {
    this.reflect("values", v);
  }

  /**
   * The recording's own title and facts, and whether the page's slotted text matches them. Null
   * until the view has the head, and any stored view its facts wait on, and has compared.
   */
  get summary(): Summary | null {
    return this.#summary;
  }

  /**
   * The id of the persistence view shown in place of the timeline, which comes back as it was once
   * this is null (ANNOTATIONS.md, "Persistence"). Reflects the `persistence` attribute.
   */
  get persistence(): string | null {
    return this.getAttribute("persistence");
  }

  set persistence(v: string | null) {
    this.reflect("persistence", v);
  }

  /** The persistence views the sidecar declares that hold to the rules, in file order, each its id
   * and label: none until the sidecar is in. */
  get persistences(): { id: string; label: string }[] {
    const tables = this.#loaded?.annotations.declared.persistences ?? [];
    return tables.map((t) => ({ id: t.id, label: tableLabel(t, (name) => this.#plot.shownName({ name })) }));
  }

  /** The visible span in ticks. Setting it, to a span or as the attribute gives one, sets the
   * `window` attribute. */
  get window(): { start: number; end: number } {
    return { ...this.#plot.target };
  }

  set window(v: string | { readonly start: number; readonly end: number } | null) {
    this.reflect("window", typeof v === "object" ? v && `${Math.round(v.start)} ${Math.round(v.end)}` : v);
  }

  /** Cursors A and B in ticks; null where one is not placed. */
  get cursors(): { a: number | null; b: number | null } {
    return { ...this.#plot.cursors };
  }

  /** The span from A to B in ticks, whichever comes first; null unless both are placed, apart. */
  get selection(): { start: number; end: number } | null {
    const { a, b } = this.#plot.cursors;
    return a === null || b === null || a === b ? null : { start: Math.min(a, b), end: Math.max(a, b) };
  }

  /** Sets A and B on the span's ends, held to the capture, as a drag along the time axis does, and
   * tells the page with `tickwave-select`; null, or a span with no length, takes both away. Set
   * before the recording is in, it applies once it is. */
  set selection(v: { readonly start: number; readonly end: number } | null) {
    const ends = v ? [Math.round(v.start), Math.round(v.end)].sort((x, y) => x - y) : [];
    if (!ends.every(Number.isSafeInteger)) throw new TypeError("selection takes {start, end} in ticks, or null");
    const marks = ends[0] === ends[1] ? { a: null, b: null } : { a: ends[0], b: ends[1] };
    this.#pageSet.selection = marks;
    if (this.#current) this.#setStretch(marks);
    this.queueUpdate();
  }

  /**
   * The sidecar's hand-written file as text, in place of the file at `annotations`, whose
   * includes it still reads. Set by a page that edits the annotations: the view redraws them and
   * keeps its place and cursors, and keeps the annotation lane while it is set. Null
   * goes back to the file.
   */
  get annotationsText(): string | null {
    return this.#annotationsText;
  }

  set annotationsText(v: string | null) {
    const text = v ?? null;
    if (text === this.#annotationsText) return;
    this.#annotationsText = text;
    this.#plot.keepLane = text !== null || this.#laneKept;
    this.#annotating = this.#reannotate();
  }

  /**
   * Whether the view shapes its recording, as the convert flow does before the recording is written
   * again: each row gets a grip in the names column that moves the channel in time (sideways) or
   * among the rows (up or down), and handles at its data's ends that trim it. An annotation on one
   * channel is drawn moved with it. Nothing changes the recording; `shape` says what the reader did.
   */
  get shaping(): boolean {
    return this.hasAttribute("shaping");
  }

  set shaping(v: boolean) {
    this.toggleAttribute("shaping", !!v);
  }

  /**
   * Each channel's shape, by its name: `offset`, the ticks it is moved by, and `keep`, the part of
   * its own data kept (`{from, to}` in the recording's ticks, before the move), or null for all of
   * it. A group's alignment is not in the offset: see `aligns`. Setting it moves and trims the
   * channels it names. The rows' order is `channels`, by name, which a move up or down rewrites.
   */
  get shape(): Record<string, ChannelShape> {
    return this.#editor.shape;
  }

  set shape(v: Record<string, ChannelShape>) {
    this.#pageSet.shape = { ...this.#pageSet.shape, ...v };
    this.#giving(() => (this.#editor.shape = v || {}));
  }

  /**
   * The name each channel shows under, by its recorded name, as a page renaming it has it: the
   * names column, the summary's facts, the readout, the controls' names and the decoder dialog's
   * channel choices give it. Nothing else changes: the recording, `shape`, `groups`, `channels`,
   * the sidecar's annotations, the decoders' inputs and the events keep the recorded name, but for
   * `tickwave-summary`, which gives the summary's facts, and `persistences` and
   * `tickwave-persistences`, whose labels name channels as shown. A name left empty, or set to the
   * recorded one, shows the recorded one.
   */
  get names(): Record<string, string> {
    return Object.fromEntries(this.#plot.shownNames);
  }

  set names(v: Record<string, string>) {
    const shown = new Map(Object.entries(v || {}).filter(([k, n]) => typeof n === "string" && n !== "" && n !== k));
    const was = this.#plot.shownNames;
    if (shown.size === was.size && [...shown].every(([k, n]) => was.get(k) === n)) return;
    this.#plot.shownNames = shown;
    this.#renderSummary();
    this.#dialog.refresh();
    this.#decoding.namesChanged();
    if (!this.#loaded) return;
    if (this.#annotated) this.tellPersistences(this.persistences);
    // The names column takes the widest name.
    this.#layout(true);
    this.#plot.invalidate();
    this.#shelf.notesChanged();
    void this.#measureList.render();
  }

  /**
   * Channels that belong together, such as each input of a merge, each under a head row with its
   * name. A channel in no group has no head. While the view shapes, a head's grip moves its whole
   * group in time (`aligns`), and a channel's grip moves its row only among its group's rows.
   */
  get groups(): readonly ChannelGroup[] {
    return this.#editor.groups;
  }

  set groups(v: readonly ChannelGroup[]) {
    this.#editor.groups = v || [];
  }

  /** Each group's alignment, by its name: the ticks every channel in it is moved by, positive later,
   * on top of each channel's own offset. Setting it moves the groups it names. */
  get aligns(): Record<string, number> {
    return this.#editor.aligns;
  }

  set aligns(v: Record<string, number>) {
    this.#pageSet.aligns = { ...this.#pageSet.aligns, ...v };
    this.#giving(() => (this.#editor.aligns = v || {}));
  }

  /** Sets what the recording shown takes at once. Why it can't waits for the update, as it may be
   * for another recording. */
  #giving(set: () => void): void {
    this.queueUpdate();
    try {
      set();
    } catch (e) {
      this.#pageSet.refused = e;
    }
  }

  /** The annotations again, from the text or the file, over the recording already shown. */
  async #reannotate(): Promise<void> {
    const l = this.#loaded;
    // A load under way reads the text once it has the recording.
    if (!l) return;
    const seq = ++this.#textSeq;
    const key = this.#loadKey;
    this.#readSpans = [];
    const span = this.#annotationSpan();
    const annotations = await loadAnnotations(l.src, this.getAttribute("annotations"), this.#annotationsText, span);
    // Shaped meanwhile, the recording is the same one, moved.
    const now = this.#loaded;
    if (seq !== this.#textSeq || !now || this.#loadKey !== key) return;
    if (annotations.partial) this.#readSpans.push(span);
    // Set while the load reads the file it stands in for, the text's are the view's.
    this.#annotated = true;
    this.#reannotated(now, annotations);
  }

  /** `l`, the recording shown, has `annotations` now: the note in focus stays, and the stepper
   * where it was. */
  #reannotated(l: Loaded, annotations: Resolved): void {
    const at = this.#ofKind()[this.#stepIndex]?.id;
    this.#plot.emptyLane = annotations.errors.length === 0 ? EMPTY_LANE : null;
    this.#loaded = { ...l, annotations: this.#editor.annotate(annotations) };
    this.reportSidecar(annotations);
    this.#apply(this.#plot.focus);
    this.#stepIndex = at === undefined ? -1 : this.#ofKind().findIndex((a) => a.id === at);
    this.#renderSteps();
  }

  protected override get storedColour(): Colour | null {
    return this.#loaded?.annotations.declared.view?.colour ?? null;
  }

  protected override pixelRatioChanged(): void {
    this.#layout(true);
    if (this.#prober.pointer) this.#prober.probe();
    this.#persistence.sized();
  }

  protected paletteChanged(): void {
    this.#plot.palette = this.palette;
    this.#renderKey();
    if (this.#loaded) this.#layout(true);
    this.#persistence.restyle();
  }

  /** The canvas takes the new face in the frame the page's colours change, not the next. */
  protected override faceTurned(): void {
    super.faceTurned();
    this.#plot.drawNow();
  }

  /** The recording shown, while it is the one the attributes name. A recording just set is taken up in a
   * microtask, and by a closed view once it opens: until then the last one is loaded. */
  get #current(): Loaded | null {
    const asked = this.#askedNow();
    return this.#askedKey === asked && this.#loadKey === asked ? this.#loaded : null;
  }

  protected update(): void {
    if (this.shaping !== this.#editor.on) this.#editor.setShaping(this.shaping);
    const fit = this.getAttribute("values") === "fit";
    if (fit !== this.#valuesFit) this.#keepFitted(fit);
    const open = this.open;
    this.#viewer.hidden = !open;
    if (open) this.#shelf.foots();
    this.#renderSummary();
    if (open && !this.#wasOpen) this.emit("tickwave-open", { src: this.getAttribute("src") });
    this.#wasOpen = open;
    const src = this.getAttribute("src");
    this.showsRecording(open ? src : null);
    const annotations = this.getAttribute("annotations");
    const key = this.#askedNow();
    // Another recording or sidecar starts without the last one's notice, collapsed or not. The
    // next Open loads it afresh, so a sidecar's problems come back with it.
    const given = this.#pageSet;
    this.#pageSet = {};
    if (key !== this.#askedKey) {
      this.#askedKey = key;
      this.#loadKey = "";
      this.clearProblems();
    }
    this.#pendingFor ??= src;
    if (src !== this.#askedSrc) {
      if (this.#askedSrc !== null) {
        if (this.#pendingFor !== src) this.#pendingWindow = null;
        this.#pendingMarks = given.selection ?? null;
        this.#editor.otherRecording(given.shape ?? null, given.aligns ?? null);
        this.#decoding.otherRecording();
      }
      this.#askedSrc = src;
    } else if (given.refused !== undefined) this.fail(given.refused);
    if (given.selection && !this.#loaded) this.#pendingMarks = given.selection;
    if (given.recipe !== undefined) this.#decoding.recipe = given.recipe;
    if (given.item !== undefined) this.#decoding.selectedItem = given.item;
    if (!open) {
      this.#fetchHead();
      return;
    }
    if (!src) return;
    if (key !== this.#loadKey) {
      this.#loadKey = key;
      this.#loaded = null;
      this.#persistence.reload();
      this.#readyFired = false;
      this.#annotated = false;
      this.forgetPersistences();
      this.#plot.emptyLane = null;
      this.clearProblems();
      const text = this.#annotationsText;
      // The recording draws from its footer while its annotations are read, which a bundled
      // sidecar's are from the file, unless the view opens at one of them. Their lane keeps its
      // room from the first draw where some are expected, so nothing moves when they land.
      const at = parseWindow(this.getAttribute("window"))?.kind === "annotation";
      if (text === null) sidecarAhead(src, annotations);
      const head = loadHead(src);
      this.opening(head);
      this.#loading = head.then(
        async (head) => {
          if (this.#loadKey !== key) return null;
          this.#laneKept = text !== null || annotations !== null || head.info.bundled === true;
          this.#plot.keepLane = this.#laneKept;
          const first = (l: Loaded) => {
            this.#loaded = this.#editor.wrap(l);
            // With another sidecar alone, a reader who has moved on from the window it gives stays.
            if (l.src.href !== this.#shownSrc || this.#unmoved) this.#windowAttr = null;
            this.#apply();
            if (this.#editor.on) this.#editor.applyPending();
          };
          // A downloaded file opened with nothing said of it shows the view it stores from its
          // first frame: what its bundle declares is read first, the bundle alone. So does one
          // that holds a decode record, whose bundle's `[[decode]]` tables lay out its tracks from
          // the first frame. A page that gives a sidecar, channels or a window draws from the footer
          // at once, as ever, and a stored view in its sidecar applies when the sidecar lands.
          const bundleFirst = head.info.bundled === true && text === null && annotations === null;
          const holds =
            !at && bundleFirst && (head.info.decodeRecorded === true || (!this.hasAttribute("channels") && !this.hasAttribute("window")));
          let early: Resolved | null = null;
          if (holds) {
            early = await loadAnnotations(head.src, annotations, text, BUNDLE_ONLY);
            if (this.#loadKey !== key) return null;
            this.#settleStored(this.#storedKey(head.src), early.declared.view);
            first({ ...head, annotations: early });
          } else if (!at) first({ ...head, annotations: indexAnnotations([]) });
          // A sidecar's text set meanwhile reads its own annotations over the drawn recording. A
          // bundled one's are read for the span drawn, or whole for a view that opens at one.
          const seq = this.#textSeq;
          this.#readSpans = [];
          const span = at ? null : this.#annotationSpan();
          const list = early && !early.partial ? early : await loadAnnotations(head.src, annotations, text, span);
          if (span && list.partial) this.#readSpans.push(span);
          if (this.#loadKey !== key) return null;
          this.#annotated = true;
          this.#settleStored(this.#storedKey(head.src), list.declared.view);
          if (!at && this.#textSeq !== seq) return this.#loaded;
          this.#plot.emptyLane = list.errors.length === 0 ? EMPTY_LANE : null;
          if (at) first({ ...head, annotations: list });
          else {
            this.#loaded = { ...this.#loaded!, annotations: this.#editor.annotate(list) };
            this.#apply();
          }
          this.reportSidecar(list);
          if (this.#annotationsText !== text) this.#annotating = this.#reannotate();
          // The view may have moved past the span read while it was read.
          else this.#readMore();
          return this.#loaded;
        },
        (e) => {
          // A load the view has moved on from says nothing about the one it shows now. A failed
          // one is not kept: the next update, an Open or a show(), tries again.
          if (this.#loadKey !== key) return null;
          this.#loadKey = "";
          this.fail(e);
          return null;
        },
      );
      return;
    }
    this.#apply();
  }

  /** Whether the view stands where it opened: neither the page nor the reader has moved it. */
  get #unmoved(): boolean {
    const { start, end } = this.#plot.target;
    return this.#opened !== null && start === this.#opened.start && end === this.#opened.end;
  }

  /** The recording and the sidecar the attributes name; empty for no recording. */
  #askedNow(): string {
    const src = this.getAttribute("src");
    return src ? `${src}\n${this.getAttribute("annotations") ?? ""}` : "";
  }

  /** A collapsed view on screen fetches its recording's head, and only that. */
  #fetchHead(): void {
    const src = this.#src;
    if (!src || !this.#inView || this.open) return;
    infoFor(src).catch((e) => {
      if (this.#src?.href === src.href) this.fail(e);
    });
    this.#readStored(src);
  }

  /**
   * The channels the view opens with: those the page's `channels` attribute names, else those the
   * recording's stored view does (ANNOTATIONS.md, "The stored view"), else null for every one.
   */
  #channelsOpened(stored: StoredView | null): string[] | null {
    const given = parseChannels(this.getAttribute("channels"));
    return given ?? (stored?.channels ? [...stored.channels] : null);
  }

  /** The channels the recording's stored view leaves out, in the recording's order. None where the
   * page's `channels` attribute chose: what that leaves out is the page's to say. */
  #hidden(): string[] {
    const l = this.#loaded;
    const stored = l?.annotations.declared.view?.channels;
    if (!l || !stored || parseChannels(this.getAttribute("channels")) !== null) return [];
    return l.info.channels.map((c) => c.name).filter((name) => !stored.includes(name));
  }

  /** Shows `names` of the channels the stored view hides beside those shown already, the last of
   * them in sight, or with none, hides them all again: the window stays. */
  #bringBack(...names: string[]): void {
    this.#broughtBack = new Set(names.length > 0 ? [...this.#broughtBack, ...names] : []);
    this.update();
    const last = this.#loaded?.info.channels.findIndex((c) => c.name === names.at(-1)) ?? -1;
    if (last >= 0) this.#rows.show(last);
  }

  /**
   * A collapsed view's facts count the channels it opens with, so where the page names none, it
   * reads what the sidecar declares: a bundle's alone, no part of it.
   */
  #readStored(src: URL): void {
    const annotations = this.getAttribute("annotations");
    const key = this.#storedKey(src);
    if (this.hasAttribute("channels") || this.#storedRead?.key === key) return;
    this.#storedRead = { key, view: null, settled: false };
    sidecarAhead(src.href, annotations);
    void infoFor(src)
      .then((info) => (annotations !== null || info.bundled === true ? loadAnnotations(src, annotations, null, BUNDLE_ONLY) : null))
      .then(
        (r) => this.#settleStored(key, r?.declared.view ?? null),
        () => this.#settleStored(key, null),
      );
  }

  #storedKey(src: URL): string {
    return `${src.href}\n${this.getAttribute("annotations") ?? ""}`;
  }

  /** `view` is the stored view read for `key`'s recording and sidecar; the summary counts by it.
   * One read for a recording or sidecar the view has moved on from is dropped. */
  #settleStored(key: string, view: StoredView | null): void {
    const src = this.#src;
    if (!src || this.#storedKey(src) !== key) return;
    const was = this.#storedRead;
    if (was?.key === key && was.settled && was.view === view) return;
    this.#storedRead = { key, view, settled: true };
    this.#renderSummary();
  }

  /**
   * Whether the facts wait on a stored view still to be read: the page names no channels, and the
   * sidecar it names, or the recording's bundle, may store some. A bundle's view can't be told
   * from the head, so every bundled recording's facts wait for its bundle to be read.
   */
  #storedPending(src: URL, info: RecordingInfo): boolean {
    if (this.hasAttribute("channels") || (this.getAttribute("annotations") === null && info.bundled !== true)) return false;
    const read = this.#storedRead;
    return !(read?.key === this.#storedKey(src) && read.settled);
  }

  /**
   * The view's own title and facts, under whatever text the page slotted over them. Once the head is
   * in, a page's text that says otherwise is warned of in the console, since the page shows it.
   */
  #renderSummary(): void {
    const src = this.#src;
    const action = this.open ? "Close" : "Open";
    this.#toggle.textContent = action;
    if (!src) {
      this.#setSummary(null);
      return;
    }
    // Collapsed, the view shows what is here; the head arrives once the view scrolls into sight.
    const info = peekInfo(src);
    const whole = info?.title ?? fileNameOf(src);
    const title = shownTitle(whole);
    // The facts count the channels the view opens with, so they wait for a stored view still being
    // read, as they wait for the head: no fact shown, compared or sent before them.
    const pending = info !== null && this.#storedPending(src, info);
    const read = this.#storedRead?.key === this.#storedKey(src) ? this.#storedRead.view : null;
    const stored = this.#loaded?.annotations.declared.view ?? read;
    const facts = info && !pending ? summaryFacts(info, channelIndices(info, this.#channelsOpened(stored)).indices, this.#plot.shownNames) : [];
    const factsText = facts.map(([, text]) => text).join("; ");
    // Only when they change: new fallback text in a slot with nothing assigned is a slotchange,
    // which renders the summary again.
    if (this.#titleSlot.textContent !== title) this.#titleSlot.textContent = title;
    if (this.#factsSlot.textContent !== factsText) {
      this.#factsSlot.replaceChildren(
        ...facts.flatMap(([name, text], i) => [...(i > 0 ? [part("fact-separator", "; ")] : []), part(`fact ${name}`, text)]),
      );
    }
    const pageTitle = slotted(this.#titleSlot);
    // A page with several views has several of these buttons: each names its recording.
    this.#toggle.setAttribute("aria-label", `${action} ${pageTitle ?? title}`);
    this.#renderDownloads(src, pageTitle ?? title);
    if (!info || pending) {
      this.#setSummary(null);
      return;
    }
    let matches = true;
    for (const [what, page, own] of [
      ["title", pageTitle, whole],
      ["facts", slotted(this.#factsSlot), factsText],
    ] as const) {
      if (page === null || page === collapse(own)) continue;
      matches = false;
      const warning = `tickwave-view${this.id ? `#${this.id}` : ""} src="${this.getAttribute("src")}": the page's ${what} "${page}" ${what === "title" ? "differs" : "differ"} from the recording's, "${shownTitle(own)}"`;
      if (!this.#warned.has(warning)) {
        this.#warned.add(warning);
        console.warn(warning);
      }
    }
    this.#setSummary({ title: whole, facts: factsText, matches });
  }

  /**
   * With `download`, a link that saves the recording and, where the page names a sidecar, a button
   * that lists its files to save, as served: a bundled file carries its sidecar already. Nothing is
   * fetched until a link is clicked, and the sidecar's hand-written file, for the files it
   * includes, not before the list first opens unless the view has read it. A local file registered
   * with the page links its blob, and lists the sidecar files it came with; a merge preview, which
   * has no file, links none.
   */
  #renderDownloads(src: URL, title: string): void {
    const file = this.root.querySelector<HTMLAnchorElement>(".summary a.download")!;
    const on = this.hasAttribute("download") && (src.protocol === "blob:" ? isRegistered(src) : true) && !isMergePreview(src);
    const show = (a: HTMLAnchorElement, url: URL | null, label: string) => {
      a.hidden = url === null;
      if (url === null) return;
      if (a.href !== url.href) a.href = url.href;
      a.download = url.protocol === "blob:" ? (registeredName(url) ?? "") : fileNameOf(url);
      a.setAttribute("aria-label", label);
    };
    const annotations = this.getAttribute("annotations");
    const local = src.protocol === "blob:" ? registeredSidecar(src) : [];
    let files: SidecarFiles | null = null;
    if (on && annotations !== null) files = { kind: "served", toml: absolute(annotations), recording: src };
    else if (on && local.filter((f) => f.name.endsWith(".toml")).length === 1) files = { kind: "local", files: local };
    // One control for the job: the recording's link alone, or a menu of it and its sidecar's files.
    show(file, on && !files ? src : null, `Download ${title}`);
    const recording = on ? { name: src.protocol === "blob:" ? (registeredName(src) ?? title) : fileNameOf(src), href: src.href } : null;
    this.#files.set(files, title, recording);
  }

  #setSummary(s: Summary | null): void {
    const was = this.#summary;
    if (s === was || (s && was && s.title === was.title && s.facts === was.facts && s.matches === was.matches)) return;
    this.#summary = s;
    if (s) this.emit("tickwave-summary", s);
  }

  /** Shows what is loaded; other annotations of the recording keep the note `keep` in focus. */
  #apply(keep: string | null = null): void {
    const l = this.#loaded;
    if (!l) return;
    this.#renderSummary();
    this.#labelPlot();
    if (l.src.href !== this.#shownSrc) this.#broughtBack = new Set();
    const opened = channelIndices(l.info, this.#channelsOpened(l.annotations.declared.view));
    for (const m of opened.missing) this.fail(new Error(`no channel ${m}`));
    const added = channelIndices(l.info, this.#hidden().filter((name) => this.#broughtBack.has(name))).indices;
    const indices = [...opened.indices, ...added];
    const channelsKey = `${l.src.href}\n${opened.indices.join(" ")}`;
    if (channelsKey !== this.#channelsKey) this.#rows.reordered();
    this.#channelsKey = channelsKey;
    const recordingKey = `${l.src.href}\n${indices.join(" ")}`;
    const fresh = recordingKey !== this.#recordingKey;
    if (fresh) {
      this.#recordingKey = recordingKey;
      const other = l.src.href !== this.#shownSrc;
      const was = this.window;
      const whole = other || (was.start <= this.#start() && was.end >= this.#extent());
      const unmoved = other || this.#unmoved;
      const rows = `${l.src.href}\n${[...opened.indices].sort((a, b) => a - b).join(" ")}`;
      this.#plot.setRecording(l.source, l.info, indices);
      // Other rows keep the view's place, but for one of the whole recording, which follows how far
      // they reach. The same rows in another order, as a move up or down makes, or with the hidden
      // ones under them, change nothing.
      if (rows !== this.#rowSet) {
        this.#plot.view = whole ? { start: this.#start(), end: this.#extent() } : this.#clamped(was);
        if (unmoved) this.#opened = this.window;
      }
      this.#rowSet = rows;
      if (other) {
        this.#storedSpanAt = "";
        this.#writer.reset();
        // A list opened while the first one loads stays.
        if (this.#shownSrc !== "") this.#shelf.reset();
        this.#shownSrc = l.src.href;
        this.#forget();
      }
    }
    // Another sidecar for the same recording: its lane, its paint and its steps.
    const shown = this.#decoding.annotationsOf(l);
    const annotated = this.#plot.annotations !== shown;
    if (annotated) {
      this.#plot.annotate(shown, this.#decoding.aliasNotes());
      this.storedColourChanged();
      this.#renderKey();
      const note = this.#shelf.noted && keep !== null ? shown.byId.get(keep) : undefined;
      this.#plot.focus = keep !== null && shown.byId.has(keep) ? keep : null;
      this.#shelf.setNote(note ? this.#noteShown(note) : null);
      this.#shelf.notesChanged();
      this.#stepIndex = -1;
    }
    this.#renderKinds();
    this.#decoding.decodeFor(l);
    if (fresh || annotated) this.#plot.overlays = overlaysIn(l.annotations.declared.overlays, (name) => channelIndex(l.info, name));
    this.#layout(fresh || annotated);
    this.#describeLane();
    if (this.#pendingMarks) {
      const marks = this.#pendingMarks;
      this.#pendingMarks = null;
      this.#setStretch(marks);
    }
    // Asked for before the recording was here, it wins over the window the page or the sidecar gives.
    const pending = this.#pendingWindow;
    const w = this.getAttribute("window");
    if (w !== this.#windowAttr) {
      this.#windowAttr = w;
      const spec = parseWindow(w);
      let problem = spec === null && w?.trim() ? unreadWindow(w) : null;
      if (spec?.kind === "annotation") void this.show(spec.id);
      else if (spec) {
        const [a, b] = [spec.start, spec.end].map((t) => toTicks(t, l.info.timebase));
        // The view slides such a window back to its end. A channel moved later may reach past the
        // recording's.
        if (Math.min(a, b) >= Math.max(l.info.length, this.#extent())) problem = `window="${w}" starts past the recording's end, ${formatInterval(l.info.length, l.info.timebase)}`;
        this.setWindow(a, b);
        this.#opened = this.window;
      }
      this.attributeProblem("window", problem);
    }
    // The stored view's span, where the page gives no window: as the recording opens, and not once
    // the page or the reader has moved the view.
    const stored = l.annotations.declared.view;
    const storedKey = `${l.src.href}\n${stored?.start ?? ""} ${stored?.end ?? ""}`;
    if (w === null && stored && (stored.start !== null || stored.end !== null) && storedKey !== this.#storedSpanAt) {
      this.#storedSpanAt = storedKey;
      if (this.#unmoved && !pending) {
        this.#showTicks(stored.start ?? 0, stored.end ?? l.info.length);
        this.#opened = this.window;
      }
    }
    if (pending) this.#showTicks(pending[0], pending[1]);
    this.#persistence.sync(this.getAttribute("persistence"), this.#annotated);
    if (this.#annotated) this.tellPersistences(this.persistences);
  }

  /** The plot's accessible name: a persistence view's while one shows (`PersistenceView`), else the
   * timeline's. */
  #labelPlot(): void {
    const l = this.#loaded;
    if (!l) return;
    this.#plotBox.setAttribute(
      "aria-label",
      this.#persistenceSaid ??
        `${shownTitle(l.info.title)}. Left and right arrows pan, up and down zoom, Home fits the capture, Backspace goes back to the window before; Enter or a click places a cursor, and full stop and comma take it to the next edge and the one before; Shift-drag on the plot or drag on the time axis to select a span, Escape clears them; a double click on a decoded item zooms to it.`,
    );
  }

  /** What a persistence view showing says the plot is; null while the timeline shows. */
  #persistenceSaid: string | null = null;

  /** The view's `[[decode]]` tables as TOML, the reader's changes in them; null where it decodes
   * nothing. Setting it takes what its tables give: settings, analyses added, and analyses left
   * out or bound otherwise; tables the decoders refuse leave the decode as it was, with why in the
   * view's notice. Set before the decode binds, it applies once it has. */
  get recipe(): string | null {
    return this.#decoding.recipe;
  }

  set recipe(text: string | null) {
    if (text === null || text === undefined) return;
    this.#pageSet.recipe = String(text);
    this.queueUpdate();
  }

  [ALIAS](id: string): Promise<AliasState | null> {
    return this.#decoding.alias(id);
  }

  /** A reader's change, from a reference's control: fires `tickwave-recipe`. */
  [USE_RECORDING](id: string, on: boolean): Promise<void> {
    return this.#decoding.useRecording(id, on);
  }

  [CHANGING](): Promise<void> {
    return this.#decoding.changing();
  }

  [WATCH](f: () => void): () => void {
    return this.#decoding.watch(f);
  }

  /** The page keeps the notes in `writer`'s file: a reader can write them, until it gives null. */
  [WRITING](writer: NoteWriter | null): NoteWriting {
    this.#writer.give(writer);
    this.#shelf.notesChanged();
    return this.#writer;
  }

  /** What the view shows, for `tickwave viewing` (showing.ts). Not for pages. */
  [SHOWING](): Showing | null {
    const l = this.#loaded;
    if (!l) return null;
    const analyses = this.#decoding.decode?.analyses ?? null;
    const [selection, item] = [this.selection, this.selectedItem];
    const persistence = this.#persistence.showing;
    const label = this.persistences.find((t) => t.id === persistence?.id)?.label ?? null;
    return {
      id: l.info.contentId ?? null,
      timebase: l.info.timebase,
      step: readingStep(l.info),
      window: wholeTicks(this.window),
      selection: selection && wholeTicks(selection),
      item: item && { citation: item.citation, label: item.label, start: item.start, end: item.end },
      cursors: wholeMarks(this.cursors),
      channels: this.#plot.tracks.map((t) => t.channel.name),
      // Until the decoders are bound, the tables they are to run.
      tables: analyses?.tables ?? l.annotations.decode.analyses,
      stopped: Object.fromEntries(analyses?.leftOut.map((why, k) => [analyses.leftOutIds[k], why]) ?? []),
      sidecar: l.annotations.decode.analyses,
      persistence: persistence && { ...persistence, label },
    };
  }

  /** Each analysis, `{id, decoder, settings, from, why}`: where its result comes from, "record"
   * where the decode record gives it whole, else "pass", with why not the record. */
  get decoders(): DecoderState[] {
    return this.#decoding.decoders;
  }

  /** The item selected on a track, `{citation, analysis, kind, start, end, label}`, or null. */
  get selectedItem(): SelectedItem | null {
    return this.#decoding.selectedItem;
  }

  /** Selects the item a citation names, bringing it into view, or with null clears the selection.
   * Until the decode has found it, `selectedItem` stays as it was; then `tickwave-item` says which,
   * or null, with why in the shelf, where the citation names none. Set before the decode binds, it
   * applies once it has. */
  set selectedItem(item: string | { readonly citation: string } | null) {
    this.#pageSet.item = item ? String(typeof item === "object" ? item.citation : item) : undefined;
    if (this.#pageSet.item === undefined) this.#decoding.selectedItem = null;
    else this.queueUpdate();
  }

  /**
   * The plot group's description: the lane's words while the plot draws them, read when assistive
   * tech reaches the plot and never announced. The element exists only then. It sits beside the
   * group, and assistive tech skips it where it sits, so the words are read once, with the group.
   */
  #describeLane(): void {
    const says = this.#plot.laneSays();
    let el = this.root.querySelector<HTMLElement>(".lane-says");
    if (says === null) {
      el?.remove();
      this.#plotBox.removeAttribute("aria-describedby");
      return;
    }
    if (!el) {
      el = document.createElement("span");
      el.className = "lane-says";
      el.id = "lane-says";
      el.setAttribute("aria-hidden", "true");
      this.#plotBox.after(el);
    }
    el.textContent = says;
    this.#plotBox.setAttribute("aria-describedby", el.id);
  }

  /** A new recording starts clean: the last one's cursors and place among its annotations mean
   * nothing in it. */
  #forget(): void {
    this.#decoding.selectItem(null);
    this.#rows.forget();
    this.#trail = new Trail();
    this.#setCursors(null, null);
    this.#stepping.run++;
    this.#along = this.#steppedAlong = -1;
    this.#plot.focus = null;
    this.#plot.heights.clear();
    this.#plot.overlayHeights.clear();
    this.#plot.ranges.clear();
    this.#nextCursor = "a";
    this.#stepIndex = -1;
    this.#measureList.clear();
    this.#pairs.close();
    this.#stood = null;
  }

  /** A scroll anywhere: whether the toolbar is stuck, looked at once in the next frame. */
  readonly #onScrolled = () => {
    if (this.#stuckFrame) return;
    this.#stuckFrame = requestAnimationFrame(() => {
      this.#stuckFrame = 0;
      this.#markStuck();
      this.#sayFurther();
    });
  };

  /** Marks the toolbar stuck while it sits at the page's offset with the stage's top past it, rows
   * passing under it: not at rest, and not once the plot's foot carries it up. */
  #markStuck(): void {
    const bar = this.root.querySelector<HTMLElement>(".toolbar")!;
    let stuck = false;
    const offset = this.open ? parseFloat(getComputedStyle(bar).top) : NaN;
    if (Number.isFinite(offset)) {
      const page = scroller(this);
      const origin = page && page !== document.scrollingElement ? page.getBoundingClientRect().top + page.clientTop : 0;
      const at = bar.getBoundingClientRect().top - origin;
      const stage = bar.parentElement!.getBoundingClientRect().top - origin;
      stuck = Math.abs(at - offset) < 0.5 && stage < offset - 0.5;
    }
    bar.classList.toggle("stuck", stuck);
    this.#placeHead();
  }

  /** Shows the copy of the axis and the lane while the rows can pass under it: at the top of what
   * scrolls them, under the strip, and that under the toolbar where it sticks in the page. */
  #placeHead(): void {
    const { classList, scrollHeight, clientHeight } = this.#scroll;
    let shown = this.open;
    let top = 0;
    const within = classList.contains("capped");
    if (within) shown &&= scrollHeight > clientHeight + 1;
    else if (shown) {
      const bar = this.root.querySelector<HTMLElement>(".toolbar")!;
      const offset = parseFloat(getComputedStyle(bar).top);
      if (Number.isFinite(offset)) top = offset + bar.offsetHeight;
      this.#strip.keep(top);
      top += this.#strip.over.offsetHeight;
      const page = scroller(this);
      const origin = page && page !== document.scrollingElement ? page.getBoundingClientRect().top + page.clientTop : 0;
      shown = this.#plotBox.getBoundingClientRect().top - origin < top - 0.5;
    }
    if (within) this.#strip.keep(null);
    this.#headCanvas.style.top = `${top}px`;
    if (shown === !this.#head.hidden) return;
    this.#head.hidden = !shown;
    this.#head.replaceChildren(...(shown ? [this.#headCanvas] : []));
    this.#drawHead();
  }

  /** Copies the axis and the lane off the plot, whose frame has just drawn them. */
  #drawHead(): void {
    const l = this.#plot.layout;
    if (this.#head.hidden || !l) return;
    const from = this.#plot.canvas;
    const to = this.#headCanvas;
    const scale = from.width / l.width;
    const height = Math.round(l.rowsTop * scale);
    if (to.width !== from.width || to.height !== height) {
      Object.assign(to, { width: from.width, height });
      Object.assign(to.style, { width: `${l.width}px`, height: `${l.rowsTop}px`, backgroundColor: getComputedStyle(this.#viewer).backgroundColor });
    } else to.getContext("2d")!.clearRect(0, 0, to.width, to.height);
    if (height > 0 && from.width > 0) to.getContext("2d")!.drawImage(from, 0, 0, from.width, height, 0, 0, from.width, height);
  }

  /** How far down the plot the axis and the lane are kept in sight; 0 where they stand. */
  #headAt(): number {
    if (this.#head.hidden) return 0;
    return Math.max(0, this.#headCanvas.getBoundingClientRect().top - this.#plotBox.getBoundingClientRect().top);
  }

  /** Whether the view stands in a page's article rather than being the page, as on the Open page,
   * whose wheel zooms at once. */
  get #article(): boolean {
    return !this.#wheelAtOnce();
  }

  /** The height the rows get of an article's `ARTICLE_PX`: what the toolbar, the record line and
   * the foot leave, the shelf left out. */
  #cap(): number {
    const height = (e: Element) => e.getBoundingClientRect().height;
    return Math.max(this.#rowsLeft, Math.floor(ARTICLE_PX - (height(this.#viewer) - height(this.#scroll) - this.#shelf.height)));
  }

  #sized(): void {
    this.#label.forget();
    this.#onScrolled();
    const width = this.#plotBox.clientWidth;
    // The shelf takes its room from the rows: the plot is laid out for both.
    const shelf = this.#shelf.height;
    const height = this.#scroll.clientHeight + shelf;
    const was = this.#size;
    if (width === was.width && Math.abs(height - was.height) < 1) {
      if (shelf !== was.shelf) this.#relimit();
      return;
    }
    this.#size = { width, height, shelf };
    this.#plotBox.style.setProperty("--drawn", `${width}px`);
    this.#layout(true);
    this.#persistence.sized();
  }

  /** The height the page gives the plot's box, or null where it gives the element none.
   *
   * It is the box's with the canvas collapsed: without a height from the page, the box only wraps the
   * canvas. Neither the box with the canvas in it nor the last layout tells the two apart: a line
   * appearing shrinks a given box below the canvas. Collapsed, the canvas shrinks the page for the
   * measure, and where the page's end is in sight the browser clamps its scroll; putting the canvas
   * back doesn't scroll back, so the measure puts the scroll back too, before anything is painted. */
  #givenHeight(): number | null {
    const canvas = this.#plot.canvas;
    const page = scroller(this);
    const at = page?.scrollTop ?? 0;
    const height = canvas.style.height;
    const { maxHeight } = this.#scroll.style;
    const capped = this.#scroll.classList.contains("capped");
    const within = this.#scroll.scrollTop;
    canvas.style.height = "0px";
    this.#scroll.style.maxHeight = "";
    this.#scroll.classList.remove("capped");
    // The shelf takes its room from the rows, which are laid out as without it.
    const { style } = this.#shelf.el;
    style.position = "absolute";
    // Whole pixels, and none past the box, which the canvas would stretch.
    const box = Math.floor(this.#scroll.getBoundingClientRect().height);
    style.position = "";
    canvas.style.height = height;
    this.#scroll.style.maxHeight = maxHeight;
    this.#scroll.classList.toggle("capped", capped);
    this.#scroll.scrollTop = within;
    if (page && page.scrollTop !== at) page.scrollTop = at;
    return box > ADD_ROW + 1 ? box : null;
  }

  #layout(force: boolean): void {
    if (!this.#loaded || !this.palette || this.#size.width <= 0) return;
    if (!force && this.#plot.layout) {
      this.rowsDrawn(this.#plot.layout);
      return;
    }
    this.#plot.list = this.#rows.list(this.#size.width, this.#viewer.clientWidth);
    const narrow = (this.#plot.list?.band ?? 0) > 0;
    this.#addRow.disabled = this.#decoding.cannot !== null;
    this.#addRow.title = this.#decoding.cannot ?? "A decoder, or a hidden channel";
    this.#strip.room(this.#article, narrow);
    this.#viewer.classList.toggle("narrow", narrow);
    this.#viewer.classList.toggle("in-article", this.#article);
    const given = this.#givenHeight();
    this.#shelf.fit(this.#viewer.clientWidth, given && this.#viewer.clientHeight, narrow);
    this.#given = given;
    const l = this.#plot.resize(this.#size.width, given && given - ADD_ROW);
    this.rowsDrawn(l);
    this.#strip.place(getComputedStyle(this.#viewer).backgroundColor, this.#flags, narrow ? this.root.querySelector(".toolbar .group") : null);
    this.#limit(l.height + ADD_ROW, given ?? 0);
    this.#scroll.style.setProperty("--strip", `${l.rowsTop}px`);
    this.#placeHead();
    this.#describeLane();
    this.#placeHandles();
    this.#rows.place();
    this.#placeScales();
    this.#editor.place();
    this.#clampView();
    this.#shelf.recoloured();
    this.#plot.invalidate();
  }

  /** Has rows `height` high scroll where the page holds the view lower than that, or where an
   * article's view, which its page gives `given`, would pass `ARTICLE_PX`; and gives an open shelf
   * its room out of theirs. */
  #limit(height: number, given: number): void {
    const { style, classList, scrollTop } = this.#scroll;
    const page = scroller(this);
    const at = page?.scrollTop ?? 0;
    const shelf = this.#shelf;
    const stood = this.#stood?.put === scrollTop ? this.#stood : null;
    const was = classList.contains("capped");
    classList.remove("capped");
    Object.assign(style, { maxHeight: "", minHeight: "" });
    shelf.el.style.position = "absolute";
    const box = this.#scroll.clientHeight;
    shelf.el.style.position = "";
    const held = box < height - 1;
    const cap = !held && this.#article ? Math.max(this.#cap(), given) : Infinity;
    const rows = held ? box : Math.min(height, cap);
    let most = rows;
    if (shelf.shown) {
      const all = given > 0 ? Math.max(given, rows) : Number.isFinite(cap) ? cap : rows;
      const took = shelf.limit(...this.#shelfRoom(all, given > 0));
      if (given > 0) most = all - took;
      else most = Math.max(rows - took, Math.min(rows, this.#rowsLeft, all - took));
      style.minHeight = "0";
    }
    if (most < height && !held) style.maxHeight = `${most}px`;
    const capped = most < height - 1;
    classList.toggle("capped", capped);
    this.#scroll.scrollTop = scrollTop;
    // Without the shelf the page is shorter too, as in `#givenHeight`.
    if (page && page.scrollTop !== at) page.scrollTop = at;
    if (stood) stood.put = this.#scroll.scrollTop;
    if (capped !== was) this.#label.forget();
    this.#sayFurther();
  }

  get #rowsLeft(): number {
    const l = this.#plot.layout;
    return ROWS_LEFT + (l ? l.laneTop + l.laneHeight : 0);
  }

  /** What the shelf takes at most of the `all` that it and the rows share, by itself and at a drag,
   * where the page gives the view a height, `given`, and where it doesn't. However few the rows are:
   * one that comes would take its height from an open shelf. */
  #shelfRoom(all: number, given: boolean): [number, number] {
    const { of, least, most, phone } = SHELF_SHARE;
    const share = (h: number) => (this.#viewer.classList.contains("narrow") ? h * phone : Math.max(least, Math.min(most, h * of)));
    const room = all - ROWS_DRAGGED;
    if (given) {
      const left = Math.min(share(this.#viewer.clientHeight), all - this.#rowsLeft);
      return [Math.min(Math.max(SHELF_FIRST, left), room), room];
    }
    if (this.#article) return [SHELF_FIRST, room];
    return [share(innerHeight), Math.max(share(innerHeight), room)];
  }

  /** The shelf's height changed, and nothing else: the rows give it its room, or take it back. */
  #relimit(): void {
    const l = this.#plot.layout;
    if (!l) return;
    this.#limit(l.height + ADD_ROW, this.#given ?? 0);
    this.#size = { ...this.#size, height: this.#scroll.clientHeight + this.#shelf.height, shelf: this.#shelf.height };
    this.#placeHead();
  }

  /** Has what stands over the foot change as `make` has it. The rows stay where they are, and once it
   * is shut, go back to where they stood where nobody has scrolled them since. `pressed`, what the
   * reader pressed for it, stays under the pointer where a view that grows for it leaves room above:
   * the page scrolls for it no further than keeps the view's top on screen. */
  #changing(make: () => void, pressed: HTMLElement | null): void {
    const box = this.#scroll;
    const was = this.#shelf.shown;
    const top = pressed?.getBoundingClientRect().top;
    const at = box.scrollTop;
    const page = scroller(this);
    const scrolled = page?.scrollTop ?? 0;
    make();
    this.#relimit();
    const { shown } = this.#shelf;
    const stood = this.#stood;
    if (!shown && stood && stood.page === scrolled) page?.scrollTo({ top: scrolled - stood.by, behavior: "instant" });
    else if (pressed && top !== undefined) {
      const now = pressed.getBoundingClientRect();
      const above = this.#viewer.getBoundingClientRect().top - (parseFloat(getComputedStyle(this.root.querySelector(".toolbar")!).top) || 0);
      const by = Math.min(now.top - top, Math.max(0, above, now.bottom - innerHeight));
      if (Math.abs(by) >= 1) page?.scrollBy({ top: by, behavior: "instant" });
    }
    if (shown && !was) this.#stood = { at, put: at, by: (page?.scrollTop ?? 0) - scrolled, page: page?.scrollTop ?? 0 };
    else if (!shown && stood) {
      if (at === stood.put) box.scrollTop = stood.at;
      this.#stood = null;
    }
  }

  /** How many rows lie under those in sight, where they scroll in the view. */
  #sayFurther(): void {
    const { classList, scrollTop, clientHeight } = this.#scroll;
    const foot = scrollTop + clientHeight;
    const below = classList.contains("capped") ? (this.#plot.layout?.lines ?? []).filter((l) => l.top + l.height / 2 > foot).length : 0;
    // On a phone the sheet takes the place.
    this.#further.hidden = below === 0 || (this.#shelf.shown && this.#viewer.classList.contains("narrow"));
    const says = `${below} more ${below === 1 ? "row" : "rows"} ↓`;
    const button = this.#further.firstElementChild!;
    if (button.textContent !== says) button.textContent = says;
  }

  // Row heights ----------------------------------------------------------------------------------

  #placeHandles(): void {
    const l = this.#plot.layout;
    if (!l) return;
    while (this.#handles.length > l.rows.length) this.#handles.pop()!.remove();
    while (this.#handles.length < l.rows.length) {
      const h = this.#handle(this.#handles.length);
      this.#handles.push(h);
      this.#plotBox.append(h);
    }
    l.rows.forEach((r, i) => {
      const h = this.#handles[i];
      const [min, max] = this.#heightLimits(i);
      h.style.top = `${r.top + r.height}px`;
      h.classList.toggle("last", r.top + r.height > l.height - 2);
      h.style.width = `${Math.max(HANDLE_PX, l.plotLeft)}px`;
      h.setAttribute("aria-label", `Height of ${this.#plot.rowName(r)}`);
      h.setAttribute("aria-valuenow", String(Math.round(r.height)));
      h.setAttribute("aria-valuemin", String(min));
      h.setAttribute("aria-valuemax", String(max));
    });
  }

  /**
   * The handle on row `row`'s lower edge: a drag sets the row's height, as do the arrow keys; Home
   * and End give it its least and greatest, and Enter or a double click its default.
   */
  #handle(row: number): HTMLElement {
    const h = Object.assign(document.createElement("div"), { className: "row-handle", tabIndex: 0 });
    h.setAttribute("part", "row-handle");
    h.setAttribute("role", "separator");
    h.setAttribute("aria-orientation", "horizontal");
    let drag: { id: number; y: number; height: number } | null = null;
    // The plot's own handlers pan, measure and place cursors: none of that while on a handle.
    h.addEventListener("pointerdown", (e) => {
      e.stopPropagation();
      const r = this.#plot.layout?.rows[row];
      if (e.button !== 0 || !r) return;
      drag = { id: e.pointerId, y: e.clientY, height: r.height };
      h.setPointerCapture(e.pointerId);
      h.classList.add("dragging");
      this.#prober.hide();
    });
    h.addEventListener("pointermove", (e) => {
      e.stopPropagation();
      if (drag?.id === e.pointerId) this.#setHeight(row, drag.height + e.clientY - drag.y);
    });
    const end = (e: PointerEvent) => {
      e.stopPropagation();
      if (drag?.id !== e.pointerId) return;
      drag = null;
      h.classList.remove("dragging");
    };
    h.addEventListener("pointerup", end);
    h.addEventListener("pointercancel", end);
    h.addEventListener("dblclick", (e) => {
      e.stopPropagation();
      this.#setHeight(row, null);
    });
    h.addEventListener("keydown", (e) => {
      const r = this.#plot.layout?.rows[row];
      if (!r || browserKey(e)) return;
      const [min, max] = this.#heightLimits(row);
      const step = ROW_STEP[e.shiftKey ? 1 : 0];
      let to: number | null;
      if (e.key === "ArrowUp") to = r.height - step;
      else if (e.key === "ArrowDown") to = r.height + step;
      else if (e.key === "Home") to = min;
      else if (e.key === "End") to = max;
      else if (e.key === "Enter") to = null;
      else return;
      e.preventDefault();
      e.stopPropagation();
      this.#setHeight(row, to);
    });
    return h;
  }

  /** Row `row`'s least and greatest height: its kind's, and no less than an overlaid row's names
   * column needs. */
  #heightLimits(row: number): readonly [number, number] {
    const r = this.#plot.layout?.rows[row];
    const [min, max] = ROW_LIMITS[r?.track.channel.kind ?? "analog"];
    return [Math.max(min, this.#plot.rowLeast(row) ?? 0), max];
  }

  /** Gives row `row` a height, within its limits, or its default for null. An overlaid row's is the
   * overlay's, whichever of its channels the view shows. */
  #setHeight(row: number, height: number | null): void {
    const r = this.#plot.layout?.rows[row];
    if (!r) return;
    const [min, max] = this.#heightLimits(row);
    const kept = (of: Row) => (of.overlay ? ([this.#plot.overlayHeights, of.overlay.index] as const) : ([this.#plot.heights, of.track.index] as const));
    const [heights, key] = kept(r);
    const over = this.#plot.layout!.rows.slice(0, row);
    if (height === null) heights.delete(key);
    else heights.set(key, Math.round(Math.max(min, Math.min(max, height))));
    this.#layout(true);
    if (height === null) return;
    // Rows that share the plot's spare height share it anew. Those over this one are held as they
    // were, so that its edge follows the pointer.
    const moved = over.filter((o, i) => Math.abs(this.#plot.layout!.rows[i].height - o.height) > 0.01);
    if (moved.length === 0) return;
    for (const o of moved) {
      const [its, name] = kept(o);
      its.set(name, o.height);
    }
    this.#layout(true);
  }

  // Analog scales -------------------------------------------------------------------------------

  #placeScales(): void {
    const l = this.#plot.layout;
    if (!l) return;
    l.rows.forEach((r, i) => {
      let s = this.#scales[i] ?? null;
      const c = r.track.channel;
      if (c.kind !== "analog" || !r.range) {
        s?.remove();
        this.#scales[i] = null;
        return;
      }
      if (!s) {
        s = this.#scale(i);
        this.#scales[i] = s;
        // Under the row handles, which come later.
        this.#plotBox.insertBefore(s, this.#plotBox.querySelector(".hint"));
      }
      s.style.top = `${r.top}px`;
      s.style.height = `${r.height}px`;
      const width = this.#plot.scaleWidth(r) + 8;
      s.style.width = `${width}px`;
      s.style.left = `${(this.#plot.list!.band > 0 ? l.plotRight : l.plotLeft - 4) - width + 2}px`;
      s.title = this.#zoomedIn(i) ? "Back to the whole scale" : "Fit the scale to what the window shows";
      s.tabIndex = this.#valuesFit ? -1 : 0;
      s.classList.toggle("fitted", this.#valuesFit);
      const keys = this.#valuesFit ? "" : " Up and down move it, plus and minus zoom it, Enter fits it to what the view shows, and again goes back, Home shows the whole range.";
      const says = this.#scaleSays(r);
      s.setAttribute("aria-label", `Scale of ${this.#plot.rowName(r)}${says ? `, ${says}` : ""}.${keys}`);
    });
    for (const s of this.#scales.splice(l.rows.length)) s?.remove();
  }

  /** What analog row `r`'s scale labels, bottom to top: an own scale's each trace's, by its name. */
  #scaleSays(r: Row): string {
    const labels = (range: RowRange, unit: string) => {
      const m = range.marks;
      return m && formatMarksSaid(m.top, m.bottom, m.place, unit);
    };
    const o = r.overlay;
    const unit = (t: Track) => (t.channel.kind === "analog" ? t.channel.unit : "");
    if (!o || o.overlay.scale === "shared") return labels(r.range!, unit(r.track)) ?? "";
    return o.traces
      .flatMap((t) => {
        const said = t.range && labels(t.range, unit(t.track));
        return said ? [`${this.#plot.shownName(t.track.channel)} ${said}`] : [];
      })
      .join(", ");
  }

  /** The scale over analog row `row`'s labels (`valueScale`): its values fit to what the view
   * shows. */
  #scale(row: number): HTMLElement {
    return valueScale({
      place: () => this.#plot.layout?.rows[row] ?? null,
      inset: 6,
      traces: () => {
        const traces = this.#plot.rowTraces(row);
        return traces && { ranges: traces.map((t) => t.range), limits: traces.map((t) => t.limits) };
      },
      boxTop: () => this.#plotBox.getBoundingClientRect().top,
      wheelZooms: () => this.#wheelZooms || this.#wheelAtOnce(),
      frozen: () => this.#valuesFit,
      pressed: () => this.#prober.hide(),
      set: (ranges) => this.#setRanges(row, ranges),
      ended: () => {},
      fit: () => this.#fitScale(row),
      press: () => (this.#zoomedIn(row) ? this.#setRanges(row, null) : this.#fitScale(row)),
    });
  }

  /** Analog row `row`'s traces' ranges, where any is zoomed in from its whole range; else null. */
  #zoomedIn(row: number): ValueRange[] | null {
    const traces = this.#plot.rowTraces(row);
    if (!traces) return null;
    const zoomed = traces.some((t) => t.range.hi - t.range.lo < (t.limits.whole.hi - t.limits.whole.lo) * (1 - 1e-9));
    return zoomed ? traces.map((t) => t.range) : null;
  }

  /** Gives analog row `row`'s traces ranges, within their limits, or their whole ranges for null
   * (`Plot.setRowRanges`). */
  #setRanges(row: number, ranges: readonly ValueRange[] | null): void {
    this.#plot.setRowRanges(row, ranges);
    // The rows take their ranges as the plot is laid out.
    this.#layout(true);
  }

  /**
   * Keeps each analog row's values fitted, `on`, as `values="fit"` asks: the scales take no gesture
   * and are no Tab stops, and each row follows the values in view (`#followFit`). Off, each row
   * keeps the range it shows.
   */
  #keepFitted(on: boolean): void {
    this.#valuesFit = on;
    const focused = this.root.activeElement;
    if (on && focused instanceof HTMLElement && focused.classList.contains("scale")) this.#plotBox.focus();
    this.#layout(true);
  }

  /** Under `values="fit"`, each analog row's range fits the values it drew last, within its
   * limits, each trace's of an overlaid row (`Plot.fitRanges`); where one moves, the plot is laid
   * out and drawn again. */
  #followFit(): void {
    if (!this.#valuesFit) return;
    let moved = false;
    this.#plot.layout?.rows.forEach((_, row) => {
      const now = this.#plot.rowTraces(row);
      const to = this.#plot.fitRanges(row);
      if (!now || !to || to.every((r, k) => r.lo === now[k].range.lo && r.hi === now[k].range.hi)) return;
      this.#plot.setRowRanges(row, to);
      moved = true;
    });
    if (moved) this.#layout(true);
  }

  /** Fits analog row `row`'s traces' ranges to the values they drew last. */
  #fitScale(row: number): void {
    const to = this.#plot.fitRanges(row);
    if (to) this.#setRanges(row, to);
  }

  // Window ---------------------------------------------------------------------------------------

  /**
   * The last tick the view goes to: the furthest end of the channels it shows, or the recording's
   * length when it shows every channel. A page that shows a few channels of a longer recording sees
   * them fill the view at Fit, not a sliver of it.
   */
  #extent(): number {
    const info = this.#loaded?.info;
    if (!info) return 0;
    return shownExtent(info, this.#plot.tracks.map((t) => t.index));
  }

  /** Where the view's span starts: 0, or before it where a channel's data does. */
  #start(): number {
    const info = this.#loaded?.info;
    if (!info) return 0;
    return shownStart(info, this.#plot.tracks.map((t) => t.index));
  }

  #clampView(): void {
    // A zoom step clamps where it goes as it sets it.
    if (this.#loaded?.info && !this.#plot.easing) this.#plot.view = this.#clamped(this.#plot.view);
  }

  /** `w` held to the recording: no wider than it, no narrower than the plot's least span, and
   * inside it. */
  #clamped(w: { start: number; end: number }): { start: number; end: number } {
    const extent = this.#extent();
    const lo = this.#start();
    const span = Math.min(extent - lo, Math.max(this.#plot.minSpan, w.end - w.start));
    const mid = (w.start + w.end) / 2;
    const start = Math.min(Math.max(lo, mid - span / 2), extent - span);
    return { start, end: start + span };
  }

  /** Shows ticks [start, end); numbers are ticks, strings times ("317.8 ms"). Asked before the
   * recording's head has arrived, it shows them once it has. */
  setWindow(start: number | string, end: number | string): void {
    const time = (v: number | string) => {
      if (typeof v === "number") return v;
      const t = parseTime(v);
      if (!t) throw new RangeError(`cannot read the time ${v}`);
      return t;
    };
    this.#showTicks(time(start), time(end));
  }

  #showTicks(start: number | TimeSpec, end: number | TimeSpec): void {
    this.#opened = null;
    const info = this.#current?.info;
    if (!info) {
      this.#pendingWindow = [start, end];
      this.#pendingFor = this.getAttribute("src");
      return;
    }
    this.#pendingWindow = null;
    const ticks = (v: number | TimeSpec) => (typeof v === "number" ? v : toTicks(v, info.timebase));
    const s = ticks(start);
    const e = ticks(end);
    const to = { start: Math.min(s, e), end: Math.max(s, e) };
    // A page that states where an ease is going, as one passing `tickwave-window` back does,
    // leaves it to go there; any other window ends it. Where the view stands is nothing new to say:
    // two views that each pass it to the other come to rest.
    const t = this.#plot.target;
    if (to.start === t.start && to.end === t.end) return;
    this.#plot.view = to;
    this.#viewChanged();
  }

  /** Opens the view at an annotation, over `span` in ticks if one is given. Resolves once it is
   * drawn. */
  async show(id: string, span?: { start: number; end: number } | null): Promise<void> {
    if (!this.open) this.open = true;
    this.update();
    // The load resolves once its annotations are in, which the view may draw before.
    await this.#loading;
    // An annotation not yet read may be in a part not read: every one is read before it is missed.
    if (this.#loaded && !this.#loaded.annotations.byId.has(id) && this.#loaded.annotations.partial) await this.#readAnnotations(null);
    // An alias of a decoded item is among them once the decode has bound.
    if (this.#loaded?.annotations.decode.pending.some((w) => w.alias.id === id)) await this.#decoding.decode?.ready;
    const loaded = this.#loaded;
    if (!loaded) return;
    const a = this.#decoding.annotationsOf(loaded).byId.get(id);
    if (!a && citesItem(id, loaded.annotations.decode.analyses)) return this.#decoding.showCited(id, span);
    if (!a) {
      this.fail(new Error(`no annotation ${id}`));
      return;
    }
    this.#stand(a);
    if (span) this.#plot.view = { start: span.start, end: span.end };
    else this.#plot.view = this.#around(a.start, a.end, loaded.info.length);
    this.#viewChanged();
    await this.#plot.whenSettled();
  }

  /** The note `a` is the one in focus: on the plot, on the card and in the stepper. */
  #stand(a: Annotation): void {
    if (a.ref !== null && citesItem(a.ref, this.#loaded!.annotations.decode.analyses)) this.#decoding.cite(a.ref);
    else this.#rows.uncite();
    this.#plot.focus = a.id;
    if (a.kind !== null && this.#kind.value !== a.kind) {
      this.#kind.value = a.kind;
    }
    this.#stepIndex = this.#ofKind().findIndex((b) => b.id === a.id);
    this.#renderSteps();
    this.#shelf.setNote(this.#noteShown(a));
  }

  /** The annotation `id` names among those shown, aliases of decoded items too, or among those that
   * can't be. */
  #noteAt(id: string | null): Annotation | null {
    const l = this.#loaded;
    if (id === null || !l) return null;
    return this.#decoding.annotationsOf(l).byId.get(id) ?? this.#unread(id) ?? null;
  }

  /** The annotation `id` on a channel that this version can't read, which only its card shows. */
  #unread(id: string): Annotation | undefined {
    return this.#loaded?.annotations.unread?.find((a) => a.id === id);
  }

  /** A note in words, as its card shows it. */
  #noteShown(a: Annotation): NoteShown {
    const info = this.#loaded!.info;
    const time = (t: number) => formatInterval(t, info.timebase, readingStep(info));
    const heading = noteText(a) || a.id;
    const about = (
      [
        ["id", a.id === heading ? null : a.id],
        ["kind", a.kind],
        ["channels", a.channels?.join(", ")],
        ["written by", a.source],
      ] as const
    ).flatMap(([name, value]) => (value ? [[name, value] as const] : []));
    return {
      id: a.id,
      own: a.source === null,
      heading,
      when: [time(a.start), a.end !== null && a.end > a.start ? time(a.end - a.start) : null],
      span: { start: a.start, end: a.end ?? a.start, channels: a.channels ?? [] },
      text: a.text?.trim() || null,
      about,
      measures: this.#measures(a),
    };
  }

  /** A span about `start` to `end`, a quarter of its length either side; a point's, a few of its
   * smallest spans. */
  #around(start: number, end: number | null, length: number): { start: number; end: number } {
    return around(start, end, length, this.#plot.minSpan);
  }

  /** The focus goes to the plot, where the keys work, or to the Open button while the view is closed. */
  override focus(options?: FocusOptions): void {
    (this.open ? this.#plotBox : this.#toggle).focus(options);
  }

  /** Opens the view at an annotation, over `span` if one is given, brings it into sight and, once it
   * has drawn, puts the focus on its plot: what a reference, an inset or a chart's point does when the
   * reader asks for the recording. The box opening is a few lines tall and grows as the view draws:
   * once drawn, where its plot, in an article with the toolbar over it, or the shelf's top with an
   * item selected, isn't in sight, it is brought into sight again, from its top as far as the screen
   * holds it, unless the reader has scrolled meanwhile. Where the focus has moved meanwhile, by the
   * reader or a page's script, it stays there. */
  async reveal(id: string, span?: { start: number; end: number } | null): Promise<void> {
    const focused = deepActiveElement();
    const shown = this.show(id, span);
    const behavior = reducedMotion() ? "auto" : "smooth";
    this.scrollIntoView({ block: "nearest", behavior });
    // The reader's own scroll while the view draws: the wheel, a finger, the keys that scroll, or a
    // press, as on the scrollbar.
    let moved = false;
    const scrolled = (e: Event) => {
      if (!(e instanceof KeyboardEvent) || SCROLL_KEYS.has(e.key)) moved = true;
    };
    const kinds = ["wheel", "touchmove", "keydown", "pointerdown"];
    for (const k of kinds) addEventListener(k, scrolled, { capture: true, passive: true });
    try {
      await shown;
    } finally {
      for (const k of kinds) removeEventListener(k, scrolled, { capture: true });
    }
    const page = scroller(this);
    const inner = page && page !== document.scrollingElement ? page.getBoundingClientRect() : null;
    const [top, bottom] = inner ? [inner.top, inner.bottom] : [0, window.visualViewport?.height ?? window.innerHeight];
    const plot = this.#scroll.getBoundingClientRect();
    const from = (this.#article ? this.#viewer : this.#strip.over).getBoundingClientRect().top;
    const selected = this.#decoding.selectedItem !== null && this.#shelf.shown;
    const inSight = from >= top - 0.5 && plot.bottom <= bottom + 0.5 && (!selected || this.#shelf.el.getBoundingClientRect().top < bottom);
    if (!moved && !inSight) {
      const tall = this.getBoundingClientRect().height > bottom - top;
      this.scrollIntoView({ block: tall ? "start" : "nearest", behavior });
    }
    if (deepActiveElement() === focused) this.#plotBox.focus({ preventScroll: true });
  }

  /** The whole capture, and each analog row's whole range, unless `values="fit"` keeps it fitted. */
  #fit(): void {
    if (!this.#loaded) return;
    if (this.#plot.ranges.size > 0 && !this.#valuesFit) {
      this.#plot.ranges.clear();
      this.#layout(true);
    }
    this.setWindow(this.#start(), this.#extent());
  }

  /**
   * Zooms by `factor` (above 1 zooms out) about x, or the middle, from where the view is going: a
   * step during an ease goes on from where the last one was going, and the window drawn eases there
   * from where it is, unless the reader asked for reduced motion, read at each step.
   */
  #zoomBy(factor: number, x: number | null): void {
    const l = this.#plot.layout;
    if (!l || !this.#loaded?.info) return;
    const { start, end } = this.#plot.target;
    const at = x === null ? (start + end) / 2 : start + ((x - l.plotLeft) / (l.plotRight - l.plotLeft)) * (end - start);
    const span = Math.max(this.#plot.minSpan, (end - start) * factor);
    const f = (at - start) / (end - start);
    const to = this.#clamped({ start: at - f * span, end: at - f * span + span });
    if (reducedMotion()) this.#plot.view = to;
    else this.#plot.easeTo(to, EASE_MS);
    this.#viewChanged();
  }

  /**
   * Pans by `ticks` from where the view is going: at once, or with `glide`, as an arrow key does,
   * eased there from the window drawn as a zoom step is, by the same rules.
   */
  #panBy(ticks: number, glide = false): void {
    const { start, end } = this.#plot.target;
    this.#go({ start: start + ticks, end: end + ticks }, glide);
  }

  /** Shows `to`, held to the recording: at once, or with `glide` eased there. */
  #go(to: Window, glide: boolean, moves = true): void {
    if (glide && !reducedMotion()) this.#plot.easeTo(this.#clamped(to), EASE_MS);
    else this.#plot.view = to;
    this.#viewChanged(moves);
  }

  /** Goes back to where the view was, or forward again. */
  #travel(way: "back" | "forward"): void {
    const to = this.#trail[way]();
    if (to) this.#go(to, true, false);
  }

  /**
   * The key: every role the sidecar declares, in its order, each its swatch and label
   * (`roleLook`). A legend of the recording, not of the window: built again only when the roles or
   * the palette change, so neither a pan nor a part of the annotations read moves it.
   */
  #renderKey(): void {
    const roles = this.#loaded?.annotations.declared.roles ?? [];
    const p = this.palette;
    // A persistence view's key takes the place while it shows.
    if (!p || this.#persistence.id !== null) return;
    const key = { roles: JSON.stringify(roles), palette: p };
    const k = this.#keyShown;
    if (!k || k.roles !== key.roles || k.palette !== key.palette) {
      this.#keyShown = key;
      this.#key.replaceChildren(
        ...roles.map((r) => {
          const look = roleLook(p, roles, r.name)!;
          const item = document.createElement("span");
          item.append(swatch(look, p.lineWeight), look.label);
          return item;
        }),
      );
    }
    // Fonts that arrived come here too, with the same roles and palette.
    this.#fitKey();
  }

  /** Shows the key's entries its line holds whole, from the first, and leaves off the rest. Where
   * its place on the toolbar's line doesn't hold every one, it takes lines of its own, which wrap
   * them, leaving off only one wider than a line and those after it. */
  #fitKey(): void {
    const key = this.#key;
    const roles = key.children as HTMLCollectionOf<HTMLElement>;
    key.classList.remove("alone");
    fitParts(key, roles);
    if (![...roles].some((r) => r.hidden)) return;
    key.classList.add("alone");
    fitParts(key, roles);
  }

  /** The view goes to another window, which with `moves` is a place to come back to once it rests. */
  #viewChanged(moves = true): void {
    this.#clampView();
    // Until the view is ready, or can't be, its windows are the page's and the sidecar's.
    if (moves && (this.#readyFired || this.#plot.tracks.some((t) => t.failed))) this.#trail.shows({ ...this.#plot.target }, performance.now());
    else this.#trail.follows({ ...this.#plot.target });
    this.#plot.invalidate();
    this.#prober.probe();
    this.#readMore();
    if (this.#windowEventQueued) return;
    this.#windowEventQueued = true;
    requestAnimationFrame(() => {
      this.#windowEventQueued = false;
      this.emit("tickwave-window", this.window);
    });
  }

  /** The ticks a bundled sidecar's annotations are read for while some are still to read, each
   * span as it was asked for. */
  #readSpans: [number, number][] = [];
  /** A read of more of them is under way. */
  #reading = false;

  /** The span to read a bundled sidecar's annotations for: the view, and a view's width either
   * side, as a row reads its data, so a pan seldom waits. */
  #annotationSpan(): [number, number] {
    const { start, end } = this.#plot.target;
    const w = end - start;
    return [Math.floor(start - w), Math.ceil(end + w)];
  }

  /** Reads a bundled sidecar's annotations for the view where it has moved past those read, while
   * some are still to read: one read at a time, and the view as it is once each lands. */
  #readMore(): void {
    const l = this.#loaded;
    if (!l?.annotations.partial || !this.#annotated || this.#reading) return;
    const { start, end } = this.#plot.target;
    if (this.#readSpans.some(([a, b]) => a <= start && end <= b)) return;
    this.#reading = true;
    void this.#readAnnotations(this.#annotationSpan()).finally(() => {
      this.#reading = false;
      this.#readMore();
    });
  }

  /** A bundled sidecar's annotations again, with those `span` meets read too, or every one where
   * it is null. The reader keeps its place among them, and what it has focused. */
  async #readAnnotations(span: [number, number] | null): Promise<void> {
    const l = this.#loaded;
    if (!l) return;
    const seq = this.#textSeq;
    let annotations: Resolved;
    try {
      annotations = await readAnnotations(l.src, this.getAttribute("annotations"), this.#annotationsText, span);
    } catch (e) {
      // What was read stays, and the span is not asked for again until the view moves past it.
      if (seq !== this.#textSeq || this.#loaded?.src.href !== l.src.href) return;
      if (span) this.#readSpans.push(span);
      this.fail(named("TickwaveSidecarError", e instanceof Error ? e.message : String(e)));
      return;
    }
    const now = this.#loaded;
    if (seq !== this.#textSeq || !now || now.src.href !== l.src.href) return;
    if (span) this.#readSpans.push(span);
    this.#reannotated(now, annotations);
  }

  #drawn(): void {
    if (this.#readyFired || !this.#plot.settled || !this.#annotated) return;
    this.#readyFired = true;
    this.#trail.follows({ ...this.#plot.target });
    queueMicrotask(() => this.emit("tickwave-ready", { height: this.offsetHeight }));
  }

  /** Resolves after the next frame drawn with every row's data and the annotations, once the card
   * of what is selected has all it shows, and while a persistence view shows, once its fold can go
   * no further. */
  async settled(): Promise<void> {
    // What the page set in this task is taken up in a microtask queued before this one.
    await Promise.resolve();
    await this.#loading;
    await this.#annotating;
    await this.#plot.whenSettled();
    await this.#decoding.whole;
    await this.#persistence.settled();
  }

  /** The menu's entry for the export form: why it can't open, or what opens it, the focus going back
   * to `back` once it closes. */
  #exports(back: () => HTMLElement): Pick<MenuItem, "disabled" | "why" | "run"> {
    const l = this.#loaded;
    const none = (why?: string) => ({ disabled: true, why, run() {} });
    if (!l || this.#plot.tracks.length === 0) return none();
    if (this.shaping || isMergePreview(l.src)) return none("save it as a recording first");
    const { source, info } = l;
    // A page's own loader gives no file.
    if (!(source instanceof WasmSource)) return none("this page gives no file of it");
    const run = () => {
      // A page can name one twice.
      const channels = [...new Set(this.#plot.tracks.map((t) => t.channel.name))];
      const { start, end } = this.#plot.target;
      // A persistence view shows no one span of the recording.
      const timeline = this.#persistence.id === null;
      const between = timeline ? this.selection : null;
      this.#closeExport = openExport(this.root, {
        source,
        name: this.#fileStem(l.src),
        channels,
        hidden: info.channels.filter((c) => !channels.includes(c.name)).length,
        screen: timeline ? [Math.floor(start), Math.ceil(end)] : null,
        between: between && [between.start, between.end],
      }, () => {
        const b = back();
        b.focus({ preventScroll: true });
        b.scrollIntoView({ block: "nearest" });
      });
    };
    return { disabled: false, run };
  }

  /** The name of the recording's file at `src`, without its extension. */
  #fileStem(src: URL): string {
    const file = src.protocol === "blob:" ? registeredName(src) : fileNameOf(src);
    return (file || "recording").replace(/\.tickwave$/, "");
  }

  /** Saves the plot as it stands, on the viewer's own background, as a PNG named after the
   * recording. */
  async #savePicture(): Promise<void> {
    const src = this.#loaded?.src;
    if (!src) return;
    const folded = this.#persistence.id !== null;
    if (!folded) await this.#plot.whenSettled();
    const under = [this.#plot.palette!.page, getComputedStyle(this.#viewer).backgroundColor];
    const picture = (folded ? this.#persistence : this.#plot).picture(under);
    const name = `${this.#fileStem(src)}.png`;
    const png = await new Promise<Blob | null>((made) => picture.toBlob(made));
    if (!png) return this.fail(new Error(`the picture, ${picture.width} by ${picture.height} pixels, is larger than this browser saves`));
    download(this.root, name, png);
    this.#say(`Saved ${name}`);
  }

  /** The tick under a viewport x, or null before the view is drawn. */
  tickAt(clientX: number): number | null {
    if (!this.#plot.layout) return null;
    return this.#plot.tickAt(clientX - this.#plotBox.getBoundingClientRect().left);
  }

  // The shelf -------------------------------------------------------------------------------------

  #makeShelf(stands: Stands): Shelf {
    const info = () => this.#loaded?.info ?? null;
    const time = (tick: number) => {
      const i = info();
      return i ? formatInterval(tick, i.timebase, readingStep(i)) : "";
    };
    const { length, timebase } = { length: () => info()?.length ?? 0, timebase: () => info()?.timebase ?? { num: 1, den: 1 } };
    return new Shelf({
      decode: () => this.#decoding.decode,
      length,
      timebase,
      time,
      ms: (tick) => {
        const i = info();
        return i ? plainMs(tick, i.timebase, readingStep(i)) : "";
      },
      widestTime: () => (info() ? time(length()) : null),
      window: () => [Math.floor(this.#plot.target.start), Math.ceil(this.#plot.target.end)],
      beside: () => {
        const { palette } = this.#plot;
        const l = this.#loaded;
        return l && palette && { source: l.source, info: l.info, palette, name: (i) => this.#plot.shownName(l.info.channels[i]) };
      },
      notes: () => (this.#loaded ? this.#decoding.annotationsOf(this.#loaded).list : []),
      readNotes: async () => {
        if (this.#loaded?.annotations.partial) await this.#readAnnotations(null);
      },
      partial: () => this.#loaded?.annotations.partial === true,
      mayWrite: () => this.#writer.can,
      writeNote: (id) => this.#writer.about(id),
      editNote: (id) => this.#writer.edit(id),
      removeNote: (id) => void this.#writer.remove(id),
      leaving: (then) => this.#writer.leave(then),
      channels: () => (info()?.channels ?? []).map((c) => this.#plot.shownName(c)),
      selected: () => this.#decoding.selectedFull,
      noted: () => (this.#shelf.noted ? this.#plot.focus : null),
      go: (at) => void this.#decoding.select(at, true),
      goToNote: (id) => this.#openNote(id),
      goToTime: (tick) => this.#goToTime(tick),
      goToChannel: (channel) => {
        const { name } = info()!.channels[channel];
        if (this.#hidden().includes(name)) this.#bringBack(name);
        else this.#rows.show(channel);
      },
      setUp: (analysis, back) => this.#dialog.openEdit(analysis, back),
      marksName: () => (this.selection ? "A to B" : this.#plot.cursors.a !== null ? "At A" : null),
      pairing: () => this.#pairs.open,
      follow: (citation) => (this.#decoding.selectedItem = citation),
      frame: () => (this.#shelf.noted ? void this.show(this.#plot.focus!) : this.#decoding.frameSelected()),
      bring: (start, end) => void this.#decoding.bringIntoView(start, end),
      light: (stretch) => this.#decoding.light(stretch),
      plot: () => this.#plot,
      loaded: () => this.#loaded,
      plotAt: () => this.#plotBox.getBoundingClientRect().left,
      column: () => this.#plot.layout?.plotLeft ?? 0,
      measure: (start, end) => {
        if (this.#ends(start, end)) return this.#takeMarksAway();
        this.#setMarks({ a: start, b: end });
      },
      measured: (start, end) => this.#ends(start, end),
      expect: (of, expects) => void this.#decoding.expect(of, expects),
      notesOn: (s) => this.#notesOn(s),
      readsOf: (id) => this.#readsOf(id),
      openNote: (id) => this.#openNote(id),
      noteShown: (of) => this.#decoding.noteShown(of),
      menu: (of, at, back) => this.#itemMenu.open(of, at, back),
      menuAt: (item, at, back) => void this.#menuAt(item, at, back),
      back: () => this.#plotBox.focus({ preventScroll: true }),
      copy: (text) => this.#copy(text),
      step: (which) => void (this.#shelf.noted ? this.#stepNote(which === "next" ? 1 : -1) : this.#decoding.stepItem(which, true)),
      canStep: (which) => (this.#shelf.noted ? this.#noteBeside(which === "next" ? 1 : -1) !== undefined : this.#decoding.canStep(which, true)),
      notePlace: () => {
        const [at, list] = this.#likeNoted();
        return at < 0 ? null : [at + 1, list.length];
      },
      letGo: () => {
        this.#decoding.selectItem(null);
        this.#shelf.setNote(null);
        this.#plot.focus = null;
        this.#plot.invalidate();
      },
      changing: (make, pressed) => this.#changing(make, pressed),
      sized: () => this.#sized(),
      marked: () => this.#strip.follow(),
      listed: (key, open) => {
        if (key === "marks") void this.#measureList.render();
        if (key === "pairs" && !open) this.#pairs.close();
        this.#flags.follow();
      },
      fail: (e) => this.fail(e),
    }, stands);
  }

  #makeWriter(): Writer {
    return new Writer({
      loaded: () => this.#loaded,
      notes: () => this.#loaded && this.#decoding.annotationsOf(this.#loaded),
      note: (id) => this.#noteAt(id),
      selected: () => (this.#shelf.noted ? null : this.#decoding.selectedFull),
      wiresOf: (k) => this.#decoding.wiresOf(k),
      shelf: () => this.#shelf,
      time: (tick) => formatInterval(tick, this.#loaded!.info.timebase, readingStep(this.#loaded!.info)),
      shownName: (name) => this.#plot.shownNames.get(name) ?? name,
      look: (role) => {
        const look = this.#plot.lookOf(role);
        return look && { look, line: this.#plot.palette!.lineWeight };
      },
      window: () => [this.#plot.target.start, this.#plot.target.end],
      marks: () => ({ ...this.#plot.cursors }),
      setMarks: (m) => this.#setMarks(m),
      see: (start, end) => {
        const w = this.#plot.target;
        if (end < w.start || start > w.end) this.#decoding.bringIntoView(start, end);
      },
      movedBy: (channels) => this.#editor.movedBy(channels),
      figure: async ({ channel, what }, start, end) => {
        const l = this.#loaded!;
        const at = l.info.channels.findIndex((c) => c.name === channel);
        const many = (await l.source.edgeCount?.(at, start, end)) ?? 0;
        return many > WHILE_WRITING ? "" : ((await this.#figure({ channel, what: what as MeasureKind }, start, end))?.value ?? null);
      },
      draw: (note, instead) => {
        const lane = (note === null) !== (this.#plot.draft === null);
        this.#plot.draft = note && { note, instead };
        // The lane may come and go with it.
        if (lane) this.#layout(true);
        else this.#plot.invalidate();
      },
      landed: async () => {
        await this.#annotating;
      },
      open: async (id, go) => {
        if (go) {
          this.#openNote(id);
          // The page's list may lie far under it. At once: Firefox drops a smooth scroll here, as
          // the card's opening moves the page under it.
          this.#shelf.el.scrollIntoView({ block: "nearest" });
          return;
        }
        if (this.#loaded?.annotations.decode.pending.some((w) => w.alias.id === id)) await this.#decoding.decode?.ready;
        const a = this.#noteAt(id);
        if (!a) return;
        this.#stand(a);
        this.#shelf.openDetails();
        this.#plot.invalidate();
      },
      back: () => this.#plotBox.focus({ preventScroll: true }),
      fail: (e) => this.fail(e),
    });
  }

  /** A press on note `id` in the lane: what it says is read in the shelf, unless the page shows it
   * itself; and one with no more to it than its label, only where a reader can change it. */
  #pressNote(id: string): void {
    const reads = this.#writer.can || this.#noteAt(id)?.text;
    if (!this.emit("tickwave-annotation", { id }, true) || !reads) return void this.show(id);
    this.#openNote(id);
    if (this.#shelf.below) this.#say("The note's text is below");
  }

  /** Shows note `id` on the plot, and what it says in the shelf. */
  #openNote(id: string): void {
    const a = this.#noteAt(id);
    if (a) {
      this.#stand(a);
      this.#shelf.openDetails();
    }
    if (a && this.#unread(id)) this.#go(this.#around(a.start, a.end, this.#loaded!.info.length), true);
    else void this.show(id);
  }

  #copy(text: string): void {
    void navigator.clipboard?.writeText(text).catch(() => {});
  }

  /** Whether A and B stand on ticks `start` and `end`. */
  #ends(start: number, end: number): boolean {
    const { a, b } = this.#plot.cursors;
    return a === start && b === end;
  }

  /** The notes that start and end within item `s`, those that name it first. */
  #notesOn(s: Selected): readonly NoteOf[] {
    const l = this.#loaded;
    if (!l) return [];
    const within = this.#decoding.annotationsOf(l).list.filter((a) => a.start >= s.start && (a.end ?? a.start) <= s.frameEnd);
    const names = (a: Annotation) => a.ref === s.citation;
    const on = [...within.filter(names), ...within.filter((a) => !names(a))];
    return on.map((a) => ({ id: a.id, words: noteText(a) || a.text?.trim() || a.id, measures: this.#measures(a) }));
  }

  /** What `#readsOf` measures for note `a`, and where: null where that is nothing. */
  #measures(a: Annotation): string | null {
    return a.measure !== null && a.end !== null ? JSON.stringify([a.measure, a.start, a.end]) : null;
  }

  /** What note `id` measures, in words, as a reference's preview states it. */
  async #readsOf(id: string): Promise<string | null> {
    const a = this.#noteAt(id);
    if (!a?.measure || a.end === null) return null;
    const r = await this.#figure(a.measure, a.start, a.end);
    return r && `${a.measure.channel} ${r.value} ${r.note}`;
  }

  async #figure({ channel, what }: Measure, start: number, end: number): Promise<Reading | null> {
    const { source, info } = this.#loaded!;
    const at = info.channels.findIndex((c) => c.name === channel);
    const c = info.channels[at];
    return c?.kind === "digital" ? measureReading(what, await sourceEdges(source, at, c, start, end), info.timebase) : null;
  }

  /** Opens the menu of an item known by its place alone, once the decode has said what it is. */
  async #menuAt(item: Pick<ItemAt, "analysis" | "key">, at: Point, back: () => void): Promise<void> {
    try {
      const s = await this.#decoding.decode?.select(item.analysis, item.key);
      if (s) this.#itemMenu.open(itemOf(s), at, back);
    } catch (e) {
      if (!isAbort(e)) this.fail(e);
    }
  }

  /** The recording, and its sidecar where that isn't in it, as another page can name them: by their
   * addresses, and a file opened here by its name. */
  #filesNamed(): { readonly src: string; readonly annotations: string | null } {
    const src = this.#loaded!.src;
    const annotations = this.getAttribute("annotations");
    if (src.protocol !== "blob:") return { src: src.href, annotations: annotations === null ? null : absolute(annotations).href };
    const beside = registeredSidecar(src).find((f) => f.name.endsWith(".toml"));
    return { src: addressOf(registeredName(src) ?? ""), annotations: beside ? addressOf(beside.name) : null };
  }

  /** The notes of the kind of the one on the card, or those of none where it has none, and its
   * place there. */
  #likeNoted(): readonly [number, readonly Annotation[]] {
    const note = this.#noteAt(this.#plot.focus);
    const list = note ? ofKind(this.#decoding.annotationsOf(this.#loaded!), note.kind) : [];
    return [list.findIndex((a) => a.id === note?.id), list];
  }

  /** The one after the note on the card, or with -1, before it. */
  #noteBeside(by: number): Annotation | undefined {
    const [at, list] = this.#likeNoted();
    return at < 0 ? undefined : list[at + by];
  }

  async #stepNote(by: number): Promise<void> {
    if (this.#loaded?.annotations.partial) await this.#readAnnotations(null);
    const to = this.#noteBeside(by);
    if (to) await this.show(to.id);
  }

  // Pointer and keys ------------------------------------------------------------------------------

  /** The `wheel` attribute is `"zoom"`: the plain wheel zooms with no press first. */
  #wheelAtOnce(): boolean {
    return this.getAttribute("wheel") === "zoom";
  }

  #local(e: PointerEvent | WheelEvent | MouseEvent): { x: number; y: number } {
    const r = this.#plotBox.getBoundingClientRect();
    const [x, y, head] = [e.clientX - r.left, e.clientY - r.top, this.#headAt()];
    const onHead = head > 0 && y >= head && y < head + this.#plot.layout!.rowsTop;
    return { x, y: onHead ? y - head : y };
  }

  /** Has `tick` in the middle: a window too wide for that closes in on it, as far as a fiftieth of
   * the recording. */
  #goToTime(tick: number): void {
    const { start, end } = this.#plot.target;
    const [first, last] = [this.#start(), this.#extent()];
    const half = Math.min((end - start) / 2, Math.max(tick - first < last - tick ? tick - first : last - tick, (last - first) / 100));
    this.#go({ start: tick - half, end: tick + half }, true);
  }

  /** Shows where a figure of `channel` is, a period or one sample; what it gives goes back from
   * there, where the reader hasn't gone on. */
  #seeFigure({ start, end }: { readonly start: number; readonly end: number }, channel: number): () => void {
    const was = { ...this.#plot.target };
    const stood = this.#scroll.scrollTop;
    this.#scrolling(() => this.#rows.bringChannel(channel));
    const put = this.#scroll.scrollTop;
    if (end > start) this.#go(this.#around(start, end, this.#loaded!.info.length), true);
    else this.#goToTime(start);
    const there = { ...this.#plot.target };
    return () => {
      const now = this.#plot.target;
      if (now.start === there.start && now.end === there.end) this.#go(was, true);
      if (this.#scroll.scrollTop === put) this.#scrolling(() => (this.#scroll.scrollTop = stood));
    };
  }

  /** Has `scroll` scroll the rows for the reader, who hasn't: shut, the shelf puts them back. */
  #scrolling(scroll: () => void): void {
    const was = this.#scroll.scrollTop;
    scroll();
    if (this.#stood?.put === was) this.#stood.put = this.#scroll.scrollTop;
  }

  /** The keys that work anywhere in the open view but in a field. */
  #viewerKey(e: KeyboardEvent): void {
    const typing = (e.target as Element).closest("input, textarea, select, [contenteditable]");
    if (browserKey(e) || e.defaultPrevented || typing || this.#persistence.id !== null) return;
    const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
    if (key === "Backspace") this.#travel(e.shiftKey ? "forward" : "back");
    else if (key === "/") this.#shelf.find();
    else if ((key === "n" || key === "p") && this.#shelf.steps) this.#shelf.step(key === "n" ? 1 : -1);
    else if (key === "m" && this.#plot.cursors.a !== null) this.#shelf.press("marks");
    else if (key === "e" && this.selection) this.#pressPairs();
    else return;
    e.preventDefault();
  }

  /** On a page that is the view, `/` works wherever the focus is, but in a field. */
  readonly #onPageKey = (e: KeyboardEvent) => {
    const on = e.composedPath()[0];
    if (e.key !== "/" || !this.open || this.#article || e.defaultPrevented || browserKey(e) || this.#persistence.id !== null) return;
    if (on instanceof Element && on.closest("input, textarea, select, [contenteditable], dialog")) return;
    e.preventDefault();
    this.#shelf.find();
  };

  /** The menu of the item whose box is at a point on screen, or for a key of the one selected; else
   * that of A to B, where the point lies between them. */
  #menuOnPlot(at: Point | null): boolean {
    const box = this.#plotBox;
    const from = box.getBoundingClientRect();
    const hit = at && this.#plot.layout ? this.#plot.hit(at.x - from.left, at.y - from.top) : null;
    const item = at ? (hit?.area === "track" ? hit.box : null) : this.#shelf.noted ? null : this.#plot.selectedItem;
    const stretch = item ? null : this.#stretchAt(at && at.x - from.left);
    if (!item && !stretch) return false;
    // A finger that rested for it selects nothing as it leaves.
    this.#drag = null;
    box.classList.remove("panning");
    const back = () => box.focus({ preventScroll: true });
    if (!item) {
      this.#menuOfStretch(stretch!, at ?? placeAt(box), back);
      return true;
    }
    const drawn = at ? null : this.#plot.boxOf(item);
    void this.#menuAt(item, at ?? (drawn ? { x: from.left + Math.max(0, drawn.x0), y: from.top + drawn.y1 } : placeAt(box)), back);
    return true;
  }

  /** A to B, where the plot's `x` lies between them, or null for a key. */
  #stretchAt(x: number | null): { readonly start: number; readonly end: number } | null {
    const s = this.#persistence.id === null && this.#plot.layout ? this.selection : null;
    if (!s || x === null) return s;
    const { plotLeft, plotRight } = this.#plot.layout!;
    const inside = x >= plotLeft && x <= plotRight && x >= this.#plot.xAt(s.start) && x <= this.#plot.xAt(s.end);
    return inside ? s : null;
  }

  #menuOfStretch({ start, end }: { readonly start: number; readonly end: number }, at: Point, back: () => void): void {
    const { info, src } = this.#loaded!;
    const trim = this.#flagTools().find((t) => t.key === "trim");
    this.#stretchMenu.openAt(at, `A to B, ${formatInterval(end - start, info.timebase, readingStep(info))}`, [
      { label: "Zoom to it", run: () => this.#go(this.#around(start, end, info.length), true) },
      ...(this.#writer.can ? [{ label: "Note this…", run: () => this.#writer.write() }] : []),
      {
        label: "Copy for a page",
        title: "As a view of the recording that opens on it, with the rows shown",
        disabled: this.shaping || isMergePreview(src),
        why: "save it as a recording first",
        run: () => this.#copy(viewForPage(this.#filesNamed(), [start, end], this.#plot.tracks.map((t) => t.channel.name))),
      },
      ...(trim ? [{ label: trim.on!.is ? trim.on!.undoes : trim.title, run: () => trim.press() }] : []),
    ], back);
  }

  /** What stands beside the cursors' flags. */
  #flagTools(): readonly FlagTool[] {
    const [measuring, pairing, both] = [this.#shelf.inSight("marks"), this.#shelf.inSight("pairs"), this.selection !== null];
    const measure = () => this.#shelf.press("marks", this.#flags.tool("measure"));
    const list = (key: "measure" | "pairs", icon: IconName, words: string, title: string, keys: string, is: boolean, undoes: string, press: () => void): FlagTool =>
      ({ key, icon, words, title, keys, on: { is, undoes }, press });
    return [
      both
        ? list("measure", "marks", "Measure", "What each channel does from A to B", "M", measuring, "Put away what each channel does", measure)
        : list("measure", "marks", "Measure", "What each channel reads at A", "M", measuring, "Put away what each channel reads", measure),
      ...(both && this.#digital.length > 0
        ? [list("pairs", "pairs", "Every pair", "Every pair of edges like these two", "E", pairing, "Put away every pair", () => this.#pressPairs())]
        : []),
      ...(both && this.shaping ? [{
        key: "trim",
        icon: "cut",
        words: null,
        title: "Keep only A to B of every channel",
        on: { is: this.#editor.toStretch, undoes: "Put back what each channel kept" },
        press: () => this.#pressTrim(),
      } as const] : []),
      { key: "clear", icon: "close", words: null, title: this.#plot.cursors.b === null ? "Take A away" : "Take A and B away", on: null, press: () => this.#takeMarksAway() },
    ];
  }

  get #digital(): readonly Track[] {
    return this.#plot.drawn.filter((t) => t.channel.kind === "digital");
  }

  /** Finds every pair of edges like those the cursors are on, and pressed again puts them away. */
  #pressPairs(): void {
    const tool = this.#flags.tool("pairs");
    if (this.#shelf.inSight("pairs")) return this.#shelf.shutList(tool);
    this.#pairs.ask().then((asked) => asked && this.#shelf.openList("pairs", tool)).catch((e: unknown) => this.fail(e));
  }

  /** Trims every channel to A to B, and pressed again puts back what they kept. */
  #pressTrim(): void {
    const s = this.selection;
    if (this.#editor.toStretch) this.#editor.takeBack();
    else if (s) this.#editor.trimTo(s.start, s.end);
  }

  #listen(): void {
    const box = this.#plotBox;
    asksForMenu(box, (at) => this.#menuOnPlot(at));
    // In the capture phase: a press on a scale or a handle counts as one in the plot.
    const pressed = (e: PointerEvent) => {
      this.#wheelZooms ||= e.pointerType !== "touch";
      this.#unsay(KEYS_SAID);
    };
    for (const e of [box, this.#strip.over]) e.addEventListener("pointerdown", pressed, { capture: true });
    this.root.querySelector(".stage")!.addEventListener("pointerleave", () => (this.#wheelZooms = false));
    this.#viewer.addEventListener("keydown", (e) => this.#viewerKey(e));
    box.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || !this.#plot.layout) return;
      const p = this.#local(e);
      this.#pointers.set(e.pointerId, p);
      box.setPointerCapture(e.pointerId);
      // A drag or a pinch during an ease starts from where the ease was going.
      if (this.#plot.easing) this.#plot.view = { ...this.#plot.target };
      if (this.#pointers.size === 2) {
        if (this.#drag?.cursor && this.#drag.moved) this.#letCursorGo();
        this.#putStretchBack(this.#drag);
        this.#drag = null;
        const [a, b] = [...this.#pointers.values()];
        this.#pinch = { distance: Math.abs(a.x - b.x) || 1, mid: (a.x + b.x) / 2, view: { ...this.#plot.view } };
        return;
      }
      const hit = this.#plot.hit(p.x, p.y);
      // A finger moving up or down scrolls the page, as the plot's touch-action leaves it to.
      const values = hit.area === "row" && e.pointerType !== "touch" && !this.#valuesFit ? this.#zoomedIn(hit.row) : null;
      const l = this.#plot.layout;
      const inPlot = p.x >= l.plotLeft && p.x <= l.plotRight;
      const sets = e.shiftKey && inPlot && hit.area !== "axis";
      const which = sets ? null : this.#plot.cursorAt(p.x, p.y, e.pointerType === "touch");
      const was = which && this.#plot.cursors[which];
      this.#drag = {
        id: e.pointerId,
        x: p.x,
        y: p.y,
        area: hit.area,
        sets,
        row: hit.area === "row" ? hit.row : -1,
        view: { ...this.#plot.view },
        values,
        cursor: which && was !== null ? { which, was, off: p.x - this.#plot.xAt(was) } : null,
        stretch: null,
        moved: false,
      };
    });
    box.addEventListener("pointermove", (e) => {
      const p = this.#local(e);
      if (e.pointerType === "mouse" || e.pointerType === "pen") {
        this.#prober.pointer = p;
        this.#rows.read();
      }
      if (this.#pointers.has(e.pointerId)) this.#pointers.set(e.pointerId, p);
      const pinch = this.#pinch;
      if (pinch && this.#pointers.size === 2) {
        this.#prober.hide();
        const [a, b] = [...this.#pointers.values()];
        const distance = Math.abs(a.x - b.x) || 1;
        const span = ((pinch.view.end - pinch.view.start) * pinch.distance) / distance;
        const l = this.#plot.layout!;
        const f = (pinch.mid - l.plotLeft) / (l.plotRight - l.plotLeft);
        const anchor = pinch.view.start + f * (pinch.view.end - pinch.view.start);
        const mid = (a.x + b.x) / 2;
        const g = (mid - l.plotLeft) / (l.plotRight - l.plotLeft);
        this.#plot.view = { start: anchor - g * span, end: anchor - g * span + span };
        this.#viewChanged();
        return;
      }
      const d = this.#drag;
      if (d && d.id === e.pointerId) {
        if (d.cursor) {
          this.#dragged(e);
          return;
        }
        if (!d.moved && Math.hypot(p.x - d.x, p.y - d.y) < DRAG_PX) return;
        d.moved = true;
        this.#prober.hide();
        if (d.area === "axis" || d.sets) this.#dragStretch(d, p.x, this.#plot.hit(p.x, p.y));
        else {
          box.classList.add("panning");
          const per = (d.view.end - d.view.start) / (this.#plot.layout!.plotRight - this.#plot.layout!.plotLeft);
          this.#plot.view = { start: d.view.start - (p.x - d.x) * per, end: d.view.end - (p.x - d.x) * per };
          const r = this.#plot.layout!.rows[d.row];
          const traces = this.#plot.rowTraces(d.row);
          if (d.values && r && traces) {
            this.#setRanges(d.row, moveEach(d.values, traces.map((t) => t.limits), (p.y - d.y) / (r.height - 12)));
          }
          this.#viewChanged();
        }
        return;
      }
      this.#hover(p.x, p.y);
      this.#prober.probe();
    });
    const end = (e: PointerEvent) => {
      this.#pointers.delete(e.pointerId);
      if (this.#pointers.size < 2) this.#pinch = null;
      const d = this.#drag;
      if (!d || d.id !== e.pointerId) return;
      this.#drag = null;
      box.classList.remove("panning");
      if (e.type === "pointercancel") {
        if (d.moved && d.cursor) this.#letCursorGo(d.cursor);
        this.#putStretchBack(d);
        return;
      }
      const p = this.#local(e);
      if (d.moved) {
        if (d.cursor) this.#letCursorGo();
        else if (d.area === "axis" || d.sets) {
          axisDragged = true;
          // One that came back to where it began sets nothing.
          if (this.selection) this.#measureList.rest(true);
          else this.#putStretchBack(d);
        } else if (d.view.start === this.#plot.view.start && d.view.end === this.#plot.view.end && !d.values) {
          // A drag that couldn't pan, the whole capture shown, may have meant to set A and B.
          this.#say(SHIFT_SETS);
        }
        this.#prober.probe();
        return;
      }
      const hit = this.#plot.hit(p.x, p.y);
      const l = this.#plot.layout!;
      const inPlot = p.x >= l.plotLeft && p.x <= l.plotRight;
      if (hit.area === "lane" && hit.note) {
        const { id } = hit.note;
        this.#writer.leave(() => this.#pressNote(id));
      }
      // The lane between its notes, and the room under the plot, place a cursor as the rows do, on no
      // row's edges.
      else if ((hit.area === "lane" || p.y >= l.height) && inPlot) this.#placeCursorAt(Math.round(this.#plot.tickAt(p.x)), e.pointerType === "touch");
      else if (hit.area === "row" && inPlot) this.#placeCursor(p.x, hit.row, e.pointerType === "touch");
      else if (hit.area === "track" && hit.box) {
        const { box } = hit;
        this.#writer.leave(() => {
          this.#boxPressed = { box, x: e.clientX, y: e.clientY, at: e.timeStamp };
          this.#decoding.selectItem(box);
        });
      }
      else if (hit.area === "axis" && !axisDragged) this.#say(AXIS_SETS);
      else if (hit.area === "track") {
        const column = this.#decoding.countedAt(hit.analysis, p.x);
        if (column) void this.#decoding.zoomTo(hit.analysis, column);
      }
    };
    box.addEventListener("pointerup", end);
    box.addEventListener("pointercancel", end);
    // A double click on an item's box zooms to it. Its first click has selected it, and the shelf
    // that opened for it may stand under the pointer by the second, or the rows be scrolled for it.
    let again: Box | null = null;
    this.#viewer.addEventListener("pointerdown", (e) => {
      const first = this.#boxPressed;
      this.#boxPressed = null;
      const near = first && e.timeStamp - first.at < DOUBLE_MS && Math.hypot(e.clientX - first.x, e.clientY - first.y) < DRAG_PX;
      again = near && e.button === 0 ? first.box : null;
      if (again) e.stopPropagation();
    }, { capture: true });
    this.#viewer.addEventListener("click", (e) => {
      if (!again) return;
      e.preventDefault();
      e.stopPropagation();
      this.#decoding.frame(again.start, again.end);
      again = null;
    }, { capture: true });
    box.addEventListener("pointerleave", () => {
      this.#onAxis = false;
      this.#prober.pointer = null;
      this.#prober.hide();
      this.#rows.read();
      this.#hoverBox = null;
      this.#hoverColumn = this.#hoverStop = null;
      this.#decoding.placeWash();
      this.#decoding.hover(null);
      if (this.#plot.hoverRow !== null || this.#plot.hoverNote !== null) {
        this.#plot.hoverRow = null;
        this.#plot.hoverNote = null;
        this.#plot.invalidate();
      }
    });
    box.addEventListener(
      "wheel",
      (e) => {
        if (!this.#plot.layout) return;
        const { x } = this.#local(e);
        // Over the names the plain wheel is the page's: a tall view would trap the reader.
        const plain = this.#wheelZooms || (this.#wheelAtOnce() && x >= this.#plot.layout.plotLeft);
        this.#wheeled(e, x, plain, e.target instanceof Element && e.target.classList.contains("scale") ? "the scale" : null);
      },
      { passive: false },
    );
    box.addEventListener("focus", () => {
      if (box.matches(":focus-visible")) this.#say(KEYS_SAID, 5000);
    });
    box.addEventListener("blur", () => this.#unsay(KEYS_SAID));
    box.addEventListener("keydown", (e) => {
      // A key a control in the plot acted on, or one on a row's name, is theirs.
      if (browserKey(e) || e.defaultPrevented || (e.target as Element).closest?.(".row-name")) return;
      this.#unsay(KEYS_SAID);
      if (this.#persistence.keydown(e)) return;
      const span = this.#plot.target.end - this.#plot.target.start;
      switch (e.key) {
        case "ArrowLeft":
          this.#panBy(-span * (e.shiftKey ? 0.5 : 0.125), true);
          break;
        case "ArrowRight":
          this.#panBy(span * (e.shiftKey ? 0.5 : 0.125), true);
          break;
        case "ArrowUp":
        case "+":
        case "=":
          this.#zoomBy(1 / 1.6, null);
          break;
        case "ArrowDown":
        case "-":
        case "_":
        case "−":
          this.#zoomBy(1.6, null);
          break;
        case "Home":
          this.#fit();
          break;
        case "Enter":
          if (e.shiftKey) this.#placeB();
          else this.#writer.leave(() => void this.#decoding.enter());
          break;
        case ".":
        case ">":
        case ",":
        case "<":
          this.#stepCursor(".,".includes(e.key) ? "a" : "b", ".>".includes(e.key) ? 1 : -1, this.#handles.indexOf(e.target as HTMLElement));
          break;
        case "Escape":
          if (this.#drag?.cursor && this.#drag.moved) {
            this.#letCursorGo(this.#drag.cursor);
            this.#drag = null;
          } else if (this.#drag?.stretch) {
            this.#putStretchBack(this.#drag);
            this.#drag = null;
          } else {
            this.#clearMarks();
            this.#decoding.stopLook();
          }
          break;
        default:
          return;
      }
      e.preventDefault();
    });
  }

  /** A wheel over the plot at `x`: it pans, or with Ctrl or Cmd, or `plain` as it is, zooms about
   * `x`. Where neither, the page scrolls, and the plot says how to zoom it, or `what`. */
  #wheeled(e: WheelEvent, x: number, plain: boolean, what: string | null): void {
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? this.#plot.layout!.width : 1;
    const dx = e.deltaX * unit;
    const dy = e.deltaY * unit;
    // A trackpad pinch arrives as a wheel with ctrlKey and small deltas.
    if (e.ctrlKey || e.metaKey || (plain && !e.shiftKey && Math.abs(dy) >= Math.abs(dx))) {
      e.preventDefault();
      this.#zoomBy(Math.exp(dy * 0.004), x);
      return;
    }
    if (e.shiftKey || Math.abs(dx) > Math.abs(dy)) {
      e.preventDefault();
      this.#panBy((Math.abs(dx) > Math.abs(dy) ? dx : dy) * this.#plot.perPx);
      return;
    }
    this.#hint(what);
  }

  #hintTimer = 0;

  /** Says how to zoom: the capture, or `what`. Nothing where the wheel zooms as it is. */
  #hint(what: string | null = null): void {
    if (this.#wheelAtOnce()) return;
    this.#say(`Click the plot and scroll to zoom${what ? ` ${what}` : ""}, or ${zoomKey()} + scroll`, 1600);
  }

  /** `text` over the plot, a line, for `ms`. */
  #say(text: string, ms = 2000): void {
    const hint = this.root.querySelector(".hint") as HTMLElement;
    hint.textContent = text;
    hint.classList.add("shown");
    clearTimeout(this.#hintTimer);
    this.#hintTimer = window.setTimeout(() => hint.classList.remove("shown"), ms);
  }

  /** Takes `text` off the plot where it shows. */
  #unsay(text: string): void {
    const hint = this.root.querySelector(".hint") as HTMLElement;
    if (hint.textContent !== text || !hint.classList.contains("shown")) return;
    clearTimeout(this.#hintTimer);
    hint.classList.remove("shown");
  }

  #hover(x: number, y: number): void {
    const hit = this.#plot.hit(x, y);
    const cursor = this.#plot.cursorAt(x, y, false);
    // Coming onto the time axis, the plot says what a drag there does.
    if (hit.area === "axis" && !this.#onAxis && !axisDragged && !cursor) this.#say(AXIS_SETS);
    this.#onAxis = hit.area === "axis";
    const row = hit.area === "row" ? hit.row : null;
    const note = hit.area === "lane" ? (hit.note?.id ?? null) : null;
    const box = hit.area === "track" ? hit.box : null;
    const counted = hit.area === "track" && !box ? this.#decoding.countedAt(hit.analysis, x) : null;
    const column = counted && hit.area === "track" ? { analysis: hit.analysis, ...counted } : null;
    this.#hoverBox = box;
    const said = hit.area === "track" && !box && !column ? this.#decoding.stoppedAt(hit.analysis, x) : null;
    this.#hoverStop = said !== null && hit.area === "track" ? { analysis: hit.analysis, said } : null;
    this.#plotBox.style.cursor = cursor ? "ew-resize" : note || box ? "pointer" : column ? "zoom-in" : hit.area === "axis" ? "col-resize" : "";
    const was = this.#decoding.hoverItem;
    const item = box && { analysis: box.analysis, key: box.key, start: box.start };
    const wasColumn = this.#hoverColumn;
    if (wasColumn !== column && !(wasColumn && column && wasColumn.analysis === column.analysis && wasColumn.start === column.start)) {
      this.#hoverColumn = column;
      this.#decoding.placeWash();
    }
    if (!sameItem(was, item)) this.#decoding.hover(item);
    if (row !== this.#plot.hoverRow || note !== this.#plot.hoverNote) {
      this.#plot.hoverRow = row;
      this.#plot.hoverNote = note;
      this.#plot.invalidate();
    }
  }

  /** After a draw: what lies under a still pointer now, as the window moves or a track's answer
   * lands, so the wash goes from a column the track now draws as boxes and follows the counts
   * where it still draws them. */
  #rehover(): void {
    const p = this.#prober.pointer;
    this.#rows.read();
    if (p && !this.#drag) this.#hover(p.x, p.y);
    this.#decoding.placeWash();
    this.#decoding.placeBoxWash();
  }

  /** Shift+Enter on the plot: places cursor B at the view's middle, or A where none is placed. */
  #placeB(): void {
    const middle = Math.round((this.#plot.view.start + this.#plot.view.end) / 2);
    if (this.#plot.cursors.a !== null) this.#nextCursor = "b";
    this.#placeCursorAt(middle);
  }

  /** A cursor snaps to the nearest edge of the clicked row within a few pixels, else to a tick. */
  #placeCursor(x: number, row: number, tap: boolean): void {
    const track = this.#plot.trackOf(row);
    if (track?.channel.kind === "digital") this.#along = track.index;
    this.#placeCursorAt(this.#snapped(x, [track]).tick, tap);
  }

  /** The nearest edge that `tracks` draw within a few pixels of `x`, and the channel it is `on`, or
   * the tick at `x`. */
  #snapped(x: number, tracks: readonly (Track | undefined)[]): Snapped {
    const at = this.#plot.tickAt(x);
    const snapped: { tick: number; on: number | null } = { tick: Math.round(at), on: null };
    let least = SNAP_PX;
    for (const t of tracks) {
      if (t?.tile?.kind !== "edges") continue;
      const edges = t.tile.data.ticks;
      const i = lowerBound(edges, at);
      for (const j of [i - 1, i]) {
        const away = j >= 0 && j < edges.length ? Math.abs(this.#plot.xAt(edges[j]) - x) : Infinity;
        if (away > least || (away === least && snapped.on !== null)) continue;
        least = away;
        snapped.tick = edges[j];
        snapped.on = t.index;
      }
    }
    return snapped;
  }

  /** `x` where it is over the plot's times, else the end of them it is past. */
  #inside(x: number): number {
    const l = this.#plot.layout!;
    return Math.max(l.plotLeft, Math.min(l.plotRight, x));
  }

  /** Where an end of a dragged stretch goes for a pointer at `x`: to a near edge of the row the
   * pointer is on, or off the rows, of any. */
  #stretchEnd(x: number, on: { readonly area: Hit["area"]; readonly row?: number }): Snapped {
    return this.#snapped(this.#inside(x), on.area === "row" ? [this.#plot.trackOf(on.row ?? -1)] : this.#plot.drawn);
  }

  /** Has A stand where drag `d` began, and B at `x`. */
  #dragStretch(d: Drag, x: number, hit: Hit): void {
    if (!d.stretch) {
      d.stretch = { from: this.#stretchEnd(d.x, d), was: { ...this.#plot.cursors }, on: this.#on };
      this.#unsay(AXIS_SETS);
    }
    const { from } = d.stretch;
    const near = this.#stretchEnd(x, hit);
    // Both by one edge make no stretch: B goes with the pointer until it is past it.
    const to = near.tick === from.tick ? { tick: Math.round(this.#plot.tickAt(this.#inside(x))), on: null } : near;
    this.#setCursors(from.tick, to.tick === from.tick ? null : to.tick);
    this.#on = { a: from.on ?? this.#along, b: to.on ?? this.#along };
    this.#nextCursor = "a";
    this.#plot.invalidate();
    this.#measureList.follow();
  }

  /** The marks as they were before drag `d` set a stretch, where it did. */
  #putStretchBack(d: Drag | null): void {
    if (!d?.stretch) return;
    const { was, on } = d.stretch;
    this.#measureList.rest();
    this.#setMarks(was);
    this.#on = on;
  }

  /** The pointer took hold of cursor `which` by its flag, which stands at the plot's edge where the
   * cursor is out of sight. */
  #grabCursor(which: "a" | "b", e: PointerEvent): void {
    const was = this.#plot.cursors[which];
    if (was === null) return;
    if (this.#plot.easing) this.#plot.view = { ...this.#plot.target };
    const { x, y } = this.#local(e);
    const cursor = { which, was, off: x - this.#inside(this.#plot.xAt(was)) };
    this.#drag = { id: e.pointerId, x, y, area: "axis", sets: false, row: -1, view: { ...this.#plot.view }, values: null, cursor, stretch: null, moved: false };
  }

  /** The pointer that holds a cursor moved. */
  #dragged(e: PointerEvent): void {
    const d = this.#drag;
    const { x, y } = this.#local(e);
    if (!d?.cursor || d.id !== e.pointerId || (!d.moved && Math.hypot(x - d.x, y - d.y) < DRAG_PX)) return;
    // Escape in the plot puts the cursor back.
    if (!d.moved && d.area === "axis") this.#plotBox.focus({ preventScroll: true });
    d.moved = true;
    this.#prober.hide();
    this.#dragCursor(d.cursor.which, x - d.cursor.off, y < 0 ? { area: "axis" } : this.#plot.hit(x, y));
  }

  /** The pointer let a cursor's flag go: whether it had moved it. */
  #dropped(e: PointerEvent): boolean {
    const d = this.#drag;
    // Escape let it go before.
    if (d?.id !== e.pointerId) return true;
    this.#drag = null;
    if (d.moved && d.cursor) this.#letCursorGo(e.type === "pointercancel" ? d.cursor : undefined);
    return d.moved;
  }

  /** Moves cursor `which` to `x` as a drag does: to a near edge of the row the pointer is on, or on
   * the axis, of any row. */
  #dragCursor(which: "a" | "b", x: number, hit: Hit): void {
    const under = hit.area === "row" ? this.#plot.trackOf(hit.row) : undefined;
    const { tick, on } = this.#snapped(this.#inside(x), hit.area === "axis" ? this.#plot.drawn : [under]);
    this.#along = on ?? (under?.channel.kind === "digital" ? under.index : this.#along);
    if (this.#moveCursor(which, tick)) this.#measureList.follow();
  }

  /** Ends a cursor's drag, putting back the cursor `back` gives where it was. */
  #letCursorGo(back?: { readonly which: "a" | "b"; readonly was: number }): void {
    if (back) this.#moveCursor(back.which, back.was);
    this.#measureList.rest();
  }

  /** Moves cursor `which` to `tick`, the other where it is. Whether that moved it. */
  #moveCursor(which: "a" | "b", tick: number): boolean {
    const { a, b } = this.#plot.cursors;
    if ((which === "a" ? a : b) === tick) return false;
    this.#setCursors(which === "a" ? tick : a, which === "b" ? tick : b);
    this.#nextCursor = this.#plot.cursors.b === null ? "b" : "a";
    this.#plot.invalidate();
    return true;
  }

  /** Moves a cursor to a `tick` typed in and shows it there, or gives how far the capture goes. */
  #goTo(which: "a" | "b", tick: number): string | null {
    const info = this.#loaded?.info;
    if (!info) return null;
    const [start, end] = [this.#start(), this.#extent()];
    if (tick < start || tick > end) {
      const time = (t: number) => formatInterval(t, info.timebase, readingStep(info));
      return `The capture goes from ${time(start)} to ${time(end)}`;
    }
    if (this.#moveCursor(which, tick)) void this.#measureList.render();
    this.#reveal(tick);
    return null;
  }

  /** Pans `tick` to the window's middle where it is outside it. */
  #reveal(tick: number): void {
    const { start, end } = this.#plot.target;
    if (tick < start || tick > end) this.#panBy(tick - (start + end) / 2, true);
  }

  /** Steps cursor `which` to the next edge (`dir` 1) or the last one before it, along row `row`'s
   * channel, or where that is -1, the channel the cursors were last on. */
  #stepCursor(which: "a" | "b", dir: 1 | -1, row: number): void {
    const s = this.#stepping;
    if (s.due >= STEPS_DUE) return;
    const on = this.#plot.trackOf(row);
    if (on?.channel.kind === "digital") this.#along = on.index;
    const run = s.run;
    s.due++;
    s.last = s.last
      .then(() => (run === s.run ? this.#stepOnce(which, dir, () => run === s.run) : undefined))
      .catch((e: unknown) => this.fail(e))
      .finally(() => s.due--);
  }

  /** One step (`#stepCursor`), taken unless it is no longer `wanted` once its edge is found. It goes
   * from the cursor, B's from A where B isn't placed, or where that isn't in view, from the
   * window's middle. As with Shift+Enter, B's places A where that isn't placed. */
  async #stepOnce(which: "a" | "b", dir: 1 | -1, wanted: () => boolean): Promise<void> {
    const digital = this.#plot.drawn.filter((t) => t.channel.kind === "digital");
    const on = digital.find((t) => t.index === this.#along) ?? digital[0];
    const c = on?.channel;
    const l = this.#loaded;
    if (!l || c?.kind !== "digital") {
      this.#say("No digital channel to step along");
      return;
    }
    const { a, b } = this.#plot.cursors;
    const { start, end } = this.#plot.target;
    const to = a === null ? "a" : which;
    const at = to === "a" ? a : (b ?? a);
    const from = at !== null && at >= start && at <= end ? at : Math.round((start + end) / 2);
    const known = knownSpan(c);
    const edge = await findEdge(l.source, on.index, c, dir > 0 ? from + 1 : known.start.axis, dir > 0 ? known.end.axis : from, dir);
    if (!wanted()) return;
    const name = this.#plot.shownName(c);
    if (!edge) {
      this.#say(`No edge of ${name} ${dir > 0 ? "after" : "before"} this`);
      return;
    }
    if (on.index !== this.#steppedAlong) this.#say(`Along ${name}`);
    this.#steppedAlong = on.index;
    this.#along = on.index;
    this.#moveCursor(to, edge.axis);
    this.#reveal(edge.axis);
    await this.#measureList.render();
  }

  /** Puts A on an edge of channel `a` at `from` and B on its partner of `b`'s at `to`, or takes B
   * away where it has none, and shows them. */
  #goToPair(a: number, from: number, b: number, to: number | null): void {
    this.#setCursors(from, to);
    this.#on = { a, b };
    this.#nextCursor = to === null ? "b" : "a";
    const half = to === null ? 0 : (to - from) / 2;
    this.#plot.view = this.#around(from - half, (to ?? from) + half, this.#loaded!.info.length);
    this.#viewChanged();
    void this.#measureList.render();
  }

  /** Takes back the trim just made, where one was, else removes both cursors. */
  #clearMarks(): void {
    if (!this.#editor.takeBack()) this.#takeMarksAway();
  }

  /** Those of a note being written go with it. */
  #takeMarksAway(): void {
    if (this.#writer.on) return this.#writer.leave();
    this.#stepping.run++;
    this.#setMarks({ a: null, b: null });
  }

  /** A and B on a stretch's ends as a page sets them, held to the capture, or both away. */
  #setStretch({ a, b }: Marks): void {
    const held = (tick: number | null) => (tick === null ? null : Math.max(this.#start(), Math.min(this.#extent(), tick)));
    const [from, to] = [held(a), held(b)];
    this.#setMarks(from === to ? { a: null, b: null } : { a: from, b: to });
    if (this.selection) void this.#measureList.render(true);
  }

  #setMarks({ a, b }: Marks): void {
    this.#setCursors(a, b);
    this.#nextCursor = a !== null && b === null ? "b" : "a";
    this.#plot.invalidate();
    void this.#measureList.render();
    this.#shelf.marksChanged();
  }

  /** Places cursor A, or B after it, at `tick`; A by a tap where `tap`: the plot then says that the
   * next tap places B. */
  #placeCursorAt(tick: number, tap = false): void {
    if (this.#nextCursor === "a") {
      this.#setCursors(tick, null);
      this.#nextCursor = "b";
      if (tap) this.#say(TAP_AGAIN, 4000);
    } else {
      this.#unsay(TAP_AGAIN);
      this.#setCursors(this.#plot.cursors.a, tick);
      this.#nextCursor = "a";
    }
    this.#plot.invalidate();
    void this.#measureList.render();
  }

  /** Moves the cursors, and tells the page with `tickwave-cursor` when they change: each cursor's
   * tick, and its time at the recording's resolution; null where one is not placed. */
  #setCursors(a: number | null, b: number | null): void {
    const was = this.#plot.cursors;
    this.#plot.cursors = { a, b };
    if (was.a === a && was.b === b) return;
    this.#on = { a: was.a === a ? this.#on.a : this.#along, b: was.b === b ? this.#on.b : this.#along };
    this.#editor.forgetTrim();
    this.#shelf.marksChanged();
    const info = this.#loaded?.info;
    // A cursor is tied to no channel: it reads at the finest source's tick.
    const time = (t: number | null) => (t === null || !info ? null : formatInterval(t, info.timebase, readingStep(info)));
    this.emit("tickwave-cursor", { a, b, aTime: time(a), bTime: time(b) });
    this.#writer.marked();
  }

  // Stepping through one kind ----------------------------------------------------------------------

  #ofKind(): Annotation[] {
    const l = this.#loaded;
    const kind = this.#kind.value;
    if (!l || !kind || kind === ITEM_KIND || kind === PAIR_KIND) return [];
    return ofKind(this.#decoding.annotationsOf(l), kind);
  }

  /**
   * The kind dropdown: the annotations' kinds, in sidecar order, the first the default; and while
   * an item is selected, its kind, and while a figure of the pairs of edges is, those, which ‹ and ›
   * then step through, as `to` has them shown.
   * The stepper shows while it has a kind, held as wide as the widest it can show.
   */
  #renderKinds(to: typeof ITEM_KIND | typeof PAIR_KIND | null = null): void {
    const l = this.#loaded;
    if (!l) return;
    const item = this.#decoding.selectedFull;
    const all = stepKinds(this.#decoding.annotationsOf(l).list, item ? item.kind : null);
    const kinds = item ? all.slice(0, -1) : all;
    const pairs = this.#pairs.steps;
    const options = all.map((k, i): [string, string] => [i < kinds.length ? k : ITEM_KIND, k]);
    if (pairs) options.push([PAIR_KIND, pairs.words]);
    this.#steps.hidden = options.length === 0;
    const was = this.#kind.value;
    if (JSON.stringify(options) !== JSON.stringify([...this.#kind.options].map((o) => [o.value, o.text]))) {
      this.#kind.replaceChildren(...options.map(([v, words]) => new Option(words, v)));
    }
    const annotation = kinds.includes(this.#annotationKind) ? this.#annotationKind : (kinds[0] ?? "");
    const wanted = to ?? was;
    this.#kind.value = item && wanted === ITEM_KIND ? ITEM_KIND : pairs && wanted === PAIR_KIND ? PAIR_KIND : annotation;
    if (this.#kind.value !== was) this.#stepIndex = this.#kind.value === ITEM_KIND ? -1 : this.#decoding.namedSelection(this.#ofKind());
    this.#holdKindWidth(kinds);
    this.#renderSteps();
  }

  /** The kind dropdown as wide as the widest of `kinds` and every analysis's kinds, so it holds
   * its width as it moves between them. Measured where the stepper is laid out. */
  #holdKindWidth(kinds: readonly string[]): void {
    const all = [...new Set([...kinds, ...(this.#decoding.decode?.analyses?.analyses ?? []).flatMap((a) => a.kinds)])];
    const key = all.join("\n");
    if (key === this.#kindForms || this.#steps.hidden || this.#steps.getClientRects().length === 0) return;
    const probe = document.createElement("select");
    probe.className = "kind";
    probe.setAttribute("aria-hidden", "true");
    probe.style.cssText = "position: absolute; visibility: hidden; min-width: 0";
    probe.append(...all.map((k) => new Option(k)));
    this.#steps.append(probe);
    const width = Math.ceil(probe.getBoundingClientRect().width);
    probe.remove();
    if (width <= 0) return;
    this.#kindForms = key;
    this.#steps.style.setProperty("--kind-width", `${width}px`);
  }

  #renderSteps(): void {
    const prev = this.#steps.querySelector<HTMLButtonElement>(".prev")!;
    const next = this.#steps.querySelector<HTMLButtonElement>(".next")!;
    const count = this.#steps.querySelector(".count")!;
    if (this.#kind.value === ITEM_KIND) {
      // The decode counts a row's items, and a row may hold other kinds: no count of this one.
      if (count.textContent !== "\u2013") count.textContent = "\u2013";
      count.classList.remove("partial");
      this.#enable(prev, this.#decoding.canStep("previous"));
      this.#enable(next, this.#decoding.canStep("next"));
      return;
    }
    const pairs = this.#kind.value === PAIR_KIND ? this.#pairs.steps : null;
    const list = this.#ofKind();
    const [at, total, listed] = pairs ? [pairs.at, pairs.count, pairs.listed] : [this.#stepIndex, list.length, list.length];
    // An alias's state changing redraws the steps as a pass goes: a live region set to the same
    // words says them again.
    const said = stepCount(at, total);
    if (count.textContent !== said) count.textContent = said;
    // A bundled sidecar read a range at a time may hold more of the kind: the count says so.
    count.classList.toggle("partial", !pairs && this.#loaded?.annotations.partial === true);
    this.#enable(prev, listed > 0 && at !== 0);
    this.#enable(next, listed > 0 && at !== listed - 1);
  }

  /** A step button enabled or not; one disabled with the focus on it gives the focus to the kind
   * dropdown beside it, rather than to the page. */
  #enable(b: HTMLButtonElement, on: boolean): void {
    if (b.disabled === !on) return;
    const had = (this.root as ShadowRoot).activeElement === b;
    b.disabled = !on;
    if (had && !on) this.#kind.focus({ preventScroll: true });
  }

  /** An item selected: the stepper goes on from it where an annotation of the kind it shows names
   * it, as an alias names a session; else it steps through the item's own kind. */
  #stepFromItem(): void {
    const annotations = this.#kind.value !== ITEM_KIND && this.#kind.value !== PAIR_KIND && this.#kind.value !== "";
    const named = annotations ? this.#decoding.namedSelection(this.#ofKind()) : -1;
    if (named >= 0) this.#stepIndex = named;
    this.#renderKinds(named < 0 ? ITEM_KIND : null);
  }

  /** ‹ or ›: the annotation before or after, or the selected item's previous or next of its kind. */
  #stepBy(by: number): void {
    this.#writer.leave(() => {
      if (this.#kind.value === ITEM_KIND) void this.#decoding.stepItem(by < 0 ? "previous" : "next");
      else if (this.#kind.value === PAIR_KIND) this.#pairs.step(by);
      else this.#step(by);
    });
  }

  #step(by: number): void {
    // Steps go through every annotation of the kind, in order: those not yet read come first.
    if (this.#loaded?.annotations.partial) {
      void this.#readAnnotations(null).then(() => {
        if (!this.#loaded?.annotations.partial) this.#step(by);
      });
      return;
    }
    const list = this.#ofKind();
    const i = stepFrom(list, this.#stepIndex, this.#plot.view, by);
    if (i >= 0) void this.show(list[i].id);
  }
}

/** What `summary` and the `tickwave-summary` event give. */
export interface Summary {
  /** The recording's own title, and its facts as one line: "524 ms; 2 channels: SWCLK, SWDIO; 4.7 KiB". */
  readonly title: string;
  readonly facts: string;
  /** Whether the text the page slotted, where it slotted any, matches them. */
  readonly matches: boolean;
}

/** A slot's assigned text with its whitespace collapsed, or null where the page slotted nothing. */
function slotted(slot: HTMLSlotElement): string | null {
  const nodes = slot.assignedNodes({ flatten: true });
  return nodes.length === 0 ? null : collapse(nodes.map((n) => n.textContent ?? "").join(""));
}

function collapse(s: string): string {
  return s.replace(/\s+/g, " ").trim();
}

function part(name: string, text: string): HTMLSpanElement {
  const span = document.createElement("span");
  span.setAttribute("part", name);
  span.textContent = text;
  return span;
}
