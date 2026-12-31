// What a set of chosen or dropped files opens as, told apart by their names: a recording with its
// sidecar's files, a list of recordings to choose from, zips to unzip first, a capture to convert,
// or nothing, in words; which capture a set converts; and what a set added to a merge brings. The
// native viewer takes a set by the same rules, both held to testdata/view/files.json.

import type { SourceKind } from "../web/src/convert/protocol.ts";
import { type Marked, of, tr, trMark, trN } from "../web/src/tr.ts";

/** A recording, its sidecar's files, a capture to convert, and a zip, told apart by name. */
export const RECORDING = /\.tickwave$/i;
export const SIDECAR = /\.(toml|jsonl)$/i;
export const CAPTURE = /\.(sr|vcd|bin|csv)$/i;
export const ZIP = /\.zip$/i;

export const NOTHING_HERE = trMark("There's nothing here to open or convert. Open a .tickwave recording, or convert a capture: a Saleae export's folder, a sigrok .sr file, or a .vcd or .csv file.");
/** A table of text, as a capture. */
const CSV = /\.csv$/i;
/** Logic 2's own capture, which it alone reads. */
const LOGIC2 = /\.sal$/i;
export const LOGIC2_OWN = trMark("tickwave doesn't read Logic 2's own .sal files. In Logic 2, click Options at the bottom right, then Export Raw Data, choose the binary format, and open the folder it writes.");
/** DSView's own capture, which it alone reads. */
const DSVIEW = /\.dsl$/i;
const dsviewOwn = (file: string) =>
  tr("tickwave doesn't read DSView's own .dsl files. In DSView, open {file}, choose File, then Export, and open the .csv or .vcd file it writes. If someone sent you {file}, ask them for that file.", { file });
export const NO_HAND = trMark("Choose the annotations' .toml file: the .jsonl files only go along with it.");
export const SIDECAR_ALONE = trMark("Choose a .tickwave recording too: the sidecar's files alone have nothing to draw.");

/** A recording of the set, by its place in it, with its own sidecar's hand-written file. */
export interface Member {
  readonly recording: number;
  readonly hand: number | null;
}

/** What a set takes, its files by their places in it. */
export type Taken =
  /** Unzip `zips` first, then take their files with `rest`. */
  | { readonly take: "unzip"; readonly zips: readonly number[]; readonly rest: readonly number[] }
  /** Open one recording, with its sidecar's files where it has a hand-written one: the hand first. */
  | { readonly take: "open"; readonly recording: number; readonly sidecar: readonly number[] }
  /** Choose one of several recordings, in this order; each opens with its hand and `jsonl`. */
  | { readonly take: "pick"; readonly members: readonly Member[]; readonly jsonl: readonly number[] }
  | { readonly take: "convert" }
  | { readonly take: "refuse"; readonly say: string };

/** The list's lead over `n` recordings. */
export const pickTitle = (n: number) => trN(n, "There is {n} recording here. Choose one to open:", "There are {n} recordings here. Choose one to open:", { n });

/** What the files named `names` open as. */
export function taken(names: readonly string[]): Taken {
  const at = (test: (n: string) => boolean) => names.flatMap((n, i) => (test(n) ? [i] : []));
  const zips = at((n) => ZIP.test(n));
  if (zips.length > 0) return { take: "unzip", zips, rest: at((n) => !ZIP.test(n)) };
  const sidecar = at((n) => SIDECAR.test(n));
  if (names.some((n) => RECORDING.test(n)) || (names.length > 0 && sidecar.length === names.length)) {
    const recordings = at((n) => !SIDECAR.test(n) && !CSV.test(n));
    if (recordings.length === 0) return { take: "refuse", say: of(SIDECAR_ALONE) };
    const tomls = sidecar.filter((i) => /\.toml$/i.test(names[i]));
    const jsonl = sidecar.filter((i) => !tomls.includes(i));
    const handOf = (r: number) => handWritten(names, r, recordings, tomls);
    if (recordings.length === 1) {
      const hand = handOf(recordings[0]);
      return { take: "open", recording: recordings[0], sidecar: hand === null ? [] : [hand, ...jsonl] };
    }
    const ordered = [...recordings].sort((a, b) => names[a].localeCompare(names[b], undefined, { numeric: true }));
    return { take: "pick", members: ordered.map((recording) => ({ recording, hand: handOf(recording) })), jsonl };
  }
  if (names.some((n) => CAPTURE.test(n))) return { take: "convert" };
  return { take: "refuse", say: refused(names, NOTHING_HERE) };
}

/** Whether one of the files named `names` is Logic 2's own capture, which a set that opens as nothing is
 * then refused for. */
export const logic2Own = (names: readonly string[]) => names.some((n) => LOGIC2.test(n));

/** `nothing`, or where another program's own capture is among `names`, what to do about it. */
function refused(names: readonly string[], nothing: Marked): string {
  if (logic2Own(names)) return of(LOGIC2_OWN);
  const dsview = names.find((n) => DSVIEW.test(n));
  return dsview === undefined ? of(nothing) : dsviewOwn(dsview);
}

/** Recording `r`'s hand-written sidecar, of the `.toml` files `tomls` among the files named
 * `names`: the one named after it, in any case; or the only one, beside the only recording of
 * `recordings`. */
function handWritten(names: readonly string[], r: number, recordings: readonly number[], tomls: readonly number[]): number | null {
  const own = names[r].replace(RECORDING, ".annotations.toml").toLowerCase();
  return tomls.find((t) => names[t].toLowerCase() === own) ?? (recordings.length === 1 && tomls.length === 1 ? tomls[0] : null);
}

export const ONE_CAPTURE = trMark("Choose one capture at a time: a Saleae export's folder, or one .sr, .vcd or .csv file.");

/** A capture to convert: its kind, its files by their places in the set, and the name its
 * recording takes, without .tickwave; or why the set isn't one capture. */
export type CaptureFiles =
  | { readonly kind: SourceKind; readonly files: readonly number[]; readonly stem: string }
  | { readonly refuse: string };

/** The capture the files named `names` hold, `folder` the folder or zip they came from: one .sr,
 * .vcd or .csv file, named after itself, or a Saleae export's .bin files, named after their folder.
 * A .csv file beside any other capture is none of it. */
export function capture(names: readonly string[], folder: string | null): CaptureFiles {
  return captureOf(names, folder, of(ONE_CAPTURE));
}

/** Of the files named `names` that a capture came with, those it leaves out, each with why, as the
 * list under it says of a channel it can't take: a sidecar's, and a .csv file beside a capture of
 * another kind. */
export function besideCapture(names: readonly string[]): (readonly [string, string])[] {
  const others = names.some((n) => CAPTURE.test(n) && !CSV.test(n));
  return names.flatMap((n): (readonly [string, string])[] => {
    if (SIDECAR.test(n)) return [[n, tr("a sidecar opens only with the recording it names")]];
    return others && CSV.test(n) ? [[n, tr("a .csv file converts on its own, so open it alone")]] : [];
  });
}

/** `capture`, saying `refuse` where the files hold more than one. */
function captureOf(names: readonly string[], folder: string | null, refuse: string): CaptureFiles {
  const at = (end: RegExp) => names.flatMap((n, i) => (end.test(n) ? [i] : []));
  const sr = at(/\.sr$/i);
  const vcd = at(/\.vcd$/i);
  const bin = at(/\.bin$/i);
  const csv = sr.length + vcd.length + bin.length > 0 ? [] : at(CSV);
  const singles = [...sr, ...vcd, ...csv];
  if (singles.length > 1 || (singles.length === 1 && bin.length > 0)) return { refuse };
  if (singles.length === 1) return { kind: sr.length ? "sigrok" : vcd.length ? "vcd" : "csv", files: singles, stem: names[singles[0]].replace(/\.(sr|vcd|csv)$/i, "") };
  return { kind: "saleae", files: bin, stem: folder ?? "capture" };
}

export const NOTHING_TO_ADD = trMark("There's nothing here to add. Add a .tickwave recording, or a capture: a Saleae export's folder, a sigrok .sr file, or a .vcd or .csv file.");
export const ONE_CAPTURE_TO_ADD = trMark("Add one capture at a time: a Saleae export's folder, or one .sr, .vcd or .csv file.");

/** A recording a merge takes, with its sidecar's files: its hand-written one, then every `.jsonl`
 * of the set; none where it has no hand-written one. */
export interface Joining {
  readonly recording: number;
  readonly sidecar: readonly number[];
}

/** What a set added to a merge brings, its files by their places in it. */
export type Added =
  /** Unzip `zips` first, then add their files with `rest`. */
  | { readonly add: "unzip"; readonly zips: readonly number[]; readonly rest: readonly number[] }
  /** The recordings join in the set's order, then the capture converts whole and joins, where
   * there is one. */
  | { readonly add: "join"; readonly recordings: readonly Joining[]; readonly capture: CaptureFiles | null }
  | { readonly add: "refuse"; readonly say: string };

/** What the files named `names`, `folder` the folder or zip they came from, add to a merge. */
export function added(names: readonly string[], folder: string | null): Added {
  const at = (test: (n: string) => boolean) => names.flatMap((n, i) => (test(n) ? [i] : []));
  const zips = at((n) => ZIP.test(n));
  if (zips.length > 0) return { add: "unzip", zips, rest: at((n) => !ZIP.test(n)) };
  const recordings = at((n) => RECORDING.test(n));
  const captures = at((n) => CAPTURE.test(n));
  if (recordings.length === 0 && captures.length === 0) return { add: "refuse", say: refused(names, NOTHING_TO_ADD) };
  const tomls = at((n) => /\.toml$/i.test(n));
  const jsonl = at((n) => /\.jsonl$/i.test(n));
  return {
    add: "join",
    recordings: recordings.map((recording) => {
      const h = handWritten(names, recording, recordings, tomls);
      return { recording, sidecar: h === null ? [] : [h, ...jsonl] };
    }),
    capture: captures.length > 0 ? captureOf(names, folder, of(ONE_CAPTURE_TO_ADD)) : null,
  };
}
