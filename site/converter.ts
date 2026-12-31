// The converter (web/src/convert/worker.ts), in a worker of its own for each thing asked of it.

import type { FromWorker, ToWorker } from "../web/src/convert/protocol.ts";
import { tr } from "../web/src/tr.ts";
import { startWorker, type StartedWorker } from "../web/src/wasm/start.ts";

/** Asks `message` of a new worker named `name`. `on` hears what it answers, and `stopped` why it
 * stopped where it does so by itself. */
export function converter(name: string, message: ToWorker, on: (m: FromWorker) => void, stopped: (why: string) => void): StartedWorker {
  const w = startWorker("tickwave-convert-worker.js", name);
  w.onmessage = (e: MessageEvent<FromWorker>) => on(e.data);
  w.onerror = (e) => {
    e.preventDefault();
    stopped(e.message || tr("its worker failed to start"));
  };
  w.postMessage(message);
  return w;
}
