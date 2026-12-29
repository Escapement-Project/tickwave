// Where a sheet of the Open page stands: by what opened it, inside the window. On a phone its styles
// have it come up from the window's foot.

import { autoUpdate, computePosition, flip, offset, shift, type Placement } from "@floating-ui/dom";

export type { Placement };

/** As the styles have it. */
const PHONE = "(max-width: 640px)";
/** What it keeps from what it stands by, and from the window's edges, CSS px. */
const APART = 8;
/** The least it is held to, however low what it stands by is. */
const LEAST = 160;

/** Keeps `el` by `at`, no higher than the window leaves it, until what it gives is called. One under
 * what it stands by goes over it where there's more room. One beside it goes up as it grows, and
 * stays there as it shrinks: what is typed in stays where it is. */
export function keepBy(at: HTMLElement, el: HTMLElement, placement: Placement): () => void {
  const phone = matchMedia(PHONE);
  const put = (left: string, top: string, maxHeight: string) => Object.assign(el.style, { left, top, maxHeight });
  const below = placement.startsWith("bottom");
  const under = below ? [flip({ padding: APART, crossAxis: false })] : [];
  let [stood, highest] = [NaN, Infinity];
  const stop = autoUpdate(at, el, () => {
    if (phone.matches) return put("", "", "");
    const { top } = at.getBoundingClientRect();
    if (top !== stood) [stood, highest] = [top, Infinity];
    void computePosition(at, el, { strategy: "fixed", placement, middleware: [offset(APART), ...under, shift({ padding: APART, crossAxis: true })] }).then(({ x, y }) => {
      if (!below) y = highest = Math.min(highest, y);
      // Beside it, as high as the window: held to what is under it now, it couldn't grow.
      put(`${Math.round(x)}px`, `${Math.round(y)}px`, `${Math.max(LEAST, Math.floor(innerHeight - (below ? y : APART)) - APART)}px`);
    });
  });
  return () => {
    stop();
    put("", "", "");
  };
}
