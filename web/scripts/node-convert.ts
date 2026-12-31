// Runs the browser's converter in Node over files on disk, through the same WASM module and
// requests the browser's worker uses.

import { closeSync, fstatSync, openSync, readFileSync, readSync } from "node:fs";
import { basename } from "node:path";
import { initSync, bundle, convert, describe, exportAs, merge, repair, trim } from "../../crates/convert-wasm/pkg/escapement_tickwave_convert_wasm.js";
import { DEFAULTS, request, type Described, type ExportAsk, type Pass, type Settings, type SourceKind, type TrimAsk, type Trimmed } from "../src/convert/protocol.ts";

let memory: WebAssembly.Memory | null = null;

/** The module's memory, in bytes: its peak so far, since WASM memory never shrinks. */
export const memoryBytes = () => memory?.buffer.byteLength ?? 0;

export interface Hooks {
  start?: (pass: Pass, channel: string, total: number) => void;
  step?: (n: number) => void;
  exported?: (chunk: Uint8Array) => void;
}

/** Opens `paths` for the module's reads while `run` runs. */
function withFiles<T>(paths: string[], hooks: Hooks, run: (files: { id: number; name: string; size: number }[]) => T): T {
  memory ??= (initSync({ module: readFileSync(new URL("../../crates/convert-wasm/pkg/escapement_tickwave_convert_wasm_bg.wasm", import.meta.url)) }) as unknown as { memory: WebAssembly.Memory }).memory;
  const fds = paths.map((p) => openSync(p, "r"));
  let panic: string | null = null;
  (globalThis as Record<string, unknown>).tickwaveConvert = {
    read(file: number, offset: number, into: Uint8Array) {
      for (let done = 0; done < into.length; ) {
        const n = readSync(fds[file], into, done, into.length - done, offset + done);
        if (n === 0) throw new Error(`${paths[file]}: ended early`);
        done += n;
      }
    },
    start: hooks.start ?? (() => {}),
    step: hooks.step ?? (() => {}),
    exported: hooks.exported ?? (() => {}),
    exporting() {},
    panicked(message: string) {
      panic = message;
    },
  };
  try {
    return run(paths.map((p, id) => ({ id, name: basename(p), size: fstatSync(fds[id]).size })));
  } catch (e) {
    throw panic ? new Error(panic) : e;
  } finally {
    for (const fd of fds) closeSync(fd);
  }
}

export function describeFiles(kind: SourceKind, paths: string[]): Described {
  return withFiles(paths, {}, (files) => JSON.parse(describe(request(kind, files))));
}

export function convertFiles(kind: SourceKind, paths: string[], settings: Partial<Settings>, hooks: Hooks = {}): { file: Uint8Array; codes: [string, number | null][] } {
  return withFiles(paths, hooks, (files) => {
    const out = convert(request(kind, files, { ...DEFAULTS, ...settings }));
    try {
      return { file: out.file, codes: JSON.parse(out.codes) };
    } finally {
      out.free();
    }
  });
}

/** Merges the recordings at `paths` with the request the browser's worker sends, which `request`
 * makes from the files as the module names them, in the order of `paths`. */
export function mergeFiles(paths: string[], request: (files: { id: number; name: string; size: number }[]) => object): { file: Uint8Array; report: string[] } {
  return withFiles(paths, {}, (files) => {
    const out = merge(JSON.stringify(request(files)), JSON.stringify(files.map((f) => f.name)));
    try {
      return { file: out.file, report: JSON.parse(out.report) };
    } finally {
      out.free();
    }
  });
}

/** Writes the ticks `from` to `to` of the recording at `path` as the recording `name`, with the
 * request the browser's worker sends. */
export function trimFile(path: string, ask: TrimAsk): { file: Uint8Array } & Trimmed {
  return withFiles([path], {}, ([file]) => {
    const out = trim(JSON.stringify({ file, ...ask }));
    try {
      return { file: out.file, ...(JSON.parse(out.report) as Trimmed) };
    } finally {
      out.free();
    }
  });
}

/** Finishes the cut-off recording at `path` as a copy named `stem`, with the request the browser's
 * worker sends. */
export function repairFile(path: string, stem: string, hooks: Hooks = {}): { file: Uint8Array; said: string[] } {
  return withFiles([path], hooks, ([file]) => {
    const out = repair(JSON.stringify({ file, stem, level: DEFAULTS.level }));
    try {
      const { keep, said } = JSON.parse(out.report) as { keep: number; said: string[] };
      return { file: Buffer.concat([readFileSync(path).subarray(0, keep), out.file]), said };
    } finally {
      out.free();
    }
  });
}

/** Bundles the sidecar's `files` into the recording at `path`, with the request the browser's worker
 * sends: the copy, and the decode record in it where `decoded` asks for one. `had` is one an earlier
 * copy held. */
export function bundleFile(path: string, files: Record<string, string>, decoded?: boolean, had?: Uint8Array, hooks: Hooks = {}): { file: Uint8Array; record?: Uint8Array } {
  return withFiles([path], hooks, ([file]) => {
    const out = bundle(JSON.stringify({ file, files, without: [], decoded }), had);
    try {
      return { file: Buffer.concat([readFileSync(path).subarray(0, out.keep), out.tail]), record: out.record };
    } finally {
      out.free();
    }
  });
}

/** Exports the recording at `path` with the request the browser's worker sends: the file, and what the
 * module answers. */
export function exportFile(path: string, ask: ExportAsk): { file: Uint8Array; answer: { missing: string[] } | { why: string; rate: string } } {
  const chunks: Uint8Array[] = [];
  const answer = withFiles([path], { exported: (chunk) => void chunks.push(chunk.slice()) }, ([file]) => JSON.parse(exportAs(JSON.stringify({ file, ...ask }))));
  return { file: Buffer.concat(chunks), answer };
}
