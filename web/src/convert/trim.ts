// A stretch of a recording as a recording of its own, as `tickwave trim` writes it, with the notes
// and the decoders as a view has them.

import type { SidecarFiles } from "../elements/files-menu.ts";
import { beside, fileNameOf, isFileName } from "../names.ts";
import { tr } from "../tr.ts";
import { includesOf, type WasmSource } from "../wasm/client.ts";
import { converting, type Ask } from "./job.ts";
import type { Edit, TrimAsk, Trimmed } from "./protocol.ts";

/** A recording's sidecar as a view has it. */
export interface SidecarShown {
  /** Where its files are; null for one that the recording bundles, or none. */
  readonly files: SidecarFiles | null;
  /** The hand-written file the page has put in the place of the one that came. */
  readonly hand: string | null;
  /** The view's `recipe`, where its decoders aren't the hand-written file's. */
  readonly recipe: string | null;
  /** The generators' notes that the page has taken out of it, by id. */
  readonly gone: readonly string[];
}

/** Writes the stretch `ask` names of `file`, the recording that `source` reads, `on` told how far
 * it is, as `FormOf.write` tells it. `unread` names what its sidecar includes and couldn't be read. */
export function trimRecording(source: WasmSource, file: File, ask: Omit<TrimAsk, "annotations">, shown: SidecarShown, on: (percent: number | null, notes?: boolean) => void, signal: AbortSignal): Promise<{ file: Blob; trimmed: Trimmed; unread: string[] }> {
  return converting("tickwave trim", signal, async (run) => {
    const hand = await handOf(source, file, shown, run, signal);
    let [from, sidecar]: [File, File[]] = [file, []];
    const unread: string[] = [];
    if (hand) {
      sidecar = [new File([hand.text], hand.name)];
      const inIt = shown.files === null && (await source.info()).bundled === true;
      if (!inIt) {
        const read = await includedBy(hand, shown.files, signal);
        unread.push(...read.unread);
        sidecar.push(...read.files);
      }
      // What it includes is in the recording, and stays there, or some of its notes have gone.
      if (inIt || shown.gone.length > 0) {
        const files = Object.fromEntries(await Promise.all(sidecar.map(async (f) => [f.name, await f.text()] as const)));
        const { keep, tail } = await run({ op: "bundle", file, files, without: shown.gone }, "bundled");
        [from, sidecar] = [new File([file.slice(0, keep), tail], file.name), []];
      }
    }
    let [total, done, notes] = [0, 0, false];
    const { file: part, trimmed } = await run({ op: "trim", file: from, sidecar, ask }, "trimmed", (m) => {
      if (m.op === "start") {
        notes = m.pass === "bundle";
        [total, done] = [notes || m.pass === "encode" ? m.total : 0, 0];
        if (notes) on(total > 0 ? 0 : null, notes);
      }
      if (m.op === "step" && total > 0) on(Math.min(100, Math.floor((100 * (done += m.n)) / total)), notes);
    });
    return { file: part, trimmed, unread };
  });
}

/** The hand-written file as the view has it; null where that is what the recording bundles, or
 * there is none. */
async function handOf(source: WasmSource, file: File, { files, hand, recipe }: SidecarShown, run: Ask, signal: AbortSignal): Promise<{ readonly name: string; readonly text: string } | null> {
  if (files === null && hand === null && recipe === null) return null;
  const came = files ? await tomlOf(files, signal) : await source.bundledHand();
  let text = hand ?? came?.text ?? null;
  if (recipe !== null) {
    const edited = async (from: string, edit: Edit) => (await run({ op: "edit", text: from, edit }, "edited")).text;
    const id = (await source.info()).contentId;
    if (text === null && !id) throw new Error("the recording states no content id for its decoders to name");
    text ??= await edited("", { op: "start", recording: file.name, recording_id: id! });
    text = await edited(text, { op: "decode", recipe });
  }
  return { name: came?.name ?? `${file.name.replace(/\.tickwave$/, "")}.annotations.toml`, text: text! };
}

async function tomlOf(files: SidecarFiles, signal: AbortSignal): Promise<{ readonly name: string; readonly text: string }> {
  const file = files.kind === "served" ? await served(files.toml, fileNameOf(files.toml), signal) : files.files.find((f) => f.name.endsWith(".toml"))!;
  return { name: file.name, text: await file.text() };
}

/** What the hand-written file `hand` includes of `files`, and the names of what couldn't be read. */
export async function includedBy(hand: { readonly name: string; readonly text: string }, files: SidecarFiles | null, signal: AbortSignal): Promise<{ files: File[]; unread: string[] }> {
  const names = (await includesOf({ text: hand.text, where: hand.name })).filter(isFileName);
  const unread: string[] = [];
  const read = await Promise.all(names.map((n) => included(n, files, signal).catch(() => (unread.push(n), null))));
  return { files: read.filter((f) => f !== null), unread };
}

/** The file `name` beside the hand-written one, which includes it. */
async function included(name: string, files: SidecarFiles | null, signal: AbortSignal): Promise<File> {
  if (files?.kind === "served") return served(beside(name, files.toml), name, signal);
  const file = files?.files.find((f) => f.name === name);
  if (!file) throw new Error(tr("{file} didn't come along", { file: name }));
  return file;
}

async function served(url: URL, name: string, signal: AbortSignal): Promise<File> {
  const r = await fetch(url, { signal });
  if (!r.ok) throw new Error(tr("{file} didn't arrive: the server answered {status}", { file: name, status: r.status }));
  return new File([await r.blob()], name);
}
