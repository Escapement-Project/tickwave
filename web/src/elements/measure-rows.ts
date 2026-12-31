// What the rows of the list A to B say, column by column, from what was read of each channel
// (measured.ts), and the table they make copied. Each figure is worked out here and nowhere else: a
// copy moves the point of the one shown.

import { formatDuty, type PulseFigures } from "../probe.ts";
import { clockNote, formatClockRate, formatCount, formatDifference, formatSourceInterval, formatValue, NBSP, plainFigure, prefixedUnits, RATE_UNITS, TIME_UNITS, type CyclesAsk, type Unit } from "../readouts.ts";
import { channelM, type AnalogChannel, type DigitalChannel, type Ratio, type SpanStatistics } from "../source.ts";
import type { Between } from "./measured.ts";
import type { SwingGoes } from "./swing-rows.ts";
import { of, tr, trMark, trN } from "../tr.ts";

/** What of a row has a place on the plot. */
export type Goes = "least" | "greatest" | "shortest" | "longest" | SwingGoes;

export interface Cell {
  readonly says: string;
  /** How many columns it takes, where words stand in place of figures. */
  readonly wide?: number;
  readonly title?: string;
  /** What a press on it goes to. */
  readonly goes?: Goes;
}

/** How many columns a row has beside its name and its trace. */
export const COLUMNS = 6;

/** A figure still to come, and one there is none of. */
export const WAITS: Cell = { says: "\u2026" };
export const NONE: Cell = { says: "\u2013" };
const BLANK: Cell = { says: "" };

const some = (cell: Cell, n: number): Cell[] => Array.from({ length: n }, () => cell);

/** Whether the unit of `c`'s values has a total of its own over time, as a current has a charge. */
const totalled = (c: AnalogChannel): boolean => c.statistics !== undefined && c.statistics.names[4] !== "integral";

/** The heads over analog channels `of`, at both cursors or at A alone. */
export function analogHeads(of: readonly AnalogChannel[], both: boolean): string[] {
  const totals = [...new Set(of.filter(totalled).map((c) => c.statistics!.names[4]))];
  return both ? [trMark("at A"), trMark("at B"), trMark("least"), trMark("greatest"), trMark("mean"), totals.join(", ")] : [trMark("at A")];
}

export function digitalHeads(from: CyclesAsk["from"]): string[] {
  return [trMark("edges"), from === "rise" ? trMark("rises") : trMark("falls"), trMark("shortest"), trMark("median"), trMark("longest"), trMark("clock")];
}

export const PULSE_HEADS: readonly string[] = [trMark("level"), trMark("width"), trMark("1/width"), trMark("period"), trMark("frequency"), trMark("duty")];

/** What a channel's statistics name its total. */
export const TOTAL_NAMES = [trMark("charge"), trMark("energy"), trMark("integral")];
const LEVEL_WORDS = { high: trMark("high"), low: trMark("low") };

/** A head as the list says it. The heads themselves stay English, as a copy has them. */
export const saidHead = (head: string): string => (head === "" ? "" : head.split(", ").map(of).join(", "));

/** What an analog channel reads: at A, at B where that is placed, and between them; each undefined
 * while it is still to come. */
export interface AnalogRead {
  readonly at: readonly (number | null | undefined)[];
  /** Null where its source works out none. */
  readonly statistics: SpanStatistics | null | undefined;
}

const known = (v: number | null | undefined): v is number => v !== null && v !== undefined && Number.isFinite(v);

/** What is said of a span of `n` samples, more than the `atMost` that are read. */
export const tooMany = (n: number, atMost: number): Cell => ({ says: tr("too many to read: select at most {n}", { n: formatCount(atMost) }), title: trN(n, "{n} samples", { n: formatCount(n) }) });

/** An analog channel's cells. Over a span of more samples than `atMost`, which are too many to
 * read, it says so in place of its statistics. */
export function analogCells(c: AnalogChannel, { at, statistics: s }: AnalogRead, atMost: number): Cell[] {
  // A recording stores NaN samples as the source had them; no figure says that better than "–".
  const value = (v: number | null | undefined, resolution = c.resolution, unit = c.unit): Cell =>
    // Without a unit nothing stands after the figure, a space least of all: it ends its column.
    v === undefined ? WAITS : known(v) ? { says: formatValue(v, resolution, unit, c.significant).trimEnd() } : NONE;
  const [a, b] = at;
  const ends = at.map((v) => value(v));
  if (at.length === 1) return ends;
  if (known(a) && known(b)) ends[1] = { ...ends[1], title: tr("\u0394 {difference} from A", { difference: formatDifference(a, b, c.resolution, c.unit, c.significant) }) };
  if (!c.statistics || s === null) return [...ends, ...some(BLANK, 4)];
  if (s?.integral === null) return [...ends, { ...tooMany(s.samples, atMost), wide: 4 }];
  const placed = (cell: Cell, goes: Goes): Cell => (cell === WAITS || cell === NONE ? cell : { ...cell, goes });
  const mean = value(s && s.mean);
  return [
    ...ends,
    placed(value(s && s.min), "least"),
    placed(value(s && s.max), "greatest"),
    s ? { ...mean, title: trN(s.samples, "of {n} sample", "of {n} samples", { n: formatCount(s.samples) }) } : mean,
    // A code step is no integral's resolution: its significant figures alone. None is worked out of no
    // sample, whose total is stated as 0.
    totalled(c) ? value(s && (s.samples > 0 ? s.integral : null), null, c.statistics.unit) : BLANK,
  ];
}

/** A digital channel's cells from A to B, its cycles counted from its rises or its falls. */
export function digitalCells(c: DigitalChannel, read: Between | null | undefined, from: CyclesAsk["from"], timebase: Ratio): Cell[] {
  if (!read) return some(read === null ? NONE : WAITS, COLUMNS);
  if (read.stays !== null) return [{ says: read.stays ? tr("stays high") : tr("stays low"), wide: COLUMNS }];
  const { starts, periods } = read.cycles;
  const counts = [{ says: formatCount(read.edges) }, { says: formatCount(starts) }];
  if (!periods) return [...counts, { says: from === "rise" ? tr("fewer than two rising edges") : tr("fewer than two falling edges"), wide: 4 }];
  const m = channelM(c);
  const interval = (ticks: number) => formatSourceInterval(ticks, timebase, m);
  const note = clockNote(periods);
  return [
    ...counts,
    { says: interval(periods.sourceMin), goes: "shortest" },
    periods.sourceMedian === null ? { ...NONE, title: note } : { says: interval(periods.sourceMedian) },
    { says: interval(periods.sourceMax), goes: "longest" },
    { says: formatClockRate(periods, timebase, m) ?? NONE.says, title: note },
  ];
}

/** The cells of the pulse a cursor lies in: null where the channel records nothing there. */
export function pulseCells(p: PulseFigures | null | undefined): Cell[] {
  if (p === undefined) return some(WAITS, COLUMNS);
  if (p === null) return [{ says: tr("not recorded here"), wide: COLUMNS }];
  const level = of(LEVEL_WORDS[p.level as keyof typeof LEVEL_WORDS]);
  if (p.inverseWidth === null) return [{ says: level }, { says: p.width, wide: COLUMNS - 1 }];
  const figures = [level, p.width, p.inverseWidth, ...(p.period === null ? ["", "", ""] : [p.period, p.frequency ?? NONE.says, p.duty ?? NONE.says])];
  return figures.map((says) => ({ says }));
}

/** What a row says beneath its name: that its unit isn't known, or how many of its gaps the span
 * meets, so neither its edges nor its periods read as whole. */
export function noteOf(c: AnalogChannel | DigitalChannel, gaps: number): string {
  if (c.kind === "analog") return c.unit === "" ? tr("no unit") : "";
  return gaps > 0 ? trN(gaps, "{n} gap in span", "{n} gaps in span", { n: formatCount(gaps) }) : "";
}

/** Whether a row may come to say something there, which its height then has the room for. */
export const mayNote = (c: AnalogChannel | DigitalChannel, both: boolean): boolean =>
  c.kind === "analog" ? c.unit === "" : both && (c.paged === true || (c.gaps?.length ?? 0) > 0);

/** The widest a figure of so many digits gets, with the widest prefix of its unit, whichever of its
 * digits the point stands after. */
const widest = (digits: number, unit: string): string => `${"8".repeat(Math.max(3, digits))}.\u00a0${unit}`;

const digitsOf = (figure: string): number => figure.replace(/\D/g, "").length;

/** The widest a figure of analog channel `c` gets, whose values lie in `range`: the digits of the
 * value furthest from 0, or its significant figures before the range is in, and a prefix. */
export function widestValue(c: AnalogChannel, range: { lo: number; hi: number } | null, resolution: number | null, unit: string): string {
  const furthest = range && Math.max(Math.abs(range.lo), Math.abs(range.hi));
  const digits = furthest && Number.isFinite(furthest) ? digitsOf(formatValue(furthest, resolution, "", c.significant)) : (c.significant ?? 4);
  return `${range && range.lo >= 0 ? "" : "\u2212"}${widest(digits, `m${unit}`)}`;
}

/** The widest each column of an analog channel gets, at both cursors or at A alone. */
export function widestAnalog(c: AnalogChannel, range: { lo: number; hi: number } | null, both: boolean): string[] {
  const value = widestValue(c, range, c.resolution, c.unit);
  if (!both) return [value];
  return [value, value, value, value, value, totalled(c) ? widestValue(c, null, null, c.statistics!.unit) : ""];
}

/** How many of channel `c`'s source's ticks the axis's `long` are. */
export function ownTicks(c: AnalogChannel | DigitalChannel, long: number): number {
  const m = channelM(c);
  return Math.max(1, Math.floor((long * m.den) / m.num));
}

/** The widest a time of channel `c` gets over at most `long` ticks. */
export const widestTime = (c: AnalogChannel | DigitalChannel, long: number, timebase: Ratio): string =>
  widest(digitsOf(formatSourceInterval(ownTicks(c, long), timebase, channelM(c))), "ms");

/** The widest a time, a rate and a duty of a digital channel get over at most `long` ticks. */
function widestTimes(c: DigitalChannel, long: number, timebase: Ratio): readonly [period: string, rate: string, duty: string] {
  const own = ownTicks(c, long);
  return [
    widestTime(c, long, timebase),
    // Its last digit is sure to a tick of those it is worked out over: it may have one more than
    // their number has.
    widest(String(own).length + 1, "MHz"),
    formatDuty(Math.max(1, own - 1), Math.max(2, own)),
  ];
}

/** The widest each column of a digital channel gets from A to B, but for counts past a million, and
 * of the pulse a cursor lies in. */
export function widestDigital(c: DigitalChannel, long: number, timebase: Ratio): string[] {
  const [period, rate] = widestTimes(c, long, timebase);
  return ["888,888", "888,888", period, period, period, rate];
}

export function widestPulse(c: DigitalChannel, long: number, timebase: Ratio): string[] {
  const [period, rate, duty] = widestTimes(c, long, timebase);
  const [high, low] = [tr("high"), tr("low")];
  return [high.length >= low.length ? high : low, period, rate, period, rate, duty];
}

/** A row of the table to copy. */
export interface Copied {
  readonly name: string;
  readonly channel: AnalogChannel | DigitalChannel;
  readonly cells: readonly Cell[];
  /** What else is said of its figures. */
  readonly note: string;
  /** How many samples or periods they are of. */
  readonly of: number | null;
}

/** A column of a copied block: its head, and for figures with a unit, the units they may be shown
 * in and the one all of them are given in. */
interface Column {
  readonly head: string;
  readonly units: readonly Unit[] | null;
  readonly to: string;
}

const MS = { units: TIME_UNITS, to: "ms" } as const;
const HZ = { units: RATE_UNITS, to: "Hz" } as const;
const PLAIN = { units: null, to: "" } as const;

const isFigure = (says: string): boolean => /\d/.test(says) && !/[a-z]/.test(says);

/** What columns `ks` of `rows` show. */
const shownIn = (rows: readonly Copied[], ks: readonly number[]): string[] => rows.flatMap((r) => ks.map((k) => r.cells[k]?.says ?? ""));

/** The largest of the units `figures` are shown in, for all of them. A value without a unit or a
 * prefix stands alone. */
function largest(units: readonly Unit[], figures: readonly string[]): string {
  const shown = new Set(figures.map((says) => says.split(NBSP)[1] ?? (isFigure(says) ? "" : null)));
  return (units.find((u) => shown.has(u.name)) ?? units.find((u) => u.exp <= 0) ?? units[0]).name;
}

/** What a cell of column `c` says as a plain figure, and the words beside it: "at least 1.2 ms" is
 * 1.2, at least. */
function plain(says: string, { units, to }: Pick<Column, "units" | "to">): [figure: string, words: string] {
  const [, words, figure] = /^(?:(.*?),? )?(\S+\u00a0\S*)$/.exec(says) ?? [];
  if (figure === undefined) {
    if (!isFigure(says)) return ["", says === NONE.says ? "" : says];
    return [units ? plainFigure(says + NBSP, units, to) : says.replaceAll(",", ""), ""];
  }
  return [units ? plainFigure(figure, units, to) : figure.split(NBSP)[0], words ?? ""];
}

/** A column of a file, of values in `unit` that are shown as `figures`: its head, with the unit they
 * are all given in, and one of them there. */
export function figureColumn(head: string, unit: string, figures: readonly string[]): { readonly head: string; plain(says: string): string } {
  const units = prefixedUnits(unit);
  const to = largest(units, figures);
  return { head: oneLine(headOf({ head, to })), plain: (says) => plain(says, { units, to })[0] };
}

const headOf = (c: Pick<Column, "head" | "to">): string => (c.to === "" ? c.head : `${c.head} (${c.to})`);
const oneLine = (s: string): string => s.replace(/\s+/g, " ").trim();

function block(first: string, columns: readonly Column[], last: string, rows: readonly Copied[]): string[] {
  const heads = columns.map(headOf);
  const lines = rows.map((r) => {
    const figures: string[] = [];
    const notes: string[] = [];
    for (const cell of r.cells) {
      const c = columns[figures.length];
      if (!c) break;
      // A level is a word in a column of its own, and so is which way one goes.
      const [figure, words] = (c.head === "level" || c.head === "goes") && !cell.wide ? [cell.says, ""] : plain(cell.says, c);
      figures.push(figure, ...Array<string>((cell.wide ?? 1) - 1).fill(""));
      if (words) notes.push(words);
    }
    if (r.note) notes.push(r.note);
    return [oneLine(r.name), ...figures.slice(0, columns.length), ...(last ? [String(r.of ?? "")] : []), notes.join("; ")].join("\t");
  });
  return [[first, ...heads, ...(last ? [last] : []), "note"].join("\t"), ...lines];
}

/** The heads of how an analog channel goes between two levels, a row each way. */
const SWING_HEADS = ["goes", "low", "high", "count", "shortest", "median", "longest", "turned back"] as const;

/** The table as text, a tab between its columns, with the units in its heads: first the cursors at
 * `ends` and what is between them, each as it is shown, then a block of the analog channels of each
 * unit and one of those `swings` timed in it, then one of the digital ones. */
export function copiedTable(ends: { readonly a: string; readonly b: string | null; readonly long: string | null; readonly rate: string | null }, rows: readonly Copied[], from: CyclesAsk["from"], swings: readonly Copied[] = []): string {
  const both = ends.b !== null;
  const times = [["A", ends.a, MS], ["B", ends.b, MS], ["length", ends.long, MS], ["rate", ends.rate, HZ]] as const;
  const there = times.filter(([, says]) => says !== null);
  const blocks = [[there.map(([head, , { to }]) => `${head} (${to})`).join("\t"), there.map(([, says, unit]) => plain(says!, unit)[0]).join("\t")]];
  const analog = new Map<string, Copied[]>();
  for (const r of rows) if (r.channel.kind === "analog") analog.set(r.channel.unit, [...(analog.get(r.channel.unit) ?? []), r]);
  for (const [unit, of] of analog) {
    const c = of[0].channel as AnalogChannel;
    const units = prefixedUnits(unit);
    const value = { units, to: largest(units, shownIn(of, [0, 1, 2, 3, 4])) };
    const total = totalled(c) && both ? prefixedUnits(c.statistics!.unit) : null;
    const heads = analogHeads([c], both);
    const columns = heads.slice(0, 5).map((head) => ({ head, ...value }));
    blocks.push(block("channel", total ? [...columns, { head: heads[5], units: total, to: largest(total, shownIn(of, [5])) }] : columns, both ? "samples" : "", of));
    const timed = swings.filter((r) => r.channel.kind === "analog" && r.channel.unit === unit);
    if (timed.length === 0) continue;
    const level = { units, to: largest(units, shownIn(timed, [1, 2])) };
    const each = [PLAIN, level, level, PLAIN, MS, MS, MS, PLAIN];
    blocks.push(block("channel", SWING_HEADS.map((head, i) => ({ head, ...each[i] })), "", timed));
  }
  const digital = rows.filter((r) => r.channel.kind === "digital");
  if (digital.length > 0) {
    const heads = both ? digitalHeads(from) : PULSE_HEADS;
    const units = both ? [PLAIN, PLAIN, MS, MS, MS, HZ] : [PLAIN, MS, HZ, MS, HZ, PLAIN];
    const columns = heads.map((head, i) => ({ head: head === "duty" ? "duty (%)" : head, ...units[i] }));
    blocks.push(block("channel", columns, both ? "periods" : "", digital));
  }
  return blocks.map((lines) => lines.join("\n") + "\n").join("\n");
}
