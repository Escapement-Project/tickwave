// The view's rules as the page itself asks them: how a figure reads, a row's scale and the time axis.
// They are Rust's (crates/wasm/src/rules.rs), so both viewers have one copy. The worker posts the
// module it compiled, and the page makes an instance of it: nothing more to download or compile.

import { instance } from "../../crates/wasm/pkg/instance.js";

type Rules = Omit<ReturnType<typeof instance>, "initSync" | "Recording" | "footerStart" | "cutOff" | "setCacheBytes">;

/** One for the page: its own scripts, such as the site's, can hold a copy of this file. */
interface Shared {
  held: Rules | null;
  start(): void;
  readonly waiting: (() => void)[];
}
const page = globalThis as { [k: symbol]: Shared | undefined };
const shared = (page[Symbol.for("tickwave-rules")] ??= { held: null, start: () => {}, waiting: [] });

/** The rules. Every element waits for `rulesReady` before it draws. */
export function rules(): Rules {
  if (!shared.held) throw new Error("tickwave's rules were asked before the decoder loaded");
  return shared.held;
}

/** Makes the page's instance of `module`, the first time. */
export function useRules(module: WebAssembly.Module): void {
  if (shared.held) return;
  const all = instance();
  all.initSync({ module });
  shared.held = all;
  for (const go of shared.waiting.splice(0)) go();
}

/** What starts the worker where no recording has: a page whose loaders are all its own. */
export function rulesFrom(starting: () => void): void {
  shared.start = starting;
}

export function rulesReady(): Promise<void> {
  if (shared.held) return Promise.resolve();
  shared.start();
  return new Promise((resolve) => shared.waiting.push(resolve));
}
