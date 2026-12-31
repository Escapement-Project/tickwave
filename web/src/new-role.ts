// The role a reader adds on a note's form (ANNOTATIONS.md, "Roles"): the looks it can take, and the
// name its table has.

import { words } from "./note-id.ts";
import { FURTHER } from "./one-row.ts";
import { NEUTRAL, TOKEN_LINE } from "./render/overlay.ts";
import type { Colour, Role } from "./roles.ts";
import { type Marked, trMark } from "./tr.ts";

export interface NewLook {
  readonly colour: Colour;
  /** What its colour is called. */
  readonly called: Marked;
  /** (dash, gap) pairs in line widths; null for a solid line. */
  readonly dash: readonly number[] | null;
}

/** The data colours of site/tokens.css: `--series-verge`, `--series-nxp` and `--series-context`. */
export const COLOURS: readonly Omit<NewLook, "dash">[] = [
  { called: trMark("green"), colour: { day: "#0f8a6c", night: "#1aa384" } },
  { called: trMark("blue"), colour: { day: "#2a78d6", night: "#3987e5" } },
  { called: trMark("grey"), colour: { day: "#47525c", night: "#aab5be" } },
];

/** The design's line patterns, those of the traces in one row. */
const DASHES: readonly NewLook["dash"][] = [null, ...NEUTRAL.map((n) => n.fallback.map((px) => px / TOKEN_LINE)), ...FURTHER];

/** The looks for a role beside `roles`: a line pattern of its own each, so that no two need their hue to
 * be told apart, in the colours by turns. What a role there has comes last, of either. */
export function newLooks(roles: readonly Role[]): NewLook[] {
  const says = JSON.stringify;
  const [colours, dashes] = [new Set(roles.map((r) => says(r.colour))), new Set(roles.map((r) => says(r.dash)))];
  const last = <T>(all: readonly T[], taken: (x: T) => boolean) => [...all.filter((x) => !taken(x)), ...all.filter(taken)];
  const turns = last(COLOURS, (c) => colours.has(says(c.colour)));
  return last(DASHES, (d) => dashes.has(says(d))).map((dash, i) => ({ ...turns[i % turns.length], dash }));
}

const NAME_AT_MOST = 32;

/** The name of a role called `label`, unlike every one in `taken`. */
export function roleName(label: string, taken: ReadonlySet<string>): string {
  const said = words(label).join("_");
  const cut = (s: string, to: number) => s.slice(0, to).replace(/_$/, "");
  const base = cut(/^[a-z]/.test(said) ? said : ["role", said].filter(Boolean).join("_"), NAME_AT_MOST);
  if (!taken.has(base)) return base;
  for (let n = 2; ; n++) {
    const name = `${cut(base, NAME_AT_MOST - 1 - String(n).length)}_${n}`;
    if (!taken.has(name)) return name;
  }
}
