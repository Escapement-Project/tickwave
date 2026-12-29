// Every attribute the elements read, parsed in one place: a change to the element API lands here
// and in the observed lists only.

import { parseTime, type Seconds, type TimeSpec } from "./time.ts";
import { SERIES_TOKEN } from "./tokens.ts";

export const VIEW_ATTRIBUTES = ["src", "annotations", "channels", "window", "open", "series", "shaping", "download", "values", "wheel", "persistence"];
export const INSET_ATTRIBUTES = ["src", "annotations", "annotation", "channels", "pad", "scale", "sweep", "series", "for", "href", "persistence"];
export const REF_ATTRIBUTES = ["annotation", "for", "src", "annotations", "series", "points"];

/** Channel names in display order: a JSON list of them, or names apart by white space. Null for
 * every channel. */
export function parseChannels(v: string | null): string[] | null {
  const text = v?.trim() ?? "";
  const names = listed(text) ?? text.split(/\s+/).filter(Boolean);
  return names.length > 0 ? names : null;
}

/** The names `text` lists as JSON; null where it's no such list, as the name `[0]` isn't. */
function listed(text: string): string[] | null {
  if (!text.startsWith("[")) return null;
  try {
    const list: unknown = JSON.parse(text);
    return Array.isArray(list) && list.every((n) => typeof n === "string") ? list : null;
  } catch {
    return null;
  }
}

/** `names` as a `channels` attribute that `parseChannels` reads back: a JSON list where one of them
 * needs it. */
export function channelsText(names: readonly string[]): string {
  return names.some((n) => n === "" || n.startsWith("[") || /\s/.test(n)) ? JSON.stringify(names) : names.join(" ");
}

/** A series name: the trace and the probe role take `--series-<name>`. Null for ink. */
export function parseSeries(v: string | null): string | null {
  const s = v?.trim() ?? "";
  return SERIES_TOKEN.test(s) ? s : null;
}

export type WindowSpec =
  | { readonly kind: "span"; readonly start: TimeSpec; readonly end: TimeSpec }
  | { readonly kind: "annotation"; readonly id: string };

const TIME = String.raw`-?\d+(?:\.\d+)?(?:\s*[a-zµμ]+)?`;

/** "317.8 ms 318.0 ms", "1000 2000" (ticks), or an annotation id. Null when it is neither. */
export function parseWindow(v: string | null): WindowSpec | null {
  const t = v?.trim() ?? "";
  if (t === "") return null;
  const m = new RegExp(`^(${TIME})\\s+(${TIME})$`, "i").exec(t);
  if (m) {
    const start = parseTime(m[1]);
    const end = parseTime(m[2]);
    if (start && end) return { kind: "span", start, end };
  }
  return /\s/.test(t) ? null : { kind: "annotation", id: t };
}

/** "317.8 ms", or "317.8 ms 318.0 ms": where cursor A stands, and B. Null when it is neither. */
export function parseCursors(v: string | null): readonly [a: TimeSpec, b: TimeSpec | null] | null {
  const m = new RegExp(`^(${TIME})(?:\\s+(${TIME}))?$`, "i").exec(v?.trim() ?? "");
  const [a, b] = [m && parseTime(m[1]), m?.[2] ? parseTime(m[2]) : null];
  return a && (b || !m?.[2]) ? [a, b] : null;
}

export type PadSpec = { readonly fraction: number } | { readonly time: TimeSpec };

export const DEFAULT_PAD: PadSpec = { fraction: 0.06 };

/** "10%" of the span on each side, or a time ("50 ns", "200" ticks); 6 % where there is none. Null
 * when it is neither. */
export function parsePad(v: string | null): PadSpec | null {
  const t = v?.trim() ?? "";
  if (t === "") return DEFAULT_PAD;
  const pct = /^(\d+(?:\.\d+)?)\s*%$/.exec(t);
  if (pct) return { fraction: Number(pct[1]) / 100 };
  const time = parseTime(t);
  return time && { time };
}

/** What a view or an inset says of a `window` or a `pad` that doesn't read. */
export const unreadWindow = (v: string) => `window="${v}" isn't read: it takes two times, such as "317.8 ms 318.0 ms", or an annotation's id`;
export const unreadCursors = (v: string) => `cursors="${v}" isn't read: it takes one or two times, such as "317.8 ms" or "317.8 ms 318.0 ms"`;
export const unreadPad = (v: string) => `pad="${v}" isn't read: it takes a share of the span, such as "10%", or a time, such as "50 ns"`;

/** "2 ns/px": seconds a CSS pixel. Null when absent or unreadable. */
export function parseScale(v: string | null): Seconds | null {
  const m = /^(.*\S)\s*\/\s*px$/i.exec(v?.trim() ?? "");
  const time = m ? parseTime(m[1]) : null;
  return time && "seconds" in time && time.seconds.mantissa > 0n ? time.seconds : null;
}

/** `sweep="off"` draws at once. */
export function parseSweep(v: string | null): boolean {
  return v?.trim().toLowerCase() !== "off";
}
