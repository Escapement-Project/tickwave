// The recordings last opened by their addresses, kept in this browser with a picture of each, so that
// listing them reads none. One from this computer isn't kept: a page can't read its file again by
// itself.

import type { RecordingInfo } from "tickwave";
import { briefOf, draw, type Brief } from "./small.ts";

const KEY = "tickwave-recent";
/** The most listed, beside the one that is open. */
const MOST = 3;
/** The size of a picture in a list's row (.ones in site.css), CSS px. */
const [WIDTH, HEIGHT] = [148, 44];

export interface Recent extends Brief {
  readonly src: string;
  readonly annotations: string | null;
  readonly name: string;
  readonly picture: string | null;
}

const at = (src: string) => new URL(src, location.href).href;
const tried = () => [...document.querySelectorAll<HTMLElement>("#examples .try")].map((a) => at(a.dataset.src!));

function isRecent(r: Partial<Record<keyof Recent, unknown>> | null): r is Recent {
  const text = (v: unknown) => typeof v === "string";
  return !!r && [r.src, r.name, r.length].every(text) && typeof r.channels === "number" && [r.annotations, r.picture].every((v) => v === null || text(v));
}

/** What is kept, the last opened first. */
function kept(): Recent[] {
  try {
    return (JSON.parse(localStorage.getItem(KEY) ?? "[]") as Parameters<typeof isRecent>[0][]).filter(isRecent);
  } catch {
    return [];
  }
}

/** Those to list where the recording at `open` is. */
export const recents = (open: string | null) => kept().filter((r) => open === null || at(r.src) !== at(open)).slice(0, MOST);

/** Keeps the recording at `src`, which goes by `name`. The page's examples are always there. */
export async function remember(src: string, annotations: string | null, name: string, info: RecordingInfo): Promise<void> {
  if (tried().includes(at(src))) return;
  const picture = await draw(src, WIDTH, HEIGHT).catch(() => null);
  const others = kept().filter((r) => at(r.src) !== at(src));
  try {
    localStorage.setItem(KEY, JSON.stringify([{ src, annotations, name, ...briefOf(info), picture }, ...others].slice(0, MOST + 1)));
  } catch { /* the browser keeps nothing for this page */ }
}

export function forget(): void {
  try {
    localStorage.removeItem(KEY);
  } catch { /* nor did it keep any */ }
}
