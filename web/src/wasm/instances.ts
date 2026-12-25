// The decoder's module, compiled once, and an instance of it for each open recording. A module's
// memory grows and is never given back, and a trap ends the instance it happens in, so a recording
// has one of its own: dropped, it gives back all it grew to, and a fault stays with its recording.

import { instance } from "../../../crates/wasm/pkg/instance.js";

type Exports = ReturnType<typeof instance>;

/** What the worker calls of an instance. */
export interface WasmApi extends Pick<Exports, "footerStart" | "cutOff" | "setCacheBytes" | "Recording"> {
  /** How much memory the instance has grown to, in bytes. */
  memory(): number;
}

/** Makes an instance. */
export type Module = () => WasmApi;

/** The instances of a compiled module. */
export const instances = (module: WebAssembly.Module): Module => () => {
  const { initSync, footerStart, cutOff, setCacheBytes, Recording } = instance();
  const { memory } = initSync({ module });
  return { footerStart, cutOff, setCacheBytes, Recording, memory: () => memory.buffer.byteLength };
};

/** The module at `url`, compiled as it comes where the server gives it its type. */
export async function load(url: URL): Promise<Module> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`tickwave's decoder didn't load: ${url.href}: HTTP ${res.status}`);
  const typed = res.headers.get("content-type")?.split(";")[0].trim() === "application/wasm";
  return instances(await (typed ? WebAssembly.compileStreaming(res) : res.arrayBuffer().then((b) => WebAssembly.compile(b))));
}

/** Whether `e` came of a fault inside the module, which leaves its instance in no state to be asked
 * again. What it refuses it throws as a plain Error. */
export const faulted = (e: unknown): boolean => !(e instanceof Error) || Object.getPrototypeOf(e) !== Error.prototype;

/** A recording as the budget sees it. */
export interface Tenant {
  /** What its instance takes, 0 while it has none. */
  memory(): number;
  /** Whether a request is reading it. */
  readonly busy: boolean;
  /** Has it keep at most `bytes` of what it decoded and read. */
  keep(bytes: number): void;
  /** Drops its instance. It takes another when it is next asked. */
  sleep(): void;
}

/** Instances awake at once, at most: Chromium makes some 125 in one process, the page's own and the
 * decoders' included. */
const AWAKE = 64;

/** The least a budget lets instances take before it puts one to sleep, whatever its size. */
const ROOM = 64 << 20;

/**
 * What the page's recordings keep between them of what they decoded and read, divided among those
 * awake. Each may keep up to one level, the highest at which they fit: a small recording takes what it
 * needs, and those that would take more have the rest in even parts.
 *
 * An instance takes more memory than it keeps, and what it once took it holds on to. Where they take
 * twice the budget between them, or are too many, the ones used least recently go to sleep.
 */
export class Budget {
  #bytes: number;
  /** Those awake, the one used last at the end. */
  readonly #awake = new Set<Tenant>();
  #level = 0;

  constructor(bytes: number) {
    this.#bytes = bytes;
  }

  /** Changes what they keep between them. */
  resize(bytes: number): void {
    if (bytes === this.#bytes) return;
    this.#bytes = bytes;
    this.#divide();
  }

  /** `t` has been read, or has woken. */
  used(t: Tenant): void {
    const fresh = !this.#awake.delete(t);
    this.#awake.add(t);
    if (fresh) t.keep(this.#level);
    this.#divide();
  }

  /** `t` has no instance any more. */
  left(t: Tenant): void {
    if (this.#awake.delete(t)) this.#divide();
  }

  #divide(): void {
    const sizes = [...this.#awake].map((t) => t.memory());
    let taken = sizes.reduce((a, b) => a + b, 0);
    // The one used last stays: a page that reads it alone would wake it again at once.
    const [mean, others] = [taken / sizes.length, [...this.#awake].slice(0, -1)];
    for (const t of others) {
      const over = taken > 2 * Math.max(this.#bytes, ROOM);
      if (!over && this.#awake.size <= AWAKE) break;
      if (t.busy || (over && this.#awake.size <= AWAKE && t.memory() < mean)) continue;
      taken -= t.memory();
      this.#awake.delete(t);
      t.sleep();
    }
    const level = levelOf([...this.#awake].map((t) => t.memory()), this.#bytes);
    if (level === this.#level) return;
    this.#level = level;
    for (const t of this.#awake) t.keep(level);
  }
}

/** The most each of `sizes` may take where they share `budget`: those over it take an even part of what
 * the others leave. Where none is, the largest can take all that is left. */
export function levelOf(sizes: readonly number[], budget: number): number {
  let left = budget;
  const s = [...sizes].sort((a, b) => a - b);
  for (const [i, size] of s.entries()) {
    const even = left / (s.length - i);
    if (size > even) return Math.floor(even);
    left -= size;
  }
  return (s.at(-1) ?? 0) + left;
}
