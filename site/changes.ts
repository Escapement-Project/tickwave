// What a step of the Open page's Undo changed, in words, and what of it to bring into sight. The words are
// those of testdata/view/undo.json. Apart from the page, so tests run it without the elements.

import type { ChannelShape, GroupClock } from "tickwave";
import type { Analysis } from "../web/src/annotations.ts";
import type { RowsStand, Sight } from "../web/src/elements/corner.ts";
import type { Met } from "../web/src/shape-rules.ts";
import { tr, trMark, trN } from "../web/src/tr.ts";
import type { Said } from "./steps.ts";

/** What can be done, as Undo names it; and what the view says of that where it took something away or put
 * rows together. */
const WORDS = {
  [trMark("note added")]: null,
  [trMark("note taken out")]: (names) => tr("Taken out: {names}", { names }),
  [trMark("note changed")]: null,
  [trMark("note moved")]: null,
  [trMark("decoder added")]: null,
  [trMark("decoder taken off")]: (names) => tr("Taken off: {names}", { names }),
  [trMark("decoder changed")]: null,
  [trMark("expected errors changed")]: null,
  [trMark("rows joined")]: (channel, onto) => tr("{channel} is in one row with {onto}", { channel, onto }),
  [trMark("rows taken apart")]: (channel) => tr("{channel} has a row of its own", { channel }),
  [trMark("persistence view taken away")]: (name) => tr("{name}: taken away", { name }),
  [trMark("persistence view changed")]: null,
  [trMark("changes discarded")]: null,
  [trMark("row hidden")]: (names) => tr("Hidden: {names}", { names }),
  [trMark("row brought back")]: null,
  [trMark("row kept at the top")]: null,
  [trMark("row let scroll")]: null,
  [trMark("row moved")]: null,
  [trMark("rows changed")]: null,
  [trMark("names and decoders taken")]: null,
  [trMark("channel renamed")]: null,
  [trMark("unit changed")]: null,
  [trMark("channel trimmed")]: (channel) => tr("Trimmed: {channel}", { channel }),
  [trMark("channels trimmed")]: (n) => trN(Number(n), "Trimmed: {n} channel", "Trimmed: {n} channels", { n }),
  [trMark("channel moved")]: null,
  [trMark("channel taken")]: null,
  [trMark("channel left out")]: null,
  [trMark("channel removed")]: (channel) => tr("Removed: {channel}", { channel }),
  [trMark("recording moved")]: null,
  [trMark("recording held")]: null,
  [trMark("recording let go")]: null,
  [trMark("recording stretched")]: null,
  [trMark("recording renamed")]: null,
  [trMark("title changed")]: null,
  [trMark("metadata changed")]: null,
  [trMark("way it's stored changed")]: null,
  [trMark("file changed")]: null,
} as const satisfies Record<string, ((...names: string[]) => string) | null>;

export type What = keyof typeof WORDS;
export const WHATS = Object.keys(WORDS) as What[];

/** `what` was done, to what goes by `names`. */
export function said(what: What, names: readonly string[] = [], back: Sight | null = null, forth: Sight | null = back): Said {
  const words: ((...names: readonly string[]) => string) | null = WORDS[what];
  return { says: what, away: names.length > 0 ? (words?.(...names) ?? null) : null, back, forth };
}

const alike = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** What became of a list: those that went, or the first that came or is another, or that their order is. */
type Became<T> = { readonly how: "went" | "came" | "changed" | "moved"; readonly was: T | null; readonly is: T | null; readonly went?: readonly T[] } | null;

function became<T extends { readonly id: string }>(was: readonly T[], is: readonly T[]): Became<T> {
  const [had, has] = [new Set(was.map((t) => t.id)), new Set(is.map((t) => t.id))];
  const [went, came] = [was.filter((t) => !has.has(t.id)), is.filter((t) => !had.has(t.id))];
  // One that goes by another id now is the one it was.
  if (went.length === 1 && came.length === 1 && was.indexOf(went[0]) === is.indexOf(came[0])) return { how: "changed", was: went[0], is: came[0] };
  if (went.length > 0) return { how: "went", was: went[0], is: null, went };
  if (came.length > 0) return { how: "came", was: null, is: came[0] };
  const k = was.findIndex((t, i) => t.id !== is[i].id);
  if (k >= 0) return { how: "moved", was: was[k], is: was[k] };
  const other = was.findIndex((t, i) => !alike(t, is[i]));
  return other < 0 ? null : { how: "changed", was: was[other], is: is[other] };
}

/** What a sidecar's file holds, as far as a step says. */
export interface Filed {
  readonly notes: readonly { readonly id: string; readonly label?: string }[];
  readonly tables: readonly Pick<Analysis, "id" | "label" | "decoder" | "version">[];
  /** The programs' notes that are out, each as it's called. */
  readonly gone: readonly { readonly id: string; readonly label?: string }[];
  readonly opens: { readonly expected: readonly string[]; readonly expected_kinds: readonly string[] };
}

/** It with its text. */
export interface FileStand extends Filed {
  readonly text: string;
}

/** What the file went through from `was` to `is`, `named` giving a decoder's name. */
export function fileSaid(was: Filed, is: Filed, named: (table: Filed["tables"][number]) => string): Said {
  const called = (of: readonly Filed["notes"][number][] = []) => [of.map((n) => n.label || n.id).join(", ")];
  const note = (n: { readonly id: string } | null): Sight | null => n && { note: n.id };
  const decoder = (t: { readonly id: string } | null): Sight | null => t && { decoder: t.id };
  const n = became(was.notes, is.notes);
  if (n?.how === "went") return said("note taken out", called(n.went), note(n.was), null);
  if (n) return said(n.how === "came" ? "note added" : n.how === "moved" ? "note moved" : "note changed", [], note(n.was), note(n.is));
  const out = became(is.gone, was.gone);
  if (out?.how === "went") return said("note taken out", called(out.went), note(out.was), null);
  const d = became(was.tables, is.tables);
  if (d?.how === "went") return said("decoder taken off", [(d.went ?? []).map(named).join(", ")], decoder(d.was), null);
  if (d) return said(d.how === "came" ? "decoder added" : "decoder changed", [], decoder(d.was), decoder(d.is));
  const expected = ({ opens }: Filed) => [opens.expected, opens.expected_kinds];
  return said(alike(expected(was), expected(is)) ? "file changed" : "expected errors changed");
}

/** The channel `from` was put in the row of `onto`, or without one was given a row of its own. */
export const shared = (from: string, onto: string | null): Said =>
  said(onto === null ? "rows taken apart" : "rows joined", onto === null ? [from] : [from, onto], { channel: from });

/** What of `a` isn't in `b`. */
const less = (a: readonly string[], b: readonly string[]) => a.filter((name) => !b.includes(name));

/** The one of `is` that alone is in another place than in `was`, or the first that is; null for none. */
function moved(was: readonly string[], is: readonly string[]): string | null {
  const [a, b] = [was.filter((n) => is.includes(n)), is.filter((n) => was.includes(n))];
  if (alike(a, b)) return null;
  return b.find((x) => alike(less(a, [x]), less(b, [x]))) ?? b.find((x, i) => a[i] !== x)!;
}

/** What the rows went through; null where they are as they were. */
export function rowsSaid(was: RowsStand, is: RowsStand, named: { channel(name: string): string; decoder(id: string): string }): Said | null {
  const wires = (names: readonly string[]) => names.map((name) => ({ name: named.channel(name), at: { channel: name } }));
  const runs = (ids: readonly string[]) => ids.map((id) => ({ name: named.decoder(id), at: { decoder: id } }));
  const place = moved(was.shown, is.shown);
  const ways = [
    ["row hidden", [...wires(less(is.hidden, was.hidden)), ...runs(less(is.decoders, was.decoders))]],
    ["row brought back", [...wires(less(was.hidden, is.hidden)), ...runs(less(was.decoders, is.decoders))]],
    ["row kept at the top", wires(less(is.kept, was.kept))],
    ["row let scroll", wires(less(was.kept, is.kept))],
    ["row moved", place === null ? [] : wires([place])],
  ] as const;
  const changed = ways.filter(([, of]) => of.length > 0);
  if (changed.length === 0) return null;
  const [[what, of]] = changed;
  if (changed.length > 1) return said("rows changed");
  return said(what, [of.map(({ name }) => name).join(", ")], of[0].at, what === "row hidden" ? null : of[0].at);
}

/** A persistence view as a step has it. */
export interface LaidStand {
  readonly name: string;
  /** Not one only opened, or as its file has it. */
  readonly changed: boolean;
  readonly view: { readonly table: { readonly id: string } };
}

/** What the persistence views went through; null where the reader only opened one, or nothing. */
export function laidSaid(was: readonly LaidStand[], is: readonly LaidStand[]): Said | null {
  const now = (v: LaidStand) => is.find((w) => w.view.table.id === v.view.table.id);
  const gone = was.find((v) => !now(v));
  if (gone) return said("persistence view taken away", [gone.name]);
  const other = was.some((v) => !alike(now(v)!.view.table, v.view.table)) || is.some((v) => v.changed && !was.some((w) => w.view.table.id === v.view.table.id));
  return other ? said("persistence view changed") : null;
}

/** What Save would make of a capture or a merge, as the reader has it. */
export interface SetupStand {
  /** In their order: whether each is taken, the name and the unit typed for it, and where its channel
   * lies, null for one that has no times. */
  readonly rows: readonly { readonly key: string; readonly take: boolean; readonly name: string; readonly unit: string; readonly shape: ChannelShape | null }[];
  readonly aligns: Readonly<Record<string, number>>;
  readonly clocks: Readonly<Record<string, GroupClock>>;
  /** By a recording's name, which of its edges lies on whose. */
  readonly mets: readonly (readonly [string, Met])[];
  /** The recording's name, its title, its metadata and how it's stored, as typed. */
  readonly as: string;
  readonly title: string;
  readonly meta: string;
  readonly stored: readonly string[];
  /** What a recording's setup hid, and what the page says of that. */
  readonly hides: readonly string[];
  readonly took: string;
}

type Take = SetupStand["rows"][number];

/** The end of channel `is` that keeps less than it did, on its own ticks; null where neither does. */
function trimmedAt(was: Take, is: Take): number | null {
  const [a, b] = [was.shape?.keep, is.shape?.keep];
  if (!b) return null;
  if (b.from > (a?.from ?? -Infinity)) return b.from;
  return b.to < (a?.to ?? Infinity) ? b.to : null;
}

/** What a capture's setup went through, `movedBy` how far a channel lies from its own ticks; null where
 * it is as it was. */
export function setupSaid(was: SetupStand, is: SetupStand, { channel, movedBy }: { channel(key: string): string; movedBy(key: string): number }): Said | null {
  const pairs = is.rows.flatMap((now) => {
    const before = was.rows.find((r) => r.key === now.key);
    return before ? [[before, now] as const] : [];
  });
  const other = (of: (r: Take) => unknown) => pairs.filter(([a, b]) => !alike(of(a), of(b)));
  const at = (key: string): Sight => ({ channel: key });
  const gone = was.rows.find((r) => !is.rows.some((now) => now.key === r.key));
  if (gone) return said("channel removed", [channel(gone.key)], at(gone.key), null);
  const names = other((r) => r.name);
  if (names.length > 0) return said("channel renamed", [], at(names[0][1].key));
  const units = other((r) => r.unit);
  if (units.length > 0) return said("unit changed", [], at(units[0][1].key));
  const trims = other((r) => r.shape?.keep ?? null);
  if (trims.length > 0) {
    const [[before, now]] = trims;
    const end = trimmedAt(before, now);
    const place = end === null ? at(now.key) : { channel: now.key, stretch: [end + movedBy(now.key), end + movedBy(now.key)] as const };
    if (trims.length > 1) return said("channels trimmed", end === null ? [] : [String(trims.length)], place);
    return said("channel trimmed", end === null ? [] : [channel(now.key)], place);
  }
  const offsets = other((r) => r.shape?.offset ?? 0);
  if (offsets.length > 0) return said("channel moved", [], at(offsets[0][1].key));
  const taken = other((r) => r.take);
  if (taken.length > 0) return said(taken[0][1].take ? "channel taken" : "channel left out", [], at(taken[0][1].key));
  const place = moved(was.rows.map((r) => r.key), is.rows.map((r) => r.key));
  if (place !== null) return said("row moved", [], at(place));
  return recordingSaid(was, is);
}

/** What the recording that Save makes went through as a whole. */
function recordingSaid(was: SetupStand, is: SetupStand): Said | null {
  const held = Object.keys({ ...was.clocks, ...is.clocks }).find((name) => !alike(was.clocks[name], is.clocks[name]));
  if (held !== undefined) return said(!was.clocks[held] ? "recording held" : !is.clocks[held] ? "recording let go" : "recording stretched");
  if (!alike(was.aligns, is.aligns)) return said("recording moved");
  if (was.as !== is.as) return said("recording renamed");
  if (was.title !== is.title) return said("title changed");
  if (was.meta !== is.meta) return said("metadata changed");
  return alike([was.stored, was.hides], [is.stored, is.hides]) ? null : said("way it's stored changed");
}
