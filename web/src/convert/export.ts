// An export's worker: started for one export, and ended with it or by a stop.

import { aborted } from "../source.ts";
import { startWorker } from "../wasm/start.ts";
import type { ExportAsk, Exported, FromWorker, ToWorker } from "./protocol.ts";

/** Writes `file` as `ask` says, `on` told how far it is, in percent. */
export function exportRecording(file: File, ask: ExportAsk, on: (percent: number) => void, signal: AbortSignal): Promise<Exported> {
  const worker = startWorker("tickwave-convert-worker.js", "tickwave export");
  const done = new Promise<Exported>((resolve, reject) => {
    signal.addEventListener("abort", () => reject(aborted()));
    worker.onmessage = ({ data: m }: MessageEvent<FromWorker>) => {
      if (m.op === "exporting") on(m.percent);
      else if (m.op === "exported") resolve(m.exported);
      else if (m.op === "failed") reject(new Error(m.message));
    };
    worker.onerror = (e) => reject(new Error(`the converter stopped: ${e.message || "its worker failed to start"}`));
  });
  worker.postMessage({ op: "export", file, ask } satisfies ToWorker);
  return done.finally(() => worker.terminate());
}
