// The decode worker: tickwave-decode.wasm, and each recording a page decodes. The module reads a
// recording's bytes through `tickwaveDecodeRead`, synchronously: a range request, or a local
// file's read. Before then the worker fetches what it knows a read will need, in parallel: the
// tail and the magic, or the magic alone beside the viewer's tail the page hands over, then the
// decode record's head, and before a window derives, the frame and blocks its plan names. The
// host steps in slices, so an abort or a newer window gets in between.

import init, { DecodeFile, DecodeSession } from "../../../crates/decode-wasm/pkg/escapement_tickwave_decode_wasm.js";
import { aborted, named } from "../source.ts";
import { FileBytes, HttpBytes, type Bytes, type Fetch } from "../wasm/bytes.ts";
import type { FileTail } from "../wasm/client.ts";
import { FIRST_READ } from "../wasm/protocol.ts";
import {
  READ_TIMEOUT,
  type Aliases,
  type AliasState,
  type Analyses,
  type Bound,
  type Cited,
  type DecodePush,
  type DecodeReply,
  type DecodeRequest,
  type Fetched,
  type LaneAnswer,
  type ListPage,
  type Progress,
  type TextPage,
  type ToDecodeWorker,
} from "./protocol.ts";

// A worker's own global, which the page's DOM types leave out.
declare const FileReaderSync: { new (): { readAsArrayBuffer(blob: Blob): ArrayBuffer } };
const scope = self as unknown as { postMessage(m: DecodeReply | DecodePush): void; onmessage: ((e: MessageEvent<ToDecodeWorker>) => void) | null };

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
let loaded: Promise<unknown> | null = null;
// By import.meta.url, never self.location: a page on another origin runs this module from a blob
// of its own, so self.location is that blob.
const load = () => (loaded ??= init({ module_or_path: new URL("./tickwave-decode.wasm", import.meta.url) }));

interface Counts {
  ahead: { requests: number; bytes: number };
  sync: { requests: number; bytes: number };
}

/** A recording's synchronous read, by its number. */
const readers = new Map<number, (from: number, to: number) => Uint8Array>();
let nextFile = 1;

const globals = globalThis as Record<string, unknown>;
globals.tickwaveDecodeRead = (file: number, from: number, to: number): Uint8Array => {
  const read = readers.get(file);
  if (!read) throw new Error("the recording is closed");
  return read(from, to);
};
globals.tickwaveDecodePanicked = (message: string) => {
  panic = message;
};

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Bytes [from, to) of `url` by a synchronous range request. A server that sends the whole file
 * has it kept, and `whole` hears of it. */
function syncHttp(url: string, name: string, timeout: number, counts: Counts, whole: (b: Uint8Array) => void) {
  let all: Uint8Array | null = null;
  return (from: number, to: number): Uint8Array => {
    if (all) return all.slice(from, to);
    const x = new XMLHttpRequest();
    x.open("GET", url, false);
    x.responseType = "arraybuffer";
    x.timeout = timeout;
    x.setRequestHeader("Range", `bytes=${from}-${to - 1}`);
    try {
      x.send();
    } catch (e) {
      throw named("TickwaveNetworkError", `${name}: no answer for bytes ${from} to ${to} (${message(e)})`);
    }
    counts.sync.requests++;
    if (x.status === 200) {
      all = new Uint8Array(x.response as ArrayBuffer);
      counts.sync.bytes += all.length;
      whole(all);
      return all.slice(from, to);
    }
    if (x.status !== 206) throw named("TickwaveHttpError", `${name}: HTTP ${x.status}`);
    const encoding = x.getResponseHeader("content-encoding");
    if (encoding && encoding !== "identity") throw new Error(`${name}: the server compresses it (${encoding}), so its byte ranges are unreliable`);
    const range = /^bytes (\d+)-/.exec(x.getResponseHeader("content-range") ?? "");
    if (range && Number(range[1]) !== from) throw new Error(`${name}: asked for bytes from ${from}, got ${range[1]}`);
    const bytes = new Uint8Array(x.response as ArrayBuffer);
    counts.sync.bytes += bytes.length;
    if (bytes.length !== to - from) throw new Error(`${name}: asked for bytes ${from} to ${to}, got ${bytes.length}`);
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
      throw new Error(`${file.name} could not be read: it may have changed or moved since it was chosen (${message(e)})`);
    }
    counts.sync.requests++;
    counts.sync.bytes += bytes.byteLength;
    if (bytes.byteLength !== to - from) throw new Error(`${file.name} ended early: it may have changed since it was chosen`);
    return new Uint8Array(bytes);
  };
}

/** A fetch for the reads ahead: past the browser's HTTP cache, which in Chromium makes concurrent
 * ranges of one URL wait for each other, with a timeout each, counted. */
function aheadFetch(timeout: number, counts: Counts): Fetch {
  return async (url, init) => {
    const signal = init.signal ? AbortSignal.any([init.signal, AbortSignal.timeout(timeout)]) : AbortSignal.timeout(timeout);
    counts.ahead.requests++;
    const res = await fetch(url, { ...init, cache: "no-store", signal });
    const body = res.arrayBuffer.bind(res);
    res.arrayBuffer = async () => {
      const b = await body();
      counts.ahead.bytes += b.byteLength;
      return b;
    };
    return res;
  };
}

interface Waiter {
  test(): boolean;
  resolve(): void;
  reject(e: unknown): void;
}

interface Open {
  readonly name: string;
  readonly number: number;
  readonly bytes: Bytes;
  readonly file: DecodeFile;
  readonly session: DecodeSession;
  readonly counts: Counts;
  readonly key: string;
  /** The highest window generation asked for, and what stops its request. */
  gen: number;
  window: AbortController | null;
  /** The generation last answered, whose changes are pushed. */
  answered: number;
  stepping: boolean;
  /** The panel's indexes are still reading their stores. */
  reading: boolean;
  /** A step failed: nothing steps until the next request. */
  failed: boolean;
  closed: boolean;
  waiters: Set<Waiter>;
  pushedAt: number;
  pushed: { progress: string; line: string; aliases: string; analyses: string };
  last: Fetched["lastWindow"];
}

const sessions = new Map<string, Promise<Open>>();
const running = new Map<number, AbortController>();

const post = (m: DecodeReply | DecodePush) => scope.postMessage(m);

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

/** Fetches `ranges` ([offset, length] each) in parallel into `file`. */
async function fetchAhead(file: DecodeFile, bytes: Bytes, ranges: readonly (readonly [number, number])[], signal: AbortSignal): Promise<void> {
  await Promise.all(ranges.map(async ([o, l]) => hold(file, bytes, o, await bytes.read(o, o + l, signal))));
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
async function magicRound(bytes: Bytes, given: FileTail, signal: AbortSignal) {
  const tail = { bytes: given.bytes, size: given.size };
  if (given.from === 0) return { tail, magic: null, whole: null };
  const magic = await bytes.read(0, MAGIC, signal);
  return { tail, magic, whole: bytes instanceof HttpBytes ? bytes.whole : null };
}

async function bind(m: Extract<DecodeRequest, { op: "bind" }>, signal: AbortSignal): Promise<Open> {
  await load();
  const counts: Counts = { ahead: { requests: 0, bytes: 0 }, sync: { requests: 0, bytes: 0 } };
  const timeout = m.timeout ?? READ_TIMEOUT;
  const bytes: Bytes = m.file ? new FileBytes(m.file, m.file.name) : new HttpBytes(m.url!, aheadFetch(timeout, counts));
  const { tail, magic, whole } = !m.file && m.tail ? await magicRound(bytes, m.tail, signal) : await firstRound(bytes, signal);
  const size = whole?.length ?? tail!.size;
  const number = nextFile++;
  const file = new DecodeFile(number, size, m.keepBytes ?? 0);
  let session: DecodeSession;
  try {
    readers.set(
      number,
      m.file
        ? syncFile(m.file, counts)
        : syncHttp(m.url!, bytes.name, timeout, counts, (b) => queueMicrotask(() => readers.has(number) && file.whole(b))),
    );
    if (whole) file.whole(whole);
    else {
      file.add(size - tail!.bytes.length, tail!.bytes);
      if (magic) file.add(0, magic);
    }
    for (let round = 0; round < ROUNDS; round++) {
      const at = file.openRanges();
      if (at.length === 0) break;
      const ranges: [number, number][] = [];
      for (let k = 0; k < at.length; k += 2) ranges.push([at[k], at[k + 1]]);
      await fetchAhead(file, bytes, ranges, signal);
    }
    session = DecodeSession.bind(file, JSON.stringify(m.tables), JSON.stringify(m.aliases));
  } catch (e) {
    readers.delete(number);
    file.free();
    throw e;
  }
  try {
    // The aliases' derives start at the first step: their plan comes first, a round for each
    // level of index pages, then their frames and blocks together.
    for (let round = 0; round < ROUNDS; round++) {
      const plan = JSON.parse(session.citePlan()) as { ready: boolean; ranges: [number, number][] };
      await fetchAhead(file, bytes, plan.ranges, signal);
      if (plan.ready) break;
    }
  } catch (e) {
    readers.delete(number);
    session.free();
    file.free();
    throw e;
  }
  return {
    name: bytes.name,
    number,
    bytes,
    file,
    session,
    counts,
    key: m.key,
    gen: -Infinity,
    window: null,
    answered: -Infinity,
    stepping: false,
    reading: true,
    failed: false,
    closed: false,
    waiters: new Set(),
    pushedAt: -Infinity,
    pushed: { progress: "", line: "", aliases: "", analyses: "" },
    last: null,
  };
}

function close(o: Open): void {
  if (o.closed) return;
  o.closed = true;
  o.window?.abort();
  for (const w of o.waiters) w.reject(named("TickwaveClosed", `${o.name} is closed`));
  o.waiters.clear();
  readers.delete(o.number);
  o.session.free();
  o.file.free();
}

/** Pushes what changed since it was last pushed: progress, the aliases and the analyses at most
 * every `PUSH_EVERY` ms, or now where `now`; the answered window where what it draws changed. */
function push(o: Open, changed: boolean, now: boolean): void {
  const t = performance.now();
  let moved = false;
  if (now || t - o.pushedAt >= PUSH_EVERY) {
    o.pushedAt = t;
    const progress = o.session.progress();
    const line = o.session.recordLine();
    if (progress !== o.pushed.progress || line !== o.pushed.line) {
      [o.pushed.progress, o.pushed.line] = [progress, line];
      moved = true;
      post({ push: "progress", key: o.key, progress: JSON.parse(progress) as Progress[], line: JSON.parse(line) as string | null });
    }
    const aliases = o.session.aliases();
    if (aliases !== o.pushed.aliases) {
      o.pushed.aliases = aliases;
      post({ push: "aliases", key: o.key, aliases: JSON.parse(aliases) as Aliases });
    }
    const analyses = o.session.analyses();
    if (analyses !== o.pushed.analyses) {
      if (o.pushed.analyses) post({ push: "decoders", key: o.key, analyses: JSON.parse(analyses) as Analyses });
      o.pushed.analyses = analyses;
    }
  }
  if ((changed || moved) && o.answered === o.gen && !o.session.deriving()) {
    post({ push: "window", key: o.key, gen: o.gen, lanes: JSON.parse(o.session.answer()) as LaneAnswer[] });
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
        const stepped = JSON.parse(o.session.step(SLICE)) as { ran: boolean; changed: boolean; reading: boolean };
        o.reading = stepped.reading;
        const more = stepped.ran || stepped.reading;
        push(o, stepped.changed, !more);
        for (const w of o.waiters) {
          if (more && !w.test()) continue;
          o.waiters.delete(w);
          w.resolve();
        }
        if (!more) break;
        await turn();
        if (o.closed || o.failed) break;
      }
    } catch (e) {
      if (o.closed) return;
      o.failed = true;
      const err = failure(e);
      for (const w of o.waiters) w.reject(err);
      o.waiters.clear();
      post({ push: "failed", key: o.key, name: err.name, message: err.message });
    } finally {
      o.stepping = false;
    }
  })();
}

/** Waits until `test` holds or nothing is left to step, stepping `o` meanwhile. */
function until(o: Open, test: () => boolean, signal: AbortSignal): Promise<void> {
  if (o.closed) return Promise.reject(named("TickwaveClosed", `${o.name} is closed`));
  o.failed = false;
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

/** A failure as the page hears of it: a panic's message where the module trapped. */
function failure(e: unknown): Error {
  if (panic) return named("TickwaveDecodePanic", `tickwave's decoding failed: ${panic}`);
  if (e instanceof Error) return e;
  return new Error(String(e));
}

const superseded = (gen: number) => new DOMException(`window ${gen} was superseded`, "AbortError");

async function opened(key: string): Promise<Open> {
  const o = sessions.get(key);
  if (!o) throw new Error(`${key} is not bound`);
  return o;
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
        aliases: JSON.parse((s.pushed.aliases = s.session.aliases())) as Aliases,
        progress: JSON.parse(progress) as Progress[],
        line: JSON.parse(line) as string | null,
      };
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
      const both = AbortSignal.any([signal, stop.signal]);
      const window = JSON.stringify(m.window);
      const t0 = performance.now();
      const [requests, bytes] = [o.counts.ahead.requests, o.counts.ahead.bytes];
      let t1 = t0;
      try {
        for (let round = 0; round < ROUNDS; round++) {
          const plan = JSON.parse(o.session.plan(window)) as { ready: boolean; ranges: [number, number][] };
          await fetchAhead(o.file, o.bytes, plan.ranges, both);
          if (plan.ready) break;
        }
        t1 = performance.now();
        o.session.window(window);
        await until(o, () => !o.session.deriving(), both);
      } catch (e) {
        throw stop.signal.aborted ? superseded(m.gen) : e;
      }
      o.answered = m.gen;
      const answer = JSON.parse(o.session.answer()) as LaneAnswer[];
      const t2 = performance.now();
      o.last = { fetchMs: t1 - t0, deriveMs: t2 - t1, ahead: { requests: o.counts.ahead.requests - requests, bytes: o.counts.ahead.bytes - bytes } };
      return answer;
    }
    case "select": {
      const o = await opened(m.key);
      await until(o, () => !o.reading, signal);
      return JSON.parse(o.session.select(m.analysis, JSON.stringify(m.item)));
    }
    case "cite": {
      const o = await opened(m.key);
      await until(o, () => !o.reading, signal);
      return JSON.parse(o.session.cite(m.citation)) as Cited;
    }
    case "list": {
      const o = await opened(m.key);
      await until(o, () => !o.reading, signal);
      return JSON.parse(o.session.list(m.analysis, Uint16Array.from(m.hidden), m.conditions, m.rows[0], m.rows[1], JSON.stringify(m.item))) as ListPage;
    }
    case "text": {
      const o = await opened(m.key);
      await until(o, () => !o.reading, signal);
      return JSON.parse(o.session.text(m.analysis, m.lines[0], m.lines[1])) as TextPage;
    }
    case "aliasState": {
      const o = await opened(m.key);
      return JSON.parse(o.session.aliasState(m.alias)) as AliasState | null;
    }
    case "setRecipe":
    case "useRecording":
    case "useRecordingAll":
    case "change": {
      const o = await opened(m.key);
      let analyses: string;
      try {
        if (m.op === "setRecipe") o.session.setRecipe(m.text);
        else if (m.op === "useRecording") o.session.useRecording(m.alias, m.on);
        else if (m.op === "useRecordingAll") o.session.useRecordingAll(m.on);
        else o.session.change(JSON.stringify(m.change));
        analyses = o.pushed.analyses = o.session.analyses();
      } finally {
        // Made, or refused part way through a recipe: the steps push the window answered last
        // once it is derived again, and the analyses where the answer won't carry them. They
        // start after this answer goes, so the page has the analyses before a window of them.
        o.reading = true;
        o.failed = false;
        setTimeout(() => step(o), 0);
      }
      return JSON.parse(analyses) as Analyses;
    }
    case "fetched": {
      const o = await opened(m.key);
      return { ahead: { ...o.counts.ahead }, sync: { ...o.counts.sync }, whole: o.bytes instanceof HttpBytes && o.bytes.whole !== null, lastWindow: o.last } satisfies Fetched;
    }
    case "close": {
      const o = sessions.get(m.key);
      sessions.delete(m.key);
      if (o) close(await o);
      return null;
    }
  }
}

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
    reply = { id: m.id, ok: true, value: await handle(m, controller.signal) };
  } catch (err) {
    const e = controller.signal.aborted && !(err instanceof DOMException) ? aborted() : failure(err);
    reply = { id: m.id, ok: false, name: e.name, message: e.message };
  } finally {
    running.delete(m.id);
  }
  post(reply);
}
