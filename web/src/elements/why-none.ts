// Why an analysis may decode nothing, as the decoder dialog says it, its channels under the names
// the view shows them under. Held to testdata/view/why-none.json, as crates/present's
// `why_none_shown` is.

import type { AnalysisInfo } from "../decode/protocol.ts";
import { tr } from "../tr.ts";

/**
 * Why an analysis bound to `inputs` may decode nothing: two of its ports on one channel, else each
 * port on a channel without an edge; null where neither holds. `channels` are the recording's, by
 * recorded name, with `edges`, each one's edges in all (null where they aren't known). Each channel
 * is named as `names` shows it, unless two channels would show alike: then each by its own name.
 */
export function whyNone(inputs: AnalysisInfo["inputs"], channels: readonly string[], edges: readonly (number | null)[], names: ReadonlyMap<string, string>): string | null {
  const shownAs = (c: string) => names.get(c) ?? c;
  const all = channels.map(shownAs);
  const shown = new Set(all).size === all.length;
  const named = (c: string) => (shown ? shownAs(c) : c);
  const wired = inputs.flatMap(([port, input]) => (typeof input === "string" ? [[port, input] as const] : []));
  for (const [k, [p, c]] of wired.entries()) {
    const q = wired.slice(0, k).find(([, d]) => d === c);
    if (q) return tr("{first} and {second} are on the same channel, {channel}.", { first: q[0], second: p, channel: named(c) });
  }
  const silent = wired.filter(([, c]) => edges[channels.indexOf(c)] === 0).map(([port, c]) => tr("{port}'s channel, {channel}, has no edges.", { port, channel: named(c) }));
  return silent.length > 0 ? silent.join(" ") : null;
}
