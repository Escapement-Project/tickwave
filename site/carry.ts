// The notes made on a capture converted on the Open page, its decoders, and how its view stands,
// carried into the sidecar of the recording Save writes from it. Apart from the page, so tests run it
// without the elements.

import type { Analysis, DeclaredOverlay, DeclaredPersistence, StoredView } from "../web/src/annotations.ts";
import type { Fields } from "../web/src/convert/protocol.ts";
import { traceOf, type OverlayEdit } from "../web/src/one-row.ts";
import { movedWith } from "../web/src/shape-rules.ts";
import type { RecordingInfo } from "../web/src/source.ts";
import { tr, trN } from "../web/src/tr.ts";
import { timeText } from "./editor-fields.ts";

/** A hand-written note on the capture, with its ticks: those of the channel's own data where it is
 * on one channel, which carry its move; else the capture's. */
export interface Note {
  readonly fields: Fields;
  readonly start: number;
  readonly end: number | null;
  /** Null: every channel. */
  readonly channels: readonly string[] | null;
}

/** A capture channel as Save keeps it, all in the capture's ticks. */
export interface Kept {
  /** Its name in the saved recording. */
  readonly name: string;
  /** Its move: its offset and its group's alignment. */
  readonly moved: number;
  /** The part of its own data kept, before the move. */
  readonly from: number;
  readonly to: number;
}

/** A recording's ticks a second, its tick where its source's tick 0 lies, and the source's own time
 * there, in seconds, 0 where it states none. */
export interface Axis {
  readonly timebase: { readonly num: number; readonly den: number };
  readonly origin: number;
  readonly beginS: number;
}

export interface Saved {
  /** The capture's channels Save keeps, by their names in the capture. */
  readonly channels: ReadonlyMap<string, Kept>;
  /** The capture's axis, and the saved recording's with its length. */
  readonly from: Axis;
  readonly to: Axis & { readonly length: number };
}

export interface Carried {
  /** The notes for the saved recording's hand-written file, in their order. */
  readonly fields: Fields[];
  /** The decoders for its `[[decode]]` tables, reading the channels' new names, in their order. */
  readonly decode: Analysis[];
  /** Notes carried that lie outside what Save keeps of their channels. */
  readonly outside: number;
  /** Left out: notes wholly outside the saved recording, which its sidecar's check refuses; notes
   * on channels Save leaves out; names of decoded items that aren't there; and decoders reading a
   * channel Save leaves out, or a decoder left out. */
  readonly past: number;
  readonly unkept: number;
  readonly aliases: number;
  readonly decoders: number;
}

/** A recording's own axis. */
export const axisOf = ({ timebase, sources, length }: Pick<RecordingInfo, "timebase" | "sources" | "length">): Saved["to"] =>
  ({ timebase, origin: sources?.[0]?.origin ?? 0, beginS: sources?.[0]?.begin_s ?? 0, length });

/** Ticks `t` of timebase `from` as ticks of timebase `to`, exactly, rounded to the nearest with
 * halves away from zero. */
export function rescale(t: number, from: Axis["timebase"], to: Axis["timebase"]): number {
  if (from.num === to.num && from.den === to.den) return t;
  const n = BigInt(t) * BigInt(to.num) * BigInt(from.den);
  const d = BigInt(to.den) * BigInt(from.num);
  const neg = n < 0n;
  const q = (2n * (neg ? -n : n) + d) / (2n * d);
  return Number(neg ? -q : q);
}

/** Where a tick of `from` lies on `to`: at the same source time, at `to`'s rate. */
function ticker(from: Axis, to: Axis): (t: number) => number {
  // How many ticks after `to`'s source tick 0 `from`'s lies: Save starts a Saleae export later
  // without the channel that began first.
  const later = ((from.beginS - to.beginS) * to.timebase.num) / to.timebase.den;
  const shift = Math.sign(later) * Math.round(Math.abs(later));
  return (t) => rescale(t - from.origin, from.timebase, to.timebase) + shift + to.origin;
}

/** The window from `start` to `end` on the axis `from` as it lies on the recording `to`: what of it
 * the recording holds, or null where that is all of it or nothing. */
export function windowIn([start, end]: readonly [number, number], from: Axis, to: Saved["to"]): [number, number] | null {
  const tick = ticker(from, to);
  const [a, b] = [Math.max(tick(start), 0), Math.min(tick(end), to.length)];
  return a >= b || (a === 0 && b === to.length) ? null : [a, b];
}

/** How a view stands: the channels it shows, in its rows' order, by their names in the recording Save
 * writes, and its window on the axis `from`, null for all of it. */
export interface Standing {
  readonly shown: readonly string[];
  /** The decoders hidden, by their ids. */
  readonly hidden: readonly string[];
  readonly window: readonly [number, number] | null;
  readonly from: Axis;
}

/** How a recording opens, as its sidecar's `[view]` table stores it: `channels` empty for every one. */
export interface Opening {
  channels: string[];
  start?: string | number;
  end?: string | number;
  /** Where it isn't given, as the table has it. */
  hidden_decoders?: string[];
}

const alike = (a: readonly unknown[] | null, b: readonly unknown[] | null) => JSON.stringify(a) === JSON.stringify(b);

/** `now` as a recording `to` of the channels it `holds` stores it: no channels for every one in its
 * order, and no window for all of it. */
function storing(now: Standing, to: Saved["to"], holds: readonly string[]): { channels: string[]; window: [number, number] | null } {
  const channels = now.shown.filter((c) => holds.includes(c));
  return { channels: alike(channels, holds) ? [] : channels, window: now.window && windowIn(now.window, now.from, to) };
}

const viewOf = (channels: string[], on: readonly [number, number] | null, { timebase }: Axis): Opening => ({ channels, ...(on && { start: timeText(on[0], timebase), end: timeText(on[1], timebase) }) });

/** What Save says of how a recording of the channels it `holds` opens, with so many `decoders` hidden,
 * `ordered` where its rows' order is what's kept; null where it opens as any other. */
function opensText(channels: readonly string[], window: boolean, holds: readonly string[], decoders: number, ordered = false): string | null {
  const left = channels.length === 0 ? 0 : holds.length - channels.length;
  const counted = [left > 0 && trN(left, "{n} channel", "{n} channels", { n: left }), decoders > 0 && trN(decoders, "{n} decoder", "{n} decoders", { n: decoders })].filter((s): s is string => s !== false);
  if (counted.length > 0) {
    const hidden = counted.length > 1 ? tr("{first} and {second}", { first: counted[0], second: counted[1] }) : counted[0];
    if (window) return ordered ? tr("It opens on the window shown, with {hidden} hidden, with the rows in this order.", { hidden }) : tr("It opens on the window shown, with {hidden} hidden.", { hidden });
    return ordered ? tr("It opens with {hidden} hidden, with the rows in this order.", { hidden }) : tr("It opens with {hidden} hidden.", { hidden });
  }
  if (window) return ordered ? tr("It opens on the window shown, with the rows in this order.") : tr("It opens on the window shown.");
  return ordered ? tr("It opens with the rows in this order.") : null;
}

/**
 * How the recording `to` just written, of the channels it `holds`, opens as a view stood; and what
 * Save says of that. Null both where it opens so with nothing stored. Its channels are in an order of
 * their own, which isn't stored where all of them show.
 */
export function opening(now: Standing, to: Saved["to"], holds: readonly string[]): { view: Opening | null; said: string | null } {
  const { channels, window } = storing(now, to, holds);
  const some = channels.length === holds.length ? [] : channels;
  const said = opensText(some, window !== null, holds, now.hidden.length);
  return { view: said === null ? null : { ...viewOf(some, window, to), ...(now.hidden.length > 0 && { hidden_decoders: [...now.hidden] }) }, said };
}

/** How the recording `to`, of the channels it `holds`, opens as a view stands now, in place of how
 * its sidecar has it open, `stored`; and what Save says of that. Null where it opens so already. */
export function keptIn(stored: StoredView | null, now: Standing, to: Saved["to"], holds: readonly string[]): { view: Opening; said: string } | null {
  const hid = stored?.hidden_decoders ?? [];
  const was = storing({ shown: stored?.channels ?? holds, window: [stored?.start ?? 0, stored?.end ?? to.length], from: to, hidden: hid }, to, holds);
  const { channels, window } = storing(now, to, holds);
  const hides = !alike([...now.hidden].sort(), [...hid].sort());
  if (alike(channels, was.channels) && alike(window, was.window) && !hides) return null;
  const said = opensText(channels, window !== null, holds, now.hidden.length, channels.length === holds.length);
  return { view: { ...viewOf(channels, window, to), ...(hides && { hidden_decoders: [...now.hidden] }) }, said: said ?? tr("It opens on all of it.") };
}

/**
 * `notes` and `tables` as the saved recording's sidecar holds them. A note moves with its channels
 * where those kept all move alike, and else keeps its time. Its channels take their new names, a
 * measure on a channel left out goes, and a span reaching past either end of the recording ends
 * there. A decoder stays while every channel it reads is kept and every decoder it reads stays.
 */
export function carry(notes: readonly Note[], tables: readonly Analysis[], saved: Saved): Carried {
  const { from, to } = saved;
  const ticks = (d: number) => rescale(d, from.timebase, to.timebase);
  const tick = ticker(from, to);
  const fields: Fields[] = [];
  const decode = decoders(tables, (c) => saved.channels.get(c)?.name);
  const moves = new Map([...saved.channels].map(([c, k]) => [c, k.moved]));
  let [outside, past, unkept, aliases] = [0, 0, 0, 0];
  for (const n of notes) {
    // A conversion's items are cited by other ticks than the capture's.
    if (n.fields.ref !== undefined) {
      aliases++;
      continue;
    }
    const on = n.channels === null || n.channels.length === 0 ? null : n.channels;
    const kept = on && on.flatMap((c) => saved.channels.get(c) ?? []);
    if (kept && kept.length === 0) {
      unkept++;
      continue;
    }
    const moved = ticks(movedWith(on ?? [], n.fields.measure?.channel, moves));
    const at = (t: number) => tick(t) + moved;
    let start = at(n.start);
    let end = n.end === null ? null : at(n.end);
    if (end === null ? start < 0 || start >= to.length : end <= 0 || start >= to.length) {
      past++;
      continue;
    }
    start = Math.max(start, 0);
    if (end !== null) end = Math.min(end, to.length);
    const last = end ?? start + 1;
    const spans = (kept ?? [...saved.channels.values()]).map((k) => [tick(k.from) + ticks(k.moved), tick(k.to) + ticks(k.moved)]);
    if (!spans.some(([a, b]) => start < b && last > a)) outside++;
    const out: Fields = { id: n.fields.id, start: timeText(start, to.timebase) };
    if (end !== null) out.end = timeText(end, to.timebase);
    if (kept) out.channels = kept.map((k) => k.name);
    for (const k of ["label", "kind", "text", "paint"] as const) if (n.fields[k] !== undefined) out[k] = n.fields[k];
    if (n.fields.values !== undefined) out.values = n.fields.values;
    const measured = n.fields.measure && saved.channels.get(n.fields.measure.channel);
    if (n.fields.measure && measured) out.measure = { channel: measured.name, what: n.fields.measure.what };
    fields.push(out);
  }
  return { fields, decode, outside, past, unkept, aliases, decoders: tables.length - decode.length };
}

/** Of `tables`, those whose every channel has a name by `named`, reading it by that, and whose every
 * decoder stays. */
export function decoders(tables: readonly Analysis[], named: (channel: string) => string | undefined): Analysis[] {
  // Until nothing more goes: a decoder reading one that went goes too, wherever it is listed.
  let staying = new Set(tables.map((t) => t.id));
  for (let changed = true; changed; ) {
    const next = new Set(
      tables
        .filter((t) => staying.has(t.id) && Object.values(t.inputs).every((i) => (typeof i === "string" ? named(i) !== undefined : staying.has(i.analysis))))
        .map((t) => t.id),
    );
    changed = next.size !== staying.size;
    staying = next;
  }
  return tables
    .filter((t) => staying.has(t.id))
    .map((t) => ({ ...t, inputs: Object.fromEntries(Object.entries(t.inputs).map(([port, i]) => [port, typeof i === "string" ? named(i)! : i])) }));
}

/** The persistence view `table` on the saved recording's axis. The part of the capture it looks at is
 * what of that the recording holds, or all of it where that's nothing. */
export function laidOver(table: DeclaredPersistence, from: Axis, to: Saved["to"]): DeclaredPersistence {
  const [before, after] = table.around.map((t) => rescale(t, from.timebase, to.timebase));
  const { span } = table;
  const part = span?.by === "ticks" ? windowIn([span.start, span.end], from, to) : null;
  return {
    ...table,
    around: [Math.min(before, 0), Math.max(after, 1)],
    span: span?.by === "ticks" ? part && { by: "ticks", start: part[0], end: part[1] } : span,
  };
}

/** What Save says of `kept` persistence views it carried, and `leftOut` it couldn't. */
export function laidText(kept: number, leftOut: number): string {
  const left = leftOut > 0 && trN(leftOut, "Left out: {n} persistence view of what isn't kept.", "Left out: {n} persistence views of what isn't kept.", { n: leftOut });
  return [kept > 0 && tr("It keeps your persistence views."), left].filter(Boolean).join(" ");
}

/** The tables that have the channels of `overlays` share a row on the saved recording, by the names
 * `named` gives them. One with fewer than two of its channels there goes. */
export function carriedRows(overlays: readonly DeclaredOverlay[], named: (channel: string) => string | undefined): OverlayEdit[] {
  return overlays.flatMap(({ label, scale, traces }) => {
    const kept = traces.flatMap((t) => {
      const channel = named(t.channel);
      return channel === undefined ? [] : [{ ...traceOf(t), channel }];
    });
    return kept.length < 2 ? [] : [{ of: null, fields: { ...(label !== null && { label }), scale, traces: kept } }];
  });
}

/** What Save says of the notes and decoders it carried into the recording, or null where there were
 * none. */
export function carriedText(c: Carried): string | null {
  const notes = (n: number) => trN(n, "{n} note", "{n} notes", { n });
  const decoded = (n: number) => trN(n, "{n} decoder", "{n} decoders", { n });
  const held = [c.fields.length > 0 ? notes(c.fields.length) : null, c.decode.length > 0 ? decoded(c.decode.length) : null].filter((s): s is string => s !== null);
  const said: string[] = [];
  if (held.length > 0) {
    const all = held.length > 1 ? tr("{first} and {second}", { first: held[0], second: held[1] }) : held[0];
    said.push(
      c.outside > 0
        ? trN(c.outside, "The recording holds {held} from the capture, {n} outside what was kept.", { held: all, n: c.outside })
        : tr("The recording holds {held} from the capture.", { held: all }),
    );
  }
  const left = [
    c.past > 0 ? trN(c.past, "{n} note outside the recording", "{n} notes outside the recording", { n: c.past }) : null,
    c.unkept > 0 ? trN(c.unkept, "{n} note on channels not kept", "{n} notes on channels not kept", { n: c.unkept }) : null,
    c.aliases > 0 ? trN(c.aliases, "{n} note naming a decoded item", "{n} notes naming a decoded item", { n: c.aliases }) : null,
    c.decoders > 0 ? trN(c.decoders, "{n} decoder on channels not kept", "{n} decoders on channels not kept", { n: c.decoders }) : null,
  ].filter((s): s is string => s !== null);
  if (left.length > 0) said.push(tr("Left out: {what}.", { what: left.join(", ") }));
  return said.length > 0 ? said.join(" ") : null;
}
