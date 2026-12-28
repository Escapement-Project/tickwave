// Records what a build of the reader (src/wasm/opened.ts over crates/wasm) answers and reads, and
// checks another build against the record: the same answers byte for byte, or the same refusals, and
// what each costs in reads and round trips.
//
//   node scripts/answers.ts record OUT.jsonl [--web DIR] FILE.tickwave...
//   node scripts/answers.ts check OUT.jsonl [--web DIR] FILE.tickwave...
//   node scripts/answers.ts time OUT.jsonl [--web DIR] [--runs N] FILE.tickwave...
//
// --web names another checkout's web/ to run, with its crates/wasm/pkg built. The record holds the
// requests with their answers, so a check asks exactly what was recorded:
// - each method over many spans of each channel, on a recording opened afresh for each request;
// - the same on one recording, its cache filling;
// - several at once, as a view asks for its channels in one turn;
// - over copies of small recordings with a byte changed, and with a small `maxDecoded`: refusals;
// - of a bundled sidecar, its annotations a span at a time in several orders, with its hand-written
//   file edited, and with a byte of its bundle or of a part changed.
// `cargo run -p escapement-tickwave-format --example annotated -- DIR` writes recordings whose
// sidecars break the rules a reader checks.
// `time` runs each file's requests on one recording and prints each method's milliseconds.

import { createHash } from "node:crypto";
import { closeSync, openSync, readFileSync, writeSync } from "node:fs";
import { basename, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import type { Bytes, Tail } from "../src/wasm/bytes.ts";
import type { Module, WasmApi } from "../src/wasm/instances.ts";
import type { Opened } from "../src/wasm/opened.ts";
import { blockRows, layout, partRows } from "../test/layout.ts";

type Method = "edges" | "edgeCount" | "periods" | "samples" | "overview" | "annotations" | "textAnnotations" | "bundle" | "bundleHand";

/** A request: its method and arguments, `Infinity` as a string. */
type Ask = readonly [Method, ...(number | string | null)[]];

interface Line {
  readonly file: string;
  /** The byte changed, where one is, and the `maxDecoded` it opens with. */
  readonly flip?: number;
  readonly max?: number;
  /** How the requests are asked: each on a recording of its own, one after another on one, or
   * together. */
  readonly how: "cold" | "warm" | "together";
  readonly asks: readonly Ask[];
  /** Each request's answer, or its refusal. */
  readonly answers: readonly string[];
  /** Of annotations asked for together, each request's other answers: each of them may find parts
   * another has read, so what it answers after any of the others is right too. */
  readonly also?: readonly (readonly string[])[];
  /** Each round trip's reads, in the order asked. A "warm" line's are of all its requests. */
  readonly rounds: readonly (readonly [number, number])[][];
}

const { positionals, values: options } = parseArgs({
  allowPositionals: true,
  options: { web: { type: "string" }, runs: { type: "string", default: "9" } },
});
const [mode, record, ...files] = positionals;
if (!["record", "check", "time"].includes(mode) || !record || files.length === 0) {
  console.error("node scripts/answers.ts record|check|time OUT.jsonl [--web DIR] FILE.tickwave...");
  process.exit(2);
}
const web = options.web ? resolve(options.web) : new URL("..", import.meta.url).pathname;
const from = (path: string) => pathToFileURL(resolve(web, path)).href;
const { wasm } = (await import(from("scripts/node-wasm.ts"))) as typeof import("./node-wasm.ts");
const { Opened: Reader } = (await import(from("src/wasm/opened.ts"))) as typeof import("../src/wasm/opened.ts");
const built = wasm() as Module | WasmApi;
let last: { free(): void } | null = null;
/** A build from before each recording had an instance of its own has one module for them all, which
 * lets go of each recording here as the next opens. */
const shared = (api: WasmApi): WasmApi => ({
  ...api,
  Recording: class extends api.Recording {
    constructor(tail: Uint8Array, fileLen: number, maxDecoded?: number) {
      last?.free();
      last = null;
      super(tail, fileLen, maxDecoded);
      last = this;
    }
  },
});
const module = typeof built === "function" ? built : (shared(built) as unknown as Module);
let before: Opened | null = null;

/** Opens a recording once the one before is let go of: the open ones share what the page keeps of what
 * it read, so one still open would change what the next reads again. */
async function open(bytes: Bytes, maxDecoded?: number): Promise<Opened> {
  if (typeof built === "function") before?.close();
  before = null;
  return (before = await Reader.open(module, bytes, undefined, maxDecoded));
}

/** A task's turn, after those already waiting. */
const task = () =>
  new Promise<void>((done) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {
      port1.close();
      done();
    };
    port2.postMessage(null);
  });

/** A file whose reads come back a round trip at a time: every read asked for before the reader
 * goes quiet comes with the others. */
class RoundBytes implements Bytes {
  readonly name: string;
  readonly #file: Uint8Array;
  rounds: [number, number][][] = [];
  #waiting: (() => void)[] = [];

  constructor(file: Uint8Array, name: string) {
    this.#file = file;
    this.name = name;
  }

  async #round(): Promise<void> {
    // A reader takes a turn of its own before it reads, so four quiet turns end a round.
    for (let quiet = 0, n = this.#waiting.length; quiet < 4; quiet++) {
      await task();
      if (this.#waiting.length !== n) [quiet, n] = [-1, this.#waiting.length];
    }
    this.rounds.push([]);
    for (const go of this.#waiting.splice(0)) go();
  }

  read(from: number, to: number): Promise<Uint8Array> {
    if (this.rounds.length === 0) this.rounds.push([]);
    this.rounds[this.rounds.length - 1].push([from, to]);
    if (this.#waiting.length === 0) void this.#round();
    return new Promise((done) => this.#waiting.push(() => done(this.#file.slice(from, Math.min(to, this.#file.length)))));
  }

  async tail(n: number): Promise<Tail> {
    const size = this.#file.length;
    return { bytes: this.#file.slice(Math.max(0, size - n)), size };
  }

  /** The rounds since the last call. */
  take(): [number, number][][] {
    const taken = this.rounds.filter((r) => r.length > 0).map((r) => r.toSorted((a, b) => a[0] - b[0]));
    this.rounds = [];
    return taken;
  }
}

/** An answer's every value and its place, bit for bit: a long array by its kind, length, first
 * values and digest. */
function said(v: unknown): string {
  if (ArrayBuffer.isView(v) && !(v instanceof DataView)) {
    const a = v as Float64Array;
    const head = [...a.subarray(0, 4)].map(said).join(",");
    const digest = createHash("sha256").update(new Uint8Array(a.buffer, a.byteOffset, a.byteLength)).digest("hex").slice(0, 20);
    return `${a.constructor.name}[${a.length}](${head}..${digest})`;
  }
  if (typeof v === "number") return Object.is(v, -0) ? "-0" : String(v);
  if (Array.isArray(v)) {
    const all = v.map(said).join(",");
    return all.length > 300 ? `[${v.length}](${all.slice(0, 120)}..${createHash("sha256").update(all).digest("hex").slice(0, 20)})` : `[${all}]`;
  }
  if (v && typeof v === "object") {
    return `{${Object.entries(v)
      .map(([k, x]) => `${k}:${said(x)}`)
      .join(",")}}`;
  }
  return JSON.stringify(v) ?? "undefined";
}

const num = (x: number | string | null) => (x === "Infinity" ? Infinity : (x as number));

/** The periods from rise to rise that close before `end`. */
const periods = async (r: Opened, channel: number, start: number, end: number) => (await r.cycles(channel, { from: "rise", start, end, closing: end })).periods;

async function answer(r: Opened, [method, ...args]: Ask): Promise<string> {
  try {
    const n = args.map(num);
    switch (method) {
      case "overview":
        return said(await r.overview(n[0], n[1], n[2], n[3]));
      case "annotations":
        return said(await r.annotations(args[0] === null ? null : [n[0], n[1]]));
      case "textAnnotations":
        return said(await r.textAnnotations(args[0] as string));
      case "bundle":
      case "bundleHand":
        return said(await r[method]());
      case "periods":
        return said(await periods(r, n[0], n[1], n[2]));
      default:
        return said(await r[method](n[0], n[1], n[2]));
    }
  } catch (e) {
    if (e instanceof WebAssembly.RuntimeError) return `PANIC ${e.message}`;
    return `refused: ${(e as Error).name}: ${(e as Error).message}`;
  }
}

/** Numbers in [0, 1), the same each run. */
function random(seed: number): () => number {
  let x = seed;
  return () => (x = (x * 1_103_515_245 + 12_345) % 2 ** 31) / 2 ** 31;
}

/** Up to `n` of `from`, spread over it. */
const spread = <T>(from: readonly T[], n: number): T[] => (from.length <= n ? [...from] : Array.from({ length: n }, (_, i) => from[Math.floor((i * (from.length - 1)) / (n - 1))]));

/** The requests to ask of a recording: each channel's each method over spans whose ends lie at,
 * beside and between its blocks' starts, its gaps' and breaks' ends and the recording's. */
async function asksOf(file: Uint8Array, name: string, few: boolean): Promise<Ask[]> {
  const r = await open(new RoundBytes(file, name));
  const length = r.info.length;
  const next = random(file.length);
  const asks: Ask[] = [];
  const t = layout(file);
  for (const [c, ch] of r.info.channels.entries()) {
    const marks = new Set<number>([0, 1, length - 1, length, Math.floor(length / 2)]);
    const near = (ticks: readonly number[]) => ticks.forEach((x) => [x - 1, x, x + 1].forEach((y) => marks.add(y)));
    if (ch.kind === "digital") {
      near([ch.start ?? 0, ch.end]);
      const { ticks, listed } = await r.edges(c, 0, Math.min(length, name === "burst.tickwave" ? 1e12 : length));
      near(spread([...ticks.subarray(0, 100_000)], 4));
      near(spread(listed?.gaps ?? ch.gaps ?? [], 4).flatMap((g) => [g.from, g.to]));
    } else if (ch.kind === "analog") {
      near([ch.end]);
      const { listed } = await r.samples(c, 0, Math.min(length, 1e12));
      const m = ch.map ?? { origin: 0, offset: 0, m: { num: 1, den: 1 } };
      near(spread(listed?.breaks ?? ch.breaks ?? [], 5).map((b) => m.origin + Math.floor(((b.tick + m.offset) * m.m.num) / m.m.den)));
    }
    // Last: a table the reader refuses isn't one `layout.ts` can walk.
    const blocks = t.channels[c].blocks;
    if (blocks) near(spread(blockRows(file, blocks), 5).map((b) => b.start));
    const ticks = [...marks].sort((a, b) => a - b);
    const pick = () => ticks[Math.floor(next() * ticks.length)];
    const spans: [number, number][] = [
      [0, length],
      [-10, length + 10],
      [length, length],
      [length + 5, length + 20],
      [length - 1, length + 3],
      [-20, -5],
      [0.25, 0.75],
      [length / 3, length / 2],
    ];
    for (const x of spread(ticks, few ? 3 : 24)) spans.push([x, x], [x, x + 1], [x + 0.5, x + 1.5], [x - 0.5, x + 100.25]);
    for (let i = 0; i < (few ? 2 : 30); i++) {
      const [a, b] = [pick() + (i % 5 === 0 ? next() : 0), pick() + (i % 7 === 0 ? next() : 0)];
      spans.push([Math.min(a, b), Math.max(a, b)]);
    }
    for (let i = 0; i < (few ? 2 : 20); i++) {
      const a = next() * length;
      spans.push([a, a + next() ** 4 * length]);
    }
    const shifts = [Infinity, 2 ** 62, ...(few ? [2 ** 20, 2 ** 6] : Array.from({ length: 12 }, (_, i) => 2 ** (2 * i + 2)))];
    for (const [i, [s, e]] of spans.entries()) {
      // The burst's 20 million edges whole, once a method.
      if (name === "burst.tickwave" && i > 0 && s < 1.80005e12 && e > 1.80001e12) continue;
      const [a, b] = [Number(s.toFixed(3)), Number(e.toFixed(3))];
      asks.push(["edges", c, a, b], ["edgeCount", c, a, b], ["periods", c, a, b], ["samples", c, a, b]);
      for (const m of i < 3 ? shifts : [shifts[i % shifts.length], (b - a) / 100]) asks.push(["overview", c, a, b, m === Infinity ? "Infinity" : m]);
    }
  }
  // What each kind of channel refuses is one answer: a few of each are enough.
  const refused = new Map<string, number>();
  const kept = asks.filter(([method, c]) => {
    const kind = r.info.channels[c as number].kind;
    const reads = kind === "digital" ? method !== "samples" : kind === "analog" ? !["edges", "edgeCount", "periods"].includes(method) : false;
    if (reads) return true;
    const key = `${method} ${c}`;
    refused.set(key, (refused.get(key) ?? 0) + 1);
    return refused.get(key)! <= 2;
  });
  kept.push(["edges", 99, 0, 10], ["edgeCount", -1, 0, 10], ["periods", 99, 0, 10], ["samples", 99, 0, 10]);
  if (r.info.bundled) kept.push(["bundle"], ["bundleHand"], ["annotations", null], ["annotations", 0, 0], ["annotations", 0, Math.floor(length / 4)]);
  return kept;
}

/** The spans a page may ask a bundled sidecar's annotations for: ones that meet no part, one,
 * several and all, their ends at, beside and between the parts'. */
function annotationSpans(file: Uint8Array): Ask[] {
  const { header, parts } = layout(file);
  const rows = parts ? spread(partRows(file, parts), 7) : [];
  const spans: [number, number][] = [
    [0, 0],
    [10, 5],
    [-10, 0],
    [header.length + 5, header.length + 20],
    [0, header.length],
  ];
  for (const [i, { start, end }] of rows.entries()) {
    const later = rows[Math.min(i + 2, rows.length - 1)];
    spans.push([start - 1, start], [start, start + 1], [end, end + 1], [end + 1, end + 2], [(start + end) / 2 + 0.25, (start + end) / 2 + 0.5]);
    if (later.end > start) spans.push([start, later.end]);
  }
  return [...spans.map(([a, b]): Ask => ["annotations", a, b]), ["annotations", null]];
}

/** The bundled sidecar's hand-written file as a reader may edit it. */
async function editedTexts(file: Uint8Array, name: string): Promise<Ask[]> {
  const r = await open(new RoundBytes(file, name));
  const hand = await r.bundleHand().catch(() => null);
  const whole = await r.annotations(null).catch(() => null);
  const generated = whole?.list.filter((a) => a.source !== null) ?? [];
  const text = hand?.text ?? 'format = "tickwave-annotations/1"\n';
  const added = (fields: string) => `${text}\n[[annotation]]\nid = "added"\n${fields}\n`;
  return [
    text,
    added("start = 5"),
    ...spread(generated, 2).map((a) => added(`ref = ${JSON.stringify(a.id)}\nlabel = "named"`)),
    added("start = 9007199254740993"),
    added("start = 5.0"),
    text.replace(/^include = .*$/m, "include = []"),
    text.replace(/^format = .*$/m, 'format = "tickwave-annotations/1.9"\nchart = 1'),
    text.replace(/blake3:..../, "blake3:0000"),
    `${text}\n[[annotation`,
    "",
  ].map((t): Ask => ["textAnnotations", t]);
}

/** `from` in another order, the same each run. */
function shuffled<T>(from: readonly T[], seed: number): T[] {
  const [out, next] = [[...from], random(seed)];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(next() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

/** What a page asks of a bundled sidecar: alone, in several orders, several at once, and over a
 * copy with a byte of the bundle or of a part changed. */
async function* annotationLines(name: string, file: Uint8Array): AsyncGenerator<Omit<Line, "answers" | "rounds">> {
  const { bundle, parts } = layout(file);
  if (!bundle) return;
  const spans = annotationSpans(file);
  const texts = await editedTexts(file, name);
  for (const a of [...spans, ...texts]) yield { file: name, how: "cold", asks: [a] };
  for (const asks of [spans, spans.toReversed(), shuffled(spans, 1), shuffled([...spans, ...texts], 2), [...texts, ...spans]]) yield { file: name, how: "warm", asks };
  const mixed = shuffled([...spans, ...texts], 3);
  for (let i = 0; i < mixed.length; i += 4) yield { file: name, how: "together", asks: mixed.slice(i, i + 4) };
  const rows = parts ? spread(partRows(file, parts), 6) : [];
  const [first] = rows;
  for (const { from, to, start, end } of [{ from: bundle[0], to: bundle[1], start: 0, end: 1 }, ...rows]) {
    const near: Ask[] = first ? [["annotations", first.start, first.start + 1]] : [];
    yield { file: name, flip: Math.floor((from + to) / 2), how: "warm", asks: [["annotations", 0, 0], ["annotations", start, end], ...near, ["annotations", null], texts[0], ["annotations", 0, 0]] };
  }
}

const loaded = files.map((path) => ({ name: basename(path), file: new Uint8Array(readFileSync(path)) }));
const fileOf = (name: string) => loaded.find((f) => f.name === name)?.file;

/** Asks `asks` as `how` says: their answers, and each request's or the whole's rounds. */
async function run(l: Pick<Line, "file" | "flip" | "max" | "how" | "asks">): Promise<Pick<Line, "answers" | "rounds">> {
  let file = fileOf(l.file)!;
  if (l.flip !== undefined) {
    file = file.slice();
    file[l.flip] ^= 0x15;
  }
  const bytes = new RoundBytes(file, l.file);
  let r: Opened;
  try {
    r = await open(bytes, l.max);
  } catch (e) {
    bytes.take();
    return { answers: [`${(e as Error).name}: ${(e as Error).message}`], rounds: [] };
  }
  bytes.take();
  const answers = l.how === "together" ? await Promise.all(l.asks.map((a) => answer(r, a))) : [];
  if (l.how !== "together") for (const a of l.asks) answers.push(await answer(r, a));
  return { answers, rounds: bytes.take() };
}

/** What each of `l`'s requests answers alone after any of the others, on a recording of its own. */
async function afterOthers(l: Pick<Line, "file" | "asks">): Promise<string[][]> {
  const out: string[][] = [];
  for (const [i, a] of l.asks.entries()) {
    const others = l.asks.filter((_, j) => j !== i);
    const answers = new Set<string>();
    for (let some = 0; some < 2 ** others.length; some++) {
      const asks = [...others.filter((_, j) => some & (1 << j)), a];
      answers.add((await run({ file: l.file, how: "warm", asks })).answers.at(-1)!);
    }
    out.push([...answers]);
  }
  return out;
}

const annotates = (l: Pick<Line, "how" | "asks">) => l.how === "together" && l.asks.some((a) => a[0] === "annotations" || a[0] === "textAnnotations");

async function* linesOf(name: string, file: Uint8Array): AsyncGenerator<Omit<Line, "answers" | "rounds">> {
  let asks: Ask[];
  try {
    asks = await asksOf(file, name, false);
  } catch {
    // It refuses to open, or a channel whole: the damaged copies' requests find where.
    asks = [];
    for (let c = 0; c < 3; c++) {
      asks.push(["edges", c, 0, 1e6], ["samples", c, 0, 1e6], ["edgeCount", c, 5, 1e6], ["periods", c, 0, 1e6]);
      for (let s = 62; s >= 0; s -= 4) asks.push(["overview", c, 0, 1e6, 2 ** s]);
    }
    for (const a of asks) yield { file: name, how: "cold", asks: [a] };
    return;
  }
  for (const a of asks) yield { file: name, how: "cold", asks: [a] };
  yield { file: name, how: "warm", asks };
  // What a view asks for in a turn: every channel's strip; then its columns' level, or its items.
  const channels = [...new Set(asks.map((a) => a[1]).filter((c): c is number => typeof c === "number" && c >= 0 && c < 99))];
  const spans = asks.filter((a) => a[0] === "overview" && a[1] === channels[0]).map((a) => [a[2], a[3]] as [number, number]);
  for (const [s, e] of spread(spans, 12)) {
    yield { file: name, how: "together", asks: channels.map((c) => ["overview", c, s, e, Math.max(1, (e - s) / 1000)] as Ask) };
    yield { file: name, how: "together", asks: channels.flatMap((c) => (["edges", "samples", "edgeCount"] as const).map((m) => [m, c, s, e] as Ask)) };
  }
  yield* annotationLines(name, file);
  for (const max of [64, 1000, 5000]) yield { file: name, max, how: "warm", asks: spread(asks, 60) };
  if (file.length > 200_000) return;
  const few = await asksOf(file, name, true);
  const next = random(7);
  for (let i = 0; i < 60; i++) yield { file: name, flip: Math.floor(next() * file.length), how: "warm", asks: spread(few, 40) };
}

/** The reads of `rounds`, and their bytes. */
const cost = (rounds: Line["rounds"]) => ({ trips: rounds.length, reads: rounds.flat().length, bytes: rounds.flat().reduce((n, [a, b]) => n + b - a, 0) });

const recorded = () =>
  readFileSync(record, "utf8")
    .trimEnd()
    .split("\n")
    .map((l) => JSON.parse(l) as Line)
    .filter((l) => fileOf(l.file));

if (mode === "record") {
  const out = openSync(record, "w");
  let requests = 0;
  for (const { name, file } of loaded) {
    let n = 0;
    for await (const l of linesOf(name, file)) {
      writeSync(out, JSON.stringify({ ...l, ...(await run(l)), ...(annotates(l) && { also: await afterOthers(l) }) }) + "\n");
      n += l.asks.length;
    }
    requests += n;
    console.log(`${name}: ${n} requests`);
  }
  closeSync(out);
  console.log(`${requests} requests in ${record}`);
} else if (mode === "check") {
  const [totals, wrong] = [new Map<string, number[]>(), new Map<string, string[]>()];
  let [requests, differ, more] = [0, 0, 0];
  for (const l of recorded()) {
    const got = await run(l);
    const at = (a: Ask | undefined) => `${l.file}${l.flip !== undefined ? ` (byte ${l.flip} changed)` : ""}${l.max ? ` (max ${l.max})` : ""} ${l.how} ${JSON.stringify(a)}`;
    const note = (kind: string, what: string) => wrong.set(kind, [...(wrong.get(kind) ?? []), what]);
    for (const [i, want] of l.answers.entries()) {
      requests++;
      if (got.answers[i] === want || l.also?.[i].includes(got.answers[i])) continue;
      differ++;
      note(want.startsWith("{") || want === "null" ? "answers" : "refusals", `${at(l.asks[i])}\n    was ${want}\n    now ${got.answers[i]}`);
    }
    const [was, now] = [cost(l.rounds), cost(got.rounds)];
    // What a refusal had read is not what the request costs.
    if (!l.answers.some((a) => a.includes("refused"))) {
      if (now.trips > was.trips) {
        more++;
        note("round trips", `${at(l.asks[0])}\n    was ${JSON.stringify(l.rounds)}\n    now ${JSON.stringify(got.rounds)}`);
      } else if (now.bytes > was.bytes || now.reads > was.reads) note("reads", `${at(l.asks[0])}\n    was ${JSON.stringify(l.rounds)}\n    now ${JSON.stringify(got.rounds)}`);
    }
    const t = totals.get(l.how) ?? [0, 0, 0, 0, 0, 0];
    totals.set(l.how, [was.trips, was.reads, was.bytes, now.trips, now.reads, now.bytes].map((x, i) => x + t[i]));
  }
  for (const [kind, list] of wrong) {
    console.log(`${kind}: ${list.length}`);
    for (const w of spread(list, 8)) console.log(`  ${w.length > 1500 ? `${w.slice(0, 1500)}...` : w}`);
  }
  for (const [how, [a, b, c, d, e, f]] of totals) console.log(`${how}: round trips ${a} -> ${d}, reads ${b} -> ${e}, bytes ${c} -> ${f}`);
  console.log(`${requests} requests, ${differ} answered differently, ${more} lines with more round trips`);
  if (differ > 0 || more > 0) process.exitCode = 1;
} else {
  // Each method's time over a file's requests, from an open recording with nothing cached, and
  // again with everything it decoded: the median of the runs.
  const lines = recorded().filter((l) => l.how === "warm" && l.flip === undefined && l.max === undefined);
  const median = (x: number[]) => x.toSorted((a, b) => a - b)[Math.floor(x.length / 2)];
  for (const l of lines) {
    const file = fileOf(l.file)!;
    const times = new Map<string, number[]>();
    for (let n = 0; n < Number(options.runs); n++) {
      const whole = { name: l.file, read: async (a: number, b: number) => file.slice(a, b), tail: async (k: number) => ({ bytes: file.slice(Math.max(0, file.length - k)), size: file.length }) };
      for (const method of ["edges", "edgeCount", "periods", "samples", "overview"] as const) {
        const r = await open(whole);
        const asks = l.asks.filter((a) => a[0] === method && r.info.channels[a[1] as number]?.kind === (method === "samples" ? "analog" : method === "overview" ? r.info.channels[a[1] as number].kind : "digital"));
        if (asks.length === 0) continue;
        for (const pass of ["cold", "warm"]) {
          const t0 = performance.now();
          for (const [, c, s, e, m] of asks) {
            if (method === "overview") await r.overview(num(c), num(s), num(e), num(m)).catch(() => null);
            else if (method === "periods") await periods(r, num(c), num(s), num(e)).catch(() => null);
            else await r[method](num(c), num(s), num(e)).catch(() => null);
          }
          const key = `${method} ${pass}`;
          times.set(key, [...(times.get(key) ?? []), (performance.now() - t0) / asks.length]);
        }
      }
    }
    console.log(JSON.stringify({ file: l.file, ms: Object.fromEntries([...times].map(([k, v]) => [k, Number(median(v).toFixed(4))])) }));
  }
}
