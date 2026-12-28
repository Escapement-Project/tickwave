// The words on what an analysis has decoded, for the decoder dialog and what lists its items.

import type { Progress } from "../decode/protocol.ts";

/** Where the decoder of pass `p` stopped and why, as the decode says it; null for one that broke no
 * rule. */
export const halted = (p: Progress | undefined): string | null => (p?.over && p.finished === null ? p.pass : null);

/** What the line says of pass `p`, in the decode's own words, or why the analysis may decode nothing,
 * `whyNone`, while it has no items; and whether its decoder broke a rule and was stopped, which it
 * says whatever else may be why. */
export function passLine(p: Progress | undefined, whyNone: string | null): { readonly text: string; readonly stopped: boolean } {
  const stopped = halted(p) !== null;
  const none = !stopped && (p?.items ?? 0) === 0 ? whyNone : null;
  return { text: none ?? p?.pass ?? "", stopped };
}
