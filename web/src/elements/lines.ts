// How many of a decoder's run of lines a form shows, and what so many need a channel for: as
// `LinesDecl`'s `covering` and `check` say it in the decode crate.

import type { LinesInfo } from "../decode/protocol.ts";

/** What of a run says how many it takes. */
type Counts = Pick<LinesInfo, "name" | "counts">;

/** The fewest lines `run` takes that take in each of its `ports` with a channel, as
 * `LinesDecl::covering` has it. */
export function covering(run: Counts, ports: readonly { readonly name: string }[], has: (port: string) => boolean): number {
  const given = ports.findLastIndex((p) => has(p.name)) + 1;
  return run.counts.find((n) => n >= given) ?? 0;
}

/** What `count` of `run`'s lines need a channel for, in the words of a recipe's refusal
 * (`LinesDecl::check`), or null where each has what it needs. */
export function lacking(run: Counts, ports: readonly { readonly name: string; readonly optional: boolean }[], count: number, has: (port: string) => boolean): string | null {
  const least = run.counts.find((n) => n > 0) ?? 0;
  const own = ports.slice(0, count);
  const list = (of: readonly string[], and: string) => (of.length < 2 ? of.join("") : `${of.slice(0, -1).join(", ")} ${and} ${of.at(-1)}`);
  const missing = own.filter((p) => !has(p.name) && (count > least || !p.optional)).map((p) => p.name);
  if (missing.length > 0) {
    const each = missing.length === 1 ? "needs a channel" : "need a channel each";
    return `${run.name} takes ${list(run.counts.map(String), "or")} ${run.counts.length === 1 && run.counts[0] === 1 ? "line" : "lines"}: for ${count}, ${list(missing, "and")} ${each}`;
  }
  if (own.length === 0 || own.some((p) => has(p.name))) return null;
  return `${run.name} needs a channel for ${list(own.map((p) => p.name), "or")}`;
}
