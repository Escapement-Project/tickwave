// A decoded view's side panel, under its rows or beside them: the selected item in full, an
// analysis's items as a list, and its text: the decode's results. The decoders themselves are
// configured in the decoder dialog (decoders.ts), from the tracks' names and the toolbar's ⋯ menu.
// The item, the List's rows, the Text's lines and what either says in place of rows come from the
// decode worker's answers; the panel sets them, its own notes on what it has to show and its
// controls' words, and fits them to its rows. Each tab's secondary actions are in its ⋯ menu,
// and each choice among several is one control: a dropdown, or a list filtered as the reader types.

import type { AnalysisInfo, Finding, FoundPage, ItemAt, ItemKey, ListPage, Ranked, Selected, SpanListed, TextPage } from "../decode/protocol.ts";
import { CUT_WORDS } from "./ends.ts";
import { sameKey } from "../render/decoded.ts";
import { download, el, held } from "./dom.ts";
import { Menu, Picker, type Choice } from "./menu.ts";

/** A list row's and a line of text's height, CSS pixels: what `--tickwave-panel-lines` counts. */
export const PANEL_ROW = 18;
/** The most lines the panel's content takes where the page sets none. */
const LINES = 24;
/** The fewest lines the panel beside the plot takes, however short the plot. */
export const BESIDE_LINES = 12;
/** Rows asked for at a time, past those on screen. */
const PAGE = 64;
/** The least time between two reads of the List or the Text as the decode's answers come, ms: a
 * pan's answers come a frame apart. */
const REFRESH_MS = 100;
/** How long the window stands still before it is decoded for the Text, in ms. */
const STILL_MS = 250;
/** How long a tab's line says it copied, ms. */
const COPIED_MS = 2000;

export const PANEL_CSS = `
.panel { margin: 6px 10px 0 14px; font-size: 13px; line-height: ${PANEL_ROW}px; }
.panel .bar { display: flex; align-items: center; gap: 6px; border-bottom: 1px solid var(--hair, GrayText); padding-bottom: 4px;
  margin-bottom: 4px; }
.panel [role=tablist] { display: flex; gap: 4px; flex: 1 1 auto; }
.panel [role=tab][aria-selected=true] { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); border-color: var(--ink, CanvasText); }
/* Each of these holds its place as its words change: set as wide as the widest of them. */
.panel .held { display: inline-grid; justify-items: center; }
.panel .held > span { grid-area: 1 / 1; }
.panel .held > .widest { visibility: hidden; }
.panel .body { display: flex; flex-direction: column; overflow: hidden; }
.panel .body:focus-visible { outline-offset: -2px; }
.panel .scroll { flex: 1 1 auto; min-height: 0; overflow-y: auto; }
.panel .quiet { color: var(--ink-2, GrayText); }
.panel .note { color: var(--ink-2, GrayText); }
.panel button.link { border: 0; padding: 0 2px; min-height: 0; text-decoration: underline; text-underline-offset: .2em; }
/* A link in a grid reads from its column's start, as the values beside it do, not from its middle. */
.panel .grid > button.link { justify-self: start; text-align: start; }
/* A reader's link runs across the grid: its words name its role. */
.panel .grid > button.link.whole { grid-column: 1 / -1; }
.panel .heading { font-weight: 600; }
.panel .words { margin: 6px 0; white-space: pre-line; overflow-wrap: anywhere; }
/* Why the track marks it, in the ink it marks it with. */
.panel .marked { color: var(--attention-ink, CanvasText); }
.panel .cite { display: flex; flex-wrap: wrap; gap: 2px 10px; align-items: center; }
.panel .cite .citation { flex: 0 1 auto; min-width: 0; overflow-wrap: anywhere; }
.panel dl, .panel .grid { display: grid; grid-template-columns: max-content 1fr; gap: 0 12px; margin: 4px 0; }
.panel dt { color: var(--ink-2, GrayText); }
.panel dd { margin: 0; }
.panel .elements { display: grid; grid-template-columns: max-content max-content 1fr; gap: 0 12px; }
.panel details > summary { cursor: pointer; }
.panel details > :not(summary) { margin-left: 14px; }
/* A tab's own controls: its choices, then what it last did and its menu at the line's end. Each
   group keeps a line, and the bar wraps between groups where they don't fit side by side, so every
   control reads whole and none goes to a line alone. */
.panel .tab-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 6px; padding-bottom: 4px; }
.panel .tab-bar .group { display: flex; align-items: center; gap: 6px; flex: none; }
.panel .tab-bar .group.end { flex: 1 0 auto; }
/* What it did takes only the room left over: its words coming wrap nothing. */
.panel .tab-bar .grow { flex: 1 1 0; width: 0; min-width: 0; text-align: end; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  color: var(--ink-2, GrayText); }
.panel .tab-bar select, .panel .tab-bar button { flex: none; }
.panel .tab-bar .spans { display: contents; }
.panel .cite .menu-button { min-height: 22px; padding: 0 7px; }
.panel .find { font: inherit; box-sizing: border-box; flex: none; width: 100%; min-height: 24px; margin: 0 0 4px; padding: 1px 6px;
  border: 1px solid var(--rule, GrayText); border-radius: 4px; background: var(--page, Canvas); color: inherit; }
.panel .find:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; }
.panel .tab-note { min-height: ${PANEL_ROW}px; }
.panel .why { margin: 0; color: var(--ink-2, GrayText); }
.panel .why:empty { display: none; }
.panel .rows { position: relative; flex: 1 1 auto; min-height: 0; overflow-y: auto; }
.panel .rows:focus-visible { outline-offset: -2px; }
.panel .spacer { position: relative; }
.panel .row { position: absolute; left: 0; right: 0; height: ${PANEL_ROW}px; display: flex; gap: 12px; padding: 0 4px;
  white-space: nowrap; overflow: hidden; cursor: pointer; box-sizing: border-box; }
.panel .row:hover, .panel .row.active { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.panel .row.picked { outline: 1px solid var(--ink, CanvasText); outline-offset: -1px; border-radius: 2px; }
.panel .row .time { color: var(--ink-2, GrayText); flex: none; min-width: var(--time-width, auto); }
/* As wide as the analysis's widest kind, measured once a list, so the labels stay put. */
.panel .row .kind { color: var(--ink-2, GrayText); flex: none; width: var(--kind-width, auto); }
.panel .row .label { flex: 1 1 auto; overflow: hidden; text-overflow: ellipsis; }
.panel .row .mark { flex: none; color: var(--attention-ink, CanvasText); font-weight: 600; }
.panel .row .char:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.panel .row .char.doubted { color: var(--attention-ink, CanvasText); text-decoration: underline; }
/* The selected item's characters, outlined in ink as its box is on the track. */
.panel .row .char.picked { outline: 1px solid var(--ink, CanvasText); outline-offset: -1px; border-radius: 2px; }
`;

const HTML = `
<div class="bar" part="panel-bar">
  <div role="tablist" aria-label="Decoded items">
    <button type="button" role="tab" id="panel-tab-selected" aria-controls="panel-body" data-tab="selected">Selected</button>
    <button type="button" role="tab" id="panel-tab-list" aria-controls="panel-body" data-tab="list">List</button>
    <button type="button" role="tab" id="panel-tab-text" aria-controls="panel-body" data-tab="text">Text</button>
  </div>
</div>
<div class="body" id="panel-body" role="tabpanel" part="panel-body"></div>`;

type Tab = "selected" | "list" | "text";

/** An annotation as Selected shows it: its label, or its id where it has none, its time and text. */
export interface NoteShown {
  readonly id: string;
  readonly heading: string;
  readonly when: string;
  readonly text: string | null;
}

/** What the List lists: the window, as the tracks draw it, or a span decoded for it alone. */
type ListedSpan = "window" | "selection" | "cursors" | "item";

/** The spans the List can list besides the window, each null where there is none: the selection,
 * from cursor A to B, and the selected item's where it is a summary, as a session is. */
export interface ListSpans {
  readonly selection: readonly [number, number] | null;
  readonly cursors: readonly [number, number] | null;
  readonly item: { readonly kind: string; readonly span: readonly [number, number] } | null;
}

/** What the panel asks of the view it sits in. */
export interface PanelHost {
  /** `choices` ranked against `typed`, as every filtered list ranks them. */
  rank(typed: string, choices: readonly string[]): Promise<Ranked>;
  /** What a list or a menu of the panel's stays inside: the view. */
  boundary(): Element | null;
  /** Whether the view decodes anything: with nothing decoded, the panel says where to add a decoder. */
  decodes(): boolean;
  /** Why it can't decode what it shows, which the panel says in place of that. */
  cannotDecode(): string | null;
  /** The analyses as bound. */
  analyses(): readonly AnalysisInfo[];
  /** Rows of an analysis's List, over the span `listSpan` decoded where `span`, else the window. */
  list(analysis: number, hidden: readonly number[], conditions: boolean, rows: readonly [number, number], item: ItemKey | null, span: boolean): Promise<ListPage | null>;
  /** Rows `lines` of the analysis's text, each line as rows of `columns` characters at most. */
  text(analysis: number, kind: number, lines: readonly [number, number], columns: number): Promise<TextPage | null>;
  /** Selects the item, bringing it into view where the window doesn't show it whole. */
  go(at: ItemAt): void;
  /** Selects the item a citation names, wherever it lies, bringing it into view. */
  follow(citation: string): void;
  /** The recording's length as a time reads, at its finest step: as wide as an item's time gets. */
  widestTime(): string | null;
  /** Zooms the plot to the selected item, so its label shows. */
  frame(): void;
  /** Gives the focus back to the plot. */
  back(): void;
  copy(text: string): void;
  /** The panel was shown, or put away. */
  shown(open: boolean): void;
  /** The spans the List can list besides the window. */
  spans(): ListSpans;
  /** The window shown, or the one the view is on its way to. */
  window(): readonly [number, number];
  /** Has the decode decode `span` of the analysis's chain for the List, or for the Text where
   * `text`, in place of the one it decoded before for either, or with null lets that go: where it
   * stands once decoded, too large, or let go. */
  listSpan(analysis: number, span: readonly [number, number] | null, text?: boolean): Promise<SpanListed | null>;
  /** Where that span stands as the decode last said, while it decodes. */
  listing(): SpanListed | null;
  /** Has the decode find what `typed` spells among the analysis's items, over `span` or the whole
   * capture, in place of what it looked for: whether it looks for anything. */
  find(analysis: number, span: readonly [number, number] | null, typed: string): Promise<boolean>;
  /** Rows of what it has found so far; null where it looks for nothing. */
  found(hidden: readonly number[], conditions: boolean, rows: readonly [number, number], item: ItemKey | null): Promise<FoundPage | null>;
  /** Where the find stands as the decode last said. */
  finding(): Finding | null;
}

/** What the List's box takes, as egui's says it. */
const FIND_TAKES = 'Items side by side that hold these words, such as 0x1A 0x20. "Text" in quotes is its bytes.';

/** A row's gap between its time and its text, and its padding at either side, in CSS pixels, as
 * the panel's styles set them. */
const TEXT_GAP = 12;
const TEXT_PAD = 4;

/** A virtual list's rows: those on screen drawn, fetched a page at a time. A higher version
 * drops the answers asked for before it. */
interface Paged<T> {
  version: number;
  answered: boolean;
  total: number;
  reading: boolean;
  /** Why the last answer holds no rows, as the decode says it; of a find, why it looked no
   * further. */
  says: string | null;
  /** The line over a find's rows, and whether it is its last. */
  line: string;
  over: boolean;
  rows: Map<number, T>;
  asked: Set<number>;
}

const paged = <T>(version: number): Paged<T> => ({ version, answered: false, total: 0, reading: false, says: null, line: "", over: false, rows: new Map(), asked: new Set() });

/** A text the Text tab offers: an analysis's items of one kind, and what the tab calls it. */
interface Texted {
  readonly analysis: number;
  readonly kind: number;
  readonly name: string;
}

type ListRow = ListPage["rows"][number];
type TextLine = TextPage["lines"][number];

/** Whether any of a row's characters comes from an item whose text is in doubt. */
const doubts = (l: TextLine): boolean => l.from.some((k) => l.items[k].doubted);

/** `s` with each analysis it names at `place` of its place: none where its own is left out, and
 * no target where a link's is. */
function moved(s: Selected, place: (k: number) => number | null): Selected | null {
  const analysis = place(s.analysis);
  if (analysis === null) return null;
  const at = (a: ItemAt | null): ItemAt | null => {
    const k = a && place(a.analysis);
    return a && k !== null ? { ...a, analysis: k } : null;
  };
  return {
    ...s,
    analysis,
    links: s.links.map((l) => ({ ...l, target: at(l.target) })),
    readers: s.readers.flatMap((r) => {
      const to = at(r.at);
      return to ? [{ ...r, at: to }] : [];
    }),
    previous: at(s.previous),
    next: at(s.next),
  };
}

/** A dropdown of a tab's bar, named for assistive tech, its options `[value, words]`. */
function dropdown(key: string, name: string, options: readonly (readonly [string, string])[], value: string, change: (v: string) => void): HTMLSelectElement {
  const s = el("select", null);
  s.dataset.key = key;
  s.setAttribute("aria-label", name);
  s.append(...options.map(([v, words]) => new Option(words, v)));
  s.value = value;
  s.addEventListener("change", () => change(s.value));
  return s;
}

export class DecodePanel {
  readonly el: HTMLElement;
  readonly #host: PanelHost;
  readonly #body: HTMLElement;
  readonly #tabs: HTMLButtonElement[];
  #tab: Tab = "selected";
  #selected: Selected | null = null;
  /** The note shown since an item was last selected, which Selected shows in the item's place. */
  #note: NoteShown | null = null;
  /** Why nothing is selected, where a selection asked for found nothing: Rust's words. */
  #why: string | null = null;
  #lines = LINES;
  /** The List: the analysis listed, by its place, the kinds left out of each, and the marked only. */
  #listed: number | null = null;
  #hidden = new Map<number, Set<number>>();
  #conditions = false;
  /** The span the List lists: the window, or one decoded for it, from where to where. */
  #span: ListedSpan = "window";
  #spanAt: readonly [number, number] | null = null;
  #spanWords = "";
  /** Where the List's span stands: as the decode answered it, once decoded, too large or let go;
   * while it decodes, as its progress says. */
  #spanState: SpanListed | null = null;
  #spanSeq = 0;
  /** The analysis the span was decoded for: another listed since, by a dropdown or the selection
   * moving to another analysis, has it decoded again for that one, and so has a return from the
   * Text, whose window takes its place. */
  #spanFor: number | null = null;
  /** The List's box: one element for good, so it keeps its text as the List is drawn afresh. */
  readonly #box: HTMLInputElement;
  /** The analysis the decode was last asked to find in, by its place; null while it looks for
   * nothing. */
  #findFor: number | null = null;
  /** Counts what the box asked for: an answer to an older text is let go. `#foundSeq` is the last
   * answered. */
  #findSeq = 0;
  #foundSeq = 0;
  /** Whether the List shows a find's rows, and where the find stood as they were last read. */
  #found = false;
  #foundAt = "";
  /** Whether the List keeps all the height it may take: from the first text typed until it is drawn
   * afresh with none, so that neither rows found nor an emptied box move what is below. */
  #tall = false;
  /** The item last picked from a row, which the List doesn't scroll to: it is under the pointer. */
  #pickedRow: { readonly analysis: number; readonly key: ItemKey } | null = null;
  #list: Paged<ListRow> = paged(0);
  /** The row the keys are on, and the selection's row where the list holds it. */
  #active = -1;
  #picked: number | null = null;
  #texted: Texted | null = null;
  #text: Paged<TextLine> = paged(0);
  /** The analysis and the window decoded for the Text, or about to be, where the tracks count its
   * items. */
  #windowed: { readonly analysis: number; readonly at: readonly [number, number] } | null = null;
  #windowTimer = 0;
  #rowsEl: HTMLElement | null = null;
  /** What Selected last showed, so an answer equal to it changes nothing the reader has open,
   * and the citation of the item it showed. */
  #shown = "";
  #shownCitation: string | null = null;
  /** Selected's sections as last drawn, in order: each its key, what it was drawn from, and its
   * element. */
  #sections: { readonly key: string; readonly from: string; readonly el: HTMLElement }[] = [];
  /** What a tab's line says it did, until `#saidUntil`. */
  #said = "";
  #saidUntil = 0;
  #saidTimer = 0;
  /** The characters a Text row holds, as the panel was wide when the tab was drawn. */
  #columns = 0;
  /** When the List or the Text was last read again, and a read waiting for its turn. */
  #refreshedAt = -Infinity;
  #refreshTimer = 0;
  readonly #selectedMenu: Menu;
  readonly #listMenu: Menu;
  readonly #textMenu: Menu;
  readonly #kinds: Picker;

  constructor(host: PanelHost) {
    this.#host = host;
    this.el = el("div", "panel");
    this.el.setAttribute("part", "panel");
    this.el.id = "panel";
    this.el.hidden = true;
    this.el.innerHTML = HTML;
    this.#body = this.el.querySelector(".body")!;
    // Rows are drawn for the height there is, which is none while the page hides the view.
    new ResizeObserver(() => {
      if (this.#body.clientHeight > 0) this.#drawRows();
    }).observe(this.#body);
    this.#tabs = [...this.el.querySelectorAll<HTMLButtonElement>("[role=tab]")];
    const boundary = () => host.boundary();
    for (const t of this.#tabs) t.addEventListener("click", () => this.#choose(t.dataset.tab as Tab, false));
    this.el.querySelector("[role=tablist]")!.addEventListener("keydown", (e) => this.#tabKey(e as KeyboardEvent));
    this.el.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      e.preventDefault();
      this.#host.back();
    });
    this.#selectedMenu = new Menu(
      "selected",
      "More for the selected item",
      () => {
        const s = this.#selected;
        return [
          { label: "Copy the citation", disabled: !s, run: () => s && this.#host.copy(s.citation) },
          { label: "Copy as text", disabled: !s, run: () => s && this.#host.copy(s.text) },
          { label: "Zoom to it", gesture: "double-click", disabled: !s, run: () => this.#host.frame() },
        ];
      },
      boundary,
    );
    this.#selectedMenu.button.dataset.key = "menu";
    this.#listMenu = new Menu(
      "list",
      "More for the List",
      () => {
        const l = this.#list;
        const none = !l.answered || l.reading || l.total === 0;
        const id = this.#host.analyses()[this.#listAnalysis()]?.id ?? "items";
        return [
          { label: "Copy the rows", disabled: none, run: () => void this.#copyRows() },
          { label: `Download as ${id}.tsv`, disabled: none, run: () => void this.#saveRows(`${id}.tsv`) },
        ];
      },
      boundary,
    );
    this.#listMenu.button.dataset.key = "menu";
    this.#textMenu = new Menu(
      "text",
      "More for the text",
      () => {
        const t = this.#text;
        const none = !t.answered || t.reading || t.total === 0;
        const id = this.#textFile();
        return [
          { label: "Copy the text", disabled: none, run: () => void this.#copyText() },
          { label: `Download as ${id}.txt`, disabled: none, run: () => void this.#saveText(`${id}.txt`) },
        ];
      },
      boundary,
    );
    this.#textMenu.button.dataset.key = "menu";
    this.#box = el("input", "find");
    this.#box.type = "text";
    this.#box.dataset.key = "find";
    this.#box.placeholder = "Find";
    this.#box.spellcheck = false;
    this.#box.autocomplete = "off";
    this.#box.setAttribute("aria-label", "Find");
    this.#box.title = FIND_TAKES;
    this.#box.setAttribute("part", "list-find");
    this.#box.addEventListener("input", () => this.#find());
    this.#box.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || this.#box.value === "") return;
      e.preventDefault();
      this.#box.value = "";
      this.#find();
    });
    this.#kinds = new Picker("list", "Kinds", (typed) => this.#kindChoices(typed), (c) => this.#takeKind(c), boundary, true);
    this.#kinds.button.dataset.key = "kinds";
    this.el.append(this.#selectedMenu.list, this.#listMenu.list, this.#textMenu.list, this.#kinds.list);
    this.#renderBar();
  }

  get shown(): boolean {
    return !this.el.hidden;
  }

  /** The panel shown, as a selection opens it, on tab `tab` where given. */
  open(tab: Tab | null = null): void {
    const was = !this.el.hidden && (tab === null || tab === this.#tab);
    this.el.hidden = false;
    if (tab !== null) this.#tab = tab;
    this.#renderBar();
    if (!was) {
      this.layout();
      this.#render();
    }
    this.#host.shown(true);
  }

  /** Opened for an item the reader picked on the plot. The List and the Text follow the selection. */
  openForItem(): void {
    this.open(null);
  }

  /** Put away, as it was, until opened again. The List's span is let go, and so is its find, whose
   * text stays to be found again. */
  close(): void {
    this.el.hidden = true;
    for (const p of [this.#selectedMenu, this.#listMenu, this.#textMenu, this.#kinds]) p.close(false);
    this.#dropFind();
    this.#toWindow();
    this.#letWindowGo();
    this.#host.shown(false);
  }

  /** Gone until the next selection: another recording, or other tables. */
  reset(): void {
    clearTimeout(this.#refreshTimer);
    this.#refreshTimer = 0;
    this.el.hidden = true;
    this.#tab = "selected";
    this.#selected = null;
    this.#note = null;
    this.#why = null;
    this.#listed = null;
    this.#texted = null;
    this.#hidden.clear();
    this.#conditions = false;
    this.#span = "window";
    this.#spanAt = null;
    this.#spanState = null;
    this.#spanFor = null;
    this.#spanSeq++;
    this.#box.value = "";
    this.#findFor = null;
    this.#foundSeq = ++this.#findSeq;
    this.#found = false;
    this.#tall = false;
    this.#noWindow();
    this.#shown = "";
    this.#shownCitation = null;
    this.#body.replaceChildren();
    this.#renderBar();
    this.#host.shown(false);
  }

  /** The analyses were added, left out or bound afresh: the selection, and the analyses the List
   * and the Text show, keep what they stood for at `place` of their place before, which is null
   * for one left out; one left out goes. The List's span is decoded again for the analyses as
   * they are; the decode starts its find over by itself. The panel stays as it is, on its tab. */
  tracksChanged(place: (k: number) => number | null): void {
    const s = this.#selected;
    this.#selected = s && moved(s, place);
    this.#listed = this.#listed === null ? null : place(this.#listed);
    const texted = this.#texted && place(this.#texted.analysis);
    this.#texted = this.#texted && texted !== null ? { ...this.#texted, analysis: texted } : null;
    this.#hidden = new Map([...this.#hidden].flatMap(([k, h]) => {
      const to = place(k);
      return to === null ? [] : [[to, h] as const];
    }));
    this.#shown = "";
    this.#list = paged(this.#list.version + 1);
    this.#text = paged(this.#text.version + 1);
    this.#noWindow();
    this.#spanFor = null;
    this.#findFor = this.#findFor === null ? null : place(this.#findFor);
    if (this.#spanAt && this.#tab !== "text" && this.#box.value === "") this.#askSpan();
    if (!this.el.hidden) this.#render();
  }

  /** The recipe or the shape changed with the same analyses bound: the decode let go of the List's
   * span and the Text's window, and decodes them again. What the List and the Text show is read
   * again under the rows drawn, which keep their place; a find starts over by itself. */
  decodeChanged(): void {
    this.#spanFor = null;
    this.#noWindow();
    if (this.#spanAt && this.#listShown() && this.#box.value === "") this.#askSpan(true);
    else if (!this.#found) this.#again();
  }

  /** Another decode holds the same analyses, as where the view comes back to the page: it has no
   * span of the List's, no window of the Text's and no find yet. */
  boundAgain(): void {
    this.#findFor = null;
    this.tracksChanged((k) => k);
  }

  /** The analyses as bound changed: Selected says where to add a decoder while none is bound. */
  analysesChanged(): void {
    if (this.#tab === "selected" && !this.el.hidden && !this.#selected) this.#renderSelected();
  }

  /** The passes went on: the List says how far its span has decoded, and the Text how far its
   * window has; and a find that went on has its rows read again. */
  progressed(): void {
    if (this.#found && this.#listShown()) {
      const at = JSON.stringify(this.#host.finding());
      if (at !== this.#foundAt) {
        this.#foundAt = at;
        this.#again();
      }
      return;
    }
    const now = this.#host.listing();
    if (this.#windowed && now?.tab === "text" && now.says && !this.#text.total) {
      this.#text.says = now.says;
      this.#drawRows();
    }
    if (this.#spanAt && this.#listShown() && now?.tab !== "text") {
      const s = this.#spanState;
      // The answer once final; until then the pushes say how far.
      if (now && (!s || s.state === "decoding" || s.state === "waiting")) this.#spanState = now;
      this.#drawList();
    }
  }

  #listShown(): boolean {
    return this.#tab === "list" && !this.el.hidden;
  }

  /** The item selected, in full, or why there is none. */
  setSelected(s: Selected | null, why: string | null = null): void {
    const was = this.#selected;
    const moved = !s || !was || s.analysis !== was.analysis || !sameKey(s.key, was.key);
    const listed = this.#listAnalysis();
    const texted = this.#textShown();
    this.#selected = s;
    this.#why = s ? null : why;
    const from = this.#pickedRow;
    const here = from !== null && s !== null && from.analysis === s.analysis && sameKey(from.key, s.key);
    if (!here) this.#pickedRow = null;
    // Why an item asked for isn't there is said over a note, too.
    if (this.#why !== null) this.#note = null;
    if (this.el.hidden) return;
    if (this.#tab === "selected") {
      if (JSON.stringify([s, this.#why]) !== this.#shown) this.#renderSelected();
    } else if (this.#tab === "list" && listed !== this.#listAnalysis()) this.#renderList();
    else if (this.#tab === "list" && moved) {
      // The span choices follow the selection: the selected session's comes and goes with it.
      this.#renderSpans();
      // The window's own List goes with the window, which a pick can move: it scrolls to the item.
      this.#fetchList(true, !(here && (this.#found || this.#spanAt !== null)));
    } else if (this.#tab === "text") {
      const now = this.#textShown();
      if (now?.analysis === texted?.analysis && now?.kind === texted?.kind) this.#drawRows();
      else this.#renderText();
    }
  }

  /** Whether Selected shows a note. */
  get noted(): boolean {
    return this.#note !== null;
  }

  /** Whether the reader sees note `id` in Selected. */
  showsNote(id: string): boolean {
    return this.#note?.id === id && this.#tab === "selected" && !this.el.hidden;
  }

  /** The note shown on the plot, in the selected item's place, or none. */
  setNote(n: NoteShown | null): void {
    if (JSON.stringify(n) === JSON.stringify(this.#note)) return;
    this.#note = n;
    if (this.#tab === "selected" && !this.el.hidden) this.#renderSelected();
  }

  /** The selection, or the cursors, moved: the List's span choices follow them. */
  marksChanged(): void {
    if (this.#listShown()) this.#renderSpans();
  }

  /** What the decode holds changed: the list and the text read again where they show, at most
   * every `REFRESH_MS`, and once more after the last change. */
  refresh(): void {
    // A span decoded for the List alone changes with no window, and a find goes on by itself.
    if (this.#tab === "list" && (this.#spanAt || this.#found)) return;
    this.#again();
  }

  #again(): void {
    if (this.el.hidden || (this.#tab !== "list" && this.#tab !== "text") || this.#refreshTimer) return;
    const wait = this.#refreshedAt + REFRESH_MS - performance.now();
    if (wait > 0) {
      this.#refreshTimer = window.setTimeout(() => {
        this.#refreshTimer = 0;
        this.#again();
      }, wait);
      return;
    }
    this.#refreshedAt = performance.now();
    if (this.#tab === "list") {
      this.#list.version++;
      this.#list.asked.clear();
      this.#fetchList(true, false);
    } else if (this.#tab === "text") {
      this.#text.version++;
      this.#text.asked.clear();
      this.#fetchText();
    }
  }

  /** The most the content takes: under the plot, from `--tickwave-panel-lines`, read through the
   * cascade each layout, the content's own height under it; beside the plot, `height`, the room
   * the view gives it, at least `BESIDE_LINES` lines. */
  layout(height: number | null = null): void {
    let px: number;
    if (height !== null) {
      px = Math.max(BESIDE_LINES * PANEL_ROW, Math.floor(height));
      this.#lines = Math.floor(px / PANEL_ROW);
    } else {
      const lines = Math.round(parseFloat(getComputedStyle(this.el).getPropertyValue("--tickwave-panel-lines")));
      this.#lines = Number.isFinite(lines) && lines >= 1 ? Math.min(lines, 200) : LINES;
      px = this.#lines * PANEL_ROW;
    }
    const max = `${px}px`;
    if (this.#body.style.maxHeight === max) return;
    this.#body.style.maxHeight = max;
    this.#fit();
    if (!this.el.hidden) this.#drawRows();
  }

  /** The content's height: its own, or all it may take where the List keeps that. */
  #fit(): void {
    this.#body.style.height = this.#tall && this.#tab === "list" ? this.#body.style.maxHeight : "";
  }

  #renderBar(): void {
    for (const t of this.#tabs) {
      const on = t.dataset.tab === this.#tab;
      t.setAttribute("aria-selected", String(on));
      t.tabIndex = on ? 0 : -1;
    }
    this.#body.setAttribute("aria-labelledby", `panel-tab-${this.#tab}`);
  }

  #choose(tab: Tab, focus: boolean): void {
    if (tab !== this.#tab) {
      this.#tab = tab;
      this.#renderBar();
      this.#render();
    }
    if (focus) this.#tabs.find((t) => t.dataset.tab === tab)?.focus();
  }

  #tabKey(e: KeyboardEvent): void {
    const order: Tab[] = ["selected", "list", "text"];
    const at = order.indexOf(this.#tab);
    const to =
      e.key === "ArrowRight" ? order[(at + 1) % order.length]
      : e.key === "ArrowLeft" ? order[(at + order.length - 1) % order.length]
      : e.key === "Home" ? order[0]
      : e.key === "End" ? order[order.length - 1]
      : null;
    if (!to) return;
    e.preventDefault();
    this.#choose(to, true);
  }

  #render(): void {
    this.#rowsEl = null;
    if (this.#tab !== "text") this.#letWindowGo();
    this.#tall = this.#box.value !== "";
    this.#fit();
    if (this.#tab === "selected") this.#renderSelected();
    else if (this.#tab === "list") this.#renderList();
    else this.#renderText();
  }

  /** `words` on the shown tab's line for `COPIED_MS`, as a copy or a download says it is done. */
  #say(words: string): void {
    this.#said = words;
    this.#saidUntil = performance.now() + COPIED_MS;
    const line = () => this.#body.querySelector<HTMLElement>(".tab-bar .grow");
    const l = line();
    if (l) l.textContent = words;
    clearTimeout(this.#saidTimer);
    this.#saidTimer = window.setTimeout(() => {
      const now = line();
      if (now && now.textContent === words) now.textContent = "";
    }, COPIED_MS);
  }

  /** The line a tab's bar says what it last did on, empty unless it has just done it. */
  #saidLine(): HTMLElement {
    const g = el("span", "grow", performance.now() < this.#saidUntil ? this.#said : "");
    g.setAttribute("role", "status");
    return g;
  }

  /** The control with the focus in the body, by its key, before the body is drawn again. */
  #focusedKey(): string | null {
    const active = (this.el.getRootNode() as ShadowRoot | Document).activeElement as HTMLElement | null;
    return active && this.#body.contains(active) ? (active.dataset.key ?? null) : null;
  }

  /** The focus back on the control of key `key`, drawn again; where it is gone or disabled, on
   * the tab, rather than falling to the page. */
  #refocus(key: string | null): void {
    if (key === null) return;
    const again = [...this.#body.querySelectorAll<HTMLElement>("[data-key]")].find((e) => e.dataset.key === key);
    const tab = this.#tabs.find((t) => t.dataset.tab === this.#tab)!;
    (again && !(again as HTMLButtonElement).disabled ? again : tab).focus({ preventScroll: true });
  }

  // Selected -------------------------------------------------------------------------------------

  /** Selected drawn again. For the same item with the same sections, only those whose content
   * changed are drawn again, in place; otherwise all of it, afresh. The control the focus is on
   * keeps it, by its name, and for the same item, the sections the reader opened stay open,
   * scrolled where they were. */
  #renderSelected(): void {
    const n = this.#note;
    const s = n ? null : this.#selected;
    const same = s !== null && s.citation === this.#shownCitation;
    this.#shown = JSON.stringify([s, this.#why]);
    this.#shownCitation = s?.citation ?? null;
    const focused = this.#focusedKey();
    if (!s) {
      this.#sections = [];
      this.#selectedMenu.close(false);
      const scroll = el("div", "scroll");
      if (n) {
        scroll.append(el("div", "heading", n.heading), el("div", "figures when", n.when));
        if (n.text) scroll.append(el("p", "words", n.text));
        if (n.id !== n.heading) scroll.append(el("div", "quiet citation", n.id));
        this.#body.replaceChildren(scroll);
        this.#refocus(focused);
        return;
      }
      const none = this.#host.decodes()
        ? "Select an item on a track to see it here."
        : (this.#host.cannotDecode() ?? "Nothing decoded yet: add a decoder with Add decoder… in the ⋯ menu beside Panel.");
      scroll.append(el("p", "note", this.#why ?? none));
      this.#body.replaceChildren(scroll);
      this.#refocus(focused);
      return;
    }
    const sections = this.#sectionsOf(s);
    const was = this.#sections;
    if (same && was.length === sections.length && was.every((w, i) => w.key === sections[i].key && this.#body.contains(w.el))) {
      const active = (this.el.getRootNode() as ShadowRoot | Document).activeElement;
      let lost = false;
      this.#sections = sections.map((n, i) => {
        const w = was[i];
        if (n.from === w.from) return w;
        const e = n.draw();
        if (w.el instanceof HTMLDetailsElement && e instanceof HTMLDetailsElement) e.open = w.el.open;
        lost ||= active !== null && w.el.contains(active);
        w.el.replaceWith(e);
        return { key: n.key, from: n.from, el: e };
      });
      if (lost) this.#refocus(focused);
      return;
    }
    const opened = new Set(same ? [...this.#body.querySelectorAll<HTMLElement>("details[open] > summary")].map((e) => e.dataset.key) : []);
    const scrolled = same ? (this.#body.querySelector(".scroll")?.scrollTop ?? 0) : 0;
    const scroll = el("div", "scroll");
    this.#sections = sections.map((n) => ({ key: n.key, from: n.from, el: n.draw() }));
    scroll.append(...this.#sections.map((n) => n.el));
    for (const summary of scroll.querySelectorAll<HTMLElement>("details > summary")) {
      if (opened.has(summary.dataset.key)) (summary.parentElement as HTMLDetailsElement).open = true;
    }
    this.#body.replaceChildren(scroll);
    scroll.scrollTop = scrolled;
    this.#refocus(focused);
  }

  /** Selected's sections for `s`, in order: each its key, what it is drawn from, and how. */
  #sectionsOf(s: Selected): { readonly key: string; readonly from: string; readonly draw: () => HTMLElement }[] {
    const out: { key: string; from: string; draw: () => HTMLElement }[] = [
      { key: "heading", from: s.heading, draw: () => el("div", "heading", s.heading) },
      { key: "when", from: s.when, draw: () => el("div", "figures when", s.when) },
      { key: "status", from: s.status, draw: () => el("div", "status", s.status) },
    ];
    const cut = s.cut;
    if (cut) out.push({ key: "cut", from: cut, draw: () => held(CUT_WORDS[cut], Object.values(CUT_WORDS), "cut") });
    const marked = s.marked;
    if (marked) out.push({ key: "marked", from: marked, draw: () => el("div", "marked", marked) });
    out.push({
      key: "cite",
      from: s.citation,
      draw: () => {
        const cite = el("div", "cite");
        cite.append(el("span", "quiet citation", s.citation), this.#selectedMenu.button);
        return cite;
      },
    });
    if (s.fields.length > 0) out.push({ key: "fields", from: JSON.stringify(s.fields), draw: () => this.#grid(s.fields) });
    s.parts.forEach((p, i) =>
      out.push({
        key: `part ${i}`,
        from: JSON.stringify(p),
        draw: () => {
          const d = el("details", "part");
          const summary = el("summary", "figures", p.title);
          summary.dataset.key = `part ${p.title}`;
          d.append(summary);
          if (p.when) d.append(el("div", "figures", p.when));
          if (p.driver) d.append(el("div", "quiet", `driven by ${p.driver}`));
          if (p.elements.length > 0) {
            const g = el("div", "elements");
            for (const [n, value, at] of p.elements) g.append(el("span", "quiet", String(n)), el("span", "figures", value), el("span", "quiet", at));
            d.append(g);
          }
          if (p.more > 0) d.append(el("div", "quiet", `and ${p.more} more`));
          return d;
        },
      }),
    );
    s.unknowns.forEach((u, i) => out.push({ key: `unknown ${i}`, from: u, draw: () => el("p", "quiet", u) }));
    if (s.links.length > 0 || s.readers.length > 0) {
      out.push({
        key: "links",
        from: JSON.stringify([s.links, s.readers]),
        draw: () => {
          const g = el("div", "grid links");
          for (const l of s.links) {
            g.append(el("span", "quiet", l.role));
            const target = l.target;
            // The item by name where the decode holds it, its citation on hover.
            const named = l.name === null ? el("span", "figures", l.citation) : el("span", null, l.name);
            named.title = l.citation;
            if (target) {
              const b = el("button", "link");
              b.append(named);
              b.dataset.key = `link ${l.role} ${l.citation}`;
              b.type = "button";
              // One the window's decode doesn't hold says no start: looked for by its citation.
              b.addEventListener("click", () => (target.start === null ? this.#host.follow(l.citation) : this.#host.go(target)));
              g.append(b);
            } else g.append(named);
          }
          // Each item that reads it, by its title, which names how; selecting it shows its fields.
          for (const r of s.readers) {
            const b = el("button", "link whole", r.title);
            b.dataset.key = `reader ${r.title}`;
            b.type = "button";
            b.title = r.fields.map(([n, v]) => `${n}: ${v}`).join("\n");
            b.addEventListener("click", () => this.#host.go(r.at));
            g.append(b);
          }
          return g;
        },
      });
    }
    const more = s.moreReaders;
    if (more) out.push({ key: "more", from: more, draw: () => el("p", "quiet", more) });
    // Last, so it moves nothing when it goes.
    if (s.reading) out.push({ key: "reading", from: "", draw: () => el("p", "note", "Still reading the decode: its neighbours and readers may be missing.") });
    return out;
  }

  #grid(fields: readonly (readonly [string, string])[]): HTMLElement {
    const dl = el("dl", null);
    for (const [name, value] of fields) dl.append(el("dt", null, name), el("dd", "figures", value));
    return dl;
  }

  // List -----------------------------------------------------------------------------------------

  /** The analysis listed: the one chosen, else the selection's, else the first. */
  #listAnalysis(): number {
    const n = this.#host.analyses().length;
    const a = this.#listed ?? this.#selected?.analysis ?? 0;
    return Math.min(a, Math.max(0, n - 1));
  }

  /** The List drawn afresh, for its analysis, span and filters as they are. */
  #renderList(): void {
    const focused = this.#focusedKey();
    const analyses = this.#host.analyses();
    const a = this.#listAnalysis();
    const info = analyses[a];
    const bar = el("div", "tab-bar");
    if (analyses.length > 1) {
      bar.append(
        dropdown(
          "analysis",
          "Analysis",
          analyses.map((x, k) => [String(k), x.label] as const),
          String(a),
          (v) => {
            this.#listed = Number(v);
            this.#renderList();
          },
        ),
      );
    }
    // Two groups that each keep a line: what the List lists, and how; the bar wraps between them.
    const spans = el("span", "spans");
    const which = el("span", "group");
    which.append(...bar.childNodes, spans);
    const how = el("span", "group end");
    how.append(this.#kinds.button, this.#saidLine(), this.#listMenu.button);
    bar.append(which, how);
    this.#sayKinds();
    const note = el("div", "note tab-note");
    note.setAttribute("aria-live", "polite");
    const why = el("p", "why");
    const rows = el("div", "rows");
    rows.tabIndex = 0;
    rows.setAttribute("role", "listbox");
    rows.setAttribute("aria-label", info ? `${info.label}: items` : "Items");
    rows.append(el("div", "spacer"));
    rows.addEventListener("scroll", () => this.#drawRows());
    rows.addEventListener("keydown", (e) => this.#listKey(e));
    this.#rowsEl = rows;
    this.#body.replaceChildren(bar, this.#box, note, why, rows);
    this.#renderSpans();
    this.#timeWidth(rows);
    this.#kindWidth();
    // The analysis listed is the one looked in.
    if (this.#box.value !== "" && this.#findFor !== a) this.#find();
    else {
      if (this.#spanAt && !this.#found && this.#spanFor !== a) this.#askSpan();
      this.#relist();
    }
    this.#refocus(focused);
  }

  /** The span dropdown: the window, and each span there is to list besides it; the one listed
   * stays while it is, whatever the marks do since. */
  #renderSpans(): void {
    const into = this.#body.querySelector<HTMLElement>(".tab-bar .spans");
    if (!into) return;
    const { selection, cursors, item } = this.#host.spans();
    const options: [string, string][] = [["window", "the window"]];
    if (selection || this.#span === "selection") options.push(["selection", "the selection"]);
    if (cursors || this.#span === "cursors") options.push(["cursors", "A to B"]);
    if (item) options.push(["item", `the ${item.kind}`]);
    else if (this.#span === "item") options.push(["item", this.#spanWords]);
    const had = into.querySelector("select");
    const focus = had && (had.getRootNode() as ShadowRoot | Document).activeElement === had;
    const s = dropdown("span", "Items over", options, this.#span, (v) => this.#chooseSpan(v as ListedSpan));
    into.replaceChildren(s);
    if (focus) s.focus({ preventScroll: true });
  }

  /** Lists `span`: the window again, its own chain let go, or a span decoded for the List. */
  #chooseSpan(span: ListedSpan): void {
    if (span === "window") {
      this.#toWindow();
      if (this.#box.value !== "") this.#find();
      else this.#relist();
      return;
    }
    const { selection, cursors, item } = this.#host.spans();
    const at = span === "selection" ? selection : span === "cursors" ? cursors : (item?.span ?? null);
    if (!at) return;
    this.#span = span;
    this.#spanAt = at;
    this.#spanWords = span === "item" && item ? `the ${item.kind}` : "";
    if (this.#box.value !== "") {
      this.#spanFor = null;
      this.#find();
      return;
    }
    this.#askSpan();
    this.#relist();
  }

  /** The List back on the window, the span decoded for it let go. */
  #toWindow(): void {
    if (!this.#spanAt) return;
    const a = this.#listAnalysis();
    this.#span = "window";
    this.#spanAt = null;
    this.#spanState = null;
    this.#spanFor = null;
    this.#spanSeq++;
    void this.#host.listSpan(a, null).catch(() => {});
  }

  /** Has the decode find what the box holds, over the analysis and the span the List lists, in place
   * of what it looked for, whose rows and line go at once. With nothing typed, the List is back as
   * it was. */
  #find(): void {
    const seq = ++this.#findSeq;
    const a = this.#listAnalysis();
    const typed = this.#box.value;
    // Rows asked for before are another text's.
    this.#list = paged(this.#list.version + 1);
    this.#drawList();
    this.#findFor = typed === "" ? null : a;
    // The find looks in the span itself, and waits while the List's is decoded.
    if (typed !== "" && this.#spanAt && this.#spanState?.state !== "listed" && this.#spanFor !== null) {
      this.#spanFor = null;
      this.#spanSeq++;
      void this.#host.listSpan(a, null).catch(() => {});
    }
    const take = (looks: boolean) => {
      if (seq !== this.#findSeq) return;
      this.#foundSeq = seq;
      this.#found = looks;
      this.#foundAt = "";
      if (!this.#listShown()) return;
      this.#tall ||= looks;
      this.#fit();
      if (!looks && this.#spanAt && this.#spanFor !== this.#listAnalysis()) this.#askSpan();
      this.#relist(!looks);
    };
    void this.#host.find(a, this.#spanAt, typed).then(take, () => take(false));
  }

  /** The decode's find let go, its text kept in the box. */
  #dropFind(): void {
    if (this.#findFor === null) return;
    this.#foundSeq = ++this.#findSeq;
    this.#findFor = null;
    this.#found = false;
    void this.#host.find(this.#listAnalysis(), null, "").catch(() => {});
  }

  /** Asks the decode for the List's span over the analysis listed; once it is listed, or too
   * large, the List shows it: where it is `kept`, under the rows drawn until then. */
  #askSpan(kept = false): void {
    const at = this.#spanAt;
    if (!at) return;
    const seq = ++this.#spanSeq;
    this.#spanState = { state: "decoding", done: 0, items: null, atMost: null };
    this.#spanFor = this.#listAnalysis();
    void this.#host.listSpan(this.#spanFor, at).then(
      (got) => {
        if (seq !== this.#spanSeq) return;
        this.#spanState = got;
        if (got?.state === "dropped") this.#toWindow();
        if (kept && got?.state === "listed") this.#again();
        else if (this.#listShown()) this.#relist();
      },
      () => {
        if (seq !== this.#spanSeq) return;
        this.#toWindow();
        if (this.#listShown()) this.#renderList();
      },
    );
  }

  /** The List read afresh: its rows asked for again, from the top or, with `scroll`, the
   * selection's row. */
  #relist(scroll = true): void {
    this.#list = paged(this.#list.version + 1);
    this.#active = -1;
    this.#picked = null;
    if (!this.#found && this.#spanAt && this.#spanState?.state !== "listed") {
      this.#drawList();
      return;
    }
    this.#fetchList(true, scroll);
  }

  /** Rows of what the List shows, and the row of `item`: a find's, or the analysis's over the span
   * or the window. */
  #page(rows: readonly [number, number], item: ItemKey | null): Promise<ListPage | FoundPage | null> {
    const a = this.#listAnalysis();
    const hidden = [...(this.#hidden.get(a) ?? [])];
    return this.#found ? this.#host.found(hidden, this.#conditions, rows, item) : this.#host.list(a, hidden, this.#conditions, rows, item, this.#spanAt !== null);
  }

  /** How wide `text` stands in `rows` as a part `cls` of a row. */
  #wide(rows: HTMLElement, cls: string, text: string): number {
    const s = el("span", cls, text);
    s.style.position = "absolute";
    s.style.visibility = "hidden";
    rows.append(s);
    const w = s.getBoundingClientRect().width;
    s.remove();
    return w;
  }

  /** The times' column as wide as the widest time, whatever the rows' own: its width. */
  #timeWidth(rows: HTMLElement): number {
    const time = Math.ceil(this.#wide(rows, "time figures", this.#host.widestTime() ?? "000.000000\u00a0ms"));
    rows.style.setProperty("--time-width", `${time}px`);
    return time;
  }

  /** The kinds' column as wide as the analysis's widest kind. */
  #kindWidth(): void {
    const rows = this.#rowsEl;
    const kinds = this.#host.analyses()[this.#listAnalysis()]?.kinds ?? [];
    if (!rows || kinds.length < 2) return;
    const widest = held(kinds[0], kinds);
    rows.append(widest);
    rows.style.setProperty("--kind-width", `${Math.ceil(widest.getBoundingClientRect().width)}px`);
    widest.remove();
  }

  /** The Kinds button's words: how many kinds are listed, and whether only the marked items,
   * set as wide as the widest it can say. */
  #sayKinds(): void {
    const kinds = this.#host.analyses()[this.#listAnalysis()]?.kinds ?? [];
    const n = kinds.length;
    const hidden = this.#hidden.get(this.#listAnalysis())?.size ?? 0;
    // "Marked" for "Kinds" where the List shows only the marked items of those kinds.
    const words = (shown: number, marked: boolean) => `${marked ? "Marked" : "Kinds"}: ${shown === n ? `all ${n}` : `${shown} of ${n}`}`;
    const forms = [true, false].flatMap((m) => [words(n, m), ...(n > 1 ? [words(n - 1, m)] : [])]);
    this.#kinds.say(words(n - hidden, this.#conditions), forms);
    const named = `${words(n - hidden, false)}${this.#conditions ? ", marked only" : ""}`;
    this.#kinds.button.setAttribute("aria-label", `${named}: choose which the List shows`);
  }

  /** The Kinds list's choices for what was typed, ranked as every filter ranks: "marked only",
   * then each kind, ticked where the List shows it. */
  async #kindChoices(typed: string): Promise<Choice[]> {
    const a = this.#listAnalysis();
    const kinds = this.#host.analyses()[a]?.kinds ?? [];
    const hidden = this.#hidden.get(a) ?? new Set<number>();
    const all: Choice[] = [
      { id: "marked", label: "marked only", hint: "items marked on their tracks", checked: this.#conditions },
      ...kinds.map((k, i) => ({ id: `kind ${i}`, label: k, checked: !hidden.has(i) })),
    ];
    const ranked = await this.#host.rank(typed, all.map((c) => c.label));
    return ranked.order.map((k, i) => ({ ...all[k], matched: ranked.matched[i] }));
  }

  #takeKind(c: Choice): void {
    const a = this.#listAnalysis();
    if (c.id === "marked") this.#conditions = !this.#conditions;
    else {
      const k = Number(c.id.slice(5));
      const h = new Set(this.#hidden.get(a) ?? []);
      if (h.has(k)) h.delete(k);
      else h.add(k);
      this.#hidden.set(a, h);
    }
    this.#sayKinds();
    this.#relist();
  }

  /** Every row the List shows, as its kinds and "marked only" leave them, as text: a header that
   * names each column, then a row a line, its time in milliseconds as a plain number, its kind
   * where the List names each row's, its label, and "!" where its track marks it, tab-separated.
   * Null while the decode is still being read, as the List then says. */
  async #rowsText(): Promise<string | null> {
    const first = await this.#page([0, 1], null);
    if (!first || first.reading) return null;
    const page = await this.#page([0, first.total], null);
    if (!page || page.reading || page.header === null) return null;
    // Rows and header as present writes them, as egui's List copies them.
    return [page.header, ...page.rows.map((r) => r.tabbed)].map((l) => `${l}\n`).join("");
  }

  async #copyRows(): Promise<void> {
    const t = await this.#rowsText();
    if (t === null) return;
    this.#host.copy(t);
    const n = t.split("\n").length - 2;
    this.#say(`Copied ${n.toLocaleString("en-US")} ${n === 1 ? "row" : "rows"}`);
  }

  async #saveRows(name: string): Promise<void> {
    const t = await this.#rowsText();
    if (t === null) return;
    download(this.#body, name, new Blob([t], { type: "text/tab-separated-values" }));
    this.#say(`Saved ${name}`);
  }

  /** Asks for the rows on screen and a page past them not held yet. With `find`, also where the
   * selection's row is, and with `scroll`, scrolls the list to it, near the middle, the keys on
   * it. */
  #fetchList(find = false, scroll = false): void {
    // Until the decode has taken the text last typed, its rows are the text's before.
    if (this.#foundSeq !== this.#findSeq) return;
    if (!this.#found && this.#spanAt && this.#spanState?.state !== "listed") return;
    const s = this.#selected;
    const item = find && s && s.analysis === this.#listAnalysis() ? s.key : null;
    const list = this.#list;
    // A find's rows start at the top, whatever is scrolled to of those they replace.
    const [from, to] = this.#found && !list.answered ? [0, PAGE] : this.#onScreen();
    const start = item ? from : this.#firstMissing(list, from, to);
    if (start === null) return;
    const version = list.version;
    for (let i = start; i < start + PAGE; i++) list.asked.add(i);
    void this.#page([start, start + PAGE], item).then((page) => {
      if (!page || this.#list.version !== version || this.#tab !== "list") return;
      const by = "line" in page ? this.#shifted(start, page) : 0;
      if (by !== 0) list.rows.clear();
      if ("line" in page) [list.line, list.over] = [page.line, page.over];
      list.answered = true;
      list.total = page.total;
      list.reading = page.reading;
      list.says = page.says;
      if (page.reading) list.asked.clear();
      page.rows.forEach((r, k) => list.rows.set(start + k, r));
      if (find) this.#picked = page.row;
      if (by !== 0) {
        if (this.#active >= 0) this.#active += by;
        this.#rowsEl!.querySelector<HTMLElement>(".spacer")!.style.height = `${list.total * PANEL_ROW}px`;
        this.#rowsEl!.scrollTop += by * PANEL_ROW;
      }
      if (scroll && page.row !== null) {
        this.#active = page.row;
        this.#scrollTo(page.row, true);
      }
      this.#drawRows();
    });
  }

  /** How many rows a find's page from `start` puts before the first on screen, which then keeps its
   * place; a find's first page goes to the top. */
  #shifted(start: number, page: ListPage): number {
    const r = this.#rowsEl;
    if (!r) return 0;
    if (!this.#list.answered) {
      r.scrollTop = 0;
      return 0;
    }
    const [first] = this.#onScreen();
    const top = this.#list.rows.get(first);
    const at = top ? page.rows.findIndex((x) => sameKey(x.key, top.key)) : -1;
    return at < 0 ? 0 : start + at - first;
  }

  #firstMissing<T>(p: Paged<T>, from: number, to: number): number | null {
    for (let i = from; i < Math.max(to, from + 1); i++) if (!p.asked.has(i)) return i;
    return null;
  }

  /** The rows a scroller shows, from the first to one past the last. */
  #onScreen(): [number, number] {
    const r = this.#rowsEl;
    if (!r) return [0, PAGE];
    const first = Math.floor(r.scrollTop / PANEL_ROW);
    return [first, first + Math.ceil(r.clientHeight / PANEL_ROW) + 1];
  }

  #scrollTo(row: number, middle: boolean): void {
    const r = this.#rowsEl;
    if (!r) return;
    const top = row * PANEL_ROW;
    if (middle) r.scrollTop = Math.max(0, top - (r.clientHeight - PANEL_ROW) / 2);
    else if (top < r.scrollTop) r.scrollTop = top;
    else if (top + PANEL_ROW > r.scrollTop + r.clientHeight) r.scrollTop = top + PANEL_ROW - r.clientHeight;
  }

  /** The rows on screen, those held drawn; any not held asked for. */
  #drawRows(): void {
    if (this.#tab === "list") this.#drawList();
    else if (this.#tab === "text" && this.#rowsEl) this.#drawText(this.#rowsEl);
  }

  /** What the List's line says, as the decode says it: what a find has found; else how its span
   * stands while it isn't listed, or why it shows no rows; empty while it shows them. */
  #listSays(): string {
    if (this.#found) return this.#list.line;
    if (this.#spanAt && this.#spanState?.state !== "listed") return this.#spanState?.says ?? "";
    return this.#list.says ?? "";
  }

  #drawList(): void {
    const r = this.#rowsEl;
    if (!r) return;
    const list = this.#list;
    const note = this.#body.querySelector<HTMLElement>(".tab-note")!;
    const say = this.#listSays();
    // A screen reader hears where a find ends, not each count on the way.
    note.setAttribute("aria-live", this.#found && !list.over ? "off" : "polite");
    if (note.textContent !== say) note.textContent = say;
    // Why a find looked no further, in the rows' place where there are none.
    const why = (this.#found && list.says) || "";
    note.title = list.total > 0 ? why : "";
    this.#body.querySelector(".why")!.textContent = list.total > 0 ? "" : why;
    const spacer = r.querySelector<HTMLElement>(".spacer")!;
    spacer.style.height = `${list.total * PANEL_ROW}px`;
    const [from, to] = this.#onScreen();
    const shown: HTMLElement[] = [];
    for (let i = from; i < Math.min(to, list.total); i++) {
      const row = list.rows.get(i);
      if (!row) continue;
      const e = el("div", "row");
      e.id = `panel-row-${i}`;
      e.setAttribute("role", "option");
      e.setAttribute("aria-setsize", String(list.total));
      e.setAttribute("aria-posinset", String(i + 1));
      e.setAttribute("aria-selected", String(i === this.#picked));
      e.setAttribute("aria-label", row.line);
      e.classList.toggle("active", i === this.#active);
      e.classList.toggle("picked", i === this.#picked);
      e.style.top = `${i * PANEL_ROW}px`;
      e.append(el("span", "time figures", row.time));
      if (row.kind !== null) e.append(el("span", "kind", row.kind));
      e.append(el("span", "label", row.label));
      if (row.condition) {
        const mark = el("span", "mark", "!");
        mark.title = "Marked on its track";
        e.append(mark);
      }
      e.addEventListener("click", () => {
        this.#active = i;
        this.#pick(row);
      });
      shown.push(e);
    }
    spacer.replaceChildren(...shown);
    if (this.#active >= 0 && this.#active < list.total) r.setAttribute("aria-activedescendant", `panel-row-${this.#active}`);
    else r.removeAttribute("aria-activedescendant");
    if (this.#firstMissing(list, from, Math.min(to, list.total)) !== null) this.#fetchList();
  }

  #pick(row: ListRow): void {
    this.#pickedRow = { analysis: this.#listAnalysis(), key: row.key };
    this.#host.go({ analysis: this.#listAnalysis(), key: row.key, start: row.start, end: row.end, frameEnd: row.frameEnd });
  }

  #listKey(e: KeyboardEvent): void {
    const total = this.#list.total;
    if (total === 0) return;
    const page = Math.max(1, Math.floor((this.#rowsEl?.clientHeight ?? PANEL_ROW) / PANEL_ROW) - 1);
    const at = this.#active < 0 ? (this.#picked ?? -1) : this.#active;
    let to: number;
    switch (e.key) {
      case "ArrowDown":
        to = at + 1;
        break;
      case "ArrowUp":
        to = at < 0 ? 0 : at - 1;
        break;
      case "PageDown":
        to = at + page;
        break;
      case "PageUp":
        to = at - page;
        break;
      case "Home":
        to = 0;
        break;
      case "End":
        to = total - 1;
        break;
      case "Enter": {
        e.preventDefault();
        const row = this.#list.rows.get(Math.max(0, at));
        if (row) this.#pick(row);
        return;
      }
      default:
        return;
    }
    e.preventDefault();
    this.#active = Math.max(0, Math.min(total - 1, to));
    this.#scrollTo(this.#active, false);
    this.#drawRows();
  }

  // Text -----------------------------------------------------------------------------------------

  /** Every text its analyses have. */
  #texts(): Texted[] {
    return this.#host.analyses().flatMap((a, analysis) => a.texts.map(([kind, name]) => ({ analysis, kind, name })));
  }

  /** The text that shows: the one chosen, else the selected item's kind's, else its analysis's
   * first, else the first of all; null where there is none. */
  #textShown(): Texted | null {
    const texts = this.#texts();
    const of = (analysis?: number, kind?: number) => texts.find((t) => t.analysis === analysis && t.kind === kind);
    const s = this.#selected;
    return (
      of(this.#texted?.analysis, this.#texted?.kind) ??
      of(s?.analysis, s?.key.kind) ??
      texts.find((t) => t.analysis === s?.analysis) ??
      texts[0] ??
      null
    );
  }

  /** What to call a file of the text that shows, before its ending: its analysis's id, and its kind
   * where that has more than one. */
  #textFile(): string {
    const t = this.#textShown();
    const a = t && this.#host.analyses()[t.analysis];
    if (!t || !a?.id) return "text";
    return a.texts.length > 1 ? `${a.id}-${a.kinds[t.kind]}` : a.id;
  }

  #renderText(): void {
    const focused = this.#focusedKey();
    const t = this.#textShown();
    if (!t) {
      this.#textMenu.close(false);
      this.#body.replaceChildren(el("p", "note", "No analysis here reads as text."));
      this.#refocus(focused);
      return;
    }
    const texts = this.#texts();
    const bar = el("div", "tab-bar");
    if (texts.length > 1) {
      const key = (x: Texted) => `${x.analysis} ${x.kind}`;
      bar.append(
        dropdown(
          "analysis",
          "Analysis",
          texts.map((x) => [key(x), x.name] as const),
          key(t),
          (v) => {
            this.#texted = texts.find((x) => key(x) === v) ?? null;
            this.#renderText();
          },
        ),
      );
    }
    bar.append(this.#saidLine(), this.#textMenu.button);
    const rows = el("div", "rows");
    rows.tabIndex = 0;
    rows.setAttribute("role", "list");
    rows.setAttribute("aria-label", `${t.name}: text`);
    rows.append(el("div", "spacer"));
    rows.addEventListener("scroll", () => this.#drawRows());
    rows.classList.add("text");
    this.#rowsEl = rows;
    const note = el("div", "note tab-note");
    note.setAttribute("aria-live", "polite");
    this.#body.replaceChildren(bar, note, rows);
    this.#columns = this.#textColumns(rows);
    this.#text = paged(this.#text.version + 1);
    this.#fetchText();
    this.#refocus(focused);
  }

  /** How many of a line's characters a row of `rows` holds beside its time, so a long line wraps
   * onto the rows under it rather than running off the panel's edge. Its time's width is set on
   * `rows`, so a line's later rows, which carry none, stand where its first row's text does. */
  #textColumns(rows: HTMLElement): number {
    // The widest a character shows, as a byte not printable shows: \xff.
    const char = this.#wide(rows, "label figures", "\\xff".repeat(8)) / 32;
    const time = this.#timeWidth(rows);
    // Each row keeps room for its mark.
    const room = rows.clientWidth - time - this.#wide(rows, "mark", "!") - 2 * TEXT_GAP - 2 * TEXT_PAD;
    return char > 0 && room > 0 ? Math.max(8, Math.floor(room / char)) : 0;
  }

  /** The text that shows whole, a line a line: its start's time, then its text as the tab shows
   * it, then "!" where any of it is in doubt, tab-separated. Null while the decode is still being
   * read. */
  async #textText(): Promise<string | null> {
    const t = this.#textShown();
    if (!t) return null;
    const first = await this.#host.text(t.analysis, t.kind, [0, 1], 0);
    if (!first || first.reading) return null;
    const all = await this.#host.text(t.analysis, t.kind, [0, first.total], 0);
    if (!all || all.reading) return null;
    return all.lines.map((l) => `${l.time}\t${l.text}${doubts(l) ? "\t!" : ""}\n`).join("");
  }

  async #copyText(): Promise<void> {
    const t = await this.#textText();
    if (t === null) return;
    this.#host.copy(t);
    const n = t.split("\n").length - 1;
    this.#say(`Copied ${n.toLocaleString("en-US")} ${n === 1 ? "line" : "lines"}`);
  }

  async #saveText(name: string): Promise<void> {
    const t = await this.#textText();
    if (t === null) return;
    download(this.#body, name, new Blob([t], { type: "text/plain" }));
    this.#say(`Saved ${name}`);
  }

  #fetchText(): void {
    const shown = this.#textShown();
    if (!shown) return;
    const a = shown.analysis;
    const [from, to] = this.#onScreen();
    const start = this.#firstMissing(this.#text, from, to);
    if (start === null) return;
    const text = this.#text;
    const version = text.version;
    for (let i = start; i < start + PAGE; i++) text.asked.add(i);
    void this.#host.text(a, shown.kind, [start, start + PAGE], this.#columns).then((page) => {
      if (!page || this.#text.version !== version || this.#tab !== "text") return;
      this.#windowText(a, page.counted);
      // Another window's lines stay until this one's are read.
      if (page.counted && page.reading && text.total) return;
      text.answered = true;
      text.total = page.total;
      text.reading = page.reading;
      text.says = page.says;
      if (page.reading && !page.counted) text.asked.clear();
      page.lines.forEach((l, k) => text.rows.set(start + k, l));
      this.#drawRows();
    });
  }

  /** Has the decode decode the window for the Text of analysis `a` where the tracks count its items
   * (`counted`), once the window has stood still, and lets that go where they hold them. */
  #windowText(a: number, counted: boolean): void {
    if (!counted) {
      this.#letWindowGo();
      return;
    }
    const at = this.#host.window();
    const w = this.#windowed;
    if (w && w.analysis === a && w.at[0] === at[0] && w.at[1] === at[1]) return;
    this.#noWindow();
    this.#windowed = { analysis: a, at };
    this.#windowTimer = window.setTimeout(() => {
      const seq = ++this.#spanSeq;
      const read = () => {
        if (seq !== this.#spanSeq || this.#tab !== "text") return;
        this.#text.version++;
        this.#text.asked.clear();
        this.#fetchText();
      };
      void this.#host.listSpan(a, at, true).then(read, () => {});
    }, STILL_MS);
  }

  /** Lets go of the window decoded for the Text, where one was. The List's span is decoded again
   * when its tab next shows. */
  #letWindowGo(): void {
    if (!this.#windowed) return;
    const a = this.#windowed.analysis;
    this.#noWindow();
    this.#spanFor = null;
    this.#spanSeq++;
    void this.#host.listSpan(a, null).catch(() => {});
  }

  #noWindow(): void {
    clearTimeout(this.#windowTimer);
    this.#windowed = null;
  }

  #drawText(r: HTMLElement): void {
    const text = this.#text;
    const a = this.#textShown()?.analysis;
    if (a === undefined) return;
    const spacer = r.querySelector<HTMLElement>(".spacer")!;
    spacer.style.height = `${text.total * PANEL_ROW}px`;
    const note = this.#body.querySelector<HTMLElement>(".tab-note");
    const say = text.says ?? "";
    if (note && note.textContent !== say) note.textContent = say;
    const [from, to] = this.#onScreen();
    const s = this.#selected;
    const shown: HTMLElement[] = [];
    for (let i = from; i < Math.min(to, text.total); i++) {
      const line = text.rows.get(i);
      if (!line) continue;
      const e = el("div", "row");
      e.setAttribute("role", "listitem");
      e.style.top = `${i * PANEL_ROW}px`;
      e.append(el("span", "time figures", line.time));
      const chars = el("span", "label figures");
      [...line.text].forEach((c, k) => {
        const item = line.items[line.from[k]];
        const span = el("span", "char", c);
        if (item) {
          span.classList.toggle("doubted", item.doubted);
          if (s && s.analysis === a && sameKey(item.key, s.key)) span.classList.add("picked");
          span.addEventListener("click", () => this.#host.go({ analysis: a, key: item.key, start: item.start, end: item.end, frameEnd: item.frameEnd }));
        }
        chars.append(span);
      });
      e.append(chars);
      if (doubts(line)) {
        const mark = el("span", "mark", "!");
        mark.title = "The underlined text is in doubt: its track says why";
        e.append(mark);
      }
      shown.push(e);
    }
    spacer.replaceChildren(...shown);
    if (this.#firstMissing(text, from, Math.min(to, text.total)) !== null) this.#fetchText();
  }
}
