// Byte ranges of a recording: over HTTP with Range requests, or from a local File.

import { fileNameOf } from "../names.ts";
import { aborted, named } from "../source.ts";
import { tr } from "../tr.ts";
import type { FileTail } from "./client.ts";
import { FIRST_READ } from "./protocol.ts";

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

/** What an answer shows of the version it came under, besides the file's size. */
export interface Version {
  readonly etag?: string;
  readonly modified?: string;
}

type Header = (name: string) => string | null;

const versionOf = (header: Header): Version => ({ etag: header("etag") ?? undefined, modified: header("last-modified") ?? undefined });

/** Whether two answers can be under one version, by what both show. */
function agree(a: Version, b: Version): boolean {
  // The same strong ETag is the same bytes, whatever the dates.
  if (a.etag !== undefined && a.etag === b.etag && !a.etag.startsWith("W/")) return true;
  const differ = (x: string | undefined, y: string | undefined) => x !== undefined && y !== undefined && x !== y;
  // A server that compresses some answers marks the same tag weak in those.
  const opaque = (tag: string | undefined) => tag?.replace(/^W\//, "");
  return !differ(opaque(a.etag), opaque(b.etag)) && !differ(a.modified, b.modified);
}

/** How many times a read asks for the file's end to settle one answer's version. */
const ROUNDS = 12;

/**
 * What tells the file read from another. Its size and its end do: the end holds the footer, which
 * names the content. An ETag or a date only says that the file may have changed. GitHub Pages gives
 * every file new ones each time a site is published, and copies on several machines behind one
 * address each have their own. So an answer under a version not met before raises a question, which
 * the file's end, read again, answers for the version it comes under: the same end, the same file.
 *
 * That end can come from another machine than the answer. So the two are read again until one
 * settles the other, `ROUNDS` times. A server under which that never happens gives each answer a
 * version of its own, and from then on an answer is taken where the end read after it is the same,
 * as long as no end has been another file's.
 *
 * Of a file on another origin a page can read Last-Modified alone, unless the server exposes `ETag`
 * and `Content-Range`. No read sends `If-Range`: it has the server compare what doesn't settle it,
 * and across origins it takes a preflight, which GitHub Pages refuses.
 */
export class FileVersions {
  /** The file's size, once an answer shows it. */
  #size: number | undefined;
  /** The versions known to be the file read: the first is that its end came under. */
  readonly #known: Version[];
  /** The versions found to be another file. */
  readonly #others: Version[] = [];
  /** Whether no version comes twice. */
  #loose = false;

  constructor(size?: number, known: readonly Version[] = []) {
    this.#size = size;
    this.#known = [...known];
  }

  get size(): number | undefined {
    return this.#size;
  }

  get known(): readonly Version[] {
    return this.#known;
  }

  /** Whether an answer is from the file read, by its status and headers. One that brings nothing of
   * the file, as a 503, is "same", and so is any before the end is held. `inside` says the range
   * asked for starts within the file's size, where that is known. */
  judge(status: number, header: Header, inside: boolean): "same" | "unsure" | "changed" {
    const total = /^bytes (?:\d+-\d+|\*)\/(\d+)$/.exec(header("content-range") ?? "")?.[1];
    if (total !== undefined && !this.sized(Number(total))) return "changed";
    // A 416's ETag and date can be those of an error page.
    if (status === 416) return inside && total === undefined && this.#size ? "changed" : "same";
    if ((status !== 200 && status !== 206) || this.#known.length === 0) return "same";
    const said = versionOf(header);
    const i = this.#known.findIndex((v) => agree(v, said));
    if (i < 0) return this.#others.some((v) => this.#loose || agree(v, said)) ? "changed" : "unsure";
    const { etag, modified } = this.#known[i];
    this.#known[i] = { etag: etag ?? said.etag, modified: modified ?? said.modified };
    return "same";
  }

  /** Takes in the file's size; false where it is another than before. */
  sized(size: number): boolean {
    return (this.#size ??= size) === size;
  }

  /** Takes in the version an answer came under, once its bytes say whether it is the file read. */
  settle(header: Header, same: boolean): void {
    if (!same) this.#others.push(versionOf(header));
    else if (!this.#loose) this.#known.push(versionOf(header));
  }

  /** Whether a read that asks for the file's end the `round`th time, from 0, to settle an answer's
   * version is to take the answer by that end alone, read after it. */
  loose(round: number): boolean {
    return (this.#loose ||= round + 1 >= ROUNDS);
  }
}

/** A request with no answer after this long is made a second time. */
export const ASK_AGAIN_MS = 5_000;
/** A read that brings nothing for this long fails, as the native reader's does (`Options::new` in
 * crates/viewer/src/http.rs). */
export const SILENT_MS = 30_000;

/**
 * `fetchFn`, for a server or a network that can lose a request. One with no answer after
 * `ASK_AGAIN_MS` goes out a second time, past the browser's cache, and the first answer of the two is
 * taken. Chromium holds each request for a URL until the one before it has its answer, so without
 * that one lost request holds every read after it. A request with no answer after `SILENT_MS` fails,
 * and so does an answer that then brings nothing for as long, or stops part way.
 */
export function patient(fetchFn: Fetch): Fetch {
  return async (url, init) => {
    const at = new URL(url);
    const host = at.host || tr("the server");
    const [file, n] = [fileNameOf(at), SILENT_MS / 1000];
    const silent = (says: string) => Object.assign(named("TickwaveNetworkError", says), { silent: true });
    const tries: AbortController[] = [];
    const timers: ReturnType<typeof setTimeout>[] = [];
    const answer = new Promise<{ res: Response; mine: AbortController }>((resolve, reject) => {
      let out = 0;
      const ask = (init: RequestInit) => {
        const mine = new AbortController();
        tries.push(mine);
        out++;
        fetchFn(url, { ...init, signal: init.signal ? AbortSignal.any([init.signal, mine.signal]) : mine.signal }).then(
          (res) => resolve({ res, mine }),
          (e: unknown) => --out === 0 && reject(e as Error),
        );
      };
      ask(init);
      timers.push(
        setTimeout(() => ask({ ...init, cache: "no-store" }), ASK_AGAIN_MS),
        setTimeout(() => reject(silent(tr("{file}: no answer from {host} for {n} s", { file, host, n }))), SILENT_MS),
      );
    });
    let got: AbortController | null = null;
    try {
      const { res, mine } = await answer;
      got = mine;
      return followed(res, async (chunk) => {
        let timer: ReturnType<typeof setTimeout> | undefined;
        const late = new Promise<never>((_, reject) => {
          timer = setTimeout(() => {
            reject(silent(tr("{file}: {host} sent nothing more for {n} s", { file, host, n })));
            mine.abort();
          }, SILENT_MS);
        });
        try {
          return await Promise.race([chunk, late]);
        } catch (e) {
          if (init.signal?.aborted || isSilent(e)) throw e;
          const why = tr("{file}: the answer stopped ({why})", { file, why: e instanceof Error ? e.message : String(e) });
          throw Object.assign(named("TickwaveNetworkError", why), { cut: true });
        } finally {
          clearTimeout(timer);
        }
      });
    } finally {
      timers.forEach(clearTimeout);
      for (const t of tries) if (t !== got) t.abort();
    }
  };
}

const isSilent = (e: unknown) => (e as { silent?: boolean }).silent === true;
/** Whether `e` is of an answer that stopped part way. */
const isCut = (e: unknown) => (e as { cut?: boolean }).cut === true;

type Chunk = Awaited<ReturnType<ReadableStreamDefaultReader<Uint8Array>["read"]>>;

/** `res`, each read of its body passed through `read`. None is made before its bytes are wanted. The
 * body is put together here: where it fails, Chromium's own `arrayBuffer` and `text` give an error of
 * their own in place of the body's. */
export function followed(res: Response, read: (chunk: Promise<Chunk>) => Promise<Chunk>): Response {
  if (!res.body) return res;
  const reader = res.body.getReader();
  const body = new ReadableStream<Uint8Array>(
    {
      async pull(to) {
        const { done, value } = await read(reader.read());
        if (done) to.close();
        else to.enqueue(value);
      },
      cancel: (why) => reader.cancel(why),
    },
    { highWaterMark: 0 },
  );
  const whole = async () => {
    const parts: Uint8Array[] = [];
    let length = 0;
    const from = body.getReader();
    for (let got = await from.read(); !got.done; got = await from.read()) {
      parts.push(got.value);
      length += got.value.length;
    }
    const out = new Uint8Array(length);
    let at = 0;
    for (const p of parts) {
      out.set(p, at);
      at += p.length;
    }
    return out.buffer;
  };
  return Object.defineProperties(new Response(body, res), {
    url: { value: res.url },
    arrayBuffer: { value: whole },
    text: { value: async () => new TextDecoder().decode(await whole()) },
  });
}

/** Opens a file over HTTP by `open`, given the fetch to read it by, and once more where what came
 * doesn't open. The browser's cache may hold part of a version the server no longer has, or the file
 * may be replaced as it opens, and nothing is drawn yet that another version could mix with. The
 * second open's first read goes past the cache. */
export async function openFresh<T>(open: (fetchFn: Fetch) => Promise<T>, fetchFn: Fetch = (u, i) => fetch(u, i)): Promise<T> {
  try {
    return await open(fetchFn);
  } catch (e) {
    if (!isCut(e) && ["TickwaveNetworkError", "TickwaveHttpError", "AbortError"].includes((e as Error).name)) throw e;
    let first = true;
    return open((u, i) => {
      const init: RequestInit = first ? { ...i, cache: "reload" } : i;
      first = false;
      return fetchFn(u, init);
    });
  }
}

/** An answer, and what stops its body. */
interface Answered {
  readonly res: Response;
  readonly stop: AbortController;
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
 * An answer from another file than the one read is refused (`FileVersions`). The end held has the
 * trailer and the footer's check just before it, so the same end has the same footer: the content
 * id, the top index and every length. The content id covers neither a decode record nor a bundled
 * sidecar. One of the same length with other bytes passes, unless the end held reaches them.
 */
export class HttpBytes implements Bytes {
  readonly name: string;
  readonly #url: string;
  readonly #fetch: Fetch;
  /** Whether the file is on another origin, or an answer has shown that its address leads to one. */
  otherOrigin: boolean;
  readonly #origin: string | undefined;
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
    this.name = fileNameOf(new URL(url));
    this.#fetch = patient(fetchFn);
    this.#origin = origin;
    this.otherOrigin = origin !== undefined && new URL(url).origin !== origin;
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
    return named("TickwaveChanged", tr("{file} changed on the server while it was read: reload the page", { file: this.name }));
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
   * that ask meanwhile share the answer, unless `own`: that one is asked for from now on. */
  #ask(own: boolean): Promise<void> {
    const read = async () => {
      const end = this.end!;
      const [from, to] = pastEnd(end);
      const res = await this.#send(`bytes=${from}-${to - 1}`, undefined, new AbortController(), "reload");
      if (!this.proves(end, res.status, (h) => res.headers.get(h), await res.arrayBuffer())) throw this.changed();
    };
    return own ? read() : (this.#asking ??= read().finally(() => (this.#asking = null)));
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
      const res = await this.#fetch(this.#url, { headers: { Range: range }, signal: signal ? AbortSignal.any([signal, stop.signal]) : stop.signal, ...(cache && { cache }) });
      if (res.url && this.#origin !== undefined && new URL(res.url).origin !== this.#origin) this.otherOrigin = true;
      return res;
    } catch (e) {
      if (signal?.aborted) throw aborted();
      if (isSilent(e)) throw e;
      const given = { file: this.name, host: new URL(this.#url).host || tr("the server"), why: e instanceof Error ? e.message : String(e) };
      throw named("TickwaveNetworkError", tr("{file}: no answer from {host} ({why})", given));
    }
  }

  /** An answer for `range` from the file read, and what stops its body. */
  async #get(range: string, signal?: AbortSignal, allow416 = false, cache?: RequestCache): Promise<Answered> {
    let stop = new AbortController();
    let res = await this.#send(range, signal, stop, cache);
    // Chromium's cache asks for a range by `If-Range` where it holds others of an older version, and
    // is sent all of the new one. The file is kept only where the server sends it whole by itself.
    if (res.status === 200 && !(Number(res.headers.get("content-length") ?? NaN) <= FIRST_READ)) {
      stop.abort();
      stop = new AbortController();
      res = await this.#send(range, signal, stop, "reload");
    }
    const header: Header = (h) => res.headers.get(h);
    const judge = () => this.versions.judge(res.status, header, !allow416);
    for (let round = 0; ; round++) {
      let is = judge();
      if (is === "unsure") {
        // Read before another request goes: Chromium holds back a second for a URL until then.
        // Another read can have settled the version meanwhile.
        const body = await res.arrayBuffer();
        res = new Response(body, res);
        is = judge();
        if (is === "unsure" && res.status === 200) is = this.proves(this.end!, 200, header, body) ? "same" : "changed";
        else if (is === "unsure") {
          const loose = this.versions.loose(round);
          await this.#ask(loose);
          is = judge();
          if (loose && is === "unsure") is = "same";
        }
      }
      if (is === "changed") {
        stop.abort();
        throw this.changed();
      }
      if (is === "same") break;
      stop = new AbortController();
      res = await this.#send(range, signal, stop, "reload");
    }
    if (res.status !== 200 && res.status !== 206 && !(allow416 && res.status === 416)) {
      throw named("TickwaveHttpError", `${this.name}: HTTP ${res.status}`);
    }
    // A compressed response's ranges count bytes of the compressed stream, not of the file.
    const encoding = res.headers.get("content-encoding");
    if (res.status === 206 && encoding && encoding !== "identity") {
      throw new Error(`${this.name}: ${tr("the server compresses it ({encoding}), so its byte ranges are unreliable", { encoding })}`);
    }
    return { res, stop };
  }

  /** Keeps the whole file, which `res` sends. */
  async #keepWhole(res: Response): Promise<Uint8Array> {
    const whole = new Uint8Array(await res.arrayBuffer());
    if (!this.versions.sized(whole.length)) throw this.changed();
    this.versions.settle((h) => res.headers.get(h), true);
    return (this.#whole = whole);
  }

  /** Holds `bytes`, the file's end from `from`, which `res` brought: later answers are held against
   * it, and against the version it came under. */
  #hold(bytes: Uint8Array, from: number, res: Response): Tail {
    [this.#end, this.#endFrom] = [bytes, from];
    this.versions.settle((h) => res.headers.get(h), true);
    return { bytes, size: from + bytes.length };
  }

  /** The last `n` bytes of the file, `size` long, by an explicit range. */
  async #tailOf(size: number, n: number, signal?: AbortSignal): Promise<Tail> {
    const from = Math.max(0, size - n);
    const { bytes, res } = await this.#part(from, size, signal);
    return this.#whole ? { bytes, size } : this.#hold(bytes, from, res);
  }

  async tail(n: number, signal?: AbortSignal): Promise<Tail> {
    if (this.#whole) return { bytes: this.#whole.subarray(Math.max(0, this.#whole.length - n)), size: this.#whole.length };
    if (this.otherOrigin) return this.#tailFromStart(n, signal);
    let got: Answered;
    try {
      got = await this.#get(`bytes=-${n}`, signal, true);
    } catch (e) {
      // Where the address leads to another site, a read from the end takes a preflight, which that
      // site can refuse. All a page hears of it is that no answer came.
      if ((e as Error).name !== "TickwaveNetworkError" || isSilent(e)) throw e;
      return this.#tailFromStart(n, signal);
    }
    const { res, stop } = got;
    if (res.status === 200) {
      await this.#keepWhole(res);
      return this.tail(n, signal);
    }
    const range = /^bytes (?:(\d+)-(\d+)|\*)\/(\d+)$/.exec(res.headers.get("content-range") ?? "");
    if (!range && res.status === 416) throw named("TickwaveHttpError", `${this.name}: HTTP 416`);
    if (!range) throw new Error(`${this.name}: ${tr("the server's answer to a read from the end says no range")}`);
    const size = Number(range[3]);
    if (size === 0) return { bytes: new Uint8Array(0), size };
    // GitHub Pages answers 416 for a file shorter than the read, where RFC 9110 has it sent whole.
    // And Chromium asks for the end an older version had, where its cache holds some of one.
    if (res.status === 416 || Number(range[2]) + 1 !== size) {
      stop.abort();
      return this.#tailOf(size, n, signal);
    }
    const bytes = new Uint8Array(await res.arrayBuffer());
    if (Number(range[1]) + bytes.length !== size) throw new Error(`${this.name}: ${tr("asked for the last {n} bytes, got {got}", { n, got: range[0] })}`);
    return this.#hold(bytes, Number(range[1]), res);
  }

  /** The tail of a file on another origin: its size from a read from its start, whose body is
   * kept when it is the whole tail, then its end by an explicit range. */
  async #tailFromStart(n: number, signal?: AbortSignal): Promise<Tail> {
    const { res, stop } = await this.#get("bytes=0-", signal, true);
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
      throw new Error(`${this.name}: ${tr("the server's answer to a read from the start says no size")}`);
    }
    const size = Number(said);
    if (!this.versions.sized(size)) {
      stop.abort();
      throw this.changed();
    }
    if (size <= n) {
      const bytes = new Uint8Array(await res.arrayBuffer());
      if (bytes.length !== size) throw new Error(`${this.name}: ${tr("asked for its {n} bytes, got {got}", { n: size, got: bytes.length })}`);
      return this.#hold(bytes, 0, res);
    }
    stop.abort();
    return this.#tailOf(size, n, signal);
  }

  async read(from: number, to: number, signal?: AbortSignal): Promise<Uint8Array> {
    if (signal?.aborted) throw aborted();
    if (this.#whole) return this.#whole.subarray(from, Math.min(to, this.#whole.length));
    if (from >= this.#endFrom) return this.#end.subarray(from - this.#endFrom, to - this.#endFrom);
    const { bytes } = await this.#part(from, to, signal);
    // The rest of a footer the first read did not hold: it joins what is kept from the end.
    if (from + bytes.length === this.#endFrom && bytes.length + this.#end.length <= END_CAP) {
      this.#end = join(bytes, this.#end);
      this.#endFrom = from;
    }
    return bytes;
  }

  /** Bytes [from, to) by one range, and the answer that brought them. One that brings fewer than it
   * says is asked for again past the browser's cache: Chromium puts a range together from the server
   * and from its cache, and stops where its cache lets go of the rest meanwhile. */
  async #part(from: number, to: number, signal?: AbortSignal, cache?: RequestCache): Promise<{ bytes: Uint8Array; res: Response }> {
    const { res } = await this.#get(`bytes=${from}-${to - 1}`, signal, false, cache);
    if (res.status === 200) {
      const whole = await this.#keepWhole(res);
      return { bytes: whole.subarray(from, Math.min(to, whole.length)), res };
    }
    const range = /^bytes (\d+)-(\d+)\//.exec(res.headers.get("content-range") ?? "");
    if (range && Number(range[1]) !== from) throw new Error(`${this.name}: ${tr("asked for bytes from {from}, got {got}", { from, got: range[1] })}`);
    const bytes = new Uint8Array(await res.arrayBuffer());
    const said = range ? Number(range[2]) + 1 - from : Number(res.headers.get("content-length"));
    if (bytes.length < said) {
      if (cache !== "reload") return this.#part(from, to, signal, "reload");
      throw named("TickwaveNetworkError", `${this.name}: ${tr("asked for bytes {from} to {to}, got {got}", { from, to, got: bytes.length })}`);
    }
    // Where the answer starts can't be seen: its length is checked instead.
    const { size } = this.versions;
    if (!range && (size === undefined ? bytes.length > to - from : bytes.length !== Math.max(0, Math.min(to, size) - from))) {
      throw new Error(`${this.name}: ${tr("asked for bytes {from} to {to}, got {got}", { from, to, got: bytes.length })}`);
    }
    return { bytes, res };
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
