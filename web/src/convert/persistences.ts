// The persistence views of a recording as its reader has them, in the converter's module, which the
// Open page has anyway: crates/convert-wasm/src/persistences.rs has the calls.

import init, { Persistences, renamedPersistences } from "../../../crates/convert-wasm/pkg/escapement_tickwave_convert_wasm.js";
import type { DeclaredPersistence, PersistenceAnchor } from "../annotations.ts";
import type { Usual } from "../decode/protocol.ts";
import type { Ask, Holds, Setup, Stand } from "../elements/laying.ts";
import type { Ticks } from "../elements/showing.ts";
import type { Ratio } from "../source.ts";
import type { LaidTable } from "./protocol.ts";

/** One recording's, once `loadLaid` has resolved. */
export class Laid implements Setup {
  readonly #views = new Persistences();

  ask(asked: Ask): Stand {
    return JSON.parse(this.#views.ask(JSON.stringify(asked)));
  }

  rows(at: PersistenceAnchor): readonly string[] {
    return this.#views.rows(JSON.stringify(at));
  }

  alone(holds: Holds, at: PersistenceAnchor, usual: Usual): DeclaredPersistence | null {
    const alone = new Laid();
    alone.ask({ holds });
    alone.ask({ lay: [at, null] });
    const { views } = alone.ask({ measured: usual });
    alone.free();
    return views[0]?.table ?? null;
  }

  every(at: PersistenceAnchor): string {
    return this.#views.every(JSON.stringify(at));
  }

  many(at: PersistenceAnchor, n: number): string {
    return this.#views.many(JSON.stringify(at), n);
  }

  usual(spans: readonly Ticks[], length: number): Usual {
    return JSON.parse(this.#views.usual(JSON.stringify(spans), length));
  }

  /** What an edit's `persistence` op takes to leave the sidecar's hand-written file `hand` with the
   * views as they are; null where that changes nothing. Throws, in words for the reader, where the
   * file can't be left whole. */
  written(hand: string, { num, den }: Ratio): readonly LaidTable[] | null {
    const tables = this.#views.written(hand, num, den);
    return tables === undefined ? null : JSON.parse(tables);
  }

  free(): void {
    this.#views.free();
  }
}

/** `tables` for a recording with only some of theirs' channels, `channels` its names by theirs, and
 * the decoders `decoders`; and how many it can't have, as they are of something else. Once
 * `loadLaid` has resolved. */
export function renamed(tables: readonly DeclaredPersistence[], channels: ReadonlyMap<string, string>, decoders: readonly string[]): { readonly tables: readonly DeclaredPersistence[]; readonly leftOut: number } {
  return JSON.parse(renamedPersistences(JSON.stringify(tables), JSON.stringify(Object.fromEntries(channels)), JSON.stringify(decoders)));
}

let loading: Promise<unknown> | null = null;

/** Loads the module, once: a load that failed is tried again. */
export async function loadLaid(): Promise<void> {
  loading ??= init({ module_or_path: new URL("./tickwave-convert.wasm", import.meta.url) }).catch((e: unknown) => {
    loading = null;
    throw e;
  });
  await loading;
}
