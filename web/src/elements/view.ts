// <tickwave-view>: the full capture. Collapsed to its title and facts until `open`; open, a time axis, one row
// a channel and an annotation lane, with zoom, pan, cursors, a selection and its readouts; and where
// its sidecar has `[[decode]]` tables, a track an analysis under the rows.

import { citesItem, fromCore, indexAnnotations, ofKind, type Annotation, type Resolved, type StoredView } from "../annotations.ts";
import { parseChannels, parseWindow, VIEW_ATTRIBUTES } from "../attributes.ts";
import { reducedMotion } from "../face.ts";
import { absolute, BUNDLE_ONLY, events as registryEvents, infoFor, peekInfo } from "../registry.ts";
import { formatCount, formatInterval, formatMarks } from "../readouts.ts";
import { Prober } from "../prober.ts";
import { lowerBound } from "../search.ts";
import { channelIndices, EASE_MS, Plot } from "../render/plot.ts";
import { clampRange, fitRange, moveRange, scaleLimits, zoomRange, type ScaleLimits, type ValueRange } from "../render/scale.ts";
import { isAbort, named, readingStep, type RecordingInfo } from "../source.ts";
import { parseTime, toTicks, type TimeSpec } from "../time.ts";
import { DRAG_PX, TickwaveElement, loadAnnotations, loadHead, readAnnotations, sidecarAhead, zoomKey, type Loaded } from "./base.ts";
import { browserKey } from "../keys.ts";
import { GRIP_PX, SNAP_PX, ShapingEditor, type ChannelGroup, type ChannelShape } from "./shaping.ts";
import { isMergePreview } from "../merge-preview.ts";
import { isRegistered, registeredName, registeredSidecar } from "../wasm/client.ts";
import { CITE_ROUNDS, decodeTarget, ViewDecode, type Shown } from "../decode/tracks.ts";
import { countedAt, LANE_PX, NAME_LEFT, sameKey, type Box, type Picked } from "../render/decoded.ts";
import { fitParts } from "../render/fit.ts";
import type { AliasAnnotation, AliasState, Analyses, AnalysisInfo, ItemAt, RecordLine, Selected } from "../decode/protocol.ts";
import { rank } from "../decode/client.ts";
import { BESIDE_LINES, DecodePanel, PANEL_CSS, PANEL_ROW } from "./panel.ts";
import { DecoderDialog, DIALOG_CSS } from "./decoders.ts";
import { el } from "./dom.ts";
import { PointerLabel } from "./label.ts";
import { Readout } from "./readout.ts";
import { FilesMenu, type SidecarFiles } from "./files-menu.ts";
import { Menu, MENU_CSS } from "./menu.ts";
import { roleLook, swatch, type Colour } from "../roles.ts";
import type { Palette } from "../palette.ts";
import { SUMMARY_CSS } from "./summary-style.ts";
import { shownExtent, shownStart, summaryFacts } from "../summary.ts";

/** A decoded track's grip and ⋯ over its name's row, CSS pixels wide, and the least its name
 * takes, so the grip over its start leaves its middle to the pointer. */
const TRACK_GRIP_PX = 14;
const TRACK_MORE_PX = 24;
const TRACK_NAME_PX = 28;
/** The gap before each of the grip and the ⋯, which its focus ring keeps within. */
const TRACK_GAP_PX = 2;
/** A decoded track's name row in any of these shows its grip and its ⋯: under the pointer, with the
 * focus, while it moves, and while its menu is open, whose list lies outside it, so the focus can
 * come back to the ⋯. */
const CONTROLS_SHOWN = [":hover", ":focus-within", ".moving", ":has(> [aria-expanded=true])"];

const CSS = `
/* The view keeps its panel in place itself as a track comes in above it (#readerChange): the
   browser's scroll anchoring, choosing a node inside it, would make up for the same move again. */
:host { display: flex; flex-direction: column; overflow-anchor: none; }
.box { background: var(--surface, Canvas); border: 1px solid var(--hair, GrayText); border-radius: 10px; }
${SUMMARY_CSS}.viewer { display: flex; flex-direction: column; flex: 1 1 auto; min-height: 0; box-sizing: border-box; padding: 0 0 8px;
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
.toolbar .panel-open[aria-expanded=true] { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); border-color: var(--ink, CanvasText); }
/* The roles the sidecar declares, on the toolbar's line between its groups: one line, so roles
   arriving with the sidecar move nothing else. Where that place doesn't hold every role, the key
   takes lines of its own after the toolbar's groups (#fitKey), each role whole, at the lines' ends;
   a role wider than a line is left off, with those after it. */
.key { display: flex; flex: 1 1 0; min-width: 0; gap: 12px; overflow: hidden;
  white-space: nowrap; font-size: 13px; color: var(--ink-2, GrayText); }
.key.alone { flex-basis: 100%; order: 1; flex-wrap: wrap; justify-content: flex-end; row-gap: 2px; }
.key > :first-child { margin-left: auto; }
.key svg { vertical-align: middle; margin-right: 5px; }
.plot { position: relative; flex: 1 1 auto; min-height: 0; touch-action: pan-y; cursor: crosshair; }
.column-wash { position: absolute; left: 0; top: 0; width: 1px; pointer-events: none; transform-origin: 0 0; will-change: transform; background: var(--wash, color-mix(in srgb, var(--ink, CanvasText) 12%, transparent)); }
.box-wash { position: absolute; left: 0; top: 0; pointer-events: none; background: var(--wash, color-mix(in srgb, var(--ink, CanvasText) 12%, transparent)); }
.plot:focus-visible { outline-offset: -2px; border-radius: 4px; }
.plot.panning { cursor: grabbing; }
canvas { display: block; }
.lane-says { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
.readout { display: grid; align-content: start; gap: 3px; padding: 6px 14px 0; box-sizing: border-box; font-size: 13px; color: var(--ink-2, GrayText); }
.readout .line { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 14px; }
.readout .figures { color: var(--ink, CanvasText); }
/* A figure the readout can't give, a dash as wide as the figure it holds the place of. */
.readout .held { display: inline-grid; justify-items: start; }
.readout .held > span { grid-area: 1 / 1; }
.readout .held > .widest { visibility: hidden; }
.readout label { display: inline-flex; gap: 6px; align-items: baseline; }
.readout select { min-height: 22px; padding: 1px 4px; font-size: 12px; }
/* Set as text, so the line it ends grows no taller; the padding widens what a finger can hit. */
.readout .clear { margin: -6px -4px -6px auto; padding: 6px 4px; border: 0; background: none; font: inherit;
  color: var(--ink, CanvasText); text-decoration: underline; text-underline-offset: .2em; cursor: pointer; }
.readout .clear:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; border-radius: 4px; }
.steps { display: flex; gap: 4px; align-items: center; }
/* As wide as the widest kind it can show, so the stepper holds its width as the selection moves. */
.steps .kind { min-width: var(--kind-width, auto); }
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
.reading { position: absolute; left: 0; top: 0; z-index: 1; pointer-events: none; padding: 3px 7px; border-radius: 5px;
  background: var(--raised, Canvas); border: 1px solid var(--hair, GrayText); color: var(--ink, CanvasText);
  font-size: 12px; line-height: 1.4; white-space: nowrap; font-variant-numeric: tabular-nums; }
.reading .more { color: var(--ink-2, GrayText); }
.scale { position: absolute; left: 0; cursor: grab; touch-action: none; }
.scale.dragging { cursor: grabbing; }
.scale:focus-visible { outline-offset: -2px; border-radius: 4px; }
.scale.fitted { pointer-events: none; }
.row-handle { position: absolute; left: 0; height: 8px; margin-top: -4px; cursor: row-resize; touch-action: none; }
@media (pointer: coarse) { .row-handle { height: 24px; margin-top: -12px; } }
.row-handle::after { content: ""; position: absolute; left: 4px; right: 4px; top: 50%; height: 2px; margin-top: -1px;
  border-radius: 1px; background: var(--ink, CanvasText); opacity: 0; }
.row-handle:hover::after, .row-handle:focus-visible::after, .row-handle.dragging::after { opacity: 1; }
.grip { position: absolute; left: 0; width: ${GRIP_PX}px; cursor: grab; touch-action: none; border-radius: 4px; }
/* Three dots a row, in the middle of it, so each row's grip stands apart from the next. */
.grip::after { content: ""; position: absolute; left: 0; right: 0; top: 50%; height: 16px; margin-top: -8px;
  background: radial-gradient(circle, var(--ink-2, GrayText) 1.2px, transparent 1.5px) center / 6px 6px repeat-y; }
.grip:hover, .grip.dragging { background-color: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.grip.dragging { cursor: grabbing; }
.grip:focus-visible { outline-offset: -2px; }
/* A decoded track's name opens its decoder dialog; its grip and its ⋯ show after it, over its
   row's label, which the plot leaves off while they show, while the name has the pointer or the
   focus, so the name stays whole. */
.track-name { position: absolute; left: 0; }
.track-name > button { position: absolute; top: 2px; bottom: 2px; min-height: 0; min-width: 0; margin: 0; box-sizing: border-box; }
.track-name > .name { left: ${NAME_LEFT}px; padding: 0; border: 0; border-radius: 4px; background: transparent; cursor: pointer; }
.track-name > .name:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
/* After the name, where they show. */
.track-name > .track-grip, .track-name > .menu-button { visibility: hidden; z-index: 1; padding: 0 3px; line-height: 1; letter-spacing: 0;
  border: 1px solid var(--hair, GrayText); border-radius: 4px; background: var(--page, Canvas); color: var(--ink, CanvasText); }
.track-name > .track-grip { width: ${TRACK_GRIP_PX}px; cursor: grab; touch-action: none; }
.track-name > .track-grip.dragging { cursor: grabbing; }
/* Dimmed as a menu's item that can't be chosen is, but opaque: it lies over the track's name. */
.track-name > .track-grip[aria-disabled=true] { cursor: default; color: color-mix(in srgb, var(--ink, CanvasText) 45%, var(--page, Canvas)); }
.track-name > .menu-button { width: ${TRACK_MORE_PX}px; }
/* A ring wider than the gap grows inward, so it doesn't cover the name's last letter or the grip. */
.track-name > .track-grip:focus-visible, .track-name > .menu-button:focus-visible { outline-offset: calc(${TRACK_GAP_PX}px - var(--focus-width, 2px)); }
${CONTROLS_SHOWN.flatMap((s) => [`.track-name${s} > .track-grip`, `.track-name${s} > .menu-button`]).join(", ")} { visibility: visible; }
/* A recording's alignment beside the pointer while its grip is dragged. */
.align-says { position: absolute; z-index: 3; pointer-events: none; white-space: nowrap; padding: 2px 6px; border-radius: 4px;
  font: 12px/16px var(--font-figures, inherit); font-variant-numeric: tabular-nums; color: var(--ink, CanvasText);
  background: var(--raised, Canvas); border: 1px solid var(--hair, GrayText); }
.trim { position: absolute; width: 8px; margin-left: -4px; cursor: ew-resize; touch-action: none; }
@media (pointer: coarse) { .trim { width: 24px; margin-left: -12px; } }
.trim::after { content: ""; position: absolute; left: 50%; top: 2px; bottom: 2px; width: 2px; margin-left: -1px;
  border-radius: 1px; background: var(--ink, CanvasText); opacity: .55; }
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
/* Under the toolbar: the record line and the plot, as one column with the stage's; where the view
   is wide enough, the panel beside them in a column of its own and the readout under the plot. */
.split, .main { display: contents; }
.viewer.beside .split { display: grid; grid-template-columns: minmax(0, 1fr) var(--panel-width, 400px); align-items: start;
  flex: 1 1 auto; min-height: 0; }
.viewer.beside .main { display: flex; flex-direction: column; min-width: 0; }
.viewer.beside .panel { position: sticky; top: var(--panel-top, 0px); margin: 6px 10px 0 4px; }
/* Why the decode record doesn't give every analysis, and the passes' progress: one line, its
   figures tabular so a count going up moves nothing. */
.record-line { padding: 0 14px 4px; font-size: 12px; color: var(--ink-2, GrayText); font-variant-numeric: tabular-nums;
  white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
${PANEL_CSS}
${DIALOG_CSS}`;

const HTML = `
<div class="summary" part="summary">
  <span class="title" part="title"><slot name="title"></slot></span><span class="facts" part="facts"><slot name="facts"></slot></span>
  <span class="actions"><a class="download" part="button download-button" hidden>Download</a><button type="button" class="download annotations" part="button download-button menu-button download-menu-button" aria-expanded="false" aria-controls="annotation-files" hidden>Download ▾</button><div class="files" id="annotation-files" part="menu download-menu" role="group" tabindex="-1" hidden></div><button type="button" class="toggle" part="button open-button">Open</button></span>
</div>
<div class="viewer box" part="viewer" hidden>
  <div class="stage">
  <div class="toolbar" part="toolbar">
    <div class="group">
      <button type="button" class="panel-open" part="button" aria-controls="panel" aria-expanded="false">Panel</button>
    </div>
    <div class="key" part="key"></div>
    <div class="steps" part="steps" hidden>
      <select class="kind" aria-label="Annotation kind"></select>
      <button type="button" class="prev" part="button" aria-label="Previous">‹</button>
      <span class="count figures" aria-live="polite"></span>
      <button type="button" class="next" part="button" aria-label="Next">›</button>
    </div>
  </div>
  <div class="split"><div class="main">
  <div class="record-line" part="record-line" hidden></div>
  <div class="plot" part="plot" tabindex="0" role="group" aria-roledescription="capture"><canvas aria-hidden="true"></canvas><div class="column-wash" aria-hidden="true" hidden></div><div class="box-wash" aria-hidden="true" hidden></div><div class="hint" part="hint" aria-hidden="true"></div><div class="reading" part="reading" aria-hidden="true" hidden></div></div>
  </div></div>
  </div>
  <div class="readout" part="readout" aria-live="polite"></div>
</div>
<div class="notice" part="notice" role="status" hidden></div>`;


/** What a kept annotation lane says once its annotations are in and none falls on a shown channel. */
const EMPTY_LANE = "No annotations on the channels shown";
/** What the plot says when a tap opens the panel under the screen's foot. */
const DETAILS_BELOW = "The item's details are below";

/** What the plot says as the keyboard brings the focus to it, until a key is pressed there: the
 * keys its label names. */
const KEYS_SAID = "← → pan, ↑ ↓ zoom, Home fits, Enter places a cursor, Esc clears";

/** What the plot says where the time axis is, until a reader has selected there on this page. */
const AXIS_SELECTS = "Drag along the time axis, or Shift-drag on the plot, to select a span";
/** What the plot says to a drag that can't pan, the whole capture shown. */
const SHIFT_SELECTS = "Shift-drag to select a span";
/** The most windows the stepper's ‹ and › move the view through past its own for an item of the
 * selected one's kind. */
const SEEK_MOVES = 24;
/** The kind dropdown's value while it shows the selected item's kind: no annotation kind's. */
const ITEM_KIND = "\u0000item";
/** The view's width at which the panel opens beside the plot, where the page sets no
 * `--tickwave-panel-beside`. */
const BESIDE_AT = "1200px";
/** Whether a reader has selected a span by dragging along a view's time axis on this page. */
let axisSelected = false;
/** Why nothing is selected where a decoder change left the selected item undecoded. */
const GONE = "The decoders' change leaves no such item here.";

/** The heights a reader can give a row, in CSS pixels. */
const ROW_LIMITS = { digital: [24, 400], analog: [40, 600], unavailable: [24, 400] } as const;
/** A handle's arrow keys move it this far, or the second with Shift. */
const ROW_STEP = [4, 16] as const;

interface Drag {
  readonly id: number;
  readonly x: number;
  readonly y: number;
  readonly area: "row" | "axis" | "lane" | "track" | "none";
  /** Held with Shift: on the plot, it selects a span as a drag on the time axis does. */
  readonly selects: boolean;
  readonly row: number;
  readonly view: { start: number; end: number };
  /** The values of a zoomed-in analog row under a mouse or pen, which the drag moves too. */
  readonly values: ValueRange | null;
  moved: boolean;
}

/** An item selected on a decode's track. */
export interface SelectedItem {
  /** Its citation, which an alias's `ref` names it by. */
  readonly citation: string;
  /** Its analysis's id, as the `[[decode]]` table gives it. */
  readonly analysis: string;
  readonly kind: string;
  /** On the recording's axis, in ticks; an open item's end is where the decode has reached. */
  readonly start: number;
  readonly end: number;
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

/** The keys that scroll a page, which `reveal` takes as the reader's own scroll. */
const SCROLL_KEYS = new Set(["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "]);

/** The element that scrolls `from` into view: its nearest ancestor, across shadow roots, whose
 * content overflows it, else the page. */
function scroller(from: Element): Element | null {
  for (let e: Element | null = from.parentElement ?? ((from.getRootNode() as ShadowRoot).host ?? null); e; ) {
    const y = getComputedStyle(e).overflowY;
    if ((y === "auto" || y === "scroll") && e.scrollHeight > e.clientHeight) return e;
    e = e.parentElement ?? ((e.getRootNode() as ShadowRoot).host ?? null);
  }
  return document.scrollingElement;
}

/** `v` as JSON with each object's keys in order, so tables that hold the same read the same. */
function ordered(v: unknown): string {
  return JSON.stringify(v, (_, x: unknown) =>
    x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) : x,
  );
}

/** Whether `a` and `b` are the same item, or both none. */
function sameItem(a: Picked | null, b: Picked | null): boolean {
  return a === null || b === null ? a === b : a.analysis === b.analysis && sameKey(a.key, b.key);
}

export type { ChannelGroup, ChannelShape } from "./shaping.ts";

/** The element with the focus, inside whatever shadow roots hold it. */
function deepActiveElement(): Element | null {
  let a = document.activeElement;
  while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement;
  return a;
}

export class TickwaveView extends TickwaveElement {
  static observedAttributes = VIEW_ATTRIBUTES;
  readonly #plot: Plot;
  readonly #titleSlot: HTMLSlotElement;
  readonly #factsSlot: HTMLSlotElement;
  readonly #toggle: HTMLButtonElement;
  readonly #panelButton: HTMLButtonElement;
  readonly #files: FilesMenu;
  readonly #viewer: HTMLElement;
  readonly #plotBox: HTMLElement;
  /** The wash over `#hoverColumn`, across its track: an element over the plot, so a column change
   * draws no plot. A pixel wide, placed and stretched by its transform alone, so moving it lays
   * nothing out and paints nothing. */
  readonly #columnWash: HTMLElement;
  /** Its transform and height as last written. */
  #washAt = "";
  #washHeight = -1;
  /** The wash over the box under the pointer, an element over the plot as the column's is, so
   * moving onto a box draws no plot. */
  readonly #boxWash: HTMLElement;
  /** Its place and size as last written. */
  #boxWashAt = "";
  readonly #editor: ShapingEditor;
  readonly #prober: Prober;
  readonly #label: PointerLabel;
  readonly #readout: Readout;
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
  /** The recording drawn, whose cursors and selection the plot holds. */
  #shownSrc = "";
  /** A window asked for before the head arrived, applied once it has. */
  #pendingWindow: [number | TimeSpec, number | TimeSpec] | null = null;
  /** Whether the view is on screen: a collapsed one fetches its head then. */
  #inView = false;
  #size = { width: 0, height: 0 };
  #wasOpen = false;
  #windowAttr: string | null = null;
  #pointers = new Map<number, { x: number; y: number }>();
  #drag: Drag | null = null;
  #pinch: { distance: number; mid: number; view: { start: number; end: number } } | null = null;
  /** Whether the plain wheel zooms: once the reader has pressed in the plot with a mouse or a pen,
   * until the pointer leaves it. Before that it scrolls the page, which a view embedded in it
   * mustn't trap. */
  #wheelZooms = false;
  /** The `values` attribute is `"fit"`: each analog row's values follow what the view shows. */
  #valuesFit = false;
  /** The pointer is on the time axis, as the last move found it. */
  #onAxis = false;
  /** The frame that looks at whether the toolbar is stuck, once asked for. */
  #stuckFrame = 0;
  #nextCursor: "a" | "b" = "a";
  #stepIndex = -1;
  #windowEventQueued = false;
  #readyFired = false;
  #summary: Summary | null = null;
  /** The hand-written sidecar as text, from a page editing it; null to read the sidecar's file. */
  #annotationsText: string | null = null;
  /** The stored view's span applied, by recording and span, so it sets the window once. */
  #storedSpanAt = "";
  /** The stored view the facts count channels by, by recording and sidecar (`#storedKey`): what a
   * collapsed view read of it, or a load's sidecar declared. Settled once that read is done,
   * failed or not; the facts wait for it. */
  #storedRead: { key: string; view: StoredView | null; settled: boolean } | null = null;
  /** The recording's decode where its sidecar has `[[decode]]` tables, and the recording and tables
   * it binds. */
  #decode: ViewDecode | null = null;
  #decodeKey = "";
  /** The recording and the aliases the decode was bound for, apart from its tables. */
  #decodeAt = "";
  /** The tables of each `tickwave-recipe` the decode has fired, `ordered`, from the first that no
   * sidecar's text has named since. */
  #recipes: string[] = [];
  /** The recording with no tables to decode that "Add decoder…" or a recipe set bound a decode of
   * none over, which the reader's decoders join. */
  #bareFor: string | null = null;
  /** The item selected on a track, and the box the pointer is on. */
  #selectedItem: SelectedItem | null = null;
  /** The selected item in full, as the panel shows it: what the stepper steps from. */
  #selectedFull: Selected | null = null;
  /** The steps the stepper looked past the window for and found nothing, for the item selected. */
  #seekedNone = new Set<"previous" | "next">();
  /** The annotation kind the stepper went back to once no item is selected. */
  #annotationKind = "";
  /** What the kind dropdown is held as wide as, and the width that gives it. */
  #kindForms = "";
  /** Whether the panel stands beside the plot; and the page's `--tickwave-panel-beside` as last
   * read, with the view's width it gives in pixels, null for never. */
  #beside = false;
  /** The item a select opens the panel for, which the plot keeps whole as the panel moves beside. */
  #opening: { readonly start: number; readonly end: number } | null = null;
  #besideSaid = "";
  #besidePx: number | null = null;
  #hoverBox: Box | null = null;
  /** The column a crowded track counts under the pointer, which a click zooms in on: its analysis,
   * and its ticks. */
  #hoverColumn: { readonly analysis: number; readonly start: number; readonly end: number } | null = null;
  #selectSeq = 0;
  /** A citation `selectedItem` was set to before the decode bound, applied once it has. */
  #pendingCite: string | null = null;
  /** The id of the analysis each track drew, by its place, as last laid out. */
  #trackIds: readonly string[] = [];
  /** Tables `recipe` was set to before the decode bound, taken once it has. */
  #pendingRecipe: string | null = null;
  /** The sidecar's annotations with the decode's aliases at their places, by what they came from. */
  #merged: { readonly from: Resolved; readonly aliases: readonly AliasAnnotation[]; readonly out: Resolved } | null = null;
  /** What a reference has asked to hear of alias changes (`WATCH`). */
  readonly #watchers = new Set<() => void>();
  readonly #panel: DecodePanel;
  /** The decoder dialog: adding a decoder, and an analysis's ports and settings. */
  readonly #dialog: DecoderDialog;
  /** The toolbar's ⋯ menu: what opens the dialog to add a decoder gets the focus back. */
  #more: Menu | null = null;
  /** Each decoded track's controls over its name, by its analysis's id, and the top they're at. */
  readonly #trackNames = new Map<string, { box: HTMLElement; grip: HTMLButtonElement; name: HTMLButtonElement; more: Menu; top: number }>();
  readonly #recordLine: HTMLElement;
  #key!: HTMLElement;
  /** What the key shows: the roles it was built from, and the palette. */
  #keyShown: { roles: string; palette: Palette } | null = null;
  /** Fits the key again as its room changes: the page's width, or the steps beside it. */
  #keyRoom = new ResizeObserver(() => this.#fitKey());
  /** Counts the texts handed in: one handed in later makes an earlier one's annotations stale. */
  #textSeq = 0;
  /** The sidecar's problems and notes last reported, forgotten when another sidecar replaces it. */
  #sidecarProblems: string[] = [];
  #sidecarNotes: string[] = [];
  /** The rows last drawn, by channel index: a change of order alone keeps the view's place. */
  #rowSet = "";
  /** The mismatches between the page's summary and the recording's, warned of once each. */
  #warned = new Set<string>();
  #resize: ResizeObserver;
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
    this.#panelButton = this.root.querySelector(".panel-open")!;
    this.#files = new FilesMenu(this.root.querySelector(".download.annotations")!, this.root.querySelector(".files")!);
    this.#viewer = this.root.querySelector(".viewer")!;
    this.#plotBox = this.root.querySelector(".plot")!;
    this.#columnWash = this.root.querySelector(".column-wash")!;
    this.#boxWash = this.root.querySelector(".box-wash")!;
    this.#steps = this.root.querySelector(".steps")!;
    this.#key = this.root.querySelector(".key")!;
    this.#kind = this.root.querySelector(".kind")!;
    this.#recordLine = this.root.querySelector(".record-line")!;
    this.#panel = new DecodePanel({
      analyses: () => this.#decode?.analyses?.analyses ?? [],
      list: (a, hidden, conditions, rows, item, span) => this.#decode?.list(a, hidden, conditions, rows, item, span) ?? Promise.resolve(null),
      text: (a, lines, columns) => this.#decode?.text(a, lines, columns) ?? Promise.resolve(null),
      go: (at) => void this.#select(at, true),
      widestTime: () => {
        const l = this.#loaded;
        return l ? formatInterval(l.info.length, l.info.timebase, readingStep(l.info)) : null;
      },
      frame: () => this.#frameSelected(),
      back: () => this.#plotBox.focus(),
      copy: (text) => void navigator.clipboard?.writeText(text).catch(() => {}),
      shown: (open) => {
        this.#panelButton.setAttribute("aria-expanded", String(open));
        this.#placePanel();
      },
      boundary: () => this.#viewer,
      spans: () => {
        const sel = this.#plot.selection;
        const { a, b } = this.#plot.cursors;
        const item = this.#selectedFull;
        return {
          selection: sel ? [Math.min(sel.start, sel.end), Math.max(sel.start, sel.end)] : null,
          cursors: a !== null && b !== null && a !== b ? [Math.min(a, b), Math.max(a, b)] : null,
          item: item?.summary && item.end > item.start ? { kind: item.kind, span: [item.start, item.end] } : null,
        };
      },
      listSpan: (a, span) => this.#decode?.listSpan(a, span) ?? Promise.resolve(null),
      listing: () => this.#decode?.listing ?? null,
      rank: (typed, choices) => rank(typed, choices),
      decodes: () => (this.#decode?.analyses?.analyses.length ?? 0) > 0,
    });
    this.root.querySelector(".readout")!.before(this.#panel.el);
    this.#dialog = new DecoderDialog({
      decoding: () => ({ analyses: this.#decode?.analyses ?? null, aliases: this.#decode?.aliases ?? null, progress: this.#decode?.progress ?? [] }),
      change: (c) => this.#readerChange((d) => d.change(c)),
      rank: (typed, choices) => rank(typed, choices),
    });
    this.root.append(this.#dialog.el);
    this.#plot = new Plot(this.root.querySelector("canvas")!, {
      axis: true,
      lanes: 3,
      rowHeight: 28,
      analogHeight: 72,
      noteRules: false,
      labelPx: 12,
    });
    this.#plot.onError = (e) => this.fail(e);
    this.#plot.onRange = () => this.#layout(true);
    this.#plot.onRecovered = (m) => this.forgetProblem(m);
    this.#plot.onStall = (ms) => this.waiting(ms);
    this.#plot.onTracksNeed = (w, width, columns, bit) => this.#decode?.ask(w, width, columns, bit);
    this.#plot.pruneKept = (drawn) => {
      const d = this.#decode;
      if (!d) return null;
      if (d.prune(drawn)) this.#plot.decodedPaint = d.paint;
      return d.kept;
    };
    // The tracks for the window, and no alias's item still deriving from a record's checkpoint.
    this.#plot.tracksSettled = () => (this.#decode?.settled(this.#plot.view) ?? true) && !(this.#decode?.aliases?.annotations ?? []).some((a) => a.deriving);
    this.#label = new PointerLabel({
      plot: this.#plot,
      plotBox: this.#plotBox,
      root: this.root,
      pointer: () => this.#prober.pointer,
      forgetPointer: () => (this.#prober.pointer = null),
      hideProbe: () => this.#prober.hide(),
      hoverBox: () => this.#hoverBox,
      hoverColumn: () => {
        const c = this.#hoverColumn;
        const track = c && this.#plot.layout?.decoded.find((r) => r.analysis === c.analysis);
        return track ? { top: track.top, height: track.height } : null;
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
      setLoaded: (l) => {
        const moved = l.annotations !== this.#loaded?.annotations;
        this.#loaded = l;
        // A note on one channel moves with it while the view shapes.
        if (moved) this.#aliased();
      },
      hideProbe: () => this.#prober.hide(),
      local: (e) => this.#local(e),
      snapped: (x, row) => this.#snapped(x, row),
      layout: () => this.#layout(true),
      pan: (ticks) => this.#panBy(ticks),
      channels: () => this.getAttribute("channels"),
      setChannels: (names) => this.setAttribute("channels", names),
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
    });
    this.#readout = new Readout(this.root.querySelector(".readout")!, {
      plot: this.#plot,
      loaded: () => this.#loaded,
      clearMarks: () => this.#clearMarks(),
      back: () => this.#plotBox.focus(),
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
    });
    this.#plot.onDraw = () => {
      this.#followFit();
      this.#followTrackNames();
      this.#drawn();
      this.#rehover();
      this.#editor.placeTrims();
      this.#prober.probeIfMoved();
    };
    this.#resize = new ResizeObserver(() => this.#sized());
    const on = (sel: string, f: () => void) => this.root.querySelector(sel)!.addEventListener("click", f);
    on(".toggle", () => {
      this.open = !this.open;
      this.update();
    });
    // Fit and the zoom steps, which the plot's keys and the wheel also make, in the toolbar's menu
    // beside Panel: the two keep one line however the toolbar wraps. Then adding a decoder, and the
    // recording's settings in place of the reader's, and back.
    const more = new Menu(
      "toolbar",
      "More for the view",
      () => {
        const a = this.#decode?.analyses ?? null;
        return [
          { label: "Fit the whole capture", keys: "Home", run: () => this.#fit() },
          { label: "Zoom in", keys: "ArrowUp", shows: "↑", run: () => this.#zoomBy(1 / 1.6, null) },
          { label: "Zoom out", keys: "ArrowDown", shows: "↓", run: () => this.#zoomBy(1.6, null) },
          { label: "Add decoder…", disabled: !this.#loaded, run: () => void this.#addDecoder() },
          {
            label: a?.mine ? "Use my settings" : "Use the recording's settings",
            // A recording without tables has no settings of its own to go back to.
            disabled: !a || (!a.differs && !a.mine) || (!a.recordingTables && !a.mine),
            run: () => {
              if (a) void this.#readerChange((d) => d.useRecordingAll(!a.mine));
            },
          },
        ];
      },
      () => this.#viewer,
    );
    this.#more = more;
    this.root.querySelector(".toolbar .group")!.append(more.button);
    this.root.append(more.list);
    on(".panel-open", () => this.#togglePanel());
    on(".prev", () => this.#stepBy(-1));
    on(".next", () => this.#stepBy(1));
    this.#kind.addEventListener("change", () => {
      if (this.#kind.value !== ITEM_KIND) this.#annotationKind = this.#kind.value;
      this.#stepIndex = -1;
      this.#renderSteps();
    });
    this.#listen();
  }

  override connectedCallback(): void {
    super.connectedCallback();
    this.#resize.observe(this.#plotBox);
    this.#keyRoom.observe(this.#key);
    this.#seen.observe(this);
    registryEvents.addEventListener("tickwave-head", this.#onHead);
    this.#label.forget();
    addEventListener("scroll", this.#label.onScroll, { capture: true, passive: true });
    addEventListener("scroll", this.#onScrolled, { capture: true, passive: true });
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#resize.disconnect();
    this.#keyRoom.disconnect();
    this.#seen.disconnect();
    registryEvents.removeEventListener("tickwave-head", this.#onHead);
    removeEventListener("scroll", this.#label.onScroll, { capture: true });
    removeEventListener("scroll", this.#onScrolled, { capture: true });
    this.#files.close(false);
  }

  get #src(): URL | null {
    const s = this.getAttribute("src");
    return s ? absolute(s) : null;
  }

  get open(): boolean {
    return this.hasAttribute("open");
  }

  set open(v: boolean) {
    this.toggleAttribute("open", v);
  }

  /** The `values` attribute: `"fit"` keeps each analog row's values fitted. Null removes it. */
  get values(): string | null {
    return this.getAttribute("values");
  }

  set values(v: string | null) {
    if (v === null) this.removeAttribute("values");
    else this.setAttribute("values", v);
  }

  /**
   * The recording's own title and facts, and whether the page's slotted text matches them. Null
   * until the view has the head, and any stored view its facts wait on, and has compared.
   */
  get summary(): Summary | null {
    return this.#summary;
  }

  /** The visible span in ticks. */
  get window(): { start: number; end: number } {
    return { ...this.#plot.target };
  }

  /** Cursors A and B in ticks; null where one is not placed. */
  get cursors(): { a: number | null; b: number | null } {
    return { ...this.#plot.cursors };
  }

  /** The selected span in ticks, or null. */
  get selection(): { start: number; end: number } | null {
    const s = this.#plot.selection;
    return s ? { start: Math.round(Math.min(s.start, s.end)), end: Math.round(Math.max(s.start, s.end)) } : null;
  }

  /**
   * The sidecar's hand-written file as text, in place of the file at `annotations`, whose
   * includes it still reads. Set by a page that edits the annotations: the view redraws them and
   * keeps its place, cursors and selection, and keeps the annotation lane while it is set. Null
   * goes back to the file.
   */
  get annotationsText(): string | null {
    return this.#annotationsText;
  }

  set annotationsText(text: string | null) {
    if (text === this.#annotationsText) return;
    this.#annotationsText = text;
    this.#plot.keepLane = text !== null || this.#laneKept;
    void this.#reannotate();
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
    this.toggleAttribute("shaping", v);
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
    this.#editor.shape = v;
  }

  /**
   * The name each channel shows under, by its recorded name, as a page renaming it has it: the
   * names column, the summary's facts, the readout and the controls' names give it. Nothing else
   * changes: the recording, `shape`, `groups`, `channels`, the sidecar's annotations and the events
   * keep the recorded name, but for `tickwave-summary`, which gives the summary's facts. A name left
   * empty, or set to the recorded one, shows the recorded one.
   */
  get names(): Record<string, string> {
    return Object.fromEntries(this.#plot.shownNames);
  }

  set names(v: Record<string, string>) {
    const shown = new Map(Object.entries(v ?? {}).filter(([k, n]) => typeof n === "string" && n !== "" && n !== k));
    const was = this.#plot.shownNames;
    if (shown.size === was.size && [...shown].every(([k, n]) => was.get(k) === n)) return;
    this.#plot.shownNames = shown;
    this.#renderSummary();
    if (!this.#loaded) return;
    // The names column takes the widest name.
    this.#layout(true);
    this.#plot.invalidate();
    void this.#readout.render();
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
    this.#editor.groups = v;
  }

  /** Each group's alignment, by its name: the ticks every channel in it is moved by, positive later,
   * on top of each channel's own offset. Setting it moves the groups it names. */
  get aligns(): Record<string, number> {
    return this.#editor.aligns;
  }

  set aligns(v: Record<string, number>) {
    this.#editor.aligns = v;
  }

  /** The annotations again, from the text or the file, over the recording already shown. */
  async #reannotate(): Promise<void> {
    const l = this.#loaded;
    // A load under way reads the text once it has the recording.
    if (!l) return;
    const seq = ++this.#textSeq;
    this.#readSpans = [];
    const span = this.#annotationSpan();
    const annotations = await loadAnnotations(l.src, this.getAttribute("annotations"), this.#annotationsText, span);
    if (seq !== this.#textSeq || this.#loaded !== l) return;
    if (annotations.partial) this.#readSpans.push(span);
    this.#plot.emptyLane = annotations.errors.length === 0 ? EMPTY_LANE : null;
    this.#loaded = { ...l, annotations: this.#editor.annotate(annotations) };
    this.#reportSidecar(annotations);
    this.#apply();
  }

  #reportSidecar({ errors, notes }: Resolved): void {
    for (const m of this.#sidecarProblems) this.forgetProblem(m);
    for (const m of this.#sidecarNotes) this.forgetNote(m);
    this.#sidecarProblems = [...errors];
    this.#sidecarNotes = [...notes];
    for (const e of errors) this.fail(named("TickwaveSidecarError", e));
    for (const n of notes) this.note(n);
  }

  protected override get storedColour(): Colour | null {
    return this.#loaded?.annotations.declared.view?.colour ?? null;
  }

  protected paletteChanged(): void {
    this.#plot.palette = this.palette;
    this.#renderKey();
    if (this.#loaded) this.#layout(true);
  }

  /** The canvas takes the new face in the frame the page's colours change, not the next. */
  protected override faceTurned(): void {
    super.faceTurned();
    this.#plot.drawNow();
  }

  protected update(): void {
    if (this.shaping !== this.#editor.on) this.#editor.setShaping(this.shaping);
    const fit = this.getAttribute("values") === "fit";
    if (fit !== this.#valuesFit) this.#keepFitted(fit);
    const open = this.open;
    this.#viewer.hidden = !open;
    this.#renderSummary();
    if (open && !this.#wasOpen) this.emit("tickwave-open", { src: this.getAttribute("src") });
    this.#wasOpen = open;
    const src = this.getAttribute("src");
    const annotations = this.getAttribute("annotations");
    const key = src ? `${src}\n${annotations ?? ""}` : "";
    // Another recording or sidecar starts without the last one's notice, collapsed or not. The
    // next Open loads it afresh, so a sidecar's problems come back with it.
    if (key !== this.#askedKey) {
      this.#askedKey = key;
      this.#loadKey = "";
      this.clearProblems();
    }
    if (!open) {
      this.#fetchHead();
      return;
    }
    if (!src) return;
    if (key !== this.#loadKey) {
      this.#loadKey = key;
      this.#loaded = null;
      this.#readyFired = false;
      this.#annotated = false;
      this.#plot.emptyLane = null;
      this.clearProblems();
      const text = this.#annotationsText;
      // The recording draws from its footer while its annotations are read, which a bundled
      // sidecar's are from the file, unless the view opens at one of them. Their lane keeps its
      // room from the first draw where some are expected, so nothing moves when they land.
      const at = parseWindow(this.getAttribute("window"))?.kind === "annotation";
      if (text === null) sidecarAhead(src, annotations);
      this.#loading = loadHead(src).then(
        async (head) => {
          if (this.#loadKey !== key) return null;
          this.#laneKept = text !== null || annotations !== null || head.info.bundled === true;
          this.#plot.keepLane = this.#laneKept;
          const first = (l: Loaded) => {
            this.#loaded = this.#editor.wrap(l);
            this.#windowAttr = null;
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
            this.#loaded = { ...this.#loaded!, annotations: list };
            this.#editor.annotate(list);
            this.#apply();
          }
          this.#reportSidecar(list);
          if (this.#annotationsText !== text) void this.#reannotate();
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
   * The channels the view shows: those the page's `channels` attribute names, else those the
   * recording's stored view does (ANNOTATIONS.md, "The stored view"), else null for every one.
   */
  #channelsShown(stored: StoredView | null): string[] | null {
    const given = parseChannels(this.getAttribute("channels"));
    return given ?? (stored?.channels ? [...stored.channels] : null);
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
    const title = info?.title ?? decodeURIComponent(src.pathname.split("/").pop() ?? "");
    // The facts count the channels the view opens with, so they wait for a stored view still being
    // read, as they wait for the head: no fact shown, compared or sent before them.
    const pending = info !== null && this.#storedPending(src, info);
    const read = this.#storedRead?.key === this.#storedKey(src) ? this.#storedRead.view : null;
    const stored = this.#loaded?.annotations.declared.view ?? read;
    const facts = info && !pending ? summaryFacts(info, channelIndices(info, this.#channelsShown(stored)).indices, this.#plot.shownNames) : [];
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
      ["title", pageTitle, title],
      ["facts", slotted(this.#factsSlot), factsText],
    ] as const) {
      if (page === null || page === collapse(own)) continue;
      matches = false;
      const warning = `tickwave-view${this.id ? `#${this.id}` : ""} src="${this.getAttribute("src")}": the page's ${what} "${page}" ${what === "title" ? "differs" : "differ"} from the recording's, "${own}"`;
      if (!this.#warned.has(warning)) {
        this.#warned.add(warning);
        console.warn(warning);
      }
    }
    this.#setSummary({ title, facts: factsText, matches });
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
    const name = (u: URL) => decodeURIComponent(u.pathname.split("/").pop() ?? "");
    const show = (a: HTMLAnchorElement, url: URL | null, label: string) => {
      a.hidden = url === null;
      if (url === null) return;
      if (a.href !== url.href) a.href = url.href;
      a.download = url.protocol === "blob:" ? (registeredName(url) ?? "") : name(url);
      a.setAttribute("aria-label", label);
    };
    const annotations = this.getAttribute("annotations");
    const local = src.protocol === "blob:" ? registeredSidecar(src) : [];
    let files: SidecarFiles | null = null;
    if (on && annotations !== null) files = { kind: "served", toml: absolute(annotations), recording: src };
    else if (on && local.filter((f) => f.name.endsWith(".toml")).length === 1) files = { kind: "local", files: local };
    // One control for the job: the recording's link alone, or a menu of it and its sidecar's files.
    show(file, on && !files ? src : null, `Download ${title}`);
    const recording = on ? { name: src.protocol === "blob:" ? (registeredName(src) ?? title) : name(src), href: src.href } : null;
    this.#files.set(files, title, recording);
  }

  #setSummary(s: Summary | null): void {
    const was = this.#summary;
    if (s === was || (s && was && s.title === was.title && s.facts === was.facts && s.matches === was.matches)) return;
    this.#summary = s;
    if (s) this.emit("tickwave-summary", s);
  }

  #apply(): void {
    const l = this.#loaded;
    if (!l) return;
    this.#renderSummary();
    this.#plotBox.setAttribute(
      "aria-label",
      `${l.info.title}. Left and right arrows pan, up and down zoom, Home fits the capture, as the menu beside Panel does; Enter or a click places a cursor, Shift-drag on the plot or drag on the time axis to select a span, Escape clears them; a double click on a decoded item zooms to it.`,
    );
    const { indices, missing } = channelIndices(l.info, this.#channelsShown(l.annotations.declared.view));
    for (const m of missing) this.fail(new Error(`no channel ${m}`));
    const recordingKey = `${l.src.href}\n${indices.join(" ")}`;
    const fresh = recordingKey !== this.#recordingKey;
    if (fresh) {
      this.#recordingKey = recordingKey;
      const rows = `${l.src.href}\n${[...indices].sort((a, b) => a - b).join(" ")}`;
      this.#plot.setRecording(l.source, l.info, indices);
      // The same rows in another order, as a move up or down makes: the view keeps its place.
      if (rows !== this.#rowSet) this.#plot.view = { start: this.#start(), end: this.#extent() };
      this.#rowSet = rows;
      this.#readout.measureFirstDigital();
      if (l.src.href !== this.#shownSrc) {
        this.#shownSrc = l.src.href;
        this.#forget();
      }
    }
    // Another sidecar for the same recording: its lane, its paint and its steps.
    const shown = this.#annotationsOf(l);
    const annotated = this.#plot.annotations !== shown;
    if (annotated) {
      this.#plot.annotations = shown;
      this.#plot.aliasNotes = this.#aliasNotes();
      this.storedColourChanged();
      this.#renderKey();
      this.#plot.focus = null;
      this.#stepIndex = -1;
    }
    this.#renderKinds();
    this.#decodeFor(l);
    this.#layout(fresh || annotated);
    this.#describeLane();
    const w = this.getAttribute("window");
    if (w !== this.#windowAttr) {
      this.#windowAttr = w;
      const spec = parseWindow(w);
      if (spec?.kind === "annotation") void this.show(spec.id);
      else if (spec) this.setWindow(toTicks(spec.start, l.info.timebase), toTicks(spec.end, l.info.timebase));
    }
    // The stored view's span, where the page gives no window: once a recording, as it opens.
    const stored = l.annotations.declared.view;
    const storedKey = `${l.src.href}\n${stored?.start ?? ""} ${stored?.end ?? ""}`;
    if (w === null && stored && (stored.start !== null || stored.end !== null) && storedKey !== this.#storedSpanAt) {
      this.#storedSpanAt = storedKey;
      this.setWindow(stored.start ?? 0, stored.end ?? l.info.length);
    }
    const pending = this.#pendingWindow;
    if (pending) this.#showTicks(pending[0], pending[1]);
  }

  /**
   * The recording's decode, bound once its sidecar's `[[decode]]` tables are known, and again for
   * another recording or other tables. Until it binds, the plot holds its layout, so its first
   * frame lays every track out with its rows. Tables that are the decode's own as the reader has
   * them, as an editor writes a reader's change back into the sidecar, bind nothing: the decode
   * goes on, its passes, selection and panel as they are. Nor do the tables of a change the reader
   * has made another since: the view can read the text written for one after the next is made.
   */
  #decodeFor(l: Loaded): void {
    const d = l.annotations.decode;
    // No tables decode nothing, unless a decode of none was asked for, or a recipe waits for one.
    const none = d.analyses.length === 0 && this.#bareFor !== l.src.href && this.#pendingRecipe === null;
    // The aliases without their places, which move as more of a bundled sidecar is read and bind
    // nothing: the lane takes them from the annotations as read (`#annotationsOf`). With them, the
    // generators' names, which the session holds for an analysis a reader adds.
    const aliasesAndGenerators = `${JSON.stringify(d.pending.map((w) => w.alias))}\n${JSON.stringify(d.generators)}`;
    const key = none ? "" : `${l.src.href}\n${JSON.stringify(d.analyses)}\n${aliasesAndGenerators}`;
    if (key === this.#decodeKey) return;
    const at = `${l.src.href}\n${aliasesAndGenerators}`;
    const own = this.#decode?.analyses?.tables;
    if (key !== "" && at === this.#decodeAt && own) {
      const tables = ordered(d.analyses);
      const k = this.#recipes.indexOf(tables);
      if (k >= 0 || tables === ordered(own)) {
        this.#recipes.splice(0, k + 1);
        this.#decodeKey = key;
        return;
      }
    }
    this.#decodeKey = key;
    this.#decodeAt = at;
    this.#recipes = [];
    this.#decode?.close();
    this.#decode = null;
    const plot = this.#plot;
    plot.tracksShown = [];
    plot.trackOrder = null;
    plot.trackPreview = null;
    this.#trackIds = [];
    plot.trackAnswers = [];
    plot.trackKept = null;
    plot.decodedPaint = new Map();
    plot.decodedRoles = [];
    plot.hoverItem = null;
    this.#placeBoxWash();
    this.#selectItem(null);
    this.#panel.reset();
    this.#showRecordLine(null, true);
    this.#merged = null;
    plot.annotations = l.annotations;
    plot.aliasNotes = new Map();
    const target = key ? decodeTarget(l.src) : null;
    plot.decodeHeld = target !== null;
    if (!target) return;
    const decode = new ViewDecode(target, d.analyses, d.pending, {
      changed: () => {
        if (this.#decode !== decode) return;
        plot.trackAnswers = decode.answers;
        plot.trackKept = decode.kept;
        plot.decodedPaint = decode.paint;
        plot.invalidate();
        this.#panel.refresh();
      },
      progressed: () => {
        if (this.#decode !== decode) return;
        this.#showRecordLine(decode.line);
        this.#panel.refresh();
        this.#panel.progressed();
        this.#dialog.refresh();
      },
      decoders: () => {
        if (this.#decode !== decode) return;
        // What was drawn before a change of the analyses stands for none of them now.
        plot.trackKept = decode.kept;
        plot.decodedPaint = decode.paint;
        // A track being moved was placed among analyses that may be others now.
        plot.trackPreview = null;
        this.#tracksOf(decode);
        this.#placeTrackNames();
        void this.#reselect(decode);
        this.#panel.analysesChanged();
        this.#dialog.refresh();
        this.#renderKinds();
        this.emit("tickwave-decode", this.decoders);
        for (const w of this.#watchers) w();
      },
      aliased: () => {
        if (this.#decode === decode) this.#aliased();
      },
      failed: (e) => {
        if (this.#decode === decode) this.fail(e);
      },
    }, { generators: d.generators });
    this.#decode = decode;
    void decode.ready.then((bound) => {
      if (this.#decode !== decode) return;
      if (bound) {
        plot.tracksShown = decode.specs;
        plot.trackOrder = decode.order;
        this.#trackIds = bound.analyses.analyses.map((a) => a.id);
        plot.trackAnswers = decode.answers;
        plot.decodedRoles = bound.analyses.analyses.flatMap((a) => a.roles);
        this.#showRecordLine(decode.line);
      }
      plot.decodeHeld = false;
      this.#layout(true);
      if (bound) {
        this.#aliased();
        this.emit("tickwave-decode", this.decoders);
        void this.#applyRecipe();
        void this.#applyCite();
      }
    });
  }

  /** The tracks laid out again where the analyses changed: one added, left out or bound afresh,
   * as `recipe` can make them. The selection and the panel's analyses keep what they stood for,
   * at its place now, where it is still bound; the panel keeps its tab. */
  #tracksOf(decode: ViewDecode): void {
    const plot = this.#plot;
    const specs = decode.specs;
    if (JSON.stringify([specs, decode.order]) === JSON.stringify([plot.tracksShown, plot.trackOrder])) return;
    const ids = (decode.analyses?.analyses ?? []).map((a) => a.id);
    const was = this.#trackIds;
    const place = (k: number): number | null => {
      const at = ids.indexOf(was[k] ?? "");
      return at < 0 ? null : at;
    };
    plot.tracksShown = specs;
    plot.trackOrder = decode.order;
    plot.trackAnswers = decode.answers;
    plot.trackKept = decode.kept;
    plot.decodedPaint = decode.paint;
    plot.decodedRoles = (decode.analyses?.analyses ?? []).flatMap((a) => a.roles);
    this.#trackIds = ids;
    const s = plot.selectedItem;
    const at = s ? place(s.analysis) : null;
    if (s && at === null) this.#selectItem(null);
    else if (s && at !== null) plot.selectedItem = { ...s, analysis: at };
    this.#panel.tracksChanged(place);
    this.#layout(true);
  }

  /** `l`'s annotations with the decode's aliases of decoded items among them, each at its place
   * in sidecar order: annotations like any other, for the lane, the stepper, `window=` and
   * `show()`. */
  #annotationsOf(l: Loaded): Resolved {
    const aliases = this.#decode?.aliases?.annotations ?? [];
    if (aliases.length === 0) return l.annotations;
    const m = this.#merged;
    if (m && m.from === l.annotations && m.aliases === aliases) return m.out;
    const list = [...l.annotations.list];
    // Each at its place among the annotations as now read, which moves as more are: the decode
    // keeps the place it was bound with.
    const places = new Map(l.annotations.decode.pending.map((w) => [w.alias.id, w.place]));
    const place = (a: AliasAnnotation) => places.get(a.annotation.id) ?? a.place;
    for (const a of [...aliases].sort((x, y) => place(x) - place(y))) list.splice(Math.min(place(a), list.length), 0, fromCore(a.annotation));
    const r = l.annotations;
    const out = indexAnnotations(list, r.errors, r.partial, r.declared, r.notes, r.decode);
    this.#merged = { from: r, aliases, out };
    return out;
  }

  /** Each alias among the annotations, by id: its anchor and its look. */
  #aliasNotes(): Map<string, { anchor: number; look: AliasAnnotation["look"] }> {
    const aliases = this.#decode?.aliases?.annotations ?? [];
    return new Map(aliases.map((a) => [a.annotation.id, { anchor: a.anchor, look: a.look }]));
  }

  /** An alias's state changed: the lane, the stepper and a reference listening take it in. */
  #aliased(): void {
    const l = this.#loaded;
    if (l) {
      this.#plot.annotations = this.#annotationsOf(l);
      this.#plot.aliasNotes = this.#aliasNotes();
      this.#plot.invalidate();
      this.#renderKinds();
      this.#renderSteps();
    }
    this.#dialog.refresh();
    for (const w of this.#watchers) w();
  }

  /** The view's `[[decode]]` tables as TOML, the reader's changes in them; null where it decodes
   * nothing. Setting it takes what its tables give: settings, analyses added, and analyses left
   * out or bound otherwise; tables the decoders refuse leave the decode as it was, with why in the
   * view's notice. Set before the decode binds, it applies once it has. */
  get recipe(): string | null {
    return this.#decode?.analyses?.recipe ?? null;
  }

  set recipe(text: string) {
    this.#pendingRecipe = String(text);
    // Over a recording with no tables and nothing decoded yet, a decode of none to take it.
    const l = this.#loaded;
    if (l && !this.#decode) this.#bareDecode(l);
    void this.#applyRecipe();
  }

  /** Binds a decode of no tables over `l`, a recording with none, where none is bound, as a recipe
   * set or a decoder added needs one: the panel stays as it was. */
  #bareDecode(l: Loaded): void {
    if (this.#decode || l.annotations.decode.analyses.length > 0) return;
    const shown = this.#panel.shown;
    this.#bareFor = l.src.href;
    this.#decodeFor(l);
    if (shown) this.#panel.open();
  }

  async #applyRecipe(): Promise<void> {
    const text = this.#pendingRecipe;
    const decode = this.#decode;
    if (text === null || !decode?.bound) return;
    this.#pendingRecipe = null;
    try {
      await decode.setRecipe(text);
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.fail(named("TickwaveRecipeError", e instanceof Error ? e.message : String(e)));
    }
  }

  async [ALIAS](id: string): Promise<AliasState | null> {
    const l = this.#loaded;
    const decode = this.#decode;
    if (!l || !decode?.bound) return null;
    if (!l.annotations.decode.pending.some((w) => w.alias.id === id)) {
      // A decoded item cited directly: watched, as an alias with no fields of its own.
      if (l.annotations.byId.has(id) || !citesItem(id, l.annotations.decode.analyses)) return null;
      await decode.watch(id);
    }
    return decode.aliasState(id);
  }

  /** A reader's change, from the decoder dialog or a track's name: fires `tickwave-recipe` once
   * made. One refused changes nothing; the dialog says why of a change it sent. The panel keeps its
   * place on screen: the record line takes its room at once, as the change may have the record
   * give less, and the page scrolls by what grew above the panel, a track added or the line. */
  async #readerChange(make: (d: ViewDecode) => Promise<void>): Promise<void> {
    const decode = this.#decode;
    if (!decode?.bound) return;
    const top = this.#panel.el.getBoundingClientRect().top;
    if (this.#recordLine.hidden) {
      this.#recordLine.hidden = false;
      this.#recordLine.style.visibility = "hidden";
      // A line's height before it has its words.
      if (this.#recordLine.textContent === "") this.#recordLine.textContent = "\u00a0";
      // Made up for at once, not with the rest once the change is made: the frames meanwhile would
      // show the panel a line lower.
      const lined = this.#panel.el.getBoundingClientRect().top - top;
      if (lined !== 0) scroller(this)?.scrollBy(0, lined);
    }
    try {
      await make(decode);
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.fail(e);
      return;
    } finally {
      const grew = this.#panel.el.getBoundingClientRect().top - top;
      if (grew !== 0) scroller(this)?.scrollBy(0, grew);
    }
    if (this.#decode === decode && decode.analyses?.refused === null) this.#fireRecipe(decode.analyses);
  }

  /** A reader's change, from a reference's control: fires `tickwave-recipe`. */
  async [USE_RECORDING](id: string, on: boolean): Promise<void> {
    const decode = this.#decode;
    if (!decode?.bound) return;
    try {
      await decode.useRecording(id, on);
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.fail(e);
      return;
    }
    if (this.#decode === decode && decode.analyses) this.#fireRecipe(decode.analyses);
  }

  #fireRecipe(analyses: Analyses): void {
    this.#recipes.push(ordered(analyses.tables));
    this.emit("tickwave-recipe", { recipe: analyses.recipe });
  }

  [WATCH](f: () => void): () => void {
    this.#watchers.add(f);
    return () => this.#watchers.delete(f);
  }

  /** The line on the decode record, where it doesn't give every analysis whole: shown from the
   * first frame, as the decode binds before it. Once shown, it keeps its room for this decode: a
   * change that has the record give every analysis again moves nothing under the reader. */
  #showRecordLine(line: RecordLine | null, fresh = false): void {
    if (fresh) this.#recordLine.hidden = true;
    if (line === null) {
      this.#recordLine.style.visibility = "hidden";
      return;
    }
    this.#recordLine.hidden = false;
    this.#recordLine.style.visibility = "";
    if (this.#recordLine.textContent !== line.said) this.#recordLine.textContent = line.said;
    this.#recordLine.title = line.worker;
  }

  /** Each analysis, `{id, decoder, settings, from, why}`: where its result comes from, "record"
   * where the decode record gives it whole, else "pass", with why not the record. */
  get decoders(): DecoderState[] {
    return (this.#decode?.analyses?.analyses ?? []).map((a) => ({
      id: a.id,
      decoder: a.decoder,
      settings: Object.fromEntries(a.settings.map((s) => [s.name, s.value])),
      from: a.from,
      why: a.why,
    }));
  }

  /** The item selected on a track, `{citation, analysis, kind, start, end, label}`, or null. */
  get selectedItem(): SelectedItem | null {
    return this.#selectedItem;
  }

  /** Selects the item a citation names, bringing it into view, or with null clears the selection.
   * Until the decode has found it, `selectedItem` stays as it was; then `tickwave-item` says which,
   * or null, with why in the panel, where the citation names none. Set before the decode binds, it
   * applies once it has. */
  set selectedItem(item: string | { readonly citation: string } | null) {
    this.#pendingCite = null;
    if (item === null) {
      this.#selectItem(null);
      return;
    }
    this.#pendingCite = typeof item === "object" ? String(item.citation) : String(item);
    void this.#applyCite();
  }

  /** The selection kept across a change of the analyses, read again once the change has decoded
   * its analysis over a window holding it: the item as the change leaves it, or none, with why,
   * where it leaves no such item. Until then, as where the change leaves the window counted
   * rather than decoded, it stays as it was. */
  async #reselect(decode: ViewDecode): Promise<void> {
    const seq = this.#selectSeq;
    const kept = this.#plot.selectedItem;
    if (!kept) return;
    await decode.decodedAt(kept.analysis, kept.start);
    // A later change waits for its own answer, where it moved the selection to another place.
    const s = this.#plot.selectedItem;
    const info = s && decode.analyses?.analyses[s.analysis];
    if (this.#decode !== decode || seq !== this.#selectSeq || !s || !info || s.analysis !== kept.analysis) return;
    try {
      const again = await decode.select(s.analysis, s.key);
      if (this.#decode !== decode || seq !== this.#selectSeq) return;
      if (again) this.#picked(again, info, false);
      else {
        ++this.#selectSeq;
        this.#none(GONE, false);
      }
    } catch (e) {
      if (!isAbort(e)) this.fail(e);
    }
  }

  /** The Panel button: opens the panel, or puts it away, and the page brings it into sight. With
   * nothing decoded, it says where to add a decoder. */
  #togglePanel(): void {
    if (this.#panel.shown) {
      this.#panel.close();
      return;
    }
    this.#panel.open();
    this.#panel.el.scrollIntoView({ block: "nearest", behavior: reducedMotion() ? "auto" : "smooth" });
  }

  /** "Add decoder…": the decoder dialog on the list of what can be added. Over a recording with
   * nothing decoded, it binds a decode of no tables first, where there is none. */
  async #addDecoder(): Promise<void> {
    const l = this.#loaded;
    if (!l) return;
    this.#bareDecode(l);
    const decode = this.#decode;
    if (!decode || !(await decode.ready) || this.#decode !== decode) return;
    this.#dialog.openAdd(() => this.#more?.button ?? null);
  }

  /** Clears the selection, or selects the item in `box`, which stays where it is drawn: where the
   * panel it opens lies under the screen's foot, as on a phone, the plot says the details are
   * below, and the page stays where it is. */
  #selectItem(box: Box | null): void {
    if (box) {
      this.#opening = box;
      this.#panel.openForItem();
      this.#opening = null;
      void this.#select({ analysis: box.analysis, key: box.key, start: box.start, end: box.end }, false);
      if (this.#panel.el.getBoundingClientRect().top >= (window.visualViewport?.height ?? window.innerHeight)) this.#say(DETAILS_BELOW);
      return;
    }
    ++this.#selectSeq;
    this.#none(null, false);
  }

  /** Nothing selected, with `why` in the panel; `tickwave-item` null where an item was selected,
   * or `always`. */
  #none(why: string | null, always: boolean): void {
    const plot = this.#plot;
    if (plot.selectedItem) {
      plot.selectedItem = null;
      plot.invalidate();
    }
    this.#panel.setSelected(null, why);
    const was = this.#selectedItem;
    this.#selectedItem = null;
    if (this.#selectedFull) {
      this.#selectedFull = null;
      this.#seekedNone.clear();
      this.#renderKinds();
    }
    if (was || always) this.emit("tickwave-item", null);
  }

  /** `s`, of analysis `info`, selected: outlined on its track, in full in the panel. */
  #picked(s: Selected, info: AnalysisInfo, emit: boolean): void {
    this.#plot.selectedItem = { analysis: s.analysis, key: s.key, start: s.start };
    this.#plot.invalidate();
    this.#selectedItem = { citation: s.citation, analysis: info.id, kind: s.kind, start: s.start, end: s.end, label: s.heading };
    if (this.#selectedFull?.citation !== s.citation) this.#seekedNone.clear();
    this.#selectedFull = s;
    // The stepper goes on from it where an annotation of the kind it shows names it, as an alias
    // names a session; else it steps through the item's own kind.
    const annotations = this.#kind.value !== ITEM_KIND && this.#kind.value !== "";
    const named = annotations ? this.#namedSelection(this.#ofKind()) : -1;
    if (named >= 0) this.#stepIndex = named;
    this.#renderKinds(named < 0);
    this.#panel.setSelected(s);
    this.#panel.marksChanged();
    if (emit) this.emit("tickwave-item", this.#selectedItem);
  }

  /**
   * The selected item's previous or next of its kind, where the window's items hold none, as at a
   * narrow window. The view jumps, at its own width, to the nearest stretch past it where the
   * row's counts (the record's overview, or the pass's tally) say items start, and lists them,
   * halving the width where the track counts its items there rather than drawing them. Where none
   * is of the kind, it goes on past. Within a stretch wider than the window, as counts a bucket
   * coarser than the view give, and past where the pass has come, which its tally can't say, each
   * window is twice as wide as the last. `SEEK_MOVES` moves at most. The one found is selected,
   * at the view's width; where none turns up, the view goes back and the plot says so.
   */
  async #seek(which: "previous" | "next"): Promise<boolean> {
    const sel = this.#selectedItem;
    const picked = this.#plot.selectedItem;
    const decode = this.#decode;
    const length = this.#loaded?.info.length;
    if (!sel || !picked || !decode || length === undefined) return false;
    const k = picked.analysis;
    const kinds = decode.analyses?.analyses[k]?.kinds ?? [];
    const kind = kinds.indexOf(sel.kind);
    const hidden = kinds.flatMap((name, i) => (name === sel.kind ? [] : [i]));
    const next = which === "next";
    const from = { ...this.#plot.view };
    const width = from.end - from.start;
    let at = next ? from.end : from.start;
    // The stretch the last window lay in, and that window's width.
    let last: readonly [number, number] | null = null;
    let wide = width;
    for (let moves = 0; moves < SEEK_MOVES && at > 0 && at < length; ) {
      const counted = kind < 0 ? null : await decode.stretch(k, kind, at, next);
      if (this.#selectedItem?.citation !== sel.citation) return true;
      const stretch = counted?.stretch ?? null;
      if (!stretch && counted?.whole) break;
      // Unknown ahead of the pass: a stretch from here on.
      const [a, b] = stretch ?? (next ? [at, length] : [0, at]);
      const near = next ? Math.max(at, a) : Math.min(at, b);
      wide = last && last[0] === a && last[1] === b ? wide * 2 : width;
      last = [a, b];
      let [start, end] = [near, near];
      for (;;) {
        [start, end] = next ? [near, Math.min(length, near + wide)] : [Math.max(0, near - wide), near];
        this.setWindow(start, end);
        moves++;
        await this.settled();
        // The reader chose another item meanwhile.
        if (this.#selectedItem?.citation !== sel.citation) return true;
        if (!this.#plot.trackAnswers[k]?.lane.density || moves >= SEEK_MOVES) break;
        wide /= 2;
      }
      const first = await decode.list(k, hidden, false, [0, 1], null);
      const page = first && first.total > 0 ? await decode.list(k, hidden, false, [0, first.total], null) : null;
      const rows = (page?.rows ?? []).filter((r) => (next ? r.start > sel.start : r.start < sel.start));
      const row = next ? rows[0] : rows.at(-1);
      if (row) {
        const middle = (row.start + row.end) / 2;
        this.setWindow(middle - width / 2, middle + width / 2);
        await this.#select({ analysis: k, key: row.key, start: row.start, end: row.end }, true);
        return true;
      }
      at = next ? end : start;
    }
    this.setWindow(from.start, from.end);
    this.#say(`No ${which} ${sel.kind} found past this one`);
    return false;
  }

  /**
   * Selects item `at` and opens the panel. With `move`, as a panel action does, an item the window
   * doesn't show whole is brought into view, and shown again from the window it is then in; a
   * click on a track doesn't move the plot. `known` is the item in full where it is.
   */
  async #select(at: ItemAt, move: boolean, known: Selected | null = null): Promise<void> {
    const seq = ++this.#selectSeq;
    const decode = this.#decode;
    // The analyses as they stand, not as bound: a recipe may have added one since.
    const info = decode?.analyses?.analyses[at.analysis];
    if (!decode || !info) {
      this.#none(null, false);
      return;
    }
    const start = at.start ?? known?.start ?? null;
    const end = at.end ?? known?.end ?? null;
    this.#opening = start !== null && end !== null ? { start, end } : null;
    this.#panel.open();
    this.#opening = null;
    this.#plot.selectedItem = { analysis: at.analysis, key: at.key, start: start ?? 0 };
    this.#plot.invalidate();
    try {
      // An item the window doesn't hold, as a row of a span the List decoded for itself, is
      // brought into view first: the decode finds it in the window it then shows.
      if (move && !known && at.start !== null && at.end !== null && this.#bringIntoView(at.start, at.end)) {
        await this.#plot.whenSettled();
        if (seq !== this.#selectSeq) return;
      }
      const s = known ?? (await decode.select(at.analysis, at.key));
      if (seq !== this.#selectSeq) return;
      if (!s) {
        this.#none("The item selected is not decoded here.", false);
        return;
      }
      this.#picked(s, info, true);
      if (!move || !this.#bringIntoView(s.start, s.end)) return;
      await this.#plot.whenSettled();
      if (seq !== this.#selectSeq) return;
      const again = await decode.select(at.analysis, at.key);
      if (seq === this.#selectSeq && again) this.#picked(again, info, false);
    } catch (e) {
      if (seq !== this.#selectSeq) return;
      this.#none(null, false);
      if (!isAbort(e)) this.fail(e);
    }
  }

  /** Selects the item the citation set last names, once the decode has bound: from the window as
   * it is, else from the windows the decode answers for it at the view's width, shown and decoded
   * in turn (`ViewDecode.follow`). Missing only then. */
  async #applyCite(): Promise<void> {
    const citation = this.#pendingCite;
    const decode = this.#decode;
    if (citation === null || !decode?.bound) return;
    this.#pendingCite = null;
    const seq = ++this.#selectSeq;
    this.#panel.open();
    try {
      const c = await decode.follow(
        citation,
        () => this.#shownForCite(),
        async (start, end) => {
          this.#plot.view = { start, end };
          this.#viewChanged();
          await this.#plot.whenSettled();
          return seq === this.#selectSeq;
        },
      );
      if (seq !== this.#selectSeq) return;
      if (!c || c.analysis === undefined || !c.selected) {
        this.#none(c?.why ?? null, true);
        return;
      }
      await this.#select({ analysis: c.analysis, key: c.key, start: c.selected.start, end: c.selected.end }, true, c.selected);
    } catch (e) {
      if (seq !== this.#selectSeq) return;
      this.#none(null, true);
      if (!isAbort(e)) this.fail(e);
    }
  }

  /** The window the view is going to and the plot's width, as the decode asks for windows: what a
   * citation's window narrows from. None before the first layout. */
  #shownForCite(): Shown | undefined {
    const l = this.#plot.layout;
    const t = this.#plot.target;
    return l ? { start: t.start, end: t.end, width: l.plotRight - l.plotLeft } : undefined;
  }

  /** Brings ticks [start, end] into view where the window doesn't show them whole: the window
   * keeps its span with them in its middle, or fits a span longer than it with a quarter of its
   * length either side. Whether the window moved. */
  #bringIntoView(start: number, end: number): boolean {
    const v = this.#plot.target;
    if (start >= v.start && end <= v.end) return false;
    const span = v.end - v.start;
    const length = end - start;
    const mid = (start + end) / 2;
    this.#plot.view = length <= span ? { start: mid - span / 2, end: mid + span / 2 } : { start: start - length / 4, end: end + length / 4 };
    this.#viewChanged();
    return true;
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

  /** A new recording starts clean: the last one's cursors, selection and place among its
   * annotations mean nothing in it. */
  #forget(): void {
    this.#selectItem(null);
    this.#panel.reset();
    this.#setCursors(null, null);
    this.#plot.selection = null;
    this.#plot.focus = null;
    this.#plot.heights.clear();
    this.#plot.ranges.clear();
    this.#nextCursor = "a";
    this.#stepIndex = -1;
    this.#readout.clear();
    this.#readout.forgetRoom();
  }

  /** A scroll anywhere: whether the toolbar is stuck, looked at once in the next frame. */
  readonly #onScrolled = () => {
    if (this.#stuckFrame) return;
    this.#stuckFrame = requestAnimationFrame(() => {
      this.#stuckFrame = 0;
      this.#markStuck();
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
  }

  #sized(): void {
    this.#label.forget();
    this.#onScrolled();
    this.#placePanel();
    const width = this.#plotBox.clientWidth;
    const height = this.#plotBox.clientHeight;
    if (width === this.#size.width && Math.abs(height - this.#size.height) < 1) return;
    this.#size = { width, height };
    this.#layout(true);
    this.#fitPanel();
  }

  /** The view's width from which the panel stands beside the plot: the page's
   * `--tickwave-panel-beside`, read through the cascade, else `BESIDE_AT`; null for `none`, or a
   * value that isn't a length. */
  #besideAt(): number | null {
    const said = getComputedStyle(this).getPropertyValue("--tickwave-panel-beside").trim() || BESIDE_AT;
    if (said === this.#besideSaid) return this.#besidePx;
    this.#besideSaid = said;
    if (said === "none") return (this.#besidePx = null);
    const probe = document.createElement("div");
    probe.style.cssText = "position: absolute; visibility: hidden; height: 0";
    probe.style.width = said;
    this.root.append(probe);
    const px = probe.style.width === "" ? 0 : probe.getBoundingClientRect().width;
    probe.remove();
    return (this.#besidePx = px > 0 ? px : null);
  }

  /**
   * The panel beside the plot where it shows and the view is at least `#besideAt` wide: a third
   * of the view, 360 to 480 px, beside the record line, the plot and the readout, under the
   * toolbar. Else under the plot, as the view's own order has it. Moved beside, the plot keeps its
   * scale and its start, its end coming in, shifting only to keep the selected item whole; moved
   * back under, its end goes back out.
   */
  #placePanel(): void {
    const at = this.#besideAt();
    const width = this.getBoundingClientRect().width;
    const beside = this.#panel.shown && this.open && at !== null && width >= at;
    if (beside) this.#viewer.style.setProperty("--panel-width", `${Math.round(Math.min(480, Math.max(360, width / 3)))}px`);
    if (beside === this.#beside) {
      if (beside) this.#fitPanel();
      return;
    }
    this.#beside = beside;
    const l = this.#plot.layout;
    const traces = l ? l.plotRight - l.plotLeft : 0;
    const before = this.#plotBox.clientWidth;
    const view = { ...this.#plot.target };
    const readout = this.root.querySelector<HTMLElement>(".readout")!;
    this.#viewer.classList.toggle("beside", beside);
    if (beside) {
      this.root.querySelector(".main")!.append(readout);
      this.root.querySelector(".split")!.append(this.#panel.el);
    } else {
      this.root.querySelector(".stage")!.after(this.#panel.el, readout);
    }
    this.#readout.forgetRoom();
    const after = this.#plotBox.clientWidth;
    if (l && traces > 0 && after > 0 && after !== before) {
      const per = (view.end - view.start) / traces;
      let start = view.start;
      let end = start + per * Math.max(1, traces + after - before);
      // The selected item kept whole where it was and the narrower window would cut it.
      const s = this.#opening ?? this.#selectedItem;
      if (s && s.start >= view.start && s.end <= view.end && s.end > end) {
        const by = Math.min(s.end - end, s.start - start);
        start += by;
        end += by;
      }
      this.#plot.view = { start, end };
      this.#viewChanged();
    }
    this.#sized();
  }

  /** The panel's height: under the plot, as `--tickwave-panel-lines` says; beside it, the plot's
   * column's, at most the screen under the toolbar, at least `BESIDE_LINES` lines, sticking under
   * the toolbar as the page scrolls. */
  #fitPanel(): void {
    if (!this.#beside) {
      this.#panel.layout();
      return;
    }
    const bar = this.root.querySelector<HTMLElement>(".toolbar")!;
    const top = parseFloat(getComputedStyle(bar).top);
    const under = (Number.isFinite(top) ? top : 0) + bar.offsetHeight;
    this.#viewer.style.setProperty("--panel-top", `${under}px`);
    const screen = (window.visualViewport?.height ?? window.innerHeight) - under;
    const column = this.root.querySelector<HTMLElement>(".main")!.getBoundingClientRect().height;
    const body = this.#panel.el.querySelector<HTMLElement>(".body")!;
    const chrome = this.#panel.el.getBoundingClientRect().height - body.getBoundingClientRect().height + 6;
    this.#panel.layout(Math.max(BESIDE_LINES * PANEL_ROW, Math.min(column, screen) - chrome));
  }

  #layout(force: boolean): void {
    // Before the plot box is measured: the readout's room is taken from it.
    this.#readout.keepRoom();
    if (!this.#loaded || !this.palette || this.#size.width <= 0) return;
    if (!force && this.#plot.layout) return;
    // The plot box's height with the canvas collapsed: the page's, when it gives the element one,
    // else nothing, as the box only wraps the canvas. Neither the box with the canvas in it nor the
    // last layout tells the two apart: a readout appearing shrinks a given box below the canvas.
    // Collapsed, the canvas shrinks the page for the measure, and where the page's end is in sight
    // the browser clamps its scroll; putting the canvas back doesn't scroll back, so the measure
    // puts the scroll back too, before anything is painted.
    const canvas = this.#plot.canvas;
    const page = scroller(this);
    const at = page?.scrollTop ?? 0;
    const height = canvas.style.height;
    canvas.style.height = "0px";
    const box = this.#plotBox.clientHeight;
    canvas.style.height = height;
    if (page && page.scrollTop !== at) page.scrollTop = at;
    const given = box > 1 ? box : null;
    this.#plot.resize(this.#size.width, given);
    this.#describeLane();
    this.#placeHandles();
    this.#placeTrackNames();
    this.#placeScales();
    this.#editor.place();
    this.#clampView();
    this.#plot.invalidate();
  }

  // Decoded tracks' names -----------------------------------------------------------------------

  /**
   * Each decoded track's controls over its name in the names column: the name, a button that opens
   * its decoder dialog; a grip after it, which a drag up or down, or ArrowUp and ArrowDown, moves
   * among its siblings; and a ⋯ after that with Move up, Move down and Remove. The grip and the ⋯
   * show over the row's label while the name has the pointer or the focus, so the name stays whole,
   * and the plot leaves off the label they lie over (`#showControls`); on a touch screen a first tap
   * on a name shows them, and the next opens its dialog.
   */
  #placeTrackNames(): void {
    const l = this.#plot.layout;
    const a = this.#decode?.analyses ?? null;
    const seen = new Set<string>();
    for (const row of a && l ? l.decoded : []) {
      const info = a!.analyses[row.analysis];
      if (!info) continue;
      seen.add(info.id);
      let t = this.#trackNames.get(info.id);
      if (!t) {
        t = this.#trackName(info.id);
        this.#trackNames.set(info.id, t);
        this.#plotBox.append(t.box);
        this.root.append(t.more.list);
      }
      const width = Math.max(this.#plot.trackNameWidth(row.spec), TRACK_NAME_PX);
      t.top = this.#plot.drawnTrackTop(info.id) ?? row.top;
      t.box.style.top = `${t.top}px`;
      t.box.style.height = `${LANE_PX}px`;
      const grip = NAME_LEFT + width + TRACK_GAP_PX;
      const more = grip + TRACK_GRIP_PX + TRACK_GAP_PX;
      t.box.style.width = `${more + TRACK_MORE_PX}px`;
      t.box.dataset.analysis = info.id;
      t.name.style.width = `${width}px`;
      t.name.setAttribute("aria-label", info.label);
      t.name.title = `${info.label}: its ports and settings`;
      t.grip.setAttribute("aria-label", `Move ${info.label}`);
      // A track alone among those reading what it reads has nowhere to move to.
      const alone = (this.#siblingsOf(info.id)?.siblings.length ?? 0) < 2;
      if (alone) t.grip.setAttribute("aria-disabled", "true");
      else t.grip.removeAttribute("aria-disabled");
      const reads = info.reads === null ? "the channels" : (a!.analyses[info.reads]?.label ?? "its input");
      t.grip.title = alone ? `Nothing to move ${info.label} among: no other decoder reads ${reads}` : `Move ${info.label}: drag it up or down, or press ↑ or ↓`;
      t.grip.style.left = `${grip}px`;
      t.more.button.style.left = `${more}px`;
      t.more.button.setAttribute("aria-label", `More for ${info.label}`);
      t.more.list.setAttribute("aria-label", `More for ${info.label}`);
    }
    for (const [id, t] of this.#trackNames) {
      if (seen.has(id)) continue;
      t.more.close(false);
      t.box.remove();
      t.more.list.remove();
      this.#trackNames.delete(id);
    }
    this.#showControls();
  }

  /** Tells the plot where each decoded track's grip and ⋯ end while they show, so it leaves off the
   * row's label they lie over rather than a piece of it; it draws again where that changes. */
  #showControls(): void {
    const shown = new Map<string, number>();
    for (const [id, t] of this.#trackNames) if (t.box.matches(CONTROLS_SHOWN.join(", "))) shown.set(id, parseFloat(t.box.style.width));
    const was = this.#plot.trackControls;
    if (shown.size === was.size && [...shown].every(([id, end]) => was.get(id) === end)) return;
    this.#plot.trackControls = shown;
    this.#plot.invalidate();
  }

  /** Analysis `id`'s place among the analyses as bound, and its siblings' in their tracks' order:
   * those reading the analysis it reads, or the wire analyses. */
  #siblingsOf(id: string): { k: number; siblings: number[] } | null {
    const a = this.#decode?.analyses;
    const k = a?.analyses.findIndex((x) => x.id === id) ?? -1;
    if (!a || k < 0) return null;
    const reads = a.analyses[k].reads;
    return { k, siblings: a.order.filter((j) => a.analyses[j]?.reads === reads) };
  }

  /** Moves analysis `id` to place `to` among its siblings, as a reader's change. */
  async #moveTrack(id: string, to: number): Promise<void> {
    const at = this.#siblingsOf(id);
    if (!at) return;
    const from = at.siblings.indexOf(at.k);
    const place = Math.max(0, Math.min(at.siblings.length - 1, to));
    if (place === from) return;
    await this.#readerChange((d) => d.change({ move: { analysis: at.k, to: place } }));
  }

  #trackName(id: string): { box: HTMLElement; grip: HTMLButtonElement; name: HTMLButtonElement; more: Menu; top: number } {
    const box = el("div", "track-name");
    box.setAttribute("part", "track-name");
    const grip = el("button", "track-grip", "⠿");
    grip.type = "button";
    grip.setAttribute("part", "button track-grip");
    const name = el("button", "name");
    name.type = "button";
    name.setAttribute("part", "button track-name-button");
    const more = new Menu(
      "track",
      "More for the track",
      () => {
        const at = this.#siblingsOf(id);
        const label = (at && this.#decode?.analyses?.analyses[at.k]?.label) ?? id;
        const i = at ? at.siblings.indexOf(at.k) : -1;
        return [
          { label: "Move up", disabled: !at || i <= 0, run: () => void this.#moveTrack(id, i - 1) },
          { label: "Move down", disabled: !at || i < 0 || i >= at.siblings.length - 1, run: () => void this.#moveTrack(id, i + 1) },
          {
            label: "Remove",
            title: `Remove ${label}, and every decoder that reads it`,
            disabled: !at,
            run: () => {
              if (at) void this.#readerChange((d) => d.change({ remove: at.k }));
            },
          },
        ];
      },
      () => this.#viewer,
    );
    box.append(name, grip, more.button);
    // Whatever shows or hides the grip and the ⋯: the pointer, the focus, a move, the menu.
    for (const type of ["pointerenter", "pointerleave", "focusin", "focusout"]) box.addEventListener(type, () => this.#showControls());
    new MutationObserver(() => this.#showControls()).observe(box, { subtree: true, attributeFilter: ["class", "aria-expanded"] });
    // The plot's own handlers pan, measure and zoom: none of that on a name's controls.
    box.addEventListener("pointerdown", (e) => e.stopPropagation());
    box.addEventListener("dblclick", (e) => e.stopPropagation());
    const open = () => {
      const at = this.#siblingsOf(id);
      if (at) this.#dialog.openEdit(at.k, () => this.#trackNames.get(id)?.name ?? null);
    };
    // A first tap shows the grip and the ⋯ by the focus it gives the name; the next opens it.
    let reveal = false;
    name.addEventListener("pointerdown", (e) => (reveal = e.pointerType === "touch" && !box.matches(":focus-within")));
    name.addEventListener("click", () => {
      if (reveal) {
        reveal = false;
        name.focus();
        return;
      }
      open();
    });
    name.addEventListener("keydown", (e) => {
      if (e.key !== "Enter") return;
      e.preventDefault();
      open();
    });
    // A drag up or down: the track, faded, takes the place among its siblings of the rows the
    // pointer is past, by their middles as they were when it began, the tracks between sliding
    // aside; let go, it lands there. Escape puts it back.
    let drag: { pointer: number; y: number; moved: boolean; middles: number[] } | null = null;
    const placeOf = (d: { middles: number[] }, clientY: number) => {
      const y = clientY - this.#plotBox.getBoundingClientRect().top;
      return d.middles.filter((m) => m < y).length;
    };
    const stop = () => {
      drag = null;
      grip.classList.remove("dragging");
      box.classList.remove("moving");
    };
    grip.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && drag) {
        e.preventDefault();
        grip.releasePointerCapture(drag.pointer);
        stop();
        this.#previewTrack(id, null);
        return;
      }
      if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
      e.preventDefault();
      const at = this.#siblingsOf(id);
      if (at) void this.#moveTrack(id, at.siblings.indexOf(at.k) + (e.key === "ArrowUp" ? -1 : 1));
    });
    grip.addEventListener("pointerdown", (e) => {
      const at = this.#siblingsOf(id);
      const l = this.#plot.layout;
      if (e.button !== 0 || !at || at.siblings.length < 2 || !l) return;
      const middle = (k: number) => {
        const r = l.decoded.find((x) => x.analysis === k);
        return r ? r.top + r.height / 2 : Infinity;
      };
      drag = { pointer: e.pointerId, y: e.clientY, moved: false, middles: at.siblings.filter((k) => k !== at.k).map(middle) };
      grip.setPointerCapture(e.pointerId);
      // Escape reaches the grip only with the focus, which Safari doesn't give a pressed button.
      grip.focus({ preventScroll: true });
      grip.classList.add("dragging");
      box.classList.add("moving");
    });
    grip.addEventListener("pointermove", (e) => {
      if (drag?.pointer !== e.pointerId) return;
      if (!drag.moved && Math.abs(e.clientY - drag.y) < DRAG_PX) return;
      drag.moved = true;
      this.#previewTrack(id, placeOf(drag, e.clientY));
    });
    const end = (e: PointerEvent) => {
      if (drag?.pointer !== e.pointerId) return;
      const d = drag;
      stop();
      if (d.moved && e.type === "pointerup") void this.#landTrack(id, placeOf(d, e.clientY));
      else this.#previewTrack(id, null);
    };
    grip.addEventListener("pointerup", end);
    grip.addEventListener("pointercancel", end);
    return { box, grip, name, more, top: 0 };
  }

  /** Shows analysis `id`'s track, and those under it, faded at place `to` among its siblings, the
   * tracks between sliding aside; null puts every track back in the order the decode gives. */
  #previewTrack(id: string, to: number | null): void {
    const a = this.#decode?.analyses;
    const at = this.#siblingsOf(id);
    const plot = this.#plot;
    if (to === null || !a || !at) {
      if (plot.trackPreview === null) return;
      plot.trackPreview = null;
      this.#layout(true);
      return;
    }
    // Whether analysis `j` reads `k`, at any remove.
    const under = (j: number, k: number) => {
      for (let r = a.analyses[j]?.reads ?? null; r !== null; r = a.analyses[r]?.reads ?? null) if (r === k) return true;
      return false;
    };
    const block = a.order.filter((j) => j === at.k || under(j, at.k));
    const rest = a.order.filter((j) => !block.includes(j));
    const others = at.siblings.filter((j) => j !== at.k);
    // Before the sibling at `to`, or after the last sibling and those under it.
    let i = rest.length;
    if (to < others.length) i = rest.indexOf(others[to]);
    else if (others.length > 0) {
      const last = others[others.length - 1];
      i = rest.indexOf(last) + 1;
      while (i < rest.length && under(rest[i], last)) i++;
    }
    const order = [...rest.slice(0, i), ...block, ...rest.slice(i)];
    const faded = new Set(block.map((j) => a.analyses[j].id));
    const was = plot.trackPreview;
    if (was && was.order.join() === order.join() && [...was.faded].join() === [...faded].join()) return;
    plot.trackPreview = { order, faded };
    this.#layout(true);
  }

  /** Lands a dragged track at place `to` among its siblings: its preview's order stays, opaque,
   * until the move is made, so the tracks don't go back first; refused, they slide back. */
  async #landTrack(id: string, to: number): Promise<void> {
    const plot = this.#plot;
    const preview = plot.trackPreview;
    if (preview) {
      plot.trackPreview = { order: preview.order, faded: new Set() };
      plot.invalidate();
    }
    const landing = plot.trackPreview;
    try {
      await this.#moveTrack(id, to);
    } finally {
      if (plot.trackPreview === landing) this.#previewTrack(id, null);
    }
  }

  /** Each track's controls over its name where the frame drew it: with it as it slides to its
   * row. */
  #followTrackNames(): void {
    for (const [id, t] of this.#trackNames) {
      const top = this.#plot.drawnTrackTop(id);
      if (top === undefined || top === t.top) continue;
      t.top = top;
      t.box.style.top = `${top}px`;
    }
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
      const [min, max] = ROW_LIMITS[r.track.channel.kind];
      h.style.top = `${r.top + r.height}px`;
      h.style.width = `${l.plotLeft}px`;
      h.setAttribute("aria-label", `Height of ${this.#plot.shownName(r.track.channel)}`);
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
      const [min, max] = ROW_LIMITS[r.track.channel.kind];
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

  /** Gives row `row` a height, within its kind's limits, or its default for null. */
  #setHeight(row: number, height: number | null): void {
    const t = this.#plot.tracks[row];
    if (!t) return;
    const [min, max] = ROW_LIMITS[t.channel.kind];
    if (height === null) this.#plot.heights.delete(t.index);
    else this.#plot.heights.set(t.index, Math.round(Math.max(min, Math.min(max, height))));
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
      s.style.width = `${l.plotLeft}px`;
      s.tabIndex = this.#valuesFit ? -1 : 0;
      s.classList.toggle("fitted", this.#valuesFit);
      const m = r.range.marks;
      const [topLabel, bottomLabel] = formatMarks(m.top, m.bottom, m.place, c.unit);
      const keys = this.#valuesFit ? "" : " Up and down move it, plus and minus zoom it, Enter fits it to what the view shows, Home shows the whole range.";
      s.setAttribute("aria-label", `Scale of ${this.#plot.shownName(c)}, ${bottomLabel} to ${topLabel}.${keys}`);
    });
    for (const s of this.#scales.splice(l.rows.length)) s?.remove();
  }

  /**
   * The scale over analog row `row`'s labels. Ctrl or Cmd with the wheel zooms its values about the
   * pointer, a drag moves them, two fingers zoom them, and a double click fits them to what the view
   * shows. Up and down move them, plus and minus zoom, Enter fits and Home shows the whole range.
   */
  #scale(row: number): HTMLElement {
    const s = Object.assign(document.createElement("div"), { className: "scale", tabIndex: 0 });
    s.setAttribute("role", "group");
    s.setAttribute("aria-roledescription", "scale");
    const rowOf = () => this.#plot.layout?.rows[row];
    const pointers = new Map<number, number>();
    let drag: { y: number; range: ValueRange } | null = null;
    let pinch: { distance: number; anchor: number; range: ValueRange } | null = null;
    // The plot's own handlers pan, measure and place cursors: none of that while on a scale.
    s.addEventListener("pointerdown", (e) => {
      e.stopPropagation();
      const r = rowOf();
      if (e.button !== 0 || !r?.range) return;
      s.setPointerCapture(e.pointerId);
      pointers.set(e.pointerId, e.clientY);
      this.#prober.hide();
      if (pointers.size === 2) {
        const [a, b] = [...pointers.values()];
        const top = this.#plotBox.getBoundingClientRect().top;
        pinch = { distance: Math.abs(a - b) || 1, anchor: this.#plot.valueAt(r, (a + b) / 2 - top), range: r.range };
        drag = null;
      } else if (pointers.size === 1) {
        drag = { y: e.clientY, range: r.range };
        s.classList.add("dragging");
      }
    });
    s.addEventListener("pointermove", (e) => {
      // A pointer passing over lights the row, through the plot's handlers.
      if (!pointers.has(e.pointerId)) return;
      e.stopPropagation();
      pointers.set(e.pointerId, e.clientY);
      const r = rowOf();
      const lim = this.#limits(row);
      if (!r?.range || !lim) return;
      const px = r.height - 12;
      if (pinch && pointers.size === 2) {
        const [a, b] = [...pointers.values()];
        const span = Math.min(lim.maxSpan, Math.max(lim.minSpan, ((pinch.range.hi - pinch.range.lo) * pinch.distance) / (Math.abs(a - b) || 1)));
        const mid = (a + b) / 2 - this.#plotBox.getBoundingClientRect().top;
        const f = (r.top + r.height - 6 - mid) / px;
        this.#setRange(row, { lo: pinch.anchor - f * span, hi: pinch.anchor - f * span + span });
      } else if (drag) {
        const by = ((e.clientY - drag.y) * (drag.range.hi - drag.range.lo)) / px;
        this.#setRange(row, { lo: drag.range.lo + by, hi: drag.range.hi + by });
      }
    });
    const end = (e: PointerEvent) => {
      if (!pointers.delete(e.pointerId)) return;
      e.stopPropagation();
      // The finger left down after two moves nothing.
      if (pinch) drag = null;
      if (pointers.size < 2) pinch = null;
      if (pointers.size === 0) s.classList.remove("dragging");
    };
    s.addEventListener("pointerup", end);
    s.addEventListener("pointercancel", end);
    s.addEventListener("dblclick", (e) => {
      e.stopPropagation();
      this.#fitScale(row);
    });
    s.addEventListener(
      "wheel",
      (e) => {
        // Without Ctrl or Cmd, before a press in the plot, the plot's handler moves along the
        // capture or says how to zoom.
        if (!(e.ctrlKey || e.metaKey || (this.#wheelZooms && !e.shiftKey))) return;
        const r = rowOf();
        const lim = this.#limits(row);
        if (!r?.range || !lim) return;
        e.preventDefault();
        e.stopPropagation();
        const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? r.height : 1;
        const at = this.#plot.valueAt(r, this.#local(e).y);
        this.#setRange(row, zoomRange(r.range, at, Math.exp(e.deltaY * unit * 0.004), lim));
      },
      { passive: false },
    );
    s.addEventListener("keydown", (e) => {
      // Under values="fit" no key does anything from a scale a script gave the focus, the plot's
      // keys included, as no scale is a Tab stop.
      if (this.#valuesFit) {
        e.stopPropagation();
        return;
      }
      const r = rowOf();
      const lim = this.#limits(row);
      if (!r?.range || !lim || browserKey(e)) return;
      const span = r.range.hi - r.range.lo;
      const mid = (r.range.lo + r.range.hi) / 2;
      // Up moves the trace up, as a drag up does: the values shown move down.
      if (e.key === "ArrowUp") this.#setRange(row, moveRange(r.range, -span * (e.shiftKey ? 0.5 : 0.125), lim));
      else if (e.key === "ArrowDown") this.#setRange(row, moveRange(r.range, span * (e.shiftKey ? 0.5 : 0.125), lim));
      else if (e.key === "+" || e.key === "=") this.#setRange(row, zoomRange(r.range, mid, 1 / 1.6, lim));
      else if (e.key === "-" || e.key === "_" || e.key === "−") this.#setRange(row, zoomRange(r.range, mid, 1.6, lim));
      else if (e.key === "Enter") this.#fitScale(row);
      else if (e.key === "Home") this.#setRange(row, null);
      else return;
      e.preventDefault();
      e.stopPropagation();
    });
    return s;
  }

  /** Analog row `row`'s values, where they are zoomed in from its whole range; else null. */
  #zoomedIn(row: number): ValueRange | null {
    const range = this.#plot.layout?.rows[row]?.range;
    const lim = this.#limits(row);
    if (!range || !lim) return null;
    return range.hi - range.lo < (lim.whole.hi - lim.whole.lo) * (1 - 1e-9) ? { lo: range.lo, hi: range.hi } : null;
  }

  /** Analog row `row`'s scale's limits; null before its whole range is known. */
  #limits(row: number): ScaleLimits | null {
    const t = this.#plot.tracks[row];
    const whole = t && this.#plot.wholeRange(t);
    return whole && t.channel.kind === "analog" ? scaleLimits(whole, t.channel.resolution) : null;
  }

  /** Gives analog row `row` a range of values, within its limits, or its whole range for null. */
  #setRange(row: number, range: ValueRange | null): void {
    const t = this.#plot.tracks[row];
    const lim = this.#limits(row);
    if (!t || !lim) return;
    if (range === null) this.#plot.ranges.delete(t.index);
    else this.#plot.ranges.set(t.index, clampRange(range, lim));
    // A new range can widen its labels, and with them the names column.
    this.#layout(true);
  }

  /**
   * Keeps each analog row's values fitted, `on`, as `values="fit"` asks: the scales take no gesture
   * and are no Tab stops, and each row follows the values in view (`#followFit`). Off, each row
   * keeps the range it shows.
   */
  #keepFitted(on: boolean): void {
    this.#valuesFit = on;
    this.#plot.widestLabels = on;
    const focused = this.root.activeElement;
    if (on && focused instanceof HTMLElement && focused.classList.contains("scale")) this.#plotBox.focus();
    this.#layout(true);
  }

  /** Under `values="fit"`, each analog row's range fits the values it drew last, within its
   * limits; where one moves, the plot is laid out and drawn again. */
  #followFit(): void {
    if (!this.#valuesFit) return;
    let moved = false;
    this.#plot.tracks.forEach((t, row) => {
      const lim = this.#limits(row);
      const shown = this.#plot.shownRange(t.index);
      const to = lim && shown ? fitRange(shown.lo, shown.hi, lim) : null;
      const now = this.#plot.ranges.get(t.index);
      if (to && (now?.lo !== to.lo || now?.hi !== to.hi)) {
        this.#plot.ranges.set(t.index, to);
        moved = true;
      }
    });
    if (moved) this.#layout(true);
  }

  /** Fits analog row `row`'s range to the least and greatest values it drew last. */
  #fitScale(row: number): void {
    const t = this.#plot.tracks[row];
    const lim = this.#limits(row);
    const shown = t ? this.#plot.shownRange(t.index) : null;
    const to = lim && shown ? fitRange(shown.lo, shown.hi, lim) : null;
    if (to) this.#setRange(row, to);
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
    const info = this.#loaded?.info;
    if (!info) {
      this.#pendingWindow = [start, end];
      return;
    }
    this.#pendingWindow = null;
    const ticks = (v: number | TimeSpec) => (typeof v === "number" ? v : toTicks(v, info.timebase));
    const s = ticks(start);
    const e = ticks(end);
    const to = { start: Math.min(s, e), end: Math.max(s, e) };
    // A page that states where an ease is going, as one passing `tickwave-window` back does,
    // leaves it to go there; any other window ends it.
    const t = this.#plot.target;
    if (this.#plot.easing && to.start === t.start && to.end === t.end) return;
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
    if (this.#loaded?.annotations.decode.pending.some((w) => w.alias.id === id)) await this.#decode?.ready;
    const loaded = this.#loaded;
    if (!loaded) return;
    const a = this.#annotationsOf(loaded).byId.get(id);
    if (!a && citesItem(id, loaded.annotations.decode.analyses)) return this.#showCited(id, span);
    if (!a) {
      this.fail(new Error(`no annotation ${id}`));
      return;
    }
    this.#plot.focus = a.id;
    if (span) this.#plot.view = { start: span.start, end: span.end };
    else this.#plot.view = this.#around(a.start, a.end, loaded.info.length);
    if (a.kind !== null && this.#kind.value !== a.kind) {
      this.#kind.value = a.kind;
    }
    this.#stepIndex = this.#ofKind().findIndex((b) => b.id === a.id);
    this.#renderSteps();
    this.#viewChanged();
    await this.#plot.whenSettled();
  }

  /** A span about `start` to `end`, a quarter of its length either side; a point's, a few of its
   * smallest spans. */
  #around(start: number, end: number | null, length: number): { start: number; end: number } {
    const long = end === null ? 0 : end - start;
    const pad = long > 0 ? long * 0.25 : Math.max(this.#plot.minSpan * 10, length / 2000);
    return { start: start - pad, end: (end ?? start) + pad };
  }

  /** Shows a decoded item a page cites directly: selected, as `selectedItem` selects it, and over
   * `span`, else about it as an annotation shows. One the citation names none of stays unselected,
   * with why in the panel. */
  async #showCited(citation: string, span?: { start: number; end: number } | null): Promise<void> {
    await this.#decode?.ready;
    this.#pendingCite = citation;
    await this.#applyCite();
    const s = this.#selectedItem;
    const loaded = this.#loaded;
    if (!loaded || s?.citation !== citation) return;
    this.#plot.view = span ? { start: span.start, end: span.end } : this.#around(s.start, s.end, loaded.info.length);
    this.#viewChanged();
    await this.#plot.whenSettled();
  }

  /** The focus goes to the plot, where the keys work, or to the Open button while the view is closed. */
  override focus(options?: FocusOptions): void {
    (this.open ? this.#plotBox : this.#toggle).focus(options);
  }

  /** Opens the view at an annotation, over `span` if one is given, brings it into sight and, once it
   * has drawn, puts the focus on its plot: what a reference, an inset or a chart's point does when the
   * reader asks for the recording. The box opening is a few lines tall and grows as the view draws:
   * once drawn, where its plot, or the panel's top with an item selected, isn't in sight, it is
   * brought into sight again, from its top as far as the screen holds it, unless the reader has
   * scrolled meanwhile. Where the focus has moved meanwhile, by the reader or a page's script, it
   * stays there. */
  async reveal(id: string, span?: { start: number; end: number } | null): Promise<void> {
    const from = deepActiveElement();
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
    const plot = this.#plot.canvas.getBoundingClientRect();
    const selected = this.#selectedItem !== null && !this.#panel.el.hidden;
    const inSight = plot.top >= top - 0.5 && plot.bottom <= bottom + 0.5 && (!selected || this.#panel.el.getBoundingClientRect().top < bottom);
    if (!moved && !inSight) {
      const tall = this.getBoundingClientRect().height > bottom - top;
      this.scrollIntoView({ block: tall ? "start" : "nearest", behavior });
    }
    if (deepActiveElement() === from) this.#plotBox.focus({ preventScroll: true });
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
    const to = { start: start + ticks, end: end + ticks };
    if (glide && !reducedMotion()) this.#plot.easeTo(this.#clamped(to), EASE_MS);
    else this.#plot.view = to;
    this.#viewChanged();
  }

  /**
   * The key: every role the sidecar declares, in its order, each its swatch and label
   * (`roleLook`). A legend of the recording, not of the window: built again only when the roles or
   * the palette change, so neither a pan nor a part of the annotations read moves it.
   */
  #renderKey(): void {
    const roles = this.#loaded?.annotations.declared.roles ?? [];
    const p = this.palette;
    if (!p) return;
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

  #viewChanged(): void {
    this.#clampView();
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
    const focus = this.#plot.focus;
    const at = this.#ofKind()[this.#stepIndex]?.id;
    this.#plot.emptyLane = annotations.errors.length === 0 ? EMPTY_LANE : null;
    this.#loaded = { ...now, annotations };
    this.#editor.annotate(annotations);
    this.#reportSidecar(annotations);
    this.#apply();
    this.#plot.focus = focus !== null && this.#annotationsOf(this.#loaded).byId.has(focus) ? focus : null;
    this.#stepIndex = at === undefined ? -1 : this.#ofKind().findIndex((a) => a.id === at);
    this.#renderSteps();
  }

  #drawn(): void {
    if (this.#readyFired || !this.#plot.settled || !this.#annotated) return;
    this.#readyFired = true;
    queueMicrotask(() => this.emit("tickwave-ready", { height: this.offsetHeight }));
  }

  /** Resolves after the next frame drawn with every row's data and the annotations. */
  async settled(): Promise<void> {
    await this.#loading;
    await this.#plot.whenSettled();
  }

  /** The tick under a viewport x, or null before the view is drawn. */
  tickAt(clientX: number): number | null {
    if (!this.#plot.layout) return null;
    return this.#plot.tickAt(clientX - this.#plotBox.getBoundingClientRect().left);
  }

  // Pointer and keys ------------------------------------------------------------------------------

  #local(e: PointerEvent | WheelEvent | MouseEvent): { x: number; y: number } {
    const r = this.#plotBox.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }

  #listen(): void {
    const box = this.#plotBox;
    // In the capture phase: a press on a scale or a handle counts as one in the plot.
    box.addEventListener("pointerdown", (e) => (this.#wheelZooms ||= e.pointerType !== "touch"), { capture: true });
    box.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || !this.#plot.layout) return;
      const p = this.#local(e);
      this.#pointers.set(e.pointerId, p);
      box.setPointerCapture(e.pointerId);
      // A drag or a pinch during an ease starts from where the ease was going.
      if (this.#plot.easing) this.#plot.view = { ...this.#plot.target };
      if (this.#pointers.size === 2) {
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
      this.#drag = {
        id: e.pointerId,
        x: p.x,
        y: p.y,
        area: hit.area,
        selects: e.shiftKey && inPlot && hit.area !== "axis",
        row: hit.area === "row" ? hit.row : -1,
        view: { ...this.#plot.view },
        values,
        moved: false,
      };
    });
    box.addEventListener("pointermove", (e) => {
      const p = this.#local(e);
      if (e.pointerType === "mouse" || e.pointerType === "pen") this.#prober.pointer = p;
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
        if (!d.moved && Math.hypot(p.x - d.x, p.y - d.y) < DRAG_PX) return;
        d.moved = true;
        this.#prober.hide();
        if (d.area === "axis" || d.selects) {
          const l = this.#plot.layout!;
          const inside = (x: number) => Math.max(l.plotLeft, Math.min(l.plotRight, x));
          this.#plot.selection = { start: this.#plot.tickAt(inside(d.x)), end: this.#plot.tickAt(inside(p.x)) };
          this.#plot.invalidate();
        } else {
          box.classList.add("panning");
          const per = (d.view.end - d.view.start) / (this.#plot.layout!.plotRight - this.#plot.layout!.plotLeft);
          this.#plot.view = { start: d.view.start - (p.x - d.x) * per, end: d.view.end - (p.x - d.x) * per };
          const r = this.#plot.layout!.rows[d.row];
          if (d.values && r) {
            const by = ((p.y - d.y) * (d.values.hi - d.values.lo)) / (r.height - 12);
            this.#setRange(d.row, { lo: d.values.lo + by, hi: d.values.hi + by });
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
      if (e.type === "pointercancel") return;
      const p = this.#local(e);
      if (d.moved) {
        if (d.area === "axis" || d.selects) {
          axisSelected = true;
          this.#selected();
        } else if (d.view.start === this.#plot.view.start && d.view.end === this.#plot.view.end && !d.values) {
          // A drag that couldn't pan, the whole capture shown, may have meant to select.
          this.#say(SHIFT_SELECTS);
        }
        this.#prober.probe();
        return;
      }
      const hit = this.#plot.hit(p.x, p.y);
      const l = this.#plot.layout!;
      const inPlot = p.x >= l.plotLeft && p.x <= l.plotRight;
      if (hit.area === "lane" && hit.note) {
        void this.show(hit.note.id);
        this.emit("tickwave-annotation", { id: hit.note.id });
      }
      // The lane between its notes places a cursor as the rows do, on no row's edges.
      else if (hit.area === "lane" && inPlot) this.#placeCursorAt(Math.round(this.#plot.tickAt(p.x)), e.pointerType === "touch");
      else if (hit.area === "row" && inPlot) this.#placeCursor(p.x, hit.row, e.pointerType === "touch");
      else if (hit.area === "track" && hit.box) this.#selectItem(hit.box);
      else if (hit.area === "axis" && !axisSelected) this.#say(AXIS_SELECTS);
      else if (hit.area === "track") {
        const column = this.#countedAt(hit.analysis, p.x);
        if (column) void this.#zoomTo(hit.analysis, column);
      }
    };
    box.addEventListener("pointerup", end);
    box.addEventListener("pointercancel", end);
    // A double click on an item's box zooms to it: its first click has selected it.
    box.addEventListener("dblclick", (e) => {
      if (!this.#plot.layout) return;
      const p = this.#local(e);
      const hit = this.#plot.hit(p.x, p.y);
      if (hit.area === "track" && hit.box) this.#frame(hit.box.start, hit.box.end);
    });
    box.addEventListener("pointerleave", () => {
      this.#wheelZooms = false;
      this.#onAxis = false;
      this.#prober.pointer = null;
      this.#prober.hide();
      this.#hoverBox = null;
      this.#hoverColumn = null;
      this.#placeWash();
      this.#plot.hoverItem = null;
      this.#placeBoxWash();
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
        const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? this.#plot.layout.width : 1;
        const dx = e.deltaX * unit;
        const dy = e.deltaY * unit;
        // Ctrl or Cmd zooms; a trackpad pinch arrives as a wheel with ctrlKey and small deltas. Once
        // the reader has pressed in the plot, the plain wheel turned up or down zooms too.
        if (e.ctrlKey || e.metaKey || (this.#wheelZooms && !e.shiftKey && Math.abs(dy) >= Math.abs(dx))) {
          e.preventDefault();
          this.#zoomBy(Math.exp(dy * 0.004), this.#local(e).x);
          return;
        }
        if (e.shiftKey || Math.abs(dx) > Math.abs(dy)) {
          e.preventDefault();
          this.#panBy((Math.abs(dx) > Math.abs(dy) ? dx : dy) * this.#plot.perPx);
          return;
        }
        // Before a press in the plot, the plain wheel scrolls the page; say how to zoom instead.
        this.#hint(e.target instanceof Element && e.target.classList.contains("scale") ? "the scale" : null);
      },
      { passive: false },
    );
    box.addEventListener("focus", () => {
      if (box.matches(":focus-visible")) this.#say(KEYS_SAID, 5000);
    });
    box.addEventListener("keydown", (e) => {
      // A key a control in the plot acted on, or one on a track name's controls, is theirs.
      if (browserKey(e) || e.defaultPrevented || (e.target as Element).closest?.(".track-name")) return;
      this.#unsay(KEYS_SAID);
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
          else void this.#enter();
          break;
        case "Escape":
          this.#clearMarks();
          break;
        default:
          return;
      }
      e.preventDefault();
    });
  }

  #hintTimer = 0;

  /** Says how to zoom: the capture, or `what`. */
  #hint(what: string | null = null): void {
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
    // Coming onto the time axis, the plot says what a drag there does.
    if (hit.area === "axis" && !this.#onAxis && !axisSelected) this.#say(AXIS_SELECTS);
    this.#onAxis = hit.area === "axis";
    const row = hit.area === "row" ? hit.row : null;
    const note = hit.area === "lane" ? (hit.note?.id ?? null) : null;
    const box = hit.area === "track" ? hit.box : null;
    const counted = hit.area === "track" && !box ? this.#countedAt(hit.analysis, x) : null;
    const column = counted && hit.area === "track" ? { analysis: hit.analysis, ...counted } : null;
    this.#hoverBox = box;
    this.#plotBox.style.cursor = note || box ? "pointer" : column ? "zoom-in" : hit.area === "axis" ? "col-resize" : "";
    const was = this.#plot.hoverItem;
    const item = box && { analysis: box.analysis, key: box.key, start: box.start };
    const wasColumn = this.#hoverColumn;
    if (wasColumn !== column && !(wasColumn && column && wasColumn.analysis === column.analysis && wasColumn.start === column.start)) {
      this.#hoverColumn = column;
      this.#placeWash();
    }
    if (!sameItem(was, item)) {
      this.#plot.hoverItem = item;
      this.#placeBoxWash();
    }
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
    if (p && !this.#drag) this.#hover(p.x, p.y);
    this.#placeWash();
    this.#placeBoxWash();
  }

  /** The wash over the item under the pointer, where the plot drew its box last. */
  #placeBoxWash(): void {
    const el = this.#boxWash;
    const item = this.#plot.hoverItem;
    const b = item && this.#plot.boxOf(item);
    if (!b) {
      if (!el.hidden) el.hidden = true;
      return;
    }
    if (el.hidden) el.hidden = false;
    const at = `${b.x0} ${b.y0} ${b.x1 - b.x0} ${b.y1 - b.y0}`;
    if (at === this.#boxWashAt) return;
    this.#boxWashAt = at;
    Object.assign(el.style, { transform: `translate(${b.x0}px, ${b.y0}px)`, width: `${b.x1 - b.x0}px`, height: `${b.y1 - b.y0}px` });
  }

  /** The wash over `#hoverColumn`, across its track, where the plot draws them now. */
  #placeWash(): void {
    const el = this.#columnWash;
    const c = this.#hoverColumn;
    const l = this.#plot.layout;
    const track = c && l?.decoded.find((r) => r.analysis === c.analysis);
    const x0 = c && l ? Math.max(l.plotLeft, this.#plot.xAt(c.start)) : 0;
    const x1 = c && l ? Math.min(l.plotRight, this.#plot.xAt(c.end)) : 0;
    if (!track || x1 <= x0) {
      if (!el.hidden) el.hidden = true;
      return;
    }
    if (el.hidden) el.hidden = false;
    const at = `translate(${x0}px, ${track.top}px) scaleX(${Math.max(1, x1 - x0)})`;
    if (at !== this.#washAt) el.style.transform = this.#washAt = at;
    if (track.height !== this.#washHeight) el.style.height = `${(this.#washHeight = track.height)}px`;
  }

  /**
   * Enter on the plot: with a decode, selects the decoded item under cursor A, highest first,
   * placing A at the view's middle where none is, and opens the panel, whose previous and next go
   * on from it; where a track counts its items there, zooms in on them first (`#zoomTo`). Without
   * one, places cursor A, then B, at the view's middle.
   */
  async #enter(): Promise<void> {
    const middle = Math.round((this.#plot.view.start + this.#plot.view.end) / 2);
    const tracks = this.#plot.layout?.decoded ?? [];
    if (tracks.length === 0) {
      this.#placeCursorAt(middle);
      return;
    }
    if (this.#plot.cursors.a === null) this.#placeCursorAt(middle);
    const a = this.#plot.cursors.a!;
    let box = this.#plot.boxOver(a);
    if (!box) {
      const x = this.#plot.xAt(a);
      const counted = tracks.map((t) => ({ k: t.analysis, column: this.#countedAt(t.analysis, x) })).find((t) => t.column);
      if (counted?.column) {
        await this.#zoomTo(counted.k, counted.column);
        box = this.#plot.boxOver(a);
      }
    }
    if (box) this.#selectItem(box);
    else this.#say("No decoded item at cursor A");
  }

  /** Shift+Enter on the plot: places cursor B at the view's middle, or A where none is placed. */
  #placeB(): void {
    const middle = Math.round((this.#plot.view.start + this.#plot.view.end) / 2);
    if (this.#plot.cursors.a !== null) this.#nextCursor = "b";
    this.#placeCursorAt(middle);
  }

  /** The column track `k` counts items in at `x`, in the plot, as a crowded track draws them. */
  #countedAt(k: number, x: number): { start: number; end: number } | null {
    const l = this.#plot.layout;
    if (!l || x < l.plotLeft || x > l.plotRight) return null;
    return countedAt(this.#plot.trackAnswers[k] ?? null, x, (t) => this.#plot.xAt(t));
  }

  /**
   * Zooms in on the items track `k` counts in `column`: to the window in which the decode draws
   * them apart, as boxes, and again where its answer there still counts them, `CITE_ROUNDS` at
   * most. A move of the reader's in the meantime ends it.
   */
  async #zoomTo(k: number, column: { start: number; end: number }): Promise<void> {
    const decode = this.#decode;
    const at = (column.start + column.end) / 2;
    for (let round = 0; round < CITE_ROUNDS; round++) {
      const shown = this.#shownForCite();
      if (!decode || !shown) return;
      const to = await decode.apart(k, at, shown);
      const now = this.#plot.target;
      if (!to || this.#decode !== decode || now.start !== shown.start || now.end !== shown.end) return;
      const eased = this.#clamped({ start: to[0], end: to[1] });
      if (eased.start === now.start && eased.end === now.end) return;
      if (reducedMotion()) this.#plot.view = eased;
      else this.#plot.easeTo(eased, EASE_MS);
      this.#viewChanged();
      const went = { ...this.#plot.target };
      await this.#plot.whenSettled();
      const after = this.#plot.target;
      if (after.start !== went.start || after.end !== went.end) return;
      if (!this.#countedAt(k, this.#plot.xAt(at))) return;
    }
  }

  /** Zooms to the selected item, eased there as a zoom step is: its span with a quarter of its
   * length either side, so its label has most of the plot's width. An item with no length keeps
   * the window's span, about its start. */
  #frameSelected(): void {
    const s = this.#selectedItem;
    if (s) this.#frame(s.start, s.end);
  }

  /** Zooms to ticks [start, end], eased there as a zoom step is, as `#frameSelected` does an
   * item's: a double click on an item's box. */
  #frame(start: number, end: number): void {
    const now = this.#plot.target;
    const length = end - start;
    const span = length > 0 ? Math.max(this.#plot.minSpan, length * 1.5) : now.end - now.start;
    const mid = (start + end) / 2;
    const to = this.#clamped({ start: mid - span / 2, end: mid + span / 2 });
    if (reducedMotion()) this.#plot.view = to;
    else this.#plot.easeTo(to, EASE_MS);
    this.#viewChanged();
  }

  /** A cursor snaps to the nearest edge of the clicked row within a few pixels, else to a tick. */
  #placeCursor(x: number, row: number, tap: boolean): void {
    this.#placeCursorAt(this.#snapped(x, row), tap);
  }

  /** The tick at `x`, or the nearest edge of row `row` within a few pixels of it. */
  #snapped(x: number, row: number): number {
    let tick = Math.round(this.#plot.tickAt(x));
    const tile = this.#plot.tracks[row]?.tile;
    if (tile?.kind === "edges") {
      const t = tile.data.ticks;
      const i = lowerBound(t, this.#plot.tickAt(x));
      let best = -1;
      for (const j of [i - 1, i]) {
        if (j >= 0 && j < t.length && (best < 0 || Math.abs(t[j] - this.#plot.tickAt(x)) < Math.abs(t[best] - this.#plot.tickAt(x)))) best = j;
      }
      if (best >= 0 && Math.abs(this.#plot.xAt(t[best]) - x) <= SNAP_PX) tick = t[best];
    }
    return tick;
  }

  /** Removes both cursors and the selection. */
  #clearMarks(): void {
    this.#setCursors(null, null);
    this.#plot.selection = null;
    this.#nextCursor = "a";
    this.#plot.invalidate();
    void this.#readout.render();
    this.#panel.marksChanged();
  }

  /** Places cursor A, or B after it, at `tick`; A by a tap where `tap`, so its readout says the
   * next tap places B. */
  #placeCursorAt(tick: number, tap = false): void {
    if (this.#nextCursor === "a") {
      this.#setCursors(tick, null);
      this.#nextCursor = "b";
      this.#readout.tapped = tap;
    } else {
      this.#setCursors(this.#plot.cursors.a, tick);
      this.#nextCursor = "a";
    }
    this.#plot.invalidate();
    void this.#readout.render();
  }

  /** Moves the cursors, and tells the page with `tickwave-cursor` when they change: each cursor's
   * tick, and its time at the recording's resolution; null where one is not placed. */
  #setCursors(a: number | null, b: number | null): void {
    const was = this.#plot.cursors;
    this.#plot.cursors = { a, b };
    if (was.a === a && was.b === b) return;
    this.#panel.marksChanged();
    const info = this.#loaded?.info;
    // A cursor is tied to no channel: it reads at the finest source's tick.
    const time = (t: number | null) => (t === null || !info ? null : formatInterval(t, info.timebase, readingStep(info)));
    this.emit("tickwave-cursor", { a, b, aTime: time(a), bTime: time(b) });
  }

  #selected(): void {
    const s = this.#plot.selection;
    if (!s) return;
    const start = Math.round(Math.min(s.start, s.end));
    const end = Math.round(Math.max(s.start, s.end));
    this.#plot.selection = end > start ? { start, end } : null;
    this.#plot.invalidate();
    void this.#readout.render(true);
    this.#panel.marksChanged();
  }

  // Stepping through one kind ----------------------------------------------------------------------

  #ofKind(): Annotation[] {
    const l = this.#loaded;
    const kind = this.#kind.value;
    if (!l || !kind || kind === ITEM_KIND) return [];
    return ofKind(this.#annotationsOf(l), kind);
  }

  /**
   * The kind dropdown: the annotations' kinds, in sidecar order, the first the default; and while
   * an item is selected, its kind, last, which ‹ and › then step through, as `toItem` has it shown.
   * The stepper shows while it has a kind, held as wide as the widest it can show.
   */
  #renderKinds(toItem = false): void {
    const l = this.#loaded;
    if (!l) return;
    const kinds = [...new Set(this.#annotationsOf(l).list.map((a) => a.kind).filter((k): k is string => k !== null))];
    const item = this.#selectedFull;
    const options: [string, string][] = [...kinds.map((k) => [k, k] as [string, string]), ...(item ? [[ITEM_KIND, item.kind] as [string, string]] : [])];
    this.#steps.hidden = options.length === 0;
    const was = this.#kind.value;
    if (JSON.stringify(options) !== JSON.stringify([...this.#kind.options].map((o) => [o.value, o.text]))) {
      this.#kind.replaceChildren(...options.map(([v, words]) => new Option(words, v)));
    }
    const annotation = kinds.includes(this.#annotationKind) ? this.#annotationKind : (kinds[0] ?? "");
    this.#kind.value = item && (toItem || was === ITEM_KIND) ? ITEM_KIND : annotation;
    if (this.#kind.value !== was) this.#stepIndex = this.#kind.value === ITEM_KIND ? -1 : this.#namedSelection(this.#ofKind());
    this.#holdKindWidth(kinds);
    this.#renderSteps();
  }

  /** The kind dropdown as wide as the widest of `kinds` and every analysis's kinds, so it holds
   * its width as it moves between them. Measured where the stepper is laid out. */
  #holdKindWidth(kinds: readonly string[]): void {
    const all = [...new Set([...kinds, ...(this.#decode?.analyses?.analyses ?? []).flatMap((a) => a.kinds)])];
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
      const s = this.#selectedFull;
      // Where the window's items hold no other of its kind, the step looks past the window, if the
      // decode's tally of the whole recording says its row has one there.
      const can = (w: "previous" | "next") => !!s && (s[w] !== null || (s.beyond[w] && !this.#seekedNone.has(w)));
      this.#enable(prev, can("previous"));
      this.#enable(next, can("next"));
      return;
    }
    const list = this.#ofKind();
    // An alias's state changing redraws the steps as a pass goes: a live region set to the same
    // words says them again.
    const said = `${this.#stepIndex >= 0 ? formatCount(this.#stepIndex + 1) : "\u2013"} of ${formatCount(list.length)}`;
    if (count.textContent !== said) count.textContent = said;
    // A bundled sidecar read a range at a time may hold more of the kind: the count says so.
    count.classList.toggle("partial", this.#loaded?.annotations.partial === true);
    this.#enable(prev, list.length > 0 && this.#stepIndex !== 0);
    this.#enable(next, list.length > 0 && this.#stepIndex !== list.length - 1);
  }

  /** A step button enabled or not; one disabled with the focus on it gives the focus to the kind
   * dropdown beside it, rather than to the page. */
  #enable(b: HTMLButtonElement, on: boolean): void {
    if (b.disabled === !on) return;
    const had = (this.root as ShadowRoot).activeElement === b;
    b.disabled = !on;
    if (had && !on) this.#kind.focus({ preventScroll: true });
  }

  /** ‹ or ›: the annotation before or after, or the selected item's previous or next of its kind. */
  #stepBy(by: number): void {
    if (this.#kind.value === ITEM_KIND) void this.#stepItem(by < 0 ? "previous" : "next");
    else this.#step(by);
  }

  /** The selected item's previous or next of its kind: among the window's items, else looked for
   * past the window (`#seek`). Where that finds none, the step is disabled for this item. */
  async #stepItem(which: "previous" | "next"): Promise<void> {
    const s = this.#selectedFull;
    if (!s) return;
    const at = s[which];
    if (at) {
      await this.#select(at, true);
      return;
    }
    if (!s.beyond[which] || this.#seekedNone.has(which)) return;
    const found = await this.#seek(which);
    if (found || this.#selectedFull?.citation !== s.citation) return;
    this.#seekedNone.add(which);
    this.#renderSteps();
  }

  /** The place in `list` of the annotation that names the selected decoded item, else -1. */
  #namedSelection(list: readonly Annotation[]): number {
    const sel = this.#selectedItem;
    return sel ? list.findIndex((a) => a.ref === sel.citation || (a.start === sel.start && a.end === sel.end)) : -1;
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
    if (list.length === 0) return;
    let i = this.#stepIndex;
    if (i < 0) {
      // From no position, next goes to the first that starts in the view or after it, previous to
      // the last that starts in it or before it: from the whole recording, the first and the last.
      const { start, end } = this.#plot.view;
      const from = list.findIndex((a) => a.start >= start);
      const before = list.findLastIndex((a) => a.start < end);
      i = by > 0 ? (from < 0 ? list.length - 1 : from) : Math.max(0, before);
    } else i += by;
    i = Math.max(0, Math.min(list.length - 1, i));
    void this.show(list[i].id);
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
