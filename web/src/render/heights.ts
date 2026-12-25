// How a plot given more height than its rows take shares it among them.

/** The height a channel's row grows to at most, in CSS pixels. A digital line gains
 * nothing past this, three times its own. */
export const GROWS_TO = { digital: 84, analog: 320, unavailable: 0 } as const;

/** Rows `own` pixels high with `spare` more shared among them: each takes as much as the next, and
 * what one can't take past its `most` goes to the others. */
export function grown(own: readonly number[], most: readonly number[], spare: number): number[] {
  const heights = [...own];
  let open = heights.map((_, i) => i).filter((i) => most[i] > own[i]);
  while (spare > 0 && open.length > 0) {
    const share = spare / open.length;
    const full = open.filter((i) => most[i] - heights[i] <= share);
    // With none full, each takes the same and nothing is left.
    for (const i of full.length > 0 ? full : open) {
      const taken = Math.min(share, most[i] - heights[i]);
      heights[i] += taken;
      spare -= taken;
    }
    if (full.length === 0) break;
    open = open.filter((i) => !full.includes(i));
  }
  return heights;
}
