// The converter's worker: the WASM converter, reading the files the page posts a slice at a time.
// It does one job, such as converting or exporting, and the page then ends it: a read
// that fails throws through the module, which is not fit to run again after that. A worker the
// page keeps for editing a sidecar's hand-written file takes only edits, which read no
// files.

import init, { alongside, bundle, convert, derive, describe, editAnnotations, exportAs, merge, repair, trim, unzip, worked, type MergedFile } from "../../../crates/convert-wasm/pkg/escapement_tickwave_convert_wasm.js";
import { moduleAt } from "../module.ts";
import { speakAsThePage, tr } from "../tr.ts";
import { handJson } from "../wasm/hand.ts";
import { DEFAULTS, request, type Exported, type FromWorker, type HandAnnotation, type MergeInput, type MergeSettings, type Pass, type ToWorker, type Trimmed, type ViewTable } from "./protocol.ts";

// A worker's own globals, which the page's DOM types leave out.
declare const FileReaderSync: { new (): { readAsArrayBuffer(blob: Blob): ArrayBuffer; readAsText(blob: Blob): string } };
const scope = self as unknown as {
  postMessage(m: FromWorker, transfer: Transferable[]): void;
  onmessage: ((e: MessageEvent<ToWorker>) => void) | null;
};

const post = (m: FromWorker, transfer: Transferable[] = []) => scope.postMessage(m, transfer);

let files: File[] = [];
let panic: string | null = null;
/** The bytes of the zip's deflated files as they unzip, one file after another. */
let chunks: Uint8Array<ArrayBuffer>[] = [];
/** The file an export has written so far: in blobs, which the browser can hold on disk. */
let written: Blob[] = [];
/** How much of an export is done, as the page was last told. */
let percent = -1;
const reader = new FileReaderSync();

(globalThis as Record<string, unknown>).tickwaveConvert = {
  read(file: number, offset: number, into: Uint8Array): void {
    const f = files[file];
    let bytes: ArrayBuffer;
    try {
      bytes = reader.readAsArrayBuffer(f.slice(offset, offset + into.length));
    } catch (e) {
      throw new Error(tr("{file} could not be read: it may have changed or moved since it was chosen ({why})", { file: f.name, why: e instanceof Error ? e.message : String(e) }));
    }
    if (bytes.byteLength !== into.length) throw new Error(tr("{file} ended early: it may have changed since it was chosen", { file: f.name }));
    into.set(new Uint8Array(bytes));
  },
  start(pass: Pass, channel: string, total: number): void {
    post({ op: "start", pass, channel, total });
  },
  step(n: number): void {
    post({ op: "step", n });
  },
  panicked(message: string): void {
    panic = message;
  },
  unzipped(chunk: Uint8Array): void {
    chunks.push(chunk.slice());
  },
  exported(chunk: Uint8Array<ArrayBuffer>): void {
    written.push(new Blob([chunk]));
  },
  exporting(done: number, total: number): void {
    const now = Math.floor((100 * done) / Math.max(1, total));
    if (now !== percent) post({ op: "exporting", percent: (percent = now) });
  },
};

speakAsThePage();
scope.onmessage = (e) => void answer(e.data);

const module = moduleAt(new URL("./tickwave-convert.wasm", import.meta.url));

async function answer(m: ToWorker): Promise<void> {
  try {
    await init({ module_or_path: await module() });
    if (m.op === "edit") {
      const text = m.edit ? editAnnotations(m.text, JSON.stringify(m.edit)) : m.text;
      const { annotation: hand = [], view = {} } = JSON.parse(handJson(text, "the TOML file").json) as { annotation?: HandAnnotation[]; view?: ViewTable };
      post({ op: "edited", text, hand, view });
      return;
    }
    if (m.op === "unzip") {
      post({ op: "unzipped", files: unzipped(m.file, m.ends) });
      return;
    }
    if (m.op === "export") {
      files = [m.file];
      const file = { id: 0, name: m.file.name, size: m.file.size };
      const answer = JSON.parse(exportAs(JSON.stringify({ file, ...m.ask }))) as { missing: string[] } | { why: string; rate: string };
      const exported: Exported = "missing" in answer ? { file: new Blob(written), missing: answer.missing } : answer;
      post({ op: "exported", exported });
      return;
    }
    if (m.op === "derive") {
      post({ op: "derived", units: JSON.parse(derive(JSON.stringify({ channels: m.channels, derived: m.derived }))) as string[] });
      return;
    }
    if (m.op === "bundle") {
      files = [m.file];
      const out = bundle(JSON.stringify({ file: { id: 0, name: m.file.name, size: m.file.size }, files: m.files, without: m.without, decoded: m.decoded }), m.record);
      const { keep, tail, record } = out;
      out.free();
      const buffer = tail.buffer as ArrayBuffer;
      post({ op: "bundled", keep, tail: buffer, record }, [buffer]);
      return;
    }
    if (m.op === "repair") {
      files = [m.file];
      const out = repair(JSON.stringify({ file: { id: 0, name: m.file.name, size: m.file.size }, stem: m.stem, level: DEFAULTS.level }));
      const tail = out.file.buffer as ArrayBuffer;
      post({ op: "repaired", repaired: { ...(JSON.parse(out.report) as { keep: number; said: string[] }), tail } }, [tail]);
      return;
    }
    if (m.op === "merge") {
      const asked = merging(m);
      const started = performance.now();
      const { file, report } = made<string[]>(merge(asked, JSON.stringify(m.names)));
      post({ op: "merged", file, report, seconds: (performance.now() - started) / 1000 }, [file]);
      return;
    }
    if (m.op === "alongside") {
      const { file, report } = made<{ says: string; loose: string[][] }>(alongside(merging(m), JSON.stringify(m.names)));
      post({ op: "alongside", file, ...report }, [file]);
      return;
    }
    if (m.op === "trim") {
      files = [m.file];
      const out = trim(JSON.stringify({ file: { id: 0, name: m.file.name, size: m.file.size }, ...m.ask, annotations: texts(m.sidecar) }));
      post({ op: "trimmed", file: new Blob([out.file as Uint8Array<ArrayBuffer>]), trimmed: JSON.parse(out.report) as Trimmed });
      return;
    }
    if (m.op === "work-out") {
      files = [m.file];
      const out = worked(JSON.stringify({ file: { id: 0, name: m.file.name, size: m.file.size }, ...m.ask }));
      post({ op: "worked-out", file: new Blob([out as Uint8Array<ArrayBuffer>]) });
      return;
    }
    files = m.files;
    const refs = files.map((f, id) => ({ id, name: f.name, size: f.size }));
    if (m.op === "describe") {
      post({ op: "described", described: JSON.parse(describe(request(m.kind, refs))) });
      return;
    }
    const started = performance.now();
    const out = convert(request(m.kind, refs, m.settings));
    const file = out.file;
    const codes = JSON.parse(out.codes) as [string, number | null][];
    out.free();
    const buffer = file.buffer as ArrayBuffer;
    post({ op: "converted", file: buffer, codes, seconds: (performance.now() - started) / 1000 }, [buffer]);
  } catch (err) {
    post({ op: "failed", message: panic ?? (err instanceof Error ? err.message : String(err)) });
  }
}

/** The module's request for a merge, whose recordings it then reads. */
function merging({ inputs, settings }: { inputs: MergeInput[]; settings: MergeSettings }): string {
  files = inputs.map((i) => i.file);
  const asked = inputs.map(({ file, sidecar, ...rest }, id) => ({ ...rest, file: { id, name: file.name, size: file.size }, annotations: texts(sidecar) }));
  return JSON.stringify({ inputs: asked, ...settings });
}

/** The recording a merge made, and its report. */
function made<T>(out: MergedFile): { file: ArrayBuffer; report: T } {
  const [file, report] = [out.file.buffer as ArrayBuffer, JSON.parse(out.report) as T];
  out.free();
  return { file, report };
}

/** A sidecar's files by name; null for none. */
function texts(sidecar: File[]): Record<string, string> | null {
  return sidecar.length > 0 ? Object.fromEntries(sidecar.map((f) => [f.name, reader.readAsText(f)])) : null;
}

/** The files in `zip` the page opens: a stored one sliced from the zip, a deflated one from its
 * chunks, which come in the files' order. */
function unzipped(zip: File, ends: string[]): File[] {
  files = [zip];
  chunks = [];
  const listed = JSON.parse(unzip(JSON.stringify({ file: { id: 0, name: zip.name, size: zip.size }, ends }))) as { name: string; size: number; start: number | null }[];
  let next = 0;
  return listed.map((f) => {
    if (f.start !== null) return new File([zip.slice(f.start, f.start + f.size)], f.name);
    const parts: Uint8Array<ArrayBuffer>[] = [];
    let got = 0;
    while (got < f.size && next < chunks.length) {
      parts.push(chunks[next]);
      got += chunks[next++].length;
    }
    if (got !== f.size) throw new Error(`${f.name} unzipped to ${got} bytes, not the ${f.size} the zip states`);
    return new File(parts, f.name);
  });
}
