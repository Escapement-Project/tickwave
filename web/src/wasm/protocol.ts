// The messages between the page and the decoder's worker.

import type { PairsAsk, TotalsAsk } from "../pairs.ts";
import type { CyclesAsk } from "../readouts.ts";
import type { Grid } from "../render/columns.ts";
import type { DotsAsk, PulseAsk } from "../render/lengths.ts";
import type { Thresholds } from "../source.ts";

/** The first read of a recording's head, unless the page configures another (FORMAT.md). */
export const FIRST_READ = 32 * 1024;

/** The most the decoder takes from one block, overview block or head overview, unless the page
 * configures another: the format sets no maximum, and a file can state up to 4 GiB. */
export const MAX_DECODED = 64 << 20;

export type Request =
  | { id: number; op: "open"; key: string; url?: string; file?: File; firstRead?: number; maxDecoded?: number; cacheBytes?: number }
  | { id: number; op: "close"; key: string }
  | { id: number; op: "edges" | "samples" | "edgeCount"; key: string; channel: number; start: number; end: number }
  | { id: number; op: "cycles"; key: string; channel: number; ask: CyclesAsk }
  /** Starts reading pairs of edges, and gives the number the next four take. */
  | { id: number; op: "pairs"; key: string; ask: PairsAsk }
  /** Reads further and gives a `PairsRead`; what a limit parts the pairs into; how many are shorter
   * than each time; lets them go. */
  | { id: number; op: "pairsOn"; key: string; pairs: number }
  | { id: number; op: "pairsPast"; key: string; pairs: number; floor: number; ceil: number }
  | { id: number; op: "pairsUnder"; key: string; pairs: number; times: Float64Array }
  | { id: number; op: "pairsClose"; key: string; pairs: number }
  | { id: number; op: "lengthDots"; key: string; channel: number; ask: DotsAsk }
  | { id: number; op: "pulseNear"; key: string; channel: number; ask: PulseAsk }
  | { id: number; op: "statistics"; key: string; channel: number; start: number; end: number; atMost: number }
  | { id: number; op: "figures"; key: string; channel: number; figure: string; spans: Float64Array; atMost: number }
  /** Starts on what a channel comes to, and gives the number the next two take; goes on and gives a
   * `TotalsRead`; lets it go. */
  | { id: number; op: "totals"; key: string; ask: TotalsAsk }
  | { id: number; op: "totalsOn"; key: string; totals: number }
  | { id: number; op: "totalsClose"; key: string; totals: number }
  | { id: number; op: "swings"; key: string; channel: number; levels: readonly [string, string]; start: number; end: number; atMost: number }
  /** A level typed for a channel, or null where it is none. */
  | { id: number; op: "level"; key: string; channel: number; text: string; shown: string }
  | { id: number; op: "rests"; key: string; channel: number; apart: number }
  | { id: number; op: "crossingTrace"; key: string; channel: number; at: Thresholds; grid: Grid }
  | { id: number; op: "crossingNear"; key: string; channel: number; at: Thresholds; tick: number; within: number }
  | { id: number; op: "crossingCount"; key: string; channel: number; at: Thresholds }
  | { id: number; op: "overview"; key: string; channel: number; start: number; end: number; maxBucket: number }
  | { id: number; op: "sidecar"; key: string; url: string; recordingFile: string | null }
  /** The bundled annotations the parts meeting ticks `span` hold, with every part read before; all
   * of them where `span` is null. */
  | { id: number; op: "bundled"; key: string; span: readonly [number, number] | null }
  /** The bundled sidecar's hand-written file, `{ name, text }`, or null where it bundles none. */
  | { id: number; op: "bundleHand"; key: string }
  /** All its files' texts whole, by their names. */
  | { id: number; op: "sidecarFiles"; key: string }
  /** The annotations of a sidecar whose hand-written file is `hand` and whose includes are the
   * bundle's files with every part's lines; null where the recording bundles none. */
  | { id: number; op: "bundledText"; key: string; hand: string }
  /** A copy of the file's end as the open read it, for the decode worker: `{ from, bytes, size }`,
   * or null for a local file. */
  | { id: number; op: "tail"; key: string }
  /** A copy of the file's bytes [from, to). */
  | { id: number; op: "read"; key: string; from: number; to: number }
  | { id: number; op: "resolve"; key: string; hand: string; names: string[]; texts: string[]; recordingFile: string | null }
  | { id: number; op: "sidecarText"; key: string; hand: string; base: string | null; recordingFile: string | null }
  /** The names a hand-written file includes, in its order: the file at `url`, else `hand`, which
   * `where` names in a syntax error. */
  | { id: number; op: "includes"; url: string | null; hand: string | null; where: string }
  /** What the channels called `names` show under as one recording's (`RecordingInfo.shown`), those at
   * `workedOut` worked out from others. */
  | { id: number; op: "shownNames"; names: string[]; workedOut: number[] };

export type Reply =
  | { id: number; ok: true; value: unknown }
  | { id: number; ok: false; name: string; message: string };
