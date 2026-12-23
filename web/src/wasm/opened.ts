// A recording opened through the WASM decoder: its footer parsed once, then for each channel a
// view asks for, the pages of its index and its list pages for the span asked, and the blocks and
// overview blocks they place, fetched by range and decoded on demand, kept in an LRU. Runs in the
// worker; the unit tests run it in Node.

import { LRUCache } from "lru-cache";
import type { Recording as WasmRecording } from "../../../crates/wasm/pkg/escapement_tickwave_wasm.js";
import { DISTINCT_AT_MOST, PIECE_EDGES, type PeriodStats } from "../readouts.ts";
import {
  aborted,
  axisTick,
  dataEnd,
  IDENTITY,
  isAbort,
  named,
  type AnalogOverview,
  type Break,
  type Channel,
  type ContentId,
  type DigitalOverview,
  type Edges,
  type Gap,
  type Listed,
  type Mapping,
  mOf,
  type RecordingInfo,
  type Samples,
  type SourceHeader,
} from "../source.ts";
import type { Analysis, CoreAnnotation, DeclaredOverlay, DeclaredPersistence, StoredView, Waiting } from "../annotations.ts";
import type { Role } from "../roles.ts";
import { HttpBytes, join, type Bytes } from "./bytes.ts";
import { handJson } from "./hand.ts";
import { FIRST_READ } from "./protocol.ts";

/** The length of the magic a recording starts with. */
const MAGIC_LEN = 8;

/** What the opened recording needs from the wasm-bindgen module. */
export interface WasmApi {
  footerStart(tail: Uint8Array, fileLen: number): number;
  cutOff(head: Uint8Array, tail: Uint8Array): boolean;
  setCacheBytes(bytes: number): void;
  Recording: new (tail: Uint8Array, fileLen: number, maxDecoded?: number) => WasmRecording;
}

interface HeaderShaped {
  offset?: number;
  offset_kind?: string;
  kept?: [number, number];
}

/** What a channel's header entry says of its tables (FORMAT.md, "Header"). */
interface HeaderTables {
  overview_shift?: number;
  overview_blocks?: { shift: number; blocks: number; rows: number }[];
}

/** What makes a channel unavailable to a reader that doesn't know it (FORMAT.md, "Unavailable
 * channels"). */
interface HeaderNeeds {
  requires?: string[];
  codec?: string;
}

interface HeaderDigital extends HeaderShaped, HeaderTables, HeaderNeeds {
  name: string;
  source_name: string;
  source: number;
  kind: "digital";
  initial: boolean;
  end: number;
  edges: number;
  blocks: number;
  gaps?: [number, number, boolean][];
  /** How many gaps the list pages hold, where they are in pages. */
  gap_count?: number;
}

/** How an analog channel's samples are stored (FORMAT.md, "Codings"). */
type Coding =
  | { type: "f32" }
  | { type: "f64" }
  | { type: "int"; bits: number; signed: boolean; scale?: [number, number]; offset?: [number, number] }
  | { type: "codes"; bits: number; scale: number; offset: number };

interface HeaderAnalog extends HeaderShaped, HeaderTables, HeaderNeeds {
  name: string;
  source_name: string;
  source: number;
  kind: "analog";
  unit: string;
  first: number;
  period: [number, number];
  count: number;
  blocks: number;
  /** Where the samples sit within a tick of the source's grid (FORMAT.md, "Times"). */
  phase?: [number, number];
  /** [index, tick, samples lost before it], and the run's phase in the grid's `1/d` ticks where
   * it is not 0. */
  breaks?: ([number, number, number] | [number, number, number, number])[];
  /** How many breaks the list pages hold, where they are in pages. */
  break_count?: number;
  lost_before?: number;
  lost_after?: number;
  coding: Coding;
  significant?: number;
}

/** A channel computed from analog channels (FORMAT.md, "Derived channels"). */
interface HeaderDerived extends HeaderTables {
  name: string;
  unit?: string;
  op: string;
  operands: string[];
  params?: Record<string, string>;
  significant?: number;
  requires?: string[];
}

/** The value one code step stands for, or null for a float channel. */
function resolution(coding: Coding): number | null {
  if (coding.type === "codes") return coding.scale;
  if (coding.type === "int") return coding.scale ? coding.scale[0] / coding.scale[1] : 1;
  return null;
}

/** A channel as the header states it (FORMAT.md, "Header"). */
type HeaderChannel = HeaderDigital | HeaderAnalog;

export interface Header {
  timebase: [number, number];
  length: number;
  channels: HeaderChannel[];
  derived?: HeaderDerived[];
  title?: string;
  meta?: Record<string, string>;
  sources: SourceHeader[];
  content_id: ContentId;
  /** The finest overview level's shift of a channel that states none (FORMAT.md, "Overview"). */
  overview_shift: number;
  /** How many annotation parts the recording holds, where it holds any. */
  annotation_parts?: number;
}

interface Sized {
  readonly size: number;
}

/** A page of a table, checked: its entries, a fixed count of numbers each. */
interface DecodedPage extends Sized {
  readonly entries: Float64Array;
}

/** Numbers a located page and a part row take (crates/wasm). */
const LOCATED = 7;
const PART = 6;

/** A line of an annotation part, as `partAnnotations` gives it: its id where it reads, and its
 * annotation or why it is left out; `past` the length, it claims no id. */
interface PartLine {
  readonly id?: string | null;
  readonly annotation?: CoreAnnotation;
  readonly left?: string;
  readonly past?: boolean;
}

/** An annotation part, read, each of its lines resolved alone, and a note naming what a later
 * minor version's lines held that this reader left out of them. */
interface PartRead extends Sized {
  readonly source: string;
  readonly lines: readonly PartLine[];
  readonly note?: string;
}

/** The annotation bundle as reading annotations a range at a time needs it. */
interface BundleRead {
  /** The hand-written file as JSON, and the full ids its refs name. */
  readonly hand: string;
  readonly refs: ReadonlySet<string>;
  /** The generator files, each its first line alone. */
  readonly names: string[];
  readonly texts: string[];
  /** Each generator's file's place in the sidecar's order, from 1, by the generator's name; null
   * where its first line breaks a rule, which leaves out every line of it. */
  readonly ranks: ReadonlyMap<string, number | null>;
}

/** A bundled sidecar's annotations as far as they are read (FORMAT.md, "Annotations"). */
export interface AnnotationsRead {
  /** In the sidecar's order: the hand-written file's, then each generator file's lines. */
  readonly list: CoreAnnotation[];
  /** What reading them left out, and why. */
  readonly problems: string[];
  /** What a sidecar of a later minor version holds that this reader leaves out (ANNOTATIONS.md,
   * "Versions"): not problems, since the rest reads as the file means it. */
  readonly notes: string[];
  /** Whether every part is read: until then a hand-written `ref` and the bundle's own problems
   * wait, since a ref resolves only once every part is read. */
  readonly complete: boolean;
  /** The roles, the stored view, the overlays and the persistence views the bundle declares, whole
   * before any part is read. */
  readonly roles: Role[];
  readonly view: StoredView | null;
  readonly overlays: DeclaredOverlay[];
  readonly persistences: DeclaredPersistence[];
  /** The analyses the bundle's `[[decode]]` tables give, whole before any part is read. */
  readonly analyses: Analysis[];
  /** The hand-written file's aliases of decoded items, each at the index it takes in `list`. */
  readonly pending: Waiting[];
  /** The bundle's generators' names, which no analysis takes, whole before any part is read. */
  readonly generators: string[];
}

/** The generator a bundled file's first line names, where it is a generator file's head. */
function generatorOf(text: string): string | null {
  try {
    const head: unknown = JSON.parse(text.split("\n", 1)[0]);
    if (head && typeof head === "object" && "format" in head && "source" in head && typeof head.source === "string") return head.source;
  } catch {
    // Not JSON: the hand-written resolver says what is wrong with the file.
  }
  return null;
}
/** Decoded blocks, pages and overview blocks of every recording the worker holds, by size. */
let cache = new LRUCache<string, Sized>({ maxSize: 192 << 20, sizeCalculation: (b) => b.size });

/** The module the page's recordings are read by, once one is open. */
let module: WasmApi | null = null;
let cacheBytes = 192 << 20;

/** Sizes the cache. Every recording's open asks for the page's size, so the same size changes
 * nothing; a new one keeps the entries that fit, the most recently used first. */
export function setCacheBytes(bytes: number): void {
  if (bytes === cacheBytes) return;
  cacheBytes = bytes;
  module?.setCacheBytes(bytes);
  const next = new LRUCache<string, Sized>({ maxSize: bytes, sizeCalculation: (b) => b.size });
  for (const key of cache.rkeys()) next.set(key, cache.peek(key)!);
  cache = next;
}

let nextId = 0;

/** A range of the file a request wants, and what it makes of the bytes. */
interface Want<T> {
  readonly key: string;
  readonly from: number;
  readonly to: number;
  readonly make: (bytes: Uint8Array) => T;
}

/**
 * Wanted ranges this close together share one read. A channel's next block follows its last one
 * in the file after the records other channels wrote meanwhile: 41 bytes when none did.
 */
const JOIN = 512;

/**
 * Runs `f` in a task of its own, after the current task and its microtasks. Not a timer: a query
 * waits for one at each step of its reads, and a timer waits at least 1 ms in Node, and 4 ms in a
 * browser once timers nest.
 */
function afterTask(f: () => void): void {
  const { port1, port2 } = new MessageChannel();
  port1.onmessage = () => {
    // An open port keeps Node running.
    port1.close();
    f();
  };
  port2.postMessage(null);
}

/** A range of the file's bytes, `[from, to)`. */
type Range = readonly [from: number, to: number];

const keyOf = ([from, to]: Range) => `${from}-${to}`;

/** A read of one or more ranges, shared by every request that waits on them. */
interface Flight {
  readonly ranges: readonly Range[];
  readonly result: Promise<Map<string, Uint8Array>>;
}

/**
 * Ranges of one recording's bytes, read for the requests that want them. The ranges every request
 * asks for in one turn are read together, and those lying close share one read: a view asks for each
 * of its channels apart, and Chromium starts a request to a URL only once the one before it has its
 * answer. A read in flight is shared by every request for its ranges. An abort stops waiting at once
 * and leaves the read going, and what it reads is kept (`landed`), so a window that takes the place
 * of an aborted one finds its bytes in flight or here, not read twice.
 */
class Reader {
  readonly #bytes: Bytes;
  readonly #landed: (from: number, bytes: Uint8Array) => void;
  readonly #flights = new Map<string, Flight>();
  /** The ranges asked for and not yet read, by key, until the turn ends. */
  readonly #queued = new Map<string, Range>();
  #turn: Promise<Map<string, Flight>> | null = null;

  constructor(bytes: Bytes, landed: (from: number, bytes: Uint8Array) => void) {
    this.#bytes = bytes;
    this.#landed = landed;
  }

  /** Resolves, once the ranges queued in this turn are in flight, with each one's flight by key. */
  #flush(): Promise<Map<string, Flight>> {
    this.#turn ??= new Promise((resolve) =>
      afterTask(() => {
        this.#turn = null;
        const order = [...this.#queued.values()].sort((a, b) => a[0] - b[0]);
        this.#queued.clear();
        const flown = new Map<string, Flight>();
        for (let i = 0; i < order.length; ) {
          let j = i + 1;
          let to = order[i][1];
          while (j < order.length && order[j][0] - to <= JOIN) to = Math.max(to, order[j++][1]);
          const f = this.#fly(order.slice(i, j), order[i][0], to);
          for (const r of f.ranges) flown.set(keyOf(r), f);
          i = j;
        }
        resolve(flown);
      }),
    );
    return this.#turn;
  }

  /** Reads `[from, to)`, which holds `ranges`. */
  #fly(ranges: readonly Range[], from: number, to: number): Flight {
    const result = (async () => {
      const bytes = await this.#bytes.read(from, to);
      if (bytes.length !== to - from) throw new Error(`${this.#bytes.name}: the file ends before byte ${to}`);
      const out = new Map<string, Uint8Array>();
      for (const r of ranges) {
        const part = bytes.subarray(r[0] - from, r[1] - from);
        this.#landed(r[0], part);
        out.set(keyOf(r), part);
      }
      return out;
    })();
    const flight: Flight = { ranges, result };
    for (const r of ranges) this.#flights.set(keyOf(r), flight);
    result.then(
      () => this.#land(flight),
      () => this.#land(flight),
    );
    return flight;
  }

  /** Takes a flight off the board once it lands: a failed read is tried afresh by the next request
   * for its ranges. */
  #land(flight: Flight): void {
    for (const k of flight.ranges.map(keyOf)) if (this.#flights.get(k) === flight) this.#flights.delete(k);
  }

  /** The bytes of each of `ranges`, in their order. */
  async get(ranges: readonly Range[], signal?: AbortSignal): Promise<Uint8Array[]> {
    if (signal?.aborted) throw aborted();
    const joined = new Set<Flight>();
    const fresh: string[] = [];
    for (const r of ranges) {
      const k = keyOf(r);
      const flying = this.#flights.get(k);
      if (flying) joined.add(flying);
      else {
        fresh.push(k);
        this.#queued.set(k, r);
      }
    }
    if (fresh.length > 0) {
      const flown = await this.#flush();
      if (signal?.aborted) throw aborted();
      for (const k of fresh) joined.add(flown.get(k)!);
    }
    const got = new Map<string, Uint8Array>();
    if (joined.size > 0) {
      const results = await new Promise<Map<string, Uint8Array>[]>((resolve, reject) => {
        const onAbort = () => reject(aborted());
        signal?.addEventListener("abort", onAbort, { once: true });
        Promise.all([...joined].map((f) => f.result)).then(
          (r) => {
            signal?.removeEventListener("abort", onAbort);
            resolve(r);
          },
          (e) => {
            signal?.removeEventListener("abort", onAbort);
            reject(e);
          },
        );
      });
      for (const m of results) for (const [k, v] of m) got.set(k, v);
    }
    return ranges.map((r) => got.get(keyOf(r))!);
  }
}

/** Numbers an entry of a list takes, as `listPage` gives them: a gap's `from`, `to`, level and 0,
 * or a break's index, tick, samples lost and phase. */
const ENTRY = 4;

/** A break from a list's entry at `i`. */
const breakAt = (e: Float64Array, i: number): Break => ({ index: e[i], tick: e[i + 1], lost: e[i + 2], ...(e[i + 3] !== 0 && { phase: e[i + 3] }) });

/** Pairs `[a, b, c, d, ...]` as `[[a, b], [c, d], ...]`. */
function pairs(r: Float64Array | number[]): [number, number][] {
  const out: [number, number][] = [];
  for (let i = 0; i + 1 < r.length; i += 2) out.push([r[i], r[i + 1]]);
  return out;
}

export class Opened {
  readonly header: Header;
  readonly info: RecordingInfo;
  readonly #rec: WasmRecording;
  readonly #id = nextId++;
  readonly #reader: Reader;
  readonly #bytes: Bytes;
  readonly #name: string;
  /** Each channel's and derived channel's mapping to the axis, and its start in source ticks. */
  readonly #maps: Mapping[];
  readonly #starts: number[];
  /** Each digital channel's gaps from the header, on the axis, the one from its start included. */
  readonly #gaps: (Gap[] | null)[];

  private constructor(rec: WasmRecording, fileLength: number, bytes: Bytes) {
    this.#rec = rec;
    this.#reader = new Reader(bytes, (from, b) => rec.keep(from, b));
    this.#bytes = bytes;
    this.#name = bytes.name;
    this.header = JSON.parse(rec.header) as Header;
    const h = this.header;
    const timebase = { num: h.timebase[0], den: h.timebase[1] };
    // Each source's `m` once: many channels share a source.
    const ms = h.sources.map((s) => mOf(timebase, s));
    /** Where a channel's source ticks lie on the axis: its source's origin and `m`, its offset. */
    const mapping = (c: HeaderShaped & { source: number }): Mapping => ({
      origin: h.sources[c.source].origin,
      offset: c.offset ?? 0,
      m: ms[c.source],
    });
    this.#maps = h.channels.map(mapping);
    // A channel's start in its source's ticks (FORMAT.md, "Header").
    this.#starts = h.channels.map((c) => c.kept?.[0] ?? -h.sources[c.source].origin);
    this.#gaps = h.channels.map((c, i) =>
      c.kind === "digital" && c.gap_count === undefined
        ? (c.gaps ?? []).map(([from, to, level]) => ({ from: axisTick(this.#maps[i], from), to: axisTick(this.#maps[i], to), level: level ? 1 : 0 }))
        : null,
    );
    const plain = (map: Mapping) => map.origin === 0 && map.offset === 0 && map.m.num === map.m.den;
    /** What a channel moved or trimmed states, for the details a page lists. */
    const shaped = (c: HeaderShaped) => ({
      ...(c.offset !== undefined && { offset: { ticks: c.offset, kind: c.offset_kind ?? "" } }),
      ...(c.kept && { kept: { from: c.kept[0], to: c.kept[1] } }),
    });
    const channels: Channel[] = h.channels.map((c, i) => {
      const map = this.#maps[i];
      // What this version can't read keeps its place and name (FORMAT.md, "Unavailable channels").
      const why = rec.unavailable(i);
      if (why !== undefined) return { kind: "unavailable", name: c.name, sourceName: c.source_name, source: c.source, why, end: h.length };
      if (c.kind === "digital") {
        // A gap from the channel's start says where its level is first known, and the others
        // are gaps in it.
        const first = this.#starts[i];
        const paged = c.gap_count !== undefined;
        const leading = !paged && c.gaps?.[0]?.[0] === first;
        const gaps = paged ? [] : this.#gaps[i]!.slice(leading ? 1 : 0);
        const start = axisTick(map, leading ? c.gaps![0][1] : first);
        return {
          ...shaped(c),
          kind: "digital",
          name: c.name,
          sourceName: c.source_name,
          source: c.source,
          end: axisTick(map, c.end),
          ...(start !== 0 && { start }),
          ...(gaps.length > 0 && { gaps }),
          ...(paged && { paged: true }),
          ...(!plain(map) && { map }),
        };
      }
      const period = { num: c.period[0], den: c.period[1] };
      const phase = c.phase && { num: c.phase[0], den: c.phase[1] };
      const paged = c.break_count !== undefined;
      const breaks: Break[] = (c.breaks ?? []).map(([index, tick, lost, phase]) => ({ index, tick, lost, ...(phase && { phase }) }));
      const runs = { first: c.first, period, phase, count: c.count, breaks, map };
      return {
        ...shaped(c),
        kind: "analog",
        name: c.name,
        sourceName: c.source_name,
        source: c.source,
        // Where the last sample's time ends: an analog channel can stop well before the capture
        // does. One whose breaks are in pages runs to the length until an answer reaches its end.
        end: paged ? h.length : dataEnd(runs, c.kept?.[1], h.length),
        ...(breaks.length > 0 && { breaks }),
        ...(paged && { paged: true }),
        ...(c.lost_before && { lostBefore: c.lost_before }),
        ...(c.lost_after && { lostAfter: c.lost_after }),
        ...(!plain(map) && { map }),
        unit: c.unit,
        first: c.first,
        period,
        ...(phase && { phase }),
        count: c.count,
        resolution: resolution(c.coding),
        ...(c.significant !== undefined && { significant: c.significant }),
      };
    });
    // A derived channel reads as an analog one after the stored channels, placed as its first
    // operand's samples are (they share first, period, count, breaks and losses).
    for (const [d, dc] of (h.derived ?? []).entries()) {
      const o = h.channels.length + d;
      const [a, b] = dc.operands.map((name) => channels.findIndex((c) => c.name === name));
      // The decoder checked that its operands name channels, which give its place.
      this.#maps.push(this.#maps[a] ?? IDENTITY);
      this.#starts.push(this.#starts[a] ?? 0);
      const why = rec.unavailable(o);
      if (why !== undefined) {
        channels.push({ kind: "unavailable", name: dc.name, sourceName: dc.name, why, end: h.length });
        continue;
      }
      const ca = channels[a];
      const cb = channels[b];
      if (ca?.kind !== "analog" || cb?.kind !== "analog") throw named("TickwaveNotRecording", `${bytes.name}: ${dc.name} is derived from channels it doesn't hold`);
      channels.push({
        ...ca,
        name: dc.name,
        sourceName: dc.name,
        unit: dc.unit ?? "",
        derived: { op: dc.op, operands: [...dc.operands] },
        resolution: rec.derivedStep(d) ?? null,
        ...(dc.significant !== undefined ? { significant: dc.significant } : { significant: undefined }),
      });
    }
    this.info = {
      title: h.title ?? bytes.name,
      timebase,
      length: h.length,
      channels,
      bytes: fileLength,
      contentId: h.content_id,
      sources: h.sources,
      ...(h.meta && { meta: h.meta }),
      ...(rec.bundleRange().length > 0 && { bundled: true }),
      ...(rec.decodeRecorded() && { decodeRecorded: true }),
    };
  }

  /** Reads the footer: the file's last bytes, then the rest of it if the trailer places it
   * earlier, and parses it once. */
  static async open(api: WasmApi, bytes: Bytes, firstRead = FIRST_READ, maxDecoded?: number, signal?: AbortSignal): Promise<Opened> {
    let { bytes: tail, size } = await bytes.tail(firstRead, signal);
    const notRecording = (e: unknown) => named("TickwaveNotRecording", `${bytes.name}: ${e instanceof Error ? e.message : e}`);
    const footerStart = (t: Uint8Array) => {
      try {
        return api.footerStart(t, size);
      } catch (e) {
        throw notRecording(e);
      }
    };
    let first: number;
    try {
      first = api.footerStart(tail, size);
    } catch (e) {
      // A recording's start with no trailer at its end was cut off, and a repair finishes it. A
      // start that doesn't read leaves the trailer's refusal to say what it can.
      const head = tail.length >= size ? tail : await bytes.read(0, Math.min(MAGIC_LEN, size), signal).catch((r: unknown) => (isAbort(r) ? Promise.reject(r) : null));
      if (head && api.cutOff(head, tail)) throw named("TickwaveUnfinished", `${bytes.name}: the recording has no footer: it was cut off, or is still being written`);
      throw notRecording(e);
    }
    for (let from = size - tail.length, need = first; need < from; from = size - tail.length, need = footerStart(tail)) {
      const more = await bytes.read(need, from, signal);
      if (more.length !== from - need) throw new Error(`${bytes.name}: the file changed while it was read`);
      tail = join(more, tail);
    }
    let rec: WasmRecording;
    if (module !== api) (module = api).setCacheBytes(cacheBytes);
    try {
      rec = new api.Recording(tail, size, maxDecoded);
    } catch (e) {
      throw notRecording(e);
    }
    return new Opened(rec, size, bytes);
  }

  /** A copy of the file's end as the open read it, `[from, size)`, for the decode worker to take
   * in place of reading it again; null for a local file. */
  tail(): { from: number; bytes: Uint8Array; size: number } | null {
    const end = this.#bytes instanceof HttpBytes ? this.#bytes.end : null;
    // What it holds of the end runs to the file's last byte.
    return end && { from: end.from, bytes: end.bytes.slice(), size: end.from + end.bytes.length };
  }

  /** What `ask` gives of the recording once the bytes it needs are here: undefined says it lacks
   * some, which `missing` names, and it is asked again once they are read. The request holds on to
   * all it read until then, and hands in what the module let go of meanwhile. */
  async #ask<T>(ask: () => T | undefined, signal?: AbortSignal): Promise<T> {
    if (signal?.aborted) throw aborted();
    const mine = new Map<string, [number, Uint8Array]>();
    for (;;) {
      for (const [from, bytes] of mine.values()) if (!this.#rec.holds(from, from + bytes.length)) this.#rec.hand(from, bytes);
      const got = ask();
      if (got !== undefined) return got;
      const lacks = pairs(this.#rec.missing());
      if (lacks.length === 0 || lacks.some((r) => mine.has(keyOf(r)))) throw new Error(`${this.#name}: a read stopped short of its bytes`);
      const bytes = await this.#reader.get(lacks, signal);
      lacks.forEach((r, i) => mine.set(keyOf(r), [r[0], bytes[i]]));
    }
  }

  /** What each of `wants` makes, from the cache or read, in their order. */
  async #made<T extends Sized>(wants: readonly Want<T>[], signal?: AbortSignal): Promise<T[]> {
    const got = new Map<string, T>();
    const lacks = new Map<string, Want<T>>();
    for (const w of wants) {
      const cached = cache.get(w.key) as T | undefined;
      if (cached) got.set(w.key, cached);
      else lacks.set(w.key, w);
    }
    const bytes = await this.#reader.get([...lacks.values()].map((w) => [w.from, w.to]), signal);
    [...lacks.values()].forEach((w, i) => {
      const made = w.make(bytes[i]);
      cache.set(w.key, made);
      got.set(w.key, made);
    });
    return wants.map((w) => got.get(w.key)!);
  }

  /** The pages of a table that hold keys `[k0, k1)`, located through its directories, which are
   * fetched as the look-up asks for them. */
  async #located(look: () => Float64Array | undefined, signal?: AbortSignal): Promise<Float64Array[]> {
    let asked = "";
    for (;;) {
      const pages = look();
      if (pages) {
        const out: Float64Array[] = [];
        for (let i = 0; i < pages.length; i += LOCATED) out.push(pages.subarray(i, i + LOCATED));
        return out;
      }
      const ranges = pairs(this.#rec.missing());
      // Each round hands in a directory one depth further down, or the look-up has stalled.
      if (ranges.length === 0 || JSON.stringify(ranges) === asked) throw new Error(`${this.#name}: a look-up stopped short of its pages`);
      asked = JSON.stringify(ranges);
      const dirs = await this.#made(
        ranges.map(([from, to]) => ({ key: `${this.#id} d${from}`, from, to, make: (bytes: Uint8Array) => ({ bytes: bytes.slice(), size: 64 + bytes.length }) })),
        signal,
      );
      // The decoder keeps what it is handed, so the next look-up finds it there.
      dirs.forEach((d, i) => this.#rec.addDirectory(ranges[i][0], d.bytes));
    }
  }

  /** The located pages `at`, each checked by `parse` and kept under `key`. */
  #pages(at: Float64Array[], key: (j: number) => string, parse: (at: Float64Array, bytes: Uint8Array) => Float64Array, signal?: AbortSignal): Promise<DecodedPage[]> {
    return this.#made(
      at.map((p) => ({
        key: key(p[0]),
        from: p[1],
        to: p[1] + p[2],
        make: (bytes: Uint8Array): DecodedPage => {
          const entries = parse(p, bytes);
          return { entries, size: 64 + entries.byteLength };
        },
      })),
      signal,
    );
  }

  /** Throws, saying why, for a channel this version can't read: nothing of it is fetched. */
  #readable(channel: number): void {
    const c = this.info.channels[channel];
    if (c?.kind === "unavailable") throw new RangeError(c.why);
  }

  /** Throws where channel `channel` is not digital, or can't be read. */
  #digital(channel: number): void {
    this.#readable(channel);
    if (this.info.channels[channel]?.kind !== "digital") throw new RangeError(`channel ${channel} is not digital`);
  }

  /** What an answer for channel `o` carries of its gaps or breaks, from the module's numbers. */
  #listing(o: number, listed: Float64Array): Listed {
    const last = listed[listed.length - 1];
    const known = !Number.isNaN(last);
    const entries = Array.from({ length: (listed.length - 1) / ENTRY }, (_, i) => ENTRY * i);
    if (this.info.channels[o].kind === "digital") {
      const gaps = entries.map((i): Gap => ({ from: listed[i], to: listed[i + 1], level: listed[i + 2] ? 1 : 0 }));
      return { gaps, ...(known && { start: last }) };
    }
    return { breaks: entries.map((i) => breakAt(listed, i)), ...(known && { end: last }) };
  }

  async edges(channel: number, start: number, end: number, signal?: AbortSignal): Promise<Edges> {
    this.#digital(channel);
    const { level, ticks, listed } = await this.#ask(() => this.#rec.edges(channel, start, end), signal);
    return { level, ticks, ...(listed && { listed: this.#listing(channel, listed) }) };
  }

  /**
   * `periodStats` of digital channel `channel`'s edges in `[start, end)`, read as `edges` reads
   * them, every block the span meets, but never joined: the module counts them in one pass, then in
   * a second, over the same blocks again, where it wants one. The blocks go in groups of at most
   * `groupEdges` edges by their first edges' places (a block alone may hold more), a group's reads
   * out together, as `edges` sends a span's; the next group's go out while one is counted.
   * `limits` are for a test.
   */
  async periods(
    channel: number,
    start: number,
    end: number,
    signal?: AbortSignal,
    limits: { distinctAtMost?: number; groupEdges?: number } = {},
  ): Promise<PeriodStats | null> {
    const { distinctAtMost = DISTINCT_AT_MOST, groupEdges = PIECE_EDGES } = limits;
    this.#digital(channel);
    // Freed with the collector where a read fails: the next group's may still be on its way to it.
    const periods = await this.#ask(() => this.#rec.periods(channel, start, end, groupEdges, distinctAtMost), signal);
    const read = (g: number) => this.#ask(() => this.#rec.readPeriods(periods, g), signal);
    const { groups } = periods;
    do {
      let next = groups > 0 ? read(0) : null;
      for (let g = 0; g < groups; g++) {
        await next;
        if (g + 1 < groups) {
          next = read(g + 1);
          // Awaited with the next group; a throw before then would leave it unhandled.
          next.catch(() => {});
        }
        periods.count();
      }
    } while (periods.passed());
    const stats = periods.stats();
    periods.free();
    return stats;
  }

  /** How many of digital channel `channel`'s edges lie in `[start, end)`, from the index: each
   * block's first edge's place among the channel's edges, and the edges of the blocks holding
   * the span's two ends, decoded (FORMAT.md, "Index"). */
  async edgeCount(channel: number, start: number, end: number, signal?: AbortSignal): Promise<number> {
    this.#digital(channel);
    return this.#ask(() => this.#rec.edgeCount(channel, start, end), signal);
  }

  async samples(channel: number, start: number, end: number, signal?: AbortSignal): Promise<Samples> {
    this.#readable(channel);
    if (this.info.channels[channel]?.kind !== "analog") throw new RangeError(`channel ${channel} is not analog`);
    const { first, values, runs, listed } = await this.#ask(() => this.#rec.samples(channel, start, end), signal);
    return { first, values, runs, ...(listed && { listed: this.#listing(channel, listed) }) };
  }

  /**
   * The coarsest level no coarser than `maxBucket`, or null: the strip, from the footer, or a finer
   * one read from its overview blocks. With no limit it is the strip alone, which carries no
   * `listed`.
   */
  async overview(channel: number, start: number, end: number, maxBucket: number, signal?: AbortSignal): Promise<DigitalOverview | AnalogOverview | null> {
    this.#readable(channel);
    const read = await this.#ask(() => this.#rec.overview(channel, start, end, maxBucket), signal);
    if (!read) return null;
    const { listed, ...buckets } = read;
    return { ...buckets, ...(listed && { listed: this.#listing(channel, listed) }) };
  }

  /** The annotation bundle's files, by name, read the first time they are asked for and kept in
   * the cache; null for a recording that bundles none. */
  async bundle(signal?: AbortSignal): Promise<Record<string, string> | null> {
    const range = this.#rec.bundleRange();
    if (range.length === 0) return null;
    const [b] = await this.#made(
      [{ key: `${this.#id} a`, from: range[0], to: range[1], make: (b: Uint8Array) => ({ files: JSON.parse(this.#rec.bundleFiles(b)) as Record<string, string>, size: 64 + b.length }) }],
      signal,
    );
    return b.files;
  }

  /** The parts read so far, by row. */
  readonly #parts = new Map<number, PartRead>();
  #bundleRead: Promise<BundleRead | null> | null = null;

  /** The bundle as reading annotations needs it, read the first time asked; null without one. */
  #readBundle(): Promise<BundleRead | null> {
    // Read once for every caller, so none's abort ends another's read: it is one range.
    this.#bundleRead ??= (async () => {
      const files = await this.bundle();
      if (!files) return null;
      const hand = Object.keys(files).filter((n) => n.endsWith(".toml"));
      if (hand.length !== 1) throw new Error(`${this.#name}: the bundled sidecar has ${hand.length} TOML files, not one`);
      const { json } = handJson(files[hand[0]], hand[0]);
      const names = Object.keys(files).filter((n) => n !== hand[0]);
      return this.#withHand(json, names, names.map((n) => files[n]));
    })();
    this.#bundleRead.catch(() => (this.#bundleRead = null));
    return this.#bundleRead;
  }

  /** The bundle as reading annotations needs it, with `json` its hand-written file: the full ids
   * that file's refs name, and each generator's file's rank in the order it includes them. */
  #withHand(json: string, names: string[], texts: string[]): BundleRead {
    const refs = new Set<string>();
    const entries: unknown = (JSON.parse(json) as { annotation?: unknown }).annotation;
    for (const a of Array.isArray(entries) ? entries : []) if (a && typeof a === "object" && typeof a.ref === "string") refs.add(a.ref);
    // The files' order and which are kept come from resolving the file apart, refs aside.
    const apart = JSON.parse(this.#rec.resolveBundled(json, names, texts, "[]")) as { files: { name: string; kept: boolean }[] };
    const rank = new Map(apart.files.map((f, i) => [f.name, f.kept ? i + 1 : null]));
    const ranks = new Map<string, number | null>();
    names.forEach((name, i) => {
      const source = generatorOf(texts[i]);
      if (source === null) return;
      if (ranks.has(source)) throw new Error(`${this.#name}: the annotation bundle holds two files of generator ${JSON.stringify(source)}`);
      ranks.set(source, rank.get(name) ?? null);
    });
    return { hand: json, refs, names, texts, ranks };
  }

  /** The bundled sidecar's hand-written file, by name; null for a recording that bundles none. */
  async bundleHand(signal?: AbortSignal): Promise<{ name: string; text: string } | null> {
    const files = await this.bundle(signal);
    if (!files) return null;
    const hand = Object.keys(files).filter((n) => n.endsWith(".toml"));
    if (hand.length !== 1) throw new Error(`${this.#name}: the bundled sidecar has ${hand.length} TOML files, not one`);
    return { name: hand[0], text: files[hand[0]] };
  }

  /** The annotations of a sidecar whose hand-written file is `text` and whose includes are the
   * bundle's files, each with every annotation part's lines, read as the bundled sidecar's own
   * are: a file it includes that the bundle doesn't hold is among the problems. Null for a
   * recording that bundles none. */
  async textAnnotations(text: string, signal?: AbortSignal): Promise<AnnotationsRead | null> {
    const b = await this.#readBundle();
    if (!b) return null;
    const { json } = handJson(text, "the TOML file");
    await this.annotations(null, signal);
    return this.#gathered(this.#withHand(json, b.names, b.texts));
  }

  /**
   * The bundled annotations as a reader that reads a range at a time has them (FORMAT.md,
   * "Annotations"): the hand-written file's, and the lines of every part read so far, with those
   * of the parts whose span meets ticks `span` read now; of every part where `span` is null, and
   * of none more where it is empty. Null for a recording that bundles none. A part that repeats
   * an id a part read before it in the parts' order gave is left out, so a part not read can leave
   * a repeat in.
   */
  async annotations(span: readonly [number, number] | null, signal?: AbortSignal): Promise<AnnotationsRead | null> {
    const b = await this.#readBundle();
    if (!b) return null;
    // Rows may pass the length, and start before 0 only in a crafted file: every tick a double holds.
    const [lo, hi] = span ?? [-(2 ** 53), 2 ** 53];
    if (hi <= lo) return this.#gathered(b);
    const at = await this.#located(() => this.#rec.partPages(lo, hi), signal);
    const pages = await this.#pages(at, (j) => `${this.#id} p${j}`, (p, bytes) => this.#rec.partPage(p, bytes), signal);
    const rows: Float64Array[] = [];
    for (const { entries } of pages) {
      for (let i = 0; i < entries.length; i += PART) {
        // A part meets the span where it starts before the span's end and ends at or after its start.
        if (entries[i + 4] < hi && entries[i + 5] >= lo && !this.#parts.has(entries[i])) rows.push(entries.subarray(i, i + PART));
      }
    }
    const read = await this.#made(
      rows.map((r) => ({
        key: `${this.#id} a${r[0]}`,
        from: r[1],
        to: r[1] + r[2],
        make: (frame: Uint8Array): PartRead => ({ ...(JSON.parse(this.#rec.partAnnotations(r, frame, b.names, b.texts)) as Omit<PartRead, "size">), size: 64 + 2 * r[3] }),
      })),
      signal,
    );
    rows.forEach((r, i) => this.#parts.set(r[0], read[i]));
    return this.#gathered(b);
  }

  /** The annotations of the bundle and the parts read so far. */
  #gathered(b: BundleRead): AnnotationsRead {
    const problems: string[] = [];
    const notes = new Set<string>();
    const generated: { order: [number, number, number]; a: CoreAnnotation }[] = [];
    const claimed = new Set<string>();
    for (const row of [...this.#parts.keys()].sort((x, y) => x - y)) {
      const part = this.#parts.get(row)!;
      const rank = b.ranks.get(part.source);
      if (rank === undefined) throw new Error(`${this.#name}: an annotation part of generator ${JSON.stringify(part.source)}, which has no file in the bundle`);
      if (part.note !== undefined && rank !== null) notes.add(part.note);
      part.lines.forEach((line, n) => {
        if (line.past) {
          problems.push(line.left!);
          return;
        }
        if (line.id != null) {
          const id = `${part.source}\n${line.id}`;
          if (claimed.has(id)) {
            problems.push(`${part.source}/${line.id}: an id its generator has given already`);
            return;
          }
          claimed.add(id);
        }
        // A file whose first line breaks a rule: the bundle's problems name it.
        if (rank === null) return;
        if (line.annotation) generated.push({ order: [rank, row, n], a: line.annotation });
        else problems.push(line.left!);
      });
    }
    generated.sort((x, y) => x.order[0] - y.order[0] || x.order[1] - y.order[1] || x.order[2] - y.order[2]);
    const complete = this.#parts.size === (this.header.annotation_parts ?? 0);
    // A ref resolves once every part is read: a part not read can hold its target's id first.
    const targets = complete ? generated.filter((g) => b.refs.has(g.a.id)).map((g) => g.a) : [];
    const apart = JSON.parse(this.#rec.resolveBundled(b.hand, b.names, b.texts, JSON.stringify(targets))) as {
      annotations: { place: number; annotation: CoreAnnotation }[];
      pending: Waiting[];
      analyses: Analysis[];
      generators: string[];
      problems: string[];
      notes: string[];
      roles: Role[];
      view: StoredView | null;
      overlays: DeclaredOverlay[];
      persistences: DeclaredPersistence[];
    };
    if (complete) problems.push(...apart.problems);
    const placed = apart.annotations.sort((x, y) => x.place - y.place);
    const hand = placed.map((h) => h.annotation);
    // From its place in the hand-written file to the index it takes in the list, as a sidecar
    // resolved whole gives it.
    const pending = apart.pending.map((w, before) => ({ place: placed.filter((h) => h.place < w.place).length + before, alias: w.alias }));
    return { list: [...hand, ...generated.map((g) => g.a)], problems, notes: [...apart.notes, ...notes], complete, roles: apart.roles, view: apart.view, overlays: apart.overlays, persistences: apart.persistences, analyses: apart.analyses, pending, generators: apart.generators };
  }

  /** Resolves a sidecar (the hand-written file as JSON, and the files it includes) against this recording. */
  resolveAnnotations(hand: string, names: string[], texts: string[], recordingFile: string | null): string {
    return this.#rec.resolveAnnotations(hand, names, texts, recordingFile);
  }
}
