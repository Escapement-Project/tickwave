// The converter's worker, started for one thing the page asks for, and ended with it or by a stop.

import { aborted } from "../source.ts";
import { startWorker } from "../wasm/start.ts";
import type { FromWorker, ToWorker } from "./protocol.ts";

/** Asks the worker to do `job`: its `answer`, `on` told what it says before that. */
export type Ask = <K extends FromWorker["op"]>(job: ToWorker, answer: K, on?: (m: FromWorker) => void) => Promise<Extract<FromWorker, { op: K }>>;

/** What `use` makes of a worker named `name`, which takes the jobs it asks for one by one. */
export function converting<T>(name: string, signal: AbortSignal, use: (ask: Ask) => Promise<T>): Promise<T> {
  if (signal.aborted) return Promise.reject(aborted());
  const worker = startWorker("tickwave-convert-worker.js", name);
  const ask: Ask = (job, answer, on) =>
    new Promise((resolve, reject) => {
      worker.onmessage = ({ data: m }: MessageEvent<FromWorker>) => {
        if (m.op === answer) resolve(m as Extract<FromWorker, { op: typeof answer }>);
        else if (m.op === "failed") reject(new Error(m.message));
        else on?.(m);
      };
      worker.postMessage(job);
    });
  const ended = new Promise<never>((_, reject) => {
    signal.addEventListener("abort", () => reject(aborted()), { once: true });
    worker.onerror = (e) => reject(new Error(`the converter stopped: ${e.message || "its worker failed to start"}`));
  });
  return Promise.race([use(ask), ended]).finally(() => worker.terminate());
}
