// The export form: "Export…" in the ⋯ menu opens it to write what the view shows as a VCD or a sigrok
// session file, the words as the native viewer has them (crates/viewer/src/export_form.rs).

import { exportRecording } from "../convert/export.ts";
import type { ExportFormat } from "../convert/protocol.ts";
import type { WasmSource } from "../wasm/client.ts";
import { el } from "./dom.ts";
import { FileForm } from "./file-form.ts";
import { of as saidOf, tr, trMark, trN } from "../tr.ts";

/** What the view shows, for the form to export of it. */
export interface Exportable {
  readonly source: WasmSource;
  /** The recording's file name without its extension. */
  readonly name: string;
  /** Those with a row, from the top. */
  readonly channels: string[];
  readonly hidden: number;
  /** The spans of time to choose from beside the whole, in ticks. */
  readonly screen: [number, number] | null;
  /** From A to B. */
  readonly between: [number, number] | null;
}

const LOWEST = trMark("the lowest that keeps every edge");
const NO_RATE = trMark("not for a VCD");

/** Opens the form over the view whose shadow root is `into`. `closed` runs once it closes. Gives
 * what closes it. */
export function openExport(into: ShadowRoot, of: Exportable, closed: () => void): () => void {
  const form = new FileForm({
    key: "export",
    title: tr("Export {name}", { name: of.name }),
    does: tr("Export"),
    source: of.source,
    closed,
    async write(file, on, signal) {
      const sr = format.value === "sr";
      const ask = { format: format.value as ExportFormat, channels: of.channels, window: spans[time.selectedIndex].window, rate: (sr && rate.value.trim()) || null };
      const exported = await exportRecording(file, ask, on, signal);
      if ("why" in exported) {
        rate.value = exported.rate;
        throw new Error(exported.why);
      }
      return { name: `${of.name}.${ask.format}`, file: exported.file, says: exported.missing };
    },
  });
  const format = form.field(trMark("Format"), el("select", null));
  format.append(new Option("VCD", "vcd"), new Option(tr("sigrok session (.sr)"), "sr"));
  const time = form.field(trMark("Time"), el("select", null));
  const spans = [
    { label: tr("The whole recording"), window: null },
    ...(of.screen ? [{ label: tr("What's on screen"), window: of.screen }] : []),
    ...(of.between ? [{ label: tr("A to B"), window: of.between }] : []),
  ];
  time.append(...spans.map((s, i) => new Option(s.label, String(i))));
  if (of.between) time.selectedIndex = spans.length - 1;
  const rate = form.field(trMark("Sample rate"), el("input", null), () => format.value === "sr");
  const hint = () => (rate.placeholder = saidOf(format.value === "sr" ? LOWEST : NO_RATE));
  format.addEventListener("change", () => {
    hint();
    form.draw();
  });
  hint();
  if (of.hidden > 0) form.note(trN(of.hidden, "{n} hidden channel is left out", "{n} hidden channels are left out", { n: of.hidden }));
  form.open(into);
  return () => form.close();
}
