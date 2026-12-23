// Byte ranges of a recording: over HTTP with Range requests, or from a local File.

import { aborted, named } from "../source.ts";
import type { FileTail } from "./client.ts";

export interface Bytes {
  /** Bytes [from, to) of the file; fewer where the file ends first. */
  read(from: number, to: number, signal?: AbortSignal): Promise<Uint8Array>;
  /** The file's last `n` bytes, or all of it when it is shorter, and the file's size. */
  tail(n: number, signal?: AbortSignal): Promise<Tail>;
  /** For messages. */
  readonly name: string;
}

export interface Tail {
  readonly bytes: Uint8Array;
  readonly size: number;
}

function join(a: Uint8Array, b: Uint8Array): Uint8Array {
  const out = new Uint8Array(a.length + b.length);
  out.set(a);
  out.set(b, a.length);
  return out;
}

export type Fetch = (url: string, init: RequestInit) => Promise<Response>;

/** What an answer shows of the version of the file it came from, besides the file's size. */
export interface Version {
  readonly etag?: string;
  readonly modified?: string;
}

type Header = (name: string) => string | null;

const versionOf = (header: Header): Version => ({ etag: header("etag") ?? undefined, modified: header("last-modified") ?? undefined });

/** Whether two answers can be from one version, by what both show. */
function agree(a: Version, b: Version): boolean {
  // The same strong ETag is the same bytes, whatever the dates.
  if (a.etag !== undefined && a.etag === b.etag && !a.etag.startsWith("W/")) return true;
  const differ = (x: string | undefined, y: string | undefined) => x !== undefined && y !== undefined && x !== y;
  // A server that compresses some answers marks the same tag weak in those.
  const opaque = (tag: string | undefined) => tag?.replace(/^W\//, "");
  return !differ(opaque(a.etag), opaque(b.etag)) && !differ(a.modified, b.modified);
}

/**
 * Holds each answer for a file against those before it, so bytes of two versions never mix: by the
 * file's size, its ETag and its Last-Modified, each where both answers show it. Of a file on
 * another origin a page can read Last-Modified alone, unless the server exposes `ETag` and
 * `Content-Range`. `If-Range` would have the server compare, but across origins it takes a
 * preflight, which GitHub Pages refuses.
 *
 * Another ETag or date can still be the same file: GitHub Pages gives every file new ones each time
 * a site is published. So one file can have several versions here.
 */
export class FileVersions {
  /** The file's size, once an answer shows it. */
  #size: number | undefined;
  readonly #known: Version[];
  /** The versions found to be another. */
  readonly #others: Version[] = [];

  constructor(size?: number, known: readonly Version[] = []) {
    this.#size = size;
    this.#known = [...known];
  }

  get size(): number | undefined {
    return this.#size;
  }

  /** The versions known to be the file read. */
  get known(): readonly Version[] {
    return this.#known;
  }

  /** Whether an answer is from the file read, by its status and headers: "unsure" where only its
   * ETag or date says otherwise. One that brings nothing of the file, as a 503, is "same".
   * `inside` says the range asked for starts within the file's size, where that is known. */
  judge(status: number, header: Header, inside: boolean): "same" | "unsure" | "changed" {
    const total = /^bytes (?:\d+-\d+|\*)\/(\d+)$/.exec(header("content-range") ?? "")?.[1];
    if (total !== undefined && !this.sized(Number(total))) return "changed";
    // A 416's ETag and date can be those of an error page.
    if (status === 416) return inside && total === undefined && this.#size ? "changed" : "same";
    if (status !== 200 && status !== 206) return "same";
    const said = versionOf(header);
    if (this.#known.length === 0) this.#known.push(said);
    const i = this.#known.findIndex((v) => agree(v, said));
    if (i < 0) return this.#others.some((v) => agree(v, said)) ? "changed" : "unsure";
    const { etag, modified } = this.#known[i];
    this.#known[i] = { etag: etag ?? said.etag, modified: modified ?? said.modified };
    return "same";
  }

  /** Takes in the file's size; false where it is another than before. */
  sized(size: number): boolean {
    return (this.#size ??= size) === size;
  }

  /** Takes in whether an answer is found to be from the file read. */
  settle(header: Header, same: boolean): void {
    (same ? this.#known : this.#others).push(versionOf(header));
  }
}

/** Opens a file over HTTP by `open`, given the fetch to read it by, and once more where the file
 * changes as it opens: nothing is drawn yet that its new version could mix with. The browser's cache
 * may hold the old version still, so the second open's first read goes past it. */
export async function openFresh<T>(open: (fetchFn: Fetch) => Promise<T>, fetchFn: Fetch = (u, i) => fetch(u, i)): Promise<T> {
  try {
    return await open(fetchFn);
  } catch (e) {
    if ((e as Error).name !== "TickwaveChanged") throw e;
    let first = true;
    return open((u, i) => {
      const init: RequestInit = first ? { ...i, cache: "reload" } : i;
      first = false;
      return fetchFn(u, init);
    });
  }
}

/** What is held of a file's end, from `from` to its last byte. */
interface End {
  readonly from: number;
  readonly bytes: Uint8Array;
}

/** The range of a file's end and one byte more: a longer file sends that one, even where its size
 * can't be seen. */
export const pastEnd = ({ from, bytes }: End): [from: number, to: number] => [from, from + bytes.length + 1];

/** Reads from the file's end are kept up to this size: the footer, and what a first read held. */
const END_CAP = 1 << 20;

/**
 * Reads by HTTP Range. The first read asks for the file's end (`bytes=-n`). A server that answers
 * 200 instead of 206 has sent the whole file: it is kept, and every later read is served from it.
 * The bytes read from the file's end are kept too, so a block inside the first read is not
 * fetched again.
 *
 * A file on another origin is read from its start first (`bytes=0-`), for its size. There, the
 * browser sends a read from the end only after a preflight, which GitHub Pages refuses. And the
 * browser hides `Content-Range` unless the server exposes it, while `Content-Length` is always
 * readable.
 *
 * An answer from another version than the one read is refused (`FileVersions`). Where only its ETag
 * or date says so, the file's end is read again and held against the end held here, which settles
 * whether it is the same file. The end holds the trailer and the footer's check just before it, so
 * the same end has the same footer: the content id, the top index and every length. The content id
 * covers neither a decode record nor a bundled sidecar. One of the same length with other bytes
 * passes, unless the end held reaches them.
 */
export class HttpBytes implements Bytes {
  readonly name: string;
  readonly #url: string;
  readonly #fetch: Fetch;
  readonly #otherOrigin: boolean;
  #whole: Uint8Array | null = null;
  #end: Uint8Array = new Uint8Array(0);
  /** Where `#end` starts in the file, once a tail is read. */
  #endFrom = Infinity;
  /** The versions read, and the file's size: an answer without a readable `Content-Range` is also
   * checked by its length against it. */
  readonly versions: FileVersions;
  /** The file's end being read again. */
  #asking: Promise<void> | null = null;
  #renewed = false;

  /** `origin` is the one reading, `globalThis.origin` by default; without one, the file is
   * taken as the reader's own. `given` is the file's end as another reader holds it. */
  constructor(url: string, fetchFn: Fetch = (u, i) => fetch(u, i), origin: string | undefined = globalThis.origin, given?: FileTail) {
    this.#url = url;
    this.name = decodeURIComponent(new URL(url).pathname.split("/").pop() ?? url);
    this.#fetch = fetchFn;
    this.#otherOrigin = origin !== undefined && new URL(url).origin !== origin;
    this.versions = new FileVersions(given?.size, given?.versions);
    if (given) [this.#end, this.#endFrom] = [given.bytes, given.from];
  }

  /** The error of a file that isn't the one read. The first rids the browser's cache of the old
   * version: still fresh there, it would be read again beside the new one once the page reloads.
   * `bytes=0-` is the one range Firefox keeps. */
  changed(): Error {
    if (this.end && !this.#renewed) {
      this.#renewed = true;
      const stop = new AbortController();
      this.#fetch(this.#url, { headers: { Range: "bytes=0-" }, cache: "reload", signal: stop.signal }).then(
        () => stop.abort(),
        () => {},
      );
    }
    return named("TickwaveChanged", `${this.name} changed on the server while it was read: reload the page`);
  }

  /** Whether an answer to a read of `pastEnd(end)` brings the bytes of `end`, the file's end held
   * here, and no more. Its version is then this file. */
  proves(end: End, status: number, header: Header, body: ArrayBuffer): boolean {
    if (this.versions.judge(status, header, true) === "changed") return false;
    if (status !== 200 && status !== 206) throw named("TickwaveHttpError", `${this.name}: HTTP ${status}`);
    const got = new Uint8Array(body).subarray(status === 200 ? end.from : 0);
    const same = got.length === end.bytes.length && got.every((b, i) => b === end.bytes[i]);
    this.versions.settle(header, same);
    return same;
  }

  /** Reads the file's end again, past the browser's cache, and throws where it is another. Reads
   * that ask meanwhile share the answer. */
  #ask(): Promise<void> {
    const read = async () => {
      const end = this.end!;
      const [from, to] = pastEnd(end);
      const res = await this.#send(`bytes=${from}-${to - 1}`, undefined, new AbortController(), "reload");
      if (!this.proves(end, res.status, (h) => res.headers.get(h), await res.arrayBuffer())) throw this.changed();
    };
    return (this.#asking ??= read().finally(() => (this.#asking = null)));
  }

  /** The whole file, once a server has sent it whole. */
  get whole(): Uint8Array | null {
    return this.#whole;
  }

  /** The file's end it holds, from `from`: the first read and the rest of a footer read after it,
   * or, of a file a server sent whole, `END_CAP` bytes at most; null before a read from the end.
   * The decode worker holds what it is given within its bound, so a whole file it couldn't keep
   * would be read again. */
  get end(): End | null {
    if (this.#whole) {
      const from = Math.max(0, this.#whole.length - END_CAP);
      return { from, bytes: this.#whole.subarray(from) };
    }
    return this.#endFrom === Infinity ? null : { from: this.#endFrom, bytes: this.#end };
  }

  /** One request. `stop` stops its answer's body: Firefox goes on downloading one that is only
   * cancelled. */
  async #send(range: string, signal: AbortSignal | undefined, stop: AbortController, cache?: RequestCache): Promise<Response> {
    if (signal?.aborted) throw aborted();
    try {
      return await this.#fetch(this.#url, { headers: { Range: range }, signal: signal ? AbortSignal.any([signal, stop.signal]) : stop.signal, ...(cache && { cache }) });
    } catch (e) {
      if (signal?.aborted) throw aborted();
      throw named("TickwaveNetworkError", `${this.name}: no answer from ${new URL(this.#url).host || "the server"} (${e instanceof Error ? e.message : e})`);
    }
  }

  async #get(range: string, signal?: AbortSignal, allow416 = false, stop = new AbortController()): Promise<Response> {
    let res = await this.#send(range, signal, stop);
    const judge = () => this.versions.judge(res.status, (h) => res.headers.get(h), !allow416);
    let is = judge();
    if (is === "unsure" && this.end) {
      // The whole file isn't waited for: Chromium's cache asks for a range by `If-Range` where it
      // holds others of the old version, and is sent all of the new one.
      const part = res.status === 206;
      if (part) res = new Response(await res.arrayBuffer(), res);
      else stop.abort();
      // Another read can have settled it meanwhile.
      if (judge() === "unsure") await this.#ask();
      is = judge();
      // The end can have come from a later version than the answer.
      if (!part || is === "unsure") {
        stop = new AbortController();
        res = await this.#send(range, signal, stop, "reload");
        is = judge();
      }
    }
    if (is !== "same") {
      stop.abort();
      throw this.changed();
    }
    if (res.status !== 200 && res.status !== 206 && !(allow416 && res.status === 416)) {
      throw named("TickwaveHttpError", `${this.name}: HTTP ${res.status}`);
    }
    // A compressed response's ranges count bytes of the compressed stream, not of the file.
    const encoding = res.headers.get("content-encoding");
    if (res.status === 206 && encoding && encoding !== "identity") {
      throw new Error(`${this.name}: the server compresses it (${encoding}), so its byte ranges are unreliable`);
    }
    return res;
  }

  /** Keeps the whole file, which `res` sends. */
  async #keepWhole(res: Response): Promise<Uint8Array> {
    const whole = new Uint8Array(await res.arrayBuffer());
    if (!this.versions.sized(whole.length)) throw this.changed();
    return (this.#whole = whole);
  }

  async tail(n: number, signal?: AbortSignal): Promise<Tail> {
    if (this.#whole) return { bytes: this.#whole.subarray(Math.max(0, this.#whole.length - n)), size: this.#whole.length };
    if (this.#otherOrigin) return this.#tailFromStart(n, signal);
    const res = await this.#get(`bytes=-${n}`, signal, true);
    if (res.status === 200) {
      await this.#keepWhole(res);
      return this.tail(n, signal);
    }
    // A file shorter than the read: RFC 9110 sends it whole, but GitHub Pages answers 416 with
    // its size, and the file is read whole from its start.
    if (res.status === 416) {
      const said = /^bytes \*\/(\d+)$/.exec(res.headers.get("content-range") ?? "");
      if (!said) throw named("TickwaveHttpError", `${this.name}: HTTP 416`);
      const size = Number(said[1]);
      if (size === 0) return { bytes: new Uint8Array(0), size: 0 };
      const bytes = await this.read(0, size, signal);
      if (!this.#whole) [this.#end, this.#endFrom] = [bytes, 0];
      return { bytes, size };
    }
    const range = /^bytes (\d+)-(\d+)\/(\d+)$/.exec(res.headers.get("content-range") ?? "");
    if (!range) throw new Error(`${this.name}: the server's answer to a read from the end says no range`);
    const bytes = new Uint8Array(await res.arrayBuffer());
    const [from, size] = [Number(range[1]), Number(range[3])];
    if (from + bytes.length !== size) throw new Error(`${this.name}: asked for the last ${n} bytes, got ${range[0]}`);
    this.#end = bytes;
    this.#endFrom = from;
    return { bytes, size };
  }

  /** The tail of a file on another origin: its size from a read from its start, whose body is
   * kept when it is the whole tail, then its end by an explicit range. */
  async #tailFromStart(n: number, signal?: AbortSignal): Promise<Tail> {
    const stop = new AbortController();
    const res = await this.#get("bytes=0-", signal, true, stop);
    if (res.status === 200) {
      await this.#keepWhole(res);
      return this.tail(n, signal);
    }
    // A read from the start is unsatisfiable only when the file is empty.
    if (res.status === 416) {
      if (!this.versions.sized(0)) throw this.changed();
      return { bytes: new Uint8Array(0), size: 0 };
    }
    const range = res.headers.get("content-range");
    const said = range !== null ? /^bytes 0-\d+\/(\d+)$/.exec(range)?.[1] : res.headers.get("content-length");
    if (!said || !/^\d+$/.test(said)) {
      stop.abort();
      throw new Error(`${this.name}: the server's answer to a read from the start says no size`);
    }
    const size = Number(said);
    if (!this.versions.sized(size)) {
      stop.abort();
      throw this.changed();
    }
    if (size <= n) {
      const bytes = new Uint8Array(await res.arrayBuffer());
      if (bytes.length !== size) throw new Error(`${this.name}: asked for its ${size} bytes, got ${bytes.length}`);
      [this.#end, this.#endFrom] = [bytes, 0];
      return { bytes, size };
    }
    stop.abort();
    const bytes = await this.read(size - n, size, signal);
    [this.#end, this.#endFrom] = [bytes, size - n];
    return { bytes, size };
  }

  async read(from: number, to: number, signal?: AbortSignal): Promise<Uint8Array> {
    if (signal?.aborted) throw aborted();
    if (this.#whole) return this.#whole.subarray(from, Math.min(to, this.#whole.length));
    if (from >= this.#endFrom) return this.#end.subarray(from - this.#endFrom, to - this.#endFrom);
    const res = await this.#get(`bytes=${from}-${to - 1}`, signal);
    if (res.status === 200) {
      const whole = await this.#keepWhole(res);
      return whole.subarray(from, Math.min(to, whole.length));
    }
    const range = /^bytes (\d+)-\d+\//.exec(res.headers.get("content-range") ?? "");
    if (range && Number(range[1]) !== from) throw new Error(`${this.name}: asked for bytes from ${from}, got ${range[1]}`);
    const bytes = new Uint8Array(await res.arrayBuffer());
    // Where the answer starts can't be seen: its length is checked instead.
    const { size } = this.versions;
    if (!range && (size === undefined ? bytes.length > to - from : bytes.length !== Math.max(0, Math.min(to, size) - from))) {
      throw new Error(`${this.name}: asked for bytes ${from} to ${to}, got ${bytes.length}`);
    }
    // The rest of a footer the first read did not hold: it joins what is kept from the end.
    if (from + bytes.length === this.#endFrom && bytes.length + this.#end.length <= END_CAP) {
      this.#end = join(bytes, this.#end);
      this.#endFrom = from;
    }
    return bytes;
  }
}

export class FileBytes implements Bytes {
  readonly name: string;
  readonly #file: Blob;

  constructor(file: Blob, name: string) {
    this.#file = file;
    this.name = name;
  }

  async read(from: number, to: number, signal?: AbortSignal): Promise<Uint8Array> {
    if (signal?.aborted) throw aborted();
    return new Uint8Array(await this.#file.slice(from, to).arrayBuffer());
  }

  async tail(n: number, signal?: AbortSignal): Promise<Tail> {
    const size = this.#file.size;
    return { bytes: await this.read(Math.max(0, size - n), size, signal), size };
  }
}

export { join };

/** A file already in memory; counts its reads, for tests. */
export class MemoryBytes implements Bytes {
  readonly name: string;
  readonly #bytes: Uint8Array;
  reads: [number, number][] = [];

  constructor(bytes: Uint8Array, name: string) {
    this.#bytes = bytes;
    this.name = name;
  }

  async read(from: number, to: number, signal?: AbortSignal): Promise<Uint8Array> {
    if (signal?.aborted) throw aborted();
    this.reads.push([from, to]);
    return this.#bytes.slice(from, Math.min(to, this.#bytes.length));
  }

  async tail(n: number, signal?: AbortSignal): Promise<Tail> {
    const size = this.#bytes.length;
    return { bytes: await this.read(Math.max(0, size - n), size, signal), size };
  }
}
