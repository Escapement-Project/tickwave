// Which rows a view has from top to bottom, before any has a height: its channels, and its decoders
// with the wires they read. Decoders that share a wire stand as one group under one set of wires.
// crates/present/src/rows.rs has the same rules, held to the same table, testdata/view/rows.json.

/** What the rows are laid out by, of an analysis. */
export interface RowAnalysis {
  /** The analysis it is stacked on, by its place; null for one that reads wires. */
  readonly over: number | null;
  /** The channels it reads itself, by their places, in its ports' order. */
  readonly wires: readonly number[];
  /** Which of its bits rows draws the items of each of its rows, a row at a time. */
  readonly bits: readonly (number | null)[];
  /** The row that stands for it. */
  readonly lead: number;
  /** Whether one that is hidden shares its wires (`without`): they keep their rows, though it is alone
   * on them. */
  readonly shares?: boolean;
}

/** What a view has at one level: a channel no decoder reads, or analyses that share wires, near or
 * far, each after the one it is stacked on. Each is moved among the others as a whole. */
export type Top = { readonly channel: number } | { readonly group: readonly number[] };

/** What the reader has open, and where the view is. */
export interface OpenRows {
  /** The analyses whose every row shows. */
  readonly analyses: ReadonlySet<number>;
  /** The channels hidden, by their places. */
  readonly hidden: ReadonlySet<number>;
  /** Whether the wires show whatever is folded, as they do in a page's article. */
  readonly wires: boolean;
  /** The item a page cites, by its analysis and row: its group shows that row, the wires it was
   * read from and its bits, and one line for the rest. */
  readonly cited: { readonly analysis: number; readonly row: number } | null;
}

/** A row: a channel; a `wire`, a channel its group's decoders read; a `decoder`, row `row` of its
 * track beside its name, on `depth` others; another `track` row of the decoder above, or its bits
 * row; and `more`, what a cited item's group has besides. */
export type ViewRow =
  | { readonly kind: "channel"; readonly channel: number }
  | { readonly kind: "wire"; readonly channel: number }
  | { readonly kind: "decoder"; readonly analysis: number; readonly row: number; readonly depth: number }
  | { readonly kind: "track"; readonly analysis: number; readonly row: number }
  | { readonly kind: "bits"; readonly analysis: number; readonly bits: number }
  | { readonly kind: "more"; readonly analyses: readonly number[]; readonly wires: readonly number[] };

/** `analyses` as the rows are laid out while those of `hidden` have none. No other row goes with theirs:
 * a wire nothing else reads stands as a channel, and one stacked on them stands on what they stand on,
 * or reads their wires. Each keeps its place. A page that cites an item of one shows it, so it isn't among `hidden`. */
export function without(analyses: readonly RowAnalysis[], hidden: ReadonlySet<number>): RowAnalysis[] {
  return analyses.map((of, a) => {
    // Reading nothing and on nothing, it is in no group.
    if (hidden.has(a)) return { ...of, over: null, wires: [] };
    let { over, wires } = of;
    while (over !== null && hidden.has(over)) {
      wires = [...new Set([...wires, ...analyses[over].wires])];
      over = analyses[over].over;
    }
    const shares = [...hidden].some((h) => analyses[rootOf(analyses, h)].wires.some((w) => wires.includes(w)));
    return { ...of, over, wires, shares };
  });
}

/** The wire analysis `a` stands on, itself where it reads the wires. */
function rootOf(analyses: readonly RowAnalysis[], a: number): number {
  for (let under = analyses[a].over; under !== null; under = analyses[a].over) a = under;
  return a;
}

/** The view's `channels` in order, and its groups, each at the place of its first wire. Every wire
 * of `analyses` is one of the channels. */
export function topsOf(channels: number, analyses: readonly RowAnalysis[]): Top[] {
  // The group each channel is of, and each group's wire analyses.
  const of: (number | null)[] = Array.from({ length: channels }, () => null);
  const groups: number[][] = [];
  analyses.forEach((analysis, a) => {
    if (analysis.over !== null) return;
    const g = groups.length;
    groups.push([a]);
    for (const w of analysis.wires) {
      const from = of[w];
      // Every group it shares a wire with becomes a part of its own.
      if (from !== null && from !== g) {
        groups[g].push(...groups[from].splice(0));
        of.forEach((o, c) => o === from && (of[c] = g));
      }
      of[w] = g;
    }
  });
  const stacked = (a: number): number[] => [a, ...analyses.flatMap((o, over) => (o.over === a ? stacked(over) : []))];
  return of.flatMap((g, c): Top[] => {
    if (g === null) return [{ channel: c }];
    return of.indexOf(g) < c ? [] : [{ group: groups[g].sort((a, b) => a - b).flatMap(stacked) }];
  });
}

/** `top`'s rows, with `open` as the reader has it. */
export function rowsOf(top: Top, analyses: readonly RowAnalysis[], open: OpenRows): ViewRow[] {
  if ("channel" in top) return open.hidden.has(top.channel) ? [] : [{ kind: "channel", channel: top.channel }];
  const { group } = top;
  const wires = wiresOf(top, analyses).filter((w) => !open.hidden.has(w));
  const { cited } = open;
  if (cited && group.includes(cited.analysis)) return citedRows(analyses, group, wires, cited);
  const shown = wires.map((channel): ViewRow => ({ kind: "wire", channel }));
  // Alone on its wires, they fold away under it.
  if (group.length === 1 && !open.wires && !analyses[group[0]].shares) {
    const [a] = group;
    const [lead, ...others] = trackOf(analyses, a, open.analyses.has(a));
    return open.analyses.has(a) ? [lead, ...shown, ...others] : [lead];
  }
  return [...shown, ...group.flatMap((a) => trackOf(analyses, a, open.analyses.has(a)))];
}

/** The analysis that opens by itself as a view's first come, of its `rows` with none open: the topmost,
 * where they have no trace in sight. */
export function opensFirst(rows: readonly ViewRow[]): number | null {
  if (rows.some((row) => row.kind === "channel" || row.kind === "wire")) return null;
  return rows.find((row) => row.kind === "decoder")?.analysis ?? null;
}

/** The channels `top` holds, each once: its own, or its analyses' wires in their ports' order. */
export function wiresOf(top: Top, analyses: readonly RowAnalysis[]): number[] {
  return "channel" in top ? [top.channel] : [...new Set(top.group.flatMap((a) => analyses[a].wires))];
}

/** How many analyses `a` stands on. */
export function depthOf(analyses: readonly RowAnalysis[], a: number): number {
  let depth = 0;
  for (let under = analyses[a].over; under !== null; under = analyses[under].over) depth++;
  return depth;
}

/** The rows of `a`'s track: the one that stands for it, and where it is `open`, the others in their
 * order and its bits. */
function trackOf(analyses: readonly RowAnalysis[], a: number, open: boolean): ViewRow[] {
  const { bits, lead } = analyses[a];
  const rows: ViewRow[] = [{ kind: "decoder", analysis: a, row: lead, depth: depthOf(analyses, a) }];
  if (!open) return rows;
  bits.forEach((_, row) => row !== lead && rows.push({ kind: "track", analysis: a, row }));
  const drawn = [...new Set(bits.filter((b) => b !== null))].sort((a, b) => a - b);
  return [...rows, ...drawn.map((bits): ViewRow => ({ kind: "bits", analysis: a, bits }))];
}

/** The rows of a `group` around a cited item, of its `wires` those the item's analysis was read
 * from. */
function citedRows(analyses: readonly RowAnalysis[], group: readonly number[], wires: readonly number[], { analysis, row }: { readonly analysis: number; readonly row: number }): ViewRow[] {
  const own = analyses[rootOf(analyses, analysis)].wires;
  const others = group.filter((a) => a !== analysis);
  const bits = analyses[analysis].bits[row] ?? null;
  return [
    ...wires.filter((w) => own.includes(w)).map((channel): ViewRow => ({ kind: "wire", channel })),
    { kind: "decoder", analysis, row, depth: 0 },
    ...(bits === null ? [] : [{ kind: "bits", analysis, bits } as const]),
    ...(others.length === 0 ? [] : [{ kind: "more", analyses: others, wires: wires.filter((w) => !own.includes(w)) } as const]),
  ];
}
