// The form that writes the stretch from A to B as a recording of its own.

import type { Trimmed } from "../convert/protocol.ts";
import { trimRecording, type SidecarShown } from "../convert/trim.ts";
import { formatBytes } from "../readouts.ts";
import type { WasmSource } from "../wasm/client.ts";
import { el } from "./dom.ts";
import { FileForm } from "./file-form.ts";
import { tr, trMark, trN } from "../tr.ts";

/** The stretch, and what of the view goes with it. */
export interface Stretch {
  readonly source: WasmSource;
  /** The recording's file name without its extension. */
  readonly name: string;
  /** In ticks. */
  readonly from: number;
  readonly to: number;
  /** How long it is. */
  readonly lasts: string;
  /** What there is to read of the recording first; null for one that is at hand. */
  readonly fetches: number | null;
  /** What of a note being written doesn't go in; null where none is. */
  readonly unwritten: string | null;
  /** The sidecar as the view has it when the reader saves. */
  sidecar(): Promise<SidecarShown>;
}

const END = ".tickwave";

/** How many annotations came along, and how many didn't; null where there are none. */
export function cameAlong({ kept, outside }: Trimmed): string | null {
  if (kept + outside === 0) return null;
  const n = (count: number) => count.toLocaleString("en-US");
  const came = kept === 0 ? tr("No note came along") : trN(kept, "{n} note came along", "{n} notes came along", { n: n(kept) });
  return outside === 0 ? came : came + trN(outside, ", {n} lies outside", ", {n} lie outside", { n: n(outside) });
}

/** Opens the form over the view whose shadow root is `into`. `closed` runs once it closes. Gives
 * what closes it. */
export function openTrim(into: ShadowRoot, of: Stretch, closed: () => void): () => void {
  const form = new FileForm({
    key: "trim",
    title: tr("Save A to B of {name}", { name: of.name }),
    does: tr("Save"),
    source: of.source,
    closed,
    async write(file, on, signal) {
      const typed = (name.value.trim() || offered).replace(/[/\\]/g, "_");
      const ask = { stem: of.name, from: of.from, to: of.to, name: typed.endsWith(END) ? typed : typed + END };
      const { file: part, trimmed, unread } = await trimRecording(of.source, file, ask, await of.sidecar(), on, signal);
      const came = cameAlong(trimmed);
      return { name: ask.name, file: part, says: [...(came ? [came] : []), ...trimmed.notes, ...unread.map((file) => tr("Nothing of {file} is in it: it couldn't be read", { file }))] };
    },
  });
  const offered = `${of.name}-part${END}`;
  const name = form.field(trMark("Name"), el("input", null));
  name.value = name.placeholder = offered;
  form.field(trMark("Length"), el("output", null, of.lasts));
  if (of.fetches !== null) form.note(tr("Reads the whole recording, {size}, first", { size: formatBytes(of.fetches) }));
  if (of.unwritten !== null) form.note(of.unwritten);
  form.open(into);
  name.setSelectionRange(0, offered.length - END.length);
  return () => form.close();
}
