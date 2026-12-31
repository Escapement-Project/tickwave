// The entry of a menu that lays every one of what the reader points at over the others, with a small
// picture of the view it goes to.

import type { PersistenceAnchor } from "../annotations.ts";
import type { Source } from "../source.ts";
import { isAbort } from "../source.ts";
import { el, sayWhole } from "./dom.ts";
import type { LayPictures } from "./lay-pictures.ts";
import type { Lays } from "./lays.ts";
import type { MenuItem } from "./menu.ts";
import { tr } from "../tr.ts";

/** The picture has the view's first rows, `ROWS` at most and `APART` from each other. */
const [WIDE, TALL, ROWS, APART] = [92, 38, 2, 6];

export const LAY_OFFER_CSS = `
.menu-list [role=menuitem].laid { box-sizing: border-box; height: 50px; justify-content: flex-start; align-items: center; gap: 10px; }
.menu-list .laid > canvas { flex: none; width: ${WIDE}px; height: ${TALL}px; }
.menu-list .laid > .label { white-space: pre; }
`;

export interface LayOfferHost {
  readonly lays: Lays;
  readonly pictures: LayPictures;
  fail(e: unknown): void;
}

export class LayOffer {
  readonly #host: LayOfferHost;
  #run: AbortController | null = null;

  constructor(host: LayOfferHost) {
    this.#host = host;
  }

  /** That for `at`, or for what `find` finds it to be instead; null, and nothing is looked for, where
   * a view can't be taken at it. */
  item(at: PersistenceAnchor, find = async () => at): MenuItem | null {
    const { lays } = this.#host;
    if (!lays.offers(at)) return null;
    void lays.load();
    const canvas = el("canvas", null);
    canvas.setAttribute("aria-hidden", "true");
    let now = at;
    // Before what sets views up is loaded, there are no words for it.
    const words = (whole = false) => {
      const name = lays.every(now, whole);
      return name ? tr("Lay {every}\nover the others", { every: name }) : tr("Lay every one\nover the others");
    };
    return {
      label: words(),
      whole: words(true),
      made: (e) => {
        e.classList.add("laid");
        e.prepend(canvas);
        const label = e.querySelector(".label")!;
        void Promise.all([find(), lays.load()]).then(([found]) => {
          now = found;
          label.textContent = words();
          sayWhole(e, words(), words(true));
          return this.#draw(canvas, found);
        }).catch((e: unknown) => isAbort(e) || this.#host.fail(e));
      },
      run: () => void lays.lay(now),
    };
  }

  async #draw(canvas: HTMLCanvasElement, at: PersistenceAnchor): Promise<void> {
    this.#run?.abort();
    const { signal } = (this.#run = new AbortController());
    const { lays, pictures } = this.#host;
    const table = await lays.offered(at, (at, channel) => pictures.usual(at, channel, signal));
    if (!table || signal.aborted) return;
    const rows = table.traces.slice(0, ROWS);
    const height = (TALL - APART * (rows.length - 1)) / rows.length;
    await pictures.draw(table, rows.map(({ channel }, k) => ({ channel, canvas, top: k * (height + APART), height })));
  }
}

/** Whether the edge of digital channel `c` nearest `tick` rises or falls; null where it has none.
 * `about` is how far to look first. */
export async function edgeNear(source: Source, c: number, tick: number, length: number, about: number): Promise<"rise" | "fall" | null> {
  for (let reach = Math.max(1, Math.round(about)); ; reach *= 16) {
    const [start, end] = [Math.max(0, Math.floor(tick) - reach), Math.min(length, Math.ceil(tick) + reach)];
    const { level, ticks } = await source.edges(c, start, end);
    if (ticks.length > 0) {
      let k = 0;
      while (k + 1 < ticks.length && Math.abs(ticks[k + 1] - tick) < Math.abs(ticks[k] - tick)) k++;
      return (level + k) % 2 === 0 ? "rise" : "fall";
    }
    if (start === 0 && end === length) return null;
  }
}
