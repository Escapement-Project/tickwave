// The decoder dialog's line on what an analysis has decoded.

import type { Progress } from "../decode/protocol.ts";

/** What the line says of pass `p`, in the decode's own words, or why the analysis may decode nothing,
 * `whyNone`, while it has no items; and whether its decoder broke a rule and was stopped, which it
 * says whatever else may be why. */
export function passLine(p: Progress | undefined, whyNone: string | null): { readonly text: string; readonly stopped: boolean } {
  const stopped = !!p?.over && p.finished === null;
  const none = !stopped && (p?.items ?? 0) === 0 ? whyNone : null;
  return { text: none ?? p?.pass ?? "", stopped };
}
