// What a <tickwave-ref> citing a chart's points asks of the chart. The two come from different
// modules, tickwave.js and tickwave-chart.js, so they meet through a registered symbol rather than
// public members: a chart from a release without it leaves the reference as its text.

export const CITE: unique symbol = Symbol.for("tickwave-chart/cite/1");

/** A point a reference cites, as the chart's tooltip readout gives it. */
export interface CitedPoint {
  /** The point, `series@x`. */
  readonly point: string;
  /** The series' line and marker, as SVG markup. */
  readonly swatch: string;
  readonly short: string;
  readonly figure: string;
  /** Whether the point names a recording. */
  readonly evidence: boolean;
}

/** The points a reference cites at one setting, under the setting's head ("50 MHz"). */
export interface CitedSetting {
  readonly setting: string;
  readonly points: readonly CitedPoint[];
}

export interface Citing {
  /** Resolves once the chart has data. */
  ready(): Promise<void>;
  /** The points the data has, a setting at a time in the order the points first name it. */
  lines(points: readonly string[]): CitedSetting[];
  /** Rings the points over the highlight, in the plot and the table. The function returned takes
   * them away, unless other points have been rung since. */
  ring(points: readonly string[]): () => void;
  /** Opens a point's recording as a click on it does; false where it names none. */
  open(point: string): boolean;
}

/** A chart citing its points to a reference. */
export interface Cited {
  readonly [CITE]?: Citing;
}

/** The `series@x` tokens of `highlight` or `points`; other tokens, such as `limits`, are left out. */
export function pointTokens(spec: string | null): string[] {
  return (spec ?? "").split(/\s+/).filter((t) => {
    const at = t.indexOf("@");
    return at > 0 && at < t.length - 1;
  });
}
