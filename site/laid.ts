// The Open page's side of persistence views: it holds those that a reader sets up on the recording a
// view shows, by the converter's module (web/src/convert/persistences.ts), until the editor writes
// them into the sidecar.

import type { TickwaveView } from "tickwave";
import type { DeclaredPersistence } from "../web/src/annotations.ts";
import type { LaidTable } from "../web/src/convert/protocol.ts";
import { Laid, loadLaid, renamed } from "../web/src/convert/persistences.ts";
import { LAYING, type Kept, type Laying, type LayingPage, type Stand } from "../web/src/elements/laying.ts";
import type { Ratio } from "../web/src/source.ts";
import { laidOver, laidText, type Axis, type Saved } from "./carry.ts";

type Lays = TickwaveView & { [LAYING](page: LayingPage | null): Laying };

export class LaidViews {
  readonly #view: Lays;
  readonly #laying: Laying;
  #laid: Laid | null = null;
  #stand: Stand | null = null;

  /** Those of the recording in `view`. `unsaved` hears when there is something to save, or no more, and
   * `others` whenever they may be others. */
  constructor(view: TickwaveView, hears: { unsaved(): void; others(): void }) {
    this.#view = view as Lays;
    this.#laying = this.#view[LAYING]({
      load: async () => {
        await loadLaid();
        return (this.#laid ??= new Laid());
      },
      changed: (stand) => {
        const was = this.unsaved;
        this.#stand = stand;
        if (this.unsaved !== was) hears.unsaved();
        hears.others();
      },
    });
  }

  /** Whether there are others than the sidecar has. */
  get unsaved(): boolean {
    return this.#stand?.unsaved ?? false;
  }

  has(id: string): boolean {
    return this.#stand?.views.some((v) => v.table.id === id) ?? false;
  }

  /** The views, each to be kept for `putBack`; null while the window of the one that shows is to come. */
  kept(): readonly Kept[] | null {
    if (this.#stand?.views.some((v) => v.waits && v.table.id === this.#stand!.shown)) return null;
    return this.#laid?.kept() ?? [];
  }

  /** They are as `then` has them, which a change that left them as `left` came after. */
  putBack(then: readonly Kept[], left: readonly Kept[]): void {
    this.#laid?.ask({ putBack: [then.map((k) => k.view), left.map((k) => k.view.table.id)] });
    this.#laying.follow();
  }

  /** What gives the hand-written file `hand` these views, for an edit's `persistence`; null for
   * nothing. Throws, in words for the reader, where it can't have them. */
  tables(hand: string, timebase: Ratio): readonly LaidTable[] | null {
    return this.unsaved ? this.#laid!.written(hand, timebase) : null;
  }

  /** The hand-written file is to have `filed`, before the view is given it. */
  saved(filed: readonly DeclaredPersistence[]): void {
    if (this.#laid) this.#stand = this.#laid.ask({ saved: filed });
  }

  /** The views as the file last saved has them. */
  discard(): void {
    this.#laid?.ask("discard");
    this.#laying.follow();
  }

  close(): void {
    this.#view[LAYING](null);
    this.#laid?.free();
    this.#laid = this.#stand = null;
  }
}

/** What an edit's `persistence` op takes for `hand`, the hand-written file of the recording Save made
 * of a capture, to have the capture's views `tables`; and what Save says of them. `on` has the
 * capture's channels that were kept, each by its new name, the decoders, and the notes by their ids. */
export async function carriedLaid(
  tables: readonly DeclaredPersistence[],
  on: { readonly channels: ReadonlyMap<string, string>; readonly decoders: readonly string[]; readonly notes: ReadonlySet<string>; readonly from: Axis; readonly to: Saved["to"] },
  hand: string,
): Promise<{ tables: readonly LaidTable[] | null; said: string }> {
  await loadLaid();
  // One over a note goes with it.
  const over = tables.filter(({ span }) => span?.by !== "annotation" || on.notes.has(span.id));
  const { tables: named, leftOut } = renamed(over, on.channels, on.decoders);
  const laid = new Laid();
  try {
    laid.ask({ resume: [[], named.map((t) => laidOver(t, on.from, on.to))] });
    return { tables: laid.written(hand, on.to.timebase), said: laidText(named.length, leftOut + tables.length - over.length) };
  } finally {
    laid.free();
  }
}
