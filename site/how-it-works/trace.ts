// A real recording as the drawing and fetching figures hold it: every level of its digital channels'
// overviews, their edges over a few short spots, and where everything in its file lies
// (crates/format/examples/how_it_works.rs writes it).

import { countOf } from "../../web/src/render/shade.ts";

export interface Level {
  /** Ticks a bucket. */
  readonly bucket: number;
  readonly start: 0;
  readonly density: Uint8Array;
  readonly duty: Uint8Array;
}

export interface Spot {
  readonly from: number;
  readonly to: number;
  /** The level at `from`. */
  readonly level: 0 | 1;
  readonly ticks: Float64Array;
  /** The edge nearest its middle, which a zoom goes to; the middle itself where it has none. */
  readonly middle: number;
}

/** A place in the file: an offset and a length. */
export type Place = readonly [number, number];

/** What the generator says of a channel. A block is `[start tick, offset, length, edges]`, an
 * overview row `[first block, how many alike, offset, length]`. */
interface ChannelHead {
  readonly name: string;
  readonly edges: number;
  /** The index pages that list its blocks. */
  readonly pages: readonly Place[];
  readonly blocks: readonly (readonly [number, number, number, number])[];
  readonly levels: readonly {
    readonly shift: number;
    readonly count: number;
    readonly at: number;
    readonly pages: readonly Place[];
    readonly rows: readonly (readonly [number, number, number, number])[];
  }[];
}

interface Head {
  readonly file: string;
  readonly bytes: number;
  readonly length: number;
  /** The channel the drawing figure shows. */
  readonly spotted: number;
  /** The spots, each with every channel's edges there. */
  readonly spots: readonly { from: number; to: number; wires: readonly { high: boolean; count: number; at: number }[] }[];
  /** Where the footer starts. */
  readonly footer: number;
  /** The file's records, `[kind, from, to]`, neighbours of a kind joined. */
  readonly records: readonly (readonly [number, number, number])[];
  readonly channels: readonly ChannelHead[];
}

/** The bytes of the compressed file at `url`. */
export async function inflated(url: URL): Promise<Uint8Array<ArrayBuffer>> {
  const got = await fetch(url);
  if (!got.ok) throw new Error(`${url.pathname}: ${got.status}`);
  return new Uint8Array(await new Response(got.body!.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer());
}

export class Recording {
  readonly head: Head;
  readonly channels: readonly Trace[];
  /** The channel the drawing figure shows. */
  readonly spotted: Trace;

  constructor(bytes: Uint8Array) {
    const n = new DataView(bytes.buffer, bytes.byteOffset).getUint32(0, true);
    this.head = JSON.parse(new TextDecoder().decode(bytes.subarray(4, 4 + n))) as Head;
    const data = bytes.subarray(4 + n);
    this.channels = this.head.channels.map((_, c) => new Trace(this.head, c, data));
    this.spotted = this.channels[this.head.spotted];
  }
}

export class Trace {
  readonly name: string;
  readonly length: number;
  readonly head: ChannelHead;
  /** Finest first; the last is the strip. */
  readonly levels: readonly Level[];
  readonly spots: readonly Spot[];
  readonly edges: number;
  /** The edges before each bucket of the second finest level, by the finest level's counts. */
  readonly #before: Float64Array;

  constructor(head: Head, c: number, data: Uint8Array) {
    this.length = head.length;
    this.head = head.channels[c];
    ({ name: this.name, edges: this.edges } = this.head);
    this.levels = this.head.levels.map(({ shift, count, at }) => ({ bucket: 2 ** shift, start: 0, density: data.subarray(at, at + count), duty: nibbles(data.subarray(at + count, at + count + Math.ceil(count / 2)), count) }));
    this.spots = head.spots.map(({ from, to, wires }) => {
      const { high, count, at } = wires[c];
      const ticks = new Float64Array(count);
      let last = from;
      for (let i = 0, o = at; i < count; i++) {
        let [step, by] = [0, 1];
        for (; data[o] > 127; o++, by *= 128) step += (data[o] & 127) * by;
        last += step + data[o++] * by;
        ticks[i] = last;
      }
      const mid = (from + to) / 2;
      const middle = ticks.reduce((best, t) => (Math.abs(t - mid) < Math.abs(best - mid) ? t : best), ticks[0] ?? mid);
      return { from, to, level: high ? 1 : 0, ticks, middle };
    });
    const { density } = this.levels[0];
    const per = this.levels[1].bucket / this.levels[0].bucket;
    this.#before = new Float64Array(Math.ceil(density.length / per) + 1);
    for (let i = 0, sum = 0; i < density.length; ) {
      sum += countOf(density[i++]);
      if (i % per === 0 || i === density.length) this.#before[Math.ceil(i / per)] = sum;
    }
  }

  /** The level a view of `per` ticks a pixel column is drawn from: the coarsest whose buckets are no
   * wider than a column. Null where even the finest is wider: it is drawn from the edges. */
  pick(per: number): number | null {
    for (let i = this.levels.length - 1; i >= 0; i--) if (this.levels[i].bucket <= per) return i;
    return null;
  }

  /** The spot that holds all of [from, to). */
  spot(from: number, to: number): Spot | null {
    return this.spots.find((s) => s.from <= from && to <= s.to) ?? null;
  }

  /** How many edges [from, to) holds: exactly for the whole recording and inside a spot, else by the
   * finest level's counts, each within a tenth of its bucket's. */
  edgesIn(from: number, to: number): number {
    if (from <= 0 && to >= this.length) return this.edges;
    const s = this.spot(from, to);
    if (s) return lower(s.ticks, to) - lower(s.ticks, from);
    const scale = this.edges / this.#before[this.#before.length - 1];
    return Math.max(0, this.#upTo(to) - this.#upTo(from)) * scale;
  }

  #upTo(tick: number): number {
    const [fine, coarse] = this.levels;
    const at = Math.min(Math.max(0, tick), this.length);
    const k = Math.floor(at / coarse.bucket);
    let sum = this.#before[k];
    const last = at / fine.bucket;
    for (let i = (k * coarse.bucket) / fine.bucket; i < last && i < fine.density.length; i++) sum += countOf(fine.density[i]) * Math.min(1, last - i);
    return sum;
  }

  /** How many buckets of level `i` a view of [from, to) draws from, or edges where `i` is null. */
  reads(i: number | null, from: number, to: number): number {
    if (i === null) return this.edgesIn(from, to);
    const { bucket, density } = this.levels[i];
    return Math.min(density.length, Math.ceil(to / bucket)) - Math.max(0, Math.floor(from / bucket));
  }
}

/** `n` values packed two a byte, the even one low, as the format keeps duties. */
function nibbles(packed: Uint8Array, n: number): Uint8Array {
  const out = new Uint8Array(n);
  for (let i = 0; i < n; i++) out[i] = (packed[i >> 1] >> (4 * (i & 1))) & 15;
  return out;
}

function lower(a: Float64Array, x: number): number {
  let [lo, hi] = [0, a.length];
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (a[m] < x) lo = m + 1;
    else hi = m;
  }
  return lo;
}
