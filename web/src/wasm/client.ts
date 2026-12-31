// The page's side of the decoder: a Source for each .tickwave recording, answered by one worker that
// holds the WASM module. The worker starts when something first needs a recording.

import { declaredFromCore, fromCore, NONE_DECLARED, type Analysis, type Called, type CoreAnnotation, type DeclaredOverlay, type DeclaredPersistence, type Sidecar, type StoredView, type Waiting } from "../annotations.ts";
import { fileNameOf } from "../names.ts";
import type { Role } from "../roles.ts";
import type { PairsAsk, PairsPast, PairsRead, PairsReading, TotalsAsk, TotalsRead, TotalsReading } from "../pairs.ts";
import type { Grid } from "../render/columns.ts";
import type { DotsAsk, LengthDots, Pulse, PulseAsk } from "../render/lengths.ts";
import type { Cycles, CyclesAsk } from "../readouts.ts";
import { insist, type Insisting } from "../insist.ts";
import type { BundledRead, Loader } from "../registry.ts";
import { aborted, workedOut, type Channel, type Crossing, type CrossingTrace, type Edges, type Level, type Overview, type RecordingInfo, type Rests, type Samples, type Source, type SpanStatistics, type Swings, type Thresholds } from "../source.ts";
import type { Version } from "./bytes.ts";
import type { AnnotationsRead } from "./opened.ts";
import { FIRST_READ, MAX_DECODED, type Reply, type Request } from "./protocol.ts";
import { startWorker, type StartedWorker } from "./start.ts";

const settings = { firstRead: FIRST_READ, maxDecodedBytes: MAX_DECODED, cacheBytes: 192 << 20 };

/** Tuning for the decoder: the first read of a recording's head, the most it decodes from one
 * block, and the decoded-block cache. A recording opened earlier keeps the settings it opened with. */
export function configure(options: { firstRead?: number; maxDecodedBytes?: number; cacheBytes?: number }): void {
  Object.assign(settings, options);
}

let worker: StartedWorker | null = null;
let nextId = 1;
const pending = new Map<number, { resolve(v: unknown): void; reject(e: unknown): void }>();

function start(): StartedWorker {
  if (worker) return worker;
  const w = startWorker("tickwave-worker.js", "tickwave");
  w.onmessage = (e: MessageEvent<Reply>) => {
    const r = e.data;
    const p = pending.get(r.id);
    if (!p) return;
    pending.delete(r.id);
    if (r.ok) p.resolve(r.value);
    else p.reject(r.name === "AbortError" ? aborted() : Object.assign(new Error(r.message), { name: r.name }));
  };
  w.onerror = (e) => {
    const error = new Error(`tickwave's decoder failed to start: ${e.message || "see the console"}`);
    for (const p of pending.values()) p.reject(error);
    pending.clear();
    worker = null;
  };
  return (worker = w);
}

type Body = Request extends infer R ? (R extends { id: number } ? Omit<R, "id"> : never) : never;

/**
 * The requests not yet posted. The first queues a microtask that posts it, with every request made
 * before that microtask runs, in one message: the worker starts them in one task of its own, so
 * the reads they need, a view's channels' at once, go out together. A request made after it runs
 * goes in the next message.
 */
let batch: Request[] | null = null;

function post(w: StartedWorker, m: Request): void {
  if (!batch) {
    const b: Request[] = (batch = []);
    queueMicrotask(() => {
      batch = null;
      if (b.length > 0) w.postMessage(b.length === 1 ? b[0] : { op: "batch", requests: b });
    });
  }
  batch.push(m);
}

function call<T>(body: Body, signal?: AbortSignal): Promise<T> {
  if (signal?.aborted) return Promise.reject(aborted());
  const w = start();
  const id = nextId++;
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => {
      if (!pending.delete(id)) return;
      // Not posted yet: it goes no further. Else the worker stops it.
      const at = batch?.findIndex((m) => m.id === id) ?? -1;
      if (at >= 0) batch!.splice(at, 1);
      else w.postMessage({ op: "abort", id });
      reject(aborted());
    };
    pending.set(id, {
      resolve: (v) => {
        signal?.removeEventListener("abort", onAbort);
        resolve(v as T);
      },
      reject: (e) => {
        signal?.removeEventListener("abort", onAbort);
        reject(e);
      },
    });
    signal?.addEventListener("abort", onAbort, { once: true });
    post(w, { ...body, id } as Request);
  });
}

/** A file's last bytes, from `from` to its `size`, and the versions known to be that file. */
export interface FileTail {
  readonly from: number;
  readonly bytes: Uint8Array;
  readonly size: number;
  readonly versions: readonly Version[];
}

/** How much of a recording at an address `whole` reads at a time. */
const PIECE = 8 << 20;

export class WasmSource implements Source {
  readonly #key: string;
  readonly #url: string | null;
  readonly #file: File | null;
  readonly #sidecar: readonly File[];
  #info: Promise<RecordingInfo> | null = null;
  readonly #insists: { readonly on: WasmSource; readonly by: Insisting } | null;

  constructor(key: string, target: { url: string } | { file: File; sidecar?: readonly File[] }, insists: { readonly on: WasmSource; readonly by: Insisting } | null = null) {
    this.#key = key;
    this.#insists = insists;
    this.#url = "url" in target ? target.url : null;
    this.#file = "file" in target ? target.file : null;
    this.#sidecar = "file" in target ? (target.sidecar ?? []) : [];
  }

  /** The recording's file name, for the sidecar's `recording` check. */
  get fileName(): string | null {
    if (this.#file) return this.#file.name;
    return fileNameOf(new URL(this.#url!)) || null;
  }

  insisting(by: Insisting): WasmSource {
    return new WasmSource(this.#key, this.#file ? { file: this.#file, sidecar: this.#sidecar } : { url: this.#url! }, { on: this.plain, by });
  }

  get plain(): WasmSource {
    return this.#insists?.on ?? this;
  }

  #call<T>(body: Body, signal?: AbortSignal): Promise<T> {
    return this.#insists ? insist(() => call<T>(body, signal), this.#insists.by, signal) : call<T>(body, signal);
  }

  /** Opens the recording in the worker once; a failed open is tried again on the next call. */
  #open(): Promise<RecordingInfo> {
    if (this.#insists) return this.#insists.on.#open();
    this.#info ??= call<RecordingInfo>({
      op: "open",
      key: this.#key,
      ...(this.#url !== null && { url: this.#url }),
      ...(this.#file !== null && { file: this.#file }),
      firstRead: settings.firstRead,
      maxDecoded: settings.maxDecodedBytes,
      cacheBytes: settings.cacheBytes,
    });
    this.#info.catch(() => (this.#info = null));
    return this.#info;
  }

  info(signal?: AbortSignal): Promise<RecordingInfo> {
    return signal ? Promise.race([this.#open(), abortOf(signal)]) : this.#open();
  }

  close(): void {
    // Of one never opened, or whose open failed, there is nothing to let go of.
    if (this.#info) call<void>({ op: "close", key: this.#key }).catch(() => {});
  }

  prefetch(): Promise<void> {
    return this.#open().then(
      () => undefined,
      () => undefined,
    );
  }

  async edges(channel: number, start: number, end: number, signal?: AbortSignal): Promise<Edges> {
    await this.#open();
    return this.#call<Edges>({ op: "edges", key: this.#key, channel, start, end }, signal);
  }

  async edgeCount(channel: number, start: number, end: number, signal?: AbortSignal): Promise<number> {
    await this.#open();
    return this.#call<number>({ op: "edgeCount", key: this.#key, channel, start, end }, signal);
  }

  async cycles(channel: number, ask: CyclesAsk, signal?: AbortSignal): Promise<Cycles> {
    await this.#open();
    return this.#call<Cycles>({ op: "cycles", key: this.#key, channel, ask }, signal);
  }

  async pairs(ask: PairsAsk): Promise<PairsReading> {
    await this.#open();
    const key = this.#key;
    const pairs = await this.#call<number>({ op: "pairs", key, ask });
    return {
      on: (signal) => this.#call<PairsRead>({ op: "pairsOn", key, pairs }, signal),
      past: (floor, ceil) => this.#call<PairsPast | null>({ op: "pairsPast", key, pairs, floor, ceil }),
      under: (times) => this.#call<Float64Array | null>({ op: "pairsUnder", key, pairs, times }),
      close: () => void call({ op: "pairsClose", key, pairs }).catch(() => {}),
    };
  }

  async lengthDots(channel: number, ask: DotsAsk, signal?: AbortSignal): Promise<LengthDots | null> {
    await this.#open();
    return this.#call<LengthDots | null>({ op: "lengthDots", key: this.#key, channel, ask }, signal);
  }

  async pulseNear(channel: number, ask: PulseAsk): Promise<Pulse | null> {
    await this.#open();
    return this.#call<Pulse | null>({ op: "pulseNear", key: this.#key, channel, ask });
  }

  async statistics(channel: number, start: number, end: number, atMost: number, signal?: AbortSignal): Promise<SpanStatistics> {
    await this.#open();
    return this.#call<SpanStatistics>({ op: "statistics", key: this.#key, channel, start, end, atMost }, signal);
  }

  async figures(channel: number, figure: string, spans: Float64Array, atMost: number, signal?: AbortSignal): Promise<Float64Array> {
    await this.#open();
    return this.#call<Float64Array>({ op: "figures", key: this.#key, channel, figure, spans, atMost }, signal);
  }

  async totals(ask: TotalsAsk): Promise<TotalsReading> {
    await this.#open();
    const key = this.#key;
    const totals = await this.#call<number>({ op: "totals", key, ask });
    return {
      on: (signal) => this.#call<TotalsRead>({ op: "totalsOn", key, totals }, signal),
      close: () => void call({ op: "totalsClose", key, totals }).catch(() => {}),
    };
  }

  async swings(channel: number, levels: readonly [string, string], start: number, end: number, atMost: number, signal?: AbortSignal): Promise<Swings> {
    await this.#open();
    return this.#call<Swings>({ op: "swings", key: this.#key, channel, levels, start, end, atMost }, signal);
  }

  async level(channel: number, text: string, shown: string): Promise<Level | null> {
    await this.#open();
    return this.#call<Level | null>({ op: "level", key: this.#key, channel, text, shown });
  }

  async rests(channel: number, apart: number, signal?: AbortSignal): Promise<Rests | null> {
    await this.#open();
    return this.#call<Rests | null>({ op: "rests", key: this.#key, channel, apart }, signal);
  }

  async crossingTrace(channel: number, at: Thresholds, grid: Grid, signal?: AbortSignal): Promise<CrossingTrace> {
    await this.#open();
    return this.#call<CrossingTrace>({ op: "crossingTrace", key: this.#key, channel, at, grid }, signal);
  }

  async crossingNear(channel: number, at: Thresholds, tick: number, within: number, signal?: AbortSignal): Promise<Crossing | null> {
    await this.#open();
    return this.#call<Crossing | null>({ op: "crossingNear", key: this.#key, channel, at, tick, within }, signal);
  }

  async crossingCount(channel: number, at: Thresholds, signal?: AbortSignal): Promise<number> {
    await this.#open();
    return this.#call<number>({ op: "crossingCount", key: this.#key, channel, at }, signal);
  }

  async samples(channel: number, start: number, end: number, signal?: AbortSignal): Promise<Samples> {
    await this.#open();
    return this.#call<Samples>({ op: "samples", key: this.#key, channel, start, end }, signal);
  }

  async overview(channel: number, start: number, end: number, maxBucket: number, signal?: AbortSignal): Promise<Overview | null> {
    await this.#open();
    return this.#call<Overview | null>({ op: "overview", key: this.#key, channel, start, end, maxBucket }, signal);
  }

  /** A copy of the file's end as the worker's open read it, `[from, size)`, for the decode worker
   * to take in place of reading it again; null for a local file. */
  async tail(): Promise<FileTail | null> {
    await this.#open();
    return call<FileTail | null>({ op: "tail", key: this.#key });
  }

  /** The recording's file. One at an address is read whole, `on` told how much of it is here. */
  async whole(on: (read: number, size: number) => void, signal: AbortSignal): Promise<File> {
    if (this.#file) return this.#file;
    const size = (await this.#open()).bytes!;
    const pieces: Blob[] = [];
    for (let from = 0; from < size; from += PIECE) {
      const to = Math.min(size, from + PIECE);
      pieces.push(new Blob([await call<Uint8Array<ArrayBuffer>>({ op: "read", key: this.#key, from, to }, signal)]));
      on(to, size);
    }
    return new File(pieces, this.fileName ?? "recording.tickwave");
  }

  /** Asked for with the open, not after it: the worker fetches the sidecar while the recording's
   * head is read, and resolves it once both are in. */
  async sidecar(url: URL): Promise<Sidecar> {
    const [, { json, names }] = await Promise.all([
      this.#open(),
      call<{ json: string; names: string[] }>({ op: "sidecar", key: this.#key, url: url.href, recordingFile: this.fileName }),
    ]);
    return { ...sidecarFromCore(json), files: names };
  }

  /** The sidecar whose hand-written file is `text`. Its includes are beside `base`; with no
   * `base`, among the local files that came with the recording, else among the files the
   * recording bundles, read as its bundled sidecar's are. */
  async sidecarText(text: string, base: URL | null): Promise<Sidecar> {
    await this.#open();
    let json: string;
    if (base === null && this.#sidecar.length > 0) {
      const rest = this.#sidecar.filter((f) => !f.name.endsWith(".toml"));
      const texts = await Promise.all(rest.map((f) => f.text()));
      json = await call<string>({ op: "resolve", key: this.#key, hand: text, names: rest.map((f) => f.name), texts, recordingFile: this.fileName });
    } else {
      const read = base === null ? await call<AnnotationsRead | null>({ op: "bundledText", key: this.#key, hand: text }) : null;
      if (read) {
        return { annotations: read.list.map(fromCore), problems: read.problems, notes: read.notes, analyses: read.analyses, pending: read.pending, generators: read.generators, ...declaredFromCore(read.roles, read.view, read.overlays, read.persistences, read.called) };
      }
      json = await call<string>({ op: "sidecarText", key: this.#key, hand: text, base: base?.href ?? null, recordingFile: this.fileName });
    }
    return sidecarFromCore(json);
  }

  /** The recording's bundled sidecar's hand-written file, by name; null where it bundles none. */
  async bundledHand(): Promise<{ name: string; text: string } | null> {
    await this.#open();
    return call<{ name: string; text: string } | null>({ op: "bundleHand", key: this.#key });
  }

  /** The files of its bundled sidecar; none where it bundles none. */
  async bundledFiles(): Promise<File[]> {
    await this.#open();
    const files = await call<Record<string, string> | null>({ op: "sidecarFiles", key: this.#key });
    return Object.entries(files ?? {}).map(([name, text]) => new File([text], name));
  }

  /** A local file's sidecar files when it came with them, else the recording's bundled sidecar,
   * whole. */
  async bundled(): Promise<Sidecar | null> {
    const read = await this.bundledIn(null);
    return read && { annotations: read.annotations, ...(read.declared ?? NONE_DECLARED), problems: read.problems, notes: read.notes, analyses: read.analyses, pending: read.pending, generators: read.generators };
  }

  /** A local file's sidecar files when it came with them, whole; else the recording's bundled
   * annotations the parts meeting ticks `span` hold, with those read before, every part's where
   * `span` is null. */
  async bundledIn(span: readonly [number, number] | null): Promise<BundledRead | null> {
    await this.#open();
    if (this.#sidecar.length > 0) {
      const hand = this.#sidecar.filter((f) => f.name.endsWith(".toml"));
      if (hand.length !== 1) throw new Error(`a sidecar needs one .toml file; ${hand.length} came with ${this.fileName}`);
      const rest = this.#sidecar.filter((f) => f !== hand[0]);
      const [text, ...texts] = await Promise.all([hand[0].text(), ...rest.map((f) => f.text())]);
      const json = await call<string>({ op: "resolve", key: this.#key, hand: text, names: rest.map((f) => f.name), texts, recordingFile: this.fileName });
      const whole = sidecarFromCore(json);
      return { annotations: whole.annotations, problems: whole.problems ?? [], notes: whole.notes, complete: true, declared: whole, analyses: whole.analyses, pending: whole.pending, generators: whole.generators };
    }
    const read = await call<AnnotationsRead | null>({ op: "bundled", key: this.#key, span });
    return (
      read && {
        annotations: read.list.map(fromCore),
        problems: read.problems,
        notes: read.notes,
        complete: read.complete,
        declared: declaredFromCore(read.roles, read.view, read.overlays, read.persistences, read.called),
        analyses: read.analyses,
        pending: read.pending,
        generators: read.generators,
      }
    );
  }
}

/** A sidecar as the decoder resolves it whole (`Recording.resolveAnnotations`). */
function sidecarFromCore(json: string): Sidecar {
  const s = JSON.parse(json) as { annotations: CoreAnnotation[]; problems: string[]; pending: Waiting[]; analyses: Analysis[]; generators: string[]; notes: string[]; roles: Role[]; view: StoredView | null; overlays: DeclaredOverlay[]; persistences: DeclaredPersistence[]; called: Called[] };
  return { annotations: s.annotations.map(fromCore), problems: s.problems, notes: s.notes, analyses: s.analyses, pending: s.pending, generators: s.generators, ...declaredFromCore(s.roles, s.view, s.overlays, s.persistences, s.called) };
}

function abortOf(signal: AbortSignal): Promise<never> {
  return new Promise((_, reject) => {
    if (signal.aborted) reject(aborted());
    signal.addEventListener("abort", () => reject(aborted()), { once: true });
  });
}

const files = new Map<string, { file: File; sidecar: readonly File[] }>();

/**
 * Makes a local file a `src`: returns a URL the elements read through the file's `slice`. Its
 * sidecar may come with it, the hand-written `.toml` and the files it includes, and serves a view
 * of it that names no `annotations`.
 */
export function registerFile(file: File, sidecar: readonly File[] = []): string {
  const url = URL.createObjectURL(file);
  files.set(url, { file, sidecar });
  return url;
}

/** Whether `url` is a local file registered with the page. */
export function isRegistered(url: URL): boolean {
  return files.has(url.href);
}

/** A registered local file's name, which a download of its blob takes; null for any other URL. */
export function registeredName(url: URL): string | null {
  return files.get(url.href)?.file.name ?? null;
}

/** The sidecar files a registered local file came with, in the order given; none for any other URL. */
export function registeredSidecar(url: URL): readonly File[] {
  return files.get(url.href)?.sidecar ?? [];
}

/** A registered local file itself; null for any other URL. */
export function registeredFile(url: URL): File | null {
  return files.get(url.href)?.file ?? null;
}

/** The names a sidecar's hand-written file includes, in its order: the file served at `url`, or
 * `text`, which `where` names in a syntax error. Read by the worker, which holds the TOML parser. */
export function includesOf(from: { url: URL } | { text: string; where: string }): Promise<string[]> {
  return "url" in from
    ? call<string[]>({ op: "includes", url: from.url.href, hand: null, where: "" })
    : call<string[]>({ op: "includes", url: null, hand: from.text, where: from.where });
}

/** The names `channels` show under as one recording's (`RecordingInfo.shown`). */
export function shownNames(channels: readonly Channel[]): Promise<string[]> {
  return call<string[]>({ op: "shownNames", names: channels.map((c) => c.name), workedOut: workedOut(channels) });
}

/** Reads `.tickwave` URLs, in any case, and local files. Not every URL: a page may register a loader
 * of its own while it loads, after its elements have asked for recordings. */
export const tickwaveLoader: Loader = {
  accepts: (url) => url.pathname.toLowerCase().endsWith(".tickwave") || files.has(url.href),
  source: (url) => {
    const local = files.get(url.href);
    return new WasmSource(url.href, local ?? { url: url.href });
  },
  annotations: (annotations, _recording, source) => (source as WasmSource).sidecar(annotations),
  annotationsText: (text, base, _recording, source) => (source as WasmSource).sidecarText(text, base),
  bundled: (_recording, source) => (source as WasmSource).bundled(),
  bundledIn: (_recording, source, span) => (source as WasmSource).bundledIn(span),
  bundledHand: (_recording, source) => (source as WasmSource).bundledHand(),
};
