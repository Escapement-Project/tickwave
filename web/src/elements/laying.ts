// What the Open page gives a view so that a reader can set up persistence views on it: the rules
// are `present`'s (crates/present/src/persistence.rs), in a WebAssembly module that the page loads
// once a reader wants them, and the view lays them out. The two are built into different modules,
// so they meet through a registered symbol rather than a public member. Not for pages.

import type { DeclaredPersistence, PersistenceAnchor } from "../annotations.ts";
import type { LaidDecoder, Usual } from "../decode/protocol.ts";
import type { Ticks } from "./showing.ts";

/** `view[LAYING](page)`: a reader can set up persistence views, which `page` keeps; with null, no
 * more. */
export const LAYING: unique symbol = Symbol.for("tickwave-view/laying/1");

/** What a recording has for views to be taken at and to have rows of. */
export interface Holds {
  /** Those this version reads, under the names shown, and the `whole` ones where those are longer. */
  readonly channels: readonly { readonly name: string; readonly shown: string; readonly whole?: string; readonly digital: boolean; readonly unit: string | null; readonly edges: number }[];
  readonly decoders: readonly LaidDecoder[];
  /** The notes of each kind, and the channels they name. */
  readonly noted: readonly { readonly kind: string; readonly count: number; readonly channels: readonly string[] }[];
}

export const HOLDS_NOTHING: Holds = { channels: [], decoders: [], noted: [] };

/** What a view is taken at, in words to tell it from another. */
export const anchorKey = (at: PersistenceAnchor): string =>
  JSON.stringify(at.by === "edge" ? [at.by, at.channel, at.edge] : at.by === "decoded" ? [at.by, at.analysis, at.kind] : [at.by, at.kind]);

/** What is asked of the views, each a call of `Views` (crates/present/src/persistence/views.rs). */
export type Ask =
  | { readonly holds: Holds }
  | { readonly read: readonly DeclaredPersistence[] }
  | { readonly saved: readonly DeclaredPersistence[] }
  | { readonly resume: readonly [then: readonly DeclaredPersistence[], mine: readonly DeclaredPersistence[]] }
  /** As the file has them, but for those only opened. */
  | "discard"
  /** Nothing but how they stand. */
  | "stand"
  | { readonly show: string | null }
  | { readonly lay: readonly [at: PersistenceAnchor, within: Ticks | null] }
  | "takeAway"
  /** A change's views before it, and the ids of those it left: any opened since stay. */
  | { readonly putBack: readonly [then: readonly Kept["view"][], left: readonly string[]] }
  | { readonly takeAt: PersistenceAnchor }
  | { readonly withRow: string }
  | { readonly withoutRow: readonly number[] }
  | { readonly measured: Usual }
  | { readonly look: Ticks }
  | { readonly lookAt: Ticks | null };

/** A view as the reader has it. */
export interface Stood {
  readonly table: DeclaredPersistence;
  readonly name: string;
  /** Its window is still to come, by `measured`, which also says how far that may go. */
  readonly waits: boolean;
  readonly unmeasured: boolean;
  /** The window it goes back to, and how far its window may go. */
  readonly home: Ticks;
  readonly reach: Ticks;
}

/** A view as it's kept to be put back. */
export interface Kept {
  readonly name: string;
  /** Whether it isn't as the file has it, or as it opened where the file has none. */
  readonly changed: boolean;
  /** `View`, of which nothing else is to be read. */
  readonly view: { readonly table: DeclaredPersistence; readonly waits: boolean };
}

/** How the views stand. */
export interface Stand {
  /** Whether what was asked could be done. */
  readonly did: boolean;
  readonly views: readonly Stood[];
  /** The view that shows, by its id, and the one that a reader goes back to. */
  readonly shown: string | null;
  readonly latest: string | null;
  /** What the first view is taken at. */
  readonly first: PersistenceAnchor | null;
  /** What of the view that shows no control has, in words. */
  readonly besides: string | null;
  /** All that a view may be taken at: channels, and kinds. */
  readonly wires: readonly string[];
  readonly kinds: readonly PersistenceAnchor[];
  /** Whether Save would write other views than the file has. */
  readonly unsaved: boolean;
}

/** The views of the recording open. */
export interface Setup {
  ask(asked: Ask): Stand;
  /** The channels that a new view taken at `at` has rows of. */
  rows(at: PersistenceAnchor): readonly string[];
  /** That view, with what is usual of what it is taken at. */
  alone(holds: Holds, at: PersistenceAnchor, usual: Usual): DeclaredPersistence | null;
  /** What the view that shows is of, where there is nothing to press: "At every rise of SCL", its label
   * before that, and after it what no control of it shows. Null where none shows. */
  said(): string | null;
  /** "every rise of SCL", or by the wire's `whole` name, and "SCL rises" for `n` of them. */
  every(at: PersistenceAnchor, whole?: boolean): string;
  many(at: PersistenceAnchor, n: number): string;
  /** What is usual of `spans`, the first occurrences' starts and lengths. */
  usual(spans: readonly Ticks[], length: number): Usual;
}

export interface LayingPage {
  /** The views of the recording that the view shows, once what sets them up is loaded. */
  load(): Promise<Setup>;
  /** The reader did something with them. */
  changed(stand: Stand): void;
}

export interface Laying {
  /** The page did something with them: the view shows them as they are now. */
  follow(): void;
}
