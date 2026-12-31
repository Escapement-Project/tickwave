// What the shelf's list can list (list.ts): a recording's errors, a decoder's items or its lines of
// text, the notes, what a find finds in all of them at once, and what stands between A and B.

import { noteText, type Annotation } from "../annotations.ts";
import { typed } from "../decode/client.ts";
import type { AnalysisInfo, FoundPage, FoundRow, GroupKey, ItemAt, Listed, ListNear, ListRow, Selected, TextPage, TraceStretch } from "../decode/protocol.ts";
import type { ViewDecode } from "../decode/tracks.ts";
import type { Name } from "../render/names.ts";
import { sameKey } from "../render/decoded.ts";
import { stretchOf } from "../render/small.ts";
import { lowerBound } from "../search.ts";
import { el, named } from "./dom.ts";
import { decoderIcon, type IconName } from "./icons.ts";
import type { Figured } from "./figured.ts";
import type { ItemOf } from "./item-menu.ts";
import type { Chip, ListSource, Row, Tally } from "./list.ts";
import { COLUMNS, Long } from "./long.ts";
import type { MeasureList } from "./measure-list.ts";
import type { Point } from "./menu.ts";
import { halted } from "./pass-line.ts";
import { of as saidOf, tr, trN } from "../tr.ts";

/** What the lists ask of the view whose recording they list. */
export interface ListsHost {
  decode(): ViewDecode | null;
  /** The recording's length on the axis, and its ticks as a time, and as milliseconds in a file. */
  length(): number;
  timebase(): { readonly num: number; readonly den: number };
  /** Of channel `of` alone, by its source's tick; of none, by the finest source's. */
  time(tick: number, of?: number): string;
  ms(tick: number, of?: number): string;
  window(): readonly [number, number];
  /** The annotations read, and a read of the rest where only a part of them is. */
  notes(): readonly Annotation[];
  readNotes(): Promise<void>;
  /** Whether the sidecar is in, or the first part of it. */
  annotated(): boolean;
  /** What the recording's channels are called. */
  channels(): readonly Name[];
  selected(): Selected | null;
  /** The note shown, by its id. */
  noted(): string | null;
  /** Selects the item, bringing it into view where the window doesn't show it whole. */
  go(at: ItemAt): Promise<void>;
  /** Opens the menu of an item at a point on screen, and of one known by its place alone, once it is
   * read; `back` gives the focus back. */
  menu(of: ItemOf, at: Point, back: () => void): void;
  menuAt(item: ItemAt, at: Point, back: () => void): void;
  /** Opens that of note `id`. */
  noteMenu(id: string, at: Point, back: () => void): void;
  /** Has the errors of group `of` expected, or no more. */
  expect(of: GroupKey, expects: boolean): void;
  goToNote(id: string): void;
  goToTime(tick: number): void;
  goToChannel(channel: number): void;
  setUp(analysis: number, back: () => HTMLElement | null): void;
  /** What a list holds changed by what the reader did in it. */
  changed(): void;
  fail(e: unknown): void;
}

/** The most kinds a list offers to narrow it to. */
const CHIPS = 8;
/** The most characters of a line of text a row takes where the list doesn't show it as text. */
const LINE = 160;
/** How much more must have been decoded before the rows so far are read again. */
const AGAIN = 1.5;

/** The first wire `a` reads, or the one an analysis it reads does, but for its clock where it reads
 * another: that looks the same wherever it runs. */
function firstWire(all: readonly AnalysisInfo[], a: AnalysisInfo | undefined): string | null {
  const [, on] = a?.inputs.find(([port]) => port !== a.clock) ?? a?.inputs[0] ?? [];
  if (on === undefined) return null;
  // An analysis reads only those that stand before it.
  return typeof on === "string" ? on : firstWire(all.slice(0, all.indexOf(a!)), all.find((b) => b.id === on.analysis));
}

/** What every list says until it says otherwise. */
export abstract class Lists implements ListSource {
  abstract readonly icon: IconName;
  abstract readonly name: string;
  readonly field: HTMLInputElement | null = null;
  get quiet(): HTMLElement | null {
    return null;
  }
  readonly host: ListsHost;
  constructor(host: ListsHost) {
    this.host = host;
  }
  get head(): HTMLElement | null {
    return null;
  }
  get over(): HTMLElement | null {
    return null;
  }
  get below(): HTMLElement | null {
    return null;
  }
  get kinds(): ListSource["kinds"] {
    return null;
  }
  get order(): ListSource["order"] {
    return null;
  }
  get inTime(): boolean {
    return true;
  }
  get asText(): ListSource["asText"] {
    return null;
  }
  get file(): string | null {
    return null;
  }
  get windowed(): boolean {
    return true;
  }
  setUp: ListSource["setUp"] = null;
  get fixed(): readonly Row[] {
    return [];
  }
  get chips(): readonly Chip[] {
    return [];
  }
  get grouped(): boolean {
    return false;
  }
  get count(): number | null {
    return null;
  }
  get done(): number | null {
    return null;
  }
  get tally(): Tally | null {
    return null;
  }
  get halt(): ListSource["halt"] {
    return null;
  }
  get says(): string {
    return "";
  }
  get wires(): readonly number[] {
    return [];
  }
  get wire(): string | null {
    const all = this.host.decode()?.analyses?.analyses ?? [];
    return firstWire(all, all.find((a) => a.inputs.length > 0));
  }
  summed(rows: () => Float64Array | null): ReturnType<ListSource["summed"]> {
    if (this.long) return null;
    const over = this.done === null ? rows() : null;
    return over === null ? undefined : over.length > 0 ? over : null;
  }
  totalled(_of: Figured | null): void {}
  get stand(): HTMLElement | null {
    return null;
  }
  get empty(): string {
    return tr("Nothing here.");
  }
  get byWindow(): boolean {
    return false;
  }
  get long(): Long | null {
    return null;
  }
  get picked(): number | null {
    return null;
  }
  abstract read(within: readonly [number, number] | null, near: ListNear, seen: number): Promise<Float64Array | null>;
  rows(_from: number, _to: number): ReturnType<ListSource["rows"]> {
    return Promise.resolve(null);
  }
  selected(): Promise<number | null> {
    return Promise.resolve(null);
  }
  copied(_from: number, _to: number): ReturnType<ListSource["copied"]> {
    return Promise.resolve(null);
  }
  wrap(_columns: number): boolean {
    return false;
  }
  left(): void {}
  /** The recording it lists is gone. */
  gone(): void {}
  /** The analyses were bound afresh or decode otherwise now: what it asked of them is gone. */
  stale(): void {}
  /** The decode went on: whether it has rows to read again. */
  went(): boolean {
    return false;
  }
}

export type AnyList = Lists;

const copiedRows = (lines: readonly string[]) => ({ text: lines.join("\n") + "\n", says: trN(lines.length - 1, "Copied {n} row", "Copied {n} rows", { n: (lines.length - 1).toLocaleString("en-US") }) });

/** An item's row; its kind named where `kind`. */
function itemRow(host: ListsHost, r: ListRow, analysis: number, mark: IconName | null, kind: boolean): Row {
  const at: ItemAt = { analysis, key: r.key, start: r.start, end: r.end, frameEnd: r.frameEnd };
  return {
    icon: mark,
    time: r.time,
    kind: kind ? r.kind : null,
    words: r.label,
    marked: r.condition,
    said: r.line,
    start: r.start,
    end: r.end ?? r.frameEnd,
    pick: () => host.go(at),
    menu: (where, back) => host.menuAt(at, where, back),
  };
}

/** A row that says enough of its item for the item's menu, which the window may not hold. */
function foundRow(host: ListsHost, r: FoundRow, mark: IconName): Row {
  const row = itemRow(host, r, r.analysis, mark, false);
  const at: ItemAt = { analysis: r.analysis, key: r.key, start: r.start, end: r.end, frameEnd: r.frameEnd };
  const of: ItemOf = { at, heading: r.label, citation: r.citation, text: r.line, error: r.error };
  return { ...row, menu: (where, back) => host.menu(of, where, back) };
}

const markOf = (a: AnalysisInfo | undefined): IconName => (a ? decoderIcon(a.decoder, a.reads !== null) : "stack");

function noteRow(host: ListsHost, a: Annotation): Row {
  const time = host.time(a.start);
  const words = noteText(a) || a.text?.trim() || a.id;
  return {
    icon: "notes",
    time,
    kind: null,
    words,
    marked: false,
    said: tr("{time}  note  {words}", { time, words }),
    start: a.start,
    end: a.end ?? a.start,
    pick: () => host.goToNote(a.id),
    menu: (where, back) => host.noteMenu(a.id, where, back),
  };
}

/** A note as a find's rows are copied, its columns `Row::tabbed`'s. */
const noteTabbed = (host: ListsHost, a: Annotation) => `${host.ms(a.start)}\tnote\t${noteText(a) || a.id}\t`;

const lasts = (a: Annotation): number => (a.end ?? a.start) - a.start;

const same = (a: GroupKey | null, b: GroupKey | null) => JSON.stringify(a) === JSON.stringify(b);

/** The rows a search has found, errors or a find's: read alike. */
abstract class Search extends Lists {
  abstract readonly errors: boolean;
  /** The group chosen of what it finds. */
  group: GroupKey | null = null;
  /** The group its rows are narrowed to: the one chosen, until the search is over without any of it. */
  protected narrowed: GroupKey | null = null;
  page: FoundPage | null = null;
  #seen = "";

  /** Where it stands, as the decode last said. */
  abstract at(): { readonly found: number; readonly at: number; readonly over: boolean } | null;
  /** What it says where the search found nothing. */
  protected abstract readonly none: string;
  /** The notes among its rows. */
  notes(): readonly Annotation[] {
    return [];
  }

  override get empty(): string {
    return this.done === null ? this.none : tr("None so far.");
  }

  get groups(): FoundPage["groups"] {
    return this.page?.groups ?? [];
  }

  override get grouped(): boolean {
    return true;
  }

  override get chips(): readonly Chip[] {
    const all = this.groups;
    const groups = all.filter((g) => !g.expected);
    const shown = groups.slice(0, CHIPS);
    // The group narrowed to stays in sight as others grow past it.
    const on = groups.find((g) => same(g.of, this.group));
    if (on && !shown.includes(on)) shown.push(on);
    // So does it until the first of it is found.
    if (this.narrowed && !all.some((g) => same(g.of, this.narrowed))) shown.push({ of: this.narrowed, count: 0, expected: false });
    return [...shown, ...all.filter((g) => g.expected)].map(({ of, count, expected }) => ({
      says: this.#groupSays(of),
      count,
      on: !expected && same(of, this.group),
      press: () => (this.group = same(of, this.group) ? null : of),
      ...(this.errors && { expects: { on: expected, press: () => this.host.expect(of, !expected) } }),
    }));
  }

  #groupSays(of: GroupKey): string {
    if (of === "notes") return tr("notes");
    if ("words" in of) return of.words;
    const a = this.host.decode()?.analyses?.analyses[of.kind.analysis];
    return a ? `${a.label} ${a.kinds[of.kind.kind]}` : "";
  }

  override get count(): number | null {
    return this.page?.groups.reduce((n, g) => n + (g.expected ? 0 : g.count), 0) ?? this.at()?.found ?? null;
  }

  /** Over where the page its count is of was: what the decode says comes before or after that. */
  override get done(): number | null {
    const at = this.at();
    if (this.page?.over ?? at?.over ?? this.told) return null;
    return at ? Math.min(1, at.at / this.host.length()) : 0;
  }

  /** With no page, whether that is the answer: a decode still being bound has looked at nothing. */
  protected get told(): boolean {
    return !this.host.decode()?.binding;
  }

  override get says(): string {
    return this.page?.says ?? "";
  }

  async read(): Promise<Float64Array | null> {
    const d = this.host.decode();
    if (!d) return null;
    this.#seen = JSON.stringify(this.at(), ["n", "found", "at", "over"]);
    const read = (group: GroupKey | null) => Promise.all([d.spans({ found: { errors: this.errors, narrowed: { group } } }), d.found(this.errors, { group }, [0, 0], null)]);
    let narrowed = this.group;
    let [spans, page] = await read(narrowed);
    if (narrowed !== null && page) {
      const of = page.groups.find((g) => same(g.of, narrowed));
      // Errors that the reader expects now have no rows to narrow it to.
      if (of?.expected && same(this.group, narrowed)) this.group = null;
      if (of ? of.expected : page.over) [spans, page] = await read((narrowed = null));
    }
    this.narrowed = narrowed;
    if (this.took(page)) this.page = page;
    return spans;
  }

  /** Whether what it says is of `page` from now on. */
  protected took(_page: FoundPage | null): boolean {
    return true;
  }

  override went(): boolean {
    return JSON.stringify(this.at(), ["n", "found", "at", "over"]) !== this.#seen;
  }

  override async rows(from: number, to: number): ReturnType<ListSource["rows"]> {
    const page = await this.host.decode()?.found(this.errors, { group: this.narrowed }, [from, to], null);
    if (!page) return null;
    const [all, notes] = [this.host.decode()?.analyses?.analyses ?? [], this.notes()];
    const mark = (r: { analysis: number }) => (this.errors ? "errors" : markOf(all[r.analysis]));
    const rows = page.rows.map((r) => ("note" in r ? noteRow(this.host, notes[r.note]) : foundRow(this.host, r, mark(r))));
    return { rows, stretch: page.stretch };
  }

  override async selected(): Promise<number | null> {
    const s = this.host.selected();
    if (!s) return null;
    const page = await this.host.decode()?.found(this.errors, { group: this.narrowed }, [0, 0], { ...s.key, analysis: s.analysis });
    return page?.row ?? null;
  }

  override async copied(from: number, to: number): ReturnType<ListSource["copied"]> {
    const page = await this.host.decode()?.found(this.errors, { group: this.narrowed }, [from, to], null);
    if (!page || page.header === null) return null;
    const notes = this.notes();
    return copiedRows([page.header, ...page.rows.map((r) => ("note" in r ? noteTabbed(this.host, notes[r.note]) : r.tabbed))]);
  }
}

export class ErrorsList extends Search {
  readonly icon = "errors";
  readonly name = tr("errors");
  readonly errors = true;
  protected get none(): string {
    const expected = this.at()?.expected ?? 0;
    return expected === 0 ? tr("No errors.") : trN(expected, "None but the {n} you expect.", { n: expected.toLocaleString("en-US") });
  }
  override get file(): string {
    return "errors.tsv";
  }
  at() {
    return this.host.decode()?.errors ?? null;
  }
  override stale(): void {
    this.group = null;
    this.#before = null;
  }

  /** The groups before the reader changed what they expect, which has all looked for again: they
   * stand until that search, whose number isn't `n`, has come as far, `to` on the axis. */
  #before: { readonly groups: FoundPage["groups"]; readonly n: number; readonly to: number } | null = null;

  override get groups(): FoundPage["groups"] {
    return this.#before?.groups ?? super.groups;
  }

  /** The reader is having the errors of group `of` expected, or no more. */
  expected(of: GroupKey, expects: boolean): void {
    const at = this.at();
    if (!at || !this.page) return;
    // In the places they come to.
    const groups = this.groups.map((g) => (same(g.of, of) ? { ...g, expected: expects } : g)).sort((a, b) => Number(a.expected) - Number(b.expected) || b.count - a.count);
    this.#before = { groups, n: at.n, to: this.#before?.to ?? at.at };
  }

  override async read(): Promise<Float64Array | null> {
    const at = this.at();
    const spans = await super.read();
    if (this.#before && at && at.n !== this.#before.n && (at.over || at.at >= this.#before.to)) this.#before = null;
    return spans;
  }
}

/** Finds in everything at once: the decoders' items, the notes' words, the channels' names, and a
 * time typed. */
export class FindList extends Search {
  readonly icon = "find";
  readonly name = tr("find");
  readonly errors = false;
  override readonly field = el("input", "find");
  protected readonly none = tr("Nothing has that on it.");
  readonly #tries = el("div", "none");
  /** What the decode was last asked for, and the answers to what was typed: later ones win. */
  #asked: string | null = null;
  #seq = 0;
  #notes: readonly Annotation[] = [];
  #fixed: readonly Row[] = [];
  #again = false;
  /** Whether what is typed was looked for: in the notes alone, where nothing is decoded. */
  #told = false;

  constructor(host: ListsHost) {
    super(host);
    const f = this.field;
    Object.assign(f, { type: "text", placeholder: tr("0x02, nack, IRQ, 260.3 ms"), spellcheck: false, autocomplete: "off" });
    f.dataset.key = "find";
    f.title = tr('Items side by side that hold these words, such as 0x1A 0x20. "Text" in quotes is its bytes.');
    f.setAttribute("aria-label", tr("Find"));
    f.setAttribute("part", "list-find");
    f.addEventListener("input", () => {
      this.#again = false;
      host.changed();
    });
    f.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || f.value === "") return;
      e.preventDefault();
      f.value = "";
      host.changed();
    });
  }

  override get windowed(): boolean {
    return this.field.value.trim() !== "";
  }

  override get file(): string | null {
    return this.windowed ? "found.tsv" : null;
  }

  at() {
    return this.windowed ? (this.host.decode()?.finding ?? null) : null;
  }

  override notes(): readonly Annotation[] {
    return this.#notes;
  }

  override get fixed(): readonly Row[] {
    return this.windowed && this.narrowed === null ? this.#fixed : [];
  }

  /** How to write what is looked for in the items, unless it was a time, a channel or a note's
   * words. */
  override get says(): string {
    return this.#fixed.length + this.#notes.length > 0 ? "" : super.says;
  }

  override get stand(): HTMLElement | null {
    if (this.windowed) return null;
    this.#renderTries();
    return this.#tries;
  }

  /** What one may type, of this recording. */
  #renderTries(): void {
    const { host } = this;
    const [a, b] = host.window();
    const first = host.decode()?.foot?.find((f) => f.opens === "decoder" && !f.text);
    const tries = [first ? "0x" : null, host.channels()[0]?.shown ?? null, host.time(Math.round((a + b) / 2))].filter((t) => t !== null);
    const says = tries.join("\n");
    if (this.#tries.dataset.says === says) return;
    this.#tries.dataset.says = says;
    this.#tries.replaceChildren(tr("What is written on the screen, a value, a channel or a time:"), " ");
    for (const t of tries) {
      const c = el("button", "chip", t);
      c.type = "button";
      c.addEventListener("click", () => {
        this.field.value = t;
        this.field.focus();
        host.changed();
      });
      this.#tries.append(c, " ");
    }
  }

  override async read(): Promise<Float64Array | null> {
    const text = this.field.value.trim();
    if (text !== this.#asked) {
      await this.#ask(text);
      // Overtaken, as by notes that came meanwhile: the read after that says what is found.
      if (text !== this.#asked) throw new DOMException("asked again", "AbortError");
    }
    if (text === "") {
      // Nor does it say anything of the find that was still running.
      [this.page, this.narrowed] = [null, null];
      return null;
    }
    const d = this.host.decode();
    if (d) {
      const bound = !d.binding;
      const spans = await super.read();
      if (text === this.#asked) this.#told = bound;
      return spans;
    }
    this.page = null;
    // Nor is it known yet whether it's decoded.
    if (!this.host.annotated()) return null;
    this.#told = true;
    const n = this.#notes.length;
    return Float64Array.from({ length: 2 * n }, (_, i) => (i < n ? this.#notes[i].start : (this.#notes[i - n].end ?? this.#notes[i - n].start)));
  }

  async #ask(text: string): Promise<void> {
    const { host } = this;
    const d = host.decode();
    const seq = ++this.#seq;
    if (text === "") {
      this.#asked = text;
      [this.#notes, this.#fixed] = [[], []];
      await d?.find("", []);
      return;
    }
    await host.readNotes();
    const [notes, channels] = [[...host.notes()].sort((a, b) => a.start - b.start), host.channels()];
    const words = notes.map((n) => [noteText(n), n.text ?? "", n.id].join("\n"));
    // Which finds a channel by its short name as well, the end of the whole one.
    const got = await typed(text, [...words, ...channels.map((c) => c.whole)], host.timebase(), host.length());
    if (seq !== this.#seq) return;
    this.#asked = text;
    this.#notes = got.matched.filter((k) => k < notes.length).map((k) => notes[k]);
    this.#fixed = [
      ...(got.time === null ? [] : [this.#row("clock", host.time(got.time), named(tr("go to this time")), got.time, () => host.goToTime(got.time!))]),
      ...got.matched.filter((k) => k >= notes.length).map((k) => this.#row("wave", "", channels[k - notes.length], 0, () => host.goToChannel(k - notes.length))),
    ];
    await d?.find(text, this.#notes.flatMap((n) => [n.start, n.end ?? n.start]));
  }

  #row(mark: IconName, time: string, { shown, whole }: Name, start: number, pick: () => void): Row {
    return { icon: mark, time, kind: null, words: shown, whole, marked: false, said: `${time} ${whole}`.trim(), start, end: start, pick };
  }

  override rows(from: number, to: number): ReturnType<ListSource["rows"]> {
    if (this.host.decode()) return super.rows(from, to);
    return Promise.resolve({ rows: this.#notes.slice(from, to).map((n) => noteRow(this.host, n)), stretch: stretchOf(this.#notes.map(lasts), this.host.length()) });
  }

  override copied(from: number, to: number): ReturnType<ListSource["copied"]> {
    if (this.host.decode()) return super.copied(from, to);
    const rows = this.#notes.slice(from, to).map((n) => noteTabbed(this.host, n));
    return Promise.resolve(copiedRows(["time (ms)\tkind\tlabel\tmarked", ...rows]));
  }

  override left(): void {
    if (this.#asked) void this.host.decode()?.find("", []);
    this.stale();
  }

  override stale(): void {
    this.#asked = null;
    this.#seq++;
    this.group = null;
    this.#again = this.#told = false;
  }

  protected override get told(): boolean {
    return this.#told;
  }

  /** The notes changed, whose words it looks through too: it looks again, through items that are as
   * they were, and says what it came to until that is over. */
  renoted(): void {
    const [again, told, { group }] = [this.#again || this.page?.over === true, this.#told, this];
    this.stale();
    [this.#again, this.#told, this.group] = [again, told, group];
  }

  protected override took(page: FoundPage | null): boolean {
    if (this.#again && page?.over === false) return false;
    this.#again = false;
    return true;
  }
}

type Line = TextPage["lines"][number];

/** A character a decoder gives by its value, as the text writes it. */
const BYTE = /^\\x([0-9a-f]{2})$/i;

/** A decoder's items, by kind, or its lines of text. */
export class DecoderList extends Lists {
  readonly #id: string;
  /** What it lists: the row that stands for the decoder, a kind, all of them, or a kind's text. */
  #kind: string | null = null;
  /** What it listed before it showed its text as text. */
  #before: string | null = null;
  #asText = false;
  #columns = 80;
  /** The latest read, by which one that comes after it is told. */
  #seq = 0;
  /** The part of its rows it has, or was told it can't have; and what it says of them all where that
   * isn't all of them. */
  #listed: Listed | null = null;
  #long: Long | null = null;
  /** Whether it has too many rows to have them all, whatever the window has. */
  #tooLong = false;
  /** How many it has in all, where it hasn't them all and that is known; and how far they are decoded. */
  #all: number | null = null;
  #to = 0;
  #starts: Float64Array = new Float64Array(0);
  override readonly setUp = (back: () => HTMLElement | null) => this.host.setUp(this.#k, back);

  constructor(host: ListsHost, id: string) {
    super(host);
    this.#id = id;
  }

  get #k(): number {
    return this.host.decode()?.analyses?.analyses.findIndex((a) => a.id === this.#id) ?? -1;
  }

  get #info(): AnalysisInfo | undefined {
    return this.host.decode()?.analyses?.analyses[this.#k];
  }

  get icon(): IconName {
    return markOf(this.#info);
  }

  get name(): string {
    return this.#info?.label ?? this.#id;
  }

  /** Its kinds drawn in the row that stands for it. */
  #lead(a: AnalysisInfo): number[] {
    const [lane] = a.listed[a.lead] ?? [0];
    return a.kinds.flatMap((_, k) => (a.kindLanes[k] === lane ? [k] : []));
  }

  #options(a: AnalysisInfo): [string, string][] {
    const lead = this.#lead(a);
    const texts = a.texts.map(([k]): [string, string] => [`text ${k}`, a.texts.length > 1 ? tr("lines of {kind}", { kind: a.kinds[k] }) : tr("lines")]);
    const reads = a.texts.some(([k]) => lead.includes(k));
    const name = a.listed[a.lead]?.[2] ?? (lead.length === 1 ? a.kinds[lead[0]] : tr("items"));
    const others = a.kinds.flatMap((k, i): [string, string][] => (lead.length === 1 && lead[0] === i ? [] : [[`kind ${i}`, k]]));
    return [...(reads ? texts : []), ["lead", name], ...others, ...(reads ? [] : texts), ["all", tr("all kinds")]];
  }

  get #value(): string {
    const a = this.#info;
    const options = a ? this.#options(a).map(([v]) => v) : [];
    return this.#kind !== null && options.includes(this.#kind) ? this.#kind : (options[0] ?? "all");
  }

  /** The kind whose text it lists, where it does. */
  get #text(): number | null {
    return this.#value.startsWith("text ") ? Number(this.#value.slice(5)) : null;
  }

  override get kinds(): ListSource["kinds"] {
    const a = this.#info;
    return a ? { options: this.#options(a), value: this.#value, take: (v) => ((this.#kind = v), (this.#asText &&= this.#text !== null)) } : null;
  }

  override get asText(): ListSource["asText"] {
    const text = this.#info?.texts[0];
    if (!text) return null;
    return {
      on: this.#asText,
      toggle: () => {
        this.#asText = !this.#asText;
        if (!this.#asText) this.#kind = this.#before;
        else {
          this.#before = this.#kind;
          if (this.#text === null) this.#kind = `text ${text[0]}`;
        }
      },
    };
  }

  override get file(): string {
    const a = this.#info;
    const text = this.#text;
    if (text === null || !a) return `${this.#id}.tsv`;
    return a.texts.length > 1 ? `${this.#id}-${a.kinds[text]}.txt` : `${this.#id}.txt`;
  }

  override get count(): number | null {
    if (this.#value !== "lead") return this.#all;
    const says = this.host.decode()?.foot?.find((f) => f.analysis === this.#k)?.count?.says;
    return says === undefined ? null : Number(says.replace(/\D/g, ""));
  }

  override get done(): number | null {
    const d = this.host.decode();
    const p = d?.progress[this.#k];
    if (!p) return null;
    if (!p.over) return p.done;
    // The next part of a long one comes while the reader scrolls: its rows say that they wait.
    return this.#listed === null ? (d?.listing?.done ?? null) : null;
  }

  override get says(): string {
    return halted(this.host.decode()?.progress[this.#k]) ?? "";
  }

  override get empty(): string {
    if (this.#listed?.state === "too many") return tr("What it decodes there is too much to list.");
    return this.done === null ? tr("Nothing here.") : tr("None so far.");
  }

  override get wire(): string | null {
    return firstWire(this.host.decode()?.analyses?.analyses ?? [], this.#info);
  }

  override get byWindow(): boolean {
    return this.#tooLong;
  }

  override get long(): Long | null {
    return this.#long;
  }

  override get picked(): number | null {
    const [a, s] = [this.#info, this.host.selected()];
    if (!a || !s || s.analysis !== this.#k) return null;
    const { kind } = s.key;
    return (this.#text === null ? !this.#hidden(a).includes(kind) : kind === this.#text) ? s.start : null;
  }

  #hidden(a: AnalysisInfo): number[] {
    const v = this.#value;
    if (v === "all") return [];
    const shown = v === "lead" ? this.#lead(a) : [Number(v.slice(5))];
    return a.kinds.flatMap((_, k) => (shown.includes(k) ? [] : [k]));
  }

  /** How many characters a row of its text has at most; 0 where its rows are items. */
  get #wide(): number {
    return this.#text === null ? 0 : this.#asText ? this.#columns : LINE;
  }

  /** The rows of the whole recording, or of as much of it as is decoded: all of them, or where they
   * are too many those around `near`, of the window's where only those are asked for. */
  async read(within: readonly [number, number] | null, near: ListNear, seen: number): Promise<Float64Array | null> {
    const [d, a, analysis, text, columns] = [this.host.decode(), this.#info, this.#k, this.#text, this.#wide];
    if (!d || !a) return null;
    const seq = ++this.#seq;
    const p = d.progress[analysis];
    const to = !p || p.over ? this.host.length() : Math.max(0, p.settled ?? 0);
    if (!p || p.over || to >= this.#to * AGAIN) this.#to = to;
    if (this.#to <= 0) return null;
    const shows = text === null ? { but: this.#hidden(a) } : { text };
    // Of text its bytes are counted: about as many as its rows had.
    const { counted, length } = this.#long?.part ?? { counted: 0, length: 0 };
    const sight = text === null ? seen : seen * (length > 0 ? counted / length : columns);
    const ask = async (of: readonly [number, number]) => {
      const at = await d.listOn({ analysis, shows, of, near, seen: sight });
      return seq === this.#seq ? at : null;
    };
    let at = await ask(within && this.#tooLong ? within : [0, this.#to]);
    if (at && !(within && this.#tooLong)) {
      this.#tooLong = !at.whole;
      this.#all = this.#tooLong && at.apart ? at.total : null;
      if (within && this.#tooLong) at = await ask(within);
    }
    if (!at) return null;
    if (at.state !== "listed") {
      [this.#listed, this.#long, this.#starts] = [at, null, new Float64Array(0)];
      return at.state === "too many" ? this.#starts : null;
    }
    const { n } = at;
    const [spans, counts, page] = await Promise.all([
      d.spans({ list: { n, columns } }),
      at.whole ? null : d.listCounts(COLUMNS),
      at.whole || text !== null ? null : d.list(n, [0, 0], null),
    ]);
    if (seq !== this.#seq) return null;
    const there = { rows: spans.length / 2, header: page?.header ?? null, text: text !== null };
    [this.#listed, this.#starts] = [at, spans];
    this.#long = counts && new Long(at, counts, this.host.length(), there, d);
    return spans;
  }

  override went(): boolean {
    const d = this.host.decode();
    const p = d?.progress[this.#k];
    return !!p && (p.over ? this.#to < this.host.length() : (p.settled ?? 0) >= this.#to * AGAIN && (p.settled ?? 0) > 0);
  }

  override async rows(from: number, to: number): ReturnType<ListSource["rows"]> {
    const [d, n, k] = [this.host.decode(), this.#listed?.n, this.#k];
    if (!d || n === undefined) return null;
    if (this.#text === null) {
      const page = await d.list(n, [from, to], null);
      const named = this.#value === "all";
      return page && { rows: page.rows.map((r) => itemRow(this.host, r, k, this.icon, named)), stretch: page.stretch };
    }
    const page = await d.text(n, [from, to], this.#wide);
    return page && { rows: page.lines.map((l) => this.#lineRow(l, k)), stretch: page.stretch };
  }

  #lineRow(l: Line, analysis: number): Row {
    const first = l.items[0];
    const last = l.items[l.items.length - 1];
    const doubted = l.items.some((i) => i.doubted);
    const at = (i: Line["items"][number]): ItemAt => ({ analysis, key: i.key, start: i.start, end: i.end, frameEnd: i.frameEnd });
    return {
      icon: this.#asText ? null : this.icon,
      time: l.time,
      kind: null,
      words: this.#asText ? () => this.#chars(l, analysis, (i) => void this.host.go(at(i))) : l.text,
      marked: doubted,
      said: doubted ? tr("{line}, some of it in doubt", { line: `${l.time}  ${l.text}` }) : `${l.time}  ${l.text}`,
      start: l.start,
      end: last?.frameEnd ?? last?.end ?? l.start,
      pick: () => first && this.host.go(at(first)),
    };
  }

  /** A line's characters, each byte's together: those in doubt marked, and a byte that isn't text by
   * its value. */
  #chars(l: Line, analysis: number, go: (i: Line["items"][number]) => void): Node {
    const out = document.createDocumentFragment();
    const chars = [...l.text];
    const s = this.host.selected();
    for (let i = 0; i < chars.length; ) {
      const from = l.from[i];
      let end = i + 1;
      while (end < chars.length && l.from[end] === from) end++;
      const item = l.items[from];
      const text = chars.slice(i, end).join("");
      const byte = BYTE.exec(text);
      const c = el("span", "char", byte ? byte[1].toUpperCase() : text);
      if (byte) c.classList.add("byte");
      if (item) {
        c.classList.toggle("doubted", item.doubted);
        c.classList.toggle("picked", !!s && s.analysis === analysis && sameKey(item.key, s.key));
        c.addEventListener("click", (e) => {
          e.stopPropagation();
          go(item);
        });
      }
      out.append(c);
      i = end;
    }
    return out;
  }

  override async selected(): Promise<number | null> {
    const [d, at, s] = [this.host.decode(), this.#listed, this.host.selected()];
    if (!d || at?.state !== "listed" || !s || s.analysis !== this.#k) return null;
    if (this.#text === null) return (await d.list(at.n, [0, 0], s.key))?.row ?? null;
    const n = this.#starts.length / 2;
    const row = s.key.kind === this.#text ? lowerBound(this.#starts, s.start + 1, 0, n) - 1 : -1;
    return row >= 0 && this.#starts[n + row] >= s.start ? row : null;
  }

  override async copied(from: number, to: number): ReturnType<ListSource["copied"]> {
    const [d, n] = [this.host.decode(), this.#listed?.n];
    if (!d || n === undefined) return null;
    if (this.#text === null) {
      const page = await d.list(n, [from, to], null);
      return page && copiedRows([page.header, ...page.rows.map((r) => r.tabbed)]);
    }
    const page = await d.text(n, [from, to], this.#wide);
    if (!page) return null;
    // A long line's later rows carry no time: they go back on the line they were wrapped from.
    const lines: { time: string; text: string; doubted: boolean }[] = [];
    for (const l of page.lines) {
      const doubted = l.items.some((i) => i.doubted);
      const last = lines[lines.length - 1];
      if (l.time !== "" || !last) lines.push({ time: l.time, text: l.text, doubted });
      else Object.assign(last, { text: last.text + l.text, doubted: last.doubted || doubted });
    }
    return {
      text: lines.map((l) => `${l.time}\t${l.text}${l.doubted ? "\t!" : ""}\n`).join(""),
      says: trN(lines.length, "Copied {n} line", "Copied {n} lines", { n: lines.length.toLocaleString("en-US") }),
    };
  }

  override wrap(columns: number): boolean {
    const was = this.#columns;
    this.#columns = columns;
    return was !== columns;
  }

  override left(): void {
    void this.host.decode()?.listOn(null).catch(() => {});
    this.stale();
  }

  /** Whether it has too many rows is asked again, and those it has stay until that is answered. */
  limited(): void {
    this.#tooLong = false;
  }

  override stale(): void {
    this.#seq++;
    [this.#listed, this.#long, this.#all] = [null, null, null];
    [this.#tooLong, this.#to] = [false, 0];
  }
}

/** The annotations, by their times. */
export class NotesList extends Lists {
  readonly icon = "notes";
  readonly name = tr("notes");
  override get empty(): string {
    return tr("No notes yet.");
  }
  #kind: string | null = null;
  #all: readonly Annotation[] = [];
  #listed: readonly Annotation[] = [];

  override get file(): string {
    return "notes.tsv";
  }

  override get chips(): readonly Chip[] {
    const counts = new Map<string, number>();
    for (const a of this.#all) if (a.kind !== null) counts.set(a.kind, (counts.get(a.kind) ?? 0) + 1);
    if (counts.size < 2) return [];
    const kinds = [...counts].sort((a, b) => b[1] - a[1]);
    const shown = kinds.filter(([kind], i) => i < CHIPS || kind === this.#kind);
    return shown.map(([kind, count]) => ({ says: kind, count, on: kind === this.#kind, press: () => (this.#kind = kind === this.#kind ? null : kind) }));
  }

  override get count(): number {
    return this.#all.length || this.host.notes().length;
  }

  async read(): Promise<Float64Array> {
    await this.host.readNotes();
    this.#all = [...this.host.notes()].sort((a, b) => a.start - b.start);
    // A kind that has no chip now has none pressed: all are listed until it's back.
    const l = (this.#listed = this.chips.some((c) => c.on) ? this.#all.filter((a) => a.kind === this.#kind) : this.#all);
    return Float64Array.from({ length: 2 * l.length }, (_, i) => (i < l.length ? l[i].start : (l[i - l.length].end ?? l[i - l.length].start)));
  }

  override rows(from: number, to: number): ReturnType<ListSource["rows"]> {
    const stretch: TraceStretch = stretchOf(this.#listed.map(lasts), this.host.length());
    return Promise.resolve({ rows: this.#listed.slice(from, to).map((a) => noteRow(this.host, a)), stretch });
  }

  override selected(): Promise<number | null> {
    const row = this.#listed.findIndex((a) => a.id === this.host.noted());
    return Promise.resolve(row < 0 ? null : row);
  }

  override copied(from: number, to: number): ReturnType<ListSource["copied"]> {
    const rows = this.#listed.slice(from, to).map((a) => `${this.host.ms(a.start)}\t${a.kind ?? ""}\t${noteText(a) || a.id}\t${(a.text ?? "").replace(/\s+/g, " ").trim()}`);
    return Promise.resolve(copiedRows(["time (ms)\tkind\tlabel\ttext", ...rows]));
  }
}

/** What each channel does from A to B, or reads at the one cursor there is, as `called`: a table in
 * the list's place. */
export class Measures extends Lists {
  readonly icon = "marks";
  readonly name: string;
  /** Its name in English, which its file has. */
  readonly called: string;
  readonly #of: MeasureList;

  constructor(host: ListsHost, called: string, of: MeasureList) {
    super(host);
    [this.called, this.name, this.#of] = [called, saidOf(called), of];
  }

  override get stand(): HTMLElement {
    return this.#of.el;
  }

  override get windowed(): boolean {
    return false;
  }

  read(): Promise<null> {
    return Promise.resolve(null);
  }

  override get quiet(): HTMLElement {
    return this.#of.quiet;
  }

  override get file(): string {
    return `${this.called.toLowerCase().replaceAll(" ", "-")}.tsv`;
  }

  override copied(): ReturnType<ListSource["copied"]> {
    return this.#of.copied();
  }
}
