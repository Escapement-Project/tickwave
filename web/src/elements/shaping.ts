// A view's shaping editor, while it shapes its recording as the convert flow does: each row's
// grip moves its channel in time or among the rows, a group's grip on its head band moves the
// group, and handles at a channel's data's ends trim it. It holds the shape, the alignments and
// the controls; the view gives it the plot and the recording.

import { parseChannels } from "../attributes.ts";
import { browserKey } from "../keys.ts";
import { isMergePreview } from "../merge-preview.ts";
import { formatInterval } from "../readouts.ts";
import type { Plot } from "../render/plot.ts";
import { lowerBound } from "../search.ts";
import { alignedBy, endMoved, gripLabel, heldKeep, keyStep, landed, metSaid, movedBy, movedWith, nearestEdge, onSourceTicks, sharedEdge, type EdgeOf, type Met, type Near, type Span } from "../shape-rules.ts";
import { placing, ShapedSource } from "../shaped-source.ts";
import { channelStart, mapOf, readingStep, rebased, type Channel, type Edges, type Ratio } from "../source.ts";
import { ALIKE, alike, driftText, placeOf, stretched, tickAt, type Lie } from "../two-clocks.ts";
import { indexAnnotations, type Annotation, type Resolved } from "../annotations.ts";
import type { Loaded } from "./base.ts";
import type { Shape } from "../decode/protocol.ts";
import { tr } from "../tr.ts";

/** A channel's grip's width, in the names column. */
export const GRIP_PX = 14;
/** How near another row's edge a grip, a trim or a cursor snaps onto it, in CSS pixels. */
export const SNAP_PX = 6;
/** How far the pointer goes from where it took hold of a grip before that's a drag of it. */
const SETS_OFF_PX = 4;
/** How near another recording's edge a recording let go of lands on it, in CSS pixels. */
export const RELEASE_SNAP_PX = 24;
/** How near the plot's edge a recording dragged scrolls the window that way, in CSS pixels. */
const EDGE_PX = 8;

/** Of a drag that catches on nothing. */
const FREE = { further: 0, met: null } as const;

/** A channel's shape in the convert flow: the ticks it is moved by, and the part of its own data kept. */
export interface ChannelShape {
  readonly offset: number;
  readonly keep: { readonly from: number; readonly to: number } | null;
}

/** Channels that move together, under a head row with the group's name: one input of a merge. */
export interface ChannelGroup {
  readonly name: string;
  /** By channel name. */
  readonly channels: readonly string[];
}

/** A group whose clock doesn't run as the others do: held at one place and stretched about it. */
export interface GroupClock {
  /** How many times as long its ticks are. */
  readonly stretch: Ratio;
  /** Where it's held, and where it was moved to since, in its ticks as they were recorded. */
  readonly pins: readonly number[];
}

type Keep = Span;

/** A row's edges in hand, from `start` on, where the plot draws them. */
interface EdgesShown {
  readonly index: number;
  readonly channel: Channel;
  readonly start: number;
  readonly data: Edges;
}

const ticksOf = (rows: readonly EdgesShown[]) => rows.map((r) => r.data.ticks);

/** How the channels stood as an end of all that is kept (trim-ends.ts) was taken hold of: where it was,
 * and what each one kept. */
export interface Stood {
  readonly edge: number;
  readonly keeps: ReadonlyMap<number, Keep | null>;
}

/** What the editor needs of the view it shapes. */
export interface ShapingHost {
  readonly plot: Plot;
  /** The plot's box, which holds the grips and trim handles. */
  readonly plotBox: HTMLElement;
  readonly root: ShadowRoot;
  /** The recording as the view draws it, and giving it another: the editor moves it while it
   * shapes. */
  loaded(): Loaded | null;
  /** The same, while it is the recording the attributes name. */
  current(): Loaded | null;
  setLoaded(l: Loaded): void;
  hideProbe(): void;
  /** A pointer event's place in the plot's box. */
  local(e: PointerEvent): { x: number; y: number };
  /** The tick at `x`, or the nearest edge of row `row` within a few pixels of it. */
  snapped(x: number, row: number): number;
  /** Lays the view out again. */
  layout(): void;
  /** Moves the window by `ticks`, at once, held to the recording. */
  pan(ticks: number): void;
  /** The element's `channels` attribute. */
  channels(): string | null;
  /** Moves the row of channel `channel`, with what it belongs to, to the plot's `y` or by places
   * among the others, by rewriting `channels`: `ordered` hears of one that moved. */
  reorder(channel: number, to: { readonly y: number } | { readonly by: number }): void;
  /** The shape has settled, as a grip or a trim handle is let go or its key released, or a shape or
   * an alignment is set: what reads the recording shaped (`shaped`) may read it again. Never during
   * a drag. */
  shapeSettled(): void;
  /** Group `group` was let go with an edge of its on another's, or those two lie on each other no more. */
  met(group: string, met: Met | null): void;
  emit(name: string, detail: unknown): void;
  fail(e: unknown): void;
}

/** The channels an annotation is on, none for every one, and the one it measures. */
interface On {
  readonly channels: readonly string[];
  readonly measure: string | undefined;
}

/** What the annotations `list` are on, each once, and the place among those of each one's. */
interface Pairings {
  readonly list: readonly Annotation[];
  readonly ons: readonly On[];
  readonly at: readonly number[];
}

function pairingsOf(list: readonly Annotation[]): Pairings {
  const [ons, known]: [On[], Map<string, number>] = [[], new Map()];
  const at = list.map((a) => {
    const on = { channels: a.channels ?? a.of ?? [], measure: a.measure?.channel };
    const key = `${on.measure ?? ""}\n${on.channels.join("\n")}`;
    let k = known.get(key);
    if (k === undefined) known.set(key, (k = ons.push(on) - 1));
    return k;
  });
  return { list, ons, at };
}

export class ShapingEditor {
  readonly #host: ShapingHost;
  /** The recording as loaded, which `wrap` moves by its offsets while the view shapes it. */
  #asLoaded: Loaded | null = null;
  #on = false;
  #shaped: ShapedSource | null = null;
  /** Each channel's kept span, by channel index, in its own ticks; absent: all of it. */
  #keep = new Map<number, Keep>();
  /** The channel whose own trim handles show, null for none; undefined where every one's do. */
  #cut: number | null | undefined = undefined;
  /** The trim made last, by a handle, at an end of all that is kept or to a stretch, with what each
   * channel it trimmed kept before; null once a channel has moved, the shape was set or a mark placed
   * since. */
  #last: { readonly by: "start" | "end" | "first" | "last" | "stretch"; readonly was: ReadonlyMap<number, Keep | null> } | null = null;
  /** The end of all that is kept that a key moved last, and how the channels stood before its run. */
  #ran: { readonly by: "first" | "last"; readonly stood: Stood } | null = null;
  /** A shape asked for before the recording arrived, applied once it has. */
  #pendingShape: Record<string, ChannelShape> | null = null;
  #groups: readonly ChannelGroup[] = [];
  /** Each grouped channel's group, by channel index. */
  #groupOf = new Map<number, string>();
  /** Each group's alignment in ticks, positive later; absent: 0. Every channel of the group moves
   * by it, on top of its own offset. */
  #aligns = new Map<string, number>();
  /** The groups that are held, and how each is stretched, on top of `#aligns`. */
  #clocks = new Map<string, GroupClock>();
  /** Alignments asked for before the recording arrived, applied once it has. */
  #pendingAligns: Record<string, number> | null = null;
  #pendingClocks: Record<string, GroupClock | null> | null = null;
  /** By group, the edges that met as it was let go, and how far apart its stretch's rounding left them. */
  readonly #mets = new Map<string, { readonly met: Met; readonly apart: number }>();
  #pendingMets: ReadonlyMap<string, Met> | null = null;
  /** One a group while the view shapes: a drag sideways moves the whole group. */
  #heads = new Map<string, HTMLElement>();
  /** A line down the rows at each place a group is held or was stretched to. */
  readonly #pins = new Map<string, HTMLElement>();
  /** By channel index, so a channel's grip follows its row when the rows change order. */
  #grips = new Map<number, HTMLElement>();
  /** Two a channel: where its kept span starts and ends. */
  #trims = new Map<number, [HTMLElement, HTMLElement]>();
  /** The one of them held or with the focus, and what is said beside it: what its channel keeps. */
  #trimming: HTMLElement | null = null;
  readonly #keeps = Object.assign(document.createElement("div"), { className: "align-says" });
  #taken: ReadonlySet<string> | null = null;
  /** Of the annotations as loaded, so that a drag looks none of them up again. */
  #pairings: Pairings | null = null;
  /** While a key that changes the shape is held: what stops listening for its release. */
  #held: AbortController | null = null;

  constructor(host: ShapingHost) {
    this.#host = host;
    this.#keeps.setAttribute("aria-hidden", "true");
  }

  /** Whether the view shapes its recording. */
  get on(): boolean {
    return this.#on;
  }

  /** Each channel moved or trimmed while the view shapes, by its name in the recording: its move,
   * its group's alignment and a derived channel's operand's move included, and its kept span, which
   * a derived channel has none of, as it has the samples its operands keep. None while the view
   * doesn't shape. */
  get shaped(): Shape {
    const s = this.#shaped;
    const channels = this.#asLoaded?.info.channels;
    if (!this.#on || !s || !channels) return [];
    return channels.flatMap(({ name }, i) => {
      const derived = channels[i].kind === "analog" && channels[i].derived !== undefined;
      const [by, k] = [s.offsets[i], derived ? undefined : this.#keep.get(i)];
      return by === 0 && !k ? [] : [{ channel: name, by, keep: k ? ([k.from, k.to] as const) : null }];
    });
  }

  /** Puts back what the channels trimmed last kept before. False where no trim was just made. */
  takeBack(): boolean {
    const last = this.#last;
    if (!last) return false;
    this.#last = null;
    for (const [i, was] of last.was) this.#setKeep(i, was);
    this.#trimmedNow(last.by === "start" || last.by === "end" ? [...last.was.keys()][0] : null);
    this.settled();
    return true;
  }

  /** Whether the trim just made is that of every channel to a stretch. */
  get toStretch(): boolean {
    return this.#on && this.#last?.by === "stretch";
  }

  /** Has every channel keep what of it is drawn in [start, end) alone. */
  trimTo(start: number, end: number): void {
    const [l, s] = [this.#asLoaded, this.#shaped];
    if (!this.#on || !l || !s) return;
    const own = this.#owned;
    this.#last = { by: "stretch", was: new Map(own.map((i) => [i, this.#keep.get(i) ?? null])) };
    for (const i of own) this.#setKeep(i, this.#offAxis(i, { from: start, to: end }));
    this.#trimmedNow(null);
    this.settled();
  }

  /** Has the trim handles of channel `cut` show alone, of none for null, or of every one. */
  set cut(cut: number | null | undefined) {
    if (cut === this.#cut) return;
    this.#cut = cut;
    this.place();
  }

  /** What the channels in `of` keep on the axis, from the first of it to the last, and all they
   * have; null for none. */
  span(of: ReadonlySet<string>): { readonly kept: Span; readonly all: Span } | null {
    const [l, s] = [this.#asLoaded, this.#shaped];
    if (!l || !s) return null;
    const own = this.#owned.filter((i) => of.has(l.info.channels[i].name));
    if (own.length === 0) return null;
    const about = (spans: readonly Span[]) => ({ from: Math.min(...spans.map((s) => s.from)), to: Math.max(...spans.map((s) => s.to)) });
    return { kept: about(own.map((i) => this.#keptOn(i))), all: about(own.map((i) => this.#onAxis(i, this.#data(i)))) };
  }

  /** How the channels stand, `edge` the end of what `span` gives to move from. In a run of keys, how
   * they stood at its start. */
  stood(side: "first" | "last", edge: number, run: boolean): Stood {
    if (run && this.#ran?.by === side && this.#last?.by === side) return this.#ran.stood;
    const stood = { edge, keeps: new Map(this.#owned.map((i) => [i, this.#keep.get(i) ?? null])) };
    this.#ran = run ? { by: side, stood } : null;
    return stood;
  }

  /** Puts an end of all that is kept at `to` from how the channels `stood`, those that aren't taken
   * with the others (`endMoved`). */
  trimEnd(side: "first" | "last", to: number, { edge, keeps }: Stood): void {
    const s = this.#shaped;
    if (!this.#on || !s) return;
    for (const [i, was] of keeps) {
      const k = endMoved(side === "first" ? "start" : "end", this.#onAxis(i, was ?? this.#data(i)), edge, to);
      this.#setKeep(i, this.#offAxis(i, k));
    }
    const same = [...keeps].every(([i, was]) => was?.from === this.#keep.get(i)?.from && was?.to === this.#keep.get(i)?.to);
    this.#last = same ? null : { by: side, was: keeps };
    this.#trimmedNow(null);
  }

  /** What the channels do is let go: they are measured by what they keep now. */
  settled(): void {
    const [l, s] = [this.#asLoaded, this.#shaped];
    if (this.#on && l && s?.keep(l.info.channels.map((_, i) => this.#keep.get(i) ?? null))) this.#host.setLoaded({ ...this.#host.loaded()!, info: s.shapedInfo });
    this.#host.shapeSettled();
  }

  /** The channels that lie by themselves. */
  get #owned(): number[] {
    return [...(this.#asLoaded?.info.channels.keys() ?? [])].filter((i) => this.#leader(i) === null);
  }

  #data(i: number): Span {
    const c = this.#asLoaded!.info.channels[i];
    return { from: channelStart(c), to: c.end };
  }

  /** A span of channel `i`'s own ticks where the plot draws it. */
  #onAxis(i: number, { from, to }: Span): Span {
    const { place } = this.#placing(i);
    return { from: place(from), to: place(to) };
  }

  /** The span of channel `i`'s own ticks that the plot draws there. */
  #offAxis(i: number, { from, to }: Span): Span {
    const { tick } = this.#placing(i);
    return { from: tick(from), to: tick(to) };
  }

  #placing(i: number) {
    return placing(this.#asLoaded!.info.channels[i], this.#shaped?.lie(i) ?? { align: 0, stretch: ALIKE });
  }

  #keptOn(i: number): Span {
    return this.#onAxis(i, this.#keep.get(i) ?? this.#data(i));
  }

  #trimmedNow(channel: number | null): void {
    this.placeTrims();
    this.#shapeChanged("trim", channel);
  }

  /** The marks changed: what comes next to clear is theirs. */
  forgetTrim(): void {
    this.#last = null;
  }

  /** The view's `shape`. */
  get shape(): Record<string, ChannelShape> {
    const l = this.#asLoaded;
    if (!l) return {};
    return Object.fromEntries(l.info.channels.map((c, i) => [c.name, { offset: this.#own(i), keep: this.#keep.get(i) ?? null }]));
  }

  set shape(v: Record<string, ChannelShape>) {
    const l = this.#asLoaded;
    if (!l || !this.#shaped || !this.#host.current()) {
      this.#pendingShape = { ...this.#pendingShape, ...v };
      return;
    }
    this.#last = null;
    for (const [name, s] of Object.entries(v)) {
      const i = l.info.channels.findIndex((c) => c.name === name);
      if (i < 0) throw new RangeError(`no channel ${name}`);
      this.#moveChannel(i, s.offset);
      this.#setKeep(i, s.keep);
    }
    this.place();
    this.settled();
  }

  /** The view's `groups`. */
  get groups(): readonly ChannelGroup[] {
    return this.#groups;
  }

  set groups(v: readonly ChannelGroup[]) {
    this.#groups = v.map((g) => ({ name: g.name, channels: [...g.channels] }));
    this.#regroup();
    this.#host.layout();
  }

  /** The view's `aligns`. */
  get aligns(): Record<string, number> {
    return Object.fromEntries(this.#groups.map((g) => [g.name, this.#aligns.get(g.name) ?? 0]));
  }

  set aligns(v: Record<string, number>) {
    if (!this.#asLoaded || !this.#shaped || !this.#host.current()) {
      this.#pendingAligns = { ...this.#pendingAligns, ...v };
      return;
    }
    for (const [name, ticks] of Object.entries(v)) {
      this.#known(name);
      this.#moveGroup(name, ticks);
    }
    this.place();
    this.settled();
  }

  /** The view's `clocks`. */
  get clocks(): Record<string, GroupClock> {
    return Object.fromEntries(this.#clocks);
  }

  set clocks(v: Record<string, GroupClock | null>) {
    if (!this.#asLoaded || !this.#shaped || !this.#host.current()) {
      this.#pendingClocks = { ...this.#pendingClocks, ...v };
      return;
    }
    for (const [name, clock] of Object.entries(v)) {
      this.#stretches(name);
      const lie = this.#lie(name);
      const pin = this.#clocks.get(name)?.pins[0];
      if (clock) this.#hold(name, clock.pins, { ...lie, stretch: clock.stretch });
      else if (pin !== undefined) this.#hold(name, [], alike(lie, pin));
    }
    this.#clocked();
  }

  /** The edges that met in this recording as it was shaped before. */
  set mets(v: ReadonlyMap<string, Met>) {
    if (!this.#asLoaded || !this.#shaped || !this.#host.current()) {
      this.#pendingMets = v;
      return;
    }
    this.#mets.clear();
    for (const [group, met] of v) this.#mets.set(group, { met, apart: this.#apart(met) });
  }

  /** How far apart the edges of `met` lie. */
  #apart({ moved, onto }: Met): number {
    const at = ({ channel, tick }: EdgeOf) => this.#placing(this.#asLoaded!.info.channels.findIndex((c) => c.name === channel)).place(tick);
    return at(moved) - at(onto);
  }

  /** Group `group` is let go where `met`. */
  #letGo(group: string, met: Met | null): void {
    if (!met) return;
    this.#mets.set(group, { met, apart: this.#apart(met) });
    this.#host.met(group, met);
  }

  /** The view's `hold`. */
  hold(name: string): void {
    this.#stretches(name);
    if (!this.#shaped) return;
    const lie = this.#lie(name);
    const pin = this.#clocks.get(name)?.pins[0];
    if (pin !== undefined) this.#hold(name, [], alike(lie, pin));
    else {
      const { start, end } = this.#host.plot.view;
      const [mine, others] = this.#edges(this.#members(name));
      const at = sharedEdge(ticksOf(mine), ticksOf(others), { from: start, to: end }) ?? Math.round((start + end) / 2);
      this.#hold(name, [tickAt(lie, at)], lie);
    }
    this.#clocked();
    this.#shapeChanged("align", name);
  }

  /** Throws where group `name` can't be stretched. A decoder reads channels moved, not stretched, and a
   * merge's preview has none. */
  #stretches(name: string): void {
    this.#known(name);
    if (!this.#asLoaded || !isMergePreview(this.#asLoaded.src)) throw new Error("only a merge's preview can be stretched");
  }

  #known(name: string): void {
    if (!this.#groups.some((g) => g.name === name)) throw new RangeError(`no group ${name}`);
  }

  #clocked(): void {
    this.place();
    this.settled();
  }

  /** Where the groups held are, on the axis. */
  get pinned(): number[] {
    return this.#on ? [...this.#clocks].flatMap(([name, c]) => c.pins.map((t) => placeOf(this.#lie(name), t))) : [];
  }

  #members(name: string): Set<number> {
    return new Set([...this.#groupOf].flatMap(([i, g]) => (g === name ? [i] : [])));
  }

  /** Where group `name` lies, without its channels' own offsets. */
  #lie(name: string): Lie {
    return { align: this.#aligns.get(name) ?? 0, stretch: this.#clocks.get(name)?.stretch ?? ALIKE };
  }

  /** Has group `name` lie at `lie`, held at `pins`; none lets it go. */
  #hold(name: string, pins: readonly number[], lie: Lie): void {
    this.#layGroup(name, lie);
    if (pins.length > 0) this.#clocks.set(name, { stretch: lie.stretch, pins });
    else this.#clocks.delete(name);
  }

  /** Each channel's group from `groups`, by channel index, for the recording shown. */
  #regroup(): void {
    const l = this.#asLoaded;
    this.#groupOf.clear();
    if (l) {
      for (const g of this.#groups) {
        for (const name of g.channels) {
          const i = l.info.channels.findIndex((c) => c.name === name);
          if (i < 0) this.#host.fail(new Error(`group ${g.name}: no channel ${name}`));
          else this.#groupOf.set(i, g.name);
        }
      }
    }
    this.#host.plot.groups = new Map(this.#groupOf);
    for (const by of [this.#aligns, this.#clocks]) for (const name of by.keys()) if (!this.#groups.some((g) => g.name === name)) by.delete(name);
  }

  /** The recording as loaded takes `annotations`: they come back as the view draws them. */
  annotate(annotations: Resolved): Resolved {
    if (this.#asLoaded) this.#asLoaded = { ...this.#asLoaded, annotations };
    return this.#moved(annotations);
  }

  /** The channels that the page takes, null for every one: what is on others too goes by these. */
  set taken(names: ReadonlySet<string> | null) {
    const was = this.#taken;
    if (names === was || (names && was && names.size === was.size && [...names].every((n) => was.has(n)))) return;
    this.#taken = names;
    const drawn = this.#host.loaded()?.annotations;
    this.#moveNotes();
    if (this.#host.loaded()?.annotations !== drawn) this.settled();
  }

  /** The ticks an annotation on `channels` that measures `measure` is drawn moved by. */
  movedBy(channels: readonly string[], measure?: string): number {
    return this.#goes({ channels, measure }).lie.align;
  }

  /** Where an annotation lies, and the channel it goes by, as the merge of the channels taken has it:
   * with the group they are of, and by their own moves where those are alike. One on none of those
   * taken goes as if they were. */
  #goes({ channels, measure }: On): { readonly lie: Lie; readonly by: number } {
    const every = this.#asLoaded?.info.channels ?? [];
    const those = [...every.keys()].filter((i) => channels.length === 0 || channels.includes(every[i].name) || every[i].name === measure);
    const taken = those.filter((i) => this.#taken?.has(every[i].name) ?? true);
    const on = taken.length > 0 ? taken : those;
    const by = on.find((i) => every[i].name === measure) ?? on[0] ?? 0;
    const go = (move: (i: number) => number) => movedWith([], measure, new Map(on.map((i) => [every[i].name, move(i)])));
    const group = this.#groupOf.get(by);
    if (group === undefined || on.some((i) => this.#groupOf.get(i) !== group)) return { lie: { align: go((i) => this.#shaped?.offsets[i] ?? 0), stretch: ALIKE }, by };
    const lie = this.#lie(group);
    return { lie: { ...lie, align: lie.align + go((i) => this.#own(i)) }, by };
  }

  /** `annotations` as the view draws them while it shapes. */
  #moved(annotations: Resolved): Resolved {
    if (!this.#on || !this.#shaped) return annotations;
    if (this.#pairings?.list !== annotations.list) this.#pairings = pairingsOf(annotations.list);
    const { ons, at } = this.#pairings;
    const { channels } = this.#asLoaded!.info;
    const places = ons.map((on) => {
      const { lie, by } = this.#goes(on);
      return placing(channels[by], lie);
    });
    if (places.every((p) => p.still)) return annotations;
    const list = annotations.list.map((a, i) => {
      const { still, place } = places[at[i]];
      return still ? a : { ...a, start: place(a.start), end: a.end === null ? null : place(a.end) };
    });
    const r = annotations;
    return indexAnnotations(list, r.errors, r.partial, r.declared, r.notes, r.decode);
  }

  /** The annotations go where their channels lie by now. */
  #moveNotes(): void {
    const [raw, l] = [this.#asLoaded?.annotations, this.#host.loaded()];
    if (raw && l) this.#host.setLoaded({ ...l, annotations: this.#moved(raw) });
  }

  /** `l`, moved by its offsets while the view shapes it. Another recording starts unmoved. */
  wrap(l: Loaded): Loaded {
    const fresh = this.#asLoaded?.source !== l.source;
    if (fresh) {
      this.#last = null;
      this.#shaped = null;
      this.#keep.clear();
      this.#aligns.clear();
      this.#clocks.clear();
      this.#mets.clear();
      this.#host.plot.kept.clear();
    }
    this.#asLoaded = l;
    if (fresh) this.#regroup();
    if (!this.#on) return l;
    this.#shaped ??= new ShapedSource(l.source, l.info);
    return { ...l, source: this.#shaped, info: this.#shaped.shapedInfo, annotations: this.#moved(l.annotations) };
  }

  /** Starts or stops shaping, as the view's `shaping` attribute says. */
  setShaping(on: boolean): void {
    this.#on = on;
    this.#host.plot.grip = on ? GRIP_PX : 0;
    const l = this.#asLoaded;
    if (l) {
      const shaped = this.wrap(l);
      this.#host.setLoaded(shaped);
      this.#host.plot.setRecording(shaped.source, shaped.info, this.#host.plot.tracks.map((t) => t.index));
      for (const i of l.info.channels.keys()) this.#showKeep(i);
      if (on) this.applyPending();
    }
    this.#host.layout();
    this.place();
    this.settled();
  }

  /** Channel `i`'s group's alignment. */
  #alignOf(i: number): number {
    const g = this.#groupOf.get(i);
    return g === undefined ? 0 : (this.#aligns.get(g) ?? 0);
  }

  /** Channel `i`'s own offset, without its group's alignment. */
  #own(i: number): number {
    return (this.#shaped?.offsets[i] ?? 0) - this.#alignOf(i);
  }

  /** The channel that channel `i` moves and is trimmed with, having no grip or trim handles: the first it
   * is worked out from, of those recorded. Null for one that lies by itself, as in a merge a digital one
   * made from an analog one does. */
  #leader(i: number): number | null {
    const channels = this.#asLoaded?.info.channels ?? [];
    let at = i;
    for (const _ of channels) {
      const c = channels[at];
      const of = c?.kind === "analog" ? c.derived?.operands[0] : c?.kind === "digital" && !this.#groupOf.has(at) ? c.levels?.of : undefined;
      const next = of === undefined ? -1 : channels.findIndex((c) => c.name === of);
      if (next < 0) break;
      at = next;
    }
    return at === i ? null : at;
  }

  /** The channels that channel `i` leads. */
  #followers(i: number): number[] {
    return [...(this.#asLoaded?.info.channels.keys() ?? [])].filter((j) => this.#leader(j) === i);
  }

  /** Another recording is asked for: what waited was for the last one, and only what the page gave
   * beside it is for this one. */
  otherRecording(shape: Record<string, ChannelShape> | null, aligns: Record<string, number> | null, clocks: Record<string, GroupClock | null> | null): void {
    this.#pendingShape = shape;
    this.#pendingAligns = aligns;
    this.#pendingClocks = clocks;
    this.#pendingMets = null;
  }

  /** Alignments and shapes asked for before the recording was here to shape. */
  applyPending(): void {
    const aligns = this.#pendingAligns;
    const clocks = this.#pendingClocks;
    const shape = this.#pendingShape;
    const mets = this.#pendingMets;
    this.#pendingAligns = null;
    this.#pendingClocks = null;
    this.#pendingShape = null;
    this.#pendingMets = null;
    try {
      if (aligns) this.aligns = aligns;
      if (clocks) this.clocks = clocks;
      if (shape) this.shape = shape;
      if (mets) this.mets = mets;
    } catch (e) {
      this.#host.fail(e);
    }
  }

  /** Moves channel `i`, and the channels it leads, by `by` ticks more, wherever they are, each
   * tick `stretch` as long as it was recorded. */
  #shift(i: number, by: number, stretch = this.#shaped?.lie(i).stretch ?? ALIKE): void {
    const s = this.#shaped;
    const l = this.#host.loaded();
    if (!s || !l) return;
    const { stretch: was } = s.lie(i);
    if (by === 0 && was.num === stretch.num && was.den === stretch.den) return;
    for (const j of [i, ...this.#followers(i)]) {
      const from = this.#placing(j);
      s.lay(j, { align: s.lie(j).align + by, stretch });
      this.#host.setLoaded({ ...this.#host.loaded()!, info: s.shapedInfo });
      this.#host.plot.layChannel(s.shapedInfo, j, from, this.#placing(j));
      this.#showKeep(j);
    }
  }

  /** Moves channel `i` to `to` ticks of its own from where the recording has it, landed on whole
   * ticks of its source as Save rounds a move (`onSourceTicks`). */
  #moveChannel(i: number, to: number): void {
    const info = this.#asLoaded?.info;
    if (!this.#shaped || !info || !Number.isFinite(to) || this.#leader(i) !== null) return;
    this.#shift(i, onSourceTicks(Math.round(to), readingStep(info, [i])) - this.#own(i));
    this.#moveNotes();
  }

  /** Aligns group `name` at `to` ticks from where the recording has it: every channel in it moves. */
  #moveGroup(name: string, to: number): void {
    if (Number.isFinite(to)) this.#layGroup(name, { ...this.#lie(name), align: Math.round(to) });
  }

  #layGroup(name: string, { align, stretch }: Lie): void {
    if (!this.#shaped) return;
    const by = align - (this.#aligns.get(name) ?? 0);
    this.#aligns.set(name, align);
    for (const [i, g] of this.#groupOf) if (g === name && this.#leader(i) === null) this.#shift(i, by, stretch);
    this.#moveNotes();
  }

  /** Has group `name`, which lay at `from`, stretch about its pin so that its tick `at` comes to `to`:
   * or, where an edge of it then lies within `px` pixels of another group's, that edge onto that one.
   * The two edges, where it did. */
  #stretchGroup(name: string, from: Lie, at: number, to: number, px: number): Met | null {
    const [pin] = this.#clocks.get(name)!.pins;
    const channels = this.#asLoaded!.info.channels;
    const term = Math.max(...[...this.#members(name)].flatMap((i) => (channels[i].kind === "unavailable" ? [1] : Object.values(mapOf(channels[i]).m))));
    const lie = stretched(from, pin, at, to, term);
    const near = px > 0 ? this.#nearHeld(name, lie, at, px) : null;
    if (near) at = near.at;
    this.#hold(name, at === pin ? [pin] : [pin, at], near ? stretched(from, pin, near.at, near.to, term) : lie);
    return near && near.met;
  }

  /** The edge shown of group `name`, held and lying at `lie`, that is nearest another group's within
   * `px` pixels, by its own tick, and the edge it's near: the two are `met`. One nearer the pin than
   * half of the way to its tick `at` says little of how far the clock is off, and doesn't count. */
  #nearHeld(name: string, lie: Lie, at: number, px: number): { readonly at: number; readonly to: number; readonly met: Met } | null {
    const [pin] = this.#clocks.get(name)!.pins;
    const [now, plot] = [this.#lie(name), this.#host.plot];
    const [moving, others] = this.#edges(this.#members(name));
    const place = (t: number) => {
      const own = tickAt(now, t);
      return (own - pin) / (at - pin) >= 0.5 ? placeOf(lie, own) : -Infinity;
    };
    const near = nearestEdge(ticksOf(moving), ticksOf(others), place, { from: Math.ceil(plot.view.start), to: Math.floor(plot.view.end) + 1 }, px * plot.perPx);
    return near && { at: tickAt(now, near.edge), to: near.to, met: this.#met(near, moving, others) };
  }

  /** Keeps `keep` of channel `i`'s own data, within it and at least a tick long; null keeps all. */
  #setKeep(i: number, keep: Keep | null): void {
    const c = this.#asLoaded?.info.channels[i];
    if (!c || this.#leader(i) !== null) return;
    const kept = keep && heldKeep({ from: Math.round(keep.from), to: Math.round(keep.to) }, { from: channelStart(c), to: c.end });
    for (const j of [i, ...this.#followers(i)]) {
      if (kept) this.#keep.set(j, kept);
      else this.#keep.delete(j);
      this.#showKeep(j);
    }
  }

  /** Channel `i`'s kept span where the plot draws it: moved with the channel. */
  #showKeep(i: number): void {
    const k = this.#on ? this.#keep.get(i) : undefined;
    if (k) this.#host.plot.kept.set(i, this.#onAxis(i, k));
    else this.#host.plot.kept.delete(i);
    this.#host.plot.invalidate();
  }

  /** The reader moved channel `i`'s row among the others. */
  ordered(i: number): void {
    this.#shapeChanged("order", i);
  }

  /** Says the reader moved, trimmed or reordered channel `i`, trimmed them all, or aligned group
   * `group`: the whole shape, the alignments, and what changed. */
  #shapeChanged(change: "move" | "order", i: number): void;
  #shapeChanged(change: "trim", i: number | null): void;
  /** Held, let go or stretched, too. */
  #shapeChanged(change: "align", group: string): void;
  #shapeChanged(change: "move" | "trim" | "order" | "align", which: number | string | null): void {
    const l = this.#asLoaded;
    if (!l) return;
    if (change === "move" || change === "align") this.#last = null;
    // A move up or down has rewritten `channels`, which the rows take up at the next update.
    const order = parseChannels(this.#host.channels()) ?? this.#host.plot.tracks.map((t) => l.info.channels[t.index].name);
    const what = typeof which === "string" ? { group: which } : { channel: which === null ? null : l.info.channels[which].name };
    this.#host.emit("tickwave-shape", { shape: this.shape, aligns: this.aligns, clocks: this.clocks, channels: order, change, ...what });
  }

  /** The least further move that lands an edge shown of the rows `moving`, moved `by` ticks more
   * than now, on an edge shown of another row within `px` pixels, and the two that then `met`. None
   * further where no edge is that near: rows read at a scale with no edges in hand have none to snap
   * to. A capture's channels that aren't taken have none either, nor any that snap. */
  #snap(moving: ReadonlySet<number>, by: number, px = SNAP_PX): { readonly further: number; readonly met: Met | null } {
    const { start, end } = this.#host.plot.view;
    const [mine, others] = this.#edges(moving);
    // `by` and the edges are whole ticks, so an edge moved lies in the view from ceil(start) to
    // floor(end): a fractional `by` would need the view's own ends.
    const near = nearestEdge(ticksOf(mine), ticksOf(others), (t) => t + by, { from: Math.ceil(start), to: Math.floor(end) + 1 }, px * this.#host.plot.perPx);
    return near ? { further: near.to - near.edge - by, met: this.#met(near, mine, others) } : { further: 0, met: null };
  }

  /** The two edges that are `near`, as the recording has them. */
  #met(near: Near, moving: readonly EdgesShown[], others: readonly EdgesShown[]): Met {
    const edge = ({ index, channel, start, data }: EdgesShown, at: number): EdgeOf => {
      const { level, ticks } = rebased(channel, start, data, at).edges;
      return { channel: channel.name, tick: this.#placing(index).tick(at), rises: (level ^ (lowerBound(ticks, at) & 1)) === 0 };
    };
    return { moved: edge(moving[near.mine], near.edge), onto: edge(others[near.theirs], near.to) };
  }

  /** `met` in words, where two did. */
  #metSaid(met: Met | null): string | null {
    return met && metSaid(met, (name) => this.#host.plot.shownName({ name }));
  }

  /** The edges in hand of the rows `moving`, and of the others. */
  #edges(moving: ReadonlySet<number>): [EdgesShown[], EdgesShown[]] {
    const { tracks, pale } = this.#host.plot;
    const shown = tracks.flatMap(({ index, channel, tile }) => (tile?.kind === "edges" && !pale.has(index) ? [{ index, channel, start: tile.start, data: tile.data }] : []));
    const rows = (mine: boolean) => shown.filter((t) => moving.has(t.index) === mine);
    return [rows(true), rows(false)];
  }

  /** How far a key moves a grip or a trim: about a pixel, or ten with Shift; a channel's grip by
   * whole ticks of its source, whose tick spans `step` of the axis's. */
  #keyStep(shift: boolean, step?: Ratio): number {
    return keyStep(this.#host.plot.perPx, shift, step);
  }

  /** The shape settles once `key`, which changes it, is let go, or the page loses the keyboard. The
   * release is heard on the window: a trim handle that its key takes out of view loses the focus. */
  #settleAtRelease(key: string): void {
    if (this.#held) return;
    const held = (this.#held = new AbortController());
    const settle = () => {
      held.abort();
      this.#held = null;
      this.settled();
    };
    addEventListener("keyup", (e) => e.key === key && settle(), { capture: true, signal: held.signal });
    addEventListener("blur", settle, { signal: held.signal });
  }

  /** Each shown row's grip and trim handles, and each group's head grip, where the rows lie. */
  place(): void {
    for (const [group, { met, apart }] of this.#on ? this.#mets : []) {
      if (this.#apart(met) === apart) continue;
      this.#mets.delete(group);
      this.#host.met(group, null);
    }
    const l = this.#host.plot.layout;
    const rows = this.#on && l ? l.rows : [];
    const shown = new Set(rows.map((r) => r.track.index).filter((i) => this.#leader(i) === null));
    for (const [i, g] of this.#grips) {
      if (shown.has(i)) continue;
      g.remove();
      this.#grips.delete(i);
    }
    const cuts = (i: number) => this.#cut === undefined || this.#cut === i;
    for (const [i, pair] of this.#trims) {
      if (shown.has(i) && cuts(i)) continue;
      for (const h of pair) h.remove();
      this.#trims.delete(i);
    }
    for (const r of rows) {
      const i = r.track.index;
      if (this.#leader(i) !== null) continue;
      let g = this.#grips.get(i);
      if (!g) {
        g = this.#grip(i);
        this.#grips.set(i, g);
        this.#host.plotBox.append(g);
      }
      let pair = this.#trims.get(i);
      if (!pair && cuts(i)) {
        this.#trims.set(i, (pair = [this.#trim(i, "start"), this.#trim(i, "end")]));
        this.#host.plotBox.append(...pair);
      }
      g.style.top = `${r.top}px`;
      g.style.height = `${r.height}px`;
      const info = this.#host.loaded()!.info;
      const name = this.#host.plot.wholeName(r.track.channel);
      pair?.[0].setAttribute("aria-label", tr("Start of what is kept of {name}", { name }));
      pair?.[1].setAttribute("aria-label", tr("End of what is kept of {name}", { name }));
      g.setAttribute("aria-label", gripLabel(name, this.#own(i), info.timebase, readingStep(info, [i]), false));
    }
    // A group's grip on its head band, the first where the group heads more than one.
    const heads = this.#on && l ? l.heads.filter((h, k) => l.heads.findIndex((o) => o.group === h.group) === k) : [];
    for (const [name, g] of this.#heads) {
      if (heads.some((h) => h.group === name)) continue;
      g.remove();
      this.#heads.delete(name);
    }
    for (const h of heads) {
      let g = this.#heads.get(h.group);
      if (!g) {
        g = this.#headGrip(h.group);
        this.#heads.set(h.group, g);
        this.#host.plotBox.append(g);
      }
      g.style.top = `${h.top}px`;
      g.style.height = `${h.height}px`;
      const info = this.#host.loaded()!.info;
      const clock = this.#clocks.get(h.group);
      const label = clock
        ? clock.pins.length > 1
          ? tr("Stretch {name}, held where it's pinned, its clock {drift}. Left and right stretch it, with Shift further.", { name: h.group, drift: driftText(clock.stretch) || tr("alike") })
          : tr("Stretch {name}, held where it's pinned. Left and right stretch it, with Shift further.", { name: h.group })
        : gripLabel(h.group, this.#aligns.get(h.group) ?? 0, info.timebase, readingStep(info, [...this.#members(h.group)]), true);
      g.setAttribute("aria-label", label);
    }
    // The keys go from grip to grip, and handle to handle, in the rows' order, a group's own grip
    // before its rows'.
    const order = [
      ...heads.map(({ group, top }) => ({ top, els: [this.#heads.get(group)!] })),
      ...rows.map(({ track, top }) => ({ top, els: [this.#grips.get(track.index) ?? [], this.#trims.get(track.index) ?? []].flat() })),
    ].sort((a, b) => a.top - b.top).flatMap((at) => at.els);
    const placed = [...this.#host.plotBox.querySelectorAll(".grip, .trim")];
    if (order.some((el, k) => placed[k] !== el)) {
      const focused = this.#host.root.activeElement as HTMLElement | null;
      // The browser lets go of the pointer where the grip that holds it leaves the page, if only to
      // come back elsewhere in it: the others go round it.
      const held = order.findIndex((el) => el.classList.contains("dragging"));
      if (held < 0) this.#host.plotBox.append(...order);
      else {
        order[held].before(...order.slice(0, held));
        order[held].after(...order.slice(held + 1));
      }
      focused?.focus({ preventScroll: true });
    }
    this.placeTrims();
  }

  /** The trim handles at each row's kept ends, where the view shows them. */
  placeTrims(): void {
    const l = this.#host.plot.layout;
    const own = this.#asLoaded?.info;
    if (!this.#trimming?.isConnected) this.#keeps.remove();
    this.#placePins(this.#on ? l : null);
    if (!this.#on || !l || !own) return;
    for (const r of l.rows) {
      const i = r.track.index;
      const pair = this.#trims.get(i);
      if (!pair) continue;
      const { from, to } = this.#keptOn(i);
      const ends = [from, to];
      const times = ends.map((t) => formatInterval(t, own.timebase, readingStep(own, [i])));
      pair.forEach((h, j) => {
        const x = this.#host.plot.xAt(ends[j]);
        h.hidden = x < l.plotLeft - 1 || x > l.plotRight + 1;
        h.style.left = `${x}px`;
        h.style.setProperty("--room", `${l.width - x}px`);
        h.style.top = `${r.top}px`;
        h.style.height = `${r.height}px`;
        h.setAttribute("aria-valuetext", times[j]);
        if (h !== this.#trimming) return;
        if (h.hidden) return this.#keeps.remove();
        const says = this.#keeps;
        says.textContent = tr("{first} to {second}", { first: times[0], second: times[1] });
        if (!says.isConnected) this.#host.plotBox.append(says);
        // Off what the channel keeps, where there is room, as the handle itself is.
        const [before, after] = [x - 14 - says.offsetWidth, x + 14];
        const left = j === 0 ? before >= l.plotLeft : after + says.offsetWidth > l.width;
        says.style.left = `${left ? before : after}px`;
        says.style.top = `${r.top + (r.height - says.offsetHeight) / 2}px`;
      });
    }
  }

  /** The lines at the pins in sight, from the rows' top through their group's last row, with a dot on
   * its band. */
  #placePins(l: Plot["layout"]): void {
    const shown = new Set<string>();
    for (const [name, clock] of l && l.rows.length > 0 ? this.#clocks : []) {
      const head = l!.heads.find((h) => h.group === name);
      const last = l!.rows.filter((r) => this.#groupOf.get(r.track.index) === name).at(-1) ?? head;
      if (!head || !last) continue;
      clock.pins.forEach((tick, k) => {
        const x = this.#host.plot.xAt(placeOf(this.#lie(name), tick));
        if (x < l!.plotLeft || x > l!.plotRight) return;
        const key = `${k} ${name}`;
        let pin = this.#pins.get(key);
        if (!pin) {
          this.#pins.set(key, (pin = Object.assign(document.createElement("div"), { className: "held-at" })));
          pin.setAttribute("aria-hidden", "true");
          // Under the names' fields, which lie over the rows on a phone.
          this.#host.plotBox.querySelector(".drawing")!.after(pin);
        }
        shown.add(key);
        const top = Math.min(...[...l!.rows, ...l!.heads].map((r) => r.top));
        pin.style.left = `${x}px`;
        pin.style.top = `${top}px`;
        pin.style.height = `${last.top + last.height - top}px`;
        pin.style.setProperty("--band", `${head.top + head.height / 2 - top}px`);
      });
    }
    for (const [key, pin] of this.#pins) {
      if (shown.has(key)) continue;
      pin.remove();
      this.#pins.delete(key);
    }
  }

  /** Channel `i`'s grip: a drag that sets off sideways moves the channel in time, and says by how much
   * beside the pointer; one that sets off up or down moves its row. It does the one or the other to its
   * end, so that no row that is put elsewhere moves in time with it. */
  #grip(i: number): HTMLElement {
    const g = Object.assign(document.createElement("div"), { className: "grip", tabIndex: 0 });
    g.setAttribute("part", "grip");
    g.setAttribute("role", "group");
    g.setAttribute("aria-roledescription", tr("move grip"));
    let drag: { id: number; x: number; y: number; offset: number; does: "time" | "row" | null } | null = null;
    const says = this.#sayer();
    g.addEventListener("pointerdown", (e) => {
      e.stopPropagation();
      if (e.button !== 0 || !this.#shaped) return;
      drag = { id: e.pointerId, x: e.clientX, y: e.clientY, offset: this.#own(i), does: null };
      g.setPointerCapture(e.pointerId);
      g.classList.add("dragging");
      this.#host.hideProbe();
    });
    g.addEventListener("pointermove", (e) => {
      e.stopPropagation();
      if (drag?.id !== e.pointerId) return;
      const [dx, dy] = [Math.abs(e.clientX - drag.x), Math.abs(e.clientY - drag.y)];
      if (Math.max(dx, dy) >= SETS_OFF_PX) drag.does ??= dx > dy ? "time" : "row";
      if (drag.does === null) return;
      const { x, y } = this.#host.local(e);
      if (drag.does === "row") {
        this.#host.reorder(i, { y });
        this.place();
        return;
      }
      const offset = this.#shaped?.offsets[i];
      const to = Math.round(drag.offset + (e.clientX - drag.x) * this.#host.plot.perPx);
      // Alt moves it freely; else an edge of it lands on another row's edge within a few pixels.
      const { further, met } = e.altKey ? FREE : this.#snap(new Set([i]), to - this.#own(i));
      this.#moveChannel(i, to + further);
      if (this.#shaped?.offsets[i] !== offset) this.#shapeChanged("move", i);
      this.place();
      if (says.isConnected || this.#own(i) !== drag.offset) {
        const { info } = this.#asLoaded!;
        this.#say(says, movedBy(this.#own(i), info.timebase, readingStep(info, [i]), this.#metSaid(met)), x, y);
      }
    });
    const end = (e: PointerEvent) => {
      e.stopPropagation();
      if (drag?.id !== e.pointerId) return;
      drag = null;
      says.remove();
      g.classList.remove("dragging");
      this.settled();
    };
    g.addEventListener("pointerup", end);
    g.addEventListener("pointercancel", end);
    g.addEventListener("keydown", (e) => {
      const s = this.#shaped;
      if (!s || browserKey(e)) return;
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        const by = this.#keyStep(e.shiftKey, readingStep(this.#asLoaded!.info, [i]));
        this.#moveChannel(i, this.#own(i) + (e.key === "ArrowLeft" ? -1 : 1) * by);
        this.#settleAtRelease(e.key);
        this.place();
        this.#shapeChanged("move", i);
      } else if (e.key === "ArrowUp" || e.key === "ArrowDown") this.#host.reorder(i, { by: e.key === "ArrowUp" ? -1 : 1 });
      else return;
      e.preventDefault();
      e.stopPropagation();
    });
    return g;
  }

  /** Group `name`'s grip, on its head band: a drag sideways moves every channel in the group in
   * time, snapping an edge of it onto another group's within a few pixels, and on release within
   * `RELEASE_SNAP_PX`. Alt places it freely. Beside the pointer it says the alignment, and held at
   * the plot's edge or past it, it scrolls the window that way at a plot's width a second; at the
   * left one only once the pointer has been in the plot, as the grip itself lies past it. */
  #headGrip(name: string): HTMLElement {
    const g = Object.assign(document.createElement("div"), { className: "grip head", tabIndex: 0 });
    g.dataset.group = name;
    g.setAttribute("part", "grip head-grip");
    g.setAttribute("role", "group");
    g.setAttribute("aria-roledescription", tr("move grip"));
    const plot = this.#host.plot;
    /** The tick under the pointer where it took hold, and where the group lay then; whether it has set
     * off since; where the pointer is now, and whether it has been in the plot; and the edge it is held
     * at, -1 left, 1 right. */
    let drag: { id: number; tick: number; from: Lie; off: boolean; x: number; y: number; been: boolean; alt: boolean; edge: number; frame: number; last: number } | null = null;
    const says = this.#sayer();
    /** The alignment under the pointer, snapped unless Alt is held, on the group, and said. */
    const follow = () => {
      if (!drag) return;
      if (this.#clocks.has(name)) {
        const met = this.#stretchGroup(name, drag.from, tickAt(drag.from, Math.round(drag.tick)), Math.round(plot.tickAt(drag.x)), drag.alt ? 0 : SNAP_PX);
        this.place();
        this.#shapeChanged("align", name);
        this.#say(says, landed(driftText(this.#lie(name).stretch) || tr("Both clocks alike"), this.#metSaid(met)), drag.x, drag.y);
        return;
      }
      const was = this.#aligns.get(name) ?? 0;
      const to = Math.round(drag.from.align + plot.tickAt(drag.x) - drag.tick);
      const { further, met } = drag.alt ? FREE : this.#snap(this.#members(name), to - was);
      this.#moveGroup(name, to + further);
      if ((this.#aligns.get(name) ?? 0) !== was) {
        this.place();
        this.#shapeChanged("align", name);
      }
      const { info } = this.#asLoaded!;
      this.#say(says, alignedBy(this.#aligns.get(name) ?? 0, info.timebase, readingStep(info, [...this.#members(name)]), this.#metSaid(met)), drag.x, drag.y);
    };
    /** While the pointer is held at the plot's edge, the window moves that way a frame at a time. */
    const scroll = (now: number) => {
      if (!drag || drag.edge === 0) return;
      const dt = Math.min(now - drag.last, 100) / 1000;
      drag.last = now;
      this.#host.pan(drag.edge * (plot.view.end - plot.view.start) * dt);
      follow();
      drag.frame = requestAnimationFrame(scroll);
    };
    g.addEventListener("pointerdown", (e) => {
      e.stopPropagation();
      if (e.button !== 0 || !this.#shaped) return;
      const { x, y } = this.#host.local(e);
      drag = { id: e.pointerId, tick: plot.tickAt(x), from: this.#lie(name), off: false, x, y, been: false, alt: e.altKey, edge: 0, frame: 0, last: 0 };
      g.setPointerCapture(e.pointerId);
      g.classList.add("dragging");
      this.#host.hideProbe();
    });
    g.addEventListener("pointermove", (e) => {
      e.stopPropagation();
      if (drag?.id !== e.pointerId) return;
      const { x, y } = this.#host.local(e);
      if (!drag.off && Math.hypot(x - drag.x, y - drag.y) < SETS_OFF_PX) return;
      Object.assign(drag, { off: true, x, y, alt: e.altKey });
      const l = plot.layout;
      drag.been ||= !!l && drag.x > l.plotLeft + EDGE_PX;
      const edge = !l || !drag.been ? 0 : drag.x <= l.plotLeft + EDGE_PX ? -1 : drag.x >= l.plotRight - EDGE_PX ? 1 : 0;
      if (edge !== drag.edge) {
        cancelAnimationFrame(drag.frame);
        drag.edge = edge;
        drag.last = performance.now();
        if (edge !== 0) drag.frame = requestAnimationFrame(scroll);
      }
      follow();
    });
    /** Let go short of an edge: within the wider reach, it lands on it. */
    const land = (free: boolean) => {
      const clock = this.#clocks.get(name);
      if (clock && clock.pins.length > 1 && !free) {
        const near = this.#nearHeld(name, this.#lie(name), clock.pins[1], RELEASE_SNAP_PX);
        if (near) this.#stretchGroup(name, this.#lie(name), near.at, near.to, 0);
        this.place();
        this.#shapeChanged("align", name);
        this.#letGo(name, near && near.met);
      }
      const { further, met } = free || clock ? FREE : this.#snap(this.#members(name), 0, RELEASE_SNAP_PX);
      if (further !== 0) {
        this.#moveGroup(name, (this.#aligns.get(name) ?? 0) + further);
        this.place();
        this.#shapeChanged("align", name);
      }
      this.#letGo(name, met);
    };
    const end = (e: PointerEvent) => {
      e.stopPropagation();
      if (drag?.id !== e.pointerId) return;
      cancelAnimationFrame(drag.frame);
      if (drag.off) land(e.altKey);
      drag = null;
      says.remove();
      g.classList.remove("dragging");
      this.settled();
    };
    g.addEventListener("pointerup", end);
    g.addEventListener("pointercancel", end);
    g.addEventListener("keydown", (e) => {
      if (!this.#shaped || browserKey(e) || (e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
      e.preventDefault();
      e.stopPropagation();
      const by = (e.key === "ArrowLeft" ? -1 : 1) * this.#keyStep(e.shiftKey);
      const clock = this.#clocks.get(name);
      if (clock) {
        // At the place stretched to last, while that is in sight; else in the middle.
        const { start, end } = plot.view;
        const lie = this.#lie(name);
        const last = clock.pins[1] === undefined ? NaN : placeOf(lie, clock.pins[1]);
        const at = last >= start && last <= end ? last : Math.round((start + end) / 2);
        this.#stretchGroup(name, lie, tickAt(lie, at), at + by, 0);
      } else this.#moveGroup(name, (this.#aligns.get(name) ?? 0) + by);
      this.#settleAtRelease(e.key);
      this.place();
      this.#shapeChanged("align", name);
    });
    return g;
  }

  #sayer(): HTMLElement {
    const says = Object.assign(document.createElement("div"), { className: "align-says" });
    says.setAttribute("aria-hidden", "true");
    return says;
  }

  /** Has `says` say `text` beside the point `x`, `y` of the plot's box. */
  #say(says: HTMLElement, text: string, x: number, y: number): void {
    if (!says.isConnected) this.#host.plotBox.append(says);
    says.textContent = text;
    // Beside the pointer, on the side of it with room.
    const box = this.#host.plotBox.clientWidth;
    const left = x + 14 + says.offsetWidth > box ? x - 14 - says.offsetWidth : x + 14;
    says.style.left = `${Math.max(0, left)}px`;
    says.style.top = `${Math.max(0, y - 28)}px`;
  }

  /** Where channel `i`'s kept span starts or ends: a drag trims it, snapping to its own edges.
   * Escape takes back a drag, under way or let go, or a run of its keys. */
  #trim(i: number, side: "start" | "end"): HTMLElement {
    const h = Object.assign(document.createElement("div"), { className: `trim ${side}`, tabIndex: 0 });
    h.setAttribute("part", "trim");
    h.setAttribute("role", "slider");
    h.setAttribute("aria-orientation", "horizontal");
    /** Sets this end at `tick`, in the channel's own ticks, taken back to where `was` was. */
    const set = (tick: number, was: Keep | null) => {
      const c = this.#asLoaded?.info.channels[i];
      if (!c) return;
      const k = this.#keep.get(i) ?? { from: channelStart(c), to: c.end };
      this.#setKeep(i, side === "start" ? { from: tick, to: k.to } : { from: k.from, to: tick });
      const now = this.#keep.get(i);
      this.#last = now?.from === was?.from && now?.to === was?.to ? null : { by: side, was: new Map([[i, was]]) };
      this.#trimmedNow(i);
    };
    const ownEnd = () => {
      const c = this.#asLoaded!.info.channels[i];
      const k = this.#keep.get(i);
      return side === "start" ? (k?.from ?? channelStart(c)) : (k?.to ?? c.end);
    };
    const trims = (is: boolean) => {
      if (is) this.#trimming = h;
      else if (this.#trimming === h) this.#trimming = null;
      this.placeTrims();
    };
    let drag: { id: number; was: Keep | null } | null = null;
    h.addEventListener("pointerdown", (e) => {
      e.stopPropagation();
      if (e.button !== 0) return;
      drag = { id: e.pointerId, was: this.#keep.get(i) ?? null };
      h.setPointerCapture(e.pointerId);
      h.classList.add("dragging");
      this.#host.hideProbe();
      trims(true);
    });
    h.addEventListener("pointermove", (e) => {
      e.stopPropagation();
      if (drag?.id !== e.pointerId) return;
      const row = this.#host.plot.tracks.findIndex((t) => t.index === i);
      set(this.#placing(i).tick(this.#host.snapped(this.#host.local(e).x, row)), drag.was);
    });
    const end = (e: PointerEvent) => {
      e.stopPropagation();
      if (drag?.id !== e.pointerId) return;
      drag = null;
      h.classList.remove("dragging");
      trims(h.matches(":focus"));
      this.settled();
    };
    h.addEventListener("focus", () => trims(true));
    h.addEventListener("blur", () => drag === null && trims(false));
    h.addEventListener("pointerup", end);
    h.addEventListener("pointercancel", end);
    h.addEventListener("keydown", (e) => {
      const c = this.#asLoaded?.info.channels[i];
      if (!c || browserKey(e)) return;
      // The plot's Escape takes the trim back; the drag that made it is over.
      if (e.key === "Escape" && drag) {
        h.releasePointerCapture(drag.id);
        h.classList.remove("dragging");
        drag = null;
      }
      const run = this.#last?.by === side && this.#last.was.has(i) ? this.#last.was.get(i)! : (this.#keep.get(i) ?? null);
      if (e.key === "ArrowLeft") set(ownEnd() - this.#keyStep(e.shiftKey), run);
      else if (e.key === "ArrowRight") set(ownEnd() + this.#keyStep(e.shiftKey), run);
      else if (e.key === "Home" && side === "start") set(channelStart(c), run);
      else if (e.key === "End" && side === "end") set(c.end, run);
      else return;
      this.#settleAtRelease(e.key);
      e.preventDefault();
      e.stopPropagation();
    });
    return h;
  }
}
