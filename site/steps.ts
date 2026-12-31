// What the Open page's Undo goes back by. A step holds each part that one press of the reader's changed,
// whole as it was and as it became, so putting it back leaves every other part as it is by then. Apart
// from the page, so tests run it without the elements.

import { tr } from "../web/src/tr.ts";
import type { Sight } from "../web/src/elements/corner.ts";

/** A change in words. */
export interface Said {
  /** As Undo names it: "note taken out". */
  readonly says: string;
  /** What the view says of it beside an Undo of its own, null for nothing. */
  readonly away: string | null;
  /** What to show once it's undone, and once it's made again. */
  readonly back: Sight | null;
  readonly forth: Sight | null;
}

/** Where two texts differ: at `at`, `was` in the one and `is` in the other. */
export interface Cut {
  readonly at: number;
  readonly was: string;
  readonly is: string;
}

export interface Step {
  /** The press it came of, which whatever else that changes joins. */
  readonly press: number;
  readonly said: Said;
  /** What it changed in the sidecar's text, null for nothing. */
  readonly file: Cut | null;
  /** The other parts, by name, as they were and as they became. */
  readonly parts: Readonly<Record<string, readonly [was: string, is: string]>>;
}

/** What a press changed: the file's text before and after, and other parts so. */
export interface Changed {
  readonly file?: readonly [was: string, is: string];
  readonly parts?: Step["parts"];
}

export function cut(was: string, is: string): Cut {
  const most = Math.min(was.length, is.length);
  let at = 0;
  while (at < most && was.charCodeAt(at) === is.charCodeAt(at)) at++;
  let end = 0;
  while (end < most - at && was.charCodeAt(was.length - 1 - end) === is.charCodeAt(is.length - 1 - end)) end++;
  // Copied: an engine's slice may keep the whole text it is of.
  return structuredClone({ at, was: was.slice(at, was.length - end), is: is.slice(at, is.length - end) });
}

const put = (text: string, at: number, out: string, into: string): string => {
  if (!text.startsWith(out, at)) throw new Error(tr("the sidecar has changed since"));
  return text.slice(0, at) + into + text.slice(at + out.length);
};

/** `text` with `c` taken back, or made in it again. */
export const without = (c: Cut, text: string): string => put(text, c.at, c.is, c.was);
export const withIt = (c: Cut, text: string): string => put(text, c.at, c.was, c.is);

/** `one` and then `next`, as one change. */
function both(one: Step, next: Changed): Pick<Step, "file" | "parts"> {
  const file = next.file ? cut(one.file ? without(one.file, next.file[0]) : next.file[0], next.file[1]) : one.file;
  const parts = { ...one.parts };
  for (const [name, [was, is]] of Object.entries(next.parts ?? {})) parts[name] = [parts[name]?.[0] ?? was, is];
  return { file: file && file.was === file.is ? null : file, parts: Object.fromEntries(Object.entries(parts).filter(([, [was, is]]) => was !== is)) };
}

export class Steps {
  #done: Step[] = [];
  #undone: Step[] = [];

  /** The step that undo takes back, and the one that redo makes again. */
  get back(): Step | null {
    return this.#done.at(-1) ?? null;
  }

  get forth(): Step | null {
    return this.#undone.at(-1) ?? null;
  }

  /** What `press` changed, `said` in words: a step of its own, or more of the one that it made. */
  note(press: number, said: Said, changed: Changed): void {
    const top = this.back?.press === press ? this.#done.pop()! : null;
    const step = { press, said: top?.said ?? said, ...both(top ?? { press, said, file: null, parts: {} }, changed) };
    this.#undone = [];
    if (step.file || Object.keys(step.parts).length > 0) this.#done.push(step);
  }

  /** The step that undo takes back is taken back, or with `forth` the one that redo makes is made. */
  turn(forth = false): void {
    const [from, to] = forth ? [this.#undone, this.#done] : [this.#done, this.#undone];
    const step = from.pop();
    if (step) to.push(step);
  }

  /** The file went from `was` to `is` by no change of the reader's, as Save does: the steps next to it
   * lead from there. */
  rewritten(was: string, is: string): void {
    const next = (steps: Step[], as: (c: Cut) => Cut) => {
      const k = steps.findLastIndex((s) => s.file);
      if (k >= 0) steps[k] = { ...steps[k], file: as(steps[k].file!) };
    };
    next(this.#done, (c) => cut(without(c, was), is));
    next(this.#undone, (c) => cut(is, withIt(c, was)));
  }

  forget(): void {
    this.#done = [];
    this.#undone = [];
  }
}
