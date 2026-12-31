// <tickwave-view>: the full capture. Collapsed to its title and facts until `open`; open, a time
// axis, one row a channel and an annotation lane, with zoom, pan, two cursors and what lies between
// them; and where its sidecar has `[[decode]]` tables, a row a decoder that opens on its wires and
// its other rows.

import { agentsIn, around, citesItem, indexAnnotations, noteText, ofKind, without, type Annotation, type DeclaredPersistence, type Measure, type MeasureKind, type Resolved, type StoredView } from "../annotations.ts";
import { parseChannels, parseWindow, unreadWindow, VIEW_ATTRIBUTES } from "../attributes.ts";
import { onPaper, reducedMotion } from "../face.ts";
import { viewCame } from "../host.ts";
import { cursorsText, stretch, type Linked } from "../link.ts";
import { fileNameOf } from "../names.ts";
import { absolute, BUNDLE_ONLY, events as registryEvents, infoFor, peekInfo } from "../registry.ts";
import { formatInterval, formatMarksSaid, measureReading, plainMs, type Reading } from "../readouts.ts";
import { findEdge, knownSpan } from "../probe.ts";
import { Prober } from "../prober.ts";
import { lowerBound } from "../search.ts";
import { channelIndex, channelIndices, EASE_MS, Plot, type Hit, type Row, type RowRange } from "../render/plot.ts";
import { PADDING } from "../render/row-trace.ts";
import { Names } from "../render/names.ts";
import type { Track } from "../render/track.ts";
import type { ValueRange } from "../render/scale.ts";
import { moveEach, overlaysIn } from "../render/overlay.ts";
import type { PairEnd } from "../pairs.ts";
import { isAbort, named, readingStep, sourceEdges, type RecordingInfo } from "../source.ts";
import { parseTime, toTicks, type TimeSpec } from "../time.ts";
import { DRAG_PX, TAP_AGAIN, TickwaveElement, loadAnnotations, loadHead, readAnnotations, sidecarAhead, zoomKey, type Loaded } from "./base.ts";
import { browserKey } from "../keys.ts";
import { SNAP_PX, ShapingEditor, type ChannelGroup, type ChannelShape, type GroupClock } from "./shaping.ts";
import { Sharing } from "./sharing.ts";
import { includedBy, type SidecarShown } from "../convert/trim.ts";
import { isMergePreview } from "../merge-preview.ts";
import { isRegistered, registeredName, registeredSidecar, WasmSource } from "../wasm/client.ts";
import { sameKey, type Box, type Picked } from "../render/decoded.ts";
import type { AliasState, ItemAt, Selected } from "../decode/protocol.ts";
import { CHANGING } from "./changing.ts";
import type { NoteOf, NoteShown } from "./card.ts";
import { Capture, CAPTURE, type CaptureOwn, type CaptureView } from "./capture.ts";
import { CardShelf, type CardShelfHost, type Under } from "./card-shelf.ts";
import { Corner, CORNER, type CornerEntries, type CornerOwn, type CornerView, type RowsStand, type Sight, type ViewStands, type Ways } from "./corner.ts";
import { Decoding } from "./decoding.ts";
import { deepActiveElement, download, el, intoSight, scroller } from "./dom.ts";
import { byFinger, FINGER_PX } from "./finger.ts";
import { Ends } from "./trim-ends.ts";
import { openExport } from "./export.ts";
import { Folds } from "./folds.ts";
import { Hidden } from "./hidden.ts";
import type { IconName } from "./icons.ts";
import { KeysList } from "./keys-list.ts";
import { edgeNear, LayOffer } from "./lay-offer.ts";
import { LayPictures, type LayPicturesHost } from "./lay-pictures.ts";
import { LAYING, type Laying, type LayingPage } from "./laying.ts";
import { LaysLine, ownGestures } from "./lays-line.ts";
import { LaysRows } from "./lays-rows.ts";
import { Lays } from "./lays.ts";
import { PointerLabel } from "./label.ts";
import { entryOf, Flags, type Cursored, type FlagTool } from "./flags.ts";
import { MeasureList } from "./measure-list.ts";
import { OpenLink } from "./open-link.ts";
import { Over, OVER_HTML } from "./over.ts";
import { PlotMenus, type PlotMenusHost } from "./plot-menus.ts";
import { LengthRows, type RowSpot } from "./length-rows.ts";
import { LevelsForm } from "./levels-form.ts";
import { Resting } from "./resting.ts";
import { RowHandles } from "./row-handles.ts";
import { RowSetup } from "./row-setup.ts";
import { RowsList } from "./rows-list.ts";
import type { PairShown } from "./pair-list.ts";
import { Selecting, type SelectingHost } from "./selecting.ts";
import { LAYS, Shelf } from "./shelf.ts";
import { SHOWING, wholeMarks, wholeTicks, type Showing } from "./showing.ts";
import { FilesMenu, type SidecarFiles } from "./files-menu.ts";
import { addressOf, viewForPage } from "./item-menu.ts";
import { KeptHead } from "./kept-head.ts";
import { asksForMenu, type MenuItem, type Point } from "./menu.ts";
import { roleLook, type Colour } from "../roles.ts";
import { Trail, type Window } from "../trail.ts";
import { shownExtent, shownStart, summaryFacts } from "../summary.ts";
import { tableLabel } from "../persistence.ts";
import { PersistenceView } from "./persistence.ts";
import { Stands, type Stand } from "./stands.ts";
import { Strip } from "./strip.ts";
import { openTrim } from "./trim.ts";
import { valuePinch, valueScale } from "./value-scale.ts";
import { ADD_ROW, CSS, TOOLS_CSS } from "./view-style.ts";
import { Writer, type Marks } from "./writer.ts";
import { WRITING, type NoteWriter, type NoteWriting } from "./writing.ts";
import { noteShown } from "./note-shown.ts";
import { of, trMark, inEnglish, tr, trN } from "../tr.ts";

const HTML = `
<div class="summary" part="summary">
  <span class="title" part="title"><slot name="title"></slot></span><span class="facts" part="facts"><slot name="facts"></slot></span>
  <span class="actions"><a class="download" part="button download-button" hidden>Download</a><button type="button" class="download annotations" part="button download-button menu-button download-menu-button" aria-expanded="false" aria-controls="annotation-files" hidden>Download ▾</button><div class="files" id="annotation-files" part="menu download-menu" role="group" tabindex="-1" hidden></div><button type="button" class="toggle" part="button open-button">Open</button></span>
</div>
<div class="viewer box" part="viewer" hidden>
  <div class="stage">
  ${OVER_HTML}
  <div class="scroll"><div class="plot" part="plot" tabindex="0" role="group" aria-roledescription="capture"><canvas class="drawing" aria-hidden="true"></canvas><div class="kept-axis" aria-hidden="true" hidden></div><div class="item-wash" aria-hidden="true" hidden></div><div class="cell-wash" aria-hidden="true" hidden></div><div class="figure-wash" aria-hidden="true" hidden></div><div class="column-wash" aria-hidden="true" hidden></div><div class="box-wash" aria-hidden="true" hidden></div><div class="outline" aria-hidden="true" hidden></div><div class="hint" part="hint" aria-hidden="true"></div><div class="reading" part="reading" aria-hidden="true" hidden></div></div></div>
  </div>
  <div class="further" hidden><button type="button" part="button rows-below"></button></div>
</div>
<div class="notice" part="notice" role="status" hidden></div>`;


/** What a kept annotation lane says once its annotations are in and none falls on a shown channel. */
const EMPTY_LANE = trMark("No notes on the channels shown");

/** What the plot says as the keyboard brings the focus to it, until a key is pressed there: the
 * keys its label names. */
const KEYS_SAID = trMark("← → pan, ↑ ↓ zoom, Home fits, Enter places a cursor, . takes A to the next edge and > B, Esc clears");
/** Of a persistence view, whose traces have no one next edge. */
const FOLDED_KEYS_SAID = trMark("← → pan, ↑ ↓ zoom, Home fits the window around each occurrence, Enter places a cursor, Esc clears");
/** The most steps from edge to edge that wait their turn, so a key held down stops soon after it is
 * let go. */
const STEPS_DUE = 8;
/** The most edges a figure is read from as the ends of the note being written move. */
const WHILE_WRITING = 200_000;

/** How wide a view is laid out for a sheet of paper at most, CSS pixels: its words are about 7 pt then on
 * a sheet that stands. */
const PAPER_PX = 1000;

/** How wide a pair of edges is to be drawn for its length to be seen, CSS pixels. */
const PAIR_PX = 24;

/** The scissors on a recording that is saved, in the native viewer's words. */
const saveStretch = () => ({ key: "trim", icon: "cut", words: null, title: tr("Save A to B as a recording…"), on: null }) as const;

/** What the plot says where the time axis is, until a reader has dragged there on this page. */
const axisSets = () => (byFinger() ? FINGER_SETS : trMark("Drag along the time axis, or Shift-drag on the plot, to set A and B"));
const FINGER_SETS = trMark("Drag along the time axis to set A and B");
/** What the plot says to a drag that can't pan, the whole capture shown. */
const dragSets = () => (byFinger() ? FINGER_SETS : trMark("Shift-drag to set A and B"));
/** Whether a reader has set A and B by dragging along a view's time axis on this page. */
let axisDragged = false;

/** The least of the rows left over an open shelf, CSS pixels: under their axis and lane by itself,
 * and with those at a drag. */
const ROWS_LEFT = 100;
const ROWS_DRAGGED = 90;
/** How tall the shelf gets by itself, CSS pixels: `SHELF_FIRST` before the rows have `ROWS_LEFT`,
 * then this share of the view, between these, and on a phone this share. */
const SHELF_FIRST = 200;
const SHELF_SHARE = { of: 0.42, least: 246, most: 420, phone: 0.48 } as const;
/** The least width and height, CSS pixels, of a view that has it under the rows although the names
 * stand beside them: a phone turned sideways is less, and has it beside the rows. */
const UNDER = { width: 1000, height: 420 } as const;
/** The most time between the two presses of a double click, ms. */
const DOUBLE_MS = 500;
interface Drag {
  readonly id: number;
  readonly x: number;
  readonly y: number;
  readonly area: Hit["area"];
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
  /** It began on what a press alone is for, as a row's name under a finger. */
  readonly on: boolean;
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

/** Whether the sidecar read as `r` holds nothing. */
const isBlank = ({ list, unread, errors, notes, decode, declared }: Resolved) =>
  [list, unread ?? [], errors, notes, decode.analyses, decode.pending, declared.roles, declared.overlays, declared.persistences].every((of) => of.length === 0) && declared.view === null;

/** The middle of an item or a note, which has none where it isn't there. */
const middleOf = (s: { readonly start: number; readonly end: number | null } | null) => s && s.start + ((s.end ?? s.start) - s.start) / 2;

/** What a view has with the full tools alone (`editor`). */
interface Tools {
  readonly strip: Strip;
  readonly corner: Corner;
  readonly shelf: Shelf;
  readonly setup: RowSetup;
  readonly writer: Writer;
  readonly keys: KeysList;
  /** How the reader had the view before a reset. */
  readonly stands: Stands;
  readonly handles: RowHandles;
  /** What makes a digital channel from an analog one. */
  readonly levels: LevelsForm;
  readonly capture: Capture;
  readonly ends: Ends;
  /** What sets up the persistence view that shows. */
  readonly line: LaysLine;
  readonly laidRows: LaysRows;
  readonly offer: LayOffer;
}

/** What the strip marks of a decode not searched for errors. */
const NO_ERRORS: readonly ArrayLike<number>[] = [];

/** The keys that scroll a page, which `reveal` takes as the reader's own scroll. */
const SCROLL_KEYS = new Set(["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "]);

/** Whether `a` and `b` are the same item, or both none. */
function sameItem(a: Picked | null, b: Picked | null): boolean {
  return a === null || b === null ? a === b : a.analysis === b.analysis && sameKey(a.key, b.key);
}

export type { ChannelGroup, ChannelShape, GroupClock } from "./shaping.ts";

/** A and B as a page sets them: `made` where they are the ends of a stretch, which it is told of. */
interface PageMarks extends Marks {
  readonly made: boolean;
}

/** What a page sets by property that is one recording's: `#pageSet`. */
interface PageSet {
  shape?: Record<string, ChannelShape>;
  aligns?: Record<string, number>;
  clocks?: Record<string, GroupClock | null>;
  recipe?: string;
  item?: string;
  marks?: PageMarks;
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
  readonly #openLink = new OpenLink(() => this.#onScreen());
  readonly #files: FilesMenu;
  readonly #viewer: HTMLElement;
  readonly #plotBox: HTMLElement;
  readonly #editor: ShapingEditor;
  readonly #prober: Prober;
  readonly #lengths: LengthRows;
  readonly #over: Over;
  readonly #flags: Flags;
  /** Where the view has been in this recording. */
  #trail = new Trail();
  readonly #label: PointerLabel;
  /** What tells the page of A and B: with the full tools, the list of what each channel does too. */
  #marks: Pick<MeasureList, "clear" | "follow" | "rest" | "render">;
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
  #pendingMarks: PageMarks | null = null;
  /** Whether the view is on screen: a collapsed one fetches its head then. */
  #inView = false;
  #size = { width: 0, height: 0, shelf: 0 };
  /** Null until the view first stood open or shut. */
  #wasOpen: boolean | null = null;
  /** Whether it was opened after it stood shut, and hasn't risen for it. */
  #toRise = false;
  #windowAttr: string | null = null;
  #pointers = new Map<number, { x: number; y: number }>();
  #drag: Drag | null = null;
  /** The press that last selected an item on its `box`, or with null gave a note its place. */
  #firstPress: { readonly box: Box | null; readonly x: number; readonly y: number; readonly at: number } | null = null;
  /** Two fingers: beside each other they zoom the time, and one over the other on an analog row, its
   * `values`. */
  #pinch: { distance: number; mid: number; view: { start: number; end: number }; values: { row: number; to: ReturnType<typeof valuePinch> } | null } | null = null;
  readonly #resting = new Resting({
    read: (at) => {
      const p = this.#local(at);
      this.#prober.pointer = p;
      this.#rows.read();
      this.#hover(p.x, p.y);
      this.#prober.probe();
      this.#further.classList.add("read");
    },
    left: () => {
      this.#left();
      this.#further.classList.remove("read");
    },
  });
  /** The reader has pressed in the plot with a mouse or a pen, and the pointer hasn't left it: the
   * plain wheel zooms. Before that it scrolls the page, which a view embedded in it mustn't trap,
   * unless the page says otherwise (`#wheel`). */
  #wheelZooms = false;
  /** The page's reader, or else the `values` attribute, has each analog row's values follow what the view
   * shows. */
  #valuesFit = false;
  /** The pointer is on the time axis, as the last move found it. */
  #onAxis = false;
  /** The frame that looks at which rows are in sight, once asked for. */
  #scrolledFrame = 0;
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
  /** The channels with no row, the stored view's and the reader's. */
  readonly #hidden = new Hidden({
    all: () => {
      const given = parseChannels(this.getAttribute("channels"));
      return (this.#loaded?.info.channels ?? []).map((c) => c.name).filter((name) => given?.includes(name) !== false);
    },
    stored: () => this.#leftOut(),
    changes: () => this.#tools?.corner.arranges(),
    changed: (shown) => this.#hiddenChanged(shown),
  });
  /** The decoders with no row, by id. */
  readonly #hiddenDecoders = new Hidden({
    all: () => this.#decoding.decode?.analyses?.analyses.map((a) => a.id) ?? [],
    stored: () => this.#loaded?.annotations.declared.view?.hidden_decoders ?? [],
    changes: () => this.#tools?.corner.arranges(),
    changed: () => this.#layout(true),
  });
  /** The box the pointer is on. */
  #hoverBox: Box | null = null;
  /** The column a crowded track counts under the pointer, which a click zooms in on: its analysis,
   * and its ticks. */
  #hoverColumn: { readonly analysis: number; readonly start: number; readonly end: number } | null = null;
  /** The track under the pointer, past where its decoder stopped, and what a tip says of it. */
  #hoverStop: { readonly analysis: number; readonly said: string } | null = null;
  /** What takes a persistence view's rows away, with the full tools. */
  readonly #crosses = el("div", null);
  /** What stands under the rows: the card alone, or with the full tools the shelf. */
  #under: Under;
  #tools: Tools | null = null;
  readonly #menus: PlotMenus;
  /** The persistence views, and what a reader sets them up with. */
  readonly #lays: Lays;
  /** What a persistence view is, over its rows. */
  readonly #folds = new Folds({
    tables: () => (this.#loaded?.annotations.declared.persistences ?? []).map((t) => ({ id: t.id, label: this.#called(t) })),
    shown: () => this.#persistence.id,
    show: (id) => this.#lays.show(id),
    controls: () => {
      if (!this.#tools || !this.#lays.given) return null;
      this.#tools.line.render();
      return this.#tools.line.el;
    },
    which: (apart) => this.#tools!.line.which(apart),
  });
  readonly #decoding: Decoding;
  /** The table `persistence` names, drawn over the timeline. */
  readonly #persistence: PersistenceView;
  /** Closes the form that writes a file, where one is open. */
  #closeForm: () => void = () => {};
  /** Counts the texts handed in: one handed in later makes an earlier one's annotations stale. */
  #textSeq = 0;
  /** The last read of the text's annotations (`#reannotate`). */
  #annotating: Promise<void> | null = null;
  /** How many of them are being read. */
  #reannotating = 0;
  /** The rows last drawn, by channel index: a change of order alone keeps the view's place. */
  #rowSet = "";
  /** The mismatches between the page's summary and the recording's, warned of once each. */
  #warned = new Set<string>();
  /** What the plot's rows scroll in, and what is kept in sight over them. */
  #scroll!: HTMLElement;
  readonly #further: HTMLElement;
  /** Where the rows stood when the shelf opened, and where the view last put them since; and how far
   * the page was scrolled for it, and to where. */
  #stood: { readonly at: number; put: number; readonly by: number; readonly page: number } | null = null;
  readonly #head: KeptHead;
  #rows!: RowsList;
  #sharing!: Sharing;
  /** The channels the view opened with, in their order: another gives the rows theirs. */
  #channelsKey = "";
  #resize: ResizeObserver;
  /** The height the page gives the plot, as last laid out; null where it gives none. */
  #given: number | null = null;
  /** The box around the view. Rows that fill the view hold it at the height it had, so
   * the view doesn't shrink with the box until they do. */
  #outside = new ResizeObserver(() => {
    if (this.#given === null) return;
    const first = this.#plot.layout === null;
    this.#layout(true);
    if (first) this.#lay(true);
    this.#persistence.sized();
  });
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
    this.#toggle.before(this.#openLink.el);
    this.#files = new FilesMenu(this.root.querySelector(".download.annotations")!, this.root.querySelector(".files")!);
    this.#viewer = this.root.querySelector(".viewer")!;
    this.#plotBox = this.root.querySelector(".plot")!;
    this.#scroll = this.root.querySelector(".scroll")!;
    this.#head = new KeptHead(this.root.querySelector(".kept-axis")!, {
      plot: () => this.#plot,
      plotBox: this.#plotBox,
      scroll: this.#scroll,
      viewer: this.#viewer,
      open: () => this.open,
      over: (kept) => this.#over.keep(kept),
      overEnds: () => this.#over.el.getBoundingClientRect().bottom,
    });
    this.#further = this.root.querySelector(".further")!;
    this.#marks = new Selecting(this.#selecting());
    this.#under = new CardShelf(this.#cardHost());
    this.#further.after(this.#under.el);
    this.#menus = new PlotMenus({
      plotBox: this.#plotBox,
      root: this.root,
      plot: () => this.#plot,
      boundary: () => this.#viewer,
      copy: (text) => this.#copy(text),
      frame: (at) => at.start !== null && void this.#decoding.select(at, false).then(() => this.#decoding.frame(at.start!, at.frameEnd ?? at.start!)),
      expect: () => this.#tools && ((of, expects) => void this.#decoding.expect(of, expects)),
      files: () => this.#filesNamed(),
      inSidecar: (id) => this.#loaded?.annotations.decode.analyses.some((a) => a.id === id) === true,
      select: (item) => this.#decoding.decode?.select(item.analysis, item.key) ?? Promise.resolve(null),
      picked: () => (this.#under.noted ? this.#plot.focus : this.#plot.selectedItem),
      note: (id) => this.#noteAt(id),
      edit: (a) => {
        const writer = this.#tools?.writer;
        if (!writer?.can) return null;
        return a.source === null ? { label: tr("Edit…"), run: () => writer.edit(a.id) } : { label: tr("Note this…"), run: () => writer.about(a.id) };
      },
      write: () => (this.#tools?.writer.can ? (at) => void this.#noteOn(at) : null),
      added: (id) => this.#tools?.writer.added(id) === true,
      stretch: () => this.#stretch(),
      row: (row, x) => this.#tools?.setup.menuOf(row, x) ?? [],
      decoder: (k) => this.#tools?.setup.menuOfDecoder(k) ?? [],
      lay: ({ analysis, key }) => {
        const of = this.#decoding.decode?.analyses?.analyses[analysis];
        return (of && this.#tools?.offer.item({ by: "decoded", analysis: of.id, kind: of.kinds[key.kind] })) ?? null;
      },
      layNotes: (kind) => this.#tools?.offer.item({ by: "kind", kind }) ?? null,
      local: (at) => this.#local({ clientX: at.x, clientY: at.y }),
      // A finger that rested for it selects nothing as it leaves.
      taken: () => {
        this.#drag = null;
        this.#resting.menu(true);
        this.#plotBox.classList.remove("panning");
      },
      shut: () => this.#resting.menu(false),
      fail: (e) => this.fail(e),
    });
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
      sight: () => this.#seenOf(),
      onDraw: () => {
        this.#followFit();
        this.#over.follow();
        this.#tools?.strip.follow();
        this.#tools?.setup.follow();
        this.#flags.follow();
        this.#tools?.corner.follow();
        this.#tools?.ends.follow();
        this.#rows.follow();
        this.#lengths.follow();
        this.#tools?.levels.follow();
        this.#under.follow();
        this.#decoding.placeSelected();
        this.#head.draw();
        this.#rise();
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
      head: this.#head,
      under: () => this.#under,
      tools: () => this.#tools,
      loaded: () => this.#loaded,
      current: () => this.#current,
      shape: () => this.#editor.shaped,
      open: () => this.open,
      hoverColumn: () => this.#hoverColumn,
      layout: (force) => this.#layout(force),
      cite: (id, lane) => {
        if (!this.#article) this.#asked(id);
        this.#rows.cite(id, lane);
      },
      asked: (id) => this.#asked(id),
      reach: (id, lane) => this.#scrolling(() => this.#rows.reach(id, lane)),
      pressed: () => this.#pressed("row"),
      viewChanged: () => this.#viewChanged(),
      clamped: (w) => this.#clamped(w),
      around: (start, end, length) => this.#around(start, end, length),
      setWindow: (start, end) => this.setWindow(start, end),
      settled: () => this.settled(),
      placeCursorAt: (tick) => this.#placeCursorAt(tick),
      decodersChanged: () => {
        this.#persistence.decodeChanged();
        this.#lays.changed();
      },
      reselected: () => this.#rehover(),
      progressed: () => {
        this.#rows.progressed();
        this.#tools?.corner.progressed();
        this.#lays.changed();
      },
      pair: () => this.#tools?.shelf.pair ?? null,
      say: (text) => this.#say(text),
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
      recovered: (m) => this.forgetProblem(m),
    });
    this.#lengths = new LengthRows({
      plot: this.#plot,
      loaded: () => this.#loaded,
      layout: () => this.#layout(true),
      found: () => {
        const p = this.#prober.pointer;
        if (p) this.#hover(p.x, p.y);
        this.#prober.probe();
      },
    });
    this.#sharing = new Sharing({
      plot: this.#plot,
      info: () => this.#loaded?.info ?? null,
      writer: () => this.#tools?.writer ?? null,
      can: () => this.#persistence.id === null,
      fail: (e) => this.fail(e),
    });
    this.#rows = new RowsList({
      plot: this.#plot,
      plotBox: this.#plotBox,
      root: this.root,
      info: () => this.#loaded?.info ?? null,
      analyses: () => this.#decoding.decode?.analyses ?? null,
      pass: (k) => this.#decoding.decode?.progress[k]?.pass ?? "",
      article: () => this.#article,
      shaping: () => this.shaping,
      capture: () => this.#tools?.capture ?? null,
      channels: () => this.getAttribute("channels"),
      setChannels: (names) => this.setAttribute("channels", names),
      ordered: (channel) => this.#editor.ordered(channel),
      edit: (row, opener) => {
        const setup = this.#tools?.setup;
        if ("analysis" in row) setup?.decoders.openEdit(row.analysis, opener);
        else setup?.openChannel(row.channel, opener);
      },
      menu: (row, at, back) => {
        const setup = this.#tools?.setup;
        return setup !== undefined && this.#menus.ofRow("analysis" in row ? setup.menuOfDecoder(row.analysis) : setup.menuOfChannel(row.channel), at, back);
      },
      hidden: () => new Set(this.#hiddenDecoders.names),
      lengths: () => this.#lengths,
      levels: () => this.#tools?.levels.listed ?? null,
      sharing: this.#sharing,
      head: this.#head,
      pointer: () => this.#prober.pointer,
      changes: () => this.#tools?.corner.arranges(),
      layout: () => this.#layout(true),
    });
    this.#over = new Over(this.root, {
      edges: () => (this.#persistence.plot ?? this.#plot).layout!,
      leads: () => (this.#persistence.id === null ? this.#trail.leads : [false, false]),
      travel: (way) => this.#travel(way),
      // A persistence view showing takes it, as it takes the keys.
      fit: () => void (this.#persistence.fit() || this.#fit()),
      all: () => (this.#persistence.id === null ? tr("The whole capture") : tr("Fit the window around each occurrence")),
      errors: () => (this.#persistence.id === null ? (this.#decoding.decode?.errors?.found ?? 0) : 0),
      toError: () => void this.#bringIntoSight(this.#decoding.toFirstError()),
      resized: () => this.#inPlace(),
    });
    this.#plot.flagsOver = this.#plot.snug = true;
    this.#flags = new Flags(this.root, {
      of: () => this.#cursored,
      info: () => this.#loaded?.info ?? null,
      tools: () => this.#flagTools(),
      boundary: () => this.#viewer,
      back: () => this.#plotBox.focus(),
    });
    const trackUnder = (on: { readonly analysis: number } | null) => on && this.#plot.trackAt(on.analysis);
    this.#label = new PointerLabel({
      plot: this.#plot,
      plotBox: this.#plotBox,
      head: this.#head,
      root: this.root,
      finger: () => this.#resting.reads,
      pointer: () => this.#prober.pointer,
      forgetPointer: () => (this.#prober.pointer = null),
      hideProbe: () => this.#prober.hide(),
      hoverBox: () => this.#hoverBox,
      hoverColumn: () => trackUnder(this.#hoverColumn),
      hoverStop: () => {
        const track = trackUnder(this.#hoverStop);
        return track && { ...track, said: this.#hoverStop!.said };
      },
      hoverPulse: () => {
        const [found, said] = [this.#lengths.found, this.#lengths.says];
        const line = this.#plot.layout?.lines.find(({ row }) => row.kind === "lengths" && row.of === found?.channel);
        if (!found || !said || !line) return null;
        const { y, ring } = found.pulse;
        return { top: line.top + (this.#plot.list?.band ?? 0) + y - ring, height: 2 * ring, said };
      },
      hoverNote: () => {
        const l = this.#plot.layout;
        const a = l && this.#noteAt(this.#plot.hoverNote);
        // What its card says already isn't said again over the rows.
        if (!a || this.#under.showsNote(a.id)) return null;
        const info = this.#loaded!.info;
        const time = (t: number) => formatInterval(t, info.timebase, readingStep(info));
        const when = a.end !== null && a.end > a.start ? `${time(a.start)} to ${time(a.end)}` : time(a.start);
        const words = noteText(a);
        return { top: l.laneTop, height: l.laneHeight, said: words ? `${when} · ${words}` : when, text: a.text?.trim() || null };
      },
    });
    this.#prober = new Prober(
      this.#plot,
      () => this.#loaded,
      (r) => this.#label.shown(r),
      () => !!this.#drag?.moved || !!this.#pinch || this.#tools?.levels.reads === true,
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
        // A note moves with its channels while the view shapes.
        if (moved) {
          this.#decoding.aliased();
          this.#tools?.writer.shaped();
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
        this.#tools?.shelf.reshaped();
        const note = this.#under.noted ? this.#noteAt(this.#plot.focus) : null;
        if (note) this.#under.setNote(this.#noteShown(note));
        void this.#marks.render();
      },
      met: (group, met) => this.#tools?.capture.own?.met(group, met),
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
    });
    this.#persistence = new PersistenceView({
      root: this.root,
      plotBox: this.#plotBox,
      viewer: this.#viewer,
      key: this.#folds.key,
      over: [this.#folds.el, this.#crosses],
      shades: () => this.#folds.shades,
      marks: true,
      shape: (high) => {
        const { plotLeft } = this.#plot.layout!;
        const over = (this.#plot.list?.band ?? 0) > 0;
        const crossed = (this.#lays.stood?.table.traces.length ?? 0) > 1;
        return { head: this.#folds.height(high, over), column: plotLeft, over, crossed, pressed: byFinger() };
      },
      // The timeline's: the view keeps its height.
      height: () => this.#scroll.getBoundingClientRect().height + this.#under.height - this.#underRows,
      given: () => this.#givenHeight() !== null,
      home: (around) => around,
      wheelAtOnce: () => this.#wheel !== "pressed",
      loaded: () => this.#loaded,
      palette: () => this.palette,
      annotations: async () => {
        const l = this.#loaded!;
        return l.annotations.partial ? readAnnotations(l.src, this.getAttribute("annotations"), this.#annotationsText, null) : l.annotations;
      },
      decode: () => this.#decoding.decode,
      shaped: () => this.#editor.shaped.length > 0,
      table: (id) => this.#lays.table(id),
      called: (table) => table.label ?? this.#lays.every(table.anchor, true),
      nameOf: (name) => this.#plot.names.of(name),
      looked: (around) => this.#lays.looked(around),
      dragged: () => this.#tools?.strip.held === true,
      fitKey: () => this.#folds.fit() && this.#persistence.sized(),
      stood: (state) => this.#lays.folded(this.#persistence.id!, state),
      // Laid out while a table held the box higher, it would keep that height.
      back: () => this.#layout(true),
      laid: () => {
        const l = (this.#persistence.plot ?? this.#plot).layout!;
        (this.#tools?.strip ?? this.#over).stand();
        const ground = getComputedStyle(this.#viewer).backgroundColor;
        this.#over.place(l.plotLeft, l.plotRight, ground, this.#flags);
        this.#tools?.strip.follow();
        this.#flags.follow();
        this.#tools?.laidRows.place();
        if (this.#persistence.plot && this.#folds.place(l.plotLeft, l.plotRight, ground)) this.#persistence.sized();
      },
      drew: () => this.#flags.follow(),
      label: (said) => {
        this.#persistenceSaid = said;
        this.#labelPlot();
      },
      escaped: () => {
        if (this.#article) return false;
        this.#lays.show(null);
        return true;
      },
      hint: () => this.#hint(),
      tapped: (first) => (first ? this.#sayKept(TAP_AGAIN, 4000) : this.#unsay(TAP_AGAIN)),
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
      recovered: (m) => this.forgetProblem(m),
    });
    this.#lays = new Lays({
      loaded: () => this.#loaded,
      annotated: () => this.#annotated,
      notes: () => this.#loaded?.annotations.list ?? [],
      readNotes: () => this.#readNotes(),
      decode: () => this.#decoding.decode,
      nameOf: (name) => this.#plot.names.of(name),
      called: (table, several, whole) => this.#calledIn(table, several, whole),
      shown: () => this.#persistence.id,
      show: (id) => this.#showPersistence(id),
      moved: () => {
        this.#lay();
        this.#tools?.strip.follow();
      },
      said: () => this.#laysSaid(),
      stretch: () => (this.#persistence.id === null && this.selection ? [this.selection.start, this.selection.end] : null),
      say: (text, ms) => this.#say(text, ms),
      fail: (e) => this.fail(e),
    });
    this.#resize = new ResizeObserver(() => this.#sized());
    const on = (sel: string, f: () => void) => this.root.querySelector(sel)!.addEventListener("click", f);
    on(".toggle", () => {
      this.open = !this.open;
      this.update();
    });
    // A scroll in here reaches no listener of the page's.
    this.#scroll.addEventListener("scroll", this.#onScrolled, { passive: true });
    on(".further button", () => this.#scroll.scrollBy({ top: this.#scroll.clientHeight * 0.8, behavior: reducedMotion() ? "auto" : "smooth" }));
    this.#listen();
  }

  override connectedCallback(): void {
    super.connectedCallback();
    this.#resize.observe(this.#plotBox);
    this.#resize.observe(this.#scroll);
    if (this.parentElement) this.#outside.observe(this.parentElement);
    this.#seen.observe(this);
    registryEvents.addEventListener("tickwave-head", this.#onHead);
    viewCame();
    this.#label.forget();
    addEventListener("scroll", this.#label.onScroll, { capture: true, passive: true });
    addEventListener("scroll", this.#onScrolled, { capture: true, passive: true });
    addEventListener("keydown", this.#onPageKey);
    addEventListener("beforeprint", this.#toPaper);
    addEventListener("afterprint", this.#offPaper);
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#resize.disconnect();
    this.#outside.disconnect();
    this.#seen.disconnect();
    registryEvents.removeEventListener("tickwave-head", this.#onHead);
    removeEventListener("scroll", this.#label.onScroll, { capture: true });
    removeEventListener("scroll", this.#onScrolled, { capture: true });
    removeEventListener("keydown", this.#onPageKey);
    removeEventListener("beforeprint", this.#toPaper);
    removeEventListener("afterprint", this.#offPaper);
    this.#offPaper();
    this.#files.close(false);
    this.#closeForm();
    this.#tools?.keys.shut();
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

  /** Places them, held to the capture, as a reader's clicks do; null takes both away. Set before
   * the recording is in, it applies once it is. */
  set cursors(v: { readonly a: number | null; readonly b: number | null } | null) {
    const whole = (t: number | null) => (t === null ? null : Math.round(t));
    const marks = { a: whole(v?.a ?? null), b: whole(v?.b ?? null), made: false };
    if (![marks.a, marks.b].every((t) => t === null || Number.isSafeInteger(t))) throw new TypeError("cursors takes {a, b} in ticks, each null where it isn't placed, or null");
    this.#place(marks);
  }

  #place(marks: PageMarks): void {
    this.#pageSet.marks = marks;
    if (this.#current) this.#setStretch(marks);
    this.queueUpdate();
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
    this.#place({ ...(ends[0] === ends[1] ? { a: null, b: null } : { a: ends[0], b: ends[1] }), made: true });
  }

  /**
   * The sidecar's hand-written file as text, in place of the file at `annotations`, whose
   * includes it still reads. Set by a page that edits the annotations: the view redraws them and
   * keeps its place and cursors. Null goes back to the file.
   */
  get annotationsText(): string | null {
    return this.#annotationsText;
  }

  set annotationsText(v: string | null) {
    const text = v ?? null;
    if (text === this.#annotationsText) return;
    this.#annotationsText = text;
    if (!this.#annotated) this.#keepLane(null);
    this.#annotateAgain();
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
   * recorded one, takes the name given away: the channel shows without the scopes that all of its
   * recording's share.
   */
  get names(): Record<string, string> {
    return Object.fromEntries(this.#plot.names.given);
  }

  set names(v: Record<string, string>) {
    const { names } = this.#plot;
    const given = new Map(Object.entries(v || {}).filter(([k, n]) => typeof n === "string" && n !== "" && n !== k));
    if (given.size === names.given.size && [...given].every(([k, n]) => names.given.get(k) === n)) return;
    names.given = given;
    this.#renderSummary();
    this.#tools?.setup.decoders.refresh();
    this.#decoding.namesChanged();
    if (!this.#loaded) return;
    if (this.#annotated) this.tellPersistences(this.persistences);
    // The names column takes the widest name.
    this.#layout(true);
    this.#plot.invalidate();
    this.#under.notesChanged();
    void this.#marks.render();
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

  /** The groups whose clocks don't run as the others do, by name: each is held at the first of its
   * `pins`, and stretched about it. Setting one stretches that group, and null lets it go. Only of a
   * merge's preview (`previewMerge`). */
  get clocks(): Record<string, GroupClock> {
    return this.#editor.clocks;
  }

  set clocks(v: Record<string, GroupClock | null>) {
    this.#pageSet.clocks = { ...this.#pageSet.clocks, ...v };
    this.#giving(() => (this.#editor.clocks = v || {}));
  }

  /** Holds group `name` where an edge of it in sight lies on another group's, or else in the middle
   * of the window: from then on its grip stretches it about that place. One that is held is let go,
   * and that place stays where it is. */
  hold(name: string): void {
    this.#editor.hold(name);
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

  #annotateAgain(): void {
    this.#reannotating++;
    this.#annotating = this.#reannotate().finally(() => this.#reannotating--);
  }

  /** Has recording `src`, the one shown, decode by `recipe`, once annotations asked for before it are
   * in: it goes over their tables. */
  async #giveRecipe(recipe: string, src: string | null): Promise<void> {
    if (this.#reannotating > 0) {
      await this.#annotationsIn();
      if (this.#askedSrc !== src) return;
    }
    this.#decoding.recipe = recipe;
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
    this.#keepLane(annotations);
    this.#reannotated(now, annotations);
  }

  /** Once the annotations last asked for are in: a reading that another overtakes brings none. */
  async #annotationsIn(): Promise<void> {
    let last;
    do await (last = this.#annotating);
    while (last !== this.#annotating);
  }

  /** Whether the recording's load says that some notes come, or a page has given a text. */
  get #expectsNotes(): boolean {
    return this.#laneKept || this.#annotationsText !== null;
  }

  /** The notes' lane keeps its room with none on the channels shown: until they are `read`, where the
   * recording's load expects some or a page has given a text, and from then on where there are any at all,
   * but in a view for reading. */
  #keepLane(read: Resolved | null): void {
    this.#plot.keepLane = read === null ? this.#expectsNotes : !this.#article && (read.partial === true || read.byTime.length > 0);
  }

  /** `l`, the recording shown, has `annotations` now: the note in focus stays. */
  #reannotated(l: Loaded, annotations: Resolved): void {
    this.#plot.emptyLane = this.#tools && annotations.errors.length === 0 ? of(EMPTY_LANE) : null;
    this.#loaded = { ...l, annotations: this.#asShown(annotations) };
    this.reportSidecar(annotations);
    this.#apply();
  }

  /** `annotations` as the page has them and the view draws them. */
  #asShown(annotations: Resolved): Resolved {
    return this.#editor.annotate(without(annotations, this.#tools?.writer.gone ?? new Set()));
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
    if (this.#loaded) this.#layout(true);
    this.#persistence.restyle();
  }

  /** The canvas takes the new face in the frame the page's colours change, not the next. */
  protected override faceTurned(): void {
    // The screen's turns back as the print is over. A page may have its light colours on paper alone.
    if (this.#paper) return onPaper() ? this.#toPaper() : undefined;
    super.faceTurned();
    this.#plot.drawNow();
  }

  /** What a print has in place of the view: its plot alone, laid out for the width of a sheet. */
  #paper: HTMLElement | null = null;

  #toPaper = (): void => (this.#tools ? this.#tools.levels.without(() => this.#print()) : this.#print());

  #print(): void {
    if (!this.#loaded || !this.palette || this.#viewer.hidden) return;
    const width = Math.min(PAPER_PX, this.#size.width);
    const sheet = this.byDay((palette) => {
      const list = this.#rows.list(width)!;
      const sheet =
        this.#persistence.id === null
          ? this.#plot.sheet(width, list, palette, [palette.page])
          : this.#persistence.sheet(width, { column: list.column, over: list.band > 0 }, palette, this.#laidOver());
      this.#rows.list(this.#viewer.clientWidth);
      return sheet;
    });
    if (!sheet) return;
    sheet.className = "paper";
    this.#paper?.remove();
    this.#viewer.append((this.#paper = sheet));
  }

  #offPaper = (): void => {
    if (!this.#paper) return;
    this.#paper.remove();
    this.#paper = null;
    if (!this.isConnected) return;
    // What asked for a layout meanwhile had none, such as a font the paper brought, or the window's size.
    this.#sized();
    this.#layout(true);
  };

  /** The recording shown, while it is the one the attributes name. A recording just set is taken up in a
   * microtask, and by a closed view once it opens: until then the last one is loaded. */
  get #current(): Loaded | null {
    const asked = this.#askedNow();
    return this.#askedKey === asked && this.#loadKey === asked ? this.#loaded : null;
  }

  protected update(): void {
    if (this.shaping) this.editor = true;
    if (this.shaping !== this.#editor.on) this.#editor.setShaping(this.shaping);
    const fit = this.#ways?.fit ?? this.getAttribute("values") === "fit";
    if (fit !== this.#valuesFit) this.#keepFitted(fit);
    const open = this.open;
    this.#viewer.hidden = !open;
    if (open) this.#tools?.shelf.foots();
    this.#renderSummary();
    if (open && !this.#wasOpen) this.emit("tickwave-open", { src: this.getAttribute("src") });
    if (open !== this.#wasOpen) {
      this.#viewer.classList.remove("rises");
      this.#toRise = open && this.#wasOpen === false;
    }
    this.#wasOpen = open;
    this.#rise();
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
        this.#pendingMarks = given.marks ?? null;
        this.#editor.otherRecording(given.shape ?? null, given.aligns ?? null, given.clocks ?? null);
        this.#decoding.otherRecording();
      }
      this.#askedSrc = src;
    } else if (given.refused !== undefined) this.fail(given.refused);
    if (given.marks && !this.#loaded) this.#pendingMarks = given.marks;
    if (given.recipe !== undefined) void this.#giveRecipe(given.recipe, src);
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
        async ({ source, ...read }) => {
          if (this.#loadKey !== key) return null;
          const head = { ...read, source: this.insisting(source, () => this.#loadKey === key) };
          this.#laneKept = text !== null || annotations !== null || head.info.bundled === true;
          this.#keepLane(null);
          const first = (l: Loaded) => {
            this.#loaded = this.#editor.wrap(l);
            // With another sidecar alone, a reader who has moved on from the window it gives stays.
            if (l.src.href !== this.#shownSrc || this.#unmoved) this.#windowAttr = null;
            this.#apply();
            if (this.#editor.on) this.#editor.applyPending();
            if (this.#toStand) this.#standLike(this.#toStand);
          };
          // A downloaded file opened with nothing said of it shows the view it stores from its
          // first frame: what its bundle declares is read first, the bundle alone. So does one
          // that holds a decode record, whose bundle's `[[decode]]` tables lay out its tracks from
          // the first frame. A page that gives a sidecar, channels or a window draws from the footer
          // at once, as ever, and a stored view in its sidecar applies when the sidecar lands.
          // Nor does a merge's preview wait, whose notes are read from its recordings.
          const bundleFirst = head.info.bundled === true && text === null && annotations === null && !isMergePreview(head.src);
          const holds =
            !at && bundleFirst && (head.info.decodeRecorded !== undefined || (!this.hasAttribute("channels") && !this.hasAttribute("window")));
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
          this.#keepLane(list);
          this.#settleStored(this.#storedKey(head.src), list.declared.view);
          if (!at && this.#textSeq !== seq) return this.#loaded;
          this.#plot.emptyLane = this.#tools && list.errors.length === 0 ? of(EMPTY_LANE) : null;
          if (at) first({ ...head, annotations: list });
          else {
            this.#loaded = { ...this.#loaded!, annotations: this.#asShown(list) };
            this.#apply();
          }
          this.reportSidecar(list);
          if (this.#annotationsText !== text) this.#annotateAgain();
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
    // What was read while `src` was another for a moment, the view off its page, wasn't taken then.
    if (this.#annotated && this.#loaded) this.#settleStored(this.#storedKey(this.#loaded.src), this.#loaded.annotations.declared.view);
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
  #leftOut(): string[] {
    const l = this.#loaded;
    const stored = l?.annotations.declared.view?.channels;
    if (!l || !stored || parseChannels(this.getAttribute("channels")) !== null) return [];
    return l.info.channels.map((c) => c.name).filter((name) => !stored.includes(name));
  }

  /** A link or the page asks for an item of decoder `id`, which has its row then. */
  #asked(id: string): void {
    if (this.#hiddenDecoders.has(id)) this.#hiddenDecoders.show(id);
  }

  /** Other channels have rows, `shown` the last of them that came back: in sight. */
  #hiddenChanged(shown: string | null): void {
    this.update();
    const last = this.#loaded?.info.channels.findIndex((c) => c.name === shown) ?? -1;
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
    const [open, close] = [tr("Open"), tr("Close")];
    // Both are its sheet's to size it by.
    Object.assign(this.#toggle.dataset, { open, close });
    this.#toggle.textContent = this.open ? close : open;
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
    const names = new Names(info, this.#plot.names.given);
    const factsBy = (named: ReadonlyMap<string, string>) => (info && !pending ? summaryFacts(info, channelIndices(info, this.#channelsOpened(stored)).indices, named) : []);
    const facts = factsBy(names.shown);
    const [factsText, wholeFacts] = [facts, factsBy(names.given)].map((f) => f.map(([, text]) => text).join("; "));
    // Only when they change: new fallback text in a slot with nothing assigned is a slotchange,
    // which renders the summary again.
    if (this.#titleSlot.textContent !== title) this.#titleSlot.textContent = title;
    if (this.#factsSlot.textContent !== factsText) {
      this.#factsSlot.replaceChildren(
        ...facts.flatMap(([name, text], i) => [...(i > 0 ? [part("fact-separator", "; ")] : []), part(`fact ${name}`, text)]),
      );
    }
    this.#factsSlot.parentElement!.title = wholeFacts === factsText ? "" : wholeFacts;
    const pageTitle = slotted(this.#titleSlot);
    // A page with several views has several of these buttons: each names its recording.
    const name = pageTitle ?? title;
    this.#toggle.setAttribute("aria-label", this.open ? tr("Close {name}", { name }) : tr("Open {file}", { file: name }));
    this.#renderDownloads(src, pageTitle ?? title);
    if (!info || pending) {
      this.#setSummary(null);
      return;
    }
    let matches = true;
    // A page may write its channels' names whole as well.
    for (const [what, page, own, other] of [
      ["title", pageTitle, whole, whole],
      ["facts", slotted(this.#factsSlot), factsText, wholeFacts],
    ] as const) {
      if (page === null || page === collapse(own) || page === collapse(other)) continue;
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
    const files = on ? this.#sidecarFiles(src) : null;
    // One control for the job: the recording's link alone, or a menu of it and its sidecar's files.
    show(file, on && !files ? src : null, tr("Download {file}", { file: title }));
    const recording = on ? { name: src.protocol === "blob:" ? (registeredName(src) ?? title) : fileNameOf(src), href: src.href } : null;
    this.#files.set(files, title, recording);
    this.#openLink.show(this.#article ? src : null, title);
  }

  /** What the Open page takes to show the same: the stretch on screen, A and B, and what is selected,
   * or what the view opens with, where nobody has opened it. */
  #onScreen(): Linked {
    if (!this.#loaded) return { ...this.#filesNamed(), window: this.getAttribute("window"), persistence: this.getAttribute("persistence") };
    return {
      ...this.#filesNamed(),
      annotation: this.#under.noted ? this.#plot.focus : this.selectedItem?.citation,
      window: stretch(this.window),
      cursors: cursorsText(this.cursors),
      persistence: this.#persistence.id,
    };
  }

  /** The files of the sidecar shown with the recording at `src`, but for one the recording
   * bundles. */
  #sidecarFiles(src: URL): SidecarFiles | null {
    const annotations = this.getAttribute("annotations");
    if (annotations !== null) return { kind: "served", toml: absolute(annotations), recording: src };
    const local = src.protocol === "blob:" ? registeredSidecar(src) : [];
    return local.filter((f) => f.name.endsWith(".toml")).length === 1 ? { kind: "local", files: local } : null;
  }

  #setSummary(s: Summary | null): void {
    const was = this.#summary;
    if (s === was || (s && was && s.title === was.title && s.facts === was.facts && s.matches === was.matches)) return;
    this.#summary = s;
    if (s) this.emit("tickwave-summary", s);
  }

  /** Shows what is loaded; the note in focus stays where the recording's annotations still have it. */
  #apply(): void {
    const l = this.#loaded;
    if (!l) return;
    this.#renderSummary();
    this.#labelPlot();
    // What the page hid before the first was in is of that one.
    if (this.#shownSrc !== "" && l.src.href !== this.#shownSrc) for (const of of [this.#hidden, this.#hiddenDecoders]) of.forget();
    const opened = channelIndices(l.info, this.#channelsOpened(l.annotations.declared.view));
    for (const m of opened.missing) this.fail(new Error(`no channel ${m}`));
    const added = channelIndices(l.info, this.#hidden.back).indices;
    const indices = [...opened.indices.filter((i) => !this.#hidden.has(l.info.channels[i].name)), ...added];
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
        this.#tools?.writer.reset();
        // A list opened while the first one loads stays.
        if (this.#shownSrc !== "") this.#under.reset();
        this.#shownSrc = l.src.href;
        this.#forget();
        this.#lays.forget();
      }
    }
    // Another sidecar for the same recording: its lane, its paint and its card.
    const shown = this.#decoding.annotationsOf(l);
    const annotated = this.#plot.annotations !== shown;
    if (annotated) {
      this.#plot.annotate(shown, this.#decoding.aliasNotes());
      this.storedColourChanged();
      const { focus } = this.#plot;
      const kept = focus === null ? undefined : shown.byId.get(focus);
      const note = this.#under.noted ? kept : undefined;
      if (!kept) this.#plot.focus = null;
      this.#under.setNote(note ? this.#noteShown(note) : null);
      this.#under.notesChanged();
      this.#tools?.corner.noted();
    }
    this.#decoding.decodeFor(l);
    // Told while no recording was here, the foot lacks the notes of one that is back.
    this.#tools?.shelf.foots();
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
    if (this.#annotated) {
      this.#lays.changed();
      this.#lays.asked(this.persistence);
    }
    this.#lay();
    if (this.#annotated) this.tellPersistences(this.persistences);
  }

  /** Shows the persistence view the attribute names, once there is a plot for it to stand over: on
   * its `first` layout, or as what there is to show changes. That there is none of that name is
   * said without one, before the attribute may go. */
  #lay(first = false): void {
    const id = this.persistence;
    const there = id === null || this.#lays.table(id) !== null;
    if (there ? this.#plot.layout : !first) this.#persistence.sync(id, this.#annotated);
  }

  #showPersistence(id: string | null): void {
    this.persistence = id;
    this.update();
  }

  /** What persistence view `table` is, in words. */
  #called(table: DeclaredPersistence): string {
    const every = this.#calledIn(table, false);
    return table.label ?? `${every.charAt(0).toUpperCase()}${every.slice(1)}`;
  }

  /** What the persistence view that shows is of, where there is nothing to press: "At every rise of SCL",
   * its label before that, and after it what no control of it shows. */
  #laidOver(): string {
    const { setup, stand } = this.#lays;
    const table = this.#lays.table(this.#persistence.id!)?.table;
    if (!table) return "";
    const every = setup?.every(table.anchor) ?? this.#takenAt(table, false);
    const at = every === null ? this.#called(table) : table.label ? tr("{label}, at {every}", { label: table.label, every }) : tr("At {every}", { every });
    return stand?.besides ? `${at}, ${stand.besides}` : at;
  }

  /** What view `table` is taken at: "every rise of SCL", or `several`, "SCL rises". */
  #calledIn(table: DeclaredPersistence, several: boolean, whole = false): string {
    return this.#takenAt(table, several, whole) ?? tableLabel(table, (channel) => this.#nameAs(channel, whole));
  }

  /** What the channel recorded as `name` is called, as it shows or `whole`. */
  #nameAs(name: string, whole: boolean): string {
    return this.#plot.names.of(name)[whole ? "whole" : "shown"];
  }

  /** What `#calledIn` says, or null of one whose page has its own loader: for that there are no words. */
  #takenAt(table: DeclaredPersistence, several: boolean, whole = false): string | null {
    const { persistences, called } = this.#loaded!.annotations.declared;
    const said = called[persistences.indexOf(table)]?.[several ? 2 : 0];
    const channel = table.anchor.by === "edge" ? table.anchor.channel : "";
    return said?.replace("\ufffc", () => this.#nameAs(channel, whole)) ?? null;
  }

  /** What lays every rise of channel `c` over the others, or every fall where the edge nearest the
   * plot's `x` is one; null for nothing. */
  #layChannel(c: number, x: number | null): MenuItem | null {
    const { info, source } = this.#loaded!;
    const at = (edge: "rise" | "fall") => ({ by: "edge", channel: info.channels[c].name, edge }) as const;
    const { offer } = this.#tools!;
    if (x === null) return offer.item(at("rise"));
    const { start, end } = this.#plot.target;
    const tick = this.#plot.tickAt(x);
    return offer.item(at("rise"), async () => at((await edgeNear(source, c, tick, info.length, (end - start) / 1000)) ?? "rise"));
  }

  /** What stands around a persistence view may say something else. */
  #laysSaid(): void {
    const tools = this.#tools;
    if (!tools) return;
    tools.shelf.foots();
    tools.strip.follow();
    tools.setup.follow();
    tools.corner.follow();
    if (this.#persistence.id === null) return;
    tools.laidRows.render();
    if (this.#folds.say()) this.#persistence.sized();
  }

  async #readNotes(): Promise<void> {
    if (this.#loaded?.annotations.partial) await this.#readAnnotations(null);
  }

  /** The plot's accessible name: a persistence view's while one shows (`PersistenceView`), else the
   * timeline's. */
  #labelPlot(): void {
    const l = this.#loaded;
    if (!l) return;
    this.#plotBox.setAttribute(
      "aria-label",
      this.#persistenceSaid ??
        tr("{name}. Left and right arrows pan, up and down zoom, Home fits the capture, Backspace goes back to the window before; Enter or a click places a cursor, and full stop and comma take it to the next edge and the one before; Shift-drag on the plot or drag on the time axis to select a span, Escape clears them; a double click on a decoded item zooms to it.", { name: shownTitle(l.info.title) }),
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

  [CHANGING](): Promise<unknown> | null {
    return this.#decoding.changing();
  }

  [WATCH](f: () => void): () => void {
    return this.#decoding.watch(f);
  }

  /** The page keeps the notes in `writer`'s file: a reader can write them, until it gives null. */
  [WRITING](writer: NoteWriter | null): NoteWriting {
    const { writer: own, shelf } = this.#fullTools();
    own.give(writer);
    shelf.notesChanged();
    return own;
  }

  [CORNER](own: CornerOwn | null): CornerView {
    const { corner, setup } = this.#fullTools();
    corner.take(own);
    setup.page = own?.rows ?? null;
    return corner.view;
  }

  /** The page keeps the persistence views: a reader can set them up, until it gives null. */
  [LAYING](page: LayingPage | null): Laying {
    this.#fullTools();
    this.#lays.give(page);
    if (this.#annotated) this.#lays.asked(this.persistence);
    this.#laysSaid();
    return this.#lays;
  }

  [CAPTURE](own: CaptureOwn | null): CaptureView {
    const { capture, ends } = this.#fullTools();
    ends.shown = own !== null;
    this.#viewer.classList.toggle("making", own !== null);
    capture.give(own, this);
    return capture;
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
      channels: this.#rows.shown,
      // Until the decoders are bound, the tables they are to run.
      tables: analyses?.tables ?? l.annotations.decode.analyses,
      stopped: Object.fromEntries(analyses?.leftOut.map((why, k) => [analyses.leftOutIds[k], why]) ?? []),
      sidecar: l.annotations.decode.analyses,
      persistence: persistence && { ...persistence, label, part: this.#lays.part },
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
    this.#lengths.forget();
    this.#tools?.levels.forget();
    this.#tools?.stands.forget();
    this.#trail = new Trail();
    this.#setCursors(null, null);
    this.#stepping.run++;
    this.#along = this.#steppedAlong = -1;
    this.#plot.focus = null;
    this.#plot.heights.clear();
    this.#plot.overlayHeights.clear();
    this.#plot.scaledRight.clear();
    this.#plot.ranges.clear();
    this.#nextCursor = "a";
    this.#marks.clear();
    this.#stood = null;
  }

  /** A scroll anywhere: what is in sight, looked at once in the next frame. */
  readonly #onScrolled = () => {
    if (this.#scrolledFrame) return;
    this.#scrolledFrame = requestAnimationFrame(() => {
      this.#scrolledFrame = 0;
      this.#head.place();
      this.#sayFurther();
      this.#plot.scrolled();
    });
  };

  /** Where what is on screen of the canvas begins and ends, from its top down. */
  #seenOf(): readonly [number, number] {
    const { top, height } = this.#plot.canvas.getBoundingClientRect();
    const box = this.#scroll.getBoundingClientRect();
    // A page can show the view larger or smaller than it is laid out.
    const per = this.#plot.layout!.height / (height || 1);
    const [from, to] = [Math.max(0, box.top), Math.min(innerHeight, box.bottom)];
    return [(from - top) * per, (Math.max(from, to) - top) * per];
  }

  /** Whether the view is for reading, as in a page's article: it hasn't the full tools. */
  get #article(): boolean {
    return this.#tools === null;
  }

  /** What stands under the last row in what scrolls the rows. */
  get #underRows(): number {
    return this.#article ? 0 : (this.#tools!.capture.under ?? ADD_ROW);
  }

  #sized(): void {
    if (this.#paper) return;
    this.#label.forget();
    this.#onScrolled();
    const width = this.#plotBox.clientWidth;
    // What stands under the rows takes its room from them: the plot is laid out for both.
    const shelf = this.#under.height;
    const height = this.#scroll.clientHeight + shelf;
    const was = this.#size;
    if (width === was.width && Math.abs(height - was.height) < 1) {
      if (shelf !== was.shelf) this.#relimit();
      return;
    }
    this.#size = { width, height, shelf };
    this.#plotBox.style.setProperty("--drawn", `${width}px`);
    const first = this.#plot.layout === null;
    this.#layout(true);
    if (first) this.#lay(true);
    this.#persistence.sized();
  }

  /** The height the page gives the plot's box, or null where it gives the element none.
   *
   * It is what the box grows to from nothing: without a height from the page, the box only wraps the
   * canvas. Neither the box with the canvas in it nor the last layout tells the two apart: a line
   * appearing shrinks a given box below the canvas. The page is shorter for the measure, and where its
   * end is in sight the browser clamps its scroll; that doesn't come back by itself, so the measure
   * puts it back, before anything is painted.
   *
   * The box stays one that scrolls, with all its rows in it: Firefox drops a wheel's turn it hasn't
   * scrolled by yet where either changes. */
  #givenHeight(): number | null {
    const page = scroller(this);
    const at = page?.scrollTop ?? 0;
    const { style } = this.#scroll;
    const { maxHeight, minHeight } = style;
    const within = this.#scroll.scrollTop;
    Object.assign(style, { maxHeight: "", minHeight: "0", flexBasis: "0" });
    // Whole pixels, and none past the box, which the canvas would stretch. The browser rounds what
    // gives the room back to a 60th.
    const box = Math.floor(this.#withoutUnder(() => this.#scroll.getBoundingClientRect().height) + 0.02);
    Object.assign(style, { maxHeight, minHeight, flexBasis: "" });
    if (this.#scroll.scrollTop !== within) this.#scroll.scrollTop = within;
    if (page && page.scrollTop !== at) page.scrollTop = at;
    return box > this.#underRows + 1 ? box : null;
  }

  /** What `read` gives where what stands under the rows takes no room from them. A margin gives that back:
   * out of the flow, its fields would lose in Firefox what they can undo. */
  #withoutUnder(read: () => number): number {
    const { el } = this.#under;
    const { height, marginTop } = getComputedStyle(el);
    el.style.marginBottom = `${-(parseFloat(height) + parseFloat(marginTop)) || 0}px`;
    const gave = read();
    el.style.marginBottom = "";
    return gave;
  }

  #layout(force: boolean): void {
    // Paper has a size and a ratio of its own, which the plot has no data at hand for.
    if (!this.#loaded || !this.palette || this.#size.width <= 0 || this.#paper) return;
    if (!force && this.#plot.layout) {
      this.rowsDrawn(this.#plot.layout);
      return;
    }
    this.#plot.list = this.#rows.list(this.#viewer.clientWidth);
    const narrow = (this.#plot.list?.band ?? 0) > 0;
    const tools = this.#tools;
    tools?.capture.room(narrow);
    this.#over.room(this.#article, narrow);
    this.#viewer.classList.toggle("narrow", narrow);
    this.#viewer.classList.toggle("in-article", this.#article);
    const given = this.#givenHeight();
    const aside = tools !== null && !narrow && given !== null && this.#viewer.clientWidth < UNDER.width && this.#viewer.clientHeight < UNDER.height;
    this.#viewer.classList.toggle("aside", aside);
    tools?.shelf.fit(this.#viewer.clientWidth, given && this.#viewer.clientHeight, narrow ? "sheet" : aside ? "aside" : "under");
    this.#given = given;
    this.#plot.scant = narrow || aside;
    this.#plot.least = !this.#article && byFinger() ? FINGER_PX : 0;
    if (tools) this.#plot.levelsHeight = tools.levels.height(this.#plot.list!.band, this.#size.width - this.#plot.list!.column);
    const l = this.#plot.resize(this.#size.width, given && given - this.#underRows);
    this.rowsDrawn(l);
    this.#over.place(l.plotLeft, l.plotRight, getComputedStyle(this.#viewer).backgroundColor, this.#flags);
    tools?.strip.stand();
    this.#limit(l.height + this.#underRows, given ?? 0);
    this.#head.laid(this.#plot.list!.kept);
    this.#describeLane();
    tools?.handles.place();
    this.#rows.place();
    tools?.capture.place();
    this.#placeScales();
    this.#editor.place();
    this.#clampView();
    this.#under.recoloured();
    this.#plot.invalidate();
  }

  /** Has rows `height` high scroll where the page, which gives them `given`, holds the view lower than
   * that; and gives what stands under them its room out of theirs. */
  #limit(height: number, given: number): void {
    const { style, classList, scrollTop } = this.#scroll;
    const page = scroller(this);
    const at = page?.scrollTop ?? 0;
    const under = this.#under;
    const stood = this.#stood?.put === scrollTop ? this.#stood : null;
    const was = classList.contains("capped");
    Object.assign(style, { maxHeight: "", minHeight: "0" });
    const box = this.#withoutUnder(() => this.#scroll.clientHeight);
    const held = box < height - 1;
    const rows = held ? box : height;
    let most = rows;
    // Under a card an article's rows have the room too that keeps them off the view's round corners.
    const all = given > 0 ? Math.max(given, rows, this.#article ? box : 0) : rows;
    if (under instanceof CardShelf) under.limit(given > 0 ? Math.min(Math.max(SHELF_FIRST, all - this.#rowsLeft), all - ROWS_DRAGGED) : null);
    // In an article a card makes the view higher by what it takes.
    if (under.shown && (this.#tools || given > 0)) {
      const took = this.#tools?.shelf.limit(...this.#shelfRoom(all, given > 0)) ?? under.height;
      if (given > 0) most = Math.max(all - took, this.#rowsLeft);
      else most = Math.max(rows - took, Math.min(rows, this.#rowsLeft));
    } else style.minHeight = "";
    if (most < height && !held) style.maxHeight = `${most}px`;
    const capped = most < height - 1;
    classList.toggle("capped", capped);
    if (this.#scroll.scrollTop !== scrollTop) this.#scroll.scrollTop = scrollTop;
    // Without it the page is shorter too, as in `#givenHeight`.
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
   * and how tall a phone's sheet is that covers all but the foot, where the page gives the view a
   * height, `given`, and where it doesn't. However few the rows are: one that comes would take its
   * height from an open shelf. */
  #shelfRoom(all: number, given: boolean): [number, number, number] {
    const { of, least, most, phone } = SHELF_SHARE;
    const share = (h: number) => (this.#viewer.classList.contains("narrow") ? h * phone : Math.max(least, Math.min(most, h * of)));
    const high = this.#viewer.clientHeight;
    const room = all - ROWS_DRAGGED;
    const whole = Math.min(high, innerHeight) - this.#tools!.shelf.foot.el.offsetHeight - 4;
    if (given) {
      const left = Math.min(share(high), all - this.#rowsLeft);
      return [Math.min(Math.max(SHELF_FIRST, left), room), room, whole];
    }
    return [share(innerHeight), Math.max(share(innerHeight), room), whole];
  }

  /** The height of what stands under the rows changed, and nothing else: the rows give it its room, or take it back. */
  #relimit(): void {
    const l = this.#plot.layout;
    if (!l) return;
    this.#limit(l.height + this.#underRows, this.#given ?? 0);
    this.#size = { ...this.#size, height: this.#scroll.clientHeight + this.#under.height, shelf: this.#under.height };
    this.#head.place();
  }

  /** Has what stands over the foot change as `make` has it. The rows stay where they are, and once it
   * is shut, go back to where they stood where nobody has scrolled them since. `pressed`, what the
   * reader pressed for it, stays under the pointer where a view that grows for it leaves room above:
   * the page scrolls for it no further than keeps the view's top on screen. */
  #changing(make: () => void, pressed: HTMLElement | null): void {
    const box = this.#scroll;
    const was = this.#under.shown;
    const top = pressed?.getBoundingClientRect().top;
    const at = box.scrollTop;
    const page = scroller(this);
    const scrolled = page?.scrollTop ?? 0;
    make();
    this.#relimit();
    const { shown } = this.#under;
    const stood = this.#stood;
    if (!shown && stood && stood.page === scrolled) page?.scrollTo({ top: scrolled - stood.by, behavior: "instant" });
    else if (pressed && top !== undefined) {
      const now = pressed.getBoundingClientRect();
      const above = this.#viewer.getBoundingClientRect().top - this.#over.stop;
      const by = Math.min(now.top - top, Math.max(0, above, now.bottom - innerHeight));
      if (Math.abs(by) >= 1) page?.scrollBy({ top: by, behavior: "instant" });
    }
    if (shown && !was) this.#stood = { at, put: at, by: (page?.scrollTop ?? 0) - scrolled, page: page?.scrollTop ?? 0 };
    else if (!shown && stood) {
      if (at === stood.put) box.scrollTop = stood.at;
      this.#stood = null;
    }
  }

  /** Lays the view out again for a line that came over its axis, or went. The rows stay where they
   * are on screen where the window moved, a card is under them, or the line is past the screen's top.
   * Errors found else, with the line in sight, move the rows, as the reader may be at the text above. */
  #inPlace(): void {
    const top = () => this.#plotBox.getBoundingClientRect().top;
    const was = top();
    const read = this.#trail.leads.includes(true) || this.#under.shown;
    this.#layout(true);
    if (was < (read ? innerHeight : 0)) scroller(this)?.scrollBy({ top: top() - was, behavior: "instant" });
  }

  /** How many rows lie under those in sight, where they scroll in the view. */
  #sayFurther(): void {
    const { classList, scrollTop, clientHeight } = this.#scroll;
    const foot = scrollTop + clientHeight;
    const below = classList.contains("capped") ? (this.#plot.layout?.lines ?? []).filter((l) => l.top + l.height / 2 > foot).length : 0;
    // On a phone the sheet takes the place.
    this.#further.hidden = below === 0 || (this.#under.shown && this.#viewer.matches(".narrow, .aside"));
    const says = trN(below, "{n} more row ↓", "{n} more rows ↓", { n: below });
    const button = this.#further.firstElementChild!;
    if (button.textContent !== says) button.textContent = says;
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
      }
      const kept = r.line !== undefined && this.#head.holds(r.line.of);
      // Under the row handles, which come later.
      if (s.parentNode !== (kept ? this.#head.rows : this.#plotBox)) {
        if (kept) this.#head.rows.append(s);
        else this.#plotBox.insertBefore(s, this.#plotBox.querySelector(".hint"));
      }
      const { band } = this.#plot.list!;
      const figures = this.#plot.scaleWidth(r);
      const width = band > 0 ? Math.max(FINGER_PX, figures + 14) : figures + 8;
      // In the line over the row it is its figures' alone, and takes a press; what else a finger does there
      // is the plot's.
      const [top, height] = band > 0 ? [r.top - band / 2 + 3 - FINGER_PX / 2, FINGER_PX] : [r.top, r.height];
      Object.assign(s.style, { top: `${top}px`, height: `${height}px`, width: `${width}px`, left: `${(band > 0 ? l.width : l.plotLeft - 2) - width}px` });
      s.classList.toggle("line", band > 0);
      s.classList.toggle("bare", figures === 0);
      s.title = this.#zoomedIn(i) ? tr("Back to the whole scale") : tr("Fit the scale to what the window shows");
      s.tabIndex = this.#valuesFit ? -1 : 0;
      s.classList.toggle("fitted", this.#valuesFit);
      const keys = this.#valuesFit ? null : tr("Up and down move it, plus and minus zoom it, Enter fits it to what the view shows, and again goes back, Home shows the whole range.");
      const says = this.#scaleSays(r);
      const name = this.#plot.rowName(r).whole;
      const scale = says ? tr("Scale of {name}, {marks}.", { name, marks: says }) : tr("Scale of {scale}.", { scale: name });
      s.setAttribute("aria-label", keys === null ? scale : `${scale} ${keys}`);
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
        return said ? [`${this.#plot.wholeName(t.track.channel)} ${said}`] : [];
      })
      .join(", ");
  }

  /** The scale over analog row `row`'s labels (`valueScale`): its values fit to what the view
   * shows. */
  #scale(row: number): HTMLElement {
    const press = () => (this.#zoomedIn(row) ? this.#setRanges(row, null) : this.#fitScale(row));
    return valueScale({
      place: () => this.#plot.layout?.rows[row] ?? null,
      inset: PADDING,
      traces: () => {
        const traces = this.#plot.rowTraces(row);
        return traces && { ranges: traces.map((t) => t.range), limits: traces.map((t) => t.limits) };
      },
      boxTop: () => this.#plotBox.getBoundingClientRect().top,
      tapped: () => (this.#plot.list!.band > 0 ? press : null),
      wheelZooms: () => this.#wheelZooms || this.#wheel !== "pressed",
      frozen: () => this.#valuesFit,
      pressed: () => this.#prober.hide(),
      set: (ranges) => this.#setRanges(row, ranges),
      ended: () => {},
      fit: () => this.#fitScale(row),
      press,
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
   * Keeps each analog row's values fitted, `on`, as `values="fit"` or the page's reader asks: the scales take no gesture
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

  /** Opens the view at an annotation and on its card, over `span` in ticks if one is given. Resolves
   * once it is drawn. */
  show(id: string, span?: { start: number; end: number } | null): Promise<void> {
    return this.#show(id, span, true);
  }

  async #show(id: string, span: { start: number; end: number } | null | undefined, card: boolean): Promise<void> {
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
    if (!a && (citesItem(id, loaded.annotations.decode.analyses) || (await this.#decoding.decodes(id)))) return this.#decoding.showCited(id, span);
    if (!a) {
      this.fail(new Error(`no annotation ${id}`));
      return;
    }
    this.#stand(a);
    if (card) this.#under.openDetails();
    if (span) this.#plot.view = { start: span.start, end: span.end };
    else this.#plot.view = this.#around(a.start, a.end, loaded.info.length);
    this.#viewChanged();
    await this.#plot.whenSettled();
  }

  /** The note `a` is the one in focus: on the plot and on the card. */
  #stand(a: Annotation): void {
    if (a.ref !== null && citesItem(a.ref, this.#loaded!.annotations.decode.analyses)) this.#decoding.cite(a.ref);
    else this.#rows.uncite(this.#loaded!.info.channels.findIndex((c) => a.channels?.includes(c.name)));
    this.#plot.focus = a.id;
    this.#under.setNote(this.#noteShown(a));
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

  #noteShown(a: Annotation): NoteShown {
    return noteShown(a, this.#loaded!.info, this.#tools?.writer.removes(a.id) === true, this.#measures(a));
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
   * reader asks for the recording. The box opening is a few lines tall and grows as the view draws,
   * so it is brought into sight again then. Where the focus has moved meanwhile, by the reader or a
   * page's script, it stays there. */
  async reveal(id: string, span?: { start: number; end: number } | null): Promise<void> {
    const focused = deepActiveElement();
    const shown = this.show(id, span);
    intoSight(this, { block: "nearest", behavior: reducedMotion() ? "auto" : "smooth" });
    await this.#bringIntoSight(shown);
    if (deepActiveElement() === focused) this.#plotBox.focus({ preventScroll: true });
  }

  /** Lets go of what a citation brought up last, which stays in sight until then as the view comes to
   * its height. */
  #sight: AbortController | null = null;

  /** The reader pressed the item in a row, or a note in the lane, whose card shows now: in an article
   * that comes into sight. */
  #pressed(on: "row" | "lane"): void {
    if (this.#article) void this.#bringIntoSight(Promise.resolve(), on);
  }

  /** Once `shown` has drawn, brings what it shows into sight, and follows it for a second as what
   * comes later has the view grow, as the card's cells do or on a phone the line over the axis, or
   * as the page's header comes or goes. Not where the reader has scrolled meanwhile. Of what was
   * `pressed`, the card alone. */
  async #bringIntoSight(shown: Promise<void>, pressed: "row" | "lane" | null = null): Promise<void> {
    this.#sight?.abort();
    const sight = (this.#sight = new AbortController());
    const { signal } = sight;
    // The reader's own scroll: the wheel, a finger, the keys that scroll, or a press, as on the
    // scrollbar; and a click without one, as a screen reader's, which may open rows.
    const scrolled = (e: Event) => {
      if (!(e instanceof KeyboardEvent) || SCROLL_KEYS.has(e.key)) sight.abort();
    };
    for (const k of ["wheel", "touchmove", "keydown", "pointerdown"]) addEventListener(k, scrolled, { capture: true, passive: true, signal });
    // The press's own click is still to come.
    if (!pressed) addEventListener("click", scrolled, { capture: true, passive: true, signal });
    const grows = new ResizeObserver(() => this.#toSight(pressed));
    signal.addEventListener("abort", () => grows.disconnect());
    try {
      await shown;
      // Where it rises, its place is known once it has.
      await Promise.allSettled(this.#viewer.getAnimations().map((a) => a.finished));
    } catch (e) {
      sight.abort();
      throw e;
    }
    if (signal.aborted) return;
    this.#toSight(pressed);
    grows.observe(this);
    // A page's header may go or come back as the page scrolls, and its room with it. Not where the
    // page has gone elsewhere since.
    let stop = this.#over.stop;
    const atRest = () => {
      const { top, bottom } = this.getBoundingClientRect();
      if (this.#over.stop === stop || bottom <= 0 || top >= innerHeight) return;
      stop = this.#over.stop;
      this.#toSight(pressed);
    };
    addEventListener("scrollend", atRest, { capture: true, passive: true, signal });
    setTimeout(() => sight.abort(), 1000);
  }

  /** Scrolls the plot into sight, in an article with what is over it, and the whole card of an item
   * selected, where they aren't. Where the window doesn't hold the view, its title and buttons leave
   * the rows and the card their room; and where it doesn't hold those, the row that was cited stands
   * over the card's head. What was `pressed` is in sight: its card comes over the rows under it, and
   * the page scrolls by as much of it as that covers. */
  #toSight(pressed: "row" | "lane" | null): void {
    const page = scroller(this);
    const inner = page && page !== document.scrollingElement ? page.getBoundingClientRect() : null;
    const [above, bottom] = inner ? [inner.top, inner.bottom] : [0, window.visualViewport?.height ?? window.innerHeight];
    const top = above + this.#over.stop;
    const from = (this.#article ? this.#viewer : this.#over.el).getBoundingClientRect().top;
    const behavior = reducedMotion() ? "auto" : "smooth";
    if (this.#under instanceof CardShelf && this.#under.shown) {
      if (pressed && this.#under.top + this.#under.height <= bottom + 0.5) return;
      if (pressed !== "lane") this.#scrolling(() => this.#rows.bringAgain());
      const over = pressed !== null || this.#viewer.offsetHeight > bottom - top;
      const seen = this.#under.hold(over);
      if (over) {
        const { laneTop, laneHeight } = this.#plot.layout!;
        const line = pressed === "lane" ? { top: laneTop, height: laneHeight } : this.#rows.brought;
        const goes = pressed ? 0 : from - top;
        const axis = this.#over.el.getBoundingClientRect();
        const card = bottom - seen;
        // Rows that scroll in the view go under its axis, which stays; the page takes the rest.
        if (line) this.#scrolling(() => (this.#scroll.scrollTop += Math.max(0, this.#plotBox.getBoundingClientRect().top + line.top + line.height - goes - card)));
        const rows = this.#plotBox.getBoundingClientRect().top;
        const [first, last] = line ? [rows + line.top, rows + line.top + line.height] : [axis.bottom, axis.bottom];
        const by = Math.min(last - card, first - top - axis.height);
        if (pressed ? by <= 0.5 : axis.top >= top - 0.5 && first >= axis.bottom - 0.5 && last <= card + 0.5) return;
        page?.scrollTo({ top: page.scrollTop + (pressed ? by : Math.max(from - top, by)), behavior });
        return;
      }
    }
    const view = this.getBoundingClientRect();
    // The view's own foot and not the card's, which may be rising yet.
    const foot = this.#under.shown ? view.bottom : this.#scroll.getBoundingClientRect().bottom;
    if (from >= top - 0.5 && foot <= bottom + 0.5) return;
    if (view.height <= bottom - top) intoSight(this, { block: "nearest", behavior });
    else intoSight(this.#viewer, { block: "start", behavior });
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

  /** An opened view comes up as its card does, once it has rows to show. */
  #rise(): void {
    if (!this.#toRise || !this.#current || !this.#plot.layout?.rows.length) return;
    this.#toRise = false;
    this.#viewer.classList.add("rises");
  }

  #drawn(): void {
    if (this.#readyFired || !this.#plot.settled || !this.#annotated) return;
    this.#readyFired = true;
    this.#trail.follows({ ...this.#plot.target });
    queueMicrotask(() => this.emit("tickwave-ready", { height: this.offsetHeight }));
  }

  /** Resolves after the next frame drawn with every row's data and the annotations, once the card
   * of what is selected has all it shows, no read that failed is still to be made again, and while a
   * persistence view shows, once its fold can go no further. */
  async settled(): Promise<void> {
    // What the page set in this task is taken up in a microtask queued before this one.
    await Promise.resolve();
    await this.#loading;
    await this.#annotationsIn();
    await this.#plot.whenSettled();
    await this.landed();
    await this.#decoding.whole;
    await this.#persistence.settled();
    if (await this.#lengths.settled()) await this.#plot.whenSettled();
    await this.#tools?.levels.settled();
  }

  /** What the view can do, for its corner's menu, or the page's sheet. */
  #entries(back: () => HTMLElement): CornerEntries | null {
    const tools = this.#tools;
    if (!this.#loaded || !tools) return null;
    const { writer } = tools;
    const a = this.#decoding.decode?.analyses ?? null;
    return {
      // A capture's channels, its moves and its trims are what is to be saved.
      reset: this.shaping ? null : tools.stands.entry(),
      note: !tools.corner.noting && writer.can && !writer.on
        ? { label: tr("Write a note"), title: tr("From A to B where they are set"), disabled: this.#persistence.id !== null, run: () => writer.write() } : null,
      picture: { label: tr("Save a picture of this window"), title: tr("The plot as it stands, as a PNG"), run: () => void this.#savePicture() },
      export: this.hasAttribute("download") ? { label: tr("Export as VCD or sigrok…"), ...this.#exports(back) } : null,
      settings: {
        label: a?.mine ? tr("Use my settings") : tr("Use the recording's settings"),
        // A recording without tables has no settings of its own to go back to.
        disabled: !a || (!a.differs && !a.mine) || (!a.recordingTables && !a.mine),
        run: () => void this.#decoding.readerChange((d) => d.useRecordingAll(!a!.mine)),
      },
      page: this.#forPage(this.#plot.target),
      keys: { label: tr("Keys"), keys: "?", run: () => tools.keys.press(back) },
    };
  }

  /** The view as the reader has it, by what its recording could have it by. */
  #standNow(): Stand {
    const { target, heights, overlayHeights, ranges } = this.#plot;
    const a = this.#decoding.decode?.analyses;
    return {
      window: target.start <= this.#start() && target.end >= this.#extent() ? null : { ...target },
      channels: this.getAttribute("channels"),
      persistence: this.persistence,
      ...this.#hidden.stand,
      decoders: this.#hiddenDecoders.stand,
      ...this.#rows.stand,
      lengths: this.#lengths.stand,
      heights: [...heights],
      overlays: [...overlayHeights],
      ranges: this.#valuesFit ? [] : [...ranges],
      mine: a?.differs === true && a.recordingTables,
    };
  }

  #standSaved(): Stand {
    const stored = this.#loaded?.annotations.declared.view;
    const [first, last] = [stored?.start ?? this.#start(), stored?.end ?? this.#extent()];
    const window = first <= this.#start() && last >= this.#extent() ? null : this.#clamped({ start: first, end: last });
    return { window, channels: null, persistence: null, shown: [], hid: [], decoders: { shown: [], hid: [] }, open: this.#rows.opened, order: null, kept: [], lengths: [], heights: [], overlays: [], ranges: [], mine: false };
  }

  /** How the view is to stand once its recording is in. */
  #toStand: ViewStands | null = null;

  #standLike(to: ViewStands): void {
    this.#toStand = this.#loaded ? null : to;
    if (!this.#loaded) return;
    this.#standAt(to.view);
    this.#setCursors(to.cursors.a, to.cursors.b);
  }

  #standAt(to: Stand): void {
    const { heights, overlayHeights, ranges } = this.#plot;
    const { mine } = this.#standNow();
    this.reflect("channels", to.channels);
    this.persistence = to.persistence;
    [this.#hidden.stand, this.#hiddenDecoders.stand] = [to, to.decoders];
    this.update();
    const put = <V>(map: Map<number, V>, of: readonly (readonly [number, V])[]) => {
      map.clear();
      for (const [k, v] of of) map.set(k, v);
    };
    put(heights, to.heights);
    put(overlayHeights, to.overlays);
    if (!this.#valuesFit) put(ranges, to.ranges);
    this.#rows.stand = to;
    this.#lengths.stand = to.lengths;
    this.#layout(true);
    this.#go(to.window ?? { start: this.#start(), end: this.#extent() }, true);
    if (to.mine !== mine) void this.#decoding.readerChange((d) => d.useRecordingAll(!to.mine));
  }

  #arranged(): RowsStand {
    const { order, kept } = this.#rows.stand;
    return { hidden: this.#hidden.names, decoders: this.#hiddenDecoders.listed, kept, order, shown: this.#rows.shown };
  }

  #arrange({ hidden, decoders, kept, order, shown }: RowsStand): void {
    this.#hidden.only(hidden);
    this.#hiddenDecoders.only(decoders);
    this.#rows.arrange(order, kept);
    this.update();
    // The stored view may be another than it was, with another order of its own. A capture's is the page's.
    if (!this.shaping && this.#rows.shown.join("\n") !== shown.join("\n")) this.#rows.arrange(shown, kept);
    this.#layout(true);
  }

  #see(what: Sight): void {
    if (this.#persistence.id !== null) this.#lays.show(null);
    if ("decoder" in what) return this.#rows.bringDecoder(what.decoder);
    const note = "note" in what ? this.#noteAt(what.note) : null;
    const [start, end] = note ? [note.start, note.end ?? note.start] : (("stretch" in what && what.stretch) || [null, null]);
    if (start !== null) this.#bring(start, end!);
    if ("channel" in what) this.#rows.bringChannel(this.#loaded!.info.channels.findIndex((c) => c.name === what.channel));
  }

  /** The window over `start` to `end`, where it shows nothing of that. */
  #bring(start: number, end: number): void {
    const w = this.#plot.target;
    if (end < w.start || start > w.end) this.#decoding.bringIntoView(start, end);
  }

  /** The view as another page can show it, on the ticks of `start` to `end`, for the clipboard. */
  #forPage({ start, end }: { start: number; end: number }): MenuItem {
    return {
      label: tr("Copy for a page"),
      title: tr("As a view of the recording that opens on it, with the rows shown"),
      disabled: this.shaping || isMergePreview(this.#loaded!.src),
      why: tr("save it as a recording first"),
      run: () => this.#copy(viewForPage(this.#filesNamed(), [Math.floor(start), Math.ceil(end)], this.#rows.shown)),
    };
  }

  /** The menu's entry for the export form: why it can't open, or what opens it, the focus going back
   * to `back` once it closes. */
  #exports(back: () => HTMLElement): Pick<MenuItem, "disabled" | "why" | "run"> {
    const l = this.#loaded;
    const none = (why?: string) => ({ disabled: true, why, run() {} });
    if (!l || this.#plot.tracks.length === 0) return none();
    const fileless = this.#fileless(l);
    if (fileless) return none(fileless);
    const source = l.source as WasmSource;
    const { info } = l;
    const run = () => {
      // A page can name one twice.
      const channels = [...new Set(this.#plot.tracks.map((t) => t.channel.name))];
      const { start, end } = this.#plot.target;
      // A persistence view shows no one span of the recording.
      const timeline = this.#persistence.id === null;
      const between = timeline ? this.selection : null;
      this.#closeForm = openExport(this.root, {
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

  /** Why there is no file of `l` to write another from; null where there is one. */
  #fileless(l: Loaded): string | null {
    if (this.shaping || isMergePreview(l.src)) return tr("save it as a recording first");
    // A page's own loader gives none.
    return l.source instanceof WasmSource ? null : tr("this page gives no file of it");
  }

  /** Asks what to call A to B as a recording of its own, and saves it. */
  #saveStretch(): void {
    const [l, s] = [this.#loaded, this.selection];
    if (!l || !s || this.#fileless(l)) return;
    const { info, src } = l;
    const from = this.root.activeElement as HTMLElement | null;
    this.#closeForm = openTrim(this.root, {
      source: l.source as WasmSource,
      name: this.#fileStem(src),
      from: s.start,
      to: s.end,
      lasts: formatInterval(s.end - s.start, info.timebase, readingStep(info)),
      fetches: isRegistered(src) ? null : (info.bytes ?? null),
      unwritten: this.#tools?.writer.unwritten ?? null,
      sidecar: () => this.#sidecarShown(l),
    }, () => (from ?? this.#plotBox).focus({ preventScroll: true }));
  }

  /** The sidecar of `l` with every change made to it here, those still on their way too. */
  async #sidecarShown({ src, info }: Loaded): Promise<SidecarShown> {
    await this.#decoding.changing();
    await this.#annotationsIn();
    const { annotations } = this.#loaded!;
    const files = this.#sidecarFiles(src);
    // One the page began and nothing is in yet is none.
    const hand = files || info.bundled || !isBlank(annotations) ? this.#annotationsText : null;
    return { files, hand, recipe: this.#decoding.changedRecipe(annotations.decode.analyses), gone: [...(this.#tools?.writer.gone ?? [])] };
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
    const picture = inEnglish(() => (folded ? this.#persistence.picture(under, this.#laidOver()) : this.#tools!.levels.without(() => this.#plot.picture(under))));
    const name = `${this.#fileStem(src)}.png`;
    const png = await new Promise<Blob | null>((made) => picture.toBlob(made));
    if (!png) return this.fail(new Error(tr("the picture, {width} by {height} pixels, is larger than this browser saves", { width: picture.width, height: picture.height })));
    download(name, png);
    this.#say(tr("Saved {file}", { file: name }));
  }

  /** The tick under a viewport x, or null before the view is drawn. */
  tickAt(clientX: number): number | null {
    if (!this.#plot.layout) return null;
    return this.#plot.tickAt(clientX - this.#plotBox.getBoundingClientRect().left);
  }

  // What stands under the rows, and the full tools -------------------------------------------------

  /** Whether the view has the full tools: the strip over the axis, the foot and its lists, measuring,
   * the decoders' settings, notes, and the menus of all that. Without them it is for reading, as in a
   * page's article. What is the view and nothing else sets it, before connecting it, and it stays: the
   * Open page does. */
  get editor(): boolean {
    return this.#tools !== null;
  }

  /** The Open page of the site the view stands on, where that has one: tickwave's own. */
  set openPage(address: string) {
    this.#openLink.page = address;
    this.#renderSummary();
  }

  set editor(on: boolean) {
    if (on) this.#fullTools();
  }

  /** The full tools, made the first time they are asked for. */
  #fullTools(): Tools {
    if (this.#tools) return this.#tools;
    this.#letGo();
    this.#plot.snug = false;
    this.root.querySelector("style")!.after(el("style", null, TOOLS_CSS));
    const marks = new MeasureList({
      ...this.#selecting(),
      shown: () => this.#tools?.shelf.listed === "marks",
      see: (stretch, channel) => this.#seeFigure(stretch, channel),
      light: (s) => this.#decoding.lightFigure(s && [s.start, s.end]),
    });
    const shelf = this.#makeShelf(marks);
    this.#under.el.replaceWith(shelf.el, shelf.foot.el);
    [this.#marks, this.#under] = [marks, shelf];
    const setup = new RowSetup({
      root: this.root,
      plot: this.#plot,
      rows: this.#rows,
      hidden: this.#hidden,
      hiddenDecoders: this.#hiddenDecoders,
      lengths: this.#lengths,
      sharing: this.#sharing,
      levels: () => this.#tools?.levels ?? null,
      decoding: this.#decoding,
      loaded: () => this.#loaded,
      rename: (c) => this.#tools!.capture.rename(c),
      whole: () => [this.#start(), this.#extent()],
      zoomed: (row) => (this.#valuesFit || !this.#plot.rowTraces(row) ? null : this.#zoomedIn(row) !== null),
      fit: (row, on) => (on ? this.#fitScale(row) : this.#setRanges(row, null)),
      sizes: (row, by) => this.#tools!.handles.sizes(row, by),
      lay: (c, x) => this.#layChannel(c, x),
      listed: (id) => shelf.inSight(`decoder ${id}`),
      pressList: (id) => shelf.press(`decoder ${id}`),
      fail: (e) => this.fail(e),
    });
    const pictured: LayPicturesHost = {
      loaded: () => this.#loaded,
      palette: () => this.palette,
      decode: () => this.#decoding.decode,
      turns: (table, most) => this.#lays.turns(table, most),
      fail: (e) => this.fail(e),
    };
    const offer = new LayOffer({ lays: this.#lays, pictures: new LayPictures(pictured), fail: (e) => this.fail(e) });
    const line = new LaysLine(this.#lays, (name) => this.#plot.names.of(name));
    const laidRows = new LaysRows(this.#lays, {
      root: this.root,
      plotBox: this.#plotBox,
      pictures: new LayPictures(pictured),
      plot: () => this.#persistence.plot,
      nameOf: (name) => this.#plot.names.of(name),
    });
    this.#crosses.append(laidRows.crosses);
    // What sets views up is on its way before the press.
    for (const type of ["pointerover", "focusin"]) {
      shelf.foot.el.addEventListener(type, (e) => {
        if ((e.target as Element).closest(`[data-key="${LAYS}"]`)) void this.#lays.load();
      });
    }
    this.#scroll.append(setup.addRow, laidRows.add);
    const writer = this.#makeWriter(shelf);
    const strip = this.#makeStrip(shelf);
    const levels = new LevelsForm({
      plot: this.#plot,
      plotBox: this.#plotBox,
      head: this.#head,
      loaded: () => this.#loaded,
      palette: () => this.palette,
      page: () => setup.page?.digital() ?? null,
      shows: (name) => {
        if (this.#persistence.id !== null) this.#lays.show(null);
        this.#hidden.show(name);
      },
      layout: () => this.#layout(true),
      see: (of) => this.#scrolling(() => intoSight(of, { block: "nearest", behavior: reducedMotion() ? "auto" : "smooth" })),
      hideProbe: () => this.#prober.hide(),
      found: () => this.#prober.probe(),
      fail: (e) => this.fail(e),
    });
    const [editor, info] = [this.#editor, () => this.#loaded?.info ?? null];
    const capture = new Capture({
      levels: () => levels.listed,
      plot: this.#plot,
      plotBox: this.#plotBox,
      scroll: this.#scroll,
      addRow: setup.addRow,
      over: this.#over.el,
      editor,
      left: () => this.#left(),
      loaded: () => this.#loaded,
      settled: () => this.settled(),
      layout: () => this.#layout(true),
      fail: (e) => this.fail(e),
    });
    this.#tools = {
      strip,
      corner: new Corner(this.root, this.#over.corner, {
        boundary: () => this.#viewer,
        entries: (back) => this.#entries(back),
        decoded: () => this.#decoding.recordLine,
        notes: () => shelf.notesSaid,
        agents: () => (this.#loaded ? agentsIn(this.#decoding.annotationsOf(this.#loaded)) : { count: 0, more: false }),
        included: async (name, text) => {
          const { src, source } = this.#loaded!;
          const files = this.#sidecarFiles(src) ?? { kind: "local", files: source instanceof WasmSource ? await source.bundledFiles() : [] };
          return (await includedBy({ name, text }, files, new AbortController().signal)).files;
        },
        digital: (name) => {
          const channel = this.#loaded?.info.channels.findIndex((c) => c.name === name) ?? -1;
          if (channel >= 0) levels.open(channel);
        },
        note: () => ({ may: writer.can, on: writer.on, can: this.#persistence.id === null }),
        pressNote: () => (writer.on ? writer.leave() : writer.write()),
        works: (ways) => this.#works(ways),
        stays: (columns) => this.#decoding.stays(columns),
        stands: () => (this.#loaded ? { view: this.#standNow(), cursors: this.cursors, shown: this.#rows.shown } : null),
        stand: (to) => this.#standLike(to),
        pictures: capture.pictures,
        opens: () => (this.#loaded && this.#annotated ? { shown: this.#rows.shown, window: wholeTicks(this.#plot.target), stored: this.#loaded.annotations.declared.view } : null),
        hiddenDecoders: () => this.#hiddenDecoders.listed,
        hideDecoders: (ids) => {
          this.#hiddenDecoders.only(ids);
          this.#layout(true);
        },
        arranged: () => (this.#loaded ? this.#arranged() : null),
        arrange: (to) => this.#arrange(to),
        landed: () => this.#annotationsIn(),
        see: (what) => this.#see(what),
        took: (said) => (said ? this.#say(said.text, 8000, said.undo) : this.#unsayUndo()),
        decoderName: (decoder, version) => this.#decoding.decode?.analyses?.decoders.find((d) => d.name === decoder && d.version === version)?.label ?? null,
      }),
      shelf,
      setup,
      writer,
      keys: new KeysList(this.root, () => ({ wheel: this.#wheel, settings: this.#ways !== null })),
      stands: new Stands({ now: () => this.#standNow(), saved: () => this.#standSaved(), stand: (to) => (this.#tools!.corner.arranges(), this.#standAt(to)) }),
      handles: new RowHandles({ plot: this.#plot, plotBox: this.#plotBox, head: this.#head, layout: () => this.#layout(true), hideProbe: () => this.#prober.hide() }),
      levels,
      capture,
      line,
      laidRows,
      offer,
      ends: new Ends(this.#over, { plot: this.#plot, editor, strip, capture, info, whole: () => ({ start: this.#start(), end: this.#extent() }) }),
    };
    this.#rows.remake();
    if (this.#loaded) {
      shelf.notesChanged();
      shelf.foots();
      this.#layout(true);
    }
    return this.#tools;
  }

  #makeStrip(shelf: Shelf): Strip {
    return new Strip(this.#over, {
      plot: this.#plot,
      info: () => this.#loaded?.info ?? null,
      whole: () => ({ start: this.#start(), end: this.#extent() }),
      piece: () => {
        const { view, target, minSpan } = this.#plot;
        if (this.#persistence.id === null) return { name: tr("Window in the whole capture"), view, target, least: minSpan };
        const { within } = this.#lays;
        return { name: tr("The part of the recording looked at"), view: within, target: within, least: this.#lays.least };
      },
      marks: () => {
        const found = { errors: this.#plot.decoded.errors ?? NO_ERRORS, searched: this.#decoding.searched };
        if (this.#persistence.id !== null) return { ...found, listed: null, laid: this.#lays.marks, picked: null, cursors: { a: null, b: null }, pins: [] };
        const picked = middleOf(shelf.pair ?? this.#decoding.selectedFull ?? this.#noteAt(this.#plot.focus));
        return { ...found, listed: shelf.starts, laid: null, picked, cursors: this.#plot.cursors, pins: this.#editor.pinned };
      },
      holds: () => this.#persistence.id === null || this.#lays.stand !== null,
      go: (to, glide) => (this.#persistence.id === null ? this.#go(to, glide) : this.#lays.slideTo(to)),
      zoom: (factor) => (this.#persistence.id === null ? this.#zoomBy(factor, null) : this.#lays.widen(factor, null)),
      wheeled: (e, tick) => {
        if (this.#persistence.id !== null) {
          if (Math.abs(e.deltaY) < Math.abs(e.deltaX) || !(e.ctrlKey || e.metaKey || this.#wheelZooms || this.#wheel !== "pressed")) return;
          e.preventDefault();
          this.#lays.widen(Math.exp(e.deltaY * (e.deltaMode === 1 ? 16 : 1) * 0.004), tick);
          return;
        }
        const l = this.#plot.layout;
        const { start, end } = this.#plot.target;
        const at = Math.max(0, Math.min(1, (tick - start) / (end - start)));
        if (l) this.#wheeled(e, l.plotLeft + at * (l.plotRight - l.plotLeft), this.#wheelZooms || this.#wheel !== "pressed", false);
      },
    });
  }

  /** The pointer is off the plot, or over what stands on it. */
  #left(): void {
    this.#onAxis = false;
    this.#prober.pointer = null;
    this.#prober.hide();
    this.#rows.read();
    this.#hoverBox = null;
    this.#lengths.point(null);
    this.#tools?.levels.point(null);
    this.#hoverColumn = this.#hoverStop = null;
    this.#decoding.placeWash();
    this.#decoding.hover(null);
    if (this.#plot.hoverRow === null && this.#plot.hoverNote === null) return;
    this.#plot.hoverRow = this.#plot.hoverNote = null;
    this.#plot.invalidate();
  }

  #selecting(): SelectingHost {
    return {
      plot: () => this.#plot,
      loaded: () => this.#loaded,
      emit: (name, detail) => this.emit(name, detail),
      fail: (e) => this.fail(e),
    };
  }

  /** What the card asks, in an article and in the shelf. */
  #cardHost(): CardShelfHost {
    return {
      decode: () => this.#decoding.decode,
      go: (at) => void this.#decoding.select(at, true),
      follow: (citation) => this.#decoding.follow(citation),
      frame: () => (this.#under.noted ? void this.show(this.#plot.focus!) : this.#decoding.frameSelected()),
      bring: (start, end) => void this.#decoding.bringIntoView(start, end),
      light: (stretch) => this.#decoding.light(stretch),
      plot: () => this.#plot,
      plotAt: () => this.#plotBox.getBoundingClientRect().left,
      column: () => this.#plot.layout?.plotLeft ?? 0,
      notesOn: (s) => this.#notesOn(s),
      readsOf: (id) => this.#readsOf(id),
      openNote: (id) => this.#openNote(id),
      menu: (of, at, back) => this.#menus.item.open(of, at, back),
      noteMenu: (id, at, back) => this.#menus.ofNote(id, at, back),
      back: () => this.#plotBox.focus({ preventScroll: true }),
      letGo: () => this.#letGo(),
      changing: (make, pressed) => this.#changing(make, pressed),
      fail: (e) => this.fail(e),
    };
  }

  /** Nothing is selected any more: no item, no note and no pair. */
  #letGo(): void {
    this.#decoding.selectItem(null);
    this.#under.setNote(null);
    this.#tools?.shelf.setPair(null);
    this.#plot.focus = null;
    this.#plot.invalidate();
  }

  #makeShelf(marks: MeasureList): Shelf {
    const info = () => this.#loaded?.info ?? null;
    const step = (i: RecordingInfo, of?: number) => readingStep(i, of === undefined ? [] : [of]);
    const time = (tick: number, of?: number) => {
      const i = info();
      return i ? formatInterval(tick, i.timebase, step(i, of)) : "";
    };
    const { length, timebase } = { length: () => info()?.length ?? 0, timebase: () => info()?.timebase ?? { num: 1, den: 1 } };
    const shelf: Shelf = new Shelf({
      ...this.#cardHost(),
      go: (at) => this.#decoding.select(at, true),
      stopLook: () => this.#decoding.stopLook(),
      length,
      timebase,
      time,
      ms: (tick, of) => {
        const i = info();
        return i ? plainMs(tick, i.timebase, step(i, of)) : "";
      },
      widestTime: () => (info() ? time(length()) : null),
      about: (tick, within) => {
        const i = info();
        if (!i) return "";
        const step = readingStep(i);
        const near = { num: Math.max(1, Math.round(within)), den: 1 };
        return formatInterval(Math.round(tick), i.timebase, near.num * step.den > step.num ? near : step);
      },
      window: () => [Math.floor(this.#plot.target.start), Math.ceil(this.#plot.target.end)],
      beside: () => {
        const { palette } = this.#plot;
        const l = this.#loaded;
        return l && palette && { source: l.source, info: l.info, palette, name: (i) => this.#plot.names.of(l.info.channels[i].name) };
      },
      notes: () => (this.#loaded ? this.#decoding.annotationsOf(this.#loaded).list : []),
      readNotes: () => this.#readNotes(),
      partial: () => this.#loaded?.annotations.partial === true,
      annotated: () => this.#annotated,
      awaitsNotes: () => !this.#annotated && this.#expectsNotes,
      lays: () => this.#lays.entry(),
      pressLays: () => void this.#lays.press(),
      mayWrite: () => this.#tools?.writer.can === true,
      writeNote: (id) => this.#tools?.writer.about(id),
      editNote: (id) => this.#tools?.writer.edit(id),
      removeNote: (id) => void this.#tools?.writer.remove(id),
      leaving: (then) => this.#leaving(then),
      channels: () => (info()?.channels ?? []).map((c) => this.#plot.names.of(c.name)),
      selected: () => this.#decoding.selectedFull,
      noted: () => (shelf.noted ? this.#plot.focus : null),
      goToNote: (id) => this.#openNote(id),
      goToTime: (tick) => this.#goToTime(tick),
      goToChannel: (channel) => {
        const { name } = info()!.channels[channel];
        if (this.#hidden.has(name)) this.#hidden.show(name);
        else this.#rows.show(channel);
      },
      setUp: (analysis, back) => this.#tools?.setup.decoders.openEdit(analysis, () => back() ?? this.#plotBox),
      marksName: () => (this.selection ? trMark("A to B") : this.#plot.cursors.a !== null ? trMark("At A") : null),
      pairs: {
        loaded: () => this.#loaded,
        name: (i) => this.#plot.names.of(info()!.channels[i].name),
        drawn: () => this.#digital.map((t) => t.index),
        pointed: () => this.#pointedWire(),
        shape: () => {
          const names = info()!.channels.map((c) => c.name);
          return this.#editor.shaped.map(({ channel, by, keep }) => ({ channel: names.indexOf(channel), by, keep }));
        },
        select: (p) => this.#selectPair(p),
      },
      paired: () => {
        this.#decoding.placeSelected();
        this.#tools?.strip.follow();
      },
      loaded: () => this.#loaded,
      measure: (start, end) => {
        if (this.#ends(start, end)) return this.#takeMarksAway();
        this.#setMarks({ a: start, b: end });
        const on = shelf.pair?.on;
        if (on) this.#on = { a: on[0], b: on[1] };
      },
      measured: (start, end) => this.#ends(start, end),
      expect: (of, expects) => void this.#decoding.expect(of, expects),
      noteShown: (of) => this.#decoding.noteShown(of),
      menuAt: (item, at, back) => void this.#menus.ofItem(item, at, back),
      copy: (text) => this.#copy(text),
      step: (which) => void (shelf.noted ? this.#stepNote(which === "next" ? 1 : -1) : this.#decoding.stepItem(which)),
      canStep: (which) => (shelf.noted ? this.#noteBeside(which === "next" ? 1 : -1) !== undefined : this.#decoding.canStep(which)),
      notePlace: () => {
        const [at, list] = this.#likeNoted();
        return at < 0 ? null : [at + 1, list.length];
      },
      sized: () => this.#sized(),
      marked: () => this.#tools?.strip.follow(),
      listed: (key) => {
        this.#pairsPress = null;
        if (key === "marks") void this.#marks.render();
        this.#flags.follow();
      },
    }, marks);
    return shelf;
  }

  #makeWriter(shelf: Shelf): Writer {
    return new Writer({
      loaded: () => this.#loaded,
      notes: () => this.#loaded && this.#decoding.annotationsOf(this.#loaded),
      note: (id) => this.#noteAt(id),
      selected: () => (shelf.noted ? null : this.#decoding.selectedFull),
      pair: () => shelf.pair?.span ?? null,
      wiresOf: (k) => this.#decoding.wiresOf(k),
      shelf: () => shelf,
      time: (tick) => formatInterval(tick, this.#loaded!.info.timebase, readingStep(this.#loaded!.info)),
      nameOf: (name) => this.#plot.names.of(name),
      look: (role) => {
        const look = typeof role === "string" ? this.#plot.lookOf(role) : roleLook(this.#plot.palette!, [role], role.name);
        return look && { look, line: this.#plot.palette!.lineWeight };
      },
      marks: () => ({ ...this.#plot.cursors }),
      setMarks: (m) => this.#setMarks(m),
      takeMarksAway: () => this.#takeMarksAway(),
      see: (start, end) => this.#bring(start, end),
      movedBy: (channels, measure) => this.#editor.movedBy(channels, measure),
      figure: async ({ channel, what }, start, end) => {
        const l = this.#loaded!;
        const at = l.info.channels.findIndex((c) => c.name === channel);
        const many = (await l.source.edgeCount?.(at, start, end)) ?? 0;
        return many > WHILE_WRITING ? "" : ((await this.#figure({ channel, what: what as MeasureKind }, start, end))?.value ?? null);
      },
      draw: (note, instead, role) => {
        // The lane would move the rows under a drag, whose ends go by the row it is on.
        if (note && this.#drag?.stretch && !this.#plot.layout?.laneHeight) return;
        const lane = (note === null) !== (this.#plot.draft === null);
        this.#plot.draft = note && { note, instead, role };
        // The lane may come and go with it.
        if (lane) this.#layout(true);
        else this.#plot.invalidate();
      },
      landed: () => this.#annotationsIn(),
      again: () => this.#annotateAgain(),
      open: async (id, go) => {
        if (go) {
          this.#openNote(id);
          // The page's list may lie far under it. At once: Firefox drops a smooth scroll here, as
          // the card's opening moves the page under it.
          shelf.el.scrollIntoView({ block: "nearest" });
          return;
        }
        if (this.#loaded?.annotations.decode.pending.some((w) => w.alias.id === id)) await this.#decoding.decode?.ready;
        const a = this.#noteAt(id);
        if (!a) return;
        this.#stand(a);
        shelf.openDetails();
        this.#plot.invalidate();
      },
      back: () => this.#plotBox.focus({ preventScroll: true }),
      fail: (e) => this.fail(e),
    });
  }

  /** Runs `then` once the note being written is let go. */
  #leaving(then: () => void): void {
    if (this.#tools) this.#tools.writer.leave(then);
    else then();
  }

  /** A press on note `id` in the lane opens its card, unless the page shows what it says itself. */
  #pressNote(id: string): void {
    if (!this.emit("tickwave-annotation", { id }, true)) return void this.#show(id, null, false);
    this.#openNote(id);
    this.#pressed("lane");
  }

  /** Shows note `id` on the plot, and what it says on its card. */
  #openNote(id: string): void {
    const a = this.#noteAt(id);
    if (a) {
      this.#stand(a);
      this.#under.openDetails();
    }
    if (a && this.#unread(id)) this.#go(this.#around(a.start, a.end, this.#loaded!.info.length), true);
    else void this.show(id);
  }

  #copy(text: string | Promise<string>): void {
    const { clipboard } = navigator;
    if (typeof text === "string") void clipboard?.writeText(text).catch(() => {});
    else {
      // One that is never read, as where the browser refuses it, is no failure.
      text.catch(() => {});
      void clipboard?.write([new ClipboardItem({ "text/plain": text })]).catch(() => {});
    }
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

  /** The recording, and its sidecar where that isn't in it, as another page can name them: by their
   * addresses, and a file opened here by its name. */
  #filesNamed(): { readonly src: string; readonly annotations: string | null } {
    const src = this.#src!;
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

  /** How the page's reader has the view work, where the page says. */
  #ways: Ways | null = null;

  /** What the plain wheel does over the plot: it zooms at once, or once the plot is `pressed`, or scrolls
   * the rows. Where no rows scroll, over the strip, a value scale and a persistence view, it zooms at once
   * for those who have it scroll them. */
  get #wheel(): Ways["wheel"] | "pressed" {
    return this.#ways?.wheel ?? (this.getAttribute("wheel") === "zoom" ? "zoom" : "pressed");
  }

  #works(ways: Ways): void {
    this.#ways = ways;
    if (ways.fit !== this.#valuesFit) {
      // Let go by its attribute, each row keeps the range it shows; a reader asks for whole scales.
      if (!ways.fit) this.#plot.ranges.clear();
      this.#keepFitted(ways.fit);
    }
    void this.#decoding.works(ways);
  }

  #local(e: { readonly clientX: number; readonly clientY: number }): Point {
    const r = this.#plotBox.getBoundingClientRect();
    return { x: e.clientX - r.left, y: this.#head.local(e.clientY - r.top) };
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
    return this.#goThere(() => {
      if (end > start) this.#go(this.#around(start, end, this.#loaded!.info.length), true);
      else this.#goToTime(start);
    }, [channel]);
  }

  /** Has the rows of `channels` in sight, the last above all, and the window where `go` takes it:
   * the way back from there. */
  #goThere(go: () => void, channels: readonly number[]): () => void {
    const was = { ...this.#plot.target };
    const stood = this.#scroll.scrollTop;
    this.#scrolling(() => channels.forEach((c) => this.#rows.bringChannel(c)));
    const put = this.#scroll.scrollTop;
    go();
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
    const typing = (e.target as Element).closest("input, textarea, select, [contenteditable], [role=dialog]");
    if (browserKey(e) || e.defaultPrevented || typing) return;
    const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
    if (this.#anyKey(key)) return e.preventDefault();
    // Its foot's entry keeps the focus, for another press of it.
    if (this.#persistence.id !== null) return void (key === "Escape" && this.#persistence.keydown(e));
    const shelf = this.#tools?.shelf;
    if (key === "Backspace") this.#travel(e.shiftKey ? "forward" : "back");
    else if (!shelf) return;
    else if ((key === "n" || key === "p") && shelf.steps) shelf.step(key === "n" ? 1 : -1);
    else if (key === "m" && this.#plot.cursors.a !== null) shelf.press("marks");
    else if (key === "e" && this.selection && this.#digital.length > 0) void this.#pressPairs();
    else return;
    e.preventDefault();
  }

  /** The keys that work over a persistence view too, and on a page that is the view, wherever the
   * focus is but in a field. */
  #anyKey(key: string): boolean {
    const tools = this.#tools;
    if (!tools) return false;
    if (key === "?") tools.keys.press(() => this.#plotBox);
    else if (key === "/") {
      if (this.#persistence.id !== null) this.#lays.show(null);
      tools.shelf.find();
    } else return false;
    return true;
  }

  readonly #onPageKey = (e: KeyboardEvent) => {
    const on = e.composedPath()[0];
    if (!this.open || e.defaultPrevented || browserKey(e)) return;
    if (on instanceof Element && on.closest("input, textarea, select, [contenteditable], dialog, [role=dialog]")) return;
    if (this.#anyKey(e.key)) e.preventDefault();
  };

  /** Begins a note about a decoded item, selected or not. */
  async #noteOn({ analysis, key }: ItemAt): Promise<void> {
    try {
      const s = await this.#decoding.decode?.select(analysis, key);
      if (s) this.#tools?.writer.about(s);
    } catch (e) {
      if (!isAbort(e)) this.fail(e);
    }
  }

  /** From A to B, and what its menu has; null where either is unset, and over a persistence view. */
  #stretch(): ReturnType<PlotMenusHost["stretch"]> {
    const [l, s] = [this.#loaded, this.#persistence.id === null ? this.selection : null];
    if (!l || !s) return null;
    const { info } = l;
    const items = (): MenuItem[] => {
      const writer = this.#tools?.writer;
      const trim = this.#flagTools().find((t) => t.key === "trim");
      const fileless = this.#tools && this.hasAttribute("download") && !trim ? this.#fileless(l) : null;
      return [
        { label: tr("Zoom to it"), run: () => this.#go(this.#around(s.start, s.end, info.length), true) },
        ...(writer?.can ? [{ label: tr("Note this…"), run: () => writer.write() }] : []),
        this.#forPage(s),
        ...(trim ? [entryOf(trim)] : fileless ? [{ label: saveStretch().title, disabled: true, why: fileless, run() {} }] : []),
      ];
    };
    return { ...s, lasts: formatInterval(s.end - s.start, info.timebase, readingStep(info)), items };
  }

  /** What has the cursors that show. */
  get #cursored(): Cursored {
    if (this.#persistence.id !== null) return this.#persistence;
    return {
      plot: this.#plot,
      reach: [0, this.#loaded?.info.length ?? 0],
      grab: (which, e) => this.#grabCursor(which, e),
      drag: (e) => this.#dragged(e),
      drop: (e) => this.#dropped(e),
      put: (which, tick) => this.#goTo(which, tick),
    };
  }

  /** What stands beside the cursors' flags. */
  #flagTools(): readonly FlagTool[] {
    const clear: FlagTool =
      { key: "clear", icon: "close", words: null, title: this.#cursored.plot?.cursors.b === null ? tr("Take A away") : tr("Take A and B away"), on: null, press: () => (this.#persistence.id === null ? this.#takeMarksAway() : this.#persistence.clearMarks()) };
    if (!this.#tools || this.#persistence.id !== null) return [clear];
    const { shelf } = this.#tools;
    const [measuring, pairing, both] = [shelf.inSight("marks"), this.#pairing, this.selection !== null];
    const measure = () => shelf.press("marks", this.#flags.tool("measure"));
    const list = (key: "measure" | "pairs", icon: IconName, words: string, title: string, keys: string, is: boolean, undoes: string, press: () => void): FlagTool =>
      ({ key, icon, words, title, keys, on: { is, undoes }, press });
    return [
      both
        ? list("measure", "marks", tr("Measure"), tr("What each channel does from A to B"), "M", measuring, tr("Put away what each channel does"), measure)
        : list("measure", "marks", tr("Measure"), tr("What each channel reads at A"), "M", measuring, tr("Put away what each channel reads"), measure),
      ...(both && this.#digital.length > 0
        ? [list("pairs", "pairs", tr("Every pair"), tr("Every pair of edges like these two"), "E", pairing, tr("Put away every pair"), () => void this.#pressPairs())]
        : []),
      ...(both && this.shaping ? [{
        key: "trim",
        icon: "cut",
        words: null,
        title: tr("Keep only A to B of every channel"),
        on: { is: this.#editor.toStretch, undoes: tr("Put back what each channel kept") },
        press: () => this.#pressTrim(),
      } as const] : []),
      ...(both && this.hasAttribute("download") && this.#loaded && !this.#fileless(this.#loaded) ? [{ ...saveStretch(), press: () => this.#saveStretch() }] : []),
      clear,
    ];
  }

  get #digital(): readonly Track[] {
    return this.#plot.drawn.filter((t) => t.channel.kind === "digital");
  }

  /** The cursors and the channels they were put on, in words to tell them from others. */
  get #marked(): string {
    return Object.values({ ...this.#plot.cursors, onA: this.#on.a, onB: this.#on.b }).join();
  }

  /** Whether every pair like the cursors' is in sight. */
  get #pairing(): boolean {
    const shelf = this.#tools?.shelf;
    return !!shelf && shelf.inSight("pairs") && shelf.pairs.isFor(this.#marked);
  }

  /** The press on every pair whose edges are looked for: none any more once a list opens or shuts, or a
   * cursor moves. */
  #pairsPress: object | null = null;

  /** Lists every pair of edges like those the cursors stand on; pressed again, what was listed
   * before, or nothing. */
  async #pressPairs(): Promise<void> {
    const { shelf } = this.#fullTools();
    const tool = this.#flags.tool("pairs");
    const { pairs } = shelf;
    if (this.#pairing) {
      if (pairs.takeBack()) this.#flags.follow();
      else shelf.shutList(tool);
      return;
    }
    const [of, press] = [this.#marked, (this.#pairsPress = {})];
    try {
      const ends = await this.#cursorEnds();
      if (!ends || of !== this.#marked || press !== this.#pairsPress) return;
      pairs.take(ends, of);
      shelf.openList("pairs", tool);
    } catch (e) {
      if (!isAbort(e)) this.fail(e);
    }
  }

  /** The edges the cursors stand on, the earlier first, that of the channel a cursor was put on
   * before another's. One on no edge stands for the rises of that channel. */
  async #cursorEnds(): Promise<readonly [PairEnd, PairEnd] | null> {
    const l = this.#loaded;
    const { a, b } = this.#plot.cursors;
    const drawn = this.#digital.map((t) => t.index);
    if (!l || a === null || b === null || drawn.length === 0) return null;
    const end = async (at: number, on: number): Promise<PairEnd> => {
      const own = drawn.includes(on) ? on : drawn[0];
      for (const channel of new Set([own, ...drawn])) {
        const { level, ticks } = await l.source.edges(channel, at, at + 1);
        if (ticks.length > 0) return { channel, kind: level === 0 ? "rise" : "fall" };
      }
      return { channel: own, kind: "rise" };
    };
    const ends = [await end(a, this.#on.a), await end(b, this.#on.b)] as const;
    return a <= b ? ends : [ends[1], ends[0]];
  }

  /** The digital channel whose row is under the pointer, else that of the row pressed last. */
  #pointedWire(): number | null {
    const at = this.#prober.pointer;
    const hit = at && this.#plot.hit(at.x, at.y);
    const under = hit?.area === "row" ? this.#plot.trackOf(hit.row) : undefined;
    if (under?.channel.kind === "digital") return under.index;
    return this.#along >= 0 ? this.#along : null;
  }

  /** Selects a pair of edges in place of an item or a note, and brings it into sight: as the window
   * is where that shows how long it is, or would show it of an edge's pair, else about it. What it gives
   * goes back from there. */
  #selectPair(p: PairShown): () => void {
    this.#tools?.shelf.setPair(p);
    this.#decoding.selectItem(null);
    this.#under.setNote(null);
    this.#plot.focus = null;
    this.#plot.invalidate();
    const { start, end } = this.#plot.target;
    const share = p.room / (end - start);
    const seen = p.room === 0 || ((p.ticks === null || share <= 0.8) && share * (this.#plot.layout?.width ?? 0) >= PAIR_PX);
    return this.#goThere(() => {
      if (seen) this.#decoding.bringIntoView(p.start, p.end);
      else this.#go(this.#around(p.start, p.start + p.room, this.#loaded!.info.length), true);
    }, [...p.on].reverse());
  }

  /** Trims every channel to A to B, and pressed again puts back what they kept. */
  #pressTrim(): void {
    const s = this.selection;
    if (this.#editor.toStretch) this.#editor.takeBack();
    else if (s) this.#editor.trimTo(s.start, s.end);
  }

  #unsayKeys(): void {
    for (const keys of [KEYS_SAID, FOLDED_KEYS_SAID]) this.#unsay(keys);
  }

  #listen(): void {
    const box = this.#plotBox;
    // A persistence view has no one place of the recording under the pointer.
    asksForMenu(box, (at) => this.#persistence.id === null && !this.#pinch && this.#menus.open(at));
    // In the capture phase: a press on a scale or a handle counts as one in the plot.
    const pressed = (e: PointerEvent) => {
      this.#wheelZooms ||= e.pointerType !== "touch";
      this.#unsayKeys();
    };
    for (const e of [box, this.#over.el]) e.addEventListener("pointerdown", pressed, { capture: true });
    this.root.querySelector(".stage")!.addEventListener("pointerleave", () => (this.#wheelZooms = false));
    this.#viewer.addEventListener("keydown", (e) => this.#viewerKey(e));
    box.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || !this.#plot.layout) return;
      const p = this.#local(e);
      this.#pointers.set(e.pointerId, p);
      // A finger on a row's name or its scale's figures may come to press them.
      const on = (e.target as Element).closest("button, .scale") !== null;
      if (!on) box.setPointerCapture(e.pointerId);
      this.#resting.stop();
      // A drag or a pinch during an ease starts from where the ease was going.
      if (this.#plot.easing) this.#plot.view = { ...this.#plot.target };
      if (this.#pointers.size === 2) {
        if (this.#drag?.cursor && this.#drag.moved) this.#letCursorGo();
        this.#putStretchBack(this.#drag);
        this.#drag = null;
        const [a, b] = [...this.#pointers.values()];
        this.#pinch = { distance: Math.abs(a.x - b.x) || 1, mid: (a.x + b.x) / 2, view: { ...this.#plot.view }, values: this.#pinchedValues(a, b) };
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
        on,
        moved: false,
      };
      if (e.pointerType === "touch" && !which && inPlot && hit.area !== "axis") this.#resting.down(e);
    });
    box.addEventListener("pointermove", (e) => {
      const p = this.#local(e);
      if (e.pointerType === "mouse" || e.pointerType === "pen") {
        this.#prober.pointer = p;
        this.#rows.read();
      }
      if (this.#pointers.has(e.pointerId)) this.#pointers.set(e.pointerId, p);
      if (this.#resting.move(e)) {
        // Lifted over a name it presses nothing.
        if (this.#drag?.on) box.setPointerCapture(e.pointerId);
        return;
      }
      const pinch = this.#pinch;
      if (pinch && this.#pointers.size === 2) {
        this.#prober.hide();
        const [a, b] = [...this.#pointers.values()];
        if (pinch.values) {
          const { row, to } = pinch.values;
          const traces = this.#plot.rowTraces(row);
          if (traces) this.#setRanges(row, to([a.y, b.y], traces.map((t) => t.limits)));
          return;
        }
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
        if (d.on && !d.moved) box.setPointerCapture(e.pointerId);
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
      const read = this.#resting.up(e);
      const d = this.#drag;
      if (!d || d.id !== e.pointerId) return;
      this.#drag = null;
      box.classList.remove("panning");
      if (read) return;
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
          if (this.selection) {
            this.#marks.rest(true);
            this.#tools?.writer.marked();
          } else this.#putStretchBack(d);
        } else if (d.view.start === this.#plot.view.start && d.view.end === this.#plot.view.end && !d.values) {
          // A drag that couldn't pan, the whole capture shown, may have meant to set A and B.
          this.#sayKept(dragSets());
        }
        this.#prober.probe();
        return;
      }
      // What it is on takes the press.
      if (d.on) return;
      const hit = this.#plot.hit(p.x, p.y);
      const l = this.#plot.layout!;
      const inPlot = p.x >= l.plotLeft && p.x <= l.plotRight;
      const first = { x: e.clientX, y: e.clientY, at: e.timeStamp };
      if (this.#tools?.writer.waits) {
        if (!inPlot) return;
        this.#firstPress = { box: null, ...first };
        void this.#placeNote(p, hit, e.pointerType === "touch");
      }
      else if (hit.area === "lane" && hit.note) {
        const { id } = hit.note;
        this.#leaving(() => this.#pressNote(id));
      }
      // The lane between its notes, and the room under the plot, place a cursor as the rows do, on no
      // row's edges.
      else if ((hit.area === "lane" || p.y >= l.height) && inPlot) this.#placeCursorAt(Math.round(this.#plot.tickAt(p.x)), e.pointerType === "touch");
      else if (hit.area === "row" && inPlot) this.#placeCursor(p.x, hit.row, e.pointerType === "touch");
      else if (hit.area === "lengths" && inPlot) void this.#pressPulse({ channel: hit.channel, ...p }, e.pointerType === "touch");
      else if (hit.area === "track" && hit.box) {
        const { box } = hit;
        this.#leaving(() => {
          this.#firstPress = { box, ...first };
          this.#decoding.selectItem(box);
        });
      }
      else if (hit.area === "axis" && !axisDragged) this.#sayKept(axisSets());
      else if (hit.area === "track") {
        const column = this.#decoding.countedAt(hit.analysis, p.x);
        if (column) void this.#decoding.zoomTo(hit.analysis, column);
      }
    };
    box.addEventListener("pointerup", end);
    box.addEventListener("pointercancel", end);
    // Neither a finger that reads nor two scroll what the plot lies in, as one that moves up or down
    // does.
    box.addEventListener("touchmove", (e) => {
      if (e.cancelable && (this.#resting.reads || this.#pinch)) e.preventDefault();
    }, { passive: false });
    // A double click on an item's box zooms to it. Its first click has selected it, and the shelf
    // that opened for it may stand under the pointer by the second, or the rows be scrolled for it.
    // One that gives a note its place does no more: the lane may have come and moved the rows.
    let again: { readonly box: Box | null } | null = null;
    this.#viewer.addEventListener("pointerdown", (e) => {
      const first = this.#firstPress;
      this.#firstPress = null;
      const near = first && e.timeStamp - first.at < DOUBLE_MS && Math.hypot(e.clientX - first.x, e.clientY - first.y) < DRAG_PX;
      again = near && e.button === 0 ? first : null;
      if (again) e.stopPropagation();
    }, { capture: true });
    this.#viewer.addEventListener("click", (e) => {
      if (!again) return;
      e.preventDefault();
      e.stopPropagation();
      if (again.box) this.#decoding.frame(again.box.start, again.box.end);
      again = null;
    }, { capture: true });
    box.addEventListener("pointerleave", () => {
      if (!this.#resting.under) this.#left();
    });
    box.addEventListener(
      "wheel",
      (e) => {
        if (!this.#plot.layout) return;
        const { x } = this.#local(e);
        // Over the names the plain wheel is the page's: a tall view would trap the reader.
        const plain = this.#wheel !== "scroll" && (this.#wheelZooms || (this.#wheel === "zoom" && x >= this.#plot.layout.plotLeft));
        this.#wheeled(e, x, plain, e.target instanceof Element && e.target.classList.contains("scale"));
      },
      { passive: false },
    );
    box.addEventListener("focus", () => {
      // A page may put the focus here itself as it opens, on a phone too, where there are no keys.
      if (box.matches(":focus-visible") && !byFinger()) this.#sayKept(this.#persistence.id === null ? KEYS_SAID : FOLDED_KEYS_SAID, 5000);
    });
    box.addEventListener("blur", () => this.#unsayKeys());
    box.addEventListener("keydown", (e) => {
      // A key a control in the plot acted on, or one on a row's name, is theirs.
      if (browserKey(e) || e.defaultPrevented || (e.target as Element).closest?.(".row-name, [slot]")) return;
      this.#unsayKeys();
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
          this.#enter(e.shiftKey);
          break;
        case ".":
        case ">":
        case ",":
        case "<":
          this.#stepCursor(".,".includes(e.key) ? "a" : "b", ".>".includes(e.key) ? 1 : -1, this.#tools?.handles.rowOf(e.target) ?? -1);
          break;
        case "Escape":
          if (this.#drag?.cursor && this.#drag.moved) {
            this.#letCursorGo(this.#drag.cursor);
            this.#drag = null;
          } else if (this.#drag?.stretch) {
            this.#putStretchBack(this.#drag);
            this.#drag = null;
          } else if (!this.#decoding.stopLook() && !this.#tools?.shelf.halt() && !this.#tools?.levels.shut(true)) this.#clearMarks();
          break;
        default:
          return;
      }
      e.preventDefault();
    });
  }

  /** A wheel over the plot at `x`: it pans, or with Ctrl or Cmd, or `plain` as it is, zooms about
   * `x`. Where neither, the rows scroll or the page does, and the plot says how to zoom it, or `what`. */
  #wheeled(e: WheelEvent, x: number, plain: boolean, scale: boolean): void {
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
    // Rows that scroll in the view would hand the wheel on to the page at their end.
    const { classList, scrollTop, scrollHeight, clientHeight } = this.#scroll;
    const over = dy > 0 ? scrollHeight - clientHeight - scrollTop < 1 : scrollTop <= 0;
    if (this.#wheel === "scroll" && over && classList.contains("capped")) e.preventDefault();
    this.#hint(scale);
  }

  /** What two fingers at `a` and `b` zoom where they are one over the other on an analog row whose
   * scale is the reader's; else null. */
  #pinchedValues(a: { x: number; y: number }, b: { x: number; y: number }): { row: number; to: ReturnType<typeof valuePinch> } | null {
    const [on, other] = [a, b].map((p) => this.#plot.hit(p.x, p.y));
    if (this.#valuesFit || on.area !== "row" || other.area !== "row" || on.row !== other.row || Math.abs(a.y - b.y) <= Math.abs(a.x - b.x)) return null;
    const traces = this.#plot.rowTraces(on.row);
    return traces && { row: on.row, to: valuePinch(this.#plot.layout!.rows[on.row], PADDING, [a.y, b.y], traces.map((t) => t.range)) };
  }

  #hintTimer = 0;

  /** Says how to zoom: the capture, or a `scale`. Nothing where the wheel zooms as it is. */
  #hint(scale = false): void {
    if (this.#wheel !== "pressed") return;
    const command = zoomKey();
    this.#say(scale ? tr("Click the plot and scroll to zoom the scale, or {command} + scroll", { command }) : tr("Click the plot and scroll to zoom, or {command} + scroll", { command }), 1600);
  }

  /** `text` over the plot, a line, for `ms`, with a button to `undo` what it says: one that has it stays
   * as long where another line hasn't. */
  #say(text: string, ms = 2000, undo?: () => void): void {
    const hint = this.root.querySelector(".hint") as HTMLElement;
    if (!undo && this.#undoes) return;
    hint.textContent = text;
    this.#hinted = null;
    hint.ariaHidden = String(!undo);
    hint.classList.add("shown");
    clearTimeout(this.#hintTimer);
    this.#hintTimer = window.setTimeout(() => this.#hideHint(), ms);
    if (!undo) return;
    const b = el("button", null, tr("Undo"));
    b.type = "button";
    b.title = tr("{text}. Undo", { text });
    ownGestures(b);
    b.addEventListener("click", () => {
      this.#hideHint();
      undo();
    });
    hint.append(b);
    // What was pressed for it may be gone. A field that is being left has the focus nowhere until this is done.
    setTimeout(() => {
      const at = deepActiveElement();
      if (at === document.body || at?.checkVisibility() !== true) b.focus({ preventScroll: true });
    }, 0);
  }

  /** Whether the plot says something with an Undo beside it. */
  get #undoes(): boolean {
    return this.root.querySelector(".hint.shown > button") !== null;
  }

  #unsayUndo(): void {
    if (this.#undoes) this.#hideHint();
  }

  #hideHint(): void {
    const hint = this.root.querySelector(".hint") as HTMLElement;
    clearTimeout(this.#hintTimer);
    if (this.root.activeElement && hint.contains(this.root.activeElement)) this.#plotBox.focus({ preventScroll: true });
    hint.classList.remove("shown");
  }

  /** `#say` for a text that `#unsay` takes back, by its English. */
  #sayKept(english: string, ms?: number): void {
    if (this.#undoes) return;
    this.#say(of(english), ms);
    this.#hinted = english;
  }

  #hinted: string | null = null;

  /** Takes `english`'s text off the plot where it shows. */
  #unsay(english: string): void {
    const hint = this.root.querySelector(".hint") as HTMLElement;
    if (this.#hinted === english && hint.classList.contains("shown")) this.#hideHint();
  }

  #hover(x: number, y: number): void {
    const hit = this.#plot.hit(x, y);
    const cursor = this.#plot.cursorAt(x, y, false);
    // Coming onto the time axis, the plot says what a drag there does.
    if (hit.area === "axis" && !this.#onAxis && !axisDragged && !cursor && !this.#resting.reads) this.#sayKept(axisSets());
    this.#onAxis = hit.area === "axis";
    const row = hit.area === "row" ? hit.row : null;
    const note = hit.area === "lane" ? (hit.note?.id ?? null) : null;
    const box = hit.area === "track" ? hit.box : null;
    const counted = hit.area === "track" && !box ? this.#decoding.countedAt(hit.analysis, x) : null;
    const column = counted && hit.area === "track" ? { analysis: hit.analysis, ...counted } : null;
    this.#hoverBox = box;
    const said = hit.area === "track" && !box && !column ? this.#decoding.stoppedAt(hit.analysis, x) : null;
    this.#hoverStop = said !== null && hit.area === "track" ? { analysis: hit.analysis, said } : null;
    const onDots = hit.area === "lengths" && x >= this.#plot.layout!.plotLeft && !cursor;
    this.#lengths.point(onDots ? { channel: hit.channel, x, y } : null);
    this.#tools?.levels.point(cursor ? null : { x, y });
    const taken = !this.#tools?.writer.waits;
    this.#plotBox.style.cursor = cursor ? "ew-resize" : (taken && (note || box)) || this.#lengths.found ? "pointer" : taken && column ? "zoom-in" : hit.area === "axis" ? "col-resize" : "";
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
      this.#plot.mark();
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

  /** Enter on the plot: places a cursor at the view's middle, with Shift B where A is placed. Where
   * something is decoded and no note waits for its place, it selects the item at A instead. */
  #enter(shift: boolean): void {
    if (!shift && this.#plot.layout?.decoded.length && !this.#tools?.writer.waits) return this.#leaving(() => void this.#decoding.enter());
    if (shift && this.#plot.cursors.a !== null) this.#nextCursor = "b";
    this.#placeCursorAt(Math.round((this.#plot.view.start + this.#plot.view.end) / 2));
  }

  /** A cursor snaps to the nearest edge of the clicked row within a few pixels, else to a tick. */
  #placeCursor(x: number, row: number, tap: boolean): void {
    const track = this.#plot.trackOf(row);
    if (track?.channel.kind === "digital") this.#along = track.index;
    this.#placeCursorAt(this.#snapped(x, [track]).tick, tap);
  }

  /** Gives the note that waits its place at `p`, whatever the plot has there: as without a note on a
   * row or on a pulse's dot, else at the tick. */
  async #placeNote(p: { readonly x: number; readonly y: number }, hit: Hit, tap: boolean): Promise<void> {
    if (hit.area === "row") return this.#placeCursor(p.x, hit.row, tap);
    const tick = Math.round(this.#plot.tickAt(p.x));
    if (hit.area === "lengths" && (await this.#pressPulse({ channel: hit.channel, ...p }, tap))) return;
    if (this.#tools?.writer.waits) this.#placeCursorAt(tick, tap);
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

  /** Sets A and B on the edges of the pulse whose dot was pressed at `spot`: whether there is one. */
  async #pressPulse(spot: RowSpot, finger: boolean): Promise<boolean> {
    const pulse = await this.#lengths.pulseAt(spot, finger);
    if (!pulse) return false;
    this.#along = spot.channel;
    this.#setStretch({ a: pulse.from, b: pulse.to, made: true });
    return true;
  }

  /** Has A stand where drag `d` began, and B at `x`. */
  #dragStretch(d: Drag, x: number, hit: Hit): void {
    if (!d.stretch) {
      d.stretch = { from: this.#stretchEnd(d.x, d), was: { ...this.#plot.cursors }, on: this.#on };
      this.#unsay(axisSets());
    }
    const { from } = d.stretch;
    const near = this.#stretchEnd(x, hit);
    // Both by one edge make no stretch: B goes with the pointer until it is past it.
    const to = near.tick === from.tick ? { tick: Math.round(this.#plot.tickAt(this.#inside(x))), on: null } : near;
    this.#setCursors(from.tick, to.tick === from.tick ? null : to.tick);
    this.#on = { a: from.on ?? this.#along, b: to.on ?? this.#along };
    this.#nextCursor = "a";
    this.#plot.mark();
    this.#marks.follow();
  }

  /** The marks as they were before drag `d` set a stretch, where it did. */
  #putStretchBack(d: Drag | null): void {
    if (!d?.stretch) return;
    const { was, on } = d.stretch;
    this.#marks.rest();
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
    this.#drag = { id: e.pointerId, x, y, area: "axis", sets: false, row: -1, view: { ...this.#plot.view }, values: null, cursor, stretch: null, on: false, moved: false };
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
    if (this.#moveCursor(which, tick)) this.#marks.follow();
  }

  /** Ends a cursor's drag, putting back the cursor `back` gives where it was. */
  #letCursorGo(back?: { readonly which: "a" | "b"; readonly was: number }): void {
    if (back) this.#moveCursor(back.which, back.was);
    this.#marks.rest();
  }

  /** Moves cursor `which` to `tick`, the other where it is. Whether that moved it. */
  #moveCursor(which: "a" | "b", tick: number): boolean {
    const { a, b } = this.#plot.cursors;
    if ((which === "a" ? a : b) === tick) return false;
    this.#setCursors(which === "a" ? tick : a, which === "b" ? tick : b);
    this.#nextCursor = this.#plot.cursors.b === null ? "b" : "a";
    this.#plot.mark();
    return true;
  }

  /** Moves a cursor to a `tick` typed in and shows it there, or gives how far the capture goes. */
  #goTo(which: "a" | "b", tick: number): string | null {
    const info = this.#loaded?.info;
    if (!info) return null;
    const [start, end] = [this.#start(), this.#extent()];
    if (tick < start || tick > end) {
      const time = (t: number) => formatInterval(t, info.timebase, readingStep(info));
      return tr("The capture goes from {from} to {to}", { from: time(start), to: time(end) });
    }
    if (this.#moveCursor(which, tick)) void this.#marks.render();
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
      this.#say(tr("No digital channel to step along"));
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
      this.#say(dir > 0 ? tr("No edge of {channel} after this", { channel: name }) : tr("No edge of {channel} before this", { channel: name }));
      return;
    }
    if (on.index !== this.#steppedAlong) this.#say(tr("Along {channel}", { channel: name }));
    this.#steppedAlong = on.index;
    this.#along = on.index;
    this.#moveCursor(to, edge.axis);
    this.#reveal(edge.axis);
    await this.#marks.render();
  }

  /** Takes back the trim just made, where one was, else removes both cursors. */
  #clearMarks(): void {
    if (!this.#editor.takeBack()) this.#takeMarksAway();
  }

  /** Those of a note being written go with it, unless it can do without. */
  #takeMarksAway(): void {
    const writer = this.#tools?.writer;
    if (writer?.on && !writer.spares) return writer.leave();
    this.#firstPress = null;
    this.#stepping.run++;
    this.#setMarks({ a: null, b: null });
  }

  /** A and B as a page sets them, held to the capture; both away where a stretch has no length. */
  #setStretch({ a, b, made }: PageMarks): void {
    const held = (tick: number | null) => (tick === null ? null : Math.max(this.#start(), Math.min(this.#extent(), tick)));
    const [from, to] = [held(a), held(b)];
    this.#setMarks(made && from === to ? { a: null, b: null } : { a: from, b: to });
    if (made && this.selection) void this.#marks.render(true);
  }

  #setMarks({ a, b }: Marks): void {
    this.#setCursors(a, b);
    this.#nextCursor = a !== null && b === null ? "b" : "a";
    this.#plot.mark();
    void this.#marks.render();
    this.#tools?.shelf.marksChanged();
  }

  /** Places cursor A, or B after it, at `tick`; A by a tap where `tap`: the plot then says that the
   * next tap places B. */
  #placeCursorAt(tick: number, tap = false): void {
    if (this.#nextCursor === "a") {
      this.#setCursors(tick, null);
      this.#nextCursor = "b";
      if (tap) this.#sayKept(TAP_AGAIN, 4000);
    } else {
      this.#unsay(TAP_AGAIN);
      this.#setCursors(this.#plot.cursors.a, tick);
      this.#nextCursor = "a";
    }
    this.#plot.mark();
    void this.#marks.render();
  }

  /** Moves the cursors, and tells the page with `tickwave-cursor` when they change: each cursor's
   * tick, and its time at the recording's resolution; null where one is not placed. */
  #setCursors(a: number | null, b: number | null): void {
    const was = this.#plot.cursors;
    this.#plot.cursors = { a, b };
    if (was.a === a && was.b === b) return;
    this.#pairsPress = null;
    this.#on = { a: was.a === a ? this.#on.a : this.#along, b: was.b === b ? this.#on.b : this.#along };
    this.#editor.forgetTrim();
    this.#tools?.shelf.marksChanged();
    const info = this.#loaded?.info;
    // A cursor is tied to no channel: it reads at the finest source's tick.
    const time = (t: number | null) => (t === null || !info ? null : formatInterval(t, info.timebase, readingStep(info)));
    this.emit("tickwave-cursor", { a, b, aTime: time(a), bTime: time(b) });
    this.#tools?.writer.marked();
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
