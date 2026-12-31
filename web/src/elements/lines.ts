// How many of a decoder's run of lines a form shows, and what so many need a channel for: as
// `LinesDecl`'s `covering` and `check` say it in the decode crate.

import type { LinesInfo } from "../decode/protocol.ts";
import { tr } from "../tr.ts";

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
  const list = (of: readonly string[], join: (names: string, last: string) => string) => (of.length < 2 ? of.join("") : join(of.slice(0, -1).join(", "), of.at(-1)!));
  const or = (of: readonly string[]) => list(of, (names, last) => tr("{names} or {last}", { names, last }));
  const missing = own.filter((p) => !has(p.name) && (count > least || !p.optional)).map((p) => p.name);
  if (missing.length > 0) {
    const given = { name: run.name, counts: or(run.counts.map(String)), n: count, names: list(missing, (names, last) => tr("{first} and {second}", { first: names, second: last })) };
    if (run.counts.length === 1 && run.counts[0] === 1) {
      return missing.length === 1 ? tr("{name} takes {counts} line: for {n}, {names} needs a channel", given) : tr("{name} takes {counts} line: for {n}, {names} need a channel each", given);
    }
    return missing.length === 1 ? tr("{name} takes {counts} lines: for {n}, {names} needs a channel", given) : tr("{name} takes {counts} lines: for {n}, {names} need a channel each", given);
  }
  if (own.length === 0 || own.some((p) => has(p.name))) return null;
  return tr("{name} needs a channel for {names}", { name: run.name, names: or(own.map((p) => p.name)) });
}
