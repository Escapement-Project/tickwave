// Annotations as the elements draw them: resolved, with times in ticks and full ids, in sidecar
// order (ANNOTATIONS.md). A `.tickwave` recording's sidecar is resolved by the Rust core
// (`Recording.resolveAnnotations`); `resolveRaw` does the same for the dev page's JSON fixtures.

import type { Colour, Role } from "./roles.ts";
import type { Channel, Ratio } from "./source.ts";
import { parseTime, toTicks } from "./time.ts";

/** The view a sidecar stores (ANNOTATIONS.md, "The stored view"): what a view shows where the page
 * says nothing, and the trace's colour under the page's. Times in ticks. */
export interface StoredView {
  readonly channels: readonly string[] | null;
  readonly start: number | null;
  readonly end: number | null;
  readonly colour: Colour | null;
  /** The errors that are no news here, each by what it says, and the kinds of which every one is
   * none, each an analysis's id and the kind's name. None where a reader doesn't give them. */
  readonly expected?: readonly string[];
  readonly expected_kinds?: readonly (readonly [string, string])[];
  /** The decoders without a row, by their ids. None where a reader doesn't give them. */
  readonly hidden_decoders?: readonly string[];
}

/** An overlay a sidecar declares (ANNOTATIONS.md, "Overlays"): its traces' channels by name, as
 * the Rust reader gives them, those that hold to the rules. */
export interface DeclaredOverlay {
  readonly label: string | null;
  readonly scale: "shared" | "own";
  readonly traces: readonly {
    readonly channel: string;
    readonly series: string | null;
    readonly colour: Colour | null;
    /** (dash, gap) pairs in line widths. */
    readonly dash: readonly number[] | null;
  }[];
}

/** A persistence view's anchor as the Rust reader gives it (ANNOTATIONS.md, "Persistence"). */
export type PersistenceAnchor =
  | { readonly by: "edge"; readonly channel: string; readonly edge: "rise" | "fall" | "either" }
  | { readonly by: "decoded"; readonly analysis: string; readonly kind: string }
  | { readonly by: "kind"; readonly kind: string };

/** A persistence view a sidecar declares (ANNOTATIONS.md, "Persistence"): its channels by name, as
 * the Rust reader gives it, one that holds to the rules. Times in ticks: `around` from the
 * occurrence, `span` on the recording's axis. */
export interface DeclaredPersistence {
  readonly id: string;
  readonly label: string | null;
  readonly anchor: PersistenceAnchor;
  readonly around: readonly [number, number];
  readonly span: { readonly by: "ticks"; readonly start: number; readonly end: number } | { readonly by: "annotation"; readonly id: string } | null;
  readonly paint: { readonly channel: string; readonly role: string } | null;
  readonly scale: "shared" | "own" | null;
  readonly traces: readonly {
    readonly channel: string;
    readonly series: string | null;
    readonly colour: Colour | null;
    /** (dash, gap) pairs in line widths. */
    readonly dash: readonly number[] | null;
    /** Its own anchor, in place of the table's. */
    readonly anchor: PersistenceAnchor | null;
  }[];
}

/** What a sidecar declares beside its annotations. */
export interface Declared {
  readonly roles: readonly Role[];
  readonly view: StoredView | null;
  readonly overlays: readonly DeclaredOverlay[];
  /** The persistence views that hold to the rules, in file order, and what each is taken at in
   * words, a channel's name in them as U+FFFC: "every rise of SCL", and one and several of those. */
  readonly persistences: readonly DeclaredPersistence[];
  readonly called: readonly Called[];
}

export type Called = readonly [every: string, one: string, several: string];

export const NONE_DECLARED: Declared = { roles: [], view: null, overlays: [], persistences: [], called: [] };

/** A sidecar's annotations as a reader resolves them, and what it declares. */
export interface Sidecar extends Declared {
  readonly annotations: Annotation[];
  /** The names its hand-written file includes, in its order, where a reader gives them, but for a
   * file that isn't there. */
  readonly files?: readonly string[];
  /** What breaks a rule, each left out and named, where a reader gives them. */
  readonly problems?: readonly string[];
  /** What a sidecar of a later minor version holds that this reader leaves out (ANNOTATIONS.md,
   * "Versions"): not problems, since the rest reads as the file means it. */
  readonly notes?: readonly string[];
  /** The analyses its `[[decode]]` tables give, where a reader gives them. */
  readonly analyses?: readonly Analysis[];
  /** Its aliases of decoded items, which wait for a decode, where a reader gives them. */
  readonly pending?: readonly Waiting[];
  /** Its generators' names, which no analysis takes, where a reader gives them. */
  readonly generators?: readonly string[];
}

/** An analysis a sidecar runs over its recording, as its `[[decode]]` table gives it
 * (ANNOTATIONS.md, "Decoding"). */
export interface Analysis {
  readonly id: string;
  readonly decoder: string;
  /** The decoder's major version. */
  readonly version: number;
  /** The name its track shows; null for the decoder's. */
  readonly label: string | null;
  /** What each input reads, by the decoder's name for it: a channel's name, or another analysis. */
  readonly inputs: Readonly<Record<string, string | { readonly analysis: string }>>;
  /** The decoder's settings by name, as the file gives them: the decoder checks them. */
  readonly settings: Readonly<Record<string, unknown>>;
}

/** A hand-written alias of a decoded item, which needs a decode to resolve (ANNOTATIONS.md,
 * "Decoded items"): its own fields, and the item's citation as `ref`. */
export interface PendingAlias {
  readonly id: string;
  readonly ref: string;
  readonly label: string | null;
  readonly kind: string | null;
  readonly text: string | null;
  readonly paint: string | null;
  readonly values: Readonly<Record<string, string>> | null;
}

/** Whether `id` cites a decoded item directly, `<analysis>/<kind>/<anchor>`: three segments, the
 * first one of `analyses`, as a `ref`'s first names the analysis (ANNOTATIONS.md, "Decoded
 * items"). The decode checks the rest of its shape. */
export function citesItem(id: string, analyses: readonly Pick<Analysis, "id">[]): boolean {
  const parts = id.split("/");
  return parts.length === 3 && analyses.some((a) => a.id === parts[0]);
}

/** A decoded item cited directly, as an alias with no fields of its own: it resolves as an alias
 * does, to its item's span, label, measure and values. */
export function citationAlias(citation: string): PendingAlias {
  return { id: citation, ref: citation, label: null, kind: null, text: null, paint: null, values: null };
}

/** A pending alias and its place: the index it takes among the annotations it came with once it
 * is resolved, those before it put in first. */
export interface Waiting {
  readonly place: number;
  readonly alias: PendingAlias;
}

/** What a measure reads from a channel's edges in a span (ANNOTATIONS.md, "Measures"). */
export type MeasureKind = "rate" | "period" | "duration";

const MEASURE_KINDS: readonly string[] = ["rate", "period", "duration"] satisfies MeasureKind[];

export interface Measure {
  readonly channel: string;
  readonly what: MeasureKind;
}

/** An annotation with the sidecar's fields, as a generator or a hand-written file states it. */
export interface RawAnnotation {
  readonly id: string;
  readonly start?: number | string;
  readonly end?: number | string;
  readonly channels?: readonly string[];
  readonly label?: string;
  readonly kind?: string;
  readonly text?: string;
  readonly measure?: Measure;
  readonly paint?: string;
  readonly values?: Readonly<Record<string, string>>;
  readonly ref?: string;
  /** The generator that wrote it. Absent on a hand-written annotation. */
  readonly source?: string;
}

export interface Annotation {
  /** "<source>/<id>" for a generated annotation; a hand-written id has no "/". */
  readonly id: string;
  /** The generator's name; null for a hand-written annotation. */
  readonly source: string | null;
  readonly start: number;
  /** Null for a point. Exclusive. */
  readonly end: number | null;
  /** Null: every channel. */
  readonly channels: readonly string[] | null;
  /** In a merge's preview, the channels of its recording, by which it goes, where that is on none. */
  readonly of?: readonly string[];
  readonly label: string | null;
  readonly kind: string | null;
  /** Longer text, for an inset's caption. */
  readonly text: string | null;
  readonly measure: Measure | null;
  readonly paint: string | null;
  /** Figures the annotation states, by name: each a decimal and a unit, as "37.5 MHz". */
  readonly values: Readonly<Record<string, string>> | null;
  /** The generated annotation this hand-written one names, where the resolver says. */
  readonly ref: string | null;
}

export interface Resolved {
  /** In sidecar order: the hand-written file's, then each included file's. The order carries meaning. */
  readonly list: readonly Annotation[];
  /** The same, by start, then longer first. */
  readonly byTime: readonly Annotation[];
  readonly byId: ReadonlyMap<string, Annotation>;
  /** Generated annotations a hand-written one stands in for; drawn once, as the hand-written one. */
  readonly named: ReadonlySet<string>;
  readonly errors: readonly string[];
  /** What a sidecar of a later minor version holds that this reader leaves out (ANNOTATIONS.md,
   * "Versions"): not problems, since the rest reads as the file means it. */
  readonly notes: readonly string[];
  /** A bundled sidecar read a range at a time, with some of its annotations still to read: a
   * hand-written `ref`, and the bundle's own problems, wait for every one. */
  readonly partial: boolean;
  /** The roles the sidecar declares, in order, the stored view, the overlays and the persistence
   * views: a bundle's whole before any of its parts is read. */
  readonly declared: Declared;
  /** Its `[[decode]]` tables and its aliases of decoded items: a bundle's whole before any of its
   * parts is read. */
  readonly decode: Decode;
  /** Those left out of `list` for a channel they name that this version can't read: a reader who
   * writes notes can still change one. */
  readonly unread?: readonly Annotation[];
}

/** A sidecar's `[[decode]]` tables, its aliases of decoded items that wait for a decode, and its
 * generators' names, which an analysis a reader adds doesn't take. */
export interface Decode {
  readonly analyses: readonly Analysis[];
  readonly pending: readonly Waiting[];
  readonly generators: readonly string[];
}

export const NO_DECODE: Decode = { analyses: [], pending: [], generators: [] };

/** `list` without the annotations that name one of `channels` this version can't read, in
 * `channels` or a measure, each named in `errors` (FORMAT.md, "Unavailable channels"). */
export function readable(list: Annotation[], channels: readonly Channel[], errors: string[]): Annotation[] {
  const unread = new Set(channels.filter((c) => c.kind === "unavailable").map((c) => c.name));
  if (unread.size === 0) return list;
  return list.filter((a) => {
    const named = [...(a.channels ?? []), ...(a.measure ? [a.measure.channel] : [])].find((n) => unread.has(n));
    if (named === undefined) return true;
    errors.push(`${a.id}: names channel ${JSON.stringify(named)}, which this version can't read`);
    return false;
  });
}

/** `pending` placed among `kept`, the annotations of `list` that `readable` keeps: each alias moves
 * up one for each annotation left out before it, so the aliases keep their sidecar order. */
export function placedAmong(pending: readonly Waiting[], list: readonly Annotation[], kept: readonly Annotation[]): readonly Waiting[] {
  if (kept.length === list.length) return pending;
  const stays = new Set(kept);
  // How many of `list`'s first i annotations are left out.
  const gone = [0];
  for (const a of list) gone.push(gone[gone.length - 1] + (stays.has(a) ? 0 : 1));
  // A place counts the annotations before the alias and the aliases placed before it.
  const order = [...pending.keys()].sort((x, y) => pending[x].place - pending[y].place);
  const out = [...pending];
  order.forEach((j, before) => {
    const w = pending[j];
    out[j] = { ...w, place: w.place - gone[Math.min(w.place - before, list.length)] };
  });
  return out;
}

/** Whether the notes of `source` are an agent's, which it writes once, as `tickwave annotations add`
 * has it: any other generator writes its own again each time it runs. */
export function isAgents(source: string | null): boolean {
  return source !== null && /^agent(-|$)/.test(source);
}

/** How many of `r` agents wrote, and whether there can be more, not read yet. */
export function agentsIn(r: Resolved): { readonly count: number; readonly more: boolean } {
  return { count: r.list.filter((a) => isAgents(a.source)).length, more: r.partial && r.decode.generators.some(isAgents) };
}

/** `r` without the annotations whose ids `gone` has. */
export function without(r: Resolved, gone: ReadonlySet<string>): Resolved {
  if (gone.size === 0) return r;
  const stays = (a: Annotation) => !gone.has(a.id);
  const list = r.list.filter(stays);
  const decode = { ...r.decode, pending: placedAmong(r.decode.pending, r.list, list) };
  return { ...indexAnnotations(list, r.errors, r.partial, r.declared, r.notes, decode), unread: r.unread?.filter(stays) };
}

/** Indexes a resolved list. An alias's `ref` names the generated annotation it stands in for. */
export function indexAnnotations(
  list: readonly Annotation[],
  errors: readonly string[] = [],
  partial = false,
  declared: Declared = NONE_DECLARED,
  notes: readonly string[] = [],
  decode: Decode = NO_DECODE,
): Resolved {
  const byId = new Map<string, Annotation>();
  for (const a of list) if (!byId.has(a.id)) byId.set(a.id, a);
  const named = new Set<string>();
  for (const a of list) if (a.ref !== null) named.add(a.ref);
  return { list, byTime: [...list].sort(byTime), byId, named, errors, notes, partial, declared, decode };
}

/** The lane's order: by start, the longer first, a point as long as nothing. Sorting with it is
 * stable, so annotations that tie keep sidecar order. */
export function byTime(a: Annotation, b: Annotation): number {
  return a.start - b.start || (b.end ?? b.start) - (a.end ?? a.start);
}

/** What the Rust resolver says a sidecar declares, as the page holds it. */
export function declaredFromCore(
  roles: readonly Role[] | undefined,
  view: StoredView | null | undefined,
  overlays: readonly DeclaredOverlay[] | undefined,
  persistences: readonly DeclaredPersistence[] | undefined,
  called: readonly Called[] | undefined,
): Declared {
  return { roles: roles ?? [], view: view ?? null, overlays: overlays ?? [], persistences: persistences ?? [], called: called ?? [] };
}

/** One annotation as the Rust resolver serialises it. */
export interface CoreAnnotation {
  id: string;
  source: string | null;
  start: number;
  end: number | null;
  channels: string[];
  label: string | null;
  kind: string | null;
  text: string | null;
  paint: string | null;
  measure: Measure | null;
  values: Record<string, string> | null;
  ref?: string | null;
}

export function fromCore(a: CoreAnnotation): Annotation {
  return {
    id: a.id,
    source: a.source,
    start: a.start,
    end: a.end,
    channels: a.channels.length > 0 ? a.channels : null,
    label: a.label,
    kind: a.kind,
    text: a.text,
    measure: a.measure,
    paint: a.paint,
    values: a.values,
    ref: a.ref ?? null,
  };
}

function time(v: number | string | undefined, timebase: Ratio): number | null | undefined {
  if (v === undefined) return undefined;
  if (typeof v === "number") return Number.isSafeInteger(v) ? v : null;
  const spec = parseTime(v);
  return spec ? toTicks(spec, timebase) : null;
}

/**
 * Resolves raw annotations: times to ticks, generated ids to full ids, `ref` followed. The result
 * keeps the input's order, as the Rust resolver keeps sidecar order.
 */
export function resolveRaw(raw: readonly RawAnnotation[], timebase: Ratio): Resolved {
  const errors: string[] = [];
  const seen = new Set<string>();
  const generated = new Map<string, Annotation>();
  const base = (r: RawAnnotation, id: string, source: string | null): Annotation | null => {
    const start = time(r.start, timebase);
    const end = time(r.end, timebase);
    if (start === null || start === undefined || end === null) {
      errors.push(`annotation ${id} has no readable start or end`);
      return null;
    }
    if (end !== undefined && end < start) {
      errors.push(`annotation ${id} ends before it starts`);
      return null;
    }
    // A fixture is JSON, so its measure is only as typed as the file.
    if (r.measure && !MEASURE_KINDS.includes(r.measure.what)) {
      errors.push(`annotation ${id} measures ${JSON.stringify(r.measure.what)}, not rate, period or duration`);
      return null;
    }
    return {
      id,
      source,
      start,
      end: end ?? null,
      channels: r.channels ?? null,
      label: r.label ?? null,
      kind: r.kind ?? null,
      text: r.text ?? null,
      measure: r.measure ?? null,
      paint: r.paint ?? null,
      values: r.values ?? null,
      ref: null,
    };
  };
  // Generated annotations first, so a hand-written ref can find its target wherever it sits.
  for (const r of raw) {
    if (r.source === undefined) continue;
    const a = base(r, `${r.source}/${r.id}`, r.source);
    if (a && !generated.has(a.id)) generated.set(a.id, a);
  }
  const list: Annotation[] = [];
  for (const r of raw) {
    let a: Annotation | null = null;
    if (r.source !== undefined) a = generated.get(`${r.source}/${r.id}`) ?? null;
    else if (r.id.includes("/")) errors.push(`hand-written annotation ${r.id} has a "/" in its id`);
    else if (r.ref === undefined) a = base(r, r.id, null);
    else {
      const target = generated.get(r.ref);
      if (!target) errors.push(`annotation ${r.id} refers to ${r.ref}, which is not a generated annotation`);
      else
        a = {
          ...target,
          id: r.id,
          source: null,
          label: r.label ?? target.label,
          kind: r.kind ?? target.kind,
          text: r.text ?? target.text,
          measure: r.measure ?? target.measure,
          paint: r.paint ?? target.paint,
          values: r.values ?? target.values,
          ref: target.id,
        };
    }
    if (!a) continue;
    if (seen.has(a.id)) {
      errors.push(`annotation ${a.id} repeats`);
      continue;
    }
    seen.add(a.id);
    list.push(a);
  }
  return indexAnnotations(list, errors);
}

/**
 * The annotations a lane draws, in time order: those with a label, or neither a label nor a paint
 * role, on one of `channels`, other than generated ones an alias stands in for; only `only`'s
 * when given.
 */
export function laneAnnotations(r: Resolved, channels: ReadonlySet<string>, only: ReadonlySet<string> | null): Annotation[] {
  return r.byTime.filter((a) => (only === null || only.has(a.id)) && laneTakes(a, channels, r.named));
}

/** Whether the lane takes `a` with `channels` shown: one on every channel or on one of them, with a
 * label or no paint, and not a generated one in `named`, which an alias stands for. */
export function laneTakes(a: Annotation, channels: ReadonlySet<string>, named: ReadonlySet<string>): boolean {
  return !named.has(a.id) && (a.label !== null || a.paint === null) && (a.channels === null || a.channels.some((c) => channels.has(c)));
}

/** A note's text in the lane: the annotation's `number` value, then its label, each where it has
 * one that isn't empty, a space between. */
export function noteText(a: Annotation): string {
  return [a.values?.number, a.label].filter((s) => !!s).join(" ");
}

/** The ticks a view shows an annotation over: a quarter of its length either side; a point's, or a
 * span's of no length, the larger of ten of `closest`, the narrowest span the view shows, and a
 * two-thousandth of `length`, the recording's, either side. */
export function around(start: number, end: number | null, length: number, closest: number): { start: number; end: number } {
  const long = end === null ? 0 : end - start;
  const pad = long > 0 ? long * 0.25 : Math.max(closest * 10, length / 2000);
  return { start: start - pad, end: (end ?? start) + pad };
}

/** An inset's pad either side of its annotation's span: a share of the span, or a number of ticks. */
export type InsetPad = { readonly share: number } | { readonly ticks: number };

/** The ticks an inset shows an annotation over: its span with `pad` either side. A share of a
 * point, or of a span of no length, is the larger of 1,000 ticks and a two-thousandth of `length`,
 * the recording's, either side. At least one tick wide. */
export function insetWindow(start: number, end: number | null, length: number, pad: InsetPad): { start: number; end: number } {
  const span = (end ?? start) - start;
  const ticks = "share" in pad ? (span === 0 ? Math.max(1000, length / 2000) : pad.share * span) : pad.ticks;
  const from = start - ticks;
  return { start: from, end: Math.max(from + 1, (end ?? start) + ticks) };
}

/** The annotations of one kind, or with null those of none, in time order, as N and P go through
 * them. */
export function ofKind(r: Resolved, kind: string | null): Annotation[] {
  return r.byTime.filter((a) => a.kind === kind && !r.named.has(a.id));
}

/** The kinds of `list`, in sidecar order, each once where it first comes. */
export function kindsIn(list: readonly Annotation[]): string[] {
  return [...new Set(list.map((a) => a.kind).filter((k): k is string => k !== null))];
}

/** Whether an annotation applies to a channel. */
export function covers(a: Annotation, channel: string): boolean {
  return a.channels === null || a.channels.includes(channel);
}
