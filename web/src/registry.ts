// Shared state across every element on the page: one Source and one annotation list per URL.
// What reads a URL is up to the loaders registered here: tickwave.js registers one for .tickwave
// files; the dev page registers one for its fixtures.

import { NONE_DECLARED, type Analysis, type Annotation, type Declared, type Sidecar, type Waiting } from "./annotations.ts";
import { rulesReady } from "./rules.ts";
import { joined, named, type RecordingInfo, type Source } from "./source.ts";

/** Bundled annotations as far as they are read: a recording's parts are read a range at a time
 * (FORMAT.md, "Annotations"). */
export interface BundledRead {
  readonly annotations: Annotation[];
  /** What reading them left out, and why. */
  readonly problems: readonly string[];
  /** What a sidecar of a later minor version holds that this reader leaves out (ANNOTATIONS.md,
   * "Versions"): not problems, since the rest reads as the file means it. */
  readonly notes?: readonly string[];
  /** Whether every one is read. */
  readonly complete: boolean;
  /** The roles and the stored view the bundle declares, whole before any part is read; none
   * where a loader gives none. */
  readonly declared?: Declared;
  /** The analyses the bundle's `[[decode]]` tables give, and its hand-written file's aliases of
   * decoded items, each at the index it takes in `annotations`, where a loader gives them. */
  readonly analyses?: readonly Analysis[];
  readonly pending?: readonly Waiting[];
  /** The bundle's generators' names, where a loader gives them. */
  readonly generators?: readonly string[];
}

/** A loader's answer as a sidecar: a list alone declares nothing. */
function sidecarOf(got: Annotation[] | Sidecar): Sidecar {
  return Array.isArray(got) ? { annotations: got, ...NONE_DECLARED } : got;
}

export interface Loader {
  /** Whether this loader reads the recording at `url`. */
  accepts(url: URL): boolean;
  source(url: URL): Source;
  /** The resolved annotations of the sidecar at `annotations`, for the recording at `recording`,
   * with what the sidecar declares beside them where the loader reads that. */
  annotations?(annotations: URL, recording: URL, source: Source): Promise<Annotation[] | Sidecar>;
  /** The annotations bundled into the recording itself, or null when it carries none. */
  bundled?(recording: URL, source: Source): Promise<Annotation[] | Sidecar | null>;
  /** Those of the bundled annotations that ticks `span` meet, with any read before; every one
   * where `span` is null. A loader without it serves `bundled`, whole. */
  bundledIn?(recording: URL, source: Source, span: readonly [number, number] | null): Promise<BundledRead | null>;
  /** The resolved annotations of a sidecar whose hand-written file is `text`, with its includes
   * beside `base` (or, when `base` is null, the recording's local files, else the files it
   * bundles). */
  annotationsText?(text: string, base: URL | null, recording: URL, source: Source): Promise<Annotation[] | Sidecar>;
  /** The hand-written file of the sidecar bundled into the recording, by name, or null where it
   * bundles none. */
  bundledHand?(recording: URL, source: Source): Promise<{ name: string; text: string } | null>;
}

const loaders: Loader[] = [];
const sources = new Map<string, Source>();
const infos = new Map<string, Promise<RecordingInfo>>();
const heads = new Map<string, RecordingInfo>();
const annotationLists = new Map<string, Promise<Sidecar | null>>();
const waiting: (() => void)[] = [];

/** Fires `tickwave-head` with the URL once a recording's head is here. */
export const events = new EventTarget();

export function absolute(url: string, base: string = document.baseURI): URL {
  return new URL(url, base);
}

/** Loaders registered later are asked first. */
export function registerLoader(loader: Loader): void {
  loaders.unshift(loader);
  for (const w of waiting.splice(0)) w();
}

/** Waits for a loader that accepts `url` while the page loads, since one may register late; once
 * it has loaded, a URL no loader takes is refused rather than left waiting. */
async function loaderFor(url: URL, signal?: AbortSignal): Promise<Loader> {
  for (;;) {
    const l = loaders.find((l) => l.accepts(url));
    if (l) return l;
    signal?.throwIfAborted();
    if (document.readyState === "complete") {
      throw named("TickwaveNoLoader", `${url.href}: no loader reads it; tickwave.js reads .tickwave files`);
    }
    await new Promise<void>((resolve) => {
      waiting.push(resolve);
      addEventListener("load", () => resolve(), { once: true });
    });
  }
}

export async function sourceFor(url: URL, signal?: AbortSignal): Promise<Source> {
  const key = url.href;
  if (!sources.has(key)) {
    const s = (await loaderFor(url, signal)).source(url);
    if (!sources.has(key)) sources.set(key, s);
  }
  return sources.get(key)!;
}

/** How many elements show each recording, by its URL, and the timers of those about to close. */
const shown = new Map<string, number>();
const closing = new Map<string, ReturnType<typeof setTimeout>>();

/** How long a recording that nothing shows any more stays open: a reader who closes a reference's
 * popover often opens it again. */
export const LINGER_MS = 10_000;

/** Has the recording at `url` stay open while an element shows it, until the function given is called.
 * With no other showing it, it then lets go of what it holds. */
export function keepOpen(url: URL): () => void {
  const key = url.href;
  shown.set(key, (shown.get(key) ?? 0) + 1);
  clearTimeout(closing.get(key));
  closing.delete(key);
  let kept = true;
  return () => {
    if (!kept) return;
    kept = false;
    const left = shown.get(key)! - 1;
    if (left > 0) {
      shown.set(key, left);
      return;
    }
    shown.delete(key);
    const close = () => {
      closing.delete(key);
      bundles.delete(key);
      sources.get(key)?.close?.();
    };
    closing.set(key, setTimeout(close, LINGER_MS));
  };
}

/** `read`, with the recording at `url` kept open until it settles: what a reference or a collapsed
 * view reads closes again when nothing goes on to show it. */
function reading<T>(url: URL, read: () => Promise<T>): Promise<T> {
  const letGo = keepOpen(url);
  return read().finally(letGo);
}

/** The recording's info, fetched once a URL. */
export function infoFor(url: URL): Promise<RecordingInfo> {
  const key = url.href;
  let p = infos.get(key);
  if (!p) {
    p = reading(url, () => sourceFor(url).then(async (s) => (await Promise.all([s.info(), rulesReady()]))[0]));
    infos.set(key, p);
    p.then(
      (info) => {
        heads.set(key, info);
        events.dispatchEvent(new CustomEvent("tickwave-head", { detail: key }));
      },
      () => infos.delete(key),
    );
  }
  return p;
}

/** The info if the head is already here, without fetching. */
export function peekInfo(url: URL): RecordingInfo | null {
  return heads.get(url.href) ?? null;
}

function cached(key: string, recording: URL, load: () => Promise<Sidecar | null>): Promise<Sidecar | null> {
  let p = annotationLists.get(key);
  if (!p) {
    p = reading(recording, load);
    annotationLists.set(key, p);
    p.catch(() => annotationLists.delete(key));
  }
  return p;
}

/** The sidecar at `annotations`, resolved against the recording at `recording`. */
export function annotationsFor(annotations: URL, recording: URL): Promise<Sidecar> {
  return cached(`${annotations.href}\n${recording.href}`, recording, async () => {
    const loader = await loaderFor(recording);
    if (!loader.annotations) throw new Error(`${recording.pathname}: no reader for its annotations`);
    return sidecarOf(await loader.annotations(annotations, recording, await sourceFor(recording)));
  }) as Promise<Sidecar>;
}

/** The read of the sidecar at `annotations` for the recording at `recording` that `annotationsFor`
 * has started, settled or not; null where none has, and none is started. */
export function annotationsStarted(annotations: URL, recording: URL): Promise<Sidecar> | null {
  return (annotationLists.get(`${annotations.href}\n${recording.href}`) as Promise<Sidecar> | undefined) ?? null;
}

/** The sidecar whose hand-written file is `text`, resolved against the recording at `recording`.
 * Not cached: an editor hands in a new text with each change. */
export function annotationsFromText(text: string, base: URL | null, recording: URL): Promise<Sidecar> {
  return reading(recording, async () => {
    const loader = await loaderFor(recording);
    if (!loader.annotationsText) throw new Error(`${recording.pathname}: no reader for its annotations as text`);
    return sidecarOf(await loader.annotationsText(text, base, recording, await sourceFor(recording)));
  });
}

/** The annotations bundled into the recording, or null. */
export function bundledFor(recording: URL): Promise<Sidecar | null> {
  return cached(`\n${recording.href}`, recording, async () => {
    const loader = await loaderFor(recording);
    const got = loader.bundled ? await loader.bundled(recording, await sourceFor(recording)) : null;
    return got && sidecarOf(got);
  });
}

/** The hand-written file of the sidecar bundled into the recording, by name, or null. */
export function bundledHandFor(recording: URL): Promise<{ name: string; text: string } | null> {
  return reading(recording, async () => {
    const loader = await loaderFor(recording);
    return loader.bundledHand ? loader.bundledHand(recording, await sourceFor(recording)) : null;
  });
}

/** What is read of a recording's bundled sidecar, for every element that shows it. */
interface Bundle {
  /** The loader's last answer, which holds those before it; undefined before one. */
  read: BundledRead | null | undefined;
  /** The spans it was asked for, and the reads under way by theirs. */
  spans: readonly (readonly [number, number])[];
  readonly asked: Map<string, Promise<BundledRead | null>>;
}

const bundles = new Map<string, Bundle>();

/** The bundled annotations ticks `span` meet, with any read before, or every one where `span` is
 * null; null where the recording bundles none. One list a recording: an answer that holds them is
 * given to each who asks, and nothing is read again. */
export async function bundledIn(recording: URL, span: readonly [number, number] | null): Promise<BundledRead | null> {
  let b = bundles.get(recording.href);
  if (!b) bundles.set(recording.href, (b = { read: undefined, spans: [], asked: new Map() }));
  const bundle = b;
  const { read, spans, asked } = b;
  const empty = span !== null && span[1] <= span[0];
  if (read !== undefined && (!read || read.complete || empty || (span && spans.some(([from, to]) => from <= span[0] && span[1] <= to)))) return read;
  const key = empty ? "" : String(span);
  let p = asked.get(key);
  if (!p) {
    p = reading(recording, () => readBundle(recording, span)).then((read) => {
      if (span && !empty) bundle.spans = joined([...bundle.spans, span]);
      return (bundle.read = read);
    });
    asked.set(key, p);
    const done = () => asked.delete(key);
    p.then(done, done);
  }
  return p;
}

async function readBundle(recording: URL, span: readonly [number, number] | null): Promise<BundledRead | null> {
  const loader = await loaderFor(recording);
  if (loader.bundledIn) return loader.bundledIn(recording, await sourceFor(recording), span);
  const whole = await bundledFor(recording);
  return whole && { annotations: whole.annotations, problems: whole.problems ?? [], notes: whole.notes, complete: true, declared: whole, analyses: whole.analyses, pending: whole.pending, generators: whole.generators };
}

/** A span no annotation part meets: a read of a bundled sidecar's annotations for it reads the
 * bundle alone, the hand-written file and its generator files' first lines. */
export const BUNDLE_ONLY: readonly [number, number] = [0, 0];

/** The head and the sidecar, ahead of a view: `<tickwave-ref>` calls this when it scrolls into
 * view. Of a bundled sidecar, the bundle alone: its generated annotations wait in the recording's
 * parts until something reads their span. */
export async function prefetch(src: URL, annotations: URL | null): Promise<void> {
  const s = await sourceFor(src);
  // A sidecar's read goes out beside the head's. A bundled sidecar's waits for the footer, which
  // bundledIn reads first.
  await Promise.allSettled([s.prefetch(), infoFor(src), annotations ? annotationsFor(annotations, src) : bundledIn(src, BUNDLE_ONLY)]);
}
