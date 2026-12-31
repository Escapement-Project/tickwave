// The converter's messages between the page and its worker, and the WASM module's requests, which
// the worker and Node's host (scripts/node-convert.ts) both send.

import type { Analysis } from "../annotations.ts";
import type { OverlayEdit } from "../one-row.ts";

export type SourceKind = "saleae" | "sigrok" | "vcd" | "csv";

/** A file the worker holds, by its index there. */
export interface FileRef {
  id: number;
  name: string;
  size: number;
}

/** What `tickwave convert` takes beyond the source, with its defaults. */
export interface Settings {
  /** `[source name, name]`, in the order to store them. A Saleae export needs at least one; for the
   * others, none takes every channel under its own name. */
  channels: [string, string][];
  title: string | null;
  meta: [string, string][];
  /** The zstd level. */
  level: number;
  /** The decoded size each block aims for, in KiB. */
  blockKib: number;
  /** Analog channels' units, by name, where the source states none. */
  units: [string, string][];
  /** A Saleae export's sample rate as typed, such as 50M; null to take the rate its files record,
   * or to infer it from the edges where they record none. */
  rate: string | null;
  /** `[name, time]`: a channel moved by a time, later when positive. By the channel's name in the
   * recording; times as a sidecar writes them, in the source's time. */
  offsets: [string, string][];
  /** `[name, from, to]`: the part of a channel kept, in its own time before its move; null for an
   * open end. */
  keeps: [string, string | null, string | null][];
  /** The `begin_s` of the conversion the kept parts were chosen on; null where their times count
   * from this one's start. A Saleae export starts later without the channel that began first. */
  keepsBeginS: number | null;
  /** Channels to add, worked out from those stored, by the names stored. */
  derived: Derive[];
}

/** A channel worked out from others: what a sensor measures, where channel `from` is its output;
 * the power of a voltage and a current; or one channel less another. A figure is a number with its
 * unit, such as `100 mV`: `output` stands for `reading`, and `zero` is the output at 0. */
export type Derive =
  | { name: string; rule: "sensor"; from: string; output: string; reading: string; zero: string | null }
  | { name: string; rule: "power" | "difference"; from: [string, string] }
  /** A digital channel: high from the sample of `from` at `high` or over until one at `low` or under. */
  | { name: string; rule: "levels"; from: string; low: string; high: string };

export const DEFAULTS: Settings = { channels: [], title: null, meta: [], level: 19, blockKib: 1024, units: [], rate: null, offsets: [], keeps: [], keepsBeginS: null, derived: [] };

/** A recording a merge takes, and what to take of it. */
export interface MergeInput {
  file: File;
  /** Its file's name without the extension, which prefixes a default name an earlier input took. */
  stem: string;
  /** The time it is moved by on the merged axis, later when positive; null for none. */
  align: string | null;
  /** How many times as long its ticks are to be, as a ratio `a/b`; null for as long as they are. */
  stretch: string | null;
  /** `[name, new name]`, by the recording's own names, in the order to store them; none takes
   * every channel under its own name. */
  channels: [string, string][];
  /** `[name, new name]`, null for one left out: its derived channels that don't come along under
   * their own names. */
  derived: [string, string | null][];
  /** Its sidecar's files, which come before those the recording bundles: the hand-written .toml and
   * the files it includes. */
  sidecar: File[];
}

/** What `tickwave merge` takes beyond its inputs. */
export interface MergeSettings {
  /** The merged recording's file name without `.tickwave`, which names the generator files it
   * bundles. */
  stem: string;
  title: string | null;
  meta: [string, string][];
  level: number;
  blockKib: number;
  /** Analog channels' units, by the merged recording's names. */
  units: [string, string][];
  /** `[name, time]`: a channel moved by a time on the merged axis, later when positive. */
  offsets: [string, string][];
  /** `[name, from, to]`: the part of a channel kept, in its own input's time before any move; null
   * for an open end. */
  keeps: [string, string | null, string | null][];
}

export interface ChannelInfo {
  /** The source's own name: a Saleae file's stem, a sigrok probe, a VCD scope path. */
  name: string;
  analog: boolean;
  /** Edges or samples, where the source states them before it is read. */
  count: number | null;
  unit: string | null;
}

export interface Described {
  channels: ChannelInfo[];
  skipped: { name: string; reason: string }[];
  /** What else to say of its files, each a clause. */
  notes: string[];
  /** A digital file records no sample rate: a Saleae export of version 0. */
  rateMissing: boolean;
}

export type Pass = "check" | "codes" | "encode" | "bundle" | "read" | "decode";

/** What `tickwave export` writes a recording as: a VCD or a sigrok session file. */
export type ExportFormat = "vcd" | "sr";

/** What to export of a recording. */
export interface ExportAsk {
  format: ExportFormat;
  /** By the recording's names, in the order to write them; none takes every one. */
  channels: string[];
  /** In ticks; null for the whole recording. */
  window: [number, number] | null;
  /** A session file's sample rate as typed, such as 50M; null for the lowest that keeps every edge. */
  rate: string | null;
}

/** `missing`: what isn't in the file, a line each. Where a session file at the exact rate is too
 * large, nothing is written: `why`, and a `rate` that would do. */
export type Exported = { file: Blob; missing: string[] } | { why: string; rate: string };

/** What finishes a recording cut off before its end: a copy is the file's first `keep` bytes, then
 * `tail`. `said`: what the copy lacks or carries, a line each. */
export interface Repaired {
  keep: number;
  tail: ArrayBuffer;
  said: string[];
}

/** A stretch to write as a recording of its own. */
export interface TrimAsk {
  /** The recording's file name without `.tickwave`. */
  stem: string;
  /** In ticks. */
  from: number;
  to: number;
  /** The new recording's file name. */
  name: string;
  /** The sidecar's files by name as the view has them, which take the place of the one the recording
   * bundles; null for that one as it is. */
  annotations: Record<string, string> | null;
}

/** What to change of the channels worked out from a finished recording's own. */
export interface WorkedAsk {
  /** The new recording's file name. */
  name: string;
  add: readonly Derive[];
  /** Those to take out, by name. */
  remove: readonly string[];
  /** For a picture of `add`: only the channels it takes come along, and no sidecar. */
  alone: boolean;
}

/** How many annotations came along and how many lie outside the stretch, and what else of the
 * sidecar didn't come, a sentence each. */
export interface Trimmed {
  kept: number;
  outside: number;
  notes: string[];
}

/** An annotation's fields in the hand-written file, as the editor writes them (ANNOTATIONS.md). A
 * time is text, such as "317.85882 ms", or ticks. */
export interface Fields {
  id: string;
  start?: string | number;
  end?: string | number;
  channels?: string[];
  label?: string;
  kind?: string;
  text?: string;
  paint?: string;
  measure?: { channel: string; what: string };
  values?: Readonly<Record<string, string>>;
  ref?: string;
}

/** One change to the hand-written file. `index` is the annotation's place among its tables. */
export type Edit =
  | { op: "start"; recording: string; recording_id: string }
  | { op: "insert"; index: number; fields: Fields }
  /** Sets `fields` and takes out those `remove` names. The annotation's others stay as written. */
  | { op: "change"; index: number; fields: Partial<Fields>; remove: string[] }
  | { op: "remove"; index: number }
  | { op: "move"; from: number; to: number }
  /** The file's `[[decode]]` tables become those of `recipe`, a view's `recipe`, or `tables`,
   * which the WASM module writes as a recipe writes them. */
  | { op: "decode"; recipe: string }
  | { op: "decode"; tables: readonly Analysis[] }
  /** How the recording opens: from `start` to `end`, each its own where not given, and with
   * `channels`: every one where none are listed, those the file shows where not given. The errors
   * expected by their words, and kinds of them, each `<analysis>/<kind>`: none where none are
   * listed, those the file has where not given. */
  | ({ op: "view" } & ViewTable)
  /** The file's `[[persistence]]` tables become these, each keeping what it doesn't give. */
  | { op: "persistence"; tables: readonly LaidTable[] }
  | ({ op: "overlay" } & OverlayEdit)
  /** The fields given of the `[[role]]` table of their `name`, or of a new one. */
  | { op: "role"; fields: { name: string; label?: string; colour?: readonly [day: string, night: string]; weight?: number; dash?: readonly number[] } };

/** A `[[persistence]]` table's fields as the module writes them, null for one that goes. */
export type LaidTable = Readonly<Record<string, unknown>>;

/** A file's `[view]` table, as its text has it. */
export interface ViewTable {
  readonly channels?: readonly string[];
  readonly start?: string | number;
  readonly end?: string | number;
  readonly expected?: readonly string[];
  readonly expected_kinds?: readonly string[];
  /** As the file has them where not given. */
  readonly hidden_decoders?: readonly string[];
}

/** An annotation as the hand-written file holds it, any key it has included. */
export type HandAnnotation = Fields & Record<string, unknown>;

export type ToWorker =
  | { op: "describe"; kind: SourceKind; files: File[] }
  | { op: "convert"; kind: SourceKind; files: File[]; settings: Settings }
  /** `names` is what the page calls each input. */
  | { op: "merge"; inputs: MergeInput[]; settings: MergeSettings; names: string[] }
  /** The notes that this merge brings along, in a recording of its channels with nothing in them. */
  | { op: "alongside"; inputs: MergeInput[]; settings: MergeSettings; names: string[] }
  /** A stretch of `file`; `sidecar` is the files of the one the view has, as `TrimAsk.annotations`,
   * none for the one the recording bundles. */
  | { op: "trim"; file: File; sidecar: File[]; ask: Omit<TrimAsk, "annotations"> }
  /** `file` written again as `ask` says, with the sidecar in it. */
  | { op: "work-out"; file: File; ask: WorkedAsk }
  /** `edit` applied to `text`, or `text` only read when it is null. */
  | { op: "edit"; text: string; edit: Edit | null }
  /** The files in a zip whose names end in one of `ends` (lower case), out of their folders. */
  | { op: "unzip"; file: File; ends: string[] }
  /** `file` with `files`, its sidecar's by name, bundled in it, as `tickwave bundle` writes it, but
   * for the generators' notes whose ids `without` has. With `decoded`, what the sidecar's decoders
   * find goes in it too, as `tickwave decode --record` writes that: the recording's own or `record`,
   * which an earlier copy had, where that still holds. */
  | { op: "bundle"; file: File; files: Record<string, string>; without: readonly string[]; decoded?: boolean; record?: Uint8Array | null }
  /** `file`, cut off before its end, finished as `tickwave repair` does, for a copy named `stem` with
   * its extension. */
  | { op: "repair"; file: File; stem: string }
  /** `file` written in another tool's format, as `tickwave export` does. */
  | { op: "export"; file: File; ask: ExportAsk }
  /** Whether `derived` can be worked out over `channels`, each its name and unit, null where it's
   * digital. */
  | { op: "derive"; channels: [string, string | null][]; derived: Derive[] };

export type FromWorker =
  | { op: "described"; described: Described }
  /** Each derived channel's unit. */
  | { op: "derived"; units: string[] }
  | { op: "edited"; text: string; hand: HandAnnotation[]; view: ViewTable }
  | { op: "unzipped"; files: File[] }
  /** The bundled recording: `file`'s first `keep` bytes, then `tail`; and what its decoders found, where
   * that was asked for and it has decoders. */
  | { op: "bundled"; keep: number; tail: ArrayBuffer; record?: Uint8Array }
  | { op: "repaired"; repaired: Repaired }
  /** How much of an export is done, in percent. */
  | { op: "exporting"; percent: number }
  | { op: "exported"; exported: Exported }
  | { op: "start"; pass: Pass; channel: string; total: number }
  | { op: "step"; n: number }
  | { op: "converted"; file: ArrayBuffer; codes: [string, number | null][]; seconds: number }
  /** `report`: what came along, then what the merge left out or renamed, a sentence each. */
  | { op: "merged"; file: ArrayBuffer; report: string[]; seconds: number }
  /** `says`: what comes along, empty for nothing. `loose`: by input, the ids of its notes on no
   * channel. */
  | { op: "alongside"; file: ArrayBuffer; says: string; loose: string[][] }
  | { op: "trimmed"; file: Blob; trimmed: Trimmed }
  | { op: "worked-out"; file: Blob }
  | { op: "failed"; message: string };

/** The module's request for `kind` over `files`, as JSON. */
export function request(kind: SourceKind, files: FileRef[], settings?: Settings): string {
  return JSON.stringify(settings ? { kind, files, ...settings } : { kind, files });
}
