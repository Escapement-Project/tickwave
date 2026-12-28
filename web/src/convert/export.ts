// An export, as `tickwave export` writes it.

import { converting } from "./job.ts";
import type { ExportAsk, Exported } from "./protocol.ts";

/** Writes `file` as `ask` says, `on` told how far it is, in percent. */
export function exportRecording(file: File, ask: ExportAsk, on: (percent: number) => void, signal: AbortSignal): Promise<Exported> {
  return converting("tickwave export", signal, async (run) => {
    const { exported } = await run({ op: "export", file, ask }, "exported", (m) => m.op === "exporting" && on(m.percent));
    return exported;
  });
}
