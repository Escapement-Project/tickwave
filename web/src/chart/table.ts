// The page's table that gives a chart as text, kept in step with the chart. An element names what
// it shows in `data-ref`: a figure `series@x`, a series' header `series`, a setting's cell `@x`.
// The chart marks those elements and adds nothing to the table.

/** What an element's `data-ref` names: a series, a setting, or both. */
export interface TableKey {
  readonly series: string | null;
  readonly x: string | null;
}

/** `series@x`, `series` or `@x`; null for anything else. */
export function parseKey(ref: string | undefined): TableKey | null {
  const t = ref?.trim() ?? "";
  const at = t.indexOf("@");
  if (at < 0) return t && !/\s/.test(t) ? { series: t, x: null } : null;
  const series = t.slice(0, at);
  const x = t.slice(at + 1);
  if (!x || /[\s@]/.test(x) || /\s/.test(series)) return null;
  return { series: series || null, x };
}

/** What the chart shows: the setting and series picked, as the data writes them, and the points
 * ringed, as `series@x`. */
export interface TableState {
  readonly x: string | null;
  readonly series: string | null;
  readonly rings: ReadonlySet<string>;
}

export interface Marks {
  /** It names the setting picked. */
  readonly picked: boolean;
  /** A series is picked, and it names another. */
  readonly dimmed: boolean;
  /** It is a figure whose point is ringed. */
  readonly ringed: boolean;
}

export function marks(key: TableKey, state: TableState): Marks {
  return {
    picked: key.x !== null && key.x === state.x,
    dimmed: state.series !== null && key.series !== null && key.series !== state.series,
    ringed: key.series !== null && key.x !== null && state.rings.has(`${key.series}@${key.x}`),
  };
}

export const MARKS = ["data-picked", "data-dimmed", "data-ringed"] as const;
