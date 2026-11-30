// A decoded view's side panel, under its rows: the selected item in full, an analysis's items as
// a list, its text, and the Decoders tab. Every word of decoding in it comes from the decode
// worker's answers; the panel sets them and its own controls' words, and fits them to its rows.

import type { AnalysisInfo, ItemAt, ItemKey, ListPage, Selected, TextPage } from "../decode/protocol.ts";
import { sameKey } from "../render/decoded.ts";
import { DECODERS_CSS, DecodersTab, type DecodersHost } from "./decoders.ts";
import { el, held } from "./dom.ts";

/** A list row's and a line of text's height, CSS pixels: what `--tickwave-panel-lines` counts. */
export const PANEL_ROW = 18;
/** The most lines the panel's content takes where the page sets none. */
const LINES = 24;
/** Rows asked for at a time, past those on screen. */
const PAGE = 64;
/** The least time between two reads of the List or the Text as the decode's answers come, ms: a
 * pan's answers come a frame apart. */
const REFRESH_MS = 100;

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
.panel .steps-row { display: flex; justify-content: space-between; gap: 6px; padding-bottom: 4px; }
.panel .steps-row .held { justify-items: start; }
.panel .steps-row .next .held { justify-items: end; }
.panel button.link { border: 0; padding: 0 2px; min-height: 0; text-decoration: underline; text-underline-offset: .2em; }
/* A link in a grid reads from its column's start, as the values beside it do, not from its middle. */
.panel .grid > button.link { justify-self: start; text-align: start; }
.panel .heading { font-weight: 600; }
/* Why the track marks it, in the ink it marks it with. */
.panel .marked { color: var(--attention-ink, CanvasText); }
.panel .cite { display: flex; flex-wrap: wrap; gap: 2px 10px; align-items: baseline; }
.panel .cite button { border: 0; padding: 0 2px; min-height: 0; color: var(--ink-2, GrayText); text-decoration: underline;
  text-underline-offset: .2em; }
.panel dl, .panel .grid { display: grid; grid-template-columns: max-content 1fr; gap: 0 12px; margin: 4px 0; }
.panel dt { color: var(--ink-2, GrayText); }
.panel dd { margin: 0; }
.panel .elements { display: grid; grid-template-columns: max-content max-content 1fr; gap: 0 12px; }
.panel details > summary { cursor: pointer; }
.panel details > :not(summary) { margin-left: 14px; }
.panel .choosers { display: flex; flex-wrap: wrap; gap: 4px; padding-bottom: 4px; }
.panel .choosers button { min-height: 22px; padding: 0 7px; font-size: 12px; }
.panel .choosers button[aria-pressed=true] { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); border-color: var(--ink, CanvasText); }
.panel .rows { position: relative; flex: 1 1 auto; min-height: 0; overflow-y: auto; }
.panel .rows:focus-visible { outline-offset: -2px; }
.panel .spacer { position: relative; }
.panel .row { position: absolute; left: 0; right: 0; height: ${PANEL_ROW}px; display: flex; gap: 12px; padding: 0 4px;
  white-space: nowrap; overflow: hidden; cursor: pointer; box-sizing: border-box; }
.panel .row:hover, .panel .row.active { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.panel .row.picked { outline: 1px solid var(--ink, CanvasText); outline-offset: -1px; border-radius: 2px; }
.panel .row .time { color: var(--ink-2, GrayText); flex: none; }
/* As wide as the analysis's widest kind, measured once a list, so the labels stay put. */
.panel .row .kind { color: var(--ink-2, GrayText); flex: none; width: var(--kind-width, auto); }
.panel .row .label { flex: 1 1 auto; overflow: hidden; text-overflow: ellipsis; }
.panel .row .mark { flex: none; color: var(--attention-ink, CanvasText); font-weight: 600; }
.panel .rows.text .row .time { min-width: var(--time-width, auto); }
.panel .row .char:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
/* The selected item's characters, outlined in ink as its box is on the track. */
.panel .row .char.picked { outline: 1px solid var(--ink, CanvasText); outline-offset: -1px; border-radius: 2px; }
${DECODERS_CSS}`;

const HTML = `
<div class="bar" part="panel-bar">
  <div role="tablist" aria-label="Decoded items">
    <button type="button" role="tab" id="panel-tab-selected" aria-controls="panel-body" data-tab="selected">Selected</button>
    <button type="button" role="tab" id="panel-tab-list" aria-controls="panel-body" data-tab="list">List</button>
    <button type="button" role="tab" id="panel-tab-text" aria-controls="panel-body" data-tab="text">Text</button>
    <button type="button" role="tab" id="panel-tab-decoders" aria-controls="panel-body" data-tab="decoders">Decoders</button>
  </div>
  <button type="button" class="collapse" part="button" aria-controls="panel-body"><span class="held"><span class="shown"></span><span class="widest" aria-hidden="true">Close</span><span class="widest" aria-hidden="true">Open</span></span></button>
</div>
<div class="body" id="panel-body" role="tabpanel" part="panel-body"></div>`;

type Tab = "selected" | "list" | "text" | "decoders";

/** What the panel asks of the view it sits in. */
export interface PanelHost extends DecodersHost {
  /** The analyses as bound. */
  analyses(): readonly AnalysisInfo[];
  list(analysis: number, hidden: readonly number[], conditions: boolean, rows: readonly [number, number], item: ItemKey | null): Promise<ListPage | null>;
  /** Rows `lines` of the analysis's text, each line as rows of `columns` characters at most. */
  text(analysis: number, lines: readonly [number, number], columns: number): Promise<TextPage | null>;
  /** Selects the item, bringing it into view where the window doesn't show it whole. */
  go(at: ItemAt): void;
  /** The recording's length as a time reads, at its finest step: as wide as an item's time gets. */
  widestTime(): string | null;
  /** The selected item's previous or next of its kind, where the window's items hold none: whether
   * one was found and selected. */
  seek(which: "previous" | "next"): Promise<boolean>;
  /** Zooms the plot to the selected item, so its label shows. */
  frame(): void;
  /** Gives the focus back to the plot. */
  back(): void;
  copy(text: string): void;
  /** Whether the window counts the analysis's items, zoomed out, rather than holding them. */
  counted(analysis: number): boolean;
  /** The panel was shown, or put away. */
  shown(open: boolean): void;
}

/** A row's gap between its time and its text, and its padding at either side, in CSS pixels, as
 * the panel's styles set them. */
const TEXT_GAP = 12;
const TEXT_PAD = 4;

/** The List's Copy, and what it says once it has copied, for `COPIED_MS`. */
const COPY = ["Copy", "Copied"] as const;
const COPIED_MS = 2000;

/** A virtual list's rows: those on screen drawn, fetched a page at a time. A higher version
 * drops the answers asked for before it. */
interface Paged<T> {
  version: number;
  answered: boolean;
  total: number;
  reading: boolean;
  rows: Map<number, T>;
  asked: Set<number>;
}

const paged = <T>(version: number): Paged<T> => ({ version, answered: false, total: 0, reading: false, rows: new Map(), asked: new Set() });

type ListRow = ListPage["rows"][number];
type TextLine = TextPage["lines"][number];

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

export class DecodePanel {
  readonly el: HTMLElement;
  readonly #host: PanelHost;
  readonly #body: HTMLElement;
  readonly #tabs: HTMLButtonElement[];
  readonly #collapse: HTMLButtonElement;
  #tab: Tab = "selected";
  #collapsed = false;
  #selected: Selected | null = null;
  /** Why nothing is selected, where a selection asked for found nothing: Rust's words. */
  #why: string | null = null;
  #lines = LINES;
  /** The List: the analysis listed, by its place, the kinds left out of each, and the marked only. */
  #listed: number | null = null;
  #hidden = new Map<number, Set<number>>();
  #conditions = false;
  #list: Paged<ListRow> = paged(0);
  /** The row the keys are on, and the selection's row where the list holds it. */
  #active = -1;
  #picked: number | null = null;
  #texted: number | null = null;
  #text: Paged<TextLine> = paged(0);
  #rowsEl: HTMLElement | null = null;
  /** What Selected last showed, so an answer equal to it changes nothing the reader has open,
   * and the citation of the item it showed. */
  #shown = "";
  #shownCitation: string | null = null;
  /** The List's Copy and Download, while it shows. */
  #saving: HTMLButtonElement[] = [];
  #copiedTimer = 0;
  /** The characters a Text row holds, as the panel was wide when the tab was drawn. */
  #columns = 0;
  #copiedUntil = 0;
  /** The steps a seek past the window found nothing for, for the item shown. */
  #seekedNone = new Set<"previous" | "next">();
  /** When the List or the Text was last read again, and a read waiting for its turn. */
  #refreshedAt = -Infinity;
  #refreshTimer = 0;
  readonly #decoders: DecodersTab;

  constructor(host: PanelHost) {
    this.#host = host;
    this.el = el("div", "panel");
    this.el.setAttribute("part", "panel");
    this.el.id = "panel";
    this.el.hidden = true;
    this.el.innerHTML = HTML;
    this.#body = this.el.querySelector(".body")!;
    this.#tabs = [...this.el.querySelectorAll<HTMLButtonElement>("[role=tab]")];
    this.#collapse = this.el.querySelector(".collapse")!;
    this.#decoders = new DecodersTab(host, () => this.#drawDecoders());
    for (const t of this.#tabs) t.addEventListener("click", () => this.#choose(t.dataset.tab as Tab, false));
    this.el.querySelector("[role=tablist]")!.addEventListener("keydown", (e) => this.#tabKey(e as KeyboardEvent));
    this.#collapse.addEventListener("click", () => this.#setCollapsed(!this.#collapsed));
    this.el.addEventListener("keydown", (e) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      this.#host.back();
    });
    this.#renderBar();
  }

  get shown(): boolean {
    return !this.el.hidden;
  }

  /** The panel shown and expanded, as a selection opens it, on tab `tab` where given. */
  open(tab: Tab | null = null): void {
    const was = !this.el.hidden && !this.#collapsed && (tab === null || tab === this.#tab);
    this.el.hidden = false;
    this.#collapsed = false;
    if (tab !== null) this.#tab = tab;
    this.#renderBar();
    if (!was) {
      this.layout();
      this.#render();
    }
    this.#host.shown(true);
  }

  /** Opened for an item the reader picked on the plot: on Selected where it was on the Decoders
   * tab, which shows nothing of an item. The List and the Text follow the selection. */
  openForItem(): void {
    this.open(this.#tab === "decoders" ? "selected" : null);
  }

  /** The Decoders tab's Add list brought into sight once drawn: the tab, opened on a recording
   * with nothing decoded, has nothing else to do. */
  bringAdd(): void {
    this.#decoders.bringAdd();
    this.#drawDecoders();
  }

  /** Put away, as it was, until opened again. */
  close(): void {
    this.el.hidden = true;
    this.#host.shown(false);
  }

  /** Gone until the next selection: another recording, or other tables. */
  reset(): void {
    clearTimeout(this.#refreshTimer);
    this.#refreshTimer = 0;
    this.el.hidden = true;
    this.#collapsed = false;
    this.#tab = "selected";
    this.#selected = null;
    this.#why = null;
    this.#listed = null;
    this.#texted = null;
    this.#hidden.clear();
    this.#conditions = false;
    this.#shown = "";
    this.#shownCitation = null;
    this.#decoders.reset();
    this.#body.replaceChildren();
    this.#renderBar();
    this.#host.shown(false);
  }

  /** The analyses were added, left out or bound afresh: the selection, and the analyses the List
   * and the Text show, keep what they stood for at `place` of their place before, which is null
   * for one left out; one left out goes. The panel stays as it is, on its tab. */
  tracksChanged(place: (k: number) => number | null): void {
    const s = this.#selected;
    this.#selected = s && moved(s, place);
    this.#listed = this.#listed === null ? null : place(this.#listed);
    this.#texted = this.#texted === null ? null : place(this.#texted);
    this.#hidden = new Map([...this.#hidden].flatMap(([k, h]) => {
      const to = place(k);
      return to === null ? [] : [[to, h] as const];
    }));
    this.#shown = "";
    this.#list = paged(this.#list.version + 1);
    this.#text = paged(this.#text.version + 1);
    if (!this.el.hidden && !this.#collapsed) this.#render();
  }

  /** The analyses as bound changed: the Decoders tab says so where it shows. */
  analysesChanged(): void {
    this.#drawDecoders();
  }

  /** The passes went on, or an alias's state changed: the Decoders tab says so where it shows. */
  progressed(): void {
    if (this.#decodersShown()) this.#decoders.progressed(this.#body);
  }

  aliased(): void {
    this.#drawDecoders();
  }

  #decodersShown(): boolean {
    return this.#tab === "decoders" && !this.el.hidden && !this.#collapsed;
  }

  #drawDecoders(): void {
    if (this.#decodersShown()) this.#decoders.render(this.#body, this.#tabs.find((t) => t.dataset.tab === "decoders")!);
  }

  /** The item selected, in full, or why there is none. */
  setSelected(s: Selected | null, why: string | null = null): void {
    const was = this.#selected;
    const moved = !s || !was || s.analysis !== was.analysis || !sameKey(s.key, was.key);
    const listed = this.#listAnalysis();
    this.#selected = s;
    this.#why = s ? null : why;
    if (this.el.hidden || this.#collapsed) return;
    if (this.#tab === "selected") {
      if (JSON.stringify([s, this.#why]) !== this.#shown) this.#renderSelected();
    } else if (this.#tab === "list" && listed !== this.#listAnalysis()) this.#renderList();
    else if (this.#tab === "list" && moved) this.#fetchList(true, true);
    else if (this.#tab === "text") this.#drawRows();
  }

  /** What the decode holds changed: the list and the text read again where they show, at most
   * every `REFRESH_MS`, and once more after the last change. */
  refresh(): void {
    if (this.el.hidden || this.#collapsed || (this.#tab !== "list" && this.#tab !== "text") || this.#refreshTimer) return;
    const wait = this.#refreshedAt + REFRESH_MS - performance.now();
    if (wait > 0) {
      this.#refreshTimer = window.setTimeout(() => {
        this.#refreshTimer = 0;
        this.refresh();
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

  /** The most the content takes, from `--tickwave-panel-lines`, read through the cascade each
   * layout: under it, the content's own height. */
  layout(): void {
    const lines = Math.round(parseFloat(getComputedStyle(this.el).getPropertyValue("--tickwave-panel-lines")));
    const n = Number.isFinite(lines) && lines >= 1 ? Math.min(lines, 200) : LINES;
    if (n === this.#lines && this.#body.style.maxHeight) return;
    this.#lines = n;
    this.#body.style.maxHeight = `${n * PANEL_ROW}px`;
    if (!this.el.hidden) this.#drawRows();
  }

  #setCollapsed(collapsed: boolean): void {
    this.#collapsed = collapsed;
    this.#renderBar();
    if (!collapsed) this.#render();
  }

  #renderBar(): void {
    for (const t of this.#tabs) {
      const on = t.dataset.tab === this.#tab;
      t.setAttribute("aria-selected", String(on));
      t.tabIndex = on ? 0 : -1;
    }
    this.#body.hidden = this.#collapsed;
    this.#body.setAttribute("aria-labelledby", `panel-tab-${this.#tab}`);
    const word = this.#collapsed ? "Open" : "Close";
    this.#collapse.setAttribute("aria-expanded", String(!this.#collapsed));
    this.#collapse.setAttribute("aria-label", `${word} the panel`);
    this.#collapse.querySelector(".shown")!.textContent = word;
  }

  #choose(tab: Tab, focus: boolean): void {
    if (this.#collapsed) this.#setCollapsed(false);
    if (tab !== this.#tab) {
      this.#tab = tab;
      this.#renderBar();
      this.#render();
    }
    if (focus) this.#tabs.find((t) => t.dataset.tab === tab)?.focus();
  }

  #tabKey(e: KeyboardEvent): void {
    const order: Tab[] = ["selected", "list", "text", "decoders"];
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
    if (this.#tab === "selected") this.#renderSelected();
    else if (this.#tab === "list") this.#renderList();
    else if (this.#tab === "text") this.#renderText();
    else this.#drawDecoders();
  }

  // Selected -------------------------------------------------------------------------------------

  /** Selected drawn afresh. The control the focus is on keeps it, by its name, and for the same
   * item, the sections the reader opened stay open, scrolled where they were. */
  #renderSelected(): void {
    const s = this.#selected;
    const same = s !== null && s.citation === this.#shownCitation;
    if (!same) this.#seekedNone.clear();
    this.#shown = JSON.stringify([s, this.#why]);
    this.#shownCitation = s?.citation ?? null;
    const active = (this.el.getRootNode() as ShadowRoot | Document).activeElement as HTMLElement | null;
    const focused = active && this.#body.contains(active) ? (active.dataset.key ?? null) : null;
    const opened = new Set(same ? [...this.#body.querySelectorAll<HTMLElement>("details[open] > summary")].map((e) => e.dataset.key) : []);
    const scrolled = same ? (this.#body.querySelector(".scroll")?.scrollTop ?? 0) : 0;
    const kinds = s ? (this.#host.analyses()[s.analysis]?.kinds ?? [s.kind]) : [];
    const step = (which: "previous" | "next") => {
      const at = s?.[which] ?? null;
      const word = (k: string) => (which === "previous" ? `◂ previous ${k}` : `next ${k} ▸`);
      const b = el("button", which);
      b.dataset.key = which;
      b.type = "button";
      b.append(held(word(s?.kind ?? ""), kinds.map(word)));
      // Where the window's items hold no other of its kind, the step looks past the window, if the
      // decode's tally of the whole recording says its row has one there.
      b.disabled = s === null || (at === null && (!s.beyond[which] || this.#seekedNone.has(which)));
      b.addEventListener("click", () => {
        if (at) this.#host.go(at);
        else
          void this.#host.seek(which).then((found) => {
            if (found) return;
            this.#seekedNone.add(which);
            // Drawn again, so the focus on it goes to the tab as the step is disabled.
            this.#renderSelected();
          });
      });
      return b;
    };
    const steps = el("div", "steps-row");
    steps.append(step("previous"), step("next"));
    const scroll = el("div", "scroll");
    if (!s) {
      scroll.append(el("p", "note", this.#why ?? "Select an item on a track to see it here."));
      this.#body.replaceChildren(scroll);
      return;
    }
    const cite = el("div", "cite");
    const copy = el("button", null, "copy");
    copy.dataset.key = "copy";
    copy.type = "button";
    copy.title = "Copy the citation";
    copy.addEventListener("click", () => this.#host.copy(s.citation));
    const all = el("button", null, "copy item");
    all.dataset.key = "copy item";
    all.type = "button";
    all.title = "Copy this tab as text";
    all.addEventListener("click", () => this.#host.copy(s.text));
    const zoom = el("button", null, "zoom to it");
    zoom.dataset.key = "zoom to it";
    zoom.type = "button";
    zoom.title = "Zoom the plot to this item, so its label shows";
    zoom.addEventListener("click", () => this.#host.frame());
    cite.append(el("span", "quiet citation", s.citation), copy, all, zoom);
    scroll.append(el("div", "heading", s.heading), el("div", "figures when", s.when), el("div", "status", s.status));
    if (s.marked) scroll.append(el("div", "marked", s.marked));
    scroll.append(cite);
    if (s.fields.length > 0) scroll.append(this.#grid(s.fields));
    for (const p of s.parts) {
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
      scroll.append(d);
    }
    for (const u of s.unknowns) scroll.append(el("p", "quiet", u));
    if (s.links.length > 0) {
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
          b.addEventListener("click", () => this.#host.go(target));
          g.append(b);
        } else g.append(named);
      }
      scroll.append(g);
    }
    for (const r of s.readers) {
      const d = el("details", "reader");
      const summary = el("summary", null, r.title);
      summary.dataset.key = `reader ${r.title}`;
      d.append(summary, this.#grid(r.fields));
      const b = el("button", null, "select it");
      b.dataset.key = `select ${r.title}`;
      b.type = "button";
      b.addEventListener("click", () => this.#host.go(r.at));
      d.append(b);
      scroll.append(d);
    }
    if (s.moreReaders) scroll.append(el("p", "quiet", s.moreReaders));
    // Last, so it moves nothing when it goes.
    if (s.reading) scroll.append(el("p", "note", "Still reading the decode: its neighbours and readers may be missing."));
    for (const summary of scroll.querySelectorAll<HTMLElement>("details > summary")) {
      if (opened.has(summary.dataset.key)) (summary.parentElement as HTMLDetailsElement).open = true;
    }
    this.#body.replaceChildren(steps, scroll);
    scroll.scrollTop = scrolled;
    if (focused === null) return;
    // Where that control is gone or disabled, as previous is at the first item, the focus stays in
    // the panel on its tab rather than falling to the page.
    const again = [...this.#body.querySelectorAll<HTMLElement>("[data-key]")].find((e) => e.dataset.key === focused);
    const tab = this.#tabs.find((t) => t.dataset.tab === "selected")!;
    (again && !(again as HTMLButtonElement).disabled ? again : tab).focus({ preventScroll: true });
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

  /** The List drawn afresh, for its analysis and its filters as they are. */
  #renderList(): void {
    const analyses = this.#host.analyses();
    const a = this.#listAnalysis();
    const info = analyses[a];
    const choosers = el("div", "choosers");
    if (analyses.length > 1) {
      for (const [k, an] of analyses.entries()) {
        choosers.append(this.#toggle(an.label, k === a, () => {
          this.#listed = k;
          this.#renderList();
        }));
      }
    }
    const hidden = this.#hidden.get(a) ?? new Set<number>();
    for (const [k, name] of (info?.kinds ?? []).entries()) {
      choosers.append(this.#toggle(name, !hidden.has(k), () => {
        const h = new Set(hidden);
        if (h.has(k)) h.delete(k);
        else h.add(k);
        this.#hidden.set(a, h);
        this.#renderList();
      }));
    }
    const marked = this.#toggle("marked only", this.#conditions, () => {
      this.#conditions = !this.#conditions;
      this.#renderList();
    });
    marked.title = "Only the items marked on their tracks: those decoding cut short, or that hold a value it couldn't know";
    // As wide as "Copied", so the word that says it copied moves nothing.
    const copy = el("button", null);
    // A List drawn again while it says it copied says so still.
    copy.append(held(performance.now() < this.#copiedUntil ? COPY[1] : COPY[0], COPY));
    copy.type = "button";
    copy.dataset.key = "copy rows";
    copy.title = "Copy the rows shown as text, a header and then a row a line, the columns tab-separated";
    copy.addEventListener("click", () =>
      void this.#rowsText().then((t) => {
        if (t === null) return;
        this.#host.copy(t);
        const words = () => this.#body.querySelector("[data-key='copy rows'] .held > span:not(.widest)");
        words()!.textContent = COPY[1];
        this.#copiedUntil = performance.now() + COPIED_MS;
        clearTimeout(this.#copiedTimer);
        this.#copiedTimer = window.setTimeout(() => {
          const w = words();
          if (w) w.textContent = COPY[0];
        }, COPIED_MS);
      }),
    );
    const save = el("button", null, "Download");
    save.type = "button";
    save.dataset.key = "download rows";
    save.title = "Download the rows shown as a tab-separated text file, a header first";
    save.addEventListener("click", () => void this.#rowsText().then((t) => t !== null && this.#download(`${info?.id ?? "items"}.tsv`, t)));
    // Nothing to copy until the List holds a row.
    copy.disabled = save.disabled = true;
    this.#saving = [copy, save];
    choosers.append(marked, copy, save);
    const rows = el("div", "rows");
    rows.tabIndex = 0;
    rows.setAttribute("role", "listbox");
    rows.setAttribute("aria-label", info ? `${info.label}: items` : "Items");
    rows.append(el("div", "spacer"));
    rows.addEventListener("scroll", () => this.#drawRows());
    rows.addEventListener("keydown", (e) => this.#listKey(e));
    this.#rowsEl = rows;
    this.#body.replaceChildren(choosers, rows);
    const kinds = info?.kinds ?? [];
    if (kinds.length > 1) {
      const widest = held(kinds[0], kinds);
      rows.append(widest);
      rows.style.setProperty("--kind-width", `${Math.ceil(widest.getBoundingClientRect().width)}px`);
      widest.remove();
    }
    this.#list = paged(this.#list.version + 1);
    this.#active = -1;
    this.#picked = null;
    this.#fetchList(true, true);
  }

  /** Every row the List shows, as its kinds and "marked only" leave them, as text: a header that
   * names each column, then a row a line, its time in milliseconds as a plain number, its kind
   * where the List names each row's, its label, and "!" where its track marks it, tab-separated.
   * Null while the decode is still being read, as the List then says. */
  async #rowsText(): Promise<string | null> {
    const a = this.#listAnalysis();
    const hidden = [...(this.#hidden.get(a) ?? [])];
    const first = await this.#host.list(a, hidden, this.#conditions, [0, 1], null);
    if (!first || first.reading) return null;
    const page = await this.#host.list(a, hidden, this.#conditions, [0, first.total], null);
    if (!page || page.reading || page.header === null) return null;
    // Rows and header as present writes them, as egui's List copies them.
    return [page.header, ...page.rows.map((r) => r.tabbed)].map((l) => `${l}\n`).join("");
  }

  /** Saves `text` as a file named `name`, as a download. */
  #download(name: string, text: string): void {
    const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(new Blob([text], { type: "text/tab-separated-values" })), download: name });
    this.#body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(a.href), 0);
  }

  /** A chip of the List's: pressed, the List is drawn again, the focus on the chip as it was. */
  #toggle(text: string, on: boolean, click: () => void): HTMLButtonElement {
    const b = el("button", null, text);
    b.type = "button";
    b.dataset.key = `chip ${text}`;
    b.setAttribute("aria-pressed", String(on));
    b.addEventListener("click", () => {
      const had = (b.getRootNode() as ShadowRoot | Document).activeElement === b;
      click();
      if (!had) return;
      const again = [...this.#body.querySelectorAll<HTMLElement>("[data-key]")].find((e) => e.dataset.key === b.dataset.key);
      again?.focus({ preventScroll: true });
    });
    return b;
  }

  /** Asks for the rows on screen and a page past them not held yet. With `find`, also where the
   * selection's row is, and with `scroll`, scrolls the list to it, near the middle, the keys on
   * it. */
  #fetchList(find = false, scroll = false): void {
    const a = this.#listAnalysis();
    const hidden = [...(this.#hidden.get(a) ?? [])];
    const s = this.#selected;
    const item = find && s && s.analysis === a ? s.key : null;
    const [from, to] = this.#onScreen();
    const start = item ? from : this.#firstMissing(this.#list, from, to);
    if (start === null) return;
    const list = this.#list;
    const version = list.version;
    for (let i = start; i < start + PAGE; i++) list.asked.add(i);
    void this.#host.list(a, hidden, this.#conditions, [start, start + PAGE], item).then((page) => {
      if (!page || this.#list.version !== version || this.#tab !== "list") return;
      list.answered = true;
      list.total = page.total;
      list.reading = page.reading;
      if (page.reading) list.asked.clear();
      page.rows.forEach((r, k) => list.rows.set(start + k, r));
      if (find) this.#picked = page.row;
      if (scroll && page.row !== null) {
        this.#active = page.row;
        this.#scrollTo(page.row, true);
      }
      this.#drawRows();
    });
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
    const r = this.#rowsEl;
    if (!r) return;
    if (this.#tab === "list") this.#drawList(r);
    else if (this.#tab === "text") this.#drawText(r);
  }

  #drawList(r: HTMLElement): void {
    const list = this.#list;
    const spacer = r.querySelector<HTMLElement>(".spacer")!;
    spacer.style.height = `${list.total * PANEL_ROW}px`;
    const note = this.#body.querySelector(".note");
    // Zoomed out, the window counts the items rather than holding them.
    const empty = this.#host.counted(this.#listAnalysis()) ? "Zoom in to list items." : "No items here.";
    const say = list.reading ? "Still reading the decode." : list.answered && list.total === 0 ? empty : null;
    for (const b of this.#saving) b.disabled = !list.answered || list.reading || list.total === 0;
    if (say && !note) this.#body.append(el("p", "note", say));
    else if (say && note) note.textContent = say;
    else note?.remove();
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
    this.#host.go({ analysis: this.#listAnalysis(), key: row.key, start: row.start, end: row.end });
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
        const row = this.#list.rows.get(at);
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

  /** The analysis whose text shows: the one chosen, else the selection's, else the first that
   * has text; null where none has. */
  #textAnalysis(): number | null {
    const texted = this.#host.analyses().flatMap((a, k) => (a.text ? [k] : []));
    const ok = (k: number | null | undefined) => k !== null && k !== undefined && texted.includes(k);
    if (ok(this.#texted)) return this.#texted;
    if (ok(this.#selected?.analysis)) return this.#selected!.analysis;
    return texted[0] ?? null;
  }

  #renderText(): void {
    const a = this.#textAnalysis();
    if (a === null) {
      this.#body.replaceChildren(el("p", "note", "No analysis here reads as text."));
      return;
    }
    const analyses = this.#host.analyses();
    const texted = analyses.flatMap((x, k) => (x.text ? [k] : []));
    const parts: HTMLElement[] = [];
    if (texted.length > 1) {
      const choosers = el("div", "choosers");
      for (const k of texted) {
        choosers.append(this.#toggle(analyses[k].label, k === a, () => {
          this.#texted = k;
          this.#renderText();
        }));
      }
      parts.push(choosers);
    }
    const rows = el("div", "rows");
    rows.tabIndex = 0;
    rows.setAttribute("role", "list");
    rows.setAttribute("aria-label", `${analyses[a].label}: text`);
    rows.append(el("div", "spacer"));
    rows.addEventListener("scroll", () => this.#drawRows());
    rows.classList.add("text");
    this.#rowsEl = rows;
    parts.push(rows);
    this.#body.replaceChildren(...parts);
    this.#columns = this.#textColumns(rows);
    this.#text = paged(this.#text.version + 1);
    this.#fetchText();
  }

  /** How many of a line's characters a row of `rows` holds beside its time, so a long line wraps
   * onto the rows under it rather than running off the panel's edge. Its time's width is set on
   * `rows`, so a line's later rows, which carry none, stand where its first row's text does. */
  #textColumns(rows: HTMLElement): number {
    const probe = (cls: string, text: string) => {
      const s = el("span", cls, text);
      s.style.position = "absolute";
      s.style.visibility = "hidden";
      rows.append(s);
      const w = s.getBoundingClientRect().width;
      s.remove();
      return w;
    };
    // The widest a character shows, as a byte not printable shows: \xff.
    const char = probe("label figures", "\\xff".repeat(8)) / 32;
    const time = Math.ceil(probe("time figures", this.#host.widestTime() ?? "000.000000\u00a0ms"));
    rows.style.setProperty("--time-width", `${time}px`);
    const room = rows.clientWidth - time - TEXT_GAP - 2 * TEXT_PAD;
    return char > 0 && room > 0 ? Math.max(8, Math.floor(room / char)) : 0;
  }

  #fetchText(): void {
    const a = this.#textAnalysis();
    if (a === null) return;
    const [from, to] = this.#onScreen();
    const start = this.#firstMissing(this.#text, from, to);
    if (start === null) return;
    const text = this.#text;
    const version = text.version;
    for (let i = start; i < start + PAGE; i++) text.asked.add(i);
    void this.#host.text(a, [start, start + PAGE], this.#columns).then((page) => {
      if (!page || this.#text.version !== version || this.#tab !== "text") return;
      text.answered = true;
      text.total = page.total;
      text.reading = page.reading;
      if (page.reading) text.asked.clear();
      page.lines.forEach((l, k) => text.rows.set(start + k, l));
      this.#drawRows();
    });
  }

  #drawText(r: HTMLElement): void {
    const text = this.#text;
    const a = this.#textAnalysis();
    if (a === null) return;
    const spacer = r.querySelector<HTMLElement>(".spacer")!;
    spacer.style.height = `${text.total * PANEL_ROW}px`;
    const note = this.#body.querySelector(".note");
    const say = text.reading ? "Still reading the decode." : text.answered && text.total === 0 ? "No text decoded here yet." : null;
    if (say && !note) this.#body.append(el("p", "note", say));
    else if (say && note) note.textContent = say;
    else note?.remove();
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
          if (s && s.analysis === a && sameKey(item.key, s.key)) span.classList.add("picked");
          span.addEventListener("click", () => this.#host.go({ analysis: a, key: item.key, start: item.start, end: item.end }));
        }
        chars.append(span);
      });
      e.append(chars);
      shown.push(e);
    }
    spacer.replaceChildren(...shown);
    if (this.#firstMissing(text, from, Math.min(to, text.total)) !== null) this.#fetchText();
  }
}
