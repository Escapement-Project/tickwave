// Small pictures of channels laid over themselves: of each that a persistence view has no row of, and
// of what an entry of a menu lays. The decode worker folds each as it folds the view, but from a few
// of what that is taken at, from all along the recording.

import type { DeclaredPersistence, PersistenceAnchor } from "../annotations.ts";
import { Persisting } from "../decode/client.ts";
import type { PersistGrid, PersistState, Usual } from "../decode/protocol.ts";
import { decodeTarget, withTail, type ViewDecode } from "../decode/tracks.ts";
import { rgba, type Palette } from "../palette.ts";
import { canvasRatio } from "../render/canvas.ts";
import { isAbort } from "../source.ts";
import type { Loaded } from "./base.ts";
import { valuesOf } from "./persistence.ts";

/** The most occurrences in a picture of a digital channel, and in one of values. */
const TURNS = 640;
const VALUED = 64;
/** The most rows a fold has. */
const ROWS = 16;

export interface LayPicturesHost {
  loaded(): Loaded | null;
  palette(): Palette | null;
  decode(): ViewDecode | null;
  /** Some of what `table` is taken at, at most `most`, from all along what it looks at; null where
   * only its fold finds them. */
  turns(table: DeclaredPersistence, most: number): Promise<readonly number[] | null>;
  fail(e: unknown): void;
}

/** Where a picture of `channel` goes: across all of `canvas`, `height` CSS px from `top`. */
export interface Pictured {
  readonly channel: string;
  readonly canvas: HTMLCanvasElement;
  readonly top: number;
  readonly height: number;
}

export class LayPictures {
  readonly #host: LayPicturesHost;
  #run: AbortController | null = null;

  constructor(host: LayPicturesHost) {
    this.#host = host;
  }

  /** Stops what is still being folded. What is drawn stays. */
  stop(): void {
    this.#run?.abort();
    this.#run = null;
  }

  /** Draws every one of `all`, of a width and a height, as a view like `table` would have it. */
  async draw(table: DeclaredPersistence, all: readonly Pictured[]): Promise<void> {
    this.stop();
    const run = (this.#run = new AbortController());
    const l = this.#host.loaded();
    if (!l || all.length === 0) return;
    const digital = all.filter((p) => l.info.channels.find((c) => c.name === p.channel)?.kind === "digital");
    try {
      for (let i = 0; i < digital.length; i += ROWS) await this.#fold(l, table, digital.slice(i, i + ROWS), [], run.signal);
      for (const p of all.filter((p) => !digital.includes(p))) {
        const c = l.info.channels.findIndex((c) => c.name === p.channel);
        const { lo, hi } = await valuesOf(l, c);
        // One value all along runs through the middle.
        const apart = hi > lo ? 0 : 1;
        if (hi >= lo) await this.#fold(l, table, [p], [[lo - apart, hi + apart]], run.signal);
      }
    } catch (e) {
      if (!run.signal.aborted && !isAbort(e)) this.#host.fail(e);
    }
  }

  /** What is usual of a decoded kind, once the decode has found enough of them. */
  async usual(at: PersistenceAnchor & { by: "decoded" }, channel: string, signal: AbortSignal): Promise<Usual | null> {
    const l = this.#host.loaded();
    if (!l) return null;
    const table = tableOf(at, [0, 1], [channel]);
    const grid = { window: [0, 1], columns: 1, rows: [{ top: 0, height: 1, values: [[0, 1]] }] } as const;
    let usual: Usual | null = null;
    await this.#until(l, table, grid, null, signal, (state) => (usual = state.usual) !== null);
    return usual;
  }

  async #fold(l: Loaded, table: DeclaredPersistence, of: readonly Pictured[], values: PersistGrid["rows"][number]["values"], signal: AbortSignal): Promise<void> {
    const most = values!.length > 0 ? VALUED : TURNS;
    const taken = await this.#host.turns(table, most);
    if (signal.aborted) return;
    const wide = of[0].canvas.clientWidth;
    const ratio = canvasRatio(wide, of[0].canvas.clientHeight);
    const high = Math.max(1, Math.round(of[0].height * ratio));
    const grid = { window: table.around, columns: Math.max(1, Math.round(wide * ratio)), rows: of.map((_, i) => ({ top: i * high, height: high, values })) };
    const own = { ...tableOf(taken ? { by: "kind", kind: "-" } : table.anchor, table.around, of.map((p) => p.channel)), span: taken ? null : table.span };
    await this.#until(l, own, grid, taken, signal, (state, bitmap) => {
      if (bitmap) of.forEach((p, i) => put(bitmap, [i * high, high], p, ratio));
      return state.folded[0] >= most;
    });
  }

  /** Folds `table` until `enough` says so of where it stands, or it can go no further. */
  #until(
    l: Loaded,
    table: DeclaredPersistence,
    grid: PersistGrid,
    taken: readonly number[] | null,
    signal: AbortSignal,
    enough: (state: PersistState, bitmap: ImageBitmap | null) => boolean,
  ): Promise<void> {
    const target = decodeTarget(l.src);
    const p = this.#host.palette();
    if (!target || !p) return Promise.resolve();
    const [r, g, b] = rgba(p.ink);
    return new Promise((resolve, reject) => {
      const own = new AbortController();
      let folding: Persisting | null = null;
      const end = (settle: () => void) => {
        signal.removeEventListener("abort", stopped);
        own.abort();
        void folding?.stop().catch(() => {});
        settle();
      };
      const stopped = () => end(resolve);
      signal.addEventListener("abort", stopped);
      const start = async () => {
        const vd = taken ? null : this.#host.decode();
        const decoding = (await vd?.ready) ? vd!.decoding : null;
        const given = { span: null, occurrences: taken ? ([[0, taken]] as const) : [], paint: [], roles: [], decode: decoding !== null, shaped: false };
        const looks = table.traces.map(() => ({ rgb: [r, g, b], dash: null }) as const);
        folding = await Persisting.start(await withTail(target), table, grid, looks, given, decoding, (push) => {
          if (push.push === "failed" && !push.again) return end(() => reject(new Error(push.message)));
          if (push.push !== "persisted") return;
          const { bitmap, ...state } = push;
          const done = !own.signal.aborted && (enough(state, bitmap ?? null) || state.complete || state.refused !== null);
          bitmap?.close();
          if (done) end(resolve);
        }, { signal: own.signal });
        // It may have ended before it was known here.
        if (own.signal.aborted) void folding.stop().catch(() => {});
      };
      start().catch((e) => own.signal.aborted || end(() => reject(e)));
    });
  }
}

/** A view of `channels` at `at`, and nothing else. */
function tableOf(anchor: PersistenceAnchor, around: readonly [number, number], channels: readonly string[]): DeclaredPersistence {
  const traces = channels.map((channel) => ({ channel, series: null, colour: null, dash: null, anchor: null }));
  return { id: "small", label: null, anchor, around, span: null, paint: null, scale: "own", traces };
}

/** Puts the row of `bitmap` that starts at `from` and is `high` where `p` goes. */
function put(bitmap: ImageBitmap, [from, high]: readonly [number, number], { canvas, top }: Pictured, ratio: number): void {
  const [width, height] = [bitmap.width, Math.round(canvas.clientHeight * ratio)];
  if (canvas.width !== width || canvas.height !== height) Object.assign(canvas, { width, height });
  const ctx = canvas.getContext("2d")!;
  const at = Math.round(top * ratio);
  ctx.clearRect(0, at, width, high);
  ctx.drawImage(bitmap, 0, from, width, high, 0, at, width, high);
}
