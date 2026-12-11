// What a set of chosen or dropped files opens as, told apart by their names: a recording with its
// sidecar's files, a list of recordings to choose from, zips to unzip first, a capture to convert,
// or nothing, in words. The native viewer takes a set by the same rule, both held to
// testdata/view/files.json.

/** A recording, its sidecar's files, a capture to convert, and a zip, told apart by name. */
export const RECORDING = /\.tickwave$/i;
export const SIDECAR = /\.(toml|jsonl)$/i;
export const CAPTURE = /\.(sr|vcd|bin)$/i;
export const ZIP = /\.zip$/i;

export const NOTHING_HERE =
  "There's nothing here to open or convert. Open a .tickwave recording, or convert a capture: a Saleae export's folder, or a sigrok .sr or .vcd file.";
export const SIDECAR_ALONE = "Choose a .tickwave recording too: the sidecar's files alone have nothing to draw.";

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
export const pickTitle = (n: number) => `There are ${n} recordings here. Choose one to open:`;

/** What the files named `names` open as. */
export function taken(names: readonly string[]): Taken {
  const at = (test: (n: string) => boolean) => names.flatMap((n, i) => (test(n) ? [i] : []));
  const zips = at((n) => ZIP.test(n));
  if (zips.length > 0) return { take: "unzip", zips, rest: at((n) => !ZIP.test(n)) };
  const sidecar = at((n) => SIDECAR.test(n));
  if (names.some((n) => RECORDING.test(n)) || (names.length > 0 && sidecar.length === names.length)) {
    const recordings = at((n) => !SIDECAR.test(n));
    if (recordings.length === 0) return { take: "refuse", say: SIDECAR_ALONE };
    const tomls = sidecar.filter((i) => /\.toml$/i.test(names[i]));
    const jsonl = sidecar.filter((i) => !tomls.includes(i));
    /** The recording's own sidecar, named after it; or the only one, beside the only recording. */
    const handOf = (r: number) =>
      tomls.find((t) => names[t].toLowerCase() === names[r].replace(RECORDING, ".annotations.toml").toLowerCase()) ??
      (recordings.length === 1 && tomls.length === 1 ? tomls[0] : null);
    if (recordings.length === 1) {
      const hand = handOf(recordings[0]);
      return { take: "open", recording: recordings[0], sidecar: hand === null ? [] : [hand, ...jsonl] };
    }
    const ordered = [...recordings].sort((a, b) => names[a].localeCompare(names[b], undefined, { numeric: true }));
    return { take: "pick", members: ordered.map((recording) => ({ recording, hand: handOf(recording) })), jsonl };
  }
  if (names.some((n) => CAPTURE.test(n))) return { take: "convert" };
  return { take: "refuse", say: NOTHING_HERE };
}
