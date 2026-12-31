// The stylesheets of <tickwave-view>: its own rules, with those of the parts it is made of.

import { readingCss, SCALE_CSS } from "./base.ts";
import { UNDER_CSS } from "./card-shelf.ts";
import { CAPTURE_CSS } from "./capture.ts";
import { CORNER_CSS } from "./corner.ts";
import { DECODERS_CSS } from "./decoders.ts";
import { DIALOG_CSS } from "./dialog.ts";
import { DECODING_CSS } from "./decoding.ts";
import { ENDS_CSS } from "./trim-ends.ts";
import { FILE_FORM_CSS } from "./file-form.ts";
import { FINGER_CSS } from "./finger.ts";
import { FOLDS_CSS } from "./folds.ts";
import { KEYS_CSS } from "./keys-list.ts";
import { LEVELS_FORM_CSS } from "./levels-form.ts";
import { LAY_OFFER_CSS } from "./lay-offer.ts";
import { LAYS_LINE_CSS } from "./lays-line.ts";
import { LAYS_ROWS_CSS } from "./lays-rows.ts";
import { SHEET_CSS } from "./sheet.ts";
import { OVER_CSS } from "./over.ts";
import { ROW_HANDLES_CSS } from "./row-handles.ts";
import { ROWS_CSS } from "./rows-list.ts";
import { SHELF_CSS } from "./shelf.ts";
import { MENU_CSS } from "./menu.ts";
import { SUMMARY_CSS } from "./summary-style.ts";
import { PERSISTENCE_CSS } from "./persistence.ts";
import { STRIP_CSS } from "./strip.ts";
import { CHANNEL_FORM_CSS } from "./channel-form.ts";
import { KEPT_CSS } from "./kept-head.ts";
import { GRIP_PX } from "./shaping.ts";

/** What `+ Row` takes under the rows, its margins with it. */
export const ADD_ROW = 40;

/** Every view's. */
export const CSS = `
/* The view keeps its shelf in place itself as a track comes in above it (readerChange in
   decoding.ts): the browser's scroll anchoring, choosing a node inside it, would make up for the
   same move again. */
/* A page's own header covers the window's top. */
:host, .viewer { scroll-margin-top: var(--tickwave-toolbar-top, 0px); }
:host { display: flex; flex-direction: column; overflow-anchor: none; }
.box { background: var(--surface, Canvas); border: 1px solid var(--hair, GrayText); border-radius: 10px; }
${SUMMARY_CSS}.viewer { display: flex; flex-direction: column; flex: 1 1 auto; min-height: 0; box-sizing: border-box;
  border-top: 0; border-radius: 0 0 10px 10px; }
.viewer.rises { animation: rise .16s ease-out; }
@media (prefers-reduced-motion: reduce) { .viewer.rises { animation: none; } }
.stage { display: flex; flex-direction: column; flex: 1 1 auto; min-height: 0; background: inherit; }
/* The rows scroll in it where the view's height doesn't hold them; elsewhere the page scrolls. */
.scroll { display: flex; flex-direction: column; flex: 1 1 auto; min-height: 0; }
.scroll.capped { overflow: hidden auto; min-height: 140px; scrollbar-width: thin; scroll-padding-top: var(--strip, 0px); }
/* How many rows lie under what is in sight, over the foot of them. */
.further { position: relative; flex: none; height: 0; z-index: 2; }
/* It stands over a row's figures, which a finger holds on to read. */
.further.read { visibility: hidden; }
.further button { position: absolute; right: 10px; bottom: 8px; min-height: 28px; padding: 0 12px; border: 1px solid var(--rule, GrayText); border-radius: 14px;
  background: var(--raised, Canvas); color: var(--ink, CanvasText); font: inherit; font-size: 13px; cursor: pointer; }
.further button:hover { background: linear-gradient(var(--wash, transparent) 0 0) var(--raised, Canvas); }
.plot { position: relative; flex: 1 0 auto; touch-action: pan-y; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; cursor: crosshair; }
.plot.persisting { flex-shrink: 1; min-height: 0; }
${KEPT_CSS}.plot:focus-visible { outline-offset: -2px; border-radius: 4px; }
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
/* Set as text, so the line it ends grows no taller; the padding widens what a finger can hit. */
.readout .clear { margin: -6px -4px -6px auto; padding: 6px 4px; border: 0; background: none; font: inherit;
  color: var(--ink, CanvasText); text-decoration: underline; text-underline-offset: .2em; cursor: pointer; }
.readout .clear:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; border-radius: 4px; }
.hint { display: flex; align-items: center; justify-content: center;
  position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); pointer-events: none;
  width: max-content; max-width: calc(100% - 24px); box-sizing: border-box; text-align: center;
  padding: 6px 12px; border-radius: 6px; background: var(--ink, CanvasText); color: var(--page, Canvas);
  font-size: 13px; opacity: 0; transition: opacity .15s; }
.hint.shown { opacity: 1; }
.hint button { flex: none; margin: -3px -6px -3px 10px; color: inherit; border-color: currentColor; pointer-events: auto; }
.hint:not(.shown) button { visibility: hidden; }
@media (prefers-reduced-motion: reduce) { .hint { transition: none; } }
/* What a print has in place of all of it (view.ts's #toPaper), whole on one sheet. */
.paper { display: none; }
@media print {
  :host { print-color-adjust: exact; -webkit-print-color-adjust: exact; }
  .summary .actions { display: none; }
  .viewer:has(> .paper) { background: none; overflow: hidden; }
  .viewer:has(> .paper) > :not(.paper) { display: none; }
  .paper { display: block; break-inside: avoid; }
  canvas.paper, .paper > canvas { width: 100%; height: auto; max-height: 90vh; object-fit: contain; object-position: left top; }
  /* The rest is for the words over it. */
  .paper > canvas { max-height: 84vh; }
}
${readingCss(".reading")}
.reading { z-index: 3; }
/* Over a finger it stands over whatever is there, the plot's own box or not. */
.reading.held { position: fixed; }
${ROWS_CSS}.reading .more { color: var(--ink-2, GrayText); }
.reading.noted > div { white-space: pre-line; overflow-wrap: anywhere; max-width: 44ch; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 6; overflow: hidden; }
${SCALE_CSS}
/* Over the names, which reach under it. */
.scale { left: auto; z-index: 1; }
.scale.fitted, .scale.bare { pointer-events: none; }
.scale.line { touch-action: pan-y; cursor: pointer; }
${DECODING_CSS}/* The Annotations button's list, over the page under the button, so it moves nothing. */
.files { position: absolute; z-index: 3; top: calc(100% + 4px); right: 0; display: grid; width: max-content;
  max-width: min(32em, 90vw); padding: 4px; box-sizing: border-box; background: var(--raised, Canvas);
  border: 1px solid var(--hair, GrayText); border-radius: 6px; font-size: 13px; }
.files a { padding: 3px 8px; border-radius: 4px; color: var(--ink, CanvasText); text-decoration: none; overflow-wrap: anywhere; }
.files a:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.files a:focus-visible { outline-offset: -2px; }
.files:focus { outline: none; }
.files .note { margin: 4px 8px; font-size: 12px; color: var(--ink-2, GrayText); }
${MENU_CSS}
${OVER_CSS}${UNDER_CSS}${FOLDS_CSS}
${PERSISTENCE_CSS}${FINGER_CSS}`;

/** What the full tools add. */
export const TOOLS_CSS = `
/* Under the last row's name, in ${ADD_ROW} px. */
.add-row { flex: none; align-self: start; display: flex; align-items: center; gap: 6px; box-sizing: border-box; height: ${ADD_ROW - 8}px; margin: 4px 0 4px 12px; padding: 0 10px 0 7px;
  border: 1px solid var(--rule, GrayText); border-radius: 6px; background: none; color: var(--ink, CanvasText); font: inherit; font-size: 13px; cursor: pointer; }
.add-row:hover { background: var(--wash, transparent); }
@media (pointer: coarse) { .add-row { margin-block: 0; } }
@media print { .add-row { display: none; } }
${LAYS_LINE_CSS}${LAYS_ROWS_CSS}${LAY_OFFER_CSS}${ROW_HANDLES_CSS}.grip { position: absolute; left: 4px; width: ${GRIP_PX}px; cursor: grab; touch-action: none; border-radius: 4px; }
/* Three dots a row, in the middle of it, so each row's grip stands apart from the next. */
.grip::after { content: ""; position: absolute; left: 0; right: 0; top: 50%; height: 16px; margin-top: -8px;
  background: radial-gradient(circle, var(--ink-2, GrayText) 1.2px, transparent 1.5px) center / 6px 6px repeat-y; }
.grip:hover, .grip.dragging { background-color: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.grip.dragging { cursor: grabbing; }
.grip:focus-visible { outline-offset: -2px; }
/* A recording's alignment beside the pointer while its grip is dragged. */
.align-says { position: absolute; z-index: 3; pointer-events: none; white-space: nowrap; padding: 2px 6px; border-radius: 4px;
  font: 12px/16px var(--font-figures, inherit); font-variant-numeric: tabular-nums; color: var(--ink, CanvasText);
  background: var(--raised, Canvas); border: 1px solid var(--hair, GrayText); }
/* A trim handle lies outside what its channel keeps, so a press on the data is the plot's. */
.held-at { position: absolute; width: 0; pointer-events: none; border-left: 1.5px dashed var(--ink, CanvasText); translate: -50%; }
.held-at::after { content: ""; position: absolute; left: -5.25px; top: calc(var(--band) - 4.5px); width: 9px; height: 9px; border-radius: 50%; background: var(--ink, CanvasText); }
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
${STRIP_CSS}${ENDS_CSS}${CAPTURE_CSS}${CORNER_CSS}${SHELF_CSS}
${DIALOG_CSS}${FILE_FORM_CSS}${KEYS_CSS}${SHEET_CSS}${DECODERS_CSS}${CHANNEL_FORM_CSS}${LEVELS_FORM_CSS}`;
