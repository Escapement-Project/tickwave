// The notes made on a capture converted on the Open page, and its decoders, carried into the
// sidecar of the recording Save writes from it. Apart from the page, so tests run it without the
// elements.

import type { Analysis } from "../web/src/annotations.ts";
import type { Fields } from "../web/src/convert/protocol.ts";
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
   * on channels Save leaves out; names of decoded items, whose citations name the capture's ticks;
   * and decoders reading a channel Save leaves out, or a decoder left out. */
  readonly past: number;
  readonly unkept: number;
  readonly aliases: number;
  readonly decoders: number;
}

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

/**
 * `notes` and `tables` as the saved recording's sidecar holds them. A note on one channel moves
 * with it, and one on no channel or several keeps its time. Its channels take their new names, a
 * measure on a channel left out goes, and a span reaching past either end of the recording ends
 * there. A decoder stays while every channel it reads is kept and every decoder it reads stays.
 */
export function carry(notes: readonly Note[], tables: readonly Analysis[], saved: Saved): Carried {
  const { from, to } = saved;
  const ticks = (d: number) => rescale(d, from.timebase, to.timebase);
  // How many ticks after the saved recording's source tick 0 the capture's lies: Save starts a
  // Saleae export later without the channel that began first.
  const later = ((from.beginS - to.beginS) * to.timebase.num) / to.timebase.den;
  const shift = Math.sign(later) * Math.round(Math.abs(later));
  // The same source time: the capture's tick less its origin, at the saved recording's rate.
  const tick = (t: number) => ticks(t - from.origin) + shift + to.origin;
  const fields: Fields[] = [];
  let [outside, past, unkept, aliases] = [0, 0, 0, 0];
  for (const n of notes) {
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
    const own = on?.length === 1 ? kept![0] : null;
    const at = (t: number) => tick(t) + (own ? ticks(own.moved) : 0);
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
    const measured = n.fields.measure && saved.channels.get(n.fields.measure.channel);
    if (n.fields.measure && measured) out.measure = { channel: measured.name, what: n.fields.measure.what };
    fields.push(out);
  }
  // Until nothing more goes: a decoder reading one that went goes too, wherever it is listed.
  let staying = new Set(tables.map((t) => t.id));
  for (let changed = true; changed; ) {
    const next = new Set(
      tables
        .filter((t) => staying.has(t.id) && Object.values(t.inputs).every((i) => (typeof i === "string" ? saved.channels.has(i) : staying.has(i.analysis))))
        .map((t) => t.id),
    );
    changed = next.size !== staying.size;
    staying = next;
  }
  const decode = tables
    .filter((t) => staying.has(t.id))
    .map((t) => ({ ...t, inputs: Object.fromEntries(Object.entries(t.inputs).map(([port, i]) => [port, typeof i === "string" ? saved.channels.get(i)!.name : i])) }));
  return { fields, decode, outside, past, unkept, aliases, decoders: tables.length - decode.length };
}

/** What Save says of the notes and decoders it carried, or null where there were none: into a new
 * sidecar, or for Save with its sidecar, `bundled`, into the sidecar it saved in the recording. */
export function carriedText(c: Carried, bundled = false): string | null {
  const count = (k: number, one: string) => `${k} ${one}${k === 1 ? "" : "s"}`;
  const held = [c.fields.length > 0 ? count(c.fields.length, "note") : null, c.decode.length > 0 ? count(c.decode.length, "decoder") : null].filter((s): s is string => s !== null);
  const said: string[] = [];
  const sidecar = bundled ? "The sidecar saved in the recording" : "The new sidecar";
  if (held.length > 0) said.push(`${sidecar} holds ${held.join(" and ")} from the capture${c.outside > 0 ? `, ${c.outside} outside what was kept` : ""}.`);
  const left = [
    c.past > 0 ? `${count(c.past, "note")} outside the recording` : null,
    c.unkept > 0 ? `${count(c.unkept, "note")} on channels not kept` : null,
    c.aliases > 0 ? `${count(c.aliases, "note")} naming a decoded item` : null,
    c.decoders > 0 ? `${count(c.decoders, "decoder")} on channels not kept` : null,
  ].filter((s): s is string => s !== null);
  if (left.length > 0) said.push(`Left out: ${left.join(", ")}.`);
  return said.length > 0 ? said.join(" ") : null;
}
