// Byte ranges of a recording: over HTTP with Range requests, or from a local File.

import { aborted, named } from "../source.ts";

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

/** What an answer shows of the version of the file it came from. */
export interface Version {
  readonly size?: number;
  readonly etag?: string;
  readonly modified?: string;
}

/**
 * Holds each answer for a file against those before it, so bytes of two versions never mix: by the
 * file's size, its ETag and its Last-Modified, each where both answers show it. Of a file on
 * another origin a page can read Last-Modified alone, unless the server exposes `ETag` and
 * `Content-Range`. `If-Range` would have the server compare, but across origins it takes a
 * preflight, which GitHub Pages refuses.
 */
export class FileVersion {
  readonly #name: string;
  #known: Version;
  #onChanged: (() => void) | null;

  /** `known` is the version another reader of the file has read. `onChanged` is called once, as the
   * first answer from another version is refused. */
  constructor(name: string, known: Version, onChanged: () => void) {
    this.#name = name;
    this.#known = { size: known.size, etag: known.etag, modified: known.modified };
    this.#onChanged = onChanged;
  }

  get known(): Version {
    return this.#known;
  }

  /** Takes in an answer by its status and headers, and throws where the file has changed. `inside`
   * says the range asked for starts within the file's size, where that is known. */
  answered(status: number, header: (name: string) => string | null, inside: boolean): void {
    const total = /^bytes (?:\d+-\d+|\*)\/(\d+)$/.exec(header("content-range") ?? "")?.[1];
    const size = total === undefined ? undefined : Number(total);
    if (status === 200 || status === 206) this.#hold({ size, etag: header("etag") ?? undefined, modified: header("last-modified") ?? undefined });
    if (status !== 416) return;
    // Its validators can be those of an error page.
    this.#hold({ size });
    if (inside && size === undefined && this.#known.size) throw this.#changed();
  }

  /** Takes in the file's size, from other than a `Content-Range`. */
  sized(size: number): void {
    this.#hold({ size });
  }

  #hold(said: Version): void {
    const { size, etag, modified } = this.#known;
    const differ = <T>(a: T | undefined, b: T | undefined) => a !== undefined && b !== undefined && a !== b;
    // A server that compresses some answers marks the same tag weak in those.
    const opaque = (tag: string | undefined) => tag?.replace(/^W\//, "");
    // The same strong ETag is the same bytes, whatever the dates.
    const same = etag !== undefined && etag === said.etag && !etag.startsWith("W/");
    if (differ(size, said.size) || differ(opaque(etag), opaque(said.etag)) || (!same && differ(modified, said.modified))) throw this.#changed();
    this.#known = { size: size ?? said.size, etag: etag ?? said.etag, modified: modified ?? said.modified };
  }

  #changed(): Error {
    this.#onChanged?.();
    this.#onChanged = null;
    return named("TickwaveChanged", `${this.#name} changed on the server while it was read: reload the page`);
  }
}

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
 * An answer from another version of the file than the first is refused (`FileVersion`).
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
  /** The version read. An answer without a readable `Content-Range` is also checked by its length
   * against its size. */
  readonly version: FileVersion;

  /** `origin` is the one reading, `globalThis.origin` by default; without one, the file is
   * taken as the reader's own. `known` is the version another reader of the file has read. */
  constructor(url: string, fetchFn: Fetch = (u, i) => fetch(u, i), origin: string | undefined = globalThis.origin, known: Version = {}) {
    this.#url = url;
    this.name = decodeURIComponent(new URL(url).pathname.split("/").pop() ?? url);
    this.#fetch = fetchFn;
    this.#otherOrigin = origin !== undefined && new URL(url).origin !== origin;
    this.version = new FileVersion(this.name, known, () => this.#renew());
  }

  /** Rids the browser's cache of the old version. Still fresh there, it would be read again beside
   * the new one once the page reloads. `bytes=0-` is the one range Firefox keeps. */
  #renew(): void {
    const stop = new AbortController();
    this.#fetch(this.#url, { headers: { Range: "bytes=0-" }, cache: "reload", signal: stop.signal }).then(
      () => stop.abort(),
      () => {},
    );
  }

  /** The whole file, once a server has sent it whole. */
  get whole(): Uint8Array | null {
    return this.#whole;
  }

  /** The file's end it holds, from `from`: the first read and the rest of a footer read after it,
   * or, of a file a server sent whole, `END_CAP` bytes at most; null before a read from the end.
   * The decode worker holds what it is given within its bound, so a whole file it couldn't keep
   * would be read again. */
  get end(): { readonly from: number; readonly bytes: Uint8Array } | null {
    if (this.#whole) {
      const from = Math.max(0, this.#whole.length - END_CAP);
      return { from, bytes: this.#whole.subarray(from) };
    }
    return this.#endFrom === Infinity ? null : { from: this.#endFrom, bytes: this.#end };
  }

  /** `stop` stops the answer's body. Firefox goes on downloading one that is only cancelled. */
  async #get(range: string, signal?: AbortSignal, allow416 = false, stop = new AbortController()): Promise<Response> {
    if (signal?.aborted) throw aborted();
    let res: Response;
    try {
      res = await this.#fetch(this.#url, { headers: { Range: range }, signal: signal ? AbortSignal.any([signal, stop.signal]) : stop.signal });
    } catch (e) {
      if (signal?.aborted) throw aborted();
      throw named("TickwaveNetworkError", `${this.name}: no answer from ${new URL(this.#url).host || "the server"} (${e instanceof Error ? e.message : e})`);
    }
    try {
      this.version.answered(res.status, (h) => res.headers.get(h), !allow416);
    } catch (e) {
      stop.abort();
      throw e;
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
    this.version.sized(whole.length);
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
      this.version.sized(0);
      return { bytes: new Uint8Array(0), size: 0 };
    }
    const range = res.headers.get("content-range");
    const said = range !== null ? /^bytes 0-\d+\/(\d+)$/.exec(range)?.[1] : res.headers.get("content-length");
    if (!said || !/^\d+$/.test(said)) {
      stop.abort();
      throw new Error(`${this.name}: the server's answer to a read from the start says no size`);
    }
    const size = Number(said);
    this.version.sized(size);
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
    const { size } = this.version.known;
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
