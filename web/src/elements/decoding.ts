// A view's decoding: the decode bound over its recording's `[[decode]]` tables, the recipe and the
// reader's changes, the aliases among its annotations and what a reference asks of them, the item
// selected and the seek past the window, the panel's place, the decoded tracks' names' controls,
// and the washes over what the pointer is on. It asks the view for what label.ts, readout.ts and
// shaping.ts ask; the view's stepper asks it for the item selected.

import { citesItem, fromCore, indexAnnotations, namedIndex, type Annotation, type Resolved } from "../annotations.ts";
import { reducedMotion } from "../face.ts";
import { EASE_MS, type Plot } from "../render/plot.ts";
import { isAbort, named } from "../source.ts";
import { DRAG_PX, type Loaded } from "./base.ts";
import { CITE_ROUNDS, decodeTarget, ViewDecode, type DecodeTarget, type Shown } from "../decode/tracks.ts";
import { sameKey, countedAt, stoppedAt, LANE_PX, NAME_LEFT, NOTHING_DECODED, type Box, type Picked } from "../render/decoded.ts";
import type { AliasAnnotation, AliasState, Analyses, AnalysisInfo, ItemAt, ListPage, RecordLine, Selected, Shape } from "../decode/protocol.ts";
import { Seek } from "../decode/seek.ts";
import { isMergePreview } from "../merge-preview.ts";
import { BESIDE_LINES, PANEL_ROW, type DecodePanel } from "./panel.ts";
import type { DecoderDialog } from "./decoders.ts";
import { el, scroller } from "./dom.ts";
import { Menu } from "./menu.ts";
import type { DecoderState, SelectedItem } from "./view.ts";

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

/** What the plot says when a tap opens the panel under the screen's foot. */
const DETAILS_BELOW = "The item's details are below";

/** The view's width at which the panel opens beside the plot, where the page sets no
 * `--tickwave-panel-beside`. */
const BESIDE_AT = "1200px";
/** Why nothing is selected where a decoder change, or a change of the moves the recording is read
 * with, left the selected item undecoded. */
const GONE = "The change leaves no such item here.";

/** The view's CSS for what the decoding draws over and beside the plot. */
export const DECODING_CSS = `.column-wash { position: absolute; left: 0; top: 0; width: 1px; pointer-events: none; transform-origin: 0 0; will-change: transform; background: var(--wash, color-mix(in srgb, var(--ink, CanvasText) 12%, transparent)); }
.box-wash { position: absolute; left: 0; top: 0; pointer-events: none; background: var(--wash, color-mix(in srgb, var(--ink, CanvasText) 12%, transparent)); }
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
/* Under the toolbar: the record line and the plot, as one column with the stage's; where the view
   is wide enough, the panel beside them in a column of its own and the readout under the plot. */
.split, .main { display: contents; }
.viewer.beside .split { display: grid; grid-template-columns: minmax(0, 1fr) var(--panel-width, 400px); align-items: start;
  flex: 1 1 auto; min-height: 0; }
.viewer.beside .main { display: flex; flex-direction: column; min-width: 0; align-self: stretch; }
.viewer.beside .panel { position: sticky; top: var(--panel-top, 0px); margin: 6px 10px 0 4px; }
/* Why the decode record doesn't give every analysis, and the passes' progress: one line, its
   figures tabular so a count going up moves nothing. */
.record-line { padding: 0 14px 4px; font-size: 12px; color: var(--ink-2, GrayText); font-variant-numeric: tabular-nums;
  white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
`;

/** What the decoding needs of the view it decodes for. */
export interface DecodingHost {
  /** The view itself, which the panel's place and the page's scroll are measured by. */
  readonly element: HTMLElement;
  readonly root: ShadowRoot;
  readonly plot: Plot;
  readonly plotBox: HTMLElement;
  readonly viewer: HTMLElement;
  readonly panel: DecodePanel;
  readonly dialog: DecoderDialog;
  loaded(): Loaded | null;
  /** The same, while it is the recording the attributes name. */
  current(): Loaded | null;
  /** The channels the view shows moved or trimmed, which the decode reads so too. */
  shape(): Shape;
  open(): boolean;
  /** The column a crowded track counts under the pointer, its analysis and ticks, if any. */
  hoverColumn(): { readonly analysis: number; readonly start: number; readonly end: number } | null;
  layout(force: boolean): void;
  /** The view's size measured again, after the panel moves. */
  sized(): void;
  viewChanged(): void;
  /** `w` kept inside the recording, as the view's own moves keep it. */
  clamped(w: { start: number; end: number }): { start: number; end: number };
  /** A span about `start` to `end`, as `show` opens an annotation. */
  around(start: number, end: number | null, length: number): { start: number; end: number };
  setWindow(start: number, end: number): void;
  settled(): Promise<void>;
  placeCursorAt(tick: number): void;
  /** The readout measures its room again, after the panel moves. */
  forgetReadoutRoom(): void;
  /** The analyses were bound again, by a change or by the worker's word that they changed. */
  decodersChanged(): void;
  /** The stepper's kinds and steps drawn again. */
  renderKinds(): void;
  renderSteps(): void;
  /** An item was selected: the stepper goes on from it. */
  picked(): void;
  say(text: string): void;
  emit(name: string, detail: unknown): void;
  fail(e: unknown): void;
  /** A problem `fail` told of has gone. */
  recovered(message: string): void;
}

/** `v` as JSON with each object's keys in order, so tables that hold the same read the same. */
function ordered(v: unknown): string {
  return JSON.stringify(v, (_, x: unknown) =>
    x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) : x,
  );
}

/** What selecting `s` shows the reader, as JSON: all of it but `frameEnd` and `provisional`. */
function shownOf(s: Selected): string {
  return ordered({ ...s, frameEnd: 0, provisional: false });
}

/** A look past the window for an item (`#seek`). */
interface Look {
  readonly which: "previous" | "next";
  /** The window it began from. */
  readonly from: { readonly start: number; readonly end: number };
  /** Whether it goes on: the view stands where it last put it, with the same item selected. */
  on(): boolean;
}

export class Decoding {
  readonly #host: DecodingHost;
  readonly #root: ShadowRoot;
  readonly #plot: Plot;
  readonly #plotBox: HTMLElement;
  readonly #viewer: HTMLElement;
  readonly #panel: DecodePanel;
  /** The decoder dialog: adding a decoder, and an analysis's ports and settings. */
  readonly #dialog: DecoderDialog;
  /** The wash over the host's `hoverColumn`, across its track: an element over the plot, so a
   * column change draws no plot. A pixel wide, placed and stretched by its transform alone, so
   * moving it lays nothing out and paints nothing. */
  readonly #columnWash: HTMLElement;
  /** Its transform and height as last written. */
  #washAt = "";
  #washHeight = -1;
  /** The wash over the box under the pointer, an element over the plot as the column's is, so
   * moving onto a box draws no plot. */
  readonly #boxWash: HTMLElement;
  /** Its place and size as last written. */
  #boxWashAt = "";
  /** The item under the pointer, which it lies over. */
  #hoverItem: Picked | null = null;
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
  /** The item selected on a track. */
  #selectedItem: SelectedItem | null = null;
  /** The selected item in full, as the panel shows it: what the stepper steps from. */
  #selectedFull: Selected | null = null;
  /** The steps the stepper looked past the window for and found nothing, for the item selected. */
  #seekedNone = new Set<"previous" | "next">();
  /** The look past the window under way (`#seek`). */
  #look: Look | null = null;
  /** Whether the panel stands beside the plot; and the page's `--tickwave-panel-beside` as last
   * read, with the view's width it gives in pixels, null for never. */
  #beside = false;
  /** The item a select opens the panel for, which the plot keeps whole as the panel moves beside. */
  #opening: { readonly start: number; readonly frameEnd: number } | null = null;
  #besideSaid = "";
  #besidePx: number | null = null;
  #selectSeq = 0;
  /** A citation `selectedItem` was set to before the decode bound, applied once it has. */
  #pendingCite: string | null = null;
  /** The id of the analysis each track drew, by its place, as last laid out. */
  #trackIds: readonly string[] = [];
  /** Tables `recipe` was set to before the decode bound, taken once it has. */
  #pendingRecipe: string | null = null;
  /** The sidecar's annotations with the decode's aliases at their places, by what they came from. */
  #merged: { readonly from: Resolved; readonly aliases: readonly AliasAnnotation[]; readonly out: Resolved } | null = null;
  /** How many of the references' asks for an alias's state (`ALIAS`) are out. */
  #asked = 0;
  /** The reader's changes under way. */
  readonly #changing = new Set<Promise<void>>();
  /** What a reference has asked to hear of alias changes (`WATCH`). */
  readonly #watchers = new Set<() => void>();
  /** Each decoded track's controls over its name, by its analysis's id, and the top they're at. */
  readonly #trackNames = new Map<string, { box: HTMLElement; grip: HTMLButtonElement; name: HTMLButtonElement; more: Menu; top: number }>();
  readonly #recordLine: HTMLElement;
  /** Why each analysis left out of the decode was, as last said. */
  #leftOut: readonly string[] = [];
  /** The shape the decode reads the recording with, as bound or last given, as JSON. */
  #shapeKey = "[]";

  constructor(host: DecodingHost) {
    this.#host = host;
    this.#root = host.root;
    this.#plot = host.plot;
    this.#plotBox = host.plotBox;
    this.#viewer = host.viewer;
    this.#panel = host.panel;
    this.#dialog = host.dialog;
    this.#columnWash = this.#root.querySelector(".column-wash")!;
    this.#boxWash = this.#root.querySelector(".box-wash")!;
    this.#recordLine = this.#root.querySelector(".record-line")!;
    this.#plot.trackSource = {
      need: (w, width, columns, bit) => this.#decode?.ask(w, width, columns, bit),
      prune: (drawn) => {
        const d = this.#decode;
        if (!d) return { kept: null };
        return d.prune(drawn) ? { kept: d.kept, paint: d.paint } : { kept: d.kept };
      },
      // The tracks for the window, no alias's item still deriving from a record's checkpoint, and
      // each reference told where its alias stands, which describes it.
      settled: () => this.#asked === 0 && (this.#decode?.settled(this.#plot.view) ?? true) && !(this.#decode?.aliases?.annotations ?? []).some((a) => a.deriving),
    };
  }

  /** The decode bound, if any. */
  get decode(): ViewDecode | null {
    return this.#decode;
  }

  /** The item selected in full, as the panel shows it, if any. */
  get selectedFull(): Selected | null {
    return this.#selectedFull;
  }

  /** Whether the stepper's ‹ or › can step from the item selected. */
  canStep(which: "previous" | "next"): boolean {
    const s = this.#selectedFull;
    // Where the window's items hold no other of its kind, the step looks past the window, if the
    // decode's tally of the whole recording says its row has one there.
    return !!s && (s[which] !== null || (s.beyond[which] && !this.#seekedNone.has(which)));
  }

  /**
   * The recording's decode, bound once its sidecar's `[[decode]]` tables are known, and again for
   * another recording or other tables. Until it binds, the plot holds its layout, so its first
   * frame lays every track out with its rows. Tables that are the decode's own as the reader has
   * them, as an editor writes a reader's change back into the sidecar, bind nothing: the decode
   * goes on, its passes, selection and panel as they are. Nor do the tables of a change the reader
   * has made another since: the view can read the text written for one after the next is made.
   * Off the page nothing binds; back on it, a decode closed meanwhile is bound again.
   */
  decodeFor(l: Loaded): void {
    if (!this.#host.element.isConnected) return;
    const d = l.annotations.decode;
    // No tables decode nothing, unless a decode of none was asked for, or a recipe waits for one.
    const none = d.analyses.length === 0 && this.#bareFor !== l.src.href && this.#pendingRecipe === null;
    // The aliases without their places, which move as more of a bundled sidecar is read and bind
    // nothing: the lane takes them from the annotations as read (`annotationsOf`). With them, the
    // generators' names, which the session holds for an analysis a reader adds.
    const aliasesAndGenerators = `${JSON.stringify(d.pending.map((w) => w.alias))}\n${JSON.stringify(d.generators)}`;
    const key = none ? "" : `${l.src.href}\n${JSON.stringify(d.analyses)}\n${aliasesAndGenerators}`;
    const at = `${l.src.href}\n${aliasesAndGenerators}`;
    const had = this.#decode;
    let same = key === this.#decodeKey;
    const own = had?.analyses;
    if (!same && key !== "" && at === this.#decodeAt && own) {
      const tables = ordered(d.analyses);
      const k = this.#recipes.indexOf(tables);
      same = k >= 0 || tables === ordered(own.tables);
      if (same) this.#recipes.splice(0, k + 1);
    }
    this.#decodeKey = key;
    if (same && !had?.closed) return;
    this.#decodeAt = at;
    this.#recipes = [];
    const target = key ? decodeTarget(l.src) : null;
    if (same && target && own) {
      if (ordered(own.tables) !== ordered(d.analyses)) this.#pendingRecipe ??= own.recipe;
      this.#bind(l, target, true);
      return;
    }
    had?.close();
    this.#clear(l);
    // A panel the reader opened before there was anything to decode stays, on its tab.
    if (had) this.#panel.reset();
    this.#plot.decodeHeld = target !== null;
    if (target) this.#bind(l, target, false);
  }

  /** Nothing decoded over `l`. */
  #clear(l: Loaded): void {
    this.#decode = null;
    this.#sayLeftOut([]);
    this.#plot.decoded = NOTHING_DECODED;
    this.#trackIds = [];
    this.hover(null);
    this.selectItem(null);
    this.#showRecordLine(null, true);
    this.#merged = null;
    this.#plot.annotate(l.annotations);
  }

  /** Binds `l`'s analyses. `again` where the view shows what a decode of them that is closed held:
   * its tracks, its item selected and its panel stay, and go over to this one. */
  #bind(l: Loaded, target: DecodeTarget, again: boolean): void {
    const d = l.annotations.decode;
    const plot = this.#plot;
    const shape = this.#host.shape();
    this.#shapeKey = JSON.stringify(shape);
    const decode = new ViewDecode(target, d.analyses, d.pending, {
      changed: () => {
        if (this.#decode !== decode) return;
        const picked = plot.selectedItem;
        if (picked && decode.answers[picked.analysis] && decode.answers[picked.analysis] !== plot.decoded.answers[picked.analysis]) void this.#refreshSelected(decode);
        plot.decoded = { ...plot.decoded, answers: decode.answers, kept: decode.kept, paint: decode.paint };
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
      decoders: (changed) => {
        if (this.#decode === decode) this.#decodersChanged(decode, changed);
      },
      aliased: () => {
        if (this.#decode === decode) this.aliased();
      },
      failed: (e, again) => {
        if (this.#decode !== decode) return;
        this.#host.fail(e);
        // The rows wait for no bind whose reads fail: its tracks join them once it lands.
        if (!again || !plot.decodeHeld) return;
        plot.decodeHeld = false;
        this.#host.layout(true);
      },
      recovered: (message) => this.#host.recovered(message),
    }, { generators: d.generators, shape });
    this.#decode = decode;
    void decode.ready.then(async (bound) => {
      if (this.#decode !== decode) return;
      if (again && bound) {
        this.#showRecordLine(decode.line);
        if (!(await this.#applyRecipe())) this.#decodersChanged(decode, true);
        if (this.#decode !== decode) return;
        this.#panel.boundAgain();
        this.aliased();
        void this.#applyCite();
        void this.#applyShape();
        if (plot.shownNames.size > 0) void this.#applyNames();
        this.#host.layout(true);
        return;
      }
      if (again) this.#clear(l);
      if (bound) {
        plot.decoded = { ...plot.decoded, specs: decode.specs, order: decode.order, answers: decode.answers };
        this.#trackIds = bound.analyses.analyses.map((a) => a.id);
        this.#showRecordLine(decode.line);
        this.#panel.tracksChanged(() => null);
      }
      plot.decodeHeld = false;
      this.#host.layout(true);
      if (bound) {
        this.#sayLeftOut(bound.analyses.leftOut);
        this.aliased();
        this.#host.emit("tickwave-decode", this.decoders);
        void this.#applyRecipe();
        void this.#applyCite();
        void this.#applyShape();
        if (plot.shownNames.size > 0) void this.#applyNames();
      }
    });
  }

  #decodersChanged(decode: ViewDecode, changed: boolean): void {
    const plot = this.#plot;
    if (changed) this.#sayLeftOut(decode.analyses?.leftOut ?? []);
    // What was drawn before a change of the analyses stands for none of them now, and a track
    // being moved was placed among analyses that may be others now.
    plot.decoded = { ...plot.decoded, kept: decode.kept, paint: decode.paint, preview: null };
    this.#tracksOf(decode, changed);
    this.placeTrackNames();
    void this.#reselect(decode);
    this.#panel.analysesChanged();
    this.#dialog.refresh();
    this.#host.renderKinds();
    this.#host.emit("tickwave-decode", this.decoders);
    this.#host.decodersChanged();
    for (const w of this.#watchers) w();
  }

  /** Says why each analysis was left out that wasn't before, and no more of each that no longer is:
   * a module loaded can have the decoder one lacked. */
  #sayLeftOut(now: readonly string[]): void {
    const was = this.#leftOut;
    this.#leftOut = now;
    for (const why of was) if (!now.includes(why)) this.#host.recovered(why);
    for (const why of now) if (!was.includes(why)) this.#host.fail(new Error(why));
  }

  /** The view's shape has settled (`ShapingHost.shapeSettled`): where it differs from the one the
   * decode reads with, it binds again in place over the recording moved and trimmed as the view
   * shows it. The panel, the dialog and the record line stay, and the selection is read again
   * (`decoders` hook, `#reselect`): an item on a moved channel goes, as its id moves with it, and
   * so does one the trims leave out. */
  shapeSettled(): void {
    void this.#applyShape();
  }

  /** The view shows its channels under other names: what the decoder dialog can add starts its
   * ports by them. */
  namesChanged(): void {
    void this.#applyNames();
  }

  async #applyNames(): Promise<void> {
    const decode = this.#decode;
    if (!decode?.bound) return;
    try {
      await decode.setNames(this.#plot.shownNames);
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.#host.fail(e);
      return;
    }
    if (this.#decode === decode) this.#dialog.refresh();
  }

  async #applyShape(): Promise<void> {
    const decode = this.#decode;
    if (!decode?.bound) return;
    const shape = this.#host.shape();
    const key = JSON.stringify(shape);
    const was = this.#shapeKey;
    if (key === was) return;
    this.#shapeKey = key;
    try {
      await decode.setShape(shape);
    } catch (e) {
      if (this.#decode !== decode || isAbort(e)) return;
      if (this.#shapeKey === key) this.#shapeKey = was;
      this.#host.fail(e);
    }
  }

  /** The tracks laid out again where the analyses changed: one added, left out or bound afresh,
   * as `recipe` can make them. The selection and the panel's analyses keep what they stood for,
   * at its place now, where it is still bound; the panel keeps its tab. */
  #tracksOf(decode: ViewDecode, changed: boolean): void {
    const plot = this.#plot;
    const specs = decode.specs;
    if (JSON.stringify([specs, decode.order]) === JSON.stringify([plot.decoded.specs, plot.decoded.order])) {
      if (changed) this.#panel.decodeChanged();
      return;
    }
    const ids = (decode.analyses?.analyses ?? []).map((a) => a.id);
    const was = this.#trackIds;
    const place = (k: number): number | null => {
      const at = ids.indexOf(was[k] ?? "");
      return at < 0 ? null : at;
    };
    plot.decoded = { ...plot.decoded, specs, order: decode.order, answers: decode.answers, kept: decode.kept, paint: decode.paint };
    this.#trackIds = ids;
    const s = plot.selectedItem;
    const at = s ? place(s.analysis) : null;
    if (s && at === null) this.selectItem(null);
    else if (s && at !== null) plot.selectedItem = { ...s, analysis: at };
    this.#panel.tracksChanged(place);
    this.#host.layout(true);
  }

  /** `l`'s annotations with the decode's aliases of decoded items among them, each at its place
   * in sidecar order: annotations like any other, for the lane, the stepper, `window=` and
   * `show()`. */
  annotationsOf(l: Loaded): Resolved {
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
  aliasNotes(): Map<string, { anchor: number; look: AliasAnnotation["look"] }> {
    const aliases = this.#decode?.aliases?.annotations ?? [];
    return new Map(aliases.map((a) => [a.annotation.id, { anchor: a.anchor, look: a.look }]));
  }

  /** An alias's state changed: the lane, the stepper and a reference listening take it in. */
  aliased(): void {
    const l = this.#host.loaded();
    if (l) {
      this.#plot.annotate(this.annotationsOf(l), this.aliasNotes());
      this.#plot.invalidate();
      this.#host.renderKinds();
      this.#host.renderSteps();
    }
    this.#dialog.refresh();
    for (const w of this.#watchers) w();
  }

  /** The view's `recipe`. */
  get recipe(): string | null {
    return this.#decode?.analyses?.recipe ?? null;
  }

  set recipe(text: string) {
    this.#pendingRecipe = String(text);
    // Over a recording with no tables and nothing decoded yet, a decode of none to take it.
    const l = this.#host.current();
    if (l && !this.#decode) this.#bareDecode(l);
    void this.#applyRecipe();
  }

  /** Another recording is asked for: the recipe and the item that waited were for the last one. */
  otherRecording(): void {
    this.#pendingRecipe = null;
    this.#pendingCite = null;
  }

  /** Binds a decode of no tables over `l`, a recording with none, where none is bound, as a recipe
   * set or a decoder added needs one: the panel stays as it was. */
  #bareDecode(l: Loaded): void {
    if (this.#decode || l.annotations.decode.analyses.length > 0) return;
    this.#bareFor = l.src.href;
    this.decodeFor(l);
  }

  /** Whether a recipe waited and was taken. */
  async #applyRecipe(): Promise<boolean> {
    const text = this.#pendingRecipe;
    const decode = this.#decode;
    if (text === null || !decode?.bound || !this.#host.current()) return false;
    this.#pendingRecipe = null;
    try {
      await decode.setRecipe(text);
      return true;
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.#host.fail(named("TickwaveRecipeError", e instanceof Error ? e.message : String(e)));
      return false;
    }
  }

  /** The view's `[ALIAS]`. */
  async alias(id: string): Promise<AliasState | null> {
    const l = this.#host.loaded();
    const decode = this.#decode;
    if (!l || !decode?.bound) return null;
    const alias = l.annotations.decode.pending.some((w) => w.alias.id === id);
    if (!alias && (l.annotations.byId.has(id) || !citesItem(id, l.annotations.decode.analyses))) return null;
    this.#asked++;
    try {
      // A decoded item cited directly: watched, as an alias with no fields of its own.
      if (!alias) await decode.watch(id);
      return await decode.aliasState(id);
    } finally {
      this.#asked--;
      // The next frame looks again at whether the view has settled, the reference described by then.
      this.#plot.invalidate();
    }
  }

  /** A reader's change, from the decoder dialog or a track's name: fires `tickwave-recipe` once
   * made. One refused changes nothing; the dialog says why of a change it sent. Nor does one of an
   * analysis gone meanwhile, as where Remove is pressed again before the first press is answered.
   * The panel keeps its place on screen: the record line takes its room at once, as the change may
   * have the record give less, and the page scrolls by what grew above the panel, a track added or
   * the line. */
  readerChange(make: (d: ViewDecode) => Promise<boolean>): Promise<void> {
    return this.#underWay(this.#readerChange(make));
  }

  /** The view's `[CHANGING]`. */
  async changing(): Promise<void> {
    await Promise.all(this.#changing);
  }

  #underWay(change: Promise<void>): Promise<void> {
    const made = change.finally(() => this.#changing.delete(made));
    this.#changing.add(made);
    return made;
  }

  async #readerChange(make: (d: ViewDecode) => Promise<boolean>): Promise<void> {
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
      if (lined !== 0) scroller(this.#host.element)?.scrollBy(0, lined);
    }
    let made: boolean;
    try {
      made = await make(decode);
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.#host.fail(e);
      return;
    } finally {
      const grew = this.#panel.el.getBoundingClientRect().top - top;
      if (grew !== 0) scroller(this.#host.element)?.scrollBy(0, grew);
    }
    if (made && this.#decode === decode && decode.analyses?.refused === null) this.#fireRecipe(decode.analyses);
  }

  /** The view's `[USE_RECORDING]`: a reader's change, from a reference's control. */
  useRecording(id: string, on: boolean): Promise<void> {
    return this.#underWay(this.#useRecording(id, on));
  }

  async #useRecording(id: string, on: boolean): Promise<void> {
    const decode = this.#decode;
    if (!decode?.bound) return;
    try {
      await decode.useRecording(id, on);
    } catch (e) {
      if (this.#decode === decode && !isAbort(e)) this.#host.fail(e);
      return;
    }
    if (this.#decode === decode && decode.analyses) this.#fireRecipe(decode.analyses);
  }

  #fireRecipe(analyses: Analyses): void {
    this.#recipes.push(ordered(analyses.tables));
    this.#host.emit("tickwave-recipe", { recipe: analyses.recipe });
  }

  /** The view's `[WATCH]`. */
  watch(f: () => void): () => void {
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

  /** The view's `decoders`. */
  get decoders(): DecoderState[] {
    return (this.#decode?.analyses?.analyses ?? []).map((a) => ({
      id: a.id,
      decoder: a.decoder,
      settings: Object.fromEntries(a.settings.map((s) => [s.name, s.value])),
      from: a.from,
      why: a.why,
    }));
  }

  /** The view's `selectedItem`. */
  get selectedItem(): SelectedItem | null {
    return this.#selectedItem;
  }

  set selectedItem(citation: string | null) {
    this.#pendingCite = citation;
    if (citation === null) this.selectItem(null);
    else void this.#applyCite();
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
      if (!isAbort(e)) this.#host.fail(e);
    }
  }

  /** The Panel button: opens the panel, or puts it away, and the page brings it into sight. With
   * nothing decoded, it says where to add a decoder. */
  togglePanel(): void {
    if (this.#panel.shown) {
      this.#panel.close();
      return;
    }
    this.#panel.open();
    this.#panel.el.scrollIntoView({ block: "nearest", behavior: reducedMotion() ? "auto" : "smooth" });
  }

  /** Why the view can't decode what it shows, beside "Add decoder…" in the menu and in the panel;
   * null where it can, or shows nothing. The decode worker reads one file, and a merge's preview is
   * in none. */
  get cannot(): { readonly menu: string; readonly panel: string } | null {
    const src = this.#host.loaded()?.src;
    if (!src || decodeTarget(src)) return null;
    return isMergePreview(src)
      ? { menu: "save the merge first", panel: "A merge decodes once it's saved. Save it, then add a decoder." }
      : { menu: "not for this recording", panel: "This page can't decode this recording." };
  }

  /** "Add decoder…": the decoder dialog on the list of what can be added, the focus going back to
   * `back` once it closes. Over a recording with nothing decoded, it binds a decode of no tables
   * first, where there is none. */
  async addDecoder(back: () => HTMLElement | null): Promise<void> {
    const l = this.#host.loaded();
    if (!l) return;
    this.#bareDecode(l);
    const decode = this.#decode;
    if (!decode || !(await decode.ready) || this.#decode !== decode) return;
    this.#dialog.openAdd(back);
  }

  /** Clears the selection, or selects the item in `box`, which stays where it is drawn: where the
   * panel it opens lies under the screen's foot, as on a phone, the plot says the details are
   * below, and the page stays where it is. */
  selectItem(box: Box | null): void {
    if (box) {
      this.#opening = { start: box.start, frameEnd: box.end };
      this.#panel.openForItem();
      this.#opening = null;
      void this.select({ analysis: box.analysis, key: box.key, start: box.start, end: null, frameEnd: box.end }, false);
      if (this.panelBelow()) this.#host.say(DETAILS_BELOW);
      return;
    }
    ++this.#selectSeq;
    this.#none(null, false);
  }

  /** The panel lies under the screen's foot. */
  panelBelow(): boolean {
    return this.#panel.el.getBoundingClientRect().top >= (window.visualViewport?.height ?? window.innerHeight);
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
      this.#host.renderKinds();
    }
    if (was || always) this.#host.emit("tickwave-item", null);
  }

  /** What a later answer can still add to the selected item, its end or what came before a window
   * decoded ahead of the pass: a read in flight, and the decode of one more asked for meanwhile,
   * which the next frame sends. */
  #readingMore = false;
  #pendingMore: ViewDecode | null = null;
  #moreFrame = 0;

  async #refreshSelected(decode: ViewDecode): Promise<void> {
    const s = this.#selectedFull;
    const picked = this.#plot.selectedItem;
    if (!s || (!s.provisional && (s.end !== null || s.cut !== null)) || !picked || s.analysis !== picked.analysis || !sameKey(s.key, picked.key)) return;
    if (this.#readingMore || this.#moreFrame) {
      this.#pendingMore = decode;
      return;
    }
    const info = decode.analyses?.analyses[s.analysis];
    if (!info) return;
    const seq = this.#selectSeq;
    this.#readingMore = true;
    try {
      const again = await decode.select(s.analysis, s.key);
      if (this.#decode !== decode || seq !== this.#selectSeq || this.#selectedFull !== s || this.#plot.selectedItem !== picked) return;
      if (again && again.citation === s.citation) {
        // An answer that shows what the last did changes nothing; its extent only frames the item.
        if (shownOf(again) === shownOf(s)) this.#selectedFull = again;
        else this.#picked(again, info, false);
      }
    } catch (e) {
      if (!isAbort(e) && this.#decode === decode && seq === this.#selectSeq) this.#host.fail(e);
    } finally {
      this.#readingMore = false;
      if (this.#pendingMore) {
        this.#moreFrame = requestAnimationFrame(() => {
          this.#moreFrame = 0;
          const pending = this.#pendingMore;
          this.#pendingMore = null;
          if (pending && pending === this.#decode) void this.#refreshSelected(pending);
        });
      }
    }
  }

  #picked(s: Selected, info: AnalysisInfo, emit: boolean): void {
    const previous = this.#selectedFull;
    const learned = previous?.citation === s.citation && previous.end === null && s.end !== null;
    // The plot outlines the item by these alone: an answer that keeps them draws nothing new.
    const outlined = this.#plot.selectedItem;
    if (!outlined || outlined.analysis !== s.analysis || !sameKey(outlined.key, s.key) || outlined.start !== s.start) {
      this.#plot.selectedItem = { analysis: s.analysis, key: s.key, start: s.start };
      this.#plot.invalidate();
    }
    this.#selectedItem = { citation: s.citation, analysis: info.id, kind: s.kind, start: s.start, end: s.end, label: s.heading };
    if (this.#selectedFull?.citation !== s.citation) this.#seekedNone.clear();
    this.#selectedFull = s;
    if (emit || learned || previous?.citation !== s.citation) this.#host.picked();
    this.#panel.setSelected(s);
    // The List's span choices hold the selected summary item's span, once it has an end.
    if (!previous || previous.citation !== s.citation || previous.summary !== s.summary || previous.start !== s.start || previous.end !== s.end) this.#panel.marksChanged();
    if (emit || learned) this.#host.emit("tickwave-item", this.#selectedItem);
  }

  /**
   * The selected item's previous or next of its kind, where the window's items hold none, as at a
   * narrow window. The view jumps, at its own width, to the nearest stretch past it where the
   * row's counts (the record's overview, or the pass's tally) say items start, and lists them,
   * halving the width where the track counts its items there rather than drawing them. Where none
   * is of the kind, it goes on past. Within a stretch wider than the window, as counts a bucket
   * coarser than the view give, and past where the pass has come, which its tally can't say, each
   * window is twice as wide as the last. `SEEK_MOVES` moves at most. The one found is selected,
   * at the view's width; where none turns up, the view goes back and the plot says so. A window or
   * an item the reader chooses meanwhile ends the look where it is. The same step pressed again
   * leaves it going, and the other one looks from where it began.
   */
  async #seek(which: "previous" | "next"): Promise<boolean> {
    const sel = this.#selectedItem;
    const picked = this.#plot.selectedItem;
    const decode = this.#decode;
    const length = this.#host.loaded()?.info.length;
    if (!sel || !picked || !decode || length === undefined) return false;
    const k = picked.analysis;
    const kinds = decode.analyses?.analyses[k]?.kinds ?? [];
    const kind = kinds.indexOf(sel.kind);
    const hidden = kinds.flatMap((name, i) => (name === sel.kind ? [] : [i]));
    const next = which === "next";
    const going = this.#look;
    if (going?.which === which && going.on()) return true;
    let shown = this.#plot.target;
    const from = going?.on() ? going.from : shown;
    const look: Look = {
      which,
      from,
      on: () => {
        const at = this.#plot.target;
        return this.#look === look && at.start === shown.start && at.end === shown.end && this.#selectedItem?.citation === sel.citation && this.#plot.selectedItem?.analysis === k;
      },
    };
    this.#look = look;
    const show = (to: { start: number; end: number }) => {
      this.#host.setWindow(to.start, to.end);
      shown = this.#plot.target;
    };
    const seek = new Seek(which, from, length, sel.start);
    let rows: ListPage["rows"] = [];
    try {
      for (let step = seek.begin(); ; ) {
        if ("none" in step) {
          show(step);
          this.#host.say(`No ${which} ${sel.kind} found past this one`);
          return false;
        }
        if ("found" in step) {
          const row = rows[step.found];
          show(step);
          await this.select({ analysis: k, key: row.key, start: row.start, end: row.end, frameEnd: row.frameEnd }, true);
          return true;
        }
        if (step.ask === "stretch") {
          const counted = kind < 0 ? null : await decode.stretch(k, kind, step.at, next);
          if (!look.on()) return true;
          step = seek.stretched(counted);
        } else if (step.ask === "show") {
          show(step);
          await this.#host.settled();
          if (!look.on()) return true;
          step = seek.shown(!!this.#plot.decoded.answers[k]?.lane.density);
        } else {
          const first = await decode.list(k, hidden, false, [0, 1], null);
          const page = first && first.total > 0 ? await decode.list(k, hidden, false, [0, first.total], null) : null;
          if (!look.on()) return true;
          rows = page?.rows ?? [];
          step = seek.listed(rows.map((r) => ({ start: r.start, end: r.frameEnd })));
        }
      }
    } finally {
      if (this.#look === look) this.#look = null;
    }
  }

  /**
   * Selects item `at` and opens the panel. With `move`, as a panel action does, an item the window
   * doesn't show whole is brought into view, and shown again from the window it is then in, as is
   * one its track there only counts, zoomed in on; a click on a track doesn't move the plot.
   * `known` is the item in full where it is.
   */
  async select(at: ItemAt, move: boolean, known: Selected | null = null): Promise<void> {
    const seq = ++this.#selectSeq;
    const decode = this.#decode;
    // The analyses as they stand, not as bound: a recipe may have added one since.
    const info = decode?.analyses?.analyses[at.analysis];
    if (!decode || !info) {
      this.#none(null, false);
      return;
    }
    const start = at.start ?? known?.start ?? null;
    const end = at.frameEnd ?? known?.frameEnd ?? null;
    this.#opening = start !== null && end !== null ? { start, frameEnd: end } : null;
    this.#panel.setNote(null);
    this.#panel.open();
    this.#opening = null;
    this.#plot.selectedItem = { analysis: at.analysis, key: at.key, start: start ?? 0 };
    this.#plot.invalidate();
    try {
      // An item the window doesn't hold, as a row of a span the List decoded for itself, is
      // brought into view first: the decode finds it in the window it then shows.
      if (move && !known && at.start !== null && at.frameEnd !== null) {
        if (this.#counts(at)) await this.#zoomIn(at.analysis, at.start, at.frameEnd);
        else if (this.#bringIntoView(at.start, at.frameEnd)) await this.#plot.whenSettled();
        if (seq !== this.#selectSeq) return;
      }
      const s = known ?? (await decode.select(at.analysis, at.key));
      if (seq !== this.#selectSeq) return;
      if (!s) {
        this.#none("The item selected is not decoded here.", false);
        return;
      }
      this.#picked(s, info, true);
      if (!move || !this.#bringIntoView(s.start, s.frameEnd)) return;
      await this.#plot.whenSettled();
      if (seq !== this.#selectSeq) return;
      const again = await decode.select(at.analysis, at.key);
      if (seq === this.#selectSeq && again) this.#picked(again, info, false);
    } catch (e) {
      if (seq !== this.#selectSeq) return;
      this.#none(null, false);
      if (!isAbort(e)) this.#host.fail(e);
    }
  }

  /** Selects the item the citation set last names, once the decode has bound: from the window as
   * it is, else from the windows the decode answers for it at the view's width, shown and decoded
   * in turn (`ViewDecode.follow`). Missing only then. */
  async #applyCite(): Promise<void> {
    const citation = this.#pendingCite;
    const decode = this.#decode;
    if (citation === null || !decode?.bound || !this.#host.current()) return;
    this.#pendingCite = null;
    const seq = ++this.#selectSeq;
    this.#panel.open();
    try {
      const c = await decode.follow(
        citation,
        () => this.#shownForCite(),
        async (start, end) => {
          this.#plot.view = { start, end };
          this.#host.viewChanged();
          await this.#plot.whenSettled();
          return seq === this.#selectSeq;
        },
      );
      if (seq !== this.#selectSeq) return;
      if (!c || c.analysis === undefined || !c.selected) {
        this.#none(c?.why ?? null, true);
        return;
      }
      await this.select({ analysis: c.analysis, key: c.key, start: c.selected.start, end: c.selected.end, frameEnd: c.selected.frameEnd }, true, c.selected);
    } catch (e) {
      if (seq !== this.#selectSeq) return;
      this.#none(null, true);
      if (!isAbort(e)) this.#host.fail(e);
    }
  }

  /** The window the view is going to and the plot's width, as the decode asks for windows: what a
   * citation's window narrows from. None before the first layout. */
  #shownForCite(): Shown | undefined {
    const l = this.#plot.layout;
    const t = this.#plot.target;
    return l ? { start: t.start, end: t.end, width: l.plotRight - l.plotLeft } : undefined;
  }

  /** Whether item `at`'s track counts its items in the window drawn, rather than drawing it. */
  #counts(at: ItemAt): boolean {
    const lane = this.#plot.decoded.answers[at.analysis]?.lane;
    return !!lane?.density && !lane.items?.some((i) => sameKey(i.key, at.key));
  }

  /** Zooms to ticks [start, end] of track `k`, as `frame` does, and on in where that window still
   * counts the items there or they have no length. */
  async #zoomIn(k: number, start: number, end: number): Promise<void> {
    if (end > start) {
      this.frame(start, end);
      await this.#plot.whenSettled();
      if (!this.#plot.decoded.answers[k]?.lane.density) return;
    }
    if (this.#bringIntoView(start, start)) await this.#plot.whenSettled();
    await this.zoomTo(k, { start, end: start });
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
    this.#host.viewChanged();
    return true;
  }

  /** Shows a decoded item a page cites directly: selected, as `selectedItem` selects it, and over
   * `span`, else about it as an annotation shows. One the citation names none of stays unselected,
   * with why in the panel. */
  async showCited(citation: string, span?: { start: number; end: number } | null): Promise<void> {
    await this.#decode?.ready;
    this.#pendingCite = citation;
    await this.#applyCite();
    const s = this.#selectedFull;
    const loaded = this.#host.loaded();
    if (!loaded || s?.citation !== citation) return;
    this.#plot.view = span ? { start: span.start, end: span.end } : this.#host.around(s.start, s.frameEnd, loaded.info.length);
    this.#host.viewChanged();
    await this.#plot.whenSettled();
  }

  /** The selected item's previous or next of its kind: among the window's items, else looked for
   * past the window (`#seek`). Where that finds none, the step is disabled for this item. */
  async stepItem(which: "previous" | "next"): Promise<void> {
    const s = this.#selectedFull;
    if (!s) return;
    const at = s[which];
    if (at) {
      await this.select(at, true);
      return;
    }
    if (!s.beyond[which] || this.#seekedNone.has(which)) return;
    const found = await this.#seek(which);
    if (found || this.#selectedFull?.citation !== s.citation) return;
    this.#seekedNone.add(which);
    this.#host.renderSteps();
  }

  /** Ends the look past the window under way, where it is. */
  stopLook(): void {
    this.#look = null;
  }

  /** The place in `list` of the annotation that names the selected decoded item, else -1. */
  namedSelection(list: readonly Annotation[]): number {
    const sel = this.#selectedItem;
    return sel ? namedIndex(list, sel) : -1;
  }

  /** The view's width from which the panel stands beside the plot: the page's
   * `--tickwave-panel-beside`, read through the cascade, else `BESIDE_AT`; null for `none`, or a
   * value that isn't a length. */
  #besideAt(): number | null {
    const said = getComputedStyle(this.#host.element).getPropertyValue("--tickwave-panel-beside").trim() || BESIDE_AT;
    if (said === this.#besideSaid) return this.#besidePx;
    this.#besideSaid = said;
    if (said === "none") return (this.#besidePx = null);
    const probe = document.createElement("div");
    probe.style.cssText = "position: absolute; visibility: hidden; height: 0";
    probe.style.width = said;
    this.#root.append(probe);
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
  placePanel(): void {
    const at = this.#besideAt();
    const width = this.#host.element.getBoundingClientRect().width;
    const beside = this.#panel.shown && this.#host.open() && at !== null && width >= at;
    if (beside) this.#viewer.style.setProperty("--panel-width", `${Math.round(Math.min(480, Math.max(360, width / 3)))}px`);
    if (beside === this.#beside) {
      if (beside) this.fitPanel();
      return;
    }
    this.#beside = beside;
    const l = this.#plot.layout;
    const traces = l ? l.plotRight - l.plotLeft : 0;
    const before = this.#plotBox.clientWidth;
    const view = { ...this.#plot.target };
    const readout = this.#root.querySelector<HTMLElement>(".readout")!;
    this.#viewer.classList.toggle("beside", beside);
    if (beside) {
      this.#root.querySelector(".main")!.append(readout);
      this.#root.querySelector(".split")!.append(this.#panel.el);
    } else {
      this.#root.querySelector(".stage")!.after(this.#panel.el, readout);
    }
    this.#host.forgetReadoutRoom();
    const after = this.#plotBox.clientWidth;
    if (l && traces > 0 && after > 0 && after !== before) {
      const per = (view.end - view.start) / traces;
      let start = view.start;
      let end = start + per * Math.max(1, traces + after - before);
      // The selected item kept whole where it was and the narrower window would cut it.
      const s = this.#opening ?? this.#selectedFull;
      if (s && s.start >= view.start && s.frameEnd <= view.end && s.frameEnd > end) {
        const by = Math.min(s.frameEnd - end, s.start - start);
        start += by;
        end += by;
      }
      this.#plot.view = { start, end };
      this.#host.viewChanged();
    }
    this.#host.sized();
  }

  /** The panel's height: under the plot, as `--tickwave-panel-lines` says; beside it, the plot's
   * column's, at most the screen under the toolbar, at least `BESIDE_LINES` lines, sticking under
   * the toolbar as the page scrolls. */
  fitPanel(): void {
    if (!this.#beside) {
      this.#panel.layout();
      return;
    }
    const bar = this.#root.querySelector<HTMLElement>(".toolbar")!;
    const top = parseFloat(getComputedStyle(bar).top);
    const under = (Number.isFinite(top) ? top : 0) + bar.offsetHeight;
    this.#viewer.style.setProperty("--panel-top", `${under}px`);
    const box = scroller(this.#host.element);
    const screen = (box === null || box === document.scrollingElement ? (window.visualViewport?.height ?? window.innerHeight) : box.clientHeight) - under;
    // The column's own height: it stretches to the panel's.
    const back = this.panelApart();
    const column = this.#root.querySelector<HTMLElement>(".main")!.getBoundingClientRect().height;
    back?.();
    const body = this.#panel.el.querySelector<HTMLElement>(".body")!;
    const chrome = this.#panel.el.getBoundingClientRect().height - body.getBoundingClientRect().height + 6;
    this.#panel.layout(Math.max(BESIDE_LINES * PANEL_ROW, Math.min(column, screen) - chrome));
  }

  /** Takes the panel beside the plot out of the layout, without its focus leaving it, and gives what
   * puts it back. Null where it isn't beside it. */
  panelApart(): (() => void) | null {
    if (!this.#beside) return null;
    const { style } = this.#panel.el;
    style.position = "absolute";
    return () => (style.position = "");
  }

  /** The item under the pointer, if any. */
  get hoverItem(): Picked | null {
    return this.#hoverItem;
  }

  /** The pointer is on `item`, or on none. */
  hover(item: Picked | null): void {
    this.#hoverItem = item;
    this.placeBoxWash();
  }

  /** The wash over the item under the pointer, where the plot drew its box last. */
  placeBoxWash(): void {
    const el = this.#boxWash;
    const item = this.#hoverItem;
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

  /** The wash over the host's `hoverColumn`, across its track, where the plot draws them now. */
  placeWash(): void {
    const el = this.#columnWash;
    const c = this.#host.hoverColumn();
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
   * on from it; where a track counts its items there, zooms in on them first (`zoomTo`). Without
   * one, places cursor A, then B, at the view's middle.
   */
  async enter(): Promise<void> {
    const middle = Math.round((this.#plot.view.start + this.#plot.view.end) / 2);
    const tracks = this.#plot.layout?.decoded ?? [];
    if (tracks.length === 0) {
      this.#host.placeCursorAt(middle);
      return;
    }
    if (this.#plot.cursors.a === null) this.#host.placeCursorAt(middle);
    const a = this.#plot.cursors.a!;
    let box = this.#plot.boxOver(a);
    if (!box) {
      const x = this.#plot.xAt(a);
      const counted = tracks.map((t) => ({ k: t.analysis, column: this.countedAt(t.analysis, x) })).find((t) => t.column);
      if (counted?.column) {
        await this.zoomTo(counted.k, counted.column);
        box = this.#plot.boxOver(a);
      }
    }
    if (box) this.selectItem(box);
    else this.#host.say("No decoded item at cursor A");
  }

  /** The column track `k` counts items in at `x`, in the plot, as a crowded track draws them. */
  countedAt(k: number, x: number): { start: number; end: number } | null {
    const l = this.#plot.layout;
    if (!l || x < l.plotLeft || x > l.plotRight) return null;
    return countedAt(this.#plot.decoded.answers[k] ?? null, x, (t) => this.#plot.xAt(t));
  }

  /** What a tip at `x`, in the plot, says of where track `k`'s decoder stopped, past there. */
  stoppedAt(k: number, x: number): string | null {
    const l = this.#plot.layout;
    if (!l || x < l.plotLeft || x > l.plotRight) return null;
    return stoppedAt(this.#plot.decoded.answers[k] ?? null, x, (t) => this.#plot.xAt(t));
  }

  /**
   * Zooms in on the items track `k` counts in `column`: to the window in which the decode draws
   * them apart, as boxes, and again where its answer there still counts them, `CITE_ROUNDS` at
   * most. A move of the reader's in the meantime ends it.
   */
  async zoomTo(k: number, column: { start: number; end: number }): Promise<void> {
    const decode = this.#decode;
    const at = (column.start + column.end) / 2;
    for (let round = 0; round < CITE_ROUNDS; round++) {
      const shown = this.#shownForCite();
      if (!decode || !shown) return;
      const to = await decode.apart(k, at, shown);
      const now = this.#plot.target;
      if (!to || this.#decode !== decode || now.start !== shown.start || now.end !== shown.end) return;
      const eased = this.#host.clamped({ start: to[0], end: to[1] });
      if (eased.start === now.start && eased.end === now.end) return;
      if (reducedMotion()) this.#plot.view = eased;
      else this.#plot.easeTo(eased, EASE_MS);
      this.#host.viewChanged();
      const went = { ...this.#plot.target };
      await this.#plot.whenSettled();
      const after = this.#plot.target;
      if (after.start !== went.start || after.end !== went.end) return;
      if (!this.countedAt(k, this.#plot.xAt(at))) return;
    }
  }

  /** Zooms to the selected item, eased there as a zoom step is: its span with a quarter of its
   * length either side, so its label has most of the plot's width. An item with no length keeps
   * the window's span, about its start. */
  frameSelected(): void {
    const s = this.#selectedFull;
    if (s) this.frame(s.start, s.frameEnd);
  }

  /** Zooms to ticks [start, end], eased there as a zoom step is, as `frameSelected` does an
   * item's: a double click on an item's box. */
  frame(start: number, end: number): void {
    const now = this.#plot.target;
    const length = end - start;
    const span = length > 0 ? Math.max(this.#plot.minSpan, length * 1.5) : now.end - now.start;
    const mid = (start + end) / 2;
    const to = this.#host.clamped({ start: mid - span / 2, end: mid + span / 2 });
    if (reducedMotion()) this.#plot.view = to;
    else this.#plot.easeTo(to, EASE_MS);
    this.#host.viewChanged();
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
  placeTrackNames(): void {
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
        this.#root.append(t.more.list);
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
    await this.readerChange((d) => d.change({ move: { analysis: id, to: place } }));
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
              if (at) void this.readerChange((d) => d.change({ remove: id }));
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
      if (plot.decoded.preview === null) return;
      plot.decoded = { ...plot.decoded, preview: null };
      this.#host.layout(true);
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
    const was = plot.decoded.preview;
    if (was && was.order.join() === order.join() && [...was.faded].join() === [...faded].join()) return;
    plot.decoded = { ...plot.decoded, preview: { order, faded } };
    this.#host.layout(true);
  }

  /** Lands a dragged track at place `to` among its siblings: its preview's order stays, opaque,
   * until the move is made, so the tracks don't go back first; refused, they slide back. */
  async #landTrack(id: string, to: number): Promise<void> {
    const plot = this.#plot;
    const preview = plot.decoded.preview;
    if (preview) {
      plot.decoded = { ...plot.decoded, preview: { order: preview.order, faded: new Set() } };
      plot.invalidate();
    }
    const landing = plot.decoded.preview;
    try {
      await this.#moveTrack(id, to);
    } finally {
      if (plot.decoded.preview === landing) this.#previewTrack(id, null);
    }
  }

  /** Each track's controls over its name where the frame drew it: with it as it slides to its
   * row. */
  followTrackNames(): void {
    for (const [id, t] of this.#trackNames) {
      const top = this.#plot.drawnTrackTop(id);
      if (top === undefined || top === t.top) continue;
      t.top = top;
      t.box.style.top = `${top}px`;
    }
  }
}
