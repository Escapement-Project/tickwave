// A recording opened through the WASM decoder: its footer parsed once, then for each channel a
// view asks for, the pages of its index and its list pages for the span asked, and the blocks and
// overview blocks they place, fetched by range and decoded on demand, kept in an LRU. Runs in the
// worker; the unit tests run it in Node.

import type { Pairs, PulseLengths, Recording as WasmRecording, Totals } from "../../../crates/wasm/pkg/escapement_tickwave_wasm.js";
import type { PairsAsk, PairsPast, PairsRead, TotalsAsk, TotalsRead } from "../pairs.ts";
import { DISTINCT_AT_MOST, formatValue, PIECE_EDGES, type Cycles, type CyclesAsk } from "../readouts.ts";
import type { Grid } from "../render/columns.ts";
import type { DotsAsk, DotsDrawn, Pulse, PulseAsk } from "../render/lengths.ts";
import {
  aborted,
  axisTick,
  dataEnd,
  IDENTITY,
  isAbort,
  joined,
  named,
  type AnalogChannel,
  type AnalogOverview,
  type Break,
  type Channel,
  type ChannelLevels,
  type ContentId,
  type Crossing,
  type CrossingTrace,
  type DigitalOverview,
  type Edges,
  type Gap,
  type Level,
  type Listed,
  type Mapping,
  mOf,
  type RecordingInfo,
  type Rests,
  type Samples,
  type SourceHeader,
  type SpanStatistics,
  type Swings,
  type Thresholds,
  workedOut,
} from "../source.ts";
import type { Analysis, Called, CoreAnnotation, DeclaredOverlay, DeclaredPersistence, StoredView, Waiting } from "../annotations.ts";
import type { Role } from "../roles.ts";
import { tr } from "../tr.ts";
import { HttpBytes, join, type Bytes } from "./bytes.ts";
import type { FileTail } from "./client.ts";
import { handJson } from "./hand.ts";
import { Budget, faulted, type Module, type Tenant, type WasmApi } from "./instances.ts";
import { FIRST_READ } from "./protocol.ts";

/** How long a request that goes over a channel may go on before the others have their turn. */
const TURN_MS = 40;

/** The length of the magic a recording starts with. */
const MAGIC_LEN = 8;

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
  levels?: ChannelLevels;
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
  if (coding.type === "codes") return Math.abs(coding.scale);
  if (coding.type === "int") return coding.scale ? Math.abs(coding.scale[0] / coding.scale[1]) : 1;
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
  readonly called: Called[];
  /** The analyses the bundle's `[[decode]]` tables give, whole before any part is read. */
  readonly analyses: Analysis[];
  /** The hand-written file's aliases of decoded items, each at the index it takes in `list`. */
  readonly pending: Waiting[];
  /** The bundle's generators' names, which no analysis takes, whole before any part is read. */
  readonly generators: string[];
}

/** What the page's recordings keep between them of what they decoded and read. */
const budget = new Budget(192 << 20);

/** Sizes what the page's recordings keep between them of what they decoded and read. Every recording's
 * open asks for the page's size, so the same size changes nothing. */
export function setCacheBytes(bytes: number): void {
  budget.resize(bytes);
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
  /** The requests that hold on to its bytes until they have their answers. */
  users: number;
  landed: boolean;
}

/**
 * Ranges of one recording's bytes, read for the requests that want them. The ranges every request
 * asks for in one turn are read together, and those lying close share one read: a view asks for each
 * of its channels apart, and Chromium starts a request to a URL only once the one before it has its
 * answer. A read is shared by every request for its ranges, while it is in flight and after, for as
 * long as one of them holds on to it. An abort stops waiting at once and leaves the read going, and
 * what it reads is kept (`landed`), so a window that takes the place of an aborted one finds its
 * bytes in flight or here, not read twice.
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
    const flight: Flight = { ranges, result, users: 0, landed: false };
    for (const r of ranges) this.#flights.set(keyOf(r), flight);
    result.then(
      () => {
        flight.landed = true;
        if (flight.users === 0) this.#clear(flight);
      },
      // A failed read is tried afresh by the next request for its ranges.
      () => this.#clear(flight),
    );
    return flight;
  }

  /** Takes a flight off the board. */
  #clear(flight: Flight): void {
    for (const k of flight.ranges.map(keyOf)) if (this.#flights.get(k) === flight) this.#flights.delete(k);
  }

  /** Lets go of the flights a request held on to. */
  release(held: ReadonlySet<Flight>): void {
    for (const f of held) if (--f.users === 0 && f.landed) this.#clear(f);
  }

  /** The bytes of each of `ranges`, in their order. The flights that bring them join `held`, which
   * the request releases once it has its answer. */
  async get(ranges: readonly Range[], held: Set<Flight>, signal?: AbortSignal): Promise<Uint8Array[]> {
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
    for (const f of joined) {
      if (held.has(f)) continue;
      held.add(f);
      f.users++;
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

/** Whether two source ticks can share an axis tick, so a channel mapped by `map` states its source
 * ticks beside them. */
const shares = (map: Mapping): boolean => map.m.num < map.m.den;

/** A gap from source tick `from` to `to`, on the axis. */
function gapOn(map: Mapping, from: number, to: number, level: boolean): Gap {
  return { from: axisTick(map, from), to: axisTick(map, to), level: level ? 1 : 0, ...(shares(map) && { sourceTicks: [from, to] as const }) };
}

/** What a recording's footer takes to be parsed again: the file's end that holds it, and the open's
 * settings. */
interface Footer {
  readonly tail: Uint8Array;
  readonly size: number;
  readonly maxDecoded: number | undefined;
}

/** A recording in an instance of the module. */
interface Awake {
  readonly api: WasmApi;
  readonly rec: WasmRecording;
  /** Whether it holds every annotation part read so far. */
  parts: boolean;
}

/** A read of recording `name` that a fault in the module ended, as `e`. */
const fault = (name: string, e: unknown) => named("TickwaveFault", `${name}: the decoder stopped on it (${e instanceof Error ? e.message : e})`);

/** Pairs of edges as they are read in the instance `rec`: `read` stretches of them, of which the page
 * was `given` so many, and the bytes of the next on their way. */
interface PairsHeld {
  readonly rec: WasmRecording;
  readonly pairs: Pairs;
  read: number;
  given: number;
  next: Promise<boolean> | null;
}

interface TotalsHeld {
  readonly rec: WasmRecording;
  readonly totals: Totals;
}

/** What is read a turn at a time, as it is in the instance that has it, and what makes it in another
 * where that one is gone. */
interface InTurns<Held> {
  held: Promise<Held>;
  readonly again: (was: Held) => Promise<Held>;
}

export class Opened implements Tenant {
  readonly header: Header;
  readonly info: RecordingInfo;
  readonly #module: Module;
  readonly #footer: Footer;
  /** Its instance, null while it sleeps: `#rec` makes it another from the footer it keeps. */
  #awake: Awake | null;
  /** The requests reading it, and whether it closes once they have their answers. */
  #requests = 0;
  #closing = false;
  readonly #reader: Reader;
  readonly #bytes: Bytes;
  readonly #name: string;
  /** Each channel's and derived channel's mapping to the axis, and its start in source ticks. */
  readonly #maps: Mapping[];
  readonly #starts: number[];

  private constructor(module: Module, awake: Awake, footer: Footer, bytes: Bytes) {
    const { rec, api } = awake;
    [this.#module, this.#footer, this.#awake] = [module, footer, awake];
    this.#reader = this.#readerOf(bytes);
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
        const gaps = paged ? [] : (c.gaps ?? []).slice(leading ? 1 : 0).map(([from, to, level]) => gapOn(map, from, to, level));
        const own = leading ? c.gaps![0][1] : first;
        const start = axisTick(map, own);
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
          ...(c.levels && { levels: c.levels }),
          ...(shares(map) && { sourceTicks: [own, c.end] as const }),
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
        statistics: rec.statisticsNames(i),
      };
    });
    // A derived channel reads as an analog one after the stored channels, placed as its first
    // operand's samples are (they share first, period, count, breaks and losses).
    for (const [d, dc] of (h.derived ?? []).entries()) {
      const o = h.channels.length + d;
      const over = dc.operands.map((name) => channels.findIndex((c) => c.name === name));
      const [a] = over;
      // The decoder checked that its operands name channels, which give its place.
      this.#maps.push(this.#maps[a] ?? IDENTITY);
      this.#starts.push(this.#starts[a] ?? 0);
      const why = rec.unavailable(o);
      if (why !== undefined) {
        channels.push({ kind: "unavailable", name: dc.name, sourceName: dc.name, why, end: h.length });
        continue;
      }
      const ca = channels[a];
      if (ca?.kind !== "analog" || over.some((i) => channels[i]?.kind !== "analog")) throw named("TickwaveNotRecording", `${bytes.name}: ${dc.name} is derived from channels it doesn't hold`);
      channels.push({
        ...ca,
        name: dc.name,
        sourceName: dc.name,
        unit: dc.unit ?? "",
        derived: { op: dc.op, operands: [...dc.operands] },
        resolution: rec.derivedStep(d) ?? null,
        significant: rec.derivedFigures(d),
        statistics: rec.statisticsNames(o),
      });
    }
    const recorded = rec.decodeRecorded();
    this.info = {
      title: h.title ?? bytes.name,
      timebase,
      length: h.length,
      channels,
      shown: api.shownNames(channels.map((c) => c.name), Uint32Array.from(workedOut(channels))),
      bytes: footer.size,
      contentId: h.content_id,
      sources: h.sources,
      ...(h.meta && { meta: h.meta }),
      ...(rec.bundled() && { bundled: true }),
      ...(recorded !== undefined && { decodeRecorded: recorded }),
    };
  }

  /** Reads the footer: the file's last bytes, then the rest of it if the trailer places it
   * earlier, and parses it once. */
  static async open(module: Module, bytes: Bytes, firstRead = FIRST_READ, maxDecoded?: number, signal?: AbortSignal): Promise<Opened> {
    let { bytes: tail, size } = await bytes.tail(firstRead, signal);
    const api = module();
    const notRecording = (e: unknown) => faulted(e) ? fault(bytes.name, e) : named("TickwaveNotRecording", `${bytes.name}: ${e instanceof Error ? e.message : e}`);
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
      // start that doesn't read leaves the trailer's refusal to say what it can, unless it shows that
      // the file has changed.
      const head = tail.length >= size ? tail : await bytes.read(0, Math.min(MAGIC_LEN, size), signal).catch((r: unknown) => (isAbort(r) || (r as Error).name === "TickwaveChanged" ? Promise.reject(r) : null));
      if (head && api.cutOff(head, tail)) throw named("TickwaveUnfinished", `${bytes.name}: ${tr("the recording has no footer: it was cut off, or is still being written")}`);
      throw notRecording(e);
    }
    for (let from = size - tail.length, need = first; need < from; from = size - tail.length, need = footerStart(tail)) {
      const more = await bytes.read(need, from, signal);
      if (more.length !== from - need) throw new Error(`${bytes.name}: ${tr("the file changed while it was read")}`);
      tail = join(more, tail);
    }
    const footer = { tail, size, maxDecoded };
    let rec: WasmRecording;
    try {
      rec = new api.Recording(tail, size, maxDecoded);
    } catch (e) {
      throw notRecording(e);
    }
    const r = new Opened(module, { api, rec, parts: false }, footer, bytes);
    budget.used(r);
    return r;
  }

  /** What reads the file for it. Not made in the constructor, whose scope holds the first instance: a
   * function made there would hold that for as long as the recording is open. */
  #readerOf(bytes: Bytes): Reader {
    return new Reader(bytes, (from, b) => this.#awake && this.#in((rec) => rec.keep(from, b)));
  }

  /** The recording in its instance, a new one where it has none. */
  get #rec(): WasmRecording {
    if (!this.#awake) {
      const { tail, size, maxDecoded } = this.#footer;
      const api = this.#module();
      this.#awake = { api, rec: new api.Recording(tail, size, maxDecoded), parts: false };
      budget.used(this);
    }
    return this.#awake.rec;
  }

  /** What `f` gives of the recording. A fault inside the module ends the instance, and the next read
   * has another. */
  #in<T>(f: (rec: WasmRecording) => T): T {
    try {
      return f(this.#rec);
    } catch (e) {
      if (!faulted(e)) throw e;
      // Nothing more is asked of it, not even to free what it holds.
      this.#awake = null;
      budget.left(this);
      throw fault(this.#name, e);
    }
  }

  memory(): number {
    return this.#awake?.api.memory() ?? 0;
  }

  get busy(): boolean {
    return this.#requests > 0;
  }

  keep(bytes: number): void {
    this.#awake?.api.setCacheBytes(bytes);
  }

  /** Drops the instance, and with it all it decoded, read and grew to. The next read makes another,
   * with no request for it. */
  sleep(): void {
    // Freed at once: the glue would have the collector come round again for it.
    this.#awake?.rec.free();
    this.#awake = null;
    // What they hold is the instance's.
    this.#lengths.clear();
  }

  /** Drops the instance now that no element shows the recording, or once the requests reading it have
   * their answers. One made after that wakes it. */
  close(): void {
    this.#closing = this.busy;
    if (this.busy) return;
    this.sleep();
    // The bundle's text can take tens of megabytes. The spans stay: an answer holds what was read before.
    this.#hand = this.#fits = null;
    budget.left(this);
  }

  /** Runs `read`, whose requests want one instance between them: it stays awake until the last. */
  async #reading<T>(read: () => Promise<T>): Promise<T> {
    this.#requests++;
    this.#closing = false;
    try {
      return await read();
    } finally {
      this.#requests--;
      if (this.#closing) this.close();
      else if (this.#awake) budget.used(this);
    }
  }

  /** A copy of the file's end as the open read it, `[from, size)`, for the decode worker to take
   * in place of reading it again; null for a local file. */
  tail(): FileTail | null {
    if (!(this.#bytes instanceof HttpBytes)) return null;
    const { end, versions } = this.#bytes;
    // What it holds of the end runs to the file's last byte.
    return end && { from: end.from, bytes: end.bytes.slice(), size: end.from + end.bytes.length, versions: versions.known };
  }

  /** A copy of the file's bytes [from, to). */
  async read(from: number, to: number, signal?: AbortSignal): Promise<Uint8Array> {
    return (await this.#bytes.read(from, to, signal)).slice();
  }

  /** What `ask` gives of the recording once the bytes it needs are here: undefined says it lacks
   * some, which `missing` names, and it is asked again once they are read. The request holds on to
   * all it read until then, and hands in what the module let go of meanwhile. */
  #ask<T>(ask: (rec: WasmRecording) => T | undefined, signal?: AbortSignal): Promise<T> {
    return this.#reading(() => this.#asked(ask, signal));
  }

  async #asked<T>(ask: (rec: WasmRecording) => T | undefined, signal?: AbortSignal): Promise<T> {
    if (signal?.aborted) throw aborted();
    const mine = new Map<string, [number, Uint8Array]>();
    const flights = new Set<Flight>();
    try {
      for (;;) {
        const [got, missing] = this.#in((rec) => {
          for (const [from, bytes] of mine.values()) if (!rec.holds(from, from + bytes.length)) rec.hand(from, bytes);
          const got = ask(rec);
          return [got, got === undefined ? rec.missing() : null] as const;
        });
        if (missing === null) return got!;
        const lacks = pairs(missing);
        if (lacks.length === 0 || lacks.some((r) => mine.has(keyOf(r)))) throw new Error(`${this.#name}: a read stopped short of its bytes`);
        const bytes = await this.#reader.get(lacks, flights, signal);
        lacks.forEach((r, i) => mine.set(keyOf(r), [r[0], bytes[i]]));
      }
    } finally {
      this.#reader.release(flights);
    }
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
      const map = this.#maps[o];
      const gaps = entries.map((i) => gapOn(map, listed[i], listed[i + 1], listed[i + 2] !== 0));
      return { gaps, ...(known && { start: axisTick(map, last), ...(shares(map) && { sourceStart: last }) }) };
    }
    return { breaks: entries.map((i) => breakAt(listed, i)), ...(known && { end: last }) };
  }

  async edges(channel: number, start: number, end: number, signal?: AbortSignal): Promise<Edges> {
    this.#digital(channel);
    const { level, ticks, sourceTicks, listed } = await this.#ask((rec) => rec.edges(channel, start, end), signal);
    return { level, ticks, ...(sourceTicks && { sourceTicks }), ...(listed && { listed: this.#listing(channel, listed) }) };
  }

  /**
   * `cyclesOf` digital channel `channel`'s edges in `[start, closing)`, read as `edges` reads
   * them, every block the span meets, but never joined: the module counts them in one pass, then in
   * a second, over the same blocks again, where it wants one. The blocks go in groups of at most
   * `groupEdges` edges by their first edges' places (a block alone may hold more), a group's reads
   * out together, as `edges` sends a span's; the next group's go out while one is counted.
   * `limits` are for a test.
   */
  async cycles(
    channel: number,
    { from, start, end, closing }: CyclesAsk,
    signal?: AbortSignal,
    limits: { distinctAtMost?: number; groupEdges?: number } = {},
  ): Promise<Cycles> {
    const { distinctAtMost = DISTINCT_AT_MOST, groupEdges = PIECE_EDGES } = limits;
    this.#digital(channel);
    return this.#reading(async () => {
      // Freed with the collector where a read fails: the next group's may still be on its way to it.
      const [cycles, mine] = await this.#ask((rec) => {
        const cycles = rec.cycles(channel, start, end, closing, from === "fall", groupEdges, distinctAtMost);
        return cycles && ([cycles, rec] as const);
      }, signal);
      const counting = <T>(f: () => T) => this.#only(mine, "while it counted cycles", f);
      const read = (g: number) => this.#ask(counting(() => mine.readCycles(cycles, g)), signal);
      const { groups } = cycles;
      do {
        let next = groups > 0 ? read(0) : null;
        for (let g = 0; g < groups; g++) {
          await next;
          if (g + 1 < groups) {
            next = read(g + 1);
            // Awaited with the next group; a throw before then would leave it unhandled.
            next.catch(() => {});
          }
          this.#in(counting(() => cycles.count()));
        }
      } while (this.#in(counting(() => cycles.passed())));
      const stats = this.#in(counting(() => cycles.stats()));
      cycles.free();
      return stats;
    });
  }

  /** `f`, in the instance `mine` alone: what it goes on with goes with that, where another request's fault
   * ends it. */
  #only<T>(mine: WasmRecording, doing: string, f: () => T): (rec: WasmRecording) => T {
    return (rec) => {
      if (rec !== mine) throw fault(this.#name, doing);
      return f();
    };
  }

  /** Digital channels' pulses by how long they last, by the channel: of `parts`, those before `next` are
   * counted, in the instance `rec`. */
  readonly #lengths = new Map<number, { readonly rec: WasmRecording; readonly of: PulseLengths; readonly parts: Float64Array; next: number }>();

  /** Those of digital `channel` with all its parts counted, on from where a request that was given up left
   * off. */
  async #counted(channel: number, edges: number, signal?: AbortSignal) {
    this.#digital(channel);
    let l = this.#lengths.get(channel);
    if (!l || l.rec !== this.#awake?.rec) {
      l = await this.#ask((rec) => {
        const parts = rec.parts(channel, 0, this.info.length, edges);
        return parts && { rec, of: rec.pulseLengths(channel), parts, next: 0 };
      }, signal);
      this.#lengths.set(channel, l);
    }
    const { rec, of, parts, next } = l;
    const mine = l;
    await this.#inParts(channel, mine.rec, parts, next, (k) => {
      // Another request may have counted it since.
      if (mine.next > k) return true;
      const counted = rec.countLengths(of, parts[k], parts[k + 1]);
      if (counted) mine.next = k + 1;
      return counted;
    }, signal);
    return mine;
  }

  /** Has `read` go over `parts` of digital `channel` from the one at `k`, in the instance `rec`. A part's
   * bytes are asked for while the one before it is read, and other requests have their turn between. */
  async #inParts(channel: number, rec: WasmRecording, parts: Float64Array, k: number, read: (k: number) => boolean | undefined, signal?: AbortSignal): Promise<void> {
    const ask = (f: () => boolean | undefined) => this.#ask(this.#only(rec, "while it went over pulses", f), signal);
    const here = (k: number) => ask(() => k + 1 >= parts.length || rec.here(channel, parts[k], parts[k + 1]));
    let next = here(k);
    let turn = performance.now();
    for (; k + 1 < parts.length; k++) {
      await next;
      next = here(k + 1);
      // Awaited with its own part; a throw before then would leave it unhandled.
      next.catch(() => {});
      await ask(() => read(k));
      if (performance.now() - turn < TURN_MS) continue;
      await new Promise((go) => setTimeout(go));
      turn = performance.now();
    }
  }

  /** The dots of digital `channel`'s pulses, in parts of `edges` edges or so; null where it has none. */
  lengthDots(channel: number, { start, end, wide, tall, ratio, high, letters, widths }: DotsAsk, signal?: AbortSignal, edges = PIECE_EDGES): Promise<DotsDrawn | null> {
    return this.#reading(async () => {
      const { rec, of } = await this.#counted(channel, edges, signal);
      const only = <T>(f: () => T) => this.#only(rec, "while it drew pulses", f);
      const dots = this.#in(only(() => rec.pulseDots(of, start, end, wide, tall)));
      if (!dots) return null;
      const parts = await this.#ask(only(() => rec.parts(channel, Math.max(0, start), Math.min(this.info.length, end), edges)), signal);
      await this.#inParts(channel, rec, parts, 0, (k) => rec.fillDots(of, dots, parts[k], parts[k + 1]), signal);
      const drawn = await this.#ask(only(() => rec.drawnDots(of, dots, ratio, high, letters, widths)), signal);
      dots.free();
      return drawn;
    });
  }

  pulseNear(channel: number, { start, end, wide, tall, x, y, reach }: PulseAsk): Promise<Pulse | null> {
    return this.#reading(async () => {
      const { rec, of } = await this.#counted(channel, PIECE_EDGES);
      return this.#ask(this.#only(rec, "while it looked for a pulse", () => rec.pulseNear(of, start, end, wide, tall, x, y, reach)));
    });
  }

  /** The pairs being read, and what a channel comes to, by the number the page has for each. */
  readonly #pairs = new Map<number, InTurns<PairsHeld>>();
  readonly #totals = new Map<number, InTurns<TotalsHeld>>();
  #made = 0;

  /** Starts reading the pairs `ask` wants, in stretches of `edges` edges or so, and gives the number
   * `pairsOn` reads them by. */
  async pairs(ask: PairsAsk, edges = PIECE_EDGES): Promise<number> {
    const start = this.#pairing(ask, edges);
    const started = () => this.#ask((rec): PairsHeld | undefined => {
      const pairs = start(rec);
      return pairs && { rec, pairs, read: 0, given: 0, next: null };
    });
    const held = await started();
    this.#pairs.set(++this.#made, { held: Promise.resolve(held), again: (was) => this.#pairsAgain(started, was) });
    return this.#made;
  }

  /** What starts reading the pairs `ask` wants. */
  #pairing({ ends: [a, b], start, end, shape, lasting: [least, most] = [-Infinity, Infinity], by = "time" }: PairsAsk, edges: number): (rec: WasmRecording) => Pairs | undefined {
    for (const c of [a.channel, b.channel]) this.#digital(c);
    const shapes = Float64Array.from(shape.flatMap(({ channel, by, keep }) => [channel, by, ...(keep ?? [NaN, NaN])]));
    return (rec) => rec.pairs(a.channel, a.kind, b.channel, b.kind, start, end, shapes, edges, least, most, by);
  }

  /** Reads pairs `n` on, for `ms` or to their end, and gives what is read so far. The next stretch's
   * bytes are asked for while one is read. */
  pairsOn(n: number, signal?: AbortSignal, ms = 80): Promise<PairsRead> {
    return this.#inTurn(this.#pairs, n, async (p) => {
      const until = performance.now() + ms;
      while (!(await this.#pairsFurther(p, signal)) && performance.now() < until);
      return this.#pairsGiven(p);
    });
  }

  /** The pairs read so far, which a limit then parts. */
  #pairsGiven(p: PairsHeld): PairsRead {
    p.given = p.read;
    return p.rec.pairsSoFar(p.pairs);
  }

  pairsPast(n: number, floor: number, ceil: number): Promise<PairsPast | null> {
    return this.#inTurn(this.#pairs, n, (p) => p.rec.pairsPast(p.pairs, floor, ceil));
  }

  pairsUnder(n: number, times: Float64Array): Promise<Float64Array | null> {
    return this.#inTurn(this.#pairs, n, (p) => p.rec.pairsUnder(p.pairs, times));
  }

  /** Reads the next stretch of `p`, the bytes of the one after it asked for meanwhile. Whether it was
   * the last. */
  async #pairsFurther(p: PairsHeld, signal?: AbortSignal): Promise<boolean> {
    const only = (f: () => boolean | undefined) => this.#ask(this.#only(p.rec, "while it paired edges", f), signal);
    const fetch = (k: number) => only(() => p.rec.fetchPairs(p.pairs, k));
    await (p.next ?? fetch(p.read));
    p.next = fetch(p.read + 1);
    // Awaited with its own stretch; a throw before then would leave it unhandled.
    p.next.catch(() => (p.next = null));
    const done = await only(() => p.rec.readPairs(p.pairs));
    p.read++;
    return done;
  }

  /** Lets pairs `n` go: with the collector, as a stretch may still be on its way to them. */
  pairsClose(n: number): void {
    this.#pairs.delete(n);
  }

  /** What `f` gives of number `n` of `all` in the instance awake. Where the one that had it is gone, it
   * is made again first: pairs as far as the page has them, as what a limit parts is what it was last
   * given. */
  #inTurn<Held extends { readonly rec: WasmRecording }, T>(all: ReadonlyMap<number, InTurns<Held>>, n: number, f: (held: Held) => T | Promise<T>): Promise<T> {
    return this.#reading(async () => {
      for (;;) {
        const p = all.get(n);
        if (!p) throw new Error(`${this.#name}: number ${n} is not being read`);
        const { held } = p;
        const was = await held;
        if (was.rec === this.#awake?.rec) return this.#in(() => f(was));
        // Unless another request has begun to.
        if (p.held === held) p.held = p.again(was).catch((e: unknown) => ((p.held = held), Promise.reject(e)));
      }
    });
  }

  async #pairsAgain(start: () => Promise<PairsHeld>, { given }: PairsHeld): Promise<PairsHeld> {
    const p = await start();
    while (p.read < given) await this.#pairsFurther(p);
    if (given > 0) this.#pairsGiven(p);
    return p;
  }

  statistics(channel: number, start: number, end: number, atMost: number, signal?: AbortSignal): Promise<SpanStatistics> {
    return this.#ask(() => this.#rec.statistics(channel, start, end, atMost), signal);
  }

  figures(channel: number, figure: string, spans: Float64Array, atMost: number, signal?: AbortSignal): Promise<Float64Array> {
    return this.#ask((rec) => rec.figures(channel, figure, spans, atMost), signal);
  }

  /** Starts on what `ask` wants added up, and gives the number `totalsOn` goes on with it by. */
  async totals({ channel, over, atMost, kept }: TotalsAsk, edges = PIECE_EDGES): Promise<number> {
    const [spans, pairing] = over instanceof Float64Array ? [over, null] : [new Float64Array(), this.#pairing(over, edges)];
    // A pair is where the page has it, and the channel's samples where the recording does.
    const by = over instanceof Float64Array ? 0 : (over.shape.find((s) => s.channel === channel)?.by ?? 0);
    const start = () => this.#ask((rec): TotalsHeld | undefined => {
      const pairs = pairing?.(rec);
      return pairing && !pairs ? undefined : { rec, totals: rec.totals(channel, by, kept ? Float64Array.of(kept.from, kept.to) : new Float64Array(), atMost, spans, pairs) };
    });
    const held = await start();
    this.#totals.set(++this.#made, { held: Promise.resolve(held), again: start });
    return this.#made;
  }

  /** Goes on with totals `n` for `ms`, or to their end, and gives what they come to so far. */
  totalsOn(n: number, signal?: AbortSignal, ms = TURN_MS): Promise<TotalsRead> {
    return this.#inTurn(this.#totals, n, async ({ rec, totals }) => {
      const until = performance.now() + ms;
      const further = this.#only(rec, "while it added a channel up", () => rec.readTotals(totals));
      while (!(await this.#ask(further, signal)) && performance.now() < until);
      return this.#in(this.#only(rec, "while it added a channel up", () => rec.totalsSoFar(totals)));
    });
  }

  /** Lets totals `n` go: with the collector, as a turn may still be on its way to them. */
  totalsClose(n: number): void {
    this.#totals.delete(n);
  }

  swings(channel: number, [a, b]: readonly [string, string], start: number, end: number, atMost: number, signal?: AbortSignal): Promise<Swings> {
    const c = this.info.channels[channel] as AnalogChannel;
    const says = (value: number) => formatValue(value, c.resolution, c.unit, c.significant);
    return this.#ask(() => this.#rec.swings(channel, a, b, start, end, atMost, says), signal);
  }

  level(channel: number, text: string, shown: string): Level | null {
    return this.#rec.level(channel, text, shown) ?? null;
  }

  rests(channel: number, apart: number, signal?: AbortSignal): Promise<Rests | null> {
    return this.#ask((rec) => rec.rests(channel, apart), signal);
  }

  crossingTrace(channel: number, { low, high }: Thresholds, { x0, per, count, skip = 0 }: Grid, signal?: AbortSignal): Promise<CrossingTrace> {
    return this.#ask((rec) => rec.crossingTrace(channel, low, high, x0 + skip * per, per, count), signal);
  }

  crossingNear(channel: number, { low, high }: Thresholds, tick: number, within: number, signal?: AbortSignal): Promise<Crossing | null> {
    return this.#ask((rec) => rec.crossingNear(channel, low, high, tick, within), signal);
  }

  /** Counted over `samples` samples at a time, a few stretches' bytes asked for at once, and other requests
   * have their turn between. */
  async crossingCount(channel: number, { low, high }: Thresholds, signal?: AbortSignal, samples = 2 ** 17): Promise<number> {
    const { count } = this.info.channels[channel] as AnalogChannel;
    let [edges, next, turn] = [0, 0, performance.now()];
    const some = async () => {
      while (next < count) {
        const from = next;
        next += samples;
        const more = await this.#ask((rec) => rec.crossingCount(channel, low, high, from, from + samples), signal);
        edges += more;
        if (performance.now() - turn < TURN_MS) continue;
        await new Promise((go) => setTimeout(go));
        turn = performance.now();
      }
    };
    await Promise.all(Array.from({ length: 4 }, some));
    return edges;
  }

  /** How many of digital channel `channel`'s edges lie in `[start, end)`, from the index: each
   * block's first edge's place among the channel's edges, and the edges of the blocks holding
   * the span's two ends, decoded (FORMAT.md, "Index"). */
  async edgeCount(channel: number, start: number, end: number, signal?: AbortSignal): Promise<number> {
    this.#digital(channel);
    return this.#ask((rec) => rec.edgeCount(channel, start, end), signal);
  }

  async samples(channel: number, start: number, end: number, signal?: AbortSignal): Promise<Samples> {
    this.#readable(channel);
    if (this.info.channels[channel]?.kind !== "analog") throw new RangeError(`channel ${channel} is not analog`);
    const { first, values, runs, listed } = await this.#ask((rec) => rec.samples(channel, start, end), signal);
    return { first, values, runs, ...(listed && { listed: this.#listing(channel, listed) }) };
  }

  /**
   * The coarsest level no coarser than `maxBucket`, or null: the strip, from the footer, or a finer
   * one read from its overview blocks. With no limit it is the strip alone, which carries no
   * `listed`.
   */
  async overview(channel: number, start: number, end: number, maxBucket: number, signal?: AbortSignal): Promise<DigitalOverview | AnalogOverview | null> {
    this.#readable(channel);
    const read = await this.#ask((rec) => rec.overview(channel, start, end, maxBucket), signal);
    if (!read) return null;
    const { listed, ...buckets } = read;
    return { ...buckets, ...(listed && { listed: this.#listing(channel, listed) }) };
  }

  /** The annotation bundle's files, by name; null for a recording that bundles none. */
  async bundle(signal?: AbortSignal): Promise<Record<string, string> | null> {
    if (!this.info.bundled) return null;
    return JSON.parse(await this.#ask((rec) => rec.bundleFiles(), signal)) as Record<string, string>;
  }

  /** The bundled sidecar's files whole, by name, every annotation part read for them; null for a
   * recording that bundles none. */
  async sidecarFiles(signal?: AbortSignal): Promise<Record<string, string> | null> {
    if (!this.info.bundled) return null;
    return JSON.parse(await this.#ask((rec) => rec.sidecarFiles(), signal)) as Record<string, string>;
  }

  /** The bundled sidecar's hand-written file, by name; null for a recording that bundles none. */
  async bundleHand(signal?: AbortSignal): Promise<{ name: string; text: string } | null> {
    const files = await this.bundle(signal);
    if (!files) return null;
    const hand = Object.keys(files).filter((n) => n.endsWith(".toml"));
    if (hand.length !== 1) throw new Error(`${this.#name}: the bundled sidecar has ${hand.length} TOML files, not one`);
    return { name: hand[0], text: files[hand[0]] };
  }

  #hand: Promise<string | null> | null = null;
  #fits: Promise<void> | null = null;
  /** The spans whose annotation parts are read. */
  #spans: readonly (readonly [number, number])[] = [];

  /** The bundled hand-written file as JSON, read the first time asked; null without one. */
  #bundledHand(): Promise<string | null> {
    // Read once for every caller, so none's abort ends another's read: it is one range.
    this.#hand ??= this.bundleHand().then(async (hand) => {
      if (!hand) return null;
      return handJson(hand.text, hand.name).json;
    });
    this.#hand.catch(() => (this.#hand = null));
    return this.#hand;
  }

  /** The annotations of a sidecar whose hand-written file is `text` and whose includes are the
   * bundle's files, each with every annotation part's lines, read as the bundled sidecar's own
   * are: a file it includes that the bundle doesn't hold is among the problems. Null for a
   * recording that bundles none. */
  async textAnnotations(text: string, signal?: AbortSignal): Promise<AnnotationsRead | null> {
    const bundled = await this.#bundledHand();
    if (bundled === null) return null;
    // Refuses a bundle whose files don't fit together, before anything is asked of an edit of it.
    this.#fits ??= this.#annotations(bundled, [0, 0]).then(() => {});
    this.#fits.catch(() => (this.#fits = null));
    await this.#fits;
    return this.#annotations(handJson(text, "the TOML file").json, null, signal);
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
    const hand = await this.#bundledHand();
    return hand === null ? null : this.#annotations(hand, span, signal);
  }

  /** `annotations` with `hand`, as JSON, in place of the bundled hand-written file. */
  async #annotations(hand: string, span: readonly [number, number] | null, signal?: AbortSignal): Promise<AnnotationsRead> {
    // Rows may pass the length, and start before 0 only in a crafted file: every tick a double holds.
    const [start, end] = span ?? [-(2 ** 53), 2 ** 53];
    const json = await this.#reading(async () => {
      const mine = this.#in(() => this.#awake!);
      if (!mine.parts) for (const [a, b] of this.#spans) await this.#ask((rec) => rec.annotations(hand, a, b), signal);
      const json = await this.#ask((rec) => rec.annotations(hand, start, end), signal);
      // Another request's fault ended the instance, and the parts read before went with it.
      if (this.#awake !== mine) throw fault(this.#name, "while it read annotations");
      mine.parts = true;
      return json;
    });
    const read = JSON.parse(json) as AnnotationsRead | { refused: string };
    if ("refused" in read) throw new Error(`${this.#name}: ${read.refused}`);
    if (start < end) this.#spans = joined([...this.#spans, [start, end]]);
    return read;
  }

  /** Resolves a sidecar (the hand-written file as JSON, and the files it includes) against this recording. */
  resolveAnnotations(hand: string, names: string[], texts: string[], recordingFile: string | null): string {
    return this.#in((rec) => rec.resolveAnnotations(hand, names, texts, recordingFile));
  }
}
