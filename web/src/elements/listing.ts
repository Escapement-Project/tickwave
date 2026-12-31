// What a view's rows are made of: those rows.ts gives for its channels and analyses, each with its
// name, what stands after the name and whether it folds, and what a reader moves whole.

import type { Analyses, AnalysisInfo } from "../decode/protocol.ts";
import { LENGTHS_NAME } from "../render/lengths.ts";
import type { Name } from "../render/names.ts";
import { NAME_IN, NAME_X, type ListRow, type RowList } from "../render/listed.ts";
import { depthOf, rowsOf, topsOf, wiresOf, without, type OpenRows, type RowAnalysis, type Top, type ViewRow } from "../rows.ts";
import type { RecordingInfo } from "../source.ts";
import { of as saidOf, tr, trN } from "../tr.ts";

/** The names column's width beside the rows, in a wide view and in a narrower one; under
 * `BESIDE_AT` the names stand over their rows, in a line `BAND` high. */
const WIDE = { at: 860, column: 232 } as const;
const BESIDE_AT = 640;
const COLUMN = 176;
const BAND = 22;
/** A band that fields a finger can press stand in. */
const GIVEN_BAND = 42;
const OVER_COLUMN = 10;

/** What the rows are made from. Channels are by their place in the recording. */
export interface Listing {
  /** The channels with a row, in order, and what the row is called: an overlaid row's is its first
   * trace's. */
  readonly channels: ReadonlyMap<number, Name>;
  /** Every name in the recording, by place, and what a channel is called. */
  readonly info: Pick<RecordingInfo, "channels">;
  readonly called: (channel: number) => Name;
  /** The group each channel is of, where the view shapes a merge. */
  readonly groups: ReadonlyMap<number, string>;
  readonly analyses: Analyses | null;
  /** The channels in the order the reader moved them to, by name. */
  readonly order: readonly string[] | null;
  /** The channels whose rows stay at the top, by name. */
  readonly kept: ReadonlySet<string>;
  /** The digital channels with a row of how long each pulse lasts, under their own. */
  readonly lengths: ReadonlySet<number>;
  /** The form that makes a digital channel from the analog one `of` (levels-form.ts), under the row `under`
   * or in the place of `instead`. */
  readonly levels: { readonly of: number; readonly under: number; readonly instead: number | null } | null;
  /** The groups whose rows are put away, by name: their heads stay. */
  readonly shut: ReadonlySet<string>;
  /** The analyses open, those open by themselves, and those without a row, by id. */
  readonly open: ReadonlySet<string>;
  readonly opened: ReadonlySet<string>;
  readonly hidden: ReadonlySet<string>;
  /** The item a page cites, by its analysis's id and its row's first lane; `all` once the reader
   * has asked for the rest of its rows. */
  readonly cited: { readonly analysis: string; readonly lane: number; readonly all: boolean } | null;
  readonly wires: boolean;
  /** Where the page writes the channels' names itself (capture.ts): what long ones add to the names
   * column, CSS px. */
  readonly given: number | null;
  /** Whether the rows have grips, their own or the page's, as it shapes the recording; and whether a finger
   * presses what stands at them. */
  readonly grips: boolean;
  readonly finger: boolean;
  /** The view's width: what opens beside the plot leaves the names as they were. */
  readonly width: number;
}

/** A thing the reader moves whole: the channels it holds, its shown ones and the others. */
export interface Block {
  readonly channels: readonly number[];
  readonly group: string | undefined;
  /** It stays at the top, before every other. */
  readonly kept: boolean;
}

export interface Listed {
  readonly list: RowList;
  readonly blocks: readonly Block[];
}

/** `a`'s wires among the recording's channels, in its decoder's ports' order. */
export function wiresIn(a: AnalysisInfo, { decoders }: Analyses, channelAt: (name: string) => number): number[] {
  const ports = decoders.find((d) => d.name === a.decoder)?.ports.map((p) => p.name) ?? [];
  const wires = a.inputs.flatMap(([port, on]) => (typeof on === "string" ? [{ at: ports.indexOf(port), channel: channelAt(on) }] : []));
  return wires.sort((p, q) => p.at - q.at).flatMap(({ channel }) => (channel < 0 ? [] : [channel]));
}

/** The rows a view shows of `from`, and what its reader moves among them. */
export function listOf(from: Listing): Listed {
  const { info, analyses, cited } = from;
  const decoders = analyses?.analyses ?? [];
  // Those that share wires stand in their tables' order, each under the one it reads.
  const turn = analyses?.order ?? [];
  const names = info.channels.map((c) => c.name);
  const wires = decoders.map((a) => (a.reads === null ? wiresIn(a, analyses!, (name) => names.indexOf(name)) : []));
  const citedAt = cited ? turn.findIndex((k) => decoders[k].id === cited.analysis) : -1;
  // One whose item the page cites shows it.
  const away = new Set(turn.flatMap((k, i) => (from.hidden.has(decoders[k].id) && i !== citedAt ? [i] : [])));
  const read = without(turn.map((k): RowAnalysis => {
    const a = decoders[k];
    return { over: a.reads === null ? null : turn.indexOf(a.reads), wires: wires[k], bits: a.listed.map(([, , , bits]) => bits), lead: a.lead };
  }), away);
  // A wire without a row of its own still holds its decoder's place.
  const channels = [...new Set([...from.channels.keys(), ...read.flatMap((a) => a.wires)])];
  const { order } = from;
  if (order) {
    const at = (c: number) => (order.includes(names[c]) ? order.indexOf(names[c]) : order.length);
    channels.sort((a, b) => at(a) - at(b));
  }
  const placeOf = new Map(channels.map((c, i) => [c, i]));
  const table = read.map((a): RowAnalysis => ({ ...a, wires: a.wires.map((w) => placeOf.get(w)!) }));
  const all = topsOf(channels.length, table);
  const isKept = (top: Top) => wiresOf(top, table).some((w) => from.kept.has(names[channels[w]]));
  const kept = from.kept.size > 0 ? all.filter(isKept) : [];
  const tops = kept.length > 0 ? [...kept, ...all.filter((top) => !kept.includes(top))] : all;
  const row = citedAt < 0 ? -1 : decoders[turn[citedAt]].listed.findIndex(([lane]) => lane === cited!.lane);
  const hidden = new Set(channels.flatMap((c, i) => (from.channels.has(c) ? [] : [i])));
  const placesOf = (ids: ReadonlySet<string>) => turn.flatMap((k, i) => (ids.has(decoders[k].id) ? [i] : []));
  const open: OpenRows = {
    analyses: new Set([...placesOf(from.open), ...(cited?.all ? [citedAt] : [])]),
    hidden,
    wires: from.wires,
    cited: row >= 0 && !cited!.all ? { analysis: citedAt, row } : null,
  };
  const rowsIn = (top: Top, open: OpenRows) => rowsOf(top, table, open).map((r) => named(r, channels, turn));
  const depths = new Map(turn.map((k, i) => [k, depthOf(table, i)]));
  const groupOf = (top: Top) => from.groups.get(channels[wiresOf(top, table)[0]]);
  const rows = tops.flatMap((top, of): ListRow[] => {
    if (from.shut.has(groupOf(top) ?? "")) return [];
    const own = rowsIn(top, open);
    const citing = "group" in top && top.group.includes(citedAt) && row >= 0;
    if (citing && cited!.all) own.push({ kind: "more", analyses: [], wires: [] });
    return own.flatMap((r) => {
      const line = listed(from, r, { of, top, own, reads: wires, depths, alone: "group" in top && top.group.length === 1 && !table[top.group[0]].shares, citing: citing ? turn[citedAt] : -1, flat: open.cited !== null && citing });
      return "channel" in r && from.lengths.has(r.channel) ? [line, { ...line, row: { kind: "lengths", of: r.channel }, name: "", beside: saidOf(LENGTHS_NAME) }] : [line];
    });
  });
  const wide = from.width >= BESIDE_AT;
  const channel = wide || from.grips ? NAME_X : OVER_COLUMN;
  if (from.levels) putLevels(rows, from.levels);
  const heads = tops.flatMap((top, of) => {
    const group = groupOf(top);
    const first = wiresOf(top, table)[0];
    return group === undefined || (of > 0 && groupOf(tops[of - 1]) === group) ? [] : [[of, { group, index: channels[first] }] as const];
  });
  return {
    list: {
      rows,
      first: tops.flatMap((top) => rowsIn(top, { ...open, analyses: new Set(placesOf(from.opened)) })),
      heads: new Map(heads),
      column: !wide ? OVER_COLUMN : from.given !== null ? WIDE.column + from.given : from.width >= WIDE.at ? WIDE.column : COLUMN,
      band: wide ? 0 : from.given !== null ? GIVEN_BAND : BAND,
      names: { channel, lengths: from.finger ? NAME_IN : channel },
      kept: kept.length,
      moving: null,
    },
    blocks: tops.map((top, of) => ({ channels: wiresOf(top, table).map((w) => channels[w]), group: groupOf(top), kept: of < kept.length })),
  };
}

/** Has the form that makes a digital channel stand among `rows`: where the one it changes does, else under
 * its trace. */
function putLevels(rows: ListRow[], { of, under, instead }: NonNullable<Listing["levels"]>): void {
  const at = (channel: number | null) => rows.findIndex(({ row }) => "channel" in row && row.channel === channel);
  const [was, trace] = [at(instead), at(under)];
  if (was < 0 && trace < 0) return;
  const { whole: _, ...stood } = rows[was < 0 ? trace : was];
  const line = { ...stood, row: { kind: "levels", of } as const, name: "", beside: "", depth: null, folds: false };
  if (was < 0) rows.splice(trace + 1, 0, line);
  else rows.splice(was, 1, line);
}

/** `row` with its channels by their place in the recording, and its analyses by theirs. */
function named(row: ViewRow, channels: readonly number[], turn: readonly number[]): ViewRow {
  if (row.kind === "channel" || row.kind === "wire") return { kind: row.kind, channel: channels[row.channel] };
  if (row.kind === "more") return { ...row, analyses: row.analyses.map((k) => turn[k]), wires: row.wires.map((w) => channels[w]) };
  return { ...row, analysis: turn[row.analysis] };
}

/** The rows a row is shown with. */
interface Among {
  readonly of: number;
  readonly top: Top;
  readonly own: readonly ViewRow[];
  /** The wires each analysis reads itself, by the analysis. */
  readonly reads: readonly (readonly number[])[];
  /** How many each stands on, by the analysis. */
  readonly depths: ReadonlyMap<number, number>;
  /** Whether the one analysis there folds its wires away under it. */
  readonly alone: boolean;
  /** The analysis whose item a page cites among them, or -1; `flat` while only that one shows. */
  readonly citing: number;
  readonly flat: boolean;
}

/** What `row`'s name says, and what stands beside it. */
function listed(from: Listing, row: ViewRow, { of, top, own, reads, depths, alone, citing, flat }: Among): ListRow {
  const decoders = from.analyses?.analyses ?? [];
  const inTree = own.length > 1 && "group" in top;
  const base = { row, of, beside: "", depth: inTree ? 0 : null, folds: false, place: null };
  const names = (channels: readonly number[], by: string) => (["shown", "whole"] as const).map((is) => channels.map((c) => from.called(c)[is]).join(by));
  if (row.kind === "channel" || row.kind === "wire") {
    const { shown, whole } = from.channels.get(row.channel)!;
    return { ...base, name: shown, whole: { name: whole } };
  }
  if (row.kind === "more") {
    if (row.analyses.length === 0) return { ...base, name: tr("Fewer"), folds: true };
    const count = row.analyses.length + row.wires.length;
    const [beside, whole] = names(row.wires, ", ").map((wires) => [...(wires === "" ? [] : [wires]), ...row.analyses.map((k) => decoders[k].label)].join(", "));
    return { ...base, name: trN(count, "{n} more", { n: count }), beside, whole: { beside: whole }, folds: true };
  }
  const a = decoders[row.analysis];
  // None where those it stands on are left out of its rows.
  const depth = inTree ? (flat ? 0 : depths.get(row.analysis)!) : null;
  if (row.kind === "bits") return { ...base, depth, name: a.bits[row.bits][0], place: { lane: a.lanes + row.bits, lanes: 1, bits: row.bits } };
  const [lane, lanes, name] = a.listed[row.row];
  const place = { lane, lanes, bits: null };
  if (row.kind === "track") return { ...base, depth, name: name ?? a.label, place };
  const inside = a.listed.length > 1 || a.listed.some(([, , , bits]) => bits !== null);
  const wiresShow = own.some((r) => r.kind === "wire");
  const shut = !from.open.has(a.id) && row.analysis !== citing;
  const [under, whole] = a.reads === null ? names(wiresShow ? [] : reads[row.analysis], " ") : [tr("on {name}", { name: decoders[a.reads].label })];
  return { ...base, depth, name: a.label, beside: shut ? under : (name ?? ""), ...(shut && { whole: { beside: whole } }), folds: row.analysis !== citing && (inside || (alone && !from.wires)), place };
}

