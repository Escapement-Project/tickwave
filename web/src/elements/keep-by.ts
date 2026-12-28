// Where a sheet of the Open page stands: by what opened it, inside the window. On a phone its styles
// have it come up from the window's foot.

import { autoUpdate, computePosition, offset, shift, type Placement } from "@floating-ui/dom";

export type { Placement };

/** As the styles have it. */
const PHONE = "(max-width: 640px)";
/** What it keeps from what it stands by, and from the window's edges, CSS px. */
const APART = 8;
/** The least it is held to, however low what it stands by is. */
const LEAST = 160;

/** Keeps `el` by `at`, no higher than the window leaves it, until what it gives is called. */
export function keepBy(at: HTMLElement, el: HTMLElement, placement: Placement): () => void {
  const phone = matchMedia(PHONE);
  const put = (left: string, top: string, maxHeight: string) => Object.assign(el.style, { left, top, maxHeight });
  const stop = autoUpdate(at, el, () => {
    if (phone.matches) return put("", "", "");
    void computePosition(at, el, { strategy: "fixed", placement, middleware: [offset(APART), shift({ padding: APART, crossAxis: true })] }).then(({ x, y }) =>
      put(`${Math.round(x)}px`, `${Math.round(y)}px`, `${Math.max(LEAST, Math.floor(innerHeight - y) - APART)}px`),
    );
  });
  return () => {
    stop();
    put("", "", "");
  };
}
