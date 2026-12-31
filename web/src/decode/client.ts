// The page's side of decoding: one decode worker a page, started from beside this module the first
// time a recording is bound for decoding, and a `Decoding` for each recording bound in it.

import type { Analysis, DeclaredPersistence, Waiting } from "../annotations.ts";
import { aborted } from "../source.ts";
import type { FileTail } from "../wasm/client.ts";
import { startWorker, type StartedWorker } from "../wasm/start.ts";
import { Posted } from "./posted.ts";
import type {
  AliasState,
  Analyses,
  Bound,
  Change,
  Cited,
  CountAt,
  DecodePush,
  DecodeRequest,
  DecodeWindow,
  Expected,
  Fetched,
  FootEntry,
  FoundPage,
  FromDecodeWorker,
  GroupKey,
  ItemAt,
  ItemKey,
  Keeps,
  LaidDecoder,
  LaneAnswer,
  ListAsk,
  ListPage,
  Listed,
  MomentAnswer,
  Narrowed,
  PlacedKey,
  RowsOf,
  RowsRead,
  Shape,
  PersistGiven,
  PersistGrid,
  PersistLook,
  Ranked,
  Selected,
  Stretch,
  TextPage,
  TypedOf,
  Values,
} from "./protocol.ts";

let worker: StartedWorker | null = null;
let nextId = 1;
let nextKey = 1;
const pending = new Map<number, { resolve(v: unknown): void; reject(e: unknown): void }>();
const listeners = new Map<string, (p: DecodePush) => void>();
const posted = new Posted();

function start(): StartedWorker {
  if (worker) return worker;
  const w = startWorker("tickwave-decode-worker.js", "tickwave decode");
  w.onmessage = (e: MessageEvent<FromDecodeWorker>) => {
    const m = e.data;
    // Whether or not anything still waits for it: the next one is packed against it.
    const lanes = "lanes" in m ? posted.unpack(m.key, m.lanes) : [];
    if ("push" in m) {
      listeners.get(m.key)?.(m.push === "window" ? { ...m, lanes } : m);
      return;
    }
    const p = pending.get(m.id);
    if (!p) return;
    pending.delete(m.id);
    if (m.ok) p.resolve("lanes" in m ? lanes : m.value);
    // What the view asked of a decode that it has since replaced is wanted no more.
    else p.reject(m.name === "AbortError" || m.name === "TickwaveClosed" ? aborted() : Object.assign(new Error(m.message), { name: m.name }));
  };
  w.onerror = (e) => {
    const error = new Error(`tickwave's decoding failed to start: ${e.message || "see the console"}`);
    for (const p of pending.values()) p.reject(error);
    pending.clear();
    worker = null;
  };
  return (worker = w);
}

type Body = DecodeRequest extends infer R ? (R extends { id: number } ? Omit<R, "id"> : never) : never;

function call<T>(body: Body, signal?: AbortSignal): Promise<T> {
  if (signal?.aborted) return Promise.reject(aborted());
  const w = start();
  const id = nextId++;
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => {
      if (!pending.delete(id)) return;
      w.postMessage({ op: "abort", id });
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
    w.postMessage({ ...body, id });
  });
}

export interface BindOptions {
  /** Each read's timeout, ms. */
  readonly timeout?: number;
  /** The most the worker keeps of the file besides its decode record, bytes. */
  readonly keepBytes?: number;
  /** Whether the session builds the decode record's density overviews as ladders, a level for
   * each scale, or their finest levels alone, which count a window as the ladders do with none of
   * the coarser levels: ladders unless given. */
  readonly ladders?: boolean;
  /** The names of the sidecar's generators: an analysis a reader adds takes none of them as its
   * id, as the sidecar's tables may not. None unless given. */
  readonly generators?: readonly string[];
  /** The channels the recording is read moved or trimmed: none unless given. */
  readonly shape?: Shape;
  /** Finds every error of the capture, behind the windows asked for: the progress pushes say where
   * that stands (`Errors`). */
  readonly errors?: boolean;
  /** The errors a reader expects, as `expect` gave them. */
  readonly expected?: Expected;
  /** As `setValues` and `setListAtMost` have them: hex, and as many items as the worker sees fit. */
  readonly values?: Values;
  readonly listAtMost?: number;
  readonly signal?: AbortSignal;
}

/** `choices` ranked against `typed`, as every fuzzy filter of a page's ranks them: in the decode
 * worker, by the same matcher egui's filters call. */
export function rank(typed: string, choices: readonly string[], signal?: AbortSignal): Promise<Ranked> {
  return call({ op: "rank", typed, choices }, signal);
}

/** Which of `texts` match `typed` as a find's notes do, and the tick it goes to where it writes a
 * time of a recording `length` ticks of `timebase` long. */
export function typed(typed: string, texts: readonly string[], timebase: { readonly num: number; readonly den: number }, length: number): Promise<TypedOf> {
  return call({ op: "typed", typed, texts, timebase, length });
}

/** How many modules the page has loaded, and who takes the decoders of each as it is. */
let modules = 0;
const takers = new Set<() => Promise<unknown>>();

/** The file each decoder loaded on this page came from, by the decoder's name. */
const files = new Map<string, string>();
export const moduleOf = (decoder: string): string | undefined => files.get(decoder);

/** Loads the decoders of a WASM module for every recording the page decodes, until it closes: a
 * sidecar's tables may name them, and the decoder dialog offers them. Each takes the place of one
 * of its name from a module loaded before. Their names, once every recording that shows has them;
 * rejects with why the module gives none. */
export async function loadDecoders(module: Blob | BufferSource): Promise<readonly string[]> {
  const bytes = new Uint8Array(await new Response(module as BodyInit).arrayBuffer());
  const names = await call<string[]>({ op: "module", bytes });
  if (module instanceof File) for (const name of names) files.set(name, module.name);
  modules++;
  await Promise.allSettled([...takers].map((take) => take()));
  return names;
}

/** Has `take` called whenever a module is loaded, and at once where one has been since `seen`,
 * `loadedModules` as it was, until what this returns is called. */
export function takeModules(seen: number, take: () => Promise<unknown>): () => void {
  takers.add(take);
  if (seen !== modules) void take().catch(() => {});
  return () => void takers.delete(take);
}

export const loadedModules = (): number => modules;

/** A recording's analyses, bound in the decode worker. */
export class Decoding {
  readonly key: string;
  /** The analyses, aliases and progress as bound. */
  readonly bound: Bound;
  #gen = 0;

  private constructor(key: string, bound: Bound) {
    this.key = key;
    this.bound = bound;
  }

  /** Binds a sidecar's `[[decode]]` tables and its aliases of decoded items, as the viewer's
   * sidecar read gives them, over a recording. `onPush` hears what the worker sends unasked; a
   * window it sends is the latest asked for. */
  static async bind(
    target: { readonly url: string; readonly tail?: FileTail } | { readonly file: File },
    tables: readonly Analysis[],
    aliases: readonly Waiting[],
    onPush: (p: DecodePush) => void,
    options: BindOptions = {},
  ): Promise<Decoding> {
    const key = `decoding-${nextKey++}`;
    let d: Decoding | null = null;
    listeners.set(key, (p) => {
      if (p.push === "window" && (!d || p.gen !== d.#gen)) return;
      onPush(p);
    });
    const { signal, ...rest } = options;
    try {
      const bound = await call<Bound>({ op: "bind", key, ...target, tables, aliases, ...rest }, signal);
      return (d = new Decoding(key, bound));
    } catch (e) {
      listeners.delete(key);
      // Its answer may have crossed the abort.
      if (signal?.aborted && worker) void call({ op: "close", key }).catch(() => {});
      throw e;
    }
  }

  /** What each analysis draws over `window`, once its chains have derived it. A later window
   * makes this one reject with an AbortError. */
  window(window: DecodeWindow, signal?: AbortSignal): Promise<LaneAnswer[]> {
    return call({ op: "window", key: this.key, gen: ++this.#gen, window }, signal);
  }

  select(analysis: number, item: ItemKey, signal?: AbortSignal): Promise<Selected | null> {
    return call({ op: "select", key: this.key, analysis, item }, signal);
  }

  /** What happened over a note's ticks [`start`, `end`) on the `channels` it names, or null where
   * that is too long to say it of. */
  noteMoment(start: number, end: number, channels: readonly string[], signal?: AbortSignal): Promise<MomentAnswer | null> {
    return call({ op: "noteMoment", key: this.key, start, end, channels }, signal);
  }

  /** The item `citation` names, and where the window last asked for doesn't hold it, the window
   * to show for it, narrowed from `window`, the one the view shows, where given. */
  cite(citation: string, window?: DecodeWindow, signal?: AbortSignal): Promise<Cited> {
    return call({ op: "cite", key: this.key, citation, ...(window && { window }) }, signal);
  }

  /** The window in which analysis `analysis` draws its items about tick `at` apart, narrowed from
   * `window`, the one the view shows; null where it has no such analysis. */
  apart(analysis: number, at: number, window: DecodeWindow, signal?: AbortSignal): Promise<[number, number] | null> {
    return call({ op: "apart", key: this.key, analysis, at, window }, signal);
  }

  /** The nearest stretch past `at`, or before it where not `next`, where analysis `analysis`'s
   * row of kind `kind` counts items. */
  stretch(analysis: number, kind: number, at: number, next: boolean, signal?: AbortSignal): Promise<Stretch> {
    return call({ op: "stretch", key: this.key, analysis, kind, at, next }, signal);
  }

  /** The items of analysis `analysis` that meet the window, its kinds `hidden` left out. */
  items(analysis: number, hidden: readonly number[], signal?: AbortSignal): Promise<ItemAt[]> {
    return call({ op: "items", key: this.key, analysis, hidden }, signal);
  }

  /** Has a list as `ask` says, or with null none: where it stands once its rows are there, or null
   * where another was asked for since. */
  listOn(ask: ListAsk | null, signal?: AbortSignal): Promise<Listed | null> {
    return call({ op: "listOn", key: this.key, ask }, signal);
  }

  /** Rows `rows` of part `n` of the list, and the row of `item`; null where it has no such part. */
  list(n: number, rows: readonly [number, number], item: ItemKey | null = null, signal?: AbortSignal): Promise<ListPage | null> {
    return call({ op: "list", key: this.key, n, rows, item }, signal);
  }

  listCounts(columns: number, signal?: AbortSignal): Promise<Float64Array> {
    return call({ op: "listCounts", key: this.key, columns }, signal);
  }

  /** The next of all the list's rows for a file, from its first with "begin". */
  listAll(go: "begin" | "on" | "stop", signal?: AbortSignal): Promise<RowsRead | null> {
    return call({ op: "listAll", key: this.key, go }, signal);
  }

  /** Finds what `typed` spells among every analysis's items, with `notes`, where each note that
   * matches it starts and ends: whether it looks for anything. */
  find(typed: string, notes: readonly number[], signal?: AbortSignal): Promise<boolean> {
    return call({ op: "find", key: this.key, typed, notes }, signal);
  }

  /** Rows `rows` of the errors, or of what the find has found so far; null where there is no such
   * search. */
  found(errors: boolean, narrowed: Narrowed, rows: readonly [number, number], item: PlacedKey | null = null, signal?: AbortSignal): Promise<FoundPage | null> {
    return call({ op: "found", key: this.key, errors, narrowed, rows, item }, signal);
  }

  /** A reader `expects` the errors of group `of`, or does no longer: all they expect now. */
  expect(of: GroupKey, expects: boolean): Promise<Expected> {
    return call({ op: "expect", key: this.key, of, expects });
  }

  /** A reader expects the errors `all` and no others. */
  expectOnly(all: Expected): Promise<Expected> {
    return call({ op: "expectOnly", key: this.key, all });
  }

  /** Has values written as `values` where their decoder says nothing of how: the window comes again in
   * those words, before this resolves where the last one asked for was answered. */
  setValues(values: Values): Promise<null> {
    return call({ op: "values", key: this.key, values });
  }

  /** Has a list hold `items` at most: one there may be gone, or ask for another part. */
  setListAtMost(items: number): Promise<null> {
    return call({ op: "listAtMost", key: this.key, items });
  }

  /** What stays decoded of the list of `analysis`, by its id, or of the longest, while `window` is in
   * sight; null where nothing is decoded. */
  keeps(analysis: string | null, window: readonly [number, number], columns: number): Promise<Keeps | null> {
    return call({ op: "keeps", key: this.key, analysis, window, columns });
  }

  /** Where each row of the list `of` starts, in their order, and then where each ends. */
  spans(of: RowsOf, signal?: AbortSignal): Promise<Float64Array> {
    return call({ op: "spans", key: this.key, of }, signal);
  }

  /** What stands at the view's foot, now and in each push of the progress from here on. */
  foot(notes: number, mayWrite: boolean): Promise<FootEntry[]> {
    return call({ op: "foot", key: this.key, notes, mayWrite });
  }

  /** Rows `rows` of the text of part `n` of the list, each line as rows of `columns` characters at most
   * (0: a row a line); null where it has no such part. */
  text(n: number, rows: readonly [number, number], columns: number, signal?: AbortSignal): Promise<TextPage | null> {
    return call({ op: "text", key: this.key, n, rows, columns }, signal);
  }

  aliasState(alias: string): Promise<AliasState | null> {
    return call({ op: "aliasState", key: this.key, alias });
  }

  watch(citation: string): Promise<null> {
    return call({ op: "watch", key: this.key, citation });
  }

  setRecipe(text: string): Promise<Analyses> {
    return call({ op: "setRecipe", key: this.key, text });
  }

  /** The decoders the page has loaded since, for the tables to name. */
  takeDecoders(): Promise<Analyses> {
    return call({ op: "takeDecoders", key: this.key });
  }

  useRecording(alias: string, on: boolean): Promise<Analyses> {
    return call({ op: "useRecording", key: this.key, alias, on });
  }

  useRecordingAll(on: boolean): Promise<Analyses> {
    return call({ op: "useRecordingAll", key: this.key, on });
  }

  /** A reader's change; null where the decode no longer holds the analysis it is of. */
  change(change: Change, signal?: AbortSignal): Promise<Analyses | null> {
    return call({ op: "change", key: this.key, change }, signal);
  }

  setShape(shape: Shape): Promise<Analyses> {
    return call({ op: "shape", key: this.key, shape });
  }

  setNames(names: Readonly<Record<string, string>>): Promise<Analyses> {
    return call({ op: "names", key: this.key, names });
  }

  /** Each decoder with what it has found so far, for a persistence view to be taken at. */
  laid(): Promise<readonly LaidDecoder[]> {
    return call({ op: "laid", key: this.key });
  }

  fetched(): Promise<Fetched> {
    return call({ op: "fetched", key: this.key });
  }

  async close(): Promise<void> {
    listeners.delete(this.key);
    await call({ op: "close", key: this.key });
    posted.forget(this.key);
  }
}

/** What a fold pushes: its image as it grows, and the reads that fail and land again, or what
 * stopped it. */
export type FoldPush = Extract<DecodePush, { push: "persisted" | "failed" | "recovered" }>;

/** A persistence view's fold, in the decode worker beside the recording's decode. */
export class Persisting {
  readonly key: string;

  private constructor(key: string) {
    this.key = key;
  }

  /** Starts the fold of `table` over a recording, into `grid`, shaded in `colours`, with what the
   * page resolved. `decoding`, the view's decode, feeds it where the table needs decoded items.
   * `onPush` hears its image as it grows. */
  static async start(
    target: { readonly url: string; readonly tail?: FileTail } | { readonly file: File },
    table: DeclaredPersistence,
    grid: PersistGrid,
    colours: readonly PersistLook[],
    given: PersistGiven,
    decoding: Decoding | null,
    onPush: (p: FoldPush) => void,
    options: { readonly timeout?: number; readonly keepBytes?: number; readonly signal?: AbortSignal } = {},
  ): Promise<Persisting> {
    const key = `persisting-${nextKey++}`;
    listeners.set(key, (p) => {
      if (p.push === "persisted" || p.push === "failed" || p.push === "recovered") onPush(p);
    });
    const { signal, ...rest } = options;
    try {
      await call({ op: "persist", key, ...target, ...rest, decode: decoding?.key, table, grid, colours, given }, signal);
      return new Persisting(key);
    } catch (e) {
      listeners.delete(key);
      if (signal?.aborted && worker) void call({ op: "persistStop", key }).catch(() => {});
      throw e;
    }
  }

  /** More of what the page resolved. */
  give(given: PersistGiven): Promise<null> {
    return call({ op: "persistGiven", key: this.key, given });
  }

  /** The traces' looks on another face: the image comes again shaded so, with no refold. */
  colours(colours: readonly PersistLook[]): Promise<null> {
    return call({ op: "persistColours", key: this.key, colours });
  }

  /** Each trace's count at device pixel (`x`, `y`) of the grid. */
  at(x: number, y: number, signal?: AbortSignal): Promise<CountAt[]> {
    return call({ op: "persistAt", key: this.key, x, y }, signal);
  }

  async stop(): Promise<void> {
    listeners.delete(this.key);
    await call({ op: "persistStop", key: this.key });
  }
}
