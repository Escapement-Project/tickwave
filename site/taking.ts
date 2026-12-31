// The channels of a capture, or of a merge, as the Open page takes them. Each has its fields at the
// view's own row (web/src/elements/capture.ts): whether it is taken, the name it gets, and its unit.
// Its move and what is kept of it are fields too, which show in the channel's sheet. What Save
// writes is read from the fields.

import type { ChannelShape, GroupClock } from "tickwave";
import type { Derive } from "../web/src/convert/protocol.ts";
import type { CaptureOwn } from "../web/src/elements/capture.ts";
import { sayName } from "../web/src/elements/dom.ts";
import { icon } from "../web/src/elements/icons.ts";
import { closeButton } from "../web/src/elements/sheet.ts";
import { wayOf, type EdgeOf, type Met } from "../web/src/shape-rules.ts";
import { Names, type Name } from "../web/src/render/names.ts";
import type { Ratio, RecordingInfo } from "../web/src/source.ts";
import { driftText } from "../web/src/two-clocks.ts";
import { levelAlone } from "../web/src/two-levels.ts";
import { tr, trN, trParts } from "../web/src/tr.ts";
import { alignLabel, channelAbout, count, edgesSaid, foldLabel, holdLabel, keptSaid, movedSaid, removeLabel, ticksOf, timeOf } from "./capture.ts";
import { rescale } from "./carry.ts";
import { derivedAbout, operands, renamed } from "./derive.ts";

/** A channel to take. */
export interface Taken {
  /** The view's name for it, and its name in what it comes from. */
  readonly key: string;
  readonly own: string;
  /** Its recording's place in a merge, 0 for a capture's. */
  readonly input: number;
  readonly analog: boolean;
  readonly unit: string | null;
  /** What it is, in words. */
  readonly about: string;
}

export interface Row extends Taken {
  readonly el: HTMLElement;
  readonly take: HTMLInputElement;
  /** Of one worked out here, as the recording shown has it. */
  unit: string | null;
  /** Its own name, which opens its sheet. */
  readonly opens: HTMLButtonElement;
  /** The name it gets, empty while that is the one it has. */
  readonly name: HTMLInputElement;
  /** Null for a digital channel, and for one worked out here, whose unit follows from the others'. */
  readonly typedUnit: HTMLInputElement | null;
  /** How many edges it has, or how far it is moved. */
  readonly says: HTMLElement;
  /** Null for a channel worked out here, which moves with those it's worked out from. */
  readonly times: Times | null;
  readonly derive: Derive | null;
}

export interface Times {
  readonly el: HTMLElement;
  readonly offset: HTMLInputElement;
  readonly from: HTMLInputElement;
  readonly to: HTMLInputElement;
}

/** A merge's recording, over its rows. */
export interface Head {
  readonly name: string;
  readonly el: HTMLElement;
  readonly align: HTMLInputElement;
  /** Holds it where it is, or lets it go; and beside its mark, how far its clock is off. */
  readonly hold: HTMLButtonElement;
  readonly held: HTMLElement;
  /** Which of its edges lies on whose, since it was dragged there. */
  readonly met: HTMLElement;
}

export interface TakingHost {
  /** Which channels are taken changed, or a name. */
  taken(): void;
  named(): void;
  /** The reader is done with a field at a row: a tick, a name or a unit. */
  changed(): void;
  /** A channel's times, or a recording's alignment, were typed. */
  shaped(row: Row): void;
  aligned(head: Head): void;
  /** A recording is to be held where it is, or let go. */
  hold(name: string): void;
  open(row: Row): void;
  remove(input: number): void;
  /** The recordings whose rows are put away under their heads. */
  folded(names: ReadonlySet<string>): void;
}

/** What the fields say, to put back in rows made anew. */
export interface Fields {
  readonly rows: ReadonlyMap<string, { readonly take: boolean; readonly name: string; readonly unit: string; readonly times: readonly string[] }>;
  readonly aligns: ReadonlyMap<string, string>;
  /** How the recordings that are held are stretched, and the edges that met, in ticks of `timebase`. */
  readonly clocks: Readonly<Record<string, GroupClock>>;
  readonly mets: ReadonlyMap<string, Met>;
  readonly timebase: Ratio | null;
}

/** The names' room at rest, and the most that long ones get, CSS px. */
const OWN = { least: 28, most: 120 } as const;

function make<K extends "div" | "span" | "b" | "label" | "input" | "button">(tag: K, className: string, more: { type?: "text" | "checkbox" | "button"; textContent?: string; title?: string; placeholder?: string; checked?: boolean; spellcheck?: boolean; autocomplete?: "off" } = {}): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  e.className = className;
  return Object.assign(e, more);
}

function field(cls: string, label: string, placeholder = ""): HTMLInputElement {
  const f = make("input", cls, { type: "text", spellcheck: false, autocomplete: "off", placeholder });
  f.setAttribute("aria-label", label);
  return f;
}

const timesOf = (t: Times) => [t.offset, t.from, t.to] as const;

export class Taking {
  readonly #host: TakingHost;
  readonly #all = make("label", "take-all");
  readonly #every = make("input", "", { type: "checkbox", title: tr("Take all, or none") });
  readonly #kept = make("span", "");
  readonly #under: HTMLElement;
  #rows: Row[] = [];
  /** Those the reader removed, which `stand` can bring back. */
  #off: Row[] = [];
  #heads: Head[] = [];
  /** By a row's key: its edges, and its move in words. */
  readonly #edges = new Map<string, number>();
  readonly #moved = new Map<string, string>();
  readonly folded = new Set<string>();
  #clocks: Readonly<Record<string, GroupClock>> = {};
  /** By a head's name. */
  readonly #mets = new Map<string, Met>();
  /** The names of the recording that the view shows, and by a row's key the shorter one that its own
   * name shows as. */
  #recorded = new Names();
  readonly #short = new Map<string, string>();

  /** `under` stands under the rows. */
  constructor(under: HTMLElement, host: TakingHost) {
    [this.#under, this.#host] = [under, host];
    this.#all.append(this.#every, this.#kept);
    this.#every.addEventListener("change", () => this.every());
    this.#all.addEventListener("change", () => this.#host.changed());
  }

  /** In the order Save stores them. */
  get rows(): readonly Row[] {
    return this.#rows;
  }

  get heads(): readonly Head[] {
    return this.#heads;
  }

  get taken(): Row[] {
    return this.#rows.filter((r) => r.take.checked);
  }

  row(key: string): Row | undefined {
    return this.#rows.find((r) => r.key === key);
  }

  /** The name channel `key` gets. */
  nameOf = (key: string): string => this.row(key)?.name.value.trim() || key;

  /** That, and as it's shown until Save gives it. */
  called = (key: string): Name => {
    const row = this.row(key) ?? this.#off.find((r) => r.key === key);
    const whole = row?.name.value.trim() || key;
    return { shown: row && whole === row.own ? this.ownOf(row).shown : whole, whole };
  };

  /** The rows anew: `channels`, under the recordings `heads` of a merge. */
  put(channels: readonly Taken[], heads: readonly string[] = []): void {
    this.#edges.clear();
    this.#moved.clear();
    this.#rows = channels.map((c) => this.#row(c, null));
    this.#off = [];
    for (const name of this.folded) if (!heads.includes(name)) this.folded.delete(name);
    this.#heads = heads.map((name, k) => this.#head(name, k));
    this.fillClocks({});
    this.#mets.clear();
    this.#count();
  }

  /** A row for `d`, a channel worked out here, under the first it's worked out from; `unit` is null for a
   * digital one. */
  add(d: Derive, unit: string | null): Row {
    const row = this.#row({ key: d.name, own: d.name, input: 0, analog: unit !== null, unit, about: "" }, d);
    this.#rows.splice(this.#rows.findIndex((r) => r.key === operands(d)[0]) + 1 || this.#rows.length, 0, row);
    this.#count();
    return row;
  }

  /** `row` in the place of `was`, taken as that is. */
  swap(was: Row, row: Row): void {
    row.take.checked = was.take.checked;
    this.#rows = this.#rows.filter((r) => r !== row).map((r) => (r === was ? row : r));
    this.#count();
  }

  drop(row: Row): void {
    this.#rows = this.#rows.filter((r) => r !== row);
    this.#count();
  }

  /** Takes the channel of `row` away, for `stand` to bring back. */
  remove(row: Row): void {
    this.#off = [...this.#off.filter((r) => r.key !== row.key), row];
    this.drop(row);
  }

  /** Has the rows `keys` and no other, in that order; whether those are others than it had. */
  stand(keys: readonly string[]): boolean {
    const all = new Map([...this.#off, ...this.#rows].map((r) => [r.key, r]));
    const rows = keys.flatMap((key) => all.get(key) ?? []);
    const others = rows.length !== this.#rows.length || rows.some((r) => !this.#rows.includes(r));
    this.#rows = rows;
    this.#off = [...all.values()].filter((r) => !rows.includes(r));
    this.#count();
    return others;
  }

  /** What `row`'s channel is: for one worked out here from what, by the names typed. */
  about({ derive, analog, key, about }: Row): string {
    if (derive) return derivedAbout(renamed(this.#inUnits(derive), derive.name, (key) => this.called(key).shown));
    const n = this.#edges.get(key);
    return n === undefined ? about : channelAbout(analog, n);
  }

  /** `d` with its two levels in the unit its channel has now. */
  #inUnits(d: Derive): Derive {
    if (d.rule !== "levels") return d;
    const from = this.row(d.from);
    const says = (level: string) => levelAlone(Number(level), from?.typedUnit?.value.trim() ?? from?.unit ?? "");
    return { ...d, low: says(d.low), high: says(d.high) };
  }

  /** Takes every channel, or none where every one is taken. */
  every(): void {
    const to = this.taken.length < this.#rows.length;
    for (const r of this.#rows) r.take.checked = to;
    this.#took();
  }

  /** Takes the channels `keys` and leaves the others out. One worked out here stays as it is. */
  only(keys: ReadonlySet<string>): void {
    for (const r of this.#rows) if (!r.derive) r.take.checked = keys.has(r.key);
    this.#count();
  }

  #took(): void {
    this.#count();
    this.#host.taken();
  }

  /** How many are taken, in words. */
  get kept(): string {
    return keptSaid(this.taken.length, this.#rows.length);
  }

  /** `row`'s own name. */
  ownOf(row: Row): Name {
    return { shown: this.#short.get(row.key) ?? row.own, whole: row.own };
  }

  /** The names typed are others, or the recording is: each own name shows short, but where another
   * channel goes by that. */
  #sayNames(): void {
    const taken = new Map(this.#rows.flatMap((r) => [[r.own, r], [r.name.value.trim(), r]]));
    this.#short.clear();
    for (const r of [...this.#rows, ...this.#off]) {
      const { shown } = this.#recorded.of(r.key);
      if (r.key === r.own && shown !== r.own && (taken.get(shown) ?? r) === r) this.#short.set(r.key, shown);
      const says = this.ownOf(r).shown;
      if (r.opens.textContent === says) continue;
      r.opens.replaceChildren();
      sayName(r.opens, says);
    }
  }

  /** What of it the view takes that shows the recording `info`. */
  own(info: RecordingInfo): CaptureOwn {
    this.#recorded = new Names(info);
    // The unit of one worked out here follows from those it's worked out from.
    for (const c of info.channels) {
      const row = this.row(c.name);
      if (c.kind === "analog" && row?.derive) row.el.querySelector(".unit")!.textContent = row.unit = c.unit;
    }
    this.#sayNames();
    const shown = new Set(info.channels.map((c) => c.name));
    const rows = this.#rows.filter((r) => shown.has(r.key));
    const g = document.createElement("canvas").getContext("2d")!;
    g.font = `600 13px ${getComputedStyle(document.documentElement).getPropertyValue("--font-figures") || "monospace"}`;
    const longest = Math.ceil(Math.max(0, ...rows.map((r) => g.measureText(r.opens.textContent!).width)));
    const wide = Math.min(OWN.most, Math.max(OWN.least, longest));
    for (const r of rows) r.el.style.setProperty("--own", `${wide}px`);
    return { rows: new Map(rows.map((r) => [r.key, r.el])), heads: new Map(this.#heads.map((h) => [h.name, h.el])), all: this.#all, under: this.#under, wider: wide - OWN.least, rename: (name) => this.#rename(name), mets: new Map(this.#mets), met: (group, met) => this.#meet(group, met) };
  }

  /** Has the reader type another name for channel `key`. */
  #rename(key: string): void {
    const name = this.row(key)?.name;
    name?.scrollIntoView({ block: "nearest" });
    name?.focus();
    name?.select();
  }

  /** In the order of `keys`, a merge's under their recordings. One worked out here that they don't
   * have goes with the channel it's from. */
  order(keys: readonly string[]): void {
    const at = new Map(keys.map((key, i) => [key, i]));
    const place = (r: Row | undefined): number => (r && (at.get(r.key) ?? (r.derive ? place(this.row(operands(r.derive)[0])) : undefined))) ?? keys.length;
    this.#rows = [...this.#rows].sort((a, b) => a.input - b.input || place(a) - place(b));
  }

  /** How many edges channel `key` has. */
  edges(key: string, n: number): void {
    this.#edges.set(key, n);
    const row = this.row(key);
    if (row) this.#say(row);
  }

  /** The times' fields from the view's shapes. */
  fill(shape: Record<string, ChannelShape>, tb: Ratio): void {
    for (const r of this.#rows) {
      const s = shape[r.key];
      if (!s || !r.times) continue;
      r.times.offset.value = s.offset === 0 ? "" : timeOf(s.offset, tb);
      r.times.from.value = s.keep ? timeOf(s.keep.from, tb) : "";
      r.times.to.value = s.keep ? timeOf(s.keep.to, tb) : "";
      const moved = s.offset === 0 ? undefined : movedSaid(s.offset, tb);
      if (moved === this.#moved.get(r.key)) continue;
      if (moved === undefined) this.#moved.delete(r.key);
      else this.#moved.set(r.key, moved);
      this.#say(r);
    }
  }

  /** The fields of the heads that `aligns` names, from the view's alignments. */
  fillAligns(aligns: Record<string, number>, tb: Ratio): void {
    for (const h of this.#heads) if (h.name in aligns) aligned(h.align, aligns[h.name] === 0 ? "" : timeOf(aligns[h.name], tb));
  }

  /** What the heads say of the recordings that are held, and how each is stretched. */
  fillClocks(clocks: Readonly<Record<string, GroupClock>>): void {
    this.#clocks = clocks;
    for (const { name, hold, held } of this.#heads) {
      const clock = clocks[name];
      const drift = clock ? driftText(clock.stretch) : "";
      hold.setAttribute("aria-pressed", String(clock !== undefined));
      hold.setAttribute("aria-label", holdLabel(name, drift));
      hold.classList.toggle("off", drift !== "");
      hold.title = clock ? tr("Let go: both clocks run alike again") : tr("Hold it here. Dragged somewhere else after that, it stretches, as a clock that runs apart needs");
      held.textContent = clock ? drift || tr("Held here") : tr("Hold it here");
    }
  }

  /** Those of `saved` whose recordings are still here, in ticks of `tb`. */
  clocks({ clocks, timebase }: Pick<Fields, "clocks" | "timebase">, tb: Ratio): Record<string, GroupClock> {
    const here = this.#heads.flatMap(({ name }) => (clocks[name] ? [[name, clocks[name]] as const] : []));
    return Object.fromEntries(here.map(([name, c]) => [name, { ...c, pins: c.pins.map((t) => rescale(t, timebase ?? tb, tb)) }]));
  }

  /** The edges that met in `saved`, of recordings and channels still here, in ticks of `tb`. */
  fillMets({ mets, timebase }: Pick<Fields, "mets" | "timebase">, tb: Ratio): void {
    const edge = (e: EdgeOf): EdgeOf => ({ ...e, tick: rescale(e.tick, timebase ?? tb, tb) });
    for (const [name, { moved, onto }] of mets) {
      if (this.#heads.some((h) => h.name === name) && this.row(moved.channel) && this.row(onto.channel)) this.#meet(name, { moved: edge(moved), onto: edge(onto) });
    }
  }

  #meet(name: string, met: Met | null): void {
    if (met) this.#mets.set(name, met);
    else this.#mets.delete(name);
    this.#sayMets();
  }

  #sayMets(): void {
    for (const { name, met: el } of this.#heads) {
      const met = this.#mets.get(name);
      const called = (e: EdgeOf) => {
        const { shown, whole } = this.called(e.channel);
        return make("b", "", { textContent: shown, title: whole === shown ? "" : whole });
      };
      const parts = met ? trParts("{label} on {name}") : [];
      el.replaceChildren(...parts.flatMap((part) => ("text" in part ? part.text : [part.name === "label" ? met!.moved : met!.onto].flatMap((e) => [called(e), ` ${wayOf(e)}`]))));
    }
  }

  /** What `row`'s times say, or null where one reads as none: that one is marked. */
  shapeOf(times: Times, tb: Ratio): ChannelShape | null {
    const [offset, from, to] = timesOf(times).map((f) => read(f, tb));
    if ([offset, from, to].some(Number.isNaN)) return null;
    return { offset: offset ?? 0, keep: from === null && to === null ? null : { from: from ?? -Infinity, to: to ?? Infinity } };
  }

  /** Times go as times with a unit: a tick count means another time on another axis. */
  fields(tb: Ratio | null): Fields {
    const time = (f: HTMLInputElement) => {
      const t = tb && ticksOf(plain(f), tb);
      return t === null || Number.isNaN(t) || !tb ? f.value : timeOf(t, tb);
    };
    return {
      rows: new Map(this.#rows.map((r) => [r.key, { take: r.take.checked, name: r.name.value, unit: r.typedUnit?.value ?? "", times: r.times ? timesOf(r.times).map(time) : [] }])),
      aligns: new Map(this.#heads.map((h) => [h.name, time(h.align)])),
      clocks: this.#clocks,
      mets: new Map(this.#mets),
      timebase: tb,
    };
  }

  restore(saved: Pick<Fields, "rows" | "aligns">): void {
    for (const r of this.#rows) {
      const f = saved.rows.get(r.key);
      if (!f) continue;
      r.take.checked = f.take;
      r.name.value = r.name.title = f.name;
      if (r.typedUnit) r.typedUnit.value = f.unit;
      if (r.times) for (const [i, el] of timesOf(r.times).entries()) el.value = f.times[i] ?? "";
    }
    for (const h of this.#heads) aligned(h.align, saved.aligns.get(h.name) ?? "");
    this.#sayNames();
    this.#sayMets();
    this.#count();
  }

  /** The names typed, by the view's. */
  names(): Record<string, string> {
    return Object.fromEntries(this.#rows.flatMap((r) => (r.name.value.trim() ? [[r.key, r.name.value.trim()]] : [])));
  }

  /** The units typed that aren't the channels' own, by `name` of each row. */
  units(rows: readonly Row[], name: (r: Row) => string): [string, string][] {
    return rows.flatMap((r): [string, string][] => {
      const typed = r.typedUnit?.value.trim();
      return typed && typed !== (r.unit ?? "") ? [[name(r), typed]] : [];
    });
  }

  set inert(is: boolean) {
    for (const el of [...this.#rows.map((r) => r.el), ...this.#heads.map((h) => h.el), this.#all]) el.inert = is;
  }

  /** How many are taken, over the rows, and which. */
  #count(): void {
    const n = this.taken.length;
    this.#every.checked = n === this.#rows.length && n > 0;
    this.#every.indeterminate = n > 0 && n < this.#rows.length;
    this.#kept.textContent = this.kept;
    for (const r of this.#rows) r.el.classList.toggle("off", !r.take.checked);
  }

  /** How far `r` is moved, else how many edges it has. */
  #say(r: Row): void {
    const [n, moved] = [this.#edges.get(r.key), this.#moved.get(r.key)];
    r.says.classList.toggle("moved", moved !== undefined);
    r.says.textContent = moved ?? (n === undefined ? "" : edgesSaid(n));
    r.says.title = n === undefined ? "" : trN(n, "{n} edge", "{n} edges", { n: count(n) });
  }

  #row(c: Taken, derive: Derive | null): Row {
    const el = make("div", "take-row");
    el.dataset.source = c.key;
    el.classList.toggle("analog", c.analog);
    const take = make("input", "take", { type: "checkbox", checked: true });
    take.setAttribute("aria-label", tr("Take {name}", { name: c.key }));
    const opens = make("button", "own", { type: "button", title: tr("{name}: move it, or keep part of it", { name: c.own }) });
    opens.setAttribute("aria-label", c.own);
    sayName(opens, c.own);
    if (derive) opens.title = tr("{name}: what it's worked out from", { name: c.own });
    opens.setAttribute("aria-haspopup", "dialog");
    opens.setAttribute("aria-expanded", "false");
    const name = field("name", tr("Name for {name}", { name: c.key }), c.key === c.own ? tr("name") : c.key);
    const typedUnit = c.analog && !derive ? field("unit", tr("Unit for {name}", { name: c.key }), tr("unit")) : null;
    if (typedUnit) typedUnit.value = c.unit ?? "";
    const says = make("span", "says");
    const row: Row = { ...c, el, take, opens, name, typedUnit, says, times: derive ? null : this.#times(c.key), derive };
    const box = make("label", "tick-box");
    box.append(take);
    el.append(box, opens, name, ...(typedUnit ? [typedUnit] : c.analog ? [make("span", "unit", { textContent: c.unit ?? "" })] : []), says);
    take.addEventListener("change", () => this.#took());
    el.addEventListener("change", () => this.#host.changed());
    opens.addEventListener("click", () => this.#host.open(row));
    name.addEventListener("input", () => {
      name.title = name.value;
      // Naming a channel takes it.
      if (!take.checked && name.value.trim() !== "") {
        take.checked = true;
        this.#took();
      }
      this.#sayNames();
      this.#sayMets();
      this.#host.named();
    });
    for (const f of [name, typedUnit]) f?.addEventListener("keydown", (e) => {
      if (e.key !== "Enter" || e.isComposing) return;
      e.preventDefault();
      const next = this.#rows[this.#rows.indexOf(row) + 1]?.name;
      next?.focus();
      next?.select();
    });
    for (const f of row.times ? timesOf(row.times) : []) f.addEventListener("change", () => this.#host.shaped(row));
    return row;
  }

  #times(key: string): Times {
    const el = make("div", "times");
    const [offset, from, to] = [field("offset", tr("Move {name} by", { name: key }), "0"), field("from", tr("Keep {name} from", { name: key }), tr("its start")), field("to", tr("Keep {name} to", { name: key }), tr("its end"))];
    for (const [i, f] of [offset, from, to].entries()) {
      const label = make("label", "");
      label.append(make("span", "", { textContent: [tr("Moved by"), tr("Keep from"), tr("Keep to")][i] }), f);
      el.append(label);
    }
    return { el, offset, from, to };
  }

  #head(name: string, k: number): Head {
    const el = make("div", "take-head");
    const fold = make("button", "fold", { type: "button", title: name });
    fold.setAttribute("aria-label", foldLabel(name));
    fold.setAttribute("aria-expanded", String(!this.folded.has(name)));
    fold.append(icon("right"), make("b", "", { textContent: name }));
    fold.addEventListener("click", () => {
      if (!this.folded.delete(name)) this.folded.add(name);
      fold.setAttribute("aria-expanded", String(!this.folded.has(name)));
      this.#host.folded(this.folded);
    });
    const remove = closeButton(() => this.#host.remove(k));
    Object.assign(remove, { title: tr("Take it out"), ariaLabel: removeLabel(name) });
    const who = make("div", "who");
    who.append(fold, remove);
    // On the band that drags it, whose press goes through the mark.
    const align = field("align", alignLabel(name), "0");
    align.title = tr("Drag the band, or type how far to move it");
    aligned(align, "");
    const by = make("label", "by");
    by.append(icon("move"), align);
    const hold = make("button", "hold", { type: "button" });
    const held = make("span", "");
    hold.append(icon("pin"), held);
    hold.addEventListener("click", () => this.#host.hold(name));
    const pill = make("div", "pill");
    pill.append(by, hold);
    const met = make("div", "met");
    el.append(who, pill, met);
    const head: Head = { name, el, align, hold, held, met };
    align.addEventListener("change", () => this.#host.aligned(head));
    return head;
  }
}

/** The least room for an alignment, in figures, so the band's own holds its place as one is dragged. */
const ALIGN_CH = 14;

function aligned(f: HTMLInputElement, value: string): void {
  f.value = /^\d/.test(value) ? `+${value}` : value;
  f.style.width = `${Math.max(ALIGN_CH, f.value.length)}ch`;
}

/** What field `f` says, without the + an alignment is shown with. */
const plain = (f: HTMLInputElement) => f.value.trim().replace(/^\+/, "");

/** The ticks field `f` says, null for an empty one, NaN for one that says none, which is marked. */
export function read(f: HTMLInputElement, tb: Ratio): number | null {
  const ticks = ticksOf(plain(f), tb);
  f.setAttribute("aria-invalid", String(Number.isNaN(ticks)));
  return ticks;
}
