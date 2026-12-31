// <tickwave-inset>: one annotation's span, magnified, with its label, the annotations inside it as
// notes, and an optional `measure` readout. It sweeps in left to right once per appearance. A reader
// can point at a note or a pulse to read it, zoom in and move within the span, step through the notes
// by keys, and open the recording at a note, over the span zoomed to: in a view on the page (`for`),
// on another page (`href`), or through the reference whose popover holds it. A click on the
// plot opens it, and so does the footer's Open, the way a finger opens it.
//
// Its annotation may be an alias of a decoded item (ANNOTATIONS.md, "Decoded items"): it then
// decodes the recording itself, with its sidecar's own tables, never a view's changed settings,
// and draws the item's track under its channels, laid out once from what its span holds.
//
// With `persistence`, it shows that persistence view in place of any annotation, as a view does
// (persistence.ts), its label in the header: no sweep, as the fold grows in its place, and no pad.
// `scale` gives the fold's window from the anchor, so insets side by side compare.

import { citationAlias, citesItem, covers, fromCore, insetWindow, type Annotation, type MeasureKind, type PendingAlias } from "../annotations.ts";
import type { AliasAnnotation, Columns } from "../decode/protocol.ts";
import { decodeTarget, specOf, ViewDecode, type Shown } from "../decode/tracks.ts";
import type { Resolved } from "../annotations.ts";
import { DEFAULT_PAD, INSET_ATTRIBUTES, parseChannels, parsePad, parseScale, parseSweep, unreadPad } from "../attributes.ts";
import { escapeHtml as esc } from "../escape.ts";
import { reducedMotion } from "../face.ts";
import { byId } from "../host.ts";
import { LEVELS, Prober, ZOOM_IN, saidRead, type Probed } from "../prober.ts";
import { formatInterval, measureReading, type SourceEdges } from "../readouts.ts";
import { laidOut, NOTHING_DECODED, windowLayout, type KeptAnswers, type TrackAnswer, type TrackSpec, type WindowLayout } from "../render/decoded.ts";
import { fitParts } from "../render/fit.ts";
import { channelIndex, channelIndices, EASE_MS, Plot, trackColumns } from "../render/plot.ts";
import { overlaysIn } from "../render/overlay.ts";
import { roleLook, swatch, type Colour } from "../roles.ts";
import { isAbort, named, readingStep, sourceEdges, type Ratio, type RecordingInfo } from "../source.ts";
import { secondsValue, toTicks } from "../time.ts";
import { browserKey } from "../keys.ts";
import { tableLabel, windowAtScale } from "../persistence.ts";
import { DRAG_PX, printCss, readingCss, SCALE_CSS, TickwaveElement, loadAnnotations, loadHead, readAnnotations, sidecarAhead, zoomKey, type Loaded } from "./base.ts";
import { PERSISTENCE_CSS, PersistenceView } from "./persistence.ts";
import { deepActiveElement, intoSight } from "./dom.ts";
import type { TickwaveView } from "./view.ts";
import { tr, trParts } from "../tr.ts";

const CSS = `
:host { max-width: 100%; }
figure { margin: 0; }
figcaption { margin: 0 4px 2px; font-size: 12px; font-weight: 600; line-height: 1.35; }
.text { margin: 0 4px 4px; font-size: 12px; line-height: 1.4; color: var(--ink-2, GrayText); }
.frame { position: relative; }
${printCss("figure", ".frame")}
canvas { display: block; }
/* Over the plot: what the pointer and the keys reach. A link where the inset opens another page. */
/* Two fingers zoom the trace, not the page. */
.hit { position: absolute; inset: 0; display: block; border-radius: 4px; touch-action: pan-y; -webkit-tap-highlight-color: transparent;
  user-select: none; -webkit-user-select: none; }
.hit:focus { outline: none; }
.hit:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 2px; }
.hit.opens { cursor: pointer; }
.hit.panning { cursor: grabbing; }
/* Where a click or Enter opens the recording: on the lit note's span, or with the keys' focus and
   no note lit, at the start of the span shown. Over the plot, so it moves nothing. */
.opens-at { position: absolute; pointer-events: none; padding: 1px 4px; border: 1px solid var(--hair, GrayText);
  border-radius: 3px; background: var(--page, Canvas); color: var(--ink, CanvasText); font-size: 11px; line-height: 1.3;
  white-space: nowrap; }
.foot { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: baseline; gap: 2px 14px;
  margin: 2px 4px 0; font-size: 12px; color: var(--ink-2, GrayText); }
.foot:empty { display: none; }
/* The first line: the measure, or while the reader points at a part, its reading, each in whole
   parts: the measure's note is left off where the line can't hold it, as the reading's last items
   are. It is held once the annotation asks for a measure or the inset can be pointed at, and the
   key has a line of its own: the inset's height is set when its sidecar arrives, and neither its
   data nor the pointer moves anything. */
.line { flex: 1 1 0; min-width: 0; overflow: hidden; white-space: nowrap; }
/* The line's box holds the text's font and the figures' at all times, so a measure or a reading
   that brings figures in, in a font of its own, grows nothing. */
.line::before { content: "\\200b"; }
.key:empty, .line.reads .measure, .line:not(.reads) .reading { display: none; }
.measure, .reading { color: var(--ink, CanvasText); }
.measure .what, .reading .what { font-family: var(--font-text, system-ui, sans-serif); color: var(--ink-2, GrayText); }
.reading > span + span { margin-left: 10px; }
/* A level is as wide as "high" either way, so what follows it holds still as the pointer crosses
   edges. */
.level { display: inline-grid; }
.level > span { grid-area: 1 / 1; }
.level::before { content: attr(data-high); }
.level::after { content: attr(data-low); }
.level::before, .level::after { grid-area: 1 / 1; visibility: hidden; }
.said { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
.key { display: flex; gap: 12px; flex-basis: 100%; justify-content: flex-end; }
/* Opens the recording as a click on the plot does: the way a finger opens it. It sits on the held
   first line and comes with it, set as text, so the inset grows no taller; the padding widens what a
   finger can hit. */
.open { flex: none; margin: -6px -4px; padding: 6px 4px; color: var(--ink, CanvasText); text-decoration: underline;
  text-underline-offset: .2em; cursor: pointer; white-space: nowrap; }
@media (pointer: coarse) { .open { position: relative; margin-block: -22px -6px; padding-block: 22px 6px; } }
.open:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; border-radius: 4px; }
.key svg { vertical-align: middle; margin-right: 5px; }
/* Over the decoded item's track rows, which keep their room in every state: where it stands while
   it is pending, or why it is missing. */
.decoded-note { position: absolute; right: 0; display: flex; align-items: center; justify-content: center; padding: 0 8px;
  pointer-events: none; }
.decoded-note > span { padding: 2px 6px; border-radius: 3px; background: var(--page, Canvas); font-size: 12px; line-height: 1.3;
  text-align: center; color: var(--ink-2, GrayText); }
.decoded-note.missing > span { color: var(--attention-ink, CanvasText); }
/* Until an alias's first frame, so the inset grows once, to its height, as a plain one does. */
figure.held > figcaption, figure.held > .text, figure.held > .foot { display: none; }
/* Under a persistence view the timeline's parts, and the annotation's text and measure, keep their
   room unseen. */
.frame.persisting { overflow: hidden; border-radius: 4px; }
.frame.persisting > :not(.persistence) { visibility: hidden; }
.frame.persisting:focus { outline: none; }
.frame.persisting:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 2px; }
figure.persisting > .text, figure.persisting .line { visibility: hidden; }
/* Open keeps to the line's end, with no line before it on an inset without an annotation. */
figure.persisting .open { margin-left: auto; }
/* The key keeps to its line, its words cut short where the inset is narrower than they are: a
   decode's progress, for one. */
figure.persisting .key > span { display: flex; align-items: center; min-width: 0; }
figure.persisting .key .held { min-width: 0; grid-template-columns: minmax(0, max-content); }
figure.persisting .key .held > span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
/* The persistence view's reading and value scale, styled as a view styles them; the foot's own
   reading is a line of text. */
${readingCss(".persistence .reading")}
${SCALE_CSS}
${PERSISTENCE_CSS}`;

const HTML = `<figure part="inset"><figcaption part="label"></figcaption><p class="text" part="text" hidden></p>
<div class="frame" part="frame"><canvas part="canvas" aria-hidden="true"></canvas><div class="decoded-note" part="decoded-note" hidden><span></span></div><a class="hit" part="plot" hidden></a><span class="opens-at" part="opens-at" aria-hidden="true" hidden>Opens here</span></div>
<div class="foot" part="foot"><span class="line" hidden><span class="strut figures" aria-hidden="true">\u200b</span><span class="measure figures" part="measure" hidden></span><span class="reading" part="reading" aria-hidden="true"></span></span><a class="open" part="open" tabindex="-1" hidden>Open ›</a><span class="key" part="key"></span></div>
<span class="said" aria-live="polite"></span>
<div class="notice" part="notice" role="status" hidden></div></figure>`;

/** The landing page's sweep: steady across the trace. */
const SWEEP_MS = 420;
/** Reopened this soon after closing, an inset shows already drawn. */
const REAPPEAR_MS = 800;
/** The longest a decoded item cited directly holds its first frame for its label, where the
 * window that found it didn't resolve it. */
const CAPTION_WAIT_MS = 500;

/** A reading's item: its pieces, each plain, a name (`what`), a level or a figure. */
type Item = readonly (readonly ["" | "what" | "level" | "figures", string])[];

/** A text with one figure in it, as an item of a reading. */
const figured = (parts: readonly ({ readonly text: string } | { readonly name: string })[], figure: string): Item =>
  parts.map((p) => ("text" in p ? ["", p.text] : ["figures", figure]));

export class TickwaveInset extends TickwaveElement {
  static observedAttributes = INSET_ATTRIBUTES;
  readonly #plot: Plot;
  readonly #caption: HTMLElement;
  readonly #measure: HTMLElement;
  readonly #key: HTMLElement;
  readonly #frame: HTMLElement;
  readonly #hit: HTMLAnchorElement;
  readonly #opensAt: HTMLElement;
  readonly #open: HTMLAnchorElement;
  /** The persistence view's name for the frame while a table shows; null while none does. */
  #tableSaid: string | null = null;
  /** What Enter on the frame opens while a table shows, as Open does, in the frame's name: empty
   * where nothing opens. */
  #tableOpens = "";
  readonly #line: HTMLElement;
  readonly #reading: HTMLElement;
  readonly #said: HTMLElement;
  readonly #note: HTMLElement;
  /** The table `persistence` names, drawn over the frame in place of the annotation. */
  readonly #persistence: PersistenceView;
  /** A decode of the recording for a table's decoded anchors or paint, its sidecar's own tables,
   * bound the first time the table asks; and every part of a bundle's annotations read for it. */
  #persistDecode: ViewDecode | null = null;
  #persistAnnotations: Promise<Resolved> | null = null;
  /** The alias of a decoded item the inset shows, and its own decode of the recording. */
  #alias: PendingAlias | null = null;
  /** A decoded item cited directly takes its caption once, as the inset first lays out, and holds
   * it, as an alias's caption holds: the caption wraps, so another would change the inset's
   * height. Null until then. */
  #heldCaption: string | null = null;
  #decode: ViewDecode | null = null;
  /** The analysis the alias cites, by its place among those bound; -1 before the bind. */
  #cited = -1;
  /** The item's span once a window holds it, and the search for it under way. */
  #itemSpan: { start: number; end: number | null; frameEnd: number } | null = null;
  #finding: Promise<void> | null = null;
  /** The track's rows and lanes, from what the inset's span held as it first laid out; null where
   * it keeps every row its analysis declares. */
  #laid: WindowLayout | null = null;
  /** Called as the decode's answers or its aliases change, or with true as it fails, by what waits
   * on them. */
  #onAnswers = new Set<(failed?: boolean) => void>();
  readonly #prober: Prober;
  /** Whether a reader can point at it: a chart's popover, for one, lets the pointer through. */
  #readable = false;
  /** The note lit by the pointer or the keys. */
  #lit: string | null = null;
  /** The note lit as the current touch began, and whether one is under way: a tap on it opens. */
  #litAtTouch: string | null = null;
  #touch = false;
  /** Where the pointer last read, in the plot's coordinates: it reads again as the span moves. */
  #pointer: { x: number; y: number } | null = null;
  /** The last pointer's kind: the line says how to zoom with it. */
  #pointerType = "mouse";
  /** The span the reader has zoomed to, inside the inset's own; null shows all of it. */
  #zoomed: { start: number; end: number } | null = null;
  /** The fingers on the plot, at their x; two pinch. */
  readonly #fingers = new Map<number, number>();
  /** A pinch under way: the fingers' spread and middle as it began, and the span then. */
  #pinch: { distance: number; mid: number; view: { start: number; end: number } } | null = null;
  /** A press on the zoomed-in plot, which moves the span once it has moved DRAG_PX, and the span as
   * it began. */
  #drag: { id: number; x: number; y: number; view: { start: number; end: number }; moved: boolean } | null = null;
  /** The last press ended a drag: its click opens nothing. */
  #dragged = false;
  #loaded: Loaded | null = null;
  #loadKey = "";
  #annotation: Annotation | null = null;
  #recordingKey = "";
  /** The recording and channels the plot's overlays were read for. */
  #overlaysKey = "";
  #layoutKey = "";
  #width = 0;
  #visible = false;
  #inViewport = false;
  #hiddenAt = -Infinity;
  #sweepWanted = true;
  #sweepFrame = 0;
  #ready = "";
  /** The sweep's wait for the plot to settle, by load and annotation: one at a time. */
  #awaiting = "";
  /** The missing annotation the notice names, until another is asked for. */
  #missing: string | null = null;
  #measureSeq = 0;
  #resize: ResizeObserver;
  /** Fits the measure again as the line's room changes. */
  #lineRoom = new ResizeObserver(() => this.#fitMeasure());
  #intersect: IntersectionObserver;

  constructor() {
    super(CSS, HTML);
    this.#caption = this.root.querySelector("figcaption")!;
    this.#measure = this.root.querySelector(".measure")!;
    this.#key = this.root.querySelector(".key")!;
    this.#frame = this.root.querySelector(".frame")!;
    this.#plot = new Plot(this.root.querySelector("canvas")!, {
      axis: false,
      lanes: 1,
      rowHeight: 26,
      analogHeight: 56,
      // A reader who only points at a figure would take it as doubt about the item.
      openMark: false,
      noteRules: true,
      labelPx: 11,
    }, {
      onError: (e) => this.fail(e),
      onRange: () => {
        this.#layoutKey = "";
        this.#layout();
      },
      onRecovered: (m) => this.forgetProblem(m),
      onStall: (ms) => this.waiting(ms),
      onDraw: () => {
        this.#prober.probeIfMoved();
        this.#mark();
      },
    });
    this.#hit = this.root.querySelector(".hit")!;
    this.#line = this.root.querySelector(".line")!;
    this.#reading = this.root.querySelector(".reading")!;
    this.#said = this.root.querySelector(".said")!;
    this.#note = this.root.querySelector(".decoded-note")!;
    this.#plot.trackSource = {
      // While the alias's item is found, the window asked is the one it may lie in, not the plot's.
      need: (w, width, columns, bit) => {
        if (!this.#plot.decodeHeld) this.#decode?.ask(w, width, columns, bit);
      },
      prune: (drawn) => {
        const d = this.#decode;
        if (!d) return { kept: null };
        return d.prune(drawn) ? { kept: this.#keptOf(d), paint: d.paint } : { kept: this.#keptOf(d) };
      },
      settled: () => (this.#decode?.settled(this.#plot.view) ?? true) && !this.#state()?.deriving,
    };
    this.#prober = new Prober(this.#plot, () => this.#loaded, (r) => this.#probed(r));
    this.#opensAt = this.root.querySelector(".opens-at")!;
    this.#open = this.root.querySelector(".open")!;
    this.#open.draggable = false;
    this.#open.addEventListener("click", (e) => {
      // A link goes where its address says; in a reference's popover, the reference opens its view.
      if (!this.#open.hasAttribute("href") && this.#openView()) e.preventDefault();
    });
    // Over it, the plot marks where it opens.
    this.#open.addEventListener("pointerenter", () => this.#mark());
    this.#open.addEventListener("pointerleave", () => this.#mark());
    this.#open.addEventListener("focus", () => this.#mark());
    this.#open.addEventListener("blur", () => this.#mark());
    const hit = this.#hit;
    // A link's own drag would carry its address away instead.
    hit.draggable = false;
    hit.addEventListener("pointerdown", (e) => {
      this.#touch = e.pointerType === "touch";
      this.#dragged = false;
      // A drag or a pinch during an ease starts from where the ease was going.
      if (this.#plot.easing) this.#plot.view = { ...this.#plot.target };
      if (this.#touch && this.#fingerDown(e)) return;
      this.#litAtTouch = this.#lit;
      this.#point(e);
      if (e.button === 0 && this.#zoomed) {
        const p = this.#local(e);
        this.#drag = { id: e.pointerId, x: p.x, y: p.y, view: { ...this.#plot.view }, moved: false };
      }
    });
    hit.addEventListener("pointermove", (e) => {
      if (this.#fingers.has(e.pointerId)) this.#fingers.set(e.pointerId, this.#local(e).x);
      if (this.#pinch) this.#pinchMoved();
      else if (!this.#dragMoved(e)) this.#point(e);
    });
    const lifted = (e: PointerEvent) => {
      this.#fingers.delete(e.pointerId);
      if (this.#fingers.size < 2) this.#pinch = null;
      const d = this.#drag;
      if (d?.id !== e.pointerId) return;
      this.#drag = null;
      this.#dragged = d.moved && e.type === "pointerup";
      hit.classList.remove("panning");
    };
    hit.addEventListener("pointerup", lifted);
    hit.addEventListener("pointercancel", lifted);
    // A finger's pointer leaves as it lifts: what it lit stays until the next tap.
    hit.addEventListener("pointerleave", (e) => {
      if (e.pointerType !== "touch") this.clear();
    });
    hit.addEventListener("click", (e) => this.#clicked(e));
    hit.addEventListener("keydown", (e) => this.#keyed(e));
    hit.addEventListener("focus", () => this.#mark());
    hit.addEventListener("blur", () => this.#mark());
    hit.addEventListener("wheel", (e) => this.#wheeled(e), { passive: false });
    this.#persistence = new PersistenceView({
      root: this.root,
      plotBox: this.#frame,
      viewer: this.root.querySelector("figure")!,
      key: this.#key,
      over: [],
      shades: () => null,
      marks: false,
      shape: () => ({ head: null, column: 0, over: false, crossed: false, pressed: false }),
      // The annotation's, where the inset showed one; else the table's rows' own.
      height: () => (this.#annotation && this.#plot.layout ? this.#frame.getBoundingClientRect().height : null),
      given: () => false,
      home: (around, width) => this.#persistHome(around, width),
      loaded: () => this.#loaded,
      palette: () => this.palette,
      annotations: () => {
        const l = this.#loaded!;
        if (!l.annotations.partial) return Promise.resolve(l.annotations);
        this.#persistAnnotations ??= readAnnotations(l.src, this.getAttribute("annotations"), null, null);
        return this.#persistAnnotations;
      },
      decode: () => this.#persistenceDecode(),
      // An inset never shapes its recording.
      shaped: () => false,
      table: (id) => {
        const table = this.#loaded!.annotations.declared.persistences.find((t) => t.id === id);
        return table ? { table, laid: null } : null;
      },
      called: (table) => tableLabel(table, (name) => this.#plot.names.of(name).whole),
      nameOf: (name) => this.#plot.names.of(name),
      looked: () => {},
      dragged: () => false,
      // Its foot's line holds the key alone, on as many lines as it needs.
      fitKey: () => {},
      stood: () => {},
      back: () => this.#renderKey(),
      laid: () => {},
      drew: () => {},
      label: (said) => {
        this.#tableSaid = said;
        this.#labelFrame();
      },
      escaped: () => false,
      wheelAtOnce: () => false,
      hint: () => {},
      tapped: () => {},
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
      recovered: (m) => this.forgetProblem(m),
    });
    this.#frame.addEventListener("keydown", (e) => {
      if (e.target !== this.#frame) return;
      if (this.#persistence.keydown(e)) e.stopPropagation();
      else if ((e.key === "Enter" || e.key === " ") && this.#tableOpens !== "") {
        // As Open does: the `for` view, the link, or the reference whose popover holds the inset.
        e.preventDefault();
        this.#open.click();
      }
    });
    this.#resize = new ResizeObserver(() => this.#sized());
    this.#intersect = new IntersectionObserver((seen) => {
      this.#inViewport = seen.some((s) => s.isIntersecting);
      this.#maybeSweep();
    });
  }

  override connectedCallback(): void {
    super.connectedCallback();
    this.#resize.observe(this);
    this.#lineRoom.observe(this.#line);
    this.#intersect.observe(this);
    addEventListener("beforeprint", this.#print);
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#resize.disconnect();
    this.#lineRoom.disconnect();
    this.#intersect.disconnect();
    removeEventListener("beforeprint", this.#print);
    this.#becameHidden();
    // Its decode goes with it; shown again, it binds again.
    this.#setAlias(this.#alias);
  }

  protected override left(): void {
    // The fold first, which the decode feeds.
    this.#persistence.letGo();
    this.#persistDecode?.close();
    this.#persistDecode = null;
  }

  #becameHidden(): void {
    if (this.#visible) this.#hiddenAt = performance.now();
    this.#visible = false;
    this.showsRecording(null);
    cancelAnimationFrame(this.#sweepFrame);
    this.#sweepFrame = 0;
  }

  #sized(): void {
    const shown = this.offsetWidth > 0 && this.offsetHeight > 0;
    if (!shown) {
      this.#becameHidden();
      return;
    }
    let fresh = false;
    if (!this.#visible) {
      this.#visible = true;
      this.showsRecording(this.getAttribute("src"));
      // A tap can close and reopen an inset as the finger lifts; that is not a new appearance.
      this.#sweepWanted = performance.now() - this.#hiddenAt >= REAPPEAR_MS;
      if (this.#sweepWanted) this.#plot.reveal = this.#plot.layout?.plotLeft ?? 0;
      else this.#plot.reveal = null;
      // A new appearance shows the whole span.
      fresh = this.#sweepWanted && this.#zoomed !== null;
      if (fresh) this.#zoomed = null;
    }
    const width = this.#frame.clientWidth;
    if (width > 0 && (width !== this.#width || fresh)) {
      this.#width = width;
      this.#frame.style.setProperty("--drawn", `${width}px`);
      this.#layout();
      this.#persistence.sized();
    }
    this.#bindAlias();
    this.#maybeSweep();
  }

  /** The canvas takes the new face in the frame the page's colours change, not the next. */
  protected override faceTurned(): void {
    super.faceTurned();
    this.#plot.drawNow();
  }

  protected override get storedColour(): Colour | null {
    return this.#loaded?.annotations.declared.view?.colour ?? null;
  }

  protected paletteChanged(): void {
    this.#plot.palette = this.palette;
    this.#layoutKey = "";
    this.#layout();
    this.#persistence.restyle();
    this.#renderKey();
    // Fonts that arrived come here too.
    this.#fitMeasure();
  }

  protected update(): void {
    const src = this.getAttribute("src");
    // A closed popover's inset shows nothing.
    if (this.#visible) this.showsRecording(src);
    if (!src) return;
    const annotations = this.getAttribute("annotations");
    const key = `${src}\n${annotations ?? ""}`;
    if (key !== this.#loadKey) {
      this.#loadKey = key;
      this.#setAlias(null);
      this.#persistDecode?.close();
      this.#persistDecode = null;
      this.#persistAnnotations = null;
      this.#loaded = null;
      this.#missing = null;
      this.#persistence.reload();
      this.clearProblems();
      this.forgetPersistences();
      this.#readSpans = [];
      sidecarAhead(src, annotations);
      const head = loadHead(src);
      this.opening(head);
      this.#loading = head
        .then(async (head) => ({ ...head, annotations: await this.#annotated(head.src, annotations) }))
        .then(
          (l) => {
            if (this.#loadKey !== key) return;
            this.#loaded = { ...l, source: this.insisting(l.source, () => this.#loadKey === key) };
            this.reportSidecar(l.annotations);
            this.#show();
            this.tellPersistences(this.persistences);
          },
          (e) => {
            // A load the inset has moved on from says nothing about the one it shows now. A failed
            // one is not kept: the next update tries again.
            if (this.#loadKey !== key) return;
            this.#loadKey = "";
            this.fail(e);
          },
        );
      return;
    }
    this.#show();
  }

  /** The load under way, or the last one; it never rejects. */
  #loading: Promise<void> = Promise.resolve();

  /** The ticks a bundled sidecar's annotations are read for while some are still to read. */
  #readSpans: [number, number][] = [];
  #readingMore = false;

  /** The annotations an inset needs before it draws, read as far as they must be: a bundled
   * sidecar's hand-written file, then the parts its annotation's span meets, a span of its own
   * length either side, or every part where the annotation is not among the hand-written ones. */
  async #annotated(src: URL, annotations: string | null) {
    const id = this.getAttribute("annotation");
    const hand = await loadAnnotations(src, annotations, null, [0, 0]);
    if (!hand.partial) return hand;
    const a = id ? hand.byId.get(id) : undefined;
    if (!a) return loadAnnotations(src, annotations, null, null);
    const span = this.#around(a);
    const list = await loadAnnotations(src, annotations, null, span);
    if (list.partial) this.#readSpans.push(span);
    return list;
  }

  /** The ticks to read annotations for about `a`: its span, and as much again either side, or
   * about a two-thousandth of the recording beside a point, as its default pad shows. */
  #around(a: Annotation): [number, number] {
    const end = a.end ?? a.start;
    const reach = Math.max(end - a.start, Math.ceil((this.#loaded?.info.length ?? 0) / 1000), 1000);
    return [a.start - reach, end + reach];
  }

  /** Reads more of a bundled sidecar's annotations, where some are still to read: every one for
   * an annotation not among those read, or those the span shown meets past what was read. */
  #readMore(): void {
    const l = this.#loaded;
    if (!l?.annotations.partial || this.#readingMore) return;
    const id = this.getAttribute("annotation");
    const v = this.#plot.layout ? this.#plot.target : null;
    let span: [number, number] | null;
    if (id && !l.annotations.byId.has(id)) span = null;
    else if (v && !this.#readSpans.some(([a, b]) => a <= v.start && v.end <= b)) {
      const w = v.end - v.start;
      span = [Math.floor(v.start - w), Math.ceil(v.end + w)];
    } else return;
    this.#readingMore = true;
    const key = this.#loadKey;
    void readAnnotations(l.src, this.getAttribute("annotations"), null, span)
      .then(
        (annotations) => {
          if (this.#loadKey !== key || !this.#loaded) return;
          if (span) this.#readSpans.push(span);
          this.#loaded = { ...this.#loaded, annotations };
          this.#show();
          this.tellPersistences(this.persistences);
        },
        // What was read stays; a span that failed is not asked for again until the view moves
        // past it, nor every annotation for one not found.
        (e) => {
          if (this.#loadKey !== key || !this.#loaded) return;
          this.#readSpans.push(span ?? [-Infinity, Infinity]);
          this.fail(named("TickwaveSidecarError", e instanceof Error ? e.message : String(e)));
        },
      )
      .finally(() => {
        this.#readingMore = false;
      });
  }

  /** Whether the sweep is playing. */
  get sweeping(): boolean {
    return this.#sweepFrame !== 0;
  }

  /** Resolves after the next frame drawn with every row's data, and for an alias of a decoded
   * item, its track's. */
  async settled(): Promise<void> {
    // What the page set in this task is taken up in a microtask queued before this one.
    await Promise.resolve();
    await this.#loading;
    await this.#finding;
    await this.landed();
    // A table shown in place of the timeline: its fold, and any refold a move asked for.
    if (this.#persistence.id !== null) return this.#persistence.settled();
    return this.#plot.whenSettled();
  }

  /** The id of the persistence view shown in place of the annotation, which comes back once this
   * is null (ANNOTATIONS.md, "Persistence"). Reflects the `persistence` attribute. */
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

  /** The window a table shows: `around`, or under `scale` as much time as the plot's `width` holds
   * at that scale (`windowAtScale`). */
  #persistHome(around: { start: number; end: number }, width: number): { start: number; end: number } {
    const scale = parseScale(this.getAttribute("scale"));
    const l = this.#loaded;
    if (!scale || !l) return around;
    return windowAtScale(around, (width * secondsValue(scale) * l.info.timebase.num) / l.info.timebase.den);
  }

  /** The decode a table's decoded anchors, alias span or paint come from, bound once asked. */
  #persistenceDecode(): ViewDecode | null {
    const l = this.#loaded;
    const target = l && decodeTarget(l.src);
    if (!l || !target) return null;
    this.#persistDecode ??= new ViewDecode(
      target,
      l.annotations.decode.analyses,
      [],
      { changed: () => {}, aliased: () => {}, failed: (e) => this.fail(e), recovered: (m) => this.forgetProblem(m) },
      { ladders: false },
    );
    return this.#persistDecode;
  }

  /** A printed page shows every inset whole, swept or not. */
  #print = () => {
    cancelAnimationFrame(this.#sweepFrame);
    this.#sweepFrame = 0;
    this.#sweepWanted = false;
    this.#plot.reveal = null;
    this.#plot.drawNow();
  };

  /** The span shown, `{start, end}` in ticks, or null before the inset has laid out. While a zoom
   * step eases, the span drawn; `zoomed` is where it is going. */
  get window(): { start: number; end: number } | null {
    return this.#plot.layout && this.#annotation ? { ...this.#plot.view } : null;
  }

  /** The span the reader has zoomed to, `{start, end}` in ticks, or null while the whole span shows.
   * The inset opens its recording there. */
  get zoomed(): { start: number; end: number } | null {
    return this.#zoomed && { ...this.#zoomed };
  }

  /** The annotation shown, once the recording is here. Setting it, to an id or an annotation, sets
   * the `annotation` attribute. */
  get annotation(): Annotation | null {
    return this.#annotation;
  }

  set annotation(v: string | { readonly id: string } | null) {
    this.reflect("annotation", typeof v === "object" ? v?.id : v);
  }

  #show(): void {
    const l = this.#loaded;
    if (!l) return;
    const id = this.getAttribute("annotation");
    const own = id ? (l.annotations.byId.get(id) ?? null) : null;
    // An alias of a decoded item, which the inset decodes itself.
    const pending = id && !own ? l.annotations.decode.pending.find((w) => w.alias.id === id) : undefined;
    // A decoded item cited directly, once no annotation can have the id: decoded as an alias with
    // no fields of its own.
    const direct = !!id && !own && !pending && !l.annotations.partial && citesItem(id, l.annotations.decode.analyses);
    const waiting = pending ?? (direct ? { place: 0, alias: citationAlias(id) } : undefined);
    if (waiting?.alias.id !== this.#alias?.id) this.#setAlias(waiting?.alias ?? null);
    const a = own ?? (waiting ? this.#aliasAnnotation() : null);
    // One inset can show annotation after annotation, a chart's popover for one: a missing one
    // stays in the notice only while it is the one asked for. One that may be in a part not read
    // is not missing until every part is.
    if (id && !own && !waiting && l.annotations.partial) {
      this.#readMore();
      return;
    }
    const absent = id && !own && !waiting ? `no annotation ${id}` : null;
    if (this.#missing !== null && this.#missing !== absent) this.forgetProblem(this.#missing);
    this.#missing = absent;
    if (absent) this.fail(new Error(absent));
    if (a?.id !== this.#annotation?.id) {
      this.#sweepWanted = true;
      this.#plot.reveal = this.#plot.layout?.plotLeft ?? 0;
      this.#zoomed = null;
    }
    this.#annotation = a;
    // An alias's caption and text are its own, in every state. A decoded item cited directly has
    // its item's label where the decode has it as the inset first lays out, else the citation, and
    // no text.
    const alias = pending?.alias;
    if (direct && this.#heldCaption === null && !this.#plot.decodeHeld) this.#heldCaption = a?.label || id;
    // A persistence view's label takes the header while it shows.
    const pid = this.getAttribute("persistence");
    const table = pid === null ? null : (l.annotations.declared.persistences.find((t) => t.id === pid) ?? null);
    this.#caption.textContent = table
      ? tableLabel(table, (name) => this.#plot.shownName({ name }))
      : alias
        ? alias.label || alias.id
        : direct
          ? (this.#heldCaption ?? id)
          : a
            ? (a.label ?? a.id)
            : "";
    const text = this.root.querySelector(".text") as HTMLElement;
    text.textContent = (alias ? alias.text : a?.text) ?? "";
    text.hidden = !text.textContent;
    // The page's channels, else the stored view's, as a view takes them; its span stays the
    // annotation's.
    const stored = l.annotations.declared.view?.channels;
    const { indices, missing } = channelIndices(l.info, parseChannels(this.getAttribute("channels")) ?? (stored ? [...stored] : null));
    for (const m of missing) this.fail(new Error(`no channel ${m}`));
    const pad = this.getAttribute("pad");
    this.attributeProblem("pad", pad !== null && parsePad(pad) === null ? unreadPad(pad) : null);
    const recordingKey = `${l.src.href}\n${indices.join(" ")}`;
    if (recordingKey !== this.#recordingKey) {
      this.#recordingKey = recordingKey;
      this.#zoomed = null;
      this.#plot.setRecording(l.source, l.info, indices);
      this.#layoutKey = "";
    }
    if (this.#plot.annotations !== l.annotations || recordingKey !== this.#overlaysKey) {
      this.#overlaysKey = recordingKey;
      this.#plot.overlays = overlaysIn(l.annotations.declared.overlays, (name) => channelIndex(l.info, name));
    }
    this.#plot.annotate(l.annotations);
    this.storedColourChanged();
    this.#plot.focus = a?.id ?? null;
    this.#readable = getComputedStyle(this).pointerEvents !== "none";
    if (this.#lit !== null && !l.annotations.byId.has(this.#lit)) this.clear();
    this.#layout();
    this.#renderNote();
    void this.#renderMeasure();
    this.#renderKey();
    this.#renderHit();
    this.#readMore();
    this.#persistence.sync(pid, true);
    // `scale` sets the home window: laid out again, a fold of a moved grid folds again.
    this.#persistence.sized();
  }

  // An alias of a decoded item ------------------------------------------------------------------

  /** Shows `alias`, or with null no alias: the last one's decode goes, and the first frame holds
   * until the new one's has bound and found its item, so the track has its rows from it. */
  #setAlias(alias: PendingAlias | null): void {
    this.#decode?.close();
    this.#decode = null;
    this.#alias = alias;
    this.#heldCaption = null;
    this.#cited = -1;
    this.#itemSpan = null;
    this.#finding = null;
    this.#laid = null;
    this.#onAnswers.clear();
    const plot = this.#plot;
    plot.decoded = NOTHING_DECODED;
    plot.decodeHeld = alias !== null;
    this.#note.hidden = true;
    this.#layoutKey = "";
    this.#bindAlias();
  }

  /** Binds the alias's decode, the first time the inset shows: its sidecar's own tables, so a
   * view's changed settings never reach it. Then finds its item, and lets the first frame draw. */
  #bindAlias(): void {
    const l = this.#loaded;
    const alias = this.#alias;
    if (!l || !alias || this.#decode || !this.#visible) return;
    const target = decodeTarget(l.src);
    if (!target) {
      this.fail(new Error(`${alias.id} cites a decoded item, and only a .tickwave recording is decoded`));
      this.#plot.decodeHeld = false;
      this.#layoutKey = "";
      this.#layout();
      return;
    }
    // It shows one item's span: the finest levels count its windows as the ladders do, without
    // the coarser levels that draw a recording zoomed out.
    const decode = new ViewDecode(
      target,
      l.annotations.decode.analyses,
      [{ place: 0, alias }],
      {
        changed: () => {
          if (this.#decode === decode) this.#answers();
        },
        aliased: () => {
          if (this.#decode !== decode) return;
          this.#show();
          for (const f of [...this.#onAnswers]) f();
        },
        failed: (e, again) => {
          if (this.#decode !== decode) return;
          this.fail(e);
          // What is read again, the first frame waits for: it lays the inset out once.
          if (!again) for (const f of [...this.#onAnswers]) f(true);
        },
        recovered: (m) => this.forgetProblem(m),
      },
      { ladders: false },
    );
    this.#decode = decode;
    this.#finding = decode.ready
      .then(async (bound) => {
        if (this.#decode !== decode || !bound) return;
        this.#cited = decode.aliases?.annotations[0]?.analysis ?? -1;
        const info = bound.analyses.analyses[this.#cited];
        this.#plot.decoded = { ...this.#plot.decoded, specs: info ? [specOf(info)] : [] };
        // A current alias has its item's span, and a missing one its anchor; a pending one's item
        // may be in a window decoded ahead of the pass.
        if (decode.aliases?.annotations[0]?.look === "pending") await this.#find(decode, alias);
        // A decoded item cited directly, whose alias is the citation itself, keeps the caption its
        // first frame has. A window the find derived from the record's checkpoints resolved it;
        // otherwise the frame waits a while for the pass.
        const resolving = alias.id === alias.ref ? this.#resolved(decode, CAPTION_WAIT_MS) : null;
        if (info) await this.#fit(decode, specOf(info));
        await resolving;
      })
      .catch((e: unknown) => {
        if (this.#decode === decode && !isAbort(e)) this.fail(e);
      })
      .then(() => {
        // Found, or failed and reported: the first frame draws.
        if (this.#decode !== decode) return;
        this.#plot.decodeHeld = false;
        this.#layoutKey = "";
        this.#show();
      });
  }

  /** The alias's item, where a window holds it: asked with the span the inset shows the alias over
   * at its anchor and the plot's width, then from each window the decode answers for it, as a
   * view's `selectedItem` finds one (`ViewDecode.follow`). */
  async #find(decode: ViewDecode, alias: PendingAlias): Promise<void> {
    const layout = this.#plot.layout;
    const l = this.#loaded;
    const own = l && layout ? this.#window(l.info, this.#aliasAnnotation(false)) : null;
    const width = layout ? layout.plotRight - layout.plotLeft : Math.max(1, this.#width);
    const shown: Shown | undefined = own ? { ...own, width } : undefined;
    const c = await decode.follow(
      alias.ref,
      () => shown,
      async (start, end) => {
        const columns: Columns = { x0: start, per: (end - start) / width, count: Math.ceil(width) };
        // Asked to find the item, not drawn: the first frame's window keeps no lane from it.
        decode.ask({ start, end }, width, columns, this.#plot.bitPx(), false);
        await this.#answered(decode, { start, end });
        return this.#decode === decode;
      },
    );
    if (this.#decode !== decode) return;
    const found = c && c.analysis !== undefined ? c.selected : null;
    this.#itemSpan = found && { start: found.start, end: found.end, frameEnd: found.frameEnd };
  }

  /** Lays the track out from what the inset's span holds, before its first frame: only the rows
   * the decode's answer for the span holds an item in, each as many lanes high as its items take
   * (`windowLayout`), asked for as the plot asks once it draws. The layout holds from then on, so
   * nothing moves as the inset zooms within its span. A span the decode skipped says nothing of
   * its items: the track keeps every row. */
  async #fit(decode: ViewDecode, spec: TrackSpec): Promise<void> {
    // Laid out again with the track's every row, so the span is asked for at the width the first
    // frame asks for it, where the rows kept leave the names column as wide.
    this.#layoutKey = "";
    this.#layout();
    const l = this.#loaded;
    const layout = this.#plot.layout;
    const w = l && layout ? this.#window(l.info, this.#aliasAnnotation(false)) : null;
    if (!w || !layout) return;
    const width = layout.plotRight - layout.plotLeft;
    decode.ask(w, width, trackColumns(w, width), this.#plot.bitPx());
    await this.#answered(decode, w);
    const lane = this.#decode === decode ? decode.answers[this.#cited]?.lane : undefined;
    if (!lane || lane.skipped) return;
    this.#laid = windowLayout(spec, lane);
    this.#plot.decoded = { ...this.#plot.decoded, specs: [this.#laid.spec] };
    this.#answers();
  }

  /** Resolves once `decode` holds the cited analysis's answer for `window`, or every one, has
   * failed, or has gone. */
  #answered(decode: ViewDecode, window: { start: number; end: number }): Promise<void> {
    return new Promise((resolve) => {
      const check = (failed = false) => {
        if (!failed && this.#decode === decode && !decode.holds(this.#cited, window) && !decode.settled(window)) return;
        this.#onAnswers.delete(check);
        resolve();
      };
      this.#onAnswers.add(check);
      check();
    });
  }

  /** Resolves once the alias stands other than pending in `decode`, `decode` has failed or gone,
   * or `ms` have passed. */
  #resolved(decode: ViewDecode, ms: number): Promise<void> {
    return new Promise((resolve) => {
      const done = () => {
        clearTimeout(timer);
        this.#onAnswers.delete(check);
        resolve();
      };
      const check = (failed = false) => {
        if (failed || this.#decode !== decode || this.#state()?.look !== "pending") done();
      };
      const timer = setTimeout(done, ms);
      this.#onAnswers.add(check);
      check();
    });
  }

  /** An answer for the cited analysis as the inset's track lays it out. */
  #onLayout(a: TrackAnswer | null): TrackAnswer | null {
    const laid = this.#laid;
    return a && laid ? { ...a, lane: laidOut(a.lane, laid) } : a;
  }

  /** The answers `d` keeps under its last, the cited analysis's alone, laid out as the track is. */
  #keptOf(d: ViewDecode): KeptAnswers | null {
    const kept = d.kept;
    if (!kept || this.#cited < 0) return null;
    const layers = kept.layers.map((l) => ({ window: l.window, answers: [this.#onLayout(l.answers[this.#cited] ?? null)] }));
    return { layers, under: kept.under };
  }

  /** The decode answered: its track draws the cited analysis's answer. */
  #answers(): void {
    const d = this.#decode;
    if (!d) return;
    const answers = this.#cited >= 0 ? [this.#onLayout(d.answers[this.#cited])] : [];
    this.#plot.decoded = { ...this.#plot.decoded, answers, kept: this.#keptOf(d), paint: d.paint };
    this.#plot.invalidate();
    for (const f of [...this.#onAnswers]) f();
  }

  /** The alias as the inset shows it: resolved, while current; else its own fields over its item's
   * span where a window holds it, pale until the pass reaches it, or at its anchor. Null until
   * its item is looked for. */
  #aliasAnnotation(held = this.#plot.decodeHeld): Annotation | null {
    const state = this.#state();
    if (!state || held) return null;
    const a = fromCore(state.annotation);
    if (state.look === "current") return a;
    const span = this.#itemSpan;
    return span ? { ...a, start: span.start, end: span.end } : a;
  }

  #state(): AliasAnnotation | null {
    return (this.#alias && this.#decode?.aliases?.annotations[0]) ?? null;
  }

  /** Over the track rows, which keep their room: where the item stands while no window holds it,
   * or why it is missing, in the decode's words. */
  #renderNote(): void {
    const state = this.#state();
    const l = this.#plot.layout;
    const say = !state || this.#plot.decodeHeld || !l ? null : state.look === "missing" || (state.look === "pending" && !this.#itemSpan) ? state.state : null;
    this.#note.hidden = say === null;
    if (say === null || !l) return;
    this.#note.firstElementChild!.textContent = say;
    this.#note.classList.toggle("missing", state!.look === "missing");
    const places = l.decoded.flatMap((r) => r.places);
    const last = places.at(-1);
    const top = places[0]?.top ?? 0;
    const bottom = last ? last.top + last.height : l.height;
    this.#note.style.top = `${top}px`;
    this.#note.style.height = `${bottom - top}px`;
    this.#note.style.left = `${l.plotLeft}px`;
  }

  #layout(): void {
    const l = this.#loaded;
    if (!l || !this.palette || this.#width <= 0) return;
    // The lane shows only the annotations inside the span, and its height depends on whether
    // there are any, so the filter is set before the layout.
    const inside = this.#inside(l);
    this.#plot.laneFilter = inside;
    const key = `${this.#recordingKey}\t${this.#width}\t${inside.size > 0}`;
    if (key !== this.#layoutKey) {
      this.#layoutKey = key;
      this.#plot.resize(this.#width, null);
    }
    this.rowsDrawn(this.#plot.layout!);
    this.#caption.parentElement!.classList.toggle("held", this.#alias !== null && this.#plot.held);
    const w = this.#window(l.info);
    if (w) {
      this.#zoomed = this.#zoomed && this.#inSpan(this.#zoomed);
      // An ease to the span shown goes on: a read landing during it lays the inset out again.
      const to = this.#zoomed ?? w;
      const t = this.#plot.target;
      if (!this.#plot.easing || t.start !== to.start || t.end !== to.end) this.#plot.view = to;
    }
    if (this.#sweepWanted && this.#plot.reveal !== null) this.#plot.reveal = this.#plot.layout!.plotLeft;
    this.#plot.invalidate();
    this.#renderHit();
    this.#maybeSweep();
  }

  /** Annotations wholly inside the span, other than the span's own. */
  #inside(l: Loaded): Set<string> {
    const a = this.#annotation;
    const ids = new Set<string>();
    if (!a || a.end === null) return ids;
    const names = new Set(this.#plot.tracks.map((t) => t.channel.name));
    for (const b of l.annotations.list) {
      if (b.id === a.id || b.id === a.ref || b.end === null) continue;
      if (b.start >= a.start && b.end <= a.end && (b.channels === null || b.channels.some((c) => names.has(c)))) ids.add(b.id);
    }
    return ids;
  }

  /** The span the inset shows for annotation `a`, its pad either side, or its scale's from its
   * start. */
  #window(info: RecordingInfo, a = this.#annotation): { start: number; end: number } | null {
    const layout = this.#plot.layout;
    if (!a || !layout) return null;
    const end = a.end ?? (a.id === this.#alias?.id ? this.#itemSpan?.frameEnd : null) ?? a.start;
    const pad = parsePad(this.getAttribute("pad")) ?? DEFAULT_PAD;
    const padded = insetWindow(a.start, end, info.length, "fraction" in pad ? { share: pad.fraction } : { ticks: toTicks(pad.time, info.timebase) });
    const scale = parseScale(this.getAttribute("scale"));
    if (scale) {
      const perPx = (secondsValue(scale) * info.timebase.num) / info.timebase.den;
      return { start: padded.start, end: padded.start + (layout.plotRight - layout.plotLeft) * perPx };
    }
    return padded;
  }

  // Zoom ------------------------------------------------------------------------------------------

  /** `v` moved and widened to lie within the inset's own span; null where it takes in all of it. */
  #inSpan(v: { start: number; end: number }): { start: number; end: number } | null {
    const w = this.#loaded ? this.#window(this.#loaded.info) : null;
    if (!w) return null;
    const span = Math.max(this.#plot.minSpan, v.end - v.start);
    if (span >= w.end - w.start) return null;
    // A span already inside comes back as it is, so laying the inset out again leaves an ease to
    // it alone.
    if (span === v.end - v.start && v.start >= w.start && v.end <= w.end) return v;
    const start = Math.min(Math.max(w.start, (v.start + v.end) / 2 - span / 2), w.end - span);
    return { start, end: start + span };
  }

  /** Shows `v`, within the inset's span, at once or eased there, and reads again at the pointer. */
  #zoomTo(v: { start: number; end: number }, ease = false): void {
    const w = this.#loaded ? this.#window(this.#loaded.info) : null;
    if (!w) return;
    this.#zoomed = this.#inSpan(v);
    if (ease) this.#plot.easeTo(this.#zoomed ?? w, EASE_MS);
    else this.#plot.view = this.#zoomed ?? w;
    this.#renderHit();
    // The notes take their places in the new span before the pointer finds one.
    this.#plot.drawNow();
    if (this.#pointer) this.#pointAt(this.#pointer);
  }

  /**
   * Zooms by `factor` (above 1 zooms out) from where the span is going, keeping tick `at` where it
   * is there: a step during an ease goes on from where the last one was going, and the span drawn
   * eases there from where it is, unless the reader asked for reduced motion, read at each step.
   */
  #zoomBy(factor: number, at: number): void {
    const { start, end } = this.#plot.target;
    const span = Math.max(this.#plot.minSpan, (end - start) * factor);
    const f = (at - start) / (end - start);
    this.#zoomTo({ start: at - f * span, end: at - f * span + span }, !reducedMotion());
  }

  /** Moves along the span by `ticks` from where it is going: at once, or with `glide`, as an arrow
   * key does, eased there as a zoom step is, unless the reader asked for reduced motion. */
  #panBy(ticks: number, glide = false): void {
    const { start, end } = this.#plot.target;
    this.#zoomTo({ start: start + ticks, end: end + ticks }, glide && !reducedMotion());
  }

  /** The tick at `x`, in the plot's coordinates, in the span the inset is going to. */
  #targetTickAt(x: number): number {
    const l = this.#plot.layout!;
    const { start, end } = this.#plot.target;
    return start + ((x - l.plotLeft) / (l.plotRight - l.plotLeft)) * (end - start);
  }

  /** Ctrl or Cmd with the wheel, and a trackpad's pinch, zoom about the pointer. Zoomed in, a
   * sideways swipe or Shift with the wheel moves along the span. Otherwise the page scrolls. */
  #wheeled(e: WheelEvent): void {
    const l = this.#plot.layout;
    if (!l || !this.#loaded) return;
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? l.width : 1;
    const dx = e.deltaX * unit;
    const dy = e.deltaY * unit;
    const p = this.#local(e);
    if (e.ctrlKey || e.metaKey) {
      e.preventDefault();
      this.#pointer = p;
      this.#zoomBy(Math.exp(dy * 0.004), this.#targetTickAt(p.x));
    } else if (this.#zoomed && (e.shiftKey || Math.abs(dx) > Math.abs(dy))) {
      e.preventDefault();
      this.#pointer = p;
      this.#panBy((Math.abs(dx) > Math.abs(dy) ? dx : dy) * this.#plot.perPx);
    }
  }

  /** Moves the span with a drag under way; true if `e` belongs to one past DRAG_PX. The tick under
   * the pointer as the drag began stays under it. */
  #dragMoved(e: PointerEvent): boolean {
    const d = this.#drag;
    const l = this.#plot.layout;
    if (!d || d.id !== e.pointerId || !l) return false;
    const p = this.#local(e);
    if (!d.moved && Math.hypot(p.x - d.x, p.y - d.y) < DRAG_PX) return false;
    if (!d.moved) {
      d.moved = true;
      this.#hit.setPointerCapture(e.pointerId);
      this.#hit.classList.add("panning");
    }
    const shift = ((p.x - d.x) * (d.view.end - d.view.start)) / (l.plotRight - l.plotLeft);
    this.#pointerType = e.pointerType;
    this.#pointer = p;
    this.#zoomTo({ start: d.view.start - shift, end: d.view.end - shift });
    return true;
  }

  /** Takes a finger down; true if it begins a pinch, or comes after one, rather than pointing. */
  #fingerDown(e: PointerEvent): boolean {
    if (this.#fingers.size >= 2) return true;
    this.#fingers.set(e.pointerId, this.#local(e).x);
    if (this.#fingers.size < 2) return false;
    const [a, b] = [...this.#fingers.values()];
    this.#pinch = { distance: Math.abs(a - b) || 1, mid: (a + b) / 2, view: { ...this.#plot.view } };
    this.#drag = null;
    this.#hit.classList.remove("panning");
    this.clear();
    return true;
  }

  /** Two fingers zoom by their spread, and the tick under their middle stays under it. */
  #pinchMoved(): void {
    const p = this.#pinch;
    const l = this.#plot.layout;
    if (!p || !l || this.#fingers.size !== 2) return;
    const [a, b] = [...this.#fingers.values()];
    const span = ((p.view.end - p.view.start) * p.distance) / (Math.abs(a - b) || 1);
    const width = l.plotRight - l.plotLeft;
    const anchor = p.view.start + ((p.mid - l.plotLeft) / width) * (p.view.end - p.view.start);
    const start = anchor - (((a + b) / 2 - l.plotLeft) / width) * span;
    this.#zoomTo({ start, end: start + span });
  }

  #maybeSweep(): void {
    // A table shown grows its fold in the sweep's place.
    if (this.#persistence.id !== null) {
      cancelAnimationFrame(this.#sweepFrame);
      this.#sweepFrame = 0;
      this.#sweepWanted = false;
      this.#plot.reveal = null;
      return;
    }
    if (!this.#visible || !this.#loaded || !this.#annotation || !this.#plot.layout) return;
    const id = `${this.#loadKey}\n${this.#annotation.id}`;
    // Resizes and scrolls ask again and again; a plot that never settles, after a failed read,
    // would collect a waiter each time.
    if (this.#awaiting === id) return;
    this.#awaiting = id;
    void this.#plot.whenSettled().then(() => {
      if (this.#awaiting === id) this.#awaiting = "";
      if (!this.#visible || this.#annotation === null || `${this.#loadKey}\n${this.#annotation.id}` !== id) return;
      if (this.#ready !== id) {
        this.#ready = id;
        this.emit("tickwave-ready", { annotation: this.#annotation.id, height: this.offsetHeight });
      }
      if (!this.#sweepWanted || this.#sweepFrame) return;
      if (!parseSweep(this.getAttribute("sweep")) || reducedMotion()) {
        this.#sweepWanted = false;
        this.#plot.reveal = null;
        this.#plot.invalidate();
        return;
      }
      // Below the fold, the sweep waits until the reader scrolls to it.
      if (!this.#inViewport) return;
      this.#sweepWanted = false;
      const t0 = performance.now();
      const step = (now: number) => {
        const layout = this.#plot.layout;
        if (!layout) return;
        const f = Math.min(1, Math.max(0, (now - t0) / SWEEP_MS));
        this.#plot.reveal = f >= 1 ? null : layout.plotLeft + (layout.plotRight - layout.plotLeft) * f;
        this.#plot.drawNow();
        this.#sweepFrame = f >= 1 ? 0 : requestAnimationFrame(step);
      };
      this.#sweepFrame = requestAnimationFrame(step);
    });
  }

  async #renderMeasure(): Promise<void> {
    const seq = ++this.#measureSeq;
    const l = this.#loaded;
    const a = this.#annotation;
    this.#measure.textContent = "";
    const asks = !!l && !!a?.measure && a.end !== null;
    this.#measure.hidden = !asks;
    // An alias's line is held in every state: its measure comes with its item.
    this.#line.hidden = !asks && !(l && a && this.#readable) && !this.#alias;
    if (!l || !a?.measure || a.end === null) return;
    const ch = l.info.channels.findIndex((c) => c.name === a.measure!.channel);
    if (ch < 0 || l.info.channels[ch].kind !== "digital") {
      this.fail(new Error(`annotation ${a.id} measures ${a.measure.channel}, which is not a digital channel`));
      return;
    }
    try {
      const edges = await sourceEdges(l.source, ch, l.info.channels[ch], a.start, a.end);
      if (seq !== this.#measureSeq) return;
      this.#measure.innerHTML = measureText(a.measure.what, a.measure.channel, edges, l.info.timebase);
      this.#fitMeasure();
    } catch (e) {
      if (!isAbort(e)) this.fail(e);
    }
  }

  // Pointing, keys and opening ---------------------------------------------------------------------

  /** The view `for` names, if it is one. */
  get #view(): TickwaveView | null {
    const el = byId(this, this.getAttribute("for"));
    return el?.localName === "tickwave-view" ? (el as TickwaveView) : null;
  }

  /** The reference whose popover holds this inset, if its `for` names a view: it opens that view on
   * a click the inset doesn't take. */
  get #opener(): Element | null {
    const root = this.closest("[popover]")?.getRootNode();
    const owner = root instanceof ShadowRoot ? root.host : null;
    if (owner?.localName !== "tickwave-ref") return null;
    return byId(owner, owner.getAttribute("for"))?.localName === "tickwave-view" ? owner : null;
  }

  /** The note lit by the pointer or the keys, if any. */
  get lit(): string | null {
    return this.#lit;
  }

  /**
   * `href` with the recording, its sidecar, the annotation `id` where there is one, the persistence
   * view `table` where one shows, else, zoomed in, the `window`, as its parameters, the others it
   * has kept. A recording on the same site goes in by its path, relative where it lies under that
   * page's folder; another site's whole.
   */
  #address(id: string | null, table: string | null): string | null {
    const href = this.getAttribute("href");
    const src = this.getAttribute("src");
    if (href === null || !src) return null;
    const to = new URL(href, document.baseURI);
    const folder = to.pathname.slice(0, to.pathname.lastIndexOf("/") + 1);
    const from = (u: string) => {
      const x = new URL(u, document.baseURI);
      if (x.origin !== to.origin) return x.href;
      return (x.pathname.startsWith(folder) ? x.pathname.slice(folder.length) : x.pathname) + x.search;
    };
    to.searchParams.set("src", from(src));
    const annotations = this.getAttribute("annotations");
    if (annotations) to.searchParams.set("annotations", from(annotations));
    else to.searchParams.delete("annotations");
    if (id) to.searchParams.set("annotation", id);
    else to.searchParams.delete("annotation");
    if (table) to.searchParams.set("persistence", table);
    else to.searchParams.delete("persistence");
    // Whole ticks that take in the zoomed span; the window reads no ticks before the first.
    const z = table ? null : this.#zoomed;
    if (z) to.searchParams.set("window", `${Math.max(0, Math.floor(z.start))} ${Math.ceil(z.end)}`);
    else to.searchParams.delete("window");
    return to.href;
  }

  /**
   * The part over the plot: shown where a reader can point at the inset; a link to `href` at the lit
   * note, or the inset's own annotation, unless `for` names a view; one Tab stop, except in a
   * popover, whose opener holds the focus.
   */
  #renderHit(): void {
    const hit = this.#hit;
    const a = this.#annotation;
    hit.hidden = !this.#readable || !a;
    const id = this.#lit ?? a?.id ?? null;
    const view = this.#view;
    // The persistence view shown, which Open opens where it shows one.
    const pid = this.getAttribute("persistence");
    const table = pid !== null && this.#loaded?.annotations.declared.persistences.some((t) => t.id === pid) ? pid : null;
    const address = (id || table) && !view ? this.#address(id, table) : null;
    if (address && id) hit.href = address;
    else hit.removeAttribute("href");
    const opens = !!address || !!view || this.#opener !== null;
    hit.classList.toggle("opens", opens);
    const open = this.#open;
    open.hidden = (table ? !this.#readable : hit.hidden) || !opens;
    this.#tableOpens = !table || open.hidden ? "" : address ? tr("Enter opens it on its page.") : tr("Enter opens it in the view.");
    this.#labelFrame();
    if (address) {
      open.href = address;
      open.removeAttribute("role");
    } else {
      open.removeAttribute("href");
      open.setAttribute("role", "button");
    }
    open.setAttribute("aria-label", tr("Open the recording"));
    const popped = this.closest("[popover]") !== null;
    if (popped) hit.setAttribute("tabindex", "-1");
    else if (address) hit.removeAttribute("tabindex");
    else hit.tabIndex = 0;
    if (address || popped) hit.removeAttribute("role");
    else hit.setAttribute("role", view ? "button" : "group");
    hit.setAttribute("aria-label", a ? (a.label ?? a.id) : "");
    const notes = this.#plot.laneNotes().length > 0;
    hit.setAttribute(
      "aria-description",
      notes
        ? tr("The up and down arrow keys zoom, and left and right move along it; Shift with left and right steps through its parts.")
        : tr("The up and down arrow keys zoom, and left and right move along it."),
    );
  }

  /** Marks where a click, Enter or Open opens the recording, on an inset that opens one: the lit
   * note, or with no note lit, the span shown while the keys' focus is on the inset or the pointer or
   * focus is on Open. */
  #mark(): void {
    const cue = this.#opensAt;
    const l = this.#plot.layout;
    const note = this.#lit ? this.#loaded?.annotations.byId.get(this.#lit) : undefined;
    const focused = this.#hit.matches(":focus-visible") || this.#open.matches(":hover, :focus-visible");
    const opens = this.#hit.classList.contains("opens") && !this.#hit.hidden;
    const last = l?.rows.at(-1);
    const x = !l ? NaN : note ? Math.max(l.plotLeft, this.#plot.xAt(note.start)) : l.plotLeft;
    if (!l || !last || !opens || (!note && !focused) || !(x < l.plotRight)) {
      cue.hidden = true;
      return;
    }
    cue.hidden = false;
    // On the last row, clear of the notes' labels above the traces.
    cue.style.left = `${Math.max(l.plotLeft, Math.min(x, l.plotRight - cue.offsetWidth))}px`;
    cue.style.top = `${last.top + last.height - cue.offsetHeight - 2}px`;
  }

  /** A pointer's place in the plot's coordinates. */
  #local(e: PointerEvent | WheelEvent): { x: number; y: number } {
    const box = this.#plot.canvas.getBoundingClientRect();
    return { x: e.clientX - box.left, y: e.clientY - box.top };
  }

  #point(e: PointerEvent): void {
    this.#pointerType = e.pointerType;
    this.#pointAt(this.#local(e));
  }

  /** What lies at `p`: a note lights, a row reads the pulse or the value there. */
  #pointAt(p: { x: number; y: number }): void {
    const l = this.#plot.layout;
    if (!l || !this.#loaded) return;
    this.#pointer = p;
    const hit = this.#plot.hit(p.x, p.y);
    const row = hit.area === "row" ? hit.row : null;
    if (row !== this.#plot.hoverRow) {
      this.#plot.hoverRow = row;
      this.#plot.invalidate();
    }
    if (hit.area === "lane" && hit.note) {
      this.#prober.pointer = null;
      this.#prober.hide();
      this.#light(hit.note.id);
      return;
    }
    this.#light(null);
    this.#prober.pointer = p;
    this.#prober.probe();
  }

  /** Lights note `id`, or none, and reads it in the line; the keys also have it said. */
  #light(id: string | null, said = false): void {
    if (this.#plot.hoverNote !== id) {
      this.#plot.hoverNote = id;
      this.#plot.invalidate();
    }
    if (this.#lit === id && !said) return;
    this.#lit = id;
    this.#renderHit();
    this.#mark();
    const a = id ? this.#loaded?.annotations.byId.get(id) : undefined;
    if (!a || !this.#loaded) {
      this.#read(null);
      return;
    }
    const items: Item[] = [[["", a.label ?? a.id]]];
    if (a.end !== null) items.push([["figures", formatInterval(a.end - a.start, this.#loaded.info.timebase, readingStep(this.#loaded.info))]]);
    const look = a.paint && this.palette ? roleLook(this.palette, this.#loaded.annotations.declared.roles, a.paint) : null;
    if (look) items.push([["what", look.label]]);
    this.#read(items);
    if (said) this.#said.textContent = items.map((i) => i.map(([, t]) => t).join("")).join(", ");
  }

  /** What the prober reads at the pointer, in the line. */
  #probed(r: Probed | null): void {
    const l = this.#loaded;
    const track = r ? this.#plot.trackOf(r.row) : undefined;
    if (!r || !l || !track) {
      if (this.#lit === null) this.#read(null);
      return;
    }
    const name: Item = [["what", this.#plot.shownName(track.channel)]];
    if (r.kind === "text" && r.traces) {
      // An overlaid row's every trace, its name and its value.
      this.#read(r.traces.map((t, k): Item => [["what", t.name], ["", " "], ["", saidRead(r.lines[k])]]));
      return;
    }
    if (r.kind === "text") {
      // The ask to zoom in says how, in one item after the figures, where the line has room.
      const lines = r.lines.filter((t) => t !== ZOOM_IN);
      const items = [name, ...lines.map((t): Item => [[LEVELS.includes(t) ? "level" : "", saidRead(t)]])];
      if (lines.length < r.lines.length) items.push([["what", this.#pointerType === "touch" ? tr("pinch to measure") : tr("{command} + scroll to measure", { command: zoomKey() })]]);
      this.#read(items);
      return;
    }
    const f = r.figures;
    const items: Item[] = [[...name, ["", " "], ["level", saidRead(f.level)], ["", " "], ["figures", f.width]]];
    const a = this.#annotation;
    const start = r.pulse.start;
    if (a && start) {
      const d = start.axis - a.start;
      const parts = d < 0 ? trParts("starts {time} before") : trParts("starts {time} in");
      items.push(figured(parts, formatInterval(Math.abs(d), l.info.timebase, readingStep(l.info, [track.index]))));
    }
    if (f.period) items.push(figured(trParts("period {period}"), f.period));
    if (f.frequency) items.push([["figures", f.frequency]]);
    if (f.duty) items.push(figured(trParts("duty {duty}"), f.duty));
    if (f.inverseWidth) items.push(figured(trParts("1/width {inverse}"), f.inverseWidth));
    if (r.lost.before) items.push([["what", tr("edges lost before")]]);
    if (r.lost.after) items.push([["what", tr("edges lost after")]]);
    this.#read(items);
  }

  /** Shows the measure's parts the line holds whole, the figure always. Not while the line reads:
   * the measure is hidden then, and #read(null) fits it as it comes back. */
  #fitMeasure(): void {
    if (!this.#line.classList.contains("reads")) fitParts(this.#line, this.#measure.children as HTMLCollectionOf<HTMLElement>, 1);
  }

  /** The reading in the line, in place of the measure, as many whole items as fit; null for none. */
  #read(items: readonly Item[] | null): void {
    const r = this.#reading;
    if (!items) {
      this.#line.classList.remove("reads");
      r.replaceChildren();
      this.#fitMeasure();
      return;
    }
    r.replaceChildren(
      ...items.map((item) => {
        const span = document.createElement("span");
        for (const [cls, text] of item) {
          const piece = cls ? Object.assign(document.createElement("span"), { className: cls, textContent: text }) : text;
          if (cls === "level") {
            Object.assign((piece as HTMLElement).dataset, { high: saidRead("high"), low: saidRead("low") });
            (piece as HTMLElement).replaceChildren(Object.assign(document.createElement("span"), { textContent: text }));
          }
          span.append(piece);
        }
        return span;
      }),
    );
    this.#line.classList.add("reads");
    while (r.childElementCount > 1 && this.#line.scrollWidth > this.#line.clientWidth) r.lastElementChild!.remove();
  }

  /**
   * Answers an arrow key as the inset's own: up and down zoom in and out, left and right move along
   * the span, and Shift with left or right steps through the notes. True if it answered.
   */
  arrowKey(e: KeyboardEvent): boolean {
    if (browserKey(e)) return false;
    const { start, end } = this.#plot.target;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      const dir = e.key === "ArrowRight" ? 1 : -1;
      if (e.shiftKey) this.#step(dir);
      else this.#panBy(dir * (end - start) * 0.125, true);
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      // About the lit note, which stays where it is, or else the middle.
      const a = this.#lit ? this.#loaded?.annotations.byId.get(this.#lit) : undefined;
      const at = a ? (a.start + (a.end ?? a.start)) / 2 : (start + end) / 2;
      this.#zoomBy(e.key === "ArrowUp" ? 1 / 1.6 : 1.6, at);
    } else return false;
    return true;
  }

  /** Lights the next note in time (`dir` 1) or the one before, and has it said. */
  #step(dir: 1 | -1): void {
    // Until it is laid out, the lane has the whole sidecar's notes.
    if (!this.#loaded || !this.#plot.layout) return;
    const notes = [...this.#plot.laneNotes()].sort((x, y) => x.start - y.start || (x.end ?? x.start) - (y.end ?? y.start));
    if (notes.length === 0) return;
    const at = notes.findIndex((a) => a.id === this.#lit);
    const n = notes[at < 0 ? (dir > 0 ? 0 : notes.length - 1) : Math.max(0, Math.min(notes.length - 1, at + dir))];
    this.#pointer = null;
    this.#prober.pointer = null;
    this.#prober.hide();
    // Zoomed in, the span moves to the note: at its width, or wider to take the note in whole.
    const v = this.#plot.target;
    const end = n.end ?? n.start;
    if (this.#zoomed && (n.start < v.start || end > v.end)) {
      const span = Math.max(v.end - v.start, (end - n.start) * 1.25);
      const mid = (n.start + end) / 2;
      this.#zoomTo({ start: mid - span / 2, end: mid + span / 2 });
    }
    this.#light(n.id, true);
  }

  /** Lights nothing and reads nothing. */
  clear(): void {
    this.#pointer = null;
    this.#prober.pointer = null;
    this.#prober.hide();
    if (this.#plot.hoverRow !== null) {
      this.#plot.hoverRow = null;
      this.#plot.invalidate();
    }
    this.#light(null);
    this.#said.textContent = "";
  }

  /** Opens `for`'s view at the lit note or the inset's annotation, over the zoomed span if there is
   * one, or at the persistence view the inset shows; true if it did. */
  #openView(): boolean {
    const view = this.#view;
    const table = this.#persistence.id;
    if (view && table !== null) {
      this.#openTable(view, table);
      return true;
    }
    const id = this.#lit ?? this.#annotation?.id;
    if (!view || !id) return false;
    void view.reveal(id, this.zoomed);
    return true;
  }

  /** Shows `table` in `view` and brings the view into sight, the focus on its plot: at the inset's
   * annotation where it has one, as Open does for that, else where it stands. */
  #openTable(view: TickwaveView, table: string): void {
    view.persistence = table;
    const id = this.#annotation?.id;
    if (id) {
      void view.reveal(id);
      return;
    }
    // The view's plot takes the focus once it has drawn, unless the focus has moved meanwhile, as
    // `reveal` has it: from the frame, from Open, or from nothing where a click focuses no link.
    const from = deepActiveElement();
    view.open = true;
    intoSight(view, { block: "nearest", behavior: reducedMotion() ? "auto" : "smooth" });
    void view.settled().then(() => {
      if (deepActiveElement() === from) view.focus({ preventScroll: true });
    });
  }

  /** The frame's name and role while a table shows, when it takes the keys and the timeline's link
   * under it hides: a group, as a view's plot is, its name saying what Enter opens. */
  #labelFrame(): void {
    const frame = this.#frame;
    if (this.#tableSaid === null) {
      for (const a of ["aria-label", "tabindex", "role", "aria-roledescription"]) frame.removeAttribute(a);
      return;
    }
    frame.setAttribute("aria-label", this.#tableOpens ? `${this.#tableSaid} ${this.#tableOpens}` : this.#tableSaid);
    frame.setAttribute("role", "group");
    frame.setAttribute("aria-roledescription", tr("capture"));
    frame.tabIndex = 0;
  }

  #clicked(e: MouseEvent): void {
    const touch = this.#touch;
    this.#touch = false;
    if (this.#dragged) {
      this.#dragged = false;
      e.preventDefault();
      return;
    }
    // A tap lights a note or reads a pulse; a tap on the note already lit opens at it.
    if (touch && (this.#lit === null || this.#lit !== this.#litAtTouch)) {
      e.preventDefault();
      return;
    }
    // A link goes where its address says, a new tab included; a view opens in place.
    if (this.#openView()) e.preventDefault();
  }

  #keyed(e: KeyboardEvent): void {
    if (this.arrowKey(e)) e.preventDefault();
    else if (e.key === "Escape" && this.#lit !== null) {
      e.preventDefault();
      e.stopPropagation();
      this.clear();
    } else if ((e.key === "Enter" || e.key === " ") && !this.#hit.hasAttribute("href")) {
      if (this.#openView()) e.preventDefault();
    }
  }

  #renderKey(): void {
    // A persistence view's key takes the place while it shows.
    if (this.#persistence.id !== null) return;
    const l = this.#loaded;
    const a = this.#annotation;
    this.#key.textContent = "";
    if (!l || !a || !this.palette) return;
    const names = new Set(this.#plot.tracks.map((t) => t.channel.name));
    const roles = new Set<string>();
    for (const b of l.annotations.list) {
      if (b.paint === null || b.end === null || b.end <= a.start || b.start >= (a.end ?? a.start)) continue;
      if ([...names].some((n) => covers(b, n))) roles.add(b.paint);
    }
    // In the order the sidecar declares them, each drawn as its lines are, so the key tells the
    // roles apart without colour too. A paint naming no declared role keys nothing.
    const declared = l.annotations.declared.roles;
    for (const { name } of declared.filter((r) => roles.has(r.name))) {
      const look = roleLook(this.palette, declared, name)!;
      const item = document.createElement("span");
      item.append(swatch(look, this.palette.lineWeight), look.label);
      this.#key.append(item);
    }
  }
}

/** The `measure` readout as HTML, in two parts, the figure and its note: empty when the span says
 * nothing. */
export function measureText(what: MeasureKind, channel: string, edges: SourceEdges, timebase: Ratio): string {
  const r = measureReading(what, edges, timebase);
  if (r === null) return "";
  return `<span><span class="what">${esc(channel)}</span> ${esc(r.value)}</span><span> <span class="what">${esc(r.note)}</span></span>`;
}
