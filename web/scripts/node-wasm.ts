// Opens a .tickwave file in Node through the same WASM decoder and code the browser's worker uses.

import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { MemoryBytes, type Bytes } from "../src/wasm/bytes.ts";
import { instances, type Module } from "../src/wasm/instances.ts";
import { Opened } from "../src/wasm/opened.ts";

let module: Module | null = null;

export const wasm = (): Module => (module ??= instances(new WebAssembly.Module(readFileSync(new URL("../../crates/wasm/pkg/escapement_tickwave_wasm_bg.wasm", import.meta.url)))));

export function openTickwave(path: string, bytes?: Bytes, firstRead?: number): Promise<Opened> {
  return Opened.open(wasm(), bytes ?? new MemoryBytes(readFileSync(path), basename(path)), firstRead);
}
