// The worker that holds the WASM decoder and every recording the page has opened. The page posts
// requests; each answer goes back with its arrays transferred, not copied.

import { FileBytes, HttpBytes, openFresh, patient, type Bytes } from "./bytes.ts";
import { beside, isFileName, unescaped } from "../names.ts";
import { handJson } from "./hand.ts";
import { moduleAt } from "../module.ts";
import { instances } from "./instances.ts";
import type { DotsAsk, DotsDrawn, LengthDots } from "../render/lengths.ts";
import { Opened, setCacheBytes } from "./opened.ts";
import { FIRST_READ, type Request, type Reply } from "./protocol.ts";
import { speakAsThePage } from "../tr.ts";

// By import.meta.url, never self.location: a page on another origin runs this module from a blob
// of its own (client.ts), so self.location is that blob.
const module = moduleAt(new URL("./tickwave.wasm", import.meta.url));
const loadModule = async () => instances(await module());

const opened = new Map<string, Promise<Opened>>();
const running = new Map<number, AbortController>();

async function recording(key: string): Promise<Opened> {
  const r = opened.get(key);
  if (!r) throw new Error(`${key} is not open`);
  return r;
}

/** The text at `url`, as the server has it: a sidecar from the browser's cache can be for the
 * recording an open one took the place of. */
async function fetchText(url: string, signal: AbortSignal): Promise<string> {
  const r = await patient(fetch)(url, { signal, cache: "no-cache" });
  if (!r.ok) throw new Error(`${unescaped(new URL(url).pathname)}: HTTP ${r.status}`);
  return r.text();
}

/** The files `include` names, read from beside the hand-written one at `base`: each that is there. A
 * name with a folder in it is read from nowhere. The resolver, which isn't given these, says why. */
async function included(include: readonly string[], base: string, signal: AbortSignal): Promise<{ names: string[]; texts: string[] }> {
  const read = await Promise.all(
    include.filter(isFileName).map(async (name) => {
      const r = await fetch(beside(name, base).href, { signal });
      if (r.status === 404) return null;
      if (!r.ok) throw new Error(`${name}: HTTP ${r.status}`);
      return { name, text: await r.text() };
    }),
  );
  const there = read.filter((f) => f !== null);
  return { names: there.map((f) => f.name), texts: there.map((f) => f.text) };
}

/** The sidecar's hand-written file as JSON, and the files it includes. */
async function sidecar(url: string, signal: AbortSignal): Promise<{ hand: string; names: string[]; texts: string[] }> {
  const { json, include } = handJson(await fetchText(url, signal), unescaped(new URL(url).pathname));
  return { hand: json, ...(await included(include, url, signal)) };
}

/** `dots`, what `ask` had, with their covers as an image the page draws as it is. */
async function masked(dots: DotsDrawn | null, { start, end, tall }: DotsAsk): Promise<LengthDots | null> {
  if (!dots) return null;
  const { covers, wide, marks, labels, odd } = dots;
  return { masks: await createImageBitmap(new ImageData(covers, wide)), start, end, tall, marks, labels, odd };
}

async function handle(m: Request, signal: AbortSignal): Promise<unknown> {
  switch (m.op) {
    case "open": {
      if (m.cacheBytes) setCacheBytes(m.cacheBytes);
      let r = opened.get(m.key);
      if (!r) {
        const open = async (bytes: Bytes) => Opened.open(await loadModule(), bytes, m.firstRead ?? FIRST_READ, m.maxDecoded);
        r = m.file ? open(new FileBytes(m.file, m.file.name)) : openFresh((f) => open(new HttpBytes(m.url!, f)));
        opened.set(m.key, r);
        r.catch(() => opened.delete(m.key));
      }
      return (await r).info;
    }
    case "close":
      return (await recording(m.key)).close();
    case "edges":
      return (await recording(m.key)).edges(m.channel, m.start, m.end, signal);
    case "samples":
      return (await recording(m.key)).samples(m.channel, m.start, m.end, signal);
    case "edgeCount":
      return (await recording(m.key)).edgeCount(m.channel, m.start, m.end, signal);
    case "cycles":
      return (await recording(m.key)).cycles(m.channel, m.ask, signal);
    case "pairs":
      return (await recording(m.key)).pairs(m.ask);
    case "pairsOn":
      return (await recording(m.key)).pairsOn(m.pairs, signal);
    case "pairsPast":
      return (await recording(m.key)).pairsPast(m.pairs, m.floor, m.ceil);
    case "pairsUnder":
      return (await recording(m.key)).pairsUnder(m.pairs, m.times);
    case "pairsClose":
      return (await recording(m.key)).pairsClose(m.pairs);
    case "lengthDots":
      return masked(await (await recording(m.key)).lengthDots(m.channel, m.ask, signal), m.ask);
    case "pulseNear":
      return (await recording(m.key)).pulseNear(m.channel, m.ask);
    case "statistics":
      return (await recording(m.key)).statistics(m.channel, m.start, m.end, m.atMost, signal);
    case "figures":
      return (await recording(m.key)).figures(m.channel, m.figure, m.spans, m.atMost, signal);
    case "totals":
      return (await recording(m.key)).totals(m.ask);
    case "totalsOn":
      return (await recording(m.key)).totalsOn(m.totals, signal);
    case "totalsClose":
      return (await recording(m.key)).totalsClose(m.totals);
    case "swings":
      return (await recording(m.key)).swings(m.channel, m.levels, m.start, m.end, m.atMost, signal);
    case "level":
      return (await recording(m.key)).level(m.channel, m.text, m.shown);
    case "rests":
      return (await recording(m.key)).rests(m.channel, m.apart, signal);
    case "crossingTrace":
      return (await recording(m.key)).crossingTrace(m.channel, m.at, m.grid, signal);
    case "crossingNear":
      return (await recording(m.key)).crossingNear(m.channel, m.at, m.tick, m.within, signal);
    case "crossingCount":
      return (await recording(m.key)).crossingCount(m.channel, m.at, signal);
    case "overview":
      return (await recording(m.key)).overview(m.channel, m.start, m.end, m.maxBucket, signal);
    case "sidecar": {
      // The page posts the open first, so the recording is opening, or open.
      const [r, { hand, names, texts }] = await Promise.all([recording(m.key), sidecar(m.url, signal)]);
      return { json: r.resolveAnnotations(hand, names, texts, m.recordingFile), names };
    }
    case "resolve":
      return (await recording(m.key)).resolveAnnotations(handJson(m.hand, "the TOML file").json, m.names, m.texts, m.recordingFile);
    case "sidecarText": {
      const r = await recording(m.key);
      const { json, include } = handJson(m.hand, "the TOML file");
      const { names, texts } = m.base ? await included(include, m.base, signal) : { names: [], texts: [] };
      return r.resolveAnnotations(json, names, texts, m.recordingFile);
    }
    case "includes":
      if (m.url) return handJson(await fetchText(m.url, signal), unescaped(new URL(m.url).pathname)).include;
      return handJson(m.hand ?? "", m.where).include;
    case "shownNames":
      return (await loadModule())().shownNames(m.names, Uint32Array.from(m.workedOut));
    case "tail":
      return (await recording(m.key)).tail();
    case "read":
      return (await recording(m.key)).read(m.from, m.to, signal);
    case "bundled":
      // Read the first time a view asks: a first draw reads nothing past the footer.
      return (await recording(m.key)).annotations(m.span, signal);
    case "bundleHand":
      return (await recording(m.key)).bundleHand(signal);
    case "sidecarFiles":
      return (await recording(m.key)).sidecarFiles(signal);
    case "bundledText":
      return (await recording(m.key)).textAnnotations(m.hand, signal);
  }
}

/** The buffers in an answer, to transfer rather than copy: its arrays, and those of a record in it, such as a sample tile's runs. */
function buffers(v: unknown): Transferable[] {
  if (!v || typeof v !== "object") return [];
  if (ArrayBuffer.isView(v)) return [v.buffer as ArrayBuffer];
  if ("masks" in v) return [v.masks as ImageBitmap];
  const views = (o: object) => Object.values(o).filter((x) => ArrayBuffer.isView(x));
  const nested = Object.values(v).flatMap((x) => (x && typeof x === "object" && !ArrayBuffer.isView(x) && !Array.isArray(x) ? views(x) : []));
  return [...new Set([...views(v), ...nested].map((x) => x.buffer as ArrayBuffer))];
}

speakAsThePage();
self.onmessage = (e: MessageEvent<Request | { op: "abort"; id: number } | { op: "batch"; requests: Request[] }>) => {
  const m = e.data;
  if (m.op === "abort") running.get(m.id)?.abort();
  else if (m.op === "batch") for (const r of m.requests) void run(r);
  else void run(m);
};

async function run(m: Request): Promise<void> {
  const controller = new AbortController();
  running.set(m.id, controller);
  let reply: Reply;
  try {
    const value = await handle(m, controller.signal);
    reply = { id: m.id, ok: true, value };
  } catch (err) {
    const e = err as Error;
    reply = { id: m.id, ok: false, name: e?.name ?? "Error", message: e?.message ?? String(err) };
  } finally {
    running.delete(m.id);
  }
  (self as unknown as Worker).postMessage(reply, reply.ok ? buffers(reply.value) : []);
}
