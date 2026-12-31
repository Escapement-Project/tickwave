// Starts tickwave's workers from beside the module that holds this code.

import { AFTER_MS, TRIES } from "../module.ts";
import { spoken, type Speak } from "../tr.ts";

/** A worker that starts again where its script didn't load: what was posted to it is posted to the
 * next one, until one has answered. */
export class StartedWorker {
  onmessage: ((e: MessageEvent) => void) | null = null;
  /** Hears why it stopped, or that no try started it. */
  onerror: ((e: ErrorEvent) => void) | null = null;
  readonly #make: () => Worker;
  /** The one that runs: none between two tries. */
  #now: Worker | null = null;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #posted: unknown[] | null = [];
  #left = TRIES;

  constructor(make: () => Worker) {
    this.#make = make;
    this.#start();
  }

  #start(): void {
    this.#left--;
    const w = (this.#now = this.#make());
    w.onmessage = (e) => {
      this.#posted = null;
      this.onmessage?.(e);
    };
    w.onerror = (e) => {
      if (!this.#posted || this.#left === 0) return this.onerror?.(e);
      e.preventDefault();
      w.terminate();
      this.#now = null;
      this.#timer = setTimeout(() => this.#start(), AFTER_MS);
    };
    const language = spoken();
    if (language) w.postMessage({ op: "speak", language } satisfies Speak);
    for (const m of this.#posted!) w.postMessage(m);
  }

  postMessage(m: unknown): void {
    this.#posted?.push(m);
    this.#now?.postMessage(m);
  }

  terminate(): void {
    clearTimeout(this.#timer);
    this.#now?.terminate();
  }
}

/** Worker `file`, from beside this module, however often it takes to load. */
export function startWorker(file: string, name: string): StartedWorker {
  return new StartedWorker(() => made(file, name));
}

/**
 * Worker `file`, from beside this module. A browser starts a worker only from the page's own
 * origin. When this module came from another one, as from a release's directory on tickwave's
 * site, the worker is a script of the page's own that imports the real one, which that server
 * must send with CORS. The script is a classic one: on a page opened from disk, Chromium refuses
 * a module worker made from a blob. It holds every message that comes before the import has run,
 * kept from any handler the real one sets meanwhile, then hands them on in order. An import that
 * fails is thrown again outside its promise, so the page's `error` handler hears of it. The real
 * one finds its WASM beside itself, by its own URL. The script's blob URL is never revoked: not
 * every engine is known to keep it for a worker that is still starting.
 */
function made(file: string, name: string): Worker {
  const url = new URL(`./${file}`, import.meta.url);
  if (url.origin === location.origin) return new Worker(url, { type: "module", name });
  const script = `const held = [];
const hold = (e) => (e.stopImmediatePropagation(), held.push(e));
self.addEventListener("message", hold);
import(${JSON.stringify(url.href)}).then(
  () => {
    self.removeEventListener("message", hold);
    for (const e of held) self.dispatchEvent(new MessageEvent("message", { data: e.data, ports: e.ports }));
  },
  (e) => setTimeout(() => { throw e; }),
);`;
  return new Worker(URL.createObjectURL(new Blob([script], { type: "text/javascript" })), { name });
}
