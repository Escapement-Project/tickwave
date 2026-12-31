// "At the same moment" on a card: what the wires, the analog channels and the other decoders did
// while an item or a note lasted, one under another over one stretch of time. A trace is drawn as
// the plot draws its row (row-trace.ts), and a decoder's items as its track draws them
// (decoded.ts).

import type { ItemAt, MomentAnswer } from "../decode/protocol.ts";
import { formatValue } from "../readouts.ts";
import { canvasRatio } from "../render/canvas.ts";
import type { Name } from "../render/names.ts";
import { drawTracks, type TrackAnswer, type TrackRow } from "../render/decoded.ts";
import type { Plot } from "../render/plot.ts";
import { drawTrace, type TraceFrame } from "../render/row-trace.ts";
import { Track } from "../render/track.ts";
import { swatch } from "../roles.ts";
import { isAbort, type AnalogChannel, type SpanStatistics } from "../source.ts";
import type { Loaded } from "./base.ts";
import { el, named, sayName } from "./dom.ts";
import { byFinger, FINGER_PX } from "./finger.ts";
import { icon } from "./icons.ts";
import { valueAt } from "./measured.ts";
import { tr, trN } from "../tr.ts";

/** A row's height, CSS pixels: at least, at most, and for a finger. */
const LEAST = 24;
const MOST = 60;
/** The rows shown however little room there is, and on a phone, whose card scrolls. */
const FEWEST = 2;
const ON_PHONE = 4;
/** What its head takes, and the button for the rest of the rows. */
const HEAD = 20;
const MORE = 24;
/** The most edges or samples a row reads: past it a coarser level draws. */
const READS = 2 ** 16;
/** The most samples read for the figure of an analog row. */
const FIGURE_READS = 2 ** 20;
/** The share of a row's scale within which a value hardly changes: about a line's width. */
const STEADY = 1 / 32;
/** The width under which the words after its traces have less room, CSS pixels. */
const TIGHT = 560;
/** How much of the padding a plot's row has a row here goes without, above and below. */
const SPARE = 3;

export interface MomentHost {
  plot(): Plot;
  loaded(): Loaded | null;
  /** The name of analysis `k`. */
  analysis(k: number): { readonly name: string };
  go(at: ItemAt): void;
  /** Zooms the plot to the item or the note. */
  frame(): void;
  fail(e: unknown): void;
}

/** Whether decoder `b` has its items there only counted: the window is too wide for them. A row
 * with nothing there has no counts. */
const counted = (b: MomentAnswer["beside"][number]) => b.at === null && (b.lane.density?.rows.length ?? 0) > 0;

export const MOMENT_CSS = `
.card .moment { flex: 1 1 auto; display: flex; flex-direction: column; min-height: ${HEAD + FEWEST * LEAST + MORE}px; }
.card .moment[hidden] { display: none; }
.card .moment .mhead { flex: none; display: flex; gap: 12px; box-sizing: border-box; height: ${HEAD}px; padding-right: calc(var(--beside) + 10px); font-size: 12px; line-height: 18px; color: var(--ink-2, GrayText); white-space: nowrap; }
/* The key where the whole of it fits: else it wraps onto a line that isn't seen. */
.card .moment .mhead .drivers { flex: 1 1 0; min-width: 0; display: flex; flex-wrap: wrap; align-content: flex-start; overflow: hidden; }
.card .moment .mhead .drivers::before { content: ""; height: ${HEAD}px; }
.card .moment .mhead .drivers > span { display: flex; gap: 10px; }
.card .moment .mhead .drivers > span > span { display: inline-flex; align-items: center; gap: 4px; }
.card .moment .mhead .long { flex: none; font-family: var(--font-figures, monospace); }
.card .moment .mrows { flex: none; position: relative; }
.card .moment canvas { position: absolute; top: 0; pointer-events: none; outline: 1px solid var(--hair, GrayText); }
.card .moment .ground { position: absolute; top: 0; bottom: 0; background: var(--surface, Canvas); pointer-events: none; }
.card .moment .mrow { position: relative; display: flex; align-items: center; justify-content: space-between; box-sizing: border-box; width: 100%; min-height: 0; margin: 0; padding: 0; border: 0; border-radius: 0; background: none;
  font: inherit; font-size: 13px; line-height: 17px; text-align: left; color: inherit; }
.card .moment .mrow > .name { flex: none; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.card .moment .mrow > .words { flex: none; display: flex; align-items: baseline; gap: 6px; box-sizing: border-box; width: var(--beside); padding-left: 2px; white-space: nowrap; overflow: hidden; }
.card .moment .mrow > .words .ic { align-self: center; width: 13px; height: 13px; }
.card .moment .mrow > .words :is(b, span) { overflow: hidden; text-overflow: ellipsis; }
.card .moment .mrow > .words b { font-family: var(--font-figures, monospace); font-weight: 400; }
.card .moment .mrow > .words small { flex: none; font-size: 11.5px; color: var(--ink-2, GrayText); }
.card .moment .mrow > .words .quiet { color: var(--ink-2, GrayText); }
.card .moment .mrow.wrong > .words b, .card .moment .mrow.wrong > .words .ic { color: var(--fault-ink, CanvasText); }
.card .moment button.mrow { cursor: pointer; }
.card .moment button.mrow:hover > .words { background: var(--wash, transparent); }
.card .moment button.mrow:hover > .name { text-decoration: underline; text-underline-offset: .2em; }
.card .moment button.mrow:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: -2px; }
.card .moment .more { flex: none; align-self: flex-start; min-height: 0; height: ${MORE - 4}px; margin-top: 4px; padding: 0; border: 0; background: none; font: inherit; font-size: 12.5px; color: var(--ink-2, GrayText); cursor: pointer; text-decoration: underline; text-underline-offset: .2em; }
.card .moment .more[hidden] { display: none; }
.narrow .card .moment { flex: none; }
.narrow .card .moment .mrow > .words { flex-wrap: wrap; gap: 0 6px; }
.narrow .card .moment .mrow > .words :is(b, span) { white-space: normal; max-height: 34px; line-height: 16px; }
`;

type Kind = "wire" | "analog" | "decoder";

interface MomentRow {
  readonly kind: Kind;
  readonly key: string;
  readonly name: Name;
  /** The channel a trace is of, by its place; -1 for a decoder's row. */
  readonly channel: number;
  /** The wire's or the decoder's place in the answer. */
  readonly at: number;
}

/** What an analog row says of its item: its value where it hardly changes over its scale, `over`
 * from its bottom to its top, else its least and its greatest. */
export function valueOver(c: AnalogChannel, s: SpanStatistics, over: number | null): string {
  if (s.min === null || s.max === null || s.mean === null) return "\u2013";
  const says = (v: number) => formatValue(v, c.resolution, c.unit, c.significant);
  if (s.max - s.min <= (over ?? 0) * STEADY) return says(s.mean);
  const [lo, hi] = [says(s.min), says(s.max)];
  if (lo === hi) return lo;
  const unit = hi.slice(hi.lastIndexOf("\u00a0"));
  return tr("{first} to {second}", { first: hi.includes("\u00a0") && lo.endsWith(unit) ? lo.slice(0, -unit.length) : lo, second: hi });
}

export class Moment {
  readonly el = el("div", "moment");
  readonly #host: MomentHost;
  readonly #key = el("span", null);
  readonly #long = el("span", "long");
  readonly #rows = el("div", "mrows");
  readonly #ground = el("div", "ground");
  readonly #canvas = document.createElement("canvas");
  readonly #more = el("button", "more");
  #of: MomentAnswer | null = null;
  #span: readonly [number, number] = [0, 0];
  #wrong = false;
  #list: readonly MomentRow[] = [];
  #all = false;
  /** The room it has, and whether it stands on a phone, where the card scrolls. */
  #room: readonly [width: number, height: number, narrow: boolean] = [0, 0, false];
  /** The width of the words after a trace. */
  #beside = 0;
  /** What it shows is another than what is drawn. */
  #stale = false;
  /** Its own reads of the channels, by their places, and the recording they are of. */
  #tracks = new Map<number, Track>();
  #source: Loaded["source"] | null = null;
  #values = new Map<number, string>();
  #valuesOf = "";
  #reading: AbortController | null = null;
  #frame = 0;

  constructor(host: MomentHost) {
    this.#host = host;
    this.el.setAttribute("role", "group");
    this.el.setAttribute("aria-label", tr("At the same moment"));
    const head = el("div", "mhead");
    const drivers = el("span", "drivers");
    drivers.append(this.#key);
    head.append(el("span", null, tr("At the same moment")), drivers, this.#long);
    this.#canvas.setAttribute("aria-hidden", "true");
    this.#more.type = "button";
    this.#more.dataset.key = "moment more";
    this.#more.addEventListener("click", () => {
      this.#all = !this.#all;
      this.#lay();
    });
    this.el.append(head, this.#rows, this.#more);
    this.el.hidden = true;
  }

  /** Shows what happened over `span`, or nothing, once `fit` says in what room. Around an item that
   * went `wrong` the stretch is too long to read its own wires in: they stand after all that may
   * say why. */
  show(m: MomentAnswer | null, span: readonly [number, number], wrong: boolean): void {
    if (m === this.#of && span[0] === this.#span[0] && span[1] === this.#span[1] && wrong === this.#wrong) return;
    [this.#of, this.#span, this.#wrong] = [m, span, wrong];
    this.el.hidden = m === null;
    if (!m) return this.rest();
    this.#take();
    if (this.#long.textContent !== m.says) this.#long.textContent = m.says;
    this.#list = this.#rowsOf(m);
    this.#read();
    this.#stale = true;
  }

  /** Stops what it still reads. */
  rest(): void {
    this.#reading?.abort();
    this.#reading = null;
    this.#valuesOf = "";
    for (const t of this.#tracks.values()) t.rest();
  }

  /** The room it stands in. */
  fit(width: number, height: number, narrow: boolean): void {
    const [w, h, n] = this.#room;
    if (w === width && h === height && n === narrow && !this.#stale) return;
    this.#room = [width, height, narrow];
    this.#beside = narrow ? 144 : width < TIGHT ? 170 : 236;
    this.el.style.setProperty("--beside", `${this.#beside}px`);
    this.#lay();
  }

  /** Draws what `show` gave it, for the room it had last. */
  drawn(): void {
    if (this.#stale) this.#lay();
  }

  /** The colours, the rows' scales or the channels shown changed. */
  redraw(): void {
    if (!this.#of) return;
    this.#list = this.#rowsOf(this.#of);
    this.#lay();
  }

  /** Its reads go with the recording they are of. */
  #take(): void {
    const source = this.#host.loaded()?.source ?? null;
    if (source === this.#source) return;
    for (const t of this.#tracks.values()) t.rest();
    this.#tracks.clear();
    this.#values.clear();
    this.#source = source;
  }

  #rowsOf(m: MomentAnswer): MomentRow[] {
    const channels = this.#host.loaded()?.info.channels ?? [];
    const plot = this.#host.plot();
    const wires = m.wires.flatMap((w, at): MomentRow[] => {
      const channel = channels.findIndex((c) => c.name === w.channel);
      return channel < 0 ? [] : [{ kind: "wire", key: `wire ${w.channel}`, name: plot.names.of(w.channel), channel, at }];
    });
    const analog = plot.tracks.flatMap((t): MomentRow[] =>
      t.channel.kind === "analog" ? [{ kind: "analog", key: `analog ${t.channel.name}`, name: plot.names.of(t.channel.name), channel: t.index, at: -1 }] : [],
    );
    const decoders = (which: (b: MomentAnswer["beside"][number]) => boolean) =>
      m.beside.flatMap((b, at): MomentRow[] =>
        which(b) ? [{ kind: "decoder", key: `decoder ${b.analysis}`, name: named(this.#host.analysis(b.analysis).name), channel: -1, at }] : [],
      );
    const found = [...decoders((b) => b.at !== null), ...decoders(counted)];
    const nothing = decoders((b) => b.at === null && !counted(b));
    return this.#wrong ? [...analog, ...found, ...wires, ...nothing] : [...wires, ...analog, ...found, ...nothing];
  }

  #lay(): void {
    const m = this.#of;
    const [width, height, narrow] = this.#room;
    const p = this.#host.plot().palette;
    if (!m || !p || width <= 0) return;
    this.#stale = false;
    const n = this.#list.length;
    const room = height - HEAD;
    const fit = narrow ? ON_PHONE : n * LEAST <= room ? n : Math.max(FEWEST, Math.floor((room - MORE) / LEAST));
    const shown = this.#all ? n : Math.min(n, fit);
    const each = narrow || byFinger() ? FINGER_PX : this.#all && n > fit ? LEAST : Math.max(LEAST, Math.min(MOST, Math.floor((room - (shown < n ? MORE : 0)) / Math.max(1, shown))));
    this.#more.hidden = n <= fit;
    const left = trN(n - fit, "{n} more", { n: n - fit });
    this.#more.textContent = this.#all ? tr("Fewer") : left;
    this.#more.setAttribute("aria-expanded", String(this.#all));
    const rows = this.#list.slice(0, shown);
    const names = Math.min(narrow ? 64 : 110, Math.ceil(Math.max(0, ...this.#list.map((r) => this.#host.plot().measure(r.name.shown, `600 13px ${p.fontText}`)))) + 10);
    this.#draw(m, rows, each, names);
    const plotted = Math.max(1, Math.floor(width - names - this.#beside - 10));
    for (const part of [this.#ground, this.#canvas]) {
      part.style.left = `${names}px`;
      part.style.width = `${plotted}px`;
    }
    this.#paint(m, rows, each, plotted);
  }

  /** The rows' words. */
  #draw(m: MomentAnswer, rows: readonly MomentRow[], each: number, names: number): void {
    const focused = ((this.el.getRootNode() as ShadowRoot).activeElement as HTMLElement | null)?.dataset.key;
    const drawn = rows.map((r) => {
      const beside = r.kind === "decoder" ? m.beside[r.at] : null;
      const presses = beside && (beside.at || counted(beside));
      const row = el(presses ? "button" : "div", "mrow") as HTMLElement;
      row.style.height = `${each}px`;
      row.dataset.key = r.key;
      const name = el("span", "name");
      sayName(name, r.name.shown);
      name.style.width = `${names - 6}px`;
      name.title = r.name.whole;
      // A plain span takes no name of its own.
      if (r.name.whole !== r.name.shown) [name.role, name.ariaLabel] = ["img", r.name.whole];
      const words = el("span", "words");
      row.append(name, words);
      if (beside) {
        if (presses) (row as HTMLButtonElement).type = "button";
        if (beside.at) {
          row.title = beside.texts[0] ?? "";
          row.classList.toggle("wrong", beside.error);
          row.addEventListener("click", () => this.#host.go(beside.at!));
          if (beside.error) words.append(icon("errors"));
          words.append(el("b", null, this.#fitting(beside.texts, beside.when)), el("small", null, beside.when));
        } else if (presses) {
          row.title = tr("Zoom to the item, for what this decoder read then");
          row.addEventListener("click", () => this.#host.frame());
          words.append(el("span", "quiet", tr("zoom in to read it")));
        } else words.append(el("span", "quiet", tr("nothing")));
      } else if (r.kind === "wire") words.append(el("span", null, m.wires[r.at].did ?? ""));
      else words.append(el("b", null, this.#values.get(r.channel) ?? ""));
      return row;
    });
    this.#rows.replaceChildren(this.#ground, this.#canvas, ...drawn);
    if (focused) drawn.find((r) => r.dataset.key === focused)?.focus({ preventScroll: true });
    const painted = m.wires.find((w) => w.paint)?.paint;
    const roles = painted ? this.#host.plot().decoded.specs[painted.by]?.roles ?? [] : [];
    const drives = new Set(painted ? painted.spans.filter((_, i) => i % 3 === 0) : []);
    const looks = [...drives].flatMap((d) => (roles[d] === undefined ? [] : (this.#host.plot().lookOf(roles[d]) ?? [])));
    // Drivers drawn alike are told apart by the words alone.
    const apart = new Set(looks.map((l) => JSON.stringify([l.colour, l.weight, l.dash]))).size > 1;
    const says = JSON.stringify(apart ? looks : []);
    if (this.#key.dataset.says === says) return;
    this.#key.dataset.says = says;
    this.#key.replaceChildren(...(apart ? looks : []).map((look) => {
      const e = el("span", null);
      e.append(swatch(look, this.#host.plot().palette!.lineWeight), look.label);
      return e;
    }));
  }

  /** The first of a decoder's words that fits beside `when`. */
  #fitting(texts: readonly string[], when: string): string {
    const plot = this.#host.plot();
    const p = plot.palette!;
    const room = this.#beside - 10 - (when === "" ? 0 : plot.measure(when, `400 11.5px ${p.fontText}`) + 6);
    return texts.find((t) => plot.measure(t, `400 13px ${p.fontFigures}`) <= room) ?? texts.at(-1) ?? "";
  }

  #redraw(): void {
    this.#frame ||= requestAnimationFrame(() => {
      this.#frame = 0;
      this.#lay();
    });
  }

  /** What draws channel `index` over the stretch: the plot's own read where that holds it as fine,
   * else one of its own, the plot's standing in until that lands. */
  #trackOf(index: number, start: number, end: number, per: number): Track {
    const plot = this.#host.plot();
    const shown = plot.tracks.find((t) => t.index === index) ?? null;
    if (shown?.settled(start, end, per, READS)) return shown;
    let own = this.#tracks.get(index);
    const l = this.#host.loaded()!;
    if (!own) {
      own = new Track(l.source, index, l.info.channels[index], () => this.#redraw(), (e) => this.#host.fail(e));
      this.#tracks.set(index, own);
    }
    own.need(start, end, per, READS);
    return own.settled(start, end, per, READS) || !shown ? own : shown;
  }

  #paint(m: MomentAnswer, rows: readonly MomentRow[], each: number, width: number): void {
    const plot = this.#host.plot();
    const l = this.#host.loaded();
    const palette = plot.palette!;
    if (!l) return;
    const height = rows.length * each;
    const dpr = canvasRatio(width, height);
    const canvas = this.#canvas;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    canvas.style.height = `${height}px`;
    const ctx = canvas.getContext("2d")!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const [start, end] = m.stretch;
    const per = (end - start) / width;
    const xAt = (t: number) => (t - start) / per;
    const [x0, x1] = [Math.max(0, xAt(this.#span[0])), Math.min(width, xAt(this.#span[1]))];
    ctx.fillStyle = palette.wash;
    ctx.fillRect(Math.min(x0, width - 2), 0, Math.max(2, x1 - x0), height);
    const view = { start, end };
    const frame = { ctx, palette, dpr, view, plotLeft: 0, plotRight: width, timebase: l.info.timebase };
    const columns = canvas.width;
    const grid = { x0: start, per: (end - start) / columns, count: columns };
    const tracks: TrackRow[] = [];
    const answers: (TrackAnswer | null)[] = [];
    rows.forEach((r, i) => {
      const top = i * each;
      if (r.kind === "decoder") {
        const { analysis, lane } = m.beside[r.at];
        const spec = plot.decoded.specs[analysis];
        // Counts over all of the window say nothing of so short a stretch.
        if (!spec || counted(m.beside[r.at])) return;
        const lead = spec.lead ?? 0;
        const lanes = spec.spans.find(([first]) => first === lead)?.[1] ?? 1;
        tracks.push({ analysis, spec, places: [{ lane: lead, lanes, bits: null, top, height: each }], listed: true });
        answers[analysis] = { lane, columns: { x0: start, per: (end - start) / m.wide, count: m.wide } };
        return;
      }
      const track = this.#trackOf(r.channel, start, end, grid.per);
      const paint = r.kind === "wire" ? m.wires[r.at].paint : null;
      const over = paint ? [{ roles: plot.decoded.specs[paint.by]?.roles ?? [], spans: [paint.spans], provisional: false }] : [];
      const range = plot.scaleOf(r.channel);
      if (track.layers().length === 0 || (r.kind === "analog" && !range)) return;
      const f: TraceFrame = {
        ...frame,
        stretches: (channel, px0, px1) => plot.stretches(channel, px0, px1, { paint: over, pxAt: (t) => xAt(t) * dpr }),
        painted: () => over.length > 0,
      };
      drawTrace(f, { top: top + 1 - SPARE, height: each - 2 + 2 * SPARE }, track, { range, look: null, grid, revealX: Infinity });
    });
    for (let k = 0; k < answers.length; k++) answers[k] ??= null;
    drawTracks({
      ...frame,
      rows: tracks,
      answers,
      errors: plot.decoded.errors,
      xAt,
      measure: (text, font) => plot.measure(text, font),
      font: (px, weight = 400, family = palette.fontText) => `${weight} ${px}px ${family}`,
      labelPx: plot.config.labelPx,
      openMark: true,
      roleColour: (name) => plot.lookOf(name)?.colour ?? null,
      selected: null,
    });
  }

  /** Reads what each analog channel was over the item. */
  #read(): void {
    const l = this.#host.loaded();
    const [start, end] = this.#span;
    const analog = this.#list.filter((r) => r.kind === "analog").map((r) => r.channel);
    const of = [start, end, ...analog].join(" ");
    if (!l || of === this.#valuesOf) return;
    this.#reading?.abort();
    this.#values.clear();
    this.#valuesOf = of;
    const reading = (this.#reading = new AbortController());
    for (const index of analog) {
      const c = l.info.channels[index] as AnalogChannel;
      const scale = this.#host.plot().scaleOf(index);
      const says = async (): Promise<string> => {
        const s = end > start ? await l.source.statistics?.(index, start, end, FIGURE_READS, reading.signal) : undefined;
        if (s?.samples) return valueOver(c, s, scale ? scale.hi - scale.lo : null);
        // No sample lies within it: what the channel read as it began.
        const v = await valueAt(l, index, start);
        return v === null || !Number.isFinite(v) ? "\u2013" : formatValue(v, c.resolution, c.unit, c.significant);
      };
      says().then(
        (text) => {
          if (reading.signal.aborted) return;
          this.#values.set(index, text);
          const row = [...this.#rows.querySelectorAll<HTMLElement>(".mrow")].find((r) => r.dataset.key === `analog ${c.name}`);
          row?.querySelector("b")?.replaceChildren(text);
        },
        (e: unknown) => {
          if (!isAbort(e)) this.#host.fail(e);
        },
      );
    }
  }
}
