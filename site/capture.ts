// What the Open page says of a capture as it converts and shapes it: what the capture holds and
// leaves out, each pass under way, what the conversion found, why one didn't happen, and a channel's
// move and trim as its Time fields write and read them; and of a merge, its table and why a
// recording couldn't be added. The native viewer says the same, both held to
// testdata/view/capture.json.

import { TIME_UNITS, formatBytes, formatInterval, formatScaled, formatSourceInterval, roundAt, tickPlace, unitFor } from "../web/src/readouts.ts";
import type { Ratio } from "../web/src/source.ts";
import { parseTime, toTicks } from "../web/src/time.ts";
import { tr, trIn, trMark, trN } from "../web/src/tr.ts";
import type { Pass, SourceKind } from "../web/src/convert/protocol.ts";
import { timeText } from "./editor-fields.ts";

/** A count as the page writes it: 15,286. */
export const count = (n: number) => n.toLocaleString("en-GB");

/** Names in a sentence: "A", "A and B", "A, B and C". */
export const listed = (names: readonly string[]) => (names.length < 2 ? names.join("") : tr("{first} and {second}", { first: names.slice(0, -1).join(", "), second: names.at(-1)! }));

/** The capture as its heading names it: a Saleae export by its recording's name, a file by its own. */
export const captureName = (kind: SourceKind, stem: string, file: string) => (kind === "saleae" ? stem : file);

/** What the capture is and how many channels it offers, and where an analog channel's capture gives
 * no unit, that one can be typed: `unitless` names those channels. */
export function captureFacts(kind: SourceKind, channels: number, unitless: readonly string[]): string {
  const what = kind === "saleae" ? tr("a Saleae Logic 2 binary export") : kind === "sigrok" ? tr("a sigrok session") : kind === "vcd" ? tr("a value change dump") : tr("a CSV table");
  const takes = trN(channels, "{what}, with one channel tickwave can take.", "{what}, with {n} channels tickwave can take.", { what, n: channels });
  if (unitless.length === 0) return takes;
  const noUnit = trN(unitless.length, "{names} has no unit in the capture: type one under Unit to give its values one.", "{names} have no unit in the capture: type one under Unit to give their values one.", { names: listed(unitless) });
  return `${takes} ${noUnit}`;
}

/** A channel's place in the capture, after its name: "digital, 15,286 edges", or "analog" where
 * the capture states no count. */
export function channelAbout(analog: boolean, n: number | null): string {
  if (n === null) return analog ? tr("analog") : tr("digital");
  const given = { n: count(n) };
  return analog ? trN(n, "analog, {n} sample", "analog, {n} samples", given) : trN(n, "digital, {n} edge", "digital, {n} edges", given);
}

/** A channel's place in its recording, after its name in a merge's table: "analog, V", "analog"
 * where it states no unit, or "digital". */
export const recordingAbout = (analog: boolean, unit: string | null) => (!analog ? tr("digital") : unit ? tr("analog, {unit}", { unit }) : tr("analog"));

/** How many edges a channel has, at its row: exact below a million, which its sheet is above it too. */
export const edgesSaid = (n: number) => (n === 0 ? trIn("a channel with no edges", "still") : n < 1e6 ? trN(n, "{n} edge", "{n} edges", { n: count(n) }) : tr("{n}M edges", { n: (Math.floor(n / 1e5) / 10).toFixed(1) }));

/** How many of a capture's channels are kept. */
export const keptSaid = (taken: number, of: number) => tr("{taken} of {of} kept", { taken: count(taken), of: count(of) });

/** How far a channel is moved, later or earlier, at its row: four figures, which it has room for. Its
 * sheet has the move to the tick. */
export function movedSaid(ticks: number, tb: Ratio): string {
  const far = Math.abs(ticks);
  return `↔ ${ticks < 0 ? "−" : "+"}${formatInterval(far, tb, { num: Math.max(far, 1000), den: 1000 })}`;
}

/** The files and signals the reader left out, each with why; empty where it left none. */
export const leftOut = (skipped: readonly (readonly [string, string])[]) => (skipped.length ? tr("Left out: {what}.", { what: skipped.map(([name, why]) => `${name}: ${why}`).join("; ") }) : "");

/** `skipped` as a merge says it of the capture `input`, each by its name there. */
export const skippedIn = (skipped: readonly (readonly [string, string])[], input: string) => skipped.map(([name, why]) => [tr("{name} in {input}", { name, input }), why] as const);

/** `notes` as a merge says them of the capture `input`. */
export const notesIn = (notes: readonly string[], input: string) => notes.map((note) => tr("in {input}, {note}", { input, note }));

/** What a list says of its captures under their facts: what the reader left out, then its notes. */
export const besideFacts = (skipped: readonly (readonly [string, string])[], notes: readonly string[]) => `${leftOut(skipped)} ${mergeReport(notes)}`.trim();

/** A capture with nothing to take. */
export const noChannels = (name: string) => tr("{name} has no channels tickwave can take.", { name });

/** A capture its reader refused: an export, or the one file `file`. */
export const unread = (kind: SourceKind, file: string, why: string) => (kind === "saleae" ? tr("The export couldn't be read: {why}", { why }) : tr("{file} couldn't be read: {why}", { file, why }));

/** A conversion, or a merge, that failed. */
export const failed = (why: string, merging: boolean) => (merging ? tr("The merge failed: {why}", { why }) : tr("The conversion failed: {why}", { why }));

/** A pass under way, `channel` the analog channel whose codes it looks for. */
export function passLabel(pass: Pass, channel: string, merging: boolean): string {
  switch (pass) {
    case "check":
      return tr("Checking the export's edges");
    case "codes":
      return tr("Looking for exact codes in {channel}", { channel });
    case "encode":
      return merging ? tr("Merging") : tr("Encoding");
    case "bundle":
      return tr("Putting its notes in");
    case "read":
      return tr("Reading {name}", { name: channel });
    case "decode":
      return tr("Decoding");
  }
}

/** How far a pass has got. */
export const passCount = (taken: number, total: number) => tr("{n} of {all}", { n: count(taken), all: count(total) });

/** A time from a Time field in ticks: ticks as written, or a time such as -40 ns. Null when empty,
 * NaN when it reads as neither. */
export function ticksOf(text: string, tb: { num: number; den: number }): number | null {
  const t = text.trim();
  if (t === "") return null;
  if (/^-?\d+$/.test(t)) return Number(t);
  const p = parseTime(t);
  return p ? toTicks(p, tb) : NaN;
}

/** A move or a kept span's end as a Time field writes it: a time that reads back as the same tick,
 * or ticks. */
export const timeOf = (ticks: number, tb: { num: number; den: number }) => `${ticks < 0 ? "-" : ""}${timeText(Math.abs(ticks), tb)}`;

/** A move, an alignment or a kept span's end as Save's settings write it for the converter or the
 * merge, which refuse a move or an alignment more than 0.01 of a tick off `tb`, its grid: as a Time
 * field writes it where it reads back that close, else in the same unit with the fewest more
 * decimals that do. Two more always do, as the field's last digit is a tick's place. */
export function settingTime(ticks: number, tb: { num: number; den: number }): string {
  const field = timeOf(ticks, tb);
  try {
    const whole = BigInt(Math.abs(ticks));
    const [n, d] = [whole * BigInt(tb.den), BigInt(tb.num)];
    const first = tickPlace(tb);
    const unit = unitFor(roundAt(n, d, first), first, TIME_UNITS);
    for (let p = first; p >= first - 2; p--) {
      const scaled = roundAt(n, d, p);
      if (within(scaled, p, whole, tb)) return `${ticks < 0 ? "-" : ""}${formatScaled(scaled, p, TIME_UNITS, unit).replace(/\u00a0/g, " ")}`;
    }
  } catch {
    // A step past an i128, as the viewer's: the field's text.
  }
  return field;
}

const I128 = (1n << 127n) - 1n;

/** Whether `scaled` × 10^p seconds lies within 0.01 of tick `whole` at `tb`, as the converter and
 * the merge check it: 100 × |its ticks − whole| ≤ 1, in whole numbers, each held to an i128 as the
 * viewer's are. */
function within(scaled: bigint, p: number, whole: bigint, tb: { num: number; den: number }): boolean {
  const held = (x: bigint) => {
    if (x > I128 || x < -I128 - 1n) throw new RangeError("past an i128");
    return x;
  };
  const ten = held(10n ** BigInt(Math.abs(p)));
  const [num, den] = [BigInt(tb.num), BigInt(tb.den)];
  // Its ticks are scaled × 10^p × num / den: both sides times den, and times 10^-p where p < 0.
  const [text, tick, bound] = p >= 0 ? [held(held(scaled * ten) * num), whole * den, den] : [held(scaled * num), held(whole * den * ten), held(den * ten)];
  const off = held(text - tick);
  return held((off < 0n ? -off : off) * 100n) <= bound;
}

/** A Time field, or an alignment's, that reads as no time. */
export const badTime = (name: string) => tr("{name}: a time is ticks, or a decimal with a unit, such as -40 ns or 1.2 ms.", { name });

/** What is wrong with the channels a Save takes, each `[its name in the capture, its name as
 * typed]`, in order; null where nothing is. */
export function takenProblem(taken: readonly (readonly [string, string])[]): string | null {
  if (taken.length === 0) return tr("Take at least one channel.");
  const blank = taken.find(([, to]) => to === "");
  if (blank) return tr("Give {name} a name.", { name: blank[0] });
  const names = taken.map(([, to]) => to);
  const twice = names.find((n, i) => names.indexOf(n) !== i);
  return twice ? tr("Two channels are named {name}: each needs its own name.", { name: twice }) : null;
}

/** The metadata field's lines, `key = value` each, empty lines passed over; or what is wrong
 * with one. */
export function metaOf(text: string): [string, string][] | string {
  const meta: [string, string][] = [];
  for (const line of text.split("\n")) {
    if (!line.trim()) continue;
    const at = line.indexOf("=");
    const [k, v] = at < 0 ? ["", ""] : [line.slice(0, at).trim(), line.slice(at + 1).trim()];
    if (!k || !v) return tr("Each metadata line is key = value; this one isn't: {line}", { line: line.trim() });
    meta.push([k, v]);
  }
  return meta;
}

/** A channel Save writes: where its data lies, its move, and the span it keeps where it's trimmed. */
export interface Trimmed {
  readonly start: number;
  readonly end: number;
  readonly moved: number;
  readonly keep: { readonly from: number; readonly to: number } | null;
}

/** How much of the capture Save writes, where a channel is trimmed: from the first of what the
 * channels keep to the last of it. Null where none is trimmed. */
export function trimmed(channels: readonly Trimmed[], tb: { num: number; den: number }): string | null {
  if (!channels.some((c) => c.keep)) return null;
  const across = (spans: readonly (readonly [number, number])[]) => timeOf(Math.max(...spans.map((s) => s[1])) - Math.min(...spans.map((s) => s[0])), tb);
  const kept = across(channels.map((c) => [(c.keep?.from ?? c.start) + c.moved, (c.keep?.to ?? c.end) + c.moved]));
  return tr("Save writes {kept} of {whole}", { kept, whole: across(channels.map((c) => [c.start, c.end])) });
}

/** The recording's size, and the seconds its conversion or merge took. */
export function took(size: number, seconds: number, merged: boolean): string {
  const given = { size: formatBytes(size), seconds: seconds < 10 ? seconds.toFixed(1) : Math.round(seconds) };
  return merged ? tr("{size}, merged in {seconds} s", given) : tr("{size}, converted in {seconds} s", given);
}

/** What a merge brought along, left out or renamed, after Save: as import writes it, clauses, each a
 * sentence. */
export const mergeReport = (notes: readonly string[]) =>
  notes
    .map((note) => {
      const text = note.charAt(0).toUpperCase() + note.slice(1);
      return /\p{Sentence_Terminal}$/u.test(text) ? text : `${text}.`;
    })
    .join(" ");

/** How each analog channel is stored: `codes` names each, with the bits of its exact codes, or null
 * where it is stored as floats. Empty where there are none. */
export function stored(codes: readonly (readonly [string, number | null])[]): string {
  const exact = codes.filter(([, bits]) => bits !== null).map(([name, bits]) => trN(bits!, "{name} ({n} bit)", "{name} ({n} bits)", { name, n: bits! }));
  const f32 = codes.filter(([, bits]) => bits === null).map(([n]) => n);
  return [
    exact.length ? trN(exact.length, "{names} is stored exactly, as whole-number codes.", "{names} are stored exactly, as whole-number codes.", { names: listed(exact) }) : "",
    f32.length ? trN(f32.length, "{names} is stored as 32-bit floating point, to about 7 significant digits.", "{names} are stored as 32-bit floating point, to about 7 significant digits.", { names: listed(f32) }) : "",
  ]
    .filter(Boolean)
    .join(" ");
}

/** The Merging table's heading over `n` recordings. */
export const mergingHeading = (n: number) => trN(n, "Merging {n} recording", "Merging {n} recordings", { n });

/** The Merging table's facts: each recording by its name, with one tick of its own, `timebase` its
 * ticks a second and `step` the ticks of it one tick of its finest source spans. */
export const mergingFacts = (inputs: readonly { readonly name: string; readonly timebase: Ratio; readonly step: Ratio }[]) =>
  tr("On one time axis, each at its own tick: {inputs}.", { inputs: inputs.map((i) => `${i.name}, ${formatSourceInterval(1, i.timebase, i.step)}`).join("; ") });

/** A recording's name in a merge: `name`, or `name (2)`, `name (3)` and on, the first that none of
 * the recordings already in it, named `names`, has. */
export function inputName(name: string, names: readonly string[]): string {
  let unique = name;
  for (let n = 2; names.includes(unique); n++) unique = `${name} (${n})`;
  return unique;
}

/** The merged recording's name, without .tickwave: the recordings' stems, joined by +. */
export const mergedName = (stems: readonly string[]) => stems.join("+");

/** The accessible names of a recording's alignment field, of what holds it where it is, `drift` how far
 * its clock is off, of its × and of the control that puts its rows away, on its head. */
export const alignLabel = (name: string) => tr("Align {name} by", { name });
export const holdLabel = (name: string, drift = "") => (drift ? tr("Hold {name} where it is, its clock {drift}", { name, drift }) : tr("Hold {name} where it is", { name }));
export const removeLabel = (name: string) => tr("Remove {name}", { name });
export const foldLabel = (name: string) => tr("{name}: its rows", { name });

/** Files that couldn't be added, `message` saying why. */
export const notAdded = (why: string) => tr("That can't be added: {why}", { why });

/** A capture to add, as its name has it, that its reader refused. */
export const unreadToAdd = (file: string, why: string) => tr("{file} couldn't be read: {why}", { file, why });

/** A capture to add whose conversion won't open. */
export const addedUnopened = (name: string, why: string) => tr("{name} was converted, but it won't open: {why}", { name, why });

/** Recordings that can't share a time axis. */
export const notMerged = (why: string) => tr("These recordings can't be merged: {why}", { why });

/** Save asked of a merge before its preview is shown. */
export const MERGE_NOT_READY = trMark("The merge isn't ready yet.");
