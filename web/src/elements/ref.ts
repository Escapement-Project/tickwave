// <tickwave-ref>: text that cites an annotation, or a chart's points. Citing an annotation, hover
// or focus opens a <tickwave-inset> in a popover beside the text, so nothing on the page moves. The
// arrow keys zoom and move it, and step through its notes; a click or Enter opens the `for` view
// there, or at the note the pointer or the keys have lit, over the span the reader has zoomed to. A
// finger has no hover: a tap on the text opens the popover and the next one closes it, and the
// inset's Open opens the view.
//
// Citing a chart's points (`for` a chart, `points`), it rings them in the chart and its table while
// its popover lists them as the chart's tooltip does. The arrow keys light a point; a click or Enter
// opens the lit point's recording, else brings the chart into view with the points still ringed.

import { autoUpdate, computePosition, flip, inline, offset, shift } from "@floating-ui/dom";
import { REF_ATTRIBUTES } from "../attributes.ts";
import { CITE, pointTokens, type Cited, type CitedPoint, type CitedSetting, type Citing } from "../chart/cite.ts";
import { escapeHtml } from "../escape.ts";
import { reducedMotion } from "../face.ts";
import { byId, lostFocus, onView } from "../host.ts";
import { browserKey } from "../keys.ts";
import { absolute, annotationsFor, BUNDLE_ONLY, bundledIn, prefetch } from "../registry.ts";
import { TickwaveElement } from "./base.ts";
import type { TickwaveInset } from "./inset.ts";
import { ALIAS, USE_RECORDING, WATCH, type TickwaveView } from "./view.ts";
import type { AliasState } from "../decode/protocol.ts";
import { citesItem, type Analysis } from "../annotations.ts";
import { mouseRests } from "./mouse.ts";
import { tr } from "../tr.ts";

const CSS = `
:host { display: inline; font: inherit; line-height: inherit; color: inherit;
  text-decoration: underline dotted var(--ink-2, GrayText); text-decoration-thickness: 1.5px; text-underline-offset: .22em; }
:host(:hover), :host(:focus-visible) { text-decoration-style: solid; text-decoration-color: var(--ink, CanvasText); }
:host([for]) { cursor: pointer; }
:host(:focus-visible) { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 3px; border-radius: 2px; }
.pop { position: fixed; inset: auto; margin: 0; box-sizing: border-box; width: min(440px, calc(100vw - 16px));
  padding: 8px 6px 4px; color: var(--ink, CanvasText); background: var(--page, Canvas);
  border: 1px solid var(--hair, GrayText); border-radius: 10px; box-shadow: 0 2px 10px rgba(0, 0, 0, .14);
  text-decoration: none; cursor: default; overflow: visible; }
:host([for]) .pop { cursor: pointer; }
/* A chart's points, as its tooltip readout gives them: a setting's head, then a line a point. */
.pop.points { width: max-content; max-width: min(24em, calc(100vw - 16px)); padding: 5px 4px; font-size: 13px; line-height: 1.45; }
.points b { display: block; padding: 0 5px; font-weight: 600; }
.point { padding: 0 5px 0 33px; text-indent: -28px; border-radius: 4px; }
.point[data-lit] { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.tw-swatch { vertical-align: -1px; margin-right: 6px; }
.tw-pt { stroke: var(--surface, Canvas); }
.tw-hollow { fill: var(--surface, Canvas); }
.said { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
/* Where the view's settings differ from the recording's on the cited item's chain: the view's state
   of the item, and the control that switches the view between the two. The state keeps two lines'
   room whatever it says, so the control stays where the reader pressed it. */
.differs { display: grid; justify-items: start; gap: 4px; margin: 0 4px 8px; font-size: 12px; line-height: 1.4;
  color: var(--ink-2, GrayText); }
.differs .state { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden;
  height: 2.8em; }
.differs button { min-height: 22px; padding: 0 7px; font-size: 12px; }
.differs .held { display: inline-grid; }
.differs .held > span { grid-area: 1 / 1; }
.differs .held > .widest { visibility: hidden; }
`;

/** A mouse that leaves the text or the popover has this long to reach the other. */
const GRACE_MS = 300;

/** The chart element, from the tickwave-chart.js beside this module, the first time a reference
 * citing a chart needs it. A page that already loaded it, from wherever, keeps its own. */
let chartModule: Promise<unknown> | null = null;
function loadChart(): Promise<unknown> {
  if (customElements.get("tickwave-chart")) return Promise.resolve();
  return (chartModule ??= import(new URL("tickwave-chart.js", import.meta.url).href).catch((e: unknown) => {
    chartModule = null;
    throw e;
  }));
}

export class TickwaveRef extends TickwaveElement {
  static observedAttributes = REF_ATTRIBUTES;
  readonly #pop: HTMLElement;
  readonly #said: HTMLElement;
  #inset: TickwaveInset | null = null;
  #stopPosition: (() => void) | null = null;
  #intersect: IntersectionObserver;
  #prefetched = "";
  #closing = 0;
  /** The prefetched sidecar's annotations, which describe the reference: a bundled sidecar's
   * hand-written ones, until the popover reads every one. */
  #list: readonly { id: string; label: string | null; text: string | null }[] = [];
  /** Some of the bundled annotations are still to read: the annotation cited may be among them. */
  #partial = false;
  /** The sidecar's `[[decode]]` tables, which say whether the reference cites a decoded item
   * directly, and that item's label once the view or the popover's inset has resolved it. */
  #analyses: readonly Analysis[] = [];
  #cited: { readonly id: string; readonly label: string } | null = null;
  /** What stops the reference following the view's decode for that label. */
  #unfollow: (() => void) | null = null;
  /** The last pointer pressed on the reference was a finger. */
  #touch = false;
  /** That finger opened the popover, which was closed before it touched. */
  #touchOpened = false;
  /** The focus went as the page took the reference's tabindex away: it comes back with it. */
  #patchedOff = false;
  #unwait: (() => void) | null = null;

  // Citing a chart's points.
  /** The popover's list of points, made the first time it shows them. */
  #pointsBox: HTMLElement | null = null;
  /** The points listed, in the list's order, each with its setting's head, and the one lit by the
   * pointer or the keys. */
  #shown: (CitedPoint & { readonly setting: string })[] = [];
  #lit = -1;
  /** The page moved the reference under the mouse, which hasn't moved since. */
  #cameUnder = false;
  /** The reader is on the reference: the pointer, the focus or a tap. */
  #engaged = false;
  /** Counts each opening and closing, so a step that waited on the chart knows it is stale. */
  #openings = 0;
  /** Takes the rings away; null while the reference rings nothing. */
  #release: (() => void) | null = null;
  /** The rings stay once the popover closes: the reader asked for the chart, pressed on it or its
   * table, or moved the focus there. Escape, a press anywhere else, or the focus going anywhere else
   * takes them away. */
  #held = false;
  /** The points as text, which describe the reference. */
  #pointsText = "";

  // Citing an alias of a decoded item.
  /** The line on the view's state of the item, while the popover holds it, and what stops it
   * following the view. */
  #differs: HTMLElement | null = null;
  #unwatch: (() => void) | null = null;

  constructor() {
    super(CSS, `<slot></slot><div class="pop" part="popover" popover="manual"></div><span class="said" aria-live="polite"></span>`);
    this.#pop = this.root.querySelector(".pop")!;
    this.#said = this.root.querySelector(".said")!;
    this.#intersect = new IntersectionObserver((seen) => {
      if (seen.some((s) => s.isIntersecting)) this.#prefetch();
    });
    // The popover is inside the reference, so the pointer moving into it enters the reference again.
    // A finger enters as it touches down, before its pointerdown.
    const entered = (e: PointerEvent) => {
      clearTimeout(this.#closing);
      this.#touch = e.pointerType === "touch";
      this.#touchOpened = this.#touch && !this.#showing;
      this.#open();
    };
    // A page that scrolls has the reference come under a mouse that rests: nobody pointed at it
    // until the mouse moves.
    this.addEventListener("pointerenter", (e) => {
      this.#cameUnder = mouseRests(e) && !this.#showing;
      if (!this.#cameUnder) entered(e);
    });
    this.addEventListener("pointermove", (e) => {
      if (!this.#cameUnder) return;
      this.#cameUnder = false;
      entered(e);
    });
    this.addEventListener("pointerdown", (e) => {
      this.#touch = e.pointerType === "touch";
    });
    // A tap is read from the finger lifting: Firefox sends no click for a tap on slotted text.
    this.addEventListener("pointerup", (e) => {
      if (e.pointerType === "touch" && !this.#inPopover(e) && !this.#touchOpened) this.#close();
    });
    // A finger's pointer leaves as it lifts, so only a mouse's leaving closes.
    this.addEventListener("pointerleave", (e) => {
      if (e.pointerType !== "mouse") return;
      clearTimeout(this.#closing);
      this.#closing = window.setTimeout(() => this.#close(), GRACE_MS);
    });
    // A finger held on the text that becomes a scroll has left it. One in the popover scrolls the
    // page past the inset it is reading, which stays.
    this.addEventListener("pointercancel", (e) => {
      if (e.pointerType === "touch" && !this.#inPopover(e)) this.#close();
    });
    this.addEventListener("focus", () => this.#open());
    // The focus going on to the chart, or into its table, keeps the rings: the reader reads them
    // there. Going anywhere else takes them away, held or not (#focused).
    this.addEventListener("blur", (e) => {
      if (!this.hasAttribute("tabindex")) {
        this.#patchedOff = true;
        return;
      }
      const to = e.relatedTarget as Node | null;
      if (to && this.#chartParts().some((p) => p.contains(to))) this.#held = true;
      this.#close();
    });
    // A tap in the popover that only lit a note has been answered there.
    this.addEventListener("click", (e) => {
      if (e.defaultPrevented || (this.#touch && !this.#inPopover(e))) return;
      void this.#go(e);
    });
    this.addEventListener("keydown", (e) => {
      // The popover's control answers its own keys.
      if (this.#differs && e.composedPath().includes(this.#differs)) return;
      // As a button answers: Enter, and Space, which would otherwise scroll the page.
      if (e.key === "Enter" || (e.key === " " && this.hasAttribute("for"))) {
        e.preventDefault();
        void this.#go();
      } else if (this.#chart) {
        if (this.#engaged && this.#stepKey(e)) e.preventDefault();
      } else if (this.#inset && this.#pop.matches(":popover-open") && this.#inset.arrowKey(e)) {
        e.preventDefault();
      }
    });
  }

  override connectedCallback(): void {
    super.connectedCallback();
    if (!this.hasAttribute("tabindex")) this.tabIndex = 0;
    this.#patched.observe(this, { attributeFilter: ["role", "tabindex", "aria-description"] });
    this.#intersect.observe(this);
    this.#unwait = onView(() => {
      if (this.#prefetched || !this.#view) return;
      // Seen again, it's described by what it cites there.
      this.#intersect.unobserve(this);
      this.#intersect.observe(this);
    });
    document.addEventListener("keydown", this.#escape);
    document.addEventListener("pointerdown", this.#pressed);
    document.addEventListener("focusin", this.#focused);
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#patched.disconnect();
    this.#intersect.disconnect();
    this.#unwait?.();
    document.removeEventListener("keydown", this.#escape);
    document.removeEventListener("pointerdown", this.#pressed);
    document.removeEventListener("focusin", this.#focused);
    this.#held = false;
    this.#close();
    this.#unfollow?.();
    this.#unfollow = null;
  }

  /** A page patched in place removes what its HTML doesn't have: how the keyboard and assistive tech
   * reach the reference comes back. */
  readonly #patched = new MutationObserver(() => {
    if (!this.hasAttribute("tabindex")) this.tabIndex = 0;
    if (this.#patchedOff) {
      this.#patchedOff = false;
      if (lostFocus(this)) this.focus({ preventScroll: true });
      else this.#close();
    }
    if (this.hasAttribute("for") && !this.hasAttribute("role")) this.setAttribute("role", "button");
    if (!this.hasAttribute("aria-description")) this.#describe();
  });

  #escape = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    this.#held = false;
    this.#close();
  };

  /** A press elsewhere takes a chart's rings away, unless it is on that chart or its table, where
   * the reader reads them. */
  #pressed = (e: PointerEvent) => {
    if (!this.#release) return;
    const path = e.composedPath();
    if (path.includes(this)) return;
    this.#held = this.#chartParts().some((p) => path.includes(p));
    this.#close();
  };

  /** The focus arriving anywhere but this reference, its chart or the chart's table takes the rings
   * away, held or not: a reader moving on by the keys leaves none behind. */
  #focused = (e: FocusEvent) => {
    if (!this.#release) return;
    const path = e.composedPath();
    if (path.includes(this) || this.#chartParts().some((p) => path.includes(p))) return;
    this.#held = false;
    this.#close();
  };

  /** The chart this reference cites, and the chart's table. */
  #chartParts(): Element[] {
    const chart = this.#chart;
    const table = chart && byId(chart, chart.getAttribute("table"));
    return [chart, table].filter((p): p is HTMLElement => p !== null);
  }

  #inPopover(e: Event): boolean {
    return e.composedPath().includes(this.#pop);
  }

  /** Whether the popover is open, or opening on a chart's points. */
  get #showing(): boolean {
    return this.#engaged || this.#pop.matches(":popover-open");
  }

  /** The view named by `for`, if any. */
  get #view(): TickwaveView | null {
    return byId(this, this.getAttribute("for"), "tickwave-view") as TickwaveView | null;
  }

  /** The chart named by `for`, if any, defined or not. */
  get #chart(): (HTMLElement & Cited) | null {
    return byId(this, this.getAttribute("for"), "tickwave-chart");
  }

  /** src, annotations, channels and series: the ref's own, else its view's. */
  #borrowed(name: string): string | null {
    return this.getAttribute(name) ?? this.#view?.getAttribute(name) ?? null;
  }

  protected override get seriesNamed(): string | null {
    return this.#borrowed("series");
  }

  protected update(): void {
    if (this.hasAttribute("for")) this.setAttribute("role", "button");
    else if (this.getAttribute("role") === "button") this.removeAttribute("role");
    const chart = this.#chart;
    if (this.#inset && !chart) this.#configure(this.#inset);
    // Another recording, sidecar, chart or points: they describe the reference once fetched.
    if (this.#prefetched && this.#prefetchKey() !== this.#prefetched) {
      this.#list = [];
      this.#partial = false;
      this.#analyses = [];
      this.#pointsText = "";
      this.#prefetched = "";
      this.#prefetch();
    }
    this.#describe();
    if (!chart) this.#follow();
    if (chart && this.#engaged) void this.#fill(chart);
  }

  protected paletteChanged(): void {}

  protected override get drawsWithPalette(): boolean {
    return false;
  }

  #prefetchKey(): string {
    return this.#chart
      ? `chart\n${this.getAttribute("for")}\n${this.getAttribute("points") ?? ""}`
      : `${this.#borrowed("src")}\n${this.#borrowed("annotations") ?? ""}`;
  }

  #prefetch(): void {
    const chart = this.#chart;
    if (chart) {
      this.#prefetchPoints(chart);
      return;
    }
    const src = this.#borrowed("src");
    if (!src) return;
    const annotations = this.#borrowed("annotations");
    const key = this.#prefetchKey();
    if (key === this.#prefetched) return;
    this.#prefetched = key;
    const recording = absolute(src);
    const sidecar = annotations ? absolute(annotations) : null;
    // A recording or sidecar the reference has moved off says nothing about the one it cites now.
    prefetch(recording, sidecar)
      .then(() =>
        sidecar
          ? annotationsFor(sidecar, recording).then((s) => ({ list: s.annotations, partial: false, analyses: s.analyses ?? [] }))
          : this.#bundled(recording, BUNDLE_ONLY),
      )
      .then(({ list, partial, analyses }) => {
        if (this.#prefetched !== key) return;
        [this.#list, this.#partial, this.#analyses] = [list, partial, analyses];
        this.#describe();
        this.#follow();
      })
      .catch((e) => {
        if (this.#prefetched === key) this.fail(e);
      });
  }

  /** Loads the chart's module where the page hasn't, and describes the reference by its points
   * once the chart has its data. */
  #prefetchPoints(chart: HTMLElement & Cited): void {
    const key = this.#prefetchKey();
    if (key === this.#prefetched) return;
    this.#prefetched = key;
    void this.#citingOf(chart).then(async (citing) => {
      if (!citing) return;
      await citing.ready();
      if (this.#prefetched !== key) return;
      this.#pointsText = citing
        .lines(pointTokens(this.getAttribute("points")))
        .map((s) => `${s.setting}: ${s.points.map((p) => `${p.short} ${p.figure}`).join(", ")}`)
        .join("; ");
      this.#describe();
    });
  }

  async #bundled(recording: URL, span: readonly [number, number] | null) {
    const read = await bundledIn(recording, span);
    return { list: read?.annotations ?? [], partial: read !== null && !read.complete, analyses: read?.analyses ?? [] };
  }

  /** A reference on the page citing a decoded item directly, with a view: described by the item's
   * label as the view's decode resolves it, from when the view binds its decode on. */
  #follow(): void {
    this.#unfollow?.();
    this.#unfollow = null;
    const view = this.#view;
    if (!view || !this.#cites || !this.isConnected) return;
    this.#unfollow = view[WATCH](() => void this.#aliasState());
    void this.#aliasState();
  }

  /** `label` describes the reference, where it cites `id`, a decoded item cited directly. */
  #citedAs(id: string, label: string): void {
    if (!this.#cites || this.getAttribute("annotation") !== id || (this.#cited?.id === id && this.#cited.label === label)) return;
    this.#cited = { id, label };
    this.#describe();
  }

  /** Whether the annotation attribute cites a decoded item directly: not a sidecar annotation's
   * id, and a citation of one of its `[[decode]]` tables'. */
  get #cites(): boolean {
    const id = this.getAttribute("annotation");
    return id !== null && !this.#list.some((x) => x.id === id) && citesItem(id, this.#analyses);
  }

  /** Reads every bundled annotation where the one cited is not among those read: once the reader
   * opens the reference, whose inset reads them for it anyway. */
  #readRest(): void {
    const src = this.#borrowed("src");
    const key = this.#prefetched;
    if (!src || !this.#partial || this.#list.some((x) => x.id === this.getAttribute("annotation"))) return;
    this.#partial = false;
    this.#bundled(absolute(src), null).then(
      ({ list, partial }) => {
        if (this.#prefetched !== key) return;
        [this.#list, this.#partial] = [list, partial];
        this.#describe();
      },
      (e) => {
        if (this.#prefetched === key) this.fail(e);
      },
    );
  }

  /** The inset is drawn, and a screen reader cannot reach into it, nor into a chart's points: the
   * annotation's label and text, or the points' figures, describe the reference itself. */
  #describe(): void {
    let description = this.#pointsText;
    if (!this.#chart) {
      const a = this.#list.find((x) => x.id === this.getAttribute("annotation"));
      // A decoded item cited directly: its label once resolved, else the citation.
      const id = this.getAttribute("annotation");
      const label = this.#cited?.id === id ? this.#cited.label : id;
      description = a ? [a.label, a.text].filter(Boolean).join(". ") : this.#cites ? label! : "";
    }
    if (description) this.setAttribute("aria-description", description);
    else this.removeAttribute("aria-description");
  }

  #configure(inset: TickwaveInset): void {
    for (const name of ["src", "annotations", "channels", "series"]) {
      const v = this.#borrowed(name);
      if (v === null) inset.removeAttribute(name);
      else if (inset.getAttribute(name) !== v) inset.setAttribute(name, v);
    }
    const a = this.getAttribute("annotation");
    if (a !== null && inset.getAttribute("annotation") !== a) inset.setAttribute("annotation", a);
  }

  #open(): void {
    const chart = this.#chart;
    if (chart) {
      if (this.#engaged) return;
      this.#engaged = true;
      this.#held = false;
      void this.#fill(chart);
      return;
    }
    if (!this.#borrowed("src") || this.#pop.matches(":popover-open")) return;
    // Its view may have come since the reference was last in sight.
    this.#prefetch();
    this.#readRest();
    if (!this.#inset) {
      this.#inset = document.createElement("tickwave-inset") as TickwaveInset;
      this.#configure(this.#inset);
      this.#pop.append(this.#inset);
    }
    const opening = ++this.#openings;
    // Where the `for` view's settings differ on the cited item's chain, the popover opens with the
    // line on the view's state of it, its room taken from the first.
    void this.#aliasState().then((state) => {
      if (opening !== this.#openings) return;
      this.#showDiffers(state);
      this.#showPop(false);
    });
  }

  /** Where the `for` view stands on the alias cited, or the decoded item cited directly, where the
   * view has bound its decode. A cited item's label, current there, describes the reference. */
  async #aliasState(): Promise<AliasState | null> {
    const view = this.#view;
    const id = this.getAttribute("annotation");
    if (!view || !id) return null;
    let state: AliasState | null;
    try {
      state = await view[ALIAS](id);
    } catch {
      return null;
    }
    if (state?.label) this.#citedAs(id, state.label);
    return state;
  }

  /** The line and its control, where the view's settings differ from the recording's or the view
   * keeps the reader's while it takes the recording's; none where they match. */
  #showDiffers(state: AliasState | null): void {
    const shown = state !== null && (state.differs || state.mine);
    if (!shown) {
      this.#differs?.remove();
      this.#differs = null;
      return;
    }
    let box = this.#differs;
    if (!box) {
      box = this.#differs = document.createElement("div");
      box.className = "differs";
      box.setAttribute("part", "differs");
      box.setAttribute("aria-live", "polite");
      const line = document.createElement("span");
      line.className = "state";
      const button = document.createElement("button");
      button.type = "button";
      const held = document.createElement("span");
      held.className = "held";
      const words = document.createElement("span");
      held.append(words, ...[tr("Use the recording's settings"), tr("Use my settings")].map((w) => Object.assign(document.createElement("span"), { className: "widest", textContent: w })));
      for (const w of held.querySelectorAll(".widest")) w.setAttribute("aria-hidden", "true");
      button.append(held);
      button.addEventListener("click", (e) => {
        e.stopPropagation();
        void this.#switch();
      });
      box.append(line, button);
      // Above the inset, whose first layout grows the popover under it.
      this.#pop.prepend(box);
      const view = this.#view;
      this.#unwatch = view ? view[WATCH](() => void this.#aliasState().then((s) => this.#fillDiffers(s))) : null;
    }
    this.#fillDiffers(state);
  }

  #fillDiffers(state: AliasState | null): void {
    const box = this.#differs;
    if (!box || !state) return;
    const line = tr("In the view: {line}", { line: state.line });
    const state_ = box.querySelector(".state")!;
    if (state_.textContent !== line) state_.textContent = line;
    const words = box.querySelector(".held > span:not(.widest)")!;
    const word = state.mine ? tr("Use my settings") : tr("Use the recording's settings");
    if (words.textContent !== word) words.textContent = word;
  }

  /** The control: the view's chain on the recording's settings, the reader's kept, or back on the
   * reader's. */
  async #switch(): Promise<void> {
    const view = this.#view;
    const id = this.getAttribute("annotation");
    const state = await this.#aliasState();
    if (!view || !id || !state) return;
    await view[USE_RECORDING](id, !state.mine);
    this.#fillDiffers(await this.#aliasState());
  }

  /** Shows the popover, holding the inset or the chart's points, and keeps it beside the text. */
  #showPop(points: boolean): void {
    this.#pop.classList.toggle("points", points);
    if (this.#inset) this.#inset.hidden = points;
    if (this.#pointsBox) this.#pointsBox.hidden = !points;
    if (this.#pop.matches(":popover-open")) return;
    this.#pop.showPopover();
    const place = () =>
      void computePosition(this, this.#pop, {
        strategy: "fixed",
        placement: "bottom-start",
        middleware: [inline(), offset(6), flip({ padding: 8 }), shift({ padding: 8 })],
      }).then(({ x, y }) => {
        this.#pop.style.left = `${x}px`;
        this.#pop.style.top = `${y}px`;
      });
    this.#stopPosition = autoUpdate(this, this.#pop, place);
  }

  #close(): void {
    clearTimeout(this.#closing);
    // A decoded item cited directly, which the popover's inset has resolved: its label describes
    // the reference.
    const shown = this.#inset?.annotation;
    if (shown?.label) this.#citedAs(shown.id, shown.label);
    this.#inset?.clear();
    this.#unwatch?.();
    this.#unwatch = null;
    this.#differs?.remove();
    this.#differs = null;
    this.#stopPosition?.();
    this.#stopPosition = null;
    if (this.#pop.matches(":popover-open")) this.#pop.hidePopover();
    // An opening still waiting on the view says nothing once the reference has closed.
    this.#openings++;
    if (this.#engaged) {
      this.#engaged = false;
      this.#light(-1);
    }
    if (!this.#held) {
      this.#release?.();
      this.#release = null;
    }
  }

  /** The chart's side of citing it, once its module is defined; null where it doesn't load, or is
   * from a release without it. */
  async #citingOf(chart: HTMLElement & Cited): Promise<Citing | null> {
    try {
      await loadChart();
    } catch (e) {
      this.fail(e);
      return null;
    }
    await customElements.whenDefined("tickwave-chart");
    return chart[CITE] ?? null;
  }

  /** Rings the points in the chart, then, once the chart has its data, lists them in the popover. */
  async #fill(chart: HTMLElement & Cited): Promise<void> {
    const opening = ++this.#openings;
    const citing = await this.#citingOf(chart);
    if (opening !== this.#openings || !citing) return;
    const points = pointTokens(this.getAttribute("points"));
    this.#ring(citing, points);
    await citing.ready();
    if (opening !== this.#openings) return;
    const lines = citing.lines(points);
    this.#listPoints(lines);
    if (lines.length > 0) this.#showPop(true);
  }

  /** Rings `points` in place of what this reference rang before. */
  #ring(citing: Citing, points: readonly string[]): void {
    const before = this.#release;
    this.#release = citing.ring(points);
    before?.();
  }

  /** Lists the points in the popover, a setting at a time. */
  #listPoints(lines: readonly CitedSetting[]): void {
    let box = this.#pointsBox;
    if (!box) {
      box = this.#pointsBox = this.#pop.appendChild(document.createElement("div"));
      box.className = "points";
      box.addEventListener("pointerover", (e) => {
        const k = this.#lineAt(e);
        if (k !== null) this.#light(k);
      });
      box.addEventListener("pointerleave", (e) => {
        if (e.pointerType === "mouse") this.#light(-1);
      });
    }
    this.#shown = lines.flatMap((s) => s.points.map((p) => ({ ...p, setting: s.setting })));
    this.#lit = -1;
    let k = 0;
    box.innerHTML = lines
      .map((s) => `<b>${escapeHtml(s.setting)}</b>${s.points.map((p) => `<div class="point" data-k="${k++}">${p.swatch}${escapeHtml(p.short)} ${escapeHtml(p.figure)}</div>`).join("")}`)
      .join("");
  }

  /** The listed point an event is on, by its place in the list. */
  #lineAt(e: Event): number | null {
    const line = e.composedPath().find((n): n is HTMLElement => n instanceof HTMLElement && n.classList.contains("point"));
    return line ? Number(line.dataset.k) : null;
  }

  /** Lights the listed point `k`, or none for -1. */
  #light(k: number): void {
    this.#lit = k;
    for (const line of this.#pointsBox?.querySelectorAll<HTMLElement>(".point") ?? []) line.toggleAttribute("data-lit", Number(line.dataset.k) === k);
  }

  /** The arrow keys light the next point down, or the one before; true if they did. */
  #stepKey(e: KeyboardEvent): boolean {
    if (browserKey(e) || this.#shown.length === 0) return false;
    const dir = e.key === "ArrowDown" || e.key === "ArrowRight" ? 1 : e.key === "ArrowUp" || e.key === "ArrowLeft" ? -1 : 0;
    if (dir === 0) return false;
    const n = this.#shown.length;
    this.#light(this.#lit < 0 ? (dir > 0 ? 0 : n - 1) : Math.max(0, Math.min(n - 1, this.#lit + dir)));
    const p = this.#shown[this.#lit];
    this.#said.textContent = `${p.setting}: ${p.short} ${p.figure}`;
    return true;
  }

  /** Opens the `for` view at the inset's lit note, else at the annotation, over the span the inset
   * is zoomed to. A closed popover's inset says neither. Citing a chart, opens the lit point's
   * recording, else brings the chart into view. */
  async #go(e?: Event): Promise<void> {
    const chart = this.#chart;
    if (chart) return this.#goToChart(chart, e);
    const view = this.#view;
    const inset = this.#pop.matches(":popover-open") ? this.#inset : null;
    const a = inset?.lit ?? this.getAttribute("annotation");
    if (!view || !a) return;
    const span = inset?.zoomed ?? null;
    this.#close();
    await view.reveal(a, span);
  }

  /** Opens the recording of the point clicked or lit, as a click on it in the chart does. Without
   * one, brings the chart into view with the points ringed, and holds them there. */
  async #goToChart(chart: HTMLElement & Cited, e?: Event): Promise<void> {
    const k = e && this.#inPopover(e) ? this.#lineAt(e) : null;
    if (k !== null) this.#light(k);
    const lit = this.#lit >= 0 ? this.#shown[this.#lit] : undefined;
    const citing = await this.#citingOf(chart);
    if (!citing) return;
    if (lit?.evidence && citing.open(lit.point)) {
      this.#held = false;
      this.#close();
      return;
    }
    this.#ring(citing, pointTokens(this.getAttribute("points")));
    this.#held = true;
    this.#close();
    chart.scrollIntoView({ block: "nearest", behavior: reducedMotion() ? "auto" : "smooth" });
  }
}
