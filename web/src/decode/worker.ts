// The decode worker: tickwave-decode.wasm, and each recording a page decodes. The module reads a
// recording's bytes through `tickwaveDecodeRead`, synchronously: a range request, or a local
// file's read. Before then the worker fetches what it knows a read will need, in parallel: the
// tail and the magic, or the magic alone beside the viewer's tail the page hands over, then the
// decode record's head and the block index pages of the channels its tables read, and before a
// window derives, the frame and blocks its plan names. The sessions of one recording share what
// it fetched. The host steps in slices, so an abort or a newer window gets in between. A
// persistence view's fold runs beside them over the same bytes, in slices of its own, fed by its
// view's decode session where it needs decoded items.

import init, { DecodeFile, Decoders, DecodeSession, PersistSession, matches, rank, speak, typedTime } from "../../../crates/decode-wasm/pkg/escapement_tickwave_decode_wasm.js";
import { readFailed } from "../insist.ts";
import { moduleAt } from "../module.ts";
import { aborted, named, RETRY_MS } from "../source.ts";
import "./external.ts";
import { Posted } from "./posted.ts";
import { speakAsThePage, spoken, tr } from "../tr.ts";
import { FileBytes, followed, HttpBytes, openFresh, pastEnd, type Bytes, type Fetch } from "../wasm/bytes.ts";
import type { FileTail } from "../wasm/client.ts";
import { FIRST_READ } from "../wasm/protocol.ts";
import {
  READ_TIMEOUT,
  type AliasChange,
  type Aliases,
  type AliasState,
  type Analyses,
  type Bound,
  type Cited,
  type DecodeReply,
  type DecodeRequest,
  type Fetched,
  type Errors,
  type Expected,
  type Finding,
  type FootEntry,
  type FoundPage,
  type FromDecodeWorker,
  type SessionLane,
  type PersistState,
  type ItemAt,
  type Keeps,
  type ListPage,
  type Listed,
  type MomentAnswer,
  type RowsOf,
  type RowsRead,
  type Progress,
  type Ranked,
  type LaidDecoder,
  type RecordLine,
  type Stretch,
  type TextPage,
  type ToDecodeWorker,
  type TypedOf,
} from "./protocol.ts";

// A worker's own global, which the page's DOM types leave out.
declare const FileReaderSync: { new (): { readAsArrayBuffer(blob: Blob): ArrayBuffer } };
const scope = self as unknown as {
  postMessage(m: FromDecodeWorker, transfer?: Transferable[]): void;
  onmessage: ((e: MessageEvent<ToDecodeWorker>) => void) | null;
};

/** How long the host steps before the worker turns to its messages, ms. */
const SLICE = 8;
/** The most often progress, aliases and the analyses are pushed, ms. */
const PUSH_EVERY = 100;
/** The magic's length: an open reads it first. */
const MAGIC = 8;
/** Rounds of fetching ahead before a read is left to the synchronous path: a plan learns of an
 * index's pages a level at a time. */
const ROUNDS = 8;

let panic: string | null = null;
// By import.meta.url, never self.location: a page on another origin runs this module from a blob
// of its own, so self.location is that blob.
const module = moduleAt(new URL("./tickwave-decode.wasm", import.meta.url));
let speaks = false;
const load = async () => {
  await init({ module_or_path: await module() });
  const language = speaks ? null : spoken();
  if (language) speak(JSON.stringify(language));
  speaks = true;
};

interface Counts {
  ahead: { requests: number; bytes: number };
  sync: { requests: number; bytes: number };
}

/** The decoders that tables may name: those built in, and those of the modules the page loaded. */
let decoders: Decoders | null = null;
const loadedDecoders = () => (decoders ??= new Decoders());

/** Each open store, by its number, for the module's synchronous reads. */
const reading = new Map<number, Store>();
let nextFile = 1;

const globals = globalThis as Record<string, unknown>;
// Null where the bytes can't be read for now: `lost` says which, to read ahead.
globals.tickwaveDecodeRead = (file: number, from: number, to: number): Uint8Array | null => {
  const s = reading.get(file);
  if (!s) throw new Error("the recording is closed");
  const [failed, now] = [s.failed.get(from), performance.now()];
  // It holds the worker up, so none is made while the recording's reads fail, nor one that failed.
  if (failed || now < s.quiet) {
    s.lost = { from, to, why: failed && now < failed.until ? failed.why : null };
    return null;
  }
  try {
    return s.sync(from, to);
  } catch (e) {
    if (!readFailed(e)) throw e;
    failedNow(s, from, e);
    s.lost = { from, to, why: e };
    return null;
  }
};
globals.tickwaveDecodePanicked = (message: string) => {
  panic = message;
};

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Bytes [from, to) of `url` by a synchronous range request, of the file `http` reads ahead: an
 * answer from another version is settled as `HttpBytes` settles it, and what either finds the other
 * knows. A server that sends the whole file has it kept, and `whole` hears of it. */
function syncHttp(url: string, http: HttpBytes, timeout: number, counts: Counts, whole: (b: Uint8Array) => void) {
  const { name, versions } = http;
  let all: Uint8Array | null = null;
  const send = (from: number, to: number): XMLHttpRequest => {
    const x = new XMLHttpRequest();
    x.open("GET", url, false);
    x.responseType = "arraybuffer";
    x.timeout = timeout;
    x.setRequestHeader("Range", `bytes=${from}-${to - 1}`);
    // Past the browser's cache, as the reads ahead go: Chromium's can have the whole file sent, and
    // this read can't stop that. Across origins the header takes a preflight.
    if (!http.otherOrigin) x.setRequestHeader("Cache-Control", "no-cache");
    try {
      x.send();
    } catch (e) {
      throw named("TickwaveNetworkError", tr("{file}: no answer for bytes {from} to {to} ({why})", { file: name, from, to, why: message(e) }));
    }
    counts.sync.requests++;
    counts.sync.bytes += (x.response as ArrayBuffer | null)?.byteLength ?? 0;
    return x;
  };
  const judge = (x: XMLHttpRequest) => versions.judge(x.status, (h) => x.getResponseHeader(h), true);
  /** Whether `x`, an answer to a read of the file's end or the whole file, has the end held. */
  const proves = (x: XMLHttpRequest) => http.proves(http.end!, x.status, (h) => x.getResponseHeader(h), x.response as ArrayBuffer);
  /** An answer for [from, to) from the file `http` reads, by the same steps as its own (`#get`).
   * Across origins the file's end can come from the browser's cache: it then settles the version
   * the cache holds, which is the one the reads come under. */
  const get = (from: number, to: number): XMLHttpRequest => {
    let x = send(from, to);
    if (x.status === 200 && (x.response as ArrayBuffer).byteLength > FIRST_READ) x = send(from, to);
    for (let round = 0; ; round++) {
      let is = judge(x);
      if (is === "unsure") {
        const loose = versions.loose(round);
        if (!proves(x.status === 200 ? x : send(...pastEnd(http.end!)))) is = "changed";
        else if (x.status === 200) is = "same";
        else if ((is = judge(x)) === "unsure" && loose) is = "same";
      }
      if (is === "changed") throw http.changed();
      if (is === "same") return x;
      x = send(from, to);
    }
  };
  return (from: number, to: number): Uint8Array => {
    if (all) return all.slice(from, to);
    const x = get(from, to);
    const bytes = new Uint8Array(x.response as ArrayBuffer);
    if (x.status === 200) {
      if (!versions.sized(bytes.length)) throw http.changed();
      all = bytes;
      whole(all);
      return all.slice(from, to);
    }
    if (x.status !== 206) throw named("TickwaveHttpError", `${name}: HTTP ${x.status}`);
    const encoding = x.getResponseHeader("content-encoding");
    if (encoding && encoding !== "identity") throw new Error(`${name}: ${tr("the server compresses it ({encoding}), so its byte ranges are unreliable", { encoding })}`);
    const range = /^bytes (\d+)-/.exec(x.getResponseHeader("content-range") ?? "");
    if (range && Number(range[1]) !== from) throw new Error(`${name}: ${tr("asked for bytes from {from}, got {got}", { from, got: range[1] })}`);
    if (bytes.length !== to - from) throw new Error(`${name}: ${tr("asked for bytes {from} to {to}, got {got}", { from, to, got: bytes.length })}`);
    return bytes;
  };
}

/** Bytes [from, to) of a local file, read synchronously. */
function syncFile(file: File, counts: Counts) {
  const reader = new FileReaderSync();
  return (from: number, to: number): Uint8Array => {
    let bytes: ArrayBuffer;
    try {
      bytes = reader.readAsArrayBuffer(file.slice(from, to));
    } catch (e) {
      throw new Error(tr("{file} could not be read: it may have changed or moved since it was chosen ({why})", { file: file.name, why: message(e) }));
    }
    counts.sync.requests++;
    counts.sync.bytes += bytes.byteLength;
    if (bytes.byteLength !== to - from) throw new Error(tr("{file} ended early: it may have changed since it was chosen", { file: file.name }));
    return new Uint8Array(bytes);
  };
}

/** A fetch for the reads ahead: past the browser's HTTP cache, which in Chromium makes concurrent
 * ranges of one URL wait for each other, with a timeout each, counted. One whose answer stops part
 * way fails as one with no answer does. */
function aheadFetch(timeout: number, counts: Counts): Fetch {
  return async (url, init) => {
    const signal = init.signal ? AbortSignal.any([init.signal, AbortSignal.timeout(timeout)]) : AbortSignal.timeout(timeout);
    counts.ahead.requests++;
    return followed(await fetch(url, { cache: "no-store", ...init, signal }), async (chunk) => {
      const got = await chunk.catch((e: unknown) => {
        if (init.signal?.aborted) throw aborted();
        const file = decodeURIComponent(new URL(url).pathname.split("/").pop() ?? url);
        throw named("TickwaveNetworkError", tr("{file}: the answer stopped ({why})", { file, why: message(e) }));
      });
      counts.ahead.bytes += got.value?.byteLength ?? 0;
      return got;
    });
  };
}

interface Waiter {
  test(): boolean;
  resolve(): void;
  reject(e: unknown): void;
}

/** A read that failed, and until when it isn't made again. */
interface Failed {
  readonly why: Error;
  readonly until: number;
}

/** Who reads: the key the page hears of its failed reads under, how many of them wait to be made
 * again, and whether the page has been told of any since it was last told they are over. */
interface Reader {
  readonly key: string;
  waits: number;
  told: boolean;
  /** Until when it reads nothing: a round of reads for it failed whole. */
  until: number;
}
const reader = (key: string): Reader => ({ key, waits: 0, told: false, until: 0 });

/** Where ranges are fetched ahead into: a recording's bytes, and the ranges being fetched, by
 * offset, which another session waits for rather than fetching them again. */
interface Fetching {
  readonly bytes: Bytes;
  readonly file: DecodeFile;
  readonly inFlight: Map<number, { readonly len: number; readonly done: Promise<void> }>;
}

/** A recording's bytes in the worker, read once and shared by every session bound over it: a view's,
 * a reference's inset's and an inset's of one recording read none of it twice. */
interface Store extends Fetching {
  readonly name: string;
  readonly number: number;
  readonly counts: Counts;
  readonly sync: (from: number, to: number) => Uint8Array;
  /** Until when no read is made synchronously: one failed. */
  quiet: number;
  /** The reads that failed, by offset, until they land: one's failing holds up no other. */
  readonly failed: Map<number, Failed>;
  /** The last read a call into the module wanted and didn't get. */
  lost: Lost | null;
}

/** A synchronous read that failed, or that wasn't made, `why` then null. */
interface Lost {
  readonly from: number;
  readonly to: number;
  readonly why: Error | null;
}

/** A store as its sessions share it: its place in `stores`, how many use it, and what stops its
 * open. The last of them to leave stops the open, or frees the store. */
interface Shared {
  readonly at: string | File;
  users: number;
  readonly store: Promise<Store>;
  readonly stop: AbortController;
}

/** Each recording's store, by its URL or its local file. */
const stores = new Map<string | File, Shared>();

interface Open extends Reader {
  readonly store: Store;
  readonly session: DecodeSession;
  /** Its store, which it leaves when it closes. */
  readonly shared: Shared;
  /** Stops its reads; aborted when it closes. */
  readonly stop: AbortController;
  /** The highest window generation asked for, and what stops its request while it is out. */
  gen: number;
  window: AbortController | null;
  /** Stops the fetch of the find's or the errors' next piece while it is out. */
  feeding: { readonly stop: AbortController; done: Promise<void> } | null;
  /** The generation last answered, whose changes are pushed. */
  answered: number;
  refresh: boolean;
  /** The generation whose window the session has taken, while it derives it unanswered. */
  asked: number;
  /** The analyses, by place, whose answer to that window has been pushed. */
  sent: Set<number>;
  stepping: boolean;
  /** The panel's indexes are still reading their stores. */
  reading: boolean;
  /** Why a step failed, other than for a read: nothing steps until the next request. */
  failed: Error | null;
  /** What waits to be read for the recipe as it stands. */
  wants: Wants;
  closed: boolean;
  waiters: Set<Waiter>;
  pushedAt: number;
  pushed: { progress: string; line: string; listing: string; finding: string; errors: string; analyses: string; foot: string };
  /** What the page's foot was last asked with. */
  foot: { readonly notes: number; readonly mayWrite: boolean } | null;
  /** Stops the wait for the list asked for last: a later one lets it go. */
  listed: AbortController | null;
  last: Fetched["lastWindow"];
}

/** What a session waits to read for one recipe: a change of it puts another in its place, and ends
 * the waits with `stop`. */
interface Wants {
  readonly stop: AbortController;
  /** The reads that failed, while each is made again. */
  readonly mending: Set<Lost>;
}
const wants = (): Wants => ({ stop: new AbortController(), mending: new Set() });

const sessions = new Map<string, Promise<Open>>();

interface Made {
  readonly table: string;
  readonly grid: string;
  colours: string;
  readonly given: string[];
}

/** A persistence view's fold: its recording's store, which it leaves when it stops, and the key of
 * the decode session that feeds it. */
interface Folding extends Reader {
  readonly store: Store;
  readonly shared: Shared;
  p: PersistSession;
  /** What it was started with and given since, as JSON, for `folded` to start it over. */
  readonly made: Made;
  /** The grid's columns, as many as its image's. */
  readonly columns: number;
  readonly decode: string | null;
  /** Stops its fetches; aborted when it stops. */
  readonly stop: AbortController;
  stopped: boolean;
}

const folds = new Map<string, Folding>();
const running = new Map<number, AbortController>();

const post = (m: FromDecodeWorker) => scope.postMessage(m);
const posted = new Posted();

/** A task's turn for the worker's messages. */
const turn = () =>
  new Promise<void>((resolve) => {
    const c = new MessageChannel();
    c.port1.onmessage = () => resolve();
    c.port2.postMessage(null);
  });

/** Holds `got` from `offset` in `file`, or the whole file where a server sent it whole. */
function hold(file: DecodeFile, bytes: Bytes, offset: number, got: Uint8Array): void {
  const whole = bytes instanceof HttpBytes ? bytes.whole : null;
  if (whole) file.whole(whole);
  else file.add(offset, got);
}

/** [offset, length] each. */
type Ranges = readonly (readonly [number, number])[];

/** Fetches `ranges` in parallel into `at.file`. */
async function fetchAhead(at: Fetching, ranges: Ranges, signal: AbortSignal): Promise<void> {
  await Promise.all(ranges.map(([o, l]) => fetchRange(at, o, l, signal)));
}

/** `fetchAhead` for `r` into an open store, each range until it lands (`tried`), or nobody wants it
 * any more: a read on its way then goes on, for whoever wants it next. With `later`, one that fails
 * is handed to it instead, as is one that isn't to be made again yet: the rest are waited for. */
async function readAhead(r: Reader, s: Store, ranges: Ranges, signal: AbortSignal, wanted = signal, why: Error | null = null, later: ((lost: Lost) => void) | null = null): Promise<void> {
  let any = false;
  const when = (o: number) => Math.max(r.until, s.failed.get(o)?.until ?? 0);
  const read = async (o: number, l: number) => {
    try {
      await unlessAborted(fetchRange(s, o, l, signal), wanted);
    } catch (e) {
      if (readFailed(e)) {
        // A server that is down is asked for no more; one range failing again says nothing of that.
        if (!any && !s.failed.has(o)) r.until = performance.now() + RETRY_MS;
        failedNow(s, o, e);
      }
      throw e;
    }
    any = true;
    r.until = 0;
    s.failed.delete(o);
  };
  const once = async (o: number, l: number, later: (lost: Lost) => void) => {
    if (when(o) > performance.now()) return later({ from: o, to: o + l, why: s.failed.get(o)?.why ?? null });
    try {
      await read(o, l);
    } catch (e) {
      if (!readFailed(e)) throw e;
      later({ from: o, to: o + l, why: e });
    }
  };
  await Promise.all(ranges.map(([o, l]) => (later ? once(o, l, later) : tried(r, () => when(o), () => read(o, l), wanted, why))));
}

/** The read of `s` at `o` failed, once for all who waited on it. */
function failedNow(s: Store, o: number, why: Error): void {
  if (s.failed.get(o)?.why === why) return;
  s.quiet = performance.now() + RETRY_MS;
  s.failed.set(o, { why, until: s.quiet });
}

/** What `read` gives `r`, made no sooner than `when` says and again after it fails, until it lands
 * or `signal` aborts, the page told why meanwhile. `why`: it has failed already. */
async function tried<T>(r: Reader, when: () => number, read: () => Promise<T>, signal: AbortSignal, why: Error | null = null): Promise<T> {
  let waits = false;
  const tell = (e: Error) => {
    if (!waits) r.waits++;
    waits = r.told = true;
    post({ push: "failed", key: r.key, name: e.name, message: e.message, again: true });
  };
  try {
    if (why) tell(why);
    for (;;) {
      await wait(when() - performance.now(), signal);
      try {
        return await read();
      } catch (e) {
        if (signal.aborted || !readFailed(e)) throw e;
        tell(e);
      }
    }
  } finally {
    if (waits) r.waits--;
    if (!signal.aborted) recovered(r);
  }
}

/** Tells the page that `r`'s reads that failed have been answered, or are wanted no more, once none
 * waits to be made again. */
function recovered(r: Reader): void {
  if (!r.told || r.waits > 0) return;
  r.told = false;
  post({ push: "recovered", key: r.key });
}

/** Resolves in `ms`, at once where none are left, and rejects once `signal` aborts. */
function wait(ms: number, signal: AbortSignal): Promise<void> {
  if (ms <= 0 && !signal.aborted) return Promise.resolve();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const waited = new Promise<void>((resolve) => (timer = setTimeout(resolve, ms)));
  return unlessAborted(waited, signal).finally(() => clearTimeout(timer));
}

/** What `call`, into the module over `s`, gives `r`; where a read it makes fails, whatever the
 * module makes of that, it is called again once the read has landed. With `owed`, one that gives
 * something is done: the steps ask again for what it couldn't read. */
async function called<T>(r: Reader, s: Store, call: () => T, signal: AbortSignal, wanted = signal, owed = false): Promise<T> {
  const lost = () => s.lost;
  for (;;) {
    s.lost = null;
    let got: { it: T } | null = null;
    try {
      got = { it: call() };
    } catch (e) {
      if (!lost()) throw e;
    }
    const at = lost();
    if (got && (owed || !at)) return got.it;
    await regained(r, s, at!, signal, wanted);
  }
}

/** Fetches `l` bytes from `o` into `at.file`, or waits for another session's fetch of them. Where
 * that one is aborted, it fetches them itself. */
async function fetchRange(at: Fetching, o: number, l: number, signal: AbortSignal): Promise<void> {
  const other = at.inFlight.get(o);
  if (other && other.len >= l) {
    try {
      return await unlessAborted(other.done, signal);
    } catch (e) {
      if (signal.aborted || readFailed(e)) throw e;
    }
  }
  const mine = { len: l, done: at.bytes.read(o, o + l, signal).then((got) => hold(at.file, at.bytes, o, got)) };
  at.inFlight.set(o, mine);
  try {
    await mine.done;
  } finally {
    if (at.inFlight.get(o) === mine) at.inFlight.delete(o);
  }
}

/** Round one of an open: the magic and the tail an open reads first (the view crate's
 * `FIRST_READ`), together. A server that sends the whole file for one is spared sending it for
 * the other. */
async function firstRound(bytes: Bytes, signal: AbortSignal) {
  const whole = () => (bytes instanceof HttpBytes ? bytes.whole : null);
  const stops = [new AbortController(), new AbortController()];
  const both = <T>(k: number, read: (s: AbortSignal) => Promise<T>) =>
    read(AbortSignal.any([signal, stops[k].signal])).then(
      (v) => {
        if (whole()) stops[1 - k].abort();
        return v;
      },
      (e) => {
        if (stops[k].signal.aborted && !signal.aborted && whole()) return null;
        throw e;
      },
    );
  const [tail, magic] = await Promise.all([both(0, (s) => bytes.tail(FIRST_READ, s)), both(1, (s) => bytes.read(0, MAGIC, s))]);
  return { tail, magic, whole: whole() };
}

/** Round one of an open whose file's end the page handed over, the viewer's read of it: the magic
 * alone, where that end isn't the whole file. */
async function magicRound(bytes: HttpBytes, given: FileTail, signal: AbortSignal) {
  const tail = { bytes: given.bytes, size: given.size };
  if (given.from === 0) return { bytes, tail, magic: null, whole: null };
  const magic = await bytes.read(0, MAGIC, signal);
  return { bytes, tail, magic, whole: bytes.whole };
}

/** Opens the store of the recording `m` binds: its tail and magic (or the magic beside the
 * viewer's tail the page handed over), then the decode record's head. With the first session's
 * timeout and `keepBytes`, which later ones share. `signal` is the store's own, not a session's:
 * another session may be waiting on the same open. */
async function openStore(m: Extract<DecodeRequest, { op: "bind" }>, signal: AbortSignal): Promise<Store> {
  await load();
  const counts: Counts = { ahead: { requests: 0, bytes: 0 }, sync: { requests: 0, bytes: 0 } };
  const timeout = m.timeout ?? READ_TIMEOUT;
  const ahead = aheadFetch(timeout, counts);
  const first = async <B extends Bytes>(bytes: B) => ({ bytes, ...(await firstRound(bytes, signal)) });
  const { bytes, tail, magic, whole } = m.file
    ? await first(new FileBytes(m.file, m.file.name))
    : m.tail
      ? await magicRound(new HttpBytes(m.url!, ahead, undefined, m.tail), m.tail, signal)
      : await openFresh((f) => first(new HttpBytes(m.url!, f)), ahead);
  const size = whole?.length ?? tail!.size;
  const number = nextFile++;
  const file = new DecodeFile(number, size, m.keepBytes ?? 0);
  const sync: Store["sync"] =
    bytes instanceof HttpBytes ? syncHttp(m.url!, bytes, timeout, counts, (b) => queueMicrotask(() => reading.has(number) && file.whole(b))) : syncFile(m.file!, counts);
  const store: Store = { name: bytes.name, number, bytes, file, inFlight: new Map(), counts, sync, quiet: 0, failed: new Map(), lost: null };
  // The channels its tables read, whose block index pages a window's plan reads first.
  const channels = [...new Set(m.tables.flatMap((t) => Object.values(t.inputs).filter((i) => typeof i === "string")))];
  try {
    reading.set(number, store);
    if (whole) file.whole(whole);
    else {
      file.add(size - tail!.bytes.length, tail!.bytes);
      if (magic) file.add(0, magic);
    }
    for (let round = 0; round < ROUNDS; round++) {
      const at = file.openRanges(channels);
      if (at.length === 0) break;
      const ranges: [number, number][] = [];
      for (let k = 0; k < at.length; k += 2) ranges.push([at[k], at[k + 1]]);
      await fetchAhead(store, ranges, signal);
    }
  } catch (e) {
    reading.delete(number);
    file.free();
    throw e;
  }
  return store;
}

/** The store `m`'s recording is read through, opened by the first session to bind it, with one
 * more user, whom `release` takes off. */
function share(m: Extract<DecodeRequest, { op: "bind" }>): Shared {
  const at = m.file ?? m.url!;
  let shared = stores.get(at);
  if (!shared) {
    const stop = new AbortController();
    shared = { at, users: 0, store: openStore(m, stop.signal), stop };
    stores.set(at, shared);
  }
  shared.users++;
  return shared;
}

/** A session leaves its store: the last to leave stops its open, or frees it, its file and its
 * reads. It takes the store out of `stores`, so the next bind opens the recording afresh, after an
 * open that failed too: every session waiting on that one leaves it. */
function release(shared: Shared): void {
  if (--shared.users > 0) return;
  if (stores.get(shared.at) === shared) stores.delete(shared.at);
  shared.stop.abort();
  shared.store.then(
    (s) => {
      reading.delete(s.number);
      s.file.free();
    },
    () => {},
  );
}

/** `p`, or an AbortError as soon as `signal` aborts. */
function unlessAborted<T>(p: Promise<T>, signal: AbortSignal): Promise<T> {
  if (signal.aborted) return Promise.reject(aborted());
  return new Promise<T>((resolve, reject) => {
    const stop = () => reject(aborted());
    signal.addEventListener("abort", stop, { once: true });
    p.then(
      (v) => {
        signal.removeEventListener("abort", stop);
        resolve(v);
      },
      (e) => {
        signal.removeEventListener("abort", stop);
        reject(e);
      },
    );
  });
}

/** What `make` makes for `r` over the store of the recording `m` binds. Where a read fails on the
 * way it leaves the store, and opens it afresh when it tries again. */
function over<T>(r: Reader, m: Extract<DecodeRequest, { op: "bind" }>, signal: AbortSignal, make: (store: Store, shared: Shared) => Promise<T>): Promise<T> {
  let until = 0;
  const open = async () => {
    const shared = share(m);
    try {
      return await make(await unlessAborted(shared.store, signal), shared);
    } catch (e) {
      until = performance.now() + RETRY_MS;
      release(shared);
      throw e;
    }
  };
  return tried(r, () => until, open, signal);
}

/** Binds `m` over its recording's store. */
async function bind(m: Extract<DecodeRequest, { op: "bind" }>, signal: AbortSignal): Promise<Open> {
  const r = reader(m.key);
  const late: Lost[] = [];
  const o = await over(r, m, signal, async (store, shared) => {
    late.length = 0;
    const make = () =>
      DecodeSession.bind(store.file, JSON.stringify(m.tables), JSON.stringify(m.aliases), m.ladders ?? true, JSON.stringify(m.generators ?? []), JSON.stringify(m.shape ?? []), loadedDecoders(), JSON.stringify(m.expected ?? []), m.values ?? "hex", m.listAtMost);
    const session = await called(r, store, make, signal);
    try {
      // The aliases' derives start at the first step: their plan comes first, a round for each
      // level of index pages, then their frames and blocks together. The decode doesn't wait for
      // one that fails.
      for (let round = 0; round < ROUNDS; round++) {
        const plan = JSON.parse(session.citePlan()) as { ready: boolean; ranges: [number, number][] };
        await readAhead(r, store, plan.ranges, signal, signal, null, (lost) => late.push(lost));
        if (plan.ready || late.length > 0) break;
      }
    } catch (e) {
      session.free();
      throw e;
    }
    return openOver(m.key, store, shared, session);
  });
  for (const lost of late) void mend(o, lost);
  return o;
}

function openOver(key: string, store: Store, shared: Shared, session: DecodeSession): Open {
  return {
    ...reader(key),
    store,
    shared,
    stop: new AbortController(),
    session,
    gen: -Infinity,
    window: null,
    feeding: null,
    answered: -Infinity,
    refresh: false,
    asked: -Infinity,
    sent: new Set(),
    stepping: false,
    reading: true,
    failed: null,
    wants: wants(),
    closed: false,
    waiters: new Set(),
    pushedAt: -Infinity,
    pushed: { progress: "", line: "", listing: "null", finding: "null", errors: "null", analyses: "", foot: "null" },
    foot: null,
    listed: null,
    last: null,
  };
}

function close(o: Open): void {
  if (o.closed) return;
  o.closed = true;
  for (const w of o.waiters) w.reject(named("TickwaveClosed", `${o.store.name} is closed`));
  o.waiters.clear();
  o.stop.abort();
  o.window?.abort();
  o.feeding?.stop.abort();
  o.session.free();
  release(o.shared);
}

/** Pushes what changed since it was last pushed: progress and the analyses at most every
 * `PUSH_EVERY` ms, or now where `now`; the aliases then too, and in the slice whose step `changed`
 * them; the answered window where what it draws changed. */
function push(o: Open, changed: boolean, now: boolean): void {
  const t = performance.now();
  let moved = false;
  // Before the replies this slice lets go, so a page has an alias resolved with the window that
  // resolved it, and an inset whose first frame waits on one draws once it is.
  if (changed) pushAliases(o);
  if (now || t - o.pushedAt >= PUSH_EVERY) {
    o.pushedAt = t;
    moved = pushProgress(o);
    pushAliases(o);
    const analyses = o.session.analyses();
    if (analyses !== o.pushed.analyses) {
      if (o.pushed.analyses) post({ push: "decoders", key: o.key, analyses: JSON.parse(analyses) as Analyses });
      o.pushed.analyses = analyses;
    }
  }
  if ((changed || moved || o.refresh) && o.answered === o.gen && !o.session.deriving()) {
    o.refresh = false;
    post({ push: "window", key: o.key, gen: o.gen, lanes: posted.pack(o.key, JSON.parse(o.session.answer()) as SessionLane[]) });
  } else if (changed) pushTaken(o);
}

/** Pushes the lanes that have taken the window being derived, their own runs ready before those
 * stacked on them, each once: the others keep what they drew. */
function pushTaken(o: Open): void {
  if (o.asked !== o.gen || o.answered === o.gen) return;
  const taken = (JSON.parse(o.session.taken()) as number[]).filter((k) => !o.sent.has(k));
  if (taken.length === 0) return;
  for (const k of taken) o.sent.add(k);
  post({ push: "window", key: o.key, gen: o.gen, lanes: posted.pack(o.key, JSON.parse(o.session.answerOf(JSON.stringify(taken))) as SessionLane[]) });
}

/** Pushes the aliases that changed since the bind's answer or the last push, where any did. */
function pushAliases(o: Open): void {
  const changed = o.session.aliasesChanged();
  if (changed === "[]") return;
  post({ push: "aliases", key: o.key, changed: JSON.parse(changed) as AliasChange[] });
}

/** `o`'s foot as the page last asked for it; null where it hasn't. */
const footOf = (o: Open): string => (o.foot ? o.session.foot(o.foot.notes, o.foot.mayWrite) : "null");

/** Pushes the passes' progress, the line on the decode record, where the List's span, the find and
 * the errors stand, and the foot, where any changed since last pushed; whether what a window draws
 * may have changed with it, as it hasn't where only the find, the errors or the foot went on. */
function pushProgress(o: Open): boolean {
  const progress = o.session.progress();
  const line = o.session.recordLine();
  const listing = o.session.listing();
  const finding = o.session.search(false);
  const moved = progress !== o.pushed.progress || line !== o.pushed.line || listing !== o.pushed.listing;
  const errors = o.session.search(true);
  const foot = footOf(o);
  if (!moved && finding === o.pushed.finding && errors === o.pushed.errors && foot === o.pushed.foot) return false;
  Object.assign(o.pushed, { progress, line, listing, finding, errors, foot });
  const passes = JSON.parse(progress) as Progress[];
  post({
    push: "progress",
    key: o.key,
    progress: passes,
    line: JSON.parse(line) as RecordLine | null,
    listing: JSON.parse(listing) as Listed | null,
    finding: JSON.parse(finding) as Finding | null,
    errors: errors === "null" ? null : { ...(JSON.parse(errors) as Omit<Errors, "ticks">), ticks: passes.map((_, k) => o.session.errorTicks(k)) },
    foot: JSON.parse(foot) as FootEntry[] | null,
  });
  return moved;
}

/** Reads ahead, for `r`, what a synchronous read of `s` couldn't. */
const regained = (r: Reader, s: Store, lost: Lost, signal: AbortSignal, wanted = signal): Promise<void> =>
  readAhead(r, s, [[lost.from, lost.to - lost.from]], signal, wanted, lost.why);

/** What `make` makes from what `o`'s recipe reads, and again where a change of the recipe ends the
 * waits for that. */
async function forRecipe<T>(o: Open, signal: AbortSignal, make: (wanted: AbortSignal) => Promise<T>): Promise<T> {
  for (;;) {
    const { signal: stands } = o.wants.stop;
    try {
      return await make(AbortSignal.any([signal, stands]));
    } catch (e) {
      if (signal.aborted || !stands.aborted) throw e;
    }
  }
}

/** Lets go of each of `o`'s waiters whose wait is over, or all of them where nothing is left to
 * step. */
function letGo(o: Open, all: boolean): void {
  for (const w of o.waiters) {
    if (!all && !w.test()) continue;
    o.waiters.delete(w);
    w.resolve();
  }
}

/** Steps `o`'s host a slice at a time while it has work or the panel's indexes are reading,
 * turning to the worker's messages between slices. */
function step(o: Open): void {
  if (o.stepping || o.failed || o.closed) return;
  o.stepping = true;
  void (async () => {
    try {
      for (;;) {
        const { store } = o;
        store.lost = null;
        const stepped = JSON.parse(o.session.step(SLICE)) as { ran: boolean; changed: boolean; reading: boolean };
        o.reading = stepped.reading;
        const more = stepped.ran || stepped.reading;
        push(o, stepped.changed, !more);
        // What waits for a read holds up nothing else, and steps on once it lands.
        const lost = store.lost as Lost | null;
        letGo(o, !more && !lost);
        if (lost) {
          // A lane whose last window covers this one changes nothing in taking it.
          pushTaken(o);
          void mend(o, lost);
        }
        // What failed can have been wanted by a recipe before this one alone.
        else recovered(o);
        feed(o);
        if (!more) break;
        await turn();
        if (o.closed || o.failed) break;
      }
    } catch (e) {
      if (o.store.lost) {
        // How far it came, which the page shows beside why.
        push(o, false, true);
        letGo(o, false);
        void mend(o, o.store.lost);
      } else fail(o, e);
    } finally {
      o.stepping = false;
    }
  })();
}

/** `o` couldn't read `lost`: reads it ahead until it lands, or `signal` aborts, then steps on.
 * Meanwhile a request steps again at once, as it may need none of it. */
async function mend(o: Open, lost: Lost, signal = o.stop.signal): Promise<void> {
  const { stop, mending } = o.wants;
  if ([...mending].some((m) => m.from <= lost.from && lost.to <= m.to)) return;
  mending.add(lost);
  try {
    await regained(o, o.store, lost, o.stop.signal, AbortSignal.any([signal, o.stop.signal, stop.signal]));
  } catch (e) {
    // The recipe in its place steps by itself.
    if (stop.signal.aborted) return;
    if (!signal.aborted) fail(o, e);
  } finally {
    mending.delete(lost);
  }
  step(o);
}

/** A step of `o` failed, or a read for one that no other try answers: nothing steps until the next
 * request. */
function fail(o: Open, e: unknown): void {
  if (o.closed) return;
  const err = (o.failed = failure(e));
  for (const w of o.waiters) w.reject(err);
  o.waiters.clear();
  post({ push: "failed", key: o.key, name: err.name, message: err.message, again: false });
}

/** Fetches what the search that goes first in `o` reads next, a list's rows, a find or the errors,
 * and has it read that. A window goes first: it stops this fetch, and nothing is fetched or read for
 * a search until it is answered. */
function feed(o: Open): void {
  if (o.feeding || o.window || o.failed || o.closed || !o.session.searchWaits()) return;
  const feeding = { stop: new AbortController(), done: Promise.resolve() };
  // Before it begins: it may be over at once.
  o.feeding = feeding;
  feeding.done = fed(o, feeding.stop);
}

async function fed(o: Open, stop: AbortController): Promise<void> {
  const { signal: stands } = o.wants.stop;
  const wanted = AbortSignal.any([stop.signal, stands]);
  try {
    for (let round = 0; round < ROUNDS; round++) {
      const plan = JSON.parse(o.session.searchPlan()) as { ready: boolean; ranges: [number, number][]; of: { search: number; analysis: number; to: number } | { search: null } };
      await readAhead(o, o.store, plan.ranges, stop.signal, wanted);
      if (o.closed || o.window) return;
      if (!plan.ready) continue;
      const { of } = plan;
      if (of.search === null) return;
      // Another in its place since, or one that started over, has another number.
      o.session.searchOn(of.search, of.analysis, of.to);
      step(o);
      return;
    }
  } catch (e) {
    if (!wanted.aborted) fail(o, e);
  } finally {
    o.feeding = null;
    // A window that stopped it asks for its own reads, and says once it is answered.
    if (!o.window) recovered(o);
    feed(o);
  }
}

/** Waits until `test` holds or nothing is left to step, stepping `o` meanwhile. */
function until(o: Open, test: () => boolean, signal: AbortSignal): Promise<void> {
  if (o.closed) return Promise.reject(named("TickwaveClosed", `${o.store.name} is closed`));
  o.failed = null;
  return new Promise<void>((resolve, reject) => {
    const w: Waiter = {
      test,
      resolve: () => {
        signal.removeEventListener("abort", stop);
        resolve();
      },
      reject: (e) => {
        signal.removeEventListener("abort", stop);
        reject(e);
      },
    };
    const stop = () => {
      o.waiters.delete(w);
      reject(aborted());
    };
    signal.addEventListener("abort", stop, { once: true });
    o.waiters.add(w);
    step(o);
  });
}

/** `until`, for what waits for bytes that `feed` fetches: a step then has nothing left to do before
 * they are there. */
async function untilFed(o: Open, test: () => boolean, signal: AbortSignal): Promise<void> {
  for (;;) {
    await until(o, test, signal);
    // What it waited for may have come since it rested, and be read by now.
    if (test() || !(o.stepping || o.session.searchWaits())) return;
    // None is fetched while a window is.
    if (!o.stepping) await (o.feeding?.done ?? new Promise((r) => setTimeout(r, WAITING)));
    if (signal.aborted) throw aborted();
  }
}

/** A failure as the page hears of it: a panic's message where the module trapped. */
function failure(e: unknown): Error {
  if (panic) return named("TickwaveDecodePanic", `tickwave's decoding failed: ${panic}`);
  if (e instanceof Error) return e;
  return new Error(String(e));
}

const superseded = (gen: number) => new DOMException(`window ${gen} was superseded`, "AbortError");

/** How long a fold that waits for the decode, or for what the page gives, waits between looks, ms. */
const WAITING = 50;

/** Stops fold `key`, where there is one, and lets it go. */
function stopFold(key: string): void {
  const f = folds.get(key);
  if (!f) return;
  folds.delete(key);
  f.stopped = true;
  f.stop.abort();
  f.p.free();
  release(f.shared);
}

/** Pushes fold `f`'s image and where it stands. */
async function pushFold(f: Folding, state: PersistState): Promise<void> {
  const image = f.p.image() as Uint8ClampedArray<ArrayBuffer>;
  const bitmap = image.length > 0 ? await createImageBitmap(new ImageData(image, f.columns)) : null;
  if (f.stopped) {
    bitmap?.close();
    return;
  }
  scope.postMessage({ push: "persisted", key: f.key, bitmap, ...state }, bitmap ? [bitmap] : []);
}

/** A fold from its start, as `m` says. */
function foldOf(file: DecodeFile, m: Made): PersistSession {
  const p = new PersistSession(file, m.table, m.grid, m.colours);
  try {
    for (const g of m.given) p.give(g);
  } catch (e) {
    p.free();
    throw e;
  }
  return p;
}

/** Fold `f` after `ms` more, or null where a read failed, `f.store.lost`. A step that fails can have
 * counted part of an occurrence, so the fold then starts over, from the bytes held. */
function foldOn(f: Folding, ms: number): PersistState | null {
  f.store.lost = null;
  try {
    return JSON.parse(f.p.step(ms)) as PersistState;
  } catch (e) {
    if (!f.store.lost) throw e;
    const p = foldOf(f.store.file, f.made);
    f.p.free();
    f.p = p;
    return null;
  }
}

/** Steps fold `f` a slice at a time, fetching each stretch's blocks ahead and taking what its decode
 * session walked, until it can go no further: complete, refused, or stopped. It pushes its image at
 * most every `PUSH_EVERY` ms, and once at the end. */
async function runFold(f: Folding): Promise<void> {
  let pushedAt = -Infinity;
  let most = 0;
  try {
    for (;;) {
      for (let round = 0; round < ROUNDS; round++) {
        const at = f.p.plan();
        if (at.length === 0) break;
        const ranges: [number, number][] = [];
        for (let k = 0; k < at.length; k += 2) ranges.push([at[k], at[k + 1]]);
        await readAhead(f, f.store, ranges, f.stop.signal);
      }
      if (f.stopped) return;
      const o = f.decode ? await sessions.get(f.decode)?.catch(() => null) : null;
      if (o && !o.closed) {
        // What it hasn't walked never comes.
        if (o.failed) throw o.failed;
        f.p.feed(o.session);
        // The walk derives in the session's own steps.
        step(o);
      }
      const state = foldOn(f, SLICE);
      if (!state) {
        await regained(f, f.store, f.store.lost!, f.stop.signal);
        continue;
      }
      const folded = state.folded.reduce((a, b) => a + b, 0);
      const ended = state.complete || state.refused !== null;
      const t = performance.now();
      // One started over counts to where it was before it shows again.
      if (ended || (folded >= most && t - pushedAt >= PUSH_EVERY)) {
        most = folded;
        pushedAt = t;
        await pushFold(f, state);
      }
      if (ended || f.stopped) return;
      if (state.waiting !== null) await new Promise((r) => setTimeout(r, WAITING));
      else await turn();
      if (f.stopped) return;
    }
  } catch (e) {
    if (f.stopped) return;
    const err = failure(e);
    post({ push: "failed", key: f.key, name: err.name, message: err.message, again: false });
  }
}

/** Starts the fold `m` asks for, in place of `m.key`'s. */
async function persist(m: Extract<DecodeRequest, { op: "persist" }>, signal: AbortSignal): Promise<null> {
  stopFold(m.key);
  const at = { id: m.id, op: "bind", key: m.key, url: m.url, tail: m.tail, file: m.file, timeout: m.timeout, keepBytes: m.keepBytes, tables: [], aliases: [] } as const;
  const made: Made = { table: JSON.stringify(m.table), grid: JSON.stringify(m.grid), colours: JSON.stringify(m.colours), given: [JSON.stringify(m.given)] };
  const r = reader(m.key);
  const f = await over(r, at, signal, async (store, shared): Promise<Folding> => {
    const p = await called(r, store, () => foldOf(store.file, made), signal);
    return { ...reader(m.key), store, shared, p, made, columns: m.grid.columns, decode: m.decode ?? null, stop: new AbortController(), stopped: false };
  });
  folds.set(m.key, f);
  void runFold(f);
  return null;
}

function folding(key: string): Folding {
  const f = folds.get(key);
  if (!f) throw new Error(`no fold ${key}`);
  return f;
}

async function opened(key: string): Promise<Open> {
  const o = sessions.get(key);
  if (!o) throw new Error(`${key} is not bound`);
  return o;
}

function spansOf(s: DecodeSession, of: RowsOf): Float64Array {
  if ("list" in of) return s.listSpans(of.list.n, of.list.columns);
  return s.foundSpans(of.found.errors, JSON.stringify(of.found.narrowed));
}

async function handle(m: DecodeRequest, signal: AbortSignal): Promise<unknown> {
  switch (m.op) {
    case "bind": {
      const old = await sessions.get(m.key)?.catch(() => null);
      sessions.delete(m.key);
      if (old) close(old);
      const o = bind(m, signal);
      sessions.set(m.key, o);
      o.catch(() => sessions.get(m.key) === o && sessions.delete(m.key));
      const s = await o;
      const [progress, line] = [s.session.progress(), s.session.recordLine()];
      [s.pushed.progress, s.pushed.line] = [progress, line];
      const bound: Bound = {
        analyses: JSON.parse((s.pushed.analyses = s.session.analyses())) as Analyses,
        aliases: JSON.parse(s.session.aliases()) as Aliases,
        progress: JSON.parse(progress) as Progress[],
        line: JSON.parse(line) as RecordLine | null,
      };
      if (m.errors) s.session.findErrors();
      step(s);
      return bound;
    }
    case "window": {
      const o = await opened(m.key);
      if (m.gen <= o.gen) throw superseded(m.gen);
      o.gen = m.gen;
      // A newer window stops this one's fetches and its wait.
      o.window?.abort();
      const stop = (o.window = new AbortController());
      // And a find's or the errors': they ask again for what didn't come once this is answered.
      o.feeding?.stop.abort();
      const both = AbortSignal.any([signal, stop.signal]);
      const window = JSON.stringify(m.window);
      const t0 = performance.now();
      const [requests, bytes] = [o.store.counts.ahead.requests, o.store.counts.ahead.bytes];
      let t1 = t0;
      try {
        // The windows asked while the last was answered come first, and the newest stops the rest.
        await turn();
        both.throwIfAborted();
        await forRecipe(o, both, async (wanted) => {
          for (let round = 0; round < ROUNDS; round++) {
            const plan = JSON.parse(o.session.plan(window)) as { ready: boolean; ranges: [number, number][] };
            // Each chain derives from what came. A plan that isn't ready has no chain start.
            const later = plan.ready ? (lost: Lost) => void mend(o, lost, both) : null;
            await readAhead(o, o.store, plan.ranges, both, wanted, null, later);
            if (plan.ready) break;
          }
          t1 = performance.now();
          await called(o, o.store, () => o.session.window(window), both, wanted, true);
        });
        [o.asked, o.sent] = [m.gen, new Set()];
        await until(o, () => !o.session.deriving(), both);
      } catch (e) {
        throw stop.signal.aborted ? superseded(m.gen) : e;
      } finally {
        if (o.window === stop) {
          o.window = null;
          feed(o);
        }
      }
      o.refresh = false;
      o.answered = m.gen;
      // It may have needed nothing of what a window before it couldn't read.
      recovered(o);
      const answer = JSON.parse(o.session.answer()) as SessionLane[];
      const t2 = performance.now();
      o.last = { fetchMs: t1 - t0, deriveMs: t2 - t1, ahead: { requests: o.store.counts.ahead.requests - requests, bytes: o.store.counts.ahead.bytes - bytes } };
      return answer;
    }
    case "select": {
      const o = await opened(m.key);
      await until(o, () => !o.reading, signal);
      return JSON.parse(o.session.select(m.analysis, JSON.stringify(m.item)));
    }
    case "noteMoment": {
      const o = await opened(m.key);
      for (let round = 1; ; round++) {
        await until(o, () => !o.reading, signal);
        const answer = JSON.parse(o.session.noteMoment(m.start, m.end, [...m.channels])) as (MomentAnswer & { readonly fetch: Ranges }) | null;
        if (!answer || answer.fetch.length === 0 || round === ROUNDS) return answer;
        try {
          await readAhead(o, o.store, answer.fetch, signal);
        } catch (e) {
          // It has the rest to say all the same.
          if (readFailed(e)) return answer;
          throw e;
        }
      }
    }
    case "cite": {
      const o = await opened(m.key);
      await until(o, () => !o.reading, signal);
      return JSON.parse(o.session.cite(m.citation, m.window ? JSON.stringify(m.window) : undefined)) as Cited;
    }
    case "stretch": {
      const o = await opened(m.key);
      return JSON.parse(o.session.stretch(m.analysis, m.kind, m.at, m.next)) as Stretch;
    }
    case "items": {
      const o = await opened(m.key);
      return JSON.parse(o.session.items(m.analysis, Uint16Array.from(m.hidden))) as ItemAt[];
    }
    case "apart": {
      const o = await opened(m.key);
      return JSON.parse(o.session.apart(m.analysis, m.at, JSON.stringify(m.window))) as [number, number] | null;
    }
    case "listOn": {
      const o = await opened(m.key);
      o.listed?.abort();
      const stop = (o.listed = new AbortController());
      if (!m.ask) {
        o.session.listOn(undefined);
        return null;
      }
      const ask = JSON.stringify(m.ask);
      const all = AbortSignal.any([signal, stop.signal, o.stop.signal]);
      // A change of the recipe lets the list go, and the page asks for it again.
      const { signal: stands } = o.wants.stop;
      const wanted = AbortSignal.any([all, stands]);
      const listing = () => JSON.parse(o.session.listing()) as Listed | null;
      try {
        // Fetched ahead as a window's derive is, where the pass has counted the items already; a
        // derive that waits for the pass reads as it goes.
        for (let round = 0; round < ROUNDS; round++) {
          const plan = JSON.parse(o.session.listPlan(ask)) as { ready: boolean; ranges: [number, number][] };
          await readAhead(o, o.store, plan.ranges, all, wanted);
          if (plan.ready) break;
        }
        const moved = await called(o, o.store, () => o.session.listOn(ask), all, wanted);
        // What is being fetched may be for rows that nobody waits for now.
        if (moved) o.feeding?.stop.abort();
        const settled = (at: Listed | null) => !at || (at.state !== "decoding" && at.state !== "waiting");
        await untilFed(o, () => settled(listing()), all);
      } catch (e) {
        if (!stop.signal.aborted && !stands.aborted) throw e;
        if (!o.window) recovered(o);
        return null;
      }
      return listing();
    }
    case "list": {
      const o = await opened(m.key);
      return JSON.parse(o.session.list(m.n, m.rows[0], m.rows[1], JSON.stringify(m.item))) as ListPage | null;
    }
    case "listCounts": {
      const o = await opened(m.key);
      return o.session.listCounts(m.columns);
    }
    case "listAll": {
      const o = await opened(m.key);
      if (m.go === "stop") {
        o.session.dropAll();
        return null;
      }
      if (m.go === "begin") o.session.readAll();
      let came: RowsRead | null | undefined;
      const comes = () => {
        // What came is taken once.
        if (came === undefined || (came !== null && came.rows === 0 && came.share < 1)) came = JSON.parse(o.session.takeAll()) as RowsRead | null;
        return came === null || came.rows > 0 || came.share === 1;
      };
      await untilFed(o, comes, signal);
      return came ?? null;
    }
    case "find": {
      const o = await opened(m.key);
      const looks = o.session.find(undefined, undefined, m.typed, Float64Array.from(m.notes));
      if (!looks) o.feeding?.stop.abort();
      o.failed = null;
      step(o);
      return looks;
    }
    case "found": {
      const o = await opened(m.key);
      return JSON.parse(o.session.found(m.errors, JSON.stringify(m.narrowed), m.rows[0], m.rows[1], JSON.stringify(m.item))) as FoundPage | null;
    }
    case "expect":
    case "expectOnly": {
      const o = await opened(m.key);
      if (m.op === "expect") o.session.expect(JSON.stringify(m.of), m.expects);
      else o.session.expectOnly(JSON.stringify(m.all));
      // The window's items wear the mark of an error no more, or again.
      o.refresh = true;
      push(o, false, true);
      step(o);
      return JSON.parse(o.session.expected()) as Expected;
    }
    case "values": {
      const o = await opened(m.key);
      o.session.setValues(m.values);
      o.refresh = true;
      push(o, false, true);
      step(o);
      return null;
    }
    case "listAtMost": {
      const o = await opened(m.key);
      o.session.setListAtMost(m.items);
      return null;
    }
    case "keeps": {
      const o = await opened(m.key);
      return JSON.parse(o.session.listKeeps(m.analysis ?? undefined, m.window[0], m.window[1], m.columns)) as Keeps | null;
    }
    case "spans": {
      const o = await opened(m.key);
      await until(o, () => !o.reading, signal);
      return spansOf(o.session, m.of);
    }
    case "foot": {
      const o = await opened(m.key);
      o.foot = { notes: m.notes, mayWrite: m.mayWrite };
      return JSON.parse((o.pushed.foot = footOf(o))) as FootEntry[];
    }
    case "typed": {
      await load();
      const matched = m.texts.flatMap((text, k) => (matches(m.typed, text) ? [k] : []));
      return { matched, time: typedTime(m.typed, m.timebase.num, m.timebase.den, m.length) ?? null } satisfies TypedOf;
    }
    case "module": {
      await load();
      return JSON.parse(loadedDecoders().load(m.bytes)) as string[];
    }
    case "rank": {
      await load();
      return JSON.parse(rank(m.typed, JSON.stringify(m.choices))) as Ranked;
    }
    case "text": {
      const o = await opened(m.key);
      return JSON.parse(o.session.text(m.n, m.rows[0], m.rows[1], m.columns)) as TextPage | null;
    }
    case "aliasState": {
      const o = await opened(m.key);
      return JSON.parse(o.session.aliasState(m.alias)) as AliasState | null;
    }
    case "watch": {
      const o = await opened(m.key);
      if (!o.session.watch(m.citation)) return null;
      // Its derive's reads ahead of the step that starts it, as a bind's aliases' are.
      const all = AbortSignal.any([signal, o.stop.signal]);
      await forRecipe(o, all, async (wanted) => {
        for (let round = 0; round < ROUNDS; round++) {
          const plan = JSON.parse(o.session.citePlan()) as { ready: boolean; ranges: [number, number][] };
          await readAhead(o, o.store, plan.ranges, all, wanted);
          if (plan.ready) break;
        }
      });
      step(o);
      return null;
    }
    case "setRecipe":
    case "useRecording":
    case "useRecordingAll":
    case "takeDecoders":
    case "change":
    case "shape": {
      const o = await opened(m.key);
      const before = o.session.analyses();
      let taken = false;
      let analyses: string;
      try {
        if (m.op === "setRecipe") o.session.setRecipe(m.text);
        else if (m.op === "useRecording") o.session.useRecording(m.alias, m.on);
        else if (m.op === "useRecordingAll") o.session.useRecordingAll(m.on);
        else if (m.op === "takeDecoders") o.session.setDecoders(loadedDecoders());
        else if (m.op === "shape") o.session.setShape(JSON.stringify(m.shape));
        else if (!o.session.change(JSON.stringify(m.change))) return null;
        taken = true;
        analyses = o.pushed.analyses = o.session.analyses();
        // The line on the decode record as the change leaves it, before the answer: the view lays
        // it out with the change, not a push later, so nothing moves after the view settles.
        o.pushedAt = performance.now();
        pushProgress(o);
        // A change can leave both progress and the window contents identical.
        o.refresh = true;
      } finally {
        // Made, or refused part way through a recipe: the steps push the window answered last
        // once it is derived again, and the analyses where the answer won't carry them. They
        // start after this answer goes, so the page has the analyses before a window of them.
        if (taken || o.session.analyses() !== before) {
          o.wants.stop.abort();
          o.wants = wants();
        }
        o.reading = true;
        o.failed = null;
        setTimeout(() => step(o), 0);
      }
      return JSON.parse(analyses) as Analyses;
    }
    case "names": {
      const o = await opened(m.key);
      o.session.setNames(JSON.stringify(m.names));
      return JSON.parse((o.pushed.analyses = o.session.analyses())) as Analyses;
    }
    case "laid":
      return JSON.parse((await opened(m.key)).session.laid()) as LaidDecoder[];
    case "fetched": {
      const o = await opened(m.key);
      return {
        ahead: { ...o.store.counts.ahead },
        sync: { ...o.store.counts.sync },
        whole: o.store.bytes instanceof HttpBytes && o.store.bytes.whole !== null,
        decoded: o.store.file.decoded(),
        lastWindow: o.last,
      } satisfies Fetched;
    }
    case "close": {
      const o = sessions.get(m.key);
      sessions.delete(m.key);
      if (o) close(await o);
      posted.forget(m.key);
      return null;
    }
    case "persist":
      return persist(m, signal);
    case "persistGiven": {
      const f = folding(m.key);
      const given = JSON.stringify(m.given);
      f.p.give(given);
      f.made.given.push(given);
      return null;
    }
    case "persistColours": {
      const f = folding(m.key);
      f.p.setColours((f.made.colours = JSON.stringify(m.colours)));
      // Shaded again from the counts it holds: one slice of folding at most comes with it.
      const state = foldOn(f, 0);
      if (state) await pushFold(f, state);
      return null;
    }
    case "persistAt":
      return JSON.parse(folding(m.key).p.countAt(m.x, m.y));
    case "persistStop":
      stopFold(m.key);
      return null;
  }
}

speakAsThePage();
scope.onmessage = (e) => {
  const m = e.data;
  if (m.op === "abort") running.get(m.id)?.abort();
  else void run(m);
};

async function run(m: DecodeRequest): Promise<void> {
  const controller = new AbortController();
  running.set(m.id, controller);
  let reply: DecodeReply;
  try {
    if (panic) throw failure(null);
    const value = await handle(m, controller.signal);
    reply = m.op === "window" ? { id: m.id, ok: true, key: m.key, lanes: posted.pack(m.key, value as SessionLane[]) } : { id: m.id, ok: true, value };
  } catch (err) {
    const e = controller.signal.aborted && !(err instanceof DOMException) ? aborted() : failure(err);
    reply = { id: m.id, ok: false, name: e.name, message: e.message };
  } finally {
    running.delete(m.id);
  }
  post(reply);
}
